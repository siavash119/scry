use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use chrono::Datelike as _;
use serde::{Deserialize, Serialize};

use crate::model::api::endpoint::SiteId;
use crate::model::api::post::{
    MediaRef, Post, PostAttachment, normalize_dot_ext, sanitize_flag_id,
    sanitize_media_stem_component,
};
use crate::model::api::{parse_thread, IndexPage, Thread};
use crate::model::db::ArchiveDatabase;

type ThreadDirKey = (SiteId, String, u64);

pub const DEFAULT_ARCHIVE_THREAD_FOLDER_TEMPLATE: &str = "{site}/{board}/{YYYY-MM}/{thread}";
pub const DEFAULT_ARCHIVE_MEDIA_FILENAME_TEMPLATE: &str = "{tim}";

fn default_archive_thread_folder_template() -> String {
    DEFAULT_ARCHIVE_THREAD_FOLDER_TEMPLATE.to_string()
}

fn default_archive_media_filename_template() -> String {
    DEFAULT_ARCHIVE_MEDIA_FILENAME_TEMPLATE.to_string()
}

/// User-configurable relative folder and media base filename templates for local thread archiving.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveNamingConfig {
    #[serde(default = "default_archive_thread_folder_template")]
    pub thread_folder_template: String,
    #[serde(default = "default_archive_media_filename_template")]
    pub media_filename_template: String,
}

impl Default for ArchiveNamingConfig {
    fn default() -> Self {
        Self {
            thread_folder_template: default_archive_thread_folder_template(),
            media_filename_template: default_archive_media_filename_template(),
        }
    }
}

fn sanitize_single_segment(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(
            ch,
            '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
        ) || ch.is_control()
        {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    while out.contains("..") {
        out = out.replace("..", "-");
    }
    let trimmed = out.trim().trim_matches('.');
    if trimmed.is_empty() {
        String::new()
    } else {
        trimmed.chars().take(max_chars).collect()
    }
}

fn sanitize_archive_title_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
            prev_sep = false;
        } else if !prev_sep && !slug.is_empty() {
            slug.push('-');
            prev_sep = true;
        }
    }
    slug.trim_matches('-')
        .chars()
        .take(48)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

fn normalize_attachment_dot_ext(ext: &str) -> String {
    normalize_dot_ext(ext)
}

fn utc_ymd_from_timestamp(time: u64) -> (String, String, String) {
    if let Ok(secs) = i64::try_from(time)
        && let Some(dt) = chrono::DateTime::from_timestamp(secs, 0)
    {
        return (
            format!("{:04}", dt.year()),
            format!("{:02}", dt.month()),
            format!("{:02}", dt.day()),
        );
    }
    ("1970".to_string(), "01".to_string(), "01".to_string())
}

impl ArchiveNamingConfig {
    pub fn normalize(&mut self) {
        let tf = self.thread_folder_template.trim();
        self.thread_folder_template = if tf.is_empty() {
            default_archive_thread_folder_template()
        } else {
            tf.to_string()
        };
        let mf = self.media_filename_template.trim();
        self.media_filename_template = if mf.is_empty() {
            default_archive_media_filename_template()
        } else {
            mf.to_string()
        };
    }

    pub fn effective_thread_folder_template(&self) -> &str {
        let t = self.thread_folder_template.trim();
        if t.is_empty() {
            DEFAULT_ARCHIVE_THREAD_FOLDER_TEMPLATE
        } else {
            t
        }
    }

    pub fn effective_media_filename_template(&self) -> &str {
        let t = self.media_filename_template.trim();
        if t.is_empty() {
            DEFAULT_ARCHIVE_MEDIA_FILENAME_TEMPLATE
        } else {
            t
        }
    }

    pub fn is_default_media_template(&self) -> bool {
        self.effective_media_filename_template() == DEFAULT_ARCHIVE_MEDIA_FILENAME_TEMPLATE
    }

    /// Formats a safe, strictly relative thread archive directory path from `self.thread_folder_template`.
    pub fn format_thread_rel_path(
        &self,
        site: &str,
        board: &str,
        op_time: u64,
        thread_no: u64,
        title: Option<&str>,
    ) -> PathBuf {
        let clean_site = {
            let s = sanitize_single_segment(site.trim(), 64);
            if s.is_empty() {
                "4chan".to_string()
            } else {
                s.to_ascii_lowercase()
            }
        };
        let clean_board = {
            let b = sanitize_single_segment(&ArchiveStore::clean_board(board), 32);
            if b.is_empty() {
                "unknown".to_string()
            } else {
                b
            }
        };
        let (yyyy, mm, dd) = utc_ymd_from_timestamp(op_time);
        let yyyy_mm = format!("{yyyy}-{mm}");
        let thread_str = thread_no.to_string();
        let title_slug = title
            .map(sanitize_archive_title_slug)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("thread-{thread_no}"));

        let tmpl = self.effective_thread_folder_template();
        let mut expanded = String::with_capacity(tmpl.len() + 32);
        let mut rest = tmpl;
        while let Some(open_idx) = rest.find('{') {
            expanded.push_str(&rest[..open_idx]);
            let after_open = &rest[open_idx + 1..];
            if let Some(close_idx) = after_open.find('}') {
                let token = &after_open[..close_idx];
                match token {
                    "site" => expanded.push_str(&clean_site),
                    "board" => expanded.push_str(&clean_board),
                    "YYYY" => expanded.push_str(&yyyy),
                    "MM" => expanded.push_str(&mm),
                    "DD" => expanded.push_str(&dd),
                    "YYYY-MM" => expanded.push_str(&yyyy_mm),
                    "thread" => expanded.push_str(&thread_str),
                    "title" => expanded.push_str(&title_slug),
                    _ => {
                        expanded.push('{');
                        expanded.push_str(token);
                        expanded.push('}');
                    }
                }
                rest = &after_open[close_idx + 1..];
            } else {
                expanded.push('{');
                expanded.push_str(after_open);
                rest = "";
            }
        }
        expanded.push_str(rest);

        let mut segments: Vec<String> = Vec::new();
        for raw_seg in expanded.split(['/', '\\']) {
            let trimmed_raw = raw_seg.trim();
            if trimmed_raw.is_empty() || trimmed_raw == "." || trimmed_raw == ".." {
                continue;
            }
            let seg = sanitize_single_segment(trimmed_raw, 96);
            if !seg.is_empty()
                && seg != "."
                && seg != ".."
                && !matches!(
                    seg.as_str(),
                    "thumbnails" | "screenshots" | "flags" | "index" | "rolling_cache"
                )
            {
                segments.push(seg);
            }
        }

        if segments.is_empty() || !tmpl.contains("{thread}") {
            // Ensure every thread always has a unique per-thread directory and safe fallback
            if segments.is_empty() {
                segments = vec![clean_site, clean_board, yyyy_mm, thread_str];
            } else if !segments.last().is_some_and(|s| s.contains(&thread_str)) {
                segments.push(thread_str);
            }
        }

        let mut rel = PathBuf::new();
        for seg in segments {
            rel.push(seg);
        }
        rel
    }

    /// Formats the sanitized extensionless media stem for `(post_no, att)`.
    pub fn format_media_stem(&self, post_no: u64, att: &PostAttachment) -> String {
        let fallback_id = sanitize_media_stem_component(&att.file_id, &post_no.to_string());
        if self.is_default_media_template() {
            return fallback_id;
        }

        let dot_ext = normalize_attachment_dot_ext(&att.ext);
        let raw_orig = att
            .filename
            .trim()
            .strip_suffix(&dot_ext)
            .or_else(|| {
                let upper = dot_ext.to_ascii_uppercase();
                att.filename.trim().strip_suffix(&upper)
            })
            .unwrap_or_else(|| att.filename.trim());
        let orig_val = sanitize_media_stem_component(raw_orig, &fallback_id);
        let post_val = post_no.to_string();
        let index_val = att.index.to_string();
        let md5_val = if let Some(md5) = att.md5.as_deref().map(str::trim).filter(|s| !s.is_empty())
        {
            let url_safe: String = md5
                .chars()
                .filter(|&c| c != '=')
                .map(|c| match c {
                    '/' => '_',
                    '+' => '-',
                    other => other,
                })
                .collect();
            sanitize_media_stem_component(&url_safe, "nomd5")
        } else if let Some(sha) = att
            .sha256
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            sanitize_media_stem_component(sha, "nomd5")
        } else {
            "nomd5".to_string()
        };

        let tmpl = self.effective_media_filename_template();
        let mut expanded = String::with_capacity(tmpl.len() + 32);
        let mut rest = tmpl;
        while let Some(open_idx) = rest.find('{') {
            expanded.push_str(&rest[..open_idx]);
            let after_open = &rest[open_idx + 1..];
            if let Some(close_idx) = after_open.find('}') {
                let token = &after_open[..close_idx];
                match token {
                    "tim" => expanded.push_str(&fallback_id),
                    "orig" => expanded.push_str(&orig_val),
                    "post" => expanded.push_str(&post_val),
                    "index" => expanded.push_str(&index_val),
                    "md5" => expanded.push_str(&md5_val),
                    _ => {
                        expanded.push('{');
                        expanded.push_str(token);
                        expanded.push('}');
                    }
                }
                rest = &after_open[close_idx + 1..];
            } else {
                expanded.push('{');
                expanded.push_str(after_open);
                rest = "";
            }
        }
        expanded.push_str(rest);

        // Strip trailing `.ext` if the user accidentally included extension in the stem template
        let stripped = if expanded
            .to_ascii_lowercase()
            .ends_with(&dot_ext.to_ascii_lowercase())
            && expanded.len() > dot_ext.len()
        {
            &expanded[..expanded.len() - dot_ext.len()]
        } else {
            expanded.as_str()
        };

        sanitize_media_stem_component(stripped, &fallback_id)
    }

    pub fn format_attachment_filename(&self, post_no: u64, att: &PostAttachment) -> String {
        let stem = self.format_media_stem(post_no, att);
        let dot_ext = normalize_attachment_dot_ext(&att.ext);
        format!("{stem}{dot_ext}")
    }

    pub fn format_attachment_thumb_stem(&self, post_no: u64, att: &PostAttachment) -> String {
        let stem = self.format_media_stem(post_no, att);
        if self.is_default_media_template() && att.sha256.is_some() {
            format!("t_{stem}")
        } else {
            format!("{stem}s")
        }
    }

    /// Formats a live preview string for the `chan:storage` `"Archive Naming Templates"` card.
    pub fn format_preview(&self, site: &str) -> String {
        let sample_att = PostAttachment {
            index: 0,
            file_id: "1725000001234".to_string(),
            filename: "desktop".to_string(),
            ext: ".jpg".to_string(),
            mime: None,
            fsize: 204_800,
            w: Some(1920),
            h: Some(1080),
            tn_w: Some(250),
            tn_h: Some(140),
            md5: Some("u3Y8w9abc123def456==".to_string()),
            sha256: None,
            spoiler: false,
            remote_url: None,
            remote_thumb_url: None,
            is_archive_url: false,
            thumb: MediaRef::Empty,
            original: MediaRef::Empty,
        };
        let rel_dir = self.format_thread_rel_path(
            site,
            "g",
            1_795_996_800, // 2026-11-29 UTC
            110_203_754,
            Some("Rust General"),
        );
        let orig_file = self.format_attachment_filename(110_203_754, &sample_att);
        let thumb_stem = self.format_attachment_thumb_stem(110_203_754, &sample_att);
        let rel_str = rel_dir.to_string_lossy().replace('\\', "/");
        format!("{rel_str}/{orig_file} (thumb: {thumb_stem}.jpg)")
    }
}

/// `(threads, sites, boards)` tuple returned by filtered SQLite archive queries.
pub type FilteredArchiveListing = (
    Vec<crate::model::db::ArchivedThreadRecord>,
    Vec<String>,
    Vec<String>,
);

/// `(report, threads, sites, boards)` tuple returned by filtered SQLite archive rescans.
pub type FilteredArchiveRescanListing = (
    crate::model::db::ScanReport,
    Vec<crate::model::db::ArchivedThreadRecord>,
    Vec<String>,
    Vec<String>,
);

const THUMB_EXTENSIONS: &[&str] = &[".jpg", ".webp", ".png", ".gif", ".bmp"];
const FLAG_EXTENSIONS: &[&str] = &[".gif", ".png", ".webp", ".jpg"];

#[derive(Debug, Default)]
struct ArchiveCaches {
    thread_dirs: RwLock<HashMap<ThreadDirKey, PathBuf>>,
    missing_thread_dirs: RwLock<HashSet<ThreadDirKey>>,
    valid_media: RwLock<HashSet<PathBuf>>,
    negative_media: RwLock<HashSet<PathBuf>>,
    media_aliases: RwLock<HashMap<(PathBuf, String), PathBuf>>,
    rolling_prune_throttle: scry_plugin_sdk::rolling_cache::RollingPruneThrottle,
}

/// Summary returned by [`ArchiveStore::prune_rolling_cache`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RollingCachePruneReport {
    pub evicted_age: usize,
    pub evicted_size: usize,
    pub freed_bytes: u64,
    pub remaining_bytes: u64,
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

