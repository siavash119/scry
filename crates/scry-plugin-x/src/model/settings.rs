use std::path::{Path, PathBuf};

use scry_core::{
    ArchiveSettings, CardLayoutSettings, CardWidthMode, DEFAULT_CARD_MAX_WIDTH, GalleryLayoutMode,
    ListingViewMode, PluginArchiveOverride, PluginCardLayoutOverride, format_utc_strftime,
    sanitize_filename_slug,
};
use serde::{Deserialize, Serialize};

use super::filter::XFilterRule;
use super::post::{ConversationDisplayMode, ConversationThreadData};
use super::store::RetentionPolicy;

pub const DEFAULT_AUTO_REFRESH_INTERVAL_SECS: u32 = 60;
pub const DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS: u32 = 0;
pub const MAX_AUTO_REFRESH_STALE_PAGES_MINS: u32 = 10_080;
pub const DEFAULT_X_THREAD_FOLDER_TEMPLATE: &str = "threads/{handle}/{YYYY-MM}/{thread}";
pub const DEFAULT_X_MEDIA_FILENAME_TEMPLATE: &str = "{post}_{index}_{media_id}";

fn default_x_thread_folder_template() -> String {
    DEFAULT_X_THREAD_FOLDER_TEMPLATE.to_string()
}

fn default_x_media_filename_template() -> String {
    DEFAULT_X_MEDIA_FILENAME_TEMPLATE.to_string()
}

fn sanitize_archive_segment(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
            prev_sep = false;
        } else if ch == '.' {
            if !out.is_empty() && !out.ends_with('.') {
                out.push('.');
                prev_sep = false;
            }
        } else if (ch.is_whitespace() || ch == '@') && !out.is_empty() && !prev_sep {
            out.push('_');
            prev_sep = true;
        }
    }
    let cleaned = out.trim_matches(|c| c == '.' || c == '_' || c == '-');
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        String::new()
    } else {
        cleaned.chars().take(max_chars).collect()
    }
}

fn sanitize_token_or_fallback(raw: &str, fallback: &str, max_chars: usize) -> String {
    let s = sanitize_archive_segment(raw.trim_start_matches('@'), max_chars);
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}

/// Configurable folder and media filename templates for `XPlugin`'s `PinnedArchive`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XArchiveNamingConfig {
    #[serde(default = "default_x_thread_folder_template")]
    pub thread_folder_template: String,
    #[serde(default = "default_x_media_filename_template")]
    pub media_filename_template: String,
}

impl Default for XArchiveNamingConfig {
    fn default() -> Self {
        Self {
            thread_folder_template: default_x_thread_folder_template(),
            media_filename_template: default_x_media_filename_template(),
        }
    }
}

impl XArchiveNamingConfig {
    pub fn normalize(&mut self) {
        if self.thread_folder_template.trim().is_empty() {
            self.thread_folder_template = default_x_thread_folder_template();
        } else {
            self.thread_folder_template = self.thread_folder_template.trim().to_string();
        }
        if self.media_filename_template.trim().is_empty() {
            self.media_filename_template = default_x_media_filename_template();
        } else {
            self.media_filename_template = self.media_filename_template.trim().to_string();
        }
    }

    pub fn normalized(mut self) -> Self {
        self.normalize();
        self
    }

    pub fn effective_thread_folder_template(&self) -> &str {
        let t = self.thread_folder_template.trim();
        if t.is_empty() {
            DEFAULT_X_THREAD_FOLDER_TEMPLATE
        } else {
            t
        }
    }

    pub fn effective_media_filename_template(&self) -> &str {
        let t = self.media_filename_template.trim();
        if t.is_empty() {
            DEFAULT_X_MEDIA_FILENAME_TEMPLATE
        } else {
            t
        }
    }

    /// Formats a sanitized relative folder path (never empty, never containing `..` or leading `/`)
    /// for a pinned `ConversationThreadData`.
    pub fn format_thread_folder(
        &self,
        thread: &ConversationThreadData,
        fallback_unix: i64,
    ) -> String {
        let rep_post = thread
            .focal_post
            .as_ref()
            .or_else(|| thread.ancestors.first());
        let handle = rep_post
            .map(|p| p.author.handle.as_str())
            .unwrap_or("unknown");
        let author = rep_post
            .map(|p| {
                if p.author.name.trim().is_empty() {
                    p.author.handle.as_str()
                } else {
                    p.author.name.as_str()
                }
            })
            .unwrap_or(handle);
        let ts = rep_post
            .map(|p| p.created_at_unix)
            .filter(|&t| t > 0)
            .unwrap_or(fallback_unix);
        let title_raw = rep_post
            .and_then(|p| p.text.lines().next())
            .unwrap_or("");
        self.format_thread_folder_tokens(
            handle,
            author,
            ts,
            thread.focal_status_id,
            title_raw,
        )
    }

