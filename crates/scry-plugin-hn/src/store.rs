//! Two-tier SQLite [`HnStore`] (`RollingCache` + eviction-exempt `ThreadArchive`) stored in
//! `hn_store.sqlite`, backed by [`scry_plugin_sdk::DocumentStore`].

use std::path::{Path, PathBuf};

use scry_core::ArchiveSettings;
use scry_plugin_sdk::{AgentArchiveEntry, AgentSearchHit, DocumentStore, DocumentWrite};
use serde::{Deserialize, Serialize};

use crate::model::comment::HnCommentTree;
use crate::model::html::hn_html_to_plain_text;
use crate::model::story::HnListingPage;

#[derive(Debug, Clone)]
pub struct CachedListingRecord {
    pub page: HnListingPage,
    pub cached_at_unix: i64,
}

#[derive(Debug, Clone)]
pub struct CachedThreadRecord {
    pub tree: HnCommentTree,
    pub archived: bool,
    pub cached_at_unix: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HnStoreStats {
    pub rolling_listings: usize,
    pub rolling_threads: usize,
    pub archived_threads: usize,
    pub rolling_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct HnThreadExtraMeta {
    story_id: u64,
    domain: String,
    created_utc: i64,
    comment_count: usize,
}

/// Isolated SQLite persistence layer (`hn_store.sqlite`) for `HnPlugin`.
#[derive(Debug, Clone)]
pub struct HnStore {
    root_dir: PathBuf,
    docs: DocumentStore,
}

impl HnStore {
    pub fn new(root_dir: PathBuf) -> Self {
        let db_path = root_dir.join("hn_store.sqlite");
        Self {
            root_dir,
            docs: DocumentStore::new(db_path),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn db_path(&self) -> &Path {
        self.docs.db_path()
    }

    /// Canonical `RelativeToArchive` screenshots directory for an HN thread (`threads/<id>/screenshots`).
    pub fn thread_screenshots_dir(&self, story_id: u64) -> PathBuf {
        self.root_dir
            .join("threads")
            .join(story_id.to_string())
            .join("screenshots")
    }

    /// Loads a cached listing page from `RollingCache`.
    pub fn load_listing(&self, cache_key: &str) -> Option<CachedListingRecord> {
        let (json, cached_at_unix) = self.docs.load_listing(cache_key).ok()??;
        let page: HnListingPage = serde_json::from_str(&json).ok()?;
        Some(CachedListingRecord {
            page,
            cached_at_unix,
        })
    }

    /// Saves a listing page into `RollingCache` and prunes according to `archive_settings`.
    pub fn save_listing(
        &self,
        cache_key: &str,
        page: &HnListingPage,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        let json = serde_json::to_string(page).map_err(|e| format!("serialize hn listing: {e}"))?;
        self.docs.save_listing(cache_key, &json, archive_settings)
    }

    /// Loads a cached or archived comment thread by `story_id`.
    pub fn load_thread(&self, story_id: u64) -> Option<CachedThreadRecord> {
        let rec = self.docs.load_document(&story_id.to_string()).ok()??;
        let tree: HnCommentTree = serde_json::from_str(&rec.payload_json).ok()?;
        Some(CachedThreadRecord {
            tree,
            archived: rec.archived,
            cached_at_unix: rec.cached_at_unix,
        })
    }

    /// Saves a thread into `RollingCache` (or promotes directly to `ThreadArchive` if
    /// `explicit_archive` is true or `RetentionPolicy::ArchiveEverything` is active).
    pub fn save_thread(
        &self,
        tree: &HnCommentTree,
        explicit_archive: bool,
        archive_settings: &ArchiveSettings,
    ) -> Result<bool, String> {
        let json = serde_json::to_string(tree).map_err(|e| format!("serialize hn thread: {e}"))?;
        let searchable = build_searchable_text(tree);
        let domain = tree.story.effective_domain().unwrap_or_default();
        let comment_count = tree.total_comment_count();
        let extra = serde_json::to_string(&HnThreadExtraMeta {
            story_id: tree.story.id,
            domain,
            created_utc: tree.story.created_utc as i64,
            comment_count,
        })
        .unwrap_or_else(|_| "{}".to_string());
        let doc_key = tree.story.id.to_string();
        let url = tree.story.discussion_url();
        self.docs.save_document(
            DocumentWrite {
                doc_key: &doc_key,
                title: &tree.story.title,
                author: &tree.story.author,
                url: &url,
                item_count: comment_count,
                searchable_text: &searchable,
                payload_json: &json,
                extra_meta_json: &extra,
                explicit_archive,
            },
            archive_settings,
        )
    }

    /// Toggles the eviction-exempt `archived` flag for an existing thread.
    pub fn set_thread_archived(&self, story_id: u64, archived: bool) -> Result<(), String> {
        let _ = self
            .docs
            .set_document_archived(&story_id.to_string(), archived)?;
        Ok(())
    }

    /// Removes a thread from SQLite.
    pub fn delete_thread(&self, story_id: u64) -> Result<bool, String> {
        self.docs.delete_document(&story_id.to_string())
    }

    /// Clears all non-archived `RollingCache` entries while keeping `ThreadArchive` untouched.
    pub fn clear_rolling_cache(&self) -> Result<(), String> {
        let _ = self.docs.clear_rolling_cache()?;
        Ok(())
    }

    /// Returns counts and estimated rolling-cache byte size for Settings UI.
    pub fn stats(&self) -> HnStoreStats {
        let s = self.docs.stats();
        HnStoreStats {
            rolling_listings: s.rolling_listings,
            rolling_threads: s.rolling_documents,
            archived_threads: s.archived_documents,
            rolling_bytes: s.rolling_bytes,
        }
    }

    /// Lists archived HN threads for `ArchiveExplorer` and `AgentBridge`.
    pub fn list_archived_threads(
        &self,
        query: Option<&str>,
        max_rows: usize,
        offset: usize,
    ) -> Vec<AgentArchiveEntry> {
        let rows = self
            .docs
            .list_archived_documents_filtered(query, max_rows, offset)
            .unwrap_or_default();
        rows.into_iter()
            .map(|r| {
                let meta: HnThreadExtraMeta =
                    serde_json::from_str(&r.extra_meta_json).unwrap_or_default();
                AgentArchiveEntry {
                    plugin_id: crate::core::HN_PLUGIN_ID.to_string(),
                    site: "news.ycombinator.com".to_string(),
                    container: if meta.domain.is_empty() {
                        "hn".to_string()
                    } else {
                        meta.domain
                    },
                    thread_id: r.doc_key,
                    url: r.url,
                    title: r.title,
                    author: (!r.author.is_empty()).then_some(r.author),
                    timestamp_unix: r.cached_at_unix,
                    replies_count: r.item_count as u64,
                    is_full_media_archived: false,
                    folder_path: None,
                    thumbnail_path: None,
                }
            })
            .collect()
    }

    /// Full-text searches archived HN threads for `AgentBridge` and `ArchiveExplorer`.
    pub fn search_archived_threads(&self, query: &str, limit: usize) -> Vec<AgentSearchHit> {
        if limit == 0 {
            return Vec::new();
        }
        let hits = self
            .docs
            .search_documents(query, true, limit)
            .unwrap_or_default();
        hits.into_iter()
            .map(|h| {
                let meta: HnThreadExtraMeta =
                    serde_json::from_str(&h.extra_meta_json).unwrap_or_default();
                AgentSearchHit {
                    plugin_id: crate::core::HN_PLUGIN_ID.to_string(),
                    source: "archive".to_string(),
                    url: h.url,
                    title: h.title,
                    snippet: h.snippet,
                    author: Some(h.author),
                    timestamp_unix: meta.created_utc,
                    replies_count: Some(meta.comment_count as u64),
                    is_archived: true,
                    is_full_media_archived: false,
                }
            })
            .collect()
    }

    /// Forces a rolling-cache prune according to `archive_settings`.
    pub fn prune_rolling_now(&self, archive_settings: &ArchiveSettings) {
        let _ = self.docs.prune_rolling_now(archive_settings);
    }
}

fn build_searchable_text(tree: &HnCommentTree) -> String {
    let mut parts = Vec::new();
    parts.push(tree.story.title.clone());
    if let Some(ref html) = tree.story.text_html {
        let plain = hn_html_to_plain_text(html);
        if !plain.is_empty() {
            parts.push(plain);
        }
    }
    fn collect_comments(nodes: &[crate::model::HnCommentNode], out: &mut Vec<String>) {
        for node in nodes {
            let plain = hn_html_to_plain_text(&node.comment.text_html);
            if !plain.is_empty() {
                out.push(plain);
            }
            collect_comments(&node.children, out);
        }
    }
    collect_comments(&tree.roots, &mut parts);
    parts.join("\n")
}

/// Truncates `text` cleanly to at most `max_chars` characters on a char boundary.
pub fn make_snippet(text: &str, max_chars: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let mut out: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HnComment, HnCommentNode, HnStory};
    use scry_core::RetentionPolicy;

    #[test]
    fn rolling_cache_eviction_preserves_archived_threads() {
        let sandbox = scry_core::TestSandbox::new("hn_store_eviction");
        let store = HnStore::new(sandbox.root().to_path_buf());
        let settings = ArchiveSettings {
            retention_policy: RetentionPolicy::RollingWithArchived,
            rolling_max_size_mib: 1,
            rolling_max_age_days: 7,
            archive_full_media_by_default: false,
        };

        let make_tree = |id: u64, title: &str| HnCommentTree {
            story: HnStory {
                id,
                title: title.to_string(),
                author: "pg".to_string(),
                score: 100,
                descendants: 1,
                created_utc: 1700000000,
                url: Some("https://example.com".to_string()),
                domain: Some("example.com".to_string()),
                text_html: None,
                item_type: "story".to_string(),
                dead: false,
                deleted: false,
                kids: vec![id + 1000],
            },
            roots: vec![HnCommentNode {
                comment: HnComment {
                    id: id + 1000,
                    parent_id: id,
                    author: "alice".to_string(),
                    created_utc: 1700000100,
                    text_html: "Great SQLite WAL article!".to_string(),
                    dead: false,
                    deleted: false,
                    depth: 0,
                },
                children: Vec::new(),
            }],
            fetched_at_unix: 1700000200,
            source: "algolia".to_string(),
        };

        let archived = store
            .save_thread(&make_tree(1, "Archived Story"), true, &settings)
            .expect("save archived");
        assert!(archived);
        let rolling = store
            .save_thread(&make_tree(2, "Rolling Story"), false, &settings)
            .expect("save rolling");
        assert!(!rolling);

        store.clear_rolling_cache().expect("clear rolling");
        assert!(store.load_thread(1).is_some(), "archived thread must survive");
        assert!(store.load_thread(2).is_none(), "rolling thread must be cleared");

        let hits = store.search_archived_threads("SQLite", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Archived Story");
    }
}
