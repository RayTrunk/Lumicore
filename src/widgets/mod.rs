pub mod calendar;
pub mod feed;
pub mod homeassistant;
pub mod rest_json;
pub mod tasks;
pub mod weather;

use anyhow::{bail, Result};
use serde_json::{json, Map, Value};

use crate::models::{is_hex_color, FONT_FAMILIES};

/// Alles, was ein Widget für einen Datenabruf braucht.
pub struct FetchCtx {
    pub http: reqwest::Client,
    /// Für Widgets, die Daten aus verbundenen Konten lesen.
    pub pool: sqlx::SqlitePool,
    /// Globale Zeitzone, in der Termine ohne eigene Zeitzone interpretiert werden.
    pub tz: chrono_tz::Tz,
}

pub struct WidgetKind {
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub default_w: i64,
    pub default_h: i64,
    pub min_w: i64,
    pub min_h: i64,
    pub default_refresh: i64,
    pub min_refresh: i64,
    /// `true`, wenn das Backend für diesen Typ regelmäßig Daten abruft.
    pub polls: bool,
}

pub const KINDS: &[WidgetKind] = &[
    WidgetKind {
        key: "clock",
        name: "Uhr",
        description: "Uhrzeit und Datum, optional in einer anderen Zeitzone",
        default_w: 5,
        default_h: 3,
        min_w: 2,
        min_h: 1,
        default_refresh: 60,
        min_refresh: 60,
        polls: false,
    },
    WidgetKind {
        key: "weather",
        name: "Wetter",
        description: "Aktuelles Wetter und Vorhersage von Open-Meteo",
        default_w: 5,
        default_h: 3,
        min_w: 2,
        min_h: 1,
        default_refresh: 900,
        min_refresh: 300,
        polls: true,
    },
    WidgetKind {
        key: "calendar",
        name: "Kalender",
        description: "Nächste Termine aus iCal-Kalendern",
        default_w: 4,
        default_h: 4,
        min_w: 2,
        min_h: 1,
        default_refresh: 600,
        min_refresh: 60,
        polls: true,
    },
    WidgetKind {
        key: "rest_json",
        name: "REST / JSON",
        description: "Ein Wert aus einer beliebigen JSON-API, z. B. Home Assistant",
        default_w: 3,
        default_h: 2,
        min_w: 1,
        min_h: 1,
        default_refresh: 60,
        min_refresh: 5,
        polls: true,
    },
    WidgetKind {
        key: "homeassistant",
        name: "Home Assistant",
        description: "Zustände und Messwerte aus Home Assistant",
        default_w: 4,
        default_h: 3,
        min_w: 1,
        min_h: 1,
        default_refresh: 30,
        min_refresh: 5,
        polls: true,
    },
    WidgetKind {
        key: "tasks",
        name: "Aufgaben",
        description: "Aufgaben- oder Einkaufsliste aus Nextcloud, Microsoft To Do und anderen Konten",
        default_w: 4,
        default_h: 4,
        min_w: 1,
        min_h: 1,
        default_refresh: 300,
        min_refresh: 60,
        polls: true,
    },
    WidgetKind {
        key: "photos",
        name: "Fotos",
        description: "Diashow aus hochgeladenen Fotos",
        default_w: 5,
        default_h: 4,
        min_w: 1,
        min_h: 1,
        default_refresh: 60,
        min_refresh: 60,
        polls: false,
    },
    WidgetKind {
        key: "text",
        name: "Text",
        description: "Freier Text, z. B. eine Notiz oder ein Zitat",
        default_w: 4,
        default_h: 2,
        min_w: 1,
        min_h: 1,
        default_refresh: 60,
        min_refresh: 60,
        polls: false,
    },
    WidgetKind {
        key: "webpage",
        name: "Webseite",
        description: "Bettet eine Webseite ein, z. B. ein Grafana-Panel oder eine Kamera",
        default_w: 6,
        default_h: 4,
        min_w: 1,
        min_h: 1,
        default_refresh: 60,
        min_refresh: 60,
        polls: false,
    },
    WidgetKind {
        key: "feed",
        name: "RSS / Atom",
        description: "Meldungen aus einem RSS- oder Atom-Feed, z. B. Nachrichten",
        default_w: 5,
        default_h: 4,
        min_w: 1,
        min_h: 1,
        default_refresh: 900,
        min_refresh: 300,
        polls: true,
    },
    WidgetKind {
        key: "youtube",
        name: "YouTube",
        description: "Spielt ein Video, einen Livestream oder eine Playlist von YouTube",
        default_w: 6,
        default_h: 4,
        min_w: 1,
        min_h: 1,
        default_refresh: 60,
        min_refresh: 60,
        polls: false,
    },
];

