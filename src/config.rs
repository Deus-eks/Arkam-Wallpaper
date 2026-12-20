use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenePreset {
    DuskLake,
    AuroraFjord,
    SunsetMesa,
    RainyNeon,
    CustomImage,
}

#[allow(dead_code)]
impl ScenePreset {
    pub const ALL: [ScenePreset; 5] = [
        ScenePreset::DuskLake,
        ScenePreset::AuroraFjord,
        ScenePreset::SunsetMesa,
        ScenePreset::RainyNeon,
        ScenePreset::CustomImage,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ScenePreset::DuskLake => "dusk_lake",
            ScenePreset::AuroraFjord => "aurora_fjord",
            ScenePreset::SunsetMesa => "sunset_mesa",
            ScenePreset::RainyNeon => "rainy_neon",
            ScenePreset::CustomImage => "custom_image",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ScenePreset::DuskLake => "Dusk Lake",
            ScenePreset::AuroraFjord => "Aurora Fjord",
            ScenePreset::SunsetMesa => "Sunset Mesa",
            ScenePreset::RainyNeon => "Midnight Rain",
            ScenePreset::CustomImage => "Custom Image",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "aurora_fjord" | "aurora" => ScenePreset::AuroraFjord,
            "sunset_mesa" | "sunset" => ScenePreset::SunsetMesa,
            "rainy_neon" | "midnight_rain" | "rain" => ScenePreset::RainyNeon,
            "custom_image" | "custom" => ScenePreset::CustomImage,
            _ => ScenePreset::DuskLake,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&p| p == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(ScenePreset::DuskLake)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppConfig {
    pub scene: ScenePreset,
    pub custom_bg_path: Option<String>,
    pub custom_images: Vec<String>,
    pub fps: u32,
    pub cycle_speed: f32,
    pub blend_shift: bool,
    pub time_of_day: bool,
    /// Optional preview override in seconds since midnight (transient, not saved to disk).
    pub time_override_secs: Option<u32>,
    pub paused: bool,
    pub monitor_index: usize,
    pub show_ticker: bool,
    pub show_media: bool,
    pub show_album_art: bool,
    pub ticker_x_pct: f32,
    pub ticker_y_pct: f32,
    pub media_x_pct: f32,
    pub media_y_pct: f32,
    /// 0 = Auto (based on display height), 1..=3 = fixed pixel scale.
    pub ticker_scale: i32,
    pub media_scale: i32,
    pub ticker_url: String,
    pub ticker_interval_secs: u64,
    pub ticker_symbols: Vec<String>,
}

pub const DEFAULT_TICKER_URL: &str =
    "https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?interval=1d&range=1d";

pub fn default_ticker_symbols() -> Vec<String> {
    vec!["NVDA".into(), "VOOG".into(), "MSFT".into(), "ACN".into()]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            scene: ScenePreset::DuskLake,
            custom_bg_path: None,
            custom_images: Vec::new(),
            fps: 10,
            cycle_speed: 1.0,
            blend_shift: true,
            time_of_day: true,
            time_override_secs: None,
            paused: false,
            monitor_index: 0,
            show_ticker: true,
            show_media: true,
            show_album_art: true,
            ticker_x_pct: 1.0,
            ticker_y_pct: 0.0,
            media_x_pct: 0.0,
            media_y_pct: 1.0,
            ticker_scale: 0,
            media_scale: 0,
            ticker_url: DEFAULT_TICKER_URL.to_string(),
            ticker_interval_secs: 20,
            ticker_symbols: default_ticker_symbols(),
        }
    }
}

