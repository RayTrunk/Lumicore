//! Verbundene Konten. Ein Konto wird einmal eingerichtet (CalDAV mit Benutzername und
//! Passwort, Microsoft per Gerätecode) und steht danach allen Widgets zur Verfügung.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};
use argon2::password_hash::rand_core::{OsRng, RngCore};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::broker::Event;
use crate::caldav::{self, Credentials};
use crate::error::{AppError, AppResult};
use crate::msgraph::{self, Poll, Tokens};
use crate::widgets::calendar::{parse_calendar, Occurrence};
use crate::widgets::homeassistant;
use crate::widgets::tasks::{parse_todos, Task};
use crate::{db, AppState};

pub const KINDS: &[&str] = &["caldav", "microsoft", "homeassistant"];
const MAX_ACCOUNTS: usize = 20;
/// Zugriffstoken werden etwas vor ihrem Ablauf erneuert.
const TOKEN_MARGIN_SECS: i64 = 120;

#[derive(Debug, Clone)]
pub struct Account {
    pub id: String,
    pub kind: String,
    pub name: String,
    /// Zugangsdaten bzw. Token; verlässt den Server nur in der Sicherung.
    pub config: Value,
}

/// Ein Kalender, den ein Konto anbietet. `id` ist bei CalDAV die Adresse des Kalenders,
/// bei Microsoft dessen Kennung.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CalendarInfo {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
}

pub fn is_account_id(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn new_id() -> String {
    let mut random = [0u8; 8];
    OsRng.fill_bytes(&mut random);
    random.iter().map(|b| format!("{b:02x}")).collect()
}

impl Account {
    fn text(&self, key: &str) -> &str {
        self.config[key].as_str().unwrap_or("")
    }

    fn credentials(&self) -> Credentials {
        Credentials {
            url: self.text("url").to_string(),
            username: self.text("username").to_string(),
            password: self.text("password").to_string(),
        }
    }

    /// Angaben für die Verwaltung, ohne Passwort und Token.
    fn public(&self) -> Value {
        let detail = match self.kind.as_str() {
            "caldav" => {
                let host = reqwest::Url::parse(self.text("url"))
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_string))
                    .unwrap_or_default();
                format!("{} · {host}", self.text("username"))
            }
            "homeassistant" => reqwest::Url::parse(self.text("url"))
                .ok()
                .and_then(|url| url.host_str().map(str::to_string))
                .unwrap_or_default(),
            _ => self.text("user").to_string(),
        };
        json!({ "id": self.id, "kind": self.kind, "name": self.name, "detail": detail })
    }
}

// ------------------------------------------------------------- Microsoft

/// Erneuerungen laufen nacheinander, damit zwei Widgets nicht dasselbe Token einlösen.
static TOKEN_REFRESH: Mutex<()> = Mutex::const_new(());

async fn microsoft_token(pool: &SqlitePool, http: &reqwest::Client, account_id: &str) -> anyhow::Result<String> {
    let _guard = TOKEN_REFRESH.lock().await;
    // Unter der Sperre neu lesen: ein anderer Abruf kann das Token gerade erneuert haben.
    let account = db::get_account(pool, account_id)
        .await?
        .context("Das Konto wurde entfernt")?;
    if account.config["expires_at"].as_i64().unwrap_or(0) > Utc::now().timestamp() + TOKEN_MARGIN_SECS {
        return Ok(account.text("access_token").to_string());
    }
    let tokens = msgraph::refresh(
        http,
        account.text("client_id"),
        account.text("tenant"),
        account.text("refresh_token"),
    )
    .await?;
    let mut config = account.config.clone();
    store_tokens(&mut config, &tokens);
    db::set_account_config(pool, account_id, &config).await?;
    Ok(tokens.access_token)
}

fn store_tokens(config: &mut Value, tokens: &Tokens) {
    config["access_token"] = json!(tokens.access_token);
    config["refresh_token"] = json!(tokens.refresh_token);
    config["expires_at"] = json!(tokens.expires_at);
}

// ------------------------------------------------- Zugriff für die Widgets

