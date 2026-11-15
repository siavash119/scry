use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::palette::{CustomColors, PluginThemeOverride, resolve_theme_colors};

pub const DEFAULT_SETTINGS_WINDOW_WIDTH: f32 = 880.0;
pub const DEFAULT_SETTINGS_WINDOW_HEIGHT: f32 = 640.0;
pub const MIN_SETTINGS_WINDOW_WIDTH: f32 = 560.0;
pub const MIN_SETTINGS_WINDOW_HEIGHT: f32 = 420.0;
pub const SETTINGS_BUNDLE_VERSION: u32 = 1;

fn default_theme_name() -> String {
    "dark".to_string()
}

fn default_sidebar_width() -> f32 {
    250.0
}

fn default_window_width() -> f32 {
    1280.0
}

fn default_window_height() -> f32 {
    840.0
}

fn default_settings_window_width() -> f32 {
    DEFAULT_SETTINGS_WINDOW_WIDTH
}

fn default_settings_window_height() -> f32 {
    DEFAULT_SETTINGS_WINDOW_HEIGHT
}

fn default_bundle_version() -> u32 {
    SETTINGS_BUNDLE_VERSION
}

fn default_true() -> bool {
    true
}

/// Global browser shell configuration persisted at `<config_dir>/shell.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShellSettings {
    #[serde(default = "default_theme_name")]
    pub theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_colors: Option<CustomColors>,
    #[serde(default)]
    pub keep_sidebar_global_theme: bool,
    #[serde(default)]
    pub plugin_themes: HashMap<String, PluginThemeOverride>,
    #[serde(default)]
    pub shell_keybinds: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub plugin_keybinds: HashMap<String, HashMap<String, Vec<String>>>,
    #[serde(default)]
    pub plugin_order: Vec<String>,
    #[serde(default)]
    pub disabled_plugins: Vec<String>,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default = "default_window_width")]
    pub window_width: f32,
    #[serde(default = "default_window_height")]
    pub window_height: f32,
    #[serde(default = "default_settings_window_width")]
    pub settings_window_width: f32,
    #[serde(default = "default_settings_window_height")]
    pub settings_window_height: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_browser_command: Option<String>,
    #[serde(default = "default_true")]
    pub unified_feed_newest_first: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_config_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_data_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_session_file: Option<PathBuf>,
}

impl Default for ShellSettings {
    fn default() -> Self {
        Self {
            theme: default_theme_name(),
            custom_colors: None,
            keep_sidebar_global_theme: false,
            plugin_themes: HashMap::new(),
            shell_keybinds: HashMap::new(),
            plugin_keybinds: HashMap::new(),
            plugin_order: Vec::new(),
            disabled_plugins: Vec::new(),
            sidebar_width: default_sidebar_width(),
            window_width: default_window_width(),
            window_height: default_window_height(),
            settings_window_width: default_settings_window_width(),
            settings_window_height: default_settings_window_height(),
            fallback_browser_command: None,
            unified_feed_newest_first: true,
            custom_config_dir: None,
            custom_data_dir: None,
            custom_session_file: None,
        }
    }
}

impl ShellSettings {
    pub fn normalized(mut self) -> Self {
        self.sidebar_width = self.sidebar_width.clamp(140.0, 700.0);
        self.window_width = self.window_width.max(480.0);
        self.window_height = self.window_height.max(360.0);
        self.settings_window_width = self.settings_window_width.max(MIN_SETTINGS_WINDOW_WIDTH);
        self.settings_window_height = self.settings_window_height.max(MIN_SETTINGS_WINDOW_HEIGHT);
        self
    }

    /// Returns a portable clone of `ShellSettings` with machine-local profile directory overrides
    /// stripped for [`SettingsBundle`] export.
    pub fn for_portable_export(&self) -> Self {
        let mut copy = self.clone().normalized();
        copy.custom_config_dir = None;
        copy.custom_data_dir = None;
        copy.custom_session_file = None;
        copy
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        let parsed: Self = serde_json::from_str(&raw).ok()?;
        Some(parsed.normalized())
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = self.to_json_pretty()?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn is_plugin_enabled(&self, plugin_id: &str) -> bool {
        !self.disabled_plugins.iter().any(|p| p == plugin_id)
    }

    pub fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) {
        if enabled {
            self.disabled_plugins.retain(|p| p != plugin_id);
        } else if !self.disabled_plugins.iter().any(|p| p == plugin_id) {
            self.disabled_plugins.push(plugin_id.to_string());
        }
    }

