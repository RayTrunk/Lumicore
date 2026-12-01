//! Hochgeladene Fotos. Sie liegen als Dateien in einem Ordner neben der Datenbank;
//! welche Fotos zu einem Widget gehören, steht in dessen Konfiguration.

use std::collections::HashSet;
use std::path::Path as FsPath;
use std::time::{Duration, SystemTime};

use argon2::password_hash::rand_core::{OsRng, RngCore};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::api::{admin_widget, require_widget};
use crate::broker::Event;
use crate::error::{AppError, AppResult};
use crate::{db, AppState};

pub const MAX_PHOTO_BYTES: usize = 15 * 1024 * 1024;
pub const MAX_PHOTOS: usize = 200;
/// Frisch hochgeladene Dateien bleiben beim Aufräumen so lange unangetastet.
const GRACE: Duration = Duration::from_secs(600);

const TYPES: &[(&str, &str)] = &[
    ("jpg", "image/jpeg"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("avif", "image/avif"),
];

/// Uploads und Löschungen ändern die Fotoliste eines Widgets nacheinander, nie gleichzeitig.
static PHOTO_LIST: Mutex<()> = Mutex::const_new(());

/// Dateinamen bestehen aus 32 Hex-Zeichen und einer bekannten Endung. Alles andere
/// wird abgewiesen, damit kein Pfad aus dem Medienordner herausführen kann.
pub fn is_media_name(name: &str) -> bool {
    name.split_once('.').is_some_and(|(stem, ext)| {
        stem.len() == 32
            && stem.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && TYPES.iter().any(|(known, _)| *known == ext)
    })
}

/// Erkennt das Bildformat am Dateianfang; dem Content-Type des Browsers wird nicht vertraut.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"avif" | b"avis") {
        Some("avif")
    } else {
        None
    }
}

/// Prüft, ob der Inhalt zum Format passt, das die Endung des Namens verspricht.
pub fn matches_name(name: &str, bytes: &[u8]) -> bool {
    is_media_name(name) && name.rsplit_once('.').map(|(_, ext)| ext) == sniff(bytes)
}

/// Legt ein Foto unter seinem Namen ab. Erst vollständig schreiben, dann umbenennen:
/// ein Display sieht nie ein halbes Bild. Vorhandene Dateien bleiben, wie sie sind,
/// denn hinter einem Namen steckt immer derselbe Inhalt.
pub async fn store(dir: &FsPath, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let target = dir.join(name);
    if tokio::fs::try_exists(&target).await? {
        return Ok(());
    }
    let partial = dir.join(format!("{name}.part"));
    tokio::fs::write(&partial, bytes).await?;
    if let Err(e) = tokio::fs::rename(&partial, &target).await {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(e);
    }
    Ok(())
}

pub fn new_name(ext: &str) -> String {
    let mut random = [0u8; 16];
    OsRng.fill_bytes(&mut random);
    let stem: String = random.iter().map(|b| format!("{b:02x}")).collect();
    format!("{stem}.{ext}")
}

