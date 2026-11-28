use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::palette::{CustomColors, PluginThemeOverride, resolve_theme_colors};

pub const DEFAULT_SETTINGS_WINDOW_WIDTH: f32 = 880.0;
pub const DEFAULT_SETTINGS_WINDOW_HEIGHT: f32 = 640.0;
pub const MIN_SETTINGS_WINDOW_WIDTH: f32 = 560.0;
pub const MIN_SETTINGS_WINDOW_HEIGHT: f32 = 420.0;
pub const DEFAULT_UI_SCALE: f32 = 1.0;
pub const MIN_UI_SCALE: f32 = 0.5;
pub const MAX_UI_SCALE: f32 = 2.5;
pub const UI_SCALE_STEP: f32 = 0.1;
pub const DEFAULT_UI_FONT_SIZE_PT: u16 = 13;
pub const MIN_UI_FONT_SIZE_PT: u16 = 9;
pub const MAX_UI_FONT_SIZE_PT: u16 = 24;
pub const DEFAULT_TAB_FONT_SIZE_PT: u16 = 12;
pub const MIN_TAB_FONT_SIZE_PT: u16 = 9;
pub const MAX_TAB_FONT_SIZE_PT: u16 = 22;
pub const SETTINGS_BUNDLE_VERSION: u32 = 1;
pub const DEFAULT_SHELL_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0";

/// Normalizes an application-wide UI & font zoom factor into `[MIN_UI_SCALE, MAX_UI_SCALE]`
/// rounded to `0.05` precision (`1.0` fallback on non-finite values).
pub fn normalize_ui_scale(scale: f32) -> f32 {
    if !scale.is_finite() || scale <= 0.0 {
        DEFAULT_UI_SCALE
    } else {
        ((scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE)) * 20.0).round() / 20.0
    }
}

/// Normalizes a general UI chrome font point size into `[MIN_UI_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT]`.
pub fn normalize_ui_font_size(size_pt: u16) -> u16 {
    if size_pt == 0 {
        DEFAULT_UI_FONT_SIZE_PT
    } else {
        size_pt.clamp(MIN_UI_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT)
    }
}

/// Normalizes a sidebar tab font point size into `[MIN_TAB_FONT_SIZE_PT, MAX_TAB_FONT_SIZE_PT]`.
pub fn normalize_tab_font_size(size_pt: u16) -> u16 {
    if size_pt == 0 {
        DEFAULT_TAB_FONT_SIZE_PT
    } else {
        size_pt.clamp(MIN_TAB_FONT_SIZE_PT, MAX_TAB_FONT_SIZE_PT)
    }
}

fn default_ui_scale() -> f32 {
    DEFAULT_UI_SCALE
}

fn default_ui_font_size() -> u16 {
    DEFAULT_UI_FONT_SIZE_PT
}

fn default_tab_font_size() -> u16 {
    DEFAULT_TAB_FONT_SIZE_PT
}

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

fn default_shell_user_agent() -> String {
    DEFAULT_SHELL_USER_AGENT.to_string()
}

fn default_dockable_panel_width() -> f32 {
    420.0
}

fn default_dockable_panel_height() -> f32 {
    380.0
}

/// Persisted geometry and windowing preferences for a dockable/detachable auxiliary panel.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DockablePanelPrefs {
    #[serde(default = "default_dockable_panel_width")]
    pub width: f32,
    #[serde(default = "default_dockable_panel_height")]
    pub height: f32,
    #[serde(default)]
    pub detached: bool,
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_y: Option<f32>,
}

impl Default for DockablePanelPrefs {
    fn default() -> Self {
        Self {
            width: default_dockable_panel_width(),
            height: default_dockable_panel_height(),
            detached: false,
            always_on_top: false,
            x: None,
            y: None,
            detached_x: None,
            detached_y: None,
        }
    }
}

impl DockablePanelPrefs {
    pub fn normalized(mut self) -> Self {
        self.width = if self.width.is_finite() {
            self.width.clamp(240.0, 2400.0)
        } else {
            default_dockable_panel_width()
        };
        self.height = if self.height.is_finite() {
            self.height.clamp(160.0, 2000.0)
        } else {
            default_dockable_panel_height()
        };
        self.x = self.x.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 16384.0));
        self.y = self.y.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 16384.0));
        if self.x.is_none() || self.y.is_none() {
            self.x = None;
            self.y = None;
        }
        self.detached_x = self
            .detached_x
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-16384.0, 32768.0));
        self.detached_y = self
            .detached_y
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-16384.0, 32768.0));
        if self.detached_x.is_none() || self.detached_y.is_none() {
            self.detached_x = None;
            self.detached_y = None;
        }
        self
    }
}

