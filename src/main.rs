mod accounts;
mod api;
mod background;
mod backup;
mod broker;
mod caldav;
mod db;
mod error;
mod media;
mod models;
mod msgraph;
mod widgets;
mod ws;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use clap::Parser;
use qrcode::render::svg;
use qrcode::QrCode;
use rust_embed::RustEmbed;
use sqlx::SqlitePool;

use crate::broker::{DataBroker, Event};
use crate::error::AppResult;

/// Lumicore – selbstgehostetes Smart-Display-Dashboard als einzelne Binary.
#[derive(Parser, Debug)]
#[command(name = "lumicore", version, about)]
struct Cli {
    /// Port des Webservers
    #[arg(long, env = "LUMICORE_PORT", default_value_t = 8080)]
    port: u16,

    /// Adresse, an die der Webserver gebunden wird
    #[arg(long, env = "LUMICORE_BIND", default_value = "0.0.0.0")]
    bind: IpAddr,

    /// Pfad der SQLite-Datenbank
    #[arg(long, env = "LUMICORE_DB", default_value = "./lumicore.db")]
    db: PathBuf,

    /// Gibt die URL für den Kiosk-Browser aus und beendet sich (optional mit Display-Kurzname)
    #[arg(long, value_name = "SLUG", num_args = 0..=1, default_missing_value = "default")]
    kiosk_url: Option<String>,
}

#[derive(RustEmbed)]
#[folder = "assets/"]
struct Assets;

