use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State};
use axum::http::header::{AUTHORIZATION, COOKIE, HOST, ORIGIN, SET_COOKIE};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::broker::Event;
use crate::error::{AppError, AppResult};
use crate::models::{Display, LayoutItem, Theme, Widget, FONT_FAMILIES};
use crate::{db, media, widgets, AppState};

const PASSWORD_KEY: &str = "admin_password_hash";
const SETUP_KEY: &str = "setup_done";
pub(crate) const MAX_REFRESH_SECS: i64 = 7 * 24 * 3600;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/meta", get(meta))
        .route("/displays", get(list_displays).post(create_display))
        .route("/displays/{id}", get(get_display).put(update_display).delete(delete_display))
        .route("/displays/{id}/widgets", get(list_widgets).post(create_widget))
        .route("/displays/{id}/layout", put(update_layout))
        .route("/displays/{id}/reload", post(reload_display))
        .route(
            "/displays/{id}/background",
            post(crate::background::upload).layer(DefaultBodyLimit::max(media::MAX_PHOTO_BYTES)),
        )
        .route("/widgets/{id}", put(update_widget).delete(delete_widget))
        .route("/widgets/{id}/refresh", post(refresh_widget))
        .route(
            "/widgets/{id}/photos",
            post(media::upload).layer(DefaultBodyLimit::max(media::MAX_PHOTO_BYTES)),
        )
        .route("/widgets/{id}/photos/{name}", delete(media::remove))
        .route("/geocode", get(geocode))
        .route("/settings", get(get_settings).put(update_settings))
        .route("/setup", post(run_setup))
        .merge(crate::accounts::router())
        .route("/export", get(crate::backup::export))
        .route(
            "/import",
            post(crate::backup::import).layer(DefaultBodyLimit::max(crate::backup::MAX_ARCHIVE_BYTES)),
        )
}

// ------------------------------------------------------------- Anmeldung

const SESSION_COOKIE: &str = "lumicore_session";
const SESSION_SECS: i64 = 30 * 24 * 3600;
const MAX_SESSIONS: usize = 64;

/// Schützt Admin-Oberfläche und API. Angemeldet ist, wer das Cookie der Anmeldeseite
/// mitbringt oder, etwa aus einem Skript, HTTP Basic Auth sendet.
///
/// Solange kein Passwort gesetzt ist, steht die Verwaltung nur dem Gerät selbst offen.
/// Alle anderen legen zuerst mit dem Einrichtungscode aus dem Protokoll ein Passwort fest.
pub async fn require_admin(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let hash = match db::get_setting(&state.pool, PASSWORD_KEY).await {
        Ok(Some(hash)) => hash,
        Ok(None) => {
            let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|info| info.0);
            if is_local(peer, request.headers()) {
                return next.run(request).await;
            }
            if request.method() == Method::GET && request.uri().path() == "/admin" {
                return crate::embedded("setup.html", request.headers());
            }
            return unauthorized("Zuerst ein Admin-Passwort festlegen");
        }
        Err(e) => return AppError::from(e).into_response(),
    };
    if session_token(request.headers()).is_some_and(|token| session_valid(&state, &token)) {
        return next.run(request).await;
    }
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
    // Bewusst ohne „WWW-Authenticate“: Der Browser soll kein eigenes Anmeldefenster zeigen.
    if request.method() == Method::GET && request.uri().path() == "/admin" {
        return crate::embedded("login.html", request.headers());
    }
    unauthorized("Anmeldung erforderlich")
}

fn unauthorized(message: &str) -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({ "error": message }))).into_response()
}

/// Kommt die Anfrage vom Gerät, auf dem der Server läuft?
///
/// Die Gegenstelle muss eine Loopback-Adresse sein. Das allein genügt nicht: Hinter einem
/// Reverse-Proxy auf demselben Gerät sähe jeder Besucher so aus, deshalb zählen Anfragen
/// mit Weiterleitungs-Headern nicht. Und eine fremde Webseite kann ihren Namen auf
/// 127.0.0.1 zeigen lassen (DNS-Rebinding), deshalb muss auch der Host-Header lokal sein.
fn is_local(peer: Option<SocketAddr>, headers: &HeaderMap) -> bool {
    if !peer.is_some_and(|peer| peer.ip().to_canonical().is_loopback()) {
        return false;
    }
    const FORWARDED: [&str; 4] = ["forwarded", "x-forwarded-for", "x-forwarded-host", "x-real-ip"];
    if FORWARDED.iter().any(|name| headers.contains_key(*name)) {
        return false;
    }
    headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .map(host_of)
        .is_some_and(|host| host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()))
}

