//! Settings and client-side filter rules for `ForumPlugin`.

use scry_core::{
    ArchiveSettings, CardLayoutSettings, CardWidthMode, ListingViewMode, PluginArchiveOverride,
    PluginCardLayoutOverride, PluginThemeOverride,
};
use scry_plugin_sdk::CompiledTextMatcher;
use serde::{Deserialize, Serialize};

use super::forum::{ForumPost, ForumThreadSummary};
use super::site::ForumSiteRegistry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ForumFilterAction {
    Hide,
    #[default]
    CollapseStub,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumFilterRule {
    pub pattern: String,
    #[serde(default)]
    pub action: ForumFilterAction,
}

#[derive(Debug, Clone)]
pub struct CompiledForumFilterRule {
    pub matcher: CompiledTextMatcher,
    pub action: ForumFilterAction,
}

impl CompiledForumFilterRule {
    pub fn matches_thread(&self, t: &ForumThreadSummary) -> bool {
        self.matcher.is_match(&t.title)
            || self.matcher.is_match(&t.author)
            || t.prefix.as_deref().is_some_and(|p| self.matcher.is_match(p))
            || t.snippet
                .as_deref()
                .is_some_and(|s| self.matcher.is_match(s))
    }

    pub fn matches_post(&self, p: &ForumPost) -> bool {
        self.matcher.is_match(&p.author) || self.matcher.is_match(&p.plain_text)
    }
}

impl ForumFilterRule {
    pub fn compile(&self) -> CompiledForumFilterRule {
        CompiledForumFilterRule {
            matcher: CompiledTextMatcher::compile_search(&self.pattern),
            action: self.action,
        }
    }

    pub fn matches_thread(&self, t: &ForumThreadSummary) -> bool {
        self.compile().matches_thread(t)
    }

    pub fn matches_post(&self, p: &ForumPost) -> bool {
        self.compile().matches_post(p)
    }
}

pub fn parse_forum_filter_rules_text(text: &str) -> Vec<ForumFilterRule> {
    let mut rules = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(pat) = trimmed.strip_prefix("hide:") {
            let pat = pat.trim();
            if !pat.is_empty() {
                rules.push(ForumFilterRule {
                    pattern: pat.to_string(),
                    action: ForumFilterAction::Hide,
                });
            }
        } else {
            rules.push(ForumFilterRule {
                pattern: trimmed.to_string(),
                action: ForumFilterAction::CollapseStub,
            });
        }
    }
    rules
}

pub fn format_forum_filter_rules_text(rules: &[ForumFilterRule]) -> String {
    rules
        .iter()
        .map(|r| match r.action {
            ForumFilterAction::Hide => format!("hide: {}", r.pattern),
            ForumFilterAction::CollapseStub => r.pattern.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Persistent settings for `ForumPlugin`, stored under `<config_dir>/plugins/forum.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForumSettings {
    pub site_registry: ForumSiteRegistry,
    pub default_listing_view_mode: ListingViewMode,
    pub max_nested_indent_depth: u16,
    /// Safety cap for explicit "Archive All Pages" sequential fetching.
    pub max_archive_all_pages: u32,
    pub auto_refresh_secs: u64,
    pub filter_rules: Vec<ForumFilterRule>,
    pub card_layout_override: PluginCardLayoutOverride,
    pub archive_override: PluginArchiveOverride,
    pub custom_data_dir: Option<String>,
    pub theme_override: Option<PluginThemeOverride>,
}

impl Default for ForumSettings {
    fn default() -> Self {
        Self {
            site_registry: ForumSiteRegistry::default(),
            default_listing_view_mode: ListingViewMode::Stream,
            max_nested_indent_depth: 6,
            max_archive_all_pages: 50,
            auto_refresh_secs: 0,
            filter_rules: Vec::new(),
            card_layout_override: PluginCardLayoutOverride::default(),
            archive_override: PluginArchiveOverride::default(),
            custom_data_dir: None,
            theme_override: None,
        }
    }
}

impl ForumSettings {
    pub fn compile_filter_rules(&self) -> Vec<CompiledForumFilterRule> {
        self.filter_rules.iter().map(ForumFilterRule::compile).collect()
    }

    pub fn effective_card_layout(&self, global: CardLayoutSettings) -> CardLayoutSettings {
        self.card_layout_override.resolve(global)
    }

    pub fn effective_card_width_mode(&self, global: CardLayoutSettings) -> CardWidthMode {
        self.effective_card_layout(global).card_width_mode
    }

    pub fn effective_archive_settings(&self, global: &ArchiveSettings) -> ArchiveSettings {
        self.archive_override.resolve(*global)
    }
}
