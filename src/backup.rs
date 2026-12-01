//! Sicherung der gesamten Konfiguration als JSON-Datei und deren Wiederherstellung.

use std::collections::HashSet;

use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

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

#[derive(Debug, Serialize, Deserialize)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub exported_at: String,
    pub settings: BackupSettings,
    pub displays: Vec<BackupDisplay>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupSettings {
    pub timezone: String,
    pub units: String,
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
        },
        displays,
    };
    let body = serde_json::to_string_pretty(&backup).map_err(|e| AppError::Internal(e.into()))?;
    let disposition = format!("attachment; filename=\"lumicore-sicherung-{}.json\"", now.format("%Y-%m-%d"));
    Ok((
        [(CONTENT_TYPE, "application/json; charset=utf-8".to_string()), (CONTENT_DISPOSITION, disposition)],
        body,
    )
        .into_response())
}

/// Ersetzt alle Displays, Widgets und Einstellungen durch den Inhalt einer Sicherung.
pub async fn import(State(state): State<AppState>, Json(backup): Json<Backup>) -> AppResult<Json<Value>> {
    let mut backup = validated(backup)?;
    // Fotos stecken nicht in der Sicherung: nur behalten, was auf diesem Gerät noch liegt.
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
    Ok(Json(json!({ "displays": backup.displays.len(), "widgets": new_widgets.len() })))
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
}