/// Der Rechnername aus „name:port“, „1.2.3.4:port“ oder „[::1]:port“.
fn host_of(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => authority,
    }
}

/// Stammt die Anfrage von einer Seite dieses Servers? Browser senden bei ändernden
/// Anfragen den Origin-Header mit; fehlt er, kommt die Anfrage aus einem Skript oder
/// Werkzeug und nicht von einer fremden Webseite.
fn same_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(ORIGIN) else {
        return true;
    };
    let Some(authority) = origin.to_str().ok().and_then(|origin| origin.split_once("://")).map(|(_, rest)| rest) else {
        return false;
    };
    // Ein Reverse-Proxy, der den Host-Header ersetzt, nennt den ursprünglichen Namen hier.
    // Eine fremde Webseite kann diesen Header nicht setzen, ohne am CORS-Vorabtest zu scheitern.
    [HOST.as_str(), "x-forwarded-host"]
        .iter()
        .filter_map(|name| headers.get(*name)?.to_str().ok())
        .any(|host| host.eq_ignore_ascii_case(authority))
}

/// Weist ändernde Anfragen ab, die eine fremde Webseite im Browser eines Besuchers
/// ausgelöst hat. Gilt für den ganzen Server, unabhängig von der Anmeldung.
pub async fn same_origin_only(request: Request, next: Next) -> Response {
    let reads = [Method::GET, Method::HEAD, Method::OPTIONS].contains(request.method());
    if !reads && !same_origin(request.headers()) {
        tracing::warn!("Anfrage einer fremden Webseite abgelehnt: {} {}", request.method(), request.uri().path());
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Anfragen von fremden Webseiten sind nicht erlaubt" })),
        )
            .into_response();
    }
    next.run(request).await
}

/// Der Einrichtungscode gilt bis zum nächsten Serverstart. Er steht nur im Protokoll und
/// belegt damit, dass jemand Zugriff auf das Gerät hat.
pub fn new_setup_code() -> String {
    // Ohne I, O, 0 und 1, die sich beim Abtippen verwechseln lassen.
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut random = [0u8; 8];
    OsRng.fill_bytes(&mut random);
    let code: String = random.iter().map(|b| ALPHABET[usize::from(b & 31)] as char).collect();
    format!("{}-{}", &code[..4], &code[4..])
}

/// Vergleicht ohne Rücksicht auf Groß- und Kleinschreibung und Trennzeichen, und ohne
/// beim ersten falschen Zeichen abzubrechen.
fn code_matches(given: &str, expected: &str) -> bool {
    let clean = |text: &str| -> Vec<u8> {
        text.bytes().filter(u8::is_ascii_alphanumeric).map(|b| b.to_ascii_uppercase()).collect()
    };
    let (given, expected) = (clean(given), clean(expected));
    !expected.is_empty()
        && given.len() == expected.len()
        && given.iter().zip(&expected).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

pub async fn has_password(pool: &sqlx::SqlitePool) -> AppResult<bool> {
    Ok(db::get_setting(pool, PASSWORD_KEY).await?.is_some())
}

/// Prüft und speichert ein neues Admin-Passwort. Alle Sitzungen enden; zurück kommt das
/// Cookie einer neuen Sitzung für den Browser, der das Passwort gesetzt hat.
async fn store_password(state: &AppState, password: String) -> AppResult<String> {
    if password.chars().count() < 4 {
        return Err(AppError::BadRequest("Das Passwort muss mindestens 4 Zeichen lang sein".into()));
    }
    let hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    db::set_setting(&state.pool, PASSWORD_KEY, &hash).await?;
    end_all_sessions(state);
    Ok(start_session(state))
}

fn session_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(SESSION_COOKIE)?.strip_prefix('=').map(str::to_string))
}

