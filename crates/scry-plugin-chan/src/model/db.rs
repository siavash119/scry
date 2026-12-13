use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use rusqlite::{params, Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};

use crate::model::api::endpoint::{ChanSite, FOUR_CHAN_SITE_ID, SiteId};
use crate::model::api::post::{LynxChanAttachmentSpec, PostAttachment, Thread};
use crate::model::archive_store::{ArchiveNamingConfig, ArchiveStore};

fn default_record_site() -> String {
    FOUR_CHAN_SITE_ID.to_string()
}

/// Represents a single archived thread indexed in the local SQLite database.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArchivedThreadRecord {
    #[serde(default = "default_record_site")]
    pub site: String,
    pub board: String,
    pub thread_no: u64,
    pub op_time: u64,
    pub last_modified: u64,
    pub subject: Option<String>,
    pub comment: Option<String>,
    pub author: Option<String>,
    pub tripcode: Option<String>,
    pub replies_count: u32,
    pub images_count: u32,
    pub is_closed: bool,
    pub is_sticky: bool,
    pub is_dead: bool,
    pub op_media_tim: Option<u64>,
    pub op_media_filename: Option<String>,
    pub op_media_ext: Option<String>,
    pub op_media_w: Option<u32>,
    pub op_media_h: Option<u32>,
    pub op_media_size: Option<u64>,
    pub op_media_md5: Option<String>,
    #[serde(default)]
    pub op_media_sha256: Option<String>,
    pub folder_path: String,
    pub has_thumbnail: bool,
    pub has_original_media: bool,
    pub is_fully_archived: bool,
    pub scanned_at: u64,
}

/// Formats a Unix epoch timestamp (seconds) into an HTTP-date string (`httpdate::fmt_http_date`).
pub fn format_unix_timestamp(ts: u64) -> String {
    if let Some(dt) = UNIX_EPOCH.checked_add(Duration::from_secs(ts)) {
        httpdate::fmt_http_date(dt)
    } else {
        ts.to_string()
    }
}

impl ArchivedThreadRecord {
    pub fn effective_site(&self) -> &str {
        let s = self.site.trim();
        if s.is_empty() {
            FOUR_CHAN_SITE_ID
        } else {
            s
        }
    }

    /// Constructs a simulated OP `Post` model from this archived thread record.
    pub fn to_op_post(&self) -> crate::model::api::post::Post {
        let site_id = SiteId::parse(self.effective_site()).unwrap_or_else(SiteId::four_chan);
        let attachments = if let Some(ref sha) = self.op_media_sha256
            && !sha.is_empty()
        {
            let ext = self.op_media_ext.as_deref().unwrap_or(".jpg");
            let lynx_site = ChanSite::eight_chan_moe();
            vec![PostAttachment::from_lynxchan_sha256(LynxChanAttachmentSpec {
                site_id: &site_id,
                board: &self.board,
                thread_no: self.thread_no,
                post_time: self.op_time,
                index: 0,
                sha256: sha,
                filename: self.op_media_filename.as_deref().unwrap_or("file"),
                ext,
                mime: None,
                fsize: self.op_media_size.unwrap_or(0),
                w: self.op_media_w,
                h: self.op_media_h,
                tn_w: None,
                tn_h: None,
                spoiler: false,
                remote_url: lynx_site.lynxchan_media_path(sha, ext),
                remote_thumb_url: lynx_site.lynxchan_thumb_path(sha),
            })]
        } else {
            Vec::new()
        };
        let mut post = crate::model::api::post::Post {
            no: self.thread_no,
            resto: 0,
            time: self.op_time,
            now: Some(format_unix_timestamp(self.op_time)),
            name: self.author.clone().unwrap_or_else(|| "Anonymous".to_string()),
            trip: self.tripcode.clone(),
            sub: self.subject.clone(),
            com: self.comment.clone(),
            sticky: if self.is_sticky { Some(1) } else { None },
            closed: if self.is_closed { Some(1) } else { None },
            archived: if self.is_dead { Some(1) } else { None },
            tim: self.op_media_tim,
            filename: self.op_media_filename.clone(),
            ext: self.op_media_ext.clone(),
            w: self.op_media_w,
            h: self.op_media_h,
            fsize: self.op_media_size,
            md5: self.op_media_md5.clone(),
            replies: Some(self.replies_count),
            images: Some(self.images_count),
            attachments,
            site_id: Some(site_id.clone()),
            origin_board: Some(self.board.clone()),
            ..Default::default()
        };
        post.stamp_context(&site_id, &self.board, self.thread_no);
        post
    }
}

/// Statistics and timing summary returned after scanning the local archive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub storage_dir: PathBuf,
    pub db_path: PathBuf,
    pub threads_found: usize,
    pub threads_inserted: usize,
    pub threads_updated: usize,
    pub errors: usize,
    pub duration: Duration,
}

/// Wrapper around a SQLite connection for managing the local thread archive index.
pub struct ArchiveDatabase {
    conn: Connection,
    db_path: PathBuf,
}

impl ArchiveDatabase {
    /// Opens an existing SQLite database at the specified file path or creates it.
    pub fn open(db_path: &Path) -> SqlResult<Self> {
        let conn = scry_runtime::open_sqlite_rw(db_path).map_err(|msg| {
            rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
                Some(msg),
            )
        })?;