    /// Computes the deterministic priority order across `registered_ids`, honoring `self.plugin_order`
    /// first and appending any newly registered plugins in registration order.
    pub fn effective_plugin_order(&self, registered_ids: &[&str]) -> Vec<String> {
        let registered_set: HashSet<&str> = registered_ids.iter().copied().collect();
        let mut ordered = Vec::with_capacity(registered_ids.len());
        let mut seen = HashSet::new();

        for id in &self.plugin_order {
            if registered_set.contains(id.as_str()) && seen.insert(id.clone()) {
                ordered.push(id.clone());
            }
        }
        for &id in registered_ids {
            if seen.insert(id.to_string()) {
                ordered.push(id.to_string());
            }
        }
        ordered
    }

    pub fn move_plugin_priority(&mut self, registered_ids: &[&str], plugin_id: &str, up: bool) {
        let mut order = self.effective_plugin_order(registered_ids);
        if let Some(idx) = order.iter().position(|p| p == plugin_id) {
            if up && idx > 0 {
                order.swap(idx, idx - 1);
            } else if !up && idx + 1 < order.len() {
                order.swap(idx, idx + 1);
            }
        }
        self.plugin_order = order;
    }

    pub fn global_colors(&self) -> CustomColors {
        resolve_theme_colors(&self.theme, self.custom_colors.as_ref())
    }

    /// Resolves the content viewport colors for a window whose active tab belongs to `active_plugin`.
    pub fn resolve_content_colors(&self, active_plugin: Option<&str>) -> CustomColors {
        if let Some(pid) = active_plugin
            && let Some(ov) = self.plugin_themes.get(pid)
        {
            return ov.resolve_colors();
        }
        self.global_colors()
    }

    /// Resolves the sidebar & window chrome colors, honoring `keep_sidebar_global_theme`.
    pub fn resolve_chrome_colors(&self, active_plugin: Option<&str>) -> CustomColors {
        if self.keep_sidebar_global_theme {
            self.global_colors()
        } else {
            self.resolve_content_colors(active_plugin)
        }
    }
}

/// Portable versioned configuration snapshot combining global [`ShellSettings`] and per-plugin
/// serialized settings while excluding credentials (`cookies.json`), open tab sessions, and archives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsBundle {
    #[serde(default = "default_bundle_version")]
    pub version: u32,
    #[serde(default)]
    pub shell: ShellSettings,
    #[serde(default)]
    pub plugins: HashMap<String, serde_json::Value>,
}

impl SettingsBundle {
    pub fn new(shell: ShellSettings, plugins: HashMap<String, serde_json::Value>) -> Self {
        Self {
            version: SETTINGS_BUNDLE_VERSION,
            shell: shell.normalized(),
            plugins,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("Failed to serialize settings bundle: {e}"))
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let val: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("Invalid settings JSON: {e}"))?;
        if !val.is_object() {
            return Err("Invalid settings bundle: top-level JSON value must be an object".to_string());
        }
        let mut parsed: Self =
            serde_json::from_value(val).map_err(|e| format!("Invalid settings bundle schema: {e}"))?;
        parsed.shell = parsed.shell.normalized();
        Ok(parsed)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
        }
        let json = self.to_json_pretty()?;
        std::fs::write(path, json)
            .map_err(|e| format!("Failed to write settings bundle to {}: {e}", path.display()))
    }

    pub fn load_from(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read settings bundle from {}: {e}", path.display()))?;
        Self::from_json_str(&raw)
    }
}

/// Serializable IPC payload sent from `bough <url>` / `rschan <url>` to an already-running
/// instance sharing the same `ShellProfile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExternalOpenRequest {
    pub urls: Vec<String>,
    pub new_window: bool,
    pub private_tab: bool,
    pub private_window: bool,
    pub background: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_dir: Option<std::path::PathBuf>,
}

impl ExternalOpenRequest {
    pub fn is_empty_default(&self) -> bool {
        self.urls.is_empty() && !self.new_window && !self.private_tab && !self.private_window
    }
}

/// Extracts any `--profile-dir <DIR>` / `--profile-dir=<DIR>` options occurring before `--`,
/// returning `(profile_dir, remaining_args)`.
pub fn strip_profile_dir_args<I, S>(
    args: I,
) -> Result<(Option<std::path::PathBuf>, Vec<String>), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut profile_dir: Option<std::path::PathBuf> = None;
    let mut rest = Vec::with_capacity(raw.len());
    let mut idx = 0;
    while idx < raw.len() {
        let arg = raw[idx].as_str();
        if arg == "--" {
            rest.extend_from_slice(&raw[idx..]);
            break;
        } else if arg == "--profile-dir" {
            let Some(val) = raw.get(idx + 1) else {
                return Err("Missing value for --profile-dir <DIR>".to_string());
            };
            if val.trim().is_empty() {
                return Err("Empty value for --profile-dir <DIR>".to_string());
            }
            profile_dir = Some(std::path::PathBuf::from(val));
            idx += 2;
            continue;
        } else if let Some(val) = arg.strip_prefix("--profile-dir=") {
            if val.trim().is_empty() {
                return Err("Empty value for --profile-dir=<DIR>".to_string());
            }
            profile_dir = Some(std::path::PathBuf::from(val));
            idx += 1;
            continue;
        }
        rest.push(raw[idx].clone());
        idx += 1;
    }
    Ok((profile_dir, rest))
}

