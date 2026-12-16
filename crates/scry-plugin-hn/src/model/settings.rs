//! [`HnSettings`] and client-side [`HnFilterRule`] model backed by `CompiledTextMatcher`.

use std::path::PathBuf;

use scry_core::{
    ArchiveSettings, CardLayoutSettings, CardWidthMode, GalleryLayoutMode, ListingViewMode,
    PluginArchiveOverride, PluginCardLayoutOverride,
};
use scry_plugin_sdk::CompiledTextMatcher;
use serde::{Deserialize, Serialize};

use super::comment::HnComment;
use super::html::hn_html_to_plain_text;
use super::route::HnThreadSort;
use super::story::HnStory;

pub const DEFAULT_HN_USER_AGENT: &str = "scry-hn/0.1 (desktop reader)";
pub const DEFAULT_MAX_COMMENT_INDENT_DEPTH: u16 = 8;
pub const DEFAULT_HN_MAX_CARD_WIDTH_PX: u32 = 820;
pub const DEFAULT_HN_REQUEST_INTERVAL_MS: u64 = 150;

/// Display mode for HN comment threads: chronological `Flat` (default) or indented `Threaded`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HnThreadViewMode {
    Threaded,
    #[default]
    Flat,
}

impl HnThreadViewMode {
    pub const ALL: [Self; 2] = [Self::Flat, Self::Threaded];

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
pub enum HnFilterAction {
    #[default]
    CollapseStub,
    Hide,
}

impl HnFilterAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::CollapseStub => "Collapse Stub",
            Self::Hide => "Hide",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnFilterRule {
    pub pattern: String,
    #[serde(default)]
    pub action: HnFilterAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl HnFilterRule {
    pub fn new(pattern: impl Into<String>, action: HnFilterAction) -> Self {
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

    pub fn matches_story(&self, story: &HnStory) -> bool {
        let Some(matcher) = self.compile() else {
            return false;
        };
        matcher.is_match(&story.title)
            || matcher.is_match(&story.author)
            || story
                .effective_domain()
                .as_deref()
                .is_some_and(|d| matcher.is_match(d))
            || story
                .text_html
                .as_deref()
                .is_some_and(|h| matcher.is_match(&hn_html_to_plain_text(h)))
    }

    pub fn matches_comment(&self, comment: &HnComment) -> bool {
        let Some(matcher) = self.compile() else {
            return false;
        };
        matcher.is_match(&comment.author)
            || matcher.is_match(&hn_html_to_plain_text(&comment.text_html))
    }
}

/// Persistent settings for `HnPlugin`, stored at `hn.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HnSettings {
    #[serde(default)]
    pub default_listing_view_mode: ListingViewMode,
    #[serde(default)]
    pub thread_view_mode: HnThreadViewMode,
    #[serde(default = "default_thread_sort")]
    pub default_thread_sort: HnThreadSort,
    #[serde(default = "default_true")]
    pub hide_dead_comments: bool,
    #[serde(default = "default_max_indent")]
    pub max_comment_indent_depth: u16,
    /// Auto-refresh interval in minutes (`0` = Off / Manual).
    #[serde(default)]
    pub auto_refresh_interval_mins: u32,
    #[serde(default = "default_request_interval_ms")]
    pub request_interval_ms: u64,
    #[serde(default = "default_true")]
    pub enforce_rate_limits: bool,
    #[serde(default)]
    pub custom_user_agent: String,
    #[serde(default)]
    pub card_layout: PluginCardLayoutOverride,
    #[serde(default)]
    pub archive_override: PluginArchiveOverride,
    #[serde(default)]
    pub custom_data_dir: Option<PathBuf>,
    #[serde(default)]
    pub filter_rules: Vec<HnFilterRule>,
}

fn default_thread_sort() -> HnThreadSort {
    HnThreadSort::Oldest
}

fn default_max_indent() -> u16 {
    DEFAULT_MAX_COMMENT_INDENT_DEPTH
}

fn default_request_interval_ms() -> u64 {
    DEFAULT_HN_REQUEST_INTERVAL_MS
}

impl Default for HnSettings {
    fn default() -> Self {
        Self {
            default_listing_view_mode: ListingViewMode::Stream,
            thread_view_mode: HnThreadViewMode::Flat,
            default_thread_sort: HnThreadSort::Oldest,
            hide_dead_comments: true,
            max_comment_indent_depth: DEFAULT_MAX_COMMENT_INDENT_DEPTH,
            auto_refresh_interval_mins: 0,
            request_interval_ms: DEFAULT_HN_REQUEST_INTERVAL_MS,
            enforce_rate_limits: true,
            custom_user_agent: String::new(),
            card_layout: PluginCardLayoutOverride::default(),
            archive_override: PluginArchiveOverride::default(),
            custom_data_dir: None,
            filter_rules: Vec::new(),
        }
    }
}

impl HnSettings {
    pub fn effective_user_agent(&self, shell_default: Option<&str>) -> String {
        if !self.custom_user_agent.trim().is_empty() {
            return self.custom_user_agent.trim().to_string();
        }
        if let Some(ua) = shell_default
            && !ua.trim().is_empty()
        {
            return ua.trim().to_string();
        }
        DEFAULT_HN_USER_AGENT.to_string()
    }

    pub fn effective_card_layout(&self, global: CardLayoutSettings) -> CardLayoutSettings {
        self.card_layout.resolve(global)
    }

    pub fn effective_card_width_mode(&self, global: CardLayoutSettings) -> CardWidthMode {
        self.effective_card_layout(global).card_width_mode
    }

    pub fn effective_max_card_width_px(&self, global: CardLayoutSettings) -> u32 {
        self.effective_card_layout(global).max_card_width
    }

    pub fn effective_gallery_layout_mode(&self, global: CardLayoutSettings) -> GalleryLayoutMode {
        self.effective_card_layout(global).gallery_layout_mode
    }

    pub fn effective_archive_settings(&self, global: ArchiveSettings) -> ArchiveSettings {
        self.archive_override.resolve(global)
    }
}

/// Formats [`HnFilterRule`]s as one-rule-per-line text (`hide:<pattern>` or `<pattern>`).
pub fn format_hn_filter_rules_text(rules: &[HnFilterRule]) -> String {
    rules
        .iter()
        .map(|r| match r.action {
            HnFilterAction::Hide => format!("hide:{}", r.pattern),
            HnFilterAction::CollapseStub => r.pattern.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses multiline filter-rule editor text back into [`HnFilterRule`]s.
pub fn parse_hn_filter_rules_text(raw: &str) -> Vec<HnFilterRule> {
    raw.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            if let Some(rest) = trimmed.strip_prefix("hide:") {
                let pat = rest.trim();
                if !pat.is_empty() {
                    return Some(HnFilterRule::new(pat, HnFilterAction::Hide));
                }
            } else if let Some(rest) = trimmed.strip_prefix("stub:") {
                let pat = rest.trim();
                if !pat.is_empty() {
                    return Some(HnFilterRule::new(pat, HnFilterAction::CollapseStub));
                }
            } else {
                return Some(HnFilterRule::new(trimmed, HnFilterAction::CollapseStub));
            }
            None
        })
        .collect()
}
