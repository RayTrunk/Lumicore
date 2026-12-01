use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Path, Query, Request, State};
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::broker::Event;
use crate::error::{AppError, AppResult};
use crate::models::{Display, LayoutItem, Theme, Widget, FONT_FAMILIES};
use crate::{db, widgets, AppState};

const PASSWORD_KEY: &str = "admin_password_hash";
const MAX_REFRESH_SECS: i64 = 7 * 24 * 3600;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/meta", get(meta))
        .route("/displays", get(list_displays).post(create_display))
        .route("/displays/{id}", get(get_display).put(update_display).delete(delete_display))
        .route("/displays/{id}/widgets", get(list_widgets).post(create_widget))
        .route("/displays/{id}/layout", put(update_layout))
        .route("/displays/{id}/reload", post(reload_display))
        .route("/widgets/{id}", put(update_widget).delete(delete_widget))
        .route("/widgets/{id}/refresh", post(refresh_widget))
        .route("/geocode", get(geocode))
        .route("/settings", get(get_settings).put(update_settings))
}

// ------------------------------------------------------------- Anmeldung

/// Schützt Admin-Oberfläche und API per HTTP Basic Auth, sobald ein Passwort gesetzt ist.
pub async fn require_admin(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let hash = match db::get_setting(&state.pool, PASSWORD_KEY).await {
        Ok(Some(hash)) => hash,
        Ok(None) => return next.run(request).await,
        Err(e) => return AppError::from(e).into_response(),
    };
    let header = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Some(header) = header {
        if is_authorized(&state, header, hash).await {
            return next.run(request).await;
        }
    }
    (
        StatusCode::UNAUTHORIZED,
        [(WWW_AUTHENTICATE, "Basic realm=\"Lumicore Admin\", charset=\"UTF-8\"")],
        "Anmeldung erforderlich",
    )
        .into_response()
}

async fn is_authorized(state: &AppState, header: String, hash: String) -> bool {
    let key = (header, hash);
    if state.auth_cache.lock().map(|c| c.as_ref() == Some(&key)).unwrap_or(false) {
        return true;
    }
    let (header, hash) = key.clone();
    // Argon2 ist absichtlich teuer und gehört nicht auf einen Async-Worker.
    let ok = tokio::task::spawn_blocking(move || {
        basic_password(&header).is_some_and(|password| verify_password(&password, &hash))
    })
    .await
    .unwrap_or(false);
    if ok {
        if let Ok(mut cache) = state.auth_cache.lock() {
            *cache = Some(key);
        }
    }
    ok
}

fn basic_password(header: &str) -> Option<String> {
    let encoded = header.strip_prefix("Basic ").or_else(|| header.strip_prefix("basic "))?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(encoded.trim()).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    text.split_once(':').map(|(_, password)| password.to_string())
}

fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|e| anyhow::anyhow!("Passwort konnte nicht verarbeitet werden: {e}"))
}

fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
        .unwrap_or(false)
}

// ------------------------------------------------------------------ Meta

async fn meta(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "admin_url": state.info.admin_url,
        "base_url": state.info.base_url,
        "widget_types": widgets::describe(),
        "fonts": FONT_FAMILIES,
    }))
}

// -------------------------------------------------------------- Displays

#[derive(Deserialize)]
struct DisplayInput {
    name: String,
    slug: String,
    #[serde(default)]
    theme: Option<Theme>,
}

fn clean_slug(raw: &str) -> AppResult<String> {
    let slug = raw.trim().to_lowercase();
    let valid = !slug.is_empty()
        && slug.len() <= 40
        && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !slug.starts_with('-')
        && !slug.ends_with('-');
    if valid {
        Ok(slug)
    } else {
        Err(AppError::BadRequest(
            "Der Kurzname darf nur a–z, 0–9 und Bindestriche enthalten (höchstens 40 Zeichen)".into(),
        ))
    }
}

fn clean_name(raw: &str) -> AppResult<String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(AppError::BadRequest("Der Name muss 1 bis 80 Zeichen lang sein".into()));
    }
    Ok(name.to_string())
}

