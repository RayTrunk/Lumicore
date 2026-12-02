use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};

use super::{read_limited, FetchCtx};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 200;
const MAX_SUMMARY_CHARS: usize = 280;
const NOT_A_FEED: &str = "Die Adresse liefert keinen gültigen RSS- oder Atom-Feed";

/// Namensräume, deren `title`, `link` usw. zum Feed selbst gehören (im Unterschied zu
/// Erweiterungen wie `itunes:title` oder `media:title`).
const CORE_NAMESPACES: &[&str] = &["http://www.w3.org/2005/Atom", "http://purl.org/rss/1.0/"];

pub async fn fetch(ctx: &FetchCtx, cfg: &Value) -> Result<Value> {
    let url = cfg["url"].as_str().unwrap_or("");
    if url.is_empty() {
        bail!("Keine Adresse hinterlegt");
    }
    let request = ctx.http.get(url).header(
        "Accept",
        "application/atom+xml, application/rss+xml, application/xml;q=0.9, text/xml;q=0.8, */*;q=0.5",
    );
    let bytes = read_limited(request, MAX_BYTES).await?;
    let max = cfg["max_items"].as_u64().unwrap_or(6).clamp(1, 20) as usize;
    parse(&decode(&bytes), max)
}

/// Feeds sind fast immer UTF-8. Ältere senden ISO-8859-1; dort entspricht jedes Byte einem Zeichen.
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// Liest RSS 2.0, RSS 1.0 (RDF) und Atom und liefert Titel des Feeds und die ersten `max` Meldungen.
pub fn parse(xml: &str, max: usize) -> Result<Value> {
    let doc = document(xml)?;
    let root = doc.root_element();
    let head = child(root, "channel").unwrap_or(root);
    let title = child(head, "title").map(|n| clean(&text_of(n), MAX_TITLE_CHARS)).unwrap_or_default();

    let items: Vec<Value> = root
        .descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "item" | "entry"))
        .filter_map(|item| {
            let field = |names: &[&str], limit: usize| {
                names
                    .iter()
                    .filter_map(|name| child(item, name))
                    .map(|n| clean(&text_of(n), limit))
                    .find(|text| !text.is_empty())
                    .unwrap_or_default()
            };
            let summary = field(&["description", "summary", "content", "encoded"], MAX_SUMMARY_CHARS);
            let mut title = field(&["title"], MAX_TITLE_CHARS);
            if title.is_empty() {
                // Meldungen ohne Überschrift (z. B. aus Mikroblogs) zeigen ihren Text.
                title = summary.clone();
            }
            if title.is_empty() {
                return None;
            }
            let published = ["pubDate", "published", "updated", "date"]
                .iter()
                .filter_map(|name| child(item, name))
                .find_map(|n| parse_date(&text_of(n)));
            let summary = if summary == title { String::new() } else { summary };
            Some(json!({ "title": title, "summary": summary, "published": published }))
        })
        .take(max)
        .collect();

    Ok(json!({ "title": title, "items": items }))
}

/// Namensraum von Media RSS (`media:content`, `media:credit`).
const MEDIA_NAMESPACE: &str = "http://search.yahoo.com/mrss/";
/// Ab dieser Breite füllt ein Bild ein Display, ohne unscharf zu werden.
const WIDE_ENOUGH: u32 = 1600;

/// Ein Bild aus einem Feed: seine Adressen in der Reihenfolge, in der sie versucht werden,
/// und der genannte Urheber.
pub struct FeedImage {
    pub urls: Vec<String>,
    pub credit: String,
}