pub fn kind(key: &str) -> Option<&'static WidgetKind> {
    KINDS.iter().find(|k| k.key == key)
}

/// JSON-Schema der Konfigurationsfelder eines Widget-Typs. Das Admin-UI baut daraus
/// das Formular. Erweiterungen: `x-order` (Reihenfolge), `x-enum-labels`,
/// `x-widget` (Eingabeelement) und `x-secret` (wird nie an Displays gesendet).
pub fn schema(key: &str) -> Value {
    let mut schema = fields(key);
    if kind(key).is_some() && !NO_FONT.contains(&key) {
        let mut values = vec![""];
        values.extend(FONT_FAMILIES);
        let labels: Vec<&str> = values
            .iter()
            .map(|value| match *value {
                "" => "Wie das Display",
                "inter" => "Inter",
                "roboto" => "Roboto",
                "serif" => "Source Serif",
                "mono" => "JetBrains Mono",
                other => other,
            })
            .collect();
        schema["properties"]["font"] = json!({
            "type": "string", "title": "Schrift", "default": "",
            "enum": values, "x-enum-labels": labels
        });
        if let Some(order) = schema["x-order"].as_array_mut() {
            order.push(json!("font"));
        }
    }
    schema
}

/// Widget-Typen ohne eigenen Text; eine Schriftwahl hätte dort keine Wirkung.
const NO_FONT: &[&str] = &["photos", "webpage", "youtube"];