/// Die Fotoliste aus der Konfiguration eines Foto-Widgets.
pub fn photo_names(config: &Value) -> Vec<String> {
    config["photos"]
        .as_array()
        .map(|items| items.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// Entfernt Einträge, deren Datei es auf diesem Gerät nicht gibt (z. B. nach dem
/// Einspielen einer Sicherung von einem anderen Gerät).
pub async fn retain_existing(dir: &FsPath, config: &mut Value) {
    let mut kept = Vec::new();
    for name in photo_names(config) {
        if is_media_name(&name) && tokio::fs::try_exists(dir.join(&name)).await.unwrap_or(false) {
            kept.push(name);
        }
    }
    if config.is_object() {
        config["photos"] = json!(kept);
    }
}

/// `GET /media/{name}` – ohne Anmeldung, weil Displays die Bilder laden. Die Namen
/// sind zufällig und nicht zu erraten.
pub async fn serve(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    if !is_media_name(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mime = name
        .rsplit_once('.')
        .and_then(|(_, ext)| TYPES.iter().find(|(known, _)| *known == ext))
        .map(|(_, mime)| *mime)
        .unwrap_or("application/octet-stream");
    match tokio::fs::read(state.media_dir.join(&name)).await {
        Ok(bytes) => (
            [
                (CONTENT_TYPE, mime),
                // Der Inhalt hinter einem Namen ändert sich nie.
                (CACHE_CONTROL, "public, max-age=31536000, immutable"),
                (X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn save_photos(state: &AppState, widget_id: i64, change: impl FnOnce(&mut Vec<String>)) -> AppResult<Json<Value>> {
    let mut widget = require_widget(state, widget_id).await?;
    let mut names = photo_names(&widget.config);
    change(&mut names);
    if !widget.config.is_object() {
        widget.config = json!({});
    }
    widget.config["photos"] = json!(names);
    db::update_widget(&state.pool, &widget).await?;
    state.broker.publish(Event::Layout { display_id: widget.display_id });
    Ok(Json(admin_widget(state, &widget)))
}

/// `POST /api/widgets/{id}/photos` – der Anfragekörper ist die Bilddatei.
pub async fn upload(State(state): State<AppState>, Path(id): Path<i64>, body: Bytes) -> AppResult<Json<Value>> {
    let ext = sniff(&body).ok_or_else(|| {
        AppError::BadRequest("Kein unterstütztes Bildformat. Möglich sind JPEG, PNG, WebP, GIF und AVIF.".into())
    })?;

    let _guard = PHOTO_LIST.lock().await;
    let widget = require_widget(&state, id).await?;
    if widget.widget_type != "photos" {
        return Err(AppError::BadRequest("Dieses Widget zeigt keine Fotos".into()));
    }
    if photo_names(&widget.config).len() >= MAX_PHOTOS {
        return Err(AppError::BadRequest(format!("Ein Widget fasst höchstens {MAX_PHOTOS} Fotos")));
    }

    let name = new_name(ext);
    let dir = state.media_dir.as_path();
    store(dir, &name, &body)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("Foto konnte nicht gespeichert werden: {e}")))?;

    let stored = name.clone();
    let result = save_photos(&state, id, move |names| names.push(stored)).await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(dir.join(&name)).await;
    }
    result
}

/// `DELETE /api/widgets/{id}/photos/{name}`
pub async fn remove(State(state): State<AppState>, Path((id, name)): Path<(i64, String)>) -> AppResult<Json<Value>> {
    if !is_media_name(&name) {
        return Err(AppError::NotFound("Foto nicht gefunden".into()));
    }
    let _guard = PHOTO_LIST.lock().await;
    let widget = require_widget(&state, id).await?;
    if !photo_names(&widget.config).contains(&name) {
        return Err(AppError::NotFound("Foto nicht gefunden".into()));
    }
    let gone = name.clone();
    let result = save_photos(&state, id, move |names| names.retain(|n| *n != gone)).await?;
    if let Err(e) = tokio::fs::remove_file(state.media_dir.join(&name)).await {
        tracing::warn!(error = %e, "Foto konnte nicht gelöscht werden");
    }
    Ok(result)
}

/// Löscht Dateien, auf die kein Widget mehr verweist, etwa nach dem Löschen eines
/// Widgets oder Displays. Fehler werden nur protokolliert.
pub async fn collect_garbage(state: &AppState) {
    let _guard = PHOTO_LIST.lock().await;
    let widgets = match db::all_widgets(&state.pool).await {
        Ok(widgets) => widgets,
        Err(e) => return tracing::warn!(error = %e, "Fotos konnten nicht aufgeräumt werden"),
    };
    let mut used: HashSet<String> = widgets.iter().flat_map(|w| photo_names(&w.config)).collect();
    used.extend(crate::background::used_names(&state.pool).await);
    let Ok(mut entries) = tokio::fs::read_dir(state.media_dir.as_path()).await else {
        // Ohne Medienordner gibt es nichts aufzuräumen.
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = is_media_name(&name) || name.strip_suffix(".part").is_some_and(is_media_name);
        if !ours || used.contains(&name) {
            continue;
        }
        let fresh = entry
            .metadata()
            .await
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_none_or(|age| age < GRACE);
        if fresh {
            continue;
        }
        if let Err(e) = tokio::fs::remove_file(entry.path()).await {
            tracing::warn!(error = %e, file = %name, "Verwaistes Foto konnte nicht gelöscht werden");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_generated_names_are_accepted() {
        assert!(is_media_name("0123456789abcdef0123456789abcdef.jpg"));
        assert!(is_media_name(&new_name("webp")));
        assert!(!is_media_name("0123456789ABCDEF0123456789abcdef.jpg"));
        assert!(!is_media_name("0123456789abcdef0123456789abcdef.exe"));
        assert!(!is_media_name("../0123456789abcdef0123456789abcdef.jpg"));
        assert!(!is_media_name("0123456789abcdef0123456789abcdef.jpg.part"));
        assert!(!is_media_name("kurz.jpg"));
    }

    #[test]
    fn image_formats_are_recognized_by_content() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]), Some("jpg"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(sniff(b"GIF89a...."), Some("gif"));
        assert_eq!(sniff(b"RIFF\x10\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff(b"\0\0\0\x1cftypavif\0\0\0\0"), Some("avif"));
        assert_eq!(sniff(b"<svg xmlns='http://www.w3.org/2000/svg'>"), None);
        assert_eq!(sniff(b"<!doctype html>"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn photo_list_is_read_from_config() {
        let config = json!({ "photos": ["a.jpg", 7, "b.png"], "interval": 30 });
        assert_eq!(photo_names(&config), vec!["a.jpg", "b.png"]);
        assert!(photo_names(&json!({})).is_empty());
    }
}
