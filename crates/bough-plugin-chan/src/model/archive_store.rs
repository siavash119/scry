use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::model::api::post::Post;
use crate::model::api::{parse_thread, IndexPage, Thread};
use crate::model::db::ArchiveDatabase;

type ThreadDirKey = (String, u64);

#[derive(Debug, Default)]
struct ArchiveCaches {
    thread_dirs: RwLock<HashMap<ThreadDirKey, PathBuf>>,
    missing_thread_dirs: RwLock<HashSet<ThreadDirKey>>,
    valid_media: RwLock<HashSet<PathBuf>>,
    negative_media: RwLock<HashSet<PathBuf>>,
}

pub const VALID_1X1_JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x01\x00H\x00H\x00\x00\xFF\xDB\x00C\x00\x08\x06\x06\x07\x06\x05\x08\x07\x07\x07\t\t\x08\n\x0c\x14\r\x0c\x0b\x0b\x0c\x19\x12\x13\x0f\x14\x1d\x1a\x1f\x1e\x1d\x1a\x1c\x1c $.' \",#\x1c\x1c(7),01444\x1f'9=82<.342\xFF\xC0\x00\x11\x08\x00\x01\x00\x01\x01\x01\x11\x00\xFF\xC4\x00\x1f\x00\x00\x01\x05\x01\x01\x01\x01\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07\x08\t\n\x0b\xFF\xDA\x00\x08\x01\x01\x00\x00?\x00\xbf\x00\xFF\xD9";
pub const VALID_1X1_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15c4\x00\x00\x00\rIDATx\x9cc`\x00\x00\x00\x02\x00\x01H\xaf\xa4q\x00\x00\x00\x00IEND\xaeB`\x82";
pub const VALID_1X1_GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
pub const VALID_1X1_WEBP: &[u8] = b"RIFF$\x00\x00\x00WEBPVP8 \x18\x00\x00\x000\x01\x00\x9d\x01*\x01\x00\x01\x00\x02\x004%\xa4\x00\x03p\x00\xfe\xfb\x94\x00\x00";

/// Metadata summary of a locally archived thread.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ArchivedThreadSummary {
    pub board: String,
    pub thread_no: u64,
    pub title: String,
    pub post_count: usize,
    pub image_count: usize,
}

/// Deep module owning local archive path layout (`{storage_dir}/{board}/{YYYY-MM}/{thread_no}/`),
/// magic-byte media validation, board-index thumbnail promotion, atomic `.part` file writes,
/// instance-owned directory/media caches, and SQLite `archive.db` coordination.
#[derive(Debug, Clone)]
pub struct ArchiveStore {
    storage_dir: PathBuf,
    caches: Arc<ArchiveCaches>,
}

impl ArchiveStore {
    pub fn new(storage_dir: impl Into<PathBuf>) -> Self {
        Self {
            storage_dir: storage_dir.into(),
            caches: Arc::new(ArchiveCaches::default()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.storage_dir
    }

    pub fn storage_dir(&self) -> &Path {
        &self.storage_dir
    }

    pub fn clean_board(board: &str) -> String {
        board.trim_matches('/').to_lowercase()
    }

    /// Derives the `"YYYY-MM"` year-month string from a Unix timestamp in seconds.
    pub fn year_month_from_timestamp(time: u64) -> String {
        let st = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(time);
        let s = httpdate::fmt_http_date(st);
        let parts: Vec<&str> = s.split_whitespace().collect();
        if parts.len() >= 4 {
            let month_str = parts[2];
            let year_str = parts[3];
            let month_num = match month_str {
                "Jan" => "01",
                "Feb" => "02",
                "Mar" => "03",
                "Apr" => "04",
                "May" => "05",
                "Jun" => "06",
                "Jul" => "07",
                "Aug" => "08",
                "Sep" => "09",
                "Oct" => "10",
                "Nov" => "11",
                "Dec" => "12",
                _ => "01",
            };
            return format!("{}-{}", year_str, month_num);
        }
        "1970-01".to_string()
    }

    /// Invalidates instance-cached negative media and missing thread-directory lookups so newly
    /// downloaded or written files are discovered immediately on the next lookup.
    pub fn invalidate_negative_caches(&self) {
        if let Ok(mut neg) = self.caches.negative_media.write() {
            neg.clear();
        }
        if let Ok(mut missing_dirs) = self.caches.missing_thread_dirs.write() {
            missing_dirs.clear();
        }
    }

    /// Marks an already-verified on-disk media path as valid in the in-memory positive cache
    /// without performing any filesystem syscalls on the calling thread.
    pub fn record_validated_media_path(&self, path: &Path) {
        if let Ok(mut valid) = self.caches.valid_media.write() {
            valid.insert(path.to_path_buf());
        }
        if let Ok(mut neg) = self.caches.negative_media.write() {
            neg.remove(path);
        }
    }

    /// Returns true if a local media file exists on disk, is non-empty, is not a mock placeholder,
    /// and begins with valid magic bytes (JPEG, PNG, GIF, WEBP, WebM, MP4).
    pub fn is_real_media_file(path: &Path) -> bool {
        Self::check_magic_bytes_on_disk(path)
    }

    /// Checks whether `path` is a valid media file, consulting this store's positive/negative caches.
    pub fn is_valid_media(&self, path: &Path) -> bool {
        if let Ok(valid) = self.caches.valid_media.read()
            && valid.contains(path)
        {
            return true;
        }
        if let Ok(neg) = self.caches.negative_media.read()
            && neg.contains(path)
        {
            return false;
        }
        let is_valid = Self::check_magic_bytes_on_disk(path);
        if is_valid {
            if let Ok(mut valid) = self.caches.valid_media.write() {
                valid.insert(path.to_path_buf());
            }
            if let Ok(mut neg) = self.caches.negative_media.write() {
                neg.remove(path);
            }
        } else if let Ok(mut neg) = self.caches.negative_media.write() {
            neg.insert(path.to_path_buf());
        }
        is_valid
    }

    /// Validates magic bytes on an in-memory slice (JPEG, PNG, GIF, WEBP, WebM, MP4).
    pub fn check_magic_bytes_slice(bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.windows(4).any(|w| w == b"Mock") {
            return false;
        }
        bytes.starts_with(b"\xFF\xD8\xFF") // JPEG
            || bytes.starts_with(b"\x89PNG\r\n\x1a\n") // PNG
            || bytes.starts_with(b"GIF87a") // GIF87a
            || bytes.starts_with(b"GIF89a") // GIF89a
            || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP") // WEBP
            || bytes.starts_with(b"\x1A\x45\xDF\xA3") // WebM / MKV
            || (bytes.len() >= 12 && &bytes[4..12] == b"ftypmp42") // MP4
            || (bytes.len() >= 8 && &bytes[4..8] == b"ftyp") // MP4 / MOV generic
    }

    fn check_magic_bytes_on_disk(path: &Path) -> bool {
        use std::io::Read;
        if let Ok(mut file) = std::fs::File::open(path)
            && let Ok(meta) = file.metadata()
        {
            if meta.len() == 0 {
                return false;
            }
            let mut buf = [0u8; 16];
            let n = file.read(&mut buf).unwrap_or(0);
            return Self::check_magic_bytes_slice(&buf[..n]);
        }
        false
    }

    /// Atomically writes `bytes` to `dest` on disk via a temporary `.part` sibling file.
    pub fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
        static WRITE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating directory {}: {}", parent.display(), e))?;
        }
        let seq = WRITE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pid = std::process::id();
        let temp_dest = match dest.file_name().and_then(|n| n.to_str()) {
            Some(fname) => dest.with_file_name(format!("{fname}.{pid}.{seq}.part")),
            None => dest.with_extension(format!("{pid}.{seq}.part")),
        };
        std::fs::write(&temp_dest, bytes)
            .map_err(|e| format!("Storage write error ({}): {}", temp_dest.display(), e))?;
        std::fs::rename(&temp_dest, dest).map_err(|e| {
            let _ = std::fs::remove_file(&temp_dest);
            format!(
                "Atomic rename error ({} -> {}): {}",
                temp_dest.display(),
                dest.display(),
                e
            )
        })
    }

