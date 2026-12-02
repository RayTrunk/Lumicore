use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;

use crate::accounts::Account;
use crate::models::{CacheEntry, Display, DisplayRow, LayoutItem, Theme, Widget, WidgetRow};

pub async fn connect(path: &Path) -> anyhow::Result<SqlitePool> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Verzeichnis {} konnte nicht angelegt werden", parent.display()))?;
    }
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .with_context(|| format!("Datenbank {} konnte nicht geöffnet werden", path.display()))?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("Datenbank-Migration fehlgeschlagen")?;
    Ok(pool)
}

// ---------------------------------------------------------------- Displays

pub async fn list_displays(pool: &SqlitePool) -> sqlx::Result<Vec<Display>> {
    let rows = sqlx::query_as::<_, DisplayRow>(
        "SELECT id, slug, name, theme, grid_cols, created_at FROM displays ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(Display::from).collect())
}

pub async fn get_display(pool: &SqlitePool, id: i64) -> sqlx::Result<Option<Display>> {
    let row = sqlx::query_as::<_, DisplayRow>(
        "SELECT id, slug, name, theme, grid_cols, created_at FROM displays WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(Display::from))
}

pub async fn get_display_by_slug(pool: &SqlitePool, slug: &str) -> sqlx::Result<Option<Display>> {
    let row = sqlx::query_as::<_, DisplayRow>(
        "SELECT id, slug, name, theme, grid_cols, created_at FROM displays WHERE slug = ?",
    )
    .bind(slug)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(Display::from))
}

pub async fn insert_display(pool: &SqlitePool, slug: &str, name: &str, theme: &Theme) -> sqlx::Result<i64> {
    let result = sqlx::query("INSERT INTO displays (slug, name, theme) VALUES (?, ?, ?)")
        .bind(slug)
        .bind(name)
        .bind(theme_json(theme))
        .execute(pool)
        .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update_display(pool: &SqlitePool, id: i64, slug: &str, name: &str, theme: &Theme) -> sqlx::Result<()> {
    sqlx::query("UPDATE displays SET slug = ?, name = ?, theme = ? WHERE id = ?")
        .bind(slug)
        .bind(name)
        .bind(theme_json(theme))
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_display(pool: &SqlitePool, id: i64) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM displays WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

fn theme_json(theme: &Theme) -> String {
    serde_json::to_string(theme).unwrap_or_else(|_| "{}".into())
}

// ----------------------------------------------------------------- Widgets

const WIDGET_SELECT: &str = "SELECT id, display_id, widget_type, title, grid_x, grid_y, grid_w, grid_h, \
     config, refresh_interval_sec, enabled, page FROM widgets";

pub async fn all_widgets(pool: &SqlitePool) -> sqlx::Result<Vec<Widget>> {
    let sql = format!("{WIDGET_SELECT} ORDER BY id");
    let rows = sqlx::query_as::<_, WidgetRow>(&sql).fetch_all(pool).await?;
    Ok(rows.into_iter().map(Widget::from).collect())
}

pub async fn list_widgets(pool: &SqlitePool, display_id: i64) -> sqlx::Result<Vec<Widget>> {
    let sql = format!("{WIDGET_SELECT} WHERE display_id = ? ORDER BY grid_y, grid_x, id");
    let rows = sqlx::query_as::<_, WidgetRow>(&sql).bind(display_id).fetch_all(pool).await?;
    Ok(rows.into_iter().map(Widget::from).collect())
}

pub async fn get_widget(pool: &SqlitePool, id: i64) -> sqlx::Result<Option<Widget>> {
    let sql = format!("{WIDGET_SELECT} WHERE id = ?");
    let row = sqlx::query_as::<_, WidgetRow>(&sql).bind(id).fetch_optional(pool).await?;
    Ok(row.map(Widget::from))
}

/// Legt ein Widget an und liefert dessen neue ID. Das Feld `id` der Eingabe wird ignoriert.
pub async fn insert_widget(pool: &SqlitePool, widget: &Widget) -> sqlx::Result<i64> {
    let result = sqlx::query(
        "INSERT INTO widgets (display_id, widget_type, title, grid_x, grid_y, grid_w, grid_h, \
         config, refresh_interval_sec, enabled, page) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(widget.display_id)
    .bind(&widget.widget_type)
    .bind(&widget.title)
    .bind(widget.grid_x)
    .bind(widget.grid_y)
    .bind(widget.grid_w)
    .bind(widget.grid_h)
    .bind(widget.config.to_string())
    .bind(widget.refresh_interval_sec)
    .bind(widget.enabled)
    .bind(widget.page)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update_widget(pool: &SqlitePool, widget: &Widget) -> sqlx::Result<()> {
    sqlx::query("UPDATE widgets SET title = ?, config = ?, refresh_interval_sec = ?, enabled = ? WHERE id = ?")
        .bind(&widget.title)
        .bind(widget.config.to_string())
        .bind(widget.refresh_interval_sec)
        .bind(widget.enabled)
        .bind(widget.id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Verschiebt ein Widget auf eine andere Seite, an den dort freien Platz.
pub async fn move_widget(pool: &SqlitePool, id: i64, page: i64, slot: &LayoutItem) -> sqlx::Result<()> {
    sqlx::query("UPDATE widgets SET page = ?, grid_x = ?, grid_y = ?, grid_w = ?, grid_h = ? WHERE id = ?")
        .bind(page)
        .bind(slot.grid_x)
        .bind(slot.grid_y)
        .bind(slot.grid_w)
        .bind(slot.grid_h)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_widget(pool: &SqlitePool, id: i64) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM widgets WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

pub async fn update_layout(pool: &SqlitePool, display_id: i64, items: &[LayoutItem]) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    for item in items {
        sqlx::query(
            "UPDATE widgets SET grid_x = ?, grid_y = ?, grid_w = ?, grid_h = ? WHERE id = ? AND display_id = ?",
        )
        .bind(item.grid_x)
        .bind(item.grid_y)
        .bind(item.grid_w)
        .bind(item.grid_h)
        .bind(item.id)
        .bind(display_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

// ------------------------------------------------------------ Widget-Cache

pub async fn load_cache(pool: &SqlitePool) -> sqlx::Result<Vec<(i64, CacheEntry)>> {
    let rows = sqlx::query_as::<_, (i64, Option<String>, Option<String>, Option<String>)>(
        "SELECT widget_id, payload, updated_at, last_error FROM widget_cache",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, payload, updated_at, last_error)| {
            let payload = payload.and_then(|p| serde_json::from_str::<Value>(&p).ok());
            (id, CacheEntry { payload, updated_at, last_error })
        })
        .collect())
}

pub async fn save_cache_ok(pool: &SqlitePool, widget_id: i64, payload: &Value, updated_at: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO widget_cache (widget_id, payload, updated_at, last_error) VALUES (?, ?, ?, NULL) \
         ON CONFLICT (widget_id) DO UPDATE SET payload = excluded.payload, \
         updated_at = excluded.updated_at, last_error = NULL",
    )
    .bind(widget_id)
    .bind(payload.to_string())
    .bind(updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Merkt sich den Fehler, behält aber den letzten gültigen Datenstand als Fallback.
pub async fn save_cache_err(pool: &SqlitePool, widget_id: i64, error: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO widget_cache (widget_id, last_error) VALUES (?, ?) \
         ON CONFLICT (widget_id) DO UPDATE SET last_error = excluded.last_error",
    )
    .bind(widget_id)
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn clear_cache(pool: &SqlitePool, widget_id: i64) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM widget_cache WHERE widget_id = ?")
        .bind(widget_id)
        .execute(pool)
        .await?;
    Ok(())
}

// ----------------------------------------------------------- Einstellungen

pub async fn get_setting(pool: &SqlitePool, key: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar::<_, String>("SELECT value FROM app_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES (?, ?) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_setting(pool: &SqlitePool, key: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM app_settings WHERE key = ?").bind(key).execute(pool).await?;
    Ok(())
}

/// Namen aller Einstellungen, die mit `prefix` beginnen.
pub async fn setting_keys(pool: &SqlitePool, prefix: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar::<_, String>("SELECT key FROM app_settings WHERE substr(key, 1, length(?)) = ?")
        .bind(prefix)
        .bind(prefix)
        .fetch_all(pool)
        .await
}

// --------------------------------------------------------------- Sicherung

/// Ersetzt alle Displays und Widgets sowie Zeitzone und Einheiten in einer Transaktion.
/// Das Admin-Passwort bleibt unberührt. Die Sicherung muss bereits geprüft sein.
pub async fn replace_all(pool: &SqlitePool, backup: &crate::backup::Backup) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM widget_cache").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM widgets").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM displays").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM accounts").execute(&mut *tx).await?;
    for account in &backup.accounts {
        sqlx::query("INSERT INTO accounts (id, kind, name, config) VALUES (?, ?, ?, ?)")
            .bind(&account.id)
            .bind(&account.kind)
            .bind(&account.name)
            .bind(account.config.to_string())
            .execute(&mut *tx)
            .await?;
    }
    for display in &backup.displays {
        let display_id = sqlx::query("INSERT INTO displays (slug, name, theme) VALUES (?, ?, ?)")
            .bind(&display.slug)
            .bind(&display.name)
            .bind(theme_json(&display.theme))
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
        for widget in &display.widgets {
            sqlx::query(
                "INSERT INTO widgets (display_id, widget_type, title, grid_x, grid_y, grid_w, grid_h, \
                 config, refresh_interval_sec, enabled, page) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(display_id)
            .bind(&widget.widget_type)
            .bind(&widget.title)
            .bind(widget.grid_x)
            .bind(widget.grid_y)
            .bind(widget.grid_w)
            .bind(widget.grid_h)
            .bind(widget.config.to_string())
            .bind(widget.refresh_interval_sec)
            .bind(widget.enabled)
            .bind(widget.page)
            .execute(&mut *tx)
            .await?;
        }
    }
    let settings = &backup.settings;
    for (key, value) in [
        ("timezone", settings.timezone.as_str()),
        ("units", settings.units.as_str()),
        ("setup_done", "1"),
        ("language", settings.language.as_str()),
        ("unsplash_key", settings.unsplash_key.as_str()),
        ("flickr_key", settings.flickr_key.as_str()),
        ("europeana_key", settings.europeana_key.as_str()),
    ] {
        // Was die Sicherung nicht kennt, fällt auf den Standard zurück.
        if value.is_empty() {
            sqlx::query("DELETE FROM app_settings WHERE key = ?").bind(key).execute(&mut *tx).await?;
            continue;
        }
        sqlx::query(
            "INSERT INTO app_settings (key, value) VALUES (?, ?) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

// ------------------------------------------------------------------ Konten

type AccountRow = (String, String, String, String);

fn account_from((id, kind, name, config): AccountRow) -> Account {
    Account { id, kind, name, config: serde_json::from_str(&config).unwrap_or(Value::Null) }
}

pub async fn list_accounts(pool: &SqlitePool) -> sqlx::Result<Vec<Account>> {
    let rows = sqlx::query_as::<_, AccountRow>("SELECT id, kind, name, config FROM accounts ORDER BY created_at, id")
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(account_from).collect())
}

pub async fn get_account(pool: &SqlitePool, id: &str) -> sqlx::Result<Option<Account>> {
    let row = sqlx::query_as::<_, AccountRow>("SELECT id, kind, name, config FROM accounts WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(account_from))
}

pub async fn insert_account(pool: &SqlitePool, account: &Account) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO accounts (id, kind, name, config) VALUES (?, ?, ?, ?)")
        .bind(&account.id)
        .bind(&account.kind)
        .bind(&account.name)
        .bind(account.config.to_string())
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_account_config(pool: &SqlitePool, id: &str, config: &Value) -> sqlx::Result<()> {
    sqlx::query("UPDATE accounts SET config = ? WHERE id = ?")
        .bind(config.to_string())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_account(pool: &SqlitePool, id: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM accounts WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}
