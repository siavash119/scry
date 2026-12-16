//! Reusable two-tier SQLite [`DocumentStore`] (`RollingCache` + eviction-exempt `ThreadArchive`)
//! and [`HashedMediaDir`] for isolated per-plugin databases (`<plugin>_store.sqlite`, ADR-0017).
//!
//! Enforces every persistence invariant in one place:
//! - Read-only queries return empty/`None` when `db_path` does not exist on disk (never creating
//!   an empty `.sqlite` file).
//! - Unarchived writes under `RetentionPolicy::ArchivedOnly` return early before opening SQLite.
//! - `RetentionPolicy::ArchiveEverything` auto-promotes saved documents to `archived = 1`, and
//!   upserts preserve `MAX(archived, excluded.archived)` so refreshes never demote an archived doc.
//! - Throttled age/size eviction via [`RollingPruneThrottle`] + [`plan_rolling_evictions`] deletes
//!   only rolling listings and unarchived (`archived = 0`) documents.
//! - [`HashedMediaDir`] centralizes SHA-256 URL hashing, magic-byte verification, and `0600`
//!   atomic writes for plugins that persist local media alongside SQLite.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use scry_core::{ArchiveSettings, RetentionPolicy};
use sha2::{Digest, Sha256};

use crate::rolling_cache::{RollingPruneItem, RollingPruneThrottle, plan_rolling_evictions};
use crate::verified_io::{verify_media_payload, write_atomic_0600};
use crate::{open_sqlite_rw, truncate_agent_snippet};

fn now_unix_i64() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Metadata & payload for saving a document into [`DocumentStore`].
#[derive(Debug, Clone)]
pub struct DocumentWrite<'a> {
    pub doc_key: &'a str,
    pub title: &'a str,
    pub author: &'a str,
    pub url: &'a str,
    pub item_count: usize,
    pub searchable_text: &'a str,
    pub payload_json: &'a str,
    pub extra_meta_json: &'a str,
    pub explicit_archive: bool,
}

/// Loaded document record returned by [`DocumentStore::load_document`].
#[derive(Debug, Clone)]
pub struct StoredDocumentRecord {
    pub doc_key: String,
    pub title: String,
    pub author: String,
    pub url: String,
    pub item_count: usize,
    pub payload_json: String,
    pub extra_meta_json: String,
    pub archived: bool,
    pub cached_at_unix: i64,
}

/// Lightweight summary row returned by [`DocumentStore::list_archived_documents`].
#[derive(Debug, Clone)]
pub struct ArchivedDocumentSummary {
    pub doc_key: String,
    pub title: String,
    pub author: String,
    pub url: String,
    pub item_count: usize,
    pub extra_meta_json: String,
    pub cached_at_unix: i64,
}

/// Local search hit returned by [`DocumentStore::search_documents`].
#[derive(Debug, Clone)]
pub struct DocumentSearchHit {
    pub doc_key: String,
    pub title: String,
    pub author: String,
    pub url: String,
    pub snippet: String,
    pub extra_meta_json: String,
    pub archived: bool,
}

/// Summary statistics for a [`DocumentStore`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DocumentStoreStats {
    pub rolling_listings: usize,
    pub rolling_documents: usize,
    pub archived_documents: usize,
    pub rolling_bytes: u64,
    pub db_bytes: u64,
}

enum DocumentPruneCandidate {
    Document(String),
    Listing(String),
}

/// Reusable two-tier SQLite store (`listings` + `documents`) backed by a plugin's isolated
/// `<plugin>_store.sqlite` file.
#[derive(Debug, Clone)]
pub struct DocumentStore {
    db_path: PathBuf,
    prune_throttle: Arc<RollingPruneThrottle>,
}

