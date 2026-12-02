//! Hintergrundbild eines Displays: ein eigenes Foto, ein Bild des Tages (Bing, Wikimedia
//! Commons), täglich ein Bild zu einem Suchbegriff (Unsplash, Flickr, Europeana) oder
//! täglich ein Bild aus einem RSS- oder Atom-Feed.
//! Der Server lädt die Bilder und liefert sie selbst aus; der Browser des Displays spricht
//! nicht mit einem Drittanbieter. Die Ausnahme ist Unsplash: Dessen Richtlinien verlangen,
//! dass das Bild direkt von dort geladen wird.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{Datelike, Utc};
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::broker::Event;
use crate::error::{AppError, AppResult};
use crate::models::{Display, Theme};
use crate::widgets::{feed, read_limited};
use crate::{db, media, AppState};

pub const SOURCES: &[&str] = &["none", "upload", "bing", "wikimedia", "unsplash", "flickr", "europeana", "feed", "chromecast"];
/// Quelle „Chromecast-Archiv“: die Hintergrundbilder von Chromecast, gesammelt auf luke.lol.
pub const CHROMECAST: &str = "chromecast";
const CHROMECAST_FEED: &str = "https://luke.lol/chromecast_rss.php";
/// Quelle „Bild-Feed“: täglich ein Bild aus einem RSS- oder Atom-Feed, dessen Adresse der Nutzer einträgt.
pub const FEED: &str = "feed";
/// Quellen, die von sich aus täglich ein neues Bild anbieten.
const DAILY: &[&str] = &["bing", "wikimedia"];
/// Quellen, die zu einem Suchbegriff liefern und einen eigenen API-Schlüssel brauchen.
pub const SEARCH: &[&str] = &["unsplash", "flickr", "europeana"];
/// Gilt, solange ein Display keinen Suchbegriff nennt.
const DEFAULT_QUERY: &str = "landscape";
pub const MAX_QUERY_CHARS: usize = 80;
const CHECK_EVERY: Duration = Duration::from_secs(3600);
const META_BYTES: usize = 4 * 1024 * 1024;
/// So viele Treffer einer Suche werden höchstens durchprobiert, bis sich einer laden lässt.
const MAX_TRIES: usize = 8;
const UNSPLASH_IMAGES: &str = "images.unsplash.com";
/// Lizenzen, nach denen bei Flickr gesucht wird: frei verwendbar, auch bearbeitet.
const FLICKR_LICENSES: &[(&str, &str)] = &[
    ("4", "CC BY 2.0"),
    ("5", "CC BY-SA 2.0"),
    ("7", "No known copyright restrictions"),
    ("8", "U.S. Government Work"),
    ("9", "CC0"),
    ("10", "Public Domain"),
    ("11", "CC BY 4.0"),
    ("12", "CC BY-SA 4.0"),
];

/// Name der Einstellung, unter der der API-Schlüssel einer Suchquelle liegt.
pub fn key_setting(source: &str) -> String {
    format!("{source}_key")
}

fn label(source: &str) -> &str {
    match source {
        "unsplash" => "Unsplash",
        "flickr" => "Flickr",
        "europeana" => "Europeana",
        "bing" => "Bing",
        "wikimedia" => "Wikimedia Commons",
        "feed" => "Bild-Feed",
        "chromecast" => "Chromecast-Archiv",
        other => other,
    }
}

/// Bringt einen Suchbegriff in die Form, in der er gespeichert wird.
pub fn clean_query(raw: &str) -> String {
    let joined = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(MAX_QUERY_CHARS).collect()
}

/// Woher ein Display sein Bild bezieht: die Quelle und, bei Suchquellen, der Suchbegriff.
/// Displays mit demselben Bezug teilen sich ein Bild.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Slot {
    source: String,
    query: String,
}

impl Slot {
    fn of(theme: &Theme) -> Option<Slot> {
        let source = theme.bg_source.as_str();
        if DAILY.contains(&source) || source == CHROMECAST {
            Some(Slot { source: source.into(), query: String::new() })
        } else if SEARCH.contains(&source) {
            let query = clean_query(&theme.bg_query).to_lowercase();
            Some(Slot { source: source.into(), query: if query.is_empty() { DEFAULT_QUERY.into() } else { query } })
        } else if source == FEED {
            // Die Adresse des Feeds ist der Bezug; Displays mit demselben Feed teilen sich das Bild.
            let url = theme.bg_feed.trim();
            (!url.is_empty()).then(|| Slot { source: source.into(), query: url.into() })
        } else {
            None
        }
    }

    /// Quellen, die bei jeder Anfrage etwas anderes liefern und deshalb nur einmal am Tag gefragt werden.
    fn searched(&self) -> bool {
        SEARCH.contains(&self.source.as_str()) || self.source == FEED || self.source == CHROMECAST
    }

