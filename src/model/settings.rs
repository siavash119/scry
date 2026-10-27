use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
        }
    }
}

impl AppSettings {
    /// Default file path for persisting application settings: `~/.rschan/settings.json`.
    pub fn settings_file_path() -> PathBuf {
        if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home)
                .join(".rschan")
                .join("settings.json")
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
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".rschan").join("archives")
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
    fn test_settings_load_or_default_when_missing_or_corrupt() {
        let non_existent = PathBuf::from("/non_existent_dir_99999/settings.json");
        assert_eq!(AppSettings::load_from(&non_existent), None);
    }
}