impl AppConfig {
    pub fn sanitize(&mut self) {
        self.fps = self.fps.clamp(4, 15);
        self.cycle_speed = clamp_finite(self.cycle_speed, 0.2, 3.0, 1.0);
        if let Some(secs) = self.time_override_secs {
            self.time_override_secs = Some(secs % 86_400);
        }
        self.ticker_x_pct = clamp_finite(self.ticker_x_pct, 0.0, 1.0, 1.0);
        self.ticker_y_pct = clamp_finite(self.ticker_y_pct, 0.0, 1.0, 0.0);
        self.media_x_pct = clamp_finite(self.media_x_pct, 0.0, 1.0, 0.0);
        self.media_y_pct = clamp_finite(self.media_y_pct, 0.0, 1.0, 1.0);
        self.ticker_scale = self.ticker_scale.clamp(0, 3);
        self.media_scale = self.media_scale.clamp(0, 3);
        self.ticker_interval_secs = self.ticker_interval_secs.clamp(10, 300);
        self.ticker_url = sanitize_url(&self.ticker_url);

        if self.ticker_symbols.is_empty() {
            self.ticker_symbols = default_ticker_symbols();
        } else {
            self.ticker_symbols = parse_symbols(&self.ticker_symbols.join(","));
        }

        if let Some(ref p) = self.custom_bg_path {
            let trimmed = p.trim();
            if trimmed.is_empty() {
                self.custom_bg_path = None;
            } else {
                self.custom_bg_path = Some(trimmed.to_string());
            }
        }
        let mut deduped: Vec<String> = Vec::new();
        for p in &self.custom_images {
            let trimmed = p.trim();
            if !trimmed.is_empty()
                && !deduped.iter().any(|existing| existing.eq_ignore_ascii_case(trimmed))
            {
                deduped.push(trimmed.to_string());
            }
        }
        self.custom_images = deduped;
        if let Some(ref p) = self.custom_bg_path
            && !self
                .custom_images
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(p))
        {
            self.custom_images.push(p.clone());
        }
    }

    pub fn add_custom_image(&mut self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self
            .custom_images
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            self.custom_images.push(trimmed.to_string());
        }
    }

    pub fn timer_interval_ms(&self) -> u32 {
        let fps = self.fps.clamp(4, 15);
        (1000 / fps).max(50)
    }

    pub fn ticker_poll_duration(&self) -> Duration {
        Duration::from_secs(self.ticker_interval_secs.clamp(10, 300))
    }

    pub fn snap_ticker(&mut self, corner: Corner) {
        let (x, y) = corner_pct(corner);
        self.ticker_x_pct = x;
        self.ticker_y_pct = y;
    }

    pub fn snap_media(&mut self, corner: Corner) {
        let (x, y) = corner_pct(corner);
        self.media_x_pct = x;
        self.media_y_pct = y;
    }

    pub fn apply_env_defaults(&mut self) {
        if self.ticker_url.is_empty()
            && let Ok(env_url) = std::env::var("LIVE_WALLPAPER_TICKER_URL")
        {
            self.ticker_url = sanitize_url(&env_url);
        }
        if let Ok(env_int) = std::env::var("LIVE_WALLPAPER_TICKER_INTERVAL")
            && let Ok(secs) = env_int.trim().parse::<u64>()
        {
            self.ticker_interval_secs = secs.clamp(10, 300);
        }
    }

    pub fn load() -> Self {
        let path = config_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            let mut cfg = Self::default();
            cfg.apply_env_defaults();
            return cfg;
        };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            let mut cfg = Self::default();
            cfg.apply_env_defaults();
            return cfg;
        };

        let mut cfg = Self::default();
        if let Some(s) = v.get("scene").and_then(|x| x.as_str()) {
            cfg.scene = ScenePreset::from_str_lossy(s);
        }
        if let Some(s) = v.get("custom_bg_path").and_then(|x| x.as_str()) {
            cfg.custom_bg_path = Some(s.to_string());
        }
        if let Some(arr) = v.get("custom_images").and_then(|x| x.as_array()) {
            cfg.custom_images = arr
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect();
        }
        if let Some(n) = v.get("fps").and_then(|x| x.as_u64()) {
            cfg.fps = n as u32;
        }
        if let Some(f) = v.get("cycle_speed").and_then(|x| x.as_f64()) {
            cfg.cycle_speed = f as f32;
        }
        if let Some(b) = v.get("blend_shift").and_then(|x| x.as_bool()) {
            cfg.blend_shift = b;
        }
        if let Some(b) = v.get("time_of_day").and_then(|x| x.as_bool()) {
            cfg.time_of_day = b;
        }
        if let Some(b) = v.get("paused").and_then(|x| x.as_bool()) {
            cfg.paused = b;
        }
        if let Some(n) = v.get("monitor_index").and_then(|x| x.as_u64()) {
            cfg.monitor_index = n as usize;
        }
        if let Some(b) = v.get("show_ticker").and_then(|x| x.as_bool()) {
            cfg.show_ticker = b;
        }
        if let Some(b) = v.get("show_media").and_then(|x| x.as_bool()) {
            cfg.show_media = b;
        }
        if let Some(b) = v.get("show_album_art").and_then(|x| x.as_bool()) {
            cfg.show_album_art = b;
        }
        if let Some(f) = v.get("ticker_x_pct").and_then(|x| x.as_f64()) {
            cfg.ticker_x_pct = f as f32;
        }
        if let Some(f) = v.get("ticker_y_pct").and_then(|x| x.as_f64()) {
            cfg.ticker_y_pct = f as f32;
        }
        if let Some(f) = v.get("media_x_pct").and_then(|x| x.as_f64()) {
            cfg.media_x_pct = f as f32;
        }
        if let Some(f) = v.get("media_y_pct").and_then(|x| x.as_f64()) {
            cfg.media_y_pct = f as f32;
        }
        if let Some(n) = v.get("ticker_scale").and_then(|x| x.as_i64()) {
            cfg.ticker_scale = n as i32;
        }
        if let Some(n) = v.get("media_scale").and_then(|x| x.as_i64()) {
            cfg.media_scale = n as i32;
        }
        if let Some(s) = v.get("ticker_url").and_then(|x| x.as_str()) {
            cfg.ticker_url = s.to_string();
        }
        if let Some(n) = v.get("ticker_interval_secs").and_then(|x| x.as_u64()) {
            cfg.ticker_interval_secs = n;
        }
        if let Some(arr) = v.get("ticker_symbols").and_then(|x| x.as_array()) {
            let list: Vec<String> = arr
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect();
            if !list.is_empty() {
                cfg.ticker_symbols = list;
            }
        }
        cfg.sanitize();
        cfg
    }

    /// Atomic save: write temp file, flush/sync to disk, and replace target.
    pub fn save(&self) -> Result<PathBuf, String> {
        let mut clean = self.clone();
        clean.sanitize();

        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Create config dir failed: {e}"))?;
        }

        let payload = json!({
            "scene": clean.scene.as_str(),
            "custom_bg_path": clean.custom_bg_path,
            "custom_images": clean.custom_images,
            "fps": clean.fps,
            "cycle_speed": clean.cycle_speed,
            "blend_shift": clean.blend_shift,
            "time_of_day": clean.time_of_day,
            "paused": clean.paused,
            "monitor_index": clean.monitor_index,
            "show_ticker": clean.show_ticker,
            "show_media": clean.show_media,
            "show_album_art": clean.show_album_art,
            "ticker_x_pct": clean.ticker_x_pct,
            "ticker_y_pct": clean.ticker_y_pct,
            "media_x_pct": clean.media_x_pct,
            "media_y_pct": clean.media_y_pct,
            "ticker_scale": clean.ticker_scale,
            "media_scale": clean.media_scale,
            "ticker_url": clean.ticker_url,
            "ticker_interval_secs": clean.ticker_interval_secs,
            "ticker_symbols": clean.ticker_symbols,
        });

        let text = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("Serialize config failed: {e}"))?;

        let tmp = path.with_extension("json.tmp");
        {
            let mut file =
                File::create(&tmp).map_err(|e| format!("Write temp config failed: {e}"))?;
            file.write_all(text.as_bytes())
                .map_err(|e| format!("Write config bytes failed: {e}"))?;
            file.sync_all()
                .map_err(|e| format!("Sync config failed: {e}"))?;
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Replace config failed: {e}"));
        }
        Ok(path)
    }
}

