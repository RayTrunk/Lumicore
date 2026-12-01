CREATE TABLE displays (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    slug       TEXT    NOT NULL UNIQUE,
    name       TEXT    NOT NULL,
    theme      TEXT    NOT NULL DEFAULT '{}',
    grid_cols  INTEGER NOT NULL DEFAULT 12,
    created_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE TABLE widgets (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    display_id           INTEGER NOT NULL REFERENCES displays (id) ON DELETE CASCADE,
    widget_type          TEXT    NOT NULL,
    title                TEXT    NOT NULL DEFAULT '',
    grid_x               INTEGER NOT NULL DEFAULT 0,
    grid_y               INTEGER NOT NULL DEFAULT 0,
    grid_w               INTEGER NOT NULL DEFAULT 4,
    grid_h               INTEGER NOT NULL DEFAULT 2,
    config               TEXT    NOT NULL DEFAULT '{}',
    refresh_interval_sec INTEGER NOT NULL DEFAULT 600,
    enabled              INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX idx_widgets_display ON widgets (display_id);

CREATE TABLE widget_cache (
    widget_id  INTEGER PRIMARY KEY REFERENCES widgets (id) ON DELETE CASCADE,
    payload    TEXT,
    updated_at TEXT,
    last_error TEXT
);

CREATE TABLE app_settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

INSERT INTO displays (slug, name) VALUES ('default', 'Standard');