async fn list_calendars(pool: &SqlitePool, http: &reqwest::Client, account: &Account) -> anyhow::Result<Vec<CalendarInfo>> {
    match account.kind.as_str() {
        "caldav" => caldav::discover(&account.credentials(), "VEVENT").await,
        "microsoft" => {
            let token = microsoft_token(pool, http, &account.id).await?;
            msgraph::calendars(http, &token).await
        }
        other => bail!("Unbekannte Kontoart „{other}“"),
    }
}

/// Adresse und Zugriffstoken eines Home-Assistant-Kontos.
pub async fn homeassistant_connection(pool: &SqlitePool, account_id: &str) -> anyhow::Result<(String, String)> {
    let account = db::get_account(pool, account_id)
        .await?
        .context("Das Konto wurde entfernt")?;
    if account.kind != "homeassistant" {
        bail!("Das Konto ist kein Home Assistant");
    }
    Ok((account.text("url").to_string(), account.text("token").to_string()))
}

async fn list_task_lists(pool: &SqlitePool, http: &reqwest::Client, account: &Account) -> anyhow::Result<Vec<CalendarInfo>> {
    match account.kind.as_str() {
        "caldav" => caldav::discover(&account.credentials(), "VTODO").await,
        "microsoft" => {
            let token = microsoft_token(pool, http, &account.id).await?;
            msgraph::task_lists(http, &token).await
        }
        other => bail!("Unbekannte Kontoart „{other}“"),
    }
}

/// Offene Aufgaben einer Liste aus einem Konto.
pub async fn load_tasks(
    pool: &SqlitePool,
    http: &reqwest::Client,
    account_id: &str,
    list: &str,
    tz: Tz,
) -> anyhow::Result<Vec<Task>> {
    let account = db::get_account(pool, account_id)
        .await?
        .context("Das Konto wurde entfernt")?;
    match account.kind.as_str() {
        "caldav" => {
            let ics = caldav::todos_ics(&account.credentials(), list).await?;
            if ics.trim().is_empty() {
                return Ok(Vec::new());
            }
            tokio::task::spawn_blocking(move || parse_todos(&ics, tz))
                .await
                .context("Verarbeitung der Aufgaben abgebrochen")?
        }
        "microsoft" => {
            let token = microsoft_token(pool, http, account_id).await?;
            msgraph::tasks(http, &token, list, tz).await
        }
        other => bail!("Unbekannte Kontoart „{other}“"),
    }
}

/// Termine eines Kalenders aus einem Konto, im Format des Kalender-Widgets.
pub async fn load_events(
    pool: &SqlitePool,
    http: &reqwest::Client,
    account_id: &str,
    calendar: &str,
    tz: Tz,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Vec<Occurrence>> {
    let account = db::get_account(pool, account_id)
        .await?
        .context("Das Konto wurde entfernt")?;
    match account.kind.as_str() {
        "caldav" => {
            let ics = caldav::events_ics(&account.credentials(), calendar, from, to).await?;
            if ics.trim().is_empty() {
                return Ok(Vec::new());
            }
            // Große Kalender zu parsen ist rechenintensiv und gehört nicht auf einen Async-Worker.
            let (_, events) = tokio::task::spawn_blocking(move || parse_calendar(&ics, tz, from, to))
                .await
                .context("Kalender-Verarbeitung abgebrochen")??;
            Ok(events)
        }
        "microsoft" => {
            let token = microsoft_token(pool, http, account_id).await?;
            msgraph::events(http, &token, calendar, tz, from, to).await
        }
        other => bail!("Unbekannte Kontoart „{other}“"),
    }
}

// --------------------------------------------------------------------- API

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/accounts", get(list))
        .route("/accounts/caldav", post(add_caldav))
        .route("/accounts/homeassistant", post(add_homeassistant))
        .route("/accounts/{id}/entities", get(entities))
        .route("/accounts/microsoft/start", post(microsoft_start))
        .route("/accounts/microsoft/poll", post(microsoft_poll))
        .route("/accounts/{id}", delete(remove))
        .route("/accounts/{id}/calendars", get(calendars))
        .route("/accounts/{id}/tasklists", get(task_lists))
}

