//! Two-tier SQLite [`RedditStore`] (`RollingCache` + eviction-exempt `ThreadArchive`) built on
//! [`scry_plugin_sdk::open_sqlite_rw`] and [`scry_core::ArchiveSettings`] / [`scry_core::RetentionPolicy`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::params;
use scry_core::{ArchiveSettings, RetentionPolicy};
use scry_plugin_sdk::rolling_cache::{
    RollingPruneItem, RollingPruneThrottle, plan_rolling_evictions,
};
use scry_plugin_sdk::verified_io::{verify_media_payload, write_atomic_0600};
use scry_plugin_sdk::{AgentArchiveEntry, AgentSearchHit, open_sqlite_rw};

use crate::model::comment::RedditCommentTree;
use crate::model::submission::RedditListingPage;

#[derive(Debug, Clone)]
pub struct CachedListingRecord {
    pub page: RedditListingPage,
    pub cached_at_unix: i64,
}

#[derive(Debug, Clone)]
pub struct CachedThreadRecord {
    pub tree: RedditCommentTree,
    pub archived: bool,
    pub full_media_archived: bool,
    pub cached_at_unix: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SavedThreadFlags {
    pub archived: bool,
    pub full_media_archived: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RedditStoreStats {
    pub rolling_listings: usize,
    pub rolling_threads: usize,
    pub archived_threads: usize,
    pub rolling_bytes: u64,
}

enum PruneCandidate {
    Thread(String),
    Listing(String),
    Media { url_hash: String, rel_path: String },
}

/// Isolated SQLite persistence layer for `RedditPlugin`.
#[derive(Debug, Clone)]
pub struct RedditStore {
    root_dir: PathBuf,
    db_path: PathBuf,
    media_dir: PathBuf,
    rolling_media_dir: PathBuf,
    prune_throttle: Arc<RollingPruneThrottle>,
}

impl RedditStore {
    pub fn new(root_dir: PathBuf) -> Self {
        let rolling_media_dir = root_dir.join("rolling_media");
        Self::new_with_rolling_dir(root_dir, rolling_media_dir)
    }

    pub fn new_with_rolling_dir(root_dir: PathBuf, rolling_media_dir: PathBuf) -> Self {
        let db_path = root_dir.join("reddit_store.sqlite");
        let media_dir = root_dir.join("media");
        Self {
            root_dir,
            db_path,
            media_dir,
            rolling_media_dir,
            prune_throttle: Arc::new(RollingPruneThrottle::new()),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn media_dir(&self) -> &Path {
        &self.media_dir
    }

    pub fn rolling_media_dir(&self) -> &Path {
        &self.rolling_media_dir
    }

    /// Canonical `RelativeToArchive` screenshots directory for a Reddit thread (`threads/<id>/screenshots`).
    pub fn thread_screenshots_dir(&self, submission_id: &str) -> PathBuf {
        let safe_id = scry_core::sanitize_filename_slug(submission_id);
        self.root_dir
            .join("threads")
            .join(safe_id)
            .join("screenshots")
    }

    /// Returns [`Self::thread_screenshots_dir`] if `submission_id` is permanently archived in SQLite.
    pub fn archived_thread_screenshots_dir(&self, submission_id: &str) -> Option<PathBuf> {
        let flags = self.load_thread_archive_flags(submission_id).ok().flatten()?;
        flags
            .archived
            .then(|| self.thread_screenshots_dir(submission_id))
    }

    fn resolve_media_rel_path(&self, rel_path: &str) -> PathBuf {
        if let Some(rest) = rel_path.strip_prefix("rolling/") {
            self.rolling_media_dir.join(rest)
        } else {
            self.media_dir.join(rel_path)
        }
    }

    fn url_hash_and_filename(url: &str) -> (String, String) {
        scry_plugin_sdk::HashedMediaDir::url_hash_and_filename(url)
    }

    fn open_rw(&self) -> Result<rusqlite::Connection, String> {
        let conn = open_sqlite_rw(&self.db_path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS reddit_listings (
                cache_key TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                cached_at_unix INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS reddit_threads (
                submission_id TEXT PRIMARY KEY,
                subreddit TEXT NOT NULL,
                title TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0,
                full_media_archived INTEGER NOT NULL DEFAULT 0,
                cached_at_unix INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_reddit_threads_archived_ts
                ON reddit_threads (archived, cached_at_unix DESC);
            CREATE TABLE IF NOT EXISTS reddit_media (
                url_hash TEXT PRIMARY KEY,
                submission_id TEXT,
                rel_path TEXT NOT NULL,
                byte_len INTEGER NOT NULL,
                cached_at_unix INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_reddit_media_submission
                ON reddit_media (submission_id);
            CREATE TABLE IF NOT EXISTS reddit_subreddit_info (
                subreddit_lower TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                cached_at_unix INTEGER NOT NULL
            );",
        )
        .map_err(|e| format!("Failed to initialize RedditStore schema: {e}"))?;

        Ok(conn)
    }

    fn delete_media_for_submission(&self, conn: &rusqlite::Connection, submission_id: &str) {
        let mut to_remove: Vec<(String, String)> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT url_hash, rel_path FROM reddit_media WHERE submission_id = ?1",
        ) && let Ok(rows) = stmt.query_map(params![submission_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) {
            to_remove.extend(rows.flatten());
        }
        for (url_hash, rel_path) in to_remove {
            let path = self.resolve_media_rel_path(&rel_path);
            let _ = std::fs::remove_file(&path);
            if let Err(e) = conn.execute(
                "DELETE FROM reddit_media WHERE url_hash = ?1",
                params![url_hash],
            ) {
                tracing::warn!(target: "scry::reddit", "Failed to delete reddit_media row: {e}");
            }
        }
    }

    fn prune_rolling_conn(
        &self,
        conn: &rusqlite::Connection,
        max_age_days: u32,
        max_size_bytes: u64,
        now_unix: i64,
    ) {
        if max_age_days == 0 && max_size_bytes == 0 {
            return;
        }

        let mut items: Vec<RollingPruneItem> = Vec::new();
        let mut candidates: Vec<PruneCandidate> = Vec::new();

        // 1. Eviction-eligible rolling threads (`archived = 0` only; `archived = 1` is permanently exempt).
        if let Ok(mut stmt) = conn.prepare(
            "SELECT submission_id, cached_at_unix, LENGTH(CAST(payload_json AS BLOB))
             FROM reddit_threads WHERE archived = 0",
        ) && let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?.max(0) as u64,
            ))
        }) {
            for (submission_id, cached_at_unix, byte_len) in rows.flatten() {
                items.push(RollingPruneItem {
                    key: format!("thread:{submission_id}"),
                    cached_at_unix,
                    byte_len,
                });
                candidates.push(PruneCandidate::Thread(submission_id));
            }
        }

        // 2. Eviction-eligible rolling listings.
        if let Ok(mut stmt) = conn.prepare(
            "SELECT cache_key, cached_at_unix, LENGTH(CAST(payload_json AS BLOB))
             FROM reddit_listings",
        ) && let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?.max(0) as u64,
            ))
        }) {
            for (cache_key, cached_at_unix, byte_len) in rows.flatten() {
                items.push(RollingPruneItem {
                    key: format!("listing:{cache_key}"),
                    cached_at_unix,
                    byte_len,
                });
                candidates.push(PruneCandidate::Listing(cache_key));
            }
        }