    /// Name der Einstellung, unter der das aktuelle Bild dieses Bezugs vermerkt ist.
    fn setting(&self) -> String {
        if self.query.is_empty() {
            format!("background_{}", self.source)
        } else {
            format!("background_{}:{}", self.source, self.query)
        }
    }
}

/// Was eine Quelle anbietet: woran man das Bild wiedererkennt, wo es liegt
/// und wie der Bildnachweis lautet.
struct Offer {
    key: String,
    urls: Vec<String>,
    credit: String,
    /// Das Display lädt das Bild selbst von der Quelle, statt dass der Server es ablegt.
    hotlink: bool,
}

fn credit_line(parts: &[&str]) -> String {
    parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

async fn get_json(request: reqwest::RequestBuilder) -> Result<Value> {
    let bytes = read_limited(request.header("Accept", "application/json"), META_BYTES).await?;
    serde_json::from_slice(&bytes).context("Die Quelle antwortet nicht mit JSON")
}

/// Wie `get_json`, nennt aber die Quelle und erkennt einen abgelehnten API-Schlüssel.
async fn search_json(request: reqwest::RequestBuilder, name: &str) -> Result<Value> {
    get_json(request).await.map_err(|e| {
        let text = e.to_string();
        if text.contains("HTTP 401") || text.contains("HTTP 403") {
            anyhow!("{name} lehnt den API-Schlüssel ab")
        } else {
            e.context(name.to_string())
        }
    })
}

fn bing_offer(body: &Value) -> Result<Offer> {
    let image = &body["images"][0];
    let base = image["urlbase"].as_str().context("Bing nennt kein Bild")?;
    if !base.starts_with('/') {
        bail!("Bing nennt eine unerwartete Bildadresse");
    }
    let mut urls = vec![format!("https://www.bing.com{base}_UHD.jpg")];
    // Nicht jedes Bild gibt es in 4K; dann die Standardgröße nehmen.
    if let Some(path) = image["url"].as_str().filter(|path| path.starts_with('/')) {
        urls.push(format!("https://www.bing.com{path}"));
    }
    Ok(Offer {
        key: format!("{}{base}", image["startdate"].as_str().unwrap_or("")),
        urls,
        credit: image["copyright"].as_str().unwrap_or("Bing").trim().to_string(),
        hotlink: false,
    })
}

fn wikimedia_offer(body: &Value) -> Result<Offer> {
    let image = &body["image"];
    let title = image["title"].as_str().context("Wikimedia Commons nennt heute kein Bild")?;
    let original = image["image"]["source"].as_str().context("Wikimedia Commons nennt keine Bildadresse")?;
    let mut urls = Vec::new();
    // Die Vorschau-Adresse enthält die Breite („/960px-…“); 1920 px reichen für ein Display.
    if image["image"]["width"].as_i64().unwrap_or(0) >= 1920 {
        if let Some(thumb) = image["thumbnail"]["source"].as_str() {
            if let Some(start) = thumb.rfind('/').map(|i| i + 1) {
                let name = &thumb[start..];
                if let Some(end) = name.find("px-").filter(|&end| name[..end].bytes().all(|b| b.is_ascii_digit())) {
                    urls.push(format!("{}1920{}", &thumb[..start], &name[end..]));
                }
            }
        }
    }
    urls.push(original.to_string());
    let artist = image["artist"]["text"].as_str().unwrap_or("");
    let license = image["license"]["type"].as_str().unwrap_or("");
    Ok(Offer {
        key: title.to_string(),
        urls,
        credit: credit_line(&[artist, license, "Wikimedia Commons"]),
        hotlink: false,
    })
}

fn is_unsplash_image(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| url.scheme() == "https" && url.host_str() == Some(UNSPLASH_IMAGES))
}

/// Das Zufallsbild von Unsplash und die Adresse, über die Unsplash die Verwendung zählt.
fn unsplash_offer(body: &Value) -> Result<(Offer, Option<String>)> {
    let raw = body["urls"]["raw"].as_str().context("Unsplash findet zu diesem Suchbegriff kein Bild")?;
    if !is_unsplash_image(raw) {
        bail!("Unsplash nennt eine unerwartete Bildadresse");
    }
    let mut url = reqwest::Url::parse(raw).context("Unsplash nennt eine unerwartete Bildadresse")?;
    // Die Angaben von Unsplash in der Adresse bleiben erhalten; die Größe kommt dazu.
    url.query_pairs_mut()
        .append_pair("w", "2560")
        .append_pair("fit", "max")
        .append_pair("q", "80")
        .append_pair("fm", "jpg");
    let counter = body["links"]["download_location"]
        .as_str()
        .filter(|link| link.starts_with("https://api.unsplash.com/"))
        .map(str::to_string);
    let offer = Offer {
        key: String::new(),
        urls: vec![url.into()],
        credit: credit_line(&[body["user"]["name"].as_str().unwrap_or(""), "Unsplash"]),
        hotlink: true,
    };
    Ok((offer, counter))
}

