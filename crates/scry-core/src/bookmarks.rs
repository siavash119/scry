//! Pure domain models for browser-level **Bookmark**s, non-private **VisitHistory**, and
//! fuzzy **QuickSwitcher** search items.

use serde::{Deserialize, Serialize};

/// Maximum number of deduplicated entries retained in local [`VisitHistoryStore`].
pub const MAX_VISIT_HISTORY_ENTRIES: usize = 500;

/// A user-saved destination stored locally for quick reopening (distinct from open tabs and
/// offline `ThreadArchive` snapshots).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkEntry {
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created_unix: i64,
}

/// Serializable local bookmark collection (`bookmarks.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkStore {
    #[serde(default)]
    pub entries: Vec<BookmarkEntry>,
}

impl BookmarkStore {
    pub fn contains_url(&self, url: &str) -> bool {
        let key = url.trim();
        !key.is_empty() && self.entries.iter().any(|e| e.url.trim() == key)
    }

    pub fn add(&mut self, entry: BookmarkEntry) -> bool {
        let key = entry.url.trim();
        if key.is_empty() {
            return false;
        }
        if let Some(existing) = self.entries.iter_mut().find(|e| e.url.trim() == key) {
            if !entry.title.trim().is_empty() {
                existing.title = entry.title;
            }
            if entry.plugin_id.is_some() {
                existing.plugin_id = entry.plugin_id;
            }
            if !entry.tags.is_empty() {
                existing.tags = entry.tags;
            }
            return false;
        }
        self.entries.insert(0, entry);
        true
    }

    pub fn remove(&mut self, url: &str) -> bool {
        let key = url.trim();
        let before = self.entries.len();
        self.entries.retain(|e| e.url.trim() != key);
        self.entries.len() < before
    }

    pub fn remove_url(&mut self, url: &str) -> bool {
        self.remove(url)
    }

    pub fn search(&self, query: &str) -> Vec<(&BookmarkEntry, i32)> {
        let mut matches: Vec<(&BookmarkEntry, i32)> = self
            .entries
            .iter()
            .filter_map(|bm| {
                let haystack = format!("{} {} {}", bm.title, bm.url, bm.tags.join(" "));
                score_fuzzy_match(query, &haystack).map(|score| (bm, score))
            })
            .collect();
        matches.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        matches
    }

    /// Toggles `url` in the bookmark store. Returns `true` if added, `false` if removed.
    pub fn toggle(
        &mut self,
        url: String,
        title: String,
        plugin_id: Option<String>,
        now_unix: i64,
    ) -> bool {
        if self.contains_url(&url) {
            self.remove_url(&url);
            false
        } else {
            self.add(BookmarkEntry {
                url,
                title,
                plugin_id,
                tags: Vec::new(),
                created_unix: now_unix,
            });
            true
        }
    }
}

/// A recently visited non-private route recorded for quick recall in `QuickSwitcher`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitHistoryEntry {
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default)]
    pub visited_unix: i64,
    #[serde(default = "default_visit_count")]
    pub visit_count: u32,
}

fn default_visit_count() -> u32 {
    1
}

/// Bounded local log of recently visited non-private routes (`visit_history.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitHistoryStore {
    #[serde(default)]
    pub entries: Vec<VisitHistoryEntry>,
}

impl VisitHistoryStore {
    /// Records a non-private route visit, deduplicating by URL, bumping `visit_count`,
    /// moving the entry to the front (most recent first), and capping at `MAX_VISIT_HISTORY_ENTRIES`.
    pub fn record_visit(
        &mut self,
        url: &str,
        title: &str,
        plugin_id: Option<String>,
        now_unix: i64,
    ) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        let clean_title = if title.trim().is_empty() {
            trimmed.to_string()
        } else {
            title.trim().to_string()
        };
        if let Some(pos) = self.entries.iter().position(|e| e.url.trim() == trimmed) {
            let mut existing = self.entries.remove(pos);
            existing.title = clean_title;
            if plugin_id.is_some() {
                existing.plugin_id = plugin_id;
            }
            existing.visited_unix = now_unix;
            existing.visit_count = existing.visit_count.saturating_add(1);
            self.entries.insert(0, existing);
        } else {
            self.entries.insert(
                0,
                VisitHistoryEntry {
                    url: trimmed.to_string(),
                    title: clean_title,
                    plugin_id,
                    visited_unix: now_unix,
                    visit_count: 1,
                },
            );
            if self.entries.len() > MAX_VISIT_HISTORY_ENTRIES {
                self.entries.truncate(MAX_VISIT_HISTORY_ENTRIES);
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn search(&self, query: &str) -> Vec<(&VisitHistoryEntry, i32)> {
        let mut matches: Vec<(&VisitHistoryEntry, i32)> = self
            .entries
            .iter()
            .filter_map(|h| {
                let haystack = format!("{} {}", h.title, h.url);
                score_fuzzy_match(query, &haystack).map(|score| (h, score))
            })
            .collect();
        matches.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        matches
    }
}

/// Category badge and action target for a [`QuickSwitcherItem`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuickSwitcherKind {
    OpenTab { window_id: u64, tab_id: crate::TabId },
    Bookmark,
    History,
    Archive,
    Command { command: crate::ShellCommand },
    HideToTray,
}

impl QuickSwitcherKind {
    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::OpenTab { .. } => "Tab",
            Self::Bookmark => "Bookmark",
            Self::History => "History",
            Self::Archive => "Archive",
            Self::Command { .. } | Self::HideToTray => "Command",
        }
    }

    /// Priority bonus when `query` is empty or tied.
    pub fn base_rank(&self) -> i32 {
        match self {
            Self::OpenTab { .. } => 40,
            Self::Bookmark => 30,
            Self::History => 20,
            Self::Archive => 15,
            Self::Command { .. } | Self::HideToTray => 10,
        }
    }
}