async fn list(State(state): State<AppState>) -> AppResult<Json<Vec<Value>>> {
    Ok(Json(db::list_accounts(&state.pool).await?.iter().map(Account::public).collect()))
}

async fn require_room(state: &AppState) -> AppResult<()> {
    if db::list_accounts(&state.pool).await?.len() >= MAX_ACCOUNTS {
        return Err(AppError::BadRequest(format!("Es lassen sich höchstens {MAX_ACCOUNTS} Konten verbinden")));
    }
    Ok(())
}

fn clean_account_name(raw: &str, fallback: &str) -> String {
    let name = raw.trim();
    let name = if name.is_empty() { fallback.trim() } else { name };
    name.chars().take(80).collect()
}

#[derive(Deserialize)]
struct CaldavInput {
    #[serde(default)]
    name: String,
    url: String,
    username: String,
    password: String,
}

/// Prüft die Zugangsdaten, indem die Kalender abgefragt werden, und speichert das Konto.
async fn add_caldav(State(state): State<AppState>, Json(input): Json<CaldavInput>) -> AppResult<Json<Value>> {
    require_room(&state).await?;
    let url = input.url.trim();
    let parsed = reqwest::Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        .ok_or_else(|| AppError::BadRequest("Die Server-Adresse muss mit https:// oder http:// beginnen".into()))?;
    let username = input.username.trim();
    if username.is_empty() || input.password.is_empty() {
        return Err(AppError::BadRequest("Benutzername und Passwort dürfen nicht leer sein".into()));
    }
    if username.len() > 200 || input.password.len() > 500 || url.len() > 500 {
        return Err(AppError::BadRequest("Eine der Angaben ist zu lang".into()));
    }

    let credentials = Credentials { url: url.to_string(), username: username.to_string(), password: input.password.clone() };
    let found = caldav::discover(&credentials, "VEVENT")
        .await
        .map_err(|e| AppError::Upstream(format!("Verbindung fehlgeschlagen: {e:#}")))?;

    let account = Account {
        id: new_id(),
        kind: "caldav".into(),
        name: clean_account_name(&input.name, parsed.host_str().unwrap_or("CalDAV")),
        config: json!({ "url": url, "username": username, "password": input.password }),
    };
    db::insert_account(&state.pool, &account).await?;
    Ok(Json(json!({ "account": account.public(), "calendars": found })))
}

#[derive(Deserialize)]
struct HomeAssistantInput {
    #[serde(default)]
    name: String,
    url: String,
    token: String,
}

/// Prüft Adresse und Token gegen Home Assistant und speichert die Verbindung.
async fn add_homeassistant(State(state): State<AppState>, Json(input): Json<HomeAssistantInput>) -> AppResult<Json<Value>> {
    require_room(&state).await?;
    let url = input.url.trim().trim_end_matches('/');
    let token = input.token.trim();
    let host = reqwest::Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .and_then(|u| u.host_str().map(str::to_string))
        .ok_or_else(|| AppError::BadRequest("Die Adresse muss mit http:// oder https:// beginnen".into()))?;
    if token.is_empty() || token.len() > 2000 || url.len() > 500 {
        return Err(AppError::BadRequest("Das Zugriffstoken fehlt oder eine Angabe ist zu lang".into()));
    }
    homeassistant::check(state.broker.http(), url, token)
        .await
        .map_err(|e| AppError::Upstream(format!("Verbindung fehlgeschlagen: {e:#}")))?;

    let account = Account {
        id: new_id(),
        kind: "homeassistant".into(),
        name: clean_account_name(&input.name, &host),
        config: json!({ "url": url, "token": token }),
    };
    db::insert_account(&state.pool, &account).await?;
    Ok(Json(json!({ "account": account.public() })))
}