fn is_flickr_image(url: &str) -> bool {
    reqwest::Url::parse(url)
        .is_ok_and(|url| url.scheme() == "https" && url.host_str().is_some_and(|host| host.ends_with(".staticflickr.com")))
}

/// Flickr schreibt Maße mal als Zahl, mal als Text.
fn dimension(value: &Value) -> i64 {
    value.as_i64().or_else(|| value.as_str().and_then(|text| text.parse().ok())).unwrap_or(0)
}

/// Die Treffer einer Flickr-Suche im Querformat; `seed` bestimmt, welcher zuerst an der Reihe ist.
fn flickr_offers(body: &Value, seed: usize) -> Result<Vec<Offer>> {
    if body["stat"] != "ok" {
        bail!("Flickr meldet: {}", body["message"].as_str().unwrap_or("unbekannter Fehler"));
    }
    let mut offers = Vec::new();
    for photo in body["photos"]["photo"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        // Von groß nach klein; das Original kommt nach den festen Größen, weil es riesig sein kann.
        let urls: Vec<String> = ["k", "h", "o", "l"]
            .iter()
            .filter_map(|size| {
                let url = photo[format!("url_{size}")].as_str()?;
                let width = dimension(&photo[format!("width_{size}")]);
                let height = dimension(&photo[format!("height_{size}")]);
                (width >= 1024 && width > height && is_flickr_image(url)).then(|| url.to_string())
            })
            .collect();
        if urls.is_empty() {
            continue;
        }
        let license = photo["license"].as_str().map(str::to_string).or_else(|| photo["license"].as_i64().map(|id| id.to_string()));
        let license = FLICKR_LICENSES
            .iter()
            .find(|(id, _)| Some(*id) == license.as_deref())
            .map(|(_, name)| *name)
            .unwrap_or("");
        offers.push(Offer {
            key: String::new(),
            urls,
            credit: credit_line(&[photo["ownername"].as_str().unwrap_or(""), license, "Flickr"]),
            hotlink: false,
        });
    }
    if offers.is_empty() {
        bail!("Flickr findet zu diesem Suchbegriff kein passendes Bild");
    }
    let start = seed % offers.len();
    offers.rotate_left(start);
    Ok(offers)
}

/// Europeana verweist auf die Server der Museen und Archive. Der Server folgt nur
/// Adressen mit einem öffentlichen Rechnernamen, nie einer in das eigene Netz.
fn is_public_address(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    // `domain()` ist leer, wenn der Rechner als IP-Adresse angegeben ist.
    url.domain().is_some_and(|host| {
        let host = host.to_ascii_lowercase();
        host.contains('.') && ![".local", ".lan", ".internal", ".home.arpa", ".localhost"].iter().any(|end| host.ends_with(end))
    })
}

/// Kurzname einer Lizenz aus ihrer Adresse, z. B. „CC BY-SA 4.0“.
fn rights_label(url: &str) -> String {
    let url = url.to_ascii_lowercase();
    if url.contains("publicdomain/mark") {
        return "Public Domain".into();
    }
    if url.contains("publicdomain/zero") {
        return "CC0".into();
    }
    match url.split_once("creativecommons.org/licenses/") {
        Some((_, rest)) => {
            let mut parts = rest.split('/').filter(|part| !part.is_empty());
            let kind = parts.next().unwrap_or("").to_ascii_uppercase();
            let version = parts.next().unwrap_or("");
            format!("CC {kind} {version}").trim().to_string()
        }
        None => String::new(),
    }
}

fn europeana_offers(body: &Value) -> Result<Vec<Offer>> {
    if body["success"] == false {
        bail!("Europeana meldet: {}", body["error"].as_str().unwrap_or("unbekannter Fehler"));
    }
    let first = |value: &Value| value[0].as_str().unwrap_or("").trim().to_string();
    let offers: Vec<Offer> = body["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|item| {
            let url = first(&item["edmIsShownBy"]);
            if !is_public_address(&url) {
                return None;
            }
            // Statt eines Namens steht beim Urheber manchmal nur ein Verweis.
            let creator = Some(first(&item["dcCreator"])).filter(|name| !name.starts_with("http")).unwrap_or_default();
            let creator: String = creator.chars().take(60).collect();
            let provider: String = first(&item["dataProvider"]).chars().take(60).collect();
            let rights = rights_label(&first(&item["rights"]));
            Some(Offer {
                key: String::new(),
                urls: vec![url],
                credit: credit_line(&[&creator, &provider, &rights, "Europeana"]),
                hotlink: false,
            })
        })
        .collect();
    if offers.is_empty() {
        bail!("Europeana findet zu diesem Suchbegriff kein passendes Bild");
    }
    Ok(offers)
}

