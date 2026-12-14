//! [`RedditSettings`] and client-side [`RedditFilterRule`] model backed by `CompiledTextMatcher`.

use std::path::PathBuf;

use scry_core::{
    ArchiveSettings, CardLayoutSettings, CardWidthMode, GalleryLayoutMode, ListingViewMode,
    PluginArchiveOverride, PluginCardLayoutOverride, RetentionPolicy,
};
use scry_runtime::CompiledTextMatcher;
use serde::{Deserialize, Serialize};

use super::route::{RedditCommentSort, RedditListingSort};
use super::submission::RedditSubmission;

pub const DEFAULT_REDDIT_USER_AGENT: &str = "scry-reddit/0.1 (desktop reader)";
pub const DEFAULT_MAX_COMMENT_INDENT_DEPTH: u16 = 8;
pub const DEFAULT_REDDIT_MAX_CARD_WIDTH_PX: u32 = 820;

/// Display mode for Reddit comment threads: hierarchical nested tree (`Threaded`) or
/// Chan-style unindented chronological stream (`Flat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedditThreadViewMode {
    Threaded,
    #[default]
    Flat,
}

impl RedditThreadViewMode {
    pub const ALL: [Self; 2] = [Self::Threaded, Self::Flat];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Threaded => "Threaded",
            Self::Flat => "Flat (Chronological)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Threaded => "Threaded",
            Self::Flat => "Flat",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::Threaded => Self::Flat,
            Self::Flat => Self::Threaded,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedditFilterAction {
    #[default]
    Stub,
    Hide,
}

impl RedditFilterAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stub => "Stub",
            Self::Hide => "Hide",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedditFilterRule {
    pub pattern: String,
    #[serde(default)]
    pub action: RedditFilterAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl RedditFilterRule {
    pub fn new(pattern: impl Into<String>, action: RedditFilterAction) -> Self {
        Self {
            pattern: pattern.into(),
            action,
            enabled: true,
        }
    }

    pub fn compile(&self) -> Option<CompiledTextMatcher> {
        let trimmed = self.pattern.trim();
        if !self.enabled || trimmed.is_empty() {
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix('/')
            && let Some(last_slash) = rest.rfind('/')
        {
            let pat = &rest[..last_slash];
            let flags = &rest[last_slash + 1..];
            if let Ok(m) = CompiledTextMatcher::try_compile_slash_regex(pat, flags, true) {
                return Some(m);
            }
        }
        Some(CompiledTextMatcher::literal_case_insensitive(trimmed))
    }

    pub fn matches_submission(&self, sub: &RedditSubmission) -> bool {
        let Some(matcher) = self.compile() else {
            return false;
        };
        matcher.is_match(&sub.title)
            || matcher.is_match(&sub.selftext)
            || matcher.is_match(&sub.subreddit)
            || matcher.is_match(&sub.author)
            || matcher.is_match(&sub.domain)
            || sub.flair_text.as_deref().is_some_and(|f| matcher.is_match(f))
    }

    pub fn matches_comment(&self, author: &str, body: &str) -> bool {
        let Some(matcher) = self.compile() else {
            return false;
        };
        matcher.is_match(author) || matcher.is_match(body)
    }
}

pub fn format_reddit_filter_rules_text(rules: &[RedditFilterRule]) -> String {
    let mut lines = Vec::with_capacity(rules.len());
    for r in rules {
        let prefix = if r.enabled { "" } else { "# " };
        let suffix = if r.action == RedditFilterAction::Hide {
            ";hide"
        } else {
            ";stub"
        };
        lines.push(format!("{prefix}{}{suffix}", r.pattern));
    }
    lines.join("\n")
}

pub fn parse_reddit_filter_rules_text(raw: &str) -> Vec<RedditFilterRule> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (enabled, body) = if let Some(rest) = trimmed.strip_prefix('#') {
            (false, rest.trim())
        } else {
            (true, trimmed)
        };
        if body.is_empty() {
            continue;
        }
        let (pat, action) = if let Some(p) = body.strip_suffix(";hide") {
            (p.trim(), RedditFilterAction::Hide)
        } else if let Some(p) = body.strip_suffix(";stub") {
            (p.trim(), RedditFilterAction::Stub)
        } else {
            (body, RedditFilterAction::Stub)
        };
        if !pat.is_empty() {
            out.push(RedditFilterRule {
                pattern: pat.to_string(),
                action,
                enabled,
            });
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "RedditSettingsSerde")]
pub struct RedditSettings {
    // Reading & Display
    pub default_subreddit_sort: RedditListingSort,
    pub default_comment_sort: RedditCommentSort,
    pub thread_view_mode: RedditThreadViewMode,
    pub default_listing_view_mode: ListingViewMode,
    pub max_comment_indent_depth: u16,
    pub blur_nsfw_media: bool,
    pub blur_spoiler_media: bool,
    pub auto_refresh_stale_pages_mins: u32,
    pub card_width_mode: CardWidthMode,
    pub max_card_width_px: u32,
    pub gallery_layout_mode: GalleryLayoutMode,
    pub card_layout_override: PluginCardLayoutOverride,

    // Storage & Archiving
    pub archive_override: PluginArchiveOverride,
    pub custom_data_dir: Option<PathBuf>,

    // Session & Network
    pub user_agent: String,
    pub request_interval_ms: u64,
    pub enforce_rate_limits: bool,

    // Filters
    pub filter_rules: Vec<RedditFilterRule>,
}

/// Wire deserialization helper supporting seamless migration from legacy `reddit.json` files
/// that stored `retention_policy` / `archive_download_media` / `rolling_cache_max_threads`
/// before `archive_override` was introduced.
#[derive(Debug, Deserialize)]
#[serde(default)]
struct RedditSettingsSerde {
    default_subreddit_sort: RedditListingSort,
    default_comment_sort: RedditCommentSort,
    thread_view_mode: RedditThreadViewMode,
    default_listing_view_mode: ListingViewMode,
    max_comment_indent_depth: u16,
    blur_nsfw_media: bool,
    blur_spoiler_media: bool,
    auto_refresh_stale_pages_mins: u32,
    card_width_mode: Option<CardWidthMode>,
    max_card_width_px: u32,
    gallery_layout_mode: GalleryLayoutMode,
    card_layout_override: Option<PluginCardLayoutOverride>,
    archive_override: Option<PluginArchiveOverride>,
    // Legacy fields (pre-unified ArchiveSettings)
    retention_policy: Option<RetentionPolicy>,
    archive_download_media: Option<bool>,
    #[allow(dead_code)]
    rolling_cache_max_threads: Option<u32>,
    custom_data_dir: Option<PathBuf>,
    user_agent: String,
    request_interval_ms: u64,
    enforce_rate_limits: bool,
    filter_rules: Vec<RedditFilterRule>,
}

impl Default for RedditSettingsSerde {
    fn default() -> Self {
        let d = RedditSettings::default();
        Self {
            default_subreddit_sort: d.default_subreddit_sort,
            default_comment_sort: d.default_comment_sort,
            thread_view_mode: d.thread_view_mode,
            default_listing_view_mode: d.default_listing_view_mode,
            max_comment_indent_depth: d.max_comment_indent_depth,
            blur_nsfw_media: d.blur_nsfw_media,
            blur_spoiler_media: d.blur_spoiler_media,
            auto_refresh_stale_pages_mins: d.auto_refresh_stale_pages_mins,
            card_width_mode: None,
            max_card_width_px: d.max_card_width_px,
            gallery_layout_mode: d.gallery_layout_mode,
            card_layout_override: None,
            archive_override: None,
            retention_policy: None,
            archive_download_media: None,
            rolling_cache_max_threads: None,
            custom_data_dir: d.custom_data_dir,
            user_agent: d.user_agent,
            request_interval_ms: d.request_interval_ms,
            enforce_rate_limits: d.enforce_rate_limits,
            filter_rules: d.filter_rules,
        }
    }
}

impl From<RedditSettingsSerde> for RedditSettings {
    fn from(raw: RedditSettingsSerde) -> Self {
        let archive_override = if let Some(ov) = raw.archive_override {
            ov
        } else {
            let legacy_policy = raw.retention_policy;
            let legacy_download = raw.archive_download_media;
            let has_non_default_policy =
                legacy_policy.is_some_and(|p| p != RetentionPolicy::RollingWithArchived);
            let has_non_default_media = legacy_download == Some(true);
            if has_non_default_policy || has_non_default_media {
                PluginArchiveOverride::custom(ArchiveSettings {
                    retention_policy: legacy_policy.unwrap_or_default(),
                    rolling_max_age_days: scry_core::DEFAULT_ROLLING_MAX_AGE_DAYS,
                    rolling_max_size_mib: scry_core::DEFAULT_ROLLING_MAX_SIZE_MIB,
                    archive_full_media_by_default: legacy_download.unwrap_or(false),
                })
            } else {
                PluginArchiveOverride::inherited()
            }
        };
        let resolved_card_width_mode = raw.card_width_mode.unwrap_or(CardWidthMode::Tight);
        let card_layout_override = match raw.card_layout_override {
            Some(ov) => ov,
            None => {
                // Legacy `reddit.json` defaulted `card_width_mode` to `Fixed` before global
                // Appearance card layout inheritance was introduced; treat absent or untouched
                // legacy `Fixed` defaults as inherited.
                let legacy_custom =
                    !matches!(raw.card_width_mode, None | Some(CardWidthMode::Fixed))
                        || raw.max_card_width_px != DEFAULT_REDDIT_MAX_CARD_WIDTH_PX
                        || raw.gallery_layout_mode != GalleryLayoutMode::Tight;
                if legacy_custom {
                    PluginCardLayoutOverride::custom(CardLayoutSettings {
                        card_width_mode: resolved_card_width_mode,
                        max_card_width: raw.max_card_width_px,
                        gallery_layout_mode: raw.gallery_layout_mode,
                    })
                } else {
                    PluginCardLayoutOverride::inherited()
                }
            }
        };
        Self {
            default_subreddit_sort: raw.default_subreddit_sort,
            default_comment_sort: raw.default_comment_sort,
            thread_view_mode: raw.thread_view_mode,
            default_listing_view_mode: raw.default_listing_view_mode,
            max_comment_indent_depth: raw.max_comment_indent_depth,
            blur_nsfw_media: raw.blur_nsfw_media,
            blur_spoiler_media: raw.blur_spoiler_media,
            auto_refresh_stale_pages_mins: raw.auto_refresh_stale_pages_mins,
            card_width_mode: resolved_card_width_mode,
            max_card_width_px: raw.max_card_width_px,
            gallery_layout_mode: raw.gallery_layout_mode,
            card_layout_override,
            archive_override,
            custom_data_dir: raw.custom_data_dir,
            user_agent: raw.user_agent,
            request_interval_ms: raw.request_interval_ms,
            enforce_rate_limits: raw.enforce_rate_limits,
            filter_rules: raw.filter_rules,
        }
    }
}

impl Default for RedditSettings {
    fn default() -> Self {
        Self {
            default_subreddit_sort: RedditListingSort::Hot,
            default_comment_sort: RedditCommentSort::Best,
            thread_view_mode: RedditThreadViewMode::Flat,
            default_listing_view_mode: ListingViewMode::Stream,
            max_comment_indent_depth: DEFAULT_MAX_COMMENT_INDENT_DEPTH,
            blur_nsfw_media: true,
            blur_spoiler_media: true,
            auto_refresh_stale_pages_mins: 0,
            card_width_mode: CardWidthMode::Tight,
            max_card_width_px: DEFAULT_REDDIT_MAX_CARD_WIDTH_PX,
            gallery_layout_mode: GalleryLayoutMode::Tight,
            card_layout_override: PluginCardLayoutOverride::inherited(),
            archive_override: PluginArchiveOverride::inherited(),
            custom_data_dir: None,
            user_agent: DEFAULT_REDDIT_USER_AGENT.to_string(),
            request_interval_ms: 1200,
            enforce_rate_limits: true,
            filter_rules: Vec::new(),
        }
    }
}

impl RedditSettings {
    /// Resolves effective [`ArchiveSettings`] by applying any per-plugin override on top of the
    /// shell's global archive defaults.
    pub fn effective_archive(&self, global: ArchiveSettings) -> ArchiveSettings {
        self.archive_override.resolve(global)
    }

    pub fn effective_card_layout(&self, global: CardLayoutSettings) -> CardLayoutSettings {
        self.card_layout_override.resolve(global)
    }

    pub fn sync_effective_card_layout(&mut self, global: CardLayoutSettings) {
        let eff = self.effective_card_layout(global);
        self.card_width_mode = eff.card_width_mode;
        self.max_card_width_px = eff.max_card_width;
        self.gallery_layout_mode = eff.gallery_layout_mode;
    }

    pub fn effective_user_agent(&self, shell_default_ua: Option<&str>) -> String {
        let trimmed = self.user_agent.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else if let Some(s) = shell_default_ua
            && !s.trim().is_empty()
        {
            s.trim().to_string()
        } else {
            DEFAULT_REDDIT_USER_AGENT.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_legacy_reddit_json_default_fixed_inherits_global_card_layout() {
        let legacy_json = r#"{
            "card_width_mode": "fixed",
            "max_card_width_px": 820
        }"#;
        let parsed: RedditSettings =
            serde_json::from_str(legacy_json).expect("deserialize legacy reddit.json");
        assert!(
            parsed.card_layout_override.inherit_global,
            "untouched legacy Fixed default must inherit global Appearance card layout"
        );

        let custom_json = r#"{
            "card_width_mode": "tight",
            "max_card_width_px": 700
        }"#;
        let custom: RedditSettings =
            serde_json::from_str(custom_json).expect("deserialize customized legacy reddit.json");
        assert!(
            !custom.card_layout_override.inherit_global,
            "explicitly customized legacy layout must preserve custom override"
        );
        assert_eq!(custom.card_layout_override.settings.max_card_width, 700);
    }
}
