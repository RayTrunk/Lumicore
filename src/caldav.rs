//! Kleiner CalDAV-Client: findet die Kalender eines Kontos und ruft deren Termine
//! als iCal-Text ab. Damit lassen sich iCloud, Nextcloud, Fastmail und andere
//! Server ohne veröffentlichte Kalender-Adresse anbinden.

use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use reqwest::header::{CONTENT_TYPE, LOCATION};
use reqwest::{Method, StatusCode, Url};

use crate::accounts::CalendarInfo;
use crate::widgets::calendar::MAX_BYTES;

const AUTH_FAILED: &str = "Anmeldung abgelehnt: Benutzername oder Passwort stimmen nicht";
const MAX_REDIRECTS: usize = 5;

const FIND_PRINCIPAL: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;

const FIND_HOME: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>"#;

const FIND_CALENDARS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/">
  <d:prop><d:resourcetype/><d:displayname/><c:supported-calendar-component-set/><a:calendar-color/></d:prop>
</d:propfind>"#;

pub struct Credentials {
    pub url: String,
    pub username: String,
    pub password: String,
}

/// Eigener HTTP-Client ohne automatische Weiterleitungen: reqwest würde aus einem
/// umgeleiteten PROPFIND ein GET machen. Weiterleitungen folgt `dav` selbst.
fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("lumicore/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default()
    })
}

/// Zugangsdaten gehen nur an den angegebenen Server oder an Rechner derselben Domain
/// (iCloud verteilt Konten z. B. auf p42-caldav.icloud.com).
fn same_site(origin: &Url, other: &Url) -> bool {
    if origin.scheme() != other.scheme() {
        return false;
    }
    let (Some(a), Some(b)) = (origin.host_str(), other.host_str()) else {
        return false;
    };
    if a == b {
        return origin.port_or_known_default() == other.port_or_known_default();
    }
    let is_name = |host: &str| host.contains('.') && !host.bytes().all(|c| c.is_ascii_digit() || c == b'.');
    let parent = |host: &str| host.rsplitn(3, '.').take(2).collect::<Vec<_>>().join(".");
    is_name(a) && is_name(b) && !a.contains(':') && !b.contains(':') && parent(a) == parent(b)
}

/// Führt eine WebDAV-Anfrage aus und liefert die endgültige Adresse samt Antworttext.
async fn dav(cred: &Credentials, method: &str, url: &Url, depth: &str, body: &str) -> Result<(Url, String)> {
    let origin = Url::parse(cred.url.trim()).context("Die Server-Adresse ist ungültig")?;
    let mut url = url.clone();
    for _ in 0..=MAX_REDIRECTS {
        if !same_site(&origin, &url) {
            bail!("Der Server verweist auf eine fremde Adresse");
        }
        let method = Method::from_bytes(method.as_bytes()).context("Ungültige Methode")?;
        let mut response = client()
            .request(method, url.clone())
            .basic_auth(&cred.username, Some(&cred.password))
            .header("Depth", depth)
            .header(CONTENT_TYPE, "application/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    anyhow!("Zeitüberschreitung bei der Verbindung")
                } else if e.is_connect() {
                    anyhow!("Server nicht erreichbar")
                } else {
                    anyhow!("Abruf fehlgeschlagen: {}", e.without_url())
                }
            })?;

        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .context("Weiterleitung ohne Ziel")?;
            url = url.join(location).context("Weiterleitung auf eine ungültige Adresse")?;
            continue;
        }
        if status == StatusCode::UNAUTHORIZED {
            bail!(AUTH_FAILED);
        }
        if !status.is_success() {
            bail!("Server antwortet mit HTTP {}", status.as_u16());
        }

        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| anyhow!("Abruf abgebrochen: {}", e.without_url()))? {
            if bytes.len() + chunk.len() > MAX_BYTES {
                bail!("Antwort ist größer als {} MB", MAX_BYTES / (1024 * 1024));
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok((url, String::from_utf8_lossy(&bytes).into_owned()));
    }
    bail!("Zu viele Weiterleitungen")
}

fn parse(xml: &str) -> Result<roxmltree::Document<'_>> {
    roxmltree::Document::parse(xml).map_err(|_| anyhow!("Die Antwort des Servers ist kein gültiges XML"))
}

/// Text eines Elements; XML-Parser dürfen ihn in mehrere Stücke teilen.
fn text_of(node: roxmltree::Node) -> String {
    node.children().filter_map(|child| child.text()).collect::<String>()
}

fn named<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    name: &'a str,
) -> impl Iterator<Item = roxmltree::Node<'a, 'input>> {
    node.descendants().filter(move |n| n.is_element() && n.tag_name().name() == name)
}

/// Die Adresse aus `<prop><href>…</href></prop>`, aufgelöst gegen die Adresse der Anfrage.
fn href_of(xml: &str, prop: &str, base: &Url) -> Result<Option<Url>> {
    let doc = parse(xml)?;
    let href = named(doc.root(), prop)
        .next()
        .and_then(|node| named(node, "href").next())
        .map(text_of)
        .filter(|href| !href.trim().is_empty());
    Ok(match href {
        Some(href) => Some(base.join(href.trim()).context("Der Server nennt eine ungültige Adresse")?),
        None => None,
    })
}