/// Bilder eines RSS- oder Atom-Feeds als Angebote, beginnend bei einem täglich wechselnden.
/// Adressen im eigenen Netz gelten nur, wenn auch der Feed dort liegt: Sein Inhalt stammt
/// von einem Dritten und soll den Server nicht auf interne Dienste zugreifen lassen.
fn feed_offers(xml: &str, feed_url: &str, seed: usize, today: &str) -> Result<Vec<Offer>> {
    let base = reqwest::Url::parse(feed_url).map_err(|_| anyhow!("Die Adresse des Bild-Feeds ist ungültig"))?;
    let (title, images) = feed::images(xml)?;
    let allowed = |url: &reqwest::Url| {
        matches!(url.scheme(), "http" | "https") && (url.host_str() == base.host_str() || is_public_address(url.as_str()))
    };
    let mut found: Vec<Offer> = images
        .into_iter()
        .filter_map(|image| {
            let urls: Vec<String> = image
                .urls
                .iter()
                .filter_map(|url| base.join(url).ok())
                .filter(|url| allowed(url))
                .map(String::from)
                .collect();
            (!urls.is_empty()).then(|| Offer {
                key: today.to_string(),
                urls,
                credit: credit_line(&[&image.credit, &title]),
                hotlink: false,
            })
        })
        .collect();
    if found.is_empty() {
        bail!("Der Feed enthält keine Bilder");
    }
    let start = seed % found.len();
    found.rotate_left(start);
    Ok(found)
}

async fn api_key(pool: &SqlitePool, source: &str) -> Result<String> {
    db::get_setting(pool, &key_setting(source))
        .await?
        .filter(|key| !key.is_empty())
        .ok_or_else(|| anyhow!("Für {} fehlt der API-Schlüssel. Er wird unter „Einstellungen“ eingetragen.", label(source)))
}

/// Fragt eine Quelle, was sie für diesen Bezug anbietet; der beste Treffer steht vorn.
async fn offers(state: &AppState, slot: &Slot, today: &str) -> Result<Vec<Offer>> {
    let http = state.broker.http();
    let now = Utc::now();
    let source = slot.source.as_str();
    match source {
        "bing" => {
            let url = "https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=1&mkt=de-DE";
            return Ok(vec![bing_offer(&get_json(http.get(url)).await?)?]);
        }
        "wikimedia" => {
            let url = format!("https://api.wikimedia.org/feed/v1/wikipedia/de/featured/{}", now.format("%Y/%m/%d"));
            return Ok(vec![wikimedia_offer(&get_json(http.get(url)).await?)?]);
        }
        _ => {}
    }

    // Jeden Tag ein anderer Treffer, aber innerhalb eines Tages immer derselbe.
    let seed = now.date_naive().num_days_from_ce().unsigned_abs() as usize;
    if source == FEED || source == CHROMECAST {
        let url = if source == CHROMECAST { CHROMECAST_FEED } else { slot.query.as_str() };
        let bytes = read_limited(http.get(url), META_BYTES).await?;
        return feed_offers(&feed::decode(&bytes), url, seed, today);
    }
    let key = api_key(&state.pool, source).await?;
    let mut found = match source {
        "unsplash" => {
            let auth = format!("Client-ID {key}");
            let request = http
                .get("https://api.unsplash.com/photos/random")
                .query(&[("query", slot.query.as_str()), ("orientation", "landscape"), ("content_filter", "high")])
                .header("Authorization", &auth)
                .header("Accept-Version", "v1");
            let (offer, counter) = unsplash_offer(&search_json(request, "Unsplash").await?)?;
            if let Some(counter) = counter {
                // Unsplash verlangt diese Meldung, wenn ein Bild als Hintergrund verwendet wird.
                let _ = http.get(counter).header("Authorization", &auth).send().await;
            }
            vec![offer]
        }
        "flickr" => {
            let licenses = FLICKR_LICENSES.iter().map(|(id, _)| *id).collect::<Vec<_>>().join(",");
            let request = http.get("https://www.flickr.com/services/rest/").query(&[
                ("method", "flickr.photos.search"),
                ("api_key", key.as_str()),
                ("text", slot.query.as_str()),
                ("license", licenses.as_str()),
                ("sort", "interestingness-desc"),
                ("content_types", "0"),
                ("media", "photos"),
                ("safe_search", "1"),
                ("extras", "url_k,url_h,url_l,url_o,owner_name,license"),
                ("per_page", "100"),
                ("format", "json"),
                ("nojsoncallback", "1"),
            ]);
            flickr_offers(&search_json(request, "Flickr").await?, seed)?
        }
        "europeana" => {
            let sort = format!("random_{seed} asc");
            let request = http
                .get("https://api.europeana.eu/record/v2/search.json")
                .query(&[
                    ("query", slot.query.as_str()),
                    ("qf", "TYPE:IMAGE"),
                    ("qf", "IMAGE_SIZE:extra_large"),
                    ("qf", "IMAGE_ASPECTRATIO:landscape"),
                    ("reusability", "open"),
                    ("media", "true"),
                    ("thumbnail", "true"),
                    ("sort", sort.as_str()),
                    ("profile", "minimal"),
                    ("rows", "30"),
                ])
                .header("X-Api-Key", &key);
            europeana_offers(&search_json(request, "Europeana").await?)?
        }
        other => bail!("Unbekannte Bildquelle „{other}“"),
    };
    for offer in &mut found {
        offer.key = today.to_string();
    }
    Ok(found)
}

