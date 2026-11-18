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
