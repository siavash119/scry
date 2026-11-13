use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use crate::gui::theme::{color_to_hex, hex_to_color, AppPalette, DARK_PALETTE, LIGHT_PALETTE};
use crate::model::command::default_keybinds;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomColors {
    pub bg_base: String,
    pub bg_surface: String,
    pub bg_card: String,
    pub bg_card_alt: String,
    pub bg_card_hover: String,
    pub bg_input: String,
    pub bg_input_alt: String,
    pub border_color: String,
    pub border_subtle: String,
    pub accent: String,
    pub accent_hover: String,
    pub accent_green: String,
    pub accent_orange: String,
    pub danger: String,
    pub danger_hover: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub text_muted: String,
    pub match_highlight: String,
}

impl Default for CustomColors {
    fn default() -> Self {
        Self::from_palette(&DARK_PALETTE)
    }
}

impl CustomColors {
    pub fn from_palette(p: &AppPalette) -> Self {
        Self {
            bg_base: color_to_hex(p.bg_base),
            bg_surface: color_to_hex(p.bg_surface),
            bg_card: color_to_hex(p.bg_card),
            bg_card_alt: color_to_hex(p.bg_card_alt),
            bg_card_hover: color_to_hex(p.bg_card_hover),
            bg_input: color_to_hex(p.bg_input),
            bg_input_alt: color_to_hex(p.bg_input_alt),
            border_color: color_to_hex(p.border_color),
            border_subtle: color_to_hex(p.border_subtle),
            accent: color_to_hex(p.accent),
            accent_hover: color_to_hex(p.accent_hover),
            accent_green: color_to_hex(p.accent_green),
            accent_orange: color_to_hex(p.accent_orange),
            danger: color_to_hex(p.danger),
            danger_hover: color_to_hex(p.danger_hover),
            text_primary: color_to_hex(p.text_primary),
            text_secondary: color_to_hex(p.text_secondary),
            text_muted: color_to_hex(p.text_muted),
            match_highlight: color_to_hex(p.match_highlight),
        }
    }

    pub fn to_palette(&self) -> AppPalette {
        let def = DARK_PALETTE;
        AppPalette {
            bg_base: hex_to_color(&self.bg_base).unwrap_or(def.bg_base),
            bg_surface: hex_to_color(&self.bg_surface).unwrap_or(def.bg_surface),
            bg_card: hex_to_color(&self.bg_card).unwrap_or(def.bg_card),
            bg_card_alt: hex_to_color(&self.bg_card_alt).unwrap_or(def.bg_card_alt),
            bg_card_hover: hex_to_color(&self.bg_card_hover).unwrap_or(def.bg_card_hover),
            bg_input: hex_to_color(&self.bg_input).unwrap_or(def.bg_input),
            bg_input_alt: hex_to_color(&self.bg_input_alt).unwrap_or(def.bg_input_alt),
            border_color: hex_to_color(&self.border_color).unwrap_or(def.border_color),
            border_subtle: hex_to_color(&self.border_subtle).unwrap_or(def.border_subtle),
            accent: hex_to_color(&self.accent).unwrap_or(def.accent),
            accent_hover: hex_to_color(&self.accent_hover).unwrap_or(def.accent_hover),
            accent_green: hex_to_color(&self.accent_green).unwrap_or(def.accent_green),
            accent_orange: hex_to_color(&self.accent_orange).unwrap_or(def.accent_orange),
            danger: hex_to_color(&self.danger).unwrap_or(def.danger),
            danger_hover: hex_to_color(&self.danger_hover).unwrap_or(def.danger_hover),
            text_primary: hex_to_color(&self.text_primary).unwrap_or(def.text_primary),
            text_secondary: hex_to_color(&self.text_secondary).unwrap_or(def.text_secondary),
            text_muted: hex_to_color(&self.text_muted).unwrap_or(def.text_muted),
            match_highlight: hex_to_color(&self.match_highlight).unwrap_or(def.match_highlight),
        }
    }

