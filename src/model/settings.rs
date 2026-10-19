use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub storage_directory: PathBuf,
    pub api_base_url: String,
    pub theme: String,
    pub auto_archive: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        let storage_directory = dirs_storage_dir();
        Self {
            storage_directory,
            api_base_url: "https://a.4cdn.org".to_string(),
            theme: "dark".to_string(),
            auto_archive: true,
        }
    }
}

fn dirs_storage_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".rschan").join("archives")
    } else {
        PathBuf::from(".rschan_data")
    }
}
