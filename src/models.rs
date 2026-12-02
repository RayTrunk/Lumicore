use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;

pub const FONT_FAMILIES: &[&str] = &["inter", "roboto", "serif", "mono"];

/// Darstellung eines Displays. Wird als JSON in `displays.theme` gespeichert;
/// fehlende Felder fallen auf die Standardwerte zurück.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Theme {
    pub background: String,
    pub text_color: String,
    pub accent: String,
    pub font_family: String,
    pub scale: f64,
    pub width: i64,
    pub height: i64,
    pub grid_rows: i64,
    /// Nachtmodus: `off`, `dim` (abdunkeln) oder `black` (schwarzes Bild).
    pub night_mode: String,
    /// Beginn und Ende der Nacht als `HH:MM` in der globalen Zeitzone.
    pub night_start: String,
    pub night_end: String,
    /// Helligkeit im Modus `dim`, 1.0 = unverändert.
    pub night_brightness: f64,
    /// Versetzt den Inhalt minütlich um wenige Pixel (Einbrennschutz für OLED).
    pub pixel_shift: bool,
    /// Anzahl der Seiten, zwischen denen das Display wechselt.
    pub pages: i64,
    /// Sekunden, die eine Seite stehen bleibt.
    pub page_interval: i64,
    /// Hintergrundbild: `none`, `upload` (eigenes Foto), `bing` oder `wikimedia` (Bild des
    /// Tages), `unsplash`, `flickr` oder `europeana` (täglich ein Bild zum Suchbegriff),
    /// `feed` (täglich ein Bild aus einem RSS- oder Atom-Feed), `chromecast` (täglich ein Bild
    /// aus dem Archiv der Chromecast-Hintergründe auf luke.lol).
    pub bg_source: String,
    /// Dateiname des eigenen Fotos im Medienordner.
    pub bg_image: String,
    /// Suchbegriff für Unsplash, Flickr und Europeana.
    pub bg_query: String,
    /// Adresse des RSS- oder Atom-Feeds für die Quelle `feed`.
    pub bg_feed: String,
    /// Abdunklung des Bildes, damit die Schrift lesbar bleibt (0 = keine).
    pub bg_dim: f64,
    /// Bildnachweis unten rechts einblenden.
    pub bg_credit: bool,
}

pub const NIGHT_MODES: &[&str] = &["off", "dim", "black"];
pub const MAX_PAGES: i64 = 8;

fn is_clock_time(s: &str) -> bool {
    match s.split_once(':') {
        Some((h, m)) => {
            h.len() == 2
                && m.len() == 2
                && h.parse::<u32>().is_ok_and(|h| h < 24)
                && m.parse::<u32>().is_ok_and(|m| m < 60)
        }
        None => false,
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: "#000000".into(),
            text_color: "#ffffff".into(),
            accent: "#7dd3fc".into(),
            font_family: "inter".into(),
            scale: 1.0,
            width: 1920,
            height: 1080,
            grid_rows: 8,
            night_mode: "off".into(),
            night_start: "22:00".into(),
            night_end: "06:30".into(),
            night_brightness: 0.3,
            pixel_shift: false,
            pages: 1,
            page_interval: 30,
            bg_source: "none".into(),
            bg_image: String::new(),
            bg_query: String::new(),
            bg_feed: String::new(),
            bg_dim: 0.45,
            bg_credit: true,
        }
    }
}

impl Theme {
    pub fn validated(mut self) -> Result<Self, String> {
        for (label, color) in [
            ("Hintergrundfarbe", &self.background),
            ("Textfarbe", &self.text_color),
            ("Akzentfarbe", &self.accent),
        ] {
            if !is_hex_color(color) {
                return Err(format!("{label} muss ein Hex-Farbwert wie #000000 sein"));
            }
        }
        if !FONT_FAMILIES.contains(&self.font_family.as_str()) {
            return Err("Unbekannte Schriftart".into());
        }
        if !crate::background::SOURCES.contains(&self.bg_source.as_str()) {
            return Err("Unbekannte Quelle für das Hintergrundbild".into());
        }
        if !self.bg_image.is_empty() && !crate::media::is_media_name(&self.bg_image) {
            return Err("Ungültiges Hintergrundbild".into());
        }
        if !self.scale.is_finite() || !self.night_brightness.is_finite() || !self.bg_dim.is_finite() {
            return Err("Ungültige Skalierung oder Helligkeit".into());
        }
        if !NIGHT_MODES.contains(&self.night_mode.as_str()) {
            return Err("Unbekannter Nachtmodus".into());
        }
        if !is_clock_time(&self.night_start) || !is_clock_time(&self.night_end) {
            return Err("Beginn und Ende der Nacht müssen Uhrzeiten wie 22:00 sein".into());
        }
        if self.night_mode != "off" && self.night_start == self.night_end {
            return Err("Beginn und Ende der Nacht dürfen nicht gleich sein".into());
        }
        self.bg_query = crate::background::clean_query(&self.bg_query);
        self.bg_feed = self.bg_feed.trim().to_string();
        if self.bg_feed.len() > 500 || !(self.bg_feed.is_empty() || self.bg_feed.starts_with("http://") || self.bg_feed.starts_with("https://")) {
            return Err("Die Adresse des Bild-Feeds muss mit http:// oder https:// beginnen".into());
        }
        if self.bg_source == crate::background::FEED && self.bg_feed.is_empty() {
            return Err("Für den Bild-Feed fehlt die Adresse".into());
        }
        self.night_brightness = self.night_brightness.clamp(0.05, 1.0);
        self.scale = self.scale.clamp(0.5, 2.5);
        self.width = self.width.clamp(240, 16384);
        self.height = self.height.clamp(240, 16384);
        self.grid_rows = self.grid_rows.clamp(2, 48);
        self.pages = self.pages.clamp(1, MAX_PAGES);
        self.bg_dim = self.bg_dim.clamp(0.0, 0.9);
        self.page_interval = self.page_interval.clamp(5, 3600);
        Ok(self)
    }
}

