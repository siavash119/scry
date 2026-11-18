use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::tab::TabId;

/// Typed media resource identifier distinguishing on-disk archive/cache files (`Disk`)
/// from RAM-only private-browsing media keys (`Ephemeral`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MediaKey {
    Disk(PathBuf),
    Ephemeral(String),
}

impl MediaKey {
    pub fn disk(path: impl Into<PathBuf>) -> Self {
        Self::Disk(path.into())
    }

    pub fn ephemeral(key: impl Into<String>) -> Self {
        Self::Ephemeral(key.into())
    }

    pub fn is_ephemeral(&self) -> bool {
        matches!(self, Self::Ephemeral(_))
    }

    pub fn as_disk_path(&self) -> Option<&Path> {
        match self {
            Self::Disk(p) => Some(p.as_path()),
            Self::Ephemeral(_) => None,
        }
    }

    pub fn as_ephemeral_key(&self) -> Option<&str> {
        match self {
            Self::Disk(_) => None,
            Self::Ephemeral(k) => Some(k.as_str()),
        }
    }

    pub fn extension(&self) -> Option<&str> {
        match self {
            Self::Disk(p) => p.extension().and_then(|e| e.to_str()),
            Self::Ephemeral(k) => Path::new(k).extension().and_then(|e| e.to_str()),
        }
    }

    pub fn exists_on_disk(&self) -> bool {
        self.as_disk_path().is_some_and(|p| p.exists())
    }
}

impl From<PathBuf> for MediaKey {
    fn from(path: PathBuf) -> Self {
        Self::Disk(path)
    }
}

impl From<&PathBuf> for MediaKey {
    fn from(path: &PathBuf) -> Self {
        Self::Disk(path.clone())
    }
}

impl From<&Path> for MediaKey {
    fn from(path: &Path) -> Self {
        Self::Disk(path.to_path_buf())
    }
}

impl From<&MediaKey> for MediaKey {
    fn from(key: &MediaKey) -> Self {
        key.clone()
    }
}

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
    pub thumbnail_path: Option<MediaKey>,
    pub is_unread: bool,
    pub is_highlighted: bool,
    pub target_url: String,
}

impl FeedItem {
    /// Computes a deterministic 64-bit FNV-1a key strictly below
    /// [`crate::virtual_stream::VIRTUAL_STREAM_SENTINEL_START`] for keyed widget-tree recycling
    /// and layout measurement caching.
    pub fn stable_u64_key(&self) -> u64 {
        const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const FNV_PRIME: u64 = 0x0100_0000_01b3;

        let mut h = FNV_OFFSET;
        for b in self.plugin_id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        h ^= 0xff;
        h = h.wrapping_mul(FNV_PRIME);
        for b in self.source_tab_id.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        h ^= 0xff;
        h = h.wrapping_mul(FNV_PRIME);
        for b in self.id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        crate::virtual_stream::clamp_stream_item_key(h)
    }

    /// Returns `true` when `query` (trimmed, non-empty) matches this item's `title`, `author`,
    /// `body_summary`, or `source_label` case-insensitively.
    pub fn matches_query(&self, query: &str) -> bool {
        let needle = query.trim();
        if needle.is_empty() {
            return false;
        }
        let needle_lower = needle.to_lowercase();
        self.matches_lower_needle(&needle_lower)
    }

    fn matches_lower_needle(&self, needle_lower: &str) -> bool {
        self.title
            .as_deref()
            .is_some_and(|t| contains_case_insensitive_lower(t, needle_lower))
            || self
                .author
                .as_deref()
                .is_some_and(|a| contains_case_insensitive_lower(a, needle_lower))
            || contains_case_insensitive_lower(&self.body_summary, needle_lower)
            || contains_case_insensitive_lower(&self.source_label, needle_lower)
    }
}

fn contains_case_insensitive_lower(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h_bytes = haystack.as_bytes();
        let n_bytes = needle_lower.as_bytes();
        if n_bytes.len() > h_bytes.len() {
            return false;
        }
        return h_bytes
            .windows(n_bytes.len())
            .any(|win| win.eq_ignore_ascii_case(n_bytes));
    }
    haystack.to_lowercase().contains(needle_lower)
}

/// Returns the ascending indices of all [`FeedItem`]s in `items` matching `query` case-insensitively
/// across `title`, `author`, `body_summary`, and `source_label`.
pub fn matching_feed_item_indices(items: &[FeedItem], query: &str) -> Vec<usize> {
    let needle = query.trim();
    if needle.is_empty() {
        return Vec::new();
    }
    let needle_lower = needle.to_lowercase();
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| item.matches_lower_needle(&needle_lower).then_some(idx))
        .collect()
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
