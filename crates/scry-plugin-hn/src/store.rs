//! Two-tier SQLite [`HnStore`] (`RollingCache` + eviction-exempt `ThreadArchive`) stored in
//! `hn_store.sqlite` using [`scry_runtime::open_sqlite_rw`] and [`scry_core::ArchiveSettings`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::params;
use scry_core::{ArchiveSettings, RetentionPolicy};
use scry_runtime::rolling_cache::{RollingPruneItem, RollingPruneThrottle, plan_rolling_evictions};
use scry_runtime::{AgentArchiveEntry, AgentSearchHit, open_sqlite_rw};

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

enum PruneCandidate {
    Thread(u64),
    Listing(String),
}

/// Isolated SQLite persistence layer (`hn_store.sqlite`) for `HnPlugin`.
#[derive(Debug, Clone)]
pub struct HnStore {
    root_dir: PathBuf,
    db_path: PathBuf,
    prune_throttle: Arc<RollingPruneThrottle>,
}

impl HnStore {
    pub fn new(root_dir: PathBuf) -> Self {
        let db_path = root_dir.join("hn_store.sqlite");
        Self {
            root_dir,
            db_path,
            prune_throttle: Arc::new(RollingPruneThrottle::new()),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Canonical `RelativeToArchive` screenshots directory for an HN thread (`threads/<id>/screenshots`).
    pub fn thread_screenshots_dir(&self, story_id: u64) -> PathBuf {
        self.root_dir
            .join("threads")
            .join(story_id.to_string())
            .join("screenshots")
    }

    fn open_conn(&self) -> Result<rusqlite::Connection, String> {
        let conn = open_sqlite_rw(&self.db_path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS hn_listings (
                cache_key TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                cached_at_unix INTEGER NOT NULL,
                last_accessed_unix INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS hn_threads (
                story_id INTEGER PRIMARY KEY,
                title TEXT NOT NULL,
                author TEXT NOT NULL,
                domain TEXT NOT NULL,
                url TEXT NOT NULL,
                created_utc INTEGER NOT NULL,
                comment_count INTEGER NOT NULL,
                searchable_text TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0,
                cached_at_unix INTEGER NOT NULL,
                last_accessed_unix INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_hn_threads_archived_accessed
                ON hn_threads (archived, last_accessed_unix DESC);",
        )
        .map_err(|e| format!("init hn_store.sqlite schema: {e}"))?;
        Ok(conn)
    }

    /// Loads a cached listing page from `RollingCache`.
    pub fn load_listing(&self, cache_key: &str) -> Option<CachedListingRecord> {
        if !self.db_path.is_file() {
            return None;
        }
        let conn = self.open_conn().ok()?;
        let row: Option<(String, i64)> = conn
            .query_row(
                "SELECT payload_json, cached_at_unix FROM hn_listings WHERE cache_key = ?1",
                params![cache_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let (json, cached_at_unix) = row?;
        let page: HnListingPage = serde_json::from_str(&json).ok()?;
        let now = now_unix_i64();
        let _ = conn.execute(
            "UPDATE hn_listings SET last_accessed_unix = ?1 WHERE cache_key = ?2",
            params![now, cache_key],
        );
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
        if matches!(
            archive_settings.retention_policy,
            RetentionPolicy::ArchivedOnly
        ) {
            return Ok(());
        }
        let conn = self.open_conn()?;
        let json = serde_json::to_string(page).map_err(|e| format!("serialize hn listing: {e}"))?;
        let now = now_unix_i64();
        conn.execute(
            "INSERT INTO hn_listings (cache_key, payload_json, cached_at_unix, last_accessed_unix)
             VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET
               payload_json = excluded.payload_json,
               cached_at_unix = excluded.cached_at_unix,
               last_accessed_unix = excluded.last_accessed_unix",
            params![cache_key, json, now],
        )
        .map_err(|e| format!("save hn listing: {e}"))?;
        self.maybe_prune_rolling(&conn, archive_settings, false);
        Ok(())
    }

    /// Loads a cached or archived comment thread by `story_id`.
    pub fn load_thread(&self, story_id: u64) -> Option<CachedThreadRecord> {
        if !self.db_path.is_file() {
            return None;
        }
        let conn = self.open_conn().ok()?;
        let row: Option<(String, i64, i64)> = conn
            .query_row(
                "SELECT payload_json, archived, cached_at_unix FROM hn_threads WHERE story_id = ?1",
                params![story_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        let (json, archived, cached_at_unix) = row?;
        let tree: HnCommentTree = serde_json::from_str(&json).ok()?;
        let now = now_unix_i64();
        let _ = conn.execute(
            "UPDATE hn_threads SET last_accessed_unix = ?1 WHERE story_id = ?2",
            params![now, story_id as i64],
        );
        Some(CachedThreadRecord {
            tree,
            archived: archived != 0,
            cached_at_unix,
        })
    }

    /// Saves a thread into `RollingCache` (or promotes directly to `ThreadArchive` if
    /// `explicit_archive` is true or `RetentionPolicy::ArchiveAllVisited` is active).
    pub fn save_thread(
        &self,
        tree: &HnCommentTree,
        explicit_archive: bool,
        archive_settings: &ArchiveSettings,
    ) -> Result<bool, String> {
        if matches!(
            archive_settings.retention_policy,
            RetentionPolicy::ArchivedOnly
        ) && !explicit_archive
            && !self.db_path.is_file()
        {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let existing_archived: bool = conn
            .query_row(
                "SELECT archived FROM hn_threads WHERE story_id = ?1",
                params![tree.story.id as i64],
                |r| Ok(r.get::<_, i64>(0)? != 0),
            )
            .unwrap_or(false);
        let auto_archive = matches!(
            archive_settings.retention_policy,
            RetentionPolicy::ArchiveEverything
        );
        let archived = existing_archived || explicit_archive || auto_archive;
        if matches!(
            archive_settings.retention_policy,
            RetentionPolicy::ArchivedOnly
        ) && !archived
        {
            return Ok(false);
        }
        let json = serde_json::to_string(tree).map_err(|e| format!("serialize hn thread: {e}"))?;
        let searchable = build_searchable_text(tree);
        let domain = tree.story.effective_domain().unwrap_or_default();
        let now = now_unix_i64();
        let comment_count = tree.total_comment_count() as i64;
        conn.execute(
            "INSERT INTO hn_threads (
                story_id, title, author, domain, url, created_utc, comment_count,
                searchable_text, payload_json, archived, cached_at_unix, last_accessed_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
             ON CONFLICT(story_id) DO UPDATE SET
                title = excluded.title,
                author = excluded.author,
                domain = excluded.domain,
                url = excluded.url,
                created_utc = excluded.created_utc,
                comment_count = excluded.comment_count,
                searchable_text = excluded.searchable_text,
                payload_json = excluded.payload_json,
                archived = excluded.archived,
                cached_at_unix = excluded.cached_at_unix,
                last_accessed_unix = excluded.last_accessed_unix",
            params![
                tree.story.id as i64,
                tree.story.title,
                tree.story.author,
                domain,
                tree.story.discussion_url(),
                tree.story.created_utc as i64,
                comment_count,
                searchable,
                json,
                if archived { 1i64 } else { 0i64 },
                now,
            ],
        )
        .map_err(|e| format!("save hn thread: {e}"))?;
        self.maybe_prune_rolling(&conn, archive_settings, false);
        Ok(archived)
    }

    /// Toggles the eviction-exempt `archived` flag for an existing thread.
    pub fn set_thread_archived(&self, story_id: u64, archived: bool) -> Result<(), String> {
        let conn = self.open_conn()?;
        conn.execute(
            "UPDATE hn_threads SET archived = ?1 WHERE story_id = ?2",
            params![if archived { 1i64 } else { 0i64 }, story_id as i64],
        )
        .map_err(|e| format!("update hn archived flag: {e}"))?;
        Ok(())
    }

    /// Removes a thread from `hn_threads`.
    pub fn delete_thread(&self, story_id: u64) -> Result<bool, String> {
        if !self.db_path.is_file() {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let affected = conn
            .execute(
                "DELETE FROM hn_threads WHERE story_id = ?1",
                params![story_id as i64],
            )
            .map_err(|e| format!("delete hn thread: {e}"))?;
        Ok(affected > 0)
    }

    /// Clears all non-archived `RollingCache` entries while keeping `ThreadArchive` untouched.
    pub fn clear_rolling_cache(&self) -> Result<(), String> {
        if !self.db_path.is_file() {
            return Ok(());
        }
        let conn = self.open_conn()?;
        conn.execute("DELETE FROM hn_listings", [])
            .map_err(|e| format!("clear hn_listings: {e}"))?;
        conn.execute("DELETE FROM hn_threads WHERE archived = 0", [])
            .map_err(|e| format!("clear rolling hn_threads: {e}"))?;
        Ok(())
    }

    /// Returns counts and estimated rolling-cache byte size for Settings UI.
    pub fn stats(&self) -> HnStoreStats {
        if !self.db_path.is_file() {
            return HnStoreStats::default();
        }
        let Ok(conn) = self.open_conn() else {
            return HnStoreStats::default();
        };
        let rolling_listings: i64 = conn
            .query_row("SELECT COUNT(*) FROM hn_listings", [], |r| r.get(0))
            .unwrap_or(0);
        let rolling_threads: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM hn_threads WHERE archived = 0",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let archived_threads: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM hn_threads WHERE archived = 1",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let listing_bytes: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(payload_json)), 0) FROM hn_listings",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let thread_bytes: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(payload_json)), 0) FROM hn_threads WHERE archived = 0",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        HnStoreStats {
            rolling_listings: rolling_listings.max(0) as usize,
            rolling_threads: rolling_threads.max(0) as usize,
            archived_threads: archived_threads.max(0) as usize,
            rolling_bytes: listing_bytes.max(0).saturating_add(thread_bytes.max(0)) as u64,
        }
    }

    /// Lists archived HN threads for `ArchiveExplorer` and `AgentBridge`.
    pub fn list_archived_threads(
        &self,
        query: Option<&str>,
        max_rows: usize,
        offset: usize,
    ) -> Vec<AgentArchiveEntry> {
        if !self.db_path.is_file() || max_rows == 0 {
            return Vec::new();
        }
        let Ok(conn) = self.open_conn() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let needle = query
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(|q| format!("%{}%", q.to_ascii_lowercase()));

        let sql = if needle.is_some() {
            "SELECT story_id, title, author, domain, url, comment_count, cached_at_unix, LENGTH(payload_json)
             FROM hn_threads
             WHERE archived = 1 AND (LOWER(title) LIKE ?1 OR LOWER(author) LIKE ?1 OR LOWER(domain) LIKE ?1 OR LOWER(searchable_text) LIKE ?1)
             ORDER BY cached_at_unix DESC
             LIMIT ?2 OFFSET ?3"
        } else {
            "SELECT story_id, title, author, domain, url, comment_count, cached_at_unix, LENGTH(payload_json)
             FROM hn_threads
             WHERE archived = 1
             ORDER BY cached_at_unix DESC
             LIMIT ?1 OFFSET ?2"
        };

        let Ok(mut stmt) = conn.prepare(sql) else {
            return Vec::new();
        };

        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<AgentArchiveEntry> {
            let story_id: i64 = r.get(0)?;
            let title: String = r.get(1)?;
            let author: String = r.get(2)?;
            let domain: String = r.get(3)?;
            let url: String = r.get(4)?;
            let comment_count: i64 = r.get(5)?;
            let cached_at: i64 = r.get(6)?;
            let _size_bytes: i64 = r.get(7)?;
            Ok(AgentArchiveEntry {
                plugin_id: crate::core::HN_PLUGIN_ID.to_string(),
                site: "news.ycombinator.com".to_string(),
                container: if domain.is_empty() {
                    "hn".to_string()
                } else {
                    domain
                },
                thread_id: story_id.to_string(),
                url,
                title,
                author: (!author.is_empty()).then_some(author),
                timestamp_unix: cached_at,
                replies_count: comment_count.max(0) as u64,
                is_full_media_archived: false,
                folder_path: None,
                thumbnail_path: None,
            })
        };

        let rows_res = if let Some(ref like_pat) = needle {
            stmt.query_map(params![like_pat, max_rows as i64, offset as i64], map_row)
        } else {
            stmt.query_map(params![max_rows as i64, offset as i64], map_row)
        };
        if let Ok(rows) = rows_res {
            for entry in rows.flatten() {
                out.push(entry);
            }
        }
        out
    }

    /// Full-text searches archived HN threads for `AgentBridge` and `ArchiveExplorer`.
    pub fn search_archived_threads(&self, query: &str, limit: usize) -> Vec<AgentSearchHit> {
        let trimmed = query.trim();
        if !self.db_path.is_file() || trimmed.is_empty() || limit == 0 {
            return Vec::new();
        }
        let Ok(conn) = self.open_conn() else {
            return Vec::new();
        };
        let like_pat = format!("%{}%", trimmed.to_ascii_lowercase());
        let Ok(mut stmt) = conn.prepare(
            "SELECT title, author, url, created_utc, comment_count, searchable_text
             FROM hn_threads
             WHERE archived = 1 AND (LOWER(title) LIKE ?1 OR LOWER(author) LIKE ?1 OR LOWER(searchable_text) LIKE ?1)
             ORDER BY cached_at_unix DESC
             LIMIT ?2",
        ) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Ok(rows) = stmt.query_map(params![like_pat, limit as i64], |r| {
            let title: String = r.get(0)?;
            let author: String = r.get(1)?;
            let url: String = r.get(2)?;
            let created_utc: i64 = r.get(3)?;
            let comment_count: i64 = r.get(4)?;
            let searchable: String = r.get(5)?;
            Ok(AgentSearchHit {
                plugin_id: crate::core::HN_PLUGIN_ID.to_string(),
                source: "archive".to_string(),
                url,
                title,
                snippet: make_snippet(&searchable, 240),
                author: Some(author),
                timestamp_unix: created_utc,
                replies_count: Some(comment_count.max(0) as u64),
                is_archived: true,
                is_full_media_archived: false,
            })
        }) {
            for hit in rows.flatten() {
                out.push(hit);
            }
        }
        out
    }

    /// Forces a rolling-cache prune according to `archive_settings`.
    pub fn prune_rolling_now(&self, archive_settings: &ArchiveSettings) {
        if !self.db_path.is_file() {
            return;
        }
        if let Ok(conn) = self.open_conn() {
            self.maybe_prune_rolling(&conn, archive_settings, true);
        }
    }

    fn maybe_prune_rolling(
        &self,
        conn: &rusqlite::Connection,
        archive_settings: &ArchiveSettings,
        force: bool,
    ) {
        let now_i64 = now_unix_i64();
        if !force && !self.prune_throttle.should_run_default(now_i64) {
            return;
        }
        let max_size_bytes = u64::from(archive_settings.rolling_max_size_mib)
            .saturating_mul(1024 * 1024);
        let max_age_days = archive_settings.rolling_max_age_days;

        let mut items: Vec<RollingPruneItem> = Vec::new();
        let mut candidates: Vec<PruneCandidate> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT cache_key, LENGTH(payload_json), last_accessed_unix FROM hn_listings",
        ) && let Ok(rows) = stmt.query_map([], |r| {
            let key: String = r.get(0)?;
            let len: i64 = r.get(1)?;
            let ts: i64 = r.get(2)?;
            Ok((key, len.max(0) as u64, ts))
        }) {
            for (key, len, ts) in rows.flatten() {
                items.push(RollingPruneItem {
                    key: format!("l:{key}"),
                    cached_at_unix: ts,
                    byte_len: len,
                });
                candidates.push(PruneCandidate::Listing(key));
            }
        }
        if let Ok(mut stmt) = conn.prepare(
            "SELECT story_id, LENGTH(payload_json), last_accessed_unix FROM hn_threads WHERE archived = 0",
        ) && let Ok(rows) = stmt.query_map([], |r| {
            let id: i64 = r.get(0)?;
            let len: i64 = r.get(1)?;
            let ts: i64 = r.get(2)?;
            Ok((id.max(0) as u64, len.max(0) as u64, ts))
        }) {
            for (id, len, ts) in rows.flatten() {
                items.push(RollingPruneItem {
                    key: format!("t:{id}"),
                    cached_at_unix: ts,
                    byte_len: len,
                });
                candidates.push(PruneCandidate::Thread(id));
            }
        }

        let to_evict = plan_rolling_evictions(&items, max_age_days, max_size_bytes, now_i64);
        for idx in to_evict {
            if let Some(item) = candidates.get(idx) {
                match item {
                    PruneCandidate::Listing(key) => {
                        let _ =
                            conn.execute("DELETE FROM hn_listings WHERE cache_key = ?1", params![key]);
                    }
                    PruneCandidate::Thread(id) => {
                        let _ = conn.execute(
                            "DELETE FROM hn_threads WHERE story_id = ?1 AND archived = 0",
                            params![*id as i64],
                        );
                    }
                }
            }
        }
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

fn now_unix_i64() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HnComment, HnCommentNode, HnStory};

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
