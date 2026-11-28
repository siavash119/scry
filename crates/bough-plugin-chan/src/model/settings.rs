use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use bough_core::{CardWidthMode, CustomColors, TestSandbox};
use serde::{Deserialize, Serialize};

use crate::model::api::endpoint::ChanSite;
pub use crate::model::api::external_archive::{
    ArchivesImportReport, ExternalArchiveKind, ExternalArchiveProvider,
    default_external_archive_providers, extract_domain_from_url, format_board_csv,
    import_4chan_x_archives_json, parse_board_csv, unique_provider_id,
};
use crate::model::api::rate_limiter::{
    DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS, DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT,
    DEFAULT_CHAN_API_MIN_INTERVAL_MS, DEFAULT_CHAN_MEDIA_MAX_CONCURRENT, RateLimitConfig,
};
use crate::model::archive_store::ArchiveStore;
use crate::model::cookie_store::ChanCookieStore;
pub use crate::model::screenshot_filename::{
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE, ScreenshotFilenameConfig, ScreenshotPlan,
};

/// Abstraction over a multi-line text editor buffer hydrated from plain text (`()` / `String` in
/// toolkit-free domain code, `iced::widget::text_editor::Content` in the GUI layer).
pub trait CommentContent {
    fn from_plain_text(text: &str) -> Self;
}

impl CommentContent for () {
    fn from_plain_text(_text: &str) -> Self {}
}

impl CommentContent for String {
    fn from_plain_text(text: &str) -> Self {
        text.to_string()
    }
}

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

/// Ergonomic alias re-exporting [`bough_core::CardWidthMode`] (`Tight`, `Fixed`, `Expand`).
pub type PostCardWidthMode = bough_core::CardWidthMode;

/// Controls how Gallery and Catalog mode cards size their media and text slots (`Tight` vs `Fixed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GalleryLayoutMode {
    /// Hug each card's aspect-fitted thumbnail height and teaser text without vertical letterboxing.
    #[default]
    Tight,
    /// Allocate uniform media (`150x150`) and text slots so every gallery or catalog card has the exact same size.
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "AppSettingsWire", into = "AppSettingsWire")]
pub struct AppSettings {
    pub storage_directory: PathBuf,
    pub storage_directory_override: Option<PathBuf>,
    pub site: ChanSite,
    pub auto_archive: bool,
    pub auto_update_threads: bool,
    pub auto_update_interval_secs: u64,
    pub auto_scroll_at_bottom: bool,
    pub auto_scroll_background_at_bottom: bool,
    pub post_font_size: u16,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: PostCardWidthMode,
    pub post_card_max_width: f32,
    pub gallery_layout_mode: GalleryLayoutMode,
    pub post_filters: HashMap<String, String>,
    pub default_post_name: String,
    pub deletion_password: String,
    pub screenshot_save_to_archive: bool,
    pub screenshot_copy_to_clipboard: bool,
    pub screenshots_directory: PathBuf,
    pub screenshots_directory_override: Option<PathBuf>,
    pub screenshot_storage_mode: ScreenshotStorageMode,
    pub screenshot_filename_config: ScreenshotFilenameConfig,
    pub enforce_rate_limits: bool,
    pub chan_api_min_interval_ms: u64,
    pub chan_media_max_concurrent: usize,
    pub archive_api_min_interval_ms: u64,
    pub archive_media_max_concurrent: usize,
    pub external_archives: Vec<ExternalArchiveProvider>,
    pub show_archive_subposts: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppSettingsWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    storage_directory: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    site: Option<ChanSite>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_base_url: Option<String>,
    #[serde(default = "default_true")]
    auto_archive: bool,
    #[serde(default = "default_true")]
    auto_update_threads: bool,
    #[serde(default = "default_auto_update_interval_secs")]
    auto_update_interval_secs: u64,
    #[serde(default = "default_true")]
    auto_scroll_at_bottom: bool,
    #[serde(default)]
    auto_scroll_background_at_bottom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    post_font_size: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    post_font_scale: Option<f32>,
    #[serde(default = "default_op_comment_max_height")]
    op_comment_max_height: f32,
    #[serde(default)]
    post_card_width_mode: PostCardWidthMode,
    #[serde(default = "default_post_card_max_width")]
    post_card_max_width: f32,
    #[serde(default)]
    gallery_layout_mode: GalleryLayoutMode,
    #[serde(default)]
    post_filters: HashMap<String, String>,
    #[serde(default)]
    default_post_name: String,
    #[serde(default = "generate_default_password")]
    deletion_password: String,
    #[serde(default = "default_true")]
    screenshot_save_to_archive: bool,
    #[serde(default = "default_true")]
    screenshot_copy_to_clipboard: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    screenshots_directory: Option<PathBuf>,
    #[serde(default)]
    screenshot_storage_mode: ScreenshotStorageMode,
    #[serde(default)]
    screenshot_filename_config: ScreenshotFilenameConfig,
    #[serde(default = "default_true")]
    enforce_rate_limits: bool,
    #[serde(default = "default_chan_api_min_interval_ms")]
    chan_api_min_interval_ms: u64,
    #[serde(default = "default_chan_media_max_concurrent")]
    chan_media_max_concurrent: usize,
    #[serde(default = "default_archive_api_min_interval_ms")]
    archive_api_min_interval_ms: u64,
    #[serde(default = "default_archive_media_max_concurrent")]
    archive_media_max_concurrent: usize,
    #[serde(default = "default_external_archive_providers")]
    external_archives: Vec<ExternalArchiveProvider>,
    #[serde(default = "default_true")]
    show_archive_subposts: bool,
}

impl From<AppSettings> for AppSettingsWire {
    fn from(mut s: AppSettings) -> Self {
        s.site.normalize();
        let os_storage = dirs_storage_dir();
        let storage_directory = s.storage_directory_override.or_else(|| {
            (!s.storage_directory.as_os_str().is_empty() && s.storage_directory != os_storage)
                .then_some(s.storage_directory)
        });

        let os_screenshots = dirs_screenshots_dir();
        let screenshots_directory = s.screenshots_directory_override.or_else(|| {
            (!s.screenshots_directory.as_os_str().is_empty()
                && s.screenshots_directory != os_screenshots)
                .then_some(s.screenshots_directory)
        });

        Self {
            storage_directory,
            site: Some(s.site),
            api_base_url: None,
            auto_archive: s.auto_archive,
            auto_update_threads: s.auto_update_threads,
            auto_update_interval_secs: s.auto_update_interval_secs,
            auto_scroll_at_bottom: s.auto_scroll_at_bottom,
            auto_scroll_background_at_bottom: s.auto_scroll_background_at_bottom,
            post_font_size: Some(AppSettings::clamp_post_font_size(s.post_font_size)),
            post_font_scale: None,
            op_comment_max_height: s.op_comment_max_height,
            post_card_width_mode: s.post_card_width_mode,
            post_card_max_width: s.post_card_max_width,
            gallery_layout_mode: s.gallery_layout_mode,
            post_filters: s.post_filters,
            default_post_name: s.default_post_name,
            deletion_password: s.deletion_password,
            screenshot_save_to_archive: s.screenshot_save_to_archive,
            screenshot_copy_to_clipboard: s.screenshot_copy_to_clipboard,
            screenshots_directory,
            screenshot_storage_mode: s.screenshot_storage_mode,
            screenshot_filename_config: s.screenshot_filename_config,
            enforce_rate_limits: s.enforce_rate_limits,
            chan_api_min_interval_ms: AppSettings::clamp_api_min_interval_ms(
                s.chan_api_min_interval_ms,
            ),
            chan_media_max_concurrent: AppSettings::clamp_media_max_concurrent(
                s.chan_media_max_concurrent,
            ),
            archive_api_min_interval_ms: AppSettings::clamp_api_min_interval_ms(
                s.archive_api_min_interval_ms,
            ),
            archive_media_max_concurrent: AppSettings::clamp_media_max_concurrent(
                s.archive_media_max_concurrent,
            ),
            external_archives: s
                .external_archives
                .into_iter()
                .map(|mut p| {
                    p.normalize(MIN_API_MIN_INTERVAL_MS, MAX_API_MIN_INTERVAL_MS);
                    p
                })
                .collect(),
            show_archive_subposts: s.show_archive_subposts,
        }
    }
}

impl From<AppSettingsWire> for AppSettings {
    fn from(mut w: AppSettingsWire) -> Self {
        let os_storage = dirs_storage_dir();
        let storage_directory_override = w
            .storage_directory
            .filter(|p| !p.as_os_str().is_empty() && p != &os_storage);
        let storage_directory = storage_directory_override
            .clone()
            .unwrap_or(os_storage);

        let os_screenshots = default_screenshots_dir();
        let screenshots_directory_override = w
            .screenshots_directory
            .filter(|p| !p.as_os_str().is_empty() && p != &os_screenshots);
        let screenshots_directory = screenshots_directory_override
            .clone()
            .unwrap_or(os_screenshots);

        let had_explicit_site = w.site.is_some();
        let mut site = w.site.unwrap_or_else(ChanSite::four_chan);
        if !had_explicit_site
            && let Some(legacy_api) = w.api_base_url.filter(|u| !u.trim().is_empty())
        {
            site.api_base = legacy_api;
        }
        site.normalize();

        if w.deletion_password.trim().is_empty() {
            w.deletion_password = generate_default_password();
        }
        w.screenshot_filename_config.normalize();

        let post_font_size = match w.post_font_size {
            Some(pt) => AppSettings::clamp_post_font_size(pt),
            None => w
                .post_font_scale
                .filter(|s| s.is_finite() && *s > 0.0)
                .map(|s| AppSettings::clamp_post_font_size((s * 13.0).round() as u16))
                .unwrap_or(DEFAULT_POST_FONT_SIZE_PT),
        };

        Self {
            storage_directory,
            storage_directory_override,
            site,
            auto_archive: w.auto_archive,
            auto_update_threads: w.auto_update_threads,
            auto_update_interval_secs: w.auto_update_interval_secs,
            auto_scroll_at_bottom: w.auto_scroll_at_bottom,
            auto_scroll_background_at_bottom: w.auto_scroll_background_at_bottom,
            post_font_size,
            op_comment_max_height: w.op_comment_max_height,
            post_card_width_mode: w.post_card_width_mode,
            post_card_max_width: w.post_card_max_width,
            gallery_layout_mode: w.gallery_layout_mode,
            post_filters: w.post_filters,
            default_post_name: w.default_post_name,
            deletion_password: w.deletion_password,
            screenshot_save_to_archive: w.screenshot_save_to_archive,
            screenshot_copy_to_clipboard: w.screenshot_copy_to_clipboard,
            screenshots_directory,
            screenshots_directory_override,
            screenshot_storage_mode: w.screenshot_storage_mode,
            screenshot_filename_config: w.screenshot_filename_config,
            enforce_rate_limits: w.enforce_rate_limits,
            chan_api_min_interval_ms: AppSettings::clamp_api_min_interval_ms(
                w.chan_api_min_interval_ms,
            ),
            chan_media_max_concurrent: AppSettings::clamp_media_max_concurrent(
                w.chan_media_max_concurrent,
            ),
            archive_api_min_interval_ms: AppSettings::clamp_api_min_interval_ms(
                w.archive_api_min_interval_ms,
            ),
            archive_media_max_concurrent: AppSettings::clamp_media_max_concurrent(
                w.archive_media_max_concurrent,
            ),
            external_archives: w
                .external_archives
                .into_iter()
                .map(|mut p| {
                    p.normalize(MIN_API_MIN_INTERVAL_MS, MAX_API_MIN_INTERVAL_MS);
                    p
                })
                .collect(),
            show_archive_subposts: w.show_archive_subposts,
        }
    }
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

pub const DEFAULT_POST_FONT_SIZE_PT: u16 = 13;
pub const MIN_POST_FONT_SIZE_PT: u16 = 9;
pub const MAX_POST_FONT_SIZE_PT: u16 = 28;

pub const DEFAULT_OP_COMMENT_MAX_HEIGHT: f32 = 180.0;
pub const MIN_OP_COMMENT_MAX_HEIGHT: f32 = 60.0;
pub const MAX_OP_COMMENT_MAX_HEIGHT: f32 = 2000.0;

pub const DEFAULT_POST_CARD_MAX_WIDTH: f32 = 0.0;
pub const MIN_POST_CARD_MAX_WIDTH: f32 = 240.0;
pub const STEP_START_POST_CARD_MAX_WIDTH: f32 = 800.0;

pub const MIN_API_MIN_INTERVAL_MS: u64 = 50;
pub const MAX_API_MIN_INTERVAL_MS: u64 = 60_000;
pub const MIN_MEDIA_MAX_CONCURRENT: usize = 1;
pub const MAX_MEDIA_MAX_CONCURRENT: usize = 32;

fn default_chan_api_min_interval_ms() -> u64 {
    DEFAULT_CHAN_API_MIN_INTERVAL_MS
}

fn default_chan_media_max_concurrent() -> usize {
    DEFAULT_CHAN_MEDIA_MAX_CONCURRENT
}

fn default_archive_api_min_interval_ms() -> u64 {
    DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS
}

fn default_archive_media_max_concurrent() -> usize {
    DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT
}

fn default_auto_update_interval_secs() -> u64 {
    DEFAULT_AUTO_UPDATE_INTERVAL_SECS
}

fn default_op_comment_max_height() -> f32 {
    DEFAULT_OP_COMMENT_MAX_HEIGHT
}

fn default_post_card_max_width() -> f32 {
    DEFAULT_POST_CARD_MAX_WIDTH
}

pub fn default_user_agent() -> String {
    bough_core::DEFAULT_SHELL_USER_AGENT.to_string()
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
        Self {
            storage_directory: dirs_storage_dir(),
            storage_directory_override: None,
            site: ChanSite::four_chan(),
            auto_archive: true,
            auto_update_threads: true,
            auto_update_interval_secs: DEFAULT_AUTO_UPDATE_INTERVAL_SECS,
            auto_scroll_at_bottom: true,
            auto_scroll_background_at_bottom: false,
            post_font_size: DEFAULT_POST_FONT_SIZE_PT,
            op_comment_max_height: DEFAULT_OP_COMMENT_MAX_HEIGHT,
            post_card_width_mode: PostCardWidthMode::Tight,
            post_card_max_width: DEFAULT_POST_CARD_MAX_WIDTH,
            gallery_layout_mode: GalleryLayoutMode::Tight,
            post_filters: HashMap::new(),
            default_post_name: String::new(),
            deletion_password: generate_default_password(),
            screenshot_save_to_archive: true,
            screenshot_copy_to_clipboard: true,
            screenshots_directory: dirs_screenshots_dir(),
            screenshots_directory_override: None,
            screenshot_storage_mode: ScreenshotStorageMode::HardPath,
            screenshot_filename_config: ScreenshotFilenameConfig::default(),
            enforce_rate_limits: true,
            chan_api_min_interval_ms: DEFAULT_CHAN_API_MIN_INTERVAL_MS,
            chan_media_max_concurrent: DEFAULT_CHAN_MEDIA_MAX_CONCURRENT,
            archive_api_min_interval_ms: DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS,
            archive_media_max_concurrent: DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT,
            external_archives: default_external_archive_providers(),
            show_archive_subposts: true,
        }
    }
}

/// Resolves the user's home directory across Unix (`HOME`) and Windows (`USERPROFILE`) using `dirs::home_dir()`.
pub fn get_user_home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

impl AppSettings {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clamps a thread auto-update interval (in seconds) to `[10, 3600]`.
    pub fn clamp_auto_update_interval_secs(secs: u64) -> u64 {
        secs.clamp(MIN_AUTO_UPDATE_INTERVAL_SECS, MAX_AUTO_UPDATE_INTERVAL_SECS)
    }

    /// Returns the effective thread auto-update interval in seconds, clamped to `[10, 3600]`.
    pub fn effective_auto_update_interval_secs(&self) -> u64 {
        Self::clamp_auto_update_interval_secs(self.auto_update_interval_secs)
    }

    /// Clamps a post base font size (in points) into `[MIN_POST_FONT_SIZE_PT, MAX_POST_FONT_SIZE_PT]`.
    pub fn clamp_post_font_size(pt: u16) -> u16 {
        if pt == 0 {
            DEFAULT_POST_FONT_SIZE_PT
        } else {
            pt.clamp(MIN_POST_FONT_SIZE_PT, MAX_POST_FONT_SIZE_PT)
        }
    }

    /// Returns the effective post base font size in integer points (`9..=28`, default `13`).
    pub fn effective_post_font_size(&self) -> u16 {
        Self::clamp_post_font_size(self.post_font_size)
    }

