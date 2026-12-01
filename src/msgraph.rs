//! Microsoft 365 / Outlook über Microsoft Graph. Die Anmeldung läuft per Gerätecode:
//! Lumicore zeigt einen Code, der Nutzer bestätigt ihn am Telefon oder Rechner.

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Duration, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use reqwest::Url;
use serde_json::Value;

use crate::accounts::CalendarInfo;
use crate::widgets::calendar::Occurrence;
use crate::widgets::tasks::Task;

const SCOPE: &str = "offline_access User.Read Calendars.Read Tasks.Read";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const PAGE_SIZE: &str = "200";
const MAX_PAGES: usize = 5;

/// Anmeldedienst; für nationale Clouds (z. B. login.microsoftonline.us) überschreibbar.
fn login_base() -> String {
    std::env::var("LUMICORE_MS_LOGIN_URL").unwrap_or_else(|_| "https://login.microsoftonline.com".into())
}

fn graph_base() -> String {
    std::env::var("LUMICORE_MS_GRAPH_URL").unwrap_or_else(|_| "https://graph.microsoft.com/v1.0".into())
}

pub fn is_client_id(value: &str) -> bool {
    value.len() == 36 && value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// `common`, `consumers`, `organizations`, eine Verzeichnis-ID oder ein Domainname.
pub fn is_tenant(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix-Zeit, zu der das Zugriffstoken abläuft.
    pub expires_at: i64,
}

pub enum Poll {
    /// Der Nutzer hat den Code noch nicht bestätigt.
    Pending,
    Done(Tokens),
}

fn describe(e: reqwest::Error) -> anyhow::Error {
    if e.is_timeout() {
        anyhow!("Zeitüberschreitung bei der Verbindung zu Microsoft")
    } else if e.is_connect() {
        anyhow!("Microsoft ist nicht erreichbar")
    } else {
        anyhow!("Abruf bei Microsoft fehlgeschlagen: {}", e.without_url())
    }
}

/// Fehlertext des Anmeldedienstes, ohne die angehängten Trace-Angaben.
fn oauth_error(body: &Value) -> String {
    match body["error"].as_str().unwrap_or("") {
        "authorization_declined" | "access_denied" => "Die Anmeldung wurde abgelehnt".into(),
        "expired_token" | "code_expired" => "Der Code ist abgelaufen. Bitte erneut verbinden.".into(),
        "invalid_grant" | "interaction_required" => {
            "Die Microsoft-Anmeldung ist abgelaufen. Bitte das Konto neu verbinden.".into()
        }
        "unauthorized_client" | "invalid_client" => {
            "Microsoft lehnt die Anwendungs-ID ab. Ist „Öffentliche Clientflows zulassen“ aktiviert?".into()
        }
        other => {
            let text = body["error_description"].as_str().unwrap_or(other);
            let first = text.lines().next().unwrap_or(other).trim();
            if first.is_empty() {
                "Microsoft meldet einen unbekannten Fehler".into()
            } else {
                format!("Microsoft meldet: {first}")
            }
        }
    }
}

async fn post_form(http: &reqwest::Client, tenant: &str, endpoint: &str, form: &[(&str, &str)]) -> Result<(bool, Value)> {
    let url = format!("{}/{tenant}/oauth2/v2.0/{endpoint}", login_base());
    let response = http.post(url).form(form).send().await.map_err(describe)?;
    let ok = response.status().is_success();
    let body: Value = response
        .json()
        .await
        .map_err(|_| anyhow!("Microsoft antwortet mit unerwarteten Daten"))?;
    Ok((ok, body))
}

fn tokens_from(body: &Value, previous_refresh: Option<&str>) -> Result<Tokens> {
    let access_token = body["access_token"].as_str().context("Microsoft lieferte kein Zugriffstoken")?;
    // Beim Erneuern darf Microsoft das bisherige Refresh-Token weitergelten lassen.
    let refresh_token = body["refresh_token"]
        .as_str()
        .or(previous_refresh)
        .context("Microsoft lieferte kein Refresh-Token")?;
    let lifetime = body["expires_in"].as_i64().unwrap_or(3600);
    Ok(Tokens {
        access_token: access_token.to_string(),
        refresh_token: refresh_token.to_string(),
        expires_at: Utc::now().timestamp() + lifetime,
    })
}

pub async fn start_device_flow(http: &reqwest::Client, client_id: &str, tenant: &str) -> Result<DeviceCode> {
    let (ok, body) = post_form(http, tenant, "devicecode", &[("client_id", client_id), ("scope", SCOPE)]).await?;
    if !ok {
        bail!(oauth_error(&body));
    }
    let text = |key: &str| {
        body[key]
            .as_str()
            .map(str::to_string)
            .with_context(|| format!("Microsoft lieferte kein Feld „{key}“"))
    };
    Ok(DeviceCode {
        device_code: text("device_code")?,
        user_code: text("user_code")?,
        verification_uri: text("verification_uri")?,
        expires_in: body["expires_in"].as_u64().unwrap_or(900),
        interval: body["interval"].as_u64().unwrap_or(5).clamp(1, 60),
    })
}

pub async fn poll_device_flow(http: &reqwest::Client, client_id: &str, tenant: &str, device_code: &str) -> Result<Poll> {
    let form = [("grant_type", DEVICE_GRANT), ("client_id", client_id), ("device_code", device_code)];
    let (ok, body) = post_form(http, tenant, "token", &form).await?;
    if ok {
        return Ok(Poll::Done(tokens_from(&body, None)?));
    }
    match body["error"].as_str() {
        Some("authorization_pending" | "slow_down") => Ok(Poll::Pending),
        _ => bail!(oauth_error(&body)),
    }
}

pub async fn refresh(http: &reqwest::Client, client_id: &str, tenant: &str, refresh_token: &str) -> Result<Tokens> {
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", refresh_token),
        ("scope", SCOPE),
    ];
    let (ok, body) = post_form(http, tenant, "token", &form).await?;
    if !ok {
        bail!(oauth_error(&body));
    }
    tokens_from(&body, Some(refresh_token))
}