pub fn config_path() -> PathBuf {
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return PathBuf::from(appdata)
            .join("FerrariLiveWallpaper")
            .join("config.json");
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return PathBuf::from(xdg)
                .join("FerrariLiveWallpaper")
                .join("config.json");
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home)
                .join(".config")
                .join("FerrariLiveWallpaper")
                .join("config.json");
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        return dir.join("config.json");
    }
    PathBuf::from("config.json")
}

pub fn corner_pct(corner: Corner) -> (f32, f32) {
    match corner {
        Corner::TopLeft => (0.0, 0.0),
        Corner::TopRight => (1.0, 0.0),
        Corner::BottomLeft => (0.0, 1.0),
        Corner::BottomRight => (1.0, 1.0),
    }
}

pub fn parse_symbols(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let cleaned: String = part
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '^'))
            .take(8)
            .collect::<String>()
            .to_ascii_uppercase();
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
            if out.len() >= 4 {
                break;
            }
        }
    }
    if out.is_empty() {
        default_ticker_symbols()
    } else {
        out
    }
}

pub fn parse_time_of_day(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let (h_str, m_str) = trimmed.split_once(':')?;
    let h: u32 = h_str.trim().parse().ok()?;
    let m: u32 = m_str.trim().parse().ok()?;
    if h < 24 && m < 60 {
        Some(h * 3600 + m * 60)
    } else {
        None
    }
}

