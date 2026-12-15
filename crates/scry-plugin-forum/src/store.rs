//! Two-tier SQLite WAL persistence (`ForumStore` in `forum_store.sqlite`).
//!
//! - `RollingCache` rows (`forum_listings` and `forum_threads WHERE archived = 0`) obey
//!   `RetentionPolicy`, age/size pruning, and `Clear Rolling Cache`.
//! - `ThreadArchive` rows (`forum_threads WHERE archived = 1`) are eviction-exempt and exposed in
//!   `ArchiveExplorer` (`scry://archive`) and `AgentBridge`.
//! - `PrivateTab`s MUST never read from or write to `forum_store.sqlite`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use scry_core::{ArchiveSettings, RetentionPolicy};
use scry_runtime::rolling_cache::{RollingPruneItem, RollingPruneThrottle, plan_rolling_evictions};

use crate::engine::now_unix;
use crate::model::forum::{ForumListingPage, ForumSiteIndexPage, ForumThreadState};

#[derive(Debug, Clone, Default)]
pub struct ForumStoreStats {
    pub rolling_listings: u64,
    pub rolling_threads: u64,
    pub archived_threads: u64,
    pub db_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ForumArchivedThreadSummary {
    pub site_id: String,
    pub thread_id: u64,
    pub subforum_id: u64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub loaded_pages: u32,
    pub total_pages: u32,
    pub post_count: usize,
    pub archived_at_unix: u64,
}

#[derive(Debug, Clone)]
pub struct ForumSearchHit {
    pub site_id: String,
    pub thread_id: u64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub snippet: String,
    pub archived: bool,
}

#[derive(Debug, Clone)]
pub struct ForumStore {
    db_path: PathBuf,
    prune_throttle: Arc<RollingPruneThrottle>,
}

impl ForumStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            db_path: data_dir.join("forum_store.sqlite"),
            prune_throttle: Arc::new(RollingPruneThrottle::default()),
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn open_conn(&self) -> Result<Connection, String> {
        let conn = scry_runtime::open_sqlite_rw(&self.db_path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS forum_listings (
                cache_key TEXT PRIMARY KEY,
                site_id TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                cached_at_unix INTEGER NOT NULL,
                last_accessed_unix INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS forum_threads (
                site_id TEXT NOT NULL,
                thread_id INTEGER NOT NULL,
                subforum_id INTEGER NOT NULL DEFAULT 0,
                title TEXT NOT NULL,
                author TEXT NOT NULL,
                url TEXT NOT NULL,
                loaded_pages INTEGER NOT NULL DEFAULT 1,
                total_pages INTEGER NOT NULL DEFAULT 1,
                post_count INTEGER NOT NULL DEFAULT 0,
                searchable_text TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0,
                cached_at_unix INTEGER NOT NULL,
                last_accessed_unix INTEGER NOT NULL,
                PRIMARY KEY (site_id, thread_id)
            );
            CREATE INDEX IF NOT EXISTS idx_forum_threads_archived
                ON forum_threads(archived, last_accessed_unix DESC);",
        )
        .map_err(|e| format!("ForumStore schema init failed: {e}"))?;
        Ok(conn)
    }

    pub fn save_site_index(
        &self,
        site_id: &str,
        page: &ForumSiteIndexPage,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        if archive_settings.retention_policy == RetentionPolicy::ArchivedOnly {
            return Ok(());
        }
        let conn = self.open_conn()?;
        let now = now_unix() as i64;
        let json = serde_json::to_string(page).map_err(|e| format!("Serialize site index: {e}"))?;
        let key = format!("index:{site_id}");
        conn.execute(
            "INSERT INTO forum_listings (cache_key, site_id, payload_json, cached_at_unix, last_accessed_unix)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(cache_key) DO UPDATE SET
               payload_json = excluded.payload_json,
               cached_at_unix = excluded.cached_at_unix,
               last_accessed_unix = excluded.last_accessed_unix",
            params![key, site_id, json, now],
        )
        .map_err(|e| format!("Save site index: {e}"))?;
        self.maybe_prune_rolling(&conn, archive_settings);
        Ok(())
    }

    pub fn load_site_index(&self, site_id: &str) -> Result<Option<ForumSiteIndexPage>, String> {
        if !self.db_path.exists() {
            return Ok(None);
        }
        let conn = self.open_conn()?;
        let key = format!("index:{site_id}");
        let raw: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM forum_listings WHERE cache_key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Load site index: {e}"))?;
        match raw {
            Some(s) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|e| format!("Decode site index: {e}")),
            None => Ok(None),
        }
    }