/// Die eigenen Felder eines Widget-Typs. Die für alle Typen gleichen ergänzt `schema`.
fn fields(key: &str) -> Value {
    match key {
        "clock" => json!({
            "type": "object",
            "x-order": ["preset", "hour_format", "show_seconds", "date_format", "timezone"],
            "properties": {
                "preset": {
                    "type": "string", "title": "Design", "default": "digital",
                    "enum": ["digital", "analog", "typographic"],
                    "x-enum-labels": ["Minimal Digital", "Analog", "Typografisch"]
                },
                "hour_format": {
                    "type": "string", "title": "Zeitformat", "default": "24",
                    "enum": ["24", "12"],
                    "x-enum-labels": ["24 Stunden", "12 Stunden (AM/PM)"]
                },
                "show_seconds": { "type": "boolean", "title": "Sekunden anzeigen", "default": true },
                "date_format": {
                    "type": "string", "title": "Datumsformat", "default": "long",
                    "enum": ["long", "medium", "short", "iso", "none"],
                    "x-enum-labels": ["Dienstag, 1. Dezember", "Di., 1. Dez. 2026", "01.12.2026", "2026-12-01", "Kein Datum"]
                },
                "timezone": {
                    "type": "string", "title": "Zeitzone", "default": "", "x-widget": "timezone",
                    "description": "IANA-Name, z. B. America/New_York. Leer = globale Zeitzone."
                }
            }
        }),
        "weather" => json!({
            "type": "object",
            "x-order": ["location", "latitude", "longitude", "units", "show_feels_like", "show_details", "forecast_days"],
            "properties": {
                "location": {
                    "type": "string", "title": "Ort", "default": "Berlin", "x-widget": "geocode",
                    "description": "Ort suchen und einen Treffer wählen; die Koordinaten werden übernommen."
                },
                "latitude": { "type": "number", "title": "Breitengrad", "default": 52.52, "minimum": -90, "maximum": 90 },
                "longitude": { "type": "number", "title": "Längengrad", "default": 13.405, "minimum": -180, "maximum": 180 },
                "units": {
                    "type": "string", "title": "Einheiten", "default": "celsius",
                    "enum": ["celsius", "fahrenheit"],
                    "x-enum-labels": ["°C, km/h", "°F, mph"]
                },
                "show_feels_like": { "type": "boolean", "title": "Gefühlte Temperatur anzeigen", "default": true },
                "show_details": { "type": "boolean", "title": "Luftfeuchte und Wind anzeigen", "default": true },
                "forecast_days": {
                    "type": "integer", "title": "Vorhersage (Tage)", "default": 4, "minimum": 0, "maximum": 7,
                    "description": "0 blendet die Vorhersage aus."
                }
            }
        }),
        "calendar" => json!({
            "type": "object",
            "x-order": ["sources", "urls", "view", "max_events", "days_ahead", "show_location"],
            "properties": {
                "sources": {
                    "type": "array", "title": "Kalender aus Konten", "default": [],
                    "x-widget": "calendars", "x-secret": true,
                    "description": "Konten für iCloud, Nextcloud oder Microsoft 365 lassen sich oben unter „Konten“ verbinden."
                },
                "urls": {
                    "type": "string", "title": "iCal-Adressen", "default": "",
                    "x-widget": "textarea", "x-secret": true,
                    "description": "Optional: eine .ics-Adresse pro Zeile, z. B. die geheime Adresse eines Google-Kalenders. Jeder Kalender bekommt eine eigene Farbe."
                },
                "view": {
                    "type": "string", "title": "Darstellung", "default": "list",
                    "enum": ["list", "month"],
                    "x-enum-labels": ["Terminliste", "Monatsübersicht"],
                    "description": "Die Monatsübersicht braucht Platz, etwa 7 × 5 Rasterzellen. Anzahl, Zeitraum und Ort gelten nur für die Terminliste."
                },
                "max_events": { "type": "integer", "title": "Anzahl Termine", "default": 8, "minimum": 1, "maximum": 30 },
                "days_ahead": { "type": "integer", "title": "Zeitraum (Tage)", "default": 30, "minimum": 1, "maximum": 365 },
                "show_location": { "type": "boolean", "title": "Ort anzeigen", "default": true }
            }
        }),
        "rest_json" => json!({
            "type": "object",
            "x-order": ["url", "headers", "json_path", "label", "unit", "decimals", "threshold", "threshold_mode", "alert_color"],
            "properties": {
                "url": {
                    "type": "string", "title": "URL", "default": "", "x-secret": true,
                    "description": "Wird per GET vom Server abgerufen, z. B. http://homeassistant.local:8123/api/states/sensor.strom"
                },
                "headers": {
                    "type": "string", "title": "Header", "default": "",
                    "x-widget": "textarea", "x-secret": true,
                    "description": "Ein Header pro Zeile, z. B. Authorization: Bearer …"
                },
                "json_path": {
                    "type": "string", "title": "JSON-Pfad", "default": "",
                    "description": "z. B. state oder data.sensors[0].temperature. Leer = gesamte Antwort."
                },
                "label": { "type": "string", "title": "Beschriftung", "default": "" },
                "unit": { "type": "string", "title": "Einheit", "default": "", "description": "z. B. W, °C, %" },
                "decimals": { "type": "integer", "title": "Nachkommastellen", "default": 1, "minimum": 0, "maximum": 6 },
                "threshold": {
                    "type": "string", "title": "Schwellenwert", "default": "",
                    "description": "Optional. Der Wert wird hervorgehoben, sobald er die Schwelle über- oder unterschreitet."
                },
                "threshold_mode": {
                    "type": "string", "title": "Hervorheben, wenn", "default": "above",
                    "enum": ["above", "below"],
                    "x-enum-labels": ["Wert über der Schwelle", "Wert unter der Schwelle"]
                },
                "alert_color": { "type": "string", "title": "Hervorhebungsfarbe", "default": "#f87171", "x-widget": "color" }
            }
        }),
        "homeassistant" => json!({
            "type": "object",
            "x-order": ["entities", "layout", "decimals"],
            "properties": {
                "entities": {
                    "type": "array", "title": "Entitäten", "default": [],
                    "x-widget": "entities", "x-secret": true,
                    "description": "Home Assistant wird oben unter „Konten“ verbunden. Angezeigt wird der Name aus Home Assistant."
                },
                "layout": {
                    "type": "string", "title": "Darstellung", "default": "list",
                    "enum": ["list", "tiles"],
                    "x-enum-labels": ["Liste", "Kacheln"]
                },
                "decimals": { "type": "integer", "title": "Nachkommastellen", "default": 1, "minimum": 0, "maximum": 3 }
            }
        }),
        "tasks" => json!({
            "type": "object",
            "x-order": ["lists", "max_items", "show_due", "show_list"],
            "properties": {
                "lists": {
                    "type": "array", "title": "Listen aus Konten", "default": [],
                    "x-widget": "tasklists", "x-secret": true,
                    "description": "Konten lassen sich oben unter „Konten“ verbinden. Gezeigt werden nur offene Aufgaben."
                },
                "max_items": { "type": "integer", "title": "Anzahl Einträge", "default": 10, "minimum": 1, "maximum": 50 },
                "show_due": { "type": "boolean", "title": "Fälligkeit anzeigen", "default": true },
                "show_list": { "type": "boolean", "title": "Namen der Liste anzeigen", "default": false }
            }
        }),
        "photos" => json!({
            "type": "object",
            "x-order": ["photos", "interval", "order", "fit"],
            "properties": {
                "photos": {
                    "type": "array", "title": "Fotos", "default": [], "x-widget": "photos",
                    "description": "Fotos werden beim Hochladen verkleinert und sofort übernommen."
                },
                "interval": {
                    "type": "integer", "title": "Wechsel (Sekunden)", "default": 30, "minimum": 5, "maximum": 3600
                },
                "order": {
                    "type": "string", "title": "Reihenfolge", "default": "sequential",
                    "enum": ["sequential", "random"],
                    "x-enum-labels": ["Der Reihe nach", "Zufällig"]
                },
                "fit": {
                    "type": "string", "title": "Darstellung", "default": "cover",
                    "enum": ["cover", "contain"],
                    "x-enum-labels": ["Fläche füllen (beschneidet)", "Ganzes Foto zeigen"]
                }
            }
        }),
        "text" => json!({
            "type": "object",
            "x-order": ["text", "size", "align"],
            "properties": {
                "text": {
                    "type": "string", "title": "Text", "default": "", "x-widget": "textarea",
                    "description": "Zeilenumbrüche bleiben erhalten."
                },
                "size": {
                    "type": "string", "title": "Schriftgröße", "default": "m",
                    "enum": ["s", "m", "l", "xl"],
                    "x-enum-labels": ["Klein", "Mittel", "Groß", "Sehr groß"]
                },
                "align": {
                    "type": "string", "title": "Textausrichtung", "default": "left",
                    "enum": ["left", "center", "right"],
                    "x-enum-labels": ["Linksbündig", "Zentriert", "Rechtsbündig"]
                }
            }
        }),
        // Die Adresse ist nicht geheim: Das Display lädt die Seite selbst.
        "webpage" => json!({
            "type": "object",
            "x-order": ["url", "reload", "zoom"],
            "properties": {
                "url": {
                    "type": "string", "title": "Adresse", "default": "",
                    "description": "Das Display lädt diese Seite direkt. Viele Seiten verbieten das Einbetten und bleiben dann leer."
                },
                "reload": {
                    "type": "integer", "title": "Neu laden (Minuten)", "default": 0,
                    "minimum": 0, "maximum": 1440,
                    "description": "0 lädt die Seite nur einmal."
                },
                "zoom": {
                    "type": "integer", "title": "Zoom (Prozent)", "default": 100,
                    "minimum": 25, "maximum": 300
                }
            }
        }),
        // Die Adresse kann ein Zugangstoken tragen und bleibt deshalb auf dem Server.
        "feed" => json!({
            "type": "object",
            "x-order": ["url", "view", "max_items", "interval", "show_summary", "show_date", "show_source"],
            "properties": {
                "url": {
                    "type": "string", "title": "Feed-Adresse", "default": "", "x-secret": true,
                    "description": "RSS- oder Atom-Feed. Der Server ruft ihn ab, z. B. https://www.tagesschau.de/index~rss2.xml"
                },
                "view": {
                    "type": "string", "title": "Darstellung", "default": "list",
                    "enum": ["list", "single"],
                    "x-enum-labels": ["Liste", "Eine Meldung im Wechsel"]
                },
                "max_items": { "type": "integer", "title": "Anzahl Meldungen", "default": 6, "minimum": 1, "maximum": 20 },
                "interval": {
                    "type": "integer", "title": "Wechsel (Sekunden)", "default": 15, "minimum": 5, "maximum": 600,
                    "description": "Gilt nur für „Eine Meldung im Wechsel“."
                },
                "show_summary": { "type": "boolean", "title": "Anrisstext anzeigen", "default": false },
                "show_date": { "type": "boolean", "title": "Alter der Meldung anzeigen", "default": true },
                "show_source": { "type": "boolean", "title": "Namen des Feeds anzeigen", "default": false }
            }
        }),
        // Die Adresse ist nicht geheim: Das Display lädt das Video selbst.
        "youtube" => json!({
            "type": "object",
            "x-order": ["url", "muted", "loop", "controls"],
            "properties": {
                "url": {
                    "type": "string", "title": "Video oder Playlist", "default": "",
                    "description": "Adresse eines Videos, Livestreams oder einer Playlist bei YouTube. Das Display lädt das Video direkt von YouTube."
                },
                "muted": { "type": "boolean", "title": "Ohne Ton (nötig für den automatischen Start)", "default": true },
                "loop": { "type": "boolean", "title": "Endlos wiederholen", "default": true },
                "controls": { "type": "boolean", "title": "Bedienelemente anzeigen", "default": false }
            }
        }),
        _ => json!({ "type": "object", "x-order": [], "properties": {} }),
    }
}