async fn stored(pool: &SqlitePool, setting: &str) -> Option<Value> {
    let text = db::get_setting(pool, setting).await.ok().flatten()?;
    serde_json::from_str::<Value>(&text).ok()
}

/// Ob ein vermerktes Bild noch gezeigt werden kann.
async fn usable(state: &AppState, entry: &Value) -> bool {
    if entry["url"].as_str().is_some_and(is_unsplash_image) {
        return true;
    }
    let name = entry["name"].as_str().unwrap_or("");
    media::is_media_name(name) && tokio::fs::try_exists(state.media_dir.join(name)).await.unwrap_or(false)
}

/// Lädt ein Bild von der ersten Adresse, die eines liefert, und legt es im Medienordner ab.
async fn download(state: &AppState, urls: &[String]) -> Result<String> {
    let mut last_error = anyhow!("Die Quelle nennt keine Bildadresse");
    for url in urls {
        let bytes = match read_limited(state.broker.http().get(url), media::MAX_PHOTO_BYTES).await {
            Ok(bytes) => bytes,
            Err(e) => {
                last_error = e;
                continue;
            }
        };
        // Manche Bilder sind Grafiken, Videos oder Dokumente; nur echte Bilder werden übernommen.
        let Some(ext) = media::sniff(&bytes) else {
            last_error = anyhow!("Die Quelle liefert kein unterstütztes Bildformat");
            continue;
        };
        let name = media::new_name(ext);
        media::store(&state.media_dir, &name, &bytes)
            .await
            .context("Bild konnte nicht gespeichert werden")?;
        return Ok(name);
    }
    Err(last_error)
}

/// Holt das aktuelle Bild eines Bezugs, falls es noch nicht vorliegt. `true`, wenn es neu ist.
async fn update_slot(state: &AppState, slot: &Slot) -> Result<bool> {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let setting = slot.setting();
    let known = stored(&state.pool, &setting).await;
    let current = match &known {
        Some(entry) if usable(state, entry).await => entry["key"].as_str().map(str::to_string),
        _ => None,
    };
    // Suchquellen liefern bei jeder Anfrage etwas anderes: Einmal am Tag fragen genügt.
    if slot.searched() && current.as_deref() == Some(today.as_str()) {
        return Ok(false);
    }

    let mut last_error = anyhow!("Die Quelle nennt kein Bild");
    for offer in offers(state, slot, &today).await?.into_iter().take(MAX_TRIES) {
        if current.as_deref() == Some(offer.key.as_str()) {
            return Ok(false);
        }
        let entry = if offer.hotlink {
            let Some(url) = offer.urls.first() else { continue };
            json!({ "key": offer.key, "url": url, "credit": offer.credit })
        } else {
            match download(state, &offer.urls).await {
                Ok(name) => json!({ "key": offer.key, "name": name, "credit": offer.credit }),
                Err(e) => {
                    last_error = e;
                    continue;
                }
            }
        };
        db::set_setting(&state.pool, &setting, &entry.to_string()).await?;
        return Ok(true);
    }
    Err(last_error.context(label(&slot.source).to_string()))
}

/// Prüft vor dem Speichern eines Displays, ob seine Suchquelle ein Bild liefert, und holt
/// es gleich. So erscheint ein fehlender Schlüssel oder ein Suchbegriff ohne Treffer
/// als Meldung in der Verwaltung statt nur im Protokoll.
pub async fn ensure(state: &AppState, theme: &Theme) -> std::result::Result<(), String> {
    let Some(slot) = Slot::of(theme).filter(Slot::searched) else {
        return Ok(());
    };
    match update_slot(state, &slot).await {
        Ok(_) => Ok(()),
        Err(e) => {
            // Mit einem Bild von gestern bleibt das Display brauchbar; der nächste Versuch folgt.
            match stored(&state.pool, &slot.setting()).await {
                Some(entry) if usable(state, &entry).await => Ok(()),
                _ => Err(format!("{e:#}")),
            }
        }
    }
}