impl DocumentStore {
    /// Creates a new [`DocumentStore`] targeting `db_path` (e.g. `<plugin_data_dir>/forum_store.sqlite`).
    pub fn new(db_path: PathBuf) -> Self {
        Self {
            db_path,
            prune_throttle: Arc::new(RollingPruneThrottle::new()),
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn open_conn(&self) -> Result<Connection, String> {
        let conn = open_sqlite_rw(&self.db_path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS scry_listings (
                cache_key TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                cached_at_unix INTEGER NOT NULL,
                last_accessed_unix INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS scry_documents (
                doc_key TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                author TEXT NOT NULL,
                url TEXT NOT NULL,
                item_count INTEGER NOT NULL DEFAULT 0,
                searchable_text TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                extra_meta_json TEXT NOT NULL DEFAULT '{}',
                archived INTEGER NOT NULL DEFAULT 0,
                cached_at_unix INTEGER NOT NULL,
                last_accessed_unix INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_scry_documents_archived_accessed
                ON scry_documents (archived, last_accessed_unix DESC);",
        )
        .map_err(|e| format!("init document store schema ({}): {e}", self.db_path.display()))?;
        Ok(conn)
    }

    /// Saves a JSON-serialized listing page into `RollingCache`. No-op under `ArchivedOnly`.
    pub fn save_listing(
        &self,
        cache_key: &str,
        payload_json: &str,
        archive_settings: &ArchiveSettings,
    ) -> Result<(), String> {
        if archive_settings.retention_policy == RetentionPolicy::ArchivedOnly {
            return Ok(());
        }
        let conn = self.open_conn()?;
        let now = now_unix_i64();
        conn.execute(
            "INSERT INTO scry_listings (cache_key, payload_json, cached_at_unix, last_accessed_unix)
             VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET
               payload_json = excluded.payload_json,
               cached_at_unix = excluded.cached_at_unix,
               last_accessed_unix = excluded.last_accessed_unix",
            params![cache_key, payload_json, now],
        )
        .map_err(|e| format!("save listing {cache_key}: {e}"))?;
        self.maybe_prune_rolling(&conn, archive_settings, false);
        Ok(())
    }

    /// Loads a cached listing JSON payload and timestamp from `RollingCache`, bumping
    /// `last_accessed_unix` on hit. Never creates the SQLite file on miss.
    pub fn load_listing(&self, cache_key: &str) -> Result<Option<(String, i64)>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        let conn = self.open_conn()?;
        let row: Option<(String, i64)> = conn
            .query_row(
                "SELECT payload_json, cached_at_unix FROM scry_listings WHERE cache_key = ?1",
                params![cache_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("load listing {cache_key}: {e}"))?;
        if row.is_some() {
            let _ = conn.execute(
                "UPDATE scry_listings SET last_accessed_unix = ?1 WHERE cache_key = ?2",
                params![now_unix_i64(), cache_key],
            );
        }
        Ok(row)
    }

    /// Saves a document into `RollingCache` or `ThreadArchive` according to `archive_settings` and
    /// `write.explicit_archive`. Returns the resulting persisted `archived` flag.
    pub fn save_document(
        &self,
        write: DocumentWrite<'_>,
        archive_settings: &ArchiveSettings,
    ) -> Result<bool, String> {
        let should_archive = write.explicit_archive
            || archive_settings.retention_policy == RetentionPolicy::ArchiveEverything;
        if !should_archive
            && archive_settings.retention_policy == RetentionPolicy::ArchivedOnly
            && !self.is_document_archived(write.doc_key)?
        {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let now = now_unix_i64();
        let archived_flag: i64 = if should_archive { 1 } else { 0 };
        conn.execute(
            "INSERT INTO scry_documents (
                doc_key, title, author, url, item_count, searchable_text,
                payload_json, extra_meta_json, archived, cached_at_unix, last_accessed_unix
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
             ON CONFLICT(doc_key) DO UPDATE SET
                title = excluded.title,
                author = excluded.author,
                url = excluded.url,
                item_count = excluded.item_count,
                searchable_text = excluded.searchable_text,
                payload_json = excluded.payload_json,
                extra_meta_json = excluded.extra_meta_json,
                archived = MAX(scry_documents.archived, excluded.archived),
                cached_at_unix = excluded.cached_at_unix,
                last_accessed_unix = excluded.last_accessed_unix",
            params![
                write.doc_key,
                write.title,
                write.author,
                write.url,
                write.item_count as i64,
                write.searchable_text,
                write.payload_json,
                write.extra_meta_json,
                archived_flag,
                now,
            ],
        )
        .map_err(|e| format!("save document {}: {e}", write.doc_key))?;
        let final_archived = conn
            .query_row(
                "SELECT archived FROM scry_documents WHERE doc_key = ?1",
                params![write.doc_key],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
            .is_some_and(|v| v != 0);
        self.maybe_prune_rolling(&conn, archive_settings, false);
        Ok(final_archived)
    }

    /// Loads a document record from SQLite and bumps `last_accessed_unix`.
    pub fn load_document(&self, doc_key: &str) -> Result<Option<StoredDocumentRecord>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        let conn = self.open_conn()?;
        let row: Option<StoredDocumentRecord> = conn
            .query_row(
                "SELECT doc_key, title, author, url, item_count, payload_json, extra_meta_json, archived, cached_at_unix
                 FROM scry_documents WHERE doc_key = ?1",
                params![doc_key],
                |r| {
                    Ok(StoredDocumentRecord {
                        doc_key: r.get(0)?,
                        title: r.get(1)?,
                        author: r.get(2)?,
                        url: r.get(3)?,
                        item_count: r.get::<_, i64>(4)?.max(0) as usize,
                        payload_json: r.get(5)?,
                        extra_meta_json: r.get(6)?,
                        archived: r.get::<_, i64>(7)? != 0,
                        cached_at_unix: r.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("load document {doc_key}: {e}"))?;
        if row.is_some() {
            let _ = conn.execute(
                "UPDATE scry_documents SET last_accessed_unix = ?1 WHERE doc_key = ?2",
                params![now_unix_i64(), doc_key],
            );
        }
        Ok(row)
    }

    /// Returns whether `doc_key` is currently persisted with `archived = 1`.
    pub fn is_document_archived(&self, doc_key: &str) -> Result<bool, String> {
        if !self.db_path.is_file() {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let val: Option<i64> = conn
            .query_row(
                "SELECT archived FROM scry_documents WHERE doc_key = ?1",
                params![doc_key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("check archived {doc_key}: {e}"))?;
        Ok(val.is_some_and(|v| v != 0))
    }

    /// Updates the `archived` flag for `doc_key`. Returns `true` if a row was updated.
    pub fn set_document_archived(&self, doc_key: &str, archived: bool) -> Result<bool, String> {
        if !self.db_path.is_file() {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let changed = conn
            .execute(
                "UPDATE scry_documents SET archived = ?1 WHERE doc_key = ?2",
                params![if archived { 1 } else { 0 }, doc_key],
            )
            .map_err(|e| format!("set archived {doc_key}: {e}"))?;
        Ok(changed > 0)
    }

    /// Permanently deletes `doc_key` from SQLite. Returns `true` if a row was deleted.
    pub fn delete_document(&self, doc_key: &str) -> Result<bool, String> {
        if !self.db_path.is_file() {
            return Ok(false);
        }
        let conn = self.open_conn()?;
        let changed = conn
            .execute("DELETE FROM scry_documents WHERE doc_key = ?1", params![doc_key])
            .map_err(|e| format!("delete document {doc_key}: {e}"))?;
        Ok(changed > 0)
    }

    /// Lists archived (`archived = 1`) documents ordered by `cached_at_unix DESC`.
    pub fn list_archived_documents(
        &self,
        limit: usize,
    ) -> Result<Vec<ArchivedDocumentSummary>, String> {
        self.list_archived_documents_filtered(None, limit, 0)
    }

    /// Lists archived (`archived = 1`) documents with optional case-insensitive substring filter
    /// and pagination (`limit`, `offset`).
    pub fn list_archived_documents_filtered(
        &self,
        query: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ArchivedDocumentSummary>, String> {
        if !self.db_path.is_file() || limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.open_conn()?;
        let needle = query
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(|q| format!("%{}%", q.to_ascii_lowercase()));
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<ArchivedDocumentSummary> {
            Ok(ArchivedDocumentSummary {
                doc_key: r.get(0)?,
                title: r.get(1)?,
                author: r.get(2)?,
                url: r.get(3)?,
                item_count: r.get::<_, i64>(4)?.max(0) as usize,
                extra_meta_json: r.get(5)?,
                cached_at_unix: r.get(6)?,
            })
        };
        let mut out = Vec::new();
        if let Some(ref like_pat) = needle {
            let mut stmt = conn
                .prepare(
                    "SELECT doc_key, title, author, url, item_count, extra_meta_json, cached_at_unix
                     FROM scry_documents
                     WHERE archived = 1
                       AND (LOWER(title) LIKE ?1 OR LOWER(author) LIKE ?1 OR LOWER(searchable_text) LIKE ?1 OR LOWER(extra_meta_json) LIKE ?1)
                     ORDER BY cached_at_unix DESC
                     LIMIT ?2 OFFSET ?3",
                )
                .map_err(|e| format!("prepare list archived documents: {e}"))?;
            let rows = stmt
                .query_map(params![like_pat, limit as i64, offset as i64], map_row)
                .map_err(|e| format!("query archived documents: {e}"))?;
            for row in rows.flatten() {
                out.push(row);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT doc_key, title, author, url, item_count, extra_meta_json, cached_at_unix
                     FROM scry_documents
                     WHERE archived = 1
                     ORDER BY cached_at_unix DESC
                     LIMIT ?1 OFFSET ?2",
                )
                .map_err(|e| format!("prepare list archived documents: {e}"))?;
            let rows = stmt
                .query_map(params![limit as i64, offset as i64], map_row)
                .map_err(|e| format!("query archived documents: {e}"))?;
            for row in rows.flatten() {
                out.push(row);
            }
        }
        Ok(out)
    }

    /// Searches local documents (`title`, `author`, `searchable_text`) case-insensitively.
    pub fn search_documents(
        &self,
        query: &str,
        archived_only: bool,
        limit: usize,
    ) -> Result<Vec<DocumentSearchHit>, String> {
        if !self.db_path.is_file() || query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.open_conn()?;
        let needle = format!("%{}%", query.trim().to_ascii_lowercase());
        let sql = if archived_only {
            "SELECT doc_key, title, author, url, searchable_text, extra_meta_json, archived
             FROM scry_documents
             WHERE archived = 1
               AND (LOWER(title) LIKE ?1 OR LOWER(author) LIKE ?1 OR LOWER(searchable_text) LIKE ?1)
             ORDER BY last_accessed_unix DESC
             LIMIT ?2"
        } else {
            "SELECT doc_key, title, author, url, searchable_text, extra_meta_json, archived
             FROM scry_documents
             WHERE LOWER(title) LIKE ?1 OR LOWER(author) LIKE ?1 OR LOWER(searchable_text) LIKE ?1
             ORDER BY archived DESC, last_accessed_unix DESC
             LIMIT ?2"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| format!("prepare search documents: {e}"))?;
        let rows = stmt
            .query_map(params![needle, limit.max(1) as i64], |r| {
                let searchable: String = r.get(4)?;
                Ok(DocumentSearchHit {
                    doc_key: r.get(0)?,
                    title: r.get(1)?,
                    author: r.get(2)?,
                    url: r.get(3)?,
                    snippet: truncate_agent_snippet(&searchable, 220),
                    extra_meta_json: r.get(5)?,
                    archived: r.get::<_, i64>(6)? != 0,
                })
            })
            .map_err(|e| format!("query search documents: {e}"))?;
        let mut out = Vec::new();
        for row in rows.flatten() {
            out.push(row);
        }
        Ok(out)
    }

    /// Deletes all `RollingCache` rows (`scry_listings` and `scry_documents WHERE archived = 0`),
    /// strictly preserving eviction-exempt `archived = 1` documents.
    pub fn clear_rolling_cache(&self) -> Result<usize, String> {
        if !self.db_path.is_file() {
            return Ok(0);
        }
        let conn = self.open_conn()?;
        let deleted_listings = conn
            .execute("DELETE FROM scry_listings", [])
            .map_err(|e| format!("clear rolling listings: {e}"))?;
        let deleted_docs = conn
            .execute("DELETE FROM scry_documents WHERE archived = 0", [])
            .map_err(|e| format!("clear rolling documents: {e}"))?;
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
        Ok(deleted_listings + deleted_docs)
    }

    /// Explicitly runs rolling-cache age/size pruning (bypassing the 30-second throttle).
    pub fn prune_rolling_now(&self, archive_settings: &ArchiveSettings) -> Result<usize, String> {
        if !self.db_path.is_file() {
            return Ok(0);
        }
        let conn = self.open_conn()?;
        Ok(self.maybe_prune_rolling(&conn, archive_settings, true))
    }

    fn maybe_prune_rolling(
        &self,
        conn: &Connection,
        archive_settings: &ArchiveSettings,
        force: bool,
    ) -> usize {
        if archive_settings.retention_policy != RetentionPolicy::RollingWithArchived {
            return 0;
        }
        let now = now_unix_i64();
        if !force && !self.prune_throttle.should_run_default(now) {
            return 0;
        }
        let mut candidates: Vec<DocumentPruneCandidate> = Vec::new();
        let mut entries: Vec<RollingPruneItem> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT doc_key, LENGTH(payload_json) + LENGTH(searchable_text), last_accessed_unix
             FROM scry_documents WHERE archived = 0",
        ) && let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, i64>(2)?,
            ))
        }) {
            for (key, byte_len, cached_at_unix) in rows.flatten() {
                entries.push(RollingPruneItem {
                    key: format!("doc:{key}"),
                    cached_at_unix,
                    byte_len,
                });
                candidates.push(DocumentPruneCandidate::Document(key));
            }
        }
        if let Ok(mut stmt) = conn.prepare(
            "SELECT cache_key, LENGTH(payload_json), last_accessed_unix FROM scry_listings",
        ) && let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?.max(0) as u64,
                r.get::<_, i64>(2)?,
            ))
        }) {
            for (key, byte_len, cached_at_unix) in rows.flatten() {
                entries.push(RollingPruneItem {
                    key: format!("list:{key}"),
                    cached_at_unix,
                    byte_len,
                });
                candidates.push(DocumentPruneCandidate::Listing(key));
            }
        }

        let max_size_bytes =
            u64::from(archive_settings.rolling_max_size_mib).saturating_mul(1024 * 1024);
        let evict_indices = plan_rolling_evictions(
            &entries,
            archive_settings.rolling_max_age_days,
            max_size_bytes,
            now,
        );
        let mut evicted = 0usize;
        for idx in evict_indices {
            let Some(cand) = candidates.get(idx) else {
                continue;
            };
            let res = match cand {
                DocumentPruneCandidate::Document(key) => conn.execute(
                    "DELETE FROM scry_documents WHERE doc_key = ?1 AND archived = 0",
                    params![key],
                ),
                DocumentPruneCandidate::Listing(key) => {
                    conn.execute("DELETE FROM scry_listings WHERE cache_key = ?1", params![key])
                }
            };
            if res.is_ok_and(|n| n > 0) {
                evicted = evicted.saturating_add(1);
            }
        }
        evicted
    }

    /// Returns rolling/archived counts and byte sizes for Settings UI & diagnostics.
    pub fn stats(&self) -> DocumentStoreStats {
        if !self.db_path.is_file() {
            return DocumentStoreStats::default();
        }
        let Ok(conn) = self.open_conn() else {
            return DocumentStoreStats::default();
        };
        let rolling_listings = conn
            .query_row("SELECT COUNT(*) FROM scry_listings", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as usize;
        let rolling_documents = conn
            .query_row(
                "SELECT COUNT(*) FROM scry_documents WHERE archived = 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;
        let archived_documents = conn
            .query_row(
                "SELECT COUNT(*) FROM scry_documents WHERE archived = 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;
        let listing_bytes = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(payload_json)), 0) FROM scry_listings",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        let rolling_doc_bytes = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(payload_json) + LENGTH(searchable_text)), 0)
                 FROM scry_documents WHERE archived = 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        let db_bytes = std::fs::metadata(&self.db_path)
            .map(|m| m.len())
            .unwrap_or(0);
        DocumentStoreStats {
            rolling_listings,
            rolling_documents,
            archived_documents,
            rolling_bytes: listing_bytes.saturating_add(rolling_doc_bytes),
            db_bytes,
        }
    }
}

/// Shared SHA-256 hashed media helper used by `RedditStore`, `RssStore`, and future media-bearing
/// plugins for magic-byte verified `0600` atomic media persistence.
pub struct HashedMediaDir;

impl HashedMediaDir {
    /// Computes a deterministic 24-hex-char SHA-256 prefix and safe filename for `url`.
    pub fn url_hash_and_filename(url: &str) -> (String, String) {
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
        let filename = format!("{hex}.{ext}");
        (hex, filename)
    }

    /// Probes `dir` for any existing verified media file matching `url`'s hash across known
    /// extensions, falling back to the URL-derived extension path.
    pub fn probe_path(dir: &Path, url: &str) -> PathBuf {
        let (url_hash, fallback_filename) = Self::url_hash_and_filename(url);
        for ext in [
            "webp", "jpg", "jpeg", "png", "gif", "bmp", "mp4", "webm", "ogg", "svg",
        ] {
            let candidate = dir.join(format!("{url_hash}.{ext}"));
            if candidate.is_file() {
                return candidate;
            }
        }
        dir.join(fallback_filename)
    }

    /// Verifies `bytes` magic headers and persists atomically with `0600` permissions in `dir`.
    pub fn persist_verified(dir: &Path, url: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let fmt = verify_media_payload(bytes, None)
            .map_err(|e| format!("media verification failed for {url}: {e}"))?;
        let (url_hash, _) = Self::url_hash_and_filename(url);
        let path = dir.join(format!("{url_hash}{}", fmt.dot_extension()));
        write_atomic_0600(&path, bytes)
            .map_err(|e| format!("persist media {}: {e}", path.display()))?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_store_enforces_all_three_retention_policies_and_archived_only_no_file() {
        let sandbox = scry_core::TestSandbox::new("document_store_policies");
        let db_path = sandbox.root().join("sample_store.sqlite");
        let store = DocumentStore::new(db_path.clone());

        // ArchivedOnly: unarchived listing & document writes MUST NOT create the SQLite file.
        let archived_only = ArchiveSettings {
            retention_policy: RetentionPolicy::ArchivedOnly,
            ..ArchiveSettings::default()
        };
        store
            .save_listing("k1", r#"{"ok":true}"#, &archived_only)
            .expect("listing noop");
        let archived = store
            .save_document(
                DocumentWrite {
                    doc_key: "d1",
                    title: "Title",
                    author: "alice",
                    url: "https://example.com/1",
                    item_count: 1,
                    searchable_text: "hello world",
                    payload_json: "{}",
                    extra_meta_json: "{}",
                    explicit_archive: false,
                },
                &archived_only,
            )
            .expect("doc noop");
        assert!(!archived);
        assert!(!db_path.exists(), "ArchivedOnly must not create empty sqlite");

        // RollingWithArchived: writes rolling listing + rolling doc + explicitly archived doc.
        let rolling = ArchiveSettings::default();
        store
            .save_listing("k1", r#"{"items":1}"#, &rolling)
            .expect("save listing");
        store
            .save_document(
                DocumentWrite {
                    doc_key: "d_rolling",
                    title: "Rolling",
                    author: "bob",
                    url: "https://example.com/r",
                    item_count: 2,
                    searchable_text: "rolling body",
                    payload_json: "{}",
                    extra_meta_json: "{}",
                    explicit_archive: false,
                },
                &rolling,
            )
            .expect("save rolling doc");
        store
            .save_document(
                DocumentWrite {
                    doc_key: "d_archived",
                    title: "Archived",
                    author: "carol",
                    url: "https://example.com/a",
                    item_count: 5,
                    searchable_text: "archived body",
                    payload_json: "{}",
                    extra_meta_json: "{}",
                    explicit_archive: true,
                },
                &rolling,
            )
            .expect("save archived doc");

        let stats = store.stats();
        assert_eq!(stats.rolling_listings, 1);
        assert_eq!(stats.rolling_documents, 1);
        assert_eq!(stats.archived_documents, 1);

        // Clear rolling cache removes rolling listing & rolling doc, preserves archived doc.
        let cleared = store.clear_rolling_cache().expect("clear rolling");
        assert_eq!(cleared, 2);
        let stats_after = store.stats();
        assert_eq!(stats_after.rolling_listings, 0);
        assert_eq!(stats_after.rolling_documents, 0);
        assert_eq!(stats_after.archived_documents, 1);
        assert!(store.is_document_archived("d_archived").expect("check"));

        // ArchiveEverything auto-promotes unarchived writes to archived = 1.
        let archive_all = ArchiveSettings {
            retention_policy: RetentionPolicy::ArchiveEverything,
            ..ArchiveSettings::default()
        };
        let promoted = store
            .save_document(
                DocumentWrite {
                    doc_key: "d_auto",
                    title: "Auto",
                    author: "dave",
                    url: "https://example.com/auto",
                    item_count: 3,
                    searchable_text: "auto archived",
                    payload_json: "{}",
                    extra_meta_json: "{}",
                    explicit_archive: false,
                },
                &archive_all,
            )
            .expect("save auto");
        assert!(promoted);
        assert_eq!(store.list_archived_documents(10).expect("list").len(), 2);
    }
}
