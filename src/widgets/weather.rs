use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::{read_limited, FetchCtx};

const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";
const GEOCODE_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const MAX_BYTES: usize = 2 * 1024 * 1024;

pub async fn fetch(ctx: &FetchCtx, cfg: &Value) -> Result<Value> {
    let latitude = cfg["latitude"].as_f64().context("Breitengrad fehlt")?;
    let longitude = cfg["longitude"].as_f64().context("Längengrad fehlt")?;
    let fahrenheit = cfg["units"].as_str() == Some("fahrenheit");
    let days = cfg["forecast_days"].as_i64().unwrap_or(4).clamp(0, 7) as usize;

    let query = [
        ("latitude", latitude.to_string()),
        ("longitude", longitude.to_string()),
        (
            "current",
            "temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,is_day,wind_speed_10m".to_string(),
        ),
        (
            "daily",
            "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max".to_string(),
        ),
        ("temperature_unit", if fahrenheit { "fahrenheit" } else { "celsius" }.to_string()),
        ("wind_speed_unit", if fahrenheit { "mph" } else { "kmh" }.to_string()),
        ("timezone", "auto".to_string()),
        ("forecast_days", days.max(1).to_string()),
    ];
    let bytes = read_limited(ctx.http.get(FORECAST_URL).query(&query), MAX_BYTES)
        .await
        .context("Open-Meteo")?;
    let body: Value = serde_json::from_slice(&bytes).context("Antwort von Open-Meteo ist kein gültiges JSON")?;

    let current = &body["current"];
    let temperature = current["temperature_2m"]
        .as_f64()
        .context("Open-Meteo lieferte keine aktuelle Temperatur")?;
    let code = current["weather_code"].as_i64().unwrap_or(-1);
    let is_day = current["is_day"].as_i64().unwrap_or(1) == 1;

    let daily = &body["daily"];
    let dates = daily["time"].as_array().cloned().unwrap_or_default();
    let forecast: Vec<Value> = dates
        .iter()
        .enumerate()
        .take(days)
        .map(|(i, date)| {
            let day_code = daily["weather_code"][i].as_i64().unwrap_or(-1);
            json!({
                "date": date,
                "code": day_code,
                "icon": icon(day_code, true),
                "description": describe(day_code),
                "max": daily["temperature_2m_max"][i],
                "min": daily["temperature_2m_min"][i],
                "precipitation": daily["precipitation_probability_max"][i],
            })
        })
        .collect();

    Ok(json!({
        "location": cfg["location"].as_str().unwrap_or(""),
        "unit": if fahrenheit { "°F" } else { "°C" },
        "wind_unit": if fahrenheit { "mph" } else { "km/h" },
        "current": {
            "temperature": temperature,
            "apparent": current["apparent_temperature"],
            "humidity": current["relative_humidity_2m"],
            "wind": current["wind_speed_10m"],
            "code": code,
            "icon": icon(code, is_day),
            "description": describe(code),
            "is_day": is_day,
            "max": daily["temperature_2m_max"][0],
            "min": daily["temperature_2m_min"][0],
        },
        "daily": forecast,
    }))
}

/// Ortssuche über die Geocoding-API von Open-Meteo.
pub async fn geocode(http: &reqwest::Client, query: &str, lang: &str) -> Result<Vec<Value>> {
    let params = [("name", query), ("count", "8"), ("language", lang), ("format", "json")];
    let bytes = read_limited(http.get(GEOCODE_URL).query(&params), MAX_BYTES)
        .await
        .context("Open-Meteo Geocoding")?;
    let body: Value = serde_json::from_slice(&bytes).context("Antwort der Ortssuche ist kein gültiges JSON")?;
    let results = body["results"].as_array().cloned().unwrap_or_default();
    Ok(results
        .iter()
        .filter_map(|r| {
            let name = r["name"].as_str()?;
            let latitude = r["latitude"].as_f64()?;
            let longitude = r["longitude"].as_f64()?;
            let region: Vec<&str> = [r["admin1"].as_str(), r["country"].as_str()]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty() && *part != name)
                .collect();
            Some(json!({
                "name": name,
                "region": region.join(", "),
                "latitude": latitude,
                "longitude": longitude,
                "timezone": r["timezone"].as_str().unwrap_or(""),
            }))
        })
        .collect())
}

/// Ordnet einen WMO-Wettercode einem Icon des Frontends zu.
fn icon(code: i64, is_day: bool) -> &'static str {
    match code {
        0 => if is_day { "clear-day" } else { "clear-night" },
        1 | 2 => if is_day { "partly-day" } else { "partly-night" },
        3 => "cloudy",
        45 | 48 => "fog",
        51..=57 => "drizzle",
        61..=65 | 80..=82 => "rain",
        66 | 67 => "sleet",
        71..=77 | 85 | 86 => "snow",
        95..=99 => "thunder",
        _ => "cloudy",
    }
}

fn describe(code: i64) -> &'static str {
    match code {
        0 => "Klar",
        1 => "Überwiegend klar",
        2 => "Leicht bewölkt",
        3 => "Bedeckt",
        45 => "Nebel",
        48 => "Reifnebel",
        51 => "Leichter Nieselregen",
        53 => "Nieselregen",
        55 => "Starker Nieselregen",
        56 | 57 => "Gefrierender Nieselregen",
        61 => "Leichter Regen",
        63 => "Regen",
        65 => "Starker Regen",
        66 | 67 => "Gefrierender Regen",
        71 => "Leichter Schneefall",
        73 => "Schneefall",
        75 => "Starker Schneefall",
        77 => "Schneegriesel",
        80 => "Leichte Regenschauer",
        81 => "Regenschauer",
        82 => "Heftige Regenschauer",
        85 | 86 => "Schneeschauer",
        95 => "Gewitter",
        96 | 99 => "Gewitter mit Hagel",
        _ => "Unbekannt",
    }
}