/// Liest die Bilder eines Feeds: `media:content`, Anhänge (`enclosure`) und, wenn beides
/// fehlt, das erste `<img>` im Text der Meldung. Liefert dazu den Titel des Feeds.
pub fn images(xml: &str) -> Result<(String, Vec<FeedImage>)> {
    let doc = document(xml)?;
    let root = doc.root_element();
    let head = child(root, "channel").unwrap_or(root);
    let title = child(head, "title").map(|n| clean(&text_of(n), MAX_TITLE_CHARS)).unwrap_or_default();

    let found = root
        .descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "item" | "entry"))
        .filter_map(|item| {
            let mut sized: Vec<(u32, String)> = Vec::new();
            for node in item.descendants().filter(|n| n.is_element()) {
                let kind = node.attribute("type").unwrap_or("");
                let is_image = |url: &str| kind.starts_with("image/") || (kind.is_empty() && looks_like_image(url));
                let url = match node.tag_name().name() {
                    "content" if node.tag_name().namespace() == Some(MEDIA_NAMESPACE) => node
                        .attribute("url")
                        .filter(|url| node.attribute("medium") == Some("image") || is_image(url)),
                    "enclosure" => node.attribute("url").filter(|url| is_image(url)),
                    "link" if node.attribute("rel") == Some("enclosure") => node.attribute("href").filter(|url| is_image(url)),
                    _ => None,
                };
                if let Some(url) = url.map(str::trim).filter(|url| !url.is_empty()) {
                    let width = node.attribute("width").and_then(|w| w.trim().parse().ok()).unwrap_or(0);
                    sized.push((width, url.to_string()));
                }
            }
            if sized.is_empty() {
                let embedded = ["encoded", "description", "content", "summary"]
                    .iter()
                    .filter_map(|name| child(item, name))
                    .find_map(|n| first_img(&text_of(n)));
                sized.extend(embedded.map(|url| (0, url)));
            }
            if sized.is_empty() {
                return None;
            }
            // Zuerst das kleinste Bild, das ein Display füllt, dann Bilder ohne Größenangabe,
            // zuletzt zu kleine, das größte voran.
            sized.sort_by_key(|(width, _)| match *width {
                w if w >= WIDE_ENOUGH => (0, i64::from(w)),
                0 => (1, 0),
                w => (2, -i64::from(w)),
            });
            let credit = item
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "credit" && n.tag_name().namespace() == Some(MEDIA_NAMESPACE))
                .or_else(|| child(item, "creator"))
                .or_else(|| child(item, "author").map(|author| child(author, "name").unwrap_or(author)))
                .map(|n| clean(&text_of(n), 120))
                .unwrap_or_default();
            Some(FeedImage { urls: sized.into_iter().map(|(_, url)| url).collect(), credit })
        })
        .collect();
    Ok((title, found))
}

fn looks_like_image(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".avif"].iter().any(|end| path.ends_with(end))
}

/// Die Adresse des ersten `<img>` in einem HTML-Text.
fn first_img(html: &str) -> Option<String> {
    let tag = &html[html.find("<img")?..];
    let tag = &tag[..tag.find('>')?];
    let value = &tag[tag.find("src=")? + 4..];
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let value = &value[1..];
    let url = decode_entities(&value[..value.find(quote)?]);
    let url = url.trim();
    (!url.is_empty()).then(|| url.to_string())
}

fn document(xml: &str) -> Result<roxmltree::Document<'_>> {
    // Manche Feeds tragen eine DOCTYPE-Zeile. Die Knotengrenze fängt aufgeblähte Dokumente ab.
    let mut options = roxmltree::ParsingOptions::default();
    options.allow_dtd = true;
    options.nodes_limit = 400_000;
    let doc = roxmltree::Document::parse_with_options(xml.trim_start(), options).map_err(|_| anyhow!(NOT_A_FEED))?;
    if !matches!(doc.root_element().tag_name().name(), "rss" | "feed" | "RDF") {
        bail!(NOT_A_FEED);
    }
    Ok(doc)
}

/// Das erste Kindelement mit diesem Namen; Elemente des Feeds selbst gehen Erweiterungen vor.
fn child<'a, 'input>(node: roxmltree::Node<'a, 'input>, name: &str) -> Option<roxmltree::Node<'a, 'input>> {
    let named = |n: &roxmltree::Node| n.is_element() && n.tag_name().name() == name;
    node.children()
        .find(|n| named(n) && n.tag_name().namespace().map_or(true, |ns| CORE_NAMESPACES.contains(&ns)))
        .or_else(|| node.children().find(|n| named(n)))
}

/// Der gesamte Text eines Elements, auch aus verschachtelten Elementen (Atom mit XHTML).
fn text_of(node: roxmltree::Node) -> String {
    node.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect()
}