pub fn is_hex_color(s: &str) -> bool {
    match s.strip_prefix('#') {
        Some(hex) => matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()),
        None => false,
    }
}

#[derive(Debug, FromRow)]
pub struct DisplayRow {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub theme: String,
    pub grid_cols: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Display {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub theme: Theme,
    pub grid_cols: i64,
    pub created_at: String,
}

impl From<DisplayRow> for Display {
    fn from(row: DisplayRow) -> Self {
        Self {
            id: row.id,
            slug: row.slug,
            name: row.name,
            theme: serde_json::from_str(&row.theme).unwrap_or_default(),
            grid_cols: row.grid_cols,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
pub struct WidgetRow {
    pub id: i64,
    pub display_id: i64,
    pub widget_type: String,
    pub title: String,
    pub grid_x: i64,
    pub grid_y: i64,
    pub grid_w: i64,
    pub grid_h: i64,
    pub config: String,
    pub refresh_interval_sec: i64,
    pub enabled: bool,
    /// Seite des Displays, auf der das Widget liegt (ab 0).
    pub page: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Widget {
    pub id: i64,
    pub display_id: i64,
    pub widget_type: String,
    pub title: String,
    pub grid_x: i64,
    pub grid_y: i64,
    pub grid_w: i64,
    pub grid_h: i64,
    pub config: Value,
    pub refresh_interval_sec: i64,
    pub enabled: bool,
    /// Seite des Displays, auf der das Widget liegt (ab 0).
    pub page: i64,
}

impl From<WidgetRow> for Widget {
    fn from(row: WidgetRow) -> Self {
        Self {
            id: row.id,
            display_id: row.display_id,
            widget_type: row.widget_type,
            title: row.title,
            grid_x: row.grid_x,
            grid_y: row.grid_y,
            grid_w: row.grid_w,
            grid_h: row.grid_h,
            config: serde_json::from_str(&row.config).unwrap_or(Value::Null),
            refresh_interval_sec: row.refresh_interval_sec,
            enabled: row.enabled,
            page: row.page,
        }
    }
}

impl Widget {
    pub fn layout(&self) -> LayoutItem {
        LayoutItem {
            id: self.id,
            grid_x: self.grid_x,
            grid_y: self.grid_y,
            grid_w: self.grid_w,
            grid_h: self.grid_h,
        }
    }
}

/// Letzter bekannter Datenstand eines Widgets.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CacheEntry {
    pub payload: Option<Value>,
    pub updated_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LayoutItem {
    pub id: i64,
    pub grid_x: i64,
    pub grid_y: i64,
    pub grid_w: i64,
    pub grid_h: i64,
}

impl LayoutItem {
    /// Schiebt das Rechteck vollständig in ein Raster aus `cols` × `rows` Zellen.
    pub fn clamped(self, cols: i64, rows: i64) -> Self {
        let grid_w = self.grid_w.clamp(1, cols);
        let grid_h = self.grid_h.clamp(1, rows);
        Self {
            id: self.id,
            grid_x: self.grid_x.clamp(0, cols - grid_w),
            grid_y: self.grid_y.clamp(0, rows - grid_h),
            grid_w,
            grid_h,
        }
    }

    pub fn overlaps(&self, other: &LayoutItem) -> bool {
        self.grid_x < other.grid_x + other.grid_w
            && other.grid_x < self.grid_x + self.grid_w
            && self.grid_y < other.grid_y + other.grid_h
            && other.grid_y < self.grid_y + self.grid_h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_themes_get_night_defaults() {
        let theme: Theme = serde_json::from_str(r##"{"background":"#0f172a","grid_rows":10}"##).unwrap();
        assert_eq!(theme.night_mode, "off");
        assert_eq!(theme.night_start, "22:00");
        assert_eq!(theme.grid_rows, 10);
        assert!(theme.validated().is_ok());
    }

    #[test]
    fn night_settings_are_validated() {
        let night = |mode: &str, start: &str, end: &str| Theme {
            night_mode: mode.into(),
            night_start: start.into(),
            night_end: end.into(),
            night_brightness: 0.0,
            ..Theme::default()
        };
        assert_eq!(night("dim", "22:00", "06:30").validated().unwrap().night_brightness, 0.05);
        assert!(night("party", "22:00", "06:30").validated().is_err());
        assert!(night("dim", "24:00", "06:30").validated().is_err());
        assert!(night("dim", "9:5", "06:30").validated().is_err());
        assert!(night("black", "07:00", "07:00").validated().is_err());
        assert!(night("off", "07:00", "07:00").validated().is_ok());
    }
}