/// Deep module owning uniform multi-site local archive path layout
/// (`{storage_dir}/{site_id}/{board}/{YYYY-MM}/{thread_no}/`), magic-byte media validation &
/// extension sniffing, board-index thumbnail promotion, atomic `.part` file writes,
/// instance-owned directory/media caches, and SQLite `archive.db` coordination.
#[derive(Debug, Clone)]
pub struct ArchiveStore {
    storage_dir: PathBuf,
    rolling_cache_dir: Option<PathBuf>,
    site_id: SiteId,
    naming: Arc<RwLock<ArchiveNamingConfig>>,
    caches: Arc<ArchiveCaches>,
}

impl ArchiveStore {
    pub fn new(storage_dir: impl Into<PathBuf>) -> Self {
        Self::with_site(storage_dir, SiteId::four_chan())
    }

    pub fn with_site(storage_dir: impl Into<PathBuf>, site_id: SiteId) -> Self {
        Self::with_site_and_naming(storage_dir, site_id, ArchiveNamingConfig::default())
    }

    pub fn with_site_and_naming(
        storage_dir: impl Into<PathBuf>,
        site_id: SiteId,
        mut naming: ArchiveNamingConfig,
    ) -> Self {
        naming.normalize();
        Self {
            storage_dir: storage_dir.into(),
            rolling_cache_dir: None,
            site_id,
            naming: Arc::new(RwLock::new(naming)),
            caches: Arc::new(ArchiveCaches::default()),
        }
    }

    /// Configures an optional custom directory for `RollingCache` threads (defaults to
    /// `{storage_dir}/rolling_cache`).
    pub fn with_rolling_cache_dir(mut self, rolling_cache_dir: Option<PathBuf>) -> Self {
        self.rolling_cache_dir = rolling_cache_dir.filter(|p| !p.as_os_str().is_empty());
        self
    }

    /// Returns the effective root directory for temporary `RollingCache` threads.
    pub fn rolling_cache_root(&self) -> PathBuf {
        self.rolling_cache_dir
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
            .cloned()
            .unwrap_or_else(|| self.storage_dir.join("rolling_cache"))
    }

    /// Returns a cloned handle sharing the underlying `storage_dir`, `rolling_cache_dir`, `ArchiveNamingConfig`, and `ArchiveCaches` but bound to `site_id`.
    pub fn with_site_id(&self, site_id: &SiteId) -> Self {
        Self {
            storage_dir: self.storage_dir.clone(),
            rolling_cache_dir: self.rolling_cache_dir.clone(),
            site_id: site_id.clone(),
            naming: Arc::clone(&self.naming),
            caches: Arc::clone(&self.caches),
        }
    }

    pub fn naming_config(&self) -> ArchiveNamingConfig {
        self.naming
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_naming_config(&self, mut naming: ArchiveNamingConfig) {
        naming.normalize();
        if let Ok(mut guard) = self.naming.write() {
            *guard = naming;
        }
        self.invalidate_negative_caches();
    }

    pub fn record_media_alias(&self, thread_dir: &Path, canonical_key: &str, actual_path: &Path) {
        if let Ok(mut aliases) = self.caches.media_aliases.write() {
            aliases.insert(
                (thread_dir.to_path_buf(), canonical_key.to_string()),
                actual_path.to_path_buf(),
            );
        }
    }

    fn peek_media_alias(&self, thread_dir: &Path, canonical_key: &str) -> Option<PathBuf> {
        let aliased = self
            .caches
            .media_aliases
            .read()
            .ok()
            .and_then(|map| map.get(&(thread_dir.to_path_buf(), canonical_key.to_string())).cloned())?;
        self.is_cached_media_file(&aliased).then_some(aliased)
    }

    pub fn site_id(&self) -> &SiteId {
        &self.site_id
    }

    pub fn site_root(&self) -> PathBuf {
        self.storage_dir.join(self.site_id.as_str())
    }

    pub fn root(&self) -> &Path {
        &self.storage_dir
    }

    pub fn storage_dir(&self) -> &Path {
        &self.storage_dir
    }

    pub fn clean_board(board: &str) -> String {
        let trimmed = board.trim().trim_matches('/');
        let lower = trimmed.to_ascii_lowercase();
        let is_valid_segment = |seg: &str| {
            !seg.is_empty()
                && seg
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
                && seg.chars().any(|c| c.is_ascii_alphanumeric())
        };
        if !lower.is_empty()
            && lower.len() <= 128
            && lower.split('+').all(is_valid_segment)
        {
            return lower;
        }
        if lower.contains("..")
            || lower.contains('/')
            || lower.contains('\\')
            || lower.contains(':')
            || lower.contains('\0')
        {
            return "unknown".to_string();
        }
        let segments: Vec<String> = lower
            .split('+')
            .map(|seg| {
                seg.chars()
                    .filter(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-'
                    })
                    .collect::<String>()
            })
            .filter(|seg| !seg.is_empty() && seg.chars().any(|c| c.is_ascii_alphanumeric()))
            .collect();
        if segments.is_empty() {
            "unknown".to_string()
        } else {
            let joined = segments.join("+");
            if joined.len() <= 128 {
                joined
            } else {
                joined[..128].trim_end_matches('+').to_string()
            }
        }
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
    /// and begins with valid magic bytes (JPEG, PNG, GIF, WEBP, BMP, OGG, WebM, MP4, SVG).
    pub fn is_real_media_file(path: &Path) -> bool {
        Self::check_magic_bytes_on_disk(path)
    }

    /// Returns true if a local attachment file exists on disk and passes magic-byte validation
    /// (or non-empty UTF-8 text validation when declared with `.txt` extension).
    pub fn is_real_attachment_file(path: &Path) -> bool {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
        {
            use std::io::Read;
            if let Ok(mut file) = std::fs::File::open(path)
                && let Ok(meta) = file.metadata()
                && meta.len() > 0
            {
                let mut buf = [0u8; 512];
                let n = file.read(&mut buf).unwrap_or(0);
                return Self::is_valid_attachment_bytes(&buf[..n], ".txt");
            }
            return false;
        }
        Self::check_magic_bytes_on_disk(path)
    }

    /// Checks whether `path` is a valid media/attachment file, consulting this store's positive/negative caches.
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
        let is_valid = Self::is_real_attachment_file(path);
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

    /// Sniffs the canonical media file extension (including leading dot) from magic bytes.
    pub fn sniff_media_extension(bytes: &[u8]) -> Option<&'static str> {
        scry_plugin_sdk::sniff_media_extension(bytes)
    }

    /// Validates magic bytes on an in-memory slice (JPEG, PNG, GIF, WEBP, BMP, OGG, WebM, MP4, SVG).
    pub fn check_magic_bytes_slice(bytes: &[u8]) -> bool {
        scry_plugin_sdk::sniff_media_format(bytes).is_some()
    }

    /// Validates an attachment slice against its declared extension (supporting `.txt` plain text
    /// attachments on LynxChan boards while preserving strict binary magic-byte checks for images/media).
    pub fn is_valid_attachment_bytes(bytes: &[u8], declared_ext: &str) -> bool {
        scry_plugin_sdk::verify_attachment_payload(bytes, Some(declared_ext), None).is_ok()
    }

    fn check_magic_bytes_on_disk(path: &Path) -> bool {
        scry_plugin_sdk::check_magic_bytes_on_disk(path)
    }

