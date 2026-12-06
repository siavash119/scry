//! Two-tier SQLite [`RedditStore`] (`RollingCache` + eviction-exempt `ThreadArchive`) built on
//! [`scry_runtime::open_sqlite_rw`] and [`scry_core::ArchiveSettings`] / [`scry_core::RetentionPolicy`].

use std::path::{Path, PathBuf};

use rusqlite::params;
use scry_core::{ArchiveSettings, RetentionPolicy};
use scry_runtime::open_sqlite_rw;
use scry_runtime::verified_io::{verify_media_payload, write_atomic_0600};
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

struct RollingEntry {
    is_thread: bool,
    key: String,
    cached_at_unix: i64,
    byte_len: u64,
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
                full_media_archived INTEGER NOT NULL DEFAULT 0,
                cached_at_unix INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_reddit_threads_archived_ts
                ON reddit_threads (archived, cached_at_unix DESC);",
        )
        .map_err(|e| format!("Failed to initialize RedditStore schema: {e}"))?;

        // Idempotent migration for pre-existing databases lacking `full_media_archived`.
        let mut has_full_media_col = false;
        if let Ok(mut stmt) = conn.prepare("PRAGMA table_info(reddit_threads)")
            && let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1))
        {
            for col in rows.flatten() {
                if col == "full_media_archived" {
                    has_full_media_col = true;
                    break;
                }
            }
        }
        if !has_full_media_col {
            conn.execute(
                "ALTER TABLE reddit_threads ADD COLUMN full_media_archived INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|e| format!("Failed to migrate reddit_threads.full_media_archived: {e}"))?;
        }

        Ok(conn)
    }

    fn prune_rolling_conn(
        conn: &rusqlite::Connection,
        max_age_days: u32,
        max_size_bytes: u64,
        now_unix: i64,
    ) {
        // 1. Age-based eviction (`0` = unlimited) — archived = 1 threads are permanently exempt.
        if max_age_days > 0 {
            let cutoff = now_unix.saturating_sub(i64::from(max_age_days).saturating_mul(86_400));
            if let Err(e) = conn.execute(
                "DELETE FROM reddit_threads WHERE archived = 0 AND cached_at_unix < ?1",
                params![cutoff],
            ) {
                tracing::warn!(target: "scry::reddit", "Failed to age-prune rolling threads: {e}");
            }
            if let Err(e) = conn.execute(
                "DELETE FROM reddit_listings WHERE cached_at_unix < ?1",
                params![cutoff],
            ) {
                tracing::warn!(target: "scry::reddit", "Failed to age-prune rolling listings: {e}");
            }
        }

        // 2. Disk-size-budget eviction (`0` = unlimited) — evict oldest unarchived rows first.
        if max_size_bytes > 0 {
            let mut entries: Vec<RollingEntry> = Vec::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT submission_id, cached_at_unix, LENGTH(CAST(payload_json AS BLOB))
                 FROM reddit_threads WHERE archived = 0",
            ) && let Ok(rows) = stmt.query_map([], |row| {
                Ok(RollingEntry {
                    is_thread: true,
                    key: row.get(0)?,
                    cached_at_unix: row.get(1)?,
                    byte_len: row.get::<_, i64>(2)?.max(0) as u64,
                })
            }) {
                entries.extend(rows.flatten());
            }
            if let Ok(mut stmt) = conn.prepare(
                "SELECT cache_key, cached_at_unix, LENGTH(CAST(payload_json AS BLOB))
                 FROM reddit_listings",
            ) && let Ok(rows) = stmt.query_map([], |row| {
                Ok(RollingEntry {
                    is_thread: false,
                    key: row.get(0)?,
                    cached_at_unix: row.get(1)?,
                    byte_len: row.get::<_, i64>(2)?.max(0) as u64,
                })
            }) {
                entries.extend(rows.flatten());
            }

            entries.sort_by(|a, b| {
                a.cached_at_unix
                    .cmp(&b.cached_at_unix)
                    .then_with(|| a.key.cmp(&b.key))
            });

            let mut total_bytes: u64 = entries
                .iter()
                .fold(0u64, |acc, e| acc.saturating_add(e.byte_len));

            for entry in entries {
                if total_bytes <= max_size_bytes {
                    break;
                }
                let res = if entry.is_thread {
                    conn.execute(
                        "DELETE FROM reddit_threads WHERE submission_id = ?1 AND archived = 0",
                        params![entry.key],
                    )
                } else {
                    conn.execute(
                        "DELETE FROM reddit_listings WHERE cache_key = ?1",
                        params![entry.key],
                    )
                };
                if let Err(e) = res {
                    tracing::warn!(target: "scry::reddit", "Failed to size-prune rolling cache entry: {e}");
                } else {
                    total_bytes = total_bytes.saturating_sub(entry.byte_len);
                }
            }
        }
    }

    /// Prunes unarchived rolling threads and listings according to `archive`'s age and size limits.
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

    /// Prunes unarchived rolling threads and listings using explicit `(max_age_days, max_size_bytes)`
    /// budgets (`0` = unlimited for either dimension). `archived = 1` rows are permanently exempt.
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
        Self::prune_rolling_conn(&conn, max_age_days, max_size_bytes, now_unix);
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
        Self::prune_rolling_conn(
            &conn,
            archive.rolling_max_age_days,
            archive.rolling_max_size_bytes(),
            now_unix,
        );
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

        Self::prune_rolling_conn(
            &conn,
            archive.rolling_max_age_days,
            archive.rolling_max_size_bytes(),
            now_unix,
        );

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
        Ok(())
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
        RedditStoreStats {
            rolling_listings,
            rolling_threads,
            archived_threads,
            rolling_bytes: rolling_thread_bytes.saturating_add(rolling_listing_bytes),
        }
    }

    /// Computes the deterministic local path for an archived media URL inside `media_dir`.
    pub fn media_path_for_url(&self, url: &str) -> PathBuf {
        let ext = url
            .split('?')
            .next()
            .and_then(|u| u.rsplit('.').next())
            .filter(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "gif" | "webp"
                )
            })
            .unwrap_or("jpg");
        let mut hasher = Sha256::new();
        hasher.update(url.as_bytes());
        let digest = hasher.finalize();
        let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
        self.media_dir.join(format!("{hex}.{ext}"))
    }

    /// Returns `true` if verified media bytes for `url` are already persisted on disk.
    pub fn has_persisted_media(&self, url: &str) -> bool {
        self.media_path_for_url(url).is_file()
    }

    /// Saves verified image bytes to the local archive media directory with `0600` permissions.
    pub fn persist_verified_image(&self, url: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        verify_media_payload(bytes, None)?;
        let path = self.media_path_for_url(url);
        write_atomic_0600(&path, bytes).map_err(|e| e.to_string())?;
        Ok(path)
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
}
