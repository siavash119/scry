use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use scry_core::{CardWidthMode, CustomColors, TestSandbox};
use serde::{Deserialize, Serialize};

pub use crate::model::api::endpoint::{
    ChanDialect, ChanSite, EIGHT_CHAN_MOE_SITE_ID, FOUR_CHAN_SITE_ID, SiteId, SiteRegistry,
};
pub use crate::model::api::external_archive::{
    ArchivesImportReport, ExternalArchiveKind, ExternalArchiveProvider,
    default_external_archive_providers, extract_domain_from_url, format_board_csv,
    import_4chan_x_archives_json, parse_board_csv, unique_provider_id,
};
use crate::model::api::endpoint::{
    DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS, DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT,
    DEFAULT_CHAN_API_MIN_INTERVAL_MS, DEFAULT_CHAN_MEDIA_MAX_CONCURRENT, RateLimitConfig,
};
pub use crate::model::archive_store::{
    ArchiveNamingConfig, ArchiveStore, DEFAULT_ARCHIVE_MEDIA_FILENAME_TEMPLATE,
    DEFAULT_ARCHIVE_THREAD_FOLDER_TEMPLATE,
};
use crate::model::cookie_store::ChanCookieStore;
pub use crate::model::session::ScreenshotPlan;
pub use scry_core::{
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE, ScreenshotFilenameConfig, ScreenshotStorageMode,
};

/// Ergonomic alias re-exporting [`scry_core::CardWidthMode`] (`Tight`, `Fixed`, `Expand`).
pub type PostCardWidthMode = scry_core::CardWidthMode;

/// Re-export shared [`scry_core::GalleryLayoutMode`] (`Tight` vs `Fixed`).
pub use scry_core::GalleryLayoutMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogNavigationMode {
    /// Default sequential catalog navigation (`j` next thread, `k` previous thread).
    #[default]
    Linear,
    /// 2D Vim grid navigation (`h` left, `j` down one row, `k` up one row, `l` right).
    VimGrid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "AppSettingsWire", into = "AppSettingsWire")]
pub struct AppSettings {
    pub storage_directory: PathBuf,
    pub storage_directory_override: Option<PathBuf>,
    pub rolling_cache_dir: Option<PathBuf>,
    pub archive_override: scry_core::PluginArchiveOverride,
    pub card_layout_override: scry_core::PluginCardLayoutOverride,
    pub archive_naming_config: ArchiveNamingConfig,
    pub site_registry: SiteRegistry,
    pub auto_update_threads: bool,
    pub auto_update_interval_secs: u64,
    pub auto_refresh_stale_boards_mins: u32,
    pub auto_scroll_at_bottom: bool,
    pub auto_scroll_background_at_bottom: bool,
    pub post_font_size: u16,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: PostCardWidthMode,
    pub post_card_max_width: f32,
    pub gallery_layout_mode: GalleryLayoutMode,
    pub catalog_navigation_mode: CatalogNavigationMode,
    pub post_filters: HashMap<String, String>,
    pub default_post_name: String,
    pub deletion_password: String,
    pub enforce_rate_limits: bool,
    pub chan_api_min_interval_ms: u64,
    pub chan_media_max_concurrent: usize,
    pub archive_api_min_interval_ms: u64,
    pub archive_media_max_concurrent: usize,
    pub external_archives: Vec<ExternalArchiveProvider>,
    pub show_archive_subposts: bool,
    pub soundpost_trusted_hosts: Vec<String>,
    pub extra_flags_enabled: bool,
    pub extra_flags_submit_enabled: bool,
    pub extra_flags_region: Vec<String>,
    pub extra_flags_api_base: String,
    pub extra_flags_assets_base: String,
    pub board_selected_flags: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppSettingsWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    storage_directory: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rolling_cache_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archive_override: Option<scry_core::PluginArchiveOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    card_layout_override: Option<scry_core::PluginCardLayoutOverride>,
    #[serde(default)]
    archive_naming_config: ArchiveNamingConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    site_registry: Option<SiteRegistry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    site: Option<ChanSite>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auto_archive: Option<bool>,
    #[serde(default = "default_true")]
    auto_update_threads: bool,
    #[serde(default = "default_auto_update_interval_secs")]
    auto_update_interval_secs: u64,
    #[serde(default)]
    auto_refresh_stale_boards_mins: u32,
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
    catalog_navigation_mode: CatalogNavigationMode,
    #[serde(default)]
    post_filters: HashMap<String, String>,
    #[serde(default)]
    default_post_name: String,
    #[serde(default = "generate_default_password")]
    deletion_password: String,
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
    #[serde(default = "crate::model::soundpost::default_soundpost_trusted_hosts")]
    soundpost_trusted_hosts: Vec<String>,
    #[serde(default)]
    extra_flags_enabled: bool,
    #[serde(default)]
    extra_flags_submit_enabled: bool,
    #[serde(default)]
    extra_flags_region: Vec<String>,
    #[serde(default = "default_extra_flags_api_base")]
    extra_flags_api_base: String,
    #[serde(default = "default_extra_flags_assets_base")]
    extra_flags_assets_base: String,
    #[serde(default)]
    board_selected_flags: HashMap<String, String>,
}