    /// Atomically writes `bytes` to `dest` and updates this `ArchiveStore`'s media caches.
    pub fn write_media_file(&self, dest: &Path, bytes: &[u8]) -> Result<(), String> {
        let res = Self::write_atomic(dest, bytes);
        if res.is_ok() {
            if let Ok(mut neg) = self.caches.negative_media.write() {
                neg.remove(dest);
            }
            if let Ok(mut valid) = self.caches.valid_media.write() {
                if Self::check_magic_bytes_slice(bytes) {
                    valid.insert(dest.to_path_buf());
                } else {
                    valid.remove(dest);
                }
            }
            self.invalidate_negative_caches();
        }
        res
    }

    /// Returns the RFC 7231 / HTTP-date string for a file's last modified time if it exists.
    pub fn if_modified_since(path: &Path) -> Option<String> {
        if let Ok(meta) = path.metadata()
            && let Ok(modified) = meta.modified()
        {
            Some(httpdate::fmt_http_date(modified))
        } else {
            None
        }
    }

    /// Returns the dedicated folder path for archiving a specific thread under `{storage_dir}/{board}/{YYYY-MM}/{thread_no}`.
    pub fn thread_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        let clean = Self::clean_board(board);
        let ym = Self::year_month_from_timestamp(op_time);
        self.storage_dir.join(clean).join(ym).join(thread_no.to_string())
    }

    /// Returns the dedicated subfolder for thumbnails inside a thread archive folder.
    pub fn thread_thumbnails_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        self.thread_dir(board, op_time, thread_no).join("thumbnails")
    }

    /// Returns the dedicated subfolder for screenshots inside a thread archive folder:
    /// `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/screenshots/`.
    pub fn thread_screenshots_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        self.thread_dir(board, op_time, thread_no).join("screenshots")
    }

    /// Resolves an existing thread directory (or computes its canonical path from `fallback_time`)
    /// and returns its `screenshots/` subfolder: `{thread_folder}/screenshots/`.
    pub fn resolve_thread_screenshots_dir(
        &self,
        board: &str,
        fallback_time: u64,
        thread_no: u64,
    ) -> PathBuf {
        self.resolve_thread_dir(board, fallback_time, thread_no)
            .join("screenshots")
    }

    /// Returns the archive-root screenshots folder for mixed-thread containers:
    /// `{storage_dir}/screenshots/`.
    pub fn screenshots_dir(&self) -> PathBuf {
        self.storage_dir.join("screenshots")
    }

    /// Finds the existing thread archive directory for a thread by scanning `{board}/{YYYY-MM}/{thread_no}` subfolders.
    pub fn find_thread_dir(&self, board: &str, thread_no: u64) -> Option<PathBuf> {
        let clean = Self::clean_board(board);
        let key = (clean.clone(), thread_no);
        if let Ok(cache) = self.caches.thread_dirs.read()
            && let Some(cached) = cache.get(&key)
        {
            return Some(cached.clone());
        }
        if let Ok(missing) = self.caches.missing_thread_dirs.read()
            && missing.contains(&key)
        {
            return None;
        }

        let board_dir = self.storage_dir.join(clean);
        let Some(entries) = std::fs::read_dir(&board_dir).ok() else {
            if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
                missing.insert(key);
            }
            return None;
        };
        let t_str = thread_no.to_string();
        let mut fallback_dir: Option<PathBuf> = None;

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let candidate = path.join(&t_str);
                if candidate.join("thread.json").exists() {
                    if let Ok(mut cache) = self.caches.thread_dirs.write() {
                        cache.insert(key, candidate.clone());
                    }
                    return Some(candidate);
                }
                if candidate.is_dir() && fallback_dir.is_none() {
                    fallback_dir = Some(candidate);
                }
            }
        }
        if let Some(ref found) = fallback_dir {
            if let Ok(mut cache) = self.caches.thread_dirs.write() {
                cache.insert(key, found.clone());
            }
        } else if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.insert(key);
        }
        fallback_dir
    }

    /// Resolves an existing thread directory or computes its canonical path from `fallback_time`.
    pub fn resolve_thread_dir(&self, board: &str, fallback_time: u64, thread_no: u64) -> PathBuf {
        self.find_thread_dir(board, thread_no)
            .unwrap_or_else(|| self.thread_dir(board, fallback_time, thread_no))
    }

    /// Returns the canonical filename (`{tim}{ext}`) for a post's original media.
    pub fn post_original_filename(post: &Post) -> String {
        let tim = post.tim.unwrap_or(post.no);
        let ext = post.ext.as_deref().unwrap_or(".jpg");
        let clean_ext = if ext.starts_with('.') {
            ext.to_string()
        } else {
            format!(".{}", ext)
        };
        format!("{}{}", tim, clean_ext)
    }

    /// Returns the canonical target path for a post's original media file inside its thread archive directory.
    pub fn post_original_path(&self, board: &str, thread_no: u64, post: &Post) -> PathBuf {
        self.resolve_thread_dir(board, post.time, thread_no)
            .join(Self::post_original_filename(post))
    }

    /// Returns the dedicated directory for storing/retrieving original media in board view:
    /// `{storage_dir}/{board}/{year_month}/index/`
    pub fn board_index_media_dir(&self, board: &str, year_month: &str) -> PathBuf {
        let clean = Self::clean_board(board);
        self.storage_dir.join(clean).join(year_month).join("index")
    }

    /// Returns the dedicated thumbnails directory for board view:
    /// `{storage_dir}/{board}/{year_month}/index/thumbnails/`
    pub fn board_index_thumbnails_dir(&self, board: &str, year_month: &str) -> PathBuf {
        self.board_index_media_dir(board, year_month).join("thumbnails")
    }

    /// Returns the dedicated directory for storing country flag icons: `{storage_dir}/flags/`.
    pub fn flags_dir(&self) -> PathBuf {
        self.storage_dir.join("flags")
    }

    /// Returns the local filesystem path for a country flag icon: `{storage_dir}/flags/{code}.gif`.
    pub fn country_flag_path(&self, code: &str) -> PathBuf {
        self.flags_dir().join(format!("{}.gif", code.to_lowercase()))
    }

    /// Returns the path to a board-level cached JSON file (`{storage_dir}/{board}/{filename}`).
    pub fn cached_file_path(&self, board: &str, filename: &str) -> PathBuf {
        let clean = Self::clean_board(board);
        self.storage_dir.join(clean).join(filename)
    }

    pub fn save_cached_file(&self, board: &str, filename: &str, content: &str) {
        let path = self.cached_file_path(board, filename);
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_ok()
        {
            let _ = std::fs::write(path, content);
        }
    }

    pub fn load_cached_file(&self, board: &str, filename: &str) -> Option<String> {
        let path = self.cached_file_path(board, filename);
        std::fs::read_to_string(path).ok()
    }

    fn is_cached_media_file(&self, path: &Path) -> bool {
        self.caches
            .valid_media
            .read()
            .ok()
            .is_some_and(|valid| valid.contains(path))
    }

    /// Non-blocking in-memory lookup for a thread post's cached thumbnail path.
    /// Performs zero filesystem syscalls, consulting only this store's in-memory directory and
    /// validated media caches so it is safe to call inside `ViewPlugin::feed_items` / `view()`.
    pub fn peek_cached_thread_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        let clean_board = Self::clean_board(board);
        let tim = post.tim.unwrap_or(post.no);
        let key = (clean_board.clone(), thread_no);
        let thread_dir = self
            .caches
            .thread_dirs
            .read()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
            .unwrap_or_else(|| self.thread_dir(&clean_board, post.time, thread_no));
        let thumb_dir = thread_dir.join("thumbnails");

        let jpg_name = format!("{}s.jpg", tim);
        let png_name = format!("{}s.png", tim);
        for candidate in [
            thumb_dir.join(&jpg_name),
            thumb_dir.join(format!("{}.jpg", tim)),
            thumb_dir.join(&png_name),
        ] {
            if self.is_cached_media_file(&candidate) {
                return Some(candidate);
            }
        }

        let mut candidate_yms = vec![Self::year_month_from_timestamp(post.time)];
        if let Some(ym_os) = thread_dir
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
        {
            let thread_ym = ym_os.to_string();
            if !candidate_yms.contains(&thread_ym) {
                candidate_yms.push(thread_ym);
            }
        }
        for ym in candidate_yms {
            let board_thumb = self
                .board_index_thumbnails_dir(&clean_board, &ym)
                .join(&jpg_name);
            if self.is_cached_media_file(&board_thumb) {
                return Some(board_thumb);
            }
        }

        if let Some(ref ext) = post.ext
            && (ext.eq_ignore_ascii_case(".jpg")
                || ext.eq_ignore_ascii_case(".png")
                || ext.eq_ignore_ascii_case(".gif"))
        {
            let orig = thread_dir.join(Self::post_original_filename(post));
            if self.is_cached_media_file(&orig) {
                return Some(orig);
            }
        }

        None
    }

    /// Resolves a thread post's thumbnail path.
    ///
    /// Checks `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/thumbnails/{tim}s.jpg` (and `.png`).
    /// If not yet present in the thread's `thumbnails/` folder, checks the board-index thumbnail
    /// folder (`{storage_dir}/{board}/{YYYY-MM}/index/thumbnails/{tim}s.jpg`) and promotes (copies)
    /// it into the thread's `thumbnails/` directory so the archived thread folder always contains
    /// its own thumbnails.
    pub fn resolve_thread_thumbnail(&self, board: &str, thread_no: u64, post: &Post) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        let clean_board = Self::clean_board(board);
        let tim = post.tim.unwrap_or(post.no);
        let thread_dir = self.resolve_thread_dir(&clean_board, post.time, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");

        let jpg_name = format!("{}s.jpg", tim);
        let png_name = format!("{}s.png", tim);
        let primary_thumb = thumb_dir.join(&jpg_name);
        if self.is_valid_media(&primary_thumb) {
            return Some(primary_thumb);
        }
        let alt_jpg_thumb = thumb_dir.join(format!("{}.jpg", tim));
        if self.is_valid_media(&alt_jpg_thumb) {
            return Some(alt_jpg_thumb);
        }
        let png_thumb = thumb_dir.join(&png_name);
        if self.is_valid_media(&png_thumb) {
            return Some(png_thumb);
        }

        // Check board-index thumbnail fallback and promote into thread's thumbnails/ directory
        let mut candidate_yms = vec![Self::year_month_from_timestamp(post.time)];
        if let Some(ym_os) = thread_dir.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
            let thread_ym = ym_os.to_string();
            if !candidate_yms.contains(&thread_ym) {
                candidate_yms.push(thread_ym);
            }
        }

        for ym in candidate_yms {
            let board_thumb = self.board_index_thumbnails_dir(&clean_board, &ym).join(&jpg_name);
            if self.is_valid_media(&board_thumb) {
                let _ = std::fs::create_dir_all(&thumb_dir);
                if std::fs::copy(&board_thumb, &primary_thumb).is_ok() {
                    if let Ok(mut neg) = self.caches.negative_media.write() {
                        neg.remove(&primary_thumb);
                    }
                    if self.is_valid_media(&primary_thumb) {
                        return Some(primary_thumb);
                    }
                }
                return Some(board_thumb);
            }
        }

        if let Some(ref ext) = post.ext
            && (ext.eq_ignore_ascii_case(".jpg")
                || ext.eq_ignore_ascii_case(".png")
                || ext.eq_ignore_ascii_case(".gif"))
        {
            let orig = thread_dir.join(Self::post_original_filename(post));
            if self.is_valid_media(&orig) {
                return Some(orig);
            }
        }

        None
    }

    /// Returns the canonical save path for a thread post's thumbnail (`{thread_dir}/thumbnails/{tim}s.jpg`).
    pub fn thread_thumbnail_save_path(&self, board: &str, thread_no: u64, post: &Post) -> PathBuf {
        let clean_board = Self::clean_board(board);
        let tim = post.tim.unwrap_or(post.no);
        self.resolve_thread_dir(&clean_board, post.time, thread_no)
            .join("thumbnails")
            .join(format!("{}s.jpg", tim))
    }

    /// Returns the canonical save path for a board-index post's thumbnail (`{board}/{YYYY-MM}/index/thumbnails/{tim}s.jpg`).
    pub fn board_thumbnail_save_path(&self, board: &str, op_or_post: &Post) -> PathBuf {
        let clean_board = Self::clean_board(board);
        let tim = op_or_post.tim.unwrap_or(op_or_post.no);
        let ym = Self::year_month_from_timestamp(op_or_post.time);
        self.board_index_thumbnails_dir(&clean_board, &ym)
            .join(format!("{}s.jpg", tim))
    }

    /// Promotes any already-downloaded board-index thumbnails into the thread's `thumbnails/` folder.
    pub fn promote_board_thumbnails_for_thread(&self, board: &str, thread: &Thread) {
        let Some(op) = thread.op() else { return };
        let clean_board = Self::clean_board(board);
        let thread_no = op.no;
        let thread_dir = self.thread_dir(&clean_board, op.time, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");
        let _ = std::fs::create_dir_all(&thread_dir);
        let _ = std::fs::create_dir_all(&thumb_dir);
        let key = (clean_board.clone(), thread_no);
        if let Ok(mut cache) = self.caches.thread_dirs.write() {
            cache.insert(key.clone(), thread_dir);
        }
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&key);
        }

        for post in &thread.posts {
            if post.has_file() {
                let _ = self.resolve_thread_thumbnail(&clean_board, thread_no, post);
            }
        }
    }

    /// Returns the local path to an already-downloaded original media file for a thread post
    /// if it exists and passes magic-byte validation.
    pub fn get_existing_thread_media(&self, board: &str, thread_no: u64, post: &Post) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        let candidate = self.post_original_path(board, thread_no, post);
        if self.is_valid_media(&candidate) {
            Some(candidate)
        } else {
            None
        }
    }

    /// Resolves a board-index OP or preview post's thumbnail strictly from the in-memory
    /// validated media cache without performing any filesystem I/O.
    pub fn peek_cached_board_thumbnail(&self, board: &str, op_or_post: &Post) -> Option<PathBuf> {
        if !op_or_post.has_file() {
            return None;
        }
        let clean_board = Self::clean_board(board);
        let tim = op_or_post.tim.unwrap_or(op_or_post.no);
        let ym = Self::year_month_from_timestamp(op_or_post.time);
        let thumb_dir = self.board_index_thumbnails_dir(&clean_board, &ym);
        let candidate = thumb_dir.join(format!("{}s.jpg", tim));
        if self.is_cached_media_file(&candidate) {
            Some(candidate)
        } else {
            None
        }
    }

    /// Non-blocking in-memory lookup for a thread post's cached original media path.
    /// Performs zero filesystem syscalls.
    pub fn peek_cached_thread_original(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        let clean_board = Self::clean_board(board);
        let key = (clean_board.clone(), thread_no);
        let thread_dir = self
            .caches
            .thread_dirs
            .read()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
            .unwrap_or_else(|| self.thread_dir(&clean_board, post.time, thread_no));
        let candidate = thread_dir.join(Self::post_original_filename(post));
        self.is_cached_media_file(&candidate).then_some(candidate)
    }

    /// Non-blocking in-memory lookup for a board-index post's cached original media path.
    /// Performs zero filesystem syscalls.
    pub fn peek_cached_board_original(
        &self,
        board: &str,
        op_time: u64,
        post: &Post,
    ) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        let clean_board = Self::clean_board(board);
        let ym = Self::year_month_from_timestamp(op_time);
        let candidate = self
            .board_index_media_dir(&clean_board, &ym)
            .join(Self::post_original_filename(post));
        self.is_cached_media_file(&candidate).then_some(candidate)
    }

    /// Non-blocking in-memory lookup for a catalog thread's cached OP thumbnail path.
    /// Performs zero filesystem syscalls.
    pub fn peek_cached_catalog_thumbnail(
        &self,
        board: &str,
        ct: &crate::model::api::catalog::CatalogThread,
    ) -> Option<PathBuf> {
        let tim = ct.tim?;
        let clean_board = Self::clean_board(board);
        let ym = Self::year_month_from_timestamp(ct.time);
        let fname = format!("{}s.jpg", tim);
        let p1 = self.board_index_thumbnails_dir(&clean_board, &ym).join(&fname);
        if self.is_cached_media_file(&p1) {
            return Some(p1);
        }
        let key = (clean_board.clone(), ct.no);
        let thread_dir = self
            .caches
            .thread_dirs
            .read()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
            .unwrap_or_else(|| self.thread_dir(&clean_board, ct.time, ct.no));
        let p2 = thread_dir.join("thumbnails").join(&fname);
        self.is_cached_media_file(&p2).then_some(p2)
    }

    /// Non-blocking in-memory lookup for a cached country flag path.
    /// Performs zero filesystem syscalls.
    pub fn peek_cached_country_flag(&self, code: &str) -> Option<PathBuf> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return None;
        }
        let candidate = self.country_flag_path(trimmed);
        self.is_cached_media_file(&candidate).then_some(candidate)
    }

    /// Off-thread helper that probes and warms in-memory directory and validated media caches
    /// (thumbnails, existing originals, and country flags) for all posts in `thread`.
    pub fn warm_thread_media_cache(&self, board: &str, thread_no: u64, thread: &Thread) {
        let clean_b = Self::clean_board(board);
        if clean_b.is_empty() || thread_no == 0 {
            return;
        }
        self.invalidate_negative_caches();
        let _ = self.find_thread_dir(&clean_b, thread_no);
        for p in &thread.posts {
            if p.has_file() {
                let _ = self.resolve_thread_thumbnail(&clean_b, thread_no, p);
                let _ = self.get_existing_thread_media(&clean_b, thread_no, p);
            }
            if let Some(ref code) = p.country {
                let trimmed = code.trim();
                if !trimmed.is_empty() {
                    let _ = self.is_valid_media(&self.country_flag_path(trimmed));
                }
            }
        }
    }

    /// Off-thread helper that probes and warms in-memory validated media caches for an `IndexPage`.
    pub fn warm_board_media_cache(&self, board: &str, index: &IndexPage) {
        let clean_b = Self::clean_board(board);
        if clean_b.is_empty() {
            return;
        }
        for thread in &index.threads {
            let op_time = thread.op().map(|op| op.time).unwrap_or(0);
            let ym = Self::year_month_from_timestamp(op_time);
            let media_dir = self.board_index_media_dir(&clean_b, &ym);
            for post in &thread.posts {
                if post.has_file() {
                    let _ = self.resolve_board_thumbnail(&clean_b, post);
                    let orig = media_dir.join(Self::post_original_filename(post));
                    let _ = self.is_valid_media(&orig);
                }
                if let Some(ref code) = post.country {
                    let trimmed = code.trim();
                    if !trimmed.is_empty() {
                        let _ = self.is_valid_media(&self.country_flag_path(trimmed));
                    }
                }
            }
        }
    }

    /// Off-thread helper that probes and warms in-memory validated media caches for catalog threads.
    pub fn warm_catalog_media_cache(
        &self,
        board: &str,
        threads: &[crate::model::api::catalog::CatalogThread],
    ) {
        let clean_b = Self::clean_board(board);
        if clean_b.is_empty() {
            return;
        }
        for ct in threads {
            self.probe_catalog_thumbnail(&clean_b, ct);
        }
    }

    /// Off-thread helper that probes and warms OP thumbnails and originals for indexed archive records.
    pub fn warm_archive_records_media_cache(
        &self,
        records: &[crate::model::db::ArchivedThreadRecord],
    ) {
        for rec in records {
            if rec.op_media_tim.is_some() {
                let op = rec.to_op_post();
                let _ = self.resolve_thread_thumbnail(&rec.board, rec.thread_no, &op);
                let _ = self.get_existing_thread_media(&rec.board, rec.thread_no, &op);
            }
        }
    }

    /// Resolves a board-index OP or preview post's thumbnail from `{board}/{YYYY-MM}/index/thumbnails/{tim}s.jpg`.
    pub fn resolve_board_thumbnail(&self, board: &str, op_or_post: &Post) -> Option<PathBuf> {
        if !op_or_post.has_file() {
            return None;
        }
        let clean_board = Self::clean_board(board);
        let tim = op_or_post.tim.unwrap_or(op_or_post.no);
        let ym = Self::year_month_from_timestamp(op_or_post.time);
        let thumb_dir = self.board_index_thumbnails_dir(&clean_board, &ym);
        let candidate = thumb_dir.join(format!("{}s.jpg", tim));
        if self.is_valid_media(&candidate) {
            Some(candidate)
        } else {
            None
        }
    }

    /// Probes and warms the validated media cache for a catalog thread's OP thumbnail across
    /// `{board}/{YYYY-MM}/index/thumbnails/{tim}s.jpg` and `{thread_dir}/thumbnails/{tim}s.jpg`.
    pub fn probe_catalog_thumbnail(
        &self,
        clean_board: &str,
        ct: &crate::model::api::catalog::CatalogThread,
    ) {
        if let Some(tim) = ct.tim {
            let ym = Self::year_month_from_timestamp(ct.time);
            let fname = format!("{}s.jpg", tim);
            let p1 = self.board_index_thumbnails_dir(clean_board, &ym).join(&fname);
            if !self.is_valid_media(&p1) {
                let p2 = self
                    .thread_thumbnails_dir(clean_board, ct.time, ct.no)
                    .join(&fname);
                let _ = self.is_valid_media(&p2);
            }
        }
    }

    /// Saves thread JSON into `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/thread.json`,
    /// promotes any existing board-index thumbnails into the thread's `thumbnails/` folder,
    /// and synchronizes the thread's record in SQLite `archive.db`.
    pub fn save_thread_json(&self, board: &str, thread_no: u64, content: &str) -> Option<PathBuf> {
        let clean_board = Self::clean_board(board);
        let parsed = serde_json::from_str::<Thread>(content).ok();
        let op_time = parsed
            .as_ref()
            .and_then(|t| t.posts.first().map(|p| p.time))
            .unwrap_or(0);
        let thread_dir = self.thread_dir(&clean_board, op_time, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");
        if std::fs::create_dir_all(&thread_dir).is_ok() {
            let _ = std::fs::create_dir_all(&thumb_dir);
            let json_path = thread_dir.join("thread.json");
            if std::fs::write(&json_path, content).is_ok() {
                let key = (clean_board.clone(), thread_no);
                if let Ok(mut cache) = self.caches.thread_dirs.write() {
                    cache.insert(key.clone(), thread_dir.clone());
                }
                if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
                    missing.remove(&key);
                }
                self.invalidate_negative_caches();
                if let Some(ref thread) = parsed {
                    self.promote_board_thumbnails_for_thread(&clean_board, thread);
                }
                self.sync_thread_dir_in_db(&clean_board, thread_no, &thread_dir, content);
                return Some(json_path);
            }
        }
        None
    }

    /// Synchronizes an archived thread folder's `thread.json` and media status (`FullMediaArchive`)
    /// into SQLite `archive.db`.
    pub fn sync_thread_in_db(&self, board: &str, thread_no: u64) {
        let clean_board = Self::clean_board(board);
        let Some(thread_dir) = self.find_thread_dir(&clean_board, thread_no) else {
            return;
        };
        let Ok(raw_json) = std::fs::read_to_string(thread_dir.join("thread.json")) else {
            return;
        };
        self.sync_thread_dir_in_db(&clean_board, thread_no, &thread_dir, &raw_json);
    }

    fn sync_thread_dir_in_db(
        &self,
        clean_board: &str,
        thread_no: u64,
        thread_dir: &Path,
        raw_json: &str,
    ) {
        if let Ok(db) = self.open_db() {
            let _ = db.upsert_thread_from_json(
                clean_board,
                thread_no,
                raw_json,
                thread_dir,
                &self.storage_dir,
            );
        }
    }

    /// Recursively scans `storage_dir` to find all archived thread directories containing `thread.json`,
    /// returning `(board_code, thread_dir)` pairs sorted by path.
    pub fn find_archived_thread_folders(&self) -> Vec<(String, PathBuf)> {
        let mut thread_dirs = Vec::new();
        Self::find_threads_recursive(&self.storage_dir, &self.storage_dir, 0, &mut thread_dirs);
        thread_dirs.sort_by(|a, b| a.1.cmp(&b.1));
        thread_dirs
    }

    fn find_threads_recursive(
        current_dir: &Path,
        storage_root: &Path,
        depth: usize,
        results: &mut Vec<(String, PathBuf)>,
    ) {
        if depth > 6 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(current_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if depth == 0
                && (name_str.starts_with('.') || name_str == "flags" || name_str == "screenshots")
            {
                continue;
            }
            if path.join("thread.json").exists() {
                let board = match path.strip_prefix(storage_root) {
                    Ok(rel) => rel
                        .components()
                        .next()
                        .map(|c| c.as_os_str().to_string_lossy().to_string())
                        .unwrap_or_else(|| "unknown".to_string()),
                    Err(_) => "unknown".to_string(),
                };
                results.push((board, path));
            } else {
                Self::find_threads_recursive(&path, storage_root, depth + 1, results);
            }
        }
    }

    /// Rescans the local archive directory and updates SQLite `archive.db`.
    pub fn rescan_archive(
        &self,
        clean_rebuild: bool,
    ) -> Result<crate::model::db::ScanReport, String> {
        self.invalidate_negative_caches();
        let mut db = self.open_db().map_err(|e| {
            format!(
                "Failed to open or create archive database in {}: {}",
                self.storage_dir.display(),
                e
            )
        })?;
        db.rescan_archive(&self.storage_dir, clean_rebuild)
    }

    /// Lists indexed archived threads and distinct boards from SQLite `archive.db`.
    pub fn list_indexed_threads(
        &self,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<(Vec<crate::model::db::ArchivedThreadRecord>, Vec<String>), String> {
        let db = self.open_db().map_err(|e| e.to_string())?;
        let threads = db
            .list_threads(board, limit, offset)
            .map_err(|e| e.to_string())?;
        let boards = db.list_boards().unwrap_or_default();
        Ok((threads, boards))
    }

    /// Rescans the local archive directory and returns the scan report along with indexed threads and boards.
    pub fn rescan_and_list_indexed_threads(
        &self,
        board: Option<&str>,
        clean_rebuild: bool,
    ) -> Result<
        (
            crate::model::db::ScanReport,
            Vec<crate::model::db::ArchivedThreadRecord>,
            Vec<String>,
        ),
        String,
    > {
        self.invalidate_negative_caches();
        let mut db = self.open_db().map_err(|e| e.to_string())?;
        let report = db.rescan_archive(&self.storage_dir, clean_rebuild)?;
        let threads = db
            .list_threads(board, Some(1000), None)
            .map_err(|e| e.to_string())?;
        let boards = db.list_boards().unwrap_or_default();
        Ok((report, threads, boards))
    }

    /// Serializes `thread` and saves it to `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/thread.json`.
    pub fn save_thread(&self, board: &str, thread_no: u64, thread: &Thread) -> Option<PathBuf> {
        let serialized = serde_json::to_string(thread).ok()?;
        self.save_thread_json(board, thread_no, &serialized)
    }

    /// Loads cached thread JSON string from `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/thread.json`.
    pub fn load_thread_json(&self, board: &str, thread_no: u64) -> Option<String> {
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&(Self::clean_board(board), thread_no));
        }
        let thread_dir = self.find_thread_dir(board, thread_no)?;
        std::fs::read_to_string(thread_dir.join("thread.json")).ok()
    }

    /// Loads and parses a cached `Thread` from `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/thread.json`.
    pub fn load_thread(&self, board: &str, thread_no: u64) -> Option<Thread> {
        let json = self.load_thread_json(board, thread_no)?;
        parse_thread(&json).ok()
    }

    /// Deletes a thread's archive folder on disk and removes its record from `archive.db` if present.
    pub fn delete_thread(&self, board: &str, thread_no: u64) {
        let clean = Self::clean_board(board);
        let key = (clean, thread_no);
        if let Ok(db) = self.open_db() {
            let _ = db.delete_thread(board, thread_no);
        }
        if let Some(folder) = self.find_thread_dir(board, thread_no) {
            if folder.exists() {
                let _ = std::fs::remove_dir_all(&folder);
            }
            if let Ok(mut valid) = self.caches.valid_media.write() {
                valid.retain(|p| !p.starts_with(&folder));
            }
            if let Ok(mut neg) = self.caches.negative_media.write() {
                neg.retain(|p| !p.starts_with(&folder));
            }
        }
        if let Ok(mut cache) = self.caches.thread_dirs.write() {
            cache.remove(&key);
        }
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&key);
        }
    }

    /// Opens or creates the SQLite `archive.db` inside this `ArchiveStore`.
    pub fn open_db(&self) -> rusqlite::Result<ArchiveDatabase> {
        ArchiveDatabase::open_or_create(&self.storage_dir)
    }

    /// Looks up the parent `thread_no` for `(board, post_no)` in SQLite `post_index`.
    pub fn lookup_thread_no_for_post(&self, board: &str, post_no: u64) -> Option<u64> {
        let db_path = self.storage_dir.join("archive.db");
        if !db_path.exists() {
            return None;
        }
        let db = self.open_db().ok()?;
        db.lookup_thread_no_for_post(board, post_no).ok().flatten()
    }

    /// Ensures that the thread directory and `thumbnails/` subdirectory exist and promotes any board-index thumbnails.
    pub fn ensure_thread_archive_media(&self, board: &str, thread: &Thread) {
        let clean_board = Self::clean_board(board);
        let thread_no = thread.op().map(|op| op.no).unwrap_or(0);
        if thread_no == 0 {
            return;
        }
        self.promote_board_thumbnails_for_thread(&clean_board, thread);
    }

    /// Ensures a post's thumbnail and media directories exist on disk in the thread's archive directory.
    pub fn ensure_post_media_in_archive(&self, board: &str, thread_no: u64, post: &Post) {
        let thread_dir = self.resolve_thread_dir(board, post.time, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");
        let _ = std::fs::create_dir_all(&thread_dir);
        let _ = std::fs::create_dir_all(&thumb_dir);
        self.invalidate_negative_caches();
    }

    /// Ensures all OP and reply thumbnails and media directories in an index page exist locally.
    pub fn ensure_index_archive_media(&self, board: &str, index: &IndexPage) {
        let clean_board = Self::clean_board(board);
        for thread in &index.threads {
            let Some(op) = thread.op() else { continue };
            let ym = Self::year_month_from_timestamp(op.time);
            let thumb_dir = self.board_index_thumbnails_dir(&clean_board, &ym);
            let media_dir = self.board_index_media_dir(&clean_board, &ym);
            let _ = std::fs::create_dir_all(&thumb_dir);
            let _ = std::fs::create_dir_all(&media_dir);
        }
        self.invalidate_negative_caches();
    }

    /// Writes valid 1x1 fixture media files into a thread's archive directory for offline testing.
    pub fn save_mock_thread_media(&self, board: &str, thread_no: u64) {
        let thread_dir = self.resolve_thread_dir(board, 1729324800, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");
        if std::fs::create_dir_all(&thread_dir).is_ok() && std::fs::create_dir_all(&thumb_dir).is_ok() {
            let _ = self.write_media_file(&thumb_dir.join("1729324800123s.jpg"), VALID_1X1_JPEG);
            let _ = self.write_media_file(&thread_dir.join("1729324800123.jpg"), VALID_1X1_JPEG);
            let _ = self.write_media_file(&thumb_dir.join("1729324800000s.jpg"), VALID_1X1_JPEG);
            let _ = self.write_media_file(&thread_dir.join("1729324800000.png"), VALID_1X1_PNG);
            let _ = self.write_media_file(&thumb_dir.join("1792420462408299s.jpg"), VALID_1X1_JPEG);
            let _ = self.write_media_file(&thread_dir.join("1792420462408299.jpg"), VALID_1X1_JPEG);
        }
    }

    /// Scans the local storage directory and lists all locally archived threads under `{board}/{YYYY-MM}/{thread_no}`.
    pub fn list_archived_threads(&self) -> Vec<ArchivedThreadSummary> {
        let mut summaries = Vec::new();
        for (board_name, t_path) in self.find_archived_thread_folders() {
            let Some(t_no_str) = t_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Ok(thread_no) = t_no_str.parse::<u64>() else {
                continue;
            };
            let thread_json = t_path.join("thread.json");
            if let Ok(content) = std::fs::read_to_string(&thread_json)
                && let Ok(thread) = parse_thread(&content)
            {
                let title = thread
                    .op()
                    .and_then(|op| op.clean_sub().or_else(|| op.clean_com()))
                    .unwrap_or_else(|| format!("/{} - #{}", board_name, thread_no));
                let post_count = thread.posts.len();
                let image_count = thread.posts.iter().filter(|p| p.has_file()).count();
                summaries.push(ArchivedThreadSummary {
                    board: board_name,
                    thread_no,
                    title,
                    post_count,
                    image_count,
                });
            }
        }

        summaries.sort_by_key(|a| std::cmp::Reverse(a.thread_no));
        summaries
    }

    /// Records a `(You)` post and its deletion password in `archive.db`.
    pub fn record_user_post(&self, board: &str, thread_no: u64, post_no: u64, password: &str) {
        if let Ok(db) = ArchiveDatabase::open_or_create(&self.storage_dir) {
            let _ = db.upsert_user_post(board, thread_no, post_no, password);
        }
    }

    /// Removes a `(You)` post from `archive.db`.
    pub fn remove_user_post(&self, board: &str, post_no: u64) {
        if let Ok(db) = ArchiveDatabase::open_or_create(&self.storage_dir) {
            let _ = db.remove_user_post(board, post_no);
        }
    }

    /// Sets or removes a `(You)` post in `archive.db` without issuing a preliminary `SELECT`.
    pub fn set_user_post(
        &self,
        board: &str,
        thread_no: u64,
        post_no: u64,
        password: Option<&str>,
    ) {
        match password {
            Some(pw) => self.record_user_post(board, thread_no, post_no, pw),
            None => self.remove_user_post(board, post_no),
        }
    }

    /// Toggles a post's `(You)` status in `archive.db`, returning `true` if the post is now marked as `(You)`.
    pub fn toggle_user_post(
        &self,
        board: &str,
        thread_no: u64,
        post_no: u64,
        default_password: &str,
    ) -> bool {
        let Ok(db) = ArchiveDatabase::open_or_create(&self.storage_dir) else {
            return false;
        };
        let existing = db.get_user_posts_for_thread(board, thread_no).unwrap_or_default();
        if existing.contains_key(&post_no) {
            let _ = db.remove_user_post(board, post_no);
            false
        } else {
            let _ = db.upsert_user_post(board, thread_no, post_no, default_password);
            true
        }
    }

    /// Loads the `post_no -> password` map of `(You)` posts for `(board, thread_no)`.
    pub fn get_user_posts_for_thread(
        &self,
        board: &str,
        thread_no: u64,
    ) -> std::collections::HashMap<u64, String> {
        if !self.storage_dir.join("archive.db").exists() {
            return std::collections::HashMap::new();
        }
        ArchiveDatabase::open_or_create(&self.storage_dir)
            .and_then(|db| db.get_user_posts_for_thread(board, thread_no))
            .unwrap_or_default()
    }

    /// Loads the `post_no -> password` map of all `(You)` posts on `board`.
    pub fn get_user_posts_for_board(
        &self,
        board: &str,
    ) -> std::collections::HashMap<u64, String> {
        if !self.storage_dir.join("archive.db").exists() {
            return std::collections::HashMap::new();
        }
        ArchiveDatabase::open_or_create(&self.storage_dir)
            .and_then(|db| db.get_user_posts_for_board(board))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::settings::TestSandbox;

    #[test]
    fn test_archive_store_auto_indexes_saved_threads_and_resolves_thumbnail_paths() {
        let sandbox = TestSandbox::new("archive_store_auto_index");
        let store = ArchiveStore::new(&sandbox);

        let op_post = Post {
            no: 5000,
            time: 1700000000,
            name: "Anonymous".to_string(),
            sub: Some("Auto Indexed Thread".to_string()),
            com: Some("Testing ArchiveStore auto-indexing invariant".to_string()),
            tim: Some(1700000000123),
            ext: Some(".jpg".to_string()),
            ..Default::default()
        };
        let thread = Thread::new(vec![op_post.clone()]);

        store.save_thread("g", 5000, &thread).expect("save_thread succeeds");

        let (records, boards) = store
            .list_indexed_threads(Some("g"), None, None)
            .expect("list_indexed_threads succeeds");
        assert_eq!(boards, vec!["g".to_string()]);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].board, "g");
        assert_eq!(records[0].thread_no, 5000);
        assert_eq!(records[0].subject.as_deref(), Some("Auto Indexed Thread"));

        let thumb_save = store.thread_thumbnail_save_path("g", 5000, &op_post);
        assert!(thumb_save.ends_with("thumbnails/1700000000123s.jpg"));

        let board_thumb_save = store.board_thumbnail_save_path("g", &op_post);
        assert!(board_thumb_save.ends_with("thumbnails/1700000000123s.jpg"));
    }
}
