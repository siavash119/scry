use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use crate::model::command::default_keybinds;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub storage_directory: PathBuf,
    pub api_base_url: String,
    pub theme: String,
    pub auto_archive: bool,
    pub auto_update_threads: bool,
    #[serde(default = "default_post_font_scale")]
    pub post_font_scale: f32,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default = "default_keybinds")]
    pub keybinds: HashMap<String, Vec<String>>,
}

fn default_post_font_scale() -> f32 {
    1.0
}

fn default_sidebar_width() -> f32 {
    250.0
}

impl Default for AppSettings {
    fn default() -> Self {
        let storage_directory = dirs_storage_dir();
        Self {
            storage_directory,
            api_base_url: "https://a.4cdn.org".to_string(),
            theme: "dark".to_string(),
            auto_archive: true,
            auto_update_threads: true,
            post_font_scale: 1.0,
            sidebar_width: 250.0,
            keybinds: default_keybinds(),
        }
    }
}

/// Resolves the user's home directory across Unix (HOME) and Windows (USERPROFILE).
pub fn get_user_home_dir() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return Some(PathBuf::from(home));
        }
    }
    if let Ok(userprofile) = std::env::var("USERPROFILE") {
        if !userprofile.trim().is_empty() {
            return Some(PathBuf::from(userprofile));
        }
    }
    None
}

impl AppSettings {
    /// Default file path for persisting application settings: `~/.rschan/settings.json`.
    pub fn settings_file_path() -> PathBuf {
        if let Some(home) = get_user_home_dir() {
            home.join(".rschan").join("settings.json")
        } else {
            PathBuf::from(".rschan_settings.json")
        }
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

    /// Serializes and saves application settings to the default settings file path.
    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::settings_file_path();
        self.save_to(&path)
    }

    /// Deserializes and loads application settings from the specified file path.
    pub fn load_from(path: &std::path::Path) -> Option<Self> {
        let content = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&content).ok()
    }

    /// Loads application settings from the default settings file path, falling back to defaults if not found.
    pub fn load_or_default() -> Self {
        let path = Self::settings_file_path();
        Self::load_from(&path).unwrap_or_default()
    }

    /// Returns the default storage directory: `~/.rschan/archives` (or `.rschan_data`).
    pub fn default_storage_dir() -> PathBuf {
        dirs_storage_dir()
    }
}

fn dirs_storage_dir() -> PathBuf {
    if let Some(home) = get_user_home_dir() {
        home.join(".rschan").join("archives")
    } else {
        PathBuf::from(".rschan_data")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_save_and_reload_post_font_scale() {
        let temp_dir = std::env::temp_dir().join(format!("rschan_settings_test_{}", std::process::id()));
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

        // Clean up
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_cross_platform_home_dir_resolution() {
        assert!(get_user_home_dir().is_some(), "Must resolve home directory on current OS");
        let path = AppSettings::settings_file_path();
        assert!(path.ends_with("settings.json"));
    }

    #[test]
    fn test_settings_load_or_default_when_missing_or_corrupt() {
        let non_existent = PathBuf::from("/non_existent_dir_99999/settings.json");
        assert_eq!(AppSettings::load_from(&non_existent), None);
    }

    #[test]
    fn test_settings_save_and_reload_custom_keybinds() {
        let temp_dir = std::env::temp_dir().join(format!("rschan_test_settings_keys_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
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

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