/// Backend strategy for rendering expanded static images in [`ShellSettings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageScalingMode {
    /// Resample static expanded images in a single `CatmullRom` bicubic pass to exact physical
    /// pixels (`fitted * scale_factor` or `1:1`) and slice outputs exceeding synchronous GPU
    /// upload limits into seamless edge-to-edge tiles.
    #[default]
    TiledCpu,
    /// Upload uncapped full-resolution RGBA handles directly to the GPU.
    DirectGpu,
}

impl ImageScalingMode {
    pub const ALL: &'static [Self] = &[Self::TiledCpu, Self::DirectGpu];

    pub fn id(self) -> &'static str {
        match self {
            Self::TiledCpu => "tiled_cpu",
            Self::DirectGpu => "direct_gpu",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TiledCpu => "Tiled CPU (Catmull-Rom)",
            Self::DirectGpu => "Direct GPU (Uncapped)",
        }
    }
}

/// Visual background style for tab rows in the Tree Style Tab sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarTabStyle {
    /// Transparent idle tab rows (highlighted only when active, hovered, dragged, or blinking).
    #[default]
    Minimal,
    /// Card-filled tab rows (`bg_card` fill with subtle border when idle, `bg_card_hover` + `accent` border when active).
    Filled,
}

impl SidebarTabStyle {
    pub const ALL: &'static [Self] = &[Self::Minimal, Self::Filled];

    pub fn id(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Filled => "filled",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Minimal => "No Background",
            Self::Filled => "Colored Background",
        }
    }
}

/// Smooth-scrolling preferences shared across mouse-wheel/scrollbar and keyboard/navigation paths.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollPrefs {
    pub smooth_wheel: bool,
    pub smooth_keyboard: bool,
}

/// Global browser shell configuration persisted at `<config_dir>/shell.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShellSettings {
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: u16,
    #[serde(default = "default_tab_font_size")]
    pub tab_font_size: u16,
    #[serde(default = "default_theme_name")]
    pub theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_colors: Option<CustomColors>,
    #[serde(default)]
    pub keep_sidebar_global_theme: bool,
    #[serde(default)]
    pub sidebar_tab_style: SidebarTabStyle,
    #[serde(default)]
    pub image_scaling_mode: ImageScalingMode,
    /// Whether discrete mouse-wheel notches and scrollbar rail clicks smoothly interpolate across
    /// frames. Disabled (`false`) by default for immediate 1:1 scrolling.
    #[serde(default)]
    pub smooth_wheel_scrolling: bool,
    /// Whether keyboard navigation (`j`/`k`, `d`/`u`, `Space`, `g g`/`G`), quote jumps, and
    /// search steps animate smoothly instead of snapping immediately. Disabled (`false`) by default.
    #[serde(default)]
    pub smooth_keyboard_scrolling: bool,
    #[serde(default)]
    pub plugin_themes: HashMap<String, PluginThemeOverride>,
    #[serde(default)]
    pub shell_keybinds: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub stream_keybinds: HashMap<String, Vec<String>>,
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
    #[serde(default)]
    pub dockable_panels: HashMap<String, DockablePanelPrefs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_browser_command: Option<String>,
    #[serde(default = "default_shell_user_agent")]
    pub default_user_agent: String,
    #[serde(default)]
    pub use_account_cookies_in_private_tabs: bool,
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
            ui_scale: DEFAULT_UI_SCALE,
            ui_font_size: DEFAULT_UI_FONT_SIZE_PT,
            tab_font_size: DEFAULT_TAB_FONT_SIZE_PT,
            theme: default_theme_name(),
            custom_colors: None,
            keep_sidebar_global_theme: false,
            sidebar_tab_style: SidebarTabStyle::default(),
            image_scaling_mode: ImageScalingMode::default(),
            smooth_wheel_scrolling: false,
            smooth_keyboard_scrolling: false,
            plugin_themes: HashMap::new(),
            shell_keybinds: HashMap::new(),
            stream_keybinds: HashMap::new(),
            plugin_keybinds: HashMap::new(),
            plugin_order: Vec::new(),
            disabled_plugins: Vec::new(),
            sidebar_width: default_sidebar_width(),
            window_width: default_window_width(),
            window_height: default_window_height(),
            settings_window_width: default_settings_window_width(),
            settings_window_height: default_settings_window_height(),
            dockable_panels: HashMap::new(),
            fallback_browser_command: None,
            default_user_agent: default_shell_user_agent(),
            use_account_cookies_in_private_tabs: false,
            unified_feed_newest_first: true,
            custom_config_dir: None,
            custom_data_dir: None,
            custom_session_file: None,
        }
    }
}