/// Beschreibung aller Widget-Typen für das Admin-UI.
pub fn describe() -> Value {
    KINDS
        .iter()
        .map(|k| {
            json!({
                "type": k.key,
                "name": k.name,
                "description": k.description,
                "default_w": k.default_w,
                "default_h": k.default_h,
                "min_w": k.min_w,
                "min_h": k.min_h,
                "default_refresh": k.default_refresh,
                "min_refresh": k.min_refresh,
                "polls": k.polls,
                "schema": schema(k.key),
            })
        })
        .collect()
}

/// Bringt eine Konfiguration in die vom Schema vorgegebene Form: fehlende Felder
/// erhalten ihren Standardwert, Typen werden angeglichen, unbekannte Felder entfallen.
pub fn normalize_config(key: &str, input: &Value) -> Result<Value, String> {
    let schema = schema(key);
    let empty = Map::new();
    let props = schema["properties"].as_object().unwrap_or(&empty);
    let mut out = Map::new();

    for (name, spec) in props {
        let title = spec["title"].as_str().unwrap_or(name);
        let default = spec.get("default").cloned().unwrap_or(Value::Null);
        let raw = match input.get(name) {
            Some(Value::Null) | None => default.clone(),
            Some(value) => value.clone(),
        };
        let value = match spec["type"].as_str().unwrap_or("string") {
            "boolean" => Value::Bool(match &raw {
                Value::Bool(b) => *b,
                Value::String(s) => s == "true",
                _ => default.as_bool().unwrap_or(false),
            }),
            // Kalender oder Aufgabenlisten, die ein Widget aus verbundenen Konten zeigt.
            "array" if matches!(spec["x-widget"].as_str(), Some("calendars" | "tasklists" | "entities")) => {
                let key = match spec["x-widget"].as_str() {
                    Some("calendars") => "calendar",
                    Some("tasklists") => "list",
                    _ => "entity",
                };
                let mut sources: Vec<Value> = Vec::new();
                for item in raw.as_array().map(Vec::as_slice).unwrap_or_default() {
                    let account = item["account"].as_str().unwrap_or("");
                    let calendar = item[key].as_str().unwrap_or("");
                    let name: String = item["name"].as_str().unwrap_or("").trim().chars().take(200).collect();
                    let malformed = key == "entity" && !homeassistant::is_entity_id(calendar);
                    if !crate::accounts::is_account_id(account) || calendar.is_empty() || calendar.len() > 2000 || malformed {
                        return Err(format!("„{title}“ enthält einen ungültigen Eintrag"));
                    }
                    let known = sources.iter().any(|s| s["account"] == account && s[key] == calendar);
                    if !known {
                        sources.push(json!({ "account": account, key: calendar, "name": name }));
                    }
                }
                if sources.len() > 50 {
                    return Err(format!("„{title}“ fasst höchstens 50 Einträge"));
                }
                json!(sources)
            }
            // Fotoliste: Namen hochgeladener Dateien.
            "array" => {
                let mut names: Vec<String> = Vec::new();
                for item in raw.as_array().map(Vec::as_slice).unwrap_or_default() {
                    let name = item
                        .as_str()
                        .filter(|name| crate::media::is_media_name(name))
                        .ok_or_else(|| format!("„{title}“ enthält einen ungültigen Eintrag"))?;
                    if !names.iter().any(|known| known == name) {
                        names.push(name.to_string());
                    }
                }
                if names.len() > crate::media::MAX_PHOTOS {
                    return Err(format!("„{title}“ fasst höchstens {} Einträge", crate::media::MAX_PHOTOS));
                }
                json!(names)
            }
            kind @ ("integer" | "number") => {
                let parsed = match &raw {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => s.trim().replace(',', ".").parse::<f64>().ok(),
                    _ => None,
                };
                let mut number = parsed
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| format!("„{title}“ muss eine Zahl sein"))?;
                if let Some(min) = spec["minimum"].as_f64() {
                    number = number.max(min);
                }
                if let Some(max) = spec["maximum"].as_f64() {
                    number = number.min(max);
                }
                if kind == "integer" {
                    json!(number.round() as i64)
                } else {
                    json!(number)
                }
            }
            _ => {
                let text = match raw {
                    Value::String(s) => s,
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                let text = text.trim().to_string();
                if text.len() > 8000 {
                    return Err(format!("„{title}“ ist zu lang"));
                }
                if let Some(options) = spec["enum"].as_array() {
                    if !options.iter().any(|o| o.as_str() == Some(text.as_str())) {
                        return Err(format!("Ungültiger Wert für „{title}“"));
                    }
                }
                Value::String(text)
            }
        };
        out.insert(name.clone(), value);
    }

    let out = Value::Object(out);
    validate(key, &out)?;
    Ok(out)
}