/// Aktualisiert alle Bilder, die mindestens ein Display verwendet, und meldet
/// neue Bilder an die betroffenen Displays.
pub async fn refresh(state: &AppState) {
    let displays = match db::list_displays(&state.pool).await {
        Ok(displays) => displays,
        Err(e) => return tracing::warn!(error = %e, "Hintergrundbilder konnten nicht geprüft werden"),
    };
    let mut slots: Vec<Slot> = Vec::new();
    for slot in displays.iter().filter_map(|display| Slot::of(&display.theme)) {
        if !slots.contains(&slot) {
            slots.push(slot);
        }
    }
    let mut changed = false;
    for slot in &slots {
        match update_slot(state, slot).await {
            Ok(true) => {
                changed = true;
                for display in displays.iter().filter(|display| Slot::of(&display.theme).as_ref() == Some(slot)) {
                    state.broker.publish(Event::Layout { display_id: display.id });
                }
            }
            Ok(false) => {}
            // Das bisherige Bild bleibt stehen; der nächste Versuch folgt in einer Stunde.
            Err(e) => tracing::warn!(
                source = slot.source,
                query = slot.query,
                error = %format!("{e:#}"),
                "Hintergrundbild konnte nicht geladen werden"
            ),
        }
    }
    // Vermerke zu Suchbegriffen, die kein Display mehr verwendet, entfernen.
    for key in db::setting_keys(&state.pool, "background_").await.unwrap_or_default() {
        if key.contains(':') && !slots.iter().any(|slot| slot.setting() == key) {
            changed |= db::delete_setting(&state.pool, &key).await.is_ok();
        }
    }
    if changed {
        media::collect_garbage(state).await;
    }
}

/// Prüft stündlich, ob es ein neues Bild gibt.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        loop {
            refresh(&state).await;
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Das Hintergrundbild eines Displays für dessen Zustand: Adresse und Bildnachweis.
pub async fn current(pool: &SqlitePool, theme: &Theme) -> Option<Value> {
    if theme.bg_source == "upload" {
        let name = &theme.bg_image;
        return media::is_media_name(name).then(|| json!({ "url": format!("/media/{name}"), "credit": "" }));
    }
    let entry = stored(pool, &Slot::of(theme)?.setting()).await?;
    let credit = entry["credit"].as_str().unwrap_or("");
    if let Some(url) = entry["url"].as_str().filter(|url| is_unsplash_image(url)) {
        return Some(json!({ "url": url, "credit": credit }));
    }
    let name = entry["name"].as_str()?;
    media::is_media_name(name).then(|| json!({ "url": format!("/media/{name}"), "credit": credit }))
}

/// Dateien, die als Hintergrund dienen und beim Aufräumen bleiben müssen.
pub async fn used_names(pool: &SqlitePool) -> Vec<String> {
    let displays = db::list_displays(pool).await.unwrap_or_default();
    let mut names: Vec<String> = displays
        .iter()
        .map(|display| display.theme.bg_image.clone())
        .filter(|name| !name.is_empty())
        .collect();
    for slot in displays.iter().filter_map(|display| Slot::of(&display.theme)) {
        if let Some(name) = stored(pool, &slot.setting()).await.and_then(|entry| entry["name"].as_str().map(str::to_string)) {
            names.push(name);
        }
    }
    names
}