impl ShellSettings {
    pub fn normalized(mut self) -> Self {
        self.ui_scale = normalize_ui_scale(self.ui_scale);
        self.ui_font_size = normalize_ui_font_size(self.ui_font_size);
        self.tab_font_size = normalize_tab_font_size(self.tab_font_size);
        self.sidebar_width = self.sidebar_width.clamp(140.0, 700.0);
        self.window_width = self.window_width.max(480.0);
        self.window_height = self.window_height.max(360.0);
        self.settings_window_width = self.settings_window_width.max(MIN_SETTINGS_WINDOW_WIDTH);
        self.settings_window_height = self.settings_window_height.max(MIN_SETTINGS_WINDOW_HEIGHT);
        let sanitized_ua: String = self
            .default_user_agent
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        let trimmed_ua = sanitized_ua.trim();
        self.default_user_agent = if trimmed_ua.is_empty() {
            default_shell_user_agent()
        } else {
            trimmed_ua.to_string()
        };
        for prefs in self.dockable_panels.values_mut() {
            *prefs = std::mem::take(prefs).normalized();
        }
        self.migrate_legacy_keybinds();
        self
    }

    /// Migrates legacy per-plugin keybind overrides (`plugin_keybinds["chan" | "x" | "notes"]`)
    /// for promoted shared stream & composer actions into `stream_keybinds` (when `stream_keybinds`
    /// does not already define that target action) and removes the obsolete plugin entries.
    pub fn migrate_legacy_keybinds(&mut self) {
        use crate::keybind::{
            STREAM_ACTION_ACTIVATE, STREAM_ACTION_ALIGN_BOTTOM, STREAM_ACTION_ALIGN_TOP,
            STREAM_ACTION_ATTACH_COMPOSER, STREAM_ACTION_BOTTOM, STREAM_ACTION_CLOSE_NESTED,
            STREAM_ACTION_COPY_TEXT, STREAM_ACTION_DELETE_POST, STREAM_ACTION_JUMP_BACK,
            STREAM_ACTION_JUMP_FORWARD, STREAM_ACTION_NEXT, STREAM_ACTION_NEXT_ATTACHMENT,
            STREAM_ACTION_NEXT_NESTED, STREAM_ACTION_OPEN_COMPOSER,
            STREAM_ACTION_OPEN_EXTERNAL_MEDIA, STREAM_ACTION_OPEN_IN_BROWSER,
            STREAM_ACTION_PAGE_DOWN, STREAM_ACTION_PAGE_UP, STREAM_ACTION_PASTE_COMPOSER,
            STREAM_ACTION_PREV, STREAM_ACTION_PREV_ATTACHMENT, STREAM_ACTION_PREV_NESTED,
            STREAM_ACTION_REFRESH, STREAM_ACTION_REPLY_POST, STREAM_ACTION_SCROLL_DOWN,
            STREAM_ACTION_SCROLL_UP, STREAM_ACTION_SUBMIT_COMPOSER, STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
            STREAM_ACTION_TOGGLE_AUTO_REFRESH, STREAM_ACTION_TOGGLE_INLINE_EXPAND,
            STREAM_ACTION_TOGGLE_MEDIA_ONLY, STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
            STREAM_ACTION_TOGGLE_POST_NESTING, STREAM_ACTION_TOGGLE_SUB_NESTING,
            STREAM_ACTION_TOP, STREAM_ACTION_ZOOM_MEDIA, deduplicate_keybind_sequences,
        };

        fn map_legacy_plugin_action(action_id: &str) -> Option<&'static str> {
            match action_id {
                "navigate_next" | "stream_next" => Some(STREAM_ACTION_NEXT),
                "navigate_prev" | "stream_prev" => Some(STREAM_ACTION_PREV),
                "navigate_top" | "scroll_top" | "stream_top" => Some(STREAM_ACTION_TOP),
                "navigate_bottom" | "scroll_bottom" | "stream_bottom" => Some(STREAM_ACTION_BOTTOM),
                "scroll_selected_to_top" | "stream_align_top" => Some(STREAM_ACTION_ALIGN_TOP),
                "scroll_selected_to_bottom" | "stream_align_bottom" => {
                    Some(STREAM_ACTION_ALIGN_BOTTOM)
                }
                "scroll_view_up" | "stream_scroll_up" => Some(STREAM_ACTION_SCROLL_UP),
                "scroll_view_down" | "stream_scroll_down" => Some(STREAM_ACTION_SCROLL_DOWN),
                "scroll_view_page_up" | "stream_page_up" => Some(STREAM_ACTION_PAGE_UP),
                "scroll_view_page_down" | "stream_page_down" => Some(STREAM_ACTION_PAGE_DOWN),
                "jump_backward" | "stream_jump_back" => Some(STREAM_ACTION_JUMP_BACK),
                "jump_forward" | "stream_jump_forward" => Some(STREAM_ACTION_JUMP_FORWARD),
                "toggle_post_nesting" => Some(STREAM_ACTION_TOGGLE_POST_NESTING),
                "toggle_sub_nesting" => Some(STREAM_ACTION_TOGGLE_SUB_NESTING),
                "navigate_next_nested" => Some(STREAM_ACTION_NEXT_NESTED),
                "navigate_prev_nested" => Some(STREAM_ACTION_PREV_NESTED),
                "close_focused_nested_post" => Some(STREAM_ACTION_CLOSE_NESTED),
                "open_selected" | "stream_activate" => Some(STREAM_ACTION_ACTIVATE),
                "toggle_inline_expand" => Some(STREAM_ACTION_TOGGLE_INLINE_EXPAND),
                "toggle_post_attachments_expand" => Some(STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND),
                "toggle_all_inline_expand" => Some(STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND),
                "toggle_media_zoom" | "stream_zoom_media" => Some(STREAM_ACTION_ZOOM_MEDIA),
                "media_tile_prev" | "navigate_prev_attachment" => {
                    Some(STREAM_ACTION_PREV_ATTACHMENT)
                }
                "media_tile_next" | "navigate_next_attachment" => {
                    Some(STREAM_ACTION_NEXT_ATTACHMENT)
                }
                "open_image_external" | "open_external_player" | "open_external_media" => {
                    Some(STREAM_ACTION_OPEN_EXTERNAL_MEDIA)
                }
                "open_in_browser" => Some(STREAM_ACTION_OPEN_IN_BROWSER),
                "refresh_view" | "refresh_stream" => Some(STREAM_ACTION_REFRESH),
                "toggle_auto_update" | "toggle_auto_refresh" => {
                    Some(STREAM_ACTION_TOGGLE_AUTO_REFRESH)
                }
                "toggle_images_only" | "toggle_media_only" => Some(STREAM_ACTION_TOGGLE_MEDIA_ONLY),
                "copy_post_text" => Some(STREAM_ACTION_COPY_TEXT),
                "delete_selected_post" | "delete_focused_post" => Some(STREAM_ACTION_DELETE_POST),
                "new_note" | "open_composer" => Some(STREAM_ACTION_OPEN_COMPOSER),
                "quote_selected_post" | "reply_focused_post" => Some(STREAM_ACTION_REPLY_POST),
                "submit_post" | "submit_composer" => Some(STREAM_ACTION_SUBMIT_COMPOSER),
                "paste_composer_clipboard" => Some(STREAM_ACTION_PASTE_COMPOSER),
                "attach_composer_file" => Some(STREAM_ACTION_ATTACH_COMPOSER),
                _ => None,
            }
        }