pub struct ServerInfo {
    pub base_url: String,
    pub admin_url: String,
    pub qr_svg: String,
    /// Ändert sich bei jedem Serverstart; Displays laden sich dann neu.
    pub boot_id: String,
}

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub broker: Arc<DataBroker>,
    pub info: Arc<ServerInfo>,
    /// Zuletzt erfolgreich geprüfte Kombination aus Authorization-Header und Passwort-Hash.
    pub auth_cache: Arc<Mutex<Option<(String, String)>>>,
    /// Sitzungen der Anmeldeseite: Kennung des Cookies und Ablaufzeit (Unix-Sekunden).
    /// Sie leben nur im Arbeitsspeicher; nach einem Neustart meldet man sich neu an.
    pub sessions: Arc<Mutex<HashMap<String, i64>>>,
    /// Ordner für hochgeladene Fotos, neben der Datenbank.
    pub media_dir: Arc<PathBuf>,
    /// Damit legt ein anderes Gerät das erste Admin-Passwort fest; steht nur im Protokoll.
    pub setup_code: Arc<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let base_url = base_url(cli.bind, cli.port);

    if let Some(slug) = &cli.kiosk_url {
        println!("{base_url}/display/{slug}");
        return Ok(());
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("LUMICORE_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let pool = db::connect(&cli.db).await?;
    if db::get_setting(&pool, "timezone").await?.is_none() {
        let timezone = iana_time_zone::get_timezone()
            .ok()
            .filter(|tz| tz.parse::<chrono_tz::Tz>().is_ok())
            .unwrap_or_else(|| "UTC".to_string());
        db::set_setting(&pool, "timezone", &timezone).await?;
    }

    let http = reqwest::Client::builder()
        .user_agent(concat!("lumicore/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .context("HTTP-Client konnte nicht erstellt werden")?;

    let broker = DataBroker::new(pool.clone(), http);
    broker.start().await.context("Datenquellen konnten nicht gestartet werden")?;

    let admin_url = format!("{base_url}/admin");
    let state = AppState {
        pool: pool.clone(),
        broker: Arc::clone(&broker),
        info: Arc::new(ServerInfo {
            qr_svg: qr_svg(&admin_url)?,
            admin_url: admin_url.clone(),
            base_url: base_url.clone(),
            boot_id: chrono::Utc::now().timestamp_millis().to_string(),
        }),
        auth_cache: Arc::new(Mutex::new(None)),
        sessions: Arc::new(Mutex::new(HashMap::new())),
        media_dir: Arc::new(cli.db.with_extension("media")),
        setup_code: Arc::new(api::new_setup_code()),
    };
    // Fotos gelöschter Widgets entfernen, falls der Server beim letzten Mal vorher beendet wurde.
    tokio::spawn({
        let state = state.clone();
        async move { media::collect_garbage(&state).await }
    });
    background::spawn(state.clone());

    let addr = SocketAddr::new(cli.bind, cli.port);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("{addr} konnte nicht geöffnet werden (Port belegt?)"))?;

    tracing::info!("Lumicore {} läuft", env!("CARGO_PKG_VERSION"));
    tracing::info!("Display: {base_url}/");
    tracing::info!("Admin:   {admin_url}");
    if !api::has_password(&pool).await? {
        tracing::warn!(
            "Es ist kein Admin-Passwort gesetzt. Die Verwaltung ist nur von diesem Gerät aus offen \
             (http://localhost:{}/admin). Einrichtungscode für andere Geräte: {}",
            cli.port,
            state.setup_code
        );
    }

    // Die Adresse der Gegenstelle entscheidet, ob eine Anfrage vom Gerät selbst kommt.
    axum::serve(listener, router(state).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(shutdown(broker))
        .await
        .context("Webserver wurde unerwartet beendet")?;

    pool.close().await;
    Ok(())
}

fn router(state: AppState) -> Router {
    let admin = Router::new()
        .route("/admin", get(admin_page))
        .nest("/api", api::router())
        .route_layer(axum::middleware::from_fn_with_state(state.clone(), api::require_admin));

    Router::new()
        .route("/", get(index))
        .route("/display/{slug}", get(display_page))
        .route("/ws/display/{slug}", get(ws::handler))
        .route("/assets/{*path}", get(asset))
        .route("/media/{name}", get(media::serve))
        .route("/healthz", get(|| async { "ok" }))
        // Die Anmeldung selbst muss ohne Anmeldung erreichbar sein.
        .route("/api/login", post(api::login))
        .route("/api/logout", post(api::logout))
        // Erstes Passwort von einem anderen Gerät aus; verlangt den Einrichtungscode.
        .route("/api/setup-password", post(api::first_password))
        .merge(admin)
        .layer(axum::middleware::from_fn(api::same_origin_only))
        .with_state(state)
}

async fn shutdown(broker: Arc<DataBroker>) {
    if tokio::signal::ctrl_c().await.is_err() {
        // Ohne Signalbehandlung läuft der Server bis zum Prozessende weiter.
        std::future::pending::<()>().await;
    }
    tracing::info!("Lumicore wird beendet");
    // Offene Display-Verbindungen schließen, damit der Server sauber herunterfährt.
    broker.publish(Event::Shutdown);
}

/// `/` leitet auf das erste Display weiter.
async fn index(State(state): State<AppState>) -> AppResult<Response> {
    let displays = db::list_displays(&state.pool).await?;
    let slug = displays.first().map(|d| d.slug.as_str()).unwrap_or("default");
    Ok(Redirect::temporary(&format!("/display/{slug}")).into_response())
}

async fn display_page(headers: HeaderMap) -> Response {
    embedded("display.html", &headers)
}

async fn admin_page(headers: HeaderMap) -> Response {
    embedded("admin.html", &headers)
}

async fn asset(Path(path): Path<String>, headers: HeaderMap) -> Response {
    embedded(&path, &headers)
}

/// Liefert eine in die Binary eingebettete Datei aus, mit ETag für schnelle Wiederaufrufe.
pub(crate) fn embedded(path: &str, headers: &HeaderMap) -> Response {
    let Some(file) = Assets::get(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let digest: String = file.metadata.sha256_hash().iter().take(12).map(|b| format!("{b:02x}")).collect();
    let etag = format!("\"{digest}\"");
    if headers.get(IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
        return (StatusCode::NOT_MODIFIED, [(ETAG, etag)]).into_response();
    }
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    (
        [
            (CONTENT_TYPE, mime.as_ref().to_string()),
            (ETAG, etag),
            (CACHE_CONTROL, "no-cache".to_string()),
        ],
        file.data.into_owned(),
    )
        .into_response()
}

fn qr_svg(url: &str) -> anyhow::Result<String> {
    let code = QrCode::new(url.as_bytes()).context("QR-Code konnte nicht erzeugt werden")?;
    let image = code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build();
    // Die XML-Deklaration stört beim Einbetten in HTML.
    Ok(match image.find("<svg") {
        Some(start) => image[start..].to_string(),
        None => image,
    })
}

/// Adresse, unter der dieser Server im lokalen Netz erreichbar ist.
fn base_url(bind: IpAddr, port: u16) -> String {
    let host = if bind.is_unspecified() {
        local_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
    } else {
        bind
    };
    match host {
        IpAddr::V4(ip) => format!("http://{ip}:{port}"),
        IpAddr::V6(ip) => format!("http://[{ip}]:{port}"),
    }
}

/// Ermittelt die ausgehende LAN-Adresse. Es wird kein Paket gesendet: ein
/// UDP-„connect“ wählt lediglich die passende Netzwerkschnittstelle.
fn local_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|addr| addr.ip()).filter(|ip| !ip.is_unspecified())
}