    /// Updates a named color token field on `CustomColors`, returning `true` if the field name is valid.
    pub fn set_field(&mut self, field: &str, value: String) -> bool {
        match field {
            "bg_base" => self.bg_base = value,
            "bg_surface" => self.bg_surface = value,
            "bg_card" => self.bg_card = value,
            "bg_card_alt" => self.bg_card_alt = value,
            "bg_card_hover" => self.bg_card_hover = value,
            "bg_input" => self.bg_input = value,
            "bg_input_alt" => self.bg_input_alt = value,
            "border_color" => self.border_color = value,
            "border_subtle" => self.border_subtle = value,
            "accent" => self.accent = value,
            "accent_hover" => self.accent_hover = value,
            "accent_green" => self.accent_green = value,
            "accent_orange" => self.accent_orange = value,
            "danger" => self.danger = value,
            "danger_hover" => self.danger_hover = value,
            "text_primary" => self.text_primary = value,
            "text_secondary" => self.text_secondary = value,
            "text_muted" => self.text_muted = value,
            "match_highlight" => self.match_highlight = value,
            _ => return false,
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub storage_directory: PathBuf,
    pub api_base_url: String,
    pub theme: String,
    #[serde(default)]
    pub custom_colors: Option<CustomColors>,
    pub auto_archive: bool,
    pub auto_update_threads: bool,
    #[serde(default = "default_auto_update_interval_secs")]
    pub auto_update_interval_secs: u64,
    #[serde(default = "default_post_font_scale")]
    pub post_font_scale: f32,
    #[serde(default = "default_op_comment_max_height")]
    pub op_comment_max_height: f32,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default = "default_keybinds")]
    pub keybinds: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub post_filters: HashMap<String, String>,
    #[serde(default = "default_user_agent")]
    pub user_agent: String,
    #[serde(default)]
    pub default_post_name: String,
    #[serde(default = "generate_default_password")]
    pub deletion_password: String,
    #[serde(default)]
    pub quick_reply_detached: bool,
    #[serde(default = "default_quick_reply_width")]
    pub quick_reply_width: f32,
    #[serde(default = "default_quick_reply_height")]
    pub quick_reply_height: f32,
    #[serde(default = "default_true")]
    pub screenshot_save_to_archive: bool,
    #[serde(default = "default_true")]
    pub screenshot_copy_to_clipboard: bool,
    #[serde(default)]
    pub config_path: Option<PathBuf>,
    #[serde(default)]
    pub session_path: Option<PathBuf>,
}

fn default_true() -> bool {
    true
}

pub const DEFAULT_AUTO_UPDATE_INTERVAL_SECS: u64 = 30;
pub const MIN_AUTO_UPDATE_INTERVAL_SECS: u64 = 10;
pub const MAX_AUTO_UPDATE_INTERVAL_SECS: u64 = 3600;

pub const DEFAULT_OP_COMMENT_MAX_HEIGHT: f32 = 180.0;
pub const MIN_OP_COMMENT_MAX_HEIGHT: f32 = 60.0;
pub const MAX_OP_COMMENT_MAX_HEIGHT: f32 = 2000.0;

fn default_auto_update_interval_secs() -> u64 {
    DEFAULT_AUTO_UPDATE_INTERVAL_SECS
}

fn default_post_font_scale() -> f32 {
    1.0
}

fn default_op_comment_max_height() -> f32 {
    DEFAULT_OP_COMMENT_MAX_HEIGHT
}

fn default_sidebar_width() -> f32 {
    250.0
}

fn default_quick_reply_width() -> f32 {
    410.0
}

fn default_quick_reply_height() -> f32 {
    460.0
}

pub fn default_user_agent() -> String {
    "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0".to_string()
}

pub fn generate_default_password() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5f3759df);
    let mut state = nanos ^ (std::process::id() as u64).wrapping_mul(0x9e3779b97f4a7c15);
    const CHARSET: &[u8] = b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut out = String::with_capacity(10);
    for _ in 0..10 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let idx = (state as usize) % CHARSET.len();
        out.push(CHARSET[idx] as char);
    }
    out
}

impl Default for AppSettings {
    fn default() -> Self {
        let storage_directory = dirs_storage_dir();
        Self {
            storage_directory,
            api_base_url: "https://a.4cdn.org".to_string(),
            theme: "dark".to_string(),
            custom_colors: None,
            auto_archive: true,
            auto_update_threads: true,
            auto_update_interval_secs: DEFAULT_AUTO_UPDATE_INTERVAL_SECS,
            post_font_scale: 1.0,
            op_comment_max_height: DEFAULT_OP_COMMENT_MAX_HEIGHT,
            sidebar_width: 250.0,
            keybinds: default_keybinds(),
            post_filters: HashMap::new(),
            user_agent: default_user_agent(),
            default_post_name: String::new(),
            deletion_password: generate_default_password(),
            quick_reply_detached: false,
            quick_reply_width: default_quick_reply_width(),
            quick_reply_height: default_quick_reply_height(),
            screenshot_save_to_archive: true,
            screenshot_copy_to_clipboard: true,
            config_path: None,
            session_path: None,
        }
    }
}