        for seqs in self.shell_keybinds.values_mut() {
            *seqs = deduplicate_keybind_sequences(seqs);
        }
        for seqs in self.stream_keybinds.values_mut() {
            *seqs = deduplicate_keybind_sequences(seqs);
        }

        for pid in ["chan", "x", "notes"] {
            let Some(mut plug_map) = self.plugin_keybinds.remove(pid) else {
                continue;
            };
            let mut keys: Vec<String> = plug_map.keys().cloned().collect();
            keys.sort();
            for legacy_key in keys {
                if let Some(target_stream_key) = map_legacy_plugin_action(&legacy_key)
                    && let Some(seqs) = plug_map.remove(&legacy_key)
                    && !self.stream_keybinds.contains_key(target_stream_key)
                {
                    self.stream_keybinds.insert(
                        target_stream_key.to_string(),
                        deduplicate_keybind_sequences(&seqs),
                    );
                }
            }
            for seqs in plug_map.values_mut() {
                *seqs = deduplicate_keybind_sequences(seqs);
            }
            if !plug_map.is_empty() {
                self.plugin_keybinds.insert(pid.to_string(), plug_map);
            }
        }
    }

    /// Resets `default_user_agent` to [`DEFAULT_SHELL_USER_AGENT`].
    pub fn reset_default_user_agent(&mut self) {
        self.default_user_agent = default_shell_user_agent();
    }

    /// Steps `ui_scale` by `delta` (e.g. `+0.1` or `-0.1`), clamping to `[MIN_UI_SCALE, MAX_UI_SCALE]`
    /// at `0.1` increments.
    pub fn step_ui_scale(&mut self, delta: f32) -> f32 {
        let base = if self.ui_scale.is_finite() && self.ui_scale > 0.0 {
            self.ui_scale
        } else {
            DEFAULT_UI_SCALE
        };
        let stepped = ((base + delta).clamp(MIN_UI_SCALE, MAX_UI_SCALE) * 10.0).round() / 10.0;
        self.ui_scale = stepped;
        stepped
    }

    /// Resets `ui_scale` to [`DEFAULT_UI_SCALE`] (`1.0`).
    pub fn reset_ui_scale(&mut self) {
        self.ui_scale = DEFAULT_UI_SCALE;
    }

    /// Steps `ui_font_size` by `delta` points, clamping to `[MIN_UI_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT]`.
    pub fn step_ui_font_size(&mut self, delta: i16) -> u16 {
        let cur = i32::from(normalize_ui_font_size(self.ui_font_size));
        let stepped = (cur + i32::from(delta))
            .clamp(i32::from(MIN_UI_FONT_SIZE_PT), i32::from(MAX_UI_FONT_SIZE_PT))
            as u16;
        self.ui_font_size = stepped;
        stepped
    }

    /// Resets `ui_font_size` to [`DEFAULT_UI_FONT_SIZE_PT`] (`13`).
    pub fn reset_ui_font_size(&mut self) {
        self.ui_font_size = DEFAULT_UI_FONT_SIZE_PT;
    }

    /// Steps `tab_font_size` by `delta` points, clamping to `[MIN_TAB_FONT_SIZE_PT, MAX_TAB_FONT_SIZE_PT]`.
    pub fn step_tab_font_size(&mut self, delta: i16) -> u16 {
        let cur = i32::from(normalize_tab_font_size(self.tab_font_size));
        let stepped = (cur + i32::from(delta))
            .clamp(i32::from(MIN_TAB_FONT_SIZE_PT), i32::from(MAX_TAB_FONT_SIZE_PT))
            as u16;
        self.tab_font_size = stepped;
        stepped
    }

    /// Resets `tab_font_size` to [`DEFAULT_TAB_FONT_SIZE_PT`] (`12`).
    pub fn reset_tab_font_size(&mut self) {
        self.tab_font_size = DEFAULT_TAB_FONT_SIZE_PT;
    }

    /// Resets `ui_scale`, `ui_font_size`, and `tab_font_size` to defaults.
    pub fn reset_display_and_typography(&mut self) {
        self.ui_scale = DEFAULT_UI_SCALE;
        self.ui_font_size = DEFAULT_UI_FONT_SIZE_PT;
        self.tab_font_size = DEFAULT_TAB_FONT_SIZE_PT;
    }

    /// Returns bundled [`ScrollPrefs`] reflecting `smooth_wheel_scrolling` and `smooth_keyboard_scrolling`.
    pub const fn scroll_prefs(&self) -> ScrollPrefs {
        ScrollPrefs {
            smooth_wheel: self.smooth_wheel_scrolling,
            smooth_keyboard: self.smooth_keyboard_scrolling,
        }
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

    /// Resolves the effective palette colors for `plugin_id`, applying any per-plugin theme
    /// override or falling back to the global shell theme.
    pub fn resolve_plugin_theme(&self, plugin_id: &str) -> CustomColors {
        self.resolve_content_colors(Some(plugin_id))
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

/// Declarative CLI subcommand descriptor contributed by a plugin for help text and routing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCliSubcommand {
    pub name: &'static str,
    pub args_synopsis: &'static str,
    pub summary: &'static str,
}

/// Formats standard shell CLI help text for either a standalone single-plugin binary
/// (`is_standalone == true`) or a multi-plugin shell binary (`is_standalone == false`).
pub fn format_shell_help(
    app_id: &str,
    app_name: &str,
    is_standalone: bool,
    plugins: &[(&str, &[PluginCliSubcommand])],
) -> String {
    let mut formatted_subs: Vec<(String, &str)> = Vec::new();
    for (plugin_id, subs) in plugins {
        for sub in *subs {
            let synopsis = sub.args_synopsis.trim();
            let cmd = if is_standalone {
                if synopsis.is_empty() {
                    format!("{app_id} {}", sub.name)
                } else {
                    format!("{app_id} {} {synopsis}", sub.name)
                }
            } else if synopsis.is_empty() {
                format!("{app_id} {plugin_id} {}", sub.name)
            } else {
                format!("{app_id} {plugin_id} {} {synopsis}", sub.name)
            };
            formatted_subs.push((cmd, sub.summary));
        }
    }

    let mut out = String::new();
    out.push_str(app_name);
    out.push_str("\n\nUSAGE:\n");
    out.push_str(&format!("    {app_id} [OPTIONS] [URL...]\n"));
    if !formatted_subs.is_empty() {
        if is_standalone {
            out.push_str(&format!("    {app_id} <SUBCOMMAND> [ARGS...]\n"));
        } else {
            out.push_str(&format!("    {app_id} <PLUGIN_ID> <SUBCOMMAND> [ARGS...]\n"));
        }
    }

    out.push_str(
        "\nOPTIONS:\n\
\x20   -n, --new-window          Open URLs (or a blank tab) in a new browser window\n\
\x20   --private-tab             Open URLs (or a blank tab) as private tabs in an existing regular window\n\
\x20   -p, --private-window      Open a Private Window (no local session, history, or media saved)\n\
\x20   --background, --bg        Open tabs in the background without stealing window focus\n\
\x20   --profile-dir <DIR>       Use <DIR> for config, data, cache, and single-instance IPC socket\n\
\x20   -h, --help                Print this help message\n",
    );

    if !formatted_subs.is_empty() {
        let heading = if is_standalone {
            "\nSUBCOMMANDS:\n"
        } else {
            "\nPLUGIN SUBCOMMANDS:\n"
        };
        out.push_str(heading);
        let col_width = formatted_subs
            .iter()
            .map(|(cmd, _)| cmd.len())
            .max()
            .unwrap_or(24)
            .max(24);
        for (cmd, summary) in formatted_subs {
            out.push_str(&format!("    {cmd:<col_width$}  {summary}\n"));
        }
    }

    out
}

/// Returns `true` if the current executable is running inside `cargo test` (unit or integration tests).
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

/// Returns the unified root directory under `std::env::temp_dir()` for test artifacts (`/tmp/rschan-tests`).
pub fn test_temp_root() -> PathBuf {
    let root = std::env::temp_dir().join("rschan-tests");
    let _ = std::fs::create_dir_all(&root);
    root
}

/// Process-scoped default fallback directory under [`test_temp_root()`] for unconfigured test runs.
pub fn test_process_temp_dir() -> PathBuf {
    test_temp_root()
        .join(format!("pid_{}", std::process::id()))
        .join("rschan")
}

/// Removes the current test process's fallback directory under [`test_temp_root()`].
pub fn cleanup_test_temp_root() {
    let pid_root = test_temp_root().join(format!("pid_{}", std::process::id()));
    if pid_root.exists() {
        let _ = std::fs::remove_dir_all(&pid_root);
    }
}

/// RAII temporary directory guard under [`test_temp_root()`] (`/tmp/rschan-tests/<prefix>_<pid>_<nanos>_<seq>`)
/// that automatically removes its directory and prunes empty parent test folders on `Drop`.
#[derive(Debug, Clone)]
pub struct TestSandbox {
    path: PathBuf,
}

impl TestSandbox {
    /// Allocates a unique sandbox path under [`test_temp_root()`] without eagerly creating it on disk.
    /// Keeps path length compact so nested Unix domain socket paths stay well below `SUN_LEN` (`108` bytes).
    pub fn lazy(prefix: &str) -> Self {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let max_prefix = prefix
            .char_indices()
            .take_while(|&(i, _)| i < 16)
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        let short_prefix = prefix.get(..max_prefix).unwrap_or(prefix);
        let path = test_temp_root().join(format!(
            "{}_{:x}_{:x}_{:x}",
            short_prefix,
            std::process::id(),
            nanos & 0xffff_ffff_ffff,
            seq
        ));
        Self { path }
    }

    /// Allocates and creates a unique sandbox directory under [`test_temp_root()`].
    pub fn new(prefix: &str) -> Self {
        let s = Self::lazy(prefix);
        let _ = std::fs::create_dir_all(&s.path);
        s
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl std::ops::Deref for TestSandbox {
    type Target = Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<Path> for TestSandbox {
    fn as_ref(&self) -> &Path {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::ThemePreset;

    #[test]
    fn test_dockable_panel_prefs_defaults_and_portable_export() {
        let prefs = DockablePanelPrefs::default();
        assert_eq!(prefs.width, 420.0);
        assert_eq!(prefs.height, 380.0);
        assert!(!prefs.detached);
        assert!(!prefs.always_on_top);

        let mut settings = ShellSettings {
            custom_config_dir: Some(PathBuf::from("/tmp/local-only")),
            ..ShellSettings::default()
        };
        settings.dockable_panels.insert(
            "chan:quick_reply".to_string(),
            DockablePanelPrefs {
                width: 520.0,
                height: 440.0,
                detached: true,
                always_on_top: true,
                x: Some(120.0),
                y: Some(80.0),
                detached_x: Some(300.0),
                detached_y: Some(200.0),
            },
        );

        let exported = settings.for_portable_export();
        assert!(exported.custom_config_dir.is_none());
        assert_eq!(
            exported.dockable_panels.get("chan:quick_reply"),
            Some(&DockablePanelPrefs {
                width: 520.0,
                height: 440.0,
                detached: true,
                always_on_top: true,
                x: Some(120.0),
                y: Some(80.0),
                detached_x: Some(300.0),
                detached_y: Some(200.0),
            })
        );
    }

    #[test]
    fn test_resolve_plugin_theme_uses_override_or_global_fallback() {
        let mut settings = ShellSettings {
            theme: "tomorrow".to_string(),
            ..ShellSettings::default()
        };
        settings.plugin_themes.insert(
            "chan".to_string(),
            PluginThemeOverride::preset(ThemePreset::YotsubaB),
        );

        assert_eq!(
            settings.resolve_plugin_theme("chan"),
            ThemePreset::YotsubaB.colors()
        );
        assert_eq!(
            settings.resolve_plugin_theme("notes"),
            ThemePreset::Tomorrow.colors()
        );
    }

    #[test]
    fn test_format_shell_help_standalone_and_multi_plugin() {
        const CHAN_SUBS: &[PluginCliSubcommand] = &[
            PluginCliSubcommand {
                name: "download",
                args_synopsis: "<TARGET> [-d <DIR>]",
                summary: "Download a thread and all media into the local archive",
            },
            PluginCliSubcommand {
                name: "rescan",
                args_synopsis: "",
                summary: "Scan the local archive directory into archive.db",
            },
        ];

        let standalone_help =
            format_shell_help("rschan", "rschan - Imageboard Browser", true, &[("chan", CHAN_SUBS)]);
        assert!(standalone_help.contains("USAGE:"));
        assert!(standalone_help.contains("rschan [OPTIONS] [URL...]"));
        assert!(standalone_help.contains("rschan <SUBCOMMAND> [ARGS...]"));
        assert!(standalone_help.contains("-n, --new-window"));
        assert!(standalone_help.contains("--private-tab"));
        assert!(standalone_help.contains("-p, --private-window"));
        assert!(standalone_help.contains("--background, --bg"));
        assert!(standalone_help.contains("--profile-dir <DIR>"));
        assert!(standalone_help.contains("-h, --help"));
        assert!(standalone_help.contains("\nSUBCOMMANDS:\n"));
        assert!(!standalone_help.contains("PLUGIN SUBCOMMANDS:"));
        assert!(standalone_help.contains("rschan download <TARGET> [-d <DIR>]"));
        assert!(standalone_help.contains("rschan rescan"));

        let multi_help = format_shell_help(
            "bough",
            "Bough - Tree Style Tab Desktop Browser Shell",
            false,
            &[("chan", CHAN_SUBS), ("notes", &[])],
        );
        assert!(multi_help.contains("bough <PLUGIN_ID> <SUBCOMMAND> [ARGS...]"));
        assert!(multi_help.contains("\nPLUGIN SUBCOMMANDS:\n"));
        assert!(multi_help.contains("bough chan download <TARGET> [-d <DIR>]"));
        assert!(multi_help.contains("bough chan rescan"));

        let no_sub_help = format_shell_help("notes-app", "Notes App", true, &[("notes", &[])]);
        assert!(!no_sub_help.contains("SUBCOMMANDS:"));
    }

    #[test]
    fn test_image_scaling_mode_defaults_backwards_compat_and_bundle_roundtrip() {
        let def = ShellSettings::default();
        assert_eq!(def.image_scaling_mode, ImageScalingMode::TiledCpu);

        // Legacy shell.json without `image_scaling_mode` deserializes cleanly to TiledCpu
        let legacy: ShellSettings = serde_json::from_str(r#"{"theme":"tomorrow"}"#)
            .expect("deserialize legacy shell settings");
        assert_eq!(legacy.theme, "tomorrow");
        assert_eq!(legacy.image_scaling_mode, ImageScalingMode::TiledCpu);

        // Save/load to sandboxed disk and portable SettingsBundle export/import preserve DirectGpu
        let sandbox = TestSandbox::new("image_scaling_mode_prefs");
        let shell_path = sandbox.join("shell.json");
        let settings = ShellSettings {
            image_scaling_mode: ImageScalingMode::DirectGpu,
            custom_config_dir: Some(PathBuf::from("/tmp/local-machine-only")),
            ..ShellSettings::default()
        };
        settings.save_to(&shell_path).expect("save shell.json");
        let loaded = ShellSettings::load_from(&shell_path).expect("load shell.json");
        assert_eq!(loaded.image_scaling_mode, ImageScalingMode::DirectGpu);

        let portable = settings.for_portable_export();
        assert_eq!(portable.image_scaling_mode, ImageScalingMode::DirectGpu);
        assert!(portable.custom_config_dir.is_none());

        let bundle = SettingsBundle::new(portable, HashMap::new());
        let bundle_json = bundle.to_json_pretty().expect("serialize bundle");
        assert!(bundle_json.contains("\"direct_gpu\""));
        let imported = SettingsBundle::from_json_str(&bundle_json).expect("import bundle");
        assert_eq!(imported.shell.image_scaling_mode, ImageScalingMode::DirectGpu);
    }

    #[test]
    fn test_smooth_scrolling_defaults_disabled_backwards_compat_and_bundle_roundtrip() {
        let def = ShellSettings::default();
        assert!(!def.smooth_wheel_scrolling);
        assert!(!def.smooth_keyboard_scrolling);

        // Legacy shell.json without smooth scrolling fields deserializes safely as false
        let legacy: ShellSettings = serde_json::from_str(r#"{"theme":"dark"}"#)
            .expect("deserialize legacy shell settings");
        assert!(!legacy.smooth_wheel_scrolling);
        assert!(!legacy.smooth_keyboard_scrolling);

        // Save/load and portable SettingsBundle export/import preserve both flags
        let sandbox = TestSandbox::new("smooth_scrolling_prefs");
        let shell_path = sandbox.join("shell.json");
        let settings = ShellSettings {
            smooth_wheel_scrolling: true,
            smooth_keyboard_scrolling: true,
            ..ShellSettings::default()
        };
        settings.save_to(&shell_path).expect("save shell.json");
        let loaded = ShellSettings::load_from(&shell_path).expect("load shell.json");
        assert!(loaded.smooth_wheel_scrolling);
        assert!(loaded.smooth_keyboard_scrolling);

        let portable = settings.for_portable_export();
        assert!(portable.smooth_wheel_scrolling);
        assert!(portable.smooth_keyboard_scrolling);

        let bundle = SettingsBundle::new(portable, HashMap::new());
        let bundle_json = bundle.to_json_pretty().expect("serialize bundle");
        let imported = SettingsBundle::from_json_str(&bundle_json).expect("import bundle");
        assert!(imported.shell.smooth_wheel_scrolling);
        assert!(imported.shell.smooth_keyboard_scrolling);
    }
}