fn validate(key: &str, cfg: &Value) -> Result<(), String> {
    let text = |name: &str| cfg[name].as_str().unwrap_or("");
    match key {
        "clock" => {
            let tz = text("timezone");
            if !tz.is_empty() && tz.parse::<chrono_tz::Tz>().is_err() {
                return Err(format!("Unbekannte Zeitzone „{tz}“"));
            }
        }
        "calendar" => {
            for url in calendar::parse_urls(text("urls")) {
                if !["http://", "https://", "webcal://"].iter().any(|p| url.starts_with(p)) {
                    return Err(format!("Keine gültige Kalender-Adresse: {url}"));
                }
            }
        }
        "rest_json" => {
            let url = text("url");
            if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
                return Err("Die URL muss mit http:// oder https:// beginnen".into());
            }
            let threshold = text("threshold");
            if !threshold.is_empty() && threshold.replace(',', ".").parse::<f64>().is_err() {
                return Err("Der Schwellenwert muss eine Zahl sein".into());
            }
            if !is_hex_color(text("alert_color")) {
                return Err("Die Hervorhebungsfarbe muss ein Hex-Farbwert sein".into());
            }
            rest_json::parse_headers(text("headers"))?;
        }
        "webpage" => {
            let url = text("url");
            if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
                return Err("Die Adresse muss mit http:// oder https:// beginnen".into());
            }
        }
        "feed" => {
            let url = text("url");
            if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
                return Err("Die Adresse muss mit http:// oder https:// beginnen".into());
            }
        }
        "youtube" => {
            let url = text("url");
            if !url.is_empty() && youtube_target(url).is_none() {
                return Err("Das ist keine Adresse eines YouTube-Videos oder einer Playlist".into());
            }
        }
        _ => {}
    }
    Ok(())
}