async fn graph_get(http: &reqwest::Client, access_token: &str, url: Url) -> Result<Value> {
    let response = http
        .get(url)
        .bearer_auth(access_token)
        // Alle Zeiten in UTC; ganztägige Termine beginnen dann um Mitternacht UTC.
        .header("Prefer", "outlook.timezone=\"UTC\"")
        .send()
        .await
        .map_err(describe)?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let message = body["error"]["message"].as_str().unwrap_or("").lines().next().unwrap_or("").trim();
        if message.is_empty() {
            bail!("Microsoft Graph antwortet mit HTTP {}", status.as_u16());
        }
        bail!("Microsoft Graph: {message}");
    }
    Ok(body)
}

fn graph_url(segments: &[&str]) -> Result<Url> {
    let mut url = Url::parse(&graph_base()).context("Die Graph-Adresse ist ungültig")?;
    url.path_segments_mut()
        .map_err(|_| anyhow!("Die Graph-Adresse ist ungültig"))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// Anmeldename des Kontos, z. B. die E-Mail-Adresse.
pub async fn user_name(http: &reqwest::Client, access_token: &str) -> Result<String> {
    let me = graph_get(http, access_token, graph_url(&["me"])?).await?;
    Ok(["mail", "userPrincipalName", "displayName"]
        .iter()
        .find_map(|key| me[*key].as_str().filter(|v| !v.is_empty()))
        .unwrap_or("Microsoft-Konto")
        .to_string())
}

pub async fn calendars(http: &reqwest::Client, access_token: &str) -> Result<Vec<CalendarInfo>> {
    let mut url = graph_url(&["me", "calendars"])?;
    url.query_pairs_mut().append_pair("$top", PAGE_SIZE);
    let body = graph_get(http, access_token, url).await?;
    let mut list: Vec<CalendarInfo> = body["value"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            Some(CalendarInfo {
                id: c["id"].as_str()?.to_string(),
                name: c["name"].as_str().unwrap_or("Kalender").to_string(),
                color: c["hexColor"]
                    .as_str()
                    .filter(|color| crate::models::is_hex_color(color))
                    .map(str::to_string),
            })
        })
        .collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(list)
}

/// Graph liefert Zeiten wie `2026-12-01T09:00:00.0000000`, hier wegen des Prefer-Headers in UTC.
fn parse_time(value: &Value) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value["dateTime"].as_str()?, "%Y-%m-%dT%H:%M:%S%.f").ok()
}