/// `POST /api/displays/{id}/background` – der Anfragekörper ist das eigene Foto.
pub async fn upload(State(state): State<AppState>, Path(id): Path<i64>, body: Bytes) -> AppResult<Json<Display>> {
    let ext = media::sniff(&body).ok_or_else(|| {
        AppError::BadRequest("Kein unterstütztes Bildformat. Möglich sind JPEG, PNG, WebP, GIF und AVIF.".into())
    })?;
    let display = db::get_display(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Display nicht gefunden".into()))?;

    let name = media::new_name(ext);
    media::store(&state.media_dir, &name, &body)
        .await
        .map_err(|e| AppError::Internal(anyhow!("Foto konnte nicht gespeichert werden: {e}")))?;

    let previous = display.theme.bg_image.clone();
    let theme = Theme { bg_source: "upload".into(), bg_image: name, ..display.theme };
    db::update_display(&state.pool, id, &display.slug, &display.name, &theme).await?;
    if media::is_media_name(&previous) {
        // Das abgelöste Foto braucht niemand mehr.
        let _ = tokio::fs::remove_file(state.media_dir.join(&previous)).await;
    }
    state.broker.publish(Event::Layout { display_id: id });
    let saved = db::get_display(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Display nicht gefunden".into()))?;
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bing_offer_prefers_the_large_image() {
        let body = json!({ "images": [{
            "startdate": "20261130",
            "url": "/th?id=OHR.Beispiel_DE-DE1_1920x1080.jpg&pid=hp",
            "urlbase": "/th?id=OHR.Beispiel_DE-DE1",
            "copyright": " Kaiserpinguine (© Fotograf) "
        }]});
        let offer = bing_offer(&body).unwrap();
        assert_eq!(offer.key, "20261130/th?id=OHR.Beispiel_DE-DE1");
        assert_eq!(offer.urls, vec![
            "https://www.bing.com/th?id=OHR.Beispiel_DE-DE1_UHD.jpg",
            "https://www.bing.com/th?id=OHR.Beispiel_DE-DE1_1920x1080.jpg&pid=hp",
        ]);
        assert_eq!(offer.credit, "Kaiserpinguine (© Fotograf)");
        assert!(bing_offer(&json!({ "images": [] })).is_err());
        // Eine fremde Adresse im Feld darf nicht zu einem Abruf bei einem anderen Rechner führen.
        assert!(bing_offer(&json!({ "images": [{ "urlbase": "https://example.org/x" }] })).is_err());
    }

    #[test]
    fn wikimedia_offer_asks_for_a_display_sized_image() {
        let body = json!({ "image": {
            "title": "File:See.jpg",
            "thumbnail": { "source": "https://thumb.wikimedia.org/wikipedia/commons/thumb/b/b3/See.jpg/960px-See.jpg?utm=1" },
            "image": { "source": "https://upload.wikimedia.org/wikipedia/commons/b/b3/See.jpg", "width": 5457 },
            "artist": { "text": "Diego Delso" },
            "license": { "type": "CC BY-SA 4.0" }
        }});
        let offer = wikimedia_offer(&body).unwrap();
        assert_eq!(offer.key, "File:See.jpg");
        assert_eq!(offer.urls, vec![
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/b/b3/See.jpg/1920px-See.jpg?utm=1",
            "https://upload.wikimedia.org/wikipedia/commons/b/b3/See.jpg",
        ]);
        assert_eq!(offer.credit, "Diego Delso · CC BY-SA 4.0 · Wikimedia Commons");

        // Kleine Bilder werden nicht hochgerechnet: nur das Original.
        let small = json!({ "image": {
            "title": "File:Klein.png",
            "thumbnail": { "source": "https://thumb.wikimedia.org/x/640px-Klein.png" },
            "image": { "source": "https://upload.wikimedia.org/x/Klein.png", "width": 800 }
        }});
        let offer = wikimedia_offer(&small).unwrap();
        assert_eq!(offer.urls, vec!["https://upload.wikimedia.org/x/Klein.png"]);
        assert_eq!(offer.credit, "Wikimedia Commons");
        assert!(wikimedia_offer(&json!({})).is_err());
    }

    #[test]
    fn unsplash_offer_keeps_the_address_at_unsplash() {
        let body = json!({
            "urls": { "raw": "https://images.unsplash.com/photo-1?ixid=abc" },
            "links": { "download_location": "https://api.unsplash.com/photos/x/download?ixid=abc" },
            "user": { "name": " Ada Beispiel " }
        });
        let (offer, counter) = unsplash_offer(&body).unwrap();
        assert!(offer.hotlink);
        assert_eq!(offer.urls, vec!["https://images.unsplash.com/photo-1?ixid=abc&w=2560&fit=max&q=80&fm=jpg"]);
        assert_eq!(offer.credit, "Ada Beispiel · Unsplash");
        assert_eq!(counter.as_deref(), Some("https://api.unsplash.com/photos/x/download?ixid=abc"));

        // Fremde Adressen werden weder ans Display gegeben noch vom Server aufgerufen.
        let foreign = json!({
            "urls": { "raw": "https://example.org/photo.jpg" },
            "links": { "download_location": "https://example.org/zaehler" }
        });
        assert!(unsplash_offer(&foreign).is_err());
        let odd_counter = json!({
            "urls": { "raw": "https://images.unsplash.com/photo-2" },
            "links": { "download_location": "https://example.org/zaehler" }
        });
        assert_eq!(unsplash_offer(&odd_counter).unwrap().1, None);
        assert!(unsplash_offer(&json!({})).is_err());
    }

    #[test]
    fn flickr_offers_take_landscape_photos_from_flickr() {
        let body = json!({ "stat": "ok", "photos": { "photo": [
            { "ownername": "Hoch", "license": "4",
              "url_l": "https://live.staticflickr.com/1/hoch_b.jpg", "width_l": "683", "height_l": "1024" },
            { "ownername": "Quer", "license": "11",
              "url_k": "https://live.staticflickr.com/1/quer_k.jpg", "width_k": "2048", "height_k": 1365,
              "url_l": "https://live.staticflickr.com/1/quer_b.jpg", "width_l": 1024, "height_l": 683 },
            { "ownername": "Fremd", "license": "9",
              "url_l": "https://example.org/fremd.jpg", "width_l": 1024, "height_l": 683 },
            { "ownername": "Zwei", "license": 9,
              "url_o": "https://live.staticflickr.com/1/zwei_o.jpg", "width_o": 4000, "height_o": 3000 }
        ]}});
        let offers = flickr_offers(&body, 0).unwrap();
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].urls, vec![
            "https://live.staticflickr.com/1/quer_k.jpg",
            "https://live.staticflickr.com/1/quer_b.jpg",
        ]);
        assert_eq!(offers[0].credit, "Quer · CC BY 4.0 · Flickr");
        assert_eq!(offers[1].credit, "Zwei · CC0 · Flickr");
        // Der Startwert wählt, welcher Treffer zuerst versucht wird.
        assert_eq!(flickr_offers(&body, 1).unwrap()[0].credit, "Zwei · CC0 · Flickr");

        let failed = json!({ "stat": "fail", "code": 100, "message": "Invalid API Key" });
        assert_eq!(flickr_offers(&failed, 0).err().unwrap().to_string(), "Flickr meldet: Invalid API Key");
        assert!(flickr_offers(&json!({ "stat": "ok", "photos": { "photo": [] } }), 0).is_err());
    }

    #[test]
    fn europeana_offers_skip_addresses_inside_the_network() {
        let body = json!({ "success": true, "items": [
            { "edmIsShownBy": ["http://192.168.1.10/bild.jpg"], "dataProvider": ["Intern"] },
            { "edmIsShownBy": ["http://router.local/bild.jpg"] },
            { "edmIsShownBy": ["file:///etc/passwd"] },
            { "edmIsShownBy": ["https://www.rijksmuseum.example/full.jpg"],
              "dcCreator": ["http://data.europeana.eu/agent/1"],
              "dataProvider": ["Rijksmuseum"],
              "rights": ["http://creativecommons.org/publicdomain/mark/1.0/"] },
            { "edmIsShownBy": ["https://museum.example/b.jpg"],
              "dcCreator": ["Ada Beispiel"],
              "rights": ["http://creativecommons.org/licenses/by-sa/4.0/"] }
        ]});
        let offers = europeana_offers(&body).unwrap();
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].urls, vec!["https://www.rijksmuseum.example/full.jpg"]);
        assert_eq!(offers[0].credit, "Rijksmuseum · Public Domain · Europeana");
        assert_eq!(offers[1].credit, "Ada Beispiel · CC BY-SA 4.0 · Europeana");
        assert!(europeana_offers(&json!({ "success": false, "error": "Invalid API key" })).is_err());
        assert!(europeana_offers(&json!({ "success": true, "items": [] })).is_err());
    }

    #[test]
    fn feed_offers_rotate_daily_and_stay_outside_the_network() {
        let xml = r#"<rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/"><channel><title>Galerie</title>
              <item><media:content url="/bilder/1/base" medium="image" width="1920" /><media:credit>Ada</media:credit></item>
              <item><enclosure url="http://192.168.1.5/kamera.jpg" type="image/jpeg" /></item>
              <item><enclosure url="https://bilder.example.net/2.jpg" type="image/jpeg" /></item>
            </channel></rss>"#;
        let offers = feed_offers(xml, "https://example.org/feed.php", 0, "2026-12-02").unwrap();
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].urls, ["https://example.org/bilder/1/base"]);
        assert_eq!(offers[0].credit, "Ada · Galerie");
        assert_eq!(offers[0].key, "2026-12-02");
        assert!(!offers[0].hotlink);
        assert_eq!(feed_offers(xml, "https://example.org/feed.php", 1, "x").unwrap()[0].urls, ["https://bilder.example.net/2.jpg"]);
        // Liegt der Feed selbst im Netz, darf er auf Bilder desselben Rechners zeigen.
        assert_eq!(feed_offers(xml, "http://192.168.1.5/feed", 0, "x").unwrap().len(), 3);
        assert!(feed_offers("<rss><channel><item><title>x</title></item></channel></rss>", "https://example.org/f", 0, "x").is_err());

        let theme = |url: &str| Theme { bg_source: "feed".into(), bg_feed: url.into(), ..Theme::default() };
        assert_eq!(Slot::of(&theme(" https://example.org/Feed ")).unwrap().setting(), "background_feed:https://example.org/Feed");
        assert!(Slot::of(&theme("")).is_none());
        assert!(Slot::of(&theme("https://example.org/f")).unwrap().searched());

        let archive = Slot::of(&Theme { bg_source: "chromecast".into(), ..Theme::default() }).unwrap();
        assert_eq!(archive.setting(), "background_chromecast");
        assert!(archive.searched());
    }

    #[test]
    fn rights_addresses_become_short_names() {
        assert_eq!(rights_label("http://creativecommons.org/publicdomain/zero/1.0/"), "CC0");
        assert_eq!(rights_label("https://creativecommons.org/licenses/by/4.0/"), "CC BY 4.0");
        assert_eq!(rights_label("http://rightsstatements.org/vocab/InC/1.0/"), "");
    }

    #[test]
    fn displays_with_the_same_search_share_an_image() {
        let theme = |source: &str, query: &str| Theme { bg_source: source.into(), bg_query: query.into(), ..Theme::default() };
        assert_eq!(Slot::of(&theme("none", "berge")), None);
        assert_eq!(Slot::of(&theme("upload", "berge")), None);
        // Tagesbilder kennen keinen Suchbegriff.
        assert_eq!(Slot::of(&theme("bing", "berge")).unwrap().setting(), "background_bing");
        assert_eq!(Slot::of(&theme("flickr", "  Hohe   Berge ")).unwrap().setting(), "background_flickr:hohe berge");
        assert_eq!(Slot::of(&theme("flickr", "hohe berge")), Slot::of(&theme("flickr", "Hohe Berge")));
        assert_eq!(Slot::of(&theme("unsplash", "")).unwrap().setting(), "background_unsplash:landscape");
        assert_eq!(clean_query(&"x".repeat(200)).chars().count(), MAX_QUERY_CHARS);
    }
}