    pub fn format_thread_folder_tokens(
        &self,
        handle: &str,
        author: &str,
        unix_secs: i64,
        thread_id: u64,
        title: &str,
    ) -> String {
        let handle_tok = sanitize_token_or_fallback(handle, "unknown", 48);
        let author_tok = sanitize_token_or_fallback(author, &handle_tok, 48);
        let yyyy = format_utc_strftime(unix_secs, "%Y");
        let mm = format_utc_strftime(unix_secs, "%m");
        let dd = format_utc_strftime(unix_secs, "%d");
        let yyyy_mm = format!("{yyyy}-{mm}");
        let thread_tok = thread_id.to_string();
        let default_title = format!("thread-{thread_id}");
        let title_slug = {
            let s = sanitize_filename_slug(title);
            if s.is_empty() || s == "untitled" {
                default_title
            } else {
                s
            }
        };

        let expanded = self
            .effective_thread_folder_template()
            .replace("{handle}", &handle_tok)
            .replace("{author}", &author_tok)
            .replace("{YYYY-MM}", &yyyy_mm)
            .replace("{YYYY}", &yyyy)
            .replace("{MM}", &mm)
            .replace("{DD}", &dd)
            .replace("{thread}", &thread_tok)
            .replace("{title}", &title_slug);

        let mut segments = Vec::new();
        for raw_seg in expanded.split(['/', '\\']) {
            let trimmed = raw_seg.trim();
            if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
                continue;
            }
            let safe = sanitize_archive_segment(trimmed, 64);
            if !safe.is_empty() && safe != "." && safe != ".." {
                segments.push(safe);
            }
        }
        if segments.is_empty() {
            format!("threads/{thread_id}")
        } else {
            segments.join("/")
        }
    }

    /// Formats a sanitized media filename stem (without extension or path separators).
    pub fn format_media_stem(
        &self,
        post_id: u64,
        index_one_based: usize,
        media_id: &str,
        handle: &str,
        orig_stem: &str,
    ) -> String {
        let idx = index_one_based.max(1);
        let mid_tok = sanitize_token_or_fallback(media_id, "media", 64);
        let handle_tok = sanitize_token_or_fallback(handle, "unknown", 48);
        let orig_tok = sanitize_token_or_fallback(orig_stem, "orig", 64);
        let post_tok = post_id.to_string();
        let idx_tok = idx.to_string();

        let expanded = self
            .effective_media_filename_template()
            .replace("{post}", &post_tok)
            .replace("{index}", &idx_tok)
            .replace("{media_id}", &mid_tok)
            .replace("{handle}", &handle_tok)
            .replace("{orig}", &orig_tok);

        let flattened = expanded.replace(['/', '\\'], "_");
        let safe = sanitize_archive_segment(&flattened, 96);
        if safe.is_empty() {
            format!("{post_id}_{idx}_{mid_tok}")
        } else {
            safe
        }
    }

    /// Generates a deterministic live preview path for `scry://settings` (`x:storage`).
    pub fn preview_sample(&self) -> String {
        // 2026-11-15 UTC = 1_794_700_800
        let sample_ts: i64 = 1_794_700_800;
        let sample_tid: u64 = 1_800_000_000_000_000_000;
        let folder = self.format_thread_folder_tokens(
            "rustlang",
            "rust",
            sample_ts,
            sample_tid,
            "rust-release",
        );
        let stem = self.format_media_stem(sample_tid, 1, "media1", "rustlang", "photo");
        format!("{folder}/{stem}.jpg")
    }
}

/// How `XPlugin` handles opening post videos, GIFs, or posts in the user's native media player (`O` / `▶ Play` / video tile click).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XExternalPlaybackMode {
    /// Download with `yt-dlp` (with HTTP `.mp4` fallback), archive into `XStore` (`orig/` + SQLite `media_assets` on normal tabs, or `0700` `tmpfs` RAM in `PrivateTab`s), then open the local file in the native media player.
    #[default]
    DownloadArchiveThenPlay,
    /// Pass the post or media URL directly to the native media player without downloading/archiving first.
    OpenLinkInPlayer,
}

impl XExternalPlaybackMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::DownloadArchiveThenPlay => "Download & Archive (yt-dlp), then Open",
            Self::OpenLinkInPlayer => "Open Link in Native Player",
        }
    }
}

const fn default_auto_refresh_interval_secs() -> u32 {
    DEFAULT_AUTO_REFRESH_INTERVAL_SECS
}

const fn default_true() -> bool {
    true
}

const fn default_card_width_mode() -> CardWidthMode {
    CardWidthMode::Fixed
}

