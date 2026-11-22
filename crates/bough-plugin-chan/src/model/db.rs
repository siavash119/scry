use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use rusqlite::{params, Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};

use crate::model::api::Thread;
use crate::model::archive_store::ArchiveStore;

/// Represents a single archived thread indexed in the local SQLite database.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArchivedThreadRecord {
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
    /// Constructs a simulated OP `Post` model from this archived thread record.
    pub fn to_op_post(&self) -> crate::model::api::post::Post {
        crate::model::api::post::Post {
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
            ..Default::default()
        }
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
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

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

    /// Initializes the database schema and indexes.
    pub fn init(&self) -> SqlResult<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS threads (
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
                folder_path TEXT NOT NULL,
                has_thumbnail INTEGER NOT NULL DEFAULT 0,
                has_original_media INTEGER NOT NULL DEFAULT 0,
                is_fully_archived INTEGER NOT NULL DEFAULT 0,
                scanned_at INTEGER NOT NULL,
                PRIMARY KEY (board, thread_no)
            );

            CREATE INDEX IF NOT EXISTS idx_threads_board ON threads(board);
            CREATE INDEX IF NOT EXISTS idx_threads_op_time ON threads(op_time);
            CREATE INDEX IF NOT EXISTS idx_threads_last_modified ON threads(last_modified);
            CREATE INDEX IF NOT EXISTS idx_threads_board_op_time ON threads(board, op_time DESC);

            CREATE TABLE IF NOT EXISTS user_posts (
                board TEXT NOT NULL,
                thread_no INTEGER NOT NULL,
                post_no INTEGER NOT NULL,
                password TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                PRIMARY KEY (board, post_no)
            );

            CREATE INDEX IF NOT EXISTS idx_user_posts_thread ON user_posts(board, thread_no);

            CREATE TABLE IF NOT EXISTS post_index (
                board TEXT NOT NULL,
                post_no INTEGER NOT NULL,
                thread_no INTEGER NOT NULL,
                PRIMARY KEY (board, post_no)
            );

            CREATE INDEX IF NOT EXISTS idx_post_index_thread ON post_index(board, thread_no);
            "#,
        )?;

        // Migrate column if table existed previously without it
        let _ = self.conn.execute("ALTER TABLE threads ADD COLUMN is_fully_archived INTEGER NOT NULL DEFAULT 0;", []);
        Ok(())
    }

    /// Returns the filesystem path to the active SQLite database file.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Inserts or updates a `(You)` post record in the `user_posts` table.
    pub fn upsert_user_post(
        &self,
        board: &str,
        thread_no: u64,
        post_no: u64,
        password: &str,
    ) -> SqlResult<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let clean_board = board.trim_matches('/');
        self.conn.execute(
            r#"
            INSERT INTO user_posts (board, thread_no, post_no, password, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(board, post_no) DO UPDATE SET
                thread_no = excluded.thread_no,
                password = CASE WHEN excluded.password != '' THEN excluded.password ELSE user_posts.password END;
            "#,
            params![clean_board, thread_no as i64, post_no as i64, password, now],
        )?;
        Ok(())
    }

    /// Removes a `(You)` post record from the `user_posts` table.
    pub fn remove_user_post(&self, board: &str, post_no: u64) -> SqlResult<()> {
        let clean_board = board.trim_matches('/');
        self.conn.execute(
            "DELETE FROM user_posts WHERE board = ?1 AND post_no = ?2;",
            params![clean_board, post_no as i64],
        )?;
        Ok(())
    }

    /// Returns a map of `post_no -> password` for all `(You)` posts in `(board, thread_no)`.
    pub fn get_user_posts_for_thread(
        &self,
        board: &str,
        thread_no: u64,
    ) -> SqlResult<std::collections::HashMap<u64, String>> {
        let clean_board = board.trim_matches('/');
        let mut stmt = self.conn.prepare_cached(
            "SELECT post_no, password FROM user_posts WHERE board = ?1 AND (thread_no = ?2 OR post_no = ?2);",
        )?;
        let rows = stmt.query_map(params![clean_board, thread_no as i64], |row| {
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

    /// Returns a map of `post_no -> password` for all `(You)` posts on `board`.
    pub fn get_user_posts_for_board(
        &self,
        board: &str,
    ) -> SqlResult<std::collections::HashMap<u64, String>> {
        let clean_board = board.trim_matches('/');
        let mut stmt = self
            .conn
            .prepare_cached("SELECT post_no, password FROM user_posts WHERE board = ?1;")?;
        let rows = stmt.query_map(params![clean_board], |row| {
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

    /// Inserts or updates an archived thread record.
    pub fn upsert_thread(&self, record: &ArchivedThreadRecord) -> SqlResult<()> {
        let mut stmt = self.conn.prepare_cached(
            r#"
            INSERT INTO threads (
                board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                replies_count, images_count, is_closed, is_sticky, is_dead,
                op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25
            )
            ON CONFLICT(board, thread_no) DO UPDATE SET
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
                folder_path = excluded.folder_path,
                has_thumbnail = excluded.has_thumbnail,
                has_original_media = excluded.has_original_media,
                is_fully_archived = excluded.is_fully_archived,
                scanned_at = excluded.scanned_at;
            "#,
        )?;

        stmt.execute(params![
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
            record.folder_path,
            if record.has_thumbnail { 1 } else { 0 },
            if record.has_original_media { 1 } else { 0 },
            if record.is_fully_archived { 1 } else { 0 },
            record.scanned_at as i64,
        ])?;

        Ok(())
    }

    /// Parses a thread from JSON text and upserts it (and all its post IDs in `post_index`) into the SQLite database.
    pub fn upsert_thread_from_json(
        &self,
        board: &str,
        thread_no: u64,
        json_content: &str,
        thread_folder: &Path,
        storage_dir: &Path,
    ) -> Result<ArchivedThreadRecord, String> {
        let thread: Thread = serde_json::from_str(json_content)
            .map_err(|e| format!("Failed to parse thread JSON for /{}/{}: {}", board, thread_no, e))?;

        let record = create_thread_record(board, &thread, thread_folder, storage_dir)?;
        self.upsert_thread(&record)
            .map_err(|e| format!("Database upsert error for /{}/{}: {}", board, thread_no, e))?;
        self.upsert_post_index_for_thread(&record.board, record.thread_no, &thread)
            .map_err(|e| format!("Post index upsert error for /{}/{}: {}", board, thread_no, e))?;

        Ok(record)
    }

    /// Batch-inserts `(board, post_no) -> thread_no` mappings into `post_index` for all posts in `thread`.
    pub fn upsert_post_index_for_thread(
        &self,
        board: &str,
        thread_no: u64,
        thread: &Thread,
    ) -> SqlResult<()> {
        let clean = board.trim_matches('/').to_lowercase();
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                r#"
                INSERT INTO post_index (board, post_no, thread_no)
                VALUES (?1, ?2, ?3)
                ON CONFLICT(board, post_no) DO UPDATE SET thread_no = excluded.thread_no;
                "#,
            )?;
            for post in &thread.posts {
                if post.no > 0 {
                    stmt.execute(params![&clean, post.no as i64, thread_no as i64])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Looks up the parent `thread_no` for `(board, post_no)` in SQLite `post_index`.
    pub fn lookup_thread_no_for_post(&self, board: &str, post_no: u64) -> SqlResult<Option<u64>> {
        let clean = board.trim_matches('/').to_lowercase();
        let raw_no = crate::model::api::post::decode_archive_subpost_key(post_no)
            .map(|(n, _)| n)
            .unwrap_or(post_no);
        let mut stmt = self.conn.prepare_cached(
            "SELECT thread_no FROM post_index WHERE board = ?1 AND post_no = ?2;",
        )?;
        let mut rows = stmt.query(params![clean, raw_no as i64])?;
        if let Some(row) = rows.next()? {
            let t_no: i64 = row.get(0)?;
            Ok((t_no > 0).then_some(t_no as u64))
        } else {
            Ok(None)
        }
    }

    /// Retrieves an archived thread by its board and thread number.
    pub fn get_thread(&self, board: &str, thread_no: u64) -> SqlResult<Option<ArchivedThreadRecord>> {
        let clean = board.trim_matches('/').to_lowercase();
        let mut stmt = self.conn.prepare(
            r#"
            SELECT
                board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                replies_count, images_count, is_closed, is_sticky, is_dead,
                op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
            FROM threads
            WHERE board = ?1 AND thread_no = ?2;
            "#,
        )?;

        let mut rows = stmt.query(params![clean, thread_no as i64])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_thread_record(row)?))
        } else {
            Ok(None)
        }
    }

    /// Queries archived threads, optionally filtered by board, sorted by newest bump time (`last_modified DESC`).
    pub fn list_threads(
        &self,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> SqlResult<Vec<ArchivedThreadRecord>> {
        let limit_val = limit.unwrap_or(100) as i64;
        let offset_val = offset.unwrap_or(0) as i64;

        let mut results = Vec::new();
        if let Some(b) = board {
            let clean = b.trim_matches('/').to_lowercase();
            let mut stmt = self.conn.prepare(
                r#"
                SELECT
                    board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                FROM threads
                WHERE board = ?1
                ORDER BY last_modified DESC
                LIMIT ?2 OFFSET ?3;
                "#,
            )?;
            let rows = stmt.query_map(params![clean, limit_val, offset_val], row_to_thread_record)?;
            for row in rows {
                results.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT
                    board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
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

        Ok(results)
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
                    board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                FROM threads
                WHERE board = ?1 AND (
                    subject LIKE ?2 OR comment LIKE ?2 OR author LIKE ?2 OR CAST(thread_no AS TEXT) LIKE ?2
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
                    board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                FROM threads
                WHERE (
                    subject LIKE ?1 OR comment LIKE ?1 OR author LIKE ?1 OR CAST(thread_no AS TEXT) LIKE ?1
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

    /// Deletes a thread entry (and its `post_index` rows) from the database.
    pub fn delete_thread(&self, board: &str, thread_no: u64) -> SqlResult<bool> {
        let clean = board.trim_matches('/').to_lowercase();
        let _ = self.conn.execute(
            "DELETE FROM post_index WHERE board = ?1 AND thread_no = ?2;",
            params![&clean, thread_no as i64],
        )?;
        let rows_affected = self.conn.execute(
            "DELETE FROM threads WHERE board = ?1 AND thread_no = ?2;",
            params![clean, thread_no as i64],
        )?;
        Ok(rows_affected > 0)
    }

    /// Scans the entire local archive storage directory and indexes all found `thread.json` archives.
    ///
    /// If `clean_rebuild` is `true`, all existing indexed rows are wiped prior to the scan.
    pub fn rescan_archive(&mut self, storage_dir: &Path, clean_rebuild: bool) -> Result<ScanReport, String> {
        let start_time = Instant::now();

        if !storage_dir.exists() {
            let _ = std::fs::create_dir_all(storage_dir);
        }

        if clean_rebuild {
            self.conn
                .execute_batch("DELETE FROM post_index; DELETE FROM threads;")
                .map_err(|e| format!("Failed to clear threads table for rebuild: {}", e))?;
        }

        let thread_dirs = find_archived_thread_folders(storage_dir);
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
                    board, thread_no, op_time, last_modified, subject, comment, author, tripcode,
                    replies_count, images_count, is_closed, is_sticky, is_dead,
                    op_media_tim, op_media_filename, op_media_ext, op_media_w, op_media_h,
                    op_media_size, op_media_md5, folder_path, has_thumbnail, has_original_media, is_fully_archived, scanned_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25
                )
                ON CONFLICT(board, thread_no) DO UPDATE SET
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
                    folder_path = excluded.folder_path,
                    has_thumbnail = excluded.has_thumbnail,
                    has_original_media = excluded.has_original_media,
                    is_fully_archived = excluded.is_fully_archived,
                    scanned_at = excluded.scanned_at;
                "#,
            )
            .map_err(|e| format!("Failed to prepare SQL statement: {}", e))?;

        let mut check_stmt = tx
            .prepare_cached("SELECT 1 FROM threads WHERE board = ?1 AND thread_no = ?2;")
            .map_err(|e| format!("Failed to prepare check statement: {}", e))?;

        let mut post_idx_stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO post_index (board, post_no, thread_no)
                VALUES (?1, ?2, ?3)
                ON CONFLICT(board, post_no) DO UPDATE SET thread_no = excluded.thread_no;
                "#,
            )
            .map_err(|e| format!("Failed to prepare post_index statement: {}", e))?;

        for (board, folder) in thread_dirs {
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

            let record = match create_thread_record(&board, &thread, &folder, storage_dir) {
                Ok(r) => r,
                Err(err) => {
                    tracing::warn!(file = %json_file.display(), error = %err, "Failed to create thread record");
                    report.errors += 1;
                    continue;
                }
            };

            let exists = check_stmt
                .exists(params![record.board, record.thread_no as i64])
                .unwrap_or(false);

            let exec_res = upsert_stmt.execute(params![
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
                    tracing::warn!(board = %record.board, thread_no = record.thread_no, error = %e, "SQL execution failed");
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

/// Helper function to construct an `ArchivedThreadRecord` from a parsed `Thread` and its folder location.
fn create_thread_record(
    board: &str,
    thread: &Thread,
    thread_folder: &Path,
    storage_dir: &Path,
) -> Result<ArchivedThreadRecord, String> {
    let op = thread
        .posts
        .first()
        .ok_or_else(|| "Thread contains no posts".to_string())?;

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

    let op_media_tim = op.tim;
    let op_media_filename = op.clean_filename().or_else(|| op.filename.clone());
    let op_media_ext = op.ext.clone();
    let op_media_w = op.w;
    let op_media_h = op.h;
    let op_media_size = op.fsize;
    let op_media_md5 = op.md5.clone();

    let folder_path = match thread_folder.strip_prefix(storage_dir) {
        Ok(rel) => rel.to_string_lossy().to_string(),
        Err(_) => thread_folder.to_string_lossy().to_string(),
    };

    let has_thumbnail = if let Some(tim) = op_media_tim {
        let thumbs_dir = thread_folder.join("thumbnails");
        thumbs_dir.join(format!("{}s.jpg", tim)).exists()
            || thumbs_dir.join(format!("{}.jpg", tim)).exists()
            || thumbs_dir.join(format!("{}s.png", tim)).exists()
    } else {
        false
    };

    let has_original_media = if let (Some(tim), Some(ext)) = (op_media_tim, &op_media_ext) {
        let media_file = thread_folder.join(format!("{}{}", tim, ext));
        ArchiveStore::is_real_media_file(&media_file)
    } else {
        false
    };

    let media_posts: Vec<&crate::model::api::post::Post> = thread.posts.iter().filter(|p| p.has_file()).collect();
    let is_fully_archived = !media_posts.is_empty() && media_posts.iter().all(|p| {
        if let (Some(tim), Some(ext)) = (p.tim, &p.ext) {
            let media_file = thread_folder.join(format!("{}{}", tim, ext));
            ArchiveStore::is_real_media_file(&media_file)
        } else {
            false
        }
    });

    let scanned_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    Ok(ArchivedThreadRecord {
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
        board: row.get(0)?,
        thread_no: row.get::<_, i64>(1)? as u64,
        op_time: row.get::<_, i64>(2)? as u64,
        last_modified: row.get::<_, i64>(3)? as u64,
        subject: row.get(4)?,
        comment: row.get(5)?,
        author: row.get(6)?,
        tripcode: row.get(7)?,
        replies_count: row.get(8)?,
        images_count: row.get(9)?,
        is_closed: row.get::<_, i32>(10)? != 0,
        is_sticky: row.get::<_, i32>(11)? != 0,
        is_dead: row.get::<_, i32>(12)? != 0,
        op_media_tim: row.get::<_, Option<i64>>(13)?.map(|v| v as u64),
        op_media_filename: row.get(14)?,
        op_media_ext: row.get(15)?,
        op_media_w: row.get(16)?,
        op_media_h: row.get(17)?,
        op_media_size: row.get::<_, Option<i64>>(18)?.map(|v| v as u64),
        op_media_md5: row.get(19)?,
        folder_path: row.get(20)?,
        has_thumbnail: row.get::<_, i32>(21)? != 0,
        has_original_media: row.get::<_, i32>(22)? != 0,
        is_fully_archived: row.get::<_, i32>(23)? != 0,
        scanned_at: row.get::<_, i64>(24)? as u64,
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
            folder_path: "g/2023-11/1234567".to_string(),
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
        let thread_dir_g = temp_dir.join("g").join("2024-01").join("1001");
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
        let thread_dir_v = temp_dir.join("v").join("2024-02").join("2002");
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
        let thread_dir = temp_dir.join("g").join("2024-03").join("5000");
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
