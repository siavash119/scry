use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::tab::TabId;

/// Display mode for a `Container` folder tab inside `BrowserShell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ContainerViewMode {
    /// Automatically selects `PluginMerged` when all leaf descendants belong to a single plugin
    /// supporting custom merged views, `UnifiedFeed` when mixed plugins project `FeedItem`s, or
    /// `FolderOverview` otherwise.
    #[default]
    Auto,
    /// Delegates rendering to a single owning plugin's custom merged stream view.
    PluginMerged,
    /// Interleaves [`FeedItem`]s projected across one or more plugins chronologically.
    UnifiedFeed,
    /// Displays the structural folder list of descendant tabs.
    FolderOverview,
}

/// Domain-neutral chronological stream entry projected by a `ViewPlugin` so `Container` folders
/// spanning multiple heterogeneous plugins (`4chan`, `x.com`, `youtube.com`, `notes`) can render
/// a unified interleaved timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItem {
    pub id: String,
    pub plugin_id: String,
    pub plugin_badge: String,
    pub source_tab_id: TabId,
    pub source_label: String,
    pub author: Option<String>,
    pub title: Option<String>,
    pub body_summary: String,
    pub timestamp_unix: i64,
    pub timestamp_display: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_path: Option<PathBuf>,
    pub is_unread: bool,
    pub is_highlighted: bool,
    pub target_url: String,
}

/// Sorts [`FeedItem`]s deterministically by timestamp (`newest_first` or chronological oldest-first).
pub fn sort_feed_items_chronologically(items: &mut [FeedItem], newest_first: bool) {
    items.sort_by(|a, b| {
        let time_ord = if newest_first {
            b.timestamp_unix.cmp(&a.timestamp_unix)
        } else {
            a.timestamp_unix.cmp(&b.timestamp_unix)
        };
        time_ord
            .then_with(|| a.plugin_id.cmp(&b.plugin_id))
            .then_with(|| a.id.cmp(&b.id))
    });
}