/// Wandelt einen Graph-Termin in das Format des Kalender-Widgets um.
fn occurrence(event: &Value, tz: Tz) -> Option<Occurrence> {
    if event["isCancelled"].as_bool() == Some(true) {
        return None;
    }
    let start_utc = parse_time(&event["start"])?;
    let end_utc = parse_time(&event["end"]).unwrap_or(start_utc);
    let title = event["subject"].as_str().unwrap_or("").trim();
    let title = if title.is_empty() { "Termin" } else { title }.to_string();
    let location = event["location"]["displayName"].as_str().unwrap_or("").trim().to_string();

    if event["isAllDay"].as_bool() == Some(true) {
        // Ganztägige Termine haben kein Zeitfenster, nur Tage; das Ende ist der Folgetag.
        let start_date = start_utc.date();
        let end_date = (end_utc.date() - Duration::days(1)).max(start_date);
        let midnight = |date: chrono::NaiveDate| {
            let local = date.and_hms_opt(0, 0, 0)?;
            tz.from_local_datetime(&local).earliest().map(|t| t.with_timezone(&Utc))
        };
        return Some(Occurrence {
            title,
            location,
            start: midnight(start_date)?,
            end: midnight(end_date + Duration::days(1))?,
            all_day: true,
            start_date,
            end_date,
        });
    }

    let start = Utc.from_utc_datetime(&start_utc);
    let end = Utc.from_utc_datetime(&end_utc).max(start);
    Some(Occurrence {
        title,
        location,
        start,
        end,
        all_day: false,
        start_date: start.with_timezone(&tz).date_naive(),
        end_date: end.with_timezone(&tz).date_naive(),
    })
}