fn session_valid(state: &AppState, token: &str) -> bool {
    let now = chrono::Utc::now().timestamp();
    state
        .sessions
        .lock()
        .map(|sessions| sessions.get(token).is_some_and(|&expires| expires > now))
        .unwrap_or(false)
}

fn session_cookie(token: &str, max_age: i64) -> String {
    format!("{SESSION_COOKIE}={token}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Strict")
}

/// Beginnt eine Sitzung und liefert das Cookie dafür.
fn start_session(state: &AppState) -> String {
    let mut random = [0u8; 32];
    OsRng.fill_bytes(&mut random);
    let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let now = chrono::Utc::now().timestamp();
    if let Ok(mut sessions) = state.sessions.lock() {
        sessions.retain(|_, expires| *expires > now);
        // Bei sehr vielen Anmeldungen verfällt die älteste Sitzung.
        while sessions.len() >= MAX_SESSIONS {
            let Some(oldest) = sessions.iter().min_by_key(|(_, expires)| **expires).map(|(token, _)| token.clone()) else {
                break;
            };
            sessions.remove(&oldest);
        }
        sessions.insert(token.clone(), now + SESSION_SECS);
    }
    session_cookie(&token, SESSION_SECS)
}

fn end_all_sessions(state: &AppState) {
    if let Ok(mut sessions) = state.sessions.lock() {
        sessions.clear();
    }
}

#[derive(Deserialize)]
pub struct LoginInput {
    #[serde(default)]
    password: String,
}

/// `POST /api/login` – prüft das Passwort der Anmeldeseite und beginnt eine Sitzung.
pub async fn login(State(state): State<AppState>, Json(input): Json<LoginInput>) -> AppResult<Response> {
    let Some(hash) = db::get_setting(&state.pool, PASSWORD_KEY).await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    // Argon2 ist absichtlich teuer und gehört nicht auf einen Async-Worker.
    let ok = tokio::task::spawn_blocking(move || verify_password(&input.password, &hash))
        .await
        .unwrap_or(false);
    if !ok {
        return Ok(unauthorized("Das Passwort stimmt nicht"));
    }
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, start_session(&state))]).into_response())
}

/// `POST /api/logout` – beendet die Sitzung dieses Browsers.
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let (Some(token), Ok(mut sessions)) = (session_token(&headers), state.sessions.lock()) {
        sessions.remove(&token);
    }
    (StatusCode::NO_CONTENT, [(SET_COOKIE, session_cookie("", 0))]).into_response()
}

#[derive(Deserialize)]
pub struct FirstPasswordInput {
    #[serde(default)]
    code: String,
    #[serde(default)]
    password: String,
}

/// `POST /api/setup-password` – legt von einem anderen Gerät aus das erste Admin-Passwort
/// fest. Erlaubt nur, solange keines gesetzt ist, und nur mit dem Einrichtungscode.
pub async fn first_password(State(state): State<AppState>, Json(input): Json<FirstPasswordInput>) -> AppResult<Response> {
    if has_password(&state.pool).await? {
        return Err(AppError::Conflict("Es ist bereits ein Admin-Passwort festgelegt".into()));
    }
    if !code_matches(&input.code, &state.setup_code) {
        tracing::warn!("Falscher Einrichtungscode beim Festlegen des Admin-Passworts");
        // Bremst das Durchprobieren.
        tokio::time::sleep(Duration::from_secs(1)).await;
        return Ok(unauthorized("Der Einrichtungscode stimmt nicht"));
    }
    let cookie = store_password(&state, input.password).await?;
    tracing::info!("Admin-Passwort mit dem Einrichtungscode festgelegt");
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response())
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

