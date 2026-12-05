//! Two-tier SQLite [`RedditStore`] (`RollingCache` + eviction-exempt `ThreadArchive`) built on
//! [`scry_runtime::open_sqlite_rw`] and [`scry_runtime::RetentionPolicy`].

use std::path::{Path, PathBuf};

use rusqlite::params;
use scry_runtime::verified_io::{verify_media_payload, write_atomic_0600};
use scry_runtime::{RetentionPolicy, open_sqlite_rw};
use sha2::{Digest, Sha256};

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
    pub cached_at_unix: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RedditStoreStats {
    pub rolling_listings: usize,
    pub rolling_threads: usize,
    pub archived_threads: usize,
}

/// Isolated SQLite persistence layer for `RedditPlugin`.
#[derive(Debug, Clone)]
pub struct RedditStore {
    root_dir: PathBuf,
    db_path: PathBuf,
    media_dir: PathBuf,
}

impl RedditStore {
    pub fn new(root_dir: PathBuf) -> Self {
        let db_path = root_dir.join("reddit_store.sqlite");
        let media_dir = root_dir.join("media");
        Self {
            root_dir,
            db_path,
            media_dir,
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn media_dir(&self) -> &Path {
        &self.media_dir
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
                cached_at_unix INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_reddit_threads_archived_ts
                ON reddit_threads (archived, cached_at_unix DESC);",
        )
        .map_err(|e| format!("Failed to initialize RedditStore schema: {e}"))?;
        Ok(conn)
    }

    pub fn save_listing(
        &self,
        cache_key: &str,
        page: &RedditListingPage,
        policy: RetentionPolicy,
        now_unix: i64,
    ) -> Result<(), String> {
        if policy == RetentionPolicy::ArchivedOnly {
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
        if let Err(e) = conn.execute(
            "DELETE FROM reddit_listings
             WHERE cache_key NOT IN (
                 SELECT cache_key FROM reddit_listings
                 ORDER BY cached_at_unix DESC
                 LIMIT 200
             )",
            [],
        ) {
            tracing::warn!(target: "scry::reddit", "Failed to prune rolling listings cache: {e}");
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
        policy: RetentionPolicy,
        explicit_archive: bool,
        rolling_max_threads: u32,
        now_unix: i64,
    ) -> Result<bool, String> {
        let should_archive = explicit_archive || policy == RetentionPolicy::ArchiveEverything;
        if policy == RetentionPolicy::ArchivedOnly && !should_archive {
            return Ok(false);
        }
        let conn = self.open_rw()?;
        let json = serde_json::to_string(tree)
            .map_err(|e| format!("Failed to serialize Reddit thread: {e}"))?;
        let arch_int: i64 = if should_archive { 1 } else { 0 };
        conn.execute(
            "INSERT INTO reddit_threads (submission_id, subreddit, title, payload_json, archived, cached_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(submission_id) DO UPDATE SET
                subreddit = excluded.subreddit,
                title = excluded.title,
                payload_json = excluded.payload_json,
                archived = MAX(reddit_threads.archived, excluded.archived),
                cached_at_unix = excluded.cached_at_unix",
            params![
                tree.submission.id,
                tree.submission.subreddit,
                tree.submission.title,
                json,
                arch_int,
                now_unix
            ],
        )
        .map_err(|e| format!("Failed to save Reddit thread: {e}"))?;

        if rolling_max_threads > 0 {
            let _ = conn.execute(
                "DELETE FROM reddit_threads
                 WHERE archived = 0
                   AND submission_id NOT IN (
                       SELECT submission_id FROM reddit_threads
                       WHERE archived = 0
                       ORDER BY cached_at_unix DESC
                       LIMIT ?1
                   )",
                params![i64::from(rolling_max_threads)],
            );
        }

        let final_archived: i64 = conn
            .query_row(
                "SELECT archived FROM reddit_threads WHERE submission_id = ?1",
                params![tree.submission.id],
                |r| r.get(0),
            )
            .unwrap_or(arch_int);
        Ok(final_archived != 0)
    }

    pub fn set_thread_archived(&self, submission_id: &str, archived: bool) -> Result<(), String> {
        if !self.db_path.is_file() {
            return Ok(());
        }
        let conn = self.open_rw()?;
        conn.execute(
            "UPDATE reddit_threads SET archived = ?1 WHERE submission_id = ?2",
            params![if archived { 1i64 } else { 0i64 }, submission_id],
        )
        .map_err(|e| format!("Failed to update Reddit thread archive flag: {e}"))?;
        Ok(())
    }

    pub fn load_thread(&self, submission_id: &str) -> Result<Option<CachedThreadRecord>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        let conn = self.open_rw()?;
        let mut stmt = conn
            .prepare(
                "SELECT payload_json, archived, cached_at_unix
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
            let cached_at_unix: i64 = row.get(2).map_err(|e| e.to_string())?;
            let tree: RedditCommentTree = serde_json::from_str(&json)
                .map_err(|e| format!("Corrupt cached Reddit thread: {e}"))?;
            Ok(Some(CachedThreadRecord {
                tree,
                archived: archived_i != 0,
                cached_at_unix,
            }))
        } else {
            Ok(None)
        }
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
        RedditStoreStats {
            rolling_listings,
            rolling_threads,
            archived_threads,
        }
    }

    /// Saves verified image bytes to the local archive media directory with `0600` permissions.
    pub fn persist_verified_image(&self, url: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let ext = url
            .split('?')
            .next()
            .and_then(|u| u.rsplit('.').next())
            .filter(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "gif" | "webp"))
            .unwrap_or("jpg");
        verify_media_payload(bytes, None)?;
        let mut hasher = Sha256::new();
        hasher.update(url.as_bytes());
        let digest = hasher.finalize();
        let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
        let path = self.media_dir.join(format!("{hex}.{ext}"));
        write_atomic_0600(&path, bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::submission::{RedditMediaKind, RedditSubmission};
    use scry_core::TestSandbox;

    fn sample_tree(id: &str) -> RedditCommentTree {
        RedditCommentTree {
            submission: RedditSubmission {
                id: id.to_string(),
                fullname: format!("t3_{id}"),
                subreddit: "rust".to_string(),
                author: "alice".to_string(),
                title: format!("Title {id}"),
                selftext: "Hello".to_string(),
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
    fn test_reddit_store_rolling_pruning_preserves_archived_and_archive_all_mode() {
        let sandbox = TestSandbox::new("reddit_store_two_tier");
        let store = RedditStore::new(sandbox.path().join("reddit"));

        // Save 3 rolling threads with cap = 2 -> oldest rolling thread pruned
        assert!(!store
            .save_thread(&sample_tree("t1"), RetentionPolicy::RollingWithArchived, false, 2, 100)
            .expect("t1"));
        assert!(store
            .save_thread(&sample_tree("t2"), RetentionPolicy::RollingWithArchived, true, 2, 200)
            .expect("t2 archived"));
        assert!(!store
            .save_thread(&sample_tree("t3"), RetentionPolicy::RollingWithArchived, false, 2, 300)
            .expect("t3"));
        assert!(!store
            .save_thread(&sample_tree("t4"), RetentionPolicy::RollingWithArchived, false, 2, 400)
            .expect("t4"));

        // t1 pruned, t2 (archived!) preserved, t3 & t4 kept
        assert!(store.load_thread("t1").expect("load t1").is_none());
        assert!(store.load_thread("t2").expect("load t2").expect("t2 present").archived);
        assert!(store.load_thread("t3").expect("load t3").is_some());
        assert!(store.load_thread("t4").expect("load t4").is_some());

        // ArchiveEverything policy permanently archives every saved thread
        assert!(store
            .save_thread(&sample_tree("t5"), RetentionPolicy::ArchiveEverything, false, 2, 500)
            .expect("t5 archive-all"));
        let rec5 = store.load_thread("t5").expect("load t5").expect("t5 present");
        assert!(rec5.archived);
        assert_eq!(store.stats().archived_threads, 2);
    }
}