fn parse_date(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let parsed = DateTime::parse_from_rfc3339(raw)
        .or_else(|_| DateTime::parse_from_rfc2822(raw))
        .ok()?;
    Some(parsed.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// Macht aus HTML reinen Text: ohne Tags, mit aufgelösten Zeichenreferenzen, auf `max_chars` gekürzt.
fn clean(raw: &str, max_chars: usize) -> String {
    let mut plain = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut in_tag = false;
    while let Some(c) = chars.next() {
        if in_tag {
            if c == '>' {
                in_tag = false;
                plain.push(' ');
            }
        } else if c == '<' && chars.peek().is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!')) {
            // Ein einzelnes „<“ im Text (etwa „a < b“) ist kein Tag.
            in_tag = true;
        } else {
            plain.push(c);
        }
    }

    let decoded = decode_entities(&plain);
    let text = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > max_chars {
        let cut: String = text.chars().take(max_chars - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        text
    }
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let resolved = tail[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| entity(&tail[1..=end]).map(|c| (c, end + 2)));
        match resolved {
            Some((c, len)) => {
                out.push(c);
                rest = &tail[len..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let number = match code.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => code.parse().ok()?,
        };
        return char::from_u32(number).filter(|c| !c.is_control());
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "laquo" => '«',
        "raquo" => '»',
        "bdquo" => '„',
        "ldquo" => '“',
        "rdquo" => '”',
        "lsquo" => '‘',
        "rsquo" => '’',
        "auml" => 'ä',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "Auml" => 'Ä',
        "Ouml" => 'Ö',
        "Uuml" => 'Ü',
        "szlig" => 'ß',
        "euro" => '€',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rss() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
              <channel>
                <title>Nachrichten</title>
                <item>
                  <itunes:title>Podcast-Titel</itunes:title>
                  <title>Erste &amp;amp; wichtigste Meldung</title>
                  <description><![CDATA[<p>Ein <b>Anriss</b>&nbsp;mit&#8230; Umbruch.</p>]]></description>
                  <pubDate>Wed, 02 Dec 2026 18:30:00 +0100</pubDate>
                </item>
                <item><title>Zweite</title></item>
                <item><title>Dritte</title></item>
              </channel>
            </rss>"#;
        let feed = parse(xml, 2).unwrap();
        assert_eq!(feed["title"], "Nachrichten");
        let items = feed["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["title"], "Erste & wichtigste Meldung");
        assert_eq!(items[0]["summary"], "Ein Anriss mit… Umbruch.");
        assert_eq!(items[0]["published"], "2026-12-02T17:30:00Z");
        assert_eq!(items[1]["published"], Value::Null);
    }

    #[test]
    fn reads_atom() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom">
              <title>Blog</title>
              <entry>
                <title type="html">Neu: a &lt; b</title>
                <updated>2026-12-01T08:00:00+01:00</updated>
                <summary>Kurz gesagt</summary>
              </entry>
              <entry><content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">Nur <i>Text</i></div></content></entry>
            </feed>"#;
        let feed = parse(xml, 10).unwrap();
        let items = feed["items"].as_array().unwrap();
        assert_eq!(feed["title"], "Blog");
        assert_eq!(items[0]["title"], "Neu: a < b");
        assert_eq!(items[0]["published"], "2026-12-01T07:00:00Z");
        assert_eq!(items[0]["summary"], "Kurz gesagt");
        assert_eq!(items[1]["title"], "Nur Text");
        assert_eq!(items[1]["summary"], "");
    }

    #[test]
    fn rejects_other_documents() {
        assert!(parse("<html><body>Seite</body></html>", 5).is_err());
        assert!(parse("kein xml", 5).is_err());
    }

    #[test]
    fn finds_images_and_credits() {
        let xml = r#"<rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/" xmlns:dc="http://purl.org/dc/elements/1.1/">
              <channel>
                <title>Galerie</title>
                <item>
                  <title>Mit Größen</title>
                  <media:content url="https://example.org/a/max" type="image/jpeg" medium="image" width="4898" height="3265" />
                  <media:content url="https://example.org/a/base" type="image/jpeg" medium="image" width="1920" height="1080" />
                  <media:content url="https://example.org/a/small" medium="image" width="640" />
                  <media:content url="https://example.org/a/film.mp4" type="video/mp4" />
                  <media:credit role="photographer">Ada Beispiel</media:credit>
                </item>
                <item><title>Ohne Bild</title><description>Nur Text</description></item>
                <item>
                  <title>Anhang</title>
                  <enclosure url="https://example.org/b.jpg" length="1" type="image/jpeg" />
                  <dc:creator>Bo Muster</dc:creator>
                </item>
                <item>
                  <title>Im Text</title>
                  <description><![CDATA[<p><img alt="x" src="https://example.org/c.png?a=1&amp;b=2"> Text</p>]]></description>
                </item>
              </channel>
            </rss>"#;
        let (title, found) = images(xml).unwrap();
        assert_eq!(title, "Galerie");
        assert_eq!(found.len(), 3);
        assert_eq!(
            found[0].urls,
            ["https://example.org/a/base", "https://example.org/a/max", "https://example.org/a/small"]
        );
        assert_eq!(found[0].credit, "Ada Beispiel");
        assert_eq!(found[1].urls, ["https://example.org/b.jpg"]);
        assert_eq!(found[1].credit, "Bo Muster");
        assert_eq!(found[2].urls, ["https://example.org/c.png?a=1&b=2"]);
        assert!(images("<html/>").is_err());
    }

    #[test]
    fn decodes_latin1() {
        assert_eq!(decode(&[b'M', 0xFC, b'l', b'l']), "Müll");
        assert_eq!(decode("Müll".as_bytes()), "Müll");
    }

    #[test]
    fn shortens_long_text() {
        let text = clean(&"wort ".repeat(100), 20);
        assert!(text.chars().count() <= 20);
        assert!(text.ends_with('…'));
    }
}