const fn default_max_card_width() -> u32 {
    DEFAULT_CARD_MAX_WIDTH
}

fn default_trend_woeid() -> u32 {
    1
}

fn default_trend_location_label() -> String {
    "Worldwide".to_string()
}

#[derive(Debug, Deserialize)]
struct XSettingsWire {
    #[serde(default)]
    default_conversation_mode: ConversationDisplayMode,
    #[serde(default)]
    default_listing_view_mode: ListingViewMode,
    #[serde(default = "default_card_width_mode")]
    card_width_mode: CardWidthMode,
    #[serde(default = "default_max_card_width")]
    max_card_width: u32,
    #[serde(default)]
    gallery_layout_mode: GalleryLayoutMode,
    #[serde(default)]
    card_layout_override: Option<PluginCardLayoutOverride>,
    #[serde(default = "default_true")]
    blur_sensitive_media: bool,
    #[serde(default = "default_true")]
    enforce_rate_limits: bool,
    #[serde(default = "default_trend_woeid")]
    default_trend_woeid: u32,
    #[serde(default = "default_trend_location_label")]
    default_trend_location_label: String,
    #[serde(default)]
    archive_override: Option<PluginArchiveOverride>,
    #[serde(default)]
    retention_policy: Option<RetentionPolicy>,
    #[serde(default)]
    auto_pin_threads: Option<bool>,
    #[serde(default)]
    rolling_max_age_days: Option<u32>,
    #[serde(default)]
    rolling_max_size_mib: Option<u32>,
    #[serde(default)]
    filter_rules: Vec<XFilterRule>,
    #[serde(default = "default_auto_refresh_interval_secs")]
    auto_refresh_interval_secs: u32,
    #[serde(default)]
    auto_refresh_stale_pages_mins: u32,
    #[serde(default)]
    external_playback_mode: XExternalPlaybackMode,
    #[serde(default = "default_true")]
    prefer_status_url_for_player: bool,
    #[serde(default)]
    hide_posts_before_op: bool,
    #[serde(default)]
    pinned_archive_dir: Option<PathBuf>,
    #[serde(default)]
    rolling_cache_dir: Option<PathBuf>,
    #[serde(default)]
    archive_naming: XArchiveNamingConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "XSettingsWire")]
pub struct XSettings {
    pub default_conversation_mode: ConversationDisplayMode,
    #[serde(default)]
    pub default_listing_view_mode: ListingViewMode,
    pub card_width_mode: CardWidthMode,
    pub max_card_width: u32,
    #[serde(default)]
    pub gallery_layout_mode: GalleryLayoutMode,
    #[serde(default)]
    pub card_layout_override: PluginCardLayoutOverride,
    pub blur_sensitive_media: bool,
    pub enforce_rate_limits: bool,
    #[serde(default = "default_trend_woeid")]
    pub default_trend_woeid: u32,
    #[serde(default = "default_trend_location_label")]
    pub default_trend_location_label: String,
    #[serde(default)]
    pub archive_override: PluginArchiveOverride,
    #[serde(default)]
    pub filter_rules: Vec<XFilterRule>,
    #[serde(default = "default_auto_refresh_interval_secs")]
    pub auto_refresh_interval_secs: u32,
    #[serde(default)]
    pub auto_refresh_stale_pages_mins: u32,
    #[serde(default)]
    pub external_playback_mode: XExternalPlaybackMode,
    #[serde(default = "default_true")]
    pub prefer_status_url_for_player: bool,
    #[serde(default)]
    pub hide_posts_before_op: bool,
    #[serde(default)]
    pub pinned_archive_dir: Option<PathBuf>,
    #[serde(default)]
    pub rolling_cache_dir: Option<PathBuf>,
    #[serde(default)]
    pub archive_naming: XArchiveNamingConfig,
}