/// Liest die Kalender aus der Antwort auf die Abfrage des Kalender-Ordners.
fn parse_calendars(xml: &str, base: &Url, component: &str) -> Result<Vec<CalendarInfo>> {
    let doc = parse(xml)?;
    let mut calendars = Vec::new();
    for response in named(doc.root(), "response") {
        let is_calendar = named(response, "resourcetype").any(|rt| named(rt, "calendar").next().is_some());
        if !is_calendar {
            continue;
        }
        // Kalender müssen Termine fassen, Aufgabenlisten Aufgaben. Nennt der Server keine
        // Arten, gilt die Sammlung als Kalender, aber nicht als Aufgabenliste.
        let components: Vec<_> = named(response, "supported-calendar-component-set")
            .flat_map(|set| named(set, "comp"))
            .filter_map(|comp| comp.attribute("name"))
            .collect();
        let supported = components.iter().any(|c| c.eq_ignore_ascii_case(component));
        if !supported && !(components.is_empty() && component == "VEVENT") {
            continue;
        }
        let Some(href) = named(response, "href").next().map(text_of) else {
            continue;
        };
        let Ok(url) = base.join(href.trim()) else {
            continue;
        };
        let name = named(response, "displayname")
            .next()
            .map(text_of)
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| {
                url.path_segments()
                    .and_then(|mut segments| segments.rfind(|s| !s.is_empty()))
                    .unwrap_or("Kalender")
                    .to_string()
            });
        // Apple hängt an die Farbe einen Alpha-Wert an (#RRGGBBAA); der entfällt hier.
        let color = named(response, "calendar-color")
            .next()
            .map(text_of)
            .map(|color| color.trim().chars().take(7).collect::<String>())
            .filter(|color| crate::models::is_hex_color(color));
        calendars.push(CalendarInfo { id: url.to_string(), name, color });
    }
    calendars.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(calendars)
}

/// Findet die Kalender (`VEVENT`) oder Aufgabenlisten (`VTODO`) eines Kontos:
/// erst den Benutzer, dann dessen Kalender-Ordner.
pub async fn discover(cred: &Credentials, component: &str) -> Result<Vec<CalendarInfo>> {
    let start = Url::parse(cred.url.trim()).context("Die Server-Adresse ist ungültig")?;
    let (base, xml) = match dav(cred, "PROPFIND", &start, "0", FIND_PRINCIPAL).await {
        Ok(found) => found,
        Err(first) if first.to_string() == AUTH_FAILED => return Err(first),
        Err(first) => {
            // Viele Server nennen ihren CalDAV-Einstieg nur unter dieser festen Adresse.
            let well_known = start.join("/.well-known/caldav").context("Die Server-Adresse ist ungültig")?;
            match dav(cred, "PROPFIND", &well_known, "0", FIND_PRINCIPAL).await {
                Ok(found) => found,
                Err(second) if second.to_string() == AUTH_FAILED => return Err(second),
                Err(_) => return Err(first),
            }
        }
    };
    let principal = href_of(&xml, "current-user-principal", &base)?.unwrap_or(base);
    let (base, xml) = dav(cred, "PROPFIND", &principal, "0", FIND_HOME).await?;
    let home = href_of(&xml, "calendar-home-set", &base)?.unwrap_or(base);
    let (base, xml) = dav(cred, "PROPFIND", &home, "1", FIND_CALENDARS).await?;
    parse_calendars(&xml, &base, component)
}

/// Sammelt die iCal-Daten aller Termine aus der Antwort auf eine Kalender-Abfrage.
fn extract_calendar_data(xml: &str) -> Result<String> {
    let doc = parse(xml)?;
    Ok(named(doc.root(), "calendar-data").map(text_of).collect::<Vec<_>>().join("\r\n"))
}

/// Ruft die Termine eines Kalenders im Zeitraum ab, als aneinandergereihte iCal-Blöcke.
/// Serien kommen mit ihrer Wiederholungsregel; aufgelöst werden sie vom Kalender-Parser.
pub async fn events_ics(cred: &Credentials, calendar: &str, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<String> {
    let url = Url::parse(calendar).context("Die Adresse des Kalenders ist ungültig")?;
    let stamp = "%Y%m%dT%H%M%SZ";
    let query = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">
    <c:time-range start="{}" end="{}"/>
  </c:comp-filter></c:comp-filter></c:filter>
</c:calendar-query>"#,
        from.format(stamp),
        to.format(stamp)
    );
    let (_, xml) = dav(cred, "REPORT", &url, "1", &query).await?;
    extract_calendar_data(&xml)
}