/// Erkennt in einer YouTube-Adresse (oder einer bloßen Kennung) das Video oder die Playlist.
/// Liefert `("video", Kennung)` oder `("list", Kennung)`. Das Display wertet die Adresse genauso aus.
pub fn youtube_target(raw: &str) -> Option<(&'static str, String)> {
    let is_id = |s: &str, min: usize, max: usize| {
        (min..=max).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    let is_video = |s: &str| is_id(s, 11, 11) && s != "videoseries";
    let raw = raw.trim();
    if is_video(raw) {
        return Some(("video", raw.to_string()));
    }
    let rest = raw.strip_prefix("https://").or_else(|| raw.strip_prefix("http://"))?;
    let rest = rest.split('#').next().unwrap_or("");
    let (location, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = location.split_once('/').unwrap_or((location, ""));
    let host = host.to_ascii_lowercase();
    let host = ["www.", "m.", "music."].iter().find_map(|p| host.strip_prefix(p)).unwrap_or(&host);
    let param = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
            .unwrap_or("")
    };
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    let first = segments.next().unwrap_or("");
    let video = match host {
        "youtu.be" => first,
        "youtube.com" | "youtube-nocookie.com" => match first {
            "watch" => param("v"),
            "embed" | "live" | "shorts" | "v" => segments.next().unwrap_or(""),
            _ => "",
        },
        _ => return None,
    };
    if is_video(video) {
        return Some(("video", video.to_string()));
    }
    let list = param("list");
    is_id(list, 12, 64).then(|| ("list", list.to_string()))
}

/// Konfiguration ohne geheime Felder, so wie sie an Displays gesendet werden darf.
pub fn public_config(key: &str, cfg: &Value) -> Value {
    let schema = schema(key);
    let mut out = cfg.as_object().cloned().unwrap_or_default();
    if let Some(props) = schema["properties"].as_object() {
        for (name, spec) in props {
            if spec["x-secret"].as_bool() == Some(true) {
                out.remove(name);
            }
        }
    }
    Value::Object(out)
}

/// Ruft die Datenquelle eines Widgets ab und liefert normalisiertes JSON.
pub async fn fetch(ctx: &FetchCtx, widget_type: &str, cfg: &Value) -> Result<Value> {
    match widget_type {
        "weather" => weather::fetch(ctx, cfg).await,
        "calendar" => calendar::fetch(ctx, cfg).await,
        "tasks" => tasks::fetch(ctx, cfg).await,
        "homeassistant" => homeassistant::fetch(ctx, cfg).await,
        "rest_json" => rest_json::fetch(ctx, cfg).await,
        "feed" => feed::fetch(ctx, cfg).await,
        other => bail!("Der Widget-Typ „{other}“ hat keine Datenquelle"),
    }
}

/// Führt eine Anfrage aus und liest höchstens `max_bytes` der Antwort.
/// Fehlermeldungen enthalten bewusst keine URL, da diese Zugangstoken tragen kann.
pub async fn read_limited(request: reqwest::RequestBuilder, max_bytes: usize) -> Result<Vec<u8>> {
    let mut response = request
        .send()
        .await
        .map_err(|e| describe_http_error(e.without_url()))?
        .error_for_status()
        .map_err(|e| describe_http_error(e.without_url()))?;
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| describe_http_error(e.without_url()))?
    {
        if body.len() + chunk.len() > max_bytes {
            bail!("Antwort ist größer als {} MB", max_bytes / (1024 * 1024));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn describe_http_error(e: reqwest::Error) -> anyhow::Error {
    if let Some(status) = e.status() {
        anyhow::anyhow!("Server antwortet mit HTTP {}", status.as_u16())
    } else if e.is_timeout() {
        anyhow::anyhow!("Zeitüberschreitung bei der Verbindung")
    } else if e.is_connect() {
        anyhow::anyhow!("Server nicht erreichbar")
    } else {
        anyhow::anyhow!("Abruf fehlgeschlagen: {e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_fill_missing_fields() {
        let cfg = normalize_config("weather", &json!({ "location": " Hamburg ", "latitude": "53,55" })).unwrap();
        assert_eq!(cfg["location"], "Hamburg");
        assert_eq!(cfg["latitude"], 53.55);
        assert_eq!(cfg["forecast_days"], 4);
        assert_eq!(cfg["units"], "celsius");
    }

    #[test]
    fn invalid_values_are_rejected() {
        assert!(normalize_config("clock", &json!({ "preset": "neon" })).is_err());
        assert!(normalize_config("clock", &json!({ "timezone": "Mars/Olympus" })).is_err());
        assert!(normalize_config("rest_json", &json!({ "url": "ftp://example.org" })).is_err());
    }

    #[test]
    fn secrets_are_stripped_for_displays() {
        let cfg = normalize_config(
            "rest_json",
            &json!({ "url": "http://ha.local/api", "headers": "Authorization: Bearer abc", "label": "Strom" }),
        )
        .unwrap();
        let public = public_config("rest_json", &cfg);
        assert!(public.get("url").is_none());
        assert!(public.get("headers").is_none());
        assert_eq!(public["label"], "Strom");
    }

    #[test]
    fn youtube_addresses_are_recognised() {
        let video = Some(("video", "dQw4w9WgXcQ".to_string()));
        assert_eq!(youtube_target("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10s"), video);
        assert_eq!(youtube_target("https://youtu.be/dQw4w9WgXcQ?si=abc"), video);
        assert_eq!(youtube_target("https://m.youtube.com/live/dQw4w9WgXcQ"), video);
        assert_eq!(youtube_target("dQw4w9WgXcQ"), video);
        assert_eq!(
            youtube_target("https://www.youtube.com/playlist?list=PL0123456789abcdefgh"),
            Some(("list", "PL0123456789abcdefgh".to_string()))
        );
        assert_eq!(youtube_target("https://www.youtube.com/embed/videoseries?list=PL0123456789abcdefgh").unwrap().0, "list");
        assert_eq!(youtube_target("https://example.org/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(youtube_target("https://www.youtube.com/@kanal"), None);
        assert!(normalize_config("youtube", &json!({ "url": "https://vimeo.com/1" })).is_err());
        assert_eq!(normalize_config("youtube", &json!({})).unwrap()["muted"], true);
    }

    #[test]
    fn widgets_with_text_offer_a_font() {
        assert_eq!(normalize_config("clock", &json!({})).unwrap()["font"], "");
        assert_eq!(normalize_config("feed", &json!({ "font": "serif" })).unwrap()["font"], "serif");
        assert!(normalize_config("text", &json!({ "font": "comic" })).is_err());
        assert!(normalize_config("photos", &json!({ "font": "serif" })).unwrap().get("font").is_none());
        assert!(public_config("feed", &json!({ "url": "https://example.org/feed", "font": "mono" })).get("url").is_none());
    }

    #[test]
    fn webpage_keeps_its_address_for_displays() {
        assert!(normalize_config("webpage", &json!({ "url": "javascript:alert(1)" })).is_err());
        let cfg = normalize_config("webpage", &json!({ "url": "https://example.org/panel", "zoom": 900 })).unwrap();
        assert_eq!(cfg["zoom"], 300);
        assert_eq!(cfg["reload"], 0);
        assert_eq!(public_config("webpage", &cfg)["url"], "https://example.org/panel");
    }
}
