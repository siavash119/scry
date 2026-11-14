use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use crate::model::api::endpoint::ChanSite;
use crate::model::archive_store::ArchiveStore;
use crate::model::command::{default_keybinds, CompiledKeybinds, KeybindChord};
use crate::model::cookie_store::CookieStore;
pub use crate::model::session::{
    CommentContent, ScreenshotFilenameConfig, ScreenshotPlan,
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
};
use crate::model::tab::TabTree;

/// Configures where rendered screenshots are saved on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotStorageMode {
    /// Save all screenshots into the dedicated hard path (`AppSettings::screenshots_directory`,
    /// defaulting to `{data_folder}/rschan/screenshots/`).
    #[default]
    HardPath,
    /// Save screenshots into a `screenshots/` folder relative to the source data:
    /// - Single thread: `{thread_folder}/screenshots/`
    /// - Mixed threads (container): `{archives_folder}/screenshots/`
    RelativeToData,
}

/// Configures how post cards are horizontally sized across streams (`Tight`, `Fixed`, or `Expand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostCardWidthMode {
    /// Shrink-to-fit post card width around its content up to `post_card_max_width`
    /// (or up to the available viewport width when `post_card_max_width <= 0.0`).
    #[default]
    Tight,
    /// Fixed pixel width (`post_card_max_width`), clamped to the available viewport width
    /// (when `post_card_max_width <= 0.0`, expands to fill the available stream width).
    Fixed,
    /// Stretch every post card across 100% of the available stream width (`Length::Fill`).
    Expand,
}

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
        Self {
            bg_base: "#101216".to_string(),
            bg_surface: "#171922".to_string(),
            bg_card: "#1f222e".to_string(),
            bg_card_alt: "#1a1c27".to_string(),
            bg_card_hover: "#272a39".to_string(),
            bg_input: "#13141c".to_string(),
            bg_input_alt: "#171923".to_string(),
            border_color: "#2b2f40".to_string(),
            border_subtle: "#212534".to_string(),
            accent: "#4c72d6".to_string(),
            accent_hover: "#5d83e7".to_string(),
            accent_green: "#5ea832".to_string(),
            accent_orange: "#df7b28".to_string(),
            danger: "#cf4343".to_string(),
            danger_hover: "#e05353".to_string(),
            text_primary: "#f0f2f5".to_string(),
            text_secondary: "#9aa1b5".to_string(),
            text_muted: "#676d82".to_string(),
            match_highlight: "#eaa526".to_string(),
        }
    }
}

impl CustomColors {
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
    #[serde(default)]
    pub post_card_width_mode: PostCardWidthMode,
    #[serde(default = "default_post_card_max_width")]
    pub post_card_max_width: f32,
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
    #[serde(default = "default_settings_window_width")]
    pub settings_window_width: f32,
    #[serde(default = "default_settings_window_height")]
    pub settings_window_height: f32,
    #[serde(default = "default_true")]
    pub screenshot_save_to_archive: bool,
    #[serde(default = "default_true")]
    pub screenshot_copy_to_clipboard: bool,
    #[serde(default = "default_screenshots_dir")]
    pub screenshots_directory: PathBuf,
    #[serde(default)]
    pub screenshot_storage_mode: ScreenshotStorageMode,
    #[serde(default)]
    pub screenshot_filename_config: ScreenshotFilenameConfig,
    #[serde(default)]
    pub config_path: Option<PathBuf>,
    #[serde(default)]
    pub session_path: Option<PathBuf>,
}

fn default_true() -> bool {
    true
}

fn default_screenshots_dir() -> PathBuf {
    dirs_screenshots_dir()
}

pub const DEFAULT_AUTO_UPDATE_INTERVAL_SECS: u64 = 30;
pub const MIN_AUTO_UPDATE_INTERVAL_SECS: u64 = 10;
pub const MAX_AUTO_UPDATE_INTERVAL_SECS: u64 = 3600;

pub const DEFAULT_OP_COMMENT_MAX_HEIGHT: f32 = 180.0;
pub const MIN_OP_COMMENT_MAX_HEIGHT: f32 = 60.0;
pub const MAX_OP_COMMENT_MAX_HEIGHT: f32 = 2000.0;

pub const DEFAULT_POST_CARD_MAX_WIDTH: f32 = 0.0;
pub const MIN_POST_CARD_MAX_WIDTH: f32 = 240.0;
pub const STEP_START_POST_CARD_MAX_WIDTH: f32 = 800.0;

pub const DEFAULT_POST_FONT_SCALE: f32 = 1.0;
pub const MIN_POST_FONT_SCALE: f32 = 0.6;
pub const MAX_POST_FONT_SCALE: f32 = 2.5;

fn default_auto_update_interval_secs() -> u64 {
    DEFAULT_AUTO_UPDATE_INTERVAL_SECS
}

fn default_post_font_scale() -> f32 {
    DEFAULT_POST_FONT_SCALE
}

fn default_op_comment_max_height() -> f32 {
    DEFAULT_OP_COMMENT_MAX_HEIGHT
}

