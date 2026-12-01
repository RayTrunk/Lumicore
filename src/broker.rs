use std::sync::Arc;
use std::time::Duration;

use anyhow::anyhow;
use chrono::{SecondsFormat, Utc};
use dashmap::DashMap;
use sqlx::SqlitePool;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use crate::db;
use crate::models::{CacheEntry, Widget};
use crate::widgets::{self, FetchCtx};

/// Obergrenze für einen einzelnen Abruf inklusive Parsen.
const FETCH_TIMEOUT: Duration = Duration::from_secs(45);
/// Nach einem Fehler wird spätestens nach dieser Zeit erneut abgerufen.
const RETRY_SECS: u64 = 60;

#[derive(Debug, Clone)]
pub enum Event {
    /// Layout, Theme oder Widget-Konfiguration eines Displays haben sich geändert.
    Layout { display_id: i64 },
    /// Für ein Widget liegt ein neuer Datenstand (oder ein neuer Fehler) vor.
    Data { display_id: i64, widget_id: i64 },
    /// Das Display soll die Seite neu laden.
    Reload { display_id: i64 },
    /// Das Display wurde gelöscht.
    Removed { display_id: i64 },
    /// Der Server fährt herunter.
    Shutdown,
}

/// Zentrale Datendrehscheibe: ruft Datenquellen im Hintergrund ab, hält den letzten
/// gültigen Stand im Speicher und in SQLite und meldet Änderungen an alle Displays.
pub struct DataBroker {
    pool: SqlitePool,
    http: reqwest::Client,
    cache: DashMap<i64, CacheEntry>,
    tasks: DashMap<i64, JoinHandle<()>>,
    events: broadcast::Sender<Event>,
}

impl DataBroker {
    pub fn new(pool: SqlitePool, http: reqwest::Client) -> Arc<Self> {
        let (events, _) = broadcast::channel(256);
        Arc::new(Self {
            pool,
            http,
            cache: DashMap::new(),
            tasks: DashMap::new(),
            events,
        })
    }

    /// Lädt den gespeicherten Cache und startet die Abruf-Tasks aller aktiven Widgets.
    pub async fn start(self: &Arc<Self>) -> anyhow::Result<()> {
        for (widget_id, entry) in db::load_cache(&self.pool).await? {
            self.cache.insert(widget_id, entry);
        }
        for widget in db::all_widgets(&self.pool).await? {
            self.schedule(&widget);
        }
        Ok(())
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn publish(&self, event: Event) {
        // Ein Fehler bedeutet nur, dass gerade kein Display verbunden ist.
        let _ = self.events.send(event);
    }

    pub fn entry(&self, widget_id: i64) -> CacheEntry {
        self.cache.get(&widget_id).map(|e| e.value().clone()).unwrap_or_default()
    }

    /// (Neu-)Startet den Abruf-Task eines Widgets. Deaktivierte Widgets und Typen
    /// ohne Datenquelle (z. B. die Uhr) bekommen keinen Task.
    pub fn schedule(self: &Arc<Self>, widget: &Widget) {
        self.unschedule(widget.id);
        let Some(kind) = widgets::kind(&widget.widget_type) else {
            return;
        };
        if !widget.enabled || !kind.polls {
            return;
        }
        let secs = widget.refresh_interval_sec.max(kind.min_refresh).max(1) as u64;
        let broker = Arc::clone(self);
        let widget_id = widget.id;
        let widget = widget.clone();
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(secs));
            ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                if !broker.refresh(&widget).await {
                    ticker.reset_after(Duration::from_secs(secs.min(RETRY_SECS)));
                }
            }
        });
        self.tasks.insert(widget_id, handle);
    }

    pub fn unschedule(&self, widget_id: i64) {
        if let Some((_, handle)) = self.tasks.remove(&widget_id) {
            handle.abort();
        }
    }

    /// Stoppt den Abruf und verwirft den gespeicherten Datenstand.
    pub async fn forget(&self, widget_id: i64) {
        self.unschedule(widget_id);
        self.cache.remove(&widget_id);
        if let Err(e) = db::clear_cache(&self.pool, widget_id).await {
            tracing::warn!(widget_id, error = %e, "Cache konnte nicht gelöscht werden");
        }
    }

    /// Ruft die Datenquelle eines Widgets einmal ab. Liefert `true` bei Erfolg.
    pub async fn refresh(&self, widget: &Widget) -> bool {
        let ctx = FetchCtx {
            http: self.http.clone(),
            pool: self.pool.clone(),
            tz: self.timezone().await,
        };
        let fetch = widgets::fetch(&ctx, &widget.widget_type, &widget.config);
        let result = match tokio::time::timeout(FETCH_TIMEOUT, fetch).await {
            Ok(result) => result,
            Err(_) => Err(anyhow!("Zeitüberschreitung beim Abruf")),
        };
        let ok = result.is_ok();
        match result {
            Ok(payload) => {
                let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
                if let Err(e) = db::save_cache_ok(&self.pool, widget.id, &payload, &now).await {
                    tracing::warn!(widget_id = widget.id, error = %e, "Cache konnte nicht gespeichert werden");
                }
                self.cache.insert(
                    widget.id,
                    CacheEntry {
                        payload: Some(payload),
                        updated_at: Some(now),
                        last_error: None,
                    },
                );
            }
            Err(e) => {
                let message = format!("{e:#}");
                tracing::warn!(widget_id = widget.id, kind = %widget.widget_type, error = %message, "Abruf fehlgeschlagen");
                if let Err(e) = db::save_cache_err(&self.pool, widget.id, &message).await {
                    tracing::warn!(widget_id = widget.id, error = %e, "Fehler konnte nicht gespeichert werden");
                }
                let mut entry = self.entry(widget.id);
                entry.last_error = Some(message);
                self.cache.insert(widget.id, entry);
            }
        }
        self.publish(Event::Data {
            display_id: widget.display_id,
            widget_id: widget.id,
        });
        ok
    }

    async fn timezone(&self) -> chrono_tz::Tz {
        db::get_setting(&self.pool, "timezone")
            .await
            .ok()
            .flatten()
            .and_then(|tz| tz.parse().ok())
            .unwrap_or(chrono_tz::Tz::UTC)
    }
}