/// Single ranked result row displayed in the `QuickSwitcher` overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickSwitcherItem {
    pub kind: QuickSwitcherKind,
    pub title: String,
    pub subtitle: String,
    pub url: Option<String>,
    pub score: i32,
}

/// Single ranked full-text match row returned by `OpenTabsSearch` (`Ctrl+Alt+f`) across open tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTabSearchHit {
    pub window_id: u64,
    pub tab_id: u64,
    pub plugin_id: String,
    pub tab_title: String,
    pub item_key: u64,
    pub author: String,
    pub snippet: String,
    pub score: i32,
}

/// Builds a compact centered snippet around the first match in `text` (at most `max_chars` chars).
pub fn build_search_snippet(text: &str, match_byte_start: Option<usize>, max_chars: usize) -> String {
    let normalized: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let chars: Vec<char> = normalized.chars().collect();
    if chars.len() <= max_chars {
        return normalized;
    }
    let approx_char = match_byte_start
        .map(|b| {
            let mut end = b.min(text.len());
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            text[..end].chars().count()
        })
        .unwrap_or(0)
        .min(chars.len());
    let half = max_chars / 2;
    let start = approx_char.saturating_sub(half).min(chars.len().saturating_sub(max_chars));
    let end = (start + max_chars).min(chars.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}

/// Computes a lightweight case-insensitive fuzzy/substring match score for `query` against `haystack`.
///
/// - Empty `query` returns `Some(0)`.
/// - Multi-token queries require every whitespace-separated token to match (substring or ordered
///   character subsequence), rewarding exact prefix matches and contiguous substring matches.
pub fn score_fuzzy_match(query: &str, haystack: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let h = haystack.to_ascii_lowercase();
    let mut total = 0i32;
    for token in q.split_whitespace() {
        if let Some(pos) = h.find(token) {
            // Contiguous substring match: higher score for earlier / word-boundary matches.
            let boundary_bonus = if pos == 0
                || h.as_bytes()
                    .get(pos.saturating_sub(1))
                    .is_some_and(|b| !b.is_ascii_alphanumeric())
            {
                25
            } else {
                0
            };
            total += 100 + boundary_bonus - (pos.min(60) as i32);
        } else {
            // Ordered character subsequence fallback.
            let mut h_chars = h.chars();
            let mut matched = 0i32;
            for tc in token.chars() {
                if h_chars.by_ref().any(|hc| hc == tc) {
                    matched += 1;
                } else {
                    return None;
                }
            }
            total += 20 + matched * 2;
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bookmark_store_toggle_dedup_and_remove() {
        let mut store = BookmarkStore::default();
        assert!(store.toggle(
            "https://boards.4chan.org/g/".to_string(),
            "/g/ Technology".to_string(),
            Some("chan".to_string()),
            100,
        ));
        assert!(store.contains_url("https://boards.4chan.org/g/"));
        assert_eq!(store.entries.len(), 1);

        // Toggle off removes cleanly.
        assert!(!store.toggle(
            "https://boards.4chan.org/g/".to_string(),
            "/g/ Technology".to_string(),
            Some("chan".to_string()),
            200,
        ));
        assert!(!store.contains_url("https://boards.4chan.org/g/"));
        assert!(store.entries.is_empty());
    }

    #[test]
    fn test_visit_history_dedup_recency_and_cap() {
        let mut hist = VisitHistoryStore::default();
        hist.record_visit("note:a", "A", Some("notes".to_string()), 10);
        hist.record_visit("note:b", "B", Some("notes".to_string()), 20);
        hist.record_visit("note:a", "A Updated", Some("notes".to_string()), 30);
        assert_eq!(hist.entries.len(), 2);
        assert_eq!(hist.entries[0].url, "note:a");
        assert_eq!(hist.entries[0].title, "A Updated");
        assert_eq!(hist.entries[0].visit_count, 2);

        for i in 0..(MAX_VISIT_HISTORY_ENTRIES + 25) {
            hist.record_visit(&format!("note:item-{i}"), "Item", None, 100 + i as i64);
        }
        assert_eq!(hist.entries.len(), MAX_VISIT_HISTORY_ENTRIES);
    }

    #[test]
    fn test_score_fuzzy_match_ranks_prefix_above_subsequence_and_rejects_mismatch() {
        let prefix = score_fuzzy_match("rust", "Rust Systems Thread").expect("prefix");
        let subseq = score_fuzzy_match("rst", "Rust Systems Thread").expect("subseq");
        assert!(prefix > subseq);
        assert!(score_fuzzy_match("wayland gpu", "Wayland GPU Research").is_some());
        assert!(score_fuzzy_match("zzz", "Rust Systems Thread").is_none());
    }

    #[test]
    fn test_build_search_snippet_handles_non_char_boundary_utf8_indices_safely() {
        let text = "日本語のテスト文字列と絵文字🎉を含んだとても長いコメント本文です。".repeat(3);
        // Byte index 1 is strictly inside the 3-byte '日' character; must never panic.
        let snippet = build_search_snippet(&text, Some(1), 24);
        assert!(!snippet.is_empty());
        // Byte index inside a 4-byte emoji mid-string must also floor safely.
        let emoji_pos = text.find('🎉').expect("emoji");
        let snippet2 = build_search_snippet(&text, Some(emoji_pos + 2), 24);
        assert!(snippet2.contains('🎉') || !snippet2.is_empty());
    }
}