/// Termine eines Kalenders im Zeitraum. Graph löst Serien bereits in Einzeltermine auf.
pub async fn events(
    http: &reqwest::Client,
    access_token: &str,
    calendar: &str,
    tz: Tz,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<Occurrence>> {
    let stamp = "%Y-%m-%dT%H:%M:%SZ";
    let mut url = graph_url(&["me", "calendars", calendar, "calendarView"])?;
    url.query_pairs_mut()
        .append_pair("startDateTime", &from.format(stamp).to_string())
        .append_pair("endDateTime", &to.format(stamp).to_string())
        .append_pair("$select", "subject,start,end,isAllDay,isCancelled,location")
        .append_pair("$orderby", "start/dateTime")
        .append_pair("$top", PAGE_SIZE);

    let graph = Url::parse(&graph_base()).context("Die Graph-Adresse ist ungültig")?;
    let mut out = Vec::new();
    let mut next = Some(url);
    for _ in 0..MAX_PAGES {
        let Some(url) = next.take() else { break };
        let body = graph_get(http, access_token, url).await?;
        let page = body["value"].as_array().map(Vec::as_slice).unwrap_or_default();
        out.extend(page.iter().filter_map(|event| occurrence(event, tz)));
        // Die Folgeseite nur beim selben Dienst abholen: das Token geht nirgendwo anders hin.
        next = body["@odata.nextLink"]
            .as_str()
            .and_then(|link| Url::parse(link).ok())
            .filter(|link| link.origin() == graph.origin());
    }
    Ok(out)
}

/// Aufgabenlisten aus Microsoft To Do.
pub async fn task_lists(http: &reqwest::Client, access_token: &str) -> Result<Vec<CalendarInfo>> {
    let mut url = graph_url(&["me", "todo", "lists"])?;
    url.query_pairs_mut().append_pair("$top", PAGE_SIZE);
    let body = graph_get(http, access_token, url).await?;
    let mut lists: Vec<CalendarInfo> = body["value"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|list| {
            Some(CalendarInfo {
                id: list["id"].as_str()?.to_string(),
                name: list["displayName"].as_str().unwrap_or("Liste").to_string(),
                color: None,
            })
        })
        .collect();
    lists.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(lists)
}

/// Wandelt eine To-Do-Aufgabe um; erledigte Aufgaben entfallen.
fn task(item: &Value, tz: Tz) -> Option<Task> {
    if item["status"].as_str() == Some("completed") {
        return None;
    }
    let title = item["title"].as_str().unwrap_or("").trim();
    if title.is_empty() {
        return None;
    }
    // Die Fälligkeit ist Mitternacht in der Zeitzone des Nutzers, geliefert als UTC-Zeit.
    let due = parse_time(&item["dueDateTime"]).map(|utc| Utc.from_utc_datetime(&utc).with_timezone(&tz).date_naive());
    Some(Task { title: title.to_string(), due, important: item["importance"].as_str() == Some("high") })
}

/// Offene Aufgaben einer To-Do-Liste.
pub async fn tasks(http: &reqwest::Client, access_token: &str, list: &str, tz: Tz) -> Result<Vec<Task>> {
    let mut url = graph_url(&["me", "todo", "lists", list, "tasks"])?;
    url.query_pairs_mut()
        .append_pair("$filter", "status ne 'completed'")
        .append_pair("$top", PAGE_SIZE);
    let body = graph_get(http, access_token, url).await?;
    Ok(body["value"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|item| task(item, tz))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn todo_tasks_are_converted() {
        let open = json!({
            "title": " Müll rausbringen ", "status": "notStarted", "importance": "high",
            "dueDateTime": { "dateTime": "2026-12-05T23:00:00.0000000", "timeZone": "UTC" }
        });
        let converted = task(&open, chrono_tz::Europe::Vienna).unwrap();
        assert_eq!(converted.title, "Müll rausbringen");
        assert_eq!(converted.due.unwrap().to_string(), "2026-12-06");
        assert!(converted.important);

        let plain = task(&json!({ "title": "Brot", "status": "notStarted", "importance": "normal" }), chrono_tz::UTC).unwrap();
        assert_eq!((plain.due, plain.important), (None, false));
        assert!(task(&json!({ "title": "Fertig", "status": "completed" }), chrono_tz::UTC).is_none());
        assert!(task(&json!({ "title": " ", "status": "notStarted" }), chrono_tz::UTC).is_none());
    }

    #[test]
    fn ids_are_checked_before_they_reach_a_url() {
        assert!(is_client_id("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0"));
        assert!(!is_client_id("0f1e2d3c-4b5a-6978-8796"));
        assert!(!is_client_id("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f/"));
        assert!(is_tenant("common"));
        assert!(is_tenant("contoso.onmicrosoft.com"));
        assert!(!is_tenant("common/../evil"));
        assert!(!is_tenant(""));
    }

    #[test]
    fn timed_events_are_converted() {
        let event = json!({
            "subject": " Team-Runde ",
            "start": { "dateTime": "2026-12-03T22:30:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-12-03T23:30:00.0000000", "timeZone": "UTC" },
            "isAllDay": false,
            "location": { "displayName": "Raum 2" }
        });
        let o = occurrence(&event, chrono_tz::Europe::Vienna).unwrap();
        assert_eq!(o.title, "Team-Runde");
        assert_eq!(o.location, "Raum 2");
        assert_eq!(o.start.to_rfc3339(), "2026-12-03T22:30:00+00:00");
        // 23:30 Uhr in Wien am 3., Ende 00:30 Uhr am 4. Dezember.
        assert_eq!(o.start_date.to_string(), "2026-12-03");
        assert_eq!(o.end_date.to_string(), "2026-12-04");
        assert!(!o.all_day);
    }

    #[test]
    fn all_day_events_keep_their_days() {
        let event = json!({
            "subject": "Urlaub",
            "start": { "dateTime": "2026-12-24T00:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-12-27T00:00:00.0000000", "timeZone": "UTC" },
            "isAllDay": true
        });
        let o = occurrence(&event, chrono_tz::Europe::Vienna).unwrap();
        assert!(o.all_day);
        assert_eq!(o.start_date.to_string(), "2026-12-24");
        assert_eq!(o.end_date.to_string(), "2026-12-26");
        // Mitternacht in Wien ist 23 Uhr UTC am Vortag.
        assert_eq!(o.start.to_rfc3339(), "2026-12-23T23:00:00+00:00");
    }

    #[test]
    fn cancelled_and_broken_events_are_skipped() {
        let cancelled = json!({
            "subject": "Abgesagt", "isCancelled": true,
            "start": { "dateTime": "2026-12-03T10:00:00.0000000" },
            "end": { "dateTime": "2026-12-03T11:00:00.0000000" }
        });
        assert!(occurrence(&cancelled, chrono_tz::UTC).is_none());
        assert!(occurrence(&json!({ "subject": "Ohne Zeit" }), chrono_tz::UTC).is_none());
    }

    #[test]
    fn oauth_errors_are_translated() {
        assert!(oauth_error(&json!({ "error": "authorization_declined" })).contains("abgelehnt"));
        assert!(oauth_error(&json!({ "error": "invalid_grant" })).contains("neu verbinden"));
        let other = oauth_error(&json!({ "error": "x", "error_description": "AADSTS1: Kaputt.\r\nTrace ID: 123" }));
        assert_eq!(other, "Microsoft meldet: AADSTS1: Kaputt.");
    }
}
