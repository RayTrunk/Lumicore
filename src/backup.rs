//! Sicherung der gesamten Konfiguration als JSON-Datei und deren Wiederherstellung.

use std::collections::HashSet;
use std::io::{Cursor, Read, Write};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::api::{clean_name, clean_slug, clean_timezone, clean_title, clean_units, MAX_REFRESH_SECS};
use crate::broker::Event;
use crate::error::{AppError, AppResult};
use crate::models::{LayoutItem, Theme};
use crate::{db, media, widgets, AppState};

pub const FORMAT: &str = "lumicore-backup";
pub const VERSION: u32 = 1;
/// Lumicore arbeitet durchgehend mit einem Raster aus zwölf Spalten.
const GRID_COLS: i64 = 12;
const MAX_DISPLAYS: usize = 50;
const MAX_WIDGETS: usize = 200;
/// Obergrenze für eine hochgeladene Sicherung und für die Summe ihrer entpackten Fotos.
pub const MAX_ARCHIVE_BYTES: usize = 1024 * 1024 * 1024;
const MAX_CONFIG_BYTES: u64 = 8 * 1024 * 1024;
const CONFIG_ENTRY: &str = "lumicore.json";
const MEDIA_PREFIX: &str = "media/";

#[derive(Debug, Serialize, Deserialize)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub exported_at: String,
    pub settings: BackupSettings,
    /// Verbundene Konten samt Zugangsdaten; fehlt in Sicherungen älterer Versionen.
    #[serde(default)]
    pub accounts: Vec<BackupAccount>,
    pub displays: Vec<BackupDisplay>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupAccount {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub config: Value,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupSettings {
    pub timezone: String,
    pub units: String,
    /// Die folgenden Felder fehlen in Sicherungen älterer Versionen.
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub unsplash_key: String,
    #[serde(default)]
    pub flickr_key: String,
    #[serde(default)]
    pub europeana_key: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupDisplay {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub widgets: Vec<BackupWidget>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupWidget {
    pub widget_type: String,
    #[serde(default)]
    pub title: String,
    pub grid_x: i64,
    pub grid_y: i64,
    pub grid_w: i64,
    pub grid_h: i64,
    #[serde(default)]
    pub config: Value,
    #[serde(default)]
    pub refresh_interval_sec: i64,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default)]
    pub page: i64,
}

fn enabled_by_default() -> bool {
    true
}

/// Prüft eine Sicherung vollständig und bringt sie in die Form, in der sie gespeichert wird.
pub fn validated(mut backup: Backup) -> AppResult<Backup> {
    let bad = |message: String| AppError::BadRequest(message);
    if backup.format != FORMAT {
        return Err(bad("Die Datei ist keine Lumicore-Sicherung".into()));
    }
    if backup.version != VERSION {
        return Err(bad(format!(
            "Die Sicherung hat Version {}, diese Lumicore-Version liest nur Version {VERSION}",
            backup.version
        )));
    }
    backup.settings.timezone = clean_timezone(&backup.settings.timezone)?.to_string();
    clean_units(&backup.settings.units)?;
    let settings = &mut backup.settings;
    if !settings.language.is_empty() && !crate::api::LANGUAGES.contains(&settings.language.as_str()) {
        return Err(bad("Unbekannte Sprache".into()));
    }
    for key in [&mut settings.unsplash_key, &mut settings.flickr_key, &mut settings.europeana_key] {
        *key = crate::api::clean_api_key(key)?;
    }
    let mut account_ids = HashSet::new();
    for account in &mut backup.accounts {
        let checked = crate::accounts::validated(crate::accounts::Account {
            id: account.id.clone(),
            kind: account.kind.clone(),
            name: account.name.clone(),
            config: account.config.clone(),
        })
        .map_err(|e| bad(e.to_string()))?;
        if !account_ids.insert(checked.id.clone()) {
            return Err(bad("Die Sicherung enthält ein Konto doppelt".into()));
        }
        account.name = checked.name;
    }
    if backup.displays.is_empty() {
        return Err(bad("Die Sicherung enthält kein Display".into()));
    }
    if backup.displays.len() > MAX_DISPLAYS {
        return Err(bad(format!("Die Sicherung enthält mehr als {MAX_DISPLAYS} Displays")));
    }

    let mut slugs = HashSet::new();
    for display in &mut backup.displays {
        display.slug = clean_slug(&display.slug)?;
        display.name = clean_name(&display.name)?;
        if !slugs.insert(display.slug.clone()) {
            return Err(bad(format!("Der Kurzname „{}“ kommt mehrfach vor", display.slug)));
        }
        display.theme = display
            .theme
            .clone()
            .validated()
            .map_err(|e| bad(format!("Display „{}“: {e}", display.name)))?;
        if display.widgets.len() > MAX_WIDGETS {
            return Err(bad(format!("Display „{}“ hat mehr als {MAX_WIDGETS} Widgets", display.name)));
        }
        for widget in &mut display.widgets {
            let kind = widgets::kind(&widget.widget_type)
                .ok_or_else(|| bad(format!("Unbekannter Widget-Typ „{}“", widget.widget_type)))?;
            widget.title = clean_title(&widget.title)?;
            widget.config = widgets::normalize_config(kind.key, &widget.config)
                .map_err(|e| bad(format!("Display „{}“, {}: {e}", display.name, kind.name)))?;
            let rect = LayoutItem {
                id: 0,
                grid_x: widget.grid_x,
                grid_y: widget.grid_y,
                grid_w: widget.grid_w,
                grid_h: widget.grid_h,
            }
            .clamped(GRID_COLS, display.theme.grid_rows);
            (widget.grid_x, widget.grid_y, widget.grid_w, widget.grid_h) =
                (rect.grid_x, rect.grid_y, rect.grid_w, rect.grid_h);
            widget.page = widget.page.clamp(0, display.theme.pages - 1);
            widget.refresh_interval_sec = if widget.refresh_interval_sec <= 0 {
                kind.default_refresh
            } else {
                widget.refresh_interval_sec.clamp(kind.min_refresh, MAX_REFRESH_SECS)
            };
        }
    }
    Ok(backup)
}

/// Liefert die gesamte Konfiguration als Datei. Das Admin-Passwort ist nicht enthalten.
pub async fn export(State(state): State<AppState>) -> AppResult<Response> {
    let mut displays = Vec::new();
    for display in db::list_displays(&state.pool).await? {
        let widgets = db::list_widgets(&state.pool, display.id)
            .await?
            .into_iter()
            .map(|w| BackupWidget {
                widget_type: w.widget_type,
                title: w.title,
                grid_x: w.grid_x,
                grid_y: w.grid_y,
                grid_w: w.grid_w,
                grid_h: w.grid_h,
                config: w.config,
                refresh_interval_sec: w.refresh_interval_sec,
                enabled: w.enabled,
                page: w.page,
            })
            .collect();
        displays.push(BackupDisplay { slug: display.slug, name: display.name, theme: display.theme, widgets });
    }
    let now = Utc::now();
    let backup = Backup {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: now.to_rfc3339_opts(SecondsFormat::Secs, true),
        settings: BackupSettings {
            timezone: db::get_setting(&state.pool, "timezone").await?.unwrap_or_else(|| "UTC".into()),
            units: db::get_setting(&state.pool, "units").await?.unwrap_or_else(|| "metric".into()),
            language: db::get_setting(&state.pool, "language").await?.unwrap_or_default(),
            unsplash_key: db::get_setting(&state.pool, "unsplash_key").await?.unwrap_or_default(),
            flickr_key: db::get_setting(&state.pool, "flickr_key").await?.unwrap_or_default(),
            europeana_key: db::get_setting(&state.pool, "europeana_key").await?.unwrap_or_default(),
        },
        accounts: db::list_accounts(&state.pool)
            .await?
            .into_iter()
            .map(|a| BackupAccount { id: a.id, kind: a.kind, name: a.name, config: a.config })
            .collect(),
        displays,
    };
    let mut photos = Vec::new();
    for name in referenced_photos(&backup) {
        // Fehlt eine Datei, bleibt sie einfach weg; der Rest der Sicherung ist trotzdem brauchbar.
        if let Ok(bytes) = tokio::fs::read(state.media_dir.join(&name)).await {
            photos.push((name, bytes));
        }
    }
    let body = tokio::task::spawn_blocking(move || pack(&backup, &photos))
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    let disposition = format!("attachment; filename=\"lumicore-sicherung-{}.zip\"", now.format("%Y-%m-%d"));
    Ok(([(CONTENT_TYPE, "application/zip".to_string()), (CONTENT_DISPOSITION, disposition)], body).into_response())
}

/// Namen aller Fotos, auf die die Foto-Widgets einer Sicherung verweisen, ohne Dopplungen.
fn referenced_photos(backup: &Backup) -> Vec<String> {
    let mut seen = HashSet::new();
    // Eigene Hintergrundbilder gehören ebenso in die Sicherung wie die Fotos der Widgets.
    let backgrounds = backup.displays.iter().map(|display| display.theme.bg_image.clone());
    let photos = backup
        .displays
        .iter()
        .flat_map(|display| &display.widgets)
        .filter(|widget| widget.widget_type == "photos")
        .flat_map(|widget| media::photo_names(&widget.config));
    backgrounds
        .chain(photos)
        .filter(|name| media::is_media_name(name) && seen.insert(name.clone()))
        .collect()
}

/// Baut das Archiv: die Konfiguration als `lumicore.json`, die Fotos unter `media/`.
fn pack(backup: &Backup, photos: &[(String, Vec<u8>)]) -> anyhow::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(CONFIG_ENTRY, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated))?;
    zip.write_all(serde_json::to_string_pretty(backup)?.as_bytes())?;
    // Bilder sind bereits komprimiert; erneutes Packen kostet nur Rechenzeit.
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, bytes) in photos {
        zip.start_file(format!("{MEDIA_PREFIX}{name}"), stored)?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Inhalt einer Sicherungsdatei: die Konfiguration und die mitgelieferten Fotos.
#[derive(Debug)]
struct Unpacked {
    backup: Backup,
    photos: Vec<(String, Vec<u8>)>,
}

/// Liest eine Sicherung. Neben dem Archiv wird auch die reine JSON-Datei angenommen,
/// etwa aus einer älteren Version oder von Hand aus dem Archiv herausgelöst.
fn unpack(bytes: &[u8]) -> AppResult<Unpacked> {
    let not_a_backup = || AppError::BadRequest("Die Datei ist keine Lumicore-Sicherung".into());
    let damaged = || AppError::BadRequest("Die Sicherung ist beschädigt".into());
    if !bytes.starts_with(b"PK") {
        let backup = serde_json::from_slice(bytes).map_err(|_| not_a_backup())?;
        return Ok(Unpacked { backup, photos: Vec::new() });
    }

    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| not_a_backup())?;
    let backup: Backup = {
        let entry = archive.by_name(CONFIG_ENTRY).map_err(|_| not_a_backup())?;
        let mut text = Vec::new();
        entry.take(MAX_CONFIG_BYTES).read_to_end(&mut text).map_err(|_| damaged())?;
        serde_json::from_slice(&text).map_err(|_| not_a_backup())?
    };

    let mut photos = Vec::new();
    let mut total = 0usize;
    for name in referenced_photos(&backup) {
        let Ok(entry) = archive.by_name(&format!("{MEDIA_PREFIX}{name}")) else {
            continue;
        };
        // Die Obergrenzen gelten für den entpackten Inhalt, nicht für die Angabe im Archiv.
        let mut data = Vec::new();
        entry
            .take(media::MAX_PHOTO_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| damaged())?;
        total += data.len();
        if total > MAX_ARCHIVE_BYTES {
            return Err(AppError::BadRequest("Die Sicherung enthält zu viele Fotos".into()));
        }
        // Zu große Dateien und solche, die kein Bild des genannten Formats sind, bleiben weg.
        if data.len() <= media::MAX_PHOTO_BYTES && media::matches_name(&name, &data) {
            photos.push((name, data));
        }
    }
    Ok(Unpacked { backup, photos })
}