/// Ruft alle Aufgaben einer Liste als aneinandergereihte iCal-Blöcke ab.
pub async fn todos_ics(cred: &Credentials, list: &str) -> Result<String> {
    let url = Url::parse(list).context("Die Adresse der Liste ist ungültig")?;
    let query = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VTODO"/></c:comp-filter></c:filter>
</c:calendar-query>"#;
    let (_, xml) = dav(cred, "REPORT", &url, "1", query).await?;
    extract_calendar_data(&xml)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn credentials_stay_on_the_same_site() {
        let origin = url("https://caldav.icloud.com/");
        assert!(same_site(&origin, &url("https://caldav.icloud.com/123/principal/")));
        assert!(same_site(&origin, &url("https://p42-caldav.icloud.com/123/calendars/")));
        assert!(!same_site(&origin, &url("https://icloud.com.example.org/")));
        assert!(!same_site(&origin, &url("http://caldav.icloud.com/")));
        assert!(!same_site(&url("http://192.168.1.10:5232/"), &url("http://192.168.1.11:5232/")));
        assert!(!same_site(&url("http://192.168.1.10:5232/"), &url("http://192.168.1.10:8080/")));
        assert!(same_site(&url("http://192.168.1.10:5232/"), &url("http://192.168.1.10:5232/user/")));
    }

    #[test]
    fn principal_and_home_are_resolved_against_the_request() {
        let xml = r#"<multistatus xmlns="DAV:"><response><href>/</href><propstat><prop>
            <current-user-principal><href>/123/principal/</href></current-user-principal>
            </prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>"#;
        let found = href_of(xml, "current-user-principal", &url("https://caldav.icloud.com/")).unwrap();
        assert_eq!(found.unwrap().as_str(), "https://caldav.icloud.com/123/principal/");

        let absolute = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:propstat><d:prop>
            <c:calendar-home-set><d:href>https://p42-caldav.icloud.com:443/123/calendars/</d:href></c:calendar-home-set>
            </d:prop></d:propstat></d:response></d:multistatus>"#;
        let found = href_of(absolute, "calendar-home-set", &url("https://caldav.icloud.com/123/principal/")).unwrap();
        assert_eq!(found.unwrap().as_str(), "https://p42-caldav.icloud.com/123/calendars/");

        assert!(href_of("<multistatus xmlns='DAV:'/>", "calendar-home-set", &url("https://x.example/")).unwrap().is_none());
        assert!(href_of("kein xml", "calendar-home-set", &url("https://x.example/")).is_err());
    }

    #[test]
    fn only_event_calendars_are_listed() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/">
          <d:response><d:href>/123/calendars/</d:href><d:propstat><d:prop>
            <d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
          <d:response><d:href>/123/calendars/home/</d:href><d:propstat><d:prop>
            <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
            <d:displayname>Zuhause</d:displayname>
            <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
            <a:calendar-color>#FF2968FF</a:calendar-color></d:prop></d:propstat></d:response>
          <d:response><d:href>/123/calendars/tasks/</d:href><d:propstat><d:prop>
            <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
            <d:displayname>Erinnerungen</d:displayname>
            <c:supported-calendar-component-set><c:comp name="VTODO"/></c:supported-calendar-component-set>
            </d:prop></d:propstat></d:response>
          <d:response><d:href>/123/calendars/arbeit/</d:href><d:propstat><d:prop>
            <d:resourcetype><d:collection/><c:calendar/></d:resourcetype></d:prop></d:propstat>
            <d:propstat><d:prop><d:displayname/><a:calendar-color/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response>
        </d:multistatus>"#;
        let base = url("https://p42-caldav.icloud.com/123/calendars/");
        let lists = parse_calendars(xml, &base, "VTODO").unwrap();
        assert_eq!(lists.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["Erinnerungen"]);

        let calendars = parse_calendars(xml, &base, "VEVENT").unwrap();
        assert_eq!(calendars.len(), 2);
        assert_eq!(calendars[0].name, "arbeit");
        assert_eq!(calendars[0].color, None);
        assert_eq!(calendars[1].name, "Zuhause");
        assert_eq!(calendars[1].id, "https://p42-caldav.icloud.com/123/calendars/home/");
        assert_eq!(calendars[1].color.as_deref(), Some("#FF2968"));
    }

    #[test]
    fn calendar_data_of_all_events_is_collected() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
          <d:response><d:href>/a.ics</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
SUMMARY:Zahnarzt &amp; Kontrolle
END:VEVENT
END:VCALENDAR</c:calendar-data></d:prop></d:propstat></d:response>
          <d:response><d:href>/b.ics</d:href><d:propstat><d:prop><c:calendar-data><![CDATA[BEGIN:VCALENDAR
END:VCALENDAR]]></c:calendar-data></d:prop></d:propstat></d:response>
        </d:multistatus>"#;
        let ics = extract_calendar_data(xml).unwrap();
        assert_eq!(ics.matches("BEGIN:VCALENDAR").count(), 2);
        assert!(ics.contains("SUMMARY:Zahnarzt & Kontrolle"));
        assert_eq!(extract_calendar_data("<d:multistatus xmlns:d='DAV:'/>").unwrap(), "");
    }
}
