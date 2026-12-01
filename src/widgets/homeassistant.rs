//! Zustände und Messwerte aus Home Assistant über dessen REST-API. Die Verbindung
//! (Adresse und langlebiges Zugriffstoken) ist ein Konto; das Widget wählt Entitäten aus.

use std::collections::HashMap;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::Url;
use serde_json::{json, Value};

use super::{read_limited, FetchCtx};

const MAX_STATE_BYTES: usize = 1024 * 1024;
/// Die Liste aller Entitäten einer großen Installation kann mehrere Megabyte haben.
const MAX_LIST_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_ENTITIES: usize = 40;

/// Entitäten heißen `bereich.name`, z. B. `sensor.wohnzimmer_temperatur`.
pub fn is_entity_id(value: &str) -> bool {
    let part = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    value.len() <= 255 && value.split_once('.').is_some_and(|(domain, name)| part(domain) && part(name))
}

fn api_url(base: &str, segments: &[&str]) -> Result<Url> {
    let mut url = Url::parse(base.trim()).context("Die Adresse von Home Assistant ist ungültig")?;
    url.path_segments_mut()
        .map_err(|_| anyhow!("Die Adresse von Home Assistant ist ungültig"))?
        .pop_if_empty()
        .push("api")
        .extend(segments);
    Ok(url)
}

async fn get(http: &reqwest::Client, base: &str, token: &str, segments: &[&str], max_bytes: usize) -> Result<Value> {
    let request = http.get(api_url(base, segments)?).bearer_auth(token).header("Accept", "application/json");
    let bytes = read_limited(request, max_bytes).await.map_err(|e| {
        if e.to_string().contains("HTTP 401") {
            anyhow!("Home Assistant lehnt das Zugriffstoken ab")
        } else {
            e
        }
    })?;
    serde_json::from_slice(&bytes).context("Home Assistant antwortet nicht mit JSON. Stimmt die Adresse?")
}

/// Prüft Adresse und Token.
pub async fn check(http: &reqwest::Client, base: &str, token: &str) -> Result<()> {
    let body = get(http, base, token, &[""], MAX_STATE_BYTES).await?;
    if body["message"].as_str().is_none() {
        bail!("Unter dieser Adresse antwortet kein Home Assistant");
    }
    Ok(())
}

/// Alle Entitäten für die Auswahl in der Verwaltung, nach Namen sortiert.
pub async fn list_entities(http: &reqwest::Client, base: &str, token: &str) -> Result<Vec<Value>> {
    let body = get(http, base, token, &["states"], MAX_LIST_BYTES).await?;
    let mut list: Vec<(String, String)> = body
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|state| {
            let id = state["entity_id"].as_str().filter(|id| is_entity_id(id))?;
            let name = state["attributes"]["friendly_name"].as_str().unwrap_or(id).trim();
            Some((if name.is_empty() { id } else { name }.to_string(), id.to_string()))
        })
        .collect();
    list.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.1.cmp(&b.1)));
    Ok(list.into_iter().map(|(name, id)| json!({ "id": id, "name": name, "detail": id })).collect())
}

/// Bringt den Zustand einer Entität in die Form, die das Display zeichnet.
fn entity_view(state: &Value, entity_id: &str, name: &str) -> Value {
    let raw = state["state"].as_str().unwrap_or("unknown");
    let attributes = &state["attributes"];
    let friendly = attributes["friendly_name"].as_str().unwrap_or(entity_id);
    json!({
        "name": if name.trim().is_empty() { friendly } else { name.trim() },
        "state": raw,
        // Messwerte kommen als Text; Zahlen werden für die Formatierung erkannt.
        "number": raw.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        "unit": attributes["unit_of_measurement"].as_str().unwrap_or(""),
        "device_class": attributes["device_class"].as_str().unwrap_or(""),
        "domain": entity_id.split('.').next().unwrap_or(""),
    })
}

pub async fn fetch(ctx: &FetchCtx, cfg: &Value) -> Result<Value> {
    let wanted = cfg["entities"].as_array().map(Vec::as_slice).unwrap_or_default();
    if wanted.is_empty() {
        bail!("Keine Entität ausgewählt");
    }

    // Jedes Konto nur einmal aus der Datenbank lesen.
    let mut connections: HashMap<String, Result<(String, String), String>> = HashMap::new();
    let mut entities = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for item in wanted.iter().take(MAX_ENTITIES) {
        let text = |key: &str| item[key].as_str().unwrap_or("");
        let (account, entity_id) = (text("account"), text("entity"));
        if !connections.contains_key(account) {
            let connection = crate::accounts::homeassistant_connection(&ctx.pool, account)
                .await
                .map_err(|e| format!("{e:#}"));
            connections.insert(account.to_string(), connection);
        }
        let loaded = match &connections[account] {
            Ok((base, token)) => get(&ctx.http, base, token, &["states", entity_id], MAX_STATE_BYTES)
                .await
                .map_err(|e| format!("{e:#}")),
            Err(e) => Err(e.clone()),
        };
        match loaded {
            Ok(state) => entities.push(entity_view(&state, entity_id, text("name"))),
            Err(e) => errors.push(format!("{entity_id}: {e}")),
        }
    }
    if entities.is_empty() {
        // Alle Abrufe scheitern meist aus demselben Grund; einer genügt als Meldung.
        bail!(errors.into_iter().next().unwrap_or_else(|| "Keine Daten".into()));
    }
    Ok(json!({ "entities": entities, "errors": errors }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_ids_have_a_fixed_shape() {
        assert!(is_entity_id("sensor.wohnzimmer_temperatur"));
        assert!(is_entity_id("binary_sensor.tuer_1"));
        assert!(!is_entity_id("sensor"));
        assert!(!is_entity_id("sensor."));
        assert!(!is_entity_id("sensor.Wohnzimmer"));
        assert!(!is_entity_id("sensor.a/../../config"));
        assert!(!is_entity_id("sensor.a.b"));
    }

    #[test]
    fn api_addresses_keep_a_base_path() {
        let plain = api_url("http://homeassistant.local:8123", &["states", "sensor.strom"]).unwrap();
        assert_eq!(plain.as_str(), "http://homeassistant.local:8123/api/states/sensor.strom");
        let nested = api_url("https://example.org/ha/", &[""]).unwrap();
        assert_eq!(nested.as_str(), "https://example.org/ha/api/");
        assert!(api_url("homeassistant.local", &[""]).is_err());
    }

    #[test]
    fn states_are_prepared_for_the_display() {
        let sensor = json!({
            "entity_id": "sensor.strom", "state": "1234.5",
            "attributes": { "friendly_name": "Stromverbrauch", "unit_of_measurement": "W", "device_class": "power" }
        });
        let view = entity_view(&sensor, "sensor.strom", "");
        assert_eq!(view["name"], "Stromverbrauch");
        assert_eq!(view["number"], 1234.5);
        assert_eq!(view["unit"], "W");
        assert_eq!(view["domain"], "sensor");

        let door = json!({ "state": "on", "attributes": { "device_class": "door" } });
        let view = entity_view(&door, "binary_sensor.haustuer", " Haustür ");
        assert_eq!(view["name"], "Haustür");
        assert_eq!(view["state"], "on");
        assert!(view["number"].is_null());
        assert_eq!(view["device_class"], "door");
    }
}