        let db = Self {
            conn,
            db_path: db_path.to_path_buf(),
        };
        db.init()?;
        Ok(db)
    }

    /// Opens or creates the SQLite database inside the storage directory (`{storage_dir}/archive.db`).
    pub fn open_or_create(storage_dir: &Path) -> SqlResult<Self> {
        let db_path = storage_dir.join("archive.db");
        Self::open(&db_path)
    }

    /// Initializes the multi-site database schema and indexes (migrating legacy site-less tables if present).
    pub fn init(&self) -> SqlResult<()> {
        let needs_site_migration = self.table_exists_without_column("threads", "site");
        if needs_site_migration {
            let _ = self.conn.execute("ALTER TABLE threads ADD COLUMN is_fully_archived INTEGER NOT NULL DEFAULT 0;", []);
            self.conn.execute_batch(
                r#"
                BEGIN;
                ALTER TABLE threads RENAME TO threads_legacy;
                CREATE TABLE threads (
                    site TEXT NOT NULL DEFAULT '4chan',
                    board TEXT NOT NULL,
                    thread_no INTEGER NOT NULL,
                    op_time INTEGER NOT NULL,
                    last_modified INTEGER NOT NULL,
                    subject TEXT,
                    comment TEXT,
                    author TEXT,
                    tripcode TEXT,
                    replies_count INTEGER NOT NULL,
                    images_count INTEGER NOT NULL,
                    is_closed INTEGER NOT NULL DEFAULT 0,
                    is_sticky INTEGER NOT NULL DEFAULT 0,
                    is_dead INTEGER NOT NULL DEFAULT 0,
                    op_media_tim INTEGER,
                    op_media_filename TEXT,
                    op_media_ext TEXT,
                    op_media_w INTEGER,
                    op_media_h INTEGER,
                    op_media_size INTEGER,
                    op_media_md5 TEXT,
                    op_media_sha256 TEXT,
                    folder_path TEXT NOT NULL,
                    has_thumbnail INTEGER NOT NULL DEFAULT 0,
                    has_original_media INTEGER NOT NULL DEFAULT 0,
                    is_fully_archived INTEGER NOT NULL DEFAULT 0,
                    scanned_at INTEGER NOT NULL,
                    PRIMARY KEY (site, board, thread_no)
                );
                INSERT OR IGNORE INTO threads (
                    site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                )
                SELECT
                    '4chan', board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                FROM threads_legacy;
                DROP TABLE threads_legacy;
                COMMIT;
                "#,
            )?;
        }
        if self.table_exists_without_column("user_posts", "site") {
            self.conn.execute_batch(
                r#"
                BEGIN;
                ALTER TABLE user_posts RENAME TO user_posts_legacy;
                CREATE TABLE user_posts (
                    site TEXT NOT NULL DEFAULT '4chan',
                    board TEXT NOT NULL,
                    thread_no INTEGER NOT NULL,
                    post_no INTEGER NOT NULL,
                    password TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL,
                    PRIMARY KEY (site, board, post_no)
                );
                INSERT OR IGNORE INTO user_posts (site, board, thread_no, post_no, password, created_at)
                SELECT '4chan', board, thread_no, post_no, password, created_at FROM user_posts_legacy;
                DROP TABLE user_posts_legacy;
                COMMIT;
                "#,
            )?;
        }
        if self.table_exists_without_column("post_index", "site") {
            self.conn.execute_batch(
                r#"
                BEGIN;
                ALTER TABLE post_index RENAME TO post_index_legacy;
                CREATE TABLE post_index (
                    site TEXT NOT NULL DEFAULT '4chan',
                    board TEXT NOT NULL,
                    post_no INTEGER NOT NULL,
                    thread_no INTEGER NOT NULL,
                    PRIMARY KEY (site, board, post_no)
                );
                INSERT OR IGNORE INTO post_index (site, board, post_no, thread_no)
                SELECT '4chan', board, post_no, thread_no FROM post_index_legacy;
                DROP TABLE post_index_legacy;
                COMMIT;
                "#,
            )?;
        }

        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS threads (
                site TEXT NOT NULL DEFAULT '4chan',
                board TEXT NOT NULL,
                thread_no INTEGER NOT NULL,
                op_time INTEGER NOT NULL,
                last_modified INTEGER NOT NULL,
                subject TEXT,
                comment TEXT,
                author TEXT,
                tripcode TEXT,
                replies_count INTEGER NOT NULL,
                images_count INTEGER NOT NULL,
                is_closed INTEGER NOT NULL DEFAULT 0,
                is_sticky INTEGER NOT NULL DEFAULT 0,
                is_dead INTEGER NOT NULL DEFAULT 0,
                op_media_tim INTEGER,
                op_media_filename TEXT,
                op_media_ext TEXT,
                op_media_w INTEGER,
                op_media_h INTEGER,
                op_media_size INTEGER,
                op_media_md5 TEXT,
                op_media_sha256 TEXT,
                folder_path TEXT NOT NULL,
                has_thumbnail INTEGER NOT NULL DEFAULT 0,
                has_original_media INTEGER NOT NULL DEFAULT 0,
                is_fully_archived INTEGER NOT NULL DEFAULT 0,
                scanned_at INTEGER NOT NULL,
                PRIMARY KEY (site, board, thread_no)
            );

            CREATE INDEX IF NOT EXISTS idx_threads_site_board ON threads(site, board);
            CREATE INDEX IF NOT EXISTS idx_threads_op_time ON threads(op_time);
            CREATE INDEX IF NOT EXISTS idx_threads_last_modified ON threads(last_modified);
            CREATE INDEX IF NOT EXISTS idx_threads_site_board_op_time ON threads(site, board, op_time DESC);

            CREATE TABLE IF NOT EXISTS user_posts (
                site TEXT NOT NULL DEFAULT '4chan',
                board TEXT NOT NULL,
                thread_no INTEGER NOT NULL,
                post_no INTEGER NOT NULL,
                password TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                PRIMARY KEY (site, board, post_no)
            );

            CREATE INDEX IF NOT EXISTS idx_user_posts_site_thread ON user_posts(site, board, thread_no);

            CREATE TABLE IF NOT EXISTS post_index (
                site TEXT NOT NULL DEFAULT '4chan',
                board TEXT NOT NULL,
                post_no INTEGER NOT NULL,
                thread_no INTEGER NOT NULL,
                PRIMARY KEY (site, board, post_no)
            );

            CREATE INDEX IF NOT EXISTS idx_post_index_site_thread ON post_index(site, board, thread_no);

            CREATE TABLE IF NOT EXISTS http_validators (
                site TEXT NOT NULL,
                url TEXT NOT NULL,
                last_modified TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (site, url)
            );

            CREATE TABLE IF NOT EXISTS extra_flags (
                site TEXT NOT NULL DEFAULT '4chan',
                board TEXT NOT NULL,
                post_no INTEGER NOT NULL,
                region TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (site, board, post_no)
            );
            "#,
        )?;

        let _ = self.conn.execute(
            "ALTER TABLE threads ADD COLUMN op_media_sha256 TEXT;",
            [],
        );
        Ok(())
    }

    /// Persists resolved `ExtraFlag` `||`-joined region chains for `(site, board, post_no)`.
    pub fn upsert_extra_flags(
        &self,
        site: &str,
        board: &str,
        entries: &[(u64, String)],
    ) -> SqlResult<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut stmt = self.conn.prepare(
            "INSERT INTO extra_flags (site, board, post_no, region, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(site, board, post_no) DO UPDATE SET
                region = excluded.region,
                updated_at = excluded.updated_at",
        )?;
        for (post_no, region) in entries {
            if region.trim().is_empty() {
                continue;
            }
            stmt.execute(rusqlite::params![site, board, *post_no as i64, region, now])?;
        }
        Ok(())
    }

    /// Loads persisted `ExtraFlag` `||`-joined region strings for the given `post_nos`.
    pub fn get_extra_flags_for_posts(
        &self,
        site: &str,
        board: &str,
        post_nos: &[u64],
    ) -> HashMap<u64, Vec<String>> {
        let mut out = HashMap::new();
        if post_nos.is_empty() {
            return out;
        }
        for chunk in post_nos.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT post_no, region FROM extra_flags WHERE site = ?1 AND board = ?2 AND post_no IN ({placeholders})"
            );
            let Ok(mut stmt) = self.conn.prepare(&sql) else {
                continue;
            };
            let mut params_vec: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() + 2);
            params_vec.push(rusqlite::types::Value::Text(site.to_string()));
            params_vec.push(rusqlite::types::Value::Text(board.to_string()));
            for &pno in chunk {
                params_vec.push(rusqlite::types::Value::Integer(pno as i64));
            }
            if let Ok(rows) = stmt.query_map(rusqlite::params_from_iter(params_vec), |row| {
                let pno = row.get::<_, i64>(0)?;
                let region = row.get::<_, String>(1)?;
                Ok((pno, region))
            }) {
                for row in rows.flatten() {
                    if row.0 >= 0 {
                        let chain = crate::model::extra_flags::sanitize_region_chain(&row.1);
                        if !chain.is_empty() {
                            out.insert(row.0 as u64, chain);
                        }
                    }
                }
            }
        }
        out
    }

    fn table_exists_without_column(&self, table: &str, column: &str) -> bool {
        let mut stmt = match self
            .conn
            .prepare(&format!("PRAGMA table_info({table});"))
        {
            Ok(s) => s,
            Err(_) => return false,
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) else {
            return false;
        };
        let mut any_col = false;
        let mut has_target = false;
        for col in rows.flatten() {
            any_col = true;
            if col.eq_ignore_ascii_case(column) {
                has_target = true;
            }
        }
        any_col && !has_target
    }

    /// Returns the filesystem path to the active SQLite database file.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Persists the exact verbatim `Last-Modified` HTTP header value for `(site, url)`.
    pub fn upsert_http_validator(
        &self,
        site: &str,
        url: &str,
        last_modified: &str,
    ) -> SqlResult<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let eff_site = normalize_site_key(site);
        self.conn.execute(
            r#"
            INSERT INTO http_validators (site, url, last_modified, updated_at)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(site, url) DO UPDATE SET
                last_modified = excluded.last_modified,
                updated_at = excluded.updated_at;
            "#,
            params![eff_site, url.trim(), last_modified, now],
        )?;
        Ok(())
    }

    /// Loads the verbatim `Last-Modified` HTTP header string previously stored for `(site, url)`.
    pub fn get_http_validator(&self, site: &str, url: &str) -> SqlResult<Option<String>> {
        let eff_site = normalize_site_key(site);
        let mut stmt = self.conn.prepare_cached(
            "SELECT last_modified FROM http_validators WHERE site = ?1 AND url = ?2;",
        )?;
        let mut rows = stmt.query(params![eff_site, url.trim()])?;
        if let Some(row) = rows.next()? {
            let val: String = row.get(0)?;
            Ok((!val.is_empty()).then_some(val))
        } else {
            Ok(None)
        }
    }

    /// Inserts or updates a `(You)` post record in the `user_posts` table for `site`.
    pub fn upsert_user_post_for_site(
        &self,
        site: &str,
        board: &str,
        thread_no: u64,
        post_no: u64,
        password: &str,
    ) -> SqlResult<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let eff_site = normalize_site_key(site);
        let clean_board = board.trim_matches('/');
        self.conn.execute(
            r#"
            INSERT INTO user_posts (site, board, thread_no, post_no, password, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(site, board, post_no) DO UPDATE SET
                thread_no = excluded.thread_no,
                password = CASE WHEN excluded.password != '' THEN excluded.password ELSE user_posts.password END;
            "#,
            params![eff_site, clean_board, thread_no as i64, post_no as i64, password, now],
        )?;
        Ok(())
    }

    /// Inserts or updates a `(You)` post record for the default `"4chan"` site.
    pub fn upsert_user_post(
        &self,
        board: &str,
        thread_no: u64,
        post_no: u64,
        password: &str,
    ) -> SqlResult<()> {
        self.upsert_user_post_for_site(FOUR_CHAN_SITE_ID, board, thread_no, post_no, password)
    }

    /// Removes a `(You)` post record from the `user_posts` table for `site`.
    pub fn remove_user_post_for_site(&self, site: &str, board: &str, post_no: u64) -> SqlResult<()> {
        let eff_site = normalize_site_key(site);
        let clean_board = board.trim_matches('/');
        self.conn.execute(
            "DELETE FROM user_posts WHERE site = ?1 AND board = ?2 AND post_no = ?3;",
            params![eff_site, clean_board, post_no as i64],
        )?;
        Ok(())
    }

    /// Removes a `(You)` post record for the default `"4chan"` site.
    pub fn remove_user_post(&self, board: &str, post_no: u64) -> SqlResult<()> {
        self.remove_user_post_for_site(FOUR_CHAN_SITE_ID, board, post_no)
    }

    /// Returns a map of `post_no -> password` for all `(You)` posts in `(site, board, thread_no)`.
    pub fn get_user_posts_for_thread_site(
        &self,
        site: &str,
        board: &str,
        thread_no: u64,
    ) -> SqlResult<std::collections::HashMap<u64, String>> {
        let eff_site = normalize_site_key(site);
        let clean_board = board.trim_matches('/');
        let mut stmt = self.conn.prepare_cached(
            "SELECT post_no, password FROM user_posts WHERE site = ?1 AND board = ?2 AND (thread_no = ?3 OR post_no = ?3);",
        )?;
        let rows = stmt.query_map(params![eff_site, clean_board, thread_no as i64], |row| {
            let no: i64 = row.get(0)?;
            let pwd: String = row.get(1)?;
            Ok((no as u64, pwd))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows.flatten() {
            map.insert(r.0, r.1);
        }
        Ok(map)
    }

    /// Returns a map of `post_no -> password` for all `(You)` posts in `(board, thread_no)` on `"4chan"`.
    pub fn get_user_posts_for_thread(
        &self,
        board: &str,
        thread_no: u64,
    ) -> SqlResult<std::collections::HashMap<u64, String>> {
        self.get_user_posts_for_thread_site(FOUR_CHAN_SITE_ID, board, thread_no)
    }

    /// Returns a map of `post_no -> password` for all `(You)` posts on `(site, board)`.
    pub fn get_user_posts_for_board_site(
        &self,
        site: &str,
        board: &str,
    ) -> SqlResult<std::collections::HashMap<u64, String>> {
        let eff_site = normalize_site_key(site);
        let clean_board = board.trim_matches('/');
        let mut stmt = self.conn.prepare_cached(
            "SELECT post_no, password FROM user_posts WHERE site = ?1 AND board = ?2;",
        )?;
        let rows = stmt.query_map(params![eff_site, clean_board], |row| {
            let no: i64 = row.get(0)?;
            let pwd: String = row.get(1)?;
            Ok((no as u64, pwd))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows.flatten() {
            map.insert(r.0, r.1);
        }
        Ok(map)
    }

    /// Returns a map of `post_no -> password` for all `(You)` posts on `board` on `"4chan"`.
    pub fn get_user_posts_for_board(
        &self,
        board: &str,
    ) -> SqlResult<std::collections::HashMap<u64, String>> {
        self.get_user_posts_for_board_site(FOUR_CHAN_SITE_ID, board)
    }

    /// Inserts or updates an archived thread record.
    pub fn upsert_thread(&self, record: &ArchivedThreadRecord) -> SqlResult<()> {
        let eff_site = normalize_site_key(&record.site);
        let mut stmt = self.conn.prepare_cached(
            r#"
            INSERT INTO threads (
                site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                replies_count, images_count, is_closed, is_sticky, is_dead,
                op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27
            )
            ON CONFLICT(site, board, thread_no) DO UPDATE SET
                op_time = excluded.op_time,
                last_modified = excluded.last_modified,
                subject = excluded.subject,
                comment = excluded.comment,
                author = excluded.author,
                tripcode = excluded.tripcode,
                replies_count = excluded.replies_count,
                images_count = excluded.images_count,
                is_closed = excluded.is_closed,
                is_sticky = excluded.is_sticky,
                is_dead = excluded.is_dead,
                op_media_tim = excluded.op_media_tim,
                op_media_filename = excluded.op_media_filename,
                op_media_ext = excluded.op_media_ext,
                op_media_w = excluded.op_media_w,
                op_media_h = excluded.op_media_h,
                op_media_size = excluded.op_media_size,
                op_media_md5 = excluded.op_media_md5,
                op_media_sha256 = excluded.op_media_sha256,
                folder_path = excluded.folder_path,
                has_thumbnail = excluded.has_thumbnail,
                has_original_media = excluded.has_original_media,
                is_fully_archived = excluded.is_fully_archived,
                scanned_at = excluded.scanned_at;
            "#,
        )?;

        stmt.execute(params![
            eff_site,
            record.board,
            record.thread_no as i64,
            record.op_time as i64,
            record.last_modified as i64,
            record.subject,
            record.comment,
            record.author,
            record.tripcode,
            record.replies_count,
            record.images_count,
            if record.is_closed { 1 } else { 0 },
            if record.is_sticky { 1 } else { 0 },
            if record.is_dead { 1 } else { 0 },
            record.op_media_tim.map(|v| v as i64),
            record.op_media_filename,
            record.op_media_ext,
            record.op_media_w,
            record.op_media_h,
            record.op_media_size.map(|v| v as i64),
            record.op_media_md5,
            record.op_media_sha256,
            record.folder_path,
            if record.has_thumbnail { 1 } else { 0 },
            if record.has_original_media { 1 } else { 0 },
            if record.is_fully_archived { 1 } else { 0 },
            record.scanned_at as i64,
        ])?;

        Ok(())
    }

    /// Parses a thread from JSON text and upserts it (and all its post IDs in `post_index`) for `site`.
    pub fn upsert_thread_from_json_for_site(
        &self,
        site: &str,
        board: &str,
        thread_no: u64,
        json_content: &str,
        thread_folder: &Path,
        storage_dir: &Path,
    ) -> Result<ArchivedThreadRecord, String> {
        let default_naming = ArchiveNamingConfig::default();
        self.upsert_thread_from_json_for_site_with_naming(
            site,
            board,
            thread_no,
            json_content,
            thread_folder,
            storage_dir,
            &default_naming,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_thread_from_json_for_site_with_naming(
        &self,
        site: &str,
        board: &str,
        thread_no: u64,
        json_content: &str,
        thread_folder: &Path,
        storage_dir: &Path,
        naming: &ArchiveNamingConfig,
    ) -> Result<ArchivedThreadRecord, String> {
        let eff_site = normalize_site_key(site);
        let thread: Thread = serde_json::from_str(json_content).map_err(|e| {
            format!(
                "Failed to parse thread JSON for {}:/{}/{}: {}",
                eff_site, board, thread_no, e
            )
        })?;

        let record = create_thread_record_for_site(
            &eff_site,
            board,
            &thread,
            thread_folder,
            storage_dir,
            naming,
        )?;
        self.upsert_thread(&record).map_err(|e| {
            format!(
                "Database upsert error for {}:/{}/{}: {}",
                eff_site, board, thread_no, e
            )
        })?;
        self.upsert_post_index_for_thread_site(&eff_site, &record.board, record.thread_no, &thread)
            .map_err(|e| {
                format!(
                    "Post index upsert error for {}:/{}/{}: {}",
                    eff_site, board, thread_no, e
                )
            })?;

        Ok(record)
    }

    /// Parses a thread from JSON text and upserts it for the default `"4chan"` site.
    pub fn upsert_thread_from_json(
        &self,
        board: &str,
        thread_no: u64,
        json_content: &str,
        thread_folder: &Path,
        storage_dir: &Path,
    ) -> Result<ArchivedThreadRecord, String> {
        self.upsert_thread_from_json_for_site(
            FOUR_CHAN_SITE_ID,
            board,
            thread_no,
            json_content,
            thread_folder,
            storage_dir,
        )
    }

    /// Batch-inserts `(site, board, post_no) -> thread_no` mappings into `post_index` for all posts in `thread`.
    pub fn upsert_post_index_for_thread_site(
        &self,
        site: &str,
        board: &str,
        thread_no: u64,
        thread: &Thread,
    ) -> SqlResult<()> {
        let eff_site = normalize_site_key(site);
        let clean = board.trim_matches('/').to_lowercase();
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                r#"
                INSERT INTO post_index (site, board, post_no, thread_no)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(site, board, post_no) DO UPDATE SET thread_no = excluded.thread_no;
                "#,
            )?;
            for post in &thread.posts {
                if post.no > 0 {
                    stmt.execute(params![
                        &eff_site,
                        &clean,
                        post.no as i64,
                        thread_no as i64
                    ])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn upsert_post_index_for_thread(
        &self,
        board: &str,
        thread_no: u64,
        thread: &Thread,
    ) -> SqlResult<()> {
        self.upsert_post_index_for_thread_site(FOUR_CHAN_SITE_ID, board, thread_no, thread)
    }

    /// Looks up the parent `thread_no` for `(site, board, post_no)` in SQLite `post_index`.
    pub fn lookup_thread_no_for_post_site(
        &self,
        site: &str,
        board: &str,
        post_no: u64,
    ) -> SqlResult<Option<u64>> {
        let eff_site = normalize_site_key(site);
        let clean = board.trim_matches('/').to_lowercase();
        let raw_no = crate::model::api::post::decode_archive_subpost_key(post_no)
            .map(|(n, _)| n)
            .unwrap_or(post_no);
        let mut stmt = self.conn.prepare_cached(
            "SELECT thread_no FROM post_index WHERE site = ?1 AND board = ?2 AND post_no = ?3;",
        )?;
        let mut rows = stmt.query(params![eff_site, clean, raw_no as i64])?;
        if let Some(row) = rows.next()? {
            let t_no: i64 = row.get(0)?;
            Ok((t_no > 0).then_some(t_no as u64))
        } else {
            Ok(None)
        }
    }

    pub fn lookup_thread_no_for_post(&self, board: &str, post_no: u64) -> SqlResult<Option<u64>> {
        self.lookup_thread_no_for_post_site(FOUR_CHAN_SITE_ID, board, post_no)
    }

    /// Retrieves an archived thread by `(site, board, thread_no)`.
    pub fn get_thread_for_site(
        &self,
        site: &str,
        board: &str,
        thread_no: u64,
    ) -> SqlResult<Option<ArchivedThreadRecord>> {
        let eff_site = normalize_site_key(site);
        let clean = board.trim_matches('/').to_lowercase();
        let mut stmt = self.conn.prepare(
            r#"
            SELECT
                site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                replies_count, images_count, is_closed, is_sticky, is_dead,
                op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
            FROM threads
            WHERE site = ?1 AND board = ?2 AND thread_no = ?3;
            "#,
        )?;

        let mut rows = stmt.query(params![eff_site, clean, thread_no as i64])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_thread_record(row)?))
        } else {
            Ok(None)
        }
    }

    /// Retrieves an archived thread on `"4chan"` by its board and thread number.
    pub fn get_thread(&self, board: &str, thread_no: u64) -> SqlResult<Option<ArchivedThreadRecord>> {
        self.get_thread_for_site(FOUR_CHAN_SITE_ID, board, thread_no)
    }

    /// Queries archived threads optionally filtered by `site` and/or `board`, sorted by newest bump time (`last_modified DESC`).
    pub fn list_threads_filtered(
        &self,
        site: Option<&str>,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> SqlResult<Vec<ArchivedThreadRecord>> {
        let limit_val = limit.unwrap_or(100) as i64;
        let offset_val = offset.unwrap_or(0) as i64;
        let clean_site = site
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(normalize_site_key);
        let clean_board = board
            .map(|b| b.trim_matches('/').to_lowercase())
            .filter(|b| !b.is_empty());

        let mut results = Vec::new();
        match (clean_site, clean_board) {
            (Some(s), Some(b)) => {
                let mut stmt = self.conn.prepare(
                    r#"
                    SELECT
                        site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                        replies_count, images_count, is_closed, is_sticky, is_dead,
                        op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                        op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                    FROM threads
                    WHERE site = ?1 AND board = ?2
                    ORDER BY last_modified DESC
                    LIMIT ?3 OFFSET ?4;
                    "#,
                )?;
                let rows = stmt.query_map(params![s, b, limit_val, offset_val], row_to_thread_record)?;
                for row in rows {
                    results.push(row?);
                }
            }
            (Some(s), None) => {
                let mut stmt = self.conn.prepare(
                    r#"
                    SELECT
                        site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                        replies_count, images_count, is_closed, is_sticky, is_dead,
                        op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                        op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                    FROM threads
                    WHERE site = ?1
                    ORDER BY last_modified DESC
                    LIMIT ?2 OFFSET ?3;
                    "#,
                )?;
                let rows = stmt.query_map(params![s, limit_val, offset_val], row_to_thread_record)?;
                for row in rows {
                    results.push(row?);
                }
            }
            (None, Some(b)) => {
                let mut stmt = self.conn.prepare(
                    r#"
                    SELECT
                        site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                        replies_count, images_count, is_closed, is_sticky, is_dead,
                        op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                        op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                    FROM threads
                    WHERE board = ?1
                    ORDER BY last_modified DESC
                    LIMIT ?2 OFFSET ?3;
                    "#,
                )?;
                let rows = stmt.query_map(params![b, limit_val, offset_val], row_to_thread_record)?;
                for row in rows {
                    results.push(row?);
                }
            }
            (None, None) => {
                let mut stmt = self.conn.prepare(
                    r#"
                    SELECT
                        site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                        replies_count, images_count, is_closed, is_sticky, is_dead,
                        op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                        op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                    FROM threads
                    ORDER BY last_modified DESC
                    LIMIT ?1 OFFSET ?2;
                    "#,
                )?;
                let rows = stmt.query_map(params![limit_val, offset_val], row_to_thread_record)?;
                for row in rows {
                    results.push(row?);
                }
            }
        }

        Ok(results)
    }

    /// Queries archived threads across all sites (or filtered by board), sorted by newest bump time (`last_modified DESC`).
    pub fn list_threads(
        &self,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> SqlResult<Vec<ArchivedThreadRecord>> {
        self.list_threads_filtered(None, board, limit, offset)
    }

    /// Searches archived threads by query across subject, comment, author, and thread number.
    pub fn search_threads(
        &self,
        query: &str,
        board: Option<&str>,
        limit: Option<usize>,
    ) -> SqlResult<Vec<ArchivedThreadRecord>> {
        let pattern = format!("%{}%", query.trim());
        let limit_val = limit.unwrap_or(50) as i64;

        let mut results = Vec::new();
        if let Some(b) = board {
            let clean = b.trim_matches('/').to_lowercase();
            let mut stmt = self.conn.prepare(
                r#"
                SELECT
                    site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                FROM threads
                WHERE board = ?1 AND (
                    site LIKE ?2 OR board LIKE ?2 OR subject LIKE ?2 OR comment LIKE ?2 OR author LIKE ?2 OR CAST(thread_no AS TEXT) LIKE ?2
                )
                ORDER BY last_modified DESC
                LIMIT ?3;
                "#,
            )?;
            let rows = stmt.query_map(params![clean, pattern, limit_val], row_to_thread_record)?;
            for row in rows {
                results.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT
                    site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                FROM threads
                WHERE (
                    site LIKE ?1 OR board LIKE ?1 OR subject LIKE ?1 OR comment LIKE ?1 OR author LIKE ?1 OR CAST(thread_no AS TEXT) LIKE ?1
                )
                ORDER BY last_modified DESC
                LIMIT ?2;
                "#,
            )?;
            let rows = stmt.query_map(params![pattern, limit_val], row_to_thread_record)?;
            for row in rows {
                results.push(row?);
            }
        }

        Ok(results)
    }

    /// Counts total archived threads, optionally filtered by board.
    pub fn count_threads(&self, board: Option<&str>) -> SqlResult<usize> {
        if let Some(b) = board {
            let clean = b.trim_matches('/').to_lowercase();
            let mut stmt = self.conn.prepare("SELECT COUNT(*) FROM threads WHERE board = ?1;")?;
            let count: i64 = stmt.query_row(params![clean], |r| r.get(0))?;
            Ok(count as usize)
        } else {
            let mut stmt = self.conn.prepare("SELECT COUNT(*) FROM threads;")?;
            let count: i64 = stmt.query_row([], |r| r.get(0))?;
            Ok(count as usize)
        }
    }

    /// Returns a sorted list of all distinct site IDs indexed in the database.
    pub fn list_sites(&self) -> SqlResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT site FROM threads ORDER BY site ASC;")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut sites = Vec::new();
        for r in rows {
            let norm = normalize_site_key(&r?);
            if !sites.contains(&norm) {
                sites.push(norm);
            }
        }
        sites.sort();
        Ok(sites)
    }

    /// Returns a list of all distinct board codes indexed in the database (optionally scoped to `site`).
    pub fn list_boards_for_site(&self, site: Option<&str>) -> SqlResult<Vec<String>> {
        if let Some(s) = site.map(str::trim).filter(|s| !s.is_empty()) {
            let eff_site = normalize_site_key(s);
            let mut stmt = self
                .conn
                .prepare("SELECT DISTINCT board FROM threads WHERE site = ?1 ORDER BY board ASC;")?;
            let rows = stmt.query_map(params![eff_site], |r| r.get(0))?;
            let mut boards = Vec::new();
            for r in rows {
                boards.push(r?);
            }
            Ok(boards)
        } else {
            self.list_boards()
        }
    }

    /// Returns a list of all distinct board codes indexed in the database.
    pub fn list_boards(&self) -> SqlResult<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT board FROM threads ORDER BY board ASC;")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        let mut boards = Vec::new();
        for r in rows {
            boards.push(r?);
        }
        Ok(boards)
    }

    /// Deletes a thread entry (and its `post_index` rows) for `(site, board, thread_no)` from the database.
    pub fn delete_thread_for_site(&self, site: &str, board: &str, thread_no: u64) -> SqlResult<bool> {
        let eff_site = normalize_site_key(site);
        let clean = board.trim_matches('/').to_lowercase();
        let _ = self.conn.execute(
            "DELETE FROM post_index WHERE site = ?1 AND board = ?2 AND thread_no = ?3;",
            params![&eff_site, &clean, thread_no as i64],
        )?;
        let rows_affected = self.conn.execute(
            "DELETE FROM threads WHERE site = ?1 AND board = ?2 AND thread_no = ?3;",
            params![eff_site, clean, thread_no as i64],
        )?;
        Ok(rows_affected > 0)
    }

    /// Deletes a thread entry on `"4chan"` from the database.
    pub fn delete_thread(&self, board: &str, thread_no: u64) -> SqlResult<bool> {
        self.delete_thread_for_site(FOUR_CHAN_SITE_ID, board, thread_no)
    }

    /// Scans the entire local archive storage directory and indexes all found `thread.json` archives.
    pub fn rescan_archive(&mut self, storage_dir: &Path, clean_rebuild: bool) -> Result<ScanReport, String> {
        let default_naming = ArchiveNamingConfig::default();
        self.rescan_archive_with_naming(storage_dir, clean_rebuild, &default_naming)
    }

    pub fn rescan_archive_with_naming(
        &mut self,
        storage_dir: &Path,
        clean_rebuild: bool,
        naming: &ArchiveNamingConfig,
    ) -> Result<ScanReport, String> {
        let start_time = Instant::now();

        if !storage_dir.exists() {
            let _ = std::fs::create_dir_all(storage_dir);
        }

        if clean_rebuild {
            self.conn
                .execute_batch("DELETE FROM post_index; DELETE FROM threads;")
                .map_err(|e| format!("Failed to clear threads table for rebuild: {}", e))?;
        }

        let thread_dirs = ArchiveStore::find_archived_thread_folders_with_site(storage_dir);
        let mut report = ScanReport {
            storage_dir: storage_dir.to_path_buf(),
            db_path: self.db_path.clone(),
            threads_found: thread_dirs.len(),
            threads_inserted: 0,
            threads_updated: 0,
            errors: 0,
            duration: Duration::ZERO,
        };

        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("Failed to begin database transaction: {}", e))?;

        let mut upsert_stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO threads (
                    site, board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, op_media_sha256, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27
                )
                ON CONFLICT(site, board, thread_no) DO UPDATE SET
                    op_time = excluded.op_time,
                    last_modified = excluded.last_modified,
                    subject = excluded.subject,
                    comment = excluded.comment,
                    author = excluded.author,
                    tripcode = excluded.tripcode,
                    replies_count = excluded.replies_count,
                    images_count = excluded.images_count,
                    is_closed = excluded.is_closed,
                    is_sticky = excluded.is_sticky,
                    is_dead = excluded.is_dead,
                    op_media_tim = excluded.op_media_tim,
                    op_media_filename = excluded.op_media_filename,
                    op_media_ext = excluded.op_media_ext,
                    op_media_w = excluded.op_media_w,
                    op_media_h = excluded.op_media_h,
                    op_media_size = excluded.op_media_size,
                    op_media_md5 = excluded.op_media_md5,
                    op_media_sha256 = excluded.op_media_sha256,
                    folder_path = excluded.folder_path,
                    has_thumbnail = excluded.has_thumbnail,
                    has_original_media = excluded.has_original_media,
                    is_fully_archived = excluded.is_fully_archived,
                    scanned_at = excluded.scanned_at;
                "#,
            )
            .map_err(|e| format!("Failed to prepare SQL statement: {}", e))?;

        let mut check_stmt = tx
            .prepare_cached("SELECT 1 FROM threads WHERE site = ?1 AND board = ?2 AND thread_no = ?3;")
            .map_err(|e| format!("Failed to prepare check statement: {}", e))?;

        let mut post_idx_stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO post_index (site, board, post_no, thread_no)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(site, board, post_no) DO UPDATE SET thread_no = excluded.thread_no;
                "#,
            )
            .map_err(|e| format!("Failed to prepare post_index statement: {}", e))?;

        for (site_id, board, folder) in thread_dirs {
            let json_file = folder.join("thread.json");
            let content = match std::fs::read_to_string(&json_file) {
                Ok(c) => c,
                Err(err) => {
                    tracing::warn!(file = %json_file.display(), error = %err, "Could not read thread.json");
                    report.errors += 1;
                    continue;
                }
            };

            let thread: Thread = match serde_json::from_str(&content) {
                Ok(t) => t,
                Err(err) => {
                    tracing::warn!(file = %json_file.display(), error = %err, "Malformed thread.json");
                    report.errors += 1;
                    continue;
                }
            };

            let record = match create_thread_record_for_site(
                site_id.as_str(),
                &board,
                &thread,
                &folder,
                storage_dir,
                naming,
            ) {
                Ok(r) => r,
                Err(err) => {
                    tracing::warn!(file = %json_file.display(), error = %err, "Failed to create thread record");
                    report.errors += 1;
                    continue;
                }
            };

            let exists = check_stmt
                .exists(params![&record.site, &record.board, record.thread_no as i64])
                .unwrap_or(false);

            let exec_res = upsert_stmt.execute(params![
                record.site,
                record.board,
                record.thread_no as i64,
                record.op_time as i64,
                record.last_modified as i64,
                record.subject,
                record.comment,
                record.author,
                record.tripcode,
                record.replies_count,
                record.images_count,
                if record.is_closed { 1 } else { 0 },
                if record.is_sticky { 1 } else { 0 },
                if record.is_dead { 1 } else { 0 },
                record.op_media_tim.map(|v| v as i64),
                record.op_media_filename,
                record.op_media_ext,
                record.op_media_w,
                record.op_media_h,
                record.op_media_size.map(|v| v as i64),
                record.op_media_md5,
                record.op_media_sha256,
                record.folder_path,
                if record.has_thumbnail { 1 } else { 0 },
                if record.has_original_media { 1 } else { 0 },
                if record.is_fully_archived { 1 } else { 0 },
                record.scanned_at as i64,
            ]);

            match exec_res {
                Ok(_) => {
                    for post in &thread.posts {
                        if post.no > 0 {
                            let _ = post_idx_stmt.execute(params![
                                &record.site,
                                &record.board,
                                post.no as i64,
                                record.thread_no as i64,
                            ]);
                        }
                    }
                    if exists {
                        report.threads_updated += 1;
                    } else {
                        report.threads_inserted += 1;
                    }
                }
                Err(e) => {
                    tracing::warn!(site = %record.site, board = %record.board, thread_no = record.thread_no, error = %e, "SQL execution failed");
                    report.errors += 1;
                }
            }
        }

        drop(post_idx_stmt);
        drop(upsert_stmt);
        drop(check_stmt);

        tx.commit()
            .map_err(|e| format!("Failed to commit database transaction: {}", e))?;

        report.duration = start_time.elapsed();
        Ok(report)
    }
}

fn normalize_site_key(site: &str) -> String {
    let trimmed = site.trim();
    if trimmed.is_empty() {
        FOUR_CHAN_SITE_ID.to_string()
    } else {
        trimmed.to_ascii_lowercase()
    }
}

fn create_thread_record_for_site(
    site: &str,
    board: &str,
    thread: &Thread,
    thread_folder: &Path,
    storage_dir: &Path,
    naming: &ArchiveNamingConfig,
) -> Result<ArchivedThreadRecord, String> {
    let op = thread
        .posts
        .first()
        .ok_or_else(|| "Thread contains no posts".to_string())?;

    let eff_site = normalize_site_key(site);
    let clean_board = board.trim_matches('/').to_lowercase();
    let thread_no = op.no;
    let op_time = op.time;
    let last_modified = thread.posts.iter().map(|p| p.time).max().unwrap_or(op_time);

    let subject = op.clean_sub().or_else(|| op.sub.clone()).filter(|s| !s.trim().is_empty());
    let comment = if op.com.is_some() {
        let clean = op.clean_comment();
        if clean.trim().is_empty() {
            None
        } else {
            Some(clean)
        }
    } else {
        None
    };

    let author = if op.name.trim().is_empty() || op.name == "Anonymous" {
        None
    } else {
        Some(op.clean_name())
    };

    let tripcode = op.trip.clone().filter(|t| !t.trim().is_empty());
    let replies_count = thread.posts.len().saturating_sub(1) as u32;
    let images_count = thread.posts.iter().filter(|p| p.has_file()).count() as u32;

    let is_closed = op.is_closed();
    let is_sticky = op.is_sticky();
    let is_dead = thread.is_dead();

    let op_atts = op.effective_attachments();
    let op_primary = op_atts.first();

    let op_media_tim = op.tim;
    let op_media_filename = op_primary
        .map(|a| a.filename.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| op.clean_filename())
        .or_else(|| op.filename.clone());
    let op_media_ext = op_primary
        .map(|a| a.ext.clone())
        .or_else(|| op.ext.clone());
    let op_media_w = op_primary.and_then(|a| a.w).or(op.w);
    let op_media_h = op_primary.and_then(|a| a.h).or(op.h);
    let op_media_size = op_primary
        .map(|a| a.fsize)
        .filter(|&s| s > 0)
        .or(op.fsize);
    let op_media_md5 = op_primary
        .and_then(|a| a.md5.clone())
        .or_else(|| op.md5.clone());
    let op_media_sha256 = op_primary.and_then(|a| a.sha256.clone());

    let folder_path = match thread_folder.strip_prefix(storage_dir) {
        Ok(rel) => rel.to_string_lossy().to_string(),
        Err(_) => thread_folder.to_string_lossy().to_string(),
    };

    let thumbs_dir = thread_folder.join("thumbnails");
    let has_thumbnail = if let Some(att) = op_primary {
        let canonical_stem = att.thumb_stem();
        let templated_stem = naming.format_attachment_thumb_stem(op.no, att);
        [".jpg", ".webp", ".png", ".gif", ".bmp"].iter().any(|ext| {
            thumbs_dir.join(format!("{templated_stem}{ext}")).exists()
                || thumbs_dir.join(format!("{canonical_stem}{ext}")).exists()
        }) || op_media_tim.is_some_and(|tim| thumbs_dir.join(format!("{tim}.jpg")).exists())
    } else {
        false
    };

    let attachment_exists_on_disk = |post_no: u64, att: &PostAttachment| -> bool {
        let templated_fname = naming.format_attachment_filename(post_no, att);
        if ArchiveStore::is_real_attachment_file(&thread_folder.join(&templated_fname)) {
            return true;
        }
        let canonical_fname = att.original_filename();
        templated_fname != canonical_fname
            && ArchiveStore::is_real_attachment_file(&thread_folder.join(&canonical_fname))
    };

    let has_original_media = op_primary.is_some_and(|att| attachment_exists_on_disk(op.no, att));

    let all_attachments: Vec<(u64, PostAttachment)> = thread
        .posts
        .iter()
        .filter(|p| p.has_file())
        .flat_map(|p| {
            let p_no = p.no;
            p.effective_attachments()
                .into_owned()
                .into_iter()
                .map(move |att| (p_no, att))
        })
        .collect();
    let is_fully_archived = !all_attachments.is_empty()
        && all_attachments
            .iter()
            .all(|(p_no, att)| attachment_exists_on_disk(*p_no, att));

    let scanned_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    Ok(ArchivedThreadRecord {
        site: eff_site,
        board: clean_board,
        thread_no,
        op_time,
        last_modified,
        subject,
        comment,
        author,
        tripcode,
        replies_count,
        images_count,
        is_closed,
        is_sticky,
        is_dead,
        op_media_tim,
        op_media_filename,
        op_media_ext,
        op_media_w,
        op_media_h,
        op_media_size,
        op_media_md5,
        op_media_sha256,
        folder_path,
        has_thumbnail,
        has_original_media,
        is_fully_archived,
        scanned_at,
    })
}

/// Recursively scans `storage_dir` to find all directories containing `thread.json`.
/// Extracts `(board_code, thread_dir)` based on the path structure relative to `storage_dir`.
pub fn find_archived_thread_folders(storage_dir: &Path) -> Vec<(String, PathBuf)> {
    ArchiveStore::new(storage_dir).find_archived_thread_folders()
}

fn row_to_thread_record(row: &rusqlite::Row<'_>) -> SqlResult<ArchivedThreadRecord> {
    Ok(ArchivedThreadRecord {
        site: row.get(0)?,
        board: row.get(1)?,
        thread_no: row.get::<_, i64>(2)? as u64,
        op_time: row.get::<_, i64>(3)? as u64,
        last_modified: row.get::<_, i64>(4)? as u64,
        subject: row.get(5)?,
        comment: row.get(6)?,
        author: row.get(7)?,
        tripcode: row.get(8)?,
        replies_count: row.get(9)?,
        images_count: row.get(10)?,
        is_closed: row.get::<_, i32>(11)? != 0,
        is_sticky: row.get::<_, i32>(12)? != 0,
        is_dead: row.get::<_, i32>(13)? != 0,
        op_media_tim: row.get::<_, Option<i64>>(14)?.map(|v| v as u64),
        op_media_filename: row.get(15)?,
        op_media_ext: row.get(16)?,
        op_media_w: row.get(17)?,
        op_media_h: row.get(18)?,
        op_media_size: row.get::<_, Option<i64>>(19)?.map(|v| v as u64),
        op_media_md5: row.get(20)?,
        op_media_sha256: row.get(21)?,
        folder_path: row.get(22)?,
        has_thumbnail: row.get::<_, i32>(23)? != 0,
        has_original_media: row.get::<_, i32>(24)? != 0,
        is_fully_archived: row.get::<_, i32>(25)? != 0,
        scanned_at: row.get::<_, i64>(26)? as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_archive_db_open_and_upsert_thread() {
        let temp_dir = crate::model::settings::TestSandbox::new("db_open_upsert");

        let db = ArchiveDatabase::open_or_create(&temp_dir).expect("Failed to open database");
        assert!(temp_dir.join("archive.db").exists());

        let record = ArchivedThreadRecord {
            site: "4chan".to_string(),
            board: "g".to_string(),
            thread_no: 1234567,
            op_time: 1700000000,
            last_modified: 1700003600,
            subject: Some("Daily Rust Thread".to_string()),
            comment: Some("Discuss Rust development and async iced.".to_string()),
            author: Some("Ferris".to_string()),
            tripcode: Some("!xyz123".to_string()),
            replies_count: 42,
            images_count: 10,
            is_closed: false,
            is_sticky: true,
            is_dead: false,
            op_media_tim: Some(1700000000123),
            op_media_filename: Some("rust_logo".to_string()),
            op_media_ext: Some(".png".to_string()),
            op_media_w: Some(1920),
            op_media_h: Some(1080),
            op_media_size: Some(1048576),
            op_media_md5: Some("abc123xyz==".to_string()),
            op_media_sha256: None,
            folder_path: "4chan/g/2023-11/1234567".to_string(),
            has_thumbnail: true,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700010000,
        };

        db.upsert_thread(&record).expect("Failed to upsert thread");

        let fetched = db
            .get_thread("g", 1234567)
            .expect("Query failed")
            .expect("Thread not found");
        assert_eq!(fetched.subject, Some("Daily Rust Thread".to_string()));
        assert_eq!(fetched.replies_count, 42);
        assert!(fetched.is_sticky);
        assert!(!fetched.is_dead);

        // Update thread
        let mut updated = record.clone();
        updated.replies_count = 50;
        updated.is_closed = true;
        db.upsert_thread(&updated).expect("Failed to update thread");

        let fetched2 = db
            .get_thread("g", 1234567)
            .expect("Query failed")
            .expect("Thread not found");
        assert_eq!(fetched2.replies_count, 50);
        assert!(fetched2.is_closed);
    }

    #[test]
    fn test_archive_db_rescan_archive_folders() {
        let temp_dir = crate::model::settings::TestSandbox::new("db_rescan");

        // 1. Create fake archive folder structure
        let thread_dir_g = temp_dir.join("4chan").join("g").join("2024-01").join("1001");
        std::fs::create_dir_all(thread_dir_g.join("thumbnails")).unwrap();
        let raw_g = r#"{
            "posts": [
                {
                    "no": 1001,
                    "time": 1704067200,
                    "name": "Anonymous",
                    "sub": "First /g/ thread",
                    "com": "Welcome to 2024 technology thread",
                    "tim": 1704067200500,
                    "ext": ".jpg",
                    "filename": "desk",
                    "w": 800,
                    "h": 600,
                    "fsize": 204800
                },
                {
                    "no": 1002,
                    "time": 1704067500,
                    "name": "Anon2",
                    "com": "Happy new year!"
                }
            ]
        }"#;
        std::fs::write(thread_dir_g.join("thread.json"), raw_g).unwrap();
        // Fake thumbnail
        std::fs::write(thread_dir_g.join("thumbnails").join("1704067200500s.jpg"), "fake_img").unwrap();

        // Second thread under /v/
        let thread_dir_v = temp_dir.join("4chan").join("v").join("2024-02").join("2002");
        std::fs::create_dir_all(&thread_dir_v).unwrap();
        let raw_v = r#"{
            "posts": [
                {
                    "no": 2002,
                    "time": 1706745600,
                    "name": "Gamer",
                    "sub": "Vidya General",
                    "com": "What are you playing?",
                    "closed": 1
                }
            ]
        }"#;
        std::fs::write(thread_dir_v.join("thread.json"), raw_v).unwrap();

        let mut db = ArchiveDatabase::open_or_create(&temp_dir).unwrap();
        let report = db.rescan_archive(&temp_dir, false).unwrap();

        assert_eq!(report.threads_found, 2);
        assert_eq!(report.threads_inserted, 2);
        assert_eq!(report.errors, 0);

        let g_thread = db.get_thread("g", 1001).unwrap().unwrap();
        assert_eq!(g_thread.subject, Some("First /g/ thread".to_string()));
        assert_eq!(g_thread.replies_count, 1);
        assert!(g_thread.has_thumbnail);
        assert!(!g_thread.has_original_media);

        let v_thread = db.get_thread("v", 2002).unwrap().unwrap();
        assert_eq!(v_thread.subject, Some("Vidya General".to_string()));
        assert!(v_thread.is_closed);

        // Search test
        let search_results = db.search_threads("Vidya", None, None).unwrap();
        assert_eq!(search_results.len(), 1);
        assert_eq!(search_results[0].thread_no, 2002);

        // List boards test
        let boards = db.list_boards().unwrap();
        assert_eq!(boards, vec!["g".to_string(), "v".to_string()]);

        // Clean rebuild test
        let report2 = db.rescan_archive(&temp_dir, true).unwrap();
        assert_eq!(report2.threads_found, 2);
        assert_eq!(report2.threads_inserted, 2);
    }

    #[test]
    fn test_is_fully_archived_detection_and_persistence() {
        let temp_dir = crate::model::settings::TestSandbox::new("db_full_archive");
        let thread_dir = temp_dir.join("4chan").join("g").join("2024-03").join("5000");
        std::fs::create_dir_all(&thread_dir).unwrap();

        // Thread with two posts containing media
        let raw_json = r#"{
            "posts": [
                {
                    "no": 5000,
                    "time": 1710000000,
                    "tim": 1710000000100,
                    "ext": ".jpg",
                    "fsize": 1024,
                    "com": "OP with media"
                },
                {
                    "no": 5001,
                    "time": 1710000100,
                    "tim": 1710000000200,
                    "ext": ".png",
                    "fsize": 2048,
                    "com": "Reply with media"
                }
            ]
        }"#;
        std::fs::write(thread_dir.join("thread.json"), raw_json).unwrap();

        let db = ArchiveDatabase::open_or_create(&temp_dir).unwrap();

        // 1. Initially, no original media files are downloaded: is_fully_archived must be false
        let record = db.upsert_thread_from_json("g", 5000, raw_json, &thread_dir, &temp_dir).unwrap();
        assert!(!record.is_fully_archived);
        let loaded = db.get_thread("g", 5000).unwrap().unwrap();
        assert!(!loaded.is_fully_archived);

        // 2. Download only OP media file: still NOT fully archived (reply media missing)
        use crate::model::archive_store::{VALID_1X1_JPEG, VALID_1X1_PNG};
        std::fs::write(thread_dir.join("1710000000100.jpg"), VALID_1X1_JPEG).unwrap();
        let record2 = db.upsert_thread_from_json("g", 5000, raw_json, &thread_dir, &temp_dir).unwrap();
        assert!(record2.has_original_media, "OP media exists");
        assert!(!record2.is_fully_archived, "Not all media exists yet");

        // 3. Download reply media file: NOW all media exists -> is_fully_archived must be true
        std::fs::write(thread_dir.join("1710000000200.png"), VALID_1X1_PNG).unwrap();
        let record3 = db.upsert_thread_from_json("g", 5000, raw_json, &thread_dir, &temp_dir).unwrap();
        assert!(record3.is_fully_archived, "All original media is downloaded");

        // Verify it is stored and persisted in archive.db
        let loaded3 = db.get_thread("g", 5000).unwrap().unwrap();
        assert!(loaded3.is_fully_archived, "Database must store is_fully_archived = 1");
    }
}