impl From<AppSettings> for AppSettingsWire {
    fn from(mut s: AppSettings) -> Self {
        s.site_registry.normalize();
        s.archive_naming_config.normalize();
        let os_storage = dirs_storage_dir();
        let storage_directory = s.storage_directory_override.or_else(|| {
            (!s.storage_directory.as_os_str().is_empty() && s.storage_directory != os_storage)
                .then_some(s.storage_directory)
        });

        let rolling_cache_dir = s
            .rolling_cache_dir
            .filter(|p| !p.as_os_str().is_empty());

        Self {
            storage_directory,
            rolling_cache_dir,
            archive_override: Some(s.archive_override),
            card_layout_override: Some(s.card_layout_override),
            archive_naming_config: s.archive_naming_config,
            site_registry: Some(s.site_registry),
            site: None,
            api_base_url: None,
            auto_archive: None,
            auto_update_threads: s.auto_update_threads,
            auto_update_interval_secs: s.auto_update_interval_secs,
            auto_refresh_stale_boards_mins: AppSettings::clamp_auto_refresh_stale_boards_mins(
                s.auto_refresh_stale_boards_mins,
            ),
            auto_scroll_at_bottom: s.auto_scroll_at_bottom,
            auto_scroll_background_at_bottom: s.auto_scroll_background_at_bottom,
            post_font_size: Some(AppSettings::clamp_post_font_size(s.post_font_size)),
            post_font_scale: None,
            op_comment_max_height: s.op_comment_max_height,
            post_card_width_mode: s.post_card_width_mode,
            post_card_max_width: s.post_card_max_width,
            gallery_layout_mode: s.gallery_layout_mode,
            catalog_navigation_mode: s.catalog_navigation_mode,
            post_filters: s.post_filters,
            default_post_name: s.default_post_name,
            deletion_password: s.deletion_password,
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
            soundpost_trusted_hosts: s.soundpost_trusted_hosts,
            extra_flags_enabled: s.extra_flags_enabled,
            extra_flags_submit_enabled: s.extra_flags_submit_enabled,
            extra_flags_region: s.extra_flags_region,
            extra_flags_api_base: s.extra_flags_api_base,
            extra_flags_assets_base: s.extra_flags_assets_base,
            board_selected_flags: s.board_selected_flags,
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

        let site_registry = if let Some(mut reg) = w.site_registry {
            reg.normalize();
            reg
        } else if let Some(mut legacy_site) = w.site {
            let trimmed_name = legacy_site.name.trim();
            if trimmed_name.is_empty() || trimmed_name.eq_ignore_ascii_case(FOUR_CHAN_SITE_ID) {
                legacy_site.id = SiteId::four_chan();
                legacy_site.dialect = ChanDialect::FourChan;
            } else if trimmed_name.eq_ignore_ascii_case(EIGHT_CHAN_MOE_SITE_ID) {
                legacy_site.id = SiteId::eight_chan_moe();
                legacy_site.dialect = ChanDialect::LynxChan;
            } else if legacy_site.id == FOUR_CHAN_SITE_ID {
                legacy_site.id = SiteId::parse(trimmed_name)
                    .or_else(|| SiteId::slugify(trimmed_name))
                    .unwrap_or_else(SiteId::four_chan);
            }
            legacy_site.normalize();
            let mut reg = SiteRegistry::with_default_site(legacy_site);
            reg.normalize();
            reg
        } else if let Some(legacy_api) = w.api_base_url.filter(|u| !u.trim().is_empty()) {
            let mut site = ChanSite::four_chan();
            site.api_base = legacy_api;
            site.normalize();
            let mut reg = SiteRegistry::with_default_site(site);
            reg.normalize();
            reg
        } else {
            SiteRegistry::default()
        };

        if w.deletion_password.trim().is_empty() {
            w.deletion_password = generate_default_password();
        }
        w.archive_naming_config.normalize();

        let post_font_size = match w.post_font_size {
            Some(pt) => AppSettings::clamp_post_font_size(pt),
            None => w
                .post_font_scale
                .filter(|s| s.is_finite() && *s > 0.0)
                .map(|s| AppSettings::clamp_post_font_size((s * 13.0).round() as u16))
                .unwrap_or(DEFAULT_POST_FONT_SIZE_PT),
        };

        let rolling_cache_dir = w
            .rolling_cache_dir
            .filter(|p| !p.as_os_str().is_empty());

        let archive_override = match (w.archive_override, w.auto_archive) {
            (Some(ov), _) => ov,
            (None, Some(true)) => {
                scry_core::PluginArchiveOverride::custom(scry_core::ArchiveSettings {
                    retention_policy: scry_core::RetentionPolicy::ArchiveEverything,
                    ..scry_core::ArchiveSettings::default()
                })
            }
            (None, Some(false)) => {
                scry_core::PluginArchiveOverride::custom(scry_core::ArchiveSettings {
                    retention_policy: scry_core::RetentionPolicy::ArchivedOnly,
                    ..scry_core::ArchiveSettings::default()
                })
            }
            (None, None) => scry_core::PluginArchiveOverride::inherited(),
        };

        let card_layout_override = match w.card_layout_override {
            Some(ov) => ov,
            None => {
                let width_u32 = w.post_card_max_width.max(0.0).round() as u32;
                let legacy_custom = w.post_card_width_mode != PostCardWidthMode::Tight
                    || width_u32 != 0
                    || w.gallery_layout_mode != GalleryLayoutMode::Tight;
                if legacy_custom {
                    scry_core::PluginCardLayoutOverride::custom(scry_core::CardLayoutSettings {
                        card_width_mode: w.post_card_width_mode,
                        max_card_width: width_u32,
                        gallery_layout_mode: w.gallery_layout_mode,
                    })
                } else {
                    scry_core::PluginCardLayoutOverride::inherited()
                }
            }
        };

        Self {
            storage_directory,
            storage_directory_override,
            rolling_cache_dir,
            archive_override,
            card_layout_override,
            archive_naming_config: w.archive_naming_config,
            site_registry,
            auto_update_threads: w.auto_update_threads,
            auto_update_interval_secs: w.auto_update_interval_secs,
            auto_refresh_stale_boards_mins: AppSettings::clamp_auto_refresh_stale_boards_mins(
                w.auto_refresh_stale_boards_mins,
            ),
            auto_scroll_at_bottom: w.auto_scroll_at_bottom,
            auto_scroll_background_at_bottom: w.auto_scroll_background_at_bottom,
            post_font_size,
            op_comment_max_height: w.op_comment_max_height,
            post_card_width_mode: w.post_card_width_mode,
            post_card_max_width: w.post_card_max_width,
            gallery_layout_mode: w.gallery_layout_mode,
            catalog_navigation_mode: w.catalog_navigation_mode,
            post_filters: w.post_filters,
            default_post_name: w.default_post_name,
            deletion_password: w.deletion_password,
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
            soundpost_trusted_hosts: w.soundpost_trusted_hosts,
            extra_flags_enabled: w.extra_flags_enabled,
            extra_flags_submit_enabled: w.extra_flags_submit_enabled,
            extra_flags_region: w.extra_flags_region,
            extra_flags_api_base: if w.extra_flags_api_base.trim().is_empty() {
                default_extra_flags_api_base()
            } else {
                w.extra_flags_api_base
            },
            extra_flags_assets_base: if w.extra_flags_assets_base.trim().is_empty() {
                default_extra_flags_assets_base()
            } else {
                w.extra_flags_assets_base
            },
            board_selected_flags: w.board_selected_flags,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_extra_flags_api_base() -> String {
    crate::model::extra_flags::DEFAULT_EXTRA_FLAGS_API_BASE.to_string()
}

fn default_extra_flags_assets_base() -> String {
    crate::model::extra_flags::DEFAULT_EXTRA_FLAGS_ASSETS_BASE.to_string()
}

pub const DEFAULT_AUTO_UPDATE_INTERVAL_SECS: u64 = 60;
pub const MIN_AUTO_UPDATE_INTERVAL_SECS: u64 = 10;
pub const MAX_AUTO_UPDATE_INTERVAL_SECS: u64 = 3600;

pub const DEFAULT_AUTO_REFRESH_STALE_BOARDS_MINS: u32 = 0;
pub const MAX_AUTO_REFRESH_STALE_BOARDS_MINS: u32 = 10_080;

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
    scry_core::DEFAULT_SHELL_USER_AGENT.to_string()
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
            rolling_cache_dir: None,
            archive_override: scry_core::PluginArchiveOverride::inherited(),
            card_layout_override: scry_core::PluginCardLayoutOverride::inherited(),
            archive_naming_config: ArchiveNamingConfig::default(),
            site_registry: SiteRegistry::default(),
            auto_update_threads: true,
            auto_update_interval_secs: DEFAULT_AUTO_UPDATE_INTERVAL_SECS,
            auto_refresh_stale_boards_mins: DEFAULT_AUTO_REFRESH_STALE_BOARDS_MINS,
            auto_scroll_at_bottom: true,
            auto_scroll_background_at_bottom: false,
            post_font_size: DEFAULT_POST_FONT_SIZE_PT,
            op_comment_max_height: DEFAULT_OP_COMMENT_MAX_HEIGHT,
            post_card_width_mode: PostCardWidthMode::Tight,
            post_card_max_width: DEFAULT_POST_CARD_MAX_WIDTH,
            gallery_layout_mode: GalleryLayoutMode::Tight,
            catalog_navigation_mode: CatalogNavigationMode::Linear,
            post_filters: HashMap::new(),
            default_post_name: String::new(),
            deletion_password: generate_default_password(),
            enforce_rate_limits: true,
            chan_api_min_interval_ms: DEFAULT_CHAN_API_MIN_INTERVAL_MS,
            chan_media_max_concurrent: DEFAULT_CHAN_MEDIA_MAX_CONCURRENT,
            archive_api_min_interval_ms: DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS,
            archive_media_max_concurrent: DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT,
            external_archives: default_external_archive_providers(),
            show_archive_subposts: true,
            soundpost_trusted_hosts: crate::model::soundpost::default_soundpost_trusted_hosts(),
            extra_flags_enabled: false,
            extra_flags_submit_enabled: false,
            extra_flags_region: Vec::new(),
            extra_flags_api_base: default_extra_flags_api_base(),
            extra_flags_assets_base: default_extra_flags_assets_base(),
            board_selected_flags: HashMap::new(),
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

    /// Returns the active default [`ChanSite`] from [`Self::site_registry`].
    pub fn default_site_config(&self) -> &ChanSite {
        self.site_registry.default_chan_site()
    }

    /// Returns a mutable reference to the active default [`ChanSite`] in [`Self::site_registry`].
    pub fn default_site_config_mut(&mut self) -> &mut ChanSite {
        self.site_registry.default_chan_site_mut()
    }

    /// Upserts `site` into [`Self::site_registry`] and selects it as `default_site`.
    pub fn set_default_site_config(&mut self, mut site: ChanSite) {
        let trimmed_name = site.name.trim();
        if site.id == FOUR_CHAN_SITE_ID
            && !trimmed_name.is_empty()
            && !trimmed_name.eq_ignore_ascii_case(FOUR_CHAN_SITE_ID)
            && !trimmed_name.eq_ignore_ascii_case("loopback")
            && !trimmed_name.eq_ignore_ascii_case("4chan-loopback")
            && !trimmed_name.eq_ignore_ascii_case("dead-4chan")
            && let Some(slug) = SiteId::parse(trimmed_name).or_else(|| SiteId::slugify(trimmed_name))
        {
            site.id = slug;
        }
        let id = self.site_registry.upsert_site(site);
        self.site_registry.default_site = id;
    }

    /// Resolves a [`ChanSite`] by ID, falling back to [`Self::default_site_config`].
    pub fn site_for(&self, site_id: &str) -> &ChanSite {
        self.site_registry
            .get(site_id)
            .unwrap_or_else(|| self.site_registry.default_chan_site())
    }

    /// Builds the deduplicated list of [`scry_core::CookieDomainSpec`]s across all registered
    /// [`ChanSite`]s in [`Self::site_registry`] plus [`Self::external_archives`].
    pub fn all_cookie_domain_specs(&self) -> Vec<scry_core::CookieDomainSpec> {
        self.site_registry
            .all_cookie_domain_specs(&self.external_archives)
    }

    /// Clamps a thread auto-update interval (in seconds) to `[10, 3600]`.
    pub fn clamp_auto_update_interval_secs(secs: u64) -> u64 {
        secs.clamp(MIN_AUTO_UPDATE_INTERVAL_SECS, MAX_AUTO_UPDATE_INTERVAL_SECS)
    }

    /// Returns the effective thread auto-update interval in seconds, clamped to `[10, 3600]`.
    pub fn effective_auto_update_interval_secs(&self) -> u64 {
        Self::clamp_auto_update_interval_secs(self.auto_update_interval_secs)
    }

    /// Clamps stale board/catalog auto-refresh threshold (in minutes) to `[0, 10080]` (`0` = Off).
    pub fn clamp_auto_refresh_stale_boards_mins(mins: u32) -> u32 {
        mins.min(MAX_AUTO_REFRESH_STALE_BOARDS_MINS)
    }

    /// Returns the effective stale board/catalog auto-refresh threshold in minutes (`0` = Off, `<= 10080`).
    pub fn effective_auto_refresh_stale_boards_mins(&self) -> u32 {
        Self::clamp_auto_refresh_stale_boards_mins(self.auto_refresh_stale_boards_mins)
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

    /// Resolves effective [`scry_core::ArchiveSettings`] given the global shell defaults.
    pub fn effective_archive_settings(
        &self,
        global: scry_core::ArchiveSettings,
    ) -> scry_core::ArchiveSettings {
        if !self.archive_override.inherit_global {
            return self.archive_override.settings;
        }
        global
    }

    /// Resolves the effective rolling cache directory (`rolling_cache_dir` override or
    /// `{storage_directory}/rolling_cache`).
    pub fn effective_rolling_cache_dir(&self) -> PathBuf {
        self.rolling_cache_dir
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
            .cloned()
            .unwrap_or_else(|| self.storage_directory.join("rolling_cache"))
    }

    /// Resolves the effective rolling cache directory against a profile-supplied default
    /// (`PluginContext::rolling_cache_dir`).
    pub fn effective_rolling_cache_dir_with_default(&self, default_rolling: &Path) -> PathBuf {
        self.rolling_cache_dir
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
            .cloned()
            .unwrap_or_else(|| default_rolling.to_path_buf())
    }

    /// Synchronizes rate limits, external archive registry, and effective archive settings onto `client`.
    pub(crate) fn apply_to_client(
        &self,
        client: &crate::model::api::ChanClient,
        global_archive: scry_core::ArchiveSettings,
    ) {
        client.apply_rate_limits(self.rate_limit_config());
        client.set_external_archives(self.external_archives.clone());
        client.set_archive_settings(self.effective_archive_settings(global_archive));
    }

    pub fn effective_card_layout(
        &self,
        global: scry_core::CardLayoutSettings,
    ) -> scry_core::CardLayoutSettings {
        self.card_layout_override.resolve(global)
    }

    /// Synchronizes the resolved `post_card_width_mode`, `post_card_max_width`, and
    /// `gallery_layout_mode` fields from `card_layout_override.resolve(global)`.
    pub fn sync_effective_card_layout(&mut self, global: scry_core::CardLayoutSettings) {
        let eff = self.effective_card_layout(global);
        self.post_card_width_mode = eff.card_width_mode;
        self.post_card_max_width = eff.max_card_width as f32;
        self.gallery_layout_mode = eff.gallery_layout_mode;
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

    /// Binds an unset `storage_directory_override` to the isolated plugin-context default
    /// (`<plugin_data_dir>/storage`), preserving any user-customized override path.
    pub fn bind_default_storage_dir(&mut self, default_storage: PathBuf) {
        Self::bind_dir_field(
            &mut self.storage_directory,
            &mut self.storage_directory_override,
            &dirs_storage_dir(),
            default_storage,
        );
    }

    /// Updates default-bound `storage_directory` when the active profile data directory changes,
    /// while preserving explicit user overrides.
    pub fn rebind_profile_storage_dir(&mut self, prev_storage: &Path, new_storage: PathBuf) {
        Self::rebind_dir_field(
            &mut self.storage_directory,
            &mut self.storage_directory_override,
            prev_storage,
            new_storage,
        );
    }

    /// Produces a portable copy of settings for JSON bundle export, omitting machine-local default
    /// `storage_directory` while preserving explicit overrides.
    pub fn to_portable_export(&self, default_storage: &Path) -> Self {
        let mut exported = self.clone();
        Self::export_dir_field(
            &mut exported.storage_directory,
            &mut exported.storage_directory_override,
            default_storage,
            Self::default_storage_dir(),
        );
        exported
    }

    /// Resets `storage_directory` to `default_dir`, clearing `storage_directory_override`, and returns its display string.
    pub fn reset_storage_directory_to(&mut self, default_dir: PathBuf) -> String {
        self.storage_directory_override = None;
        self.storage_directory = default_dir;
        self.storage_directory.to_string_lossy().to_string()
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
        settings.site_registry.normalize();
        if settings.deletion_password.trim().is_empty() {
            settings.deletion_password = generate_default_password();
        }
        settings.archive_naming_config.normalize();
        Some(settings)
    }

    /// Returns the OS-level default storage directory: `dirs::data_dir()/scry-chan/archives/`.
    pub fn default_storage_dir() -> PathBuf {
        dirs_storage_dir()
    }

    /// Resolves the canonical destination path for saving a [`ScreenshotPlan`] according to
    /// `storage_mode` and `screenshots_directory` on `self.site_registry.default_site`.
    pub fn resolve_screenshot_output_path(
        &self,
        plan: &ScreenshotPlan,
        fallback_op_time: u64,
        storage_mode: ScreenshotStorageMode,
        screenshots_directory: &Path,
    ) -> PathBuf {
        self.resolve_screenshot_output_path_for_site(
            &self.site_registry.default_site,
            plan,
            fallback_op_time,
            storage_mode,
            screenshots_directory,
        )
    }

    /// Resolves the site-qualified destination path for saving a [`ScreenshotPlan`] according to
    /// `storage_mode` (`{storage_dir}/{site_id}/{board}/.../screenshots/` under
    /// `ScreenshotStorageMode::RelativeToArchive`).
    pub fn resolve_screenshot_output_path_for_site(
        &self,
        site_id: &SiteId,
        plan: &ScreenshotPlan,
        fallback_op_time: u64,
        storage_mode: ScreenshotStorageMode,
        screenshots_directory: &Path,
    ) -> PathBuf {
        match storage_mode {
            ScreenshotStorageMode::HardPath => screenshots_directory.join(&plan.filename),
            ScreenshotStorageMode::RelativeToArchive => {
                let store = ArchiveStore::with_site_and_naming(
                    &self.storage_directory,
                    site_id.clone(),
                    self.archive_naming_config.clone(),
                );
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

/// Deterministic state-diff summary between two [`AppSettings`] snapshots used to reconcile
/// `ChanRepository`, `SharedCookieStore`, and live `TabSession`s across UI edits, profile rebinds,
/// and `SettingsBundle` imports without manual dirty flags.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsReconciliation {
    pub settings_changed: bool,
    pub storage_dir_changed: bool,
    pub rolling_cache_dir_changed: bool,
    pub archive_override_changed: bool,
    pub archive_naming_changed: bool,
    pub sites_changed: bool,
    pub rate_limits_changed: bool,
    pub external_archives_changed: bool,
    pub filters_changed: bool,
    pub show_archive_subposts_changed: bool,
}

/// Computes the deterministic [`SettingsReconciliation`] diff between `prev` and `next`.
pub fn reconcile_settings_change(
    prev: &AppSettings,
    next: &AppSettings,
) -> SettingsReconciliation {
    let external_archives_changed = prev.external_archives != next.external_archives;
    let rate_limits_changed = prev.enforce_rate_limits != next.enforce_rate_limits
        || prev.chan_api_min_interval_ms != next.chan_api_min_interval_ms
        || prev.chan_media_max_concurrent != next.chan_media_max_concurrent
        || prev.archive_api_min_interval_ms != next.archive_api_min_interval_ms
        || prev.archive_media_max_concurrent != next.archive_media_max_concurrent
        || (external_archives_changed && prev.rate_limit_config() != next.rate_limit_config());
    SettingsReconciliation {
        settings_changed: prev != next,
        storage_dir_changed: prev.storage_directory != next.storage_directory,
        rolling_cache_dir_changed: prev.rolling_cache_dir != next.rolling_cache_dir,
        archive_override_changed: prev.archive_override != next.archive_override,
        archive_naming_changed: prev.archive_naming_config != next.archive_naming_config,
        sites_changed: prev.site_registry != next.site_registry,
        rate_limits_changed,
        external_archives_changed,
        filters_changed: prev.post_filters != next.post_filters,
        show_archive_subposts_changed: prev.show_archive_subposts != next.show_archive_subposts,
    }
}

/// Parameterized numeric stepper fields across [`ChanSettingsSection`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsNumericField {
    AutoUpdateIntervalSecs,
    AutoRefreshStaleBoardsMins,
    PostFontSizePt,
    OpCommentMaxHeightPx,
    PostCardMaxWidthPx,
    ChanApiMinIntervalMs,
    ChanMediaMaxConcurrent,
    ArchiveApiMinIntervalMs,
    ArchiveMediaMaxConcurrent,
}

impl SettingsNumericField {
    pub const ALL: [Self; 9] = [
        Self::AutoUpdateIntervalSecs,
        Self::AutoRefreshStaleBoardsMins,
        Self::PostFontSizePt,
        Self::OpCommentMaxHeightPx,
        Self::PostCardMaxWidthPx,
        Self::ChanApiMinIntervalMs,
        Self::ChanMediaMaxConcurrent,
        Self::ArchiveApiMinIntervalMs,
        Self::ArchiveMediaMaxConcurrent,
    ];

    pub fn format_effective(self, settings: &AppSettings) -> String {
        match self {
            Self::AutoUpdateIntervalSecs => {
                settings.effective_auto_update_interval_secs().to_string()
            }
            Self::AutoRefreshStaleBoardsMins => {
                settings.effective_auto_refresh_stale_boards_mins().to_string()
            }
            Self::PostFontSizePt => settings.effective_post_font_size().to_string(),
            Self::OpCommentMaxHeightPx => {
                (settings.effective_op_comment_max_height().round() as u32).to_string()
            }
            Self::PostCardMaxWidthPx => {
                (settings.effective_post_card_max_width().round() as u32).to_string()
            }
            Self::ChanApiMinIntervalMs => settings.effective_chan_api_min_interval_ms().to_string(),
            Self::ChanMediaMaxConcurrent => {
                settings.effective_chan_media_max_concurrent().to_string()
            }
            Self::ArchiveApiMinIntervalMs => {
                settings.effective_archive_api_min_interval_ms().to_string()
            }
            Self::ArchiveMediaMaxConcurrent => settings
                .effective_archive_media_max_concurrent()
                .to_string(),
        }
    }

    fn apply_raw_input(self, settings: &mut AppSettings, raw: &str) -> bool {
        let trimmed = raw.trim();
        match self {
            Self::AutoUpdateIntervalSecs => {
                if let Ok(parsed) = trimmed.parse::<u64>() {
                    settings.auto_update_interval_secs =
                        AppSettings::clamp_auto_update_interval_secs(parsed);
                    true
                } else {
                    false
                }
            }
            Self::AutoRefreshStaleBoardsMins => {
                if let Ok(parsed) = trimmed.parse::<u32>() {
                    settings.auto_refresh_stale_boards_mins =
                        AppSettings::clamp_auto_refresh_stale_boards_mins(parsed);
                    true
                } else {
                    false
                }
            }
            Self::PostFontSizePt => {
                if let Ok(parsed) = trimmed.parse::<u16>()
                    && parsed > 0
                {
                    settings.post_font_size = AppSettings::clamp_post_font_size(parsed);
                    true
                } else {
                    false
                }
            }
            Self::OpCommentMaxHeightPx => {
                if let Ok(parsed) = trimmed.parse::<f32>() {
                    settings.op_comment_max_height = AppSettings::clamp_op_comment_max_height(parsed);
                    true
                } else {
                    false
                }
            }
            Self::PostCardMaxWidthPx => {
                if let Ok(parsed) = trimmed.parse::<f32>() {
                    settings.post_card_max_width = AppSettings::clamp_post_card_max_width(parsed);
                    true
                } else {
                    false
                }
            }
            Self::ChanApiMinIntervalMs => {
                if let Ok(parsed) = trimmed.parse::<u64>() {
                    settings.chan_api_min_interval_ms = AppSettings::clamp_api_min_interval_ms(parsed);
                    true
                } else {
                    false
                }
            }
            Self::ChanMediaMaxConcurrent => {
                if let Ok(parsed) = trimmed.parse::<usize>()
                    && parsed > 0
                {
                    settings.chan_media_max_concurrent =
                        AppSettings::clamp_media_max_concurrent(parsed);
                    true
                } else {
                    false
                }
            }
            Self::ArchiveApiMinIntervalMs => {
                if let Ok(parsed) = trimmed.parse::<u64>() {
                    settings.archive_api_min_interval_ms =
                        AppSettings::clamp_api_min_interval_ms(parsed);
                    true
                } else {
                    false
                }
            }
            Self::ArchiveMediaMaxConcurrent => {
                if let Ok(parsed) = trimmed.parse::<usize>()
                    && parsed > 0
                {
                    settings.archive_media_max_concurrent =
                        AppSettings::clamp_media_max_concurrent(parsed);
                    true
                } else {
                    false
                }
            }
        }
    }

    fn apply_step(self, settings: &mut AppSettings, steps: i32) {
        if steps == 0 {
            return;
        }
        match self {
            Self::AutoUpdateIntervalSecs => {
                let delta = i64::from(steps).saturating_mul(5);
                let cur = settings.effective_auto_update_interval_secs();
                let raw = if delta >= 0 {
                    cur.saturating_add(delta as u64)
                } else {
                    cur.saturating_sub(delta.unsigned_abs())
                };
                settings.auto_update_interval_secs =
                    AppSettings::clamp_auto_update_interval_secs(raw);
            }
            Self::AutoRefreshStaleBoardsMins => {
                let delta = i64::from(steps).saturating_mul(5);
                let cur = i64::from(settings.effective_auto_refresh_stale_boards_mins());
                let raw = cur
                    .saturating_add(delta)
                    .clamp(0, i64::from(MAX_AUTO_REFRESH_STALE_BOARDS_MINS))
                    as u32;
                settings.auto_refresh_stale_boards_mins =
                    AppSettings::clamp_auto_refresh_stale_boards_mins(raw);
            }
            Self::PostFontSizePt => {
                let cur = i32::from(settings.effective_post_font_size());
                settings.post_font_size = cur
                    .saturating_add(steps)
                    .clamp(
                        i32::from(MIN_POST_FONT_SIZE_PT),
                        i32::from(MAX_POST_FONT_SIZE_PT),
                    ) as u16;
            }
            Self::OpCommentMaxHeightPx => {
                let delta = (steps as f32) * 20.0;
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
            }
            Self::PostCardMaxWidthPx => {
                let delta = (steps as f32) * 40.0;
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
            }
            Self::ChanApiMinIntervalMs => {
                let delta = i64::from(steps).saturating_mul(50);
                let cur = settings.effective_chan_api_min_interval_ms();
                let raw = if delta >= 0 {
                    cur.saturating_add(delta as u64)
                } else {
                    cur.saturating_sub(delta.unsigned_abs())
                };
                settings.chan_api_min_interval_ms = AppSettings::clamp_api_min_interval_ms(raw);
            }
            Self::ChanMediaMaxConcurrent => {
                let cur = settings.effective_chan_media_max_concurrent();
                let raw = if steps >= 0 {
                    cur.saturating_add(steps as usize)
                } else {
                    cur.saturating_sub(steps.unsigned_abs() as usize)
                };
                settings.chan_media_max_concurrent = AppSettings::clamp_media_max_concurrent(raw);
            }
            Self::ArchiveApiMinIntervalMs => {
                let delta = i64::from(steps).saturating_mul(100);
                let cur = settings.effective_archive_api_min_interval_ms();
                let raw = if delta >= 0 {
                    cur.saturating_add(delta as u64)
                } else {
                    cur.saturating_sub(delta.unsigned_abs())
                };
                settings.archive_api_min_interval_ms = AppSettings::clamp_api_min_interval_ms(raw);
            }
            Self::ArchiveMediaMaxConcurrent => {
                let cur = settings.effective_archive_media_max_concurrent();
                let raw = if steps >= 0 {
                    cur.saturating_add(steps as usize)
                } else {
                    cur.saturating_sub(steps.unsigned_abs() as usize)
                };
                settings.archive_media_max_concurrent =
                    AppSettings::clamp_media_max_concurrent(raw);
            }
        }
    }

    fn apply_zero(self, settings: &mut AppSettings) {
        match self {
            Self::AutoRefreshStaleBoardsMins => settings.auto_refresh_stale_boards_mins = 0,
            Self::OpCommentMaxHeightPx => settings.op_comment_max_height = 0.0,
            Self::PostCardMaxWidthPx => settings.post_card_max_width = 0.0,
            _ => {}
        }
    }

    fn apply_reset(self, settings: &mut AppSettings) -> &'static str {
        match self {
            Self::AutoUpdateIntervalSecs => {
                settings.auto_update_interval_secs = DEFAULT_AUTO_UPDATE_INTERVAL_SECS;
                "Reset auto-update interval to default."
            }
            Self::AutoRefreshStaleBoardsMins => {
                settings.auto_refresh_stale_boards_mins = DEFAULT_AUTO_REFRESH_STALE_BOARDS_MINS;
                "Reset stale board/catalog auto-refresh to Off."
            }
            Self::PostFontSizePt => {
                settings.post_font_size = DEFAULT_POST_FONT_SIZE_PT;
                "Reset post font size to default (13pt)."
            }
            Self::OpCommentMaxHeightPx => {
                settings.op_comment_max_height = DEFAULT_OP_COMMENT_MAX_HEIGHT;
                "Reset OP comment max height to default."
            }
            Self::PostCardMaxWidthPx => {
                settings.post_card_max_width = DEFAULT_POST_CARD_MAX_WIDTH;
                "Reset post card max width to default."
            }
            Self::ChanApiMinIntervalMs => {
                settings.chan_api_min_interval_ms = DEFAULT_CHAN_API_MIN_INTERVAL_MS;
                "Reset ChanSite API min interval to 1050ms."
            }
            Self::ChanMediaMaxConcurrent => {
                settings.chan_media_max_concurrent = DEFAULT_CHAN_MEDIA_MAX_CONCURRENT;
                "Reset ChanSite media concurrency to 6."
            }
            Self::ArchiveApiMinIntervalMs => {
                settings.archive_api_min_interval_ms = DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS;
                "Reset ExternalArchive API min interval to 1500ms."
            }
            Self::ArchiveMediaMaxConcurrent => {
                settings.archive_media_max_concurrent = DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT;
                "Reset ExternalArchive media concurrency to 3."
            }
        }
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

/// Persistence and status feedback outcome returned by [`ChanSettingsState::apply_message`].
/// Repository, cookie-domain, and tab state synchronization is driven deterministically via
/// [`reconcile_settings_change`] rather than manual dirty flags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsApplyOutcome {
    pub force_save_settings: bool,
    pub save_cookies: bool,
    pub status: Option<Result<String, String>>,
}

impl SettingsApplyOutcome {
    pub const fn none() -> Self {
        Self {
            force_save_settings: false,
            save_cookies: false,
            status: None,
        }
    }

    pub fn ok(msg: impl Into<String>) -> Self {
        Self {
            force_save_settings: false,
            save_cookies: false,
            status: Some(Ok(msg.into())),
        }
    }

    pub fn force_save_ok(msg: impl Into<String>) -> Self {
        Self {
            force_save_settings: true,
            save_cookies: false,
            status: Some(Ok(msg.into())),
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            force_save_settings: false,
            save_cookies: false,
            status: Some(Err(msg.into())),
        }
    }
}

/// Concrete toolkit-free state machine for `ChanPlugin` settings form inputs.
#[derive(Debug, Clone)]
pub struct ChanSettingsState {
    pub active_filter_category: String,
    pub filter_draft_action: crate::model::filter::FilterAction,
    pub filter_draft_pattern: String,
    pub filter_draft_boards: String,
    pub filter_draft_error: Option<String>,
    pub storage_input: String,
    pub rolling_cache_input: String,
    pub archive_drafts: scry_runtime::ArchiveSettingsDrafts,
    pub card_layout_max_width_draft: String,
    pub selected_site_id: SiteId,
    pub site_name_input: String,
    pub site_dialect_input: ChanDialect,
    pub site_api_base_input: String,
    pub site_image_base_input: String,
    pub site_static_base_input: String,
    pub site_sys_base_input: String,
    pub new_site_id_input: String,
    pub new_site_name_input: String,
    pub new_site_dialect: ChanDialect,
    pub new_site_api_base_input: String,
    pub new_site_image_base_input: String,
    pub new_site_static_base_input: String,
    pub new_site_sys_base_input: String,
    pub filter_inputs: HashMap<String, String>,
    pub numeric_inputs: HashMap<SettingsNumericField, String>,
    pub pass_token_input: String,
    pub pass_pin_input: String,
    pub raw_cookie_input: String,
    pub default_name_input: String,
    pub deletion_password_input: String,
    pub archive_thread_folder_template_input: String,
    pub archive_media_filename_template_input: String,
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
    pub soundpost_trusted_hosts_input: String,
    pub extra_flags_api_base_input: String,
    pub extra_flags_assets_base_input: String,
    pub extra_flags_level_options: Vec<Vec<String>>,
    pub extra_flags_loading_level: Option<usize>,
    pub extra_flags_cache_dir: PathBuf,
    pub is_authenticating_pass: bool,
    pub active_cookie_names: Vec<String>,
    pub has_active_pass: bool,
    pub has_posting_cookie: bool,
    pub has_captcha_ticket: bool,
    pub domain_cookie_status: HashMap<String, DomainCookieStatus>,
}

impl Default for ChanSettingsState {
    fn default() -> Self {
        Self::new(&AppSettings::default())
    }
}

impl ChanSettingsState {
    pub fn new(settings: &AppSettings) -> Self {
        let selected_site = settings.default_site_config();
        let mut numeric_inputs = HashMap::with_capacity(SettingsNumericField::ALL.len());
        for field in SettingsNumericField::ALL {
            numeric_inputs.insert(field, field.format_effective(settings));
        }

        let mut state = Self {
            active_filter_category: "comment".to_string(),
            filter_draft_action: crate::model::filter::FilterAction::Hide,
            filter_draft_pattern: String::new(),
            filter_draft_boards: String::new(),
            filter_draft_error: None,
            storage_input: settings.storage_directory.to_string_lossy().to_string(),
            rolling_cache_input: settings
                .effective_rolling_cache_dir()
                .to_string_lossy()
                .to_string(),
            archive_drafts: scry_runtime::ArchiveSettingsDrafts::from_settings(
                settings.archive_override.settings,
            ),
            card_layout_max_width_draft: (settings.post_card_max_width.max(0.0).round() as u32)
                .to_string(),
            selected_site_id: selected_site.id.clone(),
            site_name_input: selected_site.name.clone(),
            site_dialect_input: selected_site.dialect,
            site_api_base_input: selected_site.api_base.clone(),
            site_image_base_input: selected_site.image_base.clone(),
            site_static_base_input: selected_site.static_base.clone(),
            site_sys_base_input: selected_site.sys_base.clone(),
            new_site_id_input: String::new(),
            new_site_name_input: String::new(),
            new_site_dialect: ChanDialect::LynxChan,
            new_site_api_base_input: String::new(),
            new_site_image_base_input: String::new(),
            new_site_static_base_input: String::new(),
            new_site_sys_base_input: String::new(),
            filter_inputs: settings.post_filters.clone(),
            numeric_inputs,
            pass_token_input: String::new(),
            pass_pin_input: String::new(),
            raw_cookie_input: String::new(),
            default_name_input: settings.default_post_name.clone(),
            deletion_password_input: settings.deletion_password.clone(),
            archive_thread_folder_template_input: String::new(),
            archive_media_filename_template_input: String::new(),
            selected_archive_provider_id: settings
                .external_archives
                .first()
                .map(|p| p.id.clone())
                .unwrap_or_default(),
            selected_archive_name_input: String::new(),
            selected_archive_base_url_input: String::new(),
            selected_archive_boards_input: String::new(),
            selected_archive_files_input: String::new(),
            selected_archive_interval_override_input: String::new(),
            new_archive_name_input: String::new(),
            new_archive_base_url_input: String::new(),
            new_archive_boards_input: String::new(),
            new_archive_files_input: String::new(),
            archives_json_path_input: String::new(),
            archives_json_paste_input: String::new(),
            soundpost_trusted_hosts_input:
                crate::model::soundpost::format_soundpost_trusted_hosts(
                    &settings.soundpost_trusted_hosts,
                ),
            extra_flags_api_base_input: settings.extra_flags_api_base.clone(),
            extra_flags_assets_base_input: settings.extra_flags_assets_base.clone(),
            extra_flags_level_options: Vec::new(),
            extra_flags_loading_level: None,
            extra_flags_cache_dir: settings.storage_directory.join("extra_flags_cache"),
            is_authenticating_pass: false,
            active_cookie_names: Vec::new(),
            has_active_pass: false,
            has_posting_cookie: false,
            has_captcha_ticket: false,
            domain_cookie_status: HashMap::new(),
        };
        state.sync_external_archive_inputs(settings);
        state.sync_archive_naming_inputs(settings);
        state
    }

    pub fn new_with(settings: &AppSettings, cookie_store: &ChanCookieStore) -> Self {
        let mut state = Self::new(settings);
        state.sync_cookies(cookie_store);
        state
    }

    pub fn new_with_rolling_default(
        settings: &AppSettings,
        cookie_store: &ChanCookieStore,
        default_rolling: &Path,
    ) -> Self {
        let mut state = Self::new_with(settings, cookie_store);
        state.rolling_cache_input = settings
            .effective_rolling_cache_dir_with_default(default_rolling)
            .to_string_lossy()
            .to_string();
        state
    }

    pub fn numeric_input(&self, field: SettingsNumericField) -> &str {
        self.numeric_inputs
            .get(&field)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn sync_numeric_inputs(&mut self, settings: &AppSettings) {
        for field in SettingsNumericField::ALL {
            self.numeric_inputs
                .insert(field, field.format_effective(settings));
        }
    }

    /// Synchronizes all transient text/editor buffers from `settings`.
    pub fn sync_from_settings(&mut self, settings: &AppSettings) {
        self.storage_input = settings.storage_directory.to_string_lossy().to_string();
        self.rolling_cache_input = settings
            .effective_rolling_cache_dir()
            .to_string_lossy()
            .to_string();
        self.archive_drafts
            .sync_from(settings.archive_override.settings);
        self.card_layout_max_width_draft =
            (settings.post_card_max_width.max(0.0).round() as u32).to_string();
        self.sync_site_inputs(settings);
        self.default_name_input = settings.default_post_name.clone();
        self.deletion_password_input = settings.deletion_password.clone();
        self.sync_numeric_inputs(settings);
        self.sync_external_archive_inputs(settings);
        self.sync_archive_naming_inputs(settings);
        self.soundpost_trusted_hosts_input =
            crate::model::soundpost::format_soundpost_trusted_hosts(
                &settings.soundpost_trusted_hosts,
            );
        self.extra_flags_api_base_input = settings.extra_flags_api_base.clone();
        self.extra_flags_assets_base_input = settings.extra_flags_assets_base.clone();
        self.filter_inputs = settings.post_filters.clone();
        self.filter_draft_error = None;
    }

    pub fn step_numeric(
        &mut self,
        settings: &mut AppSettings,
        field: SettingsNumericField,
        steps: i32,
    ) {
        field.apply_step(settings, steps);
        self.numeric_inputs
            .insert(field, field.format_effective(settings));
    }

    pub fn apply_numeric_input(
        &mut self,
        settings: &mut AppSettings,
        field: SettingsNumericField,
        value: String,
    ) -> bool {
        let updated = field.apply_raw_input(settings, &value);
        self.numeric_inputs.insert(field, value);
        updated
    }

    pub fn set_numeric_zero(&mut self, settings: &mut AppSettings, field: SettingsNumericField) {
        field.apply_zero(settings);
        self.numeric_inputs
            .insert(field, field.format_effective(settings));
    }

    pub fn reset_numeric(
        &mut self,
        settings: &mut AppSettings,
        field: SettingsNumericField,
    ) -> &'static str {
        let msg = field.apply_reset(settings);
        self.numeric_inputs
            .insert(field, field.format_effective(settings));
        msg
    }

    pub fn reset_rate_limits(&mut self, settings: &mut AppSettings) {
        settings.enforce_rate_limits = true;
        settings.chan_api_min_interval_ms = DEFAULT_CHAN_API_MIN_INTERVAL_MS;
        settings.chan_media_max_concurrent = DEFAULT_CHAN_MEDIA_MAX_CONCURRENT;
        settings.archive_api_min_interval_ms = DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS;
        settings.archive_media_max_concurrent = DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT;
        self.sync_numeric_inputs(settings);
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

    pub fn selected_site<'a>(&self, settings: &'a AppSettings) -> &'a ChanSite {
        settings
            .site_registry
            .get_by_id(&self.selected_site_id)
            .unwrap_or_else(|| settings.default_site_config())
    }

    pub fn sync_site_inputs(&mut self, settings: &AppSettings) {
        let site = self.selected_site(settings).clone();
        self.selected_site_id = site.id;
        self.site_name_input = site.name;
        self.site_dialect_input = site.dialect;
        self.site_api_base_input = site.api_base;
        self.site_image_base_input = site.image_base;
        self.site_static_base_input = site.static_base;
        self.site_sys_base_input = site.sys_base;
    }

    pub fn staged_site_config(&self, settings: &AppSettings) -> ChanSite {
        let current = self.selected_site(settings);
        let dialect = if current.id.is_builtin() {
            current.dialect
        } else {
            self.site_dialect_input
        };
        let mut site = ChanSite {
            id: current.id.clone(),
            name: self.site_name_input.clone(),
            dialect,
            api_base: self.site_api_base_input.clone(),
            image_base: self.site_image_base_input.clone(),
            static_base: self.site_static_base_input.clone(),
            sys_base: self.site_sys_base_input.clone(),
        };
        site.normalize();
        site
    }

    pub fn is_site_config_dirty(&self, settings: &AppSettings) -> bool {
        &self.staged_site_config(settings) != self.selected_site(settings)
    }

    pub fn apply_site_config(&mut self, settings: &mut AppSettings) -> ChanSite {
        let site = self.staged_site_config(settings);
        let id = settings.site_registry.upsert_site(site.clone());
        self.selected_site_id = id;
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
            .map(|s| scry_core::normalize_cookie_domain(&s.primary_domain))
            .filter(|d| !d.is_empty())
            .collect();
        for origin_key in snap.origins.keys() {
            let d = scry_core::normalize_cookie_domain(origin_key);
            if !d.is_empty() {
                domains.insert(d);
            }
        }
        for c_dom in &challenged {
            let d = scry_core::normalize_cookie_domain(c_dom);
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

    pub fn sync_archive_naming_inputs(&mut self, settings: &AppSettings) {
        self.archive_thread_folder_template_input = settings
            .archive_naming_config
            .effective_thread_folder_template()
            .to_string();
        self.archive_media_filename_template_input = settings
            .archive_naming_config
            .effective_media_filename_template()
            .to_string();
    }

    pub fn staged_archive_naming_config(&self) -> ArchiveNamingConfig {
        let mut cfg = ArchiveNamingConfig {
            thread_folder_template: self.archive_thread_folder_template_input.clone(),
            media_filename_template: self.archive_media_filename_template_input.clone(),
        };
        cfg.normalize();
        cfg
    }

    pub fn is_archive_naming_config_dirty(&self, settings: &AppSettings) -> bool {
        let active = &settings.archive_naming_config;
        self.archive_thread_folder_template_input.trim() != active.effective_thread_folder_template()
            || self.archive_media_filename_template_input.trim()
                != active.effective_media_filename_template()
    }

    pub fn apply_archive_naming_config(&mut self, settings: &mut AppSettings) -> ArchiveNamingConfig {
        let cfg = self.staged_archive_naming_config();
        settings.archive_naming_config = cfg.clone();
        self.sync_archive_naming_inputs(settings);
        cfg
    }

    pub fn reset_archive_naming_config(&mut self, settings: &mut AppSettings) -> ArchiveNamingConfig {
        let cfg = ArchiveNamingConfig::default();
        settings.archive_naming_config = cfg.clone();
        self.sync_archive_naming_inputs(settings);
        cfg
    }

    /// Commits all staged path, site, and posting-default inputs into `settings`.
    pub fn save_all_staged(&mut self, settings: &mut AppSettings) {
        let _ = self.apply_storage_path(settings);
        let _ = self.apply_site_config(settings);
        let _ = self.apply_archive_naming_config(settings);
        self.save_posting_defaults(settings);
    }

    /// Updates a filter category's text in both `self.filter_inputs` and `settings.post_filters`.
    pub fn update_post_filter(
        &mut self,
        settings: &mut AppSettings,
        category: String,
        filter_text: String,
    ) {
        self.filter_inputs
            .insert(category.clone(), filter_text.clone());
        settings.post_filters.insert(category, filter_text);
    }

    /// Clears all filter rules for `category`.
    pub fn clear_filter_category(&mut self, settings: &mut AppSettings, category: &str) {
        self.filter_inputs
            .insert(category.to_string(), String::new());
        settings.post_filters.remove(category);
    }

    /// Imports cookies/headers from `self.raw_cookie_input` into `cookie_store`.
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

    fn import_archives_json_raw(
        &mut self,
        settings: &mut AppSettings,
        raw_json: &str,
        clear_paste_input: bool,
    ) -> SettingsApplyOutcome {
        match import_4chan_x_archives_json(
            &mut settings.external_archives,
            raw_json,
            MIN_API_MIN_INTERVAL_MS,
            MAX_API_MIN_INTERVAL_MS,
        ) {
            Ok(report) => {
                if clear_paste_input {
                    self.archives_json_paste_input.clear();
                }
                self.sync_external_archive_inputs(settings);
                SettingsApplyOutcome::force_save_ok(report.summary_message())
            }
            Err(e) => SettingsApplyOutcome::err(e),
        }
    }

    /// Applies a [`SettingsMessage`] directly to `self`, `settings`, and `cookie_store` without
    /// intermediate pass-through enums or manual repo-sync flags.
    pub fn apply_message(
        &mut self,
        settings: &mut AppSettings,
        cookie_store: &mut ChanCookieStore,
        default_storage: &Path,
        msg: SettingsMessage,
    ) -> SettingsApplyOutcome {
        let default_rolling = default_storage.join("rolling_cache");
        self.apply_message_with_rolling_default(
            settings,
            cookie_store,
            default_storage,
            &default_rolling,
            scry_core::ArchiveSettings::default(),
            msg,
        )
    }

    pub fn apply_message_with_rolling_default(
        &mut self,
        settings: &mut AppSettings,
        cookie_store: &mut ChanCookieStore,
        default_storage: &Path,
        default_rolling: &Path,
        global_archive: scry_core::ArchiveSettings,
        msg: SettingsMessage,
    ) -> SettingsApplyOutcome {
        self.apply_message_with_globals(
            settings,
            cookie_store,
            default_storage,
            default_rolling,
            global_archive,
            scry_core::CardLayoutSettings::default(),
            msg,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_message_with_globals(
        &mut self,
        settings: &mut AppSettings,
        cookie_store: &mut ChanCookieStore,
        default_storage: &Path,
        default_rolling: &Path,
        global_archive: scry_core::ArchiveSettings,
        global_card_layout: scry_core::CardLayoutSettings,
        msg: SettingsMessage,
    ) -> SettingsApplyOutcome {
        match msg {
            SettingsMessage::StorageInputChanged(val) => {
                self.storage_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::StorageDirectoryPicked(path_opt) => {
                let Some(path) = path_opt else {
                    return SettingsApplyOutcome::none();
                };
                self.storage_input = path.to_string_lossy().to_string();
                let Some(new_dir) = self.apply_storage_path(settings) else {
                    return SettingsApplyOutcome::none();
                };
                if new_dir == default_storage {
                    settings.storage_directory_override = None;
                }
                SettingsApplyOutcome::force_save_ok(format!(
                    "Saved storage directory: {}",
                    new_dir.display()
                ))
            }
            SettingsMessage::SaveStorageDirectory => {
                if let Some(new_dir) = self.apply_storage_path(settings) {
                    if new_dir == default_storage {
                        settings.storage_directory_override = None;
                    }
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Saved storage directory: {}",
                        new_dir.display()
                    ))
                } else {
                    SettingsApplyOutcome::err("Storage directory path cannot be empty.")
                }
            }
            SettingsMessage::ResetStorageDirectoryToDefault => {
                let default_dir =
                    self.reset_storage_path_to(settings, default_storage.to_path_buf());
                SettingsApplyOutcome::force_save_ok(format!(
                    "Reset storage directory to default: {}",
                    default_dir.display()
                ))
            }
            SettingsMessage::CardLayout(action) => {
                let is_reset = matches!(
                    action,
                    scry_runtime::CardLayoutSettingsAction::ResetToDefaults
                );
                let _changed = scry_runtime::apply_plugin_card_layout_override_action(
                    &mut settings.card_layout_override,
                    global_card_layout,
                    &mut self.card_layout_max_width_draft,
                    action,
                );
                settings.sync_effective_card_layout(global_card_layout);
                if is_reset {
                    SettingsApplyOutcome::force_save_ok(
                        "Reset Chan card & catalog layout to inherit global defaults.",
                    )
                } else {
                    SettingsApplyOutcome::none()
                }
            }
            SettingsMessage::ArchiveSettings(action) => {
                let is_reset = matches!(action, scry_runtime::ArchiveSettingsAction::ResetDefaults);
                let _changed = scry_runtime::apply_plugin_archive_override_action(
                    &mut settings.archive_override,
                    &mut self.archive_drafts,
                    global_archive,
                    action,
                );
                if is_reset {
                    SettingsApplyOutcome::force_save_ok(
                        "Reset Chan archiving & cache settings to inherit global defaults.",
                    )
                } else {
                    SettingsApplyOutcome::none()
                }
            }
            SettingsMessage::RollingCacheInputChanged(val) => {
                self.rolling_cache_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::RollingCacheDirectoryPicked(picked) => {
                let Some(path) = picked else {
                    return SettingsApplyOutcome::none();
                };
                self.rolling_cache_input = path.to_string_lossy().to_string();
                settings.rolling_cache_dir = (path != default_rolling).then_some(path.clone());
                SettingsApplyOutcome::force_save_ok(format!(
                    "Saved rolling cache directory: {}",
                    path.display()
                ))
            }
            SettingsMessage::SaveRollingCacheDirectory => {
                let trimmed = self.rolling_cache_input.trim();
                if trimmed.is_empty() {
                    settings.rolling_cache_dir = None;
                    let def = settings.effective_rolling_cache_dir_with_default(default_rolling);
                    self.rolling_cache_input = def.to_string_lossy().to_string();
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Reset rolling cache directory to default: {}",
                        def.display()
                    ))
                } else {
                    let path = PathBuf::from(trimmed);
                    settings.rolling_cache_dir = (path != default_rolling).then_some(path.clone());
                    self.rolling_cache_input = path.to_string_lossy().to_string();
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Saved rolling cache directory: {}",
                        path.display()
                    ))
                }
            }
            SettingsMessage::ResetRollingCacheDirectoryToDefault => {
                settings.rolling_cache_dir = None;
                let def = settings.effective_rolling_cache_dir_with_default(default_rolling);
                self.rolling_cache_input = def.to_string_lossy().to_string();
                SettingsApplyOutcome::force_save_ok(format!(
                    "Reset rolling cache directory to default: {}",
                    def.display()
                ))
            }
            SettingsMessage::BrowseRollingCacheDirectory
            | SettingsMessage::OpenRollingCacheDirectoryInFileManager => {
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ArchiveThreadFolderTemplateChanged(val) => {
                self.archive_thread_folder_template_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ArchiveMediaFilenameTemplateChanged(val) => {
                self.archive_media_filename_template_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SaveArchiveNamingConfig => {
                self.apply_archive_naming_config(settings);
                SettingsApplyOutcome::force_save_ok("Saved archive naming templates.")
            }
            SettingsMessage::ResetArchiveNamingConfig => {
                self.reset_archive_naming_config(settings);
                SettingsApplyOutcome::force_save_ok(
                    "Reset archive naming templates to defaults.",
                )
            }
            SettingsMessage::ToggleAutoUpdate => {
                settings.auto_update_threads = !settings.auto_update_threads;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ToggleAutoScrollAtBottom => {
                settings.auto_scroll_at_bottom = !settings.auto_scroll_at_bottom;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ToggleAutoScrollBackgroundAtBottom => {
                if settings.auto_scroll_at_bottom {
                    settings.auto_scroll_background_at_bottom =
                        !settings.auto_scroll_background_at_bottom;
                }
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NumericInputChanged { field, value } => {
                let _ = self.apply_numeric_input(settings, field, value);
                if field == SettingsNumericField::PostCardMaxWidthPx {
                    let w = settings.post_card_max_width.max(0.0).round() as u32;
                    let _ = scry_runtime::apply_plugin_card_layout_override_action(
                        &mut settings.card_layout_override,
                        global_card_layout,
                        &mut self.card_layout_max_width_draft,
                        scry_runtime::CardLayoutSettingsAction::SetMaxCardWidth(w),
                    );
                }
                SettingsApplyOutcome::none()
            }
            SettingsMessage::StepNumeric { field, steps } => {
                self.step_numeric(settings, field, steps);
                if field == SettingsNumericField::PostCardMaxWidthPx {
                    let w = settings.post_card_max_width.max(0.0).round() as u32;
                    let _ = scry_runtime::apply_plugin_card_layout_override_action(
                        &mut settings.card_layout_override,
                        global_card_layout,
                        &mut self.card_layout_max_width_draft,
                        scry_runtime::CardLayoutSettingsAction::SetMaxCardWidth(w),
                    );
                }
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SetNumericZero(field) => {
                self.set_numeric_zero(settings, field);
                if field == SettingsNumericField::PostCardMaxWidthPx {
                    let _ = scry_runtime::apply_plugin_card_layout_override_action(
                        &mut settings.card_layout_override,
                        global_card_layout,
                        &mut self.card_layout_max_width_draft,
                        scry_runtime::CardLayoutSettingsAction::SetMaxCardWidth(0),
                    );
                }
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ResetNumeric(field) => {
                let status_msg = self.reset_numeric(settings, field);
                if field == SettingsNumericField::PostCardMaxWidthPx {
                    let w = settings.post_card_max_width.max(0.0).round() as u32;
                    let _ = scry_runtime::apply_plugin_card_layout_override_action(
                        &mut settings.card_layout_override,
                        global_card_layout,
                        &mut self.card_layout_max_width_draft,
                        scry_runtime::CardLayoutSettingsAction::SetMaxCardWidth(w),
                    );
                }
                SettingsApplyOutcome::force_save_ok(status_msg)
            }
            SettingsMessage::PostCardWidthModeSelected(mode) => {
                let _ = scry_runtime::apply_plugin_card_layout_override_action(
                    &mut settings.card_layout_override,
                    global_card_layout,
                    &mut self.card_layout_max_width_draft,
                    scry_runtime::CardLayoutSettingsAction::SetCardWidthMode(mode),
                );
                settings.sync_effective_card_layout(global_card_layout);
                SettingsApplyOutcome::none()
            }
            SettingsMessage::GalleryLayoutModeSelected(mode) => {
                let _ = scry_runtime::apply_plugin_card_layout_override_action(
                    &mut settings.card_layout_override,
                    global_card_layout,
                    &mut self.card_layout_max_width_draft,
                    scry_runtime::CardLayoutSettingsAction::SetGalleryLayoutMode(mode),
                );
                settings.sync_effective_card_layout(global_card_layout);
                SettingsApplyOutcome::none()
            }
            SettingsMessage::CatalogNavigationModeSelected(mode) => {
                settings.catalog_navigation_mode = mode;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::FilterCategorySelected(category) => {
                self.active_filter_category = category;
                self.filter_draft_error = None;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::FilterDraftActionSelected(action) => {
                self.filter_draft_action = action;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::FilterDraftPatternChanged(pattern) => {
                self.filter_draft_pattern = pattern;
                self.filter_draft_error = None;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::FilterDraftBoardsChanged(boards) => {
                self.filter_draft_boards = boards;
                self.filter_draft_error = None;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::AddDraftFilterRule => {
                let selected_cat =
                    crate::model::filter::FilterField::from_key(&self.active_filter_category);
                let selected_key = selected_cat.as_key().to_string();
                match crate::model::filter::format_4chan_x_rule_line(
                    selected_cat,
                    &self.filter_draft_pattern,
                    &self.filter_draft_boards,
                    self.filter_draft_action,
                ) {
                    Ok(rule_line) => {
                        let existing = self
                            .filter_inputs
                            .get(&selected_key)
                            .or_else(|| settings.post_filters.get(&selected_key))
                            .cloned()
                            .unwrap_or_default();
                        let updated = if existing.trim().is_empty() {
                            rule_line
                        } else if existing.ends_with('\n') {
                            format!("{existing}{rule_line}")
                        } else {
                            format!("{existing}\n{rule_line}")
                        };
                        self.update_post_filter(settings, selected_key, updated);
                        self.filter_draft_pattern.clear();
                        self.filter_draft_boards.clear();
                        self.filter_draft_error = None;
                        SettingsApplyOutcome::force_save_ok(format!(
                            "Added {} filter rule.",
                            selected_cat.label()
                        ))
                    }
                    Err(err) => {
                        self.filter_draft_error = Some(err.clone());
                        SettingsApplyOutcome::err(err)
                    }
                }
            }
            SettingsMessage::ToggleFilterLine {
                category,
                line_index,
                enabled,
            } => {
                let existing = self
                    .filter_inputs
                    .get(&category)
                    .or_else(|| settings.post_filters.get(&category))
                    .cloned()
                    .unwrap_or_default();
                let updated = crate::model::filter::toggle_filter_line_in_text(
                    &existing, line_index, enabled,
                );
                self.update_post_filter(settings, category, updated);
                SettingsApplyOutcome::force_save_ok(if enabled {
                    "Enabled filter rule."
                } else {
                    "Paused filter rule."
                })
            }
            SettingsMessage::RemoveFilterLine {
                category,
                line_index,
            } => {
                let existing = self
                    .filter_inputs
                    .get(&category)
                    .or_else(|| settings.post_filters.get(&category))
                    .cloned()
                    .unwrap_or_default();
                let updated =
                    crate::model::filter::remove_filter_line_in_text(&existing, line_index);
                if updated.is_empty() {
                    self.clear_filter_category(settings, &category);
                } else {
                    self.update_post_filter(settings, category, updated);
                }
                SettingsApplyOutcome::force_save_ok("Removed filter rule.")
            }
            SettingsMessage::UpdatePostFilter {
                category,
                filter_text,
            } => {
                self.update_post_filter(settings, category, filter_text);
                self.filter_draft_error = None;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ClearFilterCategory(category) => {
                self.clear_filter_category(settings, &category);
                SettingsApplyOutcome::force_save_ok(format!(
                    "Cleared '{}' filter rules.",
                    category
                ))
            }
            SettingsMessage::SavePostFilters => {
                SettingsApplyOutcome::force_save_ok("Saved post filters.")
            }
            SettingsMessage::PassTokenChanged(val) => {
                self.pass_token_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::PassPinChanged(val) => {
                self.pass_pin_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::PassLoginCompleted(result) => {
                let err_msg = result.as_ref().err().cloned();
                if self.apply_pass_auth_outcome(cookie_store, result) {
                    SettingsApplyOutcome {
                        force_save_settings: false,
                        save_cookies: true,
                        status: Some(Ok(
                            "Authenticated 4chan Pass and saved session cookies.".to_string()
                        )),
                    }
                } else if let Some(err) = err_msg {
                    SettingsApplyOutcome::err(err)
                } else {
                    SettingsApplyOutcome::none()
                }
            }
            SettingsMessage::RawCookieInputChanged(val) => {
                self.raw_cookie_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ImportRawCookies => {
                if self.raw_cookie_input.trim().is_empty() {
                    return SettingsApplyOutcome::err(
                        "Paste a Cookie header, 4chan_pass value, or Request Headers / Request Cookies JSON first.",
                    );
                }
                if self.apply_imported_cookies(cookie_store) {
                    SettingsApplyOutcome {
                        force_save_settings: false,
                        save_cookies: true,
                        status: Some(Ok("Imported authentication cookies.".to_string())),
                    }
                } else {
                    SettingsApplyOutcome::err("No valid cookies or headers found in input.")
                }
            }
            SettingsMessage::ClearCookies => {
                self.clear_all_cookies(cookie_store);
                SettingsApplyOutcome {
                    force_save_settings: false,
                    save_cookies: true,
                    status: Some(Ok(
                        "Cleared all stored authentication cookies.".to_string()
                    )),
                }
            }
            SettingsMessage::DefaultNameChanged(val) => {
                self.update_default_name(settings, val);
                SettingsApplyOutcome::none()
            }
            SettingsMessage::DeletionPasswordChanged(val) => {
                self.update_deletion_password(settings, val);
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SavePostingDefaults => {
                self.save_posting_defaults(settings);
                SettingsApplyOutcome::force_save_ok("Saved posting defaults.")
            }
            SettingsMessage::SelectSite(site_id) => {
                if settings.site_registry.get_by_id(&site_id).is_some() {
                    self.selected_site_id = site_id;
                    self.sync_site_inputs(settings);
                }
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SetDefaultSite(site_id) => {
                if settings.site_registry.set_default_site(&site_id) {
                    self.selected_site_id = site_id.clone();
                    self.sync_site_inputs(settings);
                    let name = settings.default_site_config().name.clone();
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Set default ChanSite to '{name}' ({site_id})."
                    ))
                } else {
                    SettingsApplyOutcome::err(format!("Unknown ChanSite '{site_id}'."))
                }
            }
            SettingsMessage::SelectedSiteDialectChanged(dialect) => {
                if !self.selected_site_id.is_builtin() {
                    self.site_dialect_input = dialect;
                }
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SiteNameChanged(val) => {
                self.site_name_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SiteApiBaseChanged(val) => {
                self.site_api_base_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SiteImageBaseChanged(val) => {
                self.site_image_base_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SiteStaticBaseChanged(val) => {
                self.site_static_base_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SiteSysBaseChanged(val) => {
                self.site_sys_base_input = val;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SaveSiteConfig => {
                let site = self.apply_site_config(settings);
                SettingsApplyOutcome::force_save_ok(format!(
                    "Saved ChanSite '{}' ({}).",
                    site.name, site.api_base
                ))
            }
            SettingsMessage::ResetSiteConfig => {
                if let Some(preset) = settings.site_registry.reset_site(&self.selected_site_id) {
                    self.sync_site_inputs(settings);
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Reset ChanSite endpoints to default ({}).",
                        preset.name
                    ))
                } else {
                    self.sync_site_inputs(settings);
                    SettingsApplyOutcome::ok("Reverted unsaved endpoint edits.")
                }
            }
            SettingsMessage::DeleteSelectedCustomSite => {
                let target_id = self.selected_site_id.clone();
                match settings.site_registry.remove_custom_site(&target_id) {
                    Ok(removed) => {
                        self.selected_site_id = settings.site_registry.default_site.clone();
                        self.sync_site_inputs(settings);
                        SettingsApplyOutcome::force_save_ok(format!(
                            "Deleted custom ChanSite '{}'.",
                            removed.name
                        ))
                    }
                    Err(e) => SettingsApplyOutcome::err(e),
                }
            }
            SettingsMessage::ResetSiteRegistry => {
                settings.site_registry = SiteRegistry::default();
                self.selected_site_id = settings.site_registry.default_site.clone();
                self.sync_site_inputs(settings);
                SettingsApplyOutcome::force_save_ok(
                    "Reset ChanSite registry to built-in 4chan and 8chan.moe presets.",
                )
            }
            SettingsMessage::NewSiteIdChanged(v) => {
                self.new_site_id_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewSiteNameChanged(v) => {
                self.new_site_name_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewSiteDialectSelected(d) => {
                self.new_site_dialect = d;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewSiteApiBaseChanged(v) => {
                self.new_site_api_base_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewSiteImageBaseChanged(v) => {
                self.new_site_image_base_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewSiteStaticBaseChanged(v) => {
                self.new_site_static_base_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewSiteSysBaseChanged(v) => {
                self.new_site_sys_base_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::AddCustomSite => {
                let raw_api = self.new_site_api_base_input.trim().to_string();
                let derived_host = extract_domain_from_url(&raw_api);
                if derived_host.is_empty() {
                    return SettingsApplyOutcome::err(
                        "Enter a valid API Base URL (e.g. https://boards.example.org) to add a custom ChanSite.",
                    );
                }
                let site_id = if !self.new_site_id_input.trim().is_empty() {
                    let Some(parsed) = SiteId::parse(&self.new_site_id_input) else {
                        return SettingsApplyOutcome::err(
                            "Site ID must use lowercase letters, digits, '.', '_', or '-' (e.g. my-chan).",
                        );
                    };
                    parsed
                } else {
                    let seed = if !self.new_site_name_input.trim().is_empty() {
                        self.new_site_name_input.trim()
                    } else {
                        derived_host.as_str()
                    };
                    let Some(slug) = SiteId::slugify(seed) else {
                        return SettingsApplyOutcome::err(
                            "Could not derive a valid Site ID — enter an explicit Site ID slug.",
                        );
                    };
                    slug
                };
                let name = if self.new_site_name_input.trim().is_empty() {
                    site_id.as_str().to_string()
                } else {
                    self.new_site_name_input.trim().to_string()
                };
                let fallback_origin = raw_api.trim_end_matches('/').to_string();
                let opt_origin = |raw: &str| {
                    let t = raw.trim().trim_end_matches('/');
                    if t.is_empty() {
                        fallback_origin.clone()
                    } else {
                        t.to_string()
                    }
                };
                let site = ChanSite {
                    id: site_id,
                    name: name.clone(),
                    dialect: self.new_site_dialect,
                    api_base: fallback_origin.clone(),
                    image_base: opt_origin(&self.new_site_image_base_input),
                    static_base: opt_origin(&self.new_site_static_base_input),
                    sys_base: opt_origin(&self.new_site_sys_base_input),
                };
                match settings.site_registry.add_custom_site(site) {
                    Ok(added_id) => {
                        self.selected_site_id = added_id.clone();
                        self.new_site_id_input.clear();
                        self.new_site_name_input.clear();
                        self.new_site_api_base_input.clear();
                        self.new_site_image_base_input.clear();
                        self.new_site_static_base_input.clear();
                        self.new_site_sys_base_input.clear();
                        self.sync_site_inputs(settings);
                        SettingsApplyOutcome::force_save_ok(format!(
                            "Added custom ChanSite '{name}' ({added_id})."
                        ))
                    }
                    Err(e) => SettingsApplyOutcome::err(e),
                }
            }
            SettingsMessage::ToggleEnforceRateLimits => {
                settings.enforce_rate_limits = !settings.enforce_rate_limits;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ResetRateLimits => {
                self.reset_rate_limits(settings);
                SettingsApplyOutcome::force_save_ok(
                    "Reset network rate limits and concurrency to defaults.",
                )
            }
            SettingsMessage::ToggleShowArchiveSubposts => {
                settings.show_archive_subposts = !settings.show_archive_subposts;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SoundpostTrustedHostsChanged(raw) => {
                self.soundpost_trusted_hosts_input = raw.clone();
                settings.soundpost_trusted_hosts =
                    crate::model::soundpost::parse_soundpost_trusted_hosts(&raw);
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ResetSoundpostTrustedHosts => {
                settings.soundpost_trusted_hosts =
                    crate::model::soundpost::default_soundpost_trusted_hosts();
                self.soundpost_trusted_hosts_input =
                    crate::model::soundpost::format_soundpost_trusted_hosts(
                        &settings.soundpost_trusted_hosts,
                    );
                SettingsApplyOutcome::force_save_ok("Reset trusted Soundpost hosts to defaults.")
            }
            SettingsMessage::ToggleExtraFlagsEnabled => {
                settings.extra_flags_enabled = !settings.extra_flags_enabled;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ToggleExtraFlagsSubmitEnabled => {
                settings.extra_flags_submit_enabled = !settings.extra_flags_submit_enabled;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ExtraFlagsApiBaseChanged(raw) => {
                self.extra_flags_api_base_input = raw.clone();
                match crate::model::extra_flags::validate_extra_flags_base_url(&raw, false) {
                    Ok(valid) => {
                        settings.extra_flags_api_base = valid;
                        SettingsApplyOutcome::none()
                    }
                    Err(e) => SettingsApplyOutcome::err(e),
                }
            }
            SettingsMessage::ExtraFlagsAssetsBaseChanged(raw) => {
                self.extra_flags_assets_base_input = raw.clone();
                match crate::model::extra_flags::validate_extra_flags_base_url(&raw, false) {
                    Ok(valid) => {
                        settings.extra_flags_assets_base = format!("{valid}/");
                        SettingsApplyOutcome::none()
                    }
                    Err(e) => SettingsApplyOutcome::err(e),
                }
            }
            SettingsMessage::ResetExtraFlagsEndpoints => {
                settings.extra_flags_api_base = default_extra_flags_api_base();
                settings.extra_flags_assets_base = default_extra_flags_assets_base();
                self.extra_flags_api_base_input = settings.extra_flags_api_base.clone();
                self.extra_flags_assets_base_input = settings.extra_flags_assets_base.clone();
                SettingsApplyOutcome::force_save_ok("Reset Extra Flags endpoints to defaults.")
            }
            SettingsMessage::ExtraFlagsRegionLevelSelected { depth, value } => {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    settings.extra_flags_region.truncate(depth);
                } else if crate::model::extra_flags::is_valid_flag_segment(&trimmed) {
                    settings.extra_flags_region.truncate(depth);
                    settings.extra_flags_region.push(trimmed);
                }
                self.extra_flags_level_options.truncate(depth + 1);
                SettingsApplyOutcome::force_save_ok("Updated Extra Flag region selection.")
            }
            SettingsMessage::ClearExtraFlagsRegion => {
                settings.extra_flags_region.clear();
                self.extra_flags_level_options.truncate(1);
                SettingsApplyOutcome::force_save_ok("Cleared Extra Flag region selection.")
            }
            SettingsMessage::LoadExtraFlagsLevel(_) => SettingsApplyOutcome::none(),
            SettingsMessage::SelectExternalArchiveProvider(id) => {
                self.selected_archive_provider_id = id;
                self.sync_external_archive_inputs(settings);
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ToggleSelectedArchiveProviderEnabled => {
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
                    SettingsApplyOutcome::force_save_ok(msg)
                } else {
                    SettingsApplyOutcome::none()
                }
            }
            SettingsMessage::MoveSelectedArchiveProviderUp => {
                if let Some(idx) = settings
                    .external_archives
                    .iter()
                    .position(|p| p.id == self.selected_archive_provider_id)
                    && idx > 0
                {
                    settings.external_archives.swap(idx, idx - 1);
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Moved '{}' to priority #{}.",
                        settings.external_archives[idx - 1].name,
                        idx
                    ))
                } else {
                    SettingsApplyOutcome::none()
                }
            }
            SettingsMessage::MoveSelectedArchiveProviderDown => {
                if let Some(idx) = settings
                    .external_archives
                    .iter()
                    .position(|p| p.id == self.selected_archive_provider_id)
                    && idx + 1 < settings.external_archives.len()
                {
                    settings.external_archives.swap(idx, idx + 1);
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Moved '{}' to priority #{}.",
                        settings.external_archives[idx + 1].name,
                        idx + 2
                    ))
                } else {
                    SettingsApplyOutcome::none()
                }
            }
            SettingsMessage::SelectedArchiveNameChanged(v) => {
                self.selected_archive_name_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SelectedArchiveBaseUrlChanged(v) => {
                self.selected_archive_base_url_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SelectedArchiveBoardsChanged(v) => {
                self.selected_archive_boards_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SelectedArchiveFilesChanged(v) => {
                self.selected_archive_files_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SelectedArchiveIntervalOverrideChanged(v) => {
                self.selected_archive_interval_override_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::SaveSelectedArchiveProvider => {
                let raw_base = self.selected_archive_base_url_input.trim().to_string();
                let derived_dom = extract_domain_from_url(&raw_base);
                if derived_dom.is_empty() {
                    return SettingsApplyOutcome::err(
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
                            return SettingsApplyOutcome::err(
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
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Saved ExternalArchive '{saved_name}' ({saved_domain})."
                    ))
                } else {
                    SettingsApplyOutcome::err("Select an ExternalArchive provider to save.")
                }
            }
            SettingsMessage::DeleteSelectedArchiveProvider => {
                if let Some(idx) = settings
                    .external_archives
                    .iter()
                    .position(|p| p.id == self.selected_archive_provider_id)
                {
                    let removed = settings.external_archives.remove(idx);
                    self.sync_external_archive_inputs(settings);
                    SettingsApplyOutcome::force_save_ok(format!(
                        "Deleted ExternalArchive '{}'.",
                        removed.name
                    ))
                } else {
                    SettingsApplyOutcome::none()
                }
            }
            SettingsMessage::NewArchiveNameChanged(v) => {
                self.new_archive_name_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewArchiveBaseUrlChanged(v) => {
                self.new_archive_base_url_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewArchiveBoardsChanged(v) => {
                self.new_archive_boards_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::NewArchiveFilesChanged(v) => {
                self.new_archive_files_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::AddCustomArchiveProvider => {
                let raw_base = self.new_archive_base_url_input.trim().to_string();
                let domain = extract_domain_from_url(&raw_base);
                if domain.is_empty() {
                    return SettingsApplyOutcome::err(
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
                SettingsApplyOutcome::force_save_ok(format!(
                    "Added custom FoolFuuka ExternalArchive '{name}' ({domain})."
                ))
            }
            SettingsMessage::ResetExternalArchiveProviders => {
                settings.external_archives = default_external_archive_providers();
                self.selected_archive_provider_id = settings
                    .external_archives
                    .first()
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                self.sync_external_archive_inputs(settings);
                SettingsApplyOutcome::force_save_ok(
                    "Reset ExternalArchive providers to built-in FoolFuuka defaults.",
                )
            }
            SettingsMessage::ArchivesJsonPathChanged(v) => {
                self.archives_json_path_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ArchivesJsonFileLoaded { path, result } => match result {
                Ok(raw_json) => self.import_archives_json_raw(settings, &raw_json, false),
                Err(e) => {
                    SettingsApplyOutcome::err(format!("Failed to read {}: {e}", path.display()))
                }
            },
            SettingsMessage::ArchivesJsonPasteChanged(v) => {
                self.archives_json_paste_input = v;
                SettingsApplyOutcome::none()
            }
            SettingsMessage::ImportArchivesJsonPasted => {
                let raw_json = self.archives_json_paste_input.clone();
                self.import_archives_json_raw(settings, &raw_json, true)
            }
            SettingsMessage::ClearArchivesJsonPaste => {
                self.archives_json_paste_input.clear();
                SettingsApplyOutcome::none()
            }
            SettingsMessage::BrowseStorageDirectory
            | SettingsMessage::OpenStorageDirectoryInFileManager
            | SettingsMessage::LoginPass
            | SettingsMessage::OpenEmailVerificationSignIn
            | SettingsMessage::ArchivesJsonFilePicked(_)
            | SettingsMessage::ImportArchivesJsonFromFile
            | SettingsMessage::PasteDomainCookiesFromClipboard { .. }
            | SettingsMessage::ImportDomainCookiesFromBrowser { .. }
            | SettingsMessage::OpenPrivacySettings => SettingsApplyOutcome::none(),
        }
    }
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
    ArchiveSettings(scry_runtime::ArchiveSettingsAction),
    CardLayout(scry_runtime::CardLayoutSettingsAction),
    RollingCacheInputChanged(String),
    SaveRollingCacheDirectory,
    BrowseRollingCacheDirectory,
    RollingCacheDirectoryPicked(Option<PathBuf>),
    ResetRollingCacheDirectoryToDefault,
    OpenRollingCacheDirectoryInFileManager,
    ArchiveThreadFolderTemplateChanged(String),
    ArchiveMediaFilenameTemplateChanged(String),
    SaveArchiveNamingConfig,
    ResetArchiveNamingConfig,
    ToggleAutoUpdate,
    ToggleAutoScrollAtBottom,
    ToggleAutoScrollBackgroundAtBottom,
    NumericInputChanged {
        field: SettingsNumericField,
        value: String,
    },
    StepNumeric {
        field: SettingsNumericField,
        steps: i32,
    },
    SetNumericZero(SettingsNumericField),
    ResetNumeric(SettingsNumericField),
    PostCardWidthModeSelected(PostCardWidthMode),
    GalleryLayoutModeSelected(GalleryLayoutMode),
    CatalogNavigationModeSelected(CatalogNavigationMode),
    FilterCategorySelected(String),
    FilterDraftActionSelected(crate::model::filter::FilterAction),
    FilterDraftPatternChanged(String),
    FilterDraftBoardsChanged(String),
    AddDraftFilterRule,
    ToggleFilterLine {
        category: String,
        line_index: usize,
        enabled: bool,
    },
    RemoveFilterLine {
        category: String,
        line_index: usize,
    },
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
    SelectSite(SiteId),
    SetDefaultSite(SiteId),
    SelectedSiteDialectChanged(ChanDialect),
    SiteNameChanged(String),
    SiteApiBaseChanged(String),
    SiteImageBaseChanged(String),
    SiteStaticBaseChanged(String),
    SiteSysBaseChanged(String),
    SaveSiteConfig,
    ResetSiteConfig,
    DeleteSelectedCustomSite,
    ResetSiteRegistry,
    NewSiteIdChanged(String),
    NewSiteNameChanged(String),
    NewSiteDialectSelected(ChanDialect),
    NewSiteApiBaseChanged(String),
    NewSiteImageBaseChanged(String),
    NewSiteStaticBaseChanged(String),
    NewSiteSysBaseChanged(String),
    AddCustomSite,
    ToggleEnforceRateLimits,
    ResetRateLimits,
    ToggleShowArchiveSubposts,
    SoundpostTrustedHostsChanged(String),
    ResetSoundpostTrustedHosts,
    ToggleExtraFlagsEnabled,
    ToggleExtraFlagsSubmitEnabled,
    ExtraFlagsApiBaseChanged(String),
    ExtraFlagsAssetsBaseChanged(String),
    ResetExtraFlagsEndpoints,
    LoadExtraFlagsLevel(usize),
    ExtraFlagsRegionLevelSelected {
        depth: usize,
        value: String,
    },
    ClearExtraFlagsRegion,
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
) -> scry_runtime::SettingsBadgeSpec {
    use scry_runtime::{SettingsBadgeSpec, SettingsTone};

    let st = status.cloned().unwrap_or_default();
    if st.is_cf_challenged {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: CF Challenge ({domain})"),
            SettingsTone::Danger,
        )
        .with_icon(scry_core::IconId::TriangleExclamation)
    } else if st.has_cf_clearance && st.has_unverified_ua {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: Unmatched UA ({domain})"),
            SettingsTone::Warning,
        )
        .with_icon(scry_core::IconId::TriangleExclamation)
    } else if st.has_cf_clearance {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: cf_clearance ({domain})"),
            SettingsTone::Success,
        )
        .with_icon(scry_core::IconId::Check)
    } else if st.cookie_count > 0 {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: {} Cookie(s) ({domain})", st.cookie_count),
            SettingsTone::Info,
        )
        .with_icon(scry_core::IconId::Check)
    } else {
        SettingsBadgeSpec::new(
            format!("{label_prefix}: No Cookies ({domain})"),
            SettingsTone::Muted,
        )
    }
}

struct NumericStepperUiSpec<'a> {
    field: SettingsNumericField,
    label: &'a str,
    description: &'a str,
    value_display: String,
    placeholder: &'a str,
    input_width_px: f32,
    decrement_label: &'a str,
    can_decrement: bool,
    increment_label: &'a str,
    can_increment: bool,
    extra_chips: Vec<scry_runtime::SettingsButtonSpec<SettingsMessage>>,
    show_reset: bool,
}

fn numeric_stepper_control(
    state: &ChanSettingsState,
    spec: NumericStepperUiSpec<'_>,
) -> scry_runtime::SettingsControlSpec<SettingsMessage> {
    use scry_runtime::{SettingsButtonSpec, SettingsControlSpec, SettingsInlineInput};

    let field = spec.field;
    SettingsControlSpec::Stepper {
        label: spec.label.to_string(),
        description: Some(spec.description.to_string()),
        value_display: spec.value_display,
        inline_input: Some(SettingsInlineInput::new(
            state.numeric_input(field),
            spec.placeholder,
            spec.input_width_px,
            move |value| SettingsMessage::NumericInputChanged { field, value },
        )),
        decrement_label: spec.decrement_label.to_string(),
        on_decrement: spec
            .can_decrement
            .then_some(SettingsMessage::StepNumeric { field, steps: -1 }),
        increment_label: spec.increment_label.to_string(),
        on_increment: spec
            .can_increment
            .then_some(SettingsMessage::StepNumeric { field, steps: 1 }),
        extra_chips: spec.extra_chips,
        reset: Some(SettingsButtonSpec::reset_chip_if(
            spec.show_reset,
            SettingsMessage::ResetNumeric(field),
        )),
    }
}

/// Builds the 100% declarative [`scry_runtime::SettingsSectionSpec`] for any of the five
/// `ChanPlugin` settings sections (`general`, `auth`, `storage`, `external_archives`, `filters`).
pub fn chan_settings_section_spec(
    section_id: &str,
    state: &ChanSettingsState,
    settings: &AppSettings,
    default_storage_dir: &Path,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    let default_rolling = default_storage_dir.join("rolling_cache");
    chan_settings_section_spec_with_global_archive(
        section_id,
        state,
        settings,
        default_storage_dir,
        &default_rolling,
        scry_core::ArchiveSettings::default(),
    )
}

/// Builds the 100% declarative [`scry_runtime::SettingsSectionSpec`] for any of the five
/// `ChanPlugin` settings sections (`general`, `auth`, `storage`, `external_archives`, `filters`),
/// displaying effective inherited values from `global_archive` in the Storage section.
pub fn chan_settings_section_spec_with_global_archive(
    section_id: &str,
    state: &ChanSettingsState,
    settings: &AppSettings,
    default_storage_dir: &Path,
    default_rolling_cache_dir: &Path,
    global_archive: scry_core::ArchiveSettings,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    chan_settings_section_spec_with_globals(
        section_id,
        state,
        settings,
        default_storage_dir,
        default_rolling_cache_dir,
        global_archive,
        scry_core::CardLayoutSettings::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn chan_settings_section_spec_with_globals(
    section_id: &str,
    state: &ChanSettingsState,
    settings: &AppSettings,
    default_storage_dir: &Path,
    default_rolling_cache_dir: &Path,
    global_archive: scry_core::ArchiveSettings,
    global_card_layout: scry_core::CardLayoutSettings,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    match section_id {
        "auth" => build_auth_section_spec(state, settings),
        "storage" => build_storage_section_spec(
            state,
            settings,
            default_storage_dir,
            default_rolling_cache_dir,
            global_archive,
        ),
        "external_archives" => build_external_archives_section_spec(state, settings),
        "filters" => build_filters_section_spec(state, settings),
        _ => build_general_section_spec(state, settings, global_card_layout),
    }
}

fn build_external_archives_section_spec(
    state: &ChanSettingsState,
    settings: &AppSettings,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    use scry_runtime::{
        SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsControlSpec,
        SettingsSectionSpec, SettingsTone,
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
        SettingsBadgeSpec::new("Enforcing Per-Origin Pacing", SettingsTone::Success)
            .with_icon(scry_core::IconId::Check)
    } else {
        SettingsBadgeSpec::new(
            "Bypassing Client Spacing (429 Retry-After Active)",
            SettingsTone::Warning,
        )
        .with_icon(scry_core::IconId::TriangleExclamation)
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
            numeric_stepper_control(
                state,
                NumericStepperUiSpec {
                    field: SettingsNumericField::ChanApiMinIntervalMs,
                    label: "ChanSite API Min Interval",
                    description: "Minimum spacing in milliseconds between live imageboard JSON API requests (default 1050ms; repeated background polls of the same thread also enforce >= 10s).",
                    value_display: format!("{eff_chan_ms}ms"),
                    placeholder: "1050",
                    input_width_px: 64.0,
                    decrement_label: "−50ms",
                    can_decrement: eff_chan_ms > MIN_API_MIN_INTERVAL_MS,
                    increment_label: "+50ms",
                    can_increment: eff_chan_ms < MAX_API_MIN_INTERVAL_MS,
                    extra_chips: Vec::new(),
                    show_reset: eff_chan_ms != DEFAULT_CHAN_API_MIN_INTERVAL_MS,
                },
            ),
            numeric_stepper_control(
                state,
                NumericStepperUiSpec {
                    field: SettingsNumericField::ChanMediaMaxConcurrent,
                    label: "ChanSite Media Max Concurrent",
                    description: "Maximum simultaneous thumbnail and original media downloads from the primary imageboard CDN (default 6).",
                    value_display: format!("{eff_chan_conc}"),
                    placeholder: "6",
                    input_width_px: 48.0,
                    decrement_label: "−1",
                    can_decrement: eff_chan_conc > MIN_MEDIA_MAX_CONCURRENT,
                    increment_label: "+1",
                    can_increment: eff_chan_conc < MAX_MEDIA_MAX_CONCURRENT,
                    extra_chips: Vec::new(),
                    show_reset: eff_chan_conc != DEFAULT_CHAN_MEDIA_MAX_CONCURRENT,
                },
            ),
            numeric_stepper_control(
                state,
                NumericStepperUiSpec {
                    field: SettingsNumericField::ArchiveApiMinIntervalMs,
                    label: "ExternalArchive API Min Interval",
                    description: "Default minimum spacing in milliseconds per third-party ExternalArchive JSON API domain (default 1500ms, burst 2).",
                    value_display: format!("{eff_arch_ms}ms"),
                    placeholder: "1500",
                    input_width_px: 64.0,
                    decrement_label: "−100ms",
                    can_decrement: eff_arch_ms > MIN_API_MIN_INTERVAL_MS,
                    increment_label: "+100ms",
                    can_increment: eff_arch_ms < MAX_API_MIN_INTERVAL_MS,
                    extra_chips: Vec::new(),
                    show_reset: eff_arch_ms != DEFAULT_ARCHIVE_API_MIN_INTERVAL_MS,
                },
            ),
            numeric_stepper_control(
                state,
                NumericStepperUiSpec {
                    field: SettingsNumericField::ArchiveMediaMaxConcurrent,
                    label: "ExternalArchive Media Max Concurrent",
                    description: "Maximum simultaneous thumbnail and media downloads per ExternalArchive host (default 3).",
                    value_display: format!("{eff_arch_conc}"),
                    placeholder: "3",
                    input_width_px: 48.0,
                    decrement_label: "−1",
                    can_decrement: eff_arch_conc > MIN_MEDIA_MAX_CONCURRENT,
                    increment_label: "+1",
                    can_increment: eff_arch_conc < MAX_MEDIA_MAX_CONCURRENT,
                    extra_chips: Vec::new(),
                    show_reset: eff_arch_conc != DEFAULT_ARCHIVE_MEDIA_MAX_CONCURRENT,
                },
            ),
        ],
    )
    .with_subtitle(
        "Two-lane priority traffic coordinator separating JSON API spacing from concurrent media CDN transfers.",
    );

    if is_modified {
        pacing_card = pacing_card.with_reset("Reset Defaults", SettingsMessage::ResetRateLimits);
    }

    let subposts_card = SettingsCardSpec::new(
        "Archive Sub-Posts & Soundposts",
        vec![
            SettingsControlSpec::toggle(
                "Show archive-only replies",
                Some(
                    "Display FoolFuuka user comments posted directly onto third-party ExternalArchives (#num,subnum with an Archive badge)."
                        .to_string(),
                ),
                settings.show_archive_subposts,
                |_| SettingsMessage::ToggleShowArchiveSubposts,
            ),
            SettingsControlSpec::TextInput {
                label: "Trusted Soundpost Hosts".to_string(),
                description: Some(
                    "Comma-separated HTTPS-only hosts allowed for [sound=...] companion audio playback (100 MiB cap, cookie-less)."
                        .to_string(),
                ),
                value: state.soundpost_trusted_hosts_input.clone(),
                placeholder: crate::model::soundpost::DEFAULT_SOUNDPOST_TRUSTED_HOSTS.join(", "),
                is_password: false,
                input_width: None,
                on_input: std::sync::Arc::new(SettingsMessage::SoundpostTrustedHostsChanged),
                on_submit: None,
                trailing_button: None,
                reset: (settings.soundpost_trusted_hosts
                    != crate::model::soundpost::default_soundpost_trusted_hosts())
                .then(|| {
                    SettingsButtonSpec::secondary(
                        "Reset",
                        SettingsMessage::ResetSoundpostTrustedHosts,
                    )
                }),
            },
        ],
    );

    let selected_idx = settings
        .external_archives
        .iter()
        .position(|p| p.id == state.selected_archive_provider_id)
        .or_else(|| (!settings.external_archives.is_empty()).then_some(0));
    let selected_provider = selected_idx.and_then(|idx| settings.external_archives.get(idx));

    let provider_choices: Vec<scry_runtime::SettingsChoiceOption<SettingsMessage>> = settings
        .external_archives
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let prefix = if p.enabled { "✓" } else { "○" };
            scry_runtime::SettingsChoiceOption::new(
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
                    .unwrap_or_else(|| scry_core::normalize_cookie_domain(&p.domain));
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
        .unwrap_or_else(|| settings.default_site_config().primary_cookie_domain());
    registry_controls.push(SettingsControlSpec::ButtonRow {
        label: Some("Cloudflare Clearance & Origin Cookies".to_string()),
        description: Some(
            "Import clearance cookies for the selected ExternalArchive provider or inspect per-origin cookies in Session & Privacy."
                .to_string(),
        ),
        buttons: vec![
            SettingsButtonSpec::secondary(
                "Paste Cookies",
                SettingsMessage::PasteDomainCookiesFromClipboard {
                    domain: cookie_target_domain.clone(),
                },
            )
            .with_icon(scry_core::IconId::Copy),
            SettingsButtonSpec::secondary(
                "Import from Browser",
                SettingsMessage::ImportDomainCookiesFromBrowser {
                    domain: cookie_target_domain,
                },
            )
            .with_icon(scry_core::IconId::Inbox),
            SettingsButtonSpec::secondary(
                "Manage in Session & Privacy",
                SettingsMessage::OpenPrivacySettings,
            )
            .with_icon(scry_core::IconId::Lock),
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
    let mut registry_card =
        SettingsCardSpec::new("ExternalArchive Registry (FoolFuuka)", registry_controls)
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

    let mut import_path_row = scry_runtime::SettingsPathRowData::new(
        "Import from archives.json File",
        "/path/to/archives.json",
        &state.archives_json_path_input,
        "",
        SettingsMessage::ArchivesJsonPathChanged,
    )
    .with_description(
        "Manual local import of 4chan X archives.json (imports 'foolfuuka' entries and skips legacy 'fuuka' entries; never polls remote URLs).",
    )
    .with_browse_dialog(scry_runtime::FileDialogRequest::open_file(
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

    // 6. Extra Flags for 4chan (opt-in, cookie-less, /int/, /sp/, /pol/, /bant/ only)
    let mut ef_controls = vec![
        SettingsControlSpec::InfoCallout {
            id: None,
            text: "Opt-in Extra-Flags-for-4chan integration for 4chan /int/, /sp/, /pol/, and /bant/. All requests are cookie-less and completely disabled inside Private Tabs.".to_string(),
            tone: scry_runtime::SettingsTone::Muted,
            trailing_button: None,
        },
        SettingsControlSpec::toggle(
            "Display Extra Flags",
            Some("Fetch and render regional Extra Flags next to native country flags on supported 4chan boards, caching flag PNGs and archiving regions locally.".to_string()),
            settings.extra_flags_enabled,
            |_| SettingsMessage::ToggleExtraFlagsEnabled,
        ),
        SettingsControlSpec::toggle(
            "Submit My Extra Flag on Post",
            Some("After 4chan accepts a Quick Reply post on a supported board (with Geographic Location selected), submit your configured regional chain to the Extra Flags API.".to_string()),
            settings.extra_flags_submit_enabled,
            |_| SettingsMessage::ToggleExtraFlagsSubmitEnabled,
        ),
    ];

    let active_region_summary = if settings.extra_flags_region.is_empty() {
        "None configured".to_string()
    } else {
        settings.extra_flags_region.join(" -> ")
    };
    let mut region_buttons = vec![SettingsButtonSpec::chip(
        if state.extra_flags_loading_level.is_some() {
            "Loading..."
        } else if state.extra_flags_level_options.is_empty() {
            "Load Countries"
        } else {
            "Reload Countries"
        },
        SettingsMessage::LoadExtraFlagsLevel(0),
    )];
    if !settings.extra_flags_region.is_empty() {
        region_buttons.push(SettingsButtonSpec::chip(
            "Clear Region",
            SettingsMessage::ClearExtraFlagsRegion,
        ));
    }
    ef_controls.push(SettingsControlSpec::ButtonRow {
        label: Some("My Region".to_string()),
        description: Some(format!("Active chain: {active_region_summary}")),
        buttons: region_buttons,
    });

    if settings.extra_flags_region.len() >= 2
        && let Some(country_name) = settings.extra_flags_region.first()
        && let Some(sub_chain) = settings.extra_flags_region.get(1..)
    {
        let mut preview_images = Vec::new();
        for (lvl, seg_name) in sub_chain.iter().enumerate() {
            if let Some(p) = crate::model::extra_flags::local_flag_png_path(
                &state.extra_flags_cache_dir,
                country_name,
                sub_chain,
                lvl,
            ) && p.is_file()
            {
                preview_images.push((p, seg_name.clone()));
            }
        }
        if !preview_images.is_empty() {
            ef_controls.push(SettingsControlSpec::ImagePreviewRow {
                label: "Selected Flag Preview".to_string(),
                description: Some(sub_chain.join(" -> ")),
                images: preview_images,
            });
        }
    }

    let level_count = state
        .extra_flags_level_options
        .len()
        .max(settings.extra_flags_region.len());
    for depth in 0..level_count {
        let selected = settings.extra_flags_region.get(depth).cloned();
        let mut opts = state
            .extra_flags_level_options
            .get(depth)
            .cloned()
            .unwrap_or_default();
        if let Some(ref sel) = selected
            && !opts.iter().any(|o| o == sel)
        {
            opts.insert(0, sel.clone());
        }
        if opts.is_empty() {
            continue;
        }
        let level_label = match depth {
            0 => "Country".to_string(),
            1 => "Region (Level 1)".to_string(),
            n => format!("Sub-Region (Level {n})"),
        };
        ef_controls.push(SettingsControlSpec::Dropdown {
            id: format!("chan_extra_flags_level_{depth}"),
            label: level_label,
            description: None,
            options: opts,
            selected,
            placeholder: "Select...".to_string(),
            on_select: std::sync::Arc::new(move |value| {
                SettingsMessage::ExtraFlagsRegionLevelSelected { depth, value }
            }),
        });
    }

    ef_controls.push(SettingsControlSpec::TextInput {
        label: "Extra Flags API Base URL".to_string(),
        description: Some("HTTPS-only API base URL (default: https://api.flagtism.com).".to_string()),
        value: state.extra_flags_api_base_input.clone(),
        placeholder: crate::model::extra_flags::DEFAULT_EXTRA_FLAGS_API_BASE.to_string(),
        is_password: false,
        input_width: Some(320.0),
        on_input: std::sync::Arc::new(SettingsMessage::ExtraFlagsApiBaseChanged),
        on_submit: None,
        trailing_button: None,
        reset: (settings.extra_flags_api_base
            != crate::model::extra_flags::DEFAULT_EXTRA_FLAGS_API_BASE)
            .then(|| {
                SettingsButtonSpec::chip("Reset", SettingsMessage::ResetExtraFlagsEndpoints)
            }),
    });
    ef_controls.push(SettingsControlSpec::TextInput {
        label: "Extra Flags Assets Base URL".to_string(),
        description: Some(
            "HTTPS-only flag PNG & flag_list.txt base URL.".to_string(),
        ),
        value: state.extra_flags_assets_base_input.clone(),
        placeholder: crate::model::extra_flags::DEFAULT_EXTRA_FLAGS_ASSETS_BASE.to_string(),
        is_password: false,
        input_width: Some(320.0),
        on_input: std::sync::Arc::new(SettingsMessage::ExtraFlagsAssetsBaseChanged),
        on_submit: None,
        trailing_button: None,
        reset: (settings.extra_flags_assets_base
            != crate::model::extra_flags::DEFAULT_EXTRA_FLAGS_ASSETS_BASE)
            .then(|| {
                SettingsButtonSpec::chip("Reset", SettingsMessage::ResetExtraFlagsEndpoints)
            }),
    });

    let extra_flags_card =
        SettingsCardSpec::new("Extra Flags for 4chan", ef_controls);

    SettingsSectionSpec::new(vec![
        pacing_card,
        subposts_card,
        registry_card,
        add_custom_card,
        import_card,
        extra_flags_card,
    ])
}

fn site_text_input(
    label: &str,
    description: Option<&str>,
    value: &str,
    placeholder: &str,
    on_submit: SettingsMessage,
    on_input: impl Fn(String) -> SettingsMessage + Send + Sync + 'static,
) -> scry_runtime::SettingsControlSpec<SettingsMessage> {
    scry_runtime::SettingsControlSpec::TextInput {
        label: label.to_string(),
        description: description.map(str::to_string),
        value: value.to_string(),
        placeholder: placeholder.to_string(),
        is_password: false,
        input_width: Some(280.0),
        on_input: std::sync::Arc::new(on_input),
        on_submit: Some(on_submit),
        trailing_button: None,
        reset: None,
    }
}

fn build_general_section_spec(
    state: &ChanSettingsState,
    settings: &AppSettings,
    global_card_layout: scry_core::CardLayoutSettings,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    use scry_runtime::{
        SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
        SettingsControlSpec, SettingsSectionSpec, SettingsTone,
    };

    let effective_op_max_h = settings.effective_op_comment_max_height();
    let op_max_h_status = if effective_op_max_h > 0.0 {
        format!("{:.0}px", effective_op_max_h)
    } else {
        "Unlimited".to_string()
    };

    let mut appearance_controls = scry_runtime::build_card_layout_controls(
        &scry_runtime::CardLayoutSettingsCardConfig {
            id_prefix: "chan".to_string(),
            title: "Browsing & Appearance".to_string(),
            subtitle: String::new(),
            inherit_toggle: Some((
                settings.card_layout_override.inherit_global,
                global_card_layout,
            )),
            active_settings: settings.effective_card_layout(global_card_layout),
            max_width_draft: state.card_layout_max_width_draft.clone(),
            show_gallery_layout: true,
            on_action: std::sync::Arc::new(SettingsMessage::CardLayout),
        },
    );
    appearance_controls.extend(vec![
        SettingsControlSpec::SegmentedChoices {
            label: Some("Catalog Grid Navigation".to_string()),
                description: Some(
                    "Linear steps sequentially through catalog threads; Vim Grid navigates in 2D across rows and columns.".to_string(),
                ),
                options: vec![
                    SettingsChoiceOption::new(
                        "catalog_nav_linear",
                        "Linear",
                        settings.catalog_navigation_mode == CatalogNavigationMode::Linear,
                        SettingsMessage::CatalogNavigationModeSelected(
                            CatalogNavigationMode::Linear,
                        ),
                    ),
                    SettingsChoiceOption::new(
                        "catalog_nav_vim_grid",
                        "Vim Grid",
                        settings.catalog_navigation_mode == CatalogNavigationMode::VimGrid,
                        SettingsMessage::CatalogNavigationModeSelected(
                            CatalogNavigationMode::VimGrid,
                        ),
                    ),
                ],
                trailing_badges: Vec::new(),
                reset: Some(SettingsButtonSpec::reset_chip_if(
                    settings.catalog_navigation_mode != CatalogNavigationMode::Linear,
                    SettingsMessage::CatalogNavigationModeSelected(CatalogNavigationMode::Linear),
                )),
            },
            numeric_stepper_control(
                state,
                NumericStepperUiSpec {
                    field: SettingsNumericField::OpCommentMaxHeightPx,
                    label: "OP Post Max Height",
                    description: "Caps long OP comments in Index & Archive views (0 = unlimited).",
                    value_display: op_max_h_status,
                    placeholder: "180",
                    input_width_px: 56.0,
                    decrement_label: "−20px",
                    can_decrement: true,
                    increment_label: "+20px",
                    can_increment: true,
                    extra_chips: Vec::new(),
                    show_reset: (settings.effective_op_comment_max_height()
                        - DEFAULT_OP_COMMENT_MAX_HEIGHT)
                        .abs()
                        > f32::EPSILON,
                },
        ),
    ]);
    let appearance_card = SettingsCardSpec::new("Browsing & Appearance", appearance_controls)
        .with_subtitle(
            "Typography scale, post card horizontal width layout, and OP post preview height.",
        );

    let stale_board_mins = settings.effective_auto_refresh_stale_boards_mins();
    let stale_board_value_display = if stale_board_mins == 0 {
        "Off".to_string()
    } else {
        format!("{stale_board_mins}m")
    };

    let updates_card = SettingsCardSpec::new(
        "Thread Auto-Updates",
        vec![
            SettingsControlSpec::toggle(
                "Auto-Update Open Threads",
                Some("Poll open thread tabs in the background for new replies.".to_string()),
                settings.auto_update_threads,
                |_| SettingsMessage::ToggleAutoUpdate,
            ),
            numeric_stepper_control(
                state,
                NumericStepperUiSpec {
                    field: SettingsNumericField::AutoUpdateIntervalSecs,
                    label: "Auto-Update Interval",
                    description: "Polling interval in seconds for active thread auto-refresh (10s – 3600s).",
                    value_display: format!("{}s", settings.effective_auto_update_interval_secs()),
                    placeholder: "60",
                    input_width_px: 54.0,
                    decrement_label: "−5s",
                    can_decrement: true,
                    increment_label: "+5s",
                    can_increment: true,
                    extra_chips: Vec::new(),
                    show_reset: settings.effective_auto_update_interval_secs()
                        != DEFAULT_AUTO_UPDATE_INTERVAL_SECS,
                },
            ),
            numeric_stepper_control(
                state,
                NumericStepperUiSpec {
                    field: SettingsNumericField::AutoRefreshStaleBoardsMins,
                    label: "Auto-Refresh Stale Index/Catalog",
                    description: "Automatically refresh cached board index and catalog pages on open when older than this many minutes (0 = Off, manual refresh only).",
                    value_display: stale_board_value_display,
                    placeholder: "0",
                    input_width_px: 54.0,
                    decrement_label: "−5m",
                    can_decrement: stale_board_mins > 0,
                    increment_label: "+5m",
                    can_increment: stale_board_mins < MAX_AUTO_REFRESH_STALE_BOARDS_MINS,
                    extra_chips: Vec::new(),
                    show_reset: stale_board_mins != DEFAULT_AUTO_REFRESH_STALE_BOARDS_MINS,
                },
            ),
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

    let selected_site = state.selected_site(settings);
    let preset_site = ChanSite::builtin_preset(&selected_site.id).unwrap_or_else(|| match selected_site.dialect {
        ChanDialect::FourChan => ChanSite::four_chan(),
        ChanDialect::LynxChan => ChanSite::eight_chan_moe(),
    });
    let site_dirty = state.is_site_config_dirty(settings);
    let site_modified = ChanSite::builtin_preset(&selected_site.id)
        .as_ref()
        .is_some_and(|preset| preset != selected_site);
    let registry_modified = settings.site_registry != SiteRegistry::default();

    let default_site_choices: Vec<SettingsChoiceOption<SettingsMessage>> = settings
        .site_registry
        .sites
        .iter()
        .map(|s| {
            SettingsChoiceOption::new(
                format!("default_site_{}", s.id),
                s.name.clone(),
                s.id == settings.site_registry.default_site,
                SettingsMessage::SetDefaultSite(s.id.clone()),
            )
            .with_badge(s.dialect.label())
        })
        .collect();

    let inspect_site_choices: Vec<SettingsChoiceOption<SettingsMessage>> = settings
        .site_registry
        .sites
        .iter()
        .map(|s| {
            let label = if s.id == settings.site_registry.default_site {
                format!("★ {}", s.name)
            } else {
                s.name.clone()
            };
            SettingsChoiceOption::new(
                format!("select_site_{}", s.id),
                label,
                s.id == selected_site.id,
                SettingsMessage::SelectSite(s.id.clone()),
            )
            .with_badge(if s.id.is_builtin() { "built-in" } else { "custom" })
        })
        .collect();

    let mut site_controls = vec![
        SettingsControlSpec::SegmentedChoices {
            label: Some("Default Site (Bare /board/ Shorthands)".to_string()),
            description: Some(
                "Active default ChanSite used when opening bare board or thread shorthands (e.g. /g/ or /v/12345)."
                    .to_string(),
            ),
            options: default_site_choices,
            trailing_badges: Vec::new(),
            reset: (settings.site_registry.default_site != SiteId::four_chan()).then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    SettingsMessage::SetDefaultSite(SiteId::four_chan()),
                )
            }),
        },
        SettingsControlSpec::SegmentedChoices {
            label: Some("Inspect / Edit Registered Site".to_string()),
            description: Some(
                "Select a built-in or custom ChanSite to inspect or customize its endpoints."
                    .to_string(),
            ),
            options: inspect_site_choices,
            trailing_badges: Vec::new(),
            reset: None,
        },
        SettingsControlSpec::StatusBadges {
            badges: vec![
                SettingsBadgeSpec::new(
                    format!("ID: {}", selected_site.id),
                    if selected_site.id == settings.site_registry.default_site {
                        SettingsTone::Success
                    } else {
                        SettingsTone::Info
                    },
                ),
                SettingsBadgeSpec::muted(format!("Dialect: {}", selected_site.dialect.label())),
                SettingsBadgeSpec::muted(format!(
                    "Cookie Origin: {}",
                    selected_site.primary_cookie_domain()
                )),
            ],
        },
    ];

    if !selected_site.id.is_builtin() {
        site_controls.push(SettingsControlSpec::SegmentedChoices {
            label: Some("Wire Dialect".to_string()),
            description: Some(
                "Protocol schema used for JSON feeds, media URLs, and multipart post submission."
                    .to_string(),
            ),
            options: vec![
                SettingsChoiceOption::new(
                    "selected_dialect_four_chan",
                    "4chan",
                    state.site_dialect_input == ChanDialect::FourChan,
                    SettingsMessage::SelectedSiteDialectChanged(ChanDialect::FourChan),
                ),
                SettingsChoiceOption::new(
                    "selected_dialect_lynx_chan",
                    "LynxChan",
                    state.site_dialect_input == ChanDialect::LynxChan,
                    SettingsMessage::SelectedSiteDialectChanged(ChanDialect::LynxChan),
                ),
            ],
            trailing_badges: Vec::new(),
            reset: None,
        });
    }

    site_controls.extend([
        site_text_input(
            "Site Name",
            Some("Display label for the selected imageboard."),
            &state.site_name_input,
            &preset_site.name,
            SettingsMessage::SaveSiteConfig,
            SettingsMessage::SiteNameChanged,
        ),
        site_text_input(
            "API Base URL",
            Some("JSON read API base endpoint (boards, catalog, index pages, and threads)."),
            &state.site_api_base_input,
            &preset_site.api_base,
            SettingsMessage::SaveSiteConfig,
            SettingsMessage::SiteApiBaseChanged,
        ),
        site_text_input(
            "Image CDN Base URL",
            Some("Full-size media and thumbnail CDN base URL."),
            &state.site_image_base_input,
            &preset_site.image_base,
            SettingsMessage::SaveSiteConfig,
            SettingsMessage::SiteImageBaseChanged,
        ),
        site_text_input(
            "Static Assets Base URL",
            Some("Spoiler placeholders and country/board flag assets base URL."),
            &state.site_static_base_input,
            &preset_site.static_base,
            SettingsMessage::SaveSiteConfig,
            SettingsMessage::SiteStaticBaseChanged,
        ),
        site_text_input(
            "System / Posting Base URL",
            Some("Post submission, deletion, authentication, and CAPTCHA base URL."),
            &state.site_sys_base_input,
            &preset_site.sys_base,
            SettingsMessage::SaveSiteConfig,
            SettingsMessage::SiteSysBaseChanged,
        ),
    ]);

    let mut site_action_buttons = vec![SettingsButtonSpec::primary_active(
        "Save Endpoints",
        site_dirty,
        SettingsMessage::SaveSiteConfig,
    )];
    if selected_site.id != settings.site_registry.default_site {
        site_action_buttons.push(SettingsButtonSpec::secondary(
            "★ Set Default",
            SettingsMessage::SetDefaultSite(selected_site.id.clone()),
        ));
    }
    if site_modified || site_dirty {
        site_action_buttons.push(SettingsButtonSpec::secondary(
            if selected_site.id.is_builtin() {
                "Reset Site"
            } else {
                "Revert Edits"
            },
            SettingsMessage::ResetSiteConfig,
        ));
    }
    if !selected_site.id.is_builtin() {
        site_action_buttons.push(SettingsButtonSpec::danger(
            "Delete Site",
            SettingsMessage::DeleteSelectedCustomSite,
        ));
    }
    site_controls.push(SettingsControlSpec::ButtonRow {
        label: None,
        description: None,
        buttons: site_action_buttons,
    });

    let mut site_card = SettingsCardSpec::new("Imageboard Endpoints (ChanSite)", site_controls)
        .with_subtitle(
            "Multi-site registry pre-seeded with 4chan and 8chan.moe, selectable default site, and per-site endpoint overrides.",
        );
    if registry_modified || site_dirty {
        site_card = site_card.with_reset("Reset Registry", SettingsMessage::ResetSiteRegistry);
    }

    let new_placeholder_base = match state.new_site_dialect {
        ChanDialect::FourChan => ChanSite::four_chan().api_base,
        ChanDialect::LynxChan => ChanSite::eight_chan_moe().api_base,
    };
    let add_site_card = SettingsCardSpec::new(
        "Add Custom ChanSite",
        vec![
            SettingsControlSpec::SegmentedChoices {
                label: Some("Wire Dialect".to_string()),
                description: Some("Select the imageboard engine dialect for the custom site.".to_string()),
                options: vec![
                    SettingsChoiceOption::new(
                        "new_dialect_four_chan",
                        "4chan",
                        state.new_site_dialect == ChanDialect::FourChan,
                        SettingsMessage::NewSiteDialectSelected(ChanDialect::FourChan),
                    ),
                    SettingsChoiceOption::new(
                        "new_dialect_lynx_chan",
                        "LynxChan",
                        state.new_site_dialect == ChanDialect::LynxChan,
                        SettingsMessage::NewSiteDialectSelected(ChanDialect::LynxChan),
                    ),
                ],
                trailing_badges: Vec::new(),
                reset: None,
            },
            site_text_input(
                "Site ID (optional slug)",
                Some("Lowercase slug used in <site>:/board/ shorthands and archive folders."),
                &state.new_site_id_input,
                "my-chan",
                SettingsMessage::AddCustomSite,
                SettingsMessage::NewSiteIdChanged,
            ),
            site_text_input(
                "Display Name",
                None,
                &state.new_site_name_input,
                "My Imageboard",
                SettingsMessage::AddCustomSite,
                SettingsMessage::NewSiteNameChanged,
            ),
            site_text_input(
                "API Base URL",
                None,
                &state.new_site_api_base_input,
                &new_placeholder_base,
                SettingsMessage::AddCustomSite,
                SettingsMessage::NewSiteApiBaseChanged,
            ),
            site_text_input(
                "Image CDN Base URL (optional)",
                None,
                &state.new_site_image_base_input,
                "Defaults to API Base URL",
                SettingsMessage::AddCustomSite,
                SettingsMessage::NewSiteImageBaseChanged,
            ),
            site_text_input(
                "Static Assets Base URL (optional)",
                None,
                &state.new_site_static_base_input,
                "Defaults to API Base URL",
                SettingsMessage::AddCustomSite,
                SettingsMessage::NewSiteStaticBaseChanged,
            ),
            site_text_input(
                "System / Posting Base URL (optional)",
                None,
                &state.new_site_sys_base_input,
                "Defaults to API Base URL",
                SettingsMessage::AddCustomSite,
                SettingsMessage::NewSiteSysBaseChanged,
            ),
            SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![SettingsButtonSpec::primary_active(
                    "+ Add Custom Site",
                    !state.new_site_api_base_input.trim().is_empty(),
                    SettingsMessage::AddCustomSite,
                )],
            },
        ],
    )
    .with_subtitle("Register an additional 4chan- or LynxChan-compatible imageboard instance.");

    SettingsSectionSpec::new(vec![
        appearance_card,
        updates_card,
        site_card,
        add_site_card,
    ])
}

fn build_storage_section_spec(
    state: &ChanSettingsState,
    settings: &AppSettings,
    default_storage_dir: &Path,
    default_rolling_cache_dir: &Path,
    global_archive: scry_core::ArchiveSettings,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    use scry_runtime::{
        ArchiveSettingsCardConfig, FileDialogRequest, SettingsButtonSpec, SettingsCardSpec,
        SettingsControlSpec, SettingsPathRowData, SettingsSectionSpec, SettingsTone,
        build_archive_settings_card,
    };

    let inherit_global = settings.archive_override.inherit_global;
    let auto_archive_card = build_archive_settings_card(ArchiveSettingsCardConfig {
        card_id: "chan_settings_archiving_cache_card".to_string(),
        id_prefix: "chan".to_string(),
        title: "Archiving & Rolling Cache".to_string(),
        subtitle: "Two-tier RollingCache and permanent ThreadArchive policy for normal tabs (Private tabs never write to disk).".to_string(),
        inherit_toggle: Some((inherit_global, global_archive)),
        active_settings: settings.archive_override.settings,
        max_age_draft: state.archive_drafts.max_age_days.clone(),
        max_size_draft: state.archive_drafts.max_size_mib.clone(),
        on_action: std::sync::Arc::new(SettingsMessage::ArchiveSettings),
        header_reset: (!inherit_global).then(|| {
            (
                "Inherit Global".to_string(),
                SettingsMessage::ArchiveSettings(
                    scry_runtime::ArchiveSettingsAction::ResetDefaults,
                ),
            )
        }),
        extra_controls: Vec::new(),
        rolling_dir_path_row: None,
    });

    let active_storage = settings.storage_directory.to_string_lossy().to_string();
    let path_data = SettingsPathRowData::new(
        "Archives & Database Directory",
        "Enter archive directory path...",
        &state.storage_input,
        active_storage,
        SettingsMessage::StorageInputChanged,
    )
    .with_description("Root directory for permanently archived thread JSON, downloaded media files, and archive.db.")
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

    let effective_rolling =
        settings.effective_rolling_cache_dir_with_default(default_rolling_cache_dir);
    let active_rolling = effective_rolling.to_string_lossy().to_string();
    let rolling_path_data = SettingsPathRowData::new(
        "Rolling Cache Directory",
        format!("Default: {}", default_rolling_cache_dir.display()),
        &state.rolling_cache_input,
        active_rolling,
        SettingsMessage::RollingCacheInputChanged,
    )
    .with_description("Optional custom directory for temporary rolling-cache threads (excluded from archive rescan/rebuild-db).")
    .with_browse_dialog(FileDialogRequest::pick_directory(
        "Select Rolling Cache Directory",
        Some(effective_rolling),
        SettingsMessage::RollingCacheDirectoryPicked,
    ))
    .with_on_browse(SettingsMessage::BrowseRollingCacheDirectory)
    .with_save(SettingsMessage::SaveRollingCacheDirectory)
    .with_open_folder(SettingsMessage::OpenRollingCacheDirectoryInFileManager)
    .with_reset(
        settings
            .rolling_cache_dir
            .is_some()
            .then_some(SettingsMessage::ResetRollingCacheDirectoryToDefault),
    );

    let archive_dir_card = SettingsCardSpec::new(
        "Local Archives & Database",
        vec![
            SettingsControlSpec::PathRow(path_data),
            SettingsControlSpec::PathRow(rolling_path_data),
        ],
    )
    .with_subtitle("SQLite index (archive.db), permanent thread folders, and rolling cache directory.");

    let staged_naming = state.staged_archive_naming_config();
    let naming_dirty = state.is_archive_naming_config_dirty(settings);
    let preview_str = staged_naming.format_preview(settings.site_registry.default_site.as_str());
    let save_naming_btn = if naming_dirty {
        SettingsButtonSpec::primary("Save Templates", SettingsMessage::SaveArchiveNamingConfig)
    } else {
        SettingsButtonSpec::disabled("Save Templates")
    };

    let naming_templates_card = SettingsCardSpec::new(
        "Archive Naming Templates",
        vec![
            SettingsControlSpec::TextInput {
                label: "Thread Folder Template".to_string(),
                description: Some(
                    "Relative directory layout for newly archived threads ({site}, {board}, {YYYY-MM}, {YYYY}, {MM}, {DD}, {thread}, {title})."
                        .to_string(),
                ),
                value: state.archive_thread_folder_template_input.clone(),
                placeholder: DEFAULT_ARCHIVE_THREAD_FOLDER_TEMPLATE.to_string(),
                is_password: false,
                input_width: Some(240.0),
                on_input: std::sync::Arc::new(SettingsMessage::ArchiveThreadFolderTemplateChanged),
                on_submit: Some(SettingsMessage::SaveArchiveNamingConfig),
                trailing_button: None,
                reset: None,
            },
            SettingsControlSpec::TextInput {
                label: "Media Filename Template".to_string(),
                description: Some(
                    "Base stem for downloaded original media and thumbnails ({tim}, {orig}, {post}, {index}, {md5})."
                        .to_string(),
                ),
                value: state.archive_media_filename_template_input.clone(),
                placeholder: DEFAULT_ARCHIVE_MEDIA_FILENAME_TEMPLATE.to_string(),
                is_password: false,
                input_width: Some(240.0),
                on_input: std::sync::Arc::new(SettingsMessage::ArchiveMediaFilenameTemplateChanged),
                on_submit: Some(SettingsMessage::SaveArchiveNamingConfig),
                trailing_button: None,
                reset: None,
            },
            SettingsControlSpec::InfoCallout {
                id: Some("chan_archive_naming_preview".to_string()),
                text: format!("Preview: {preview_str}"),
                tone: SettingsTone::Muted,
                trailing_button: Some(save_naming_btn),
            },
        ],
    )
    .with_subtitle("Customizable folder & media naming for new archives (existing archived threads and {tim}.{ext} files remain accessible).")
    .with_reset("Reset Templates", SettingsMessage::ResetArchiveNamingConfig);

    SettingsSectionSpec::new(vec![auto_archive_card, archive_dir_card, naming_templates_card])
}

fn build_auth_section_spec(
    state: &ChanSettingsState,
    settings: &AppSettings,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    use scry_runtime::{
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

    let active_site = settings.default_site_config();
    let signin_url = active_site.signin_url();
    let signin_display = signin_url
        .strip_prefix("https://")
        .or_else(|| signin_url.strip_prefix("http://"))
        .unwrap_or(&signin_url);
    let cookies_subtitle = format!(
        "To bypass IP range blocks or gateway gates, verify in your browser ({signin_display}), paste cookies or Request Headers JSON below, and click Import Cookies."
    );

    let site_domain = active_site.primary_cookie_domain();
    let site_cookie_badges: Vec<SettingsBadgeSpec> = settings
        .site_registry
        .sites
        .iter()
        .map(|s| {
            let dom = s.primary_cookie_domain();
            domain_cookie_status_badge(&s.name, &dom, state.domain_cookie_status.get(&dom))
        })
        .collect();

    let cookies_card = SettingsCardSpec::new(
        "Email Verification & Cookie Jar",
        vec![
            SettingsControlSpec::StatusBadges {
                badges: vec![
                    {
                        let mut b = SettingsBadgeSpec::new(
                            if state.has_posting_cookie {
                                "Email Verified (4chan_pass)"
                            } else {
                                "Email Unverified"
                            },
                            if state.has_posting_cookie {
                                SettingsTone::Success
                            } else {
                                SettingsTone::Warning
                            },
                        );
                        if state.has_posting_cookie {
                            b = b.with_icon(scry_core::IconId::Check);
                        }
                        b
                    },
                    {
                        let mut b = SettingsBadgeSpec::new(
                            if state.has_active_pass {
                                "4chan Pass Active"
                            } else {
                                "No 4chan Pass"
                            },
                            if state.has_active_pass {
                                SettingsTone::Success
                            } else {
                                SettingsTone::Muted
                            },
                        );
                        if state.has_active_pass {
                            b = b.with_icon(scry_core::IconId::Check);
                        }
                        b
                    },
                    {
                        let mut b = SettingsBadgeSpec::new(
                            if state.has_captcha_ticket {
                                "Captcha Ticket Saved"
                            } else {
                                "No Captcha Ticket"
                            },
                            if state.has_captcha_ticket {
                                SettingsTone::Success
                            } else {
                                SettingsTone::Muted
                            },
                        );
                        if state.has_captcha_ticket {
                            b = b.with_icon(scry_core::IconId::Check);
                        }
                        b
                    },
                ],
            },
            SettingsControlSpec::StatusBadges {
                badges: site_cookie_badges,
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
                trailing_buttons: vec![
                    SettingsButtonSpec::primary_active(
                        "Import Cookies",
                        !state.raw_cookie_input.trim().is_empty(),
                        SettingsMessage::ImportRawCookies,
                    )
                    .with_icon(scry_core::IconId::Inbox),
                ],
            },
            SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![
                    SettingsButtonSpec::secondary(
                        format!("Open {signin_display}"),
                        SettingsMessage::OpenEmailVerificationSignIn,
                    )
                    .with_icon(scry_core::IconId::Globe),
                    SettingsButtonSpec::secondary(
                        "Paste Cookies",
                        SettingsMessage::PasteDomainCookiesFromClipboard {
                            domain: site_domain.clone(),
                        },
                    )
                    .with_icon(scry_core::IconId::Copy),
                    SettingsButtonSpec::secondary(
                        "Import from Browser",
                        SettingsMessage::ImportDomainCookiesFromBrowser {
                            domain: site_domain,
                        },
                    )
                    .with_icon(scry_core::IconId::Inbox),
                    SettingsButtonSpec::secondary(
                        "Manage in Session & Privacy",
                        SettingsMessage::OpenPrivacySettings,
                    )
                    .with_icon(scry_core::IconId::Lock),
                    SettingsButtonSpec::danger("Clear Cookies", SettingsMessage::ClearCookies)
                        .with_icon(scry_core::IconId::Trash),
                ],
            },
        ],
    )
    .with_subtitle(cookies_subtitle);

    let login_pass_btn = if state.is_authenticating_pass {
        SettingsButtonSpec::disabled("Authenticating...")
            .with_icon(scry_core::IconId::Spinner)
    } else {
        SettingsButtonSpec::primary("Login 4chan Pass", SettingsMessage::LoginPass)
            .with_icon(scry_core::IconId::Lock)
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
    state: &ChanSettingsState,
    settings: &AppSettings,
) -> scry_runtime::SettingsSectionSpec<SettingsMessage> {
    use scry_runtime::{
        SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
        SettingsControlSpec, SettingsInputField, SettingsSectionSpec, SettingsTone,
    };
    use crate::model::filter::{
        FilterAction, FilterField, count_active_filter_rules, parse_interactive_filter_lines,
    };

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

    let action_options = [
        FilterAction::Hide,
        FilterAction::CollapseStub,
        FilterAction::Highlight,
    ]
    .into_iter()
    .map(|act| {
        SettingsChoiceOption::new(
            format!("chan_filter_action_{}", act.as_key()),
            act.label(),
            state.filter_draft_action == act,
            SettingsMessage::FilterDraftActionSelected(act),
        )
    })
    .collect();

    let mut add_controls = vec![
        SettingsControlSpec::SegmentedChoices {
            label: Some("Filter Field".to_string()),
            description: Some(selected_spec.description.to_string()),
            options,
            trailing_badges: Vec::new(),
            reset: None,
        },
        SettingsControlSpec::StatusBadges {
            badges: vec![
                SettingsBadgeSpec::muted(format!("{total_rules} total active rules")),
                SettingsBadgeSpec::new(
                    format!("Field: {}", selected_cat.label()),
                    SettingsTone::Info,
                ),
            ],
        },
        SettingsControlSpec::SegmentedChoices {
            label: Some("Match Action".to_string()),
            description: Some(
                "Hide removes matching posts/threads; Collapse Stub keeps a 1-line expandable stub; Highlight accents matches."
                    .to_string(),
            ),
            options: action_options,
            trailing_badges: Vec::new(),
            reset: None,
        },
        SettingsControlSpec::InputRow {
            fields: vec![
                SettingsInputField::new(
                    &state.filter_draft_pattern,
                    "e.g. /spoiler/i or keyword",
                    SettingsMessage::FilterDraftPatternChanged,
                )
                .with_label("Pattern")
                .with_portion(2)
                .with_submit(SettingsMessage::AddDraftFilterRule),
                SettingsInputField::new(
                    &state.filter_draft_boards,
                    "e.g. g, v",
                    SettingsMessage::FilterDraftBoardsChanged,
                )
                .with_label("Boards (optional)")
                .with_portion(1)
                .with_submit(SettingsMessage::AddDraftFilterRule),
            ],
            trailing_buttons: vec![SettingsButtonSpec::primary(
                "Add Rule",
                SettingsMessage::AddDraftFilterRule,
            )],
        },
    ];
    if let Some(ref err_txt) = state.filter_draft_error {
        add_controls.push(SettingsControlSpec::InfoCallout {
            id: Some("chan_filter_draft_error".to_string()),
            text: err_txt.clone(),
            tone: SettingsTone::Danger,
            trailing_button: None,
        });
    }

    let add_card = SettingsCardSpec::new("Add Filter Rule", add_controls).with_subtitle(
        "Quickly append a literal keyword or /regex/flags rule into the selected 4chan X filter category.",
    );

    let active_value = state
        .filter_inputs
        .get(selected_key)
        .or_else(|| settings.post_filters.get(selected_key))
        .cloned()
        .unwrap_or_default();

    let interactive_rules = parse_interactive_filter_lines(&active_value, selected_cat);
    let mut rules_controls: Vec<SettingsControlSpec<SettingsMessage>> = Vec::new();
    if interactive_rules.is_empty() {
        rules_controls.push(SettingsControlSpec::InfoCallout {
            id: None,
            text: format!(
                "No {} filter rules configured yet.",
                selected_cat.label()
            ),
            tone: SettingsTone::Muted,
            trailing_button: None,
        });
    } else {
        for item in &interactive_rules {
            let line_index = item.line_index;
            let cat_toggle = selected_key.to_string();
            let cat_remove = selected_key.to_string();
            rules_controls.push(SettingsControlSpec::toggle_with_id(
                format!("chan_filter_rule_toggle_{selected_key}_{line_index}"),
                item.summary.clone(),
                None,
                item.enabled,
                move |enabled| SettingsMessage::ToggleFilterLine {
                    category: cat_toggle.clone(),
                    line_index,
                    enabled,
                },
            ));
            rules_controls.push(SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![
                    SettingsButtonSpec::chip(
                        "Remove",
                        SettingsMessage::RemoveFilterLine {
                            category: cat_remove,
                            line_index,
                        },
                    )
                    .with_icon(scry_core::IconId::Xmark)
                    .with_id(format!("chan_filter_rule_remove_{selected_key}_{line_index}")),
                ],
            });
        }
    }

    let category_owned = selected_key.to_string();
    rules_controls.push(SettingsControlSpec::section_header(
        "Rule Syntax (4chan X Compatible)",
    ));
    rules_controls.push(SettingsControlSpec::TextArea {
        id: format!("chan_filter_{selected_key}"),
        label: Some(selected_cat.label().to_string()),
        description: Some(
            "One rule per line: /regex/flags; [boards:g,v;] [op:only|no;] [file:only|no;] [stub; | highlight;]"
                .to_string(),
        ),
        summary_badge: None,
        value: active_value.clone(),
        placeholder: selected_spec.placeholder.to_string(),
        min_height: 180.0,
        on_change: std::sync::Arc::new(move |filter_text| SettingsMessage::UpdatePostFilter {
            category: category_owned.clone(),
            filter_text,
        }),
        header_reset: None,
        footer_caption: Some(
            "Lines starting with # are comments. Append `stub;` (or `collapse_stub;`) to collapse matches into expandable stubs, or `highlight;` to highlight them.".to_string(),
        ),
    });

    let mut rules_card = SettingsCardSpec::new(
        format!("Filter Rules ({})", interactive_rules.len()),
        rules_controls,
    )
    .with_subtitle("Toggle or remove individual rules, or edit full 4chan X syntax directly below.");
    if !active_value.trim().is_empty() {
        rules_card = rules_card.with_reset(
            "Clear Category",
            SettingsMessage::ClearFilterCategory(selected_key.to_string()),
        );
    }

    SettingsSectionSpec::new(vec![add_card, rules_card])
}

fn dirs_storage_dir() -> PathBuf {
    if let Some(data) = dirs::data_dir() {
        data.join("scry-chan").join("archives")
    } else if let Some(home) = dirs::home_dir() {
        home.join(".local")
            .join("share")
            .join("scry-chan")
            .join("archives")
    } else {
        PathBuf::from("scry-chan").join("archives")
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
        assert_eq!(settings.auto_update_interval_secs, 60);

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
            "storage_directory": "/tmp/scry-chan-legacy-archives",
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
            PathBuf::from("/tmp/scry-chan-legacy-archives")
        );
        assert_eq!(
            loaded.default_site_config().api_base,
            "https://api.example.invalid"
        );
        assert!(loaded.site_registry.get("8chan.moe").is_some());
        assert!(!loaded.archive_override.inherit_global);
        assert_eq!(
            loaded.archive_override.settings.retention_policy,
            scry_core::RetentionPolicy::ArchivedOnly
        );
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
        assert!(
            storage.ends_with(std::path::Path::new("scry-chan").join("archives")),
            "default_storage_dir must end with scry-chan/archives, got {}",
            storage.display()
        );
    }

    #[test]
    fn test_app_settings_site_registry_numeric_fields_and_reconcile_diff() {
        let sandbox = TestSandbox::new("site_registry_and_reconcile");
        let mut settings = AppSettings::default();
        assert_eq!(settings.site_registry.default_site, SiteId::four_chan());
        assert_eq!(settings.default_site_config().id, SiteId::four_chan());
        assert!(settings.site_registry.get("8chan.moe").is_some());

        let mut cookies = ChanCookieStore::in_memory();
        cookies.sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
        let mut state = ChanSettingsState::new_with(&settings, &cookies);
        let def_storage = sandbox.join("storage");

        // 1. Parameterized SettingsNumericField stepping, input parsing, zeroing, and reset
        let prev = settings.clone();
        let _ = state.apply_message(
            &mut settings,
            &mut cookies,
            &def_storage,
            SettingsMessage::StepNumeric {
                field: SettingsNumericField::AutoUpdateIntervalSecs,
                steps: 2,
            },
        );
        assert_eq!(settings.auto_update_interval_secs, 70);
        assert!(reconcile_settings_change(&prev, &settings).settings_changed);

        let _ = state.apply_message(
            &mut settings,
            &mut cookies,
            &def_storage,
            SettingsMessage::NumericInputChanged {
                field: SettingsNumericField::ChanApiMinIntervalMs,
                value: "750".to_string(),
            },
        );
        assert_eq!(settings.chan_api_min_interval_ms, 750);
        assert!(reconcile_settings_change(&prev, &settings).rate_limits_changed);

        // 2. Multi-site selection, custom site creation, default_site switch, and JSON roundtrip
        for msg in [
            SettingsMessage::NewSiteIdChanged("lynx-local".to_string()),
            SettingsMessage::NewSiteNameChanged("Lynx Local".to_string()),
            SettingsMessage::NewSiteDialectSelected(ChanDialect::LynxChan),
            SettingsMessage::NewSiteApiBaseChanged("https://lynx.example.org/".to_string()),
            SettingsMessage::AddCustomSite,
            SettingsMessage::SetDefaultSite(SiteId::eight_chan_moe()),
        ] {
            let _ = state.apply_message(&mut settings, &mut cookies, &def_storage, msg);
        }
        assert_eq!(settings.site_registry.default_site, SiteId::eight_chan_moe());
        assert_eq!(settings.default_site_config().dialect, ChanDialect::LynxChan);
        assert_eq!(
            settings.site_registry.get("lynx-local").unwrap().api_base,
            "https://lynx.example.org"
        );
        assert!(reconcile_settings_change(&prev, &settings).sites_changed);

        let json_path = sandbox.join("chan.json");
        settings.save_to(&json_path).expect("save chan.json");
        let reloaded = AppSettings::load_from(&json_path).expect("reload chan.json");
        assert_eq!(reloaded.site_registry, settings.site_registry);
        assert_eq!(reloaded.default_site_config().id, SiteId::eight_chan_moe());
    }

    #[test]
    fn test_bind_default_dirs_preserves_custom_overrides_only() {
        let sandbox = TestSandbox::new("bind_default_dirs");
        let profile_storage = sandbox.join("data/storage");

        let mut settings = AppSettings::default();
        settings.bind_default_storage_dir(profile_storage.clone());
        assert_eq!(settings.storage_directory, profile_storage);
        assert_eq!(settings.storage_directory_override, None);

        let custom_storage = sandbox.join("custom_archives");
        settings.storage_directory = custom_storage.clone();
        settings.storage_directory_override = Some(custom_storage.clone());
        settings.bind_default_storage_dir(profile_storage);
        assert_eq!(settings.storage_directory, custom_storage);
        assert_eq!(settings.storage_directory_override, Some(custom_storage));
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
            ..Default::default()
        };

        let profile_storage = PathBuf::from("/profile/data/chan/archives");

        let storage_str = settings.reset_storage_directory_to(profile_storage.clone());
        assert_eq!(settings.storage_directory, profile_storage);
        assert_eq!(storage_str, "/profile/data/chan/archives");
    }

    #[test]
    fn test_screenshot_storage_mode_and_output_path_resolution() {
        use crate::model::session::ThreadViewMode;

        let sandbox = TestSandbox::new("screenshot_settings");
        let archives_dir = sandbox.join("archives");
        let hard_screenshots_dir = sandbox.join("screenshots");

        let settings = AppSettings {
            storage_directory: archives_dir.clone(),
            ..Default::default()
        };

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
            settings.resolve_screenshot_output_path(
                &single_plan,
                1700000000,
                ScreenshotStorageMode::HardPath,
                &hard_screenshots_dir,
            ),
            hard_screenshots_dir.join("g_100_all.png")
        );
        assert_eq!(
            settings.resolve_screenshot_output_path(
                &mixed_plan,
                1700000000,
                ScreenshotStorageMode::HardPath,
                &hard_screenshots_dir,
            ),
            hard_screenshots_dir.join("container_tech_all.png")
        );

        let store = ArchiveStore::new(&archives_dir);
        let expected_thread_shot = store
            .thread_screenshots_dir("g", 1700000000, 100)
            .join("g_100_all.png");
        assert_eq!(
            settings.resolve_screenshot_output_path(
                &single_plan,
                1700000000,
                ScreenshotStorageMode::RelativeToArchive,
                &hard_screenshots_dir,
            ),
            expected_thread_shot
        );
        assert!(expected_thread_shot.ends_with("g/2023-11/100/screenshots/g_100_all.png"));

        let expected_mixed_shot = store.screenshots_dir().join("container_tech_all.png");
        assert_eq!(
            settings.resolve_screenshot_output_path(
                &mixed_plan,
                1700000000,
                ScreenshotStorageMode::RelativeToArchive,
                &hard_screenshots_dir,
            ),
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

        // Default serialization omits storage_directory & shadow screenshot fields
        let default_json = serde_json::to_string(&settings).expect("serialize default AppSettings");
        assert!(!default_json.contains("\"storage_directory\""));
        assert!(!default_json.contains("\"screenshots_directory\""));

        let mut cookie_store = ChanCookieStore::load_from_path(&sandbox.join("cookies.json"));
        let mut modal = ChanSettingsState::new_with(&settings, &cookie_store);

        // 1. Auto-update interval stepping, input parsing, and reset via SettingsNumericField
        modal.step_numeric(&mut settings, SettingsNumericField::AutoUpdateIntervalSecs, 1);
        assert_eq!(settings.auto_update_interval_secs, 65);
        assert_eq!(
            modal.numeric_input(SettingsNumericField::AutoUpdateIntervalSecs),
            "65"
        );
        modal.step_numeric(
            &mut settings,
            SettingsNumericField::AutoUpdateIntervalSecs,
            -20,
        );
        assert_eq!(
            settings.auto_update_interval_secs,
            MIN_AUTO_UPDATE_INTERVAL_SECS
        );
        assert!(modal.apply_numeric_input(
            &mut settings,
            SettingsNumericField::AutoUpdateIntervalSecs,
            "120".to_string()
        ));
        assert_eq!(settings.auto_update_interval_secs, 120);
        let _ = modal.reset_numeric(&mut settings, SettingsNumericField::AutoUpdateIntervalSecs);
        assert_eq!(
            settings.auto_update_interval_secs,
            DEFAULT_AUTO_UPDATE_INTERVAL_SECS
        );

        // 2. OP comment max height stepping, unlimited (0), and reset
        modal.step_numeric(&mut settings, SettingsNumericField::OpCommentMaxHeightPx, 1);
        assert_eq!(settings.op_comment_max_height, 200.0);
        assert_eq!(
            modal.numeric_input(SettingsNumericField::OpCommentMaxHeightPx),
            "200"
        );
        assert!(modal.apply_numeric_input(
            &mut settings,
            SettingsNumericField::OpCommentMaxHeightPx,
            "0".to_string()
        ));
        assert_eq!(settings.op_comment_max_height, 0.0);
        modal.step_numeric(&mut settings, SettingsNumericField::OpCommentMaxHeightPx, 1);
        assert_eq!(
            settings.op_comment_max_height,
            DEFAULT_OP_COMMENT_MAX_HEIGHT
        );
        let _ = modal.reset_numeric(&mut settings, SettingsNumericField::OpCommentMaxHeightPx);
        assert_eq!(
            settings.op_comment_max_height,
            DEFAULT_OP_COMMENT_MAX_HEIGHT
        );

        // 3. Staged paths apply & reset via direct apply_message + reconcile_settings_change
        let default_storage = sandbox.join("default_archives");
        let custom_storage = sandbox.join("custom_archives");
        let prev_before_storage = settings.clone();
        let _ = modal.apply_message(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            SettingsMessage::StorageInputChanged(custom_storage.to_string_lossy().to_string()),
        );
        let _ = modal.apply_message(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            SettingsMessage::SaveStorageDirectory,
        );
        assert!(reconcile_settings_change(&prev_before_storage, &settings).storage_dir_changed);
        assert_eq!(settings.storage_directory, custom_storage);
        let _ = modal.apply_message(
            &mut settings,
            &mut cookie_store,
            &default_storage,
            SettingsMessage::ResetStorageDirectoryToDefault,
        );
        assert_eq!(settings.storage_directory, default_storage);
        assert_eq!(settings.storage_directory_override, None);

        // 4. Cookie import binds User-Agent strictly per domain in CookieStore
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
            scry_core::DEFAULT_SHELL_USER_AGENT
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
    fn test_declarative_chan_settings_section_specs_cover_all_sections_and_multi_site_registry() {
        use scry_runtime::SettingsControlSpec;

        let sandbox = TestSandbox::new("declarative_chan_settings_specs");
        let default_storage = sandbox.join("default_storage");
        let custom_storage = sandbox.join("custom_storage");

        let mut settings = AppSettings::default();
        settings.bind_default_storage_dir(default_storage.clone());
        settings.storage_directory = custom_storage.clone();
        settings.storage_directory_override = Some(custom_storage.clone());
        settings.post_filters.insert(
            "subject".to_string(),
            "# comment\n/general/i; boards:g;\n/hiring/i;".to_string(),
        );

        let mut cookie_store = ChanCookieStore::default();
        cookie_store.set("4chan_pass", "verified_tok");
        let mut state = ChanSettingsState::new_with(&settings, &cookie_store);
        state.active_filter_category = "subject".to_string();

        // 1. General section: Browsing & Appearance, Thread Auto-Updates, Imageboard Endpoints (ChanSite), Add Custom ChanSite
        let general = chan_settings_section_spec(
            "general",
            &state,
            &settings,
            &default_storage,
        );
        assert_eq!(general.cards.len(), 4);
        assert_eq!(general.cards[0].title, "Browsing & Appearance");
        assert_eq!(general.cards[1].title, "Thread Auto-Updates");
        assert_eq!(general.cards[2].title, "Imageboard Endpoints (ChanSite)");
        assert_eq!(general.cards[3].title, "Add Custom ChanSite");

        // Default site choices expose both 4chan and 8chan.moe
        let set_moe_msg = general.cards[2]
            .controls
            .iter()
            .find_map(|c| match c {
                SettingsControlSpec::SegmentedChoices { options, .. } => options
                    .iter()
                    .find(|o| o.id == "default_site_8chan.moe")
                    .map(|o| o.on_select.clone()),
                _ => None,
            })
            .expect("8chan.moe default site choice");
        assert!(matches!(
            set_moe_msg,
            SettingsMessage::SetDefaultSite(ref id) if id == "8chan.moe"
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

        // 2. Storage section: Auto-Archive toggle + PathRow + Archive Naming Templates (Card 3)
        let storage = chan_settings_section_spec(
            "storage",
            &state,
            &settings,
            &default_storage,
        );
        assert_eq!(storage.cards.len(), 3);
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
        assert_eq!(storage.cards[2].title, "Archive Naming Templates");
        assert!(storage.cards[2].controls.iter().any(|c| {
            matches!(
                c,
                SettingsControlSpec::InfoCallout { text, .. }
                    if text.starts_with("Preview: 4chan/g/")
                        && text.contains("(thumb:")
            )
        }));

        // 3. Auth section: Posting defaults, multi-site Cookie status badges + raw import, and 4chan Pass login
        let auth = chan_settings_section_spec(
            "auth",
            &state,
            &settings,
            &default_storage,
        );
        assert_eq!(auth.cards.len(), 3);
        assert!(auth.cards[1].controls.iter().any(|c| {
            matches!(c, SettingsControlSpec::StatusBadges { badges } if badges.iter().any(|b| b.label.contains("8chan.moe")))
        }));
        let has_secure_pin = auth.cards[2].controls.iter().any(|c| match c {
            SettingsControlSpec::InputRow { fields, .. } => {
                fields.iter().any(|f| f.placeholder == "PIN" && f.is_password)
            }
            _ => false,
        });
        assert!(has_secure_pin, "Pass PIN field must be marked is_password");

        // 5. Filters section: 2-card Hybrid Filter Editor (Add Filter Rule + Filter Rules with synced 4chan X TextArea)
        let filters = chan_settings_section_spec(
            "filters",
            &state,
            &settings,
            &default_storage,
        );
        assert_eq!(filters.cards.len(), 2);
        assert_eq!(filters.cards[0].title, "Add Filter Rule");
        assert_eq!(filters.cards[1].title, "Filter Rules (2)");
        let subj_badge = filters.cards[0]
            .controls
            .iter()
            .find_map(|c| match c {
                SettingsControlSpec::SegmentedChoices {
                    label: Some(lbl),
                    options,
                    ..
                } if lbl == "Filter Field" => {
                    let subj = options.iter().find(|o| o.id == "subject")?;
                    Some(subj.badge.clone())
                }
                _ => None,
            })
            .expect("filter category pills");
        let total_badge_txt = filters.cards[0]
            .controls
            .iter()
            .find_map(|c| match c {
                SettingsControlSpec::StatusBadges { badges } => {
                    badges.first().map(|b| b.label.clone())
                }
                _ => None,
            });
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

    #[test]
    fn test_hybrid_filter_quick_add_toggle_remove_and_4chan_x_sync() {
        use crate::model::api::post::Post;
        use crate::model::filter::{FilterAction, FilterField, parse_interactive_filter_lines};
        use scry_runtime::{SettingsControlSpec, SettingsTone};

        let sandbox = TestSandbox::new("hybrid_filter_editor");
        let def_storage = sandbox.join("storage");
        let mut settings = AppSettings::default();
        settings
            .post_filters
            .insert("comment".to_string(), "# keep prose comment\n".to_string());
        let mut cookies = ChanCookieStore::in_memory();
        let mut state = ChanSettingsState::new_with(&settings, &cookies);

        // 1. Invalid regex in Quick-Add sets Danger callout without mutating post_filters
        for msg in [
            SettingsMessage::FilterDraftPatternChanged("/[unclosed/i".to_string()),
            SettingsMessage::AddDraftFilterRule,
        ] {
            let _ = state.apply_message(&mut settings, &mut cookies, &def_storage, msg);
        }
        assert!(state.filter_draft_error.is_some());
        assert_eq!(
            settings.post_filters.get("comment").map(String::as_str),
            Some("# keep prose comment\n")
        );
        let err_spec = chan_settings_section_spec(
            "filters",
            &state,
            &settings,
            &def_storage,
        );
        assert!(err_spec.cards[0].controls.iter().any(|c| {
            matches!(
                c,
                SettingsControlSpec::InfoCallout {
                    tone: SettingsTone::Danger,
                    ..
                }
            )
        }));

        // 2. Literal keyword with special chars + `/` auto-escapes into 4chan X rule with boards & CollapseStub
        for msg in [
            SettingsMessage::FilterDraftActionSelected(FilterAction::CollapseStub),
            SettingsMessage::FilterDraftPatternChanged("c++ [v1/v2]".to_string()),
            SettingsMessage::FilterDraftBoardsChanged("/g/, v".to_string()),
            SettingsMessage::AddDraftFilterRule,
        ] {
            let _ = state.apply_message(&mut settings, &mut cookies, &def_storage, msg);
        }
        assert!(state.filter_draft_error.is_none());
        assert!(state.filter_draft_pattern.is_empty());
        assert!(state.filter_draft_boards.is_empty());

        let compiled = settings.compile_filters();
        assert_eq!(compiled.len(), 1);
        assert_eq!(compiled[0].action, FilterAction::CollapseStub);
        let matching_post = Post {
            no: 42,
            resto: 1,
            com: Some("Testing C++ [V1/V2] build".to_string()),
            ..Default::default()
        };
        assert!(compiled[0].matches(&matching_post, "g"));
        assert!(!compiled[0].matches(&matching_post, "a"));

        // 3. Add a second rule (/spoiler/i + Highlight), then toggle first rule off & back on
        for msg in [
            SettingsMessage::FilterDraftActionSelected(FilterAction::Highlight),
            SettingsMessage::FilterDraftPatternChanged("/spoiler/i".to_string()),
            SettingsMessage::AddDraftFilterRule,
        ] {
            let _ = state.apply_message(&mut settings, &mut cookies, &def_storage, msg);
        }
        let raw_after_add = settings.post_filters.get("comment").unwrap().clone();
        let parsed_lines = parse_interactive_filter_lines(&raw_after_add, FilterField::Comment);
        assert_eq!(parsed_lines.len(), 2, "Prose comment must be excluded from interactive rule list");
        assert!(parsed_lines[0].enabled && parsed_lines[0].summary.contains("Collapse Stub"));
        assert!(parsed_lines[1].enabled && parsed_lines[1].summary.contains("Highlight"));

        // Toggle rule 0 (line_index = parsed_lines[0].line_index) off -> comments line in 4chan X text
        let line0 = parsed_lines[0].line_index;
        let _ = state.apply_message(
            &mut settings,
            &mut cookies,
            &def_storage,
            SettingsMessage::ToggleFilterLine {
                category: "comment".to_string(),
                line_index: line0,
                enabled: false,
            },
        );
        assert_eq!(settings.compile_filters().len(), 1);
        let parsed_after_disable = parse_interactive_filter_lines(
            settings.post_filters.get("comment").unwrap(),
            FilterField::Comment,
        );
        assert_eq!(parsed_after_disable.len(), 2);
        assert!(!parsed_after_disable[0].enabled);
        assert!(settings
            .post_filters
            .get("comment")
            .unwrap()
            .contains("# keep prose comment"));

        // Re-enable rule 0 -> active again
        let _ = state.apply_message(
            &mut settings,
            &mut cookies,
            &def_storage,
            SettingsMessage::ToggleFilterLine {
                category: "comment".to_string(),
                line_index: line0,
                enabled: true,
            },
        );
        assert_eq!(settings.compile_filters().len(), 2);

        // Remove rule 0 -> leaves prose comment + second rule
        let _ = state.apply_message(
            &mut settings,
            &mut cookies,
            &def_storage,
            SettingsMessage::RemoveFilterLine {
                category: "comment".to_string(),
                line_index: line0,
            },
        );
        let remaining_txt = settings.post_filters.get("comment").unwrap();
        assert!(remaining_txt.contains("# keep prose comment"));
        assert!(remaining_txt.contains("/spoiler/i; highlight;"));
        assert_eq!(settings.compile_filters().len(), 1);

        // Verify Card 2 exposes SectionHeader("Rule Syntax (4chan X Compatible)") + synced TextArea
        let synced_spec = chan_settings_section_spec(
            "filters",
            &state,
            &settings,
            &def_storage,
        );
        assert_eq!(synced_spec.cards[1].title, "Filter Rules (1)");
        assert!(synced_spec.cards[1].controls.iter().any(|c| {
            matches!(
                c,
                SettingsControlSpec::SectionHeader { title }
                    if title == "Rule Syntax (4chan X Compatible)"
            )
        }));
    }

    #[test]
    fn test_auto_refresh_stale_boards_mins_persistence_and_stepper() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.auto_refresh_stale_boards_mins, 0);
        assert_eq!(settings.effective_auto_refresh_stale_boards_mins(), 0);

        // Missing field in legacy JSON defaults to 0 (Off)
        let from_legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(from_legacy.auto_refresh_stale_boards_mins, 0);

        // Persists and clamps to MAX_AUTO_REFRESH_STALE_BOARDS_MINS (10080)
        settings.auto_refresh_stale_boards_mins = 45;
        let json = serde_json::to_string(&settings).unwrap();
        let reloaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(reloaded.auto_refresh_stale_boards_mins, 45);

        let over_max: AppSettings =
            serde_json::from_str(r#"{"auto_refresh_stale_boards_mins": 999999}"#).unwrap();
        assert_eq!(
            over_max.auto_refresh_stale_boards_mins,
            MAX_AUTO_REFRESH_STALE_BOARDS_MINS
        );

        // Stepper + input parsing + reset via ChanSettingsState
        let mut state = ChanSettingsState::new(&reloaded);
        let mut cookies = ChanCookieStore::default();
        let def_storage = PathBuf::from("/tmp/scry-storage");
        let mut s = AppSettings::default();

        let _ = state.apply_message(
            &mut s,
            &mut cookies,
            &def_storage,
            SettingsMessage::StepNumeric {
                field: SettingsNumericField::AutoRefreshStaleBoardsMins,
                steps: 3,
            },
        );
        assert_eq!(s.auto_refresh_stale_boards_mins, 15);

        let _ = state.apply_message(
            &mut s,
            &mut cookies,
            &def_storage,
            SettingsMessage::NumericInputChanged {
                field: SettingsNumericField::AutoRefreshStaleBoardsMins,
                value: "120".to_string(),
            },
        );
        assert_eq!(s.auto_refresh_stale_boards_mins, 120);

        let _ = state.apply_message(
            &mut s,
            &mut cookies,
            &def_storage,
            SettingsMessage::ResetNumeric(SettingsNumericField::AutoRefreshStaleBoardsMins),
        );
        assert_eq!(s.auto_refresh_stale_boards_mins, 0);
    }

    #[test]
    fn test_reading_settings_section_omits_duplicate_post_font_size_control() {
        let s = AppSettings::default();
        let state = ChanSettingsState::new(&s);
        let spec = build_general_section_spec(&state, &s, scry_core::CardLayoutSettings::default());
        let has_post_font_size = spec.cards.iter().any(|card| {
            card.controls.iter().any(|ctrl| match ctrl {
                scry_runtime::SettingsControlSpec::Stepper { label, .. } => {
                    label == "Post Font Size"
                }
                _ => false,
            })
        });
        assert!(
            !has_post_font_size,
            "Chan Reading settings section must not duplicate the global Post Font Size stepper"
        );
    }

    #[test]
    fn test_legacy_auto_archive_migration_and_global_inheritance() {
        let global = scry_core::ArchiveSettings::default();
        assert_eq!(
            global.retention_policy,
            scry_core::RetentionPolicy::RollingWithArchived
        );

        // Brand-new default inherits global RollingWithArchived
        let fresh = AppSettings::default();
        assert!(fresh.archive_override.inherit_global);
        assert_eq!(
            fresh.effective_archive_settings(global).retention_policy,
            scry_core::RetentionPolicy::RollingWithArchived
        );

        // Legacy chan.json with explicit auto_archive: true -> ArchiveEverything override
        let legacy_true: AppSettings =
            serde_json::from_str(r#"{"auto_archive": true}"#).expect("legacy true");
        assert!(!legacy_true.archive_override.inherit_global);
        assert_eq!(
            legacy_true.effective_archive_settings(global).retention_policy,
            scry_core::RetentionPolicy::ArchiveEverything
        );

        // Legacy chan.json with explicit auto_archive: false -> ArchivedOnly override
        let legacy_false: AppSettings =
            serde_json::from_str(r#"{"auto_archive": false}"#).expect("legacy false");
        assert!(!legacy_false.archive_override.inherit_global);
        assert_eq!(
            legacy_false.effective_archive_settings(global).retention_policy,
            scry_core::RetentionPolicy::ArchivedOnly
        );

        // Empty JSON {} -> inherits global RollingWithArchived
        let empty_json: AppSettings = serde_json::from_str("{}").expect("empty json");
        assert!(empty_json.archive_override.inherit_global);
        assert_eq!(
            empty_json.effective_archive_settings(global).retention_policy,
            scry_core::RetentionPolicy::RollingWithArchived
        );

        // Re-serializing AppSettings never emits legacy `auto_archive` shadow field
        let serialized = serde_json::to_string(&empty_json).expect("serialize");
        assert!(!serialized.contains("auto_archive"));
    }

    #[test]
    fn test_build_archive_settings_card_steppers_and_rolling_cache_root_rebind() {
        use scry_core::{ArchiveSettings, PluginTabStore, RetentionPolicy, ShellSettings, TestSandbox};
        use scry_runtime::{PluginCore, SettingsControlSpec, ShellProfile};

        let mut settings = AppSettings::default();
        let mut state = ChanSettingsState::new(&settings);
        let mut cookies = ChanCookieStore::in_memory();
        let def_storage = PathBuf::from("/tmp/scry-chan-test-storage");
        let def_rolling = PathBuf::from("/tmp/scry-chan-test-rolling/chan");

        // Switch off global inheritance and step age/size via shared helpers
        let _ = state.apply_message_with_rolling_default(
            &mut settings,
            &mut cookies,
            &def_storage,
            &def_rolling,
            ArchiveSettings::default(),
            SettingsMessage::ArchiveSettings(
                scry_runtime::ArchiveSettingsAction::SetInheritGlobal(false),
            ),
        );
        let _ = state.apply_message_with_rolling_default(
            &mut settings,
            &mut cookies,
            &def_storage,
            &def_rolling,
            ArchiveSettings::default(),
            SettingsMessage::ArchiveSettings(
                scry_runtime::ArchiveSettingsAction::StepMaxAgeDays(7),
            ),
        );
        assert_eq!(settings.archive_override.settings.rolling_max_age_days, 37);
        assert_eq!(state.archive_drafts.max_age_days, "37");

        let _ = state.apply_message_with_rolling_default(
            &mut settings,
            &mut cookies,
            &def_storage,
            &def_rolling,
            ArchiveSettings::default(),
            SettingsMessage::ArchiveSettings(
                scry_runtime::ArchiveSettingsAction::StepMaxSizeMib(-256),
            ),
        );
        assert_eq!(settings.archive_override.settings.rolling_max_size_mib, 1792);
        assert_eq!(state.archive_drafts.max_size_mib, "1792");

        // Verify declarative storage section builds the shared Stepper controls
        let spec = chan_settings_section_spec_with_global_archive(
            "storage",
            &state,
            &settings,
            &def_storage,
            &def_rolling,
            ArchiveSettings::default(),
        );
        let arch_card = spec
            .cards
            .iter()
            .find(|c| c.id.as_deref() == Some("chan_settings_archiving_cache_card"))
            .expect("archiving card");
        let stepper_count = arch_card
            .controls
            .iter()
            .filter(|c| matches!(c, SettingsControlSpec::Stepper { .. }))
            .count();
        assert_eq!(stepper_count, 2);

        // Verify ChanCore::init uses PluginContext::rolling_cache_dir and on_shell_settings_changed
        // updates both global_archive and rolling_cache_dir_override + preserves global_archive across rebuild_transport
        let sandbox = TestSandbox::new("chan_rolling_cache_and_global_archive");
        let profile = ShellProfile::sandboxed("scry", "scry", true, &sandbox);
        let pctx = profile.plugin_context(crate::core::CHAN_PLUGIN_ID);
        let mut core = crate::core::ChanCore::new();
        let mut tabs = PluginTabStore::new();
        let _ = core.init(&pctx, AppSettings::default(), &mut tabs);
        assert_eq!(
            core.repo.archive_store().rolling_cache_root(),
            pctx.rolling_cache_dir
        );

        let custom_rolling_root = sandbox.path().join("custom_app_rolling");
        let shell_settings = ShellSettings {
            archive: ArchiveSettings {
                retention_policy: RetentionPolicy::ArchiveEverything,
                rolling_max_age_days: 14,
                rolling_max_size_mib: 512,
                archive_full_media_by_default: true,
            },
            rolling_cache_dir_override: Some(custom_rolling_root.clone()),
            ..Default::default()
        };
        core.on_shell_settings_changed(&shell_settings);
        assert_eq!(core.global_archive, shell_settings.archive);
        assert_eq!(core.repo.archive_settings(), shell_settings.archive);
        assert_eq!(
            core.repo.archive_store().rolling_cache_root(),
            custom_rolling_root.join(crate::core::CHAN_PLUGIN_ID)
        );

        // Rebuilding transport must preserve global_archive (never clobber with ArchiveSettings::default())
        core.rebuild_repo_transport();
        assert_eq!(core.repo.archive_settings(), shell_settings.archive);
    }
}
