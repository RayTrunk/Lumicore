use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use serde_json::{json, Map, Value};
use tokio::sync::broadcast::error::RecvError;

use crate::broker::Event;
use crate::models::Display;
use crate::{db, widgets, AppState};

pub async fn handler(ws: WebSocketUpgrade, Path(slug): Path<String>, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| async move {
        if let Err(e) = serve(socket, state, slug).await {
            tracing::debug!(error = %e, "Display-Verbindung beendet");
        }
    })
}

/// Vollständiger Zustand eines Displays, wie ihn der Display-Client zum Rendern braucht.
/// Geheime Konfigurationsfelder (URLs mit Tokens, Header) sind nicht enthalten.
pub async fn snapshot(state: &AppState, display: &Display) -> sqlx::Result<Value> {
    let all = db::list_widgets(&state.pool, display.id).await?;
    let mut data = Map::new();
    let mut list = Vec::with_capacity(all.len());
    for widget in &all {
        let polls = widgets::kind(&widget.widget_type).map(|k| k.polls).unwrap_or(false);
        if polls {
            data.insert(widget.id.to_string(), json!(state.broker.entry(widget.id)));
        }
        list.push(json!({
            "id": widget.id,
            "widget_type": widget.widget_type,
            "title": widget.title,
            "grid_x": widget.grid_x,
            "grid_y": widget.grid_y,
            "grid_w": widget.grid_w,
            "grid_h": widget.grid_h,
            "enabled": widget.enabled,
            "page": widget.page,
            "polls": polls,
            "config": widgets::public_config(&widget.widget_type, &widget.config),
        }));
    }
    let timezone = db::get_setting(&state.pool, "timezone").await?.unwrap_or_default();
    Ok(json!({
        "type": "state",
        "boot_id": state.info.boot_id,
        "display": display,
        "widgets": list,
        "data": data,
        "settings": {
            "timezone": timezone,
            "language": db::get_setting(&state.pool, "language").await?.unwrap_or_else(|| "auto".into()),
        },
        "setup": setup_info(state),
        "background": crate::background::current(&state.pool, &display.theme).await,
    }))
}

fn setup_info(state: &AppState) -> Value {
    json!({ "admin_url": state.info.admin_url, "qr_svg": state.info.qr_svg })
}

async fn send(socket: &mut WebSocket, value: &Value) -> Result<(), axum::Error> {
    socket.send(Message::Text(value.to_string().into())).await
}

async fn serve(mut socket: WebSocket, state: AppState, slug: String) -> anyhow::Result<()> {
    // Zuerst abonnieren, dann den Zustand lesen: so geht keine Änderung verloren.
    let mut events = state.broker.subscribe();
    let Some(display) = db::get_display_by_slug(&state.pool, &slug).await? else {
        send(&mut socket, &json!({ "type": "missing", "slug": slug, "setup": setup_info(&state) })).await?;
        return Ok(());
    };
    let display_id = display.id;
    send(&mut socket, &snapshot(&state, &display).await?).await?;

    let mut ping = tokio::time::interval(Duration::from_secs(25));
    ping.tick().await;

    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            _ = ping.tick() => socket.send(Message::Ping(Vec::new().into())).await?,
            event = events.recv() => {
                let resync = match event {
                    Ok(Event::Data { display_id: d, widget_id }) if d == display_id => {
                        let entry = state.broker.entry(widget_id);
                        send(&mut socket, &json!({ "type": "data", "widget_id": widget_id, "entry": entry })).await?;
                        false
                    }
                    Ok(Event::Reload { display_id: d }) if d == display_id => {
                        send(&mut socket, &json!({ "type": "reload" })).await?;
                        false
                    }
                    Ok(Event::Removed { display_id: d }) if d == display_id => {
                        send(&mut socket, &json!({ "type": "gone", "setup": setup_info(&state) })).await?;
                        break;
                    }
                    Ok(Event::Layout { display_id: d }) => d == display_id,
                    Ok(Event::Shutdown) | Err(RecvError::Closed) => break,
                    Ok(_) => false,
                    // Bei verpassten Ereignissen den kompletten Zustand neu senden.
                    Err(RecvError::Lagged(_)) => true,
                };
                if resync {
                    match db::get_display(&state.pool, display_id).await? {
                        Some(display) => send(&mut socket, &snapshot(&state, &display).await?).await?,
                        None => {
                            send(&mut socket, &json!({ "type": "gone", "setup": setup_info(&state) })).await?;
                            break;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