fn default_post_card_max_width() -> f32 {
    DEFAULT_POST_CARD_MAX_WIDTH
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

fn default_settings_window_width() -> f32 {
    860.0
}

fn default_settings_window_height() -> f32 {
    640.0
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
            api_base_url: ChanSite::four_chan().api_base,
            theme: "dark".to_string(),
            custom_colors: None,
            auto_archive: true,
            auto_update_threads: true,
            auto_update_interval_secs: DEFAULT_AUTO_UPDATE_INTERVAL_SECS,
            post_font_scale: DEFAULT_POST_FONT_SCALE,
            op_comment_max_height: DEFAULT_OP_COMMENT_MAX_HEIGHT,
            post_card_width_mode: PostCardWidthMode::Tight,
            post_card_max_width: DEFAULT_POST_CARD_MAX_WIDTH,
            sidebar_width: 250.0,
            keybinds: default_keybinds(),
            post_filters: HashMap::new(),
            user_agent: default_user_agent(),
            default_post_name: String::new(),
            deletion_password: generate_default_password(),
            quick_reply_detached: false,
            quick_reply_width: default_quick_reply_width(),
            quick_reply_height: default_quick_reply_height(),
            settings_window_width: default_settings_window_width(),
            settings_window_height: default_settings_window_height(),
            screenshot_save_to_archive: true,
            screenshot_copy_to_clipboard: true,
            screenshots_directory: dirs_screenshots_dir(),
            screenshot_storage_mode: ScreenshotStorageMode::HardPath,
            screenshot_filename_config: ScreenshotFilenameConfig::default(),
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

    /// Clamps a post card max/fixed width (in pixels) to `>= 240.0` with no upper limit,
    /// or `0.0` (unlimited / viewport width) when `<= 0.0` or non-finite.
    pub fn clamp_post_card_max_width(px: f32) -> f32 {
        if !px.is_finite() || px <= 0.0 {
            0.0
        } else {
            px.max(MIN_POST_CARD_MAX_WIDTH)
        }
    }

    /// Returns the effective post card max/fixed width in pixels (`0.0` if unlimited/expand, or `>= 240.0` with no upper cap).
    pub fn effective_post_card_max_width(&self) -> f32 {
        Self::clamp_post_card_max_width(self.post_card_max_width)
    }

    /// Steps `post_font_scale` by `delta` (e.g. `0.1` or `-0.1`), clamping to `[0.6, 2.5]` at 0.1 increments.
    pub fn step_font_scale(&mut self, delta: f32) {
        let next = (self.post_font_scale + delta).clamp(MIN_POST_FONT_SCALE, MAX_POST_FONT_SCALE);
        self.post_font_scale = (next * 10.0).round() / 10.0;
    }

    /// Resets `post_font_scale` to `1.0`.
    pub fn reset_font_scale(&mut self) {
        self.post_font_scale = DEFAULT_POST_FONT_SCALE;
    }

    /// Compiles configured keybindings into a [`CompiledKeybinds`] lookup table.
    pub fn compile_keybinds(&self) -> CompiledKeybinds {
        CompiledKeybinds::compile(&self.keybinds)
    }
}

/// Active category tab within the six-section [`SettingsModal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SettingsTab {
    #[default]
    General,
    Auth,
    Storage,
    Theme,
    Keybinds,
    Filters,
}

impl SettingsTab {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Auth,
        Self::Storage,
        Self::Theme,
        Self::Keybinds,
        Self::Filters,
    ];

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "⚙ General",
            Self::Auth => "🔐 Auth & Posting",
            Self::Storage => "💾 Storage",
            Self::Theme => "🎨 Theme",
            Self::Keybinds => "⌨ Keybinds",
            Self::Filters => "🔍 Filters",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General Preferences & Screenshots",
            Self::Auth => "Authentication, Cookies & Posting Defaults",
            Self::Storage => "Local Storage & Configuration Paths",
            Self::Theme => "Theme Presets & Custom Palette",
            Self::Keybinds => "Keyboard Shortcuts",
            Self::Filters => "Post Filters (4chan X Compatible)",
        }
    }
}

/// Pure domain state machine for the six-category `SettingsModal`, generic over the comment/filter
/// editor buffer `C` (`()` in headless tests, `iced::widget::text_editor::Content` in GUI).
#[derive(Debug, Clone)]
pub struct SettingsModalState<C = ()> {
    pub is_open: bool,
    pub active_tab: SettingsTab,
    pub active_filter_category: String,
    pub storage_input: String,
    pub screenshots_input: String,
    pub config_input: String,
    pub session_input: String,
    pub status_message: Option<String>,
    pub status_message_tab: Option<SettingsTab>,
    pub keybind_search_input: String,
    pub keybind_inputs: HashMap<String, String>,
    pub filter_inputs: HashMap<String, C>,
    pub default_editor_content: C,
    pub pass_token_input: String,
    pub pass_pin_input: String,
    pub raw_cookie_input: String,
    pub user_agent_input: String,
    pub default_name_input: String,
    pub deletion_password_input: String,
    pub auto_update_interval_input: String,
    pub op_comment_max_height_input: String,
    pub post_card_max_width_input: String,
    pub screenshot_thread_template_input: String,
    pub screenshot_container_template_input: String,
    pub screenshot_target_single_input: String,
    pub screenshot_target_selected_input: String,
    pub screenshot_target_full_input: String,
    pub is_authenticating_pass: bool,
    pub active_cookie_names: Vec<String>,
    pub has_active_pass: bool,
    pub has_posting_cookie: bool,
    pub has_captcha_ticket: bool,
}

impl<C: CommentContent> Default for SettingsModalState<C> {
    fn default() -> Self {
        Self::new(&AppSettings::default())
    }
}

impl<C: CommentContent> SettingsModalState<C> {
    pub fn new(settings: &AppSettings) -> Self {
        let storage_input = settings.storage_directory.to_string_lossy().to_string();
        let screenshots_input = settings.screenshots_directory.to_string_lossy().to_string();
        let config_input = settings
            .config_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| AppSettings::settings_file_path().to_string_lossy().to_string());
        let session_input = settings
            .session_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        let mut filter_inputs = HashMap::new();
        for (cat, text) in &settings.post_filters {
            filter_inputs.insert(cat.clone(), C::from_plain_text(text));
        }