    /// Returns the relative post typography multiplier (`effective_post_font_size / 13.0`).
    pub fn effective_post_font_scale(&self) -> f32 {
        f32::from(self.effective_post_font_size()) / f32::from(DEFAULT_POST_FONT_SIZE_PT)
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

    pub fn clamp_api_min_interval_ms(ms: u64) -> u64 {
        ms.clamp(MIN_API_MIN_INTERVAL_MS, MAX_API_MIN_INTERVAL_MS)
    }

    pub fn clamp_media_max_concurrent(count: usize) -> usize {
        count.clamp(MIN_MEDIA_MAX_CONCURRENT, MAX_MEDIA_MAX_CONCURRENT)
    }

    pub fn effective_chan_api_min_interval_ms(&self) -> u64 {
        Self::clamp_api_min_interval_ms(self.chan_api_min_interval_ms)
    }

    pub fn effective_chan_media_max_concurrent(&self) -> usize {
        Self::clamp_media_max_concurrent(self.chan_media_max_concurrent)
    }

    pub fn effective_archive_api_min_interval_ms(&self) -> u64 {
        Self::clamp_api_min_interval_ms(self.archive_api_min_interval_ms)
    }

    pub fn effective_archive_media_max_concurrent(&self) -> usize {
        Self::clamp_media_max_concurrent(self.archive_media_max_concurrent)
    }

    pub fn rate_limit_config(&self) -> RateLimitConfig {
        let mut overrides = HashMap::new();
        for p in &self.external_archives {
            if let Some(ms) = p.min_interval_ms_override {
                let clamped = Self::clamp_api_min_interval_ms(ms);
                let dom = extract_domain_from_url(&p.domain);
                if !dom.is_empty() {
                    overrides.insert(dom, clamped);
                }
                let base_host = extract_domain_from_url(&p.base_url);
                if !base_host.is_empty() {
                    overrides.insert(base_host, clamped);
                }
            }
        }
        RateLimitConfig {
            enforce_rate_limits: self.enforce_rate_limits,
            chan_api_min_interval_ms: self.effective_chan_api_min_interval_ms(),
            chan_media_max_concurrent: self.effective_chan_media_max_concurrent(),
            archive_api_min_interval_ms: self.effective_archive_api_min_interval_ms(),
            archive_media_max_concurrent: self.effective_archive_media_max_concurrent(),
            archive_interval_overrides_ms: overrides,
        }
    }

    /// Synchronizes rate limits, external archive registry, and `auto_archive` onto `client`.
    pub(crate) fn apply_to_client(&self, client: &crate::model::api::ChanClient) {
        client.apply_rate_limits(self.rate_limit_config());
        client.set_external_archives(self.external_archives.clone());
        client.set_auto_archive(self.auto_archive);
    }

    fn bind_dir_field(
        dir: &mut PathBuf,
        override_dir: &mut Option<PathBuf>,
        os_default: &Path,
        plugin_default: PathBuf,
    ) {
        let custom = override_dir.clone().or_else(|| {
            (!dir.as_os_str().is_empty() && dir != os_default && dir != &plugin_default)
                .then(|| dir.clone())
        });
        *override_dir = custom.filter(|p| p != &plugin_default);
        *dir = override_dir.clone().unwrap_or(plugin_default);
    }

    fn rebind_dir_field(
        dir: &mut PathBuf,
        override_dir: &mut Option<PathBuf>,
        prev_default: &Path,
        new_default: PathBuf,
    ) {
        if (override_dir.is_none() || override_dir.as_deref() == Some(prev_default))
            && dir == prev_default
        {
            *override_dir = None;
            *dir = new_default;
        }
    }

    fn export_dir_field(
        dir: &mut PathBuf,
        override_dir: &mut Option<PathBuf>,
        plugin_default: &Path,
        os_default: PathBuf,
    ) {
        if dir == plugin_default && override_dir.is_none() {
            *dir = os_default;
        } else if dir != plugin_default && override_dir.is_none() {
            *override_dir = Some(dir.clone());
        }
    }

    /// Binds unset directory overrides to isolated plugin-context defaults (`<plugin_data_dir>/storage`
    /// and `<plugin_data_dir>/screenshots`), preserving any user-customized override paths.
    pub fn bind_default_dirs(&mut self, default_storage: PathBuf, default_screenshots: PathBuf) {
        Self::bind_dir_field(
            &mut self.storage_directory,
            &mut self.storage_directory_override,
            &dirs_storage_dir(),
            default_storage,
        );
        Self::bind_dir_field(
            &mut self.screenshots_directory,
            &mut self.screenshots_directory_override,
            &dirs_screenshots_dir(),
            default_screenshots,
        );
    }

    /// Updates default-bound `storage_directory` and `screenshots_directory` when the active
    /// profile data directory changes, while preserving explicit user overrides.
    pub fn rebind_profile_data_dirs(
        &mut self,
        prev_storage: &Path,
        prev_screenshots: &Path,
        new_storage: PathBuf,
        new_screenshots: PathBuf,
    ) {
        Self::rebind_dir_field(
            &mut self.storage_directory,
            &mut self.storage_directory_override,
            prev_storage,
            new_storage,
        );
        Self::rebind_dir_field(
            &mut self.screenshots_directory,
            &mut self.screenshots_directory_override,
            prev_screenshots,
            new_screenshots,
        );
    }

    /// Produces a portable copy of settings for JSON bundle export, omitting machine-local default
    /// paths (`default_storage` / `default_screenshots`) while preserving explicit overrides.
    pub fn to_portable_export(
        &self,
        default_storage: &Path,
        default_screenshots: &Path,
    ) -> Self {
        let mut exported = self.clone();
        Self::export_dir_field(
            &mut exported.storage_directory,
            &mut exported.storage_directory_override,
            default_storage,
            Self::default_storage_dir(),
        );
        Self::export_dir_field(
            &mut exported.screenshots_directory,
            &mut exported.screenshots_directory_override,
            default_screenshots,
            Self::default_screenshots_dir(),
        );
        exported
    }

    /// Resets `storage_directory` to `default_dir`, clearing `storage_directory_override`, and returns its display string.
    pub fn reset_storage_directory_to(&mut self, default_dir: PathBuf) -> String {
        self.storage_directory_override = None;
        self.storage_directory = default_dir;
        self.storage_directory.to_string_lossy().to_string()
    }

    /// Resets `screenshots_directory` to `default_dir`, clearing `screenshots_directory_override`, and returns its display string.
    pub fn reset_screenshots_directory_to(&mut self, default_dir: PathBuf) -> String {
        self.screenshots_directory_override = None;
        self.screenshots_directory = default_dir;
        self.screenshots_directory.to_string_lossy().to_string()
    }

    /// Serializes and saves application settings to the specified file path.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, json)
    }

    /// Deserializes and loads application settings from the specified file path.
    pub fn load_from(path: &Path) -> Option<Self> {
        let content = std::fs::read_to_string(path).ok()?;
        let mut settings: Self = serde_json::from_str(&content).ok()?;
        if settings.deletion_password.trim().is_empty() {
            settings.deletion_password = generate_default_password();
        }
        if settings.screenshots_directory.as_os_str().is_empty() {
            settings.screenshots_directory = Self::default_screenshots_dir();
        }
        settings.screenshot_filename_config.normalize();
        Some(settings)
    }

    /// Returns the OS-level default storage directory: `dirs::data_dir()/rschan/archives/`.
    /// Runtime plugin instances bind their active `PluginContext` directory via [`Self::bind_default_dirs`].
    pub fn default_storage_dir() -> PathBuf {
        dirs_storage_dir()
    }

    /// Returns the OS-level default screenshots directory: `dirs::data_dir()/rschan/screenshots/`.
    /// Runtime plugin instances bind their active `PluginContext` directory via [`Self::bind_default_dirs`].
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
}

/// Per-domain cookie, Cloudflare challenge, and verified `User-Agent` status summary for settings badges.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DomainCookieStatus {
    pub has_cf_clearance: bool,
    pub is_cf_challenged: bool,
    pub has_unverified_ua: bool,
    pub cookie_count: usize,
}

/// Pure domain state machine for `ChanPlugin` settings form inputs, generic over the comment/filter
/// editor buffer `C` (`String` by default, `()` in minimal unit tests).
#[derive(Debug, Clone)]
pub struct ChanSettingsState<C = String> {
    pub active_filter_category: String,
    pub storage_input: String,
    pub screenshots_input: String,
    pub site_name_input: String,
    pub site_api_base_input: String,
    pub site_image_base_input: String,
    pub site_static_base_input: String,
    pub site_sys_base_input: String,
    pub filter_inputs: HashMap<String, C>,
    pub default_editor_content: C,
    pub pass_token_input: String,
    pub pass_pin_input: String,
    pub raw_cookie_input: String,
    pub default_name_input: String,
    pub deletion_password_input: String,
    pub auto_update_interval_input: String,
    pub post_font_size_input: String,
    pub op_comment_max_height_input: String,
    pub post_card_max_width_input: String,
    pub screenshot_thread_template_input: String,
    pub screenshot_container_template_input: String,
    pub screenshot_target_single_input: String,
    pub screenshot_target_selected_input: String,
    pub screenshot_target_full_input: String,
    pub chan_api_min_interval_input: String,
    pub chan_media_max_concurrent_input: String,
    pub archive_api_min_interval_input: String,
    pub archive_media_max_concurrent_input: String,
    pub selected_archive_provider_id: String,
    pub selected_archive_name_input: String,
    pub selected_archive_base_url_input: String,
    pub selected_archive_boards_input: String,
    pub selected_archive_files_input: String,
    pub selected_archive_interval_override_input: String,
    pub new_archive_name_input: String,
    pub new_archive_base_url_input: String,
    pub new_archive_boards_input: String,
    pub new_archive_files_input: String,
    pub archives_json_path_input: String,
    pub archives_json_paste_input: String,
    pub is_authenticating_pass: bool,
    pub active_cookie_names: Vec<String>,
    pub has_active_pass: bool,
    pub has_posting_cookie: bool,
    pub has_captcha_ticket: bool,
    pub domain_cookie_status: HashMap<String, DomainCookieStatus>,
}

impl<C: CommentContent> Default for ChanSettingsState<C> {
    fn default() -> Self {
        Self::new(&AppSettings::default())
    }
}

impl<C: CommentContent> ChanSettingsState<C> {
    pub fn new(settings: &AppSettings) -> Self {
        let storage_input = settings.storage_directory.to_string_lossy().to_string();
        let screenshots_input = settings.screenshots_directory.to_string_lossy().to_string();
        let mut filter_inputs = HashMap::new();
        for (cat, text) in &settings.post_filters {
            filter_inputs.insert(cat.clone(), C::from_plain_text(text));
        }

        Self {
            active_filter_category: "comment".to_string(),
            storage_input,
            screenshots_input,
            site_name_input: settings.site.name.clone(),
            site_api_base_input: settings.site.api_base.clone(),
            site_image_base_input: settings.site.image_base.clone(),
            site_static_base_input: settings.site.static_base.clone(),
            site_sys_base_input: settings.site.sys_base.clone(),
            filter_inputs,
            default_editor_content: C::from_plain_text(""),
            pass_token_input: String::new(),
            pass_pin_input: String::new(),
            raw_cookie_input: String::new(),
            default_name_input: settings.default_post_name.clone(),
            deletion_password_input: settings.deletion_password.clone(),
            auto_update_interval_input: settings.effective_auto_update_interval_secs().to_string(),
            post_font_size_input: settings.effective_post_font_size().to_string(),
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
            chan_api_min_interval_input: settings.effective_chan_api_min_interval_ms().to_string(),
            chan_media_max_concurrent_input: settings
                .effective_chan_media_max_concurrent()
                .to_string(),
            archive_api_min_interval_input: settings
                .effective_archive_api_min_interval_ms()
                .to_string(),
            archive_media_max_concurrent_input: settings
                .effective_archive_media_max_concurrent()
                .to_string(),
            selected_archive_provider_id: settings
                .external_archives
                .first()
                .map(|p| p.id.clone())
                .unwrap_or_default(),
            selected_archive_name_input: settings
                .external_archives
                .first()
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            selected_archive_base_url_input: settings
                .external_archives
                .first()
                .map(|p| p.base_url.clone())
                .unwrap_or_default(),
            selected_archive_boards_input: settings
                .external_archives
                .first()
                .map(|p| format_board_csv(&p.boards))
                .unwrap_or_default(),
            selected_archive_files_input: settings
                .external_archives
                .first()
                .map(|p| format_board_csv(&p.files))
                .unwrap_or_default(),
            selected_archive_interval_override_input: settings
                .external_archives
                .first()
                .and_then(|p| p.min_interval_ms_override)
                .map(|ms| ms.to_string())
                .unwrap_or_default(),
            new_archive_name_input: String::new(),
            new_archive_base_url_input: String::new(),
            new_archive_boards_input: String::new(),
            new_archive_files_input: String::new(),
            archives_json_path_input: String::new(),
            archives_json_paste_input: String::new(),
            is_authenticating_pass: false,
            active_cookie_names: Vec::new(),
            has_active_pass: false,
            has_posting_cookie: false,
            has_captcha_ticket: false,
            domain_cookie_status: HashMap::new(),
        }
    }

    pub fn new_with(settings: &AppSettings, cookie_store: &ChanCookieStore) -> Self {
        let mut state = Self::new(settings);
        state.sync_cookies(cookie_store);
        state
    }

    /// Synchronizes all transient text/editor buffers from `settings`.
    pub fn sync_from_settings(&mut self, settings: &AppSettings) {
        self.storage_input = settings.storage_directory.to_string_lossy().to_string();
        self.screenshots_input = settings.screenshots_directory.to_string_lossy().to_string();
        self.sync_site_inputs(settings);
        self.default_name_input = settings.default_post_name.clone();
        self.deletion_password_input = settings.deletion_password.clone();
        self.auto_update_interval_input = settings.effective_auto_update_interval_secs().to_string();
        self.post_font_size_input = settings.effective_post_font_size().to_string();
        self.op_comment_max_height_input =
            (settings.effective_op_comment_max_height().round() as u32).to_string();
        self.post_card_max_width_input =
            (settings.effective_post_card_max_width().round() as u32).to_string();
        self.sync_rate_limit_inputs(settings);
        self.sync_external_archive_inputs(settings);
        self.sync_screenshot_filename_inputs(settings);
        self.filter_inputs.clear();
        for (cat, text) in &settings.post_filters {
            self.filter_inputs
                .insert(cat.clone(), C::from_plain_text(text));
        }
    }

    pub fn sync_rate_limit_inputs(&mut self, settings: &AppSettings) {
        self.chan_api_min_interval_input =
            settings.effective_chan_api_min_interval_ms().to_string();
        self.chan_media_max_concurrent_input = settings
            .effective_chan_media_max_concurrent()
            .to_string();
        self.archive_api_min_interval_input =
            settings.effective_archive_api_min_interval_ms().to_string();
        self.archive_media_max_concurrent_input = settings
            .effective_archive_media_max_concurrent()
            .to_string();
    }

    pub fn step_chan_api_min_interval(&mut self, settings: &mut AppSettings, delta: i64) {
        let cur = settings.effective_chan_api_min_interval_ms();
        let raw = if delta >= 0 {
            cur.saturating_add(delta as u64)
        } else {
            cur.saturating_sub(delta.unsigned_abs())
        };
        let next = AppSettings::clamp_api_min_interval_ms(raw);
        settings.chan_api_min_interval_ms = next;
        self.chan_api_min_interval_input = next.to_string();
    }

    pub fn apply_chan_api_min_interval_input(&mut self, settings: &mut AppSettings) -> bool {
        if let Ok(parsed) = self.chan_api_min_interval_input.trim().parse::<u64>() {
            settings.chan_api_min_interval_ms = AppSettings::clamp_api_min_interval_ms(parsed);
            true
        } else {
            false
        }
    }

    pub fn step_chan_media_max_concurrent(&mut self, settings: &mut AppSettings, delta: isize) {
        let cur = settings.effective_chan_media_max_concurrent();
        let raw = if delta >= 0 {
            cur.saturating_add(delta as usize)
        } else {
            cur.saturating_sub(delta.unsigned_abs())
        };
        let next = AppSettings::clamp_media_max_concurrent(raw);
        settings.chan_media_max_concurrent = next;
        self.chan_media_max_concurrent_input = next.to_string();
    }

    pub fn apply_chan_media_max_concurrent_input(&mut self, settings: &mut AppSettings) -> bool {
        if let Ok(parsed) = self.chan_media_max_concurrent_input.trim().parse::<usize>()
            && parsed > 0
        {
            settings.chan_media_max_concurrent = AppSettings::clamp_media_max_concurrent(parsed);
            true
        } else {
            false
        }
    }

    pub fn step_archive_api_min_interval(&mut self, settings: &mut AppSettings, delta: i64) {
        let cur = settings.effective_archive_api_min_interval_ms();
        let raw = if delta >= 0 {
            cur.saturating_add(delta as u64)
        } else {
            cur.saturating_sub(delta.unsigned_abs())
        };
        let next = AppSettings::clamp_api_min_interval_ms(raw);
        settings.archive_api_min_interval_ms = next;
        self.archive_api_min_interval_input = next.to_string();
    }

    pub fn apply_archive_api_min_interval_input(&mut self, settings: &mut AppSettings) -> bool {
        if let Ok(parsed) = self.archive_api_min_interval_input.trim().parse::<u64>() {
            settings.archive_api_min_interval_ms = AppSettings::clamp_api_min_interval_ms(parsed);
            true
        } else {
            false
        }
    }

    pub fn step_archive_media_max_concurrent(&mut self, settings: &mut AppSettings, delta: isize) {
        let cur = settings.effective_archive_media_max_concurrent();
        let raw = if delta >= 0 {
            cur.saturating_add(delta as usize)
        } else {
            cur.saturating_sub(delta.unsigned_abs())
        };
        let next = AppSettings::clamp_media_max_concurrent(raw);
        settings.archive_media_max_concurrent = next;
        self.archive_media_max_concurrent_input = next.to_string();
    }

    pub fn apply_archive_media_max_concurrent_input(
        &mut self,
        settings: &mut AppSettings,
    ) -> bool {
        if let Ok(parsed) = self
            .archive_media_max_concurrent_input
            .trim()
            .parse::<usize>()
            && parsed > 0
        {
            settings.archive_media_max_concurrent = AppSettings::clamp_media_max_concurrent(parsed);
            true
        } else {
            false
        }
    }

    pub fn reset_rate_limits(&mut self, settings: &mut AppSettings) {
        settings.enforce_rate_limits = true;
        settings.chan_api_min_interval_ms = DEFAULT_CHAN_API_MIN_INTERVAL_MS;
        settings.chan_media_max_concurrent = DEFAULT_CHAN_MEDIA_MAX_CONCURRENT;
        settings.archive_api_min_interval_ms = DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS;
        settings.archive_media_max_concurrent = DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT;
        self.sync_rate_limit_inputs(settings);
    }

    pub fn sync_external_archive_inputs(&mut self, settings: &AppSettings) {
        let selected = settings
            .external_archives
            .iter()
            .find(|p| p.id == self.selected_archive_provider_id)
            .or_else(|| settings.external_archives.first());
        if let Some(p) = selected {
            self.selected_archive_provider_id = p.id.clone();
            self.selected_archive_name_input = p.name.clone();
            self.selected_archive_base_url_input = p.base_url.clone();
            self.selected_archive_boards_input = format_board_csv(&p.boards);
            self.selected_archive_files_input = format_board_csv(&p.files);
            self.selected_archive_interval_override_input = p
                .min_interval_ms_override
                .map(|ms| ms.to_string())
                .unwrap_or_default();
        } else {
            self.selected_archive_provider_id.clear();
            self.selected_archive_name_input.clear();
            self.selected_archive_base_url_input.clear();
            self.selected_archive_boards_input.clear();
            self.selected_archive_files_input.clear();
            self.selected_archive_interval_override_input.clear();
        }
    }

    pub fn sync_site_inputs(&mut self, settings: &AppSettings) {
        self.site_name_input = settings.site.name.clone();
        self.site_api_base_input = settings.site.api_base.clone();
        self.site_image_base_input = settings.site.image_base.clone();
        self.site_static_base_input = settings.site.static_base.clone();
        self.site_sys_base_input = settings.site.sys_base.clone();
    }

    pub fn staged_site_config(&self) -> ChanSite {
        let mut site = ChanSite {
            name: self.site_name_input.clone(),
            api_base: self.site_api_base_input.clone(),
            image_base: self.site_image_base_input.clone(),
            static_base: self.site_static_base_input.clone(),
            sys_base: self.site_sys_base_input.clone(),
        };
        site.normalize();
        site
    }

    pub fn is_site_config_dirty(&self, settings: &AppSettings) -> bool {
        self.staged_site_config() != settings.site
    }

    pub fn apply_site_config(&mut self, settings: &mut AppSettings) -> ChanSite {
        let site = self.staged_site_config();
        settings.site = site.clone();
        self.sync_site_inputs(settings);
        site
    }

    pub fn reset_site_config(&mut self, settings: &mut AppSettings) -> ChanSite {
        let site = ChanSite::four_chan();
        settings.site = site.clone();
        self.sync_site_inputs(settings);
        site
    }