    pub fn save_listing(
        &self,
        cache_key: &str,
        site_id: &str,
        page: &ForumListingPage,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        if archive_settings.retention_policy == RetentionPolicy::ArchivedOnly {
            return Ok(());
        }
        let conn = self.open_conn()?;
        let now = now_unix() as i64;
        let json = serde_json::to_string(page).map_err(|e| format!("Serialize listing: {e}"))?;
        conn.execute(
            "INSERT INTO forum_listings (cache_key, site_id, payload_json, cached_at_unix, last_accessed_unix)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(cache_key) DO UPDATE SET
               payload_json = excluded.payload_json,
               cached_at_unix = excluded.cached_at_unix,
               last_accessed_unix = excluded.last_accessed_unix",
            params![cache_key, site_id, json, now],
        )
        .map_err(|e| format!("Save listing: {e}"))?;
        self.maybe_prune_rolling(&conn, archive_settings);
        Ok(())
    }

    pub fn load_listing(&self, cache_key: &str) -> Result<Option<ForumListingPage>, String> {
        if !self.db_path.exists() {
            return Ok(None);
        }
        let conn = self.open_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM forum_listings WHERE cache_key = ?1",
                params![cache_key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Load listing: {e}"))?;
        match raw {
            Some(s) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|e| format!("Decode listing: {e}")),
            None => Ok(None),
        }
    }

