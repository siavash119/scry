use std::any::Any;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};

use scry_core::RouteMeta;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const SYSTEM_PLUGIN_ID: &str = "__scry__";

/// Serializable route envelope stored inside [`scry_core::TabTree<PluginRoute>`] and [`scry_core::RouteHistory`].
/// Caches the decoded typed plugin route in a thread-safe [`OnceLock`] so live topology queries
/// return `&R` with zero repeated JSON deserialization.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct PluginRoute {
    pub plugin_id: String,
    pub uri: String,
    pub title: String,
    pub icon: String,
    #[serde(default = "default_display_type")]
    pub display_type: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    #[serde(skip, default = "empty_route_cache")]
    cached: Arc<OnceLock<Arc<dyn Any + Send + Sync>>>,
}

fn default_display_type() -> String {
    "Page".to_string()
}

fn empty_route_cache() -> Arc<OnceLock<Arc<dyn Any + Send + Sync>>> {
    Arc::new(OnceLock::new())
}

impl Clone for PluginRoute {
    fn clone(&self) -> Self {
        Self {
            plugin_id: self.plugin_id.clone(),
            uri: self.uri.clone(),
            title: self.title.clone(),
            icon: self.icon.clone(),
            display_type: self.display_type.clone(),
            payload: self.payload.clone(),
            cached: Arc::clone(&self.cached),
        }
    }
}

impl std::fmt::Debug for PluginRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginRoute")
            .field("plugin_id", &self.plugin_id)
            .field("uri", &self.uri)
            .field("title", &self.title)
            .field("icon", &self.icon)
            .field("display_type", &self.display_type)
            .field("payload", &self.payload)
            .finish()
    }
}

impl PartialEq for PluginRoute {
    fn eq(&self, other: &Self) -> bool {
        self.plugin_id == other.plugin_id
            && self.uri == other.uri
            && self.title == other.title
            && self.icon == other.icon
            && self.display_type == other.display_type
            && self.payload == other.payload
    }
}

impl Eq for PluginRoute {}

impl Hash for PluginRoute {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.plugin_id.hash(state);
        self.uri.hash(state);
        self.title.hash(state);
        self.icon.hash(state);
        self.display_type.hash(state);
        if let Ok(raw) = serde_json::to_string(&self.payload) {
            raw.hash(state);
        }
    }
}

