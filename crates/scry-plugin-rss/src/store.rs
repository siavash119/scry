//! Two-tier SQLite [`RssStore`] (`RollingCache` + eviction-exempt `ThreadArchive`) built on
//! [`scry_runtime::open_sqlite_rw`] (WAL + `0600` permissions).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{OptionalExtension, params};
use scry_core::{ArchiveSettings, RetentionPolicy};
use scry_runtime::rolling_cache::{
    DEFAULT_ROLLING_PRUNE_THROTTLE_SECS, RollingPruneItem, RollingPruneThrottle,
    plan_rolling_evictions,
};
use scry_runtime::verified_io::{verify_media_payload, write_atomic_0600};
use scry_runtime::{AgentArchiveEntry, open_sqlite_rw};
use sha2::{Digest, Sha256};

use crate::model::{FeedSubscription, RssEntry, RssFeed, compute_entry_key};

/// Summary statistics for the local RSS SQLite store.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RssStoreStats {
    pub subscriptions: usize,
    pub rolling_feeds: usize,
    pub archived_feeds: usize,
    pub total_entries: usize,
    pub unread_entries: usize,
}

/// Isolated SQLite persistence layer for `RssPlugin`.
#[derive(Debug, Clone)]
pub struct RssStore {
    root_dir: PathBuf,
    db_path: PathBuf,
    media_dir: PathBuf,
    rolling_media_dir: PathBuf,
    prune_throttle: Arc<RollingPruneThrottle>,
}

impl RssStore {
    pub fn new(root_dir: PathBuf) -> Self {
        let rolling_media_dir = root_dir.join("rolling_media");
        Self::new_with_rolling_dir(root_dir, rolling_media_dir)
    }