        // 3. Eviction-eligible rolling/unreferenced media (files referenced by `archived = 1`
        //    threads are excluded and NEVER deleted).
        if let Ok(mut stmt) = conn.prepare(
            "SELECT m.url_hash, m.rel_path, m.byte_len, m.cached_at_unix
             FROM reddit_media m
             LEFT JOIN reddit_threads t ON t.submission_id = m.submission_id
             WHERE t.archived IS NULL OR t.archived = 0",
        ) && let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?.max(0) as u64,
                row.get::<_, i64>(3)?,
            ))
        }) {
            for (url_hash, rel_path, byte_len, cached_at_unix) in rows.flatten() {
                items.push(RollingPruneItem {
                    key: format!("media:{url_hash}"),
                    cached_at_unix,
                    byte_len,
                });
                candidates.push(PruneCandidate::Media { url_hash, rel_path });
            }
        }

        let evicted = plan_rolling_evictions(&items, max_age_days, max_size_bytes, now_unix);
        for idx in evicted {
            let Some(candidate) = candidates.get(idx) else {
                continue;
            };
            match candidate {
                PruneCandidate::Thread(submission_id) => {
                    if let Err(e) = conn.execute(
                        "DELETE FROM reddit_threads WHERE submission_id = ?1 AND archived = 0",
                        params![submission_id],
                    ) {
                        tracing::warn!(target: "scry::reddit", "Failed to prune rolling thread: {e}");
                    } else {
                        self.delete_media_for_submission(conn, submission_id);
                    }
                }
                PruneCandidate::Listing(cache_key) => {
                    if let Err(e) = conn.execute(
                        "DELETE FROM reddit_listings WHERE cache_key = ?1",
                        params![cache_key],
                    ) {
                        tracing::warn!(target: "scry::reddit", "Failed to prune rolling listing: {e}");
                    }
                }
                PruneCandidate::Media { url_hash, rel_path } => {
                    let path = self.resolve_media_rel_path(rel_path);
                    let _ = std::fs::remove_file(&path);
                    if let Err(e) = conn.execute(
                        "DELETE FROM reddit_media WHERE url_hash = ?1",
                        params![url_hash],
                    ) {
                        tracing::warn!(target: "scry::reddit", "Failed to prune rolling media row: {e}");
                    }
                }
            }
        }
    }

    /// Prunes unarchived rolling threads, listings, and unreferenced rolling media according to
    /// `archive`'s age and size limits. Explicit calls bypass the 30-second automatic throttle.
    pub fn prune_rolling_cache(
        &self,
        archive: ArchiveSettings,
        now_unix: i64,
    ) -> Result<(), String> {
        self.prune_rolling_cache_with_budget_bytes(
            archive.rolling_max_age_days,
            archive.rolling_max_size_bytes(),
            now_unix,
        )
    }

    /// Prunes unarchived rolling threads, listings, and unreferenced rolling media using explicit
    /// `(max_age_days, max_size_bytes)` budgets (`0` = unlimited for either dimension). `archived = 1`
    /// rows and their media files are permanently exempt. Explicit calls bypass the throttle.
    pub fn prune_rolling_cache_with_budget_bytes(
        &self,
        max_age_days: u32,
        max_size_bytes: u64,
        now_unix: i64,
    ) -> Result<(), String> {
        if !self.db_path.is_file() {
            return Ok(());
        }
        let conn = self.open_rw()?;
        self.prune_rolling_conn(&conn, max_age_days, max_size_bytes, now_unix);
        Ok(())
    }

    pub fn save_listing(
        &self,
        cache_key: &str,
        page: &RedditListingPage,
        archive: ArchiveSettings,
        now_unix: i64,
    ) -> Result<(), String> {
        if archive.retention_policy == RetentionPolicy::ArchivedOnly {
            return Ok(());
        }
        let conn = self.open_rw()?;
        let json = serde_json::to_string(page)
            .map_err(|e| format!("Failed to serialize Reddit listing: {e}"))?;
        conn.execute(
            "INSERT INTO reddit_listings (cache_key, payload_json, cached_at_unix)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET
                payload_json = excluded.payload_json,
                cached_at_unix = excluded.cached_at_unix",
            params![cache_key, json, now_unix],
        )
        .map_err(|e| format!("Failed to save Reddit listing: {e}"))?;
        if self.prune_throttle.should_run_default(now_unix) {
            self.prune_rolling_conn(
                &conn,
                archive.rolling_max_age_days,
                archive.rolling_max_size_bytes(),
                now_unix,
            );
        }
        Ok(())
    }

    pub fn load_listing(&self, cache_key: &str) -> Result<Option<CachedListingRecord>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        let conn = self.open_rw()?;
        let mut stmt = conn
            .prepare("SELECT payload_json, cached_at_unix FROM reddit_listings WHERE cache_key = ?1")
            .map_err(|e| format!("Failed to prepare listing query: {e}"))?;
        let mut rows = stmt
            .query(params![cache_key])
            .map_err(|e| format!("Failed to query listing: {e}"))?;
        if let Some(row) = rows
            .next()
            .map_err(|e| format!("Failed to read listing row: {e}"))?
        {
            let json: String = row.get(0).map_err(|e| e.to_string())?;
            let cached_at_unix: i64 = row.get(1).map_err(|e| e.to_string())?;
            let page: RedditListingPage = serde_json::from_str(&json)
                .map_err(|e| format!("Corrupt cached Reddit listing: {e}"))?;
            Ok(Some(CachedListingRecord {
                page,
                cached_at_unix,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn save_thread(
        &self,
        tree: &RedditCommentTree,
        archive: ArchiveSettings,
        explicit_archive: bool,
        full_media_archived: bool,
        now_unix: i64,
    ) -> Result<SavedThreadFlags, String> {
        let should_archive =
            explicit_archive || archive.retention_policy == RetentionPolicy::ArchiveEverything;
        if archive.retention_policy == RetentionPolicy::ArchivedOnly && !should_archive {
            return Ok(SavedThreadFlags::default());
        }
        let conn = self.open_rw()?;
        let json = serde_json::to_string(tree)
            .map_err(|e| format!("Failed to serialize Reddit thread: {e}"))?;
        let arch_int: i64 = if should_archive { 1 } else { 0 };
        let full_int: i64 = if should_archive && full_media_archived {
            1
        } else {
            0
        };
        conn.execute(
            "INSERT INTO reddit_threads (submission_id, subreddit, title, payload_json, archived, full_media_archived, cached_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(submission_id) DO UPDATE SET
                subreddit = excluded.subreddit,
                title = excluded.title,
                payload_json = excluded.payload_json,
                archived = MAX(reddit_threads.archived, excluded.archived),
                full_media_archived = MAX(reddit_threads.full_media_archived, excluded.full_media_archived),
                cached_at_unix = excluded.cached_at_unix",
            params![
                tree.submission.id,
                tree.submission.subreddit,
                tree.submission.title,
                json,
                arch_int,
                full_int,
                now_unix
            ],
        )
        .map_err(|e| format!("Failed to save Reddit thread: {e}"))?;

        if self.prune_throttle.should_run_default(now_unix) {
            self.prune_rolling_conn(
                &conn,
                archive.rolling_max_age_days,
                archive.rolling_max_size_bytes(),
                now_unix,
            );
        }

        let (final_archived, final_full): (i64, i64) = conn
            .query_row(
                "SELECT archived, full_media_archived FROM reddit_threads WHERE submission_id = ?1",
                params![tree.submission.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or((arch_int, full_int));
        Ok(SavedThreadFlags {
            archived: final_archived != 0,
            full_media_archived: final_full != 0,
        })
    }

    pub fn set_thread_archived(&self, submission_id: &str, archived: bool) -> Result<(), String> {
        if !self.db_path.is_file() {
            return Ok(());
        }
        let conn = self.open_rw()?;
        if archived {
            conn.execute(
                "UPDATE reddit_threads SET archived = 1 WHERE submission_id = ?1",
                params![submission_id],
            )
            .map_err(|e| format!("Failed to update Reddit thread archive flag: {e}"))?;
        } else {
            conn.execute(
                "UPDATE reddit_threads SET archived = 0, full_media_archived = 0 WHERE submission_id = ?1",
                params![submission_id],
            )
            .map_err(|e| format!("Failed to demote Reddit thread to rolling cache: {e}"))?;
        }
        Ok(())
    }

    pub fn delete_thread(&self, submission_id: &str) -> Result<(), String> {
        if !self.db_path.is_file() {
            return Ok(());
        }
        let conn = self.open_rw()?;
        conn.execute(
            "DELETE FROM reddit_threads WHERE submission_id = ?1",
            params![submission_id],
        )
        .map_err(|e| format!("Failed to delete Reddit thread: {e}"))?;
        self.delete_media_for_submission(&conn, submission_id);
        Ok(())
    }

    /// Fast single-row indexed lookup of a thread's stored archive flags.
    pub fn load_thread_archive_flags(
        &self,
        submission_id: &str,
    ) -> Result<Option<SavedThreadFlags>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        let conn = self.open_rw()?;
        let mut stmt = conn
            .prepare(
                "SELECT archived, full_media_archived FROM reddit_threads WHERE submission_id = ?1",
            )
            .map_err(|e| format!("Failed to prepare thread flags query: {e}"))?;
        let mut rows = stmt
            .query(params![submission_id])
            .map_err(|e| format!("Failed to query thread flags: {e}"))?;
        if let Some(row) = rows
            .next()
            .map_err(|e| format!("Failed to read thread flags row: {e}"))?
        {
            let archived_i: i64 = row.get(0).map_err(|e| e.to_string())?;
            let full_media_i: i64 = row.get(1).map_err(|e| e.to_string())?;
            Ok(Some(SavedThreadFlags {
                archived: archived_i != 0,
                full_media_archived: full_media_i != 0,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn load_thread(&self, submission_id: &str) -> Result<Option<CachedThreadRecord>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        let conn = self.open_rw()?;
        let mut stmt = conn
            .prepare(
                "SELECT payload_json, archived, full_media_archived, cached_at_unix
                 FROM reddit_threads WHERE submission_id = ?1",
            )
            .map_err(|e| format!("Failed to prepare thread query: {e}"))?;
        let mut rows = stmt
            .query(params![submission_id])
            .map_err(|e| format!("Failed to query thread: {e}"))?;
        if let Some(row) = rows
            .next()
            .map_err(|e| format!("Failed to read thread row: {e}"))?
        {
            let json: String = row.get(0).map_err(|e| e.to_string())?;
            let archived_i: i64 = row.get(1).map_err(|e| e.to_string())?;
            let full_media_i: i64 = row.get(2).map_err(|e| e.to_string())?;
            let cached_at_unix: i64 = row.get(3).map_err(|e| e.to_string())?;
            let tree: RedditCommentTree = serde_json::from_str(&json)
                .map_err(|e| format!("Corrupt cached Reddit thread: {e}"))?;
            Ok(Some(CachedThreadRecord {
                tree,
                archived: archived_i != 0,
                full_media_archived: full_media_i != 0,
                cached_at_unix,
            }))
        } else {
            Ok(None)
        }
    }

    /// Loads cached [`crate::model::RedditSubredditInfo`] for `subreddit` (case-insensitive).
    pub fn load_subreddit_info(
        &self,
        subreddit: &str,
    ) -> Result<Option<crate::model::RedditSubredditInfo>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        let conn = self.open_rw()?;
        let key = subreddit.trim().to_ascii_lowercase();
        let mut stmt = conn
            .prepare("SELECT payload_json FROM reddit_subreddit_info WHERE subreddit_lower = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![key]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let json: String = row.get(0).map_err(|e| e.to_string())?;
            let info: crate::model::RedditSubredditInfo = serde_json::from_str(&json)
                .map_err(|e| format!("Corrupt cached subreddit info: {e}"))?;
            Ok(Some(info))
        } else {
            Ok(None)
        }
    }

    /// Persists [`crate::model::RedditSubredditInfo`] in SQLite (non-private tabs only).
    pub fn save_subreddit_info(
        &self,
        info: &crate::model::RedditSubredditInfo,
    ) -> Result<(), String> {
        let conn = self.open_rw()?;
        let key = info.subreddit.trim().to_ascii_lowercase();
        let json = serde_json::to_string(info).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO reddit_subreddit_info (subreddit_lower, payload_json, cached_at_unix)
             VALUES (?1, ?2, ?3)",
            params![key, json, info.fetched_at_unix],
        )
        .map_err(|e| format!("Failed to save subreddit info: {e}"))?;
        Ok(())
    }

    pub fn stats(&self) -> RedditStoreStats {
        if !self.db_path.is_file() {
            return RedditStoreStats::default();
        }
        let Ok(conn) = self.open_rw() else {
            return RedditStoreStats::default();
        };
        let rolling_listings = conn
            .query_row("SELECT COUNT(*) FROM reddit_listings", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as usize;
        let rolling_threads = conn
            .query_row(
                "SELECT COUNT(*) FROM reddit_threads WHERE archived = 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;
        let archived_threads = conn
            .query_row(
                "SELECT COUNT(*) FROM reddit_threads WHERE archived = 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;
        let rolling_thread_bytes = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(CAST(payload_json AS BLOB))), 0) FROM reddit_threads WHERE archived = 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        let rolling_listing_bytes = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(CAST(payload_json AS BLOB))), 0) FROM reddit_listings",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        let rolling_media_bytes = conn
            .query_row(
                "SELECT COALESCE(SUM(m.byte_len), 0)
                 FROM reddit_media m
                 LEFT JOIN reddit_threads t ON t.submission_id = m.submission_id
                 WHERE t.archived IS NULL OR t.archived = 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        RedditStoreStats {
            rolling_listings,
            rolling_threads,
            archived_threads,
            rolling_bytes: rolling_thread_bytes
                .saturating_add(rolling_listing_bytes)
                .saturating_add(rolling_media_bytes),
        }
    }

    fn probe_hashed_media_path(dir: &Path, url: &str) -> PathBuf {
        let (url_hash, fallback_filename) = Self::url_hash_and_filename(url);
        for ext in ["webp", "jpg", "jpeg", "png", "gif", "mp4"] {
            let candidate = dir.join(format!("{url_hash}.{ext}"));
            if candidate.is_file() {
                return candidate;
            }
        }
        dir.join(fallback_filename)
    }

    /// Computes the local path for an archived media URL inside `media_dir`, preferring an existing
    /// sniffed-extension file (`{hash}.{webp,jpg,...}`) before falling back to the URL-derived name.
    pub fn media_path_for_url(&self, url: &str) -> PathBuf {
        Self::probe_hashed_media_path(&self.media_dir, url)
    }

    /// Computes the local path for an unarchived rolling media URL inside `rolling_media_dir`,
    /// preferring an existing sniffed-extension file before falling back to the URL-derived name.
    pub fn rolling_media_path_for_url(&self, url: &str) -> PathBuf {
        Self::probe_hashed_media_path(&self.rolling_media_dir, url)
    }

    /// Returns `true` if verified media bytes for `url` are already persisted on disk.
    pub fn has_persisted_media(&self, url: &str) -> bool {
        self.media_path_for_url(url).is_file()
    }

    /// Saves verified image bytes to the permanent archive media directory with `0600`
    /// permissions using the magic-byte-sniffed extension (e.g. `.webp` for Reddit `?auto=webp`),
    /// and tracks them in `reddit_media` (protected while `submission_id` is `archived = 1`).
    pub fn persist_verified_image_for_submission(
        &self,
        submission_id: Option<&str>,
        url: &str,
        bytes: &[u8],
        now_unix: i64,
    ) -> Result<PathBuf, String> {
        let fmt = verify_media_payload(bytes, None)?;
        let (url_hash, _) = Self::url_hash_and_filename(url);
        let filename = format!("{url_hash}{}", fmt.dot_extension());
        let path = self.media_dir.join(&filename);
        write_atomic_0600(&path, bytes).map_err(|e| e.to_string())?;
        let conn = self.open_rw()?;
        conn.execute(
            "INSERT INTO reddit_media (url_hash, submission_id, rel_path, byte_len, cached_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(url_hash) DO UPDATE SET
                submission_id = COALESCE(excluded.submission_id, reddit_media.submission_id),
                rel_path = excluded.rel_path,
                byte_len = excluded.byte_len,
                cached_at_unix = excluded.cached_at_unix",
            params![url_hash, submission_id, filename, bytes.len() as i64, now_unix],
        )
        .map_err(|e| format!("Failed to record reddit_media row: {e}"))?;
        Ok(path)
    }

    /// Saves verified unarchived rolling media bytes under `rolling_media_dir` (`0600`) using the
    /// magic-byte-sniffed extension and tracks them in `reddit_media` so `RollingPrunePlanner`
    /// accounts for their disk usage and evicts them on age/size budget overflow.
    pub fn persist_rolling_media(
        &self,
        submission_id: Option<&str>,
        url: &str,
        bytes: &[u8],
        now_unix: i64,
    ) -> Result<PathBuf, String> {
        let fmt = verify_media_payload(bytes, None)?;
        let (url_hash, _) = Self::url_hash_and_filename(url);
        let filename = format!("{url_hash}{}", fmt.dot_extension());
        let path = self.rolling_media_dir.join(&filename);
        write_atomic_0600(&path, bytes).map_err(|e| e.to_string())?;
        let rel_path = format!("rolling/{filename}");
        let conn = self.open_rw()?;
        conn.execute(
            "INSERT INTO reddit_media (url_hash, submission_id, rel_path, byte_len, cached_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(url_hash) DO UPDATE SET
                submission_id = COALESCE(excluded.submission_id, reddit_media.submission_id),
                rel_path = excluded.rel_path,
                byte_len = excluded.byte_len,
                cached_at_unix = excluded.cached_at_unix",
            params![url_hash, submission_id, rel_path, bytes.len() as i64, now_unix],
        )
        .map_err(|e| format!("Failed to record rolling reddit_media row: {e}"))?;
        Ok(path)
    }

    /// Saves verified image bytes to the local archive media directory with `0600` permissions.
    pub fn persist_verified_image(&self, url: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        self.persist_verified_image_for_submission(
            None,
            url,
            bytes,
            chrono::Utc::now().timestamp(),
        )
    }

    /// Lists permanently archived (`archived = 1`) Reddit threads ordered newest-first.
    pub fn list_archived_threads(
        &self,
        query: Option<&str>,
        full_media_only: bool,
        limit: usize,
        offset: usize,
    ) -> Vec<AgentArchiveEntry> {
        if !self.db_path.is_file() || limit == 0 {
            return Vec::new();
        }
        let Ok(conn) = self.open_rw() else {
            return Vec::new();
        };

        let trimmed_q = query.map(str::trim).filter(|s| !s.is_empty());
        let mut sql = String::from(
            "SELECT submission_id, subreddit, title, payload_json, full_media_archived, cached_at_unix
             FROM reddit_threads
             WHERE archived = 1",
        );
        if full_media_only {
            sql.push_str(" AND full_media_archived = 1");
        }
        if trimmed_q.is_some() {
            sql.push_str(
                " AND (LOWER(title) LIKE ?1 ESCAPE '\\'
                   OR LOWER(subreddit) LIKE ?1 ESCAPE '\\'
                   OR LOWER(submission_id) LIKE ?1 ESCAPE '\\'
                   OR LOWER(payload_json) LIKE ?1 ESCAPE '\\')",
            );
        }
        sql.push_str(" ORDER BY cached_at_unix DESC LIMIT ?2 OFFSET ?3");

        let Ok(mut stmt) = conn.prepare(&sql) else {
            return Vec::new();
        };
        let lim_i = i64::try_from(limit).unwrap_or(i64::MAX);
        let off_i = i64::try_from(offset).unwrap_or(i64::MAX);

        let mapped_rows = if let Some(q) = trimmed_q {
            let pat = escape_like_pattern(q);
            stmt.query_map(params![pat, lim_i, off_i], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
        } else {
            // Re-prepare with ?1/?2 when no query parameter is bound.
            let mut no_q_sql = String::from(
                "SELECT submission_id, subreddit, title, payload_json, full_media_archived, cached_at_unix
                 FROM reddit_threads
                 WHERE archived = 1",
            );
            if full_media_only {
                no_q_sql.push_str(" AND full_media_archived = 1");
            }
            no_q_sql.push_str(" ORDER BY cached_at_unix DESC LIMIT ?1 OFFSET ?2");
            let Ok(mut no_q_stmt) = conn.prepare(&no_q_sql) else {
                return Vec::new();
            };
            let Ok(rows) = no_q_stmt.query_map(params![lim_i, off_i], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            }) else {
                return Vec::new();
            };
            return rows
                .flatten()
                .map(|(submission_id, subreddit, title, payload_json, full_media_i, cached_at)| {
                    self.row_to_archive_entry(
                        submission_id,
                        subreddit,
                        title,
                        &payload_json,
                        full_media_i != 0,
                        cached_at,
                    )
                })
                .collect();
        };

        let Ok(rows) = mapped_rows else {
            return Vec::new();
        };
        rows.flatten()
            .map(|(submission_id, subreddit, title, payload_json, full_media_i, cached_at)| {
                self.row_to_archive_entry(
                    submission_id,
                    subreddit,
                    title,
                    &payload_json,
                    full_media_i != 0,
                    cached_at,
                )
            })
            .collect()
    }

    /// Searches permanently archived (`archived = 1`) Reddit threads in SQLite.
    pub fn search_archived_threads(&self, query: &str, limit: usize) -> Vec<AgentSearchHit> {
        let q = query.trim();
        if !self.db_path.is_file() || limit == 0 || q.is_empty() {
            return Vec::new();
        }
        let Ok(conn) = self.open_rw() else {
            return Vec::new();
        };
        let pat = escape_like_pattern(q);
        let lim_i = i64::try_from(limit).unwrap_or(i64::MAX);
        let Ok(mut stmt) = conn.prepare(
            "SELECT submission_id, subreddit, title, payload_json, full_media_archived, cached_at_unix
             FROM reddit_threads
             WHERE archived = 1
               AND (LOWER(title) LIKE ?1 ESCAPE '\\'
                 OR LOWER(subreddit) LIKE ?1 ESCAPE '\\'
                 OR LOWER(submission_id) LIKE ?1 ESCAPE '\\'
                 OR LOWER(payload_json) LIKE ?1 ESCAPE '\\')
             ORDER BY cached_at_unix DESC
             LIMIT ?2",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![pat, lim_i], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        }) else {
            return Vec::new();
        };

        let q_lower = q.to_ascii_lowercase();
        rows.flatten()
            .map(|(submission_id, subreddit, title, payload_json, full_media_i, cached_at)| {
                let tree_opt = serde_json::from_str::<RedditCommentTree>(&payload_json).ok();
                let url = tree_opt
                    .as_ref()
                    .map(|t| t.submission.full_permalink_url())
                    .unwrap_or_else(|| {
                        format!("https://www.reddit.com/r/{subreddit}/comments/{submission_id}/")
                    });
                let author = tree_opt.as_ref().map(|t| t.submission.author.clone());
                let timestamp_unix = tree_opt
                    .as_ref()
                    .map(|t| t.submission.created_utc)
                    .filter(|&ts| ts > 0)
                    .unwrap_or(cached_at);
                let replies_count = tree_opt
                    .as_ref()
                    .map(|t| {
                        t.submission
                            .num_comments
                            .max(t.flatten_chronological().len() as u64)
                    })
                    .unwrap_or(0);
                let snippet = tree_opt
                    .as_ref()
                    .map(|t| extract_search_snippet(t, &q_lower))
                    .unwrap_or_else(|| make_snippet(&title, 240));
                AgentSearchHit {
                    plugin_id: crate::core::REDDIT_PLUGIN_ID.to_string(),
                    source: "archive".to_string(),
                    url,
                    title,
                    snippet,
                    author,
                    timestamp_unix,
                    replies_count: Some(replies_count),
                    is_archived: true,
                    is_full_media_archived: full_media_i != 0,
                }
            })
            .collect()
    }

    fn row_to_archive_entry(
        &self,
        submission_id: String,
        subreddit: String,
        title: String,
        payload_json: &str,
        is_full_media_archived: bool,
        cached_at_unix: i64,
    ) -> AgentArchiveEntry {
        let tree_opt = serde_json::from_str::<RedditCommentTree>(payload_json).ok();
        let url = tree_opt
            .as_ref()
            .map(|t| t.submission.full_permalink_url())
            .unwrap_or_else(|| {
                format!("https://www.reddit.com/r/{subreddit}/comments/{submission_id}/")
            });
        let author = tree_opt.as_ref().map(|t| t.submission.author.clone());
        let timestamp_unix = tree_opt
            .as_ref()
            .map(|t| t.submission.created_utc)
            .filter(|&ts| ts > 0)
            .unwrap_or(cached_at_unix);
        let replies_count = tree_opt
            .as_ref()
            .map(|t| {
                t.submission
                    .num_comments
                    .max(t.flatten_chronological().len() as u64)
            })
            .unwrap_or(0);
        AgentArchiveEntry {
            plugin_id: crate::core::REDDIT_PLUGIN_ID.to_string(),
            site: "reddit.com".to_string(),
            container: format!("r/{subreddit}"),
            thread_id: submission_id,
            url,
            title,
            author,
            timestamp_unix,
            replies_count,
            is_full_media_archived,
            folder_path: Some(self.root_dir.clone()),
            thumbnail_path: None,
        }
    }
}

fn escape_like_pattern(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 2);
    out.push('%');
    for ch in q.to_ascii_lowercase().chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out.push('%');
    out
}

pub(crate) fn make_snippet(text: &str, max_chars: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let truncated: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{truncated}…")
    }
}

fn extract_search_snippet(tree: &RedditCommentTree, q_lower: &str) -> String {
    if !tree.submission.selftext.trim().is_empty()
        && tree.submission.selftext.to_ascii_lowercase().contains(q_lower)
    {
        return make_snippet(&tree.submission.selftext, 240);
    }
    for comment in tree.flatten_chronological() {
        if comment.body.to_ascii_lowercase().contains(q_lower) {
            return make_snippet(&comment.body, 240);
        }
    }
    if !tree.submission.selftext.trim().is_empty() {
        make_snippet(&tree.submission.selftext, 240)
    } else {
        make_snippet(&tree.submission.title, 240)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::submission::{RedditMediaKind, RedditSubmission};
    use scry_core::TestSandbox;

    fn sample_tree(id: &str, body_len: usize) -> RedditCommentTree {
        RedditCommentTree {
            submission: RedditSubmission {
                id: id.to_string(),
                fullname: format!("t3_{id}"),
                subreddit: "rust".to_string(),
                author: "alice".to_string(),
                title: format!("Title {id}"),
                selftext: "x".repeat(body_len),
                permalink: format!("/r/rust/comments/{id}/title/"),
                url: format!("https://www.reddit.com/r/rust/comments/{id}/title/"),
                domain: "self.rust".to_string(),
                score: 42,
                num_comments: 3,
                created_utc: 1_700_000_000,
                flair_text: None,
                over_18: false,
                spoiler: false,
                stickied: false,
                locked: false,
                archived: false,
                media: RedditMediaKind::SelfText,
                crosspost: None,
            },
            roots: Vec::new(),
        }
    }

    #[test]
    fn test_reddit_store_age_and_size_pruning_preserves_archived_rows() {
        let sandbox = TestSandbox::new("reddit_store_age_and_size");
        let store = RedditStore::new(sandbox.path().join("reddit"));
        let day = 86_400i64;
        let now = 1_700_000_000i64;

        let unlimited = ArchiveSettings {
            retention_policy: RetentionPolicy::RollingWithArchived,
            rolling_max_age_days: 0,
            rolling_max_size_mib: 0,
            archive_full_media_by_default: false,
        };

        // Insert an old rolling thread (40 days old), an old archived thread (40 days old),
        // an old rolling listing (40 days old), and two recent rolling threads (2 days and 1 day old).
        let f1 = store
            .save_thread(&sample_tree("old_roll", 600), unlimited, false, false, now - 40 * day)
            .expect("old_roll");
        assert!(!f1.archived);
        let f2 = store
            .save_thread(&sample_tree("old_arch", 600), unlimited, true, true, now - 40 * day)
            .expect("old_arch");
        assert!(f2.archived && f2.full_media_archived);
        store
            .save_listing(
                "r:rust:hot",
                &RedditListingPage {
                    submissions: vec![sample_tree("l1", 400).submission],
                    after: None,
                    before: None,
                },
                unlimited,
                now - 40 * day,
            )
            .expect("old_listing");
        store
            .save_thread(&sample_tree("mid_roll", 1000), unlimited, false, false, now - 2 * day)
            .expect("mid_roll");
        store
            .save_thread(&sample_tree("new_roll", 1000), unlimited, false, false, now - day)
            .expect("new_roll");

        // 1. Age eviction (max_age_days = 30) evicts old_roll & old_listing, preserves old_arch & recent rolling.
        store
            .prune_rolling_cache_with_budget_bytes(30, 0, now)
            .expect("age prune");
        assert!(store.load_thread("old_roll").expect("q").is_none());
        assert!(store.load_listing("r:rust:hot").expect("q").is_none());
        let arch_rec = store
            .load_thread("old_arch")
            .expect("q")
            .expect("archived must survive age prune");
        assert!(arch_rec.archived);
        assert!(arch_rec.full_media_archived);
        assert!(store.load_thread("mid_roll").expect("q").is_some());
        assert!(store.load_thread("new_roll").expect("q").is_some());

        // 2. Size-budget eviction: each rolling thread is ~1400 bytes; budget 2000 bytes keeps only newest (`new_roll`)
        // while still preserving `old_arch`.
        store
            .prune_rolling_cache_with_budget_bytes(0, 2000, now)
            .expect("size prune");
        assert!(
            store.load_thread("mid_roll").expect("q").is_none(),
            "older rolling thread should be evicted by size budget"
        );
        assert!(
            store.load_thread("new_roll").expect("q").is_some(),
            "newest rolling thread should remain under size budget"
        );
        assert!(
            store.load_thread("old_arch").expect("q").is_some(),
            "archived thread must survive size-budget eviction"
        );

        // 3. ArchiveEverything policy permanently archives every saved thread
        let arch_all = ArchiveSettings {
            retention_policy: RetentionPolicy::ArchiveEverything,
            ..unlimited
        };
        let f5 = store
            .save_thread(&sample_tree("t5", 100), arch_all, false, false, now)
            .expect("t5 archive-all");
        assert!(f5.archived);
        assert_eq!(store.stats().archived_threads, 2);
    }

    #[test]
    fn test_reddit_media_orphan_and_rolling_cleanup_protects_archived_media() {
        let sandbox = TestSandbox::new("reddit_media_cleanup_protects_archived");
        let data_dir = sandbox.path().join("data/reddit");
        let rolling_dir = sandbox.path().join("rolling_cache/reddit");
        let store = RedditStore::new_with_rolling_dir(data_dir, rolling_dir.clone());
        let day = 86_400i64;
        let now = 1_700_000_000i64;

        // Valid 1x1 PNG payload for verified_io
        let png_bytes: Vec<u8> = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let unlimited = ArchiveSettings {
            retention_policy: RetentionPolicy::RollingWithArchived,
            rolling_max_age_days: 0,
            rolling_max_size_mib: 0,
            archive_full_media_by_default: false,
        };

        // 1. Archived thread with persisted media (40 days old)
        store
            .save_thread(&sample_tree("arch_t", 100), unlimited, true, true, now - 40 * day)
            .expect("save arch_t");
        let arch_media_path = store
            .persist_verified_image_for_submission(
                Some("arch_t"),
                "https://i.redd.it/arch_keep.png",
                &png_bytes,
                now - 40 * day,
            )
            .expect("persist arch media");

        // 2. Rolling thread with rolling media (40 days old)
        store
            .save_thread(&sample_tree("roll_t", 100), unlimited, false, false, now - 40 * day)
            .expect("save roll_t");
        let roll_media_path = store
            .persist_rolling_media(
                Some("roll_t"),
                "https://i.redd.it/roll_evict.png",
                &png_bytes,
                now - 40 * day,
            )
            .expect("persist rolling media");
        assert!(roll_media_path.starts_with(&rolling_dir));

        // 3. Orphan media (no submission_id, 40 days old)
        let orphan_media_path = store
            .persist_verified_image_for_submission(
                None,
                "https://i.redd.it/orphan_evict.png",
                &png_bytes,
                now - 40 * day,
            )
            .expect("persist orphan media");

        // 4. Delete-target thread with media (recent, deleted explicitly via delete_thread)
        store
            .save_thread(&sample_tree("del_t", 100), unlimited, true, true, now)
            .expect("save del_t");
        let del_media_path = store
            .persist_verified_image_for_submission(
                Some("del_t"),
                "https://i.redd.it/del_remove.png",
                &png_bytes,
                now,
            )
            .expect("persist del media");

        assert!(arch_media_path.is_file());
        assert!(roll_media_path.is_file());
        assert!(orphan_media_path.is_file());
        assert!(del_media_path.is_file());

        // Age prune (30d): evicts rolling thread + rolling media + orphan media,
        // NEVER touches archived thread media!
        store
            .prune_rolling_cache_with_budget_bytes(30, 0, now)
            .expect("age prune");
        assert!(
            arch_media_path.is_file(),
            "archived = 1 thread media must NEVER be deleted on prune"
        );
        assert!(
            !roll_media_path.is_file(),
            "rolling thread media must be deleted on prune"
        );
        assert!(
            !orphan_media_path.is_file(),
            "orphan media must be deleted on prune"
        );

        // Explicit delete_thread cleans up that thread's media while preserving arch_t's media
        store.delete_thread("del_t").expect("delete_thread");
        assert!(
            !del_media_path.is_file(),
            "delete_thread must clean up thread's tracked media"
        );
        assert!(
            arch_media_path.is_file(),
            "archived = 1 thread media must survive unrelated delete_thread"
        );
    }

    #[test]
    fn test_reddit_store_30s_throttle_on_auto_save_and_explicit_prune_bypass() {
        let sandbox = TestSandbox::new("reddit_store_throttle");
        let store = RedditStore::new(sandbox.path().join("reddit"));
        let day = 86_400i64;
        let t0 = 1_700_000_000i64;

        let policy = ArchiveSettings {
            retention_policy: RetentionPolicy::RollingWithArchived,
            rolling_max_age_days: 30,
            rolling_max_size_mib: 0,
            archive_full_media_by_default: false,
        };

        // First save at t0 triggers automatic prune (sets throttle timestamp = t0)
        store
            .save_thread(&sample_tree("recent1", 100), policy, false, false, t0)
            .expect("save recent1");

        // Insert an expired row using unlimited policy (won't prune) at t0 - 40d, then save
        // another row at t0 + 5s (within 30s throttle window): automatic prune is skipped!
        let unlimited = ArchiveSettings {
            rolling_max_age_days: 0,
            ..policy
        };
        store
            .save_thread(&sample_tree("expired_a", 100), unlimited, false, false, t0 - 40 * day)
            .expect("save expired_a");
        store
            .save_thread(&sample_tree("recent2", 100), policy, false, false, t0 + 5)
            .expect("save recent2 within throttle");
        assert!(
            store.load_thread("expired_a").expect("q").is_some(),
            "automatic prune must be throttled within 30s"
        );

        // Explicit prune_rolling_cache bypasses the 30s throttle immediately!
        store
            .prune_rolling_cache(policy, t0 + 5)
            .expect("explicit prune");
        assert!(
            store.load_thread("expired_a").expect("q").is_none(),
            "explicit prune_rolling_cache must bypass throttle"
        );
    }
}