    pub fn save_thread(
        &self,
        state: &ForumThreadState,
        canonical_url: &str,
        explicit_archive: bool,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        let should_archive =
            explicit_archive || archive_settings.retention_policy == RetentionPolicy::ArchiveEverything;
        if !should_archive && archive_settings.retention_policy == RetentionPolicy::ArchivedOnly {
            // Still update if this thread is already explicitly archived
            if !self.is_thread_archived(&state.site_id, state.thread_id)? {
                return Ok(());
            }
        }
        let conn = self.open_conn()?;
        let now = now_unix() as i64;
        let json = serde_json::to_string(state).map_err(|e| format!("Serialize thread: {e}"))?;
        let searchable = state.searchable_text();
        let archived_flag: i64 = if should_archive { 1 } else { 0 };
        conn.execute(
            "INSERT INTO forum_threads (
                site_id, thread_id, subforum_id, title, author, url,
                loaded_pages, total_pages, post_count, searchable_text,
                payload_json, archived, cached_at_unix, last_accessed_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)
             ON CONFLICT(site_id, thread_id) DO UPDATE SET
                subforum_id = excluded.subforum_id,
                title = excluded.title,
                author = excluded.author,
                url = excluded.url,
                loaded_pages = excluded.loaded_pages,
                total_pages = excluded.total_pages,
                post_count = excluded.post_count,
                searchable_text = excluded.searchable_text,
                payload_json = excluded.payload_json,
                archived = MAX(forum_threads.archived, excluded.archived),
                cached_at_unix = excluded.cached_at_unix,
                last_accessed_unix = excluded.last_accessed_unix",
            params![
                state.site_id,
                state.thread_id as i64,
                state.subforum_id.unwrap_or(0) as i64,
                state.title,
                state.first_author(),
                canonical_url,
                state.pages.len() as i64,
                state.total_pages as i64,
                state.post_count() as i64,
                searchable,
                json,
                archived_flag,
                now,
            ],
        )
        .map_err(|e| format!("Save thread: {e}"))?;
        self.maybe_prune_rolling(&conn, archive_settings);
        Ok(())
    }

    pub fn load_thread(
        &self,
        site_id: &str,
        thread_id: u64,
    ) -> Result<Option<(ForumThreadState, bool)>, String> {
        if !self.db_path.exists() {
            return Ok(None);
        }
        let conn = self.open_conn()?;
        let row: Option<(String, i64)> = conn
            .query_row(
                "SELECT payload_json, archived FROM forum_threads WHERE site_id = ?1 AND thread_id = ?2",
                params![site_id, thread_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("Load thread: {e}"))?;
        match row {
            Some((json, archived)) => {
                let state: ForumThreadState =
                    serde_json::from_str(&json).map_err(|e| format!("Decode thread: {e}"))?;
                let _ = conn.execute(
                    "UPDATE forum_threads SET last_accessed_unix = ?1 WHERE site_id = ?2 AND thread_id = ?3",
                    params![now_unix() as i64, site_id, thread_id as i64],
                );
                Ok(Some((state, archived != 0)))
            }
            None => Ok(None),
        }
    }

    pub fn is_thread_archived(&self, site_id: &str, thread_id: u64) -> Result<bool, String> {
        if !self.db_path.exists() {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let val: Option<i64> = conn
            .query_row(
                "SELECT archived FROM forum_threads WHERE site_id = ?1 AND thread_id = ?2",
                params![site_id, thread_id as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Check archived: {e}"))?;
        Ok(val.is_some_and(|v| v != 0))
    }

    pub fn set_thread_archived(
        &self,
        site_id: &str,
        thread_id: u64,
        archived: bool,
    ) -> Result<bool, String> {
        if !self.db_path.exists() {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let changed = conn
            .execute(
                "UPDATE forum_threads SET archived = ?1 WHERE site_id = ?2 AND thread_id = ?3",
                params![if archived { 1 } else { 0 }, site_id, thread_id as i64],
            )
            .map_err(|e| format!("Update archived flag: {e}"))?;
        Ok(changed > 0)
    }

    pub fn delete_archived_thread(&self, site_id: &str, thread_id: u64) -> Result<bool, String> {
        if !self.db_path.exists() {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let changed = conn
            .execute(
                "DELETE FROM forum_threads WHERE site_id = ?1 AND thread_id = ?2",
                params![site_id, thread_id as i64],
            )
            .map_err(|e| format!("Delete archived thread: {e}"))?;
        Ok(changed > 0)
    }

    pub fn list_archived_threads(
        &self,
        limit: usize,
    ) -> Result<Vec<ForumArchivedThreadSummary>, String> {
        if !self.db_path.exists() {
            return Ok(Vec::new());
        }
        let conn = self.open_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT site_id, thread_id, subforum_id, title, author, url,
                        loaded_pages, total_pages, post_count, cached_at_unix
                 FROM forum_threads
                 WHERE archived = 1
                 ORDER BY cached_at_unix DESC
                 LIMIT ?1",
            )
            .map_err(|e| format!("Prepare list archived: {e}"))?;
        let rows = stmt
            .query_map(params![limit.max(1) as i64], |r| {
                Ok(ForumArchivedThreadSummary {
                    site_id: r.get(0)?,
                    thread_id: r.get::<_, i64>(1)?.max(0) as u64,
                    subforum_id: r.get::<_, i64>(2)?.max(0) as u64,
                    title: r.get(3)?,
                    author: r.get(4)?,
                    url: r.get(5)?,
                    loaded_pages: r.get::<_, i64>(6)?.max(1) as u32,
                    total_pages: r.get::<_, i64>(7)?.max(1) as u32,
                    post_count: r.get::<_, i64>(8)?.max(0) as usize,
                    archived_at_unix: r.get::<_, i64>(9)?.max(0) as u64,
                })
            })
            .map_err(|e| format!("Query archived: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Read archived row: {e}"))?);
        }
        Ok(out)
    }

    pub fn search_threads(
        &self,
        query: &str,
        archived_only: bool,
        limit: usize,
    ) -> Result<Vec<ForumSearchHit>, String> {
        if !self.db_path.exists() {
            return Ok(Vec::new());
        }
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.open_conn()?;
        let sql = if archived_only {
            "SELECT site_id, thread_id, title, author, url, searchable_text, archived
             FROM forum_threads
             WHERE archived = 1 AND lower(searchable_text) LIKE ?1
             ORDER BY last_accessed_unix DESC
             LIMIT ?2"
        } else {
            "SELECT site_id, thread_id, title, author, url, searchable_text, archived
             FROM forum_threads
             WHERE lower(searchable_text) LIKE ?1
             ORDER BY archived DESC, last_accessed_unix DESC
             LIMIT ?2"
        };
        let pattern = format!("%{q}%");
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| format!("Prepare search: {e}"))?;
        let rows = stmt
            .query_map(params![pattern, limit.max(1) as i64], |r| {
                let text: String = r.get(5)?;
                Ok(ForumSearchHit {
                    site_id: r.get(0)?,
                    thread_id: r.get::<_, i64>(1)?.max(0) as u64,
                    title: r.get(2)?,
                    author: r.get(3)?,
                    url: r.get(4)?,
                    snippet: make_snippet(&text, 180),
                    archived: r.get::<_, i64>(6)? != 0,
                })
            })
            .map_err(|e| format!("Run search: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Read search row: {e}"))?);
        }
        Ok(out)
    }

    pub fn clear_rolling_cache(&self) -> Result<u64, String> {
        if !self.db_path.exists() {
            return Ok(0);
        }
        let conn = self.open_conn()?;
        let l = conn
            .execute("DELETE FROM forum_listings", [])
            .map_err(|e| format!("Clear listings: {e}"))? as u64;
        let t = conn
            .execute("DELETE FROM forum_threads WHERE archived = 0", [])
            .map_err(|e| format!("Clear rolling threads: {e}"))? as u64;
        Ok(l + t)
    }

    pub fn stats(&self) -> ForumStoreStats {
        if !self.db_path.exists() {
            return ForumStoreStats::default();
        }
        let db_bytes = std::fs::metadata(&self.db_path)
            .map(|m| m.len())
            .unwrap_or(0);
        let Ok(conn) = self.open_conn() else {
            return ForumStoreStats {
                db_bytes,
                ..Default::default()
            };
        };
        let rolling_listings: u64 = conn
            .query_row("SELECT COUNT(*) FROM forum_listings", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as u64;
        let rolling_threads: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM forum_threads WHERE archived = 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        let archived_threads: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM forum_threads WHERE archived = 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        ForumStoreStats {
            rolling_listings,
            rolling_threads,
            archived_threads,
            db_bytes,
        }
    }

    fn maybe_prune_rolling(&self, conn: &Connection, settings: &ArchiveSettings) {
        let now = now_unix() as i64;
        if !self.prune_throttle.should_run_default(now) {
            return;
        }
        let mut keys: Vec<(String, i64)> = Vec::new();
        let mut entries: Vec<RollingPruneItem> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT site_id, thread_id, LENGTH(payload_json), last_accessed_unix
             FROM forum_threads WHERE archived = 0",
        ) && let Ok(rows) = stmt.query_map([], |r| {
            let sid: String = r.get(0)?;
            let tid: i64 = r.get(1)?;
            let sz: i64 = r.get(2)?;
            let ts: i64 = r.get(3)?;
            Ok((sid, tid, sz.max(0) as u64, ts))
        }) {
            for (sid, tid, byte_len, cached_at_unix) in rows.flatten() {
                let key_str = format!("{sid}::{tid}");
                keys.push((sid, tid));
                entries.push(RollingPruneItem {
                    key: key_str,
                    cached_at_unix,
                    byte_len,
                });
            }
        }
        let max_age_days = settings.rolling_max_age_days;
        let max_size_bytes = u64::from(settings.rolling_max_size_mib).saturating_mul(1024 * 1024);
        let evict_indices = plan_rolling_evictions(&entries, max_age_days, max_size_bytes, now);
        for idx in evict_indices {
            if let Some((sid, tid)) = keys.get(idx) {
                let _ = conn.execute(
                    "DELETE FROM forum_threads WHERE site_id = ?1 AND thread_id = ?2 AND archived = 0",
                    params![sid, tid],
                );
            }
        }
        // Also prune expired rolling forum_listings by age
        if max_age_days > 0 {
            let cutoff = now.saturating_sub(i64::from(max_age_days).saturating_mul(86_400));
            let _ = conn.execute(
                "DELETE FROM forum_listings WHERE last_accessed_unix < ?1",
                params![cutoff],
            );
        }
    }
}

pub fn make_snippet(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}