/// Resolves the user's home directory across Unix (HOME) and Windows (USERPROFILE) using `dirs::home_dir()`.
pub fn get_user_home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

impl AppSettings {
    /// Clamps a thread auto-update interval (in seconds) to `[10, 3600]`.
    pub fn clamp_auto_update_interval_secs(secs: u64) -> u64 {
        secs.clamp(MIN_AUTO_UPDATE_INTERVAL_SECS, MAX_AUTO_UPDATE_INTERVAL_SECS)
    }

    /// Returns the effective thread auto-update interval in seconds, clamped to `[10, 3600]`.
    pub fn effective_auto_update_interval_secs(&self) -> u64 {
        Self::clamp_auto_update_interval_secs(self.auto_update_interval_secs)
    }

    /// Clamps an OP post comment max height (in pixels) for Board Index & Archive views to `[60.0, 2000.0]`,
    /// or `0.0` (unlimited) when `<= 0.0` or non-finite.
    pub fn clamp_op_comment_max_height(px: f32) -> f32 {
        if !px.is_finite() || px <= 0.0 {
            0.0
        } else {
            px.clamp(MIN_OP_COMMENT_MAX_HEIGHT, MAX_OP_COMMENT_MAX_HEIGHT)
        }
    }

    /// Returns the effective OP post comment max height in pixels (`0.0` if unlimited, or `[60.0, 2000.0]`).
    pub fn effective_op_comment_max_height(&self) -> f32 {
        Self::clamp_op_comment_max_height(self.op_comment_max_height)
    }

    /// Resolves the current theme name and custom colors into an active `AppPalette`.
    pub fn resolve_palette(&self) -> AppPalette {
        match self.theme.to_lowercase().as_str() {
            "light" => LIGHT_PALETTE,
            "custom" => self.custom_colors.as_ref().map(|c| c.to_palette()).unwrap_or(DARK_PALETTE),
            _ => DARK_PALETTE,
        }
    }
}

/// Returns true if the current executable is running inside cargo test (unit or integration tests).
pub fn is_test_env() -> bool {
    if cfg!(test) {
        return true;
    }
    if let Ok(exe) = std::env::current_exe() {
        let path_str = exe.to_string_lossy();
        if path_str.contains("/deps/") || path_str.contains("\\deps\\") {
            return true;
        }
    }
    false
}

/// Returns the unified root directory under `std::env::temp_dir()` for all test artifacts (`/tmp/rschan-tests`).
pub fn test_temp_root() -> PathBuf {
    std::env::temp_dir().join("rschan-tests")
}

/// Process-scoped default fallback directory under `test_temp_root()` for unconfigured test runs.
pub fn test_process_temp_dir() -> PathBuf {
    test_temp_root()
        .join(format!("pid_{}", std::process::id()))
        .join("rschan")
}

/// Removes the current test process's fallback directory and prunes `test_temp_root()` if empty.
pub fn cleanup_test_temp_root() {
    let pid_root = test_temp_root().join(format!("pid_{}", std::process::id()));
    if pid_root.exists() {
        let _ = std::fs::remove_dir_all(&pid_root);
    }
    let _ = std::fs::remove_dir(test_temp_root());
}

/// RAII temporary directory guard under `test_temp_root()` (`/tmp/rschan-tests/<prefix>_<pid>_<nanos>_<seq>`)
/// that automatically removes its directory and prunes empty parent test folders on `Drop`.
#[derive(Debug, Clone)]
pub struct TestSandbox {
    path: PathBuf,
}

impl TestSandbox {
    /// Allocates a unique sandbox path under `test_temp_root()` without eagerly creating it on disk.
    pub fn lazy(prefix: &str) -> Self {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = test_temp_root().join(format!(
            "{}_{}_{}_{}",
            prefix,
            std::process::id(),
            nanos,
            seq
        ));
        Self { path }
    }

