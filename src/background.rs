//! Hintergrundbild eines Displays: ein eigenes Foto oder ein Bild des Tages
//! (Bing, Wikimedia Commons). Der Server lädt die Bilder und liefert sie selbst aus;
//! der Browser des Displays spricht nie mit einem Drittanbieter.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::broker::Event;
use crate::error::{AppError, AppResult};
use crate::models::{Display, Theme};
use crate::widgets::read_limited;
use crate::{db, media, AppState};

pub const SOURCES: &[&str] = &["none", "upload", "bing", "wikimedia"];
/// Quellen, die täglich ein neues Bild liefern.
const DAILY: &[&str] = &["bing", "wikimedia"];
const CHECK_EVERY: Duration = Duration::from_secs(3600);
const META_BYTES: usize = 4 * 1024 * 1024;

fn setting_key(source: &str) -> String {
    format!("background_{source}")
}

/// Was eine Quelle heute anbietet: woran man das Bild wiedererkennt, wo es liegt
/// und wie der Bildnachweis lautet.
struct Offer {
    key: String,
    urls: Vec<String>,
    credit: String,
}

async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value> {
    let bytes = read_limited(http.get(url).header("Accept", "application/json"), META_BYTES).await?;
    serde_json::from_slice(&bytes).context("Die Quelle antwortet nicht mit JSON")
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
    let artist = image["artist"]["text"].as_str().unwrap_or("").trim();
    let license = image["license"]["type"].as_str().unwrap_or("").trim();
    let credit: Vec<&str> = [artist, license, "Wikimedia Commons"].into_iter().filter(|part| !part.is_empty()).collect();
    Ok(Offer { key: title.to_string(), urls, credit: credit.join(" · ") })
}

async fn offer(http: &reqwest::Client, source: &str) -> Result<Offer> {
    match source {
        "bing" => {
            let url = "https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=1&mkt=de-DE";
            bing_offer(&get_json(http, url).await?)
        }
        "wikimedia" => {
            let url = format!(
                "https://api.wikimedia.org/feed/v1/wikipedia/de/featured/{}",
                Utc::now().format("%Y/%m/%d")
            );
            wikimedia_offer(&get_json(http, &url).await?)
        }
        other => bail!("Unbekannte Bildquelle „{other}“"),
    }
}

async fn stored(pool: &SqlitePool, source: &str) -> Option<Value> {
    let text = db::get_setting(pool, &setting_key(source)).await.ok().flatten()?;
    serde_json::from_str::<Value>(&text).ok()
}

/// Lädt das heutige Bild einer Quelle, falls es noch nicht vorliegt. `true`, wenn es neu ist.
async fn update_source(state: &AppState, source: &str) -> Result<bool> {
    let http = state.broker.http();
    let offer = offer(http, source).await?;
    let known = stored(&state.pool, source).await;
    if let Some(known) = &known {
        let name = known["name"].as_str().unwrap_or("");
        let present = tokio::fs::try_exists(state.media_dir.join(name)).await.unwrap_or(false);
        if known["key"] == offer.key.as_str() && media::is_media_name(name) && present {
            return Ok(false);
        }
    }

    let mut last_error = anyhow!("Die Quelle nennt keine Bildadresse");
    for url in &offer.urls {
        let bytes = match read_limited(http.get(url), media::MAX_PHOTO_BYTES).await {
            Ok(bytes) => bytes,
            Err(e) => {
                last_error = e;
                continue;
            }
        };
        // Manche Tagesbilder sind Grafiken oder Videos; nur echte Bilder werden übernommen.
        let Some(ext) = media::sniff(&bytes) else {
            last_error = anyhow!("Die Quelle liefert kein unterstütztes Bildformat");
            continue;
        };
        let name = media::new_name(ext);
        media::store(&state.media_dir, &name, &bytes)
            .await
            .context("Bild konnte nicht gespeichert werden")?;
        let entry = json!({ "key": offer.key, "name": name, "credit": offer.credit });
        db::set_setting(&state.pool, &setting_key(source), &entry.to_string()).await?;
        return Ok(true);
    }
    Err(last_error)
}

/// Aktualisiert alle Tagesbilder, die mindestens ein Display verwendet, und meldet
/// neue Bilder an die betroffenen Displays.
pub async fn refresh(state: &AppState) {
    let displays = match db::list_displays(&state.pool).await {
        Ok(displays) => displays,
        Err(e) => return tracing::warn!(error = %e, "Hintergrundbilder konnten nicht geprüft werden"),
    };
    let mut changed = false;
    for source in DAILY {
        let users: Vec<&Display> = displays.iter().filter(|d| d.theme.bg_source == *source).collect();
        if users.is_empty() {
            continue;
        }
        match update_source(state, source).await {
            Ok(true) => {
                changed = true;
                for display in users {
                    state.broker.publish(Event::Layout { display_id: display.id });
                }
            }
            Ok(false) => {}
            // Das bisherige Bild bleibt stehen; der nächste Versuch folgt in einer Stunde.
            Err(e) => tracing::warn!(source, error = %format!("{e:#}"), "Bild des Tages konnte nicht geladen werden"),
        }
    }
    if changed {
        media::collect_garbage(state).await;
    }
}

/// Prüft stündlich, ob es ein neues Bild des Tages gibt.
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
    let (name, credit) = match theme.bg_source.as_str() {
        "upload" => (theme.bg_image.clone(), String::new()),
        source if DAILY.contains(&source) => {
            let entry = stored(pool, source).await?;
            (entry["name"].as_str()?.to_string(), entry["credit"].as_str().unwrap_or("").to_string())
        }
        _ => return None,
    };
    media::is_media_name(&name).then(|| json!({ "url": format!("/media/{name}"), "credit": credit }))
}

/// Dateien, die als Hintergrund dienen und beim Aufräumen bleiben müssen.
pub async fn used_names(pool: &SqlitePool) -> Vec<String> {
    let mut names: Vec<String> = db::list_displays(pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|display| display.theme.bg_image)
        .filter(|name| !name.is_empty())
        .collect();
    for source in DAILY {
        if let Some(name) = stored(pool, source).await.and_then(|entry| entry["name"].as_str().map(str::to_string)) {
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
}