        Self {
            is_open: false,
            active_tab: SettingsTab::General,
            active_filter_category: "comment".to_string(),
            storage_input,
            screenshots_input,
            config_input,
            session_input,
            status_message: None,
            status_message_tab: None,
            keybind_search_input: String::new(),
            keybind_inputs: HashMap::new(),
            filter_inputs,
            default_editor_content: C::from_plain_text(""),
            pass_token_input: String::new(),
            pass_pin_input: String::new(),
            raw_cookie_input: String::new(),
            user_agent_input: settings.user_agent.clone(),
            default_name_input: settings.default_post_name.clone(),
            deletion_password_input: settings.deletion_password.clone(),
            auto_update_interval_input: settings.effective_auto_update_interval_secs().to_string(),
            op_comment_max_height_input: (settings.effective_op_comment_max_height().round() as u32)
                .to_string(),
            post_card_max_width_input: (settings.effective_post_card_max_width().round() as u32)
                .to_string(),
            screenshot_thread_template_input: settings
                .screenshot_filename_config
                .effective_thread_template()
                .to_string(),
            screenshot_container_template_input: settings
                .screenshot_filename_config
                .effective_container_template()
                .to_string(),
            screenshot_target_single_input: settings
                .screenshot_filename_config
                .effective_target_single_post()
                .to_string(),
            screenshot_target_selected_input: settings
                .screenshot_filename_config
                .effective_target_selected_posts()
                .to_string(),
            screenshot_target_full_input: settings
                .screenshot_filename_config
                .effective_target_full_stream()
                .to_string(),
            is_authenticating_pass: false,
            active_cookie_names: Vec::new(),
            has_active_pass: false,
            has_posting_cookie: false,
            has_captcha_ticket: false,
        }
    }

    pub fn sync_cookies(&mut self, cookie_store: &CookieStore) {
        self.active_cookie_names = cookie_store.cookie_names();
        self.has_active_pass = cookie_store.has_active_pass();
        self.has_posting_cookie = cookie_store.has_posting_cookie();
        self.has_captcha_ticket = cookie_store
            .captcha_ticket
            .as_ref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);
    }

    pub fn sync_screenshot_filename_inputs(&mut self, settings: &AppSettings) {
        self.screenshot_thread_template_input = settings
            .screenshot_filename_config
            .effective_thread_template()
            .to_string();
        self.screenshot_container_template_input = settings
            .screenshot_filename_config
            .effective_container_template()
            .to_string();
        self.screenshot_target_single_input = settings
            .screenshot_filename_config
            .effective_target_single_post()
            .to_string();
        self.screenshot_target_selected_input = settings
            .screenshot_filename_config
            .effective_target_selected_posts()
            .to_string();
        self.screenshot_target_full_input = settings
            .screenshot_filename_config
            .effective_target_full_stream()
            .to_string();
    }

    /// Opens the settings modal and synchronizes all transient text/editor buffers from `settings`.
    pub fn open(&mut self, settings: &AppSettings) {
        self.is_open = true;
        self.storage_input = settings.storage_directory.to_string_lossy().to_string();
        self.screenshots_input = settings.screenshots_directory.to_string_lossy().to_string();
        self.config_input = settings
            .config_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| AppSettings::settings_file_path().to_string_lossy().to_string());
        self.session_input = settings
            .session_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| TabTree::session_file_path().to_string_lossy().to_string());
        self.user_agent_input = settings.user_agent.clone();
        self.default_name_input = settings.default_post_name.clone();
        self.deletion_password_input = settings.deletion_password.clone();
        self.auto_update_interval_input = settings.effective_auto_update_interval_secs().to_string();
        self.op_comment_max_height_input =
            (settings.effective_op_comment_max_height().round() as u32).to_string();
        self.post_card_max_width_input =
            (settings.effective_post_card_max_width().round() as u32).to_string();
        self.sync_screenshot_filename_inputs(settings);
        self.clear_status();
        self.sync_keybind_inputs(settings);
        self.filter_inputs.clear();
        for (cat, text) in &settings.post_filters {
            self.filter_inputs
                .insert(cat.clone(), C::from_plain_text(text));
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.clear_status();
    }

    pub fn select_tab(&mut self, tab: SettingsTab) {
        if self.active_tab != tab {
            self.clear_status();
        }
        self.active_tab = tab;
    }

    pub fn set_status(&mut self, tab: SettingsTab, message: impl Into<String>) {
        self.status_message = Some(message.into());
        self.status_message_tab = Some(tab);
    }

    pub fn clear_status(&mut self) {
        self.status_message = None;
        self.status_message_tab = None;
    }

    pub fn status_for_tab(&self, tab: SettingsTab) -> Option<&str> {
        if self.status_message_tab == Some(tab) {
            self.status_message.as_deref()
        } else {
            None
        }
    }

    pub fn sync_keybind_inputs(&mut self, settings: &AppSettings) {
        self.keybind_inputs.clear();
        for (action, chords) in &settings.keybinds {
            self.keybind_inputs.insert(action.clone(), chords.join(", "));
        }
    }

    /// Steps `settings.auto_update_interval_secs` by `delta` seconds (e.g. `+5` or `-5`),
    /// clamping to `[10, 3600]` and syncing `self.auto_update_interval_input`.
    pub fn step_auto_update_interval(&mut self, settings: &mut AppSettings, delta: i64) {
        let cur = settings.effective_auto_update_interval_secs();
        let raw = if delta >= 0 {
            cur.saturating_add(delta as u64)
        } else {
            cur.saturating_sub(delta.unsigned_abs())
        };
        let next = AppSettings::clamp_auto_update_interval_secs(raw);
        settings.auto_update_interval_secs = next;
        self.auto_update_interval_input = next.to_string();
    }

    /// Resets `settings.auto_update_interval_secs` to `DEFAULT_AUTO_UPDATE_INTERVAL_SECS` (`30`)
    /// and syncs `self.auto_update_interval_input`.
    pub fn reset_auto_update_interval(&mut self, settings: &mut AppSettings) {
        let next = DEFAULT_AUTO_UPDATE_INTERVAL_SECS;
        settings.auto_update_interval_secs = next;
        self.auto_update_interval_input = next.to_string();
    }

    /// Parses `self.auto_update_interval_input` and updates `settings.auto_update_interval_secs`
    /// if valid, returning `true` when `settings` was updated.
    pub fn apply_auto_update_interval_input(&mut self, settings: &mut AppSettings) -> bool {
        if let Ok(parsed) = self.auto_update_interval_input.trim().parse::<u64>() {
            settings.auto_update_interval_secs =
                AppSettings::clamp_auto_update_interval_secs(parsed);
            true
        } else {
            false
        }
    }

    /// Steps `settings.op_comment_max_height` by `delta` pixels (e.g. `+20.0` or `-20.0`),
    /// clamping to `[60.0, 2000.0]` and syncing `self.op_comment_max_height_input`.
    pub fn step_op_comment_max_height(&mut self, settings: &mut AppSettings, delta: f32) {
        let cur = settings.effective_op_comment_max_height();
        let next = if delta > 0.0 {
            if cur <= 0.0 {
                DEFAULT_OP_COMMENT_MAX_HEIGHT
            } else {
                AppSettings::clamp_op_comment_max_height(cur + delta)
            }
        } else if cur <= MIN_OP_COMMENT_MAX_HEIGHT {
            MIN_OP_COMMENT_MAX_HEIGHT
        } else {
            AppSettings::clamp_op_comment_max_height(cur + delta)
        };
        settings.op_comment_max_height = next;
        self.op_comment_max_height_input = (next.round() as u32).to_string();
    }

    /// Resets `settings.op_comment_max_height` to `DEFAULT_OP_COMMENT_MAX_HEIGHT` (`180.0`)
    /// and syncs `self.op_comment_max_height_input`.
    pub fn reset_op_comment_max_height(&mut self, settings: &mut AppSettings) {
        let next = DEFAULT_OP_COMMENT_MAX_HEIGHT;
        settings.op_comment_max_height = next;
        self.op_comment_max_height_input = (next.round() as u32).to_string();
    }

    /// Parses `self.op_comment_max_height_input` and updates `settings.op_comment_max_height`
    /// if valid, returning `true` when `settings` was updated.
    pub fn apply_op_comment_max_height_input(&mut self, settings: &mut AppSettings) -> bool {
        if let Ok(parsed) = self.op_comment_max_height_input.trim().parse::<f32>() {
            settings.op_comment_max_height = AppSettings::clamp_op_comment_max_height(parsed);
            true
        } else {
            false
        }
    }

    /// Steps `settings.post_card_max_width` by `delta` pixels (e.g. `+40.0` or `-40.0`),
    /// clamping to `>= 240.0` (with no upper limit) and syncing `self.post_card_max_width_input`.
    pub fn step_post_card_max_width(&mut self, settings: &mut AppSettings, delta: f32) {
        let cur = settings.effective_post_card_max_width();
        let next = if delta > 0.0 {
            if cur <= 0.0 {
                STEP_START_POST_CARD_MAX_WIDTH
            } else {
                AppSettings::clamp_post_card_max_width(cur + delta)
            }
        } else if cur <= 0.0 {
            0.0
        } else if cur <= MIN_POST_CARD_MAX_WIDTH {
            MIN_POST_CARD_MAX_WIDTH
        } else {
            AppSettings::clamp_post_card_max_width(cur + delta)
        };
        settings.post_card_max_width = next;
        self.post_card_max_width_input = (next.round() as u32).to_string();
    }

    /// Resets `settings.post_card_max_width` to `DEFAULT_POST_CARD_MAX_WIDTH` (`0.0`)
    /// and syncs `self.post_card_max_width_input`.
    pub fn reset_post_card_max_width(&mut self, settings: &mut AppSettings) {
        let next = DEFAULT_POST_CARD_MAX_WIDTH;
        settings.post_card_max_width = next;
        self.post_card_max_width_input = (next.round() as u32).to_string();
    }

    /// Sets `settings.post_card_max_width` to `0.0` (unlimited / viewport width)
    /// and syncs `self.post_card_max_width_input`.
    pub fn set_zero_post_card_max_width(&mut self, settings: &mut AppSettings) {
        settings.post_card_max_width = 0.0;
        self.post_card_max_width_input = "0".to_string();
    }

    /// Parses `self.post_card_max_width_input` and updates `settings.post_card_max_width`
    /// if valid, returning `true` when `settings` was updated.
    pub fn apply_post_card_max_width_input(&mut self, settings: &mut AppSettings) -> bool {
        if let Ok(parsed) = self.post_card_max_width_input.trim().parse::<f32>() {
            settings.post_card_max_width = AppSettings::clamp_post_card_max_width(parsed);
            true
        } else {
            false
        }
    }

    /// Applies the staged `storage_input` directory path to `settings.storage_directory`.
    pub fn apply_storage_path(&mut self, settings: &mut AppSettings) -> Option<PathBuf> {
        let trimmed = self.storage_input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let new_dir = PathBuf::from(trimmed);
        let _ = std::fs::create_dir_all(&new_dir);
        settings.storage_directory = new_dir.clone();
        self.set_status(
            SettingsTab::Storage,
            format!("✓ Saved & Active: {}", new_dir.display()),
        );
        Some(new_dir)
    }

    /// Resets `settings.storage_directory` and `self.storage_input` to the default archive path.
    pub fn reset_storage_path(&mut self, settings: &mut AppSettings) -> PathBuf {
        let default_dir = AppSettings::default_storage_dir();
        self.storage_input = default_dir.to_string_lossy().to_string();
        let _ = std::fs::create_dir_all(&default_dir);
        settings.storage_directory = default_dir.clone();
        self.set_status(
            SettingsTab::Storage,
            format!("✓ Reset to Default: {}", default_dir.display()),
        );
        default_dir
    }

    /// Applies the staged `screenshots_input` directory path to `settings.screenshots_directory`.
    pub fn apply_screenshots_path(&mut self, settings: &mut AppSettings) -> Option<PathBuf> {
        let trimmed = self.screenshots_input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let new_dir = PathBuf::from(trimmed);
        let _ = std::fs::create_dir_all(&new_dir);
        settings.screenshots_directory = new_dir.clone();
        let target_tab = self.active_tab;
        self.set_status(
            target_tab,
            format!("✓ Screenshots Path Saved: {}", new_dir.display()),
        );
        Some(new_dir)
    }

    /// Resets `settings.screenshots_directory` and `self.screenshots_input` to the default screenshots path.
    pub fn reset_screenshots_path(&mut self, settings: &mut AppSettings) -> PathBuf {
        let default_dir = AppSettings::default_screenshots_dir();
        self.screenshots_input = default_dir.to_string_lossy().to_string();
        let _ = std::fs::create_dir_all(&default_dir);
        settings.screenshots_directory = default_dir.clone();
        let target_tab = self.active_tab;
        self.set_status(
            target_tab,
            format!(
                "✓ Screenshots Path Reset to Default: {}",
                default_dir.display()
            ),
        );
        default_dir
    }

    /// Applies the staged `config_input` file path to `settings.config_path`.
    pub fn apply_config_path(&mut self, settings: &mut AppSettings) -> Option<PathBuf> {
        let trimmed = self.config_input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let new_path = PathBuf::from(trimmed);
        if let Some(parent) = new_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = settings.save_to(&new_path);
        settings.config_path = Some(new_path.clone());
        self.set_status(
            SettingsTab::Storage,
            format!("✓ Config Path Saved: {}", new_path.display()),
        );
        Some(new_path)
    }

    /// Resets `settings.config_path` to `None` (default `settings.json` location).
    pub fn reset_config_path(&mut self, settings: &mut AppSettings) -> PathBuf {
        let default_path = AppSettings::default_settings_file_path();
        self.config_input = default_path.to_string_lossy().to_string();
        settings.config_path = None;
        self.set_status(
            SettingsTab::Storage,
            format!("✓ Config Path Reset to Default: {}", default_path.display()),
        );
        default_path
    }

    /// Applies the staged `session_input` file path to `settings.session_path`.
    pub fn apply_session_path(&mut self, settings: &mut AppSettings) -> Option<PathBuf> {
        let trimmed = self.session_input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let new_path = PathBuf::from(trimmed);
        if let Some(parent) = new_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        settings.session_path = Some(new_path.clone());
        self.set_status(
            SettingsTab::Storage,
            format!("✓ Session Path Saved: {}", new_path.display()),
        );
        Some(new_path)
    }

    /// Resets `settings.session_path` to `None` (default `tab_tree_session.json` location).
    pub fn reset_session_path(&mut self, settings: &mut AppSettings) -> PathBuf {
        let default_path = TabTree::default_session_file_path();
        self.session_input = default_path.to_string_lossy().to_string();
        settings.session_path = None;
        self.set_status(
            SettingsTab::Storage,
            format!(
                "✓ Session Path Reset to Default: {}",
                default_path.display()
            ),
        );
        default_path
    }

    /// Builds a normalized [`ScreenshotFilenameConfig`] from the current staged template inputs.
    pub fn staged_screenshot_filename_config(&self) -> ScreenshotFilenameConfig {
        let mut cfg = ScreenshotFilenameConfig {
            thread_template: self.screenshot_thread_template_input.clone(),
            container_template: self.screenshot_container_template_input.clone(),
            target_single_post: self.screenshot_target_single_input.clone(),
            target_selected_posts: self.screenshot_target_selected_input.clone(),
            target_full_stream: self.screenshot_target_full_input.clone(),
        };
        cfg.normalize();
        cfg
    }

    /// Returns `true` if any of the staged screenshot filename template inputs differ from `settings.screenshot_filename_config`.
    pub fn is_screenshot_filename_config_dirty(&self, settings: &AppSettings) -> bool {
        let active = &settings.screenshot_filename_config;
        self.screenshot_thread_template_input.trim() != active.effective_thread_template()
            || self.screenshot_container_template_input.trim()
                != active.effective_container_template()
            || self.screenshot_target_single_input.trim() != active.effective_target_single_post()
            || self.screenshot_target_selected_input.trim()
                != active.effective_target_selected_posts()
            || self.screenshot_target_full_input.trim() != active.effective_target_full_stream()
    }

    /// Commits the staged screenshot filename templates into `settings.screenshot_filename_config`
    /// and synchronizes the input buffers.
    pub fn apply_screenshot_filename_config(
        &mut self,
        settings: &mut AppSettings,
    ) -> ScreenshotFilenameConfig {
        let cfg = self.staged_screenshot_filename_config();
        settings.screenshot_filename_config = cfg.clone();
        self.sync_screenshot_filename_inputs(settings);
        let target_tab = self.active_tab;
        self.set_status(
            target_tab,
            "✓ Screenshot filename templates saved",
        );
        cfg
    }

    /// Resets `settings.screenshot_filename_config` and all 5 template input buffers to defaults.
    pub fn reset_screenshot_filename_config(
        &mut self,
        settings: &mut AppSettings,
    ) -> ScreenshotFilenameConfig {
        let cfg = ScreenshotFilenameConfig::default();
        settings.screenshot_filename_config = cfg.clone();
        self.sync_screenshot_filename_inputs(settings);
        let target_tab = self.active_tab;
        self.set_status(
            target_tab,
            "✓ Screenshot filename templates reset to defaults",
        );
        cfg
    }

    /// Commits all staged path and posting-default inputs into `settings`.
    pub fn save_all_staged(&mut self, settings: &mut AppSettings) {
        let _ = self.apply_storage_path(settings);
        let _ = self.apply_screenshots_path(settings);
        let _ = self.apply_config_path(settings);
        let _ = self.apply_session_path(settings);
        let _ = self.apply_screenshot_filename_config(settings);
        self.save_posting_defaults(settings);
    }

    /// Updates `settings.screenshot_storage_mode` and records a status message on the active tab.
    pub fn select_screenshot_storage_mode(
        &mut self,
        settings: &mut AppSettings,
        mode: ScreenshotStorageMode,
    ) {
        settings.screenshot_storage_mode = mode;
        let target_tab = self.active_tab;
        self.set_status(
            target_tab,
            match mode {
                ScreenshotStorageMode::HardPath => format!(
                    "✓ Screenshot location set to Hard Path: {}",
                    settings.screenshots_directory.display()
                ),
                ScreenshotStorageMode::RelativeToData => format!(
                    "✓ Screenshot location set to Relative to Data ({}/screenshots/ & {{thread}}/screenshots/)",
                    settings.storage_directory.display()
                ),
            },
        );
    }

    /// Updates `action`'s keybinds from a comma-separated string, stripping conflicts from other actions.
    pub fn update_action_keybinds(
        &mut self,
        settings: &mut AppSettings,
        action: &str,
        keys_str: &str,
    ) {
        self.keybind_inputs
            .insert(action.to_string(), keys_str.to_string());
        settings.update_action_keybinds(action, keys_str);
    }

    /// Adds or records a single `chord` onto `action`, stripping conflicting chords from other actions.
    pub fn apply_keybind_chord(
        &mut self,
        settings: &mut AppSettings,
        action: &str,
        chord: &str,
    ) {
        let trimmed = chord.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut chords = settings
            .keybinds
            .get(action)
            .cloned()
            .unwrap_or_default();
        let target_parsed = KeybindChord::parse(trimmed);
        if !chords
            .iter()
            .any(|c| KeybindChord::parse(c) == target_parsed)
        {
            chords.push(trimmed.to_string());
        }
        let joined = chords.join(", ");
        settings.update_action_keybinds(action, &joined);
        self.sync_keybind_inputs(settings);
    }

    /// Removes a single `chord` from `action`'s configured keybindings.
    pub fn remove_keybind_chord(
        &mut self,
        settings: &mut AppSettings,
        action: &str,
        chord: &str,
    ) {
        let target_parsed = KeybindChord::parse(chord);
        if let Some(chords) = settings.keybinds.get_mut(action) {
            chords.retain(|c| {
                c.trim() != chord.trim()
                    && (target_parsed.is_none() || KeybindChord::parse(c) != target_parsed)
            });
        }
        self.sync_keybind_inputs(settings);
    }

    /// Resets a single `action`'s keybindings to `default_keybinds()` and strips conflicts.
    pub fn reset_keybind_action(&mut self, settings: &mut AppSettings, action: &str) {
        let defaults = default_keybinds();
        let default_chords_str = defaults
            .get(action)
            .map(|v| v.join(", "))
            .unwrap_or_default();
        settings.update_action_keybinds(action, &default_chords_str);
        self.sync_keybind_inputs(settings);
        self.set_status(
            SettingsTab::Keybinds,
            format!("✓ Reset '{}' to default", action),
        );
    }

    /// Resets all keybindings to `default_keybinds()`.
    pub fn reset_all_keybinds(&mut self, settings: &mut AppSettings) {
        settings.keybinds = default_keybinds();
        self.sync_keybind_inputs(settings);
        self.set_status(
            SettingsTab::Keybinds,
            "✓ Keybindings reset to defaults",
        );
    }

    /// Updates a filter category's text in both `self.filter_inputs` and `settings.post_filters`.
    pub fn update_post_filter(
        &mut self,
        settings: &mut AppSettings,
        category: String,
        filter_text: String,
    ) {
        self.filter_inputs
            .insert(category.clone(), C::from_plain_text(&filter_text));
        settings.post_filters.insert(category, filter_text);
    }

    /// Clears all filter rules for `category` and sets a status message on `SettingsTab::Filters`.
    pub fn clear_filter_category(&mut self, settings: &mut AppSettings, category: &str) {
        self.filter_inputs
            .insert(category.to_string(), C::from_plain_text(""));
        settings.post_filters.remove(category);
        self.set_status(
            SettingsTab::Filters,
            format!("✓ Cleared filter rules for '{}'", category),
        );
    }

    /// Imports cookies/headers from `self.raw_cookie_input` into `cookie_store` and syncs any
    /// extracted `User-Agent` into `settings`. Returns `true` if `settings.user_agent` was modified.
    pub fn apply_imported_cookies(
        &mut self,
        settings: &mut AppSettings,
        cookie_store: &mut CookieStore,
    ) -> bool {
        let (count, extracted_ua) =
            cookie_store.import_headers_or_cookies(&self.raw_cookie_input);
        self.sync_cookies(cookie_store);
        self.raw_cookie_input.clear();
        if let Some(ua) = extracted_ua {
            settings.user_agent = ua.clone();
            self.user_agent_input = ua;
            self.set_status(
                SettingsTab::Auth,
                format!(
                    "✓ Imported {} cookie(s) & updated matching User-Agent",
                    count
                ),
            );
            true
        } else {
            self.set_status(
                SettingsTab::Auth,
                format!("✓ Imported {} cookie(s) into cookies.json", count),
            );
            false
        }
    }

    /// Inserts or updates a single cookie in `cookie_store` and refreshes cookie status badges.
    pub fn add_or_update_cookie(
        &mut self,
        cookie_store: &mut CookieStore,
        name: &str,
        value: &str,
    ) {
        cookie_store.set(name, value);
        self.sync_cookies(cookie_store);
    }

    /// Removes a single cookie by name from `cookie_store` and refreshes cookie status badges.
    pub fn remove_cookie(&mut self, cookie_store: &mut CookieStore, name: &str) {
        cookie_store.cookies.remove(name.trim());
        self.sync_cookies(cookie_store);
    }

    /// Clears all cookies from `cookie_store` and updates status on `SettingsTab::Auth`.
    pub fn clear_all_cookies(&mut self, cookie_store: &mut CookieStore) {
        cookie_store.clear();
        self.sync_cookies(cookie_store);
        self.set_status(SettingsTab::Auth, "✓ Cleared all stored cookies");
    }

    /// Applies the outcome of a 4chan Pass authentication attempt to `cookie_store` and `self`.
    /// Returns `true` if `cookie_store` was updated and should be saved.
    pub fn apply_pass_auth_outcome(
        &mut self,
        cookie_store: &mut CookieStore,
        result: Result<crate::model::api::PassAuthOutcome, String>,
    ) -> bool {
        self.is_authenticating_pass = false;
        match result {
            Ok(outcome) => {
                cookie_store.ingest_set_cookie_headers(&outcome.set_cookies);
                cookie_store.set("pass_enabled", "1");
                self.sync_cookies(cookie_store);
                self.pass_pin_input.clear();
                self.set_status(SettingsTab::Auth, format!("✓ {}", outcome.message));
                true
            }
            Err(err) => {
                self.set_status(SettingsTab::Auth, format!("Pass login failed: {}", err));
                false
            }
        }
    }

    /// Updates `self.user_agent_input` and (if non-empty) `settings.user_agent`.
    pub fn update_user_agent(&mut self, settings: &mut AppSettings, val: String) -> bool {
        self.user_agent_input = val.clone();
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            settings.user_agent = trimmed.to_string();
            true
        } else {
            false
        }
    }

    /// Updates `self.default_name_input` and `settings.default_post_name`.
    pub fn update_default_name(&mut self, settings: &mut AppSettings, val: String) {
        self.default_name_input = val.clone();
        settings.default_post_name = val.trim().to_string();
    }

    /// Updates `self.deletion_password_input` and `settings.deletion_password`.
    pub fn update_deletion_password(&mut self, settings: &mut AppSettings, val: String) {
        self.deletion_password_input = val.clone();
        settings.deletion_password = val.trim().to_string();
    }

    /// Commits posting defaults (`user_agent`, `default_post_name`, `deletion_password`) and sets status.
    pub fn save_posting_defaults(&mut self, settings: &mut AppSettings) {
        let ua = self.user_agent_input.trim().to_string();
        if !ua.is_empty() {
            settings.user_agent = ua;
        }
        settings.default_post_name = self.default_name_input.trim().to_string();
        settings.deletion_password = self.deletion_password_input.trim().to_string();
        self.set_status(
            SettingsTab::Auth,
            "✓ Saved posting defaults & User-Agent",
        );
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
    let root = std::env::temp_dir().join("rschan-tests");
    let _ = std::fs::create_dir_all(&root);
    root
}