    pub fn new_with_rolling_dir(root_dir: PathBuf, rolling_media_dir: PathBuf) -> Self {
        let db_path = root_dir.join("rss_store.sqlite");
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

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn media_dir(&self) -> &Path {
        &self.media_dir
    }

    pub fn rolling_media_dir(&self) -> &Path {
        &self.rolling_media_dir
    }

    /// Canonical `RelativeToArchive` screenshots directory for archived RSS feeds (`screenshots`).
    pub fn screenshots_dir(&self) -> PathBuf {
        self.root_dir.join("screenshots")
    }

    fn url_hash_and_filename(url: &str) -> (String, String) {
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
        (hex.clone(), format!("{hex}.{ext}"))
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

    pub fn media_path_for_url(&self, url: &str) -> PathBuf {
        Self::probe_hashed_media_path(&self.media_dir, url)
    }

    pub fn rolling_media_path_for_url(&self, url: &str) -> PathBuf {
        Self::probe_hashed_media_path(&self.rolling_media_dir, url)
    }

    pub fn has_persisted_media(&self, url: &str) -> bool {
        self.media_path_for_url(url).is_file()
    }

    pub fn persist_verified_media(&self, url: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let fmt = verify_media_payload(bytes, None)
            .map_err(|e| format!("RSS media verification failed for {url}: {e}"))?;
        let (url_hash, _) = Self::url_hash_and_filename(url);
        let path = self.media_dir.join(format!("{url_hash}{}", fmt.dot_extension()));
        write_atomic_0600(&path, bytes)
            .map_err(|e| format!("Failed to persist RSS media {}: {e}", path.display()))?;
        Ok(path)
    }

    fn open_rw(&self) -> Result<rusqlite::Connection, String> {
        let conn = open_sqlite_rw(&self.db_path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS subscriptions (
                feed_url TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                site_url TEXT,
                category TEXT,
                last_fetched_ts INTEGER,
                etag TEXT,
                last_modified TEXT
            );
            CREATE TABLE IF NOT EXISTS feeds (
                url TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                site_url TEXT,
                description TEXT,
                icon_url TEXT,
                last_fetched_ts INTEGER,
                is_archived INTEGER NOT NULL DEFAULT 0,
                is_full_media INTEGER NOT NULL DEFAULT 0,
                etag TEXT,
                last_modified TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_feeds_archived_ts
                ON feeds (is_archived, last_fetched_ts DESC);
            CREATE TABLE IF NOT EXISTS entries (
                feed_url TEXT NOT NULL,
                entry_id TEXT NOT NULL,
                title TEXT NOT NULL,
                author TEXT,
                link TEXT,
                published_ts INTEGER,
                summary TEXT NOT NULL DEFAULT '',
                content_text TEXT NOT NULL DEFAULT '',
                media_url TEXT,
                is_read INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (feed_url, entry_id)
            );
            CREATE INDEX IF NOT EXISTS idx_entries_feed_pub
                ON entries (feed_url, published_ts DESC);
            CREATE INDEX IF NOT EXISTS idx_entries_pub
                ON entries (published_ts DESC);",
        )
        .map_err(|e| format!("Failed to initialize RssStore schema: {e}"))?;
        Ok(conn)
    }

    /// Inserts or updates a feed subscription.
    pub fn upsert_subscription(&self, sub: &FeedSubscription) -> Result<(), String> {
        let conn = self.open_rw()?;
        conn.execute(
            "INSERT INTO subscriptions (feed_url, title, site_url, category, last_fetched_ts, etag, last_modified)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(feed_url) DO UPDATE SET
                title = excluded.title,
                site_url = COALESCE(excluded.site_url, subscriptions.site_url),
                category = COALESCE(excluded.category, subscriptions.category),
                last_fetched_ts = COALESCE(excluded.last_fetched_ts, subscriptions.last_fetched_ts),
                etag = COALESCE(excluded.etag, subscriptions.etag),
                last_modified = COALESCE(excluded.last_modified, subscriptions.last_modified)",
            params![
                sub.feed_url,
                sub.title,
                sub.site_url,
                sub.category,
                sub.last_fetched_ts,
                sub.etag,
                sub.last_modified,
            ],
        )
        .map_err(|e| format!("Failed to upsert subscription {}: {e}", sub.feed_url))?;
        Ok(())
    }

    /// Removes a feed subscription by URL.
    pub fn remove_subscription(&self, feed_url: &str) -> Result<(), String> {
        let conn = self.open_rw()?;
        conn.execute(
            "DELETE FROM subscriptions WHERE feed_url = ?1",
            params![feed_url],
        )
        .map_err(|e| format!("Failed to remove subscription {feed_url}: {e}"))?;
        Ok(())
    }

    /// Lists all subscriptions ordered by category then title.
    pub fn list_subscriptions(&self) -> Result<Vec<FeedSubscription>, String> {
        let conn = self.open_rw()?;
        let mut stmt = conn
            .prepare(
                "SELECT feed_url, title, site_url, category, last_fetched_ts, etag, last_modified
                 FROM subscriptions
                 ORDER BY COALESCE(category, '') ASC, title COLLATE NOCASE ASC",
            )
            .map_err(|e| format!("Failed to prepare list_subscriptions: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(FeedSubscription {
                    feed_url: row.get(0)?,
                    title: row.get(1)?,
                    site_url: row.get(2)?,
                    category: row.get(3)?,
                    last_fetched_ts: row.get(4)?,
                    etag: row.get(5)?,
                    last_modified: row.get(6)?,
                })
            })
            .map_err(|e| format!("Failed to query subscriptions: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Failed to decode subscription row: {e}"))?);
        }
        Ok(out)
    }

    /// Persists a feed and its entries in a single transaction, preserving existing `is_read`
    /// state on entries and existing `is_archived`/`is_full_media` flags on the feed.
    pub fn save_feed_and_entries(&self, feed: &RssFeed, entries: &[RssEntry]) -> Result<(), String> {
        let mut conn = self.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin RSS save transaction: {e}"))?;

        tx.execute(
            "INSERT INTO feeds (url, title, site_url, description, icon_url, last_fetched_ts, is_archived, is_full_media, etag, last_modified)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                site_url = COALESCE(excluded.site_url, feeds.site_url),
                description = COALESCE(excluded.description, feeds.description),
                icon_url = COALESCE(excluded.icon_url, feeds.icon_url),
                last_fetched_ts = COALESCE(excluded.last_fetched_ts, feeds.last_fetched_ts),
                is_archived = MAX(feeds.is_archived, excluded.is_archived),
                is_full_media = MAX(feeds.is_full_media, excluded.is_full_media),
                etag = COALESCE(excluded.etag, feeds.etag),
                last_modified = COALESCE(excluded.last_modified, feeds.last_modified)",
            params![
                feed.url,
                feed.title,
                feed.site_url,
                feed.description,
                feed.icon_url,
                feed.last_fetched_ts,
                i64::from(feed.is_archived),
                i64::from(feed.is_full_media),
                feed.etag,
                feed.last_modified,
            ],
        )
        .map_err(|e| format!("Failed to upsert feed {}: {e}", feed.url))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO entries (feed_url, entry_id, title, author, link, published_ts, summary, content_text, media_url, is_read)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(feed_url, entry_id) DO UPDATE SET
                        title = excluded.title,
                        author = COALESCE(excluded.author, entries.author),
                        link = COALESCE(excluded.link, entries.link),
                        published_ts = COALESCE(excluded.published_ts, entries.published_ts),
                        summary = CASE WHEN excluded.summary != '' THEN excluded.summary ELSE entries.summary END,
                        content_text = CASE WHEN excluded.content_text != '' THEN excluded.content_text ELSE entries.content_text END,
                        media_url = COALESCE(excluded.media_url, entries.media_url)",
                )
                .map_err(|e| format!("Failed to prepare entry upsert: {e}"))?;

            for entry in entries {
                stmt.execute(params![
                    entry.feed_url,
                    entry.entry_id,
                    entry.title,
                    entry.author,
                    entry.link,
                    entry.published_ts,
                    entry.summary,
                    entry.content_text,
                    entry.media_url,
                    i64::from(entry.is_read),
                ])
                .map_err(|e| {
                    format!(
                        "Failed to upsert entry {} in {}: {e}",
                        entry.entry_id, entry.feed_url
                    )
                })?;
            }
        }

        tx.commit()
            .map_err(|e| format!("Failed to commit RSS save transaction: {e}"))?;
        Ok(())
    }

    /// Loads a cached feed and all its entries ordered newest-first.
    pub fn load_feed_and_entries(
        &self,
        feed_url: &str,
    ) -> Result<Option<(RssFeed, Vec<RssEntry>)>, String> {
        let conn = self.open_rw()?;
        let feed = conn
            .query_row(
                "SELECT url, title, site_url, description, icon_url, last_fetched_ts, is_archived, is_full_media, etag, last_modified
                 FROM feeds WHERE url = ?1",
                params![feed_url],
                |row| {
                    Ok(RssFeed {
                        url: row.get(0)?,
                        title: row.get(1)?,
                        site_url: row.get(2)?,
                        description: row.get(3)?,
                        icon_url: row.get(4)?,
                        last_fetched_ts: row.get(5)?,
                        is_archived: row.get::<_, i64>(6)? != 0,
                        is_full_media: row.get::<_, i64>(7)? != 0,
                        etag: row.get(8)?,
                        last_modified: row.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("Failed to load feed {feed_url}: {e}"))?;

        let Some(feed) = feed else {
            return Ok(None);
        };

        let mut stmt = conn
            .prepare(
                "SELECT feed_url, entry_id, title, author, link, published_ts, summary, content_text, media_url, is_read
                 FROM entries
                 WHERE feed_url = ?1
                 ORDER BY COALESCE(published_ts, 0) DESC, entry_id DESC",
            )
            .map_err(|e| format!("Failed to prepare load entries: {e}"))?;
        let rows = stmt
            .query_map(params![feed_url], decode_entry_row)
            .map_err(|e| format!("Failed to query entries for {feed_url}: {e}"))?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row.map_err(|e| format!("Failed to decode entry row: {e}"))?);
        }
        Ok(Some((feed, entries)))
    }

    /// Loads entries across all subscribed feeds, ordered newest-first.
    pub fn load_all_subscribed_entries(
        &self,
        unread_only: bool,
        limit: usize,
    ) -> Result<Vec<RssEntry>, String> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.open_rw()?;
        let sql = if unread_only {
            "SELECT e.feed_url, e.entry_id, e.title, e.author, e.link, e.published_ts, e.summary, e.content_text, e.media_url, e.is_read
             FROM entries e
             INNER JOIN subscriptions s ON s.feed_url = e.feed_url
             WHERE e.is_read = 0
             ORDER BY COALESCE(e.published_ts, 0) DESC, e.entry_id DESC
             LIMIT ?1"
        } else {
            "SELECT e.feed_url, e.entry_id, e.title, e.author, e.link, e.published_ts, e.summary, e.content_text, e.media_url, e.is_read
             FROM entries e
             INNER JOIN subscriptions s ON s.feed_url = e.feed_url
             ORDER BY COALESCE(e.published_ts, 0) DESC, e.entry_id DESC
             LIMIT ?1"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| format!("Failed to prepare subscribed entries query: {e}"))?;
        let rows = stmt
            .query_map(params![limit as i64], decode_entry_row)
            .map_err(|e| format!("Failed to query subscribed entries: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Failed to decode entry row: {e}"))?);
        }
        Ok(out)
    }

    /// Sets the `is_read` flag for a single entry.
    pub fn set_entry_read(
        &self,
        feed_url: &str,
        entry_id: &str,
        is_read: bool,
    ) -> Result<(), String> {
        let conn = self.open_rw()?;
        conn.execute(
            "UPDATE entries SET is_read = ?1 WHERE feed_url = ?2 AND entry_id = ?3",
            params![i64::from(is_read), feed_url, entry_id],
        )
        .map_err(|e| format!("Failed to update is_read for {entry_id}: {e}"))?;
        Ok(())
    }

    /// Marks all entries in a feed as read, returning the number of updated rows.
    pub fn mark_feed_all_read(&self, feed_url: &str) -> Result<usize, String> {
        let conn = self.open_rw()?;
        let changed = conn
            .execute(
                "UPDATE entries SET is_read = 1 WHERE feed_url = ?1 AND is_read = 0",
                params![feed_url],
            )
            .map_err(|e| format!("Failed to mark feed read {feed_url}: {e}"))?;
        Ok(changed)
    }

    /// Updates `is_archived` and `is_full_media` flags on a feed row.
    pub fn set_feed_archive_flags(
        &self,
        feed_url: &str,
        is_archived: bool,
        is_full_media: bool,
    ) -> Result<(), String> {
        let conn = self.open_rw()?;
        conn.execute(
            "UPDATE feeds SET is_archived = ?1, is_full_media = ?2 WHERE url = ?3",
            params![i64::from(is_archived), i64::from(is_full_media), feed_url],
        )
        .map_err(|e| format!("Failed to update archive flags for {feed_url}: {e}"))?;
        Ok(())
    }

    /// Deletes a feed and its entries from the local archive/cache store.
    pub fn delete_feed_archive(&self, feed_url: &str) -> Result<(), String> {
        let mut conn = self.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin delete_feed_archive tx: {e}"))?;
        tx.execute("DELETE FROM entries WHERE feed_url = ?1", params![feed_url])
            .map_err(|e| format!("Failed to delete entries for {feed_url}: {e}"))?;
        tx.execute("DELETE FROM feeds WHERE url = ?1", params![feed_url])
            .map_err(|e| format!("Failed to delete feed {feed_url}: {e}"))?;
        tx.commit()
            .map_err(|e| format!("Failed to commit delete_feed_archive tx: {e}"))?;
        Ok(())
    }

    /// Lists permanently archived feeds formatted as [`AgentArchiveEntry`] items for
    /// `AgentBridge` and `ArchiveExplorer`.
    pub fn list_archived_feeds(
        &self,
        query: Option<&str>,
        full_media_only: bool,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<AgentArchiveEntry>, String> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.open_rw()?;
        let q = query
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_ascii_lowercase()));

        let mut stmt = conn
            .prepare(
                "SELECT f.url, f.title, f.last_fetched_ts, f.is_full_media,
                        (SELECT COUNT(*) FROM entries e WHERE e.feed_url = f.url) AS entry_count
                 FROM feeds f
                 WHERE f.is_archived = 1
                   AND (?1 = 0 OR f.is_full_media = 1)
                   AND (?2 IS NULL OR LOWER(f.title) LIKE ?2 OR LOWER(f.url) LIKE ?2)
                 ORDER BY COALESCE(f.last_fetched_ts, 0) DESC
                 LIMIT ?3 OFFSET ?4",
            )
            .map_err(|e| format!("Failed to prepare list_archived_feeds: {e}"))?;

        let rows = stmt
            .query_map(
                params![i64::from(full_media_only), q, limit as i64, offset as i64],
                |row| {
                    let url: String = row.get(0)?;
                    let title: String = row.get(1)?;
                    let ts: Option<i64> = row.get(2)?;
                    let is_full_media: bool = row.get::<_, i64>(3)? != 0;
                    let entry_count: i64 = row.get(4)?;
                    let host = url::Url::parse(&url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_string))
                        .unwrap_or_else(|| "rss".to_string());
                    Ok(AgentArchiveEntry {
                        plugin_id: "rss".to_string(),
                        site: "rss".to_string(),
                        container: host,
                        thread_id: url.clone(),
                        url,
                        title,
                        author: None,
                        timestamp_unix: ts.unwrap_or(0),
                        replies_count: entry_count.max(0) as u64,
                        is_full_media_archived: is_full_media,
                        folder_path: Some(self.root_dir.clone()),
                        thumbnail_path: None,
                    })
                },
            )
            .map_err(|e| format!("Failed to query archived feeds: {e}"))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Failed to decode archived feed row: {e}"))?);
        }
        Ok(out)
    }

    /// Searches cached/archived entries by case-insensitive substring match across title,
    /// author, summary, and content_text.
    pub fn search_entries(
        &self,
        query: &str,
        feed_url_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<RssEntry>, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.open_rw()?;
        let pattern = format!("%{}%", trimmed.to_ascii_lowercase());
        let feed_filter = feed_url_filter
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let mut stmt = conn
            .prepare(
                "SELECT feed_url, entry_id, title, author, link, published_ts, summary, content_text, media_url, is_read
                 FROM entries
                 WHERE (?1 IS NULL OR feed_url = ?1)
                   AND (
                       LOWER(title) LIKE ?2
                       OR LOWER(COALESCE(author, '')) LIKE ?2
                       OR LOWER(summary) LIKE ?2
                       OR LOWER(content_text) LIKE ?2
                   )
                 ORDER BY COALESCE(published_ts, 0) DESC, entry_id DESC
                 LIMIT ?3",
            )
            .map_err(|e| format!("Failed to prepare search_entries: {e}"))?;

        let rows = stmt
            .query_map(params![feed_filter, pattern, limit as i64], decode_entry_row)
            .map_err(|e| format!("Failed to query search_entries: {e}"))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("Failed to decode search entry row: {e}"))?);
        }
        Ok(out)
    }

    /// Computes summary counts for settings UI and diagnostics.
    pub fn stats(&self) -> RssStoreStats {
        let Ok(conn) = self.open_rw() else {
            return RssStoreStats::default();
        };
        let subscriptions: i64 = conn
            .query_row("SELECT COUNT(*) FROM subscriptions", [], |r| r.get(0))
            .unwrap_or(0);
        let rolling_feeds: i64 = conn
            .query_row("SELECT COUNT(*) FROM feeds WHERE is_archived = 0", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);
        let archived_feeds: i64 = conn
            .query_row("SELECT COUNT(*) FROM feeds WHERE is_archived = 1", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);
        let total_entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))
            .unwrap_or(0);
        let unread_entries: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM entries WHERE is_read = 0",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        RssStoreStats {
            subscriptions: subscriptions.max(0) as usize,
            rolling_feeds: rolling_feeds.max(0) as usize,
            archived_feeds: archived_feeds.max(0) as usize,
            total_entries: total_entries.max(0) as usize,
            unread_entries: unread_entries.max(0) as usize,
        }
    }

    /// Prunes non-archived rolling feeds older than `archive.rolling_max_age_days` or exceeding
    /// `archive.rolling_max_size_mib`, preserving permanently archived feeds and subscriptions.
    pub fn prune_rolling_cache(
        &self,
        archive: ArchiveSettings,
        now_unix: i64,
    ) -> Result<usize, String> {
        if archive.retention_policy == RetentionPolicy::ArchiveEverything {
            return Ok(0);
        }
        if !self
            .prune_throttle
            .should_run(now_unix, DEFAULT_ROLLING_PRUNE_THROTTLE_SECS)
        {
            return Ok(0);
        }
        let mut conn = self.open_rw()?;
        let mut candidates: Vec<RollingPruneItem> = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT f.url, COALESCE(f.last_fetched_ts, 0),
                            COALESCE((SELECT SUM(LENGTH(e.title) + LENGTH(e.summary) + LENGTH(e.content_text))
                                      FROM entries e WHERE e.feed_url = f.url), 0) AS approx_bytes
                     FROM feeds f
                     WHERE f.is_archived = 0
                       AND NOT EXISTS (SELECT 1 FROM subscriptions s WHERE s.feed_url = f.url)",
                )
                .map_err(|e| format!("Failed to query rolling RSS candidates: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let url: String = row.get(0)?;
                    let ts: i64 = row.get(1)?;
                    let bytes: i64 = row.get(2)?;
                    Ok(RollingPruneItem {
                        key: url,
                        cached_at_unix: ts,
                        byte_len: bytes.max(0) as u64,
                    })
                })
                .map_err(|e| format!("Failed to map rolling RSS candidates: {e}"))?;
            for row in rows.flatten() {
                candidates.push(row);
            }
        }

        let max_bytes = u64::from(archive.rolling_max_size_mib).saturating_mul(1024 * 1024);
        let evict_indices = plan_rolling_evictions(
            &candidates,
            archive.rolling_max_age_days,
            max_bytes,
            now_unix,
        );
        if evict_indices.is_empty() {
            return Ok(0);
        }

        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin RSS prune tx: {e}"))?;
        let mut evicted = 0usize;
        for idx in evict_indices {
            if let Some(item) = candidates.get(idx) {
                let _ = tx.execute("DELETE FROM entries WHERE feed_url = ?1", params![item.key]);
                if let Ok(n) = tx.execute("DELETE FROM feeds WHERE url = ?1", params![item.key]) {
                    evicted = evicted.saturating_add(n);
                }
            }
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit RSS prune tx: {e}"))?;
        Ok(evicted)
    }
}