impl From<XSettingsWire> for XSettings {
    fn from(wire: XSettingsWire) -> Self {
        let auto_pin_threads = wire.auto_pin_threads.unwrap_or(false);
        let archive_override = match wire.archive_override {
            Some(ov) => ov,
            None => {
                let defaults = ArchiveSettings::default();
                let legacy_policy = wire.retention_policy.unwrap_or(defaults.retention_policy);
                let legacy_age = wire
                    .rolling_max_age_days
                    .unwrap_or(defaults.rolling_max_age_days);
                let legacy_size = wire
                    .rolling_max_size_mib
                    .unwrap_or(defaults.rolling_max_size_mib);
                let has_non_default_legacy = legacy_policy != defaults.retention_policy
                    || legacy_age != defaults.rolling_max_age_days
                    || legacy_size != defaults.rolling_max_size_mib
                    || auto_pin_threads;
                if has_non_default_legacy {
                    let migrated_policy = if auto_pin_threads
                        && legacy_policy == RetentionPolicy::RollingWithArchived
                    {
                        RetentionPolicy::ArchiveEverything
                    } else {
                        legacy_policy
                    };
                    PluginArchiveOverride::custom(ArchiveSettings {
                        retention_policy: migrated_policy,
                        rolling_max_age_days: legacy_age,
                        rolling_max_size_mib: legacy_size,
                        archive_full_media_by_default: false,
                    })
                } else {
                    PluginArchiveOverride::inherited()
                }
            }
        };
        let card_layout_override = match wire.card_layout_override {
            Some(ov) => ov,
            None => {
                let legacy_custom = wire.card_width_mode != default_card_width_mode()
                    || wire.max_card_width != default_max_card_width()
                    || wire.gallery_layout_mode != GalleryLayoutMode::Tight;
                if legacy_custom {
                    PluginCardLayoutOverride::custom(CardLayoutSettings {
                        card_width_mode: wire.card_width_mode,
                        max_card_width: wire.max_card_width,
                        gallery_layout_mode: wire.gallery_layout_mode,
                    })
                } else {
                    PluginCardLayoutOverride::inherited()
                }
            }
        };
        Self {
            default_conversation_mode: wire.default_conversation_mode,
            default_listing_view_mode: wire.default_listing_view_mode,
            card_width_mode: wire.card_width_mode,
            max_card_width: wire.max_card_width,
            gallery_layout_mode: wire.gallery_layout_mode,
            card_layout_override,
            blur_sensitive_media: wire.blur_sensitive_media,
            enforce_rate_limits: wire.enforce_rate_limits,
            default_trend_woeid: wire.default_trend_woeid,
            default_trend_location_label: wire.default_trend_location_label,
            archive_override,
            filter_rules: wire.filter_rules,
            auto_refresh_interval_secs: wire.auto_refresh_interval_secs,
            auto_refresh_stale_pages_mins: wire.auto_refresh_stale_pages_mins,
            external_playback_mode: wire.external_playback_mode,
            prefer_status_url_for_player: wire.prefer_status_url_for_player,
            hide_posts_before_op: wire.hide_posts_before_op,
            pinned_archive_dir: wire.pinned_archive_dir,
            rolling_cache_dir: wire.rolling_cache_dir,
            archive_naming: wire.archive_naming,
        }
    }
}

impl XSettings {
    pub fn effective_archive_settings(&self, global: ArchiveSettings) -> ArchiveSettings {
        self.archive_override.resolve(global)
    }

    pub fn effective_card_layout(&self, global: CardLayoutSettings) -> CardLayoutSettings {
        self.card_layout_override.resolve(global)
    }

    pub fn sync_effective_card_layout(&mut self, global: CardLayoutSettings) {
        let eff = self.effective_card_layout(global);
        self.card_width_mode = eff.card_width_mode;
        self.max_card_width = eff.max_card_width;
        self.gallery_layout_mode = eff.gallery_layout_mode;
    }

    pub fn effective_pinned_archive_dir(&self, plugin_data_dir: &Path) -> PathBuf {
        self.pinned_archive_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| plugin_data_dir.to_path_buf())
    }

    pub fn effective_rolling_cache_dir_with_default(&self, default_rolling_dir: &Path) -> PathBuf {
        self.rolling_cache_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| default_rolling_dir.to_path_buf())
    }

    pub fn effective_rolling_cache_dir(&self, plugin_data_dir: &Path) -> PathBuf {
        self.effective_rolling_cache_dir_with_default(&plugin_data_dir.join("rolling_cache"))
    }
}

impl Default for XSettings {
    fn default() -> Self {
        Self {
            default_conversation_mode: ConversationDisplayMode::FlatChronological,
            default_listing_view_mode: ListingViewMode::Stream,
            card_width_mode: CardWidthMode::Tight,
            max_card_width: DEFAULT_CARD_MAX_WIDTH,
            gallery_layout_mode: GalleryLayoutMode::Tight,
            card_layout_override: PluginCardLayoutOverride::inherited(),
            blur_sensitive_media: true,
            enforce_rate_limits: true,
            default_trend_woeid: default_trend_woeid(),
            default_trend_location_label: default_trend_location_label(),
            archive_override: PluginArchiveOverride::inherited(),
            filter_rules: Vec::new(),
            auto_refresh_interval_secs: DEFAULT_AUTO_REFRESH_INTERVAL_SECS,
            auto_refresh_stale_pages_mins: DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS,
            external_playback_mode: XExternalPlaybackMode::DownloadArchiveThenPlay,
            prefer_status_url_for_player: true,
            hide_posts_before_op: false,
            pinned_archive_dir: None,
            rolling_cache_dir: None,
            archive_naming: XArchiveNamingConfig::default(),
        }
    }
}
