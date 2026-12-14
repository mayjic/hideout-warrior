use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Default for ScreenRect {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        }
    }
}

impl ScreenRect {
    pub fn is_valid(&self) -> bool {
        self.w > 8 && self.h > 8
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopConfig {
    pub server_url: String,
    pub league: String,
    pub strategy: String,
    pub budget_div: f64,
    pub budget_currency: String,
    pub fallback_quote: String,
    pub auto_skip_thin_walls: bool,
    pub keep_ocr_running: bool,
    pub scan_interval_ms: u64,
    pub minimize_to_tray: bool,
    pub push_live_enabled: bool,
    pub push_token: String,
    pub alt_box: ScreenRect,
    pub want_box: ScreenRect,
    pub have_box: ScreenRect,
    pub models_dir: String,
    pub beta_enabled: bool,
    pub ocr_mode: String,
    pub exchange_box: ScreenRect,
    pub session_auto_budget: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            server_url: "http://127.0.0.1:8080".to_string(),
            league: "Standard".to_string(),
            strategy: "fast_undercut".to_string(),
            budget_div: 50.0,
            budget_currency: "exalt".to_string(),
            fallback_quote: "exalt".to_string(),
            auto_skip_thin_walls: true,
            keep_ocr_running: false,
            scan_interval_ms: 450,
            minimize_to_tray: true,
            push_live_enabled: false,
            push_token: String::new(),
            alt_box: ScreenRect {
                x: 686,
                y: 203,
                w: 312,
                h: 597,
            },
            want_box: ScreenRect {
                x: 346,
                y: 275,
                w: 312,
                h: 95,
            },
            have_box: ScreenRect {
                x: 1021,
                y: 279,
                w: 306,
                h: 90,
            },
            models_dir: String::new(),
            beta_enabled: false,
            ocr_mode: "manual_alt".to_string(),
            exchange_box: ScreenRect {
                x: 260,
                y: 120,
                w: 720,
                h: 790,
            },
            session_auto_budget: true,
        }
    }
}

pub fn config_file_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("hideout-warrior").join("desktop_config.json")
}

pub fn load_config() -> DesktopConfig {
    let path = config_file_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<DesktopConfig>(&raw) {
            return cfg;
        }
    }
    DesktopConfig::default()
}

pub fn save_config(cfg: &DesktopConfig) -> Result<(), String> {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed serializing config: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed writing config: {e}"))?;
    Ok(())
}