pub fn sanitize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return String::new();
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_string()
    } else {
        String::new()
    }
}

fn clamp_finite(v: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_invalid_and_nan_values() {
        let mut cfg = AppConfig {
            fps: 999,
            cycle_speed: f32::NAN,
            ticker_x_pct: f32::INFINITY,
            ticker_y_pct: -5.0,
            media_x_pct: 4.2,
            media_y_pct: f32::NEG_INFINITY,
            ticker_scale: -3,
            media_scale: 99,
            ticker_interval_secs: 1,
            ticker_url: "file:///C:/secret".into(),
            ticker_symbols: vec![],
            custom_bg_path: Some("   ".into()),
            ..Default::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.fps, 15);
        assert_eq!(cfg.cycle_speed, 1.0);
        assert_eq!(cfg.ticker_x_pct, 1.0);
        assert_eq!(cfg.ticker_y_pct, 0.0);
        assert_eq!(cfg.media_x_pct, 1.0);
        assert_eq!(cfg.media_y_pct, 1.0);
        assert_eq!(cfg.ticker_scale, 0);
        assert_eq!(cfg.media_scale, 3);
        assert_eq!(cfg.ticker_interval_secs, 10);
        assert!(cfg.ticker_url.is_empty());
        assert_eq!(cfg.ticker_symbols, vec!["NVDA", "VOOG", "MSFT", "ACN"]);
        assert!(cfg.custom_bg_path.is_none());
    }

    #[test]
    fn parse_symbols_cleans_dedupes_and_limits_to_four() {
        let parsed = parse_symbols(" nvda, voog , nvda, msft!!, acn, extra ");
        assert_eq!(parsed, vec!["NVDA", "VOOG", "MSFT", "ACN"]);
        assert_eq!(parse_symbols("   ,,,  "), vec!["NVDA", "VOOG", "MSFT", "ACN"]);
    }

    #[test]
    fn sanitize_url_allows_only_http_https() {
        assert_eq!(sanitize_url("https://example.com/a"), "https://example.com/a");
        assert_eq!(sanitize_url("http://localhost:8080/q"), "http://localhost:8080/q");
        assert!(sanitize_url("javascript:alert(1)").is_empty());
        assert!(sanitize_url("https://bad.com/\nfoo").is_empty());
    }

    #[test]
    fn parse_time_of_day_validates_hhmm() {
        assert_eq!(parse_time_of_day("00:00"), Some(0));
        assert_eq!(parse_time_of_day("06:30"), Some(6 * 3600 + 30 * 60));
        assert_eq!(parse_time_of_day("23:59"), Some(23 * 3600 + 59 * 60));
        assert_eq!(parse_time_of_day("24:00"), None);
        assert_eq!(parse_time_of_day("12:60"), None);
        assert_eq!(parse_time_of_day("noon"), None);
    }
}