/// Process-scoped default fallback directory under `test_temp_root()` for unconfigured test runs.
pub fn test_process_temp_dir() -> PathBuf {
    test_temp_root()
        .join(format!("pid_{}", std::process::id()))
        .join("rschan")
}

/// Removes the current test process's fallback directory under `test_temp_root()`.
pub fn cleanup_test_temp_root() {
    let pid_root = test_temp_root().join(format!("pid_{}", std::process::id()));
    if pid_root.exists() {
        let _ = std::fs::remove_dir_all(&pid_root);
    }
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
            "navigate_next_you_reply",
            "navigate_prev_you_reply",
            "jump_to_new_posts",
            "toggle_selected_only",
            "toggle_post_selection",
            "screenshot_selected_posts",
            "screenshot_thread",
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
        if settings.screenshots_directory.as_os_str().is_empty() {
            settings.screenshots_directory = Self::default_screenshots_dir();
        }
        settings.screenshot_filename_config.normalize();
        Some(settings)
    }

    /// Loads application settings from the default settings file path, falling back to defaults if not found.
    pub fn load_or_default() -> Self {
        let path = Self::settings_file_path();
        Self::load_from(&path).unwrap_or_default()
    }

    /// Returns the default storage directory: `dirs::data_dir()/rschan/archives/`.
    pub fn default_storage_dir() -> PathBuf {
        dirs_storage_dir()
    }

    /// Returns the default dedicated screenshots directory: `dirs::data_dir()/rschan/screenshots/`.
    pub fn default_screenshots_dir() -> PathBuf {
        dirs_screenshots_dir()
    }

    /// Resolves the canonical destination path for saving a [`ScreenshotPlan`] according to
    /// `self.screenshot_storage_mode`:
    /// - [`ScreenshotStorageMode::HardPath`] — `{screenshots_directory}/{filename}`
    /// - [`ScreenshotStorageMode::RelativeToData`] —
    ///   - Single thread: `{thread_folder}/screenshots/{filename}`
    ///   - Mixed threads (container): `{archives_folder}/screenshots/{filename}`
    pub fn resolve_screenshot_output_path(
        &self,
        plan: &ScreenshotPlan,
        fallback_op_time: u64,
    ) -> PathBuf {
        match self.screenshot_storage_mode {
            ScreenshotStorageMode::HardPath => self.screenshots_directory.join(&plan.filename),
            ScreenshotStorageMode::RelativeToData => {
                let store = ArchiveStore::new(&self.storage_directory);
                if let Some((ref board_code, thread_no)) = plan.single_thread {
                    store
                        .resolve_thread_screenshots_dir(board_code, fallback_op_time, thread_no)
                        .join(&plan.filename)
                } else {
                    store.screenshots_dir().join(&plan.filename)
                }
            }
        }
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

fn dirs_screenshots_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("RSCHAN_SCREENSHOTS_PATH")
        .or_else(|_| std::env::var("RSCHAN_SCREENSHOT_PATH"))
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom);
    }
    if is_test_env() && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err() {
        return test_process_temp_dir().join("screenshots");
    }
    if let Some(data) = dirs::data_dir() {
        data.join("rschan").join("screenshots")
    } else if let Some(home) = dirs::home_dir() {
        home.join(".local").join("share").join("rschan").join("screenshots")
    } else {
        PathBuf::from("rschan").join("screenshots")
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

    #[test]
    fn test_screenshot_storage_mode_and_output_path_resolution() {
        use crate::model::session::ThreadViewMode;

        let sandbox = TestSandbox::new("screenshot_settings");
        let archives_dir = sandbox.join("archives");
        let hard_screenshots_dir = sandbox.join("screenshots");

        let default_shots = AppSettings::default_screenshots_dir();
        assert!(default_shots.ends_with(std::path::Path::new("rschan").join("screenshots")));

        let mut settings = AppSettings {
            storage_directory: archives_dir.clone(),
            screenshots_directory: hard_screenshots_dir.clone(),
            ..Default::default()
        };
        assert_eq!(settings.screenshot_storage_mode, ScreenshotStorageMode::HardPath);

        let single_plan = ScreenshotPlan {
            post_nos: vec![100, 101],
            single_thread: Some(("g".to_string(), 100)),
            filename: "g_100_all.png".to_string(),
            view_mode: ThreadViewMode::All,
        };
        let mixed_plan = ScreenshotPlan {
            post_nos: vec![100, 200],
            single_thread: None,
            filename: "container_tech_all.png".to_string(),
            view_mode: ThreadViewMode::All,
        };

        // 1. Default HardPath mode: both single-thread and mixed-thread save to screenshots_directory
        assert_eq!(
            settings.resolve_screenshot_output_path(&single_plan, 1700000000),
            hard_screenshots_dir.join("g_100_all.png")
        );
        assert_eq!(
            settings.resolve_screenshot_output_path(&mixed_plan, 1700000000),
            hard_screenshots_dir.join("container_tech_all.png")
        );

        // 2. RelativeToData mode: single-thread -> {thread_folder}/screenshots/, mixed -> {archives_folder}/screenshots/
        settings.screenshot_storage_mode = ScreenshotStorageMode::RelativeToData;
        let store = ArchiveStore::new(&archives_dir);
        let expected_thread_shot = store
            .thread_screenshots_dir("g", 1700000000, 100)
            .join("g_100_all.png");
        assert_eq!(
            settings.resolve_screenshot_output_path(&single_plan, 1700000000),
            expected_thread_shot
        );
        assert!(expected_thread_shot.ends_with("g/2023-11/100/screenshots/g_100_all.png"));

        let expected_mixed_shot = store.screenshots_dir().join("container_tech_all.png");
        assert_eq!(
            settings.resolve_screenshot_output_path(&mixed_plan, 1700000000),
            expected_mixed_shot
        );
        assert_eq!(
            expected_mixed_shot,
            archives_dir.join("screenshots").join("container_tech_all.png")
        );
    }

    #[test]
    fn test_settings_modal_state_domain_transitions_without_iced_app() {
        let sandbox = TestSandbox::new("domain_settings_modal");
        let mut settings = AppSettings::default();
        let mut modal: SettingsModalState<()> = SettingsModalState::new(&settings);

        // 1. Font scale stepping and clamping
        settings.step_font_scale(0.1);
        assert_eq!(settings.post_font_scale, 1.1);
        settings.step_font_scale(5.0);
        assert_eq!(settings.post_font_scale, MAX_POST_FONT_SCALE);
        settings.step_font_scale(-10.0);
        assert_eq!(settings.post_font_scale, MIN_POST_FONT_SCALE);
        settings.reset_font_scale();
        assert_eq!(settings.post_font_scale, 1.0);

        // 2. Auto-update interval stepping, input parsing, and reset
        modal.step_auto_update_interval(&mut settings, 5);
        assert_eq!(settings.auto_update_interval_secs, 35);
        assert_eq!(modal.auto_update_interval_input, "35");
        modal.step_auto_update_interval(&mut settings, -100);
        assert_eq!(settings.auto_update_interval_secs, MIN_AUTO_UPDATE_INTERVAL_SECS);
        modal.auto_update_interval_input = "120".to_string();
        assert!(modal.apply_auto_update_interval_input(&mut settings));
        assert_eq!(settings.auto_update_interval_secs, 120);
        modal.reset_auto_update_interval(&mut settings);
        assert_eq!(settings.auto_update_interval_secs, DEFAULT_AUTO_UPDATE_INTERVAL_SECS);

        // 3. OP comment max height stepping, unlimited (0), and reset
        modal.step_op_comment_max_height(&mut settings, 20.0);
        assert_eq!(settings.op_comment_max_height, 200.0);
        assert_eq!(modal.op_comment_max_height_input, "200");
        modal.op_comment_max_height_input = "0".to_string();
        assert!(modal.apply_op_comment_max_height_input(&mut settings));
        assert_eq!(settings.op_comment_max_height, 0.0);
        // Stepping up from 0 (unlimited) restores default 180px
        modal.step_op_comment_max_height(&mut settings, 20.0);
        assert_eq!(settings.op_comment_max_height, DEFAULT_OP_COMMENT_MAX_HEIGHT);
        modal.reset_op_comment_max_height(&mut settings);
        assert_eq!(settings.op_comment_max_height, DEFAULT_OP_COMMENT_MAX_HEIGHT);

        // 4. Staged paths apply & reset
        let custom_storage = sandbox.join("custom_archives");
        modal.storage_input = custom_storage.to_string_lossy().to_string();
        assert_eq!(
            modal.apply_storage_path(&mut settings),
            Some(custom_storage.clone())
        );
        assert_eq!(settings.storage_directory, custom_storage);
        assert!(modal
            .status_for_tab(SettingsTab::Storage)
            .unwrap()
            .contains("✓ Saved & Active"));
        modal.reset_storage_path(&mut settings);
        assert_eq!(settings.storage_directory, AppSettings::default_storage_dir());

        let custom_shots = sandbox.join("custom_shots");
        modal.screenshots_input = custom_shots.to_string_lossy().to_string();
        assert_eq!(
            modal.apply_screenshots_path(&mut settings),
            Some(custom_shots.clone())
        );
        assert_eq!(settings.screenshots_directory, custom_shots);
        modal.reset_screenshots_path(&mut settings);
        assert_eq!(
            settings.screenshots_directory,
            AppSettings::default_screenshots_dir()
        );

        // 5. Keybind recording, removal, single-action reset, and full reset
        modal.apply_keybind_chord(&mut settings, "navigate_prev", "j");
        assert!(settings
            .keybinds
            .get("navigate_prev")
            .unwrap()
            .contains(&"j".to_string()));
        assert!(!settings
            .keybinds
            .get("navigate_next")
            .unwrap()
            .contains(&"j".to_string()));
        modal.remove_keybind_chord(&mut settings, "navigate_prev", "j");
        assert!(!settings
            .keybinds
            .get("navigate_prev")
            .unwrap()
            .contains(&"j".to_string()));
        modal.reset_keybind_action(&mut settings, "navigate_next");
        assert_eq!(
            settings.keybinds.get("navigate_next"),
            Some(&vec!["j".to_string()])
        );
        modal.reset_all_keybinds(&mut settings);
        assert_eq!(settings.keybinds, default_keybinds());

        // 6. Cookie import, User-Agent sync, and Pass auth outcome
        let mut cookie_store = CookieStore::load_from_path(&sandbox.join("cookies.json"));
        modal.raw_cookie_input =
            "Cookie: 4chan_pass=tok123; cf_clearance=cf456\nUser-Agent: CustomBrowser/1.0"
                .to_string();
        assert!(modal.apply_imported_cookies(&mut settings, &mut cookie_store));
        assert_eq!(settings.user_agent, "CustomBrowser/1.0");
        assert!(modal.has_posting_cookie);
        assert!(modal.raw_cookie_input.is_empty());

        modal.add_or_update_cookie(&mut cookie_store, "pass_id", "pass999");
        modal.add_or_update_cookie(&mut cookie_store, "pass_enabled", "1");
        assert!(modal.has_active_pass);
        modal.remove_cookie(&mut cookie_store, "pass_id");
        assert!(!modal.has_active_pass);
        modal.clear_all_cookies(&mut cookie_store);
        assert!(modal.active_cookie_names.is_empty());
    }
}