impl PluginRoute {
    pub fn from_typed<R: Serialize + Clone + Send + Sync + 'static>(
        plugin_id: &str,
        meta: PluginRouteMeta,
        route: &R,
    ) -> Option<Self> {
        let payload = serde_json::to_value(route).ok()?;
        let uri = meta.canonical_uri.unwrap_or_default();
        let lock = OnceLock::new();
        let cached_any: Arc<dyn Any + Send + Sync> = Arc::new(route.clone());
        let _ = lock.set(cached_any);
        Some(Self {
            plugin_id: plugin_id.to_string(),
            uri,
            title: meta.default_title,
            icon: meta.icon,
            display_type: meta.display_type,
            payload,
            cached: Arc::new(lock),
        })
    }

    /// Decodes the typed route payload at most once and returns a borrowed `&R` directly.
    pub fn typed<R: DeserializeOwned + Send + Sync + 'static>(&self) -> Option<&R> {
        if let Some(existing) = self.cached.get() {
            return existing.downcast_ref::<R>();
        }
        let decoded: R = serde_json::from_value(self.payload.clone()).ok()?;
        let cached_any: Arc<dyn Any + Send + Sync> = Arc::new(decoded);
        let _ = self.cached.set(cached_any);
        self.cached.get().and_then(|v| v.downcast_ref::<R>())
    }

    /// Convenience helper returning an owned `R` using the cached typed payload when available.
    pub fn decode_payload<R: DeserializeOwned + Clone + Send + Sync + 'static>(&self) -> Option<R> {
        self.typed::<R>().cloned()
    }

    /// Built-in `scry://settings` system route (`section` e.g. `Some("appearance")`, `Some("chan:filters")`, or `None`).
    pub fn settings(section: Option<&str>) -> Self {
        let sec = section.map(str::trim).filter(|s| !s.is_empty());
        let uri = match sec {
            Some(s) => format!("scry://settings/{s}"),
            None => "scry://settings".to_string(),
        };
        Self {
            plugin_id: SYSTEM_PLUGIN_ID.to_string(),
            uri,
            title: "Settings".to_string(),
            icon: "⚙".to_string(),
            display_type: "Settings".to_string(),
            payload: serde_json::json!({
                "kind": "settings",
                "section": sec.unwrap_or("appearance"),
            }),
            cached: empty_route_cache(),
        }
    }

    pub fn is_settings(&self) -> bool {
        self.plugin_id == SYSTEM_PLUGIN_ID
            && self
                .payload
                .get("kind")
                .and_then(|v| v.as_str())
                .is_some_and(|k| k == "settings")
    }

    pub fn settings_section(&self) -> Option<&str> {
        if self.is_settings() {
            self.payload.get("section").and_then(|v| v.as_str())
        } else {
            None
        }
    }

    /// Built-in `scry://archive` system route (`plugin` e.g. `Some("chan")`, `Some("x")`,
    /// `Some("reddit")`, `Some("notes")`, or `None` for all plugins).
    pub fn archive(plugin: Option<&str>) -> Self {
        Self::archive_filtered(plugin, None, None)
    }

    /// Built-in `scry://archive` system route with optional `plugin`, `site`, and `container`
    /// filter presets (e.g. `scry://archive/chan?site=4chan&container=g`).
    pub fn archive_filtered(
        plugin: Option<&str>,
        site: Option<&str>,
        container: Option<&str>,
    ) -> Self {
        let plug = plugin
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "all");
        let site_clean = site
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "all");
        let container_clean = container
            .map(|s| s.trim().trim_matches('/').to_string())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
        let mut uri = match &plug {
            Some(p) => format!("scry://archive/{p}"),
            None => "scry://archive".to_string(),
        };
        let mut query_parts = Vec::new();
        if let Some(ref s) = site_clean {
            query_parts.push(format!("site={s}"));
        }
        if let Some(ref c) = container_clean {
            query_parts.push(format!("container={c}"));
        }
        if !query_parts.is_empty() {
            uri.push('?');
            uri.push_str(&query_parts.join("&"));
        }
        Self {
            plugin_id: SYSTEM_PLUGIN_ID.to_string(),
            uri,
            title: "Archives".to_string(),
            icon: "📦".to_string(),
            display_type: "Archive".to_string(),
            payload: serde_json::json!({
                "kind": "archive",
                "plugin": plug,
                "site": site_clean,
                "container": container_clean,
            }),
            cached: empty_route_cache(),
        }
    }

    pub fn is_archive(&self) -> bool {
        self.plugin_id == SYSTEM_PLUGIN_ID
            && self
                .payload
                .get("kind")
                .and_then(|v| v.as_str())
                .is_some_and(|k| k == "archive")
    }

    pub fn archive_plugin_filter(&self) -> Option<&str> {
        if self.is_archive() {
            self.payload.get("plugin").and_then(|v| v.as_str())
        } else {
            None
        }
    }

    pub fn archive_site_filter(&self) -> Option<&str> {
        if self.is_archive() {
            self.payload.get("site").and_then(|v| v.as_str())
        } else {
            None
        }
    }

    pub fn archive_container_filter(&self) -> Option<&str> {
        if self.is_archive() {
            self.payload.get("container").and_then(|v| v.as_str())
        } else {
            None
        }
    }

    /// Built-in `scry://unclaimed` fallback route used when CLI/IPC opens an unclaimed URL
    /// and no explicit fallback browser binary is configured (preventing OS default-browser loops).
    pub fn unclaimed(url: &str) -> Self {
        Self {
            plugin_id: SYSTEM_PLUGIN_ID.to_string(),
            uri: url.to_string(),
            title: format!("Unclaimed URL: {}", url),
            icon: "🌐".to_string(),
            display_type: "External Link".to_string(),
            payload: serde_json::json!({
                "kind": "unclaimed",
                "url": url,
            }),
            cached: empty_route_cache(),
        }
    }

    pub fn unclaimed_url(&self) -> Option<&str> {
        if self.plugin_id == SYSTEM_PLUGIN_ID
            && self
                .payload
                .get("kind")
                .and_then(|v| v.as_str())
                .is_some_and(|k| k == "unclaimed")
        {
            self.payload.get("url").and_then(|v| v.as_str())
        } else {
            None
        }
    }
}

impl RouteMeta for PluginRoute {
    fn canonical_uri(&self) -> Option<String> {
        if self.uri.is_empty() {
            None
        } else {
            Some(self.uri.clone())
        }
    }

    fn default_title(&self) -> String {
        self.title.clone()
    }

    fn default_icon(&self) -> &str {
        if self.icon.is_empty() {
            "🌐"
        } else {
            self.icon.as_str()
        }
    }

    fn display_type(&self) -> &str {
        if self.display_type.is_empty() {
            "Page"
        } else {
            self.display_type.as_str()
        }
    }
}

/// Display metadata returned for a typed plugin route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRouteMeta {
    pub canonical_uri: Option<String>,
    pub default_title: String,
    pub icon: String,
    pub display_type: String,
}

/// Extra header button contributed by a plugin into the sidebar top bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginHeaderAction {
    pub action_id: String,
    pub icon: String,
    pub label: String,
    pub is_active: bool,
}

/// Custom settings section contributed by a plugin into `scry://settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSettingsSection {
    pub id: String,
    pub label: String,
}

/// Non-shifting status feedback displayed in the persistent bottom footer of `SettingsWindow` / `SettingsTab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsStatus {
    Success(String),
    Error(String),
}

impl SettingsStatus {
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success(_))
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Success(m) | Self::Error(m) => m,
        }
    }
}