async fn require_display(state: &AppState, id: i64) -> AppResult<Display> {
    db::get_display(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Display nicht gefunden".into()))
}

async fn require_widget(state: &AppState, id: i64) -> AppResult<Widget> {
    db::get_widget(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Widget nicht gefunden".into()))
}

async fn list_displays(State(state): State<AppState>) -> AppResult<Json<Vec<Display>>> {
    Ok(Json(db::list_displays(&state.pool).await?))
}

async fn get_display(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Display>> {
    Ok(Json(require_display(&state, id).await?))
}

async fn create_display(State(state): State<AppState>, Json(input): Json<DisplayInput>) -> AppResult<Json<Display>> {
    let slug = clean_slug(&input.slug)?;
    let name = clean_name(&input.name)?;
    let theme = input.theme.unwrap_or_default().validated().map_err(AppError::BadRequest)?;
    if db::get_display_by_slug(&state.pool, &slug).await?.is_some() {
        return Err(AppError::Conflict(format!("Der Kurzname „{slug}“ ist bereits vergeben")));
    }
    let id = db::insert_display(&state.pool, &slug, &name, &theme).await?;
    Ok(Json(require_display(&state, id).await?))
}

async fn update_display(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<DisplayInput>,
) -> AppResult<Json<Display>> {
    let current = require_display(&state, id).await?;
    let slug = clean_slug(&input.slug)?;
    let name = clean_name(&input.name)?;
    let theme = input
        .theme
        .unwrap_or_else(|| current.theme.clone())
        .validated()
        .map_err(AppError::BadRequest)?;
    if let Some(other) = db::get_display_by_slug(&state.pool, &slug).await? {
        if other.id != id {
            return Err(AppError::Conflict(format!("Der Kurzname „{slug}“ ist bereits vergeben")));
        }
    }
    db::update_display(&state.pool, id, &slug, &name, &theme).await?;

    // Widgets, die nach einer Rasteränderung überstehen würden, zurück ins Raster holen.
    let fixes: Vec<LayoutItem> = db::list_widgets(&state.pool, id)
        .await?
        .iter()
        .map(Widget::layout)
        .filter_map(|item| {
            let clamped = item.clamped(current.grid_cols, theme.grid_rows);
            (clamped != item).then_some(clamped)
        })
        .collect();
    if !fixes.is_empty() {
        db::update_layout(&state.pool, id, &fixes).await?;
    }

    state.broker.publish(Event::Layout { display_id: id });
    Ok(Json(require_display(&state, id).await?))
}

async fn delete_display(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_display(&state, id).await?;
    if db::list_displays(&state.pool).await?.len() <= 1 {
        return Err(AppError::BadRequest("Das letzte Display kann nicht gelöscht werden".into()));
    }
    for widget in db::list_widgets(&state.pool, id).await? {
        state.broker.forget(widget.id).await;
    }
    db::delete_display(&state.pool, id).await?;
    state.broker.publish(Event::Removed { display_id: id });
    Ok(StatusCode::NO_CONTENT)
}

async fn reload_display(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_display(&state, id).await?;
    state.broker.publish(Event::Reload { display_id: id });
    Ok(StatusCode::NO_CONTENT)
}

// --------------------------------------------------------------- Widgets

/// Widget samt vollständiger Konfiguration und Abrufstatus, nur für das Admin-UI.
fn admin_widget(state: &AppState, widget: &Widget) -> Value {
    let entry = state.broker.entry(widget.id);
    let mut value = json!(widget);
    value["status"] = json!({ "updated_at": entry.updated_at, "last_error": entry.last_error });
    value
}

async fn list_widgets(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Vec<Value>>> {
    require_display(&state, id).await?;
    let widgets = db::list_widgets(&state.pool, id).await?;
    Ok(Json(widgets.iter().map(|w| admin_widget(&state, w)).collect()))
}

#[derive(Deserialize)]
struct WidgetCreate {
    widget_type: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    config: Option<Value>,
}

fn find_slot(existing: &[Widget], cols: i64, rows: i64, w: i64, h: i64) -> Option<(i64, i64)> {
    if w > cols || h > rows {
        return None;
    }
    for y in 0..=(rows - h) {
        for x in 0..=(cols - w) {
            let candidate = LayoutItem { id: 0, grid_x: x, grid_y: y, grid_w: w, grid_h: h };
            if !existing.iter().any(|other| other.layout().overlaps(&candidate)) {
                return Some((x, y));
            }
        }
    }
    None
}

fn clean_title(raw: &str) -> AppResult<String> {
    let title = raw.trim();
    if title.chars().count() > 80 {
        return Err(AppError::BadRequest("Der Titel darf höchstens 80 Zeichen lang sein".into()));
    }
    Ok(title.to_string())
}

async fn create_widget(
    State(state): State<AppState>,
    Path(display_id): Path<i64>,
    Json(input): Json<WidgetCreate>,
) -> AppResult<Json<Value>> {
    let display = require_display(&state, display_id).await?;
    let kind = widgets::kind(&input.widget_type)
        .ok_or_else(|| AppError::BadRequest(format!("Unbekannter Widget-Typ „{}“", input.widget_type)))?;

    let mut config = input.config.unwrap_or_else(|| json!({}));
    if kind.key == "weather" && config.get("units").is_none() {
        let imperial = db::get_setting(&state.pool, "units").await?.as_deref() == Some("imperial");
        config["units"] = json!(if imperial { "fahrenheit" } else { "celsius" });
    }
    let config = widgets::normalize_config(kind.key, &config).map_err(AppError::BadRequest)?;

    let existing = db::list_widgets(&state.pool, display_id).await?;
    let (cols, rows) = (display.grid_cols, display.theme.grid_rows);
    let sizes = [
        (kind.default_w.min(cols), kind.default_h.min(rows)),
        (kind.min_w.min(cols), kind.min_h.min(rows)),
        (1, 1),
    ];
    let (grid_w, grid_h, (grid_x, grid_y)) = sizes
        .iter()
        .find_map(|&(w, h)| find_slot(&existing, cols, rows, w, h).map(|slot| (w, h, slot)))
        .ok_or_else(|| AppError::BadRequest("Auf diesem Display ist kein Platz mehr frei".into()))?;

    let mut widget = Widget {
        id: 0,
        display_id,
        widget_type: kind.key.to_string(),
        title: clean_title(input.title.as_deref().unwrap_or(""))?,
        grid_x,
        grid_y,
        grid_w,
        grid_h,
        config,
        refresh_interval_sec: kind.default_refresh,
        enabled: true,
    };
    widget.id = db::insert_widget(&state.pool, &widget).await?;
    state.broker.schedule(&widget);
    state.broker.publish(Event::Layout { display_id });
    Ok(Json(admin_widget(&state, &widget)))
}

#[derive(Deserialize)]
struct WidgetUpdate {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    config: Option<Value>,
    #[serde(default)]
    refresh_interval_sec: Option<i64>,
    #[serde(default)]
    enabled: Option<bool>,
}

async fn update_widget(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<WidgetUpdate>,
) -> AppResult<Json<Value>> {
    let before = require_widget(&state, id).await?;
    let kind = widgets::kind(&before.widget_type)
        .ok_or_else(|| AppError::BadRequest("Unbekannter Widget-Typ".into()))?;
    let mut widget = before.clone();

    if let Some(title) = &input.title {
        widget.title = clean_title(title)?;
    }
    if let Some(config) = &input.config {
        widget.config = widgets::normalize_config(kind.key, config).map_err(AppError::BadRequest)?;
    }
    if let Some(secs) = input.refresh_interval_sec {
        widget.refresh_interval_sec = secs.clamp(kind.min_refresh, MAX_REFRESH_SECS);
    }
    if let Some(enabled) = input.enabled {
        widget.enabled = enabled;
    }
    db::update_widget(&state.pool, &widget).await?;

    let config_changed = widget.config != before.config;
    if config_changed {
        // Der alte Datenstand gehört zur alten Konfiguration (z. B. zu einem anderen Ort).
        state.broker.forget(id).await;
    }
    if config_changed
        || widget.enabled != before.enabled
        || widget.refresh_interval_sec != before.refresh_interval_sec
    {
        state.broker.schedule(&widget);
    }
    state.broker.publish(Event::Layout { display_id: widget.display_id });
    Ok(Json(admin_widget(&state, &widget)))
}

async fn delete_widget(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    let widget = require_widget(&state, id).await?;
    state.broker.forget(id).await;
    db::delete_widget(&state.pool, id).await?;
    state.broker.publish(Event::Layout { display_id: widget.display_id });
    Ok(StatusCode::NO_CONTENT)
}

async fn refresh_widget(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let widget = require_widget(&state, id).await?;
    let polls = widgets::kind(&widget.widget_type).map(|k| k.polls).unwrap_or(false);
    if !polls {
        return Err(AppError::BadRequest("Dieses Widget hat keine Datenquelle".into()));
    }
    state.broker.refresh(&widget).await;
    let entry = state.broker.entry(id);
    Ok(Json(json!({ "updated_at": entry.updated_at, "last_error": entry.last_error })))
}

async fn update_layout(
    State(state): State<AppState>,
    Path(display_id): Path<i64>,
    Json(items): Json<Vec<LayoutItem>>,
) -> AppResult<StatusCode> {
    let display = require_display(&state, display_id).await?;
    let items: Vec<LayoutItem> = items
        .into_iter()
        .map(|item| item.clamped(display.grid_cols, display.theme.grid_rows))
        .collect();
    db::update_layout(&state.pool, display_id, &items).await?;
    state.broker.publish(Event::Layout { display_id });
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------- Ortssuche

#[derive(Deserialize)]
struct GeocodeQuery {
    q: String,
}

async fn geocode(State(state): State<AppState>, Query(query): Query<GeocodeQuery>) -> AppResult<Json<Vec<Value>>> {
    let q = query.q.trim();
    if q.chars().count() < 2 {
        return Ok(Json(Vec::new()));
    }
    widgets::weather::geocode(state.broker.http(), q)
        .await
        .map(Json)
        .map_err(|e| AppError::Upstream(format!("Ortssuche fehlgeschlagen: {e:#}")))
}

// --------------------------------------------------------- Einstellungen

async fn settings_json(state: &AppState) -> AppResult<Value> {
    Ok(json!({
        "timezone": db::get_setting(&state.pool, "timezone").await?.unwrap_or_default(),
        "units": db::get_setting(&state.pool, "units").await?.unwrap_or_else(|| "metric".into()),
        "has_password": db::get_setting(&state.pool, PASSWORD_KEY).await?.is_some(),
    }))
}

async fn get_settings(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(settings_json(&state).await?))
}

#[derive(Deserialize)]
struct SettingsInput {
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    units: Option<String>,
    /// Fehlt das Feld, bleibt das Passwort unverändert; ein leerer Wert entfernt es.
    #[serde(default)]
    admin_password: Option<String>,
}

async fn update_settings(State(state): State<AppState>, Json(input): Json<SettingsInput>) -> AppResult<Json<Value>> {
    if let Some(timezone) = input.timezone.as_deref().map(str::trim) {
        if timezone.parse::<chrono_tz::Tz>().is_err() {
            return Err(AppError::BadRequest(format!("Unbekannte Zeitzone „{timezone}“")));
        }
        let changed = db::get_setting(&state.pool, "timezone").await?.as_deref() != Some(timezone);
        db::set_setting(&state.pool, "timezone", timezone).await?;
        if changed {
            // Kalender rechnen ganztägige Termine in der globalen Zeitzone: neu abrufen.
            for widget in db::all_widgets(&state.pool).await? {
                if widget.widget_type == "calendar" {
                    state.broker.schedule(&widget);
                }
            }
            for display in db::list_displays(&state.pool).await? {
                state.broker.publish(Event::Layout { display_id: display.id });
            }
        }
    }
    if let Some(units) = input.units.as_deref() {
        if !["metric", "imperial"].contains(&units) {
            return Err(AppError::BadRequest("Unbekanntes Einheitensystem".into()));
        }
        db::set_setting(&state.pool, "units", units).await?;
    }
    if let Some(password) = input.admin_password {
        if password.is_empty() {
            db::delete_setting(&state.pool, PASSWORD_KEY).await?;
        } else {
            if password.chars().count() < 4 {
                return Err(AppError::BadRequest("Das Passwort muss mindestens 4 Zeichen lang sein".into()));
            }
            let hash = tokio::task::spawn_blocking(move || hash_password(&password))
                .await
                .map_err(|e| AppError::Internal(e.into()))??;
            db::set_setting(&state.pool, PASSWORD_KEY, &hash).await?;
        }
    }
    Ok(Json(settings_json(&state).await?))
}