    pub fn sync_cookies(&mut self, cookie_store: &ChanCookieStore) {
        self.active_cookie_names = cookie_store.cookie_names();
        self.has_active_pass = cookie_store.has_active_pass();
        self.has_posting_cookie = cookie_store.has_posting_cookie();
        self.has_captcha_ticket = cookie_store.captcha_ticket().is_some();

        let shared = cookie_store.shared();
        let snap = shared.snapshot();
        let specs = shared.domain_specs();
        let challenged = shared.cf_challenged_domains();
        let mut domains: std::collections::BTreeSet<String> = specs
            .iter()
            .map(|s| bough_core::normalize_cookie_domain(&s.primary_domain))
            .filter(|d| !d.is_empty())
            .collect();
        for origin_key in snap.origins.keys() {
            let d = bough_core::normalize_cookie_domain(origin_key);
            if !d.is_empty() {
                domains.insert(d);
            }
        }
        for c_dom in &challenged {
            let d = bough_core::normalize_cookie_domain(c_dom);
            if !d.is_empty() {
                domains.insert(d);
            }
        }

        let mut next_status = HashMap::with_capacity(domains.len());
        for dom in domains {
            let (cookie_count, has_cf_clearance) = match snap.origins.get(&dom) {
                Some(origin) => {
                    let count = origin.cookies.len();
                    let has_cf = origin
                        .cookies
                        .get("cf_clearance")
                        .is_some_and(|c| !c.value.trim().is_empty());
                    (count, has_cf)
                }
                None => (0, false),
            };
            next_status.insert(
                dom.clone(),
                DomainCookieStatus {
                    has_cf_clearance,
                    is_cf_challenged: shared.is_cf_challenged(&dom),
                    has_unverified_ua: shared.has_unverified_clearance_ua(&dom),
                    cookie_count,
                },
            );
        }
        self.domain_cookie_status = next_status;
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

    /// Steps `settings.post_font_size` by `delta` points (e.g. `+1` or `-1`), clamping to
    /// `[MIN_POST_FONT_SIZE_PT, MAX_POST_FONT_SIZE_PT]` and syncing `self.post_font_size_input`.
    pub fn step_post_font_size(&mut self, settings: &mut AppSettings, delta: i16) {
        let cur = i32::from(settings.effective_post_font_size());
        let next = (cur + i32::from(delta))
            .clamp(
                i32::from(MIN_POST_FONT_SIZE_PT),
                i32::from(MAX_POST_FONT_SIZE_PT),
            ) as u16;
        settings.post_font_size = next;
        self.post_font_size_input = next.to_string();
    }

    /// Resets `settings.post_font_size` to [`DEFAULT_POST_FONT_SIZE_PT`] (`13`) and syncs
    /// `self.post_font_size_input`.
    pub fn reset_post_font_size(&mut self, settings: &mut AppSettings) {
        settings.post_font_size = DEFAULT_POST_FONT_SIZE_PT;
        self.post_font_size_input = DEFAULT_POST_FONT_SIZE_PT.to_string();
    }

    /// Parses `self.post_font_size_input` and updates `settings.post_font_size` if valid,
    /// returning `true` when `settings` was updated.
    pub fn apply_post_font_size_input(&mut self, settings: &mut AppSettings) -> bool {
        if let Ok(parsed) = self.post_font_size_input.trim().parse::<u16>()
            && parsed > 0
        {
            settings.post_font_size = AppSettings::clamp_post_font_size(parsed);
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
        settings.storage_directory = new_dir.clone();
        settings.storage_directory_override = Some(new_dir.clone());
        self.storage_input = new_dir.to_string_lossy().to_string();
        Some(new_dir)
    }

    /// Resets `settings.storage_directory` and `self.storage_input` to `default_dir`.
    pub fn reset_storage_path_to(
        &mut self,
        settings: &mut AppSettings,
        default_dir: PathBuf,
    ) -> PathBuf {
        self.storage_input = settings.reset_storage_directory_to(default_dir.clone());
        default_dir
    }

    /// Applies the staged `screenshots_input` directory path to `settings.screenshots_directory`.
    pub fn apply_screenshots_path(&mut self, settings: &mut AppSettings) -> Option<PathBuf> {
        let trimmed = self.screenshots_input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let new_dir = PathBuf::from(trimmed);
        settings.screenshots_directory = new_dir.clone();
        settings.screenshots_directory_override = Some(new_dir.clone());
        self.screenshots_input = new_dir.to_string_lossy().to_string();
        Some(new_dir)
    }

    /// Resets `settings.screenshots_directory` and `self.screenshots_input` to `default_dir`.
    pub fn reset_screenshots_path_to(
        &mut self,
        settings: &mut AppSettings,
        default_dir: PathBuf,
    ) -> PathBuf {
        self.screenshots_input = settings.reset_screenshots_directory_to(default_dir.clone());
        default_dir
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
        cfg
    }

    /// Commits all staged path, site, and posting-default inputs into `settings`.
    pub fn save_all_staged(&mut self, settings: &mut AppSettings) {
        let _ = self.apply_storage_path(settings);
        let _ = self.apply_screenshots_path(settings);
        let _ = self.apply_site_config(settings);
        let _ = self.apply_screenshot_filename_config(settings);
        self.save_posting_defaults(settings);
    }

    /// Updates `settings.screenshot_storage_mode`.
    pub fn select_screenshot_storage_mode(
        &mut self,
        settings: &mut AppSettings,
        mode: ScreenshotStorageMode,
    ) {
        settings.screenshot_storage_mode = mode;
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

    /// Clears all filter rules for `category`.
    pub fn clear_filter_category(&mut self, settings: &mut AppSettings, category: &str) {
        self.filter_inputs
            .insert(category.to_string(), C::from_plain_text(""));
        settings.post_filters.remove(category);
    }

    /// Imports cookies/headers from `self.raw_cookie_input` into `cookie_store` (binding any
    /// extracted `User-Agent` strictly per domain in `cookie_store`). Returns `true` if any cookie
    /// or domain `User-Agent` was imported.
    pub fn apply_imported_cookies(&mut self, cookie_store: &mut ChanCookieStore) -> bool {
        let (count, extracted_ua) = cookie_store.import_headers_or_cookies(&self.raw_cookie_input);
        self.sync_cookies(cookie_store);
        if count > 0 || extracted_ua.is_some() {
            self.raw_cookie_input.clear();
            true
        } else {
            false
        }
    }

    /// Inserts or updates a single cookie in `cookie_store` and refreshes cookie status badges.
    pub fn add_or_update_cookie(
        &mut self,
        cookie_store: &mut ChanCookieStore,
        name: &str,
        value: &str,
    ) {
        cookie_store.set(name, value);
        self.sync_cookies(cookie_store);
    }

    /// Removes a single cookie by name from `cookie_store` and refreshes cookie status badges.
    pub fn remove_cookie(&mut self, cookie_store: &mut ChanCookieStore, name: &str) {
        let _ = cookie_store.remove_chan_cookie(name.trim());
        self.sync_cookies(cookie_store);
    }

    /// Clears all cookies from `cookie_store`.
    pub fn clear_all_cookies(&mut self, cookie_store: &mut ChanCookieStore) {
        cookie_store.clear();
        self.sync_cookies(cookie_store);
    }

    /// Applies the outcome of a 4chan Pass authentication attempt to `cookie_store` and `self`.
    /// Returns `true` if `cookie_store` was updated and should be saved.
    pub fn apply_pass_auth_outcome(
        &mut self,
        cookie_store: &mut ChanCookieStore,
        result: Result<crate::model::api::PassAuthOutcome, String>,
    ) -> bool {
        self.is_authenticating_pass = false;
        match result {
            Ok(outcome) => {
                cookie_store.ingest_set_cookie_headers(&outcome.set_cookies);
                cookie_store.set("pass_enabled", "1");
                self.sync_cookies(cookie_store);
                self.pass_pin_input.clear();
                true
            }
            Err(_) => false,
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

    /// Commits posting defaults (`default_post_name`, `deletion_password`).
    pub fn save_posting_defaults(&mut self, settings: &mut AppSettings) {
        settings.default_post_name = self.default_name_input.trim().to_string();
        settings.deletion_password = self.deletion_password_input.trim().to_string();
    }

    /// Applies a synchronous [`SettingsEdit`] transition to `self`, `settings`, and `cookie_store`,
    /// returning a unified [`SettingsEffect`] describing required persistence and UI status updates.
    pub fn apply_edit(
        &mut self,
        settings: &mut AppSettings,
        cookie_store: &mut ChanCookieStore,
        default_storage: &Path,
        default_screenshots: &Path,
        edit: SettingsEdit,
    ) -> SettingsEffect {
        match edit {
            SettingsEdit::StorageInputChanged(val) => {
                self.storage_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::StorageDirectoryPicked(path_opt) => {
                let Some(path) = path_opt else {
                    return SettingsEffect::none();
                };
                self.storage_input = path.to_string_lossy().to_string();
                let Some(new_dir) = self.apply_storage_path(settings) else {
                    return SettingsEffect::none();
                };
                if new_dir == default_storage {
                    settings.storage_directory_override = None;
                }
                SettingsEffect {
                    save_settings: true,
                    rebind_archive: true,
                    ensure_dirs: vec![new_dir.clone()],
                    status: Some(Ok(format!(
                        "Saved storage directory: {}",
                        new_dir.display()
                    ))),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::SaveStorageDirectory => {
                if let Some(new_dir) = self.apply_storage_path(settings) {
                    if new_dir == default_storage {
                        settings.storage_directory_override = None;
                    }
                    SettingsEffect {
                        save_settings: true,
                        rebind_archive: true,
                        ensure_dirs: vec![new_dir.clone()],
                        status: Some(Ok(format!(
                            "Saved storage directory: {}",
                            new_dir.display()
                        ))),
                        ..SettingsEffect::none()
                    }
                } else {
                    SettingsEffect::err("Storage directory path cannot be empty.")
                }
            }
            SettingsEdit::ResetStorageDirectoryToDefault => {
                let default_dir = self.reset_storage_path_to(settings, default_storage.to_path_buf());
                SettingsEffect {
                    save_settings: true,
                    rebind_archive: true,
                    ensure_dirs: vec![default_dir.clone()],
                    status: Some(Ok(format!(
                        "Reset storage directory to default: {}",
                        default_dir.display()
                    ))),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::ToggleAutoArchive => {
                settings.auto_archive = !settings.auto_archive;
                SettingsEffect::save()
            }
            SettingsEdit::ToggleAutoUpdate => {
                settings.auto_update_threads = !settings.auto_update_threads;
                SettingsEffect::save()
            }
            SettingsEdit::ToggleAutoScrollAtBottom => {
                settings.auto_scroll_at_bottom = !settings.auto_scroll_at_bottom;
                SettingsEffect::save()
            }
            SettingsEdit::ToggleAutoScrollBackgroundAtBottom => {
                if settings.auto_scroll_at_bottom {
                    settings.auto_scroll_background_at_bottom =
                        !settings.auto_scroll_background_at_bottom;
                    SettingsEffect::save()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::ToggleScreenshotSaveToArchive => {
                settings.screenshot_save_to_archive = !settings.screenshot_save_to_archive;
                SettingsEffect::save()
            }
            SettingsEdit::ToggleScreenshotCopyToClipboard => {
                settings.screenshot_copy_to_clipboard = !settings.screenshot_copy_to_clipboard;
                SettingsEffect::save()
            }
            SettingsEdit::ScreenshotStorageModeSelected(mode) => {
                self.select_screenshot_storage_mode(settings, mode);
                SettingsEffect::save()
            }
            SettingsEdit::ScreenshotsInputChanged(val) => {
                self.screenshots_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::ScreenshotsDirectoryPicked(path_opt) => {
                let Some(path) = path_opt else {
                    return SettingsEffect::none();
                };
                self.screenshots_input = path.to_string_lossy().to_string();
                let Some(new_dir) = self.apply_screenshots_path(settings) else {
                    return SettingsEffect::none();
                };
                if new_dir == default_screenshots {
                    settings.screenshots_directory_override = None;
                }
                SettingsEffect {
                    save_settings: true,
                    ensure_dirs: vec![new_dir.clone()],
                    status: Some(Ok(format!(
                        "Saved screenshots directory: {}",
                        new_dir.display()
                    ))),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::SaveScreenshotsDirectory => {
                if let Some(new_dir) = self.apply_screenshots_path(settings) {
                    if new_dir == default_screenshots {
                        settings.screenshots_directory_override = None;
                    }
                    SettingsEffect {
                        save_settings: true,
                        ensure_dirs: vec![new_dir.clone()],
                        status: Some(Ok(format!(
                            "Saved screenshots directory: {}",
                            new_dir.display()
                        ))),
                        ..SettingsEffect::none()
                    }
                } else {
                    SettingsEffect::err("Screenshots directory path cannot be empty.")
                }
            }
            SettingsEdit::ResetScreenshotsDirectoryToDefault => {
                let default_dir =
                    self.reset_screenshots_path_to(settings, default_screenshots.to_path_buf());
                SettingsEffect {
                    save_settings: true,
                    ensure_dirs: vec![default_dir.clone()],
                    status: Some(Ok(format!(
                        "Reset screenshots directory to default: {}",
                        default_dir.display()
                    ))),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::ScreenshotThreadTemplateChanged(val) => {
                self.screenshot_thread_template_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::ScreenshotContainerTemplateChanged(val) => {
                self.screenshot_container_template_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::ScreenshotTargetSingleChanged(val) => {
                self.screenshot_target_single_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::ScreenshotTargetSelectedChanged(val) => {
                self.screenshot_target_selected_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::ScreenshotTargetFullChanged(val) => {
                self.screenshot_target_full_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::SaveScreenshotFilenameConfig => {
                self.apply_screenshot_filename_config(settings);
                SettingsEffect::save_ok("Saved screenshot filename templates.")
            }
            SettingsEdit::ResetScreenshotFilenameConfig => {
                self.reset_screenshot_filename_config(settings);
                SettingsEffect::save_ok("Reset screenshot filename templates to defaults.")
            }
            SettingsEdit::AutoUpdateIntervalInputChanged(val) => {
                self.auto_update_interval_input = val;
                if self.apply_auto_update_interval_input(settings) {
                    SettingsEffect::save()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreaseAutoUpdateInterval => {
                self.step_auto_update_interval(settings, 5);
                SettingsEffect::save()
            }
            SettingsEdit::DecreaseAutoUpdateInterval => {
                self.step_auto_update_interval(settings, -5);
                SettingsEffect::save()
            }
            SettingsEdit::ResetAutoUpdateInterval => {
                self.reset_auto_update_interval(settings);
                SettingsEffect::save_ok("Reset auto-update interval to default.")
            }
            SettingsEdit::PostFontSizeInputChanged(val) => {
                self.post_font_size_input = val;
                if self.apply_post_font_size_input(settings) {
                    SettingsEffect::save()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreasePostFontSize => {
                self.step_post_font_size(settings, 1);
                SettingsEffect::save()
            }
            SettingsEdit::DecreasePostFontSize => {
                self.step_post_font_size(settings, -1);
                SettingsEffect::save()
            }
            SettingsEdit::ResetPostFontSize => {
                self.reset_post_font_size(settings);
                SettingsEffect::save_ok("Reset post font size to default (13pt).")
            }
            SettingsEdit::OpCommentMaxHeightInputChanged(val) => {
                self.op_comment_max_height_input = val;
                if self.apply_op_comment_max_height_input(settings) {
                    SettingsEffect::save()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreaseOpCommentMaxHeight => {
                self.step_op_comment_max_height(settings, 20.0);
                SettingsEffect::save()
            }
            SettingsEdit::DecreaseOpCommentMaxHeight => {
                self.step_op_comment_max_height(settings, -20.0);
                SettingsEffect::save()
            }
            SettingsEdit::ResetOpCommentMaxHeight => {
                self.reset_op_comment_max_height(settings);
                SettingsEffect::save_ok("Reset OP comment max height to default.")
            }
            SettingsEdit::PostCardWidthModeSelected(mode) => {
                settings.post_card_width_mode = mode;
                SettingsEffect::save()
            }
            SettingsEdit::GalleryLayoutModeSelected(mode) => {
                settings.gallery_layout_mode = mode;
                SettingsEffect::save()
            }
            SettingsEdit::PostCardMaxWidthInputChanged(val) => {
                self.post_card_max_width_input = val;
                if self.apply_post_card_max_width_input(settings) {
                    SettingsEffect::save()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreasePostCardMaxWidth => {
                self.step_post_card_max_width(settings, 40.0);
                SettingsEffect::save()
            }
            SettingsEdit::DecreasePostCardMaxWidth => {
                self.step_post_card_max_width(settings, -40.0);
                SettingsEffect::save()
            }
            SettingsEdit::ZeroPostCardMaxWidth => {
                self.set_zero_post_card_max_width(settings);
                SettingsEffect::save()
            }
            SettingsEdit::ResetPostCardMaxWidth => {
                self.reset_post_card_max_width(settings);
                SettingsEffect::save_ok("Reset post card max width to default.")
            }
            SettingsEdit::FilterCategorySelected(category) => {
                self.active_filter_category = category;
                SettingsEffect::none()
            }
            SettingsEdit::UpdatePostFilter {
                category,
                filter_text,
            } => {
                self.update_post_filter(settings, category, filter_text);
                SettingsEffect {
                    save_settings: true,
                    recompile_filters: true,
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::ClearFilterCategory(category) => {
                self.clear_filter_category(settings, &category);
                SettingsEffect {
                    save_settings: true,
                    recompile_filters: true,
                    status: Some(Ok(format!("Cleared '{}' filter rules.", category))),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::SavePostFilters => SettingsEffect {
                save_settings: true,
                recompile_filters: true,
                status: Some(Ok("Saved post filters.".to_string())),
                ..SettingsEffect::none()
            },
            SettingsEdit::PassTokenChanged(val) => {
                self.pass_token_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::PassPinChanged(val) => {
                self.pass_pin_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::PassLoginCompleted(result) => {
                let err_msg = result.as_ref().err().cloned();
                if self.apply_pass_auth_outcome(cookie_store, result) {
                    SettingsEffect {
                        save_cookies: true,
                        status: Some(Ok(
                            "Authenticated 4chan Pass and saved session cookies.".to_string(),
                        )),
                        ..SettingsEffect::none()
                    }
                } else if let Some(err) = err_msg {
                    SettingsEffect::err(err)
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::RawCookieInputChanged(val) => {
                self.raw_cookie_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::ImportRawCookies => {
                if self.raw_cookie_input.trim().is_empty() {
                    return SettingsEffect::err(
                        "Paste a Cookie header, 4chan_pass value, or Request Headers / Request Cookies JSON first.",
                    );
                }
                if self.apply_imported_cookies(cookie_store) {
                    SettingsEffect {
                        save_cookies: true,
                        status: Some(Ok("Imported authentication cookies.".to_string())),
                        ..SettingsEffect::none()
                    }
                } else {
                    SettingsEffect::err("No valid cookies or headers found in input.")
                }
            }
            SettingsEdit::ClearCookies => {
                self.clear_all_cookies(cookie_store);
                SettingsEffect {
                    save_cookies: true,
                    status: Some(Ok(
                        "Cleared all stored authentication cookies.".to_string()
                    )),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::DefaultNameChanged(val) => {
                self.update_default_name(settings, val);
                SettingsEffect::save()
            }
            SettingsEdit::DeletionPasswordChanged(val) => {
                self.update_deletion_password(settings, val);
                SettingsEffect::save()
            }
            SettingsEdit::SavePostingDefaults => {
                self.save_posting_defaults(settings);
                SettingsEffect::save_ok("Saved posting defaults.")
            }
            SettingsEdit::SiteNameChanged(val) => {
                self.site_name_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::SiteApiBaseChanged(val) => {
                self.site_api_base_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::SiteImageBaseChanged(val) => {
                self.site_image_base_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::SiteStaticBaseChanged(val) => {
                self.site_static_base_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::SiteSysBaseChanged(val) => {
                self.site_sys_base_input = val;
                SettingsEffect::none()
            }
            SettingsEdit::SaveSiteConfig => {
                let site = self.apply_site_config(settings);
                SettingsEffect {
                    save_settings: true,
                    rebind_client: true,
                    status: Some(Ok(format!(
                        "Saved ChanSite '{}' ({}).",
                        site.name, site.api_base
                    ))),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::ResetSiteConfig => {
                let site = self.reset_site_config(settings);
                SettingsEffect {
                    save_settings: true,
                    rebind_client: true,
                    status: Some(Ok(format!(
                        "Reset ChanSite endpoints to default ({}).",
                        site.name
                    ))),
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::ToggleEnforceRateLimits => {
                settings.enforce_rate_limits = !settings.enforce_rate_limits;
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::ChanApiMinIntervalInputChanged(val) => {
                self.chan_api_min_interval_input = val;
                if self.apply_chan_api_min_interval_input(settings) {
                    SettingsEffect::save_rate_limits()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreaseChanApiMinInterval => {
                self.step_chan_api_min_interval(settings, 50);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::DecreaseChanApiMinInterval => {
                self.step_chan_api_min_interval(settings, -50);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::ResetChanApiMinInterval => {
                settings.chan_api_min_interval_ms = DEFAULT_CHAN_API_MIN_INTERVAL_MS;
                self.chan_api_min_interval_input = DEFAULT_CHAN_API_MIN_INTERVAL_MS.to_string();
                SettingsEffect::save_rate_limits_ok("Reset ChanSite API min interval to 1050ms.")
            }
            SettingsEdit::ChanMediaMaxConcurrentInputChanged(val) => {
                self.chan_media_max_concurrent_input = val;
                if self.apply_chan_media_max_concurrent_input(settings) {
                    SettingsEffect::save_rate_limits()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreaseChanMediaMaxConcurrent => {
                self.step_chan_media_max_concurrent(settings, 1);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::DecreaseChanMediaMaxConcurrent => {
                self.step_chan_media_max_concurrent(settings, -1);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::ResetChanMediaMaxConcurrent => {
                settings.chan_media_max_concurrent = DEFAULT_CHAN_MEDIA_MAX_CONCURRENT;
                self.chan_media_max_concurrent_input =
                    DEFAULT_CHAN_MEDIA_MAX_CONCURRENT.to_string();
                SettingsEffect::save_rate_limits_ok("Reset ChanSite media concurrency to 6.")
            }
            SettingsEdit::ArchiveApiMinIntervalInputChanged(val) => {
                self.archive_api_min_interval_input = val;
                if self.apply_archive_api_min_interval_input(settings) {
                    SettingsEffect::save_rate_limits()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreaseArchiveApiMinInterval => {
                self.step_archive_api_min_interval(settings, 100);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::DecreaseArchiveApiMinInterval => {
                self.step_archive_api_min_interval(settings, -100);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::ResetArchiveApiMinInterval => {
                settings.archive_api_min_interval_ms = DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS;
                self.archive_api_min_interval_input =
                    DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS.to_string();
                SettingsEffect::save_rate_limits_ok(
                    "Reset ExternalArchive API min interval to 1500ms.",
                )
            }
            SettingsEdit::ArchiveMediaMaxConcurrentInputChanged(val) => {
                self.archive_media_max_concurrent_input = val;
                if self.apply_archive_media_max_concurrent_input(settings) {
                    SettingsEffect::save_rate_limits()
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::IncreaseArchiveMediaMaxConcurrent => {
                self.step_archive_media_max_concurrent(settings, 1);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::DecreaseArchiveMediaMaxConcurrent => {
                self.step_archive_media_max_concurrent(settings, -1);
                SettingsEffect::save_rate_limits()
            }
            SettingsEdit::ResetArchiveMediaMaxConcurrent => {
                settings.archive_media_max_concurrent = DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT;
                self.archive_media_max_concurrent_input =
                    DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT.to_string();
                SettingsEffect::save_rate_limits_ok(
                    "Reset ExternalArchive media concurrency to 3.",
                )
            }
            SettingsEdit::ResetRateLimits => {
                self.reset_rate_limits(settings);
                SettingsEffect::save_rate_limits_ok(
                    "Reset network rate limits and concurrency to defaults.",
                )
            }
            SettingsEdit::ToggleShowArchiveSubposts => {
                settings.show_archive_subposts = !settings.show_archive_subposts;
                SettingsEffect {
                    save_settings: true,
                    sync_archive_subpost_visibility: true,
                    ..SettingsEffect::none()
                }
            }
            SettingsEdit::SelectExternalArchiveProvider(id) => {
                self.selected_archive_provider_id = id;
                self.sync_external_archive_inputs(settings);
                SettingsEffect::none()
            }
            SettingsEdit::ToggleSelectedArchiveProviderEnabled => {
                if let Some(p) = settings
                    .external_archives
                    .iter_mut()
                    .find(|p| p.id == self.selected_archive_provider_id)
                {
                    p.enabled = !p.enabled;
                    let msg = format!(
                        "{} ExternalArchive '{}'.",
                        if p.enabled { "Enabled" } else { "Disabled" },
                        p.name
                    );
                    SettingsEffect::save_archives_ok(msg)
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::MoveSelectedArchiveProviderUp => {
                if let Some(idx) = settings
                    .external_archives
                    .iter()
                    .position(|p| p.id == self.selected_archive_provider_id)
                    && idx > 0
                {
                    settings.external_archives.swap(idx, idx - 1);
                    SettingsEffect::save_archives_ok(format!(
                        "Moved '{}' to priority #{}.",
                        settings.external_archives[idx - 1].name,
                        idx
                    ))
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::MoveSelectedArchiveProviderDown => {
                if let Some(idx) = settings
                    .external_archives
                    .iter()
                    .position(|p| p.id == self.selected_archive_provider_id)
                    && idx + 1 < settings.external_archives.len()
                {
                    settings.external_archives.swap(idx, idx + 1);
                    SettingsEffect::save_archives_ok(format!(
                        "Moved '{}' to priority #{}.",
                        settings.external_archives[idx + 1].name,
                        idx + 2
                    ))
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::SelectedArchiveNameChanged(v) => {
                self.selected_archive_name_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::SelectedArchiveBaseUrlChanged(v) => {
                self.selected_archive_base_url_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::SelectedArchiveBoardsChanged(v) => {
                self.selected_archive_boards_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::SelectedArchiveFilesChanged(v) => {
                self.selected_archive_files_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::SelectedArchiveIntervalOverrideChanged(v) => {
                self.selected_archive_interval_override_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::SaveSelectedArchiveProvider => {
                let raw_base = self.selected_archive_base_url_input.trim().to_string();
                let derived_dom = extract_domain_from_url(&raw_base);
                if derived_dom.is_empty() {
                    return SettingsEffect::err(
                        "Please enter a valid Base URL or domain for the ExternalArchive provider.",
                    );
                }
                let override_ms = if self
                    .selected_archive_interval_override_input
                    .trim()
                    .is_empty()
                {
                    None
                } else {
                    match self
                        .selected_archive_interval_override_input
                        .trim()
                        .parse::<u64>()
                    {
                        Ok(ms) => Some(AppSettings::clamp_api_min_interval_ms(ms)),
                        Err(_) => {
                            return SettingsEffect::err(
                                "Interval override must be an integer in milliseconds (or blank for default).",
                            );
                        }
                    }
                };
                if let Some(p) = settings
                    .external_archives
                    .iter_mut()
                    .find(|p| p.id == self.selected_archive_provider_id)
                {
                    let prev_base_host = extract_domain_from_url(&p.base_url);
                    p.name = self.selected_archive_name_input.trim().to_string();
                    p.base_url = raw_base;
                    if prev_base_host.eq_ignore_ascii_case(&p.domain) || p.domain.is_empty() {
                        p.domain = derived_dom;
                    }
                    p.boards = parse_board_csv(&self.selected_archive_boards_input);
                    p.files = parse_board_csv(&self.selected_archive_files_input);
                    p.min_interval_ms_override = override_ms;
                    p.normalize(MIN_API_MIN_INTERVAL_MS, MAX_API_MIN_INTERVAL_MS);
                    let saved_name = p.name.clone();
                    let saved_domain = p.domain.clone();
                    self.sync_external_archive_inputs(settings);
                    SettingsEffect::save_archives_ok(format!(
                        "Saved ExternalArchive '{saved_name}' ({saved_domain})."
                    ))
                } else {
                    SettingsEffect::err("Select an ExternalArchive provider to save.")
                }
            }
            SettingsEdit::DeleteSelectedArchiveProvider => {
                if let Some(idx) = settings
                    .external_archives
                    .iter()
                    .position(|p| p.id == self.selected_archive_provider_id)
                {
                    let removed = settings.external_archives.remove(idx);
                    self.sync_external_archive_inputs(settings);
                    SettingsEffect::save_archives_ok(format!(
                        "Deleted ExternalArchive '{}'.",
                        removed.name
                    ))
                } else {
                    SettingsEffect::none()
                }
            }
            SettingsEdit::NewArchiveNameChanged(v) => {
                self.new_archive_name_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::NewArchiveBaseUrlChanged(v) => {
                self.new_archive_base_url_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::NewArchiveBoardsChanged(v) => {
                self.new_archive_boards_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::NewArchiveFilesChanged(v) => {
                self.new_archive_files_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::AddCustomArchiveProvider => {
                let raw_base = self.new_archive_base_url_input.trim().to_string();
                let domain = extract_domain_from_url(&raw_base);
                if domain.is_empty() {
                    return SettingsEffect::err(
                        "Enter a Base URL (e.g. https://archive.example.org) to add a custom FoolFuuka archive.",
                    );
                }
                let boards = parse_board_csv(&self.new_archive_boards_input);
                let files = if self.new_archive_files_input.trim().is_empty() {
                    boards.clone()
                } else {
                    parse_board_csv(&self.new_archive_files_input)
                };
                let id = unique_provider_id(&settings.external_archives, &domain);
                let name = if self.new_archive_name_input.trim().is_empty() {
                    domain.clone()
                } else {
                    self.new_archive_name_input.trim().to_string()
                };
                let mut provider = ExternalArchiveProvider {
                    id: id.clone(),
                    name: name.clone(),
                    domain: domain.clone(),
                    base_url: raw_base,
                    kind: ExternalArchiveKind::FoolFuuka,
                    enabled: true,
                    boards,
                    files,
                    min_interval_ms_override: None,
                };
                provider.normalize(MIN_API_MIN_INTERVAL_MS, MAX_API_MIN_INTERVAL_MS);
                settings.external_archives.push(provider);
                self.selected_archive_provider_id = id;
                self.new_archive_name_input.clear();
                self.new_archive_base_url_input.clear();
                self.new_archive_boards_input.clear();
                self.new_archive_files_input.clear();
                self.sync_external_archive_inputs(settings);
                SettingsEffect::save_archives_ok(format!(
                    "Added custom FoolFuuka ExternalArchive '{name}' ({domain})."
                ))
            }
            SettingsEdit::ResetExternalArchiveProviders => {
                settings.external_archives = default_external_archive_providers();
                self.selected_archive_provider_id = settings
                    .external_archives
                    .first()
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                self.sync_external_archive_inputs(settings);
                SettingsEffect::save_archives_ok(
                    "Reset ExternalArchive providers to built-in FoolFuuka defaults.",
                )
            }
            SettingsEdit::ArchivesJsonPathChanged(v) => {
                self.archives_json_path_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::ImportArchivesJsonRaw {
                raw_json,
                clear_paste_input,
            } => match import_4chan_x_archives_json(
                &mut settings.external_archives,
                &raw_json,
                MIN_API_MIN_INTERVAL_MS,
                MAX_API_MIN_INTERVAL_MS,
            ) {
                Ok(report) => {
                    if clear_paste_input {
                        self.archives_json_paste_input.clear();
                    }
                    self.sync_external_archive_inputs(settings);
                    SettingsEffect::save_archives_ok(report.summary_message())
                }
                Err(e) => SettingsEffect::err(e),
            },
            SettingsEdit::ArchivesJsonPasteChanged(v) => {
                self.archives_json_paste_input = v;
                SettingsEffect::none()
            }
            SettingsEdit::ImportArchivesJsonPasted => {
                let raw_json = self.archives_json_paste_input.clone();
                self.apply_edit(
                    settings,
                    cookie_store,
                    default_storage,
                    default_screenshots,
                    SettingsEdit::ImportArchivesJsonRaw {
                        raw_json,
                        clear_paste_input: true,
                    },
                )
            }
            SettingsEdit::ClearArchivesJsonPaste => {
                self.archives_json_paste_input.clear();
                SettingsEffect::none()
            }
        }
    }
}

/// Side-effect summary returned by [`ChanSettingsState::apply_edit`] so the GUI layer can
/// persist settings/cookies, rebind `ArchiveStore`/`ChanClient`, recompile filters, and publish
/// status feedback through one funnel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsEffect {
    pub save_settings: bool,
    pub save_cookies: bool,
    pub recompile_filters: bool,
    pub rebind_archive: bool,
    pub rebind_client: bool,
    pub update_rate_limits: bool,
    pub sync_external_archives: bool,
    pub sync_archive_subpost_visibility: bool,
    pub ensure_dirs: Vec<PathBuf>,
    pub status: Option<Result<String, String>>,
}

impl SettingsEffect {
    pub const fn none() -> Self {
        Self {
            save_settings: false,
            save_cookies: false,
            recompile_filters: false,
            rebind_archive: false,
            rebind_client: false,
            update_rate_limits: false,
            sync_external_archives: false,
            sync_archive_subpost_visibility: false,
            ensure_dirs: Vec::new(),
            status: None,
        }
    }

    pub fn save_rate_limits() -> Self {
        Self {
            save_settings: true,
            update_rate_limits: true,
            ..Self::none()
        }
    }

    pub fn save_rate_limits_ok(msg: impl Into<String>) -> Self {
        Self {
            save_settings: true,
            update_rate_limits: true,
            status: Some(Ok(msg.into())),
            ..Self::none()
        }
    }

    pub fn save_archives_ok(msg: impl Into<String>) -> Self {
        Self {
            save_settings: true,
            update_rate_limits: true,
            sync_external_archives: true,
            status: Some(Ok(msg.into())),
            ..Self::none()
        }
    }

    pub fn save() -> Self {
        Self {
            save_settings: true,
            ..Self::none()
        }
    }

    pub fn save_ok(msg: impl Into<String>) -> Self {
        Self {
            save_settings: true,
            status: Some(Ok(msg.into())),
            ..Self::none()
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            status: Some(Err(msg.into())),
            ..Self::none()
        }
    }
}

/// Toolkit-free synchronous settings transition handled by [`ChanSettingsState::apply_edit`].
#[derive(Debug, Clone)]
pub enum SettingsEdit {
    StorageInputChanged(String),
    StorageDirectoryPicked(Option<PathBuf>),
    SaveStorageDirectory,
    ResetStorageDirectoryToDefault,
    ToggleAutoArchive,
    ToggleAutoUpdate,
    ToggleAutoScrollAtBottom,
    ToggleAutoScrollBackgroundAtBottom,
    ToggleScreenshotSaveToArchive,
    ToggleScreenshotCopyToClipboard,
    ScreenshotStorageModeSelected(ScreenshotStorageMode),
    ScreenshotsInputChanged(String),
    ScreenshotsDirectoryPicked(Option<PathBuf>),
    SaveScreenshotsDirectory,
    ResetScreenshotsDirectoryToDefault,
    ScreenshotThreadTemplateChanged(String),
    ScreenshotContainerTemplateChanged(String),
    ScreenshotTargetSingleChanged(String),
    ScreenshotTargetSelectedChanged(String),
    ScreenshotTargetFullChanged(String),
    SaveScreenshotFilenameConfig,
    ResetScreenshotFilenameConfig,
    AutoUpdateIntervalInputChanged(String),
    IncreaseAutoUpdateInterval,
    DecreaseAutoUpdateInterval,
    ResetAutoUpdateInterval,
    PostFontSizeInputChanged(String),
    IncreasePostFontSize,
    DecreasePostFontSize,
    ResetPostFontSize,
    OpCommentMaxHeightInputChanged(String),
    IncreaseOpCommentMaxHeight,
    DecreaseOpCommentMaxHeight,
    ResetOpCommentMaxHeight,
    PostCardWidthModeSelected(PostCardWidthMode),
    GalleryLayoutModeSelected(GalleryLayoutMode),
    PostCardMaxWidthInputChanged(String),
    IncreasePostCardMaxWidth,
    DecreasePostCardMaxWidth,
    ZeroPostCardMaxWidth,
    ResetPostCardMaxWidth,
    FilterCategorySelected(String),
    UpdatePostFilter {
        category: String,
        filter_text: String,
    },
    ClearFilterCategory(String),
    SavePostFilters,
    PassTokenChanged(String),
    PassPinChanged(String),
    PassLoginCompleted(Result<crate::model::api::PassAuthOutcome, String>),
    RawCookieInputChanged(String),
    ImportRawCookies,
    ClearCookies,
    DefaultNameChanged(String),
    DeletionPasswordChanged(String),
    SavePostingDefaults,
    SiteNameChanged(String),
    SiteApiBaseChanged(String),
    SiteImageBaseChanged(String),
    SiteStaticBaseChanged(String),
    SiteSysBaseChanged(String),
    SaveSiteConfig,
    ResetSiteConfig,
    ToggleEnforceRateLimits,
    ChanApiMinIntervalInputChanged(String),
    IncreaseChanApiMinInterval,
    DecreaseChanApiMinInterval,
    ResetChanApiMinInterval,
    ChanMediaMaxConcurrentInputChanged(String),
    IncreaseChanMediaMaxConcurrent,
    DecreaseChanMediaMaxConcurrent,
    ResetChanMediaMaxConcurrent,
    ArchiveApiMinIntervalInputChanged(String),
    IncreaseArchiveApiMinInterval,
    DecreaseArchiveApiMinInterval,
    ResetArchiveApiMinInterval,
    ArchiveMediaMaxConcurrentInputChanged(String),
    IncreaseArchiveMediaMaxConcurrent,
    DecreaseArchiveMediaMaxConcurrent,
    ResetArchiveMediaMaxConcurrent,
    ResetRateLimits,
    ToggleShowArchiveSubposts,
    SelectExternalArchiveProvider(String),
    ToggleSelectedArchiveProviderEnabled,
    MoveSelectedArchiveProviderUp,
    MoveSelectedArchiveProviderDown,
    SelectedArchiveNameChanged(String),
    SelectedArchiveBaseUrlChanged(String),
    SelectedArchiveBoardsChanged(String),
    SelectedArchiveFilesChanged(String),
    SelectedArchiveIntervalOverrideChanged(String),
    SaveSelectedArchiveProvider,
    DeleteSelectedArchiveProvider,
    NewArchiveNameChanged(String),
    NewArchiveBaseUrlChanged(String),
    NewArchiveBoardsChanged(String),
    NewArchiveFilesChanged(String),
    AddCustomArchiveProvider,
    ResetExternalArchiveProviders,
    ArchivesJsonPathChanged(String),
    ImportArchivesJsonRaw {
        raw_json: String,
        clear_paste_input: bool,
    },
    ArchivesJsonPasteChanged(String),
    ImportArchivesJsonPasted,
    ClearArchivesJsonPaste,
}

/// Toolkit-free settings message emitted by [`chan_settings_section_spec`] and handled by `ChanPlugin`.
#[derive(Debug, Clone)]
pub enum SettingsMessage {
    StorageInputChanged(String),
    SaveStorageDirectory,
    BrowseStorageDirectory,
    StorageDirectoryPicked(Option<PathBuf>),
    ResetStorageDirectoryToDefault,
    OpenStorageDirectoryInFileManager,
    ToggleAutoArchive,
    ToggleAutoUpdate,
    ToggleAutoScrollAtBottom,
    ToggleAutoScrollBackgroundAtBottom,
    ToggleScreenshotSaveToArchive,
    ToggleScreenshotCopyToClipboard,
    ScreenshotStorageModeSelected(ScreenshotStorageMode),
    ScreenshotsInputChanged(String),
    SaveScreenshotsDirectory,
    BrowseScreenshotsDirectory,
    ScreenshotsDirectoryPicked(Option<PathBuf>),
    ResetScreenshotsDirectoryToDefault,
    OpenScreenshotsDirectoryInFileManager,
    ScreenshotThreadTemplateChanged(String),
    ScreenshotContainerTemplateChanged(String),
    ScreenshotTargetSingleChanged(String),
    ScreenshotTargetSelectedChanged(String),
    ScreenshotTargetFullChanged(String),
    SaveScreenshotFilenameConfig,
    ResetScreenshotFilenameConfig,
    AutoUpdateIntervalInputChanged(String),
    IncreaseAutoUpdateInterval,
    DecreaseAutoUpdateInterval,
    ResetAutoUpdateInterval,
    PostFontSizeInputChanged(String),
    IncreasePostFontSize,
    DecreasePostFontSize,
    ResetPostFontSize,
    OpCommentMaxHeightInputChanged(String),
    IncreaseOpCommentMaxHeight,
    DecreaseOpCommentMaxHeight,
    ResetOpCommentMaxHeight,
    PostCardWidthModeSelected(PostCardWidthMode),
    GalleryLayoutModeSelected(GalleryLayoutMode),
    PostCardMaxWidthInputChanged(String),
    IncreasePostCardMaxWidth,
    DecreasePostCardMaxWidth,
    ZeroPostCardMaxWidth,
    ResetPostCardMaxWidth,
    FilterCategorySelected(String),
    UpdatePostFilter {
        category: String,
        filter_text: String,
    },
    ClearFilterCategory(String),
    SavePostFilters,
    PassTokenChanged(String),
    PassPinChanged(String),
    LoginPass,
    PassLoginCompleted(Result<crate::model::api::PassAuthOutcome, String>),
    RawCookieInputChanged(String),
    ImportRawCookies,
    OpenEmailVerificationSignIn,
    ClearCookies,
    DefaultNameChanged(String),
    DeletionPasswordChanged(String),
    SavePostingDefaults,
    SiteNameChanged(String),
    SiteApiBaseChanged(String),
    SiteImageBaseChanged(String),
    SiteStaticBaseChanged(String),
    SiteSysBaseChanged(String),
    SaveSiteConfig,
    ResetSiteConfig,
    ToggleEnforceRateLimits,
    ChanApiMinIntervalInputChanged(String),
    IncreaseChanApiMinInterval,
    DecreaseChanApiMinInterval,
    ResetChanApiMinInterval,
    ChanMediaMaxConcurrentInputChanged(String),
    IncreaseChanMediaMaxConcurrent,
    DecreaseChanMediaMaxConcurrent,
    ResetChanMediaMaxConcurrent,
    ArchiveApiMinIntervalInputChanged(String),
    IncreaseArchiveApiMinInterval,
    DecreaseArchiveApiMinInterval,
    ResetArchiveApiMinInterval,
    ArchiveMediaMaxConcurrentInputChanged(String),
    IncreaseArchiveMediaMaxConcurrent,
    DecreaseArchiveMediaMaxConcurrent,
    ResetArchiveMediaMaxConcurrent,
    ResetRateLimits,
    ToggleShowArchiveSubposts,
    SelectExternalArchiveProvider(String),
    ToggleSelectedArchiveProviderEnabled,
    MoveSelectedArchiveProviderUp,
    MoveSelectedArchiveProviderDown,
    SelectedArchiveNameChanged(String),
    SelectedArchiveBaseUrlChanged(String),
    SelectedArchiveBoardsChanged(String),
    SelectedArchiveFilesChanged(String),
    SelectedArchiveIntervalOverrideChanged(String),
    SaveSelectedArchiveProvider,
    DeleteSelectedArchiveProvider,
    NewArchiveNameChanged(String),
    NewArchiveBaseUrlChanged(String),
    NewArchiveBoardsChanged(String),
    NewArchiveFilesChanged(String),
    AddCustomArchiveProvider,
    ResetExternalArchiveProviders,
    ArchivesJsonPathChanged(String),
    ArchivesJsonFilePicked(Option<PathBuf>),
    ImportArchivesJsonFromFile,
    ArchivesJsonFileLoaded {
        path: PathBuf,
        result: Result<String, String>,
    },
    ArchivesJsonPasteChanged(String),
    ImportArchivesJsonPasted,
    ClearArchivesJsonPaste,
    PasteDomainCookiesFromClipboard {
        domain: String,
    },
    ImportDomainCookiesFromBrowser {
        domain: String,
    },
    OpenPrivacySettings,
}

fn domain_cookie_status_badge(
    label_prefix: &str,
    domain: &str,
    status: Option<&DomainCookieStatus>,
) -> bough_runtime::SettingsBadgeSpec {
    use bough_runtime::{SettingsBadgeSpec, SettingsTone};

    let st = status.cloned().unwrap_or_default();
    if st.is_cf_challenged {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: ⚠ CF Challenge ({domain})"),
            SettingsTone::Danger,
        )
    } else if st.has_cf_clearance && st.has_unverified_ua {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: ⚠ Unmatched UA ({domain})"),
            SettingsTone::Warning,
        )
    } else if st.has_cf_clearance {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: ✓ cf_clearance ({domain})"),
            SettingsTone::Success,
        )
    } else if st.cookie_count > 0 {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: ✓ {} Cookie(s) ({domain})", st.cookie_count),
            SettingsTone::Info,
        )
    } else {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: ○ No Cookies ({domain})"),
            SettingsTone::Muted,
        )
    }
}

/// Builds the 100% declarative [`bough_runtime::SettingsSectionSpec`] for any of the six
/// `ChanPlugin` settings sections (`general`, `auth`, `storage`, `external_archives`, `screenshots`, `filters`).
pub fn chan_settings_section_spec(
    section_id: &str,
    state: &ChanSettingsState<String>,
    settings: &AppSettings,
    default_storage_dir: &Path,
    default_screenshots_dir: &Path,
) -> bough_runtime::SettingsSectionSpec<SettingsMessage> {
    match section_id {
        "auth" => build_auth_section_spec(state, settings),
        "storage" => build_storage_section_spec(state, settings, default_storage_dir),
        "external_archives" => build_external_archives_section_spec(state, settings),
        "screenshots" => build_screenshots_section_spec(state, settings, default_screenshots_dir),
        "filters" => build_filters_section_spec(state, settings),
        _ => build_general_section_spec(state, settings),
    }
}

fn build_external_archives_section_spec(
    state: &ChanSettingsState<String>,
    settings: &AppSettings,
) -> bough_runtime::SettingsSectionSpec<SettingsMessage> {
    use bough_runtime::{
        SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsControlSpec,
        SettingsInlineInput, SettingsSectionSpec, SettingsTone,
    };

    let eff_chan_ms = settings.effective_chan_api_min_interval_ms();
    let eff_chan_conc = settings.effective_chan_media_max_concurrent();
    let eff_arch_ms = settings.effective_archive_api_min_interval_ms();
    let eff_arch_conc = settings.effective_archive_media_max_concurrent();

    let is_modified = !settings.enforce_rate_limits
        || eff_chan_ms != DEFAULT_CHAN_API_MIN_INTERVAL_MS
        || eff_chan_conc != DEFAULT_CHAN_MEDIA_MAX_CONCURRENT
        || eff_arch_ms != DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS
        || eff_arch_conc != DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT;

    let status_badge = if settings.enforce_rate_limits {
        SettingsBadgeSpec::new(
            "✓ Enforcing Per-Origin Pacing",
            SettingsTone::Success,
        )
    } else {
        SettingsBadgeSpec::new(
            "⚡ Bypassing Client Spacing (429 Retry-After Active)",
            SettingsTone::Warning,
        )
    };

    let mut pacing_card = SettingsCardSpec::new(
        "Request Rate Limiting & Concurrency",
        vec![
            SettingsControlSpec::StatusBadges {
                badges: vec![
                    status_badge,
                    SettingsBadgeSpec::new("Interactive > Background Lanes", SettingsTone::Muted),
                    SettingsBadgeSpec::new("In-Flight Thread Coalescing", SettingsTone::Muted),
                ],
            },
            SettingsControlSpec::toggle(
                "Enforce Request Rate Limits",
                Some(
                    "Pace API JSON requests and bound CDN concurrency per origin (disabling bypasses client spacing delays while preserving HTTP 429 / 503 Retry-After backoff)."
                        .to_string(),
                ),
                settings.enforce_rate_limits,
                |_| SettingsMessage::ToggleEnforceRateLimits,
            ),
            SettingsControlSpec::Stepper {
                label: "ChanSite API Min Interval".to_string(),
                description: Some(
                    "Minimum spacing in milliseconds between live imageboard JSON API requests (default 1050ms; repeated background polls of the same thread also enforce >= 10s)."
                        .to_string(),
                ),
                value_display: format!("{eff_chan_ms}ms"),
                inline_input: Some(SettingsInlineInput::new(
                    &state.chan_api_min_interval_input,
                    "1050",
                    64.0,
                    SettingsMessage::ChanApiMinIntervalInputChanged,
                )),
                decrement_label: "−50ms".to_string(),
                on_decrement: (eff_chan_ms > MIN_API_MIN_INTERVAL_MS)
                    .then_some(SettingsMessage::DecreaseChanApiMinInterval),
                increment_label: "+50ms".to_string(),
                on_increment: (eff_chan_ms < MAX_API_MIN_INTERVAL_MS)
                    .then_some(SettingsMessage::IncreaseChanApiMinInterval),
                extra_chips: Vec::new(),
                reset: (eff_chan_ms != DEFAULT_CHAN_API_MIN_INTERVAL_MS).then(|| {
                    SettingsButtonSpec::chip("Reset", SettingsMessage::ResetChanApiMinInterval)
                }),
            },
            SettingsControlSpec::Stepper {
                label: "ChanSite Media Max Concurrent".to_string(),
                description: Some(
                    "Maximum simultaneous thumbnail and original media downloads from the primary imageboard CDN (default 6)."
                        .to_string(),
                ),
                value_display: format!("{eff_chan_conc}"),
                inline_input: Some(SettingsInlineInput::new(
                    &state.chan_media_max_concurrent_input,
                    "6",
                    48.0,
                    SettingsMessage::ChanMediaMaxConcurrentInputChanged,
                )),
                decrement_label: "−1".to_string(),
                on_decrement: (eff_chan_conc > MIN_MEDIA_MAX_CONCURRENT)
                    .then_some(SettingsMessage::DecreaseChanMediaMaxConcurrent),
                increment_label: "+1".to_string(),
                on_increment: (eff_chan_conc < MAX_MEDIA_MAX_CONCURRENT)
                    .then_some(SettingsMessage::IncreaseChanMediaMaxConcurrent),
                extra_chips: Vec::new(),
                reset: (eff_chan_conc != DEFAULT_CHAN_MEDIA_MAX_CONCURRENT).then(|| {
                    SettingsButtonSpec::chip("Reset", SettingsMessage::ResetChanMediaMaxConcurrent)
                }),
            },
            SettingsControlSpec::Stepper {
                label: "ExternalArchive API Min Interval".to_string(),
                description: Some(
                    "Default minimum spacing in milliseconds per third-party ExternalArchive JSON API domain (default 1500ms, burst 2)."
                        .to_string(),
                ),
                value_display: format!("{eff_arch_ms}ms"),
                inline_input: Some(SettingsInlineInput::new(
                    &state.archive_api_min_interval_input,
                    "1500",
                    64.0,
                    SettingsMessage::ArchiveApiMinIntervalInputChanged,
                )),
                decrement_label: "−100ms".to_string(),
                on_decrement: (eff_arch_ms > MIN_API_MIN_INTERVAL_MS)
                    .then_some(SettingsMessage::DecreaseArchiveApiMinInterval),
                increment_label: "+100ms".to_string(),
                on_increment: (eff_arch_ms < MAX_API_MIN_INTERVAL_MS)
                    .then_some(SettingsMessage::IncreaseArchiveApiMinInterval),
                extra_chips: Vec::new(),
                reset: (eff_arch_ms != DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS).then(|| {
                    SettingsButtonSpec::chip("Reset", SettingsMessage::ResetArchiveApiMinInterval)
                }),
            },
            SettingsControlSpec::Stepper {
                label: "ExternalArchive Media Max Concurrent".to_string(),
                description: Some(
                    "Maximum simultaneous thumbnail and media downloads per ExternalArchive host (default 3)."
                        .to_string(),
                ),
                value_display: format!("{eff_arch_conc}"),
                inline_input: Some(SettingsInlineInput::new(
                    &state.archive_media_max_concurrent_input,
                    "3",
                    48.0,
                    SettingsMessage::ArchiveMediaMaxConcurrentInputChanged,
                )),
                decrement_label: "−1".to_string(),
                on_decrement: (eff_arch_conc > MIN_MEDIA_MAX_CONCURRENT)
                    .then_some(SettingsMessage::DecreaseArchiveMediaMaxConcurrent),
                increment_label: "+1".to_string(),
                on_increment: (eff_arch_conc < MAX_MEDIA_MAX_CONCURRENT)
                    .then_some(SettingsMessage::IncreaseArchiveMediaMaxConcurrent),
                extra_chips: Vec::new(),
                reset: (eff_arch_conc != DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT).then(|| {
                    SettingsButtonSpec::chip(
                        "Reset",
                        SettingsMessage::ResetArchiveMediaMaxConcurrent,
                    )
                }),
            },
        ],
    )
    .with_subtitle(
        "Two-lane priority traffic coordinator separating JSON API spacing from concurrent media CDN transfers.",
    );

    if is_modified {
        pacing_card = pacing_card.with_reset("Reset Defaults", SettingsMessage::ResetRateLimits);
    }

    let subposts_card = SettingsCardSpec::new(
        "Archive Sub-Posts & Provenance",
        vec![SettingsControlSpec::toggle(
            "Show archive-only replies",
            Some(
                "Display FoolFuuka user comments posted directly onto third-party ExternalArchives (#num,subnum with an Archive badge)."
                    .to_string(),
            ),
            settings.show_archive_subposts,
            |_| SettingsMessage::ToggleShowArchiveSubposts,
        )],
    );

    let selected_idx = settings
        .external_archives
        .iter()
        .position(|p| p.id == state.selected_archive_provider_id)
        .or_else(|| (!settings.external_archives.is_empty()).then_some(0));
    let selected_provider = selected_idx.and_then(|idx| settings.external_archives.get(idx));

    let provider_choices: Vec<bough_runtime::SettingsChoiceOption<SettingsMessage>> = settings
        .external_archives
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let prefix = if p.enabled { "✓" } else { "○" };
            bough_runtime::SettingsChoiceOption::new(
                p.id.clone(),
                format!("#{} {} {}", i + 1, prefix, p.domain),
                Some(i) == selected_idx,
                SettingsMessage::SelectExternalArchiveProvider(p.id.clone()),
            )
            .with_badge(format!("{}b/{}f", p.boards.len(), p.files.len()))
        })
        .collect();

    let mut registry_controls = Vec::new();
    if !settings.external_archives.is_empty() {
        let cookie_badges: Vec<SettingsBadgeSpec> = settings
            .external_archives
            .iter()
            .map(|p| {
                let dom = p
                    .cookie_domain_spec()
                    .map(|s| s.primary_domain)
                    .unwrap_or_else(|| bough_core::normalize_cookie_domain(&p.domain));
                domain_cookie_status_badge(&p.name, &dom, state.domain_cookie_status.get(&dom))
            })
            .collect();
        registry_controls.push(SettingsControlSpec::StatusBadges {
            badges: cookie_badges,
        });
    }
    if !provider_choices.is_empty() {
        registry_controls.push(SettingsControlSpec::SegmentedChoices {
            label: Some("Prioritized Providers (queried in order on 404)".to_string()),
            description: Some(
                "Select a FoolFuuka ExternalArchive provider to inspect or edit its board/file coverage, priority order, or rate-limit override."
                    .to_string(),
            ),
            options: provider_choices,
            trailing_badges: Vec::new(),
            reset: None,
        });
    }

    let cookie_target_domain = selected_provider
        .and_then(|p| p.cookie_domain_spec().map(|s| s.primary_domain))
        .unwrap_or_else(|| settings.site.primary_cookie_domain());
    registry_controls.push(SettingsControlSpec::ButtonRow {
        label: Some("Cloudflare Clearance & Origin Cookies".to_string()),
        description: Some(
            "Import clearance cookies for the selected ExternalArchive provider or inspect per-origin cookies in Session & Privacy."
                .to_string(),
        ),
        buttons: vec![
            SettingsButtonSpec::secondary(
                "📋 Paste Cookies",
                SettingsMessage::PasteDomainCookiesFromClipboard {
                    domain: cookie_target_domain.clone(),
                },
            ),
            SettingsButtonSpec::secondary(
                "📥 Import from Browser",
                SettingsMessage::ImportDomainCookiesFromBrowser {
                    domain: cookie_target_domain,
                },
            ),
            SettingsButtonSpec::secondary(
                "🔒 Manage in Session & Privacy →",
                SettingsMessage::OpenPrivacySettings,
            ),
        ],
    });

    if let (Some(idx), Some(p)) = (selected_idx, selected_provider) {
        let can_up = idx > 0;
        let can_down = idx + 1 < settings.external_archives.len();
        let enabled_badge = if p.enabled {
            SettingsBadgeSpec::new(format!("#{} Enabled", idx + 1), SettingsTone::Success)
        } else {
            SettingsBadgeSpec::new(format!("#{} Disabled", idx + 1), SettingsTone::Warning)
        };
        registry_controls.push(SettingsControlSpec::StatusBadges {
            badges: vec![
                enabled_badge,
                SettingsBadgeSpec::muted(format!("Domain: {}", p.domain)),
                SettingsBadgeSpec::muted(format!("Boards: {}", p.boards.len())),
                SettingsBadgeSpec::muted(format!("Files: {}", p.files.len())),
            ],
        });
        registry_controls.push(SettingsControlSpec::ButtonRow {
            label: None,
            description: None,
            buttons: vec![
                SettingsButtonSpec::secondary(
                    if p.enabled { "Disable" } else { "Enable" },
                    SettingsMessage::ToggleSelectedArchiveProviderEnabled,
                ),
                if can_up {
                    SettingsButtonSpec::secondary(
                        "↑ Move Up",
                        SettingsMessage::MoveSelectedArchiveProviderUp,
                    )
                } else {
                    SettingsButtonSpec::disabled("↑ Move Up")
                },
                if can_down {
                    SettingsButtonSpec::secondary(
                        "↓ Move Down",
                        SettingsMessage::MoveSelectedArchiveProviderDown,
                    )
                } else {
                    SettingsButtonSpec::disabled("↓ Move Down")
                },
                SettingsButtonSpec::primary(
                    "Save Provider",
                    SettingsMessage::SaveSelectedArchiveProvider,
                ),
                SettingsButtonSpec::danger(
                    "Delete",
                    SettingsMessage::DeleteSelectedArchiveProvider,
                ),
            ],
        });
        registry_controls.push(SettingsControlSpec::TextInput {
            label: "Provider Name".to_string(),
            description: None,
            value: state.selected_archive_name_input.clone(),
            placeholder: "Desuarchive".to_string(),
            is_password: false,
            input_width: None,
            on_input: std::sync::Arc::new(SettingsMessage::SelectedArchiveNameChanged),
            on_submit: Some(SettingsMessage::SaveSelectedArchiveProvider),
            trailing_button: None,
            reset: None,
        });
        registry_controls.push(SettingsControlSpec::TextInput {
            label: "Base URL".to_string(),
            description: Some("FoolFuuka root URL exposing /_/api/chan/.".to_string()),
            value: state.selected_archive_base_url_input.clone(),
            placeholder: "https://desuarchive.org".to_string(),
            is_password: false,
            input_width: None,
            on_input: std::sync::Arc::new(SettingsMessage::SelectedArchiveBaseUrlChanged),
            on_submit: Some(SettingsMessage::SaveSelectedArchiveProvider),
            trailing_button: None,
            reset: None,
        });
        registry_controls.push(SettingsControlSpec::TextInput {
            label: "Boards (Text JSON)".to_string(),
            description: Some("Comma-separated board codes archived for posts/threads.".to_string()),
            value: state.selected_archive_boards_input.clone(),
            placeholder: "g, v, tv".to_string(),
            is_password: false,
            input_width: None,
            on_input: std::sync::Arc::new(SettingsMessage::SelectedArchiveBoardsChanged),
            on_submit: Some(SettingsMessage::SaveSelectedArchiveProvider),
            trailing_button: None,
            reset: None,
        });
        registry_controls.push(SettingsControlSpec::TextInput {
            label: "Files (Full Media)".to_string(),
            description: Some(
                "Comma-separated board codes with full-size media hosted on this archive."
                    .to_string(),
            ),
            value: state.selected_archive_files_input.clone(),
            placeholder: "g, tv".to_string(),
            is_password: false,
            input_width: None,
            on_input: std::sync::Arc::new(SettingsMessage::SelectedArchiveFilesChanged),
            on_submit: Some(SettingsMessage::SaveSelectedArchiveProvider),
            trailing_button: None,
            reset: None,
        });
        registry_controls.push(SettingsControlSpec::TextInput {
            label: "Min Interval Override (ms)".to_string(),
            description: Some(
                "Optional per-domain JSON spacing override in milliseconds (leave blank to use default)."
                    .to_string(),
            ),
            value: state.selected_archive_interval_override_input.clone(),
            placeholder: format!("{eff_arch_ms}"),
            is_password: false,
            input_width: Some(120.0),
            on_input: std::sync::Arc::new(SettingsMessage::SelectedArchiveIntervalOverrideChanged),
            on_submit: Some(SettingsMessage::SaveSelectedArchiveProvider),
            trailing_button: None,
            reset: None,
        });
    } else {
        registry_controls.push(SettingsControlSpec::InfoCallout {
            id: None,
            tone: SettingsTone::Muted,
            text: "No ExternalArchive providers configured. Add a custom FoolFuuka archive or reset defaults."
                .to_string(),
            trailing_button: None,
        });
    }

    let providers_modified = settings.external_archives != default_external_archive_providers();
    let mut registry_card = SettingsCardSpec::new("ExternalArchive Registry (FoolFuuka)", registry_controls)
        .with_subtitle(
            "Ordered fallback registry queried for cold-404 recovery, warm-404 tail catch-up, and cross-thread deadlinks.",
        );
    if providers_modified {
        registry_card = registry_card.with_reset(
            "Reset Built-In Providers",
            SettingsMessage::ResetExternalArchiveProviders,
        );
    }

    let add_custom_card = SettingsCardSpec::new(
        "Add Custom FoolFuuka Archive",
        vec![
            SettingsControlSpec::TextInput {
                label: "Name".to_string(),
                description: None,
                value: state.new_archive_name_input.clone(),
                placeholder: "My FoolFuuka Mirror".to_string(),
                is_password: false,
                input_width: None,
                on_input: std::sync::Arc::new(SettingsMessage::NewArchiveNameChanged),
                on_submit: Some(SettingsMessage::AddCustomArchiveProvider),
                trailing_button: None,
                reset: None,
            },
            SettingsControlSpec::TextInput {
                label: "Base URL".to_string(),
                description: None,
                value: state.new_archive_base_url_input.clone(),
                placeholder: "https://archive.example.org".to_string(),
                is_password: false,
                input_width: None,
                on_input: std::sync::Arc::new(SettingsMessage::NewArchiveBaseUrlChanged),
                on_submit: Some(SettingsMessage::AddCustomArchiveProvider),
                trailing_button: None,
                reset: None,
            },
            SettingsControlSpec::TextInput {
                label: "Boards".to_string(),
                description: None,
                value: state.new_archive_boards_input.clone(),
                placeholder: "g, sci, v".to_string(),
                is_password: false,
                input_width: None,
                on_input: std::sync::Arc::new(SettingsMessage::NewArchiveBoardsChanged),
                on_submit: Some(SettingsMessage::AddCustomArchiveProvider),
                trailing_button: None,
                reset: None,
            },
            SettingsControlSpec::TextInput {
                label: "Files (optional — defaults to Boards)".to_string(),
                description: None,
                value: state.new_archive_files_input.clone(),
                placeholder: "Leave blank to match Boards".to_string(),
                is_password: false,
                input_width: None,
                on_input: std::sync::Arc::new(SettingsMessage::NewArchiveFilesChanged),
                on_submit: Some(SettingsMessage::AddCustomArchiveProvider),
                trailing_button: None,
                reset: None,
            },
            SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![SettingsButtonSpec::primary(
                    "+ Add Provider",
                    SettingsMessage::AddCustomArchiveProvider,
                )],
            },
        ],
    );

    let mut import_path_row = bough_runtime::SettingsPathRowData::new(
        "Import from archives.json File",
        "/path/to/archives.json",
        &state.archives_json_path_input,
        "",
        SettingsMessage::ArchivesJsonPathChanged,
    )
    .with_description(
        "Manual local import of 4chan X archives.json (imports 'foolfuuka' entries and skips legacy 'fuuka' entries; never polls remote URLs).",
    )
    .with_browse_dialog(bough_runtime::FileDialogRequest::open_file(
        "Import 4chan X archives.json",
        None,
        "JSON",
        ["json"],
        SettingsMessage::ArchivesJsonFilePicked,
    ))
    .with_save(SettingsMessage::ImportArchivesJsonFromFile);
    import_path_row.show_active_caption = false;
    import_path_row.always_enable_save = !state.archives_json_path_input.trim().is_empty();

    let import_card = SettingsCardSpec::new(
        "Import 4chan X archives.json",
        vec![
            SettingsControlSpec::PathRow(import_path_row),
            SettingsControlSpec::TextArea {
                id: "chan_archives_json_paste".to_string(),
                label: Some("Or Paste archives.json Payload".to_string()),
                description: None,
                summary_badge: None,
                value: state.archives_json_paste_input.clone(),
                placeholder: r#"[{"name":"Desuarchive","domain":"desuarchive.org","https":true,"software":"foolfuuka","boards":["g"],"files":["g"]}]"#.to_string(),
                min_height: 84.0,
                on_change: std::sync::Arc::new(SettingsMessage::ArchivesJsonPasteChanged),
                header_reset: (!state.archives_json_paste_input.is_empty()).then(|| {
                    SettingsButtonSpec::chip("Clear", SettingsMessage::ClearArchivesJsonPaste)
                }),
                footer_caption: None,
            },
            SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![SettingsButtonSpec::primary_active(
                    "Import Pasted JSON",
                    !state.archives_json_paste_input.trim().is_empty(),
                    SettingsMessage::ImportArchivesJsonPasted,
                )],
            },
        ],
    );

    SettingsSectionSpec::new(vec![
        pacing_card,
        subposts_card,
        registry_card,
        add_custom_card,
        import_card,
    ])
}

fn site_text_input(
    label: &str,
    description: &str,
    value: &str,
    placeholder: &str,
    on_input: impl Fn(String) -> SettingsMessage + Send + Sync + 'static,
) -> bough_runtime::SettingsControlSpec<SettingsMessage> {
    bough_runtime::SettingsControlSpec::TextInput {
        label: label.to_string(),
        description: Some(description.to_string()),
        value: value.to_string(),
        placeholder: placeholder.to_string(),
        is_password: false,
        input_width: Some(280.0),
        on_input: std::sync::Arc::new(on_input),
        on_submit: Some(SettingsMessage::SaveSiteConfig),
        trailing_button: None,
        reset: None,
    }
}

fn screenshot_template_input(
    label: &str,
    description: &str,
    value: &str,
    placeholder: &str,
    on_input: impl Fn(String) -> SettingsMessage + Send + Sync + 'static,
) -> bough_runtime::SettingsControlSpec<SettingsMessage> {
    bough_runtime::SettingsControlSpec::TextInput {
        label: label.to_string(),
        description: Some(description.to_string()),
        value: value.to_string(),
        placeholder: placeholder.to_string(),
        is_password: false,
        input_width: Some(240.0),
        on_input: std::sync::Arc::new(on_input),
        on_submit: Some(SettingsMessage::SaveScreenshotFilenameConfig),
        trailing_button: None,
        reset: None,
    }
}

fn build_general_section_spec(
    state: &ChanSettingsState<String>,
    settings: &AppSettings,
) -> bough_runtime::SettingsSectionSpec<SettingsMessage> {
    use bough_runtime::{
        SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec,
        SettingsInlineInput, SettingsSectionSpec,
    };

    let width_mode = settings.post_card_width_mode;
    let effective_card_w = settings.effective_post_card_max_width();
    let card_w_status = match (width_mode, effective_card_w > 0.0) {
        (PostCardWidthMode::Expand, _) => "Full Stream Width".to_string(),
        (PostCardWidthMode::Tight, true) => format!("Max {:.0}px", effective_card_w),
        (PostCardWidthMode::Tight, false) => "0px (Unlimited)".to_string(),
        (PostCardWidthMode::Fixed, true) => format!("Fixed {:.0}px", effective_card_w),
        (PostCardWidthMode::Fixed, false) => "0px (Expand)".to_string(),
    };

    let effective_post_pt = settings.effective_post_font_size();
    let can_dec_post_pt = effective_post_pt > MIN_POST_FONT_SIZE_PT;
    let can_inc_post_pt = effective_post_pt < MAX_POST_FONT_SIZE_PT;

    let effective_op_max_h = settings.effective_op_comment_max_height();
    let op_max_h_status = if effective_op_max_h > 0.0 {
        format!("{:.0}px", effective_op_max_h)
    } else {
        "Unlimited".to_string()
    };

    let appearance_card = SettingsCardSpec::new(
        "Browsing & Appearance",
        vec![
            SettingsControlSpec::Stepper {
                label: "Post Font Size".to_string(),
                description: Some(
                    "Base point size (9pt – 28pt, default 13pt) for post comments, headers, and catalog/archive cards (scales alongside global UI & Font Scale).".to_string(),
                ),
                value_display: format!("{effective_post_pt}pt"),
                inline_input: Some(SettingsInlineInput::new(
                    &state.post_font_size_input,
                    "13",
                    48.0,
                    SettingsMessage::PostFontSizeInputChanged,
                )),
                decrement_label: "−1pt".to_string(),
                on_decrement: can_dec_post_pt.then_some(SettingsMessage::DecreasePostFontSize),
                increment_label: "+1pt".to_string(),
                on_increment: can_inc_post_pt.then_some(SettingsMessage::IncreasePostFontSize),
                extra_chips: Vec::new(),
                reset: (effective_post_pt != DEFAULT_POST_FONT_SIZE_PT).then(|| {
                    SettingsButtonSpec::chip("Reset", SettingsMessage::ResetPostFontSize)
                }),
            },
            SettingsControlSpec::SegmentedChoices {
                label: Some("Post Card Width Mode".to_string()),
                description: Some(
                    "Tight shrinks post cards horizontally to fit content up to max width; Fixed forces exact width; Expand stretches to full stream width.".to_string(),
                ),
                options: vec![
                    SettingsChoiceOption::new(
                        "tight",
                        "Tight (Hug Content)",
                        width_mode == PostCardWidthMode::Tight,
                        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
                    ),
                    SettingsChoiceOption::new(
                        "fixed",
                        "Fixed Width",
                        width_mode == PostCardWidthMode::Fixed,
                        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Fixed),
                    ),
                    SettingsChoiceOption::new(
                        "expand",
                        "Expand (Full Width)",
                        width_mode == PostCardWidthMode::Expand,
                        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Expand),
                    ),
                ],
                trailing_badges: Vec::new(),
                reset: None,
            },
            SettingsControlSpec::Stepper {
                label: "Post Card Max / Fixed Width".to_string(),
                description: Some(
                    "Width in px for Tight max width or Fixed width (0 = unlimited / expand, or >= 240px with no upper limit).".to_string(),
                ),
                value_display: card_w_status,
                inline_input: Some(SettingsInlineInput::new(
                    &state.post_card_max_width_input,
                    "0",
                    68.0,
                    SettingsMessage::PostCardMaxWidthInputChanged,
                )),
                decrement_label: "−40px".to_string(),
                on_decrement: Some(SettingsMessage::DecreasePostCardMaxWidth),
                increment_label: "+40px".to_string(),
                on_increment: Some(SettingsMessage::IncreasePostCardMaxWidth),
                extra_chips: vec![SettingsButtonSpec::chip(
                    "0 (No Cap)",
                    SettingsMessage::ZeroPostCardMaxWidth,
                )],
                reset: Some(SettingsButtonSpec::chip(
                    "Reset",
                    SettingsMessage::ResetPostCardMaxWidth,
                )),
            },
            SettingsControlSpec::SegmentedChoices {
                label: Some("Gallery & Catalog Card Layout".to_string()),
                description: Some(
                    "Tight hugs each card's thumbnail aspect ratio and teaser text; Fixed Size gives every gallery and catalog card a uniform height and 150×150 media slot.".to_string(),
                ),
                options: vec![
                    SettingsChoiceOption::new(
                        "gallery_tight",
                        "Tight",
                        settings.gallery_layout_mode == GalleryLayoutMode::Tight,
                        SettingsMessage::GalleryLayoutModeSelected(GalleryLayoutMode::Tight),
                    ),
                    SettingsChoiceOption::new(
                        "gallery_fixed",
                        "Fixed Size",
                        settings.gallery_layout_mode == GalleryLayoutMode::Fixed,
                        SettingsMessage::GalleryLayoutModeSelected(GalleryLayoutMode::Fixed),
                    ),
                ],
                trailing_badges: Vec::new(),
                reset: (settings.gallery_layout_mode != GalleryLayoutMode::Tight).then(|| {
                    SettingsButtonSpec::chip(
                        "Reset",
                        SettingsMessage::GalleryLayoutModeSelected(GalleryLayoutMode::Tight),
                    )
                }),
            },
            SettingsControlSpec::Stepper {
                label: "OP Post Max Height".to_string(),
                description: Some(
                    "Caps long OP comments in Index & Archive views (0 = unlimited).".to_string(),
                ),
                value_display: op_max_h_status,
                inline_input: Some(SettingsInlineInput::new(
                    &state.op_comment_max_height_input,
                    "180",
                    56.0,
                    SettingsMessage::OpCommentMaxHeightInputChanged,
                )),
                decrement_label: "−20px".to_string(),
                on_decrement: Some(SettingsMessage::DecreaseOpCommentMaxHeight),
                increment_label: "+20px".to_string(),
                on_increment: Some(SettingsMessage::IncreaseOpCommentMaxHeight),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::chip(
                    "Reset",
                    SettingsMessage::ResetOpCommentMaxHeight,
                )),
            },
        ],
    )
    .with_subtitle("Typography scale, post card horizontal width layout, and OP post preview height.");

    let updates_card = SettingsCardSpec::new(
        "Thread Auto-Updates",
        vec![
            SettingsControlSpec::toggle(
                "Auto-Update Open Threads",
                Some("Poll open thread tabs in the background for new replies.".to_string()),
                settings.auto_update_threads,
                |_| SettingsMessage::ToggleAutoUpdate,
            ),
            SettingsControlSpec::Stepper {
                label: "Auto-Update Interval".to_string(),
                description: Some(
                    "Polling interval in seconds for active thread auto-refresh (10s – 3600s).".to_string(),
                ),
                value_display: format!("{}s", settings.effective_auto_update_interval_secs()),
                inline_input: Some(SettingsInlineInput::new(
                    &state.auto_update_interval_input,
                    "30",
                    54.0,
                    SettingsMessage::AutoUpdateIntervalInputChanged,
                )),
                decrement_label: "−5s".to_string(),
                on_decrement: Some(SettingsMessage::DecreaseAutoUpdateInterval),
                increment_label: "+5s".to_string(),
                on_increment: Some(SettingsMessage::IncreaseAutoUpdateInterval),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::chip(
                    "Reset",
                    SettingsMessage::ResetAutoUpdateInterval,
                )),
            },
            SettingsControlSpec::toggle_with_id(
                "auto_scroll_at_bottom",
                "Auto-Scroll at Bottom",
                Some(
                    "Automatically follow new replies when a thread refreshes while you are already at the bottom."
                        .to_string(),
                ),
                settings.auto_scroll_at_bottom,
                |_| SettingsMessage::ToggleAutoScrollAtBottom,
            ),
            SettingsControlSpec::toggle_with_id(
                "auto_scroll_background_at_bottom",
                "Auto-Scroll Background Threads at Bottom",
                Some(
                    "Also follow new replies on background thread tabs that were left at the bottom (requires Auto-Scroll at Bottom)."
                        .to_string(),
                ),
                settings.auto_scroll_background_at_bottom,
                |_| SettingsMessage::ToggleAutoScrollBackgroundAtBottom,
            )
            .with_enabled(settings.auto_scroll_at_bottom),
        ],
    )
    .with_subtitle(
        "Background polling behavior, refresh interval, and bottom auto-follow options.",
    );

    let default_site = ChanSite::four_chan();
    let site_dirty = state.is_site_config_dirty(settings);
    let site_modified = settings.site != default_site;
    let mut site_card = SettingsCardSpec::new(
        "Imageboard Endpoints (ChanSite)",
        vec![
            site_text_input(
                "Site Name",
                "Display label for the configured imageboard.",
                &state.site_name_input,
                &default_site.name,
                SettingsMessage::SiteNameChanged,
            ),
            site_text_input(
                "API Base URL",
                "JSON read API base endpoint (boards, catalog, index pages, and threads).",
                &state.site_api_base_input,
                &default_site.api_base,
                SettingsMessage::SiteApiBaseChanged,
            ),
            site_text_input(
                "Image CDN Base URL",
                "Full-size media and thumbnail CDN base URL.",
                &state.site_image_base_input,
                &default_site.image_base,
                SettingsMessage::SiteImageBaseChanged,
            ),
            site_text_input(
                "Static Assets Base URL",
                "Spoiler placeholders and country flag assets base URL.",
                &state.site_static_base_input,
                &default_site.static_base,
                SettingsMessage::SiteStaticBaseChanged,
            ),
            site_text_input(
                "System / Posting Base URL",
                "Post submission, deletion, Pass authentication, and captcha base URL.",
                &state.site_sys_base_input,
                &default_site.sys_base,
                SettingsMessage::SiteSysBaseChanged,
            ),
            SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![SettingsButtonSpec::primary_active(
                    "Save Endpoints",
                    site_dirty,
                    SettingsMessage::SaveSiteConfig,
                )],
            },
        ],
    )
    .with_subtitle("Base URLs for JSON API, uploaded media, static assets, and post/captcha submission.");
    if site_modified || site_dirty {
        site_card = site_card.with_reset("Reset", SettingsMessage::ResetSiteConfig);
    }

    SettingsSectionSpec::new(vec![appearance_card, updates_card, site_card])
}

fn build_storage_section_spec(
    state: &ChanSettingsState<String>,
    settings: &AppSettings,
    default_storage_dir: &Path,
) -> bough_runtime::SettingsSectionSpec<SettingsMessage> {
    use bough_runtime::{
        FileDialogRequest, SettingsCardSpec, SettingsControlSpec, SettingsPathRowData,
        SettingsSectionSpec,
    };

    let auto_archive_card = SettingsCardSpec::new(
        "Automatic Thread Archiving",
        vec![SettingsControlSpec::toggle(
            "Auto-Archive Viewed Threads",
            Some("Automatically save viewed thread JSON, thumbnails, and archive.db metadata.".to_string()),
            settings.auto_archive,
            |_| SettingsMessage::ToggleAutoArchive,
        )],
    )
    .with_subtitle("Offline-first persistence when browsing boards and threads.");

    let active_storage = settings.storage_directory.to_string_lossy().to_string();
    let path_data = SettingsPathRowData::new(
        "Archives & Database Directory",
        "Enter archive directory path...",
        &state.storage_input,
        active_storage,
        SettingsMessage::StorageInputChanged,
    )
    .with_description("Root directory for archived thread JSON, downloaded media files, and archive.db.")
    .with_browse_dialog(FileDialogRequest::pick_directory(
        "Select Archives & Database Directory",
        Some(settings.storage_directory.clone()),
        SettingsMessage::StorageDirectoryPicked,
    ))
    .with_on_browse(SettingsMessage::BrowseStorageDirectory)
    .with_save(SettingsMessage::SaveStorageDirectory)
    .with_open_folder(SettingsMessage::OpenStorageDirectoryInFileManager)
    .with_reset(
        (settings.storage_directory != default_storage_dir)
            .then_some(SettingsMessage::ResetStorageDirectoryToDefault),
    );

    let archive_dir_card = SettingsCardSpec::new(
        "Local Archives & Database",
        vec![SettingsControlSpec::PathRow(path_data)],
    )
    .with_subtitle("SQLite index (archive.db) and per-board archived thread folders.");

    SettingsSectionSpec::new(vec![auto_archive_card, archive_dir_card])
}

fn build_screenshots_section_spec(
    state: &ChanSettingsState<String>,
    settings: &AppSettings,
    default_screenshots_dir: &Path,
) -> bough_runtime::SettingsSectionSpec<SettingsMessage> {
    use bough_runtime::{
        FileDialogRequest, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
        SettingsControlSpec, SettingsPathRowData, SettingsSectionSpec, SettingsTone,
    };
    use crate::model::session::{ScreenshotScope, ThreadViewMode};

    let is_shot_hard_path = settings.screenshot_storage_mode == ScreenshotStorageMode::HardPath;
    let mut destination_controls = vec![
        SettingsControlSpec::ButtonRow {
            label: Some("Capture Outputs".to_string()),
            description: Some(
                "Choose whether rendered post/thread screenshots are saved to disk and/or clipboard.".to_string(),
            ),
            buttons: vec![
                SettingsButtonSpec::primary_active(
                    if settings.screenshot_save_to_archive {
                        "✓ Save PNG to Disk"
                    } else {
                        "○ Disk Save Off"
                    },
                    settings.screenshot_save_to_archive,
                    SettingsMessage::ToggleScreenshotSaveToArchive,
                ),
                SettingsButtonSpec::primary_active(
                    if settings.screenshot_copy_to_clipboard {
                        "✓ Copy to Clipboard"
                    } else {
                        "○ Clipboard Off"
                    },
                    settings.screenshot_copy_to_clipboard,
                    SettingsMessage::ToggleScreenshotCopyToClipboard,
                ),
            ],
        },
        SettingsControlSpec::SegmentedChoices {
            label: Some("Storage Location Mode".to_string()),
            description: Some(
                "Hard Path uses one dedicated folder; Relative saves inside each thread's archive folder.".to_string(),
            ),
            options: vec![
                SettingsChoiceOption::new(
                    "hard_path",
                    "Hard Path (Default)",
                    is_shot_hard_path,
                    SettingsMessage::ScreenshotStorageModeSelected(ScreenshotStorageMode::HardPath),
                ),
                SettingsChoiceOption::new(
                    "relative_to_data",
                    "Relative to Archive / Thread",
                    !is_shot_hard_path,
                    SettingsMessage::ScreenshotStorageModeSelected(
                        ScreenshotStorageMode::RelativeToData,
                    ),
                ),
            ],
            trailing_badges: Vec::new(),
            reset: None,
        },
    ];

    if is_shot_hard_path {
        let active_screenshots = settings.screenshots_directory.to_string_lossy().to_string();
        let path_data = SettingsPathRowData::new(
            "Screenshots Directory",
            "Enter screenshots directory path...",
            &state.screenshots_input,
            active_screenshots,
            SettingsMessage::ScreenshotsInputChanged,
        )
        .with_description(
            "Dedicated directory where rendered PNG screenshots are written in Hard Path mode.",
        )
        .with_browse_dialog(FileDialogRequest::pick_directory(
            "Select Screenshots Directory",
            Some(settings.screenshots_directory.clone()),
            SettingsMessage::ScreenshotsDirectoryPicked,
        ))
        .with_on_browse(SettingsMessage::BrowseScreenshotsDirectory)
        .with_save(SettingsMessage::SaveScreenshotsDirectory)
        .with_open_folder(SettingsMessage::OpenScreenshotsDirectoryInFileManager)
        .with_reset(
            (settings.screenshots_directory != default_screenshots_dir)
                .then_some(SettingsMessage::ResetScreenshotsDirectoryToDefault),
        );
        destination_controls.push(SettingsControlSpec::PathRow(path_data));
    } else {
        destination_controls.push(SettingsControlSpec::InfoCallout {
            id: None,
            text: format!(
                "Active (Relative): {}/{{board}}/{{YYYY-MM}}/{{thread_no}}/screenshots/ (or {}/screenshots/ for mixed containers)",
                settings.storage_directory.display(),
                settings.storage_directory.display()
            ),
            tone: SettingsTone::Muted,
            trailing_button: Some(SettingsButtonSpec::secondary(
                "Open Folder",
                SettingsMessage::OpenStorageDirectoryInFileManager,
            )),
        });
    }

    let destination_card =
        SettingsCardSpec::new("Screenshot Destinations", destination_controls)
            .with_subtitle("Offscreen PNG rendering outputs and directory routing.");

    let staged_fn_cfg = state.staged_screenshot_filename_config();
    let fn_dirty = state.is_screenshot_filename_config_dirty(settings);
    let sample_single_thread = ("g".to_string(), 110203754);
    let preview_post = staged_fn_cfg.format_filename(
        Some(&sample_single_thread),
        "/g/ - Tech",
        ScreenshotScope::SelectedOrFocused,
        &[110203754],
        ThreadViewMode::All,
    );
    let preview_container = staged_fn_cfg.format_filename(
        None,
        "Tech Group",
        ScreenshotScope::EntireThread,
        &[110203754, 110203800],
        ThreadViewMode::All,
    );

    let save_tmpl_btn = if fn_dirty {
        SettingsButtonSpec::primary(
            "Save Templates",
            SettingsMessage::SaveScreenshotFilenameConfig,
        )
    } else {
        SettingsButtonSpec::disabled("Save Templates")
    };

    let templates_card = SettingsCardSpec::new(
        "Filename Templates",
        vec![
            screenshot_template_input(
                "Thread Filename Template",
                "Base pattern for single-thread captures ({%Y%m%d%H%M%S}, {board}, {thread}, {target}, {title}).",
                &state.screenshot_thread_template_input,
                DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
                SettingsMessage::ScreenshotThreadTemplateChanged,
            ),
            screenshot_template_input(
                "Container Filename Template",
                "Base pattern for multi-thread container captures ({%Y%m%d%H%M%S}, {title}, {target}).",
                &state.screenshot_container_template_input,
                DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE,
                SettingsMessage::ScreenshotContainerTemplateChanged,
            ),
            screenshot_template_input(
                "Single Post {target}",
                "Expansion of {target} when capturing a single focused post ({post}).",
                &state.screenshot_target_single_input,
                DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
                SettingsMessage::ScreenshotTargetSingleChanged,
            ),
            screenshot_template_input(
                "Selected Posts {target}",
                "Expansion of {target} when capturing multiple selected posts ({first}, {last}, {count}).",
                &state.screenshot_target_selected_input,
                DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
                SettingsMessage::ScreenshotTargetSelectedChanged,
            ),
            screenshot_template_input(
                "Full Stream {target}",
                "Expansion of {target} when capturing an entire thread or container ({mode}).",
                &state.screenshot_target_full_input,
                DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
                SettingsMessage::ScreenshotTargetFullChanged,
            ),
            SettingsControlSpec::InfoCallout {
                id: None,
                text: format!("Preview: {}  •  {}", preview_post, preview_container),
                tone: SettingsTone::Muted,
                trailing_button: Some(save_tmpl_btn),
            },
        ],
    )
    .with_subtitle("Format tokens for generated PNG filenames.")
    .with_reset(
        "Reset Templates",
        SettingsMessage::ResetScreenshotFilenameConfig,
    );

    SettingsSectionSpec::new(vec![destination_card, templates_card])
}

fn build_auth_section_spec(
    state: &ChanSettingsState<String>,
    settings: &AppSettings,
) -> bough_runtime::SettingsSectionSpec<SettingsMessage> {
    use bough_runtime::{
        SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsControlSpec,
        SettingsInputField, SettingsSectionSpec, SettingsTone,
    };

    let posting_card = SettingsCardSpec::new(
        "Posting Defaults",
        vec![SettingsControlSpec::InputRow {
            fields: vec![
                SettingsInputField::new(
                    &state.default_name_input,
                    "Anonymous",
                    SettingsMessage::DefaultNameChanged,
                )
                .with_label("Default Name")
                .with_portion(1)
                .with_submit(SettingsMessage::SavePostingDefaults),
                SettingsInputField::new(
                    &state.deletion_password_input,
                    "Deletion password",
                    SettingsMessage::DeletionPasswordChanged,
                )
                .with_label("Deletion Password")
                .with_portion(1)
                .with_submit(SettingsMessage::SavePostingDefaults),
            ],
            trailing_buttons: Vec::new(),
        }],
    )
    .with_subtitle(
        "Saved automatically as you type. Global and per-domain HTTP User-Agents are configured in Session & Privacy.",
    );

    let cookie_list_str = if state.active_cookie_names.is_empty() {
        "Stored cookies in cookies.json: None".to_string()
    } else {
        format!(
            "Stored cookies in cookies.json: {}",
            state.active_cookie_names.join(", ")
        )
    };

    let signin_url = settings.site.signin_url();
    let signin_display = signin_url
        .strip_prefix("https://")
        .or_else(|| signin_url.strip_prefix("http://"))
        .unwrap_or(&signin_url);
    let cookies_subtitle = format!(
        "To bypass IP range blocks, verify your email at {signin_display}, paste your '4chan_pass' cookie or Request Headers JSON below, and click Import Cookies."
    );

    let site_domain = settings.site.primary_cookie_domain();
    let site_cookie_badge = domain_cookie_status_badge(
        &settings.site.name,
        &site_domain,
        state.domain_cookie_status.get(&site_domain),
    );

    let cookies_card = SettingsCardSpec::new(
        "Email Verification & Cookie Jar",
        vec![
            SettingsControlSpec::StatusBadges {
                badges: vec![
                    SettingsBadgeSpec::new(
                        if state.has_posting_cookie {
                            "✓ Email Verified (4chan_pass)"
                        } else {
                            "○ Email Unverified"
                        },
                        if state.has_posting_cookie {
                            SettingsTone::Success
                        } else {
                            SettingsTone::Warning
                        },
                    ),
                    SettingsBadgeSpec::new(
                        if state.has_active_pass {
                            "✓ 4chan Pass Active"
                        } else {
                            "○ No 4chan Pass"
                        },
                        if state.has_active_pass {
                            SettingsTone::Success
                        } else {
                            SettingsTone::Muted
                        },
                    ),
                    SettingsBadgeSpec::new(
                        if state.has_captcha_ticket {
                            "✓ Captcha Ticket Saved"
                        } else {
                            "○ No Captcha Ticket"
                        },
                        if state.has_captcha_ticket {
                            SettingsTone::Success
                        } else {
                            SettingsTone::Muted
                        },
                    ),
                ],
            },
            SettingsControlSpec::StatusBadges {
                badges: vec![site_cookie_badge],
            },
            SettingsControlSpec::InfoCallout {
                id: None,
                text: cookie_list_str,
                tone: SettingsTone::Muted,
                trailing_button: None,
            },
            SettingsControlSpec::InputRow {
                fields: vec![
                    SettingsInputField::new(
                        &state.raw_cookie_input,
                        "Paste 4chan_pass value, Cookie header, or Request Headers / Request Cookies JSON...",
                        SettingsMessage::RawCookieInputChanged,
                    )
                    .with_portion(1)
                    .with_submit(SettingsMessage::ImportRawCookies),
                ],
                trailing_buttons: vec![SettingsButtonSpec::primary_active(
                    "📥 Import Cookies",
                    !state.raw_cookie_input.trim().is_empty(),
                    SettingsMessage::ImportRawCookies,
                )],
            },
            SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![
                    SettingsButtonSpec::secondary(
                        format!("🌐 Open {signin_display}"),
                        SettingsMessage::OpenEmailVerificationSignIn,
                    ),
                    SettingsButtonSpec::secondary(
                        "📋 Paste Cookies",
                        SettingsMessage::PasteDomainCookiesFromClipboard {
                            domain: site_domain.clone(),
                        },
                    ),
                    SettingsButtonSpec::secondary(
                        "📥 Import from Browser",
                        SettingsMessage::ImportDomainCookiesFromBrowser {
                            domain: site_domain,
                        },
                    ),
                    SettingsButtonSpec::secondary(
                        "🔒 Manage in Session & Privacy →",
                        SettingsMessage::OpenPrivacySettings,
                    ),
                    SettingsButtonSpec::danger(
                        "🗑 Clear Cookies",
                        SettingsMessage::ClearCookies,
                    ),
                ],
            },
        ],
    )
    .with_subtitle(cookies_subtitle);

    let login_pass_btn = if state.is_authenticating_pass {
        SettingsButtonSpec::disabled("⏳ Authenticating...")
    } else {
        SettingsButtonSpec::primary("🔑 Login 4chan Pass", SettingsMessage::LoginPass)
    };

    let pass_card = SettingsCardSpec::new(
        "4chan Pass Login",
        vec![SettingsControlSpec::InputRow {
            fields: vec![
                SettingsInputField::new(
                    &state.pass_token_input,
                    "4chan Pass Token (10 chars)",
                    SettingsMessage::PassTokenChanged,
                )
                .with_portion(2),
                SettingsInputField::new(
                    &state.pass_pin_input,
                    "PIN",
                    SettingsMessage::PassPinChanged,
                )
                .password(true)
                .with_portion(1)
                .with_submit(SettingsMessage::LoginPass),
            ],
            trailing_buttons: vec![login_pass_btn],
        }],
    )
    .with_subtitle("Authenticate directly with your 4chan Pass Token and PIN to bypass CAPTCHAs.");

    SettingsSectionSpec::new(vec![posting_card, cookies_card, pass_card])
}

fn build_filters_section_spec(
    state: &ChanSettingsState<String>,
    settings: &AppSettings,
) -> bough_runtime::SettingsSectionSpec<SettingsMessage> {
    use bough_runtime::{
        SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
        SettingsControlSpec, SettingsSectionSpec,
    };
    use crate::model::filter::{FilterField, count_active_filter_rules};

    let selected_cat = FilterField::from_key(&state.active_filter_category);
    let selected_key = selected_cat.as_key();
    let selected_spec = selected_cat.spec();

    let mut total_rules = 0usize;
    let mut options = Vec::with_capacity(FilterField::ALL.len());
    for category in FilterField::ALL {
        let key = category.as_key();
        let count = state
            .filter_inputs
            .get(key)
            .map(|t| count_active_filter_rules(t))
            .or_else(|| {
                settings
                    .post_filters
                    .get(key)
                    .map(|t| count_active_filter_rules(t))
            })
            .unwrap_or(0);
        total_rules += count;
        let pill_label = match category {
            FilterField::General => "General",
            other => other.label(),
        };
        let mut opt = SettingsChoiceOption::new(
            key,
            pill_label,
            category == selected_cat,
            SettingsMessage::FilterCategorySelected(key.to_string()),
        );
        if count > 0 {
            opt = opt.with_badge(count.to_string());
        }
        options.push(opt);
    }

    let active_value = state
        .filter_inputs
        .get(selected_key)
        .or_else(|| settings.post_filters.get(selected_key))
        .cloned()
        .unwrap_or_default();

    let category_owned = selected_key.to_string();
    let filters_card = SettingsCardSpec::new(
        "4chan X Filter Rules",
        vec![
            SettingsControlSpec::SegmentedChoices {
                label: None,
                description: None,
                options,
                trailing_badges: vec![SettingsBadgeSpec::muted(format!(
                    "{total_rules} total active rules"
                ))],
                reset: Some(SettingsButtonSpec::chip(
                    "↺ Clear Category",
                    SettingsMessage::ClearFilterCategory(selected_key.to_string()),
                )),
            },
            SettingsControlSpec::TextArea {
                id: format!("chan_filter_{selected_key}"),
                label: Some(selected_cat.label().to_string()),
                description: Some(selected_spec.description.to_string()),
                summary_badge: None,
                value: active_value,
                placeholder: selected_spec.placeholder.to_string(),
                min_height: 220.0,
                on_change: std::sync::Arc::new(move |filter_text| {
                    SettingsMessage::UpdatePostFilter {
                        category: category_owned.clone(),
                        filter_text,
                    }
                }),
                header_reset: None,
                footer_caption: Some(
                    "Lines starting with # are comments. Rules are compiled and applied immediately as you type.".to_string(),
                ),
            },
        ],
    )
    .with_subtitle(
        "Enter one rule per line: /regex/flags; [boards:g,v;] [op:only|no;] [file:only|no;] [highlight]",
    );

    SettingsSectionSpec::new(vec![filters_card])
}

fn dirs_storage_dir() -> PathBuf {
    if let Some(data) = dirs::data_dir() {
        data.join("rschan").join("archives")
    } else if let Some(home) = dirs::home_dir() {
        home.join(".local")
            .join("share")
            .join("rschan")
            .join("archives")
    } else {
        PathBuf::from("rschan").join("archives")
    }
}

fn dirs_screenshots_dir() -> PathBuf {
    if let Some(data) = dirs::data_dir() {
        data.join("rschan").join("screenshots")
    } else if let Some(home) = dirs::home_dir() {
        home.join(".local")
            .join("share")
            .join("rschan")
            .join("screenshots")
    } else {
        PathBuf::from("rschan").join("screenshots")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_save_and_reload_auto_update_interval() {
        let temp_dir = TestSandbox::new("settings_auto_update_interval");
        let temp_file = temp_dir.join("settings.json");

        let mut settings = AppSettings::default();
        assert_eq!(settings.auto_update_interval_secs, 30);

        settings.auto_update_interval_secs = 45;
        assert!(settings.save_to(&temp_file).is_ok());

        let reloaded = AppSettings::load_from(&temp_file).expect("Must load settings from file");
        assert_eq!(reloaded.auto_update_interval_secs, 45);
        assert!(reloaded.auto_update_threads);
    }

    #[test]
    fn test_legacy_json_with_shadow_shell_fields_deserializes_cleanly() {
        let temp_dir = TestSandbox::new("settings_legacy_json");
        let temp_file = temp_dir.join("settings.json");

        let legacy_json = r#"{
            "storage_directory": "/tmp/rschan-legacy-archives",
            "api_base_url": "https://api.example.invalid/",
            "theme": "light",
            "sidebar_width": 300.0,
            "quick_reply_detached": true,
            "quick_reply_width": 500.0,
            "quick_reply_height": 420.0,
            "settings_window_width": 900.0,
            "settings_window_height": 700.0,
            "config_path": "/tmp/old_settings.json",
            "session_path": "/tmp/old_session.json",
            "keybinds": { "navigate_next": ["j"] },
            "auto_archive": false,
            "auto_update_threads": true,
            "post_font_scale": 1.3
        }"#;
        std::fs::write(&temp_file, legacy_json).expect("write legacy settings.json");

        let loaded =
            AppSettings::load_from(&temp_file).expect("legacy settings.json must deserialize");
        assert_eq!(
            loaded.storage_directory,
            PathBuf::from("/tmp/rschan-legacy-archives")
        );
        assert_eq!(loaded.site.api_base, "https://api.example.invalid");
        assert!(!loaded.auto_archive);
        assert!(loaded.auto_update_threads);
        assert_eq!(loaded.post_font_size, 17);
    }

    #[test]
    fn test_cross_platform_home_dir_resolution() {
        assert!(
            get_user_home_dir().is_some(),
            "Must resolve home directory on current OS"
        );
        let storage = AppSettings::default_storage_dir();
        assert!(storage.ends_with(std::path::Path::new("rschan").join("archives")));

        let shots = AppSettings::default_screenshots_dir();
        assert!(shots.ends_with(std::path::Path::new("rschan").join("screenshots")));
    }

    #[test]
    fn test_bind_default_dirs_preserves_custom_overrides_only() {
        let sandbox = TestSandbox::new("bind_default_dirs");
        let profile_storage = sandbox.join("data/storage");
        let profile_shots = sandbox.join("data/screenshots");

        let mut settings = AppSettings::default();
        settings.bind_default_dirs(profile_storage.clone(), profile_shots.clone());
        assert_eq!(settings.storage_directory, profile_storage);
        assert_eq!(settings.storage_directory_override, None);
        assert_eq!(settings.screenshots_directory, profile_shots);
        assert_eq!(settings.screenshots_directory_override, None);

        let custom_storage = sandbox.join("custom_archives");
        settings.storage_directory = custom_storage.clone();
        settings.storage_directory_override = Some(custom_storage.clone());
        settings.bind_default_dirs(profile_storage, profile_shots.clone());
        assert_eq!(settings.storage_directory, custom_storage);
        assert_eq!(
            settings.storage_directory_override,
            Some(custom_storage)
        );
        assert_eq!(settings.screenshots_directory, profile_shots);
    }

    #[test]
    fn test_settings_load_or_default_when_missing_or_corrupt() {
        let non_existent = PathBuf::from("/non_existent_dir_99999/settings.json");
        assert_eq!(AppSettings::load_from(&non_existent), None);
    }

    #[test]
    fn test_profile_aware_directory_reset_helpers() {
        let mut settings = AppSettings {
            storage_directory: PathBuf::from("/custom/storage"),
            screenshots_directory: PathBuf::from("/custom/screenshots"),
            ..Default::default()
        };

        let profile_storage = PathBuf::from("/profile/data/chan/archives");
        let profile_shots = PathBuf::from("/profile/data/chan/screenshots");

        let storage_str = settings.reset_storage_directory_to(profile_storage.clone());
        assert_eq!(settings.storage_directory, profile_storage);
        assert_eq!(storage_str, "/profile/data/chan/archives");

        let shots_str = settings.reset_screenshots_directory_to(profile_shots.clone());
        assert_eq!(settings.screenshots_directory, profile_shots);
        assert_eq!(shots_str, "/profile/data/chan/screenshots");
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
        assert_eq!(
            settings.screenshot_storage_mode,
            ScreenshotStorageMode::HardPath
        );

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

        assert_eq!(
            settings.resolve_screenshot_output_path(&single_plan, 1700000000),
            hard_screenshots_dir.join("g_100_all.png")
        );
        assert_eq!(
            settings.resolve_screenshot_output_path(&mixed_plan, 1700000000),
            hard_screenshots_dir.join("container_tech_all.png")
        );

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
    fn test_chan_settings_state_domain_transitions_and_portable_overrides() {
        let sandbox = TestSandbox::new("domain_chan_settings");
        let mut settings = AppSettings::default();
        assert_eq!(settings.storage_directory_override, None);
        assert_eq!(settings.screenshots_directory_override, None);

        // Default serialization omits storage_directory & screenshots_directory
        let default_json = serde_json::to_string(&settings).expect("serialize default AppSettings");
        assert!(!default_json.contains("\"storage_directory\""));
        assert!(!default_json.contains("\"screenshots_directory\""));

        let mut cookie_store = ChanCookieStore::load_from_path(&sandbox.join("cookies.json"));
        let mut modal: ChanSettingsState<()> =
            ChanSettingsState::new_with(&settings, &cookie_store);

        // 1. Auto-update interval stepping, input parsing, and reset
        modal.step_auto_update_interval(&mut settings, 5);
        assert_eq!(settings.auto_update_interval_secs, 35);
        assert_eq!(modal.auto_update_interval_input, "35");
        modal.step_auto_update_interval(&mut settings, -100);
        assert_eq!(
            settings.auto_update_interval_secs,
            MIN_AUTO_UPDATE_INTERVAL_SECS
        );
        modal.auto_update_interval_input = "120".to_string();
        assert!(modal.apply_auto_update_interval_input(&mut settings));
        assert_eq!(settings.auto_update_interval_secs, 120);
        modal.reset_auto_update_interval(&mut settings);
        assert_eq!(
            settings.auto_update_interval_secs,
            DEFAULT_AUTO_UPDATE_INTERVAL_SECS
        );

        // 3. OP comment max height stepping, unlimited (0), and reset
        modal.step_op_comment_max_height(&mut settings, 20.0);
        assert_eq!(settings.op_comment_max_height, 200.0);
        assert_eq!(modal.op_comment_max_height_input, "200");
        modal.op_comment_max_height_input = "0".to_string();
        assert!(modal.apply_op_comment_max_height_input(&mut settings));
        assert_eq!(settings.op_comment_max_height, 0.0);
        modal.step_op_comment_max_height(&mut settings, 20.0);
        assert_eq!(
            settings.op_comment_max_height,
            DEFAULT_OP_COMMENT_MAX_HEIGHT
        );
        modal.reset_op_comment_max_height(&mut settings);
        assert_eq!(
            settings.op_comment_max_height,
            DEFAULT_OP_COMMENT_MAX_HEIGHT
        );

        // 4. Staged paths apply & reset via apply_edit funnel
        let default_storage = sandbox.join("default_archives");
        let default_shots = sandbox.join("default_shots");
        let custom_storage = sandbox.join("custom_archives");
        let _ = modal.apply_edit(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            &default_shots,
            SettingsEdit::StorageInputChanged(custom_storage.to_string_lossy().to_string()),
        );
        let save_storage_eff = modal.apply_edit(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            &default_shots,
            SettingsEdit::SaveStorageDirectory,
        );
        assert!(save_storage_eff.save_settings);
        assert_eq!(settings.storage_directory, custom_storage);
        let reset_storage_eff = modal.apply_edit(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            &default_shots,
            SettingsEdit::ResetStorageDirectoryToDefault,
        );
        assert!(reset_storage_eff.save_settings);
        assert_eq!(settings.storage_directory, default_storage);
        assert_eq!(settings.storage_directory_override, None);

        let custom_shots = sandbox.join("custom_shots");
        let _ = modal.apply_edit(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            &default_shots,
            SettingsEdit::ScreenshotsInputChanged(custom_shots.to_string_lossy().to_string()),
        );
        let save_shots_eff = modal.apply_edit(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            &default_shots,
            SettingsEdit::SaveScreenshotsDirectory,
        );
        assert!(save_shots_eff.save_settings);
        assert_eq!(settings.screenshots_directory, custom_shots);
        let reset_shots_eff = modal.apply_edit(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            &default_shots,
            SettingsEdit::ResetScreenshotsDirectoryToDefault,
        );
        assert!(reset_shots_eff.save_settings);
        assert_eq!(settings.screenshots_directory, default_shots);
        assert_eq!(settings.screenshots_directory_override, None);

        // 5. Cookie import binds User-Agent strictly per domain in CookieStore (legacy chan.json user_agent ignored)
        let legacy_json = r#"{"user_agent":"LegacyPollutedUA/0.9","default_post_name":"AnonTest"}"#;
        let parsed_legacy: AppSettings =
            serde_json::from_str(legacy_json).expect("legacy chan.json with user_agent must parse");
        assert_eq!(parsed_legacy.default_post_name, "AnonTest");

        modal.raw_cookie_input =
            "Cookie: 4chan_pass=tok123; cf_clearance=cf456\nUser-Agent: CustomBrowser/1.0"
                .to_string();
        assert!(modal.apply_imported_cookies(&mut cookie_store));
        assert_eq!(
            cookie_store
                .shared()
                .effective_user_agent_for_url("https://boards.4chan.org/g/", false),
            "CustomBrowser/1.0"
        );
        assert_eq!(
            cookie_store
                .shared()
                .effective_user_agent_for_url("https://desuarchive.org/g/", false),
            bough_core::DEFAULT_SHELL_USER_AGENT
        );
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

    #[test]
    fn test_declarative_chan_settings_section_specs_cover_all_five_sections() {
        use bough_runtime::SettingsControlSpec;

        let sandbox = TestSandbox::new("declarative_chan_settings_specs");
        let default_storage = sandbox.join("default_storage");
        let default_shots = sandbox.join("default_shots");
        let custom_storage = sandbox.join("custom_storage");

        let mut settings = AppSettings::default();
        settings.bind_default_dirs(default_storage.clone(), default_shots.clone());
        settings.storage_directory = custom_storage.clone();
        settings.storage_directory_override = Some(custom_storage.clone());
        settings.post_filters.insert(
            "subject".to_string(),
            "# comment\n/general/i; boards:g;\n/hiring/i;".to_string(),
        );

        let mut cookie_store = ChanCookieStore::default();
        cookie_store.set("4chan_pass", "verified_tok");
        let mut state: ChanSettingsState<String> =
            ChanSettingsState::new_with(&settings, &cookie_store);
        state.active_filter_category = "subject".to_string();

        // 1. General section: Browsing & Appearance, Thread Auto-Updates, Imageboard Endpoints (ChanSite)
        let general = chan_settings_section_spec(
            "general",
            &state,
            &settings,
            &default_storage,
            &default_shots,
        );
        assert_eq!(general.cards.len(), 3);
        assert_eq!(general.cards[0].title, "Browsing & Appearance");
        assert_eq!(general.cards[1].title, "Thread Auto-Updates");
        assert_eq!(general.cards[2].title, "Imageboard Endpoints (ChanSite)");

        // DispatchCardWidthMode via SegmentedChoices
        let width_msg = general.cards[0]
            .controls
            .iter()
            .find_map(|c| match c {
                SettingsControlSpec::SegmentedChoices { options, .. } => {
                    options.iter().find(|o| o.id == "tight").map(|o| o.on_select.clone())
                }
                _ => None,
            })
            .expect("PostCardWidthMode Tight choice");
        assert!(matches!(
            width_msg,
            SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight)
        ));

        // 5 ChanSite text inputs on card 2
        let site_inputs: Vec<_> = general.cards[2]
            .controls
            .iter()
            .filter_map(|c| match c {
                SettingsControlSpec::TextInput { label, on_input, .. } => {
                    Some((label.clone(), (on_input)("https://custom.invalid".to_string())))
                }
                _ => None,
            })
            .collect();
        assert_eq!(site_inputs.len(), 5);
        assert!(matches!(
            site_inputs[1].1,
            SettingsMessage::SiteApiBaseChanged(_)
        ));

        // 2. Storage section: Auto-Archive toggle + PathRow with BrowseDialog & Reset
        let storage = chan_settings_section_spec(
            "storage",
            &state,
            &settings,
            &default_storage,
            &default_shots,
        );
        assert_eq!(storage.cards.len(), 2);
        let path_row = storage.cards[1]
            .controls
            .iter()
            .find_map(|c| match c {
                SettingsControlSpec::PathRow(data) => Some(data),
                _ => None,
            })
            .expect("storage PathRow");
        assert_eq!(path_row.label, "Archives & Database Directory");
        assert!(path_row.browse_dialog.is_some());
        assert!(matches!(
            path_row.on_reset,
            Some(SettingsMessage::ResetStorageDirectoryToDefault)
        ));

        // 3. Screenshots section: HardPath PathRow vs RelativeToData InfoCallout + 5 template inputs
        let shots_hard = chan_settings_section_spec(
            "screenshots",
            &state,
            &settings,
            &default_storage,
            &default_shots,
        );
        assert_eq!(shots_hard.cards.len(), 2);
        assert!(shots_hard.cards[0].controls.iter().any(|c| {
            matches!(c, SettingsControlSpec::PathRow(d) if d.label == "Screenshots Directory")
        }));
        let tmpl_count = shots_hard.cards[1]
            .controls
            .iter()
            .filter(|c| matches!(c, SettingsControlSpec::TextInput { .. }))
            .count();
        assert_eq!(tmpl_count, 5);

        settings.screenshot_storage_mode = ScreenshotStorageMode::RelativeToData;
        let shots_rel = chan_settings_section_spec(
            "screenshots",
            &state,
            &settings,
            &default_storage,
            &default_shots,
        );
        assert!(shots_rel.cards[0].controls.iter().any(|c| {
            matches!(c, SettingsControlSpec::InfoCallout { text, .. } if text.contains("Active (Relative):"))
        }));

        // 4. Auth section: Posting defaults, Cookie status badges + raw import, and 4chan Pass login (password PIN)
        let auth = chan_settings_section_spec(
            "auth",
            &state,
            &settings,
            &default_storage,
            &default_shots,
        );
        assert_eq!(auth.cards.len(), 3);
        assert!(auth.cards[1].controls.iter().any(|c| {
            matches!(c, SettingsControlSpec::StatusBadges { badges } if badges.len() == 3 && badges[0].label.contains("Email Verified"))
        }));
        let has_secure_pin = auth.cards[2].controls.iter().any(|c| match c {
            SettingsControlSpec::InputRow { fields, .. } => {
                fields.iter().any(|f| f.placeholder == "PIN" && f.is_password)
            }
            _ => false,
        });
        assert!(has_secure_pin, "Pass PIN field must be marked is_password");

        // 5. Filters section: 4chan X category pills with active rule badges + TextArea
        let filters = chan_settings_section_spec(
            "filters",
            &state,
            &settings,
            &default_storage,
            &default_shots,
        );
        assert_eq!(filters.cards.len(), 1);
        let (subj_badge, total_badge_txt) = filters.cards[0]
            .controls
            .iter()
            .find_map(|c| match c {
                SettingsControlSpec::SegmentedChoices {
                    options,
                    trailing_badges,
                    ..
                } => {
                    let subj = options.iter().find(|o| o.id == "subject")?;
                    Some((
                        subj.badge.clone(),
                        trailing_badges.first().map(|b| b.label.clone()),
                    ))
                }
                _ => None,
            })
            .expect("filter category pills");
        assert_eq!(subj_badge.as_deref(), Some("2"));
        assert_eq!(total_badge_txt.as_deref(), Some("2 total active rules"));

        let area = filters
            .find_text_area("chan_filter_subject")
            .expect("chan_filter_subject TextArea");
        if let SettingsControlSpec::TextArea {
            value, on_change, ..
        } = area
        {
            assert!(value.contains("/general/i; boards:g;"));
            let emitted = on_change("/newrule/i;".to_string());
            assert!(matches!(
                emitted,
                SettingsMessage::UpdatePostFilter {
                    ref category,
                    ref filter_text
                } if category == "subject" && filter_text == "/newrule/i;"
            ));
        } else {
            panic!("expected TextArea");
        }
    }
}