async fn entities(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Vec<Value>>> {
    let (url, token) = homeassistant_connection(&state.pool, &id)
        .await
        .map_err(|e| AppError::BadRequest(format!("{e:#}")))?;
    homeassistant::list_entities(state.broker.http(), &url, &token)
        .await
        .map(Json)
        .map_err(|e| AppError::Upstream(format!("Entitäten konnten nicht geladen werden: {e:#}")))
}

/// Eine begonnene Microsoft-Anmeldung, bis der Nutzer den Code bestätigt hat.
struct Pending {
    client_id: String,
    tenant: String,
    device_code: String,
    expires: Instant,
}

fn pending() -> &'static DashMap<String, Pending> {
    static PENDING: OnceLock<DashMap<String, Pending>> = OnceLock::new();
    PENDING.get_or_init(DashMap::new)
}

#[derive(Deserialize)]
struct MicrosoftStart {
    client_id: String,
    #[serde(default)]
    tenant: String,
}

async fn microsoft_start(State(state): State<AppState>, Json(input): Json<MicrosoftStart>) -> AppResult<Json<Value>> {
    require_room(&state).await?;
    let client_id = input.client_id.trim().to_lowercase();
    if !msgraph::is_client_id(&client_id) {
        return Err(AppError::BadRequest(
            "Die Anwendungs-ID hat die Form 00000000-0000-0000-0000-000000000000".into(),
        ));
    }
    let tenant = match input.tenant.trim() {
        "" => "common".to_string(),
        tenant => tenant.to_string(),
    };
    if !msgraph::is_tenant(&tenant) {
        return Err(AppError::BadRequest("Die Verzeichnis-Angabe ist ungültig".into()));
    }

    let code = msgraph::start_device_flow(state.broker.http(), &client_id, &tenant)
        .await
        .map_err(|e| AppError::Upstream(format!("{e:#}")))?;
    // Für das nächste Konto vorbelegen.
    db::set_setting(&state.pool, "ms_client_id", &client_id).await?;
    db::set_setting(&state.pool, "ms_tenant", &tenant).await?;

    pending().retain(|_, p| p.expires > Instant::now());
    let id = new_id();
    pending().insert(
        id.clone(),
        Pending {
            client_id,
            tenant,
            device_code: code.device_code,
            expires: Instant::now() + Duration::from_secs(code.expires_in),
        },
    );
    Ok(Json(json!({
        "pending": id,
        "user_code": code.user_code,
        "verification_uri": code.verification_uri,
        "interval": code.interval,
        "expires_in": code.expires_in,
    })))
}

#[derive(Deserialize)]
struct MicrosoftPoll {
    pending: String,
}

/// Fragt einmal nach, ob der Code bestätigt wurde; die Verwaltung ruft das im Takt auf.
async fn microsoft_poll(State(state): State<AppState>, Json(input): Json<MicrosoftPoll>) -> AppResult<Json<Value>> {
    let expired = || AppError::BadRequest("Der Code ist abgelaufen. Bitte erneut verbinden.".into());
    let (client_id, tenant, device_code) = {
        let entry = pending().get(&input.pending).ok_or_else(expired)?;
        if entry.expires <= Instant::now() {
            drop(entry);
            pending().remove(&input.pending);
            return Err(expired());
        }
        (entry.client_id.clone(), entry.tenant.clone(), entry.device_code.clone())
    };

    let http = state.broker.http();
    let tokens = match msgraph::poll_device_flow(http, &client_id, &tenant, &device_code).await {
        Ok(Poll::Pending) => return Ok(Json(json!({ "status": "pending" }))),
        Ok(Poll::Done(tokens)) => tokens,
        Err(e) => {
            pending().remove(&input.pending);
            return Err(AppError::Upstream(format!("{e:#}")));
        }
    };
    pending().remove(&input.pending);

    let user = msgraph::user_name(http, &tokens.access_token)
        .await
        .map_err(|e| AppError::Upstream(format!("{e:#}")))?;
    let mut config = json!({ "client_id": client_id, "tenant": tenant, "user": user });
    store_tokens(&mut config, &tokens);
    let account = Account { id: new_id(), kind: "microsoft".into(), name: clean_account_name(&user, "Microsoft"), config };
    db::insert_account(&state.pool, &account).await?;
    Ok(Json(json!({ "status": "done", "account": account.public() })))
}

