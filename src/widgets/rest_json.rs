use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use super::{read_limited, FetchCtx};

const MAX_BYTES: usize = 2 * 1024 * 1024;

pub async fn fetch(ctx: &FetchCtx, cfg: &Value) -> Result<Value> {
    let url = cfg["url"].as_str().unwrap_or("");
    if url.is_empty() {
        bail!("Keine URL hinterlegt");
    }
    let headers = parse_headers(cfg["headers"].as_str().unwrap_or("")).map_err(|e| anyhow!(e))?;

    let mut request = ctx.http.get(url).header("Accept", "application/json");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let bytes = read_limited(request, MAX_BYTES).await?;
    let body: Value = serde_json::from_slice(&bytes).context("Antwort ist kein gültiges JSON")?;

    let path = cfg["json_path"].as_str().unwrap_or("");
    let value = extract(&body, path).ok_or_else(|| anyhow!("JSON-Pfad „{path}“ nicht gefunden"))?;

    let number = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    };
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Null => "–".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => {
            let compact = other.to_string();
            if compact.chars().count() > 120 {
                format!("{}…", compact.chars().take(120).collect::<String>())
            } else {
                compact
            }
        }
    };

    let threshold = cfg["threshold"].as_str().unwrap_or("").replace(',', ".").parse::<f64>().ok();
    let alert = match (number, threshold) {
        (Some(n), Some(t)) => {
            if cfg["threshold_mode"].as_str() == Some("below") {
                n < t
            } else {
                n > t
            }
        }
        _ => false,
    };

    Ok(json!({ "number": number, "text": text, "alert": alert }))
}

/// Liest „Name: Wert“-Zeilen. Leere Zeilen werden übersprungen.
pub fn parse_headers(raw: &str) -> Result<Vec<(String, String)>, String> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (name, value) = line
                .split_once(':')
                .ok_or_else(|| format!("Header ohne Doppelpunkt: {}", line.chars().take(40).collect::<String>()))?;
            let name = name.trim();
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
                return Err(format!("Ungültiger Header-Name: {name}"));
            }
            Ok((name.to_string(), value.trim().to_string()))
        })
        .collect()
}

/// Folgt einem Pfad wie `data.sensors[0].temperature` oder `data.sensors.0.temperature`.
pub fn extract<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let normalized = path.replace('[', ".").replace(']', "");
    let mut current = root;
    for segment in normalized.split('.').map(str::trim).filter(|s| !s.is_empty()) {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_nested_values() {
        let body = json!({ "state": "21.5", "data": { "items": [{ "t": 3 }, { "t": 7.25 }] } });
        assert_eq!(extract(&body, "state"), Some(&json!("21.5")));
        assert_eq!(extract(&body, "data.items[1].t"), Some(&json!(7.25)));
        assert_eq!(extract(&body, "data.items.0.t"), Some(&json!(3)));
        assert_eq!(extract(&body, ""), Some(&body));
        assert_eq!(extract(&body, "data.missing"), None);
        assert_eq!(extract(&body, "data.items[5]"), None);
    }

    #[test]
    fn parses_headers() {
        let headers = parse_headers("Authorization: Bearer a:b\n\n X-Api-Key:  42 ").unwrap();
        assert_eq!(
            headers,
            vec![
                ("Authorization".to_string(), "Bearer a:b".to_string()),
                ("X-Api-Key".to_string(), "42".to_string())
            ]
        );
        assert!(parse_headers("kein header").is_err());
    }
}