    /// Allocates and creates a unique sandbox directory under `test_temp_root()`.
    pub fn new(prefix: &str) -> Self {
        let s = Self::lazy(prefix);
        let _ = std::fs::create_dir_all(&s.path);
        s
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl std::ops::Deref for TestSandbox {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<std::path::Path> for TestSandbox {
    fn as_ref(&self) -> &std::path::Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TestSandbox {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl Drop for TestSandbox {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
        cleanup_test_temp_root();
    }
}

impl AppSettings {
    pub fn new() -> Self {
        Self::default()
    }

    /// Default file path for persisting application settings: `dirs::preference_dir()/rschan/settings.json`.
    pub fn default_settings_file_path() -> PathBuf {
        if let Ok(custom) = std::env::var("RSCHAN_CONFIG_PATH")
            .or_else(|_| std::env::var("RSCHAN_SETTINGS_PATH"))
            && !custom.trim().is_empty() {
                return PathBuf::from(custom);
            }
        if is_test_env() && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err() {
            return test_process_temp_dir().join("settings.json");
        }
        if let Some(pref) = dirs::preference_dir() {
            pref.join("rschan").join("settings.json")
        } else if let Some(home) = dirs::home_dir() {
            home.join(".config").join("rschan").join("settings.json")
        } else {
            PathBuf::from("settings.json")
        }
    }
    pub fn settings_file_path() -> PathBuf {
        Self::default_settings_file_path()
    }

    /// Serializes and saves application settings to the specified file path.
    pub fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, json)
    }

    /// Serializes and saves application settings to the configured or default settings file path.
    pub fn save(&self) -> std::io::Result<()> {
        let path = self.config_path.clone().unwrap_or_else(Self::settings_file_path);
        self.save_to(&path)
    }

    /// Deserializes and loads application settings from the specified file path.
    pub fn load_from(path: &std::path::Path) -> Option<Self> {
        let content = std::fs::read_to_string(path).ok()?;
        let mut settings: Self = serde_json::from_str(&content).ok()?;
        if !settings.keybinds.contains_key("copy_post_text") {
            settings.keybinds.insert("copy_post_text".to_string(), vec!["y".to_string()]);
        }
        if !settings.keybinds.contains_key("copy_post_media") {
            if let Some(prev_keys) = settings.keybinds.get_mut("prev_page") {
                prev_keys.retain(|k| k != "p");
            }
            settings.keybinds.insert("copy_post_media".to_string(), vec!["p".to_string()]);
        }
        let defaults = default_keybinds();
        for key in [
            "quote_selected_post",
            "toggle_quick_reply",
            "submit_post",
            "delete_selected_post",
            "toggle_post_you",
        ] {
            if !settings.keybinds.contains_key(key)
                && let Some(def_val) = defaults.get(key)
            {
                settings.keybinds.insert(key.to_string(), def_val.clone());
            }
        }
        if settings.deletion_password.trim().is_empty() {
            settings.deletion_password = generate_default_password();
        }
        if settings.user_agent.trim().is_empty() {
            settings.user_agent = default_user_agent();
        }
        Some(settings)
    }

    /// Loads application settings from the default settings file path, falling back to defaults if not found.
    pub fn load_or_default() -> Self {
        let path = Self::settings_file_path();
        Self::load_from(&path).unwrap_or_default()
    }

    /// Returns the default storage directory: `dirs::data_dir()/rschan/`.
    pub fn default_storage_dir() -> PathBuf {
        dirs_storage_dir()
    }

    /// Compiles all configured filter rules into a unified list.
    pub fn compile_filters(&self) -> Vec<crate::model::filter::FilterRule> {
        let mut rules = Vec::new();
        for (field_name, text) in &self.post_filters {
            let default_field = crate::model::filter::FilterField::parse(field_name)
                .unwrap_or(crate::model::filter::FilterField::Comment);

            for line in text.lines() {
                if let Some(rule) = crate::model::filter::parse_filter_line(line, default_field) {
                    rules.push(rule);
                }
            }
        }
        rules
    }

    /// Updates keybindings for `action` from a comma-separated string (`keys_str`),
    /// stripping any conflicting `KeybindChord`s from all other actions.
    pub fn update_action_keybinds(&mut self, action: &str, keys_str: &str) {
        let keys: Vec<String> = keys_str
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        for (other_action, other_keys) in self.keybinds.iter_mut() {
            if other_action != action {
                other_keys.retain(|k| {
                    let other_chord = crate::model::command::KeybindChord::parse(k);
                    !keys.iter().any(|new_k| {
                        crate::model::command::KeybindChord::parse(new_k) == other_chord
                    })
                });
            }
        }

        self.keybinds.insert(action.to_string(), keys);
    }
}

fn dirs_storage_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("RSCHAN_ARCHIVE_PATH")
        .or_else(|_| std::env::var("RSCHAN_STORAGE_PATH"))
        && !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    if is_test_env() && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err() {
        return test_process_temp_dir().join("archives");
    }
    if let Some(data) = dirs::data_dir() {
        data.join("rschan").join("archives")
    } else if let Some(home) = dirs::home_dir() {
        home.join(".local").join("share").join("rschan").join("archives")
    } else {
        PathBuf::from("rschan").join("archives")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_save_and_reload_post_font_scale() {
        let temp_dir = TestSandbox::new("settings_font_scale");
        let temp_file = temp_dir.join("settings.json");

        let mut settings = AppSettings::default();
        assert_eq!(settings.post_font_scale, 1.0);
        assert_eq!(settings.sidebar_width, 250.0);

        // Customize post_font_scale to 1.4 and sidebar_width to 320.0
        settings.post_font_scale = 1.4;
        settings.sidebar_width = 320.0;
        assert!(settings.save_to(&temp_file).is_ok());

        // Reload from file
        let reloaded = AppSettings::load_from(&temp_file).expect("Must load settings from file");
        assert_eq!(reloaded.post_font_scale, 1.4);
        assert_eq!(reloaded.sidebar_width, 320.0);
        assert!(reloaded.auto_update_threads);
    }

    #[test]
    fn test_cross_platform_home_dir_resolution() {
        assert!(get_user_home_dir().is_some(), "Must resolve home directory on current OS");
        let path = AppSettings::settings_file_path();
        assert!(path.ends_with(std::path::Path::new("rschan").join("settings.json")));

        let storage = AppSettings::default_storage_dir();
        assert!(storage.ends_with(std::path::Path::new("rschan").join("archives")));
    }

    #[test]
    fn test_env_var_paths_overrides() {
        let test_custom_config = "/tmp/test_custom_config_rschan.json";
        let test_custom_archive = "/tmp/test_custom_archive_rschan";

        unsafe {
            std::env::set_var("RSCHAN_CONFIG_PATH", test_custom_config);
        }
        assert_eq!(AppSettings::settings_file_path(), PathBuf::from(test_custom_config));
        unsafe {
            std::env::remove_var("RSCHAN_CONFIG_PATH");
        }

        unsafe {
            std::env::set_var("RSCHAN_ARCHIVE_PATH", test_custom_archive);
        }
        assert_eq!(AppSettings::default_storage_dir(), PathBuf::from(test_custom_archive));
        unsafe {
            std::env::remove_var("RSCHAN_ARCHIVE_PATH");
        }
    }

    #[test]
    fn test_settings_load_or_default_when_missing_or_corrupt() {
        let non_existent = PathBuf::from("/non_existent_dir_99999/settings.json");
        assert_eq!(AppSettings::load_from(&non_existent), None);
    }

    #[test]
    fn test_settings_save_and_reload_custom_keybinds() {
        let temp_dir = TestSandbox::new("settings_keys");
        let temp_file = temp_dir.join("settings.json");

        let mut settings = AppSettings::default();
        // Verify defaults populated
        assert!(!settings.keybinds.is_empty());
        assert!(settings.keybinds.contains_key("navigate_next"));

        // Customize keybinds with multiple keys for same action
        settings.keybinds.insert("navigate_next".to_string(), vec!["j".to_string(), "Down".to_string()]);
        settings.keybinds.insert("open_settings".to_string(), vec!["F1".to_string(), "Ctrl+,".to_string()]);
        assert!(settings.save_to(&temp_file).is_ok());

        // Reload from file
        let reloaded = AppSettings::load_from(&temp_file).expect("Must load settings from file");
        assert_eq!(reloaded.keybinds.get("navigate_next"), Some(&vec!["j".to_string(), "Down".to_string()]));
        assert_eq!(reloaded.keybinds.get("open_settings"), Some(&vec!["F1".to_string(), "Ctrl+,".to_string()]));
    }

    #[test]
    fn test_custom_colors_set_field_and_keybind_conflict_resolution() {
        let mut colors = CustomColors::default();
        assert!(colors.set_field("accent", "#112233".to_string()));
        assert_eq!(colors.accent, "#112233");
        assert!(!colors.set_field("nonexistent_token", "#000000".to_string()));

        let mut settings = AppSettings::default();
        assert_eq!(settings.keybinds.get("navigate_next"), Some(&vec!["j".to_string()]));
        settings.update_action_keybinds("navigate_prev", "j, Up");
        assert_eq!(
            settings.keybinds.get("navigate_prev"),
            Some(&vec!["j".to_string(), "Up".to_string()])
        );
        // 'j' was stripped from navigate_next due to conflict resolution
        assert_eq!(settings.keybinds.get("navigate_next"), Some(&Vec::<String>::new()));
    }
}