async fn calendars(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Vec<CalendarInfo>>> {
    let account = db::get_account(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound("Konto nicht gefunden".into()))?;
    list_calendars(&state.pool, state.broker.http(), &account)
        .await
        .map(Json)
        .map_err(|e| AppError::Upstream(format!("Kalender konnten nicht geladen werden: {e:#}")))
}

async fn task_lists(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Vec<CalendarInfo>>> {
    let account = db::get_account(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound("Konto nicht gefunden".into()))?;
    list_task_lists(&state.pool, state.broker.http(), &account)
        .await
        .map(Json)
        .map_err(|e| AppError::Upstream(format!("Listen konnten nicht geladen werden: {e:#}")))
}

/// Entfernt ein Konto und löst seine Kalender und Listen aus allen Widgets.
async fn remove(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<StatusCode> {
    if db::get_account(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound("Konto nicht gefunden".into()));
    }
    db::delete_account(&state.pool, &id).await?;

    for mut widget in db::all_widgets(&state.pool).await? {
        // Je nach Widget heißt die Auswahl „sources“ (Kalender), „lists“ (Aufgaben) oder „entities“.
        let mut changed = false;
        for key in ["sources", "lists", "entities"] {
            let Some(sources) = widget.config[key].as_array() else {
                continue;
            };
            let kept: Vec<Value> = sources
                .iter()
                .filter(|source| source["account"].as_str() != Some(id.as_str()))
                .cloned()
                .collect();
            if kept.len() != sources.len() {
                widget.config[key] = json!(kept);
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        db::update_widget(&state.pool, &widget).await?;
        // Der gespeicherte Stand enthält noch Termine des entfernten Kontos.
        state.broker.forget(widget.id).await;
        state.broker.schedule(&widget);
        state.broker.publish(Event::Layout { display_id: widget.display_id });
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Prüft ein Konto aus einer Sicherung.
pub fn validated(account: Account) -> Result<Account, anyhow::Error> {
    if !is_account_id(&account.id) {
        return Err(anyhow!("Die Sicherung enthält ein Konto mit ungültiger Kennung"));
    }
    if !KINDS.contains(&account.kind.as_str()) {
        return Err(anyhow!("Unbekannte Kontoart „{}“", account.kind));
    }
    if !account.config.is_object() {
        return Err(anyhow!("Das Konto „{}“ ist unvollständig", account.name));
    }
    Ok(Account { name: clean_account_name(&account.name, "Konto"), ..account })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_have_a_fixed_shape() {
        assert!(is_account_id(&new_id()));
        assert!(is_account_id("0123456789abcdef"));
        assert!(!is_account_id("0123456789ABCDEF"));
        assert!(!is_account_id("0123"));
    }

    #[test]
    fn public_view_hides_secrets() {
        let caldav = Account {
            id: new_id(),
            kind: "caldav".into(),
            name: "iCloud".into(),
            config: json!({ "url": "https://caldav.icloud.com", "username": "ich@example.org", "password": "geheim" }),
        };
        let view = caldav.public();
        assert_eq!(view["detail"], "ich@example.org · caldav.icloud.com");
        assert!(!view.to_string().contains("geheim"));

        let microsoft = Account {
            id: new_id(),
            kind: "microsoft".into(),
            name: "Arbeit".into(),
            config: json!({ "user": "ich@contoso.com", "refresh_token": "geheim", "access_token": "geheim" }),
        };
        assert_eq!(microsoft.public()["detail"], "ich@contoso.com");
        assert!(!microsoft.public().to_string().contains("geheim"));
    }

    #[test]
    fn accounts_from_backups_are_checked() {
        let good = Account { id: "0123456789abcdef".into(), kind: "caldav".into(), name: " ".into(), config: json!({}) };
        assert_eq!(validated(good.clone()).unwrap().name, "Konto");
        assert!(validated(Account { id: "x".into(), ..good.clone() }).is_err());
        assert!(validated(Account { kind: "ftp".into(), ..good.clone() }).is_err());
        assert!(validated(Account { config: json!([]), ..good }).is_err());
    }
}
