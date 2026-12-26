use std::path::{Path, PathBuf};

use scry_core::{
    ArchiveSettings, CardLayoutSettings, CardWidthMode, DEFAULT_CARD_MAX_WIDTH, GalleryLayoutMode,
    ListingViewMode, PluginArchiveOverride, PluginCardLayoutOverride, format_utc_strftime,
    sanitize_filename_slug,
};
use serde::{Deserialize, Serialize};

use super::filter::XFilterRule;
use super::post::{ConversationDisplayMode, ConversationThreadData};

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

fn default_trend_woeid() -> u32 {
    1
}

fn default_trend_location_label() -> String {
    "Worldwide".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XSettings {
    pub default_conversation_mode: ConversationDisplayMode,
    pub default_listing_view_mode: ListingViewMode,
    pub card_width_mode: CardWidthMode,
    pub max_card_width: u32,
    pub gallery_layout_mode: GalleryLayoutMode,
    pub catalog_navigation_mode: scry_core::CatalogNavigationMode,
    pub card_layout_override: PluginCardLayoutOverride,
    pub blur_sensitive_media: bool,
    pub show_community_notes: bool,
    pub enforce_rate_limits: bool,
    pub default_trend_woeid: u32,
    pub default_trend_location_label: String,
    pub archive_override: PluginArchiveOverride,
    pub filter_rules: Vec<XFilterRule>,
    pub auto_refresh_interval_secs: u32,
    pub auto_refresh_stale_pages_mins: u32,
    pub external_playback_mode: XExternalPlaybackMode,
    pub prefer_status_url_for_player: bool,
    pub hide_posts_before_op: bool,
    pub pinned_archive_dir: Option<PathBuf>,
    pub rolling_cache_dir: Option<PathBuf>,
    pub archive_naming: XArchiveNamingConfig,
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
        self.catalog_navigation_mode = eff.catalog_navigation_mode;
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
            catalog_navigation_mode: scry_core::CatalogNavigationMode::Linear,
            card_layout_override: PluginCardLayoutOverride::inherited(),
            blur_sensitive_media: true,
            show_community_notes: true,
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