/// Outcome of parsing CLI arguments for either a standalone single-plugin binary (`rschan`)
/// or the multi-plugin `bough` shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedShellCli {
    GuiLaunch(ExternalOpenRequest),
    PluginSubcommand {
        plugin_id: String,
        subcommand: String,
        args: Vec<String>,
    },
    Help,
}

/// Parses command-line arguments (excluding `argv[0]`) for either:
/// - **Standalone mode** (`standalone_plugin = Some((plugin_id, subcommands))`), where top-level
///   `rschan <subcommand> ...` dispatches to that plugin and `rschan [flags] [url...]` opens the GUI; or
/// - **Multi-plugin mode** (`standalone_plugin = None`), where `bough <plugin_id> <subcommand> ...`
///   dispatches to the named plugin and `bough [flags] [url...]` opens the GUI.
pub fn parse_shell_cli_args<I, S>(
    args: I,
    standalone_plugin: Option<(&str, &[&str])>,
    multi_plugin_subcommands: &[(&str, &[&str])],
) -> Result<ParsedShellCli, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let (profile_dir, raw) = strip_profile_dir_args(args)?;
    if raw.is_empty() {
        return Ok(ParsedShellCli::GuiLaunch(ExternalOpenRequest {
            profile_dir,
            ..ExternalOpenRequest::default()
        }));
    }

    let first = raw[0].as_str();
    if matches!(first, "-h" | "--help" | "help") {
        return Ok(ParsedShellCli::Help);
    }

    if let Some((plugin_id, subcommands)) = standalone_plugin {
        if subcommands.contains(&first) {
            return Ok(ParsedShellCli::PluginSubcommand {
                plugin_id: plugin_id.to_string(),
                subcommand: first.to_string(),
                args: raw[1..].to_vec(),
            });
        }
        if let Some(pos) = raw.iter().position(|a| subcommands.contains(&a.as_str()))
            && !raw[..pos].iter().any(|a| a == "--")
        {
            let mut combined = Vec::with_capacity(raw.len() - 1);
            combined.extend_from_slice(&raw[..pos]);
            combined.extend_from_slice(&raw[pos + 1..]);
            return Ok(ParsedShellCli::PluginSubcommand {
                plugin_id: plugin_id.to_string(),
                subcommand: raw[pos].clone(),
                args: combined,
            });
        }
    } else {
        // Support both `bough <plugin_id> <subcommand> ...` and `bough plugin <plugin_id> <subcommand> ...`
        let (candidate_plugin, rest) = if first == "plugin" && raw.len() >= 3 {
            (raw[1].as_str(), &raw[2..])
        } else if raw.len() >= 2 {
            (first, &raw[1..])
        } else {
            ("", &[][..])
        };

        if let Some((_, known_subs)) = multi_plugin_subcommands
            .iter()
            .find(|(pid, _)| *pid == candidate_plugin)
        {
            let sub = rest.first().map(String::as_str).unwrap_or("");
            if known_subs.contains(&sub) || matches!(sub, "-h" | "--help" | "help") {
                return Ok(ParsedShellCli::PluginSubcommand {
                    plugin_id: candidate_plugin.to_string(),
                    subcommand: sub.to_string(),
                    args: rest.get(1..).unwrap_or(&[]).to_vec(),
                });
            }
            return Err(format!(
                "Unknown subcommand '{}' for plugin '{}'",
                sub, candidate_plugin
            ));
        }
    }

    let mut req = ExternalOpenRequest {
        profile_dir,
        ..ExternalOpenRequest::default()
    };
    let mut idx = 0;
    while idx < raw.len() {
        match raw[idx].as_str() {
            "-n" | "--new-window" => req.new_window = true,
            "--private-tab" => req.private_tab = true,
            "--private-window" | "--private" | "-p" => req.private_window = true,
            "--background" | "--bg" => req.background = true,
            "--" => {
                for rem in &raw[idx + 1..] {
                    req.urls.push(rem.clone());
                }
                break;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown option: {flag}"));
            }
            positional => {
                req.urls.push(positional.to_string());
            }
        }
        idx += 1;
    }

    Ok(ParsedShellCli::GuiLaunch(req))
}