    /// Atomically writes `bytes` to `dest` on disk with `0600` Unix permissions via a temporary sibling file.
    pub fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
        scry_plugin_sdk::write_atomic_0600(dest, bytes)
    }

    /// Atomically writes `bytes` to `dest` and updates this `ArchiveStore`'s media caches.
    pub fn write_media_file(&self, dest: &Path, bytes: &[u8]) -> Result<(), String> {
        let res = Self::write_atomic(dest, bytes);
        if res.is_ok() {
            let declared_ext = dest
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            if let Ok(mut neg) = self.caches.negative_media.write() {
                neg.remove(dest);
            }
            if let Ok(mut valid) = self.caches.valid_media.write() {
                if Self::is_valid_attachment_bytes(bytes, declared_ext) {
                    valid.insert(dest.to_path_buf());
                } else {
                    valid.remove(dest);
                }
            }
            self.invalidate_negative_caches();
        }
        res
    }

    /// Sniffs the image extension from `bytes` (defaulting to `.jpg`) and atomically writes an
    /// extensionless thumbnail stem (e.g. `t_{sha256}`) into `thumb_dir/{stem}.{sniffed_ext}`.
    pub fn write_sniffed_thumbnail(
        &self,
        thumb_dir: &Path,
        stem_or_filename: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        let ext = Self::sniff_media_extension(bytes).unwrap_or(".jpg");
        let raw_stem = strip_known_thumb_ext(stem_or_filename);
        let clean_stem = sanitize_media_stem_component(raw_stem, "thumb");
        let dest = thumb_dir.join(format!("{clean_stem}{ext}"));
        self.write_media_file(&dest, bytes)?;
        Ok(dest)
    }

    /// Persists a verbatim HTTP `Last-Modified` validator string for `(self.site_id, url)` in `archive.db`.
    pub fn save_http_validator(&self, url: &str, last_modified: &str) {
        if last_modified.trim().is_empty() {
            return;
        }
        if let Ok(db) = self.open_db() {
            let _ = db.upsert_http_validator(self.site_id.as_str(), url, last_modified);
        }
    }

    /// Loads a persisted verbatim HTTP `Last-Modified` validator string for `(self.site_id, url)`.
    pub fn load_http_validator(&self, url: &str) -> Option<String> {
        if !self.storage_dir.join("archive.db").exists() {
            return None;
        }
        self.open_db()
            .ok()
            .and_then(|db| db.get_http_validator(self.site_id.as_str(), url).ok().flatten())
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

    /// Returns the dedicated folder path for archiving a new thread formatted using `ArchiveNamingConfig`
    /// (defaulting to `{storage_dir}/{site_id}/{board}/{YYYY-MM}/{thread_no}`).
    pub fn thread_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        self.thread_dir_with_title(board, op_time, thread_no, None)
    }

    /// Formats a new thread archive directory path using `ArchiveNamingConfig` and an optional OP `title`.
    pub fn thread_dir_with_title(
        &self,
        board: &str,
        op_time: u64,
        thread_no: u64,
        title: Option<&str>,
    ) -> PathBuf {
        let rel = self.naming_config().format_thread_rel_path(
            self.site_id.as_str(),
            board,
            op_time,
            thread_no,
            title,
        );
        self.storage_dir.join(rel)
    }

    /// Returns the dedicated subfolder for thumbnails inside a thread archive folder.
    pub fn thread_thumbnails_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        self.resolve_thread_dir(board, op_time, thread_no).join("thumbnails")
    }

    /// Returns the dedicated subfolder for screenshots inside a thread archive folder:
    /// `{thread_folder}/screenshots/`.
    pub fn thread_screenshots_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        self.resolve_thread_dir(board, op_time, thread_no).join("screenshots")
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

    fn scan_board_root_for_thread(board_dir: &Path, thread_no: u64) -> Option<PathBuf> {
        let t_str = thread_no.to_string();
        let t_prefix = format!("{t_str}-");

        let direct = board_dir.join(&t_str);
        if direct.join("thread.json").exists() {
            return Some(direct);
        }

        let entries = std::fs::read_dir(board_dir).ok()?;
        let mut fallback_dir: Option<PathBuf> = None;

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let dir_name = entry.file_name();
            let dir_name_str = dir_name.to_string_lossy();
            if matches!(
                dir_name_str.as_ref(),
                "flags" | "screenshots" | "thumbnails" | "index" | "rolling_cache"
            ) || dir_name_str.starts_with('.')
            {
                continue;
            }
            if dir_name_str == t_str || dir_name_str.starts_with(&t_prefix) {
                if path.join("thread.json").exists() {
                    return Some(path);
                }
                if fallback_dir.is_none() {
                    fallback_dir = Some(path);
                }
                continue;
            }
            // Check 1-level deeper (e.g. `{YYYY-MM}/{thread}` or `{YYYY-MM}/{thread}-{title}`)
            let candidate = path.join(&t_str);
            if candidate.join("thread.json").exists() {
                return Some(candidate);
            }
            if candidate.is_dir() && fallback_dir.is_none() {
                fallback_dir = Some(candidate);
            }
            if let Ok(sub_entries) = std::fs::read_dir(&path) {
                for sub in sub_entries.flatten() {
                    let sub_path = sub.path();
                    if !sub_path.is_dir() {
                        continue;
                    }
                    let sub_name = sub.file_name();
                    let sub_str = sub_name.to_string_lossy();
                    if (sub_str == t_str || sub_str.starts_with(&t_prefix))
                        && sub_path.join("thread.json").exists()
                    {
                        return Some(sub_path);
                    }
                }
            }
        }
        fallback_dir
    }

    /// Formats a new rolling-cache thread directory path under `rolling_cache_root()`.
    pub fn rolling_thread_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        self.rolling_thread_dir_with_title(board, op_time, thread_no, None)
    }

    /// Formats a new rolling-cache thread directory path under `rolling_cache_root()` using
    /// `ArchiveNamingConfig` and an optional OP `title`.
    pub fn rolling_thread_dir_with_title(
        &self,
        board: &str,
        op_time: u64,
        thread_no: u64,
        title: Option<&str>,
    ) -> PathBuf {
        let rel = self.naming_config().format_thread_rel_path(
            self.site_id.as_str(),
            board,
            op_time,
            thread_no,
            title,
        );
        self.rolling_cache_root().join(rel)
    }

    /// Finds an existing **permanent** thread archive directory inside `storage_dir` (never inside
    /// `rolling_cache/`), checking SQLite `archive.db`, site-namespaced dirs, legacy 4chan dirs,
    /// and custom multi-level folder templates.
    pub fn find_permanent_thread_dir(&self, board: &str, thread_no: u64) -> Option<PathBuf> {
        let clean = Self::clean_board(board);
        let rolling_root = self.rolling_cache_root();

        // Check SQLite `archive.db` recorded `folder_path` first when DB exists
        if self.storage_dir.join("archive.db").exists()
            && let Ok(db) = self.open_db()
            && let Ok(Some(rec)) = db.get_thread_for_site(self.site_id.as_str(), &clean, thread_no)
            && !rec.folder_path.trim().is_empty()
        {
            let candidate = if Path::new(&rec.folder_path).is_absolute() {
                PathBuf::from(&rec.folder_path)
            } else {
                self.storage_dir.join(&rec.folder_path)
            };
            if !candidate.starts_with(&rolling_root)
                && (candidate.join("thread.json").exists() || candidate.is_dir())
            {
                return Some(candidate);
            }
        }

        // Site-namespaced `{storage_dir}/{site_id}/{board}/...`
        let site_board_dir = self.site_root().join(&clean);
        if let Some(found) = Self::scan_board_root_for_thread(&site_board_dir, thread_no) {
            return Some(found);
        }

        // Custom multi-level template fallback
        let t_str = thread_no.to_string();
        let t_prefix = format!("{t_str}-");
        for (sid, b_code, dir) in Self::find_archived_thread_folders_with_site(&self.storage_dir) {
            if sid != self.site_id
                && !(self.site_id == SiteId::four_chan() && sid == SiteId::four_chan())
            {
                continue;
            }
            if !b_code.eq_ignore_ascii_case(&clean) && b_code != "unknown" {
                continue;
            }
            let leaf_matches = dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == t_str || n.starts_with(&t_prefix));
            if leaf_matches {
                return Some(dir);
            }
            if let Ok(raw) = std::fs::read_to_string(dir.join("thread.json"))
                && let Ok(parsed) = serde_json::from_str::<Thread>(&raw)
                && parsed.op().is_some_and(|op| op.no == thread_no)
            {
                return Some(dir);
            }
        }

        None
    }

    /// Finds an existing thread directory inside `rolling_cache_root()`.
    pub fn find_rolling_thread_dir(&self, board: &str, thread_no: u64) -> Option<PathBuf> {
        let clean = Self::clean_board(board);
        let rolling_root = self.rolling_cache_root();
        if !rolling_root.exists() {
            return None;
        }
        let rolling_board_dir = rolling_root.join(self.site_id.as_str()).join(&clean);
        if let Some(found) = Self::scan_board_root_for_thread(&rolling_board_dir, thread_no) {
            return Some(found);
        }
        let t_str = thread_no.to_string();
        let t_prefix = format!("{t_str}-");
        for (sid, b_code, dir) in Self::find_archived_thread_folders_with_site(&rolling_root) {
            if sid != self.site_id {
                continue;
            }
            if !b_code.eq_ignore_ascii_case(&clean) && b_code != "unknown" {
                continue;
            }
            let leaf_matches = dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == t_str || n.starts_with(&t_prefix));
            if leaf_matches {
                return Some(dir);
            }
        }
        None
    }

    /// Returns `true` if `(self.site_id, board, thread_no)` is permanently archived in
    /// `archive.db` or on disk in permanent `storage_dir` (excluding `rolling_cache/`).
    pub fn is_thread_permanently_archived(&self, board: &str, thread_no: u64) -> bool {
        let clean = Self::clean_board(board);
        if self.storage_dir.join("archive.db").exists()
            && let Ok(db) = self.open_db()
            && let Ok(Some(_)) = db.get_thread_for_site(self.site_id.as_str(), &clean, thread_no)
        {
            return true;
        }
        self.find_permanent_thread_dir(&clean, thread_no)
            .is_some_and(|d| d.join("thread.json").exists())
    }

    /// Returns `true` if `(self.site_id, board, thread_no)` is indexed in `archive.db` with
    /// `is_fully_archived == true`.
    pub fn is_thread_fully_archived(&self, board: &str, thread_no: u64) -> bool {
        let clean = Self::clean_board(board);
        if !self.storage_dir.join("archive.db").exists() {
            return false;
        }
        self.open_db()
            .ok()
            .and_then(|db| db.get_thread_for_site(self.site_id.as_str(), &clean, thread_no).ok())
            .flatten()
            .is_some_and(|rec| rec.is_fully_archived)
    }

    /// Finds an existing thread directory on disk, checking permanent `storage_dir` first and
    /// falling back to `rolling_cache_root()`.
    pub fn find_thread_dir(&self, board: &str, thread_no: u64) -> Option<PathBuf> {
        let clean = Self::clean_board(board);
        let key = (self.site_id.clone(), clean.clone(), thread_no);
        if let Ok(cache) = self.caches.thread_dirs.read()
            && let Some(cached) = cache.get(&key)
            && cached.exists()
        {
            return Some(cached.clone());
        }
        if let Ok(missing) = self.caches.missing_thread_dirs.read()
            && missing.contains(&key)
        {
            return None;
        }

        let cache_hit = |found: PathBuf| -> Option<PathBuf> {
            if let Ok(mut cache) = self.caches.thread_dirs.write() {
                cache.insert(key.clone(), found.clone());
            }
            Some(found)
        };

        if let Some(perm) = self.find_permanent_thread_dir(&clean, thread_no) {
            return cache_hit(perm);
        }

        if let Some(rolling) = self.find_rolling_thread_dir(&clean, thread_no) {
            return cache_hit(rolling);
        }

        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.insert(key);
        }
        None
    }

    /// Resolves an existing thread directory first, or computes a new directory path using `ArchiveNamingConfig`.
    pub fn resolve_thread_dir(&self, board: &str, fallback_time: u64, thread_no: u64) -> PathBuf {
        self.resolve_thread_dir_with_title(board, fallback_time, thread_no, None)
    }

    pub fn resolve_thread_dir_with_title(
        &self,
        board: &str,
        fallback_time: u64,
        thread_no: u64,
        title: Option<&str>,
    ) -> PathBuf {
        self.find_thread_dir(board, thread_no)
            .unwrap_or_else(|| self.thread_dir_with_title(board, fallback_time, thread_no, title))
    }

    /// Ensures a thread's **permanent** archive directory and `thumbnails/` subdirectory exist on
    /// disk (reusing any existing permanent directory first, or creating a new templated directory).
    pub fn ensure_thread_dir(
        &self,
        board: &str,
        op_time: u64,
        thread_no: u64,
        title: Option<&str>,
    ) -> std::io::Result<PathBuf> {
        let clean = Self::clean_board(board);
        let thread_dir = self
            .find_permanent_thread_dir(&clean, thread_no)
            .unwrap_or_else(|| self.thread_dir_with_title(&clean, op_time, thread_no, title));
        std::fs::create_dir_all(&thread_dir)?;
        let _ = std::fs::create_dir_all(thread_dir.join("thumbnails"));
        let key = (self.site_id.clone(), clean, thread_no);
        if let Ok(mut cache) = self.caches.thread_dirs.write() {
            cache.insert(key.clone(), thread_dir.clone());
        }
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&key);
        }
        Ok(thread_dir)
    }

    /// Ensures a thread's **rolling cache** directory and `thumbnails/` subdirectory exist on disk.
    pub fn ensure_rolling_thread_dir(
        &self,
        board: &str,
        op_time: u64,
        thread_no: u64,
        title: Option<&str>,
    ) -> std::io::Result<PathBuf> {
        let clean = Self::clean_board(board);
        let thread_dir = self
            .find_rolling_thread_dir(&clean, thread_no)
            .unwrap_or_else(|| {
                self.rolling_thread_dir_with_title(&clean, op_time, thread_no, title)
            });
        std::fs::create_dir_all(&thread_dir)?;
        let _ = std::fs::create_dir_all(thread_dir.join("thumbnails"));
        let key = (self.site_id.clone(), clean, thread_no);
        if let Ok(mut cache) = self.caches.thread_dirs.write() {
            cache.insert(key.clone(), thread_dir.clone());
        }
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&key);
        }
        Ok(thread_dir)
    }

    /// Returns the canonical `{tim}{ext}` or `{sha256}{ext}` filename for a post's primary original media.
    pub fn post_original_filename(post: &Post) -> String {
        if let Some(first) = post.attachments.first() {
            return first.original_filename();
        }
        let tim = post.tim.unwrap_or(post.no);
        let clean_ext = normalize_attachment_dot_ext(post.ext.as_deref().unwrap_or(".jpg"));
        format!("{tim}{clean_ext}")
    }

    /// Formats the archive filename for `(post_no, att)` using `self.naming_config()`.
    pub fn format_attachment_filename(&self, post_no: u64, att: &PostAttachment) -> String {
        self.naming_config().format_attachment_filename(post_no, att)
    }

    /// Formats the thumbnail stem for `(post_no, att)` using `self.naming_config()`.
    pub fn format_attachment_thumb_stem(&self, post_no: u64, att: &PostAttachment) -> String {
        self.naming_config().format_attachment_thumb_stem(post_no, att)
    }

    /// Formats the archive filename for `post`'s primary attachment using `self.naming_config()`.
    pub fn format_post_original_filename(&self, post: &Post) -> String {
        if let Some(first) = post.effective_attachments().first() {
            return self.format_attachment_filename(post.no, first);
        }
        Self::post_original_filename(post)
    }

    /// Returns the target path for saving a post's primary original media file inside its thread archive directory.
    pub fn post_original_path(&self, board: &str, thread_no: u64, post: &Post) -> PathBuf {
        self.resolve_thread_dir(post.effective_board(board), post.time, thread_no)
            .join(self.format_post_original_filename(post))
    }

    /// Returns the dedicated directory for storing/retrieving original media in board view:
    /// `{storage_dir}/{site_id}/{board}/{year_month}/index/`
    pub fn board_index_media_dir(&self, board: &str, year_month: &str) -> PathBuf {
        let clean = Self::clean_board(board);
        let clean_ym = {
            let s = sanitize_single_segment(year_month, 32);
            if s.is_empty() || s == "." || s == ".." {
                "1970-01".to_string()
            } else {
                s
            }
        };
        self.site_root().join(clean).join(clean_ym).join("index")
    }

    /// Returns the dedicated thumbnails directory for board view:
    /// `{storage_dir}/{site_id}/{board}/{year_month}/index/thumbnails/`
    pub fn board_index_thumbnails_dir(&self, board: &str, year_month: &str) -> PathBuf {
        self.board_index_media_dir(board, year_month).join("thumbnails")
    }

    /// Returns the dedicated directory for storing country/custom flag icons:
    /// `{storage_dir}/{site_id}/flags/`.
    pub fn flags_dir(&self) -> PathBuf {
        self.site_root().join("flags")
    }

    /// Returns the local filesystem path for a country flag icon: `{storage_dir}/{site_id}/flags/{slug}.gif`.
    pub fn country_flag_path(&self, code: &str) -> PathBuf {
        let slug = sanitize_flag_id(code);
        self.flags_dir().join(format!("{slug}.gif"))
    }

    /// Returns the path to a board-level cached JSON file (`{storage_dir}/{site_id}/{board}/{filename}`).
    pub fn cached_file_path(&self, board: &str, filename: &str) -> PathBuf {
        let clean = Self::clean_board(board);
        let clean_fname = {
            let s = sanitize_single_segment(filename, 160);
            if s.is_empty() || s == "." || s == ".." {
                "cache.json".to_string()
            } else {
                s
            }
        };
        self.site_root().join(clean).join(clean_fname)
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

    pub fn load_cached_file_with_mtime(
        &self,
        board: &str,
        filename: &str,
    ) -> Option<(String, Option<i64>)> {
        let path = self.cached_file_path(board, filename);
        let content = std::fs::read_to_string(&path).ok()?;
        let mtime_unix = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        Some((content, mtime_unix))
    }

    fn is_cached_media_file(&self, path: &Path) -> bool {
        self.caches
            .valid_media
            .read()
            .ok()
            .is_some_and(|valid| valid.contains(path))
    }

    fn peek_cached_thumb_in_dir(&self, dir: &Path, thumb_stem: &str) -> Option<PathBuf> {
        let stripped = strip_known_thumb_ext(thumb_stem);
        if stripped.is_empty() {
            return None;
        }
        let clean = sanitize_media_stem_component(stripped, "thumb");
        for ext in THUMB_EXTENSIONS {
            let candidate = dir.join(format!("{clean}{ext}"));
            if self.is_cached_media_file(&candidate) {
                return Some(candidate);
            }
        }
        if let Some(without_s) = clean.strip_suffix('s')
            && without_s.chars().all(|c| c.is_ascii_digit())
        {
            let legacy = dir.join(format!("{without_s}.jpg"));
            if self.is_cached_media_file(&legacy) {
                return Some(legacy);
            }
        }
        None
    }

    fn probe_thumb_in_dir(&self, dir: &Path, thumb_stem: &str) -> Option<PathBuf> {
        let stripped = strip_known_thumb_ext(thumb_stem);
        if stripped.is_empty() {
            return None;
        }
        let clean = sanitize_media_stem_component(stripped, "thumb");
        for ext in THUMB_EXTENSIONS {
            let candidate = dir.join(format!("{clean}{ext}"));
            if self.is_valid_media(&candidate) {
                return Some(candidate);
            }
        }
        if let Some(without_s) = clean.strip_suffix('s')
            && without_s.chars().all(|c| c.is_ascii_digit())
        {
            let legacy = dir.join(format!("{without_s}.jpg"));
            if self.is_valid_media(&legacy) {
                return Some(legacy);
            }
        }
        None
    }

    /// Zero-syscall in-memory lookup for any [`MediaRef`] against this store's validated caches.
    pub fn peek_media_ref(&self, media: &MediaRef) -> Option<PathBuf> {
        match media {
            MediaRef::Empty => None,
            MediaRef::ThreadThumbnail {
                site,
                board,
                thread_no,
                post_time,
                thumb_stem,
                fallback_orig_filename,
            } => {
                let store = match site {
                    Some(sid) if sid != &self.site_id => self.with_site_id(sid),
                    _ => self.clone(),
                };
                let clean_board = Self::clean_board(board);
                let key = (store.site_id.clone(), clean_board.clone(), *thread_no);
                let direct_dir = store.thread_dir(&clean_board, *post_time, *thread_no);
                let rolling_dir = store.rolling_thread_dir(&clean_board, *post_time, *thread_no);
                let thread_dir = store
                    .caches
                    .thread_dirs
                    .read()
                    .ok()
                    .and_then(|cache| cache.get(&key).cloned())
                    .unwrap_or_else(|| direct_dir.clone());
                let clean_stem = strip_known_thumb_ext(thumb_stem);
                for dir in [&thread_dir, &direct_dir, &rolling_dir] {
                    let thumb_dir = dir.join("thumbnails");
                    if let Some(hit) = store.peek_cached_thumb_in_dir(&thumb_dir, thumb_stem) {
                        return Some(hit);
                    }
                    if let Some(aliased) = store.peek_media_alias(dir, clean_stem) {
                        return Some(aliased);
                    }
                }
                let mut candidate_yms = vec![Self::year_month_from_timestamp(*post_time)];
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
                    let bdir = store.board_index_thumbnails_dir(&clean_board, &ym);
                    if let Some(hit) = store.peek_cached_thumb_in_dir(&bdir, thumb_stem) {
                        return Some(hit);
                    }
                }
                if let Some(orig_fname) = fallback_orig_filename {
                    for dir in [&thread_dir, &direct_dir] {
                        let orig = dir.join(orig_fname);
                        if store.is_cached_media_file(&orig) {
                            return Some(orig);
                        }
                        if let Some(aliased_orig) = store.peek_media_alias(dir, orig_fname) {
                            return Some(aliased_orig);
                        }
                        if *dir == direct_dir {
                            break;
                        }
                    }
                }
                None
            }
            MediaRef::ThreadOriginal {
                site,
                board,
                thread_no,
                post_time,
                filename,
            } => {
                let store = match site {
                    Some(sid) if sid != &self.site_id => self.with_site_id(sid),
                    _ => self.clone(),
                };
                let clean_board = Self::clean_board(board);
                let key = (store.site_id.clone(), clean_board.clone(), *thread_no);
                let direct_dir = store.thread_dir(&clean_board, *post_time, *thread_no);
                let rolling_dir = store.rolling_thread_dir(&clean_board, *post_time, *thread_no);
                let thread_dir = store
                    .caches
                    .thread_dirs
                    .read()
                    .ok()
                    .and_then(|cache| cache.get(&key).cloned())
                    .unwrap_or_else(|| direct_dir.clone());
                for dir in [&thread_dir, &direct_dir, &rolling_dir] {
                    let candidate = dir.join(filename);
                    if store.is_cached_media_file(&candidate) {
                        return Some(candidate);
                    }
                    if let Some(aliased) = store.peek_media_alias(dir, filename) {
                        return Some(aliased);
                    }
                }
                None
            }
            MediaRef::BoardThumbnail {
                site,
                board,
                post_time,
                thumb_stem,
            } => {
                let store = match site {
                    Some(sid) if sid != &self.site_id => self.with_site_id(sid),
                    _ => self.clone(),
                };
                let clean_board = Self::clean_board(board);
                let ym = Self::year_month_from_timestamp(*post_time);
                let bdir = store.board_index_thumbnails_dir(&clean_board, &ym);
                store.peek_cached_thumb_in_dir(&bdir, thumb_stem)
            }
            MediaRef::BoardOriginal {
                site,
                board,
                op_time,
                filename,
            } => {
                let store = match site {
                    Some(sid) if sid != &self.site_id => self.with_site_id(sid),
                    _ => self.clone(),
                };
                let clean_board = Self::clean_board(board);
                let ym = Self::year_month_from_timestamp(*op_time);
                let candidate = store.board_index_media_dir(&clean_board, &ym).join(filename);
                store.is_cached_media_file(&candidate).then_some(candidate)
            }
            MediaRef::CatalogThumbnail {
                site,
                board,
                thread_no,
                post_time,
                thumb_stem,
            } => {
                let store = match site {
                    Some(sid) if sid != &self.site_id => self.with_site_id(sid),
                    _ => self.clone(),
                };
                let clean_board = Self::clean_board(board);
                let ym = Self::year_month_from_timestamp(*post_time);
                let bdir = store.board_index_thumbnails_dir(&clean_board, &ym);
                if let Some(hit) = store.peek_cached_thumb_in_dir(&bdir, thumb_stem) {
                    return Some(hit);
                }
                let key = (store.site_id.clone(), clean_board.clone(), *thread_no);
                let thread_dir = store
                    .caches
                    .thread_dirs
                    .read()
                    .ok()
                    .and_then(|cache| cache.get(&key).cloned())
                    .unwrap_or_else(|| store.thread_dir(&clean_board, *post_time, *thread_no));
                store
                    .peek_cached_thumb_in_dir(&thread_dir.join("thumbnails"), thumb_stem)
                    .or_else(|| {
                        store.peek_media_alias(&thread_dir, strip_known_thumb_ext(thumb_stem))
                    })
            }
            MediaRef::Flag { site, flag_id } => {
                let store = match site {
                    Some(sid) if sid != &self.site_id => self.with_site_id(sid),
                    _ => self.clone(),
                };
                let slug = sanitize_flag_id(flag_id);
                if slug.is_empty() {
                    return None;
                }
                let fdir = store.flags_dir();
                for ext in FLAG_EXTENSIONS {
                    let candidate = fdir.join(format!("{slug}{ext}"));
                    if store.is_cached_media_file(&candidate) {
                        return Some(candidate);
                    }
                }
                None
            }
        }
    }

    /// Non-blocking in-memory lookup for a thread post's cached thumbnail path.
    pub fn peek_cached_thread_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        self.peek_media_ref(&post.thread_thumb_ref(board, thread_no))
    }

    /// Resolves a thread post's primary thumbnail path (promoting board-index thumbnails when present).
    pub fn resolve_thread_thumbnail(&self, board: &str, thread_no: u64, post: &Post) -> Option<PathBuf> {
        let atts = post.effective_attachments();
        let first = atts.first()?;
        self.resolve_attachment_thumbnail_for_post(
            post.effective_board(board),
            thread_no,
            post.time,
            post.no,
            first,
        )
    }

    /// Resolves a specific [`PostAttachment`]'s thumbnail path inside `(board, thread_no)`.
    pub fn resolve_attachment_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        post_time: u64,
        att: &PostAttachment,
    ) -> Option<PathBuf> {
        self.resolve_attachment_thumbnail_for_post(board, thread_no, post_time, thread_no, att)
    }

    /// Resolves a specific [`PostAttachment`]'s thumbnail path for `post_no` inside `(board, thread_no)`,
    /// checking both the active `ArchiveNamingConfig` stem and legacy `{tim}s` stem.
    pub fn resolve_attachment_thumbnail_for_post(
        &self,
        board: &str,
        thread_no: u64,
        post_time: u64,
        post_no: u64,
        att: &PostAttachment,
    ) -> Option<PathBuf> {
        let clean_board = Self::clean_board(board);
        let thread_dir = self.resolve_thread_dir(&clean_board, post_time, thread_no);
        let direct_dir = self.thread_dir(&clean_board, post_time, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");
        let canonical_stem = att.thumb_stem();
        let templated_stem = self.format_attachment_thumb_stem(post_no, att);

        for dir in [&thread_dir, &direct_dir] {
            let tdir = dir.join("thumbnails");
            if let Some(hit) = self.probe_thumb_in_dir(&tdir, &templated_stem) {
                if templated_stem != canonical_stem {
                    self.record_media_alias(dir, &canonical_stem, &hit);
                }
                return Some(hit);
            }
            if templated_stem != canonical_stem
                && let Some(hit) = self.probe_thumb_in_dir(&tdir, &canonical_stem)
            {
                return Some(hit);
            }
            if *dir == direct_dir {
                break;
            }
        }

        let mut candidate_yms = vec![Self::year_month_from_timestamp(post_time)];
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
            let bdir = self.board_index_thumbnails_dir(&clean_board, &ym);
            if let Some(board_thumb) = self.probe_thumb_in_dir(&bdir, &canonical_stem) {
                let _ = std::fs::create_dir_all(&thumb_dir);
                let ext = board_thumb
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!(".{e}"))
                    .unwrap_or_else(|| ".jpg".to_string());
                let promoted = thumb_dir.join(format!("{templated_stem}{ext}"));
                if std::fs::copy(&board_thumb, &promoted).is_ok() {
                    if let Ok(mut neg) = self.caches.negative_media.write() {
                        neg.remove(&promoted);
                    }
                    if self.is_valid_media(&promoted) {
                        if templated_stem != canonical_stem {
                            self.record_media_alias(&thread_dir, &canonical_stem, &promoted);
                        }
                        return Some(promoted);
                    }
                }
                return Some(board_thumb);
            }
        }

        if att.is_raster_fallback_thumb()
            && let Some(orig) =
                self.get_existing_attachment_media_for_post(&clean_board, thread_no, post_time, post_no, att)
        {
            return Some(orig);
        }

        None
    }

    /// Returns the save path for a thread post's primary thumbnail using `ArchiveNamingConfig`.
    pub fn thread_thumbnail_save_path(&self, board: &str, thread_no: u64, post: &Post) -> PathBuf {
        let clean_board = Self::clean_board(post.effective_board(board));
        let stem = post
            .effective_attachments()
            .first()
            .map(|att| self.format_attachment_thumb_stem(post.no, att))
            .unwrap_or_else(|| format!("{}s", post.tim.unwrap_or(post.no)));
        self.resolve_thread_dir(&clean_board, post.time, thread_no)
            .join("thumbnails")
            .join(format!("{stem}.jpg"))
    }

    /// Returns the canonical save path for a board-index post's primary thumbnail.
    pub fn board_thumbnail_save_path(&self, board: &str, op_or_post: &Post) -> PathBuf {
        let clean_board = Self::clean_board(op_or_post.effective_board(board));
        let stem = op_or_post
            .effective_attachments()
            .first()
            .map(PostAttachment::thumb_stem)
            .unwrap_or_else(|| format!("{}s", op_or_post.tim.unwrap_or(op_or_post.no)));
        let ym = Self::year_month_from_timestamp(op_or_post.time);
        self.board_index_thumbnails_dir(&clean_board, &ym)
            .join(format!("{stem}.jpg"))
    }

    /// Promotes any already-downloaded board-index thumbnails into the thread's `thumbnails/` folder.
    pub fn promote_board_thumbnails_for_thread(&self, board: &str, thread: &Thread) {
        let Some(op) = thread.op() else { return };
        let clean_board = Self::clean_board(op.effective_board(board));
        let thread_no = op.no;
        let op_title = op.clean_sub().or_else(|| op.clean_com());
        let _ = self.ensure_thread_dir(&clean_board, op.time, thread_no, op_title.as_deref());

        for post in &thread.posts {
            for att in post.effective_attachments().iter() {
                let _ = self.resolve_attachment_thumbnail_for_post(
                    &clean_board,
                    thread_no,
                    post.time,
                    post.no,
                    att,
                );
            }
        }
    }

    /// Returns the local path to an already-downloaded primary original media file for a thread post
    /// if it exists and passes magic-byte/attachment validation (checking both templated and `{tim}.{ext}`).
    pub fn get_existing_thread_media(&self, board: &str, thread_no: u64, post: &Post) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        let atts = post.effective_attachments();
        if let Some(first) = atts.first() {
            return self.get_existing_attachment_media_for_post(
                post.effective_board(board),
                thread_no,
                post.time,
                post.no,
                first,
            );
        }
        let candidate = self.post_original_path(board, thread_no, post);
        self.is_valid_media(&candidate).then_some(candidate)
    }

    /// Returns the local path to an already-downloaded [`PostAttachment`] original file if valid.
    pub fn get_existing_attachment_media(
        &self,
        board: &str,
        thread_no: u64,
        post_time: u64,
        att: &PostAttachment,
    ) -> Option<PathBuf> {
        self.get_existing_attachment_media_for_post(board, thread_no, post_time, thread_no, att)
    }

    /// Checks both the templated filename (`ArchiveNamingConfig`) and canonical `{tim}.{ext}` / `{sha256}.{ext}`
    /// inside `(board, thread_no)` so existing archives and templated archives both resolve seamlessly.
    pub fn get_existing_attachment_media_for_post(
        &self,
        board: &str,
        thread_no: u64,
        post_time: u64,
        post_no: u64,
        att: &PostAttachment,
    ) -> Option<PathBuf> {
        let thread_dir = self.resolve_thread_dir(board, post_time, thread_no);
        let direct_dir = self.thread_dir(board, post_time, thread_no);
        let canonical_fname = att.original_filename();
        let templated_fname = self.format_attachment_filename(post_no, att);

        for dir in [&thread_dir, &direct_dir] {
            let templated_path = dir.join(&templated_fname);
            if self.is_valid_media(&templated_path) {
                if templated_fname != canonical_fname {
                    self.record_media_alias(dir, &canonical_fname, &templated_path);
                }
                return Some(templated_path);
            }
            if templated_fname != canonical_fname {
                let legacy_path = dir.join(&canonical_fname);
                if self.is_valid_media(&legacy_path) {
                    return Some(legacy_path);
                }
            }
            if *dir == direct_dir {
                break;
            }
        }
        None
    }

    /// Resolves a board-index OP or preview post's thumbnail strictly from the in-memory
    /// validated media cache without performing any filesystem I/O.
    pub fn peek_cached_board_thumbnail(&self, board: &str, op_or_post: &Post) -> Option<PathBuf> {
        if !op_or_post.has_file() {
            return None;
        }
        self.peek_media_ref(&op_or_post.board_thumb_ref(board))
    }

    /// Non-blocking in-memory lookup for a thread post's cached original media path.
    pub fn peek_cached_thread_original(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        self.peek_media_ref(&post.thread_original_ref(board, thread_no))
    }

    /// Non-blocking in-memory lookup for a board-index post's cached original media path.
    pub fn peek_cached_board_original(
        &self,
        board: &str,
        op_time: u64,
        post: &Post,
    ) -> Option<PathBuf> {
        if !post.has_file() {
            return None;
        }
        self.peek_media_ref(&post.board_original_ref(board, op_time))
    }

    /// Non-blocking in-memory lookup for a catalog thread's cached OP thumbnail path.
    pub fn peek_cached_catalog_thumbnail(
        &self,
        board: &str,
        ct: &crate::model::api::catalog::CatalogThread,
    ) -> Option<PathBuf> {
        if !ct.has_file() {
            return None;
        }
        self.peek_media_ref(&ct.thumb_ref(board))
    }

    /// Non-blocking in-memory lookup for a cached country/custom flag path.
    pub fn peek_cached_country_flag(&self, code: &str) -> Option<PathBuf> {
        let r = MediaRef::flag(Some(self.site_id.clone()), code);
        self.peek_media_ref(&r)
    }

    /// Resolves a country/custom flag icon on disk across `.gif`, `.png`, `.webp`, `.jpg`.
    pub fn resolve_flag_path(&self, code_or_path: &str) -> Option<PathBuf> {
        let slug = sanitize_flag_id(code_or_path);
        if slug.is_empty() {
            return None;
        }
        let fdir = self.flags_dir();
        for ext in FLAG_EXTENSIONS {
            let candidate = fdir.join(format!("{slug}{ext}"));
            if self.is_valid_media(&candidate) {
                return Some(candidate);
            }
        }
        None
    }

    /// Off-thread helper that probes and warms in-memory directory and validated media caches
    /// (all attachment thumbnails, existing originals, and poster flags) for all posts in `thread`.
    pub fn warm_thread_media_cache(&self, board: &str, thread_no: u64, thread: &Thread) {
        let clean_b = Self::clean_board(board);
        if clean_b.is_empty() || thread_no == 0 {
            return;
        }
        self.invalidate_negative_caches();
        let _ = self.find_thread_dir(&clean_b, thread_no);
        for p in &thread.posts {
            let eff_b = Self::clean_board(p.effective_board(&clean_b));
            for att in p.effective_attachments().iter() {
                let _ =
                    self.resolve_attachment_thumbnail_for_post(&eff_b, thread_no, p.time, p.no, att);
                let _ =
                    self.get_existing_attachment_media_for_post(&eff_b, thread_no, p.time, p.no, att);
            }
            if let Some(ref f_override) = p.flag_url_override {
                let _ = self.resolve_flag_path(f_override);
            } else if let Some(ref code) = p.country {
                let _ = self.resolve_flag_path(code);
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
            for post in &thread.posts {
                let eff_b = Self::clean_board(post.effective_board(&clean_b));
                let media_dir = self.board_index_media_dir(&eff_b, &ym);
                for att in post.effective_attachments().iter() {
                    let bdir = self.board_index_thumbnails_dir(&eff_b, &ym);
                    let _ = self.probe_thumb_in_dir(&bdir, &att.thumb_stem());
                    let orig = media_dir.join(att.original_filename());
                    let _ = self.is_valid_media(&orig);
                }
                if let Some(ref f_override) = post.flag_url_override {
                    let _ = self.resolve_flag_path(f_override);
                } else if let Some(ref code) = post.country {
                    let _ = self.resolve_flag_path(code);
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
            let eff_b = Self::clean_board(ct.effective_board(&clean_b));
            self.probe_catalog_thumbnail(&eff_b, ct);
        }
    }

    /// Off-thread helper that probes and warms OP thumbnails and originals for indexed archive records.
    pub fn warm_archive_records_media_cache(
        &self,
        records: &[crate::model::db::ArchivedThreadRecord],
    ) {
        for rec in records {
            let rec_site = SiteId::parse(rec.effective_site()).unwrap_or_else(SiteId::four_chan);
            let site_store = self.with_site_id(&rec_site);
            if !rec.folder_path.trim().is_empty() {
                let rec_dir = if Path::new(&rec.folder_path).is_absolute() {
                    PathBuf::from(&rec.folder_path)
                } else {
                    self.storage_dir.join(&rec.folder_path)
                };
                if rec_dir.is_dir()
                    && let Ok(mut cache) = site_store.caches.thread_dirs.write()
                {
                    cache.insert(
                        (rec_site.clone(), Self::clean_board(&rec.board), rec.thread_no),
                        rec_dir,
                    );
                }
            }
            if rec.op_media_tim.is_some() || rec.op_media_sha256.is_some() {
                let op = rec.to_op_post();
                let _ = site_store.resolve_thread_thumbnail(&rec.board, rec.thread_no, &op);
                let _ = site_store.get_existing_thread_media(&rec.board, rec.thread_no, &op);
            }
        }
    }

    /// Resolves a board-index OP or preview post's thumbnail from `{site}/{board}/{YYYY-MM}/index/thumbnails/`.
    pub fn resolve_board_thumbnail(&self, board: &str, op_or_post: &Post) -> Option<PathBuf> {
        let atts = op_or_post.effective_attachments();
        let first = atts.first()?;
        let clean_board = Self::clean_board(op_or_post.effective_board(board));
        let ym = Self::year_month_from_timestamp(op_or_post.time);
        let thumb_dir = self.board_index_thumbnails_dir(&clean_board, &ym);
        self.probe_thumb_in_dir(&thumb_dir, &first.thumb_stem())
    }

    /// Probes and warms the validated media cache for a catalog thread's OP thumbnail.
    pub fn probe_catalog_thumbnail(
        &self,
        clean_board: &str,
        ct: &crate::model::api::catalog::CatalogThread,
    ) {
        if let Some(stem) = ct.thumb_stem() {
            let ym = Self::year_month_from_timestamp(ct.time);
            let bdir = self.board_index_thumbnails_dir(clean_board, &ym);
            if self.probe_thumb_in_dir(&bdir, &stem).is_none() {
                let tdir = self.thread_thumbnails_dir(clean_board, ct.time, ct.no);
                let _ = self.probe_thumb_in_dir(&tdir, &stem);
            }
        }
    }

    /// Saves thread JSON into the thread's archive directory (reusing any existing directory first,
    /// or creating a new directory formatted with `ArchiveNamingConfig`), promotes any existing
    /// board-index thumbnails into `thumbnails/`, and synchronizes SQLite `archive.db`.
    pub fn save_thread_json(&self, board: &str, thread_no: u64, content: &str) -> Option<PathBuf> {
        let clean_board = Self::clean_board(board);
        let parsed = serde_json::from_str::<Thread>(content).ok();
        let op_time = parsed
            .as_ref()
            .and_then(|t| t.posts.first().map(|p| p.time))
            .unwrap_or(0);
        let op_title = parsed
            .as_ref()
            .and_then(|t| t.op())
            .and_then(|op| op.clean_sub().or_else(|| op.clean_com()));
        let thread_dir = self
            .ensure_thread_dir(&clean_board, op_time, thread_no, op_title.as_deref())
            .ok()?;
        let json_path = thread_dir.join("thread.json");
        if std::fs::write(&json_path, content).is_ok() {
            self.invalidate_negative_caches();
            if let Some(ref thread) = parsed {
                self.promote_board_thumbnails_for_thread(&clean_board, thread);
            }
            self.sync_thread_dir_in_db(&clean_board, thread_no, &thread_dir, content);
            return Some(json_path);
        }
        None
    }

    /// Saves thread JSON into `rolling_cache/{site}/{board}/{YYYY-MM}/{thread}/thread.json`
    /// without indexing it into `archive.db`. If the thread is already permanently archived,
    /// delegates to [`Self::save_thread_json`] so permanent archives keep updating in place.
    pub fn save_thread_json_to_rolling_cache(
        &self,
        board: &str,
        thread_no: u64,
        content: &str,
    ) -> Option<PathBuf> {
        let clean_board = Self::clean_board(board);
        if self.is_thread_permanently_archived(&clean_board, thread_no) {
            return self.save_thread_json(&clean_board, thread_no, content);
        }
        let parsed = serde_json::from_str::<Thread>(content).ok();
        let op_time = parsed
            .as_ref()
            .and_then(|t| t.posts.first().map(|p| p.time))
            .unwrap_or(0);
        let op_title = parsed
            .as_ref()
            .and_then(|t| t.op())
            .and_then(|op| op.clean_sub().or_else(|| op.clean_com()));
        let thread_dir = self
            .ensure_rolling_thread_dir(&clean_board, op_time, thread_no, op_title.as_deref())
            .ok()?;
        let json_path = thread_dir.join("thread.json");
        if std::fs::write(&json_path, content).is_ok() {
            self.invalidate_negative_caches();
            if let Some(ref thread) = parsed {
                for post in &thread.posts {
                    for att in post.effective_attachments().iter() {
                        let _ = self.resolve_attachment_thumbnail_for_post(
                            &clean_board,
                            thread_no,
                            post.time,
                            post.no,
                            att,
                        );
                    }
                }
            }
            return Some(json_path);
        }
        None
    }

    /// Serializes `thread` and saves it into `rolling_cache/` without indexing it in `archive.db`
    /// (unless the thread is already permanently archived).
    pub fn save_thread_to_rolling_cache(
        &self,
        board: &str,
        thread_no: u64,
        thread: &Thread,
    ) -> Option<PathBuf> {
        let serialized = serde_json::to_string(thread).ok()?;
        self.save_thread_json_to_rolling_cache(board, thread_no, &serialized)
    }

    fn evict_dir_from_caches(&self, dir: &Path, clean_board: &str, thread_no: u64) {
        let key = (self.site_id.clone(), clean_board.to_string(), thread_no);
        if let Ok(mut valid) = self.caches.valid_media.write() {
            valid.retain(|p| !p.starts_with(dir));
        }
        if let Ok(mut neg) = self.caches.negative_media.write() {
            neg.retain(|p| !p.starts_with(dir));
        }
        if let Ok(mut aliases) = self.caches.media_aliases.write() {
            aliases.retain(|(d, _), v| !d.starts_with(dir) && !v.starts_with(dir));
        }
        if let Ok(mut cache) = self.caches.thread_dirs.write() {
            cache.remove(&key);
        }
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&key);
        }
    }

    /// Promotes a thread from `rolling_cache/` (if present) or RAM into permanent
    /// `storage_directory/{site}/{board}/{YYYY-MM}/{thread}/`, writes/updates `thread.json`,
    /// and indexes it in `archive.db`.
    pub fn archive_thread(
        &self,
        board: &str,
        thread_no: u64,
        thread: Option<&Thread>,
    ) -> Result<PathBuf, String> {
        let clean_board = Self::clean_board(board);
        let key = (self.site_id.clone(), clean_board.clone(), thread_no);

        // If already permanently archived, update thread.json if provided and ensure DB sync.
        if let Some(perm_dir) = self.find_permanent_thread_dir(&clean_board, thread_no) {
            if let Some(t) = thread {
                let serialized = serde_json::to_string(t).map_err(|e| e.to_string())?;
                std::fs::create_dir_all(perm_dir.join("thumbnails"))
                    .map_err(|e| format!("Failed to prepare thread dir: {e}"))?;
                std::fs::write(perm_dir.join("thread.json"), &serialized)
                    .map_err(|e| format!("Failed to write thread.json: {e}"))?;
                self.sync_thread_dir_in_db(&clean_board, thread_no, &perm_dir, &serialized);
                self.warm_thread_media_cache(&clean_board, thread_no, t);
            } else {
                self.sync_thread_in_db(&clean_board, thread_no);
            }
            if let Ok(mut cache) = self.caches.thread_dirs.write() {
                cache.insert(key, perm_dir.clone());
            }
            return Ok(perm_dir);
        }

        let rolling_dir = self.find_rolling_thread_dir(&clean_board, thread_no);
        let loaded_from_rolling: Option<Thread> = if thread.is_none() {
            rolling_dir
                .as_ref()
                .and_then(|d| std::fs::read_to_string(d.join("thread.json")).ok())
                .and_then(|raw| parse_thread(&raw).ok())
        } else {
            None
        };
        let eff_thread = thread.or(loaded_from_rolling.as_ref());
        let op_time = eff_thread
            .and_then(|t| t.posts.first().map(|p| p.time))
            .unwrap_or(0);
        let op_title = eff_thread
            .and_then(|t| t.op())
            .and_then(|op| op.clean_sub().or_else(|| op.clean_com()));
        let target_dir =
            self.thread_dir_with_title(&clean_board, op_time, thread_no, op_title.as_deref());

        if let Some(src_rolling) = rolling_dir {
            move_dir_atomic_or_copy(&src_rolling, &target_dir)?;
            self.evict_dir_from_caches(&src_rolling, &clean_board, thread_no);
            cleanup_empty_parents(&src_rolling, &self.rolling_cache_root());
        } else {
            std::fs::create_dir_all(target_dir.join("thumbnails"))
                .map_err(|e| format!("Failed to create permanent archive dir: {e}"))?;
        }

        if let Ok(mut cache) = self.caches.thread_dirs.write() {
            cache.insert(key.clone(), target_dir.clone());
        }
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&key);
        }

        if let Some(t) = thread {
            let serialized = serde_json::to_string(t).map_err(|e| e.to_string())?;
            std::fs::write(target_dir.join("thread.json"), &serialized)
                .map_err(|e| format!("Failed to write thread.json: {e}"))?;
            self.invalidate_negative_caches();
            self.promote_board_thumbnails_for_thread(&clean_board, t);
            self.sync_thread_dir_in_db(&clean_board, thread_no, &target_dir, &serialized);
            self.warm_thread_media_cache(&clean_board, thread_no, t);
        } else if let Ok(raw) = std::fs::read_to_string(target_dir.join("thread.json")) {
            self.invalidate_negative_caches();
            self.sync_thread_dir_in_db(&clean_board, thread_no, &target_dir, &raw);
        }

        Ok(target_dir)
    }

    /// Demotes or removes a permanently archived thread:
    /// - Always removes its row from `archive.db`.
    /// - Under [`scry_core::RetentionPolicy::RollingWithArchived`]: moves its folder from
    ///   permanent `storage_directory` back to `rolling_cache/`.
    /// - Under [`scry_core::RetentionPolicy::ArchivedOnly`] or
    ///   [`scry_core::RetentionPolicy::ArchiveEverything`]: removes the permanent folder on disk.
    pub fn unarchive_thread(
        &self,
        board: &str,
        thread_no: u64,
        policy: scry_core::RetentionPolicy,
    ) -> Result<(), String> {
        let clean_board = Self::clean_board(board);
        let key = (self.site_id.clone(), clean_board.clone(), thread_no);

        if self.storage_dir.join("archive.db").exists()
            && let Ok(db) = self.open_db()
        {
            let _ = db.delete_thread_for_site(self.site_id.as_str(), &clean_board, thread_no);
        }

        if let Some(perm_dir) = self.find_permanent_thread_dir(&clean_board, thread_no) {
            if policy.persists_rolling() {
                let parsed = std::fs::read_to_string(perm_dir.join("thread.json"))
                    .ok()
                    .and_then(|raw| parse_thread(&raw).ok());
                let op_time = parsed
                    .as_ref()
                    .and_then(|t| t.posts.first().map(|p| p.time))
                    .unwrap_or(0);
                let op_title = parsed
                    .as_ref()
                    .and_then(|t| t.op())
                    .and_then(|op| op.clean_sub().or_else(|| op.clean_com()));
                let rolling_target = self.rolling_thread_dir_with_title(
                    &clean_board,
                    op_time,
                    thread_no,
                    op_title.as_deref(),
                );
                move_dir_atomic_or_copy(&perm_dir, &rolling_target)?;
                self.evict_dir_from_caches(&perm_dir, &clean_board, thread_no);
                cleanup_empty_parents(&perm_dir, &self.storage_dir);
                if let Ok(mut cache) = self.caches.thread_dirs.write() {
                    cache.insert(key, rolling_target);
                }
                self.invalidate_negative_caches();
                if let Some(ref t) = parsed {
                    self.warm_thread_media_cache(&clean_board, thread_no, t);
                }
            } else {
                if perm_dir.exists() {
                    std::fs::remove_dir_all(&perm_dir)
                        .map_err(|e| format!("Failed to remove archived thread dir: {e}"))?;
                }
                self.evict_dir_from_caches(&perm_dir, &clean_board, thread_no);
                cleanup_empty_parents(&perm_dir, &self.storage_dir);
            }
        }

        Ok(())
    }

    /// Evicts expired or over-budget thread folders from `rolling_cache_root()`:
    /// - Deletes any folder whose `thread.json` mtime is older than `max_age_days` (when > 0).
    /// - Evicts oldest-mtime folders until total rolling-cache size <= `max_size_mib` MiB (when > 0).
    pub fn prune_rolling_cache(
        &self,
        max_age_days: u32,
        max_size_mib: u32,
    ) -> RollingCachePruneReport {
        use scry_plugin_sdk::rolling_cache::{
            RollingPruneItem, dir_size_bytes, plan_rolling_evictions,
        };

        let mut report = RollingCachePruneReport::default();
        if max_age_days == 0 && max_size_mib == 0 {
            return report;
        }
        let root = self.rolling_cache_root();
        if !root.exists() {
            return report;
        }

        let folders = Self::find_archived_thread_folders_with_site(&root);
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let age_cutoff = if max_age_days > 0 {
            Some(now_unix.saturating_sub(i64::from(max_age_days).saturating_mul(86_400)))
        } else {
            None
        };

        let mut items: Vec<RollingPruneItem> = Vec::with_capacity(folders.len());
        let mut dirs: Vec<PathBuf> = Vec::with_capacity(folders.len());
        let mut total_bytes: u64 = 0;

        for (_sid, _board, dir) in folders {
            let cached_at_unix = std::fs::metadata(dir.join("thread.json"))
                .or_else(|_| std::fs::metadata(&dir))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let byte_len = dir_size_bytes(&dir);
            total_bytes = total_bytes.saturating_add(byte_len);
            items.push(RollingPruneItem {
                key: dir.to_string_lossy().into_owned(),
                cached_at_unix,
                byte_len,
            });
            dirs.push(dir);
        }

        let max_size_bytes = u64::from(max_size_mib).saturating_mul(1024 * 1024);
        let evicted_indices =
            plan_rolling_evictions(&items, max_age_days, max_size_bytes, now_unix);

        for idx in evicted_indices {
            if let (Some(item), Some(dir)) = (items.get(idx), dirs.get(idx))
                && std::fs::remove_dir_all(dir).is_ok()
            {
                self.evict_path_prefix_from_caches(dir);
                cleanup_empty_parents(dir, &root);
                total_bytes = total_bytes.saturating_sub(item.byte_len);
                report.freed_bytes = report.freed_bytes.saturating_add(item.byte_len);
                if age_cutoff.is_some_and(|cut| item.cached_at_unix < cut) {
                    report.evicted_age = report.evicted_age.saturating_add(1);
                } else {
                    report.evicted_size = report.evicted_size.saturating_add(1);
                }
            }
        }

        report.remaining_bytes = total_bytes;
        report
    }

    /// Throttled wrapper around [`Self::prune_rolling_cache`] (at most once every 30 seconds).
    pub fn maybe_prune_rolling_cache(&self, max_age_days: u32, max_size_mib: u32) {
        if max_age_days == 0 && max_size_mib == 0 {
            return;
        }
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if self
            .caches
            .rolling_prune_throttle
            .should_run_default(now_unix)
        {
            let _ = self.prune_rolling_cache(max_age_days, max_size_mib);
        }
    }

    fn evict_path_prefix_from_caches(&self, dir: &Path) {
        if let Ok(mut valid) = self.caches.valid_media.write() {
            valid.retain(|p| !p.starts_with(dir));
        }
        if let Ok(mut neg) = self.caches.negative_media.write() {
            neg.retain(|p| !p.starts_with(dir));
        }
        if let Ok(mut aliases) = self.caches.media_aliases.write() {
            aliases.retain(|(d, _), v| !d.starts_with(dir) && !v.starts_with(dir));
        }
        if let Ok(mut cache) = self.caches.thread_dirs.write() {
            cache.retain(|_, v| !v.starts_with(dir));
        }
    }

    /// Synchronizes an archived thread folder's `thread.json` and media status (`FullMediaArchive`)
    /// into SQLite `archive.db` for `self.site_id`.
    ///
    /// Strictly checks permanent `storage_dir` via [`Self::find_permanent_thread_dir`] so
    /// `rolling_cache/` threads are never indexed into permanent `archive.db`.
    pub fn sync_thread_in_db(&self, board: &str, thread_no: u64) {
        let clean_board = Self::clean_board(board);
        let Some(thread_dir) = self.find_permanent_thread_dir(&clean_board, thread_no) else {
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
            let naming = self.naming_config();
            let _ = db.upsert_thread_from_json_for_site_with_naming(
                self.site_id.as_str(),
                clean_board,
                thread_no,
                raw_json,
                thread_dir,
                &self.storage_dir,
                &naming,
            );
        }
    }

    /// Recursively scans `storage_dir` across all `{site_id}` subdirectories to find all archived
    /// thread folders containing `thread.json`, returning `(site_id, board_code, thread_dir)` tuples.
    pub fn find_archived_thread_folders_with_site(
        storage_root: &Path,
    ) -> Vec<(SiteId, String, PathBuf)> {
        let mut thread_dirs = Vec::new();
        Self::find_threads_recursive(storage_root, storage_root, 0, &mut thread_dirs);
        thread_dirs.sort_by(|a, b| a.2.cmp(&b.2));
        thread_dirs
    }

    /// Recursively scans `storage_dir` to find all archived thread directories containing `thread.json`,
    /// returning `(board_code, thread_dir)` pairs sorted by path.
    pub fn find_archived_thread_folders(&self) -> Vec<(String, PathBuf)> {
        Self::find_archived_thread_folders_with_site(&self.storage_dir)
            .into_iter()
            .map(|(_, board, path)| (board, path))
            .collect()
    }

    fn is_year_month_segment(seg: &str) -> bool {
        let bytes = seg.as_bytes();
        bytes.len() == 7
            && bytes[0..4].iter().all(u8::is_ascii_digit)
            && bytes[4] == b'-'
            && bytes[5..7].iter().all(u8::is_ascii_digit)
    }

    fn find_threads_recursive(
        current_dir: &Path,
        storage_root: &Path,
        depth: usize,
        results: &mut Vec<(SiteId, String, PathBuf)>,
    ) {
        if depth > 7 {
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
            if name_str.starts_with('.')
                || name_str == "flags"
                || name_str == "screenshots"
                || name_str == "thumbnails"
                || name_str == "index"
                || name_str == "rolling_cache"
            {
                continue;
            }
            if path.join("thread.json").exists() {
                let (mut site_id, mut board) = match path.strip_prefix(storage_root) {
                    Ok(rel) => {
                        let comps: Vec<String> = rel
                            .components()
                            .map(|c| c.as_os_str().to_string_lossy().to_string())
                            .collect();
                        if comps.len() >= 4 {
                            let sid = SiteId::parse(&comps[0]).unwrap_or_else(SiteId::four_chan);
                            (sid, comps[1].clone())
                        } else if comps.len() == 3 {
                            if Self::is_year_month_segment(&comps[1]) {
                                // Legacy `{board}/{YYYY-MM}/{thread}`
                                (SiteId::four_chan(), comps[0].clone())
                            } else if let Some(sid) = SiteId::parse(&comps[0]) {
                                // Custom `{site}/{board}/{thread}`
                                (sid, comps[1].clone())
                            } else {
                                (SiteId::four_chan(), comps[0].clone())
                            }
                        } else if let Some(first) = comps.first() {
                            (SiteId::four_chan(), first.clone())
                        } else {
                            (SiteId::four_chan(), "unknown".to_string())
                        }
                    }
                    Err(_) => (SiteId::four_chan(), "unknown".to_string()),
                };
                if (board == "unknown" || Self::is_year_month_segment(&board))
                    && let Ok(raw) = std::fs::read_to_string(path.join("thread.json"))
                    && let Ok(parsed) = serde_json::from_str::<Thread>(&raw)
                    && let Some(op) = parsed.op()
                {
                    if let Some(ref op_site) = op.site_id {
                        site_id = op_site.clone();
                    }
                    if let Some(ref ob) = op.origin_board
                        && !ob.trim().is_empty()
                    {
                        board = Self::clean_board(ob);
                    }
                }
                results.push((site_id, board, path));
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
        let naming = self.naming_config();
        db.rescan_archive_with_naming(&self.storage_dir, clean_rebuild, &naming)
    }

    /// Lists indexed archived threads, distinct sites, and distinct boards (scoped to `site` when specified) from SQLite `archive.db`.
    pub fn list_indexed_threads_filtered(
        &self,
        site: Option<&str>,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<FilteredArchiveListing, String> {
        let db = self.open_db().map_err(|e| e.to_string())?;
        let threads = db
            .list_threads_filtered(site, board, limit, offset)
            .map_err(|e| e.to_string())?;
        let sites = db.list_sites().unwrap_or_default();
        let boards = db.list_boards_for_site(site).unwrap_or_default();
        Ok((threads, sites, boards))
    }

    /// Lists indexed archived threads and distinct boards from SQLite `archive.db`.
    pub fn list_indexed_threads(
        &self,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<(Vec<crate::model::db::ArchivedThreadRecord>, Vec<String>), String> {
        let (threads, _sites, boards) =
            self.list_indexed_threads_filtered(None, board, limit, offset)?;
        Ok((threads, boards))
    }

    /// Rescans `{storage_dir}` across all sites and returns the scan report along with filtered threads, sites, and boards.
    pub fn rescan_and_list_indexed_threads_filtered(
        &self,
        site: Option<&str>,
        board: Option<&str>,
        clean_rebuild: bool,
    ) -> Result<FilteredArchiveRescanListing, String> {
        self.invalidate_negative_caches();
        let mut db = self.open_db().map_err(|e| e.to_string())?;
        let naming = self.naming_config();
        let report = db.rescan_archive_with_naming(&self.storage_dir, clean_rebuild, &naming)?;
        let threads = db
            .list_threads_filtered(site, board, Some(1000), None)
            .map_err(|e| e.to_string())?;
        let sites = db.list_sites().unwrap_or_default();
        let boards = db.list_boards_for_site(site).unwrap_or_default();
        Ok((report, threads, sites, boards))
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
        let (report, threads, _sites, boards) =
            self.rescan_and_list_indexed_threads_filtered(None, board, clean_rebuild)?;
        Ok((report, threads, boards))
    }

    /// Serializes `thread` and saves it to `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/thread.json`.
    pub fn save_thread(&self, board: &str, thread_no: u64, thread: &Thread) -> Option<PathBuf> {
        let serialized = serde_json::to_string(thread).ok()?;
        self.save_thread_json(board, thread_no, &serialized)
    }

    /// Loads cached thread JSON string from `{storage_dir}/{site_id}/{board}/{YYYY-MM}/{thread_no}/thread.json`.
    pub fn load_thread_json(&self, board: &str, thread_no: u64) -> Option<String> {
        if let Ok(mut missing) = self.caches.missing_thread_dirs.write() {
            missing.remove(&(self.site_id.clone(), Self::clean_board(board), thread_no));
        }
        let thread_dir = self.find_thread_dir(board, thread_no)?;
        std::fs::read_to_string(thread_dir.join("thread.json")).ok()
    }

    /// Loads and parses a cached `Thread` from `{storage_dir}/{site_id}/{board}/{YYYY-MM}/{thread_no}/thread.json`.
    pub fn load_thread(&self, board: &str, thread_no: u64) -> Option<Thread> {
        let json = self.load_thread_json(board, thread_no)?;
        let mut thread = parse_thread(&json).ok()?;
        thread.stamp_context(&self.site_id, board, thread_no);
        Some(thread)
    }

    /// Deletes a thread's archive folder on disk and removes its record from `archive.db` for an explicit `site`.
    pub fn delete_thread_for_site(&self, site: &str, board: &str, thread_no: u64) {
        let sid = SiteId::parse(site).unwrap_or_else(|| self.site_id.clone());
        let scoped = self.with_site_id(&sid);
        let clean = Self::clean_board(board);
        let key = (sid.clone(), clean, thread_no);
        if let Ok(db) = scoped.open_db() {
            let _ = db.delete_thread_for_site(sid.as_str(), board, thread_no);
        }
        if let Some(folder) = scoped.find_thread_dir(board, thread_no) {
            if folder.exists() {
                let _ = std::fs::remove_dir_all(&folder);
            }
            if let Ok(mut valid) = scoped.caches.valid_media.write() {
                valid.retain(|p| !p.starts_with(&folder));
            }
            if let Ok(mut neg) = scoped.caches.negative_media.write() {
                neg.retain(|p| !p.starts_with(&folder));
            }
            if let Ok(mut aliases) = scoped.caches.media_aliases.write() {
                aliases.retain(|(dir, _), v| !dir.starts_with(&folder) && !v.starts_with(&folder));
            }
        }
        if let Ok(mut cache) = scoped.caches.thread_dirs.write() {
            cache.remove(&key);
        }
        if let Ok(mut missing) = scoped.caches.missing_thread_dirs.write() {
            missing.remove(&key);
        }
    }

    /// Deletes a thread's archive folder on disk and removes its record from `archive.db` if present.
    pub fn delete_thread(&self, board: &str, thread_no: u64) {
        self.delete_thread_for_site(self.site_id.as_str(), board, thread_no);
    }

    /// Returns `true` when this store's SQLite `archive.db` already exists on disk.
    pub fn has_archive_db(&self) -> bool {
        self.storage_dir.join("archive.db").is_file()
    }

    /// Opens or creates the SQLite `archive.db` inside this `ArchiveStore`.
    pub fn open_db(&self) -> rusqlite::Result<ArchiveDatabase> {
        ArchiveDatabase::open_or_create(&self.storage_dir)
    }

    /// Looks up the parent `thread_no` for `(self.site_id, board, post_no)` in SQLite `post_index`.
    pub fn lookup_thread_no_for_post(&self, board: &str, post_no: u64) -> Option<u64> {
        let db_path = self.storage_dir.join("archive.db");
        if !db_path.exists() {
            return None;
        }
        let db = self.open_db().ok()?;
        db.lookup_thread_no_for_post_site(self.site_id.as_str(), board, post_no)
            .ok()
            .flatten()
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

    /// Scans the local storage directory and lists all locally archived threads.
    pub fn list_archived_threads(&self) -> Vec<ArchivedThreadSummary> {
        let mut summaries = Vec::new();
        for (board_name, t_path) in self.find_archived_thread_folders() {
            let thread_json = t_path.join("thread.json");
            if let Ok(content) = std::fs::read_to_string(&thread_json)
                && let Ok(thread) = parse_thread(&content)
            {
                let parsed_leaf_no = t_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| {
                        n.parse::<u64>()
                            .ok()
                            .or_else(|| n.split('-').next().and_then(|p| p.parse::<u64>().ok()))
                    });
                let Some(thread_no) = thread.op().map(|op| op.no).or(parsed_leaf_no) else {
                    continue;
                };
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

    /// Records a `(You)` post and its deletion password in `archive.db` for `self.site_id`.
    pub fn record_user_post(&self, board: &str, thread_no: u64, post_no: u64, password: &str) {
        if let Ok(db) = ArchiveDatabase::open_or_create(&self.storage_dir) {
            let _ =
                db.upsert_user_post_for_site(self.site_id.as_str(), board, thread_no, post_no, password);
        }
    }

    /// Removes a `(You)` post from `archive.db` for `self.site_id`.
    pub fn remove_user_post(&self, board: &str, post_no: u64) {
        if let Ok(db) = ArchiveDatabase::open_or_create(&self.storage_dir) {
            let _ = db.remove_user_post_for_site(self.site_id.as_str(), board, post_no);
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
        let existing = db
            .get_user_posts_for_thread_site(self.site_id.as_str(), board, thread_no)
            .unwrap_or_default();
        if existing.contains_key(&post_no) {
            let _ = db.remove_user_post_for_site(self.site_id.as_str(), board, post_no);
            false
        } else {
            let _ = db.upsert_user_post_for_site(
                self.site_id.as_str(),
                board,
                thread_no,
                post_no,
                default_password,
            );
            true
        }
    }

    /// Loads the `post_no -> password` map of `(You)` posts for `(self.site_id, board, thread_no)`.
    pub fn get_user_posts_for_thread(
        &self,
        board: &str,
        thread_no: u64,
    ) -> std::collections::HashMap<u64, String> {
        if !self.storage_dir.join("archive.db").exists() {
            return std::collections::HashMap::new();
        }
        ArchiveDatabase::open_or_create(&self.storage_dir)
            .and_then(|db| db.get_user_posts_for_thread_site(self.site_id.as_str(), board, thread_no))
            .unwrap_or_default()
    }

    /// Loads the `post_no -> password` map of all `(You)` posts on `(self.site_id, board)`.
    pub fn get_user_posts_for_board(
        &self,
        board: &str,
    ) -> std::collections::HashMap<u64, String> {
        if !self.storage_dir.join("archive.db").exists() {
            return std::collections::HashMap::new();
        }
        ArchiveDatabase::open_or_create(&self.storage_dir)
            .and_then(|db| db.get_user_posts_for_board_site(self.site_id.as_str(), board))
            .unwrap_or_default()
    }
}

fn strip_known_thumb_ext(raw: &str) -> &str {
    let trimmed = raw.trim();
    for ext in THUMB_EXTENSIONS {
        if let Some(stem) = trimmed.strip_suffix(ext) {
            return stem;
        }
    }
    trimmed
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn move_dir_atomic_or_copy(src: &Path, dst: &Path) -> Result<(), String> {
    if src == dst {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create destination parent {}: {e}", parent.display()))?;
    }
    if dst.exists() {
        copy_dir_recursive(src, dst)
            .map_err(|e| format!("Failed to merge dir {} -> {}: {e}", src.display(), dst.display()))?;
        let _ = std::fs::remove_dir_all(src);
        return Ok(());
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_dir_recursive(src, dst).map_err(|e| {
                format!("Failed to copy dir {} -> {}: {e}", src.display(), dst.display())
            })?;
            std::fs::remove_dir_all(src).map_err(|e| {
                format!("Failed to remove source dir {} after copy: {e}", src.display())
            })?;
            Ok(())
        }
    }
}

fn cleanup_empty_parents(leaf: &Path, stop_at: &Path) {
    let mut cur = leaf.parent();
    while let Some(dir) = cur {
        if dir == stop_at || !dir.starts_with(stop_at) {
            break;
        }
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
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

    #[test]
    fn test_archive_naming_templates_custom_paths_traversal_safety_and_legacy_compat() {
        use crate::model::archive_store::ArchiveNamingConfig;

        let sandbox = TestSandbox::new("archive_naming_templates_compat");

        // 1. Pre-populate a legacy site-less `{board}/{YYYY-MM}/{thread}` thread AND a standard `{site}/{board}/{YYYY-MM}/{thread}` thread with `{tim}.{ext}` media
        let legacy_dir = sandbox.join("g").join("2023-11").join("100");
        std::fs::create_dir_all(legacy_dir.join("thumbnails")).unwrap();
        let legacy_op = Post {
            no: 100,
            time: 1_700_000_000,
            name: "Anonymous".to_string(),
            sub: Some("Legacy Thread".to_string()),
            tim: Some(1_700_000_000_111),
            filename: Some("old_pic".to_string()),
            ext: Some(".jpg".to_string()),
            ..Default::default()
        };
        let legacy_json = serde_json::to_string(&Thread::new(vec![legacy_op.clone()])).unwrap();
        std::fs::write(legacy_dir.join("thread.json"), &legacy_json).unwrap();
        std::fs::write(legacy_dir.join("1700000000111.jpg"), VALID_1X1_JPEG).unwrap();
        std::fs::write(
            legacy_dir.join("thumbnails").join("1700000000111s.jpg"),
            VALID_1X1_JPEG,
        )
        .unwrap();

        let std_dir = sandbox.join("4chan").join("g").join("2023-11").join("200");
        std::fs::create_dir_all(std_dir.join("thumbnails")).unwrap();
        let std_op = Post {
            no: 200,
            time: 1_700_000_000,
            name: "Anonymous".to_string(),
            sub: Some("Standard Thread".to_string()),
            tim: Some(1_700_000_000_222),
            filename: Some("std_pic".to_string()),
            ext: Some(".png".to_string()),
            ..Default::default()
        };
        let std_json = serde_json::to_string(&Thread::new(vec![std_op.clone()])).unwrap();
        std::fs::write(std_dir.join("thread.json"), &std_json).unwrap();
        std::fs::write(std_dir.join("1700000000222.png"), VALID_1X1_PNG).unwrap();
        std::fs::write(
            std_dir.join("thumbnails").join("1700000000222s.jpg"),
            VALID_1X1_JPEG,
        )
        .unwrap();

        // 2. Configure custom ArchiveNamingConfig with all folder & filename tokens
        let custom_naming = ArchiveNamingConfig {
            thread_folder_template: "{site}/{board}/{YYYY}/{MM}/{DD}/{thread}-{title}".to_string(),
            media_filename_template: "{post}_{orig}_{index}_{md5}".to_string(),
        };
        let store = ArchiveStore::with_site_and_naming(
            &sandbox,
            SiteId::four_chan(),
            custom_naming.clone(),
        );

        // Path traversal sanitization on malicious templates / inputs
        let malicious = ArchiveNamingConfig {
            thread_folder_template: "../../etc/passwd/..".to_string(),
            media_filename_template: "../../secret/..".to_string(),
        };
        let safe_rel = malicious.format_thread_rel_path(
            "4chan",
            "../g",
            1_700_000_000,
            300,
            Some("../../Evil/Title"),
        );
        assert!(
            !safe_rel.is_absolute()
                && safe_rel
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
        );
        let evil_post = Post {
            no: 300,
            time: 1_700_000_000,
            tim: Some(1_700_000_000_333),
            filename: Some("../../evil/name".to_string()),
            ext: Some(".jpg".to_string()),
            md5: Some("ab/cd+ef==".to_string()),
            ..Default::default()
        };
        let evil_atts = evil_post.effective_attachments();
        let safe_fname = malicious.format_attachment_filename(300, &evil_atts[0]);
        assert!(!safe_fname.is_empty() && !safe_fname.contains('/') && !safe_fname.contains(".."));

        // 3. Existing legacy (#100) and standard (#200) threads and their `{tim}.{ext}` media MUST still resolve!
        assert_eq!(store.find_thread_dir("g", 100).as_deref(), Some(legacy_dir.as_path()));
        assert_eq!(store.find_thread_dir("g", 200).as_deref(), Some(std_dir.as_path()));
        assert_eq!(
            store.get_existing_thread_media("g", 100, &legacy_op).as_deref(),
            Some(legacy_dir.join("1700000000111.jpg").as_path())
        );
        assert_eq!(
            store.resolve_thread_thumbnail("g", 100, &legacy_op).as_deref(),
            Some(legacy_dir.join("thumbnails/1700000000111s.jpg").as_path())
        );
        assert_eq!(
            store.get_existing_thread_media("g", 200, &std_op).as_deref(),
            Some(std_dir.join("1700000000222.png").as_path())
        );

        // 4. Saving a NEW thread (#777) uses custom `ArchiveNamingConfig` for folder, media, thumbnails, and RelativeToData screenshots!
        let new_op = Post {
            no: 777,
            time: 1_700_000_000, // 2023-11-14 UTC
            name: "Anonymous".to_string(),
            sub: Some("Custom Template General".to_string()),
            tim: Some(1_700_000_000_777),
            filename: Some("diagram".to_string()),
            ext: Some(".png".to_string()),
            md5: Some("aB/cD+12==".to_string()),
            ..Default::default()
        };
        let new_thread = Thread::new(vec![new_op.clone()]);
        let saved_json = store.save_thread("g", 777, &new_thread).expect("save_thread");
        let saved_dir = saved_json.parent().unwrap().to_path_buf();
        assert_eq!(
            saved_dir,
            sandbox
                .join("4chan")
                .join("g")
                .join("2023")
                .join("11")
                .join("14")
                .join("777-custom-template-general")
        );

        let orig_path = store.post_original_path("g", 777, &new_op);
        let thumb_path = store.thread_thumbnail_save_path("g", 777, &new_op);
        assert_eq!(
            orig_path.file_name().unwrap().to_str().unwrap(),
            "777_diagram_0_aB_cD-12.png"
        );
        assert_eq!(
            thumb_path.file_name().unwrap().to_str().unwrap(),
            "777_diagram_0_aB_cD-12s.jpg"
        );
        store.write_media_file(&orig_path, VALID_1X1_PNG).unwrap();
        store.write_media_file(&thumb_path, VALID_1X1_JPEG).unwrap();
        store.warm_thread_media_cache("g", 777, &new_thread);
        store.sync_thread_in_db("g", 777);

        // Zero-syscall `peek_media_ref` resolves templated original AND thumbnail from standard `MediaRef`!
        assert_eq!(
            store.peek_cached_thread_original("g", 777, &new_op).as_deref(),
            Some(orig_path.as_path())
        );
        assert_eq!(
            store.peek_cached_thread_thumbnail("g", 777, &new_op).as_deref(),
            Some(thumb_path.as_path())
        );

        // SQLite `archive.db` marks thread #777 as FullMediaArchive and resolves `screenshots/` inside templated dir
        let db = store.open_db().unwrap();
        let rec = db.get_thread("g", 777).unwrap().unwrap();
        assert!(rec.is_fully_archived);
        assert!(rec.has_thumbnail);
        assert!(rec.has_original_media);
        assert_eq!(
            store.resolve_thread_screenshots_dir("g", 1_700_000_000, 777),
            saved_dir.join("screenshots")
        );
    }

    #[test]
    fn test_rolling_cache_save_rescan_exclusion_promote_demote_and_eviction() {
        let sandbox = TestSandbox::new("rolling_cache_two_tier");
        let store = ArchiveStore::new(&sandbox);

        let op1 = Post {
            no: 1001,
            time: 1_700_000_000,
            name: "Anonymous".to_string(),
            sub: Some("Rolling Thread One".to_string()),
            tim: Some(1_700_000_000_001),
            ext: Some(".jpg".to_string()),
            ..Default::default()
        };
        let t1 = Thread::new(vec![op1.clone()]);
        let rolling_json = store
            .save_thread_to_rolling_cache("g", 1001, &t1)
            .expect("save_thread_to_rolling_cache");
        assert!(
            rolling_json.starts_with(store.rolling_cache_root()),
            "rolling save must write under rolling_cache/"
        );
        assert!(!store.is_thread_permanently_archived("g", 1001));
        assert!(store.find_rolling_thread_dir("g", 1001).is_some());
        assert!(store.load_thread("g", 1001).is_some());

        // rescan and rebuild-db MUST skip rolling_cache/
        let scan_report = store.rescan_archive(false).expect("rescan");
        assert_eq!(scan_report.threads_found, 0);
        let rebuild_report = store.rescan_archive(true).expect("rebuild-db");
        assert_eq!(rebuild_report.threads_found, 0);

        // Promote from rolling_cache/ to permanent storage_directory + archive.db
        let perm_dir = store
            .archive_thread("g", 1001, Some(&t1))
            .expect("archive_thread promote");
        assert!(!perm_dir.starts_with(store.rolling_cache_root()));
        assert!(perm_dir.join("thread.json").exists());
        assert!(store.find_rolling_thread_dir("g", 1001).is_none());
        assert!(store.is_thread_permanently_archived("g", 1001));
        let (indexed, _) = store.list_indexed_threads(Some("g"), None, None).unwrap();
        assert_eq!(indexed.len(), 1);
        assert_eq!(indexed[0].thread_no, 1001);

        // Demote under RollingWithArchived moves back to rolling_cache/ & removes from archive.db
        store
            .unarchive_thread("g", 1001, scry_core::RetentionPolicy::RollingWithArchived)
            .expect("unarchive_thread demote to rolling");
        assert!(!store.is_thread_permanently_archived("g", 1001));
        assert!(store.find_rolling_thread_dir("g", 1001).is_some());
        let (indexed_after, _) = store.list_indexed_threads(Some("g"), None, None).unwrap();
        assert!(indexed_after.is_empty());

        // Promote again, then demote under ArchivedOnly deletes permanent dir completely
        store
            .archive_thread("g", 1001, Some(&t1))
            .expect("re-archive");
        store
            .unarchive_thread("g", 1001, scry_core::RetentionPolicy::ArchivedOnly)
            .expect("unarchive under ArchivedOnly");
        assert!(!store.is_thread_permanently_archived("g", 1001));
        assert!(store.find_rolling_thread_dir("g", 1001).is_none());
        assert!(store.find_thread_dir("g", 1001).is_none());

        // Size eviction on rolling_cache/
        let op2 = Post {
            no: 2001,
            time: 1_700_000_100,
            name: "Anonymous".to_string(),
            com: Some("x".repeat(700_000)),
            ..Default::default()
        };
        let op3 = Post {
            no: 2002,
            time: 1_700_000_200,
            name: "Anonymous".to_string(),
            com: Some("y".repeat(700_000)),
            ..Default::default()
        };
        store
            .save_thread_to_rolling_cache("g", 2001, &Thread::new(vec![op2]))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        store
            .save_thread_to_rolling_cache("g", 2002, &Thread::new(vec![op3]))
            .unwrap();
        // Combined ~1.4 MB > 1 MiB budget -> oldest (#2001) evicted, #2002 preserved
        let prune = store.prune_rolling_cache(0, 1);
        assert_eq!(prune.evicted_size, 1);
        assert!(store.find_rolling_thread_dir("g", 2001).is_none());
        assert!(store.find_rolling_thread_dir("g", 2002).is_some());
    }

    #[test]
    fn path_traversal_ext_stem_and_board_cannot_escape_storage_dir() {
        let sandbox = TestSandbox::new("archive_store_path_traversal");
        let store = ArchiveStore::new(&sandbox);

        // 1. Malicious `ext: "/../../../../../../tmp/evil"` on Post and PostAttachment
        let malicious_post = Post {
            no: 42,
            time: 1_700_000_000,
            tim: Some(1_700_000_000_123),
            ext: Some("/../../../../../../tmp/evil".to_string()),
            name: "Anonymous".to_string(),
            ..Default::default()
        };
        let orig_name = ArchiveStore::post_original_filename(&malicious_post);
        assert_eq!(orig_name, "1700000000123.bin");
        assert!(!orig_name.contains('/') && !orig_name.contains(".."));

        let orig_path = store.post_original_path("../../etc", 42, &malicious_post);
        assert!(
            orig_path.starts_with(sandbox.path()),
            "post_original_path escaped storage_dir: {orig_path:?}"
        );
        assert!(
            !orig_path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
            "post_original_path contained ParentDir: {orig_path:?}"
        );

        let malicious_att = PostAttachment {
            index: 0,
            file_id: "../../escape/file".to_string(),
            filename: "evil".to_string(),
            ext: "/../../../../../../tmp/evil".to_string(),
            mime: None,
            fsize: 100,
            w: None,
            h: None,
            tn_w: None,
            tn_h: None,
            md5: None,
            sha256: Some("../../escape/sha".to_string()),
            spoiler: false,
            remote_url: None,
            remote_thumb_url: None,
            is_archive_url: false,
            thumb: MediaRef::Empty,
            original: MediaRef::Empty,
        };
        let att_orig = malicious_att.original_filename();
        assert!(att_orig.ends_with(".bin"), "expected .bin fallback: {att_orig}");
        assert!(!att_orig.contains('/') && !att_orig.contains(".."));
        let att_thumb = malicious_att.thumb_stem();
        assert!(!att_thumb.contains('/') && !att_thumb.contains(".."));

        // 2. Malicious `stem_or_filename: "../../escape"` in write_sniffed_thumbnail
        let thumb_dir = store.site_root().join("g").join("thumbnails");
        let written = store
            .write_sniffed_thumbnail(&thumb_dir, "../../escape", VALID_1X1_JPEG)
            .expect("write_sniffed_thumbnail");
        assert!(
            written.starts_with(&thumb_dir),
            "write_sniffed_thumbnail escaped thumb_dir: {written:?}"
        );
        assert!(
            !written
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
            "write_sniffed_thumbnail contained ParentDir: {written:?}"
        );

        // 3. Malicious `board: "../../etc"`, `year_month: "../../etc"`, `filename: "../../passwd"`
        assert_eq!(ArchiveStore::clean_board("../../etc"), "unknown");
        assert_eq!(ArchiveStore::clean_board(".."), "unknown");
        assert_eq!(ArchiveStore::clean_board("g/../../etc"), "unknown");
        assert_eq!(ArchiveStore::clean_board("g+../etc"), "unknown");
        assert_eq!(ArchiveStore::clean_board("/g/"), "g");
        assert_eq!(ArchiveStore::clean_board("_meta"), "_meta");
        assert_eq!(ArchiveStore::clean_board("g+sci"), "g+sci");
        assert_eq!(ArchiveStore::clean_board("/g+v+sci/"), "g+v+sci");
        assert_eq!(ArchiveStore::clean_board("tech-news+g"), "tech-news+g");

        let board_media = store.board_index_media_dir("../../etc", "../../2026-01");
        assert!(
            board_media.starts_with(store.site_root()),
            "board_index_media_dir escaped site_root: {board_media:?}"
        );
        assert!(
            !board_media
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        );

        let cached = store.cached_file_path("../../etc", "../../passwd");
        assert!(
            cached.starts_with(store.site_root()),
            "cached_file_path escaped site_root: {cached:?}"
        );
        assert!(
            !cached
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        );

        // 4. Malicious `thumb_stem: "../outside"` in probe_thumb_in_dir must not read outside dir
        let parent_dir = store.site_root().join("probe_parent");
        let child_dir = parent_dir.join("child");
        std::fs::create_dir_all(&child_dir).expect("create child dir");
        std::fs::write(parent_dir.join("outside.jpg"), VALID_1X1_JPEG).expect("write outside jpg");
        assert_eq!(
            store.probe_thumb_in_dir(&child_dir, "../outside"),
            None,
            "probe_thumb_in_dir must not traverse into parent_dir"
        );
    }
}