#[derive(Deserialize)]
pub struct ImportQuery {
    /// `true` prüft die Datei nur und meldet ihren Inhalt, ohne etwas zu ändern.
    #[serde(default)]
    preview: bool,
}

/// Ersetzt alle Displays, Widgets und Einstellungen durch den Inhalt einer Sicherung
/// und legt die mitgelieferten Fotos ab. Der Anfragekörper ist die Sicherungsdatei.
pub async fn import(
    State(state): State<AppState>,
    Query(query): Query<ImportQuery>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let unpacked = tokio::task::spawn_blocking(move || unpack(&body))
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    let mut backup = validated(unpacked.backup)?;
    if query.preview {
        return Ok(Json(json!({
            "exported_at": backup.exported_at,
            "displays": backup.displays.len(),
            "widgets": backup.displays.iter().map(|d| d.widgets.len()).sum::<usize>(),
            "photos": unpacked.photos.len(),
        })));
    }

    for (name, bytes) in &unpacked.photos {
        media::store(&state.media_dir, name, bytes)
            .await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("Foto konnte nicht gespeichert werden: {e}")))?;
    }
    for display in &mut backup.displays {
        let name = &display.theme.bg_image;
        if !name.is_empty() && !tokio::fs::try_exists(state.media_dir.join(name)).await.unwrap_or(false) {
            display.theme.bg_image.clear();
        }
    }
    // Fotos, die weder in der Sicherung noch auf diesem Gerät liegen, fallen aus den Listen.
    for widget in backup.displays.iter_mut().flat_map(|d| d.widgets.iter_mut()) {
        if widget.widget_type == "photos" {
            media::retain_existing(&state.media_dir, &mut widget.config).await;
        }
    }
    let old_widgets = db::all_widgets(&state.pool).await?;
    let old_displays = db::list_displays(&state.pool).await?;

    // Laufende Abrufe anhalten, damit keiner mehr in Zeilen schreibt, die gleich verschwinden.
    for widget in &old_widgets {
        state.broker.unschedule(widget.id);
    }
    if let Err(e) = db::replace_all(&state.pool, &backup).await {
        for widget in &old_widgets {
            state.broker.schedule(widget);
        }
        return Err(e.into());
    }
    for widget in &old_widgets {
        state.broker.forget(widget.id).await;
    }
    let new_widgets = db::all_widgets(&state.pool).await?;
    for widget in &new_widgets {
        state.broker.schedule(widget);
    }
    // Verbundene Displays kennen nur ihre alte ID: neu laden lassen, sie melden sich per Kurzname wieder an.
    for display in &old_displays {
        state.broker.publish(Event::Reload { display_id: display.id });
    }
    media::collect_garbage(&state).await;
    Ok(Json(json!({
        "displays": backup.displays.len(),
        "widgets": new_widgets.len(),
        "photos": unpacked.photos.len(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "format": FORMAT,
            "version": VERSION,
            "settings": { "timezone": "Europe/Vienna", "units": "metric" },
            "displays": [{
                "slug": "Flur",
                "name": " Flur ",
                "theme": { "grid_rows": 6 },
                "widgets": [{
                    "widget_type": "weather",
                    "grid_x": 10, "grid_y": 5, "grid_w": 5, "grid_h": 3,
                    "config": { "location": "Wien" },
                    "refresh_interval_sec": 5
                }]
            }]
        })
    }

    fn check(value: Value) -> AppResult<Backup> {
        validated(serde_json::from_value(value).expect("Testdaten passen zum Format"))
    }

    #[test]
    fn backup_is_normalized() {
        let backup = check(sample()).unwrap();
        let display = &backup.displays[0];
        assert_eq!((display.slug.as_str(), display.name.as_str()), ("flur", "Flur"));
        let widget = &display.widgets[0];
        // Zurück ins Raster aus 12 × 6 Zellen geschoben, Intervall auf das Minimum angehoben.
        assert_eq!((widget.grid_x, widget.grid_y, widget.grid_w, widget.grid_h), (7, 3, 5, 3));
        assert_eq!(widget.refresh_interval_sec, 300);
        assert_eq!(widget.config["forecast_days"], 4);
        assert!(widget.enabled);
    }

    #[test]
    fn broken_backups_are_rejected() {
        let mut other_format = sample();
        other_format["format"] = json!("something-else");
        assert!(check(other_format).is_err());

        let mut newer = sample();
        newer["version"] = json!(2);
        assert!(check(newer).is_err());

        let mut no_displays = sample();
        no_displays["displays"] = json!([]);
        assert!(check(no_displays).is_err());

        let mut duplicate = sample();
        let first = duplicate["displays"][0].clone();
        duplicate["displays"].as_array_mut().unwrap().push(first);
        assert!(check(duplicate).is_err());

        let mut unknown_widget = sample();
        unknown_widget["displays"][0]["widgets"][0]["widget_type"] = json!("teleporter");
        assert!(check(unknown_widget).is_err());

        let mut bad_zone = sample();
        bad_zone["settings"]["timezone"] = json!("Mars/Olympus");
        assert!(check(bad_zone).is_err());
    }

    const JPEG: &str = "0123456789abcdef0123456789abcdef.jpg";
    const FAKE: &str = "fedcba9876543210fedcba9876543210.jpg";
    const MISSING: &str = "00000000000000000000000000000000.png";

    fn with_photos() -> Backup {
        let mut value = sample();
        value["displays"][0]["widgets"] = json!([{
            "widget_type": "photos",
            "grid_x": 0, "grid_y": 0, "grid_w": 4, "grid_h": 3,
            "config": { "photos": [JPEG, FAKE, MISSING] }
        }]);
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn archive_carries_config_and_photos() {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let photos = vec![
            (JPEG.to_string(), jpeg.clone()),
            // Trägt die Endung .jpg, ist aber kein Bild: darf beim Einlesen nicht übernommen werden.
            (FAKE.to_string(), b"<html></html>".to_vec()),
        ];
        let archive = pack(&with_photos(), &photos).unwrap();
        assert!(archive.starts_with(b"PK"));

        let unpacked = unpack(&archive).unwrap();
        assert_eq!(unpacked.backup.displays[0].slug, "Flur");
        assert_eq!(unpacked.photos, vec![(JPEG.to_string(), jpeg)]);
    }

    #[test]
    fn plain_json_is_accepted_and_garbage_is_not() {
        let json = serde_json::to_vec(&with_photos()).unwrap();
        let unpacked = unpack(&json).unwrap();
        assert_eq!(unpacked.backup.format, FORMAT);
        assert!(unpacked.photos.is_empty());

        assert!(unpack(b"das ist keine Sicherung").is_err());
        assert!(unpack(b"PK\x03\x04 kaputtes Archiv").is_err());
        // Ein gültiges Archiv ohne lumicore.json ist ebenfalls keine Sicherung.
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("anderes.txt", SimpleFileOptions::default()).unwrap();
        zip.write_all(b"hallo").unwrap();
        assert!(unpack(&zip.finish().unwrap().into_inner()).is_err());
    }
}