fn decode_entry_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RssEntry> {
    let feed_url: String = row.get(0)?;
    let entry_id: String = row.get(1)?;
    let key = compute_entry_key(&feed_url, &entry_id);
    Ok(RssEntry {
        key,
        feed_url,
        entry_id,
        title: row.get(2)?,
        author: row.get(3)?,
        link: row.get(4)?,
        published_ts: row.get(5)?,
        summary: row.get(6)?,
        content_text: row.get(7)?,
        media_url: row.get(8)?,
        is_read: row.get::<_, i64>(9)? != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::TestSandbox;

    fn sample_feed(url: &str, title: &str) -> RssFeed {
        RssFeed {
            url: url.to_string(),
            title: title.to_string(),
            site_url: Some("https://blog.rust-lang.org/".to_string()),
            description: Some("Official Rust Blog".to_string()),
            icon_url: None,
            last_fetched_ts: Some(1_700_000_000),
            is_archived: false,
            is_full_media: false,
            etag: Some("\"abc\"".to_string()),
            last_modified: None,
        }
    }

    fn sample_entry(feed_url: &str, id: &str, title: &str, ts: i64) -> RssEntry {
        RssEntry {
            key: compute_entry_key(feed_url, id),
            feed_url: feed_url.to_string(),
            entry_id: id.to_string(),
            title: title.to_string(),
            author: Some("Rust Team".to_string()),
            link: Some(format!("https://blog.rust-lang.org/{id}")),
            published_ts: Some(ts),
            summary: format!("Summary for {title}"),
            content_text: format!("Full article content about {title} in Rust."),
            media_url: Some("https://blog.rust-lang.org/cover.png".to_string()),
            is_read: false,
        }
    }

    #[test]
    fn test_store_wal_and_0600_permissions() {
        let sandbox = TestSandbox::new("rss_store_wal_0600");
        let store = RssStore::new(sandbox.path().to_path_buf());
        let feed_url = "https://blog.rust-lang.org/feed.xml";
        store
            .save_feed_and_entries(&sample_feed(feed_url, "Rust Blog"), &[])
            .expect("save feed");

        let conn = rusqlite::Connection::open(store.db_path()).expect("open db");
        let mode: String = conn
            .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
            .expect("journal_mode");
        assert_eq!(mode.to_ascii_lowercase(), "wal");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perm = std::fs::metadata(store.db_path())
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(perm, 0o600);
        }
    }

    #[test]
    fn test_read_unread_toggle_and_mark_all_read() {
        let sandbox = TestSandbox::new("rss_store_read_toggle");
        let store = RssStore::new(sandbox.path().to_path_buf());
        let feed_url = "https://blog.rust-lang.org/feed.xml";
        let e1 = sample_entry(feed_url, "e1", "Rust 1.90", 1_700_000_100);
        let e2 = sample_entry(feed_url, "e2", "Rust 1.91", 1_700_000_200);
        store
            .save_feed_and_entries(&sample_feed(feed_url, "Rust Blog"), &[e1, e2])
            .expect("save");

        store
            .set_entry_read(feed_url, "e1", true)
            .expect("mark e1 read");
        let (_, loaded) = store
            .load_feed_and_entries(feed_url)
            .expect("load")
            .expect("feed present");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].entry_id, "e2");
        assert!(!loaded[0].is_read);
        assert_eq!(loaded[1].entry_id, "e1");
        assert!(loaded[1].is_read);

        // Re-saving feed must preserve is_read = true on e1
        let e1_refresh = sample_entry(feed_url, "e1", "Rust 1.90 Updated", 1_700_000_100);
        store
            .save_feed_and_entries(&sample_feed(feed_url, "Rust Blog"), &[e1_refresh])
            .expect("resave");
        let (_, reloaded) = store
            .load_feed_and_entries(feed_url)
            .expect("reload")
            .expect("feed");
        let e1_after = reloaded.iter().find(|e| e.entry_id == "e1").expect("e1");
        assert!(e1_after.is_read);
        assert_eq!(e1_after.title, "Rust 1.90 Updated");

        let marked = store.mark_feed_all_read(feed_url).expect("mark all read");
        assert_eq!(marked, 1);
    }

    #[test]
    fn test_two_tier_archive_flags_and_search() {
        let sandbox = TestSandbox::new("rss_store_archive_search");
        let store = RssStore::new(sandbox.path().to_path_buf());
        let feed_url = "https://blog.rust-lang.org/feed.xml";
        let e1 = sample_entry(feed_url, "async-1", "Async Traits Stabilized", 1_700_000_100);
        let e2 = sample_entry(feed_url, "cargo-2", "Cargo Resolver v3", 1_700_000_200);
        store
            .save_feed_and_entries(&sample_feed(feed_url, "Rust Blog"), &[e1, e2])
            .expect("save");

        assert!(
            store
                .list_archived_feeds(None, false, 20, 0)
                .expect("list archived")
                .is_empty()
        );

        store
            .set_feed_archive_flags(feed_url, true, true)
            .expect("archive full media");
        let archived = store
            .list_archived_feeds(Some("rust"), true, 20, 0)
            .expect("list archived");
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].url, feed_url);
        assert!(archived[0].is_full_media_archived);
        assert_eq!(archived[0].replies_count, 2);

        let hits = store
            .search_entries("async traits", None, 10)
            .expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry_id, "async-1");

        store.delete_feed_archive(feed_url).expect("delete");
        assert!(
            store
                .load_feed_and_entries(feed_url)
                .expect("load after delete")
                .is_none()
        );
    }

    #[test]
    fn test_subscriptions_and_all_subscribed_entries() {
        let sandbox = TestSandbox::new("rss_store_subs");
        let store = RssStore::new(sandbox.path().to_path_buf());
        let feed_url = "https://blog.rust-lang.org/feed.xml";
        store
            .upsert_subscription(&FeedSubscription {
                feed_url: feed_url.to_string(),
                title: "Rust Blog".to_string(),
                site_url: Some("https://blog.rust-lang.org/".to_string()),
                category: Some("Tech".to_string()),
                last_fetched_ts: None,
                etag: None,
                last_modified: None,
            })
            .expect("upsert sub");
        store
            .save_feed_and_entries(
                &sample_feed(feed_url, "Rust Blog"),
                &[
                    sample_entry(feed_url, "a", "First", 100),
                    sample_entry(feed_url, "b", "Second", 200),
                ],
            )
            .expect("save");
        store.set_entry_read(feed_url, "b", true).expect("read b");

        let subs = store.list_subscriptions().expect("list subs");
        assert_eq!(subs.len(), 1);
        let all = store
            .load_all_subscribed_entries(false, 50)
            .expect("load all");
        assert_eq!(all.len(), 2);
        let unread = store
            .load_all_subscribed_entries(true, 50)
            .expect("load unread");
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].entry_id, "a");

        store.remove_subscription(feed_url).expect("remove sub");
        assert!(store.list_subscriptions().expect("list empty").is_empty());
    }
}