pub(crate) fn clean_slug(raw: &str) -> AppResult<String> {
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

pub(crate) fn clean_name(raw: &str) -> AppResult<String> {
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

pub(crate) async fn require_widget(state: &AppState, id: i64) -> AppResult<Widget> {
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
    if db::list_widgets(&state.pool, id).await?.iter().any(|w| w.page >= theme.pages) {
        return Err(AppError::BadRequest(
            "Auf den entfernten Seiten liegen noch Widgets. Bitte zuerst verschieben oder löschen.".into(),
        ));
    }
    // Eine Suchquelle muss ein Bild liefern können, bevor das Display sie übernimmt.
    crate::background::ensure(&state, &theme).await.map_err(AppError::BadRequest)?;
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
    // Ein neu gewähltes Bild des Tages sofort holen; ein abgelöstes eigenes Foto aufräumen.
    tokio::spawn({
        let state = state.clone();
        async move {
            crate::background::refresh(&state).await;
            media::collect_garbage(&state).await;
        }
    });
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
    media::collect_garbage(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn reload_display(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_display(&state, id).await?;
    state.broker.publish(Event::Reload { display_id: id });
    Ok(StatusCode::NO_CONTENT)
}

// --------------------------------------------------------------- Widgets

/// Widget samt vollständiger Konfiguration und Abrufstatus, nur für das Admin-UI.
pub(crate) fn admin_widget(state: &AppState, widget: &Widget) -> Value {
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
    /// Seite, auf der das Widget entsteht; ohne Angabe die erste.
    #[serde(default)]
    page: Option<i64>,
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

/// Sucht einen freien Platz in Standardgröße, notfalls in Mindestgröße oder als einzelne Zelle.
fn free_slot(existing: &[Widget], cols: i64, rows: i64, kind: &widgets::WidgetKind) -> Option<LayoutItem> {
    [
        (kind.default_w.min(cols), kind.default_h.min(rows)),
        (kind.min_w.min(cols), kind.min_h.min(rows)),
        (1, 1),
    ]
    .iter()
    .find_map(|&(w, h)| {
        find_slot(existing, cols, rows, w, h)
            .map(|(x, y)| LayoutItem { id: 0, grid_x: x, grid_y: y, grid_w: w, grid_h: h })
    })
}

async fn widgets_on_page(state: &AppState, display_id: i64, page: i64) -> AppResult<Vec<Widget>> {
    Ok(db::list_widgets(&state.pool, display_id)
        .await?
        .into_iter()
        .filter(|widget| widget.page == page)
        .collect())
}

pub(crate) fn clean_title(raw: &str) -> AppResult<String> {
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

    let page = input.page.unwrap_or(0).clamp(0, display.theme.pages - 1);
    let existing = widgets_on_page(&state, display_id, page).await?;
    let slot = free_slot(&existing, display.grid_cols, display.theme.grid_rows, kind)
        .ok_or_else(|| AppError::BadRequest("Auf diesem Display ist kein Platz mehr frei".into()))?;

    let mut widget = Widget {
        id: 0,
        display_id,
        widget_type: kind.key.to_string(),
        title: clean_title(input.title.as_deref().unwrap_or(""))?,
        grid_x: slot.grid_x,
        grid_y: slot.grid_y,
        grid_w: slot.grid_w,
        grid_h: slot.grid_h,
        config,
        refresh_interval_sec: kind.default_refresh,
        enabled: true,
        page,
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
    /// Verschiebt das Widget auf eine andere Seite des Displays.
    #[serde(default)]
    page: Option<i64>,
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
        let mut config = config.clone();
        if kind.key == "photos" && config.is_object() {
            // Die Fotoliste ändert sich nur über Upload und Löschen, nie über das Formular.
            config["photos"] = before.config["photos"].clone();
        }
        widget.config = widgets::normalize_config(kind.key, &config).map_err(AppError::BadRequest)?;
    }
    if let Some(secs) = input.refresh_interval_sec {
        widget.refresh_interval_sec = secs.clamp(kind.min_refresh, MAX_REFRESH_SECS);
    }
    if let Some(enabled) = input.enabled {
        widget.enabled = enabled;
    }
    db::update_widget(&state.pool, &widget).await?;

    if let Some(page) = input.page {
        let display = require_display(&state, widget.display_id).await?;
        let page = page.clamp(0, display.theme.pages - 1);
        if page != widget.page {
            // Den Platz behalten, wenn er auf der Zielseite frei ist; sonst den nächsten freien nehmen.
            let others = widgets_on_page(&state, widget.display_id, page).await?;
            let wanted = widget.layout();
            let slot = if others.iter().any(|other| other.layout().overlaps(&wanted)) {
                free_slot(&others, display.grid_cols, display.theme.grid_rows, kind)
                    .ok_or_else(|| AppError::BadRequest("Auf dieser Seite ist kein Platz mehr frei".into()))?
            } else {
                wanted
            };
            db::move_widget(&state.pool, id, page, &slot).await?;
            widget.page = page;
            (widget.grid_x, widget.grid_y, widget.grid_w, widget.grid_h) =
                (slot.grid_x, slot.grid_y, slot.grid_w, slot.grid_h);
        }
    }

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
    media::collect_garbage(&state).await;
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
    /// Sprache der Ortsnamen; alles außer „en“ liefert deutsche Namen.
    #[serde(default)]
    lang: Option<String>,
}

async fn geocode(State(state): State<AppState>, Query(query): Query<GeocodeQuery>) -> AppResult<Json<Vec<Value>>> {
    let q = query.q.trim();
    if q.chars().count() < 2 {
        return Ok(Json(Vec::new()));
    }
    let lang = if query.lang.as_deref() == Some("en") { "en" } else { "de" };
    widgets::weather::geocode(state.broker.http(), q, lang)
        .await
        .map(Json)
        .map_err(|e| AppError::Upstream(format!("Ortssuche fehlgeschlagen: {e:#}")))
}

// --------------------------------------------------------- Einstellungen

async fn settings_json(state: &AppState) -> AppResult<Value> {
    Ok(json!({
        "timezone": db::get_setting(&state.pool, "timezone").await?.unwrap_or_default(),
        "units": db::get_setting(&state.pool, "units").await?.unwrap_or_else(|| "metric".into()),
        "language": language(&state.pool).await?,
        "has_password": db::get_setting(&state.pool, PASSWORD_KEY).await?.is_some(),
        "setup_done": setup_done(state).await?,
        // Vorbelegung für das Verbinden weiterer Microsoft-Konten.
        "ms_client_id": db::get_setting(&state.pool, "ms_client_id").await?.unwrap_or_default(),
        "ms_tenant": db::get_setting(&state.pool, "ms_tenant").await?.unwrap_or_else(|| "common".into()),
        // API-Schlüssel der Bildquellen; nur die Verwaltung bekommt sie zu sehen.
        "unsplash_key": db::get_setting(&state.pool, "unsplash_key").await?.unwrap_or_default(),
        "flickr_key": db::get_setting(&state.pool, "flickr_key").await?.unwrap_or_default(),
        "europeana_key": db::get_setting(&state.pool, "europeana_key").await?.unwrap_or_default(),
    }))
}

/// Die Ersteinrichtung gilt als erledigt, sobald sie abgeschlossen oder übersprungen
/// wurde – oder wenn schon Widgets existieren (Installationen von vor dem Assistenten).
async fn setup_done(state: &AppState) -> AppResult<bool> {
    Ok(db::get_setting(&state.pool, SETUP_KEY).await?.is_some()
        || !db::all_widgets(&state.pool).await?.is_empty())
}

pub(crate) fn clean_timezone(raw: &str) -> AppResult<&str> {
    let timezone = raw.trim();
    if timezone.parse::<chrono_tz::Tz>().is_err() {
        return Err(AppError::BadRequest(format!("Unbekannte Zeitzone „{timezone}“")));
    }
    Ok(timezone)
}

/// Sprachen der Oberfläche; „auto“ richtet sich nach dem Browser.
pub const LANGUAGES: &[&str] = &["auto", "de", "en"];

/// Die eingestellte Sprache der Oberfläche, für Verwaltung und Displays.
pub async fn language(pool: &sqlx::SqlitePool) -> AppResult<String> {
    Ok(db::get_setting(pool, "language").await?.unwrap_or_else(|| "auto".into()))
}

pub(crate) fn clean_api_key(raw: &str) -> AppResult<String> {
    let key = raw.trim();
    if key.chars().count() > 200 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::BadRequest("Der API-Schlüssel enthält unerlaubte Zeichen oder ist zu lang".into()));
    }
    Ok(key.to_string())
}

pub(crate) fn clean_units(units: &str) -> AppResult<&str> {
    if !["metric", "imperial"].contains(&units) {
        return Err(AppError::BadRequest("Unbekanntes Einheitensystem".into()));
    }
    Ok(units)
}

async fn store_timezone(state: &AppState, timezone: &str) -> AppResult<()> {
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
    Ok(())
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
    #[serde(default)]
    language: Option<String>,
    /// API-Schlüssel der Bildquellen; ein leerer Wert entfernt den Schlüssel.
    #[serde(default)]
    unsplash_key: Option<String>,
    #[serde(default)]
    flickr_key: Option<String>,
    #[serde(default)]
    europeana_key: Option<String>,
    /// Fehlt das Feld, bleibt das Passwort unverändert; ein leerer Wert entfernt es.
    #[serde(default)]
    admin_password: Option<String>,
}

async fn update_settings(State(state): State<AppState>, Json(input): Json<SettingsInput>) -> AppResult<Response> {
    if let Some(timezone) = input.timezone.as_deref() {
        store_timezone(&state, clean_timezone(timezone)?).await?;
    }
    if let Some(units) = input.units.as_deref() {
        db::set_setting(&state.pool, "units", clean_units(units)?).await?;
    }
    if let Some(wanted) = input.language.as_deref() {
        if !LANGUAGES.contains(&wanted) {
            return Err(AppError::BadRequest("Unbekannte Sprache".into()));
        }
        if language(&state.pool).await? != wanted {
            db::set_setting(&state.pool, "language", wanted).await?;
            // Die Displays erfahren die Sprache mit ihrem nächsten Zustand.
            for display in db::list_displays(&state.pool).await? {
                state.broker.publish(Event::Layout { display_id: display.id });
            }
        }
    }
    let mut keys_changed = false;
    for (source, value) in [
        ("unsplash", &input.unsplash_key),
        ("flickr", &input.flickr_key),
        ("europeana", &input.europeana_key),
    ] {
        let Some(value) = value else { continue };
        let key = clean_api_key(value)?;
        let name = crate::background::key_setting(source);
        if db::get_setting(&state.pool, &name).await?.unwrap_or_default() == key {
            continue;
        }
        if key.is_empty() {
            db::delete_setting(&state.pool, &name).await?;
        } else {
            db::set_setting(&state.pool, &name, &key).await?;
        }
        keys_changed = true;
    }
    if keys_changed {
        // Mit einem neuen Schlüssel lassen sich ausstehende Bilder sofort holen.
        tokio::spawn({
            let state = state.clone();
            async move { crate::background::refresh(&state).await }
        });
    }
    let mut cookie = None;
    if let Some(password) = input.admin_password {
        if password.is_empty() {
            db::delete_setting(&state.pool, PASSWORD_KEY).await?;
            end_all_sessions(&state);
            tracing::warn!(
                "Admin-Passwort entfernt. Die Verwaltung ist nur noch von diesem Gerät aus offen; \
                 Einrichtungscode für andere Geräte: {}",
                state.setup_code
            );
        } else {
            // Alle anderen Browser müssen sich neu anmelden; dieser bleibt angemeldet.
            cookie = Some(store_password(&state, password).await?);
        }
    }
    let body = Json(settings_json(&state).await?);
    Ok(match cookie {
        Some(cookie) => ([(SET_COOKIE, cookie)], body).into_response(),
        None => body.into_response(),
    })
}

// ------------------------------------------------------- Ersteinrichtung

#[derive(Deserialize)]
struct SetupPlace {
    name: String,
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
struct SetupInput {
    /// `true` schließt den Assistenten ab, ohne etwas anzulegen.
    #[serde(default)]
    skip: bool,
    #[serde(default)]
    display_id: Option<i64>,
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    units: Option<String>,
    /// Ohne Ort entfällt das Wetter-Widget.
    #[serde(default)]
    place: Option<SetupPlace>,
    /// Ohne Adresse entfällt das Kalender-Widget.
    #[serde(default)]
    calendar_urls: Option<String>,
}

/// Wunschplatz eines Start-Widgets: Uhr oben links, Wetter oben rechts, Kalender unten links.
fn starter_rect(kind: &str, cols: i64, rows: i64) -> LayoutItem {
    let (grid_x, grid_y, grid_w, grid_h) = match kind {
        "weather" => (cols - 5, 0, 5, 3),
        "calendar" => (0, rows - 4, 5, 4),
        _ => (0, 0, 6, 3),
    };
    LayoutItem { id: 0, grid_x, grid_y, grid_w, grid_h }.clamped(cols, rows)
}

/// Übernimmt Zeitzone und Einheiten und legt ein Start-Layout aus Uhr, Wetter und Kalender an.
async fn run_setup(State(state): State<AppState>, Json(input): Json<SetupInput>) -> AppResult<Json<Value>> {
    if input.skip {
        db::set_setting(&state.pool, SETUP_KEY, "1").await?;
        return Ok(Json(json!({ "settings": settings_json(&state).await?, "widgets": 0 })));
    }

    // Erst alles prüfen, dann schreiben: ein Fehler soll keine halbe Einrichtung hinterlassen.
    let display = match input.display_id {
        Some(id) => require_display(&state, id).await?,
        None => db::list_displays(&state.pool)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| AppError::NotFound("Display nicht gefunden".into()))?,
    };
    let timezone = clean_timezone(input.timezone.as_deref().unwrap_or("UTC"))?;
    let units = clean_units(input.units.as_deref().unwrap_or("metric"))?;

    let mut starters = vec![("clock", json!({}))];
    if let Some(place) = &input.place {
        let name = place.name.trim();
        if name.is_empty() || !place.latitude.is_finite() || !place.longitude.is_finite() {
            return Err(AppError::BadRequest("Der gewählte Ort ist unvollständig".into()));
        }
        starters.push((
            "weather",
            json!({
                "location": name,
                "latitude": place.latitude,
                "longitude": place.longitude,
                "units": if units == "imperial" { "fahrenheit" } else { "celsius" },
            }),
        ));
    }
    let urls = input.calendar_urls.as_deref().unwrap_or("").trim();
    if !urls.is_empty() {
        starters.push(("calendar", json!({ "urls": urls })));
    }
    let mut planned = Vec::new();
    for (key, config) in starters {
        let kind = widgets::kind(key).ok_or_else(|| AppError::BadRequest(format!("Unbekannter Widget-Typ „{key}“")))?;
        let config = widgets::normalize_config(key, &config).map_err(AppError::BadRequest)?;
        planned.push((kind, config));
    }

    store_timezone(&state, timezone).await?;
    db::set_setting(&state.pool, "units", units).await?;

    let (cols, rows) = (display.grid_cols, display.theme.grid_rows);
    let mut existing = widgets_on_page(&state, display.id, 0).await?;
    let mut created = 0;
    for (kind, config) in planned {
        let wanted = starter_rect(kind.key, cols, rows);
        let slot = if existing.iter().any(|other| other.layout().overlaps(&wanted)) {
            free_slot(&existing, cols, rows, kind)
        } else {
            Some(wanted)
        };
        // Ist das Display schon voll, bleibt dieses Widget weg; der Rest wird trotzdem angelegt.
        let Some(slot) = slot else { continue };
        let mut widget = Widget {
            id: 0,
            display_id: display.id,
            widget_type: kind.key.to_string(),
            title: String::new(),
            grid_x: slot.grid_x,
            grid_y: slot.grid_y,
            grid_w: slot.grid_w,
            grid_h: slot.grid_h,
            config,
            refresh_interval_sec: kind.default_refresh,
            enabled: true,
            page: 0,
        };
        widget.id = db::insert_widget(&state.pool, &widget).await?;
        state.broker.schedule(&widget);
        existing.push(widget);
        created += 1;
    }

    db::set_setting(&state.pool, SETUP_KEY, "1").await?;
    state.broker.publish(Event::Layout { display_id: display.id });
    Ok(Json(json!({ "settings": settings_json(&state).await?, "widgets": created })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_layout_does_not_overlap_on_default_grid() {
        let rects: Vec<LayoutItem> = ["clock", "weather", "calendar"]
            .iter()
            .map(|kind| starter_rect(kind, 12, 8))
            .collect();
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                assert!(!a.overlaps(b), "{a:?} überlappt {b:?}");
            }
        }
        assert_eq!(rects[1].grid_x + rects[1].grid_w, 12);
        assert_eq!(rects[2].grid_y + rects[2].grid_h, 8);
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        pairs.iter().map(|(name, value)| (name.parse().unwrap(), value.parse().unwrap())).collect()
    }

    #[test]
    fn only_the_device_itself_counts_as_local() {
        let loopback: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        let lan: SocketAddr = "192.168.1.20:50000".parse().unwrap();
        assert!(is_local(Some(loopback), &headers(&[("host", "localhost:8080")])));
        assert!(is_local(Some(loopback), &headers(&[("host", "127.0.0.1:8080")])));
        assert!(is_local(Some("[::1]:50000".parse().unwrap()), &headers(&[("host", "[::1]:8080")])));
        assert!(is_local(Some("[::ffff:127.0.0.1]:50000".parse().unwrap()), &headers(&[("host", "localhost")])));

        // Ein anderes Gerät im Netz, auch wenn es einen lokalen Host-Header vortäuscht.
        assert!(!is_local(Some(lan), &headers(&[("host", "192.168.1.5:8080")])));
        assert!(!is_local(Some(lan), &headers(&[("host", "localhost:8080")])));
        // Ohne bekannte Gegenstelle im Zweifel nicht lokal.
        assert!(!is_local(None, &headers(&[("host", "localhost:8080")])));
        // DNS-Rebinding: fremder Name, der auf 127.0.0.1 zeigt.
        assert!(!is_local(Some(loopback), &headers(&[("host", "evil.example:8080")])));
        assert!(!is_local(Some(loopback), &headers(&[])));
        // Reverse-Proxy auf demselben Gerät.
        assert!(!is_local(Some(loopback), &headers(&[("host", "localhost:8080"), ("x-forwarded-for", "203.0.113.9")])));
        assert!(!is_local(Some(loopback), &headers(&[("host", "localhost"), ("forwarded", "for=203.0.113.9")])));
    }

    #[test]
    fn foreign_pages_fail_the_origin_check() {
        // Skripte und Werkzeuge senden keinen Origin-Header.
        assert!(same_origin(&headers(&[("host", "192.168.1.5:8080")])));
        assert!(same_origin(&headers(&[("host", "192.168.1.5:8080"), ("origin", "http://192.168.1.5:8080")])));
        assert!(same_origin(&headers(&[("host", "Lumi.local"), ("origin", "https://lumi.local")])));
        assert!(same_origin(&headers(&[
            ("host", "127.0.0.1:8080"),
            ("x-forwarded-host", "lumi.example"),
            ("origin", "https://lumi.example"),
        ])));

        assert!(!same_origin(&headers(&[("host", "192.168.1.5:8080"), ("origin", "https://evil.example")])));
        assert!(!same_origin(&headers(&[("host", "192.168.1.5:8080"), ("origin", "http://192.168.1.5:9000")])));
        assert!(!same_origin(&headers(&[("host", "192.168.1.5:8080"), ("origin", "null")])));
        assert!(!same_origin(&headers(&[("origin", "http://192.168.1.5:8080")])));
    }

    #[test]
    fn setup_code_is_typed_forgivingly_but_checked_exactly() {
        let code = new_setup_code();
        assert_eq!(code.len(), 9);
        assert_eq!(code.as_bytes()[4], b'-');
        assert!(code_matches(&code, &code));
        assert!(code_matches(&format!(" {} ", code.to_lowercase().replace('-', " ")), &code));
        assert!(!code_matches("", &code));
        assert!(!code_matches(&code[..8], &code));
        assert!(!code_matches("AAAA-AAA1", "AAAA-AAAA"));
        assert!(!code_matches("", ""));
        assert_ne!(new_setup_code(), new_setup_code());
    }

    #[test]
    fn starter_layout_stays_inside_small_grids() {
        for kind in ["clock", "weather", "calendar"] {
            let rect = starter_rect(kind, 12, 2);
            assert!(rect.grid_y >= 0 && rect.grid_y + rect.grid_h <= 2, "{rect:?}");
        }
    }
}
