use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use scry_core::MediaKey;
use scry_runtime::RequestPriority;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::client::conversation::{fetch_conversation_thread, fetch_expand_reply_cursor};
use crate::client::{XClient, XClientError};

use super::post::{ConversationThreadData, XMediaAttachment, XMediaKind, XPost};
use super::timeline::{TimelineData, TimelinePage, XUserProfile};

pub const DEFAULT_ROLLING_MAX_AGE_DAYS: u32 = 30;
pub const DEFAULT_ROLLING_MAX_SIZE_MIB: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionPolicy {
    #[default]
    RollingWithPinned,
    ArchiveEverything,
    PinnedOnly,
}

impl RetentionPolicy {
    pub const fn label(self) -> &'static str {
        match self {
            Self::RollingWithPinned => "Rolling + Pinned",
            Self::ArchiveEverything => "Archive Everything",
            Self::PinnedOnly => "Pinned Only",
        }
    }

    pub const fn persists_unpinned(self) -> bool {
        matches!(self, Self::RollingWithPinned | Self::ArchiveEverything)
    }

    pub const fn pins_all_ingested(self) -> bool {
        matches!(self, Self::ArchiveEverything)
    }
}

type MediaKeyMaps = (HashMap<String, MediaKey>, HashMap<String, MediaKey>);
pub type PostMediaAndPins = (
    HashMap<String, MediaKey>,
    HashMap<String, MediaKey>,
    HashSet<u64>,
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedThreadRecord {
    pub thread: ConversationThreadData,
    pub pinned: bool,
    pub deleted: bool,
    pub media_thumbs: HashMap<String, MediaKey>,
    pub media_origs: HashMap<String, MediaKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedFeedRecord {
    pub profile: Option<XUserProfile>,
    pub page: TimelinePage,
    pub media_thumbs: HashMap<String, MediaKey>,
    pub media_origs: HashMap<String, MediaKey>,
    pub pinned_post_ids: HashSet<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XStoreStats {
    pub rolling_posts: usize,
    pub pinned_posts: usize,
    pub rolling_threads: usize,
    pub pinned_threads: usize,
    pub rolling_media_bytes: u64,
    pub pinned_media_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct XStore {
    root_dir: PathBuf,
    db_path: PathBuf,
    media_dir: PathBuf,
    thumbs_dir: PathBuf,
    orig_dir: PathBuf,
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn sanitize_token(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "media".to_string()
    } else {
        cleaned
    }
}

fn sanitize_ext(ext: &str) -> String {
    let cleaned: String = ext
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if cleaned.is_empty() {
        "bin".to_string()
    } else {
        cleaned
    }
}

pub fn verify_image_bytes(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some("png");
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return Some("jpg");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

pub fn verify_mp4_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && matches!(
            &bytes[4..8],
            b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free"
        )
}

pub fn mp4_suffix_from_url(url: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    let base = without_query.rsplit('/').next().unwrap_or("video.mp4");
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '.' | '_' | '-'))
        .take(48)
        .collect();
    if clean.to_ascii_lowercase().ends_with(".mp4") {
        clean
    } else {
        format!("{clean}.mp4")
    }
}

pub async fn fetch_verified_image_bytes(
    client: &XClient,
    urls: &[String],
    priority: RequestPriority,
) -> Option<(Vec<u8>, &'static str)> {
    for url in urls {
        if url.trim().is_empty() {
            continue;
        }
        if let Ok(bytes) = client.download_media_bytes_with_priority(url, priority).await
            && let Some(ext) = verify_image_bytes(&bytes)
        {
            return Some((bytes, ext));
        }
    }
    None
}

pub async fn fetch_verified_mp4_bytes(
    client: &XClient,
    url: &str,
    priority: RequestPriority,
) -> Option<(Vec<u8>, String)> {
    if url.trim().is_empty() {
        return None;
    }
    let bytes = client
        .download_media_bytes_with_priority(url, priority)
        .await
        .ok()?;
    if !verify_mp4_bytes(&bytes) {
        return None;
    }
    Some((bytes, mp4_suffix_from_url(url)))
}

pub fn collect_thread_attachments_with_status(
    thread: &ConversationThreadData,
) -> Vec<(u64, XMediaAttachment)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push_post = |p: &XPost| {
        for m in &p.media {
            if seen.insert(m.media_id.clone()) {
                out.push((p.status_id, m.clone()));
            }
        }
        if let Some(ref qp) = p.quoted_post {
            for m in &qp.media {
                if seen.insert(m.media_id.clone()) {
                    out.push((qp.status_id, m.clone()));
                }
            }
        }
    };
    for anc in &thread.ancestors {
        push_post(anc);
    }
    if let Some(ref fp) = thread.focal_post {
        push_post(fp);
    }
    for (rep, _) in &thread.replies {
        push_post(rep);
    }
    out
}

pub async fn archive_thread_and_all_media(
    store: &XStore,
    client: &XClient,
    focal_status_id: u64,
    expand_all_replies: bool,
    is_sandboxed: bool,
) -> Result<CachedThreadRecord, String> {
    let now = now_unix_secs();
    let mut thread = match fetch_conversation_thread(client, focal_status_id, false, is_sandboxed).await {
        Ok(outcome) => outcome.thread,
        Err(XClientError::NotFound) => {
            if let Some(preserved) = store.mark_pinned_thread_remotely_deleted(focal_status_id, now)? {
                return Ok(preserved);
            }
            return Err(format!("Conversation thread #{focal_status_id} not found"));
        }
        Err(err) => {
            return Err(format!(
                "Failed to fetch conversation thread #{focal_status_id}: {err:?}"
            ));
        }
    };

    if expand_all_replies && client.cookies.has_authenticated_session(false) {
        let mut visited_cursors = HashSet::new();
        for _ in 0..16 {
            let next_cur = thread
                .reply_cursors
                .iter()
                .find(|c| !visited_cursors.contains(&c.cursor))
                .map(|c| c.cursor.clone())
                .or_else(|| {
                    thread
                        .bottom_cursor
                        .as_ref()
                        .filter(|c| !visited_cursors.contains(*c))
                        .cloned()
                });
            let Some(cur) = next_cur else {
                break;
            };
            visited_cursors.insert(cur.clone());
            if fetch_expand_reply_cursor(client, &mut thread, &cur, false, is_sandboxed)
                .await
                .is_err()
            {
                break;
            }
        }
    }

    let merged_thread = store.ingest_thread(&thread, RetentionPolicy::ArchiveEverything, true, now)?;
    let attachments = collect_thread_attachments_with_status(&merged_thread);

    for (owner_sid, att) in attachments {
        if !att.thumb_url.is_empty()
            && let Some((tbytes, ext)) = fetch_verified_image_bytes(
                client,
                std::slice::from_ref(&att.thumb_url),
                RequestPriority::Interactive,
            )
            .await
        {
            let _ = store.write_thumb_bytes(owner_sid, &att.media_id, ext, &tbytes, true, now);
        }

        match att.kind {
            XMediaKind::Image => {
                if let Some((obytes, ext)) = fetch_verified_image_bytes(
                    client,
                    &att.full_urls,
                    RequestPriority::Interactive,
                )
                .await
                {
                    let suffix = format!("orig.{ext}");
                    let _ = store.write_orig_bytes(
                        owner_sid,
                        &att.media_id,
                        &suffix,
                        &obytes,
                        true,
                        now,
                    );
                }
            }
            XMediaKind::Video | XMediaKind::Gif => {
                if let Some(ref mp4_url) = att.video_mp4_url
                    && let Some((vbytes, suffix)) =
                        fetch_verified_mp4_bytes(client, mp4_url, RequestPriority::Interactive)
                            .await
                {
                    let _ = store.write_orig_bytes(
                        owner_sid,
                        &att.media_id,
                        &suffix,
                        &vbytes,
                        true,
                        now,
                    );
                }
            }
        }
    }

    store
        .load_thread(focal_status_id)?
        .ok_or_else(|| format!("Archived thread #{focal_status_id} missing from store"))
}

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.part.{}",
        target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("asset"),
        std::process::id()
    );
    let tmp_path = target
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(tmp_name);
    std::fs::write(&tmp_path, bytes)
        .map_err(|e| format!("Failed to write temp media {}: {e}", tmp_path.display()))?;
    let written_len = std::fs::metadata(&tmp_path)
        .map(|m| m.len())
        .map_err(|e| format!("Failed to stat temp media {}: {e}", tmp_path.display()))?;
    if written_len != bytes.len() as u64 {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("Media write verification size mismatch".to_string());
    }
    std::fs::rename(&tmp_path, target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("Failed to commit media {}: {e}", target.display())
    })
}

fn merge_post_preserving_pinned_deleted(archived: &XPost, incoming: &XPost) -> XPost {
    if incoming.is_tombstone {
        let mut preserved = archived.clone();
        preserved.deleted = true;
        preserved.is_tombstone = false;
        return preserved;
    }

    let mut out = incoming.clone();
    out.deleted = false;
    match (&archived.quoted_post, &incoming.quoted_post) {
        (Some(arch_qp), Some(inc_qp)) if arch_qp.status_id == inc_qp.status_id => {
            out.quoted_post = Some(Box::new(merge_post_preserving_pinned_deleted(
                arch_qp, inc_qp,
            )));
        }
        (Some(arch_qp), None) => {
            let mut preserved_qp = (**arch_qp).clone();
            preserved_qp.deleted = true;
            preserved_qp.is_tombstone = false;
            out.quoted_post = Some(Box::new(preserved_qp));
        }
        _ => {}
    }
    out
}

pub fn merge_thread_preserving_pinned_deleted(
    archived: &ConversationThreadData,
    incoming: &ConversationThreadData,
) -> ConversationThreadData {
    let mut incoming_ids = HashSet::new();
    for a in &incoming.ancestors {
        incoming_ids.insert(a.status_id);
    }
    if let Some(ref fp) = incoming.focal_post {
        incoming_ids.insert(fp.status_id);
    }
    for (r, _) in &incoming.replies {
        incoming_ids.insert(r.status_id);
    }

    let mut arch_by_id: HashMap<u64, &XPost> = HashMap::new();
    for a in &archived.ancestors {
        arch_by_id.insert(a.status_id, a);
    }
    if let Some(ref fp) = archived.focal_post {
        arch_by_id.insert(fp.status_id, fp);
    }
    for (r, _) in &archived.replies {
        arch_by_id.insert(r.status_id, r);
    }

    // 1. Focal post
    let focal_post = match (&archived.focal_post, &incoming.focal_post) {
        (Some(arch_fp), Some(inc_fp)) => Some(merge_post_preserving_pinned_deleted(arch_fp, inc_fp)),
        (Some(arch_fp), None) => {
            let mut preserved = arch_fp.clone();
            preserved.deleted = true;
            preserved.is_tombstone = false;
            Some(preserved)
        }
        (None, Some(inc_fp)) => Some(inc_fp.clone()),
        (None, None) => None,
    };

    // 2. Ancestors
    let mut ancestors: Vec<XPost> = Vec::new();
    let mut seen_anc = HashSet::new();
    for inc_anc in &incoming.ancestors {
        let merged_anc = if let Some(arch_anc) = arch_by_id.get(&inc_anc.status_id) {
            merge_post_preserving_pinned_deleted(arch_anc, inc_anc)
        } else {
            inc_anc.clone()
        };
        seen_anc.insert(merged_anc.status_id);
        ancestors.push(merged_anc);
    }
    for arch_anc in &archived.ancestors {
        if !incoming_ids.contains(&arch_anc.status_id) && seen_anc.insert(arch_anc.status_id) {
            let mut ghost = arch_anc.clone();
            ghost.deleted = true;
            ghost.is_tombstone = false;
            ancestors.push(ghost);
        }
    }
    ancestors.sort_by(|a, b| {
        a.created_at_unix
            .cmp(&b.created_at_unix)
            .then_with(|| a.status_id.cmp(&b.status_id))
    });

    // 3. Replies
    let mut replies: Vec<(XPost, u8)> = Vec::new();
    let mut seen_rep = HashSet::new();
    for (inc_rep, inc_depth) in &incoming.replies {
        let merged_rep = if let Some(arch_rep) = arch_by_id.get(&inc_rep.status_id) {
            merge_post_preserving_pinned_deleted(arch_rep, inc_rep)
        } else {
            inc_rep.clone()
        };
        seen_rep.insert(merged_rep.status_id);
        replies.push((merged_rep, *inc_depth));
    }
    for (arch_rep, arch_depth) in &archived.replies {
        if !incoming_ids.contains(&arch_rep.status_id) && seen_rep.insert(arch_rep.status_id) {
            let mut ghost = arch_rep.clone();
            ghost.deleted = true;
            ghost.is_tombstone = false;
            replies.push((ghost, *arch_depth));
        }
    }

    ConversationThreadData {
        focal_status_id: incoming.focal_status_id,
        ancestors,
        focal_post,
        replies,
        reply_cursors: incoming.reply_cursors.clone(),
        bottom_cursor: incoming.bottom_cursor.clone(),
    }
}

impl XStore {
    pub fn new(plugin_data_dir: impl AsRef<Path>) -> Self {
        let root_dir = plugin_data_dir.as_ref().to_path_buf();
        let db_path = root_dir.join("x_store.db");
        let media_dir = root_dir.join("media");
        let thumbs_dir = media_dir.join("thumbs");
        let orig_dir = media_dir.join("orig");
        Self {
            root_dir,
            db_path,
            media_dir,
            thumbs_dir,
            orig_dir,
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn thumbs_dir(&self) -> &Path {
        &self.thumbs_dir
    }

    pub fn orig_dir(&self) -> &Path {
        &self.orig_dir
    }

    pub fn thread_screenshots_dir(&self, focal_status_id: u64) -> PathBuf {
        self.root_dir
            .join("threads")
            .join(focal_status_id.to_string())
            .join("screenshots")
    }

    pub fn pinned_thread_screenshots_dir(&self, focal_status_id: u64) -> Option<PathBuf> {
        self.is_thread_pinned(focal_status_id)
            .ok()
            .filter(|&pinned| pinned)
            .map(|_| self.thread_screenshots_dir(focal_status_id))
    }

    fn open_rw(&self) -> Result<Connection, String> {
        if let Some(parent) = self.db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create store dir {}: {e}", parent.display()))?;
        }
        let conn = Connection::open(&self.db_path)
            .map_err(|e| format!("Failed to open {}: {e}", self.db_path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| format!("Failed to set WAL mode: {e}"))?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| format!("Failed to set synchronous=NORMAL: {e}"))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| format!("Failed to enable foreign_keys: {e}"))?;
        Self::init_schema(&conn)?;
        Ok(conn)
    }

    fn open_if_exists(&self) -> Result<Option<Connection>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        self.open_rw().map(Some)
    }

    fn init_schema(conn: &Connection) -> Result<(), String> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS posts (
                status_id INTEGER PRIMARY KEY,
                author_handle TEXT NOT NULL,
                created_at_unix INTEGER NOT NULL,
                ingested_at_unix INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                deleted INTEGER NOT NULL DEFAULT 0,
                post_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_posts_pinned_ingested
                ON posts(pinned, ingested_at_unix ASC);

            CREATE TABLE IF NOT EXISTS threads (
                focal_status_id INTEGER PRIMARY KEY,
                ingested_at_unix INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                deleted INTEGER NOT NULL DEFAULT 0,
                thread_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_threads_pinned_ingested
                ON threads(pinned, ingested_at_unix ASC);

            CREATE TABLE IF NOT EXISTS thread_posts (
                focal_status_id INTEGER NOT NULL,
                status_id INTEGER NOT NULL,
                PRIMARY KEY (focal_status_id, status_id)
            );
            CREATE INDEX IF NOT EXISTS idx_thread_posts_status
                ON thread_posts(status_id);

            CREATE TABLE IF NOT EXISTS media_assets (
                media_id TEXT PRIMARY KEY,
                status_id INTEGER NOT NULL,
                thumb_rel_path TEXT,
                orig_rel_path TEXT,
                thumb_bytes INTEGER NOT NULL DEFAULT 0,
                orig_bytes INTEGER NOT NULL DEFAULT 0,
                updated_at_unix INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_media_assets_status
                ON media_assets(status_id);
            CREATE INDEX IF NOT EXISTS idx_media_assets_pinned_updated
                ON media_assets(pinned, updated_at_unix ASC);

            CREATE TABLE IF NOT EXISTS feed_views (
                route_key TEXT PRIMARY KEY,
                updated_at_unix INTEGER NOT NULL,
                profile_json TEXT,
                page_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_feed_views_updated
                ON feed_views(updated_at_unix ASC);
            "#,
        )
        .map_err(|e| format!("Failed to initialize x_store.db schema: {e}"))
    }

    pub fn journal_mode(&self) -> Result<String, String> {
        let conn = self.open_rw()?;
        conn.query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Failed to query journal_mode: {e}"))
    }

    pub fn is_thread_pinned(&self, focal_status_id: u64) -> Result<bool, String> {
        let Some(conn) = self.open_if_exists()? else {
            return Ok(false);
        };
        let flag: Option<i64> = conn
            .query_row(
                "SELECT pinned FROM threads WHERE focal_status_id = ?1",
                params![focal_status_id as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to query thread pin state: {e}"))?;
        if flag.unwrap_or(0) != 0 {
            return Ok(true);
        }
        let post_flag: Option<i64> = conn
            .query_row(
                "SELECT pinned FROM posts WHERE status_id = ?1",
                params![focal_status_id as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to query post pin state: {e}"))?;
        Ok(post_flag.unwrap_or(0) != 0)
    }

    pub fn is_post_pinned(&self, status_id: u64) -> Result<bool, String> {
        let Some(conn) = self.open_if_exists()? else {
            return Ok(false);
        };
        let post_flag: Option<i64> = conn
            .query_row(
                "SELECT pinned FROM posts WHERE status_id = ?1",
                params![status_id as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to query post pin state: {e}"))?;
        Ok(post_flag.unwrap_or(0) != 0)
    }

    pub fn set_post_pinned(
        &self,
        post: &XPost,
        pinned: bool,
        now_unix: i64,
    ) -> Result<bool, String> {
        let mut conn = self.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin set_post_pinned transaction: {e}"))?;
        if pinned {
            Self::upsert_post_row(&tx, post, true, now_unix)?;
            if let Some(ref qp) = post.quoted_post {
                Self::upsert_post_row(&tx, qp, true, now_unix)?;
            }
            tx.execute(
                "UPDATE posts SET pinned = 1 WHERE status_id = ?1",
                params![post.status_id as i64],
            )
            .map_err(|e| format!("Failed to pin post {}: {e}", post.status_id))?;
            tx.execute(
                "UPDATE media_assets SET pinned = 1 WHERE status_id = ?1",
                params![post.status_id as i64],
            )
            .map_err(|e| format!("Failed to pin post media {}: {e}", post.status_id))?;
            if let Some(ref qp) = post.quoted_post {
                tx.execute(
                    "UPDATE media_assets SET pinned = 1 WHERE status_id = ?1",
                    params![qp.status_id as i64],
                )
                .map_err(|e| format!("Failed to pin quoted media {}: {e}", qp.status_id))?;
            }
        } else {
            tx.execute(
                r#"
                UPDATE posts SET pinned = 0
                WHERE status_id = ?1
                  AND status_id NOT IN (
                      SELECT tp.status_id
                      FROM thread_posts tp
                      JOIN threads t ON t.focal_status_id = tp.focal_status_id
                      WHERE t.pinned = 1
                  )
                "#,
                params![post.status_id as i64],
            )
            .map_err(|e| format!("Failed to unpin post {}: {e}", post.status_id))?;
            tx.execute(
                r#"
                UPDATE media_assets SET pinned = 0
                WHERE status_id = ?1
                  AND status_id NOT IN (SELECT status_id FROM posts WHERE pinned = 1)
                "#,
                params![post.status_id as i64],
            )
            .map_err(|e| format!("Failed to unpin post media {}: {e}", post.status_id))?;
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit set_post_pinned: {e}"))?;
        self.is_post_pinned(post.status_id)
    }

    pub fn ingest_feed_view(
        &self,
        route_key: &str,
        profile: Option<&XUserProfile>,
        page: &TimelinePage,
        append: bool,
        policy: RetentionPolicy,
        now_unix: i64,
    ) -> Result<TimelinePage, String> {
        self.ingest_posts(&page.posts, policy, false, now_unix)?;
        if !policy.persists_unpinned() {
            return Ok(page.clone());
        }

        let mut conn = self.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin ingest_feed_view transaction: {e}"))?;

        let mut hydrated_posts = Vec::with_capacity(page.posts.len());
        for p in &page.posts {
            let stored_opt: Option<String> = tx
                .query_row(
                    "SELECT post_json FROM posts WHERE status_id = ?1",
                    params![p.status_id as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to read ingested post {}: {e}", p.status_id))?;
            if let Some(raw_j) = stored_opt
                && let Ok(parsed) = serde_json::from_str::<XPost>(&raw_j)
            {
                hydrated_posts.push(parsed);
            } else {
                hydrated_posts.push(p.clone());
            }
        }
        let mut effective_page = page.clone();
        effective_page.posts = hydrated_posts;

        let merged_page = if append {
            let existing_opt: Option<String> = tx
                .query_row(
                    "SELECT page_json FROM feed_views WHERE route_key = ?1",
                    params![route_key],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to read existing feed_view {route_key}: {e}"))?;
            if let Some(raw_prev) = existing_opt
                && let Ok(prev_page) = serde_json::from_str::<TimelinePage>(&raw_prev)
            {
                let mut tl = TimelineData::from_page(prev_page);
                tl.append_page(effective_page.clone());
                TimelinePage {
                    posts: tl.posts,
                    trends: tl.trends,
                    top_cursor: tl.top_cursor,
                    bottom_cursor: tl.bottom_cursor,
                    resolved_location_name: tl.resolved_location_name,
                }
            } else {
                effective_page.clone()
            }
        } else {
            effective_page.clone()
        };

        let profile_json = match profile {
            Some(prof) => Some(
                serde_json::to_string(prof)
                    .map_err(|e| format!("Failed to serialize feed profile: {e}"))?,
            ),
            None => None,
        };
        let page_json = serde_json::to_string(&merged_page)
            .map_err(|e| format!("Failed to serialize feed page: {e}"))?;

        tx.execute(
            r#"
            INSERT INTO feed_views (route_key, updated_at_unix, profile_json, page_json)
            VALUES (?1, ?2, COALESCE(?3, (SELECT profile_json FROM feed_views WHERE route_key = ?1)), ?4)
            ON CONFLICT(route_key) DO UPDATE SET
                updated_at_unix = excluded.updated_at_unix,
                profile_json = COALESCE(excluded.profile_json, feed_views.profile_json),
                page_json = excluded.page_json
            "#,
            params![route_key, now_unix, profile_json, page_json],
        )
        .map_err(|e| format!("Failed to upsert feed_view {route_key}: {e}"))?;

        tx.commit()
            .map_err(|e| format!("Failed to commit ingest_feed_view: {e}"))?;
        Ok(effective_page)
    }

    pub fn collect_media_and_pins_for_posts(
        &self,
        posts: &[XPost],
        avatar_media_id: Option<&str>,
    ) -> Result<PostMediaAndPins, String> {
        let Some(conn) = self.open_if_exists()? else {
            return Ok((HashMap::new(), HashMap::new(), HashSet::new()));
        };
        let mut media_ids: Vec<String> = Vec::new();
        if let Some(av_id) = avatar_media_id {
            media_ids.push(av_id.to_string());
        }
        let mut pinned_post_ids = HashSet::new();
        for p in posts {
            let pflag: Option<i64> = conn
                .query_row(
                    "SELECT pinned FROM posts WHERE status_id = ?1",
                    params![p.status_id as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to query post pin {}: {e}", p.status_id))?;
            if pflag.unwrap_or(0) != 0 {
                pinned_post_ids.insert(p.status_id);
            }
            for m in &p.media {
                media_ids.push(m.media_id.clone());
            }
            if let Some(ref qp) = p.quoted_post {
                for m in &qp.media {
                    media_ids.push(m.media_id.clone());
                }
            }
        }

        let mut thumbs = HashMap::new();
        let mut origs = HashMap::new();
        for mid in media_ids {
            let row_opt: Option<(Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT thumb_rel_path, orig_rel_path FROM media_assets WHERE media_id = ?1",
                    params![mid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| format!("Failed to query media_assets for {mid}: {e}"))?;
            if let Some((thumb_rel, orig_rel)) = row_opt {
                if let Some(rel) = thumb_rel {
                    let full_p = self.media_dir.join(rel);
                    if full_p.is_file() {
                        thumbs.insert(mid.clone(), MediaKey::disk(full_p));
                    }
                }
                if let Some(rel) = orig_rel {
                    let full_p = self.media_dir.join(rel);
                    if full_p.is_file() {
                        origs.insert(mid, MediaKey::disk(full_p));
                    }
                }
            }
        }
        Ok((thumbs, origs, pinned_post_ids))
    }

    pub fn load_feed_view(&self, route_key: &str) -> Result<Option<CachedFeedRecord>, String> {
        let Some(conn) = self.open_if_exists()? else {
            return Ok(None);
        };
        let row_opt: Option<(Option<String>, String)> = conn
            .query_row(
                "SELECT profile_json, page_json FROM feed_views WHERE route_key = ?1",
                params![route_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("Failed to query feed_view {route_key}: {e}"))?;
        let Some((prof_json_opt, page_json)) = row_opt else {
            return Ok(None);
        };
        let profile: Option<XUserProfile> = prof_json_opt
            .as_deref()
            .and_then(|s| serde_json::from_str::<XUserProfile>(s).ok());
        let mut page: TimelinePage = serde_json::from_str(&page_json)
            .map_err(|e| format!("Failed to decode cached feed_view {route_key}: {e}"))?;

        let mut live_posts = Vec::with_capacity(page.posts.len());
        for cached_p in &page.posts {
            let db_row: Option<String> = conn
                .query_row(
                    "SELECT post_json FROM posts WHERE status_id = ?1",
                    params![cached_p.status_id as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to check cached feed post {}: {e}", cached_p.status_id))?;
            if let Some(pj) = db_row
                && let Ok(fresh_p) = serde_json::from_str::<XPost>(&pj)
            {
                live_posts.push(fresh_p);
            }
        }
        page.posts = live_posts;
        if page.posts.is_empty() && page.trends.is_empty() && profile.is_none() {
            return Ok(None);
        }

        let av_id = profile.as_ref().map(XUserProfile::avatar_media_id);
        let (media_thumbs, media_origs, pinned_post_ids) =
            self.collect_media_and_pins_for_posts(&page.posts, av_id.as_deref())?;
        Ok(Some(CachedFeedRecord {
            profile,
            page,
            media_thumbs,
            media_origs,
            pinned_post_ids,
        }))
    }

    pub fn ingest_thread(
        &self,
        incoming: &ConversationThreadData,
        policy: RetentionPolicy,
        explicit_pin: bool,
        now_unix: i64,
    ) -> Result<ConversationThreadData, String> {
        let prior_cached = self.load_thread(incoming.focal_status_id)?;
        let prior_pinned = prior_cached.as_ref().is_some_and(|c| c.pinned)
            || self.is_thread_pinned(incoming.focal_status_id)?;
        let pin = explicit_pin || prior_pinned || policy.pins_all_ingested();
        if !pin && !policy.persists_unpinned() {
            return Ok(incoming.clone());
        }

        let effective_thread = match prior_cached {
            Some(ref cached) if pin => {
                merge_thread_preserving_pinned_deleted(&cached.thread, incoming)
            }
            _ => incoming.clone(),
        };

        let mut conn = self.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin SQLite transaction: {e}"))?;

        let pin_int = i64::from(pin);
        let thread_json = serde_json::to_string(&effective_thread)
            .map_err(|e| format!("Failed to serialize thread: {e}"))?;
        let thread_del_int = i64::from(
            effective_thread
                .focal_post
                .as_ref()
                .is_some_and(|fp| fp.deleted),
        );

        tx.execute(
            r#"
            INSERT INTO threads (focal_status_id, ingested_at_unix, pinned, deleted, thread_json)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(focal_status_id) DO UPDATE SET
                ingested_at_unix = excluded.ingested_at_unix,
                pinned = MAX(threads.pinned, excluded.pinned),
                deleted = excluded.deleted,
                thread_json = excluded.thread_json
            "#,
            params![
                effective_thread.focal_status_id as i64,
                now_unix,
                pin_int,
                thread_del_int,
                thread_json
            ],
        )
        .map_err(|e| format!("Failed to upsert thread: {e}"))?;

        let mut all_posts: Vec<&XPost> = Vec::new();
        for anc in &effective_thread.ancestors {
            all_posts.push(anc);
        }
        if let Some(ref fp) = effective_thread.focal_post {
            all_posts.push(fp);
        }
        for (rep, _) in &effective_thread.replies {
            all_posts.push(rep);
        }

        for post in all_posts {
            Self::upsert_post_row(&tx, post, pin, now_unix)?;
            tx.execute(
                "INSERT OR IGNORE INTO thread_posts (focal_status_id, status_id) VALUES (?1, ?2)",
                params![effective_thread.focal_status_id as i64, post.status_id as i64],
            )
            .map_err(|e| format!("Failed to link thread_posts: {e}"))?;
            if let Some(ref qp) = post.quoted_post {
                Self::upsert_post_row(&tx, qp, pin, now_unix)?;
            }
        }

        if pin {
            tx.execute(
                r#"
                UPDATE media_assets SET pinned = 1
                WHERE status_id IN (
                    SELECT status_id FROM thread_posts WHERE focal_status_id = ?1
                )
                "#,
                params![effective_thread.focal_status_id as i64],
            )
            .map_err(|e| format!("Failed to pin thread media_assets: {e}"))?;
        }

        tx.commit()
            .map_err(|e| format!("Failed to commit thread ingest: {e}"))?;
        Ok(effective_thread)
    }

    pub fn set_thread_pinned(
        &self,
        focal_status_id: u64,
        pinned: bool,
        thread_fallback: Option<&ConversationThreadData>,
        now_unix: i64,
    ) -> Result<bool, String> {
        if pinned
            && let Some(th) = thread_fallback
            && self.load_thread(focal_status_id)?.is_none()
        {
            let _ = self.ingest_thread(th, RetentionPolicy::ArchiveEverything, true, now_unix)?;
            return Ok(true);
        }
        let Some(mut conn) = self.open_if_exists()? else {
            return Ok(false);
        };
        let pin_int = i64::from(pinned);
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin pin update transaction: {e}"))?;
        tx.execute(
            "UPDATE threads SET pinned = ?2 WHERE focal_status_id = ?1",
            params![focal_status_id as i64, pin_int],
        )
        .map_err(|e| format!("Failed to update thread pin: {e}"))?;
        tx.execute(
            r#"
            UPDATE posts SET pinned = ?2
            WHERE status_id = ?1
               OR status_id IN (SELECT status_id FROM thread_posts WHERE focal_status_id = ?1)
            "#,
            params![focal_status_id as i64, pin_int],
        )
        .map_err(|e| format!("Failed to update thread posts pin: {e}"))?;
        tx.execute(
            r#"
            UPDATE media_assets SET pinned = ?2
            WHERE status_id = ?1
               OR status_id IN (SELECT status_id FROM thread_posts WHERE focal_status_id = ?1)
            "#,
            params![focal_status_id as i64, pin_int],
        )
        .map_err(|e| format!("Failed to update thread media pin: {e}"))?;
        tx.commit()
            .map_err(|e| format!("Failed to commit pin update: {e}"))?;
        Ok(pinned)
    }

    pub fn mark_pinned_thread_remotely_deleted(
        &self,
        focal_status_id: u64,
        now_unix: i64,
    ) -> Result<Option<CachedThreadRecord>, String> {
        let Some(mut cached) = self.load_thread(focal_status_id)? else {
            return Ok(None);
        };
        if !cached.pinned {
            return Ok(None);
        }
        if let Some(ref mut fp) = cached.thread.focal_post {
            fp.deleted = true;
            fp.is_tombstone = false;
        }
        cached.deleted = true;

        let mut conn = self.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin deleted mark transaction: {e}"))?;
        let thread_json = serde_json::to_string(&cached.thread)
            .map_err(|e| format!("Failed to serialize deleted thread: {e}"))?;
        tx.execute(
            "UPDATE threads SET deleted = 1, ingested_at_unix = ?2, thread_json = ?3 WHERE focal_status_id = ?1",
            params![focal_status_id as i64, now_unix, thread_json],
        )
        .map_err(|e| format!("Failed to mark thread deleted: {e}"))?;
        if let Some(ref fp) = cached.thread.focal_post {
            Self::upsert_post_row(&tx, fp, true, now_unix)?;
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit deleted mark: {e}"))?;
        Ok(Some(cached))
    }

    pub fn stats(&self) -> Result<XStoreStats, String> {
        let Some(conn) = self.open_if_exists()? else {
            return Ok(XStoreStats::default());
        };
        let rolling_posts = conn
            .query_row("SELECT COUNT(*) FROM posts WHERE pinned = 0", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;
        let pinned_posts = conn
            .query_row("SELECT COUNT(*) FROM posts WHERE pinned = 1", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;
        let rolling_threads = conn
            .query_row("SELECT COUNT(*) FROM threads WHERE pinned = 0", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;
        let pinned_threads = conn
            .query_row("SELECT COUNT(*) FROM threads WHERE pinned = 1", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;
        let rolling_media_bytes = conn
            .query_row(
                "SELECT COALESCE(SUM(thumb_bytes + orig_bytes), 0) FROM media_assets WHERE pinned = 0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        let pinned_media_bytes = conn
            .query_row(
                "SELECT COALESCE(SUM(thumb_bytes + orig_bytes), 0) FROM media_assets WHERE pinned = 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64;
        Ok(XStoreStats {
            rolling_posts,
            pinned_posts,
            rolling_threads,
            pinned_threads,
            rolling_media_bytes,
            pinned_media_bytes,
        })
    }

    pub fn ingest_posts(
        &self,
        posts: &[XPost],
        policy: RetentionPolicy,
        explicit_pin: bool,
        now_unix: i64,
    ) -> Result<(), String> {
        let pin = explicit_pin || policy.pins_all_ingested();
        if !pin && !policy.persists_unpinned() {
            return Ok(());
        }
        let mut conn = self.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin ingest_posts transaction: {e}"))?;
        for post in posts {
            Self::upsert_post_row(&tx, post, pin, now_unix)?;
            if let Some(ref qp) = post.quoted_post {
                Self::upsert_post_row(&tx, qp, pin, now_unix)?;
            }
        }
        tx.commit()
            .map_err(|e| format!("Failed to commit ingest_posts: {e}"))
    }

    fn upsert_post_row(
        conn: &Connection,
        post: &XPost,
        pin: bool,
        now_unix: i64,
    ) -> Result<(), String> {
        if post.is_tombstone {
            let existing: Option<(i64, String)> = conn
                .query_row(
                    "SELECT pinned, post_json FROM posts WHERE status_id = ?1",
                    params![post.status_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| format!("Failed to inspect existing post {}: {e}", post.status_id))?;
            if let Some((ex_pin, ex_json)) = existing
                && (ex_pin != 0 || pin)
                && let Ok(mut archived_post) = serde_json::from_str::<XPost>(&ex_json)
            {
                archived_post.deleted = true;
                archived_post.is_tombstone = false;
                let updated_json = serde_json::to_string(&archived_post)
                    .map_err(|e| format!("Failed to serialize preserved post: {e}"))?;
                conn.execute(
                    "UPDATE posts SET pinned = 1, deleted = 1, ingested_at_unix = ?2, post_json = ?3 WHERE status_id = ?1",
                    params![post.status_id as i64, now_unix, updated_json],
                )
                .map_err(|e| format!("Failed to preserve tombstoned post: {e}"))?;
                return Ok(());
            }
        }
        let json =
            serde_json::to_string(post).map_err(|e| format!("Failed to serialize post: {e}"))?;
        conn.execute(
            r#"
            INSERT INTO posts (status_id, author_handle, created_at_unix, ingested_at_unix, pinned, deleted, post_json)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT(status_id) DO UPDATE SET
                author_handle = excluded.author_handle,
                created_at_unix = excluded.created_at_unix,
                ingested_at_unix = excluded.ingested_at_unix,
                pinned = MAX(posts.pinned, excluded.pinned),
                deleted = excluded.deleted,
                post_json = excluded.post_json
            "#,
            params![
                post.status_id as i64,
                post.author.handle,
                post.created_at_unix,
                now_unix,
                i64::from(pin),
                i64::from(post.deleted),
                json,
            ],
        )
        .map_err(|e| format!("Failed to upsert post {}: {e}", post.status_id))?;
        Ok(())
    }

    pub fn load_thread(&self, focal_status_id: u64) -> Result<Option<CachedThreadRecord>, String> {
        let Some(conn) = self.open_if_exists()? else {
            return Ok(None);
        };
        let row_opt: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT pinned, deleted, thread_json FROM threads WHERE focal_status_id = ?1",
                params![focal_status_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| format!("Failed to query thread {focal_status_id}: {e}"))?;

        if let Some((pinned_int, del_int, thread_json)) = row_opt {
            let thread: ConversationThreadData = serde_json::from_str(&thread_json)
                .map_err(|e| format!("Failed to decode cached thread {focal_status_id}: {e}"))?;
            let (media_thumbs, media_origs) = self.collect_media_keys_for_thread(&conn, &thread)?;
            return Ok(Some(CachedThreadRecord {
                thread,
                pinned: pinned_int != 0,
                deleted: del_int != 0,
                media_thumbs,
                media_origs,
            }));
        }

        // Fallback: check if `focal_status_id` exists as an individual cached `XPost` in `posts`
        let post_row: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT pinned, deleted, post_json FROM posts WHERE status_id = ?1",
                params![focal_status_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| format!("Failed to query post {focal_status_id}: {e}"))?;

        let Some((pinned_int, del_int, post_json)) = post_row else {
            return Ok(None);
        };
        let focal_post: XPost = serde_json::from_str(&post_json)
            .map_err(|e| format!("Failed to decode cached post {focal_status_id}: {e}"))?;

        let mut ancestors = Vec::new();
        let mut seen = HashSet::from([focal_status_id]);
        let mut parent_cursor = focal_post.in_reply_to_status_id;
        for _ in 0..16 {
            let Some(pid) = parent_cursor else {
                break;
            };
            if !seen.insert(pid) {
                break;
            }
            let parent_json_opt: Option<String> = conn
                .query_row(
                    "SELECT post_json FROM posts WHERE status_id = ?1",
                    params![pid as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to query parent post {pid}: {e}"))?;
            let Some(pj) = parent_json_opt else {
                break;
            };
            let Ok(parent_post) = serde_json::from_str::<XPost>(&pj) else {
                break;
            };
            parent_cursor = parent_post.in_reply_to_status_id;
            ancestors.push(parent_post);
        }
        ancestors.reverse();

        let thread = ConversationThreadData {
            focal_status_id,
            ancestors,
            focal_post: Some(focal_post),
            replies: Vec::new(),
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        };
        let (media_thumbs, media_origs) = self.collect_media_keys_for_thread(&conn, &thread)?;
        Ok(Some(CachedThreadRecord {
            thread,
            pinned: pinned_int != 0,
            deleted: del_int != 0,
            media_thumbs,
            media_origs,
        }))
    }

    fn collect_media_keys_for_thread(
        &self,
        conn: &Connection,
        thread: &ConversationThreadData,
    ) -> Result<MediaKeyMaps, String> {
        let mut media_ids: Vec<String> = Vec::new();
        for anc in &thread.ancestors {
            for m in &anc.media {
                media_ids.push(m.media_id.clone());
            }
        }
        if let Some(ref fp) = thread.focal_post {
            for m in &fp.media {
                media_ids.push(m.media_id.clone());
            }
        }
        for (rep, _) in &thread.replies {
            for m in &rep.media {
                media_ids.push(m.media_id.clone());
            }
        }

        let mut thumbs = HashMap::new();
        let mut origs = HashMap::new();
        for mid in media_ids {
            let row_opt: Option<(Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT thumb_rel_path, orig_rel_path FROM media_assets WHERE media_id = ?1",
                    params![mid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| format!("Failed to query media_assets for {mid}: {e}"))?;
            if let Some((thumb_rel, orig_rel)) = row_opt {
                if let Some(rel) = thumb_rel {
                    let full_p = self.media_dir.join(rel);
                    if full_p.is_file() {
                        thumbs.insert(mid.clone(), MediaKey::disk(full_p));
                    }
                }
                if let Some(rel) = orig_rel {
                    let full_p = self.media_dir.join(rel);
                    if full_p.is_file() {
                        origs.insert(mid, MediaKey::disk(full_p));
                    }
                }
            }
        }
        Ok((thumbs, origs))
    }

    pub fn write_thumb_bytes(
        &self,
        status_id: u64,
        media_id: &str,
        ext: &str,
        bytes: &[u8],
        pinned: bool,
        now_unix: i64,
    ) -> Result<PathBuf, String> {
        let safe_id = sanitize_token(media_id);
        let safe_ext = sanitize_ext(ext);
        let rel = format!("thumbs/{safe_id}_small.{safe_ext}");
        let target = self.media_dir.join(&rel);
        write_file_atomic(&target, bytes)?;

        let conn = self.open_rw()?;
        let status_pinned: i64 = conn
            .query_row(
                "SELECT pinned FROM posts WHERE status_id = ?1",
                params![status_id as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to check post pin for media: {e}"))?
            .unwrap_or(0);
        let eff_pin = i64::from(pinned || status_pinned != 0);

        conn.execute(
            r#"
            INSERT INTO media_assets (media_id, status_id, thumb_rel_path, orig_rel_path, thumb_bytes, orig_bytes, updated_at_unix, pinned)
            VALUES (?1, ?2, ?3, NULL, ?4, 0, ?5, ?6)
            ON CONFLICT(media_id) DO UPDATE SET
                thumb_rel_path = excluded.thumb_rel_path,
                thumb_bytes = excluded.thumb_bytes,
                updated_at_unix = excluded.updated_at_unix,
                pinned = MAX(media_assets.pinned, excluded.pinned)
            "#,
            params![
                media_id,
                status_id as i64,
                rel,
                bytes.len() as i64,
                now_unix,
                eff_pin,
            ],
        )
        .map_err(|e| format!("Failed to record thumb media_asset {media_id}: {e}"))?;
        Ok(target)
    }

    pub fn write_orig_bytes(
        &self,
        status_id: u64,
        media_id: &str,
        filename_suffix: &str,
        bytes: &[u8],
        pinned: bool,
        now_unix: i64,
    ) -> Result<PathBuf, String> {
        let safe_id = sanitize_token(media_id);
        let suffix_clean: String = filename_suffix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '.' | '_' | '-'))
            .take(64)
            .collect();
        let file_name = if suffix_clean.is_empty() {
            format!("{safe_id}_orig.bin")
        } else {
            format!("{safe_id}_{suffix_clean}")
        };
        let rel = format!("orig/{file_name}");
        let target = self.media_dir.join(&rel);
        write_file_atomic(&target, bytes)?;

        let conn = self.open_rw()?;
        let status_pinned: i64 = conn
            .query_row(
                "SELECT pinned FROM posts WHERE status_id = ?1",
                params![status_id as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to check post pin for orig media: {e}"))?
            .unwrap_or(0);
        let eff_pin = i64::from(pinned || status_pinned != 0);

        conn.execute(
            r#"
            INSERT INTO media_assets (media_id, status_id, thumb_rel_path, orig_rel_path, thumb_bytes, orig_bytes, updated_at_unix, pinned)
            VALUES (?1, ?2, NULL, ?3, 0, ?4, ?5, ?6)
            ON CONFLICT(media_id) DO UPDATE SET
                orig_rel_path = excluded.orig_rel_path,
                orig_bytes = excluded.orig_bytes,
                updated_at_unix = excluded.updated_at_unix,
                pinned = MAX(media_assets.pinned, excluded.pinned)
            "#,
            params![
                media_id,
                status_id as i64,
                rel,
                bytes.len() as i64,
                now_unix,
                eff_pin,
            ],
        )
        .map_err(|e| format!("Failed to record orig media_asset {media_id}: {e}"))?;
        Ok(target)
    }

    pub fn prune_rolling_cache(
        &self,
        now_unix: i64,
        max_age_days: u32,
        max_size_mib: u32,
    ) -> Result<(), String> {
        let budget_bytes = u64::from(max_size_mib).saturating_mul(1024 * 1024);
        self.prune_rolling_cache_with_budget_bytes(now_unix, max_age_days, budget_bytes)
    }

    pub fn prune_rolling_cache_with_budget_bytes(
        &self,
        now_unix: i64,
        max_age_days: u32,
        max_size_bytes: u64,
    ) -> Result<(), String> {
        let Some(mut conn) = self.open_if_exists()? else {
            return Ok(());
        };
        let cutoff_unix = now_unix.saturating_sub(i64::from(max_age_days).saturating_mul(86_400));

        let mut files_to_remove: Vec<PathBuf> = Vec::new();
        {
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin prune transaction: {e}"))?;

            // 1. Prune expired unpinned threads (`pinned = 0 AND ingested_at_unix < cutoff`) & stale feed_views
            tx.execute(
                "DELETE FROM feed_views WHERE updated_at_unix < ?1",
                params![cutoff_unix],
            )
            .map_err(|e| format!("Failed to delete expired feed_views: {e}"))?;
            tx.execute(
                "DELETE FROM thread_posts WHERE focal_status_id IN (SELECT focal_status_id FROM threads WHERE pinned = 0 AND ingested_at_unix < ?1)",
                params![cutoff_unix],
            )
            .map_err(|e| format!("Failed to delete expired thread_posts: {e}"))?;
            tx.execute(
                "DELETE FROM threads WHERE pinned = 0 AND ingested_at_unix < ?1",
                params![cutoff_unix],
            )
            .map_err(|e| format!("Failed to delete expired threads: {e}"))?;

            // 2. Prune expired unpinned posts not referenced by any remaining pinned thread
            tx.execute(
                r#"
                DELETE FROM posts
                WHERE pinned = 0
                  AND ingested_at_unix < ?1
                  AND status_id NOT IN (
                      SELECT tp.status_id
                      FROM thread_posts tp
                      JOIN threads t ON t.focal_status_id = tp.focal_status_id
                      WHERE t.pinned = 1
                  )
                "#,
                params![cutoff_unix],
            )
            .map_err(|e| format!("Failed to delete expired posts: {e}"))?;

            // 3. Collect and delete expired or orphaned unpinned media_assets
            {
                let mut stmt = tx
                    .prepare(
                        r#"
                        SELECT media_id, thumb_rel_path, orig_rel_path
                        FROM media_assets
                        WHERE pinned = 0
                          AND (
                              updated_at_unix < ?1
                              OR (status_id != 0 AND status_id NOT IN (SELECT status_id FROM posts))
                          )
                          AND status_id NOT IN (SELECT status_id FROM posts WHERE pinned = 1)
                        "#,
                    )
                    .map_err(|e| format!("Failed to prepare expired media query: {e}"))?;
                let expired_media: Vec<(String, Option<String>, Option<String>)> = stmt
                    .query_map(params![cutoff_unix], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(|e| format!("Failed to iterate expired media: {e}"))?
                    .filter_map(Result::ok)
                    .collect();
                for (mid, trel, orel) in expired_media {
                    if let Some(r) = trel {
                        files_to_remove.push(self.media_dir.join(r));
                    }
                    if let Some(r) = orel {
                        files_to_remove.push(self.media_dir.join(r));
                    }
                    tx.execute("DELETE FROM media_assets WHERE media_id = ?1", params![mid])
                        .map_err(|e| format!("Failed to delete expired media_asset: {e}"))?;
                }
            }

            // 4. Enforce RollingCache byte budget (`max_size_bytes`) oldest-first across unpinned threads & posts
            loop {
                let rolling_media_sum: i64 = tx
                    .query_row(
                        "SELECT COALESCE(SUM(thumb_bytes + orig_bytes), 0) FROM media_assets WHERE pinned = 0",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                let rolling_json_sum: i64 = tx
                    .query_row(
                        "SELECT COALESCE(SUM(LENGTH(post_json)), 0) FROM posts WHERE pinned = 0",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                let total_unpinned = (rolling_media_sum.max(0) as u64)
                    .saturating_add(rolling_json_sum.max(0) as u64);
                if total_unpinned <= max_size_bytes {
                    break;
                }

                // Evict oldest unpinned thread first if any exists; otherwise oldest unpinned post
                let oldest_thread: Option<i64> = tx
                    .query_row(
                        "SELECT focal_status_id FROM threads WHERE pinned = 0 ORDER BY ingested_at_unix ASC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| format!("Failed to query oldest rolling thread: {e}"))?;

                if let Some(fid) = oldest_thread {
                    // Delete ONLY unpinned posts belonging exclusively to this evicted thread (preserving feed posts!)
                    tx.execute(
                        r#"
                        DELETE FROM posts
                        WHERE pinned = 0
                          AND status_id IN (SELECT status_id FROM thread_posts WHERE focal_status_id = ?1)
                          AND status_id NOT IN (SELECT status_id FROM thread_posts WHERE focal_status_id != ?1)
                        "#,
                        params![fid],
                    )
                    .map_err(|e| format!("Failed to delete evicted thread rolling posts: {e}"))?;
                    tx.execute(
                        "DELETE FROM thread_posts WHERE focal_status_id = ?1",
                        params![fid],
                    )
                    .map_err(|e| format!("Failed to delete evicted thread_posts: {e}"))?;
                    tx.execute(
                        "DELETE FROM threads WHERE focal_status_id = ?1 AND pinned = 0",
                        params![fid],
                    )
                    .map_err(|e| format!("Failed to delete evicted thread: {e}"))?;
                } else {
                    let oldest_post: Option<i64> = tx
                        .query_row(
                            "SELECT status_id FROM posts WHERE pinned = 0 ORDER BY ingested_at_unix ASC LIMIT 1",
                            [],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(|e| format!("Failed to query oldest rolling post: {e}"))?;
                    if let Some(pid) = oldest_post {
                        tx.execute(
                            "DELETE FROM posts WHERE status_id = ?1 AND pinned = 0",
                            params![pid],
                        )
                        .map_err(|e| format!("Failed to delete evicted post: {e}"))?;
                    } else {
                        // Evict oldest unpinned media_asset directly if any orphaned remains
                        let oldest_media: Option<(String, Option<String>, Option<String>)> = tx
                            .query_row(
                                "SELECT media_id, thumb_rel_path, orig_rel_path FROM media_assets WHERE pinned = 0 ORDER BY updated_at_unix ASC LIMIT 1",
                                [],
                                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                            )
                            .optional()
                            .map_err(|e| format!("Failed to query oldest rolling media: {e}"))?;
                        if let Some((mid, trel, orel)) = oldest_media {
                            if let Some(r) = trel {
                                files_to_remove.push(self.media_dir.join(r));
                            }
                            if let Some(r) = orel {
                                files_to_remove.push(self.media_dir.join(r));
                            }
                            tx.execute("DELETE FROM media_assets WHERE media_id = ?1", params![mid])
                                .map_err(|e| format!("Failed to delete evicted media: {e}"))?;
                            continue;
                        }
                        break;
                    }
                }

                // Clean up media_assets belonging to evicted unpinned posts
                let mut m_stmt = tx
                    .prepare(
                        r#"
                        SELECT media_id, thumb_rel_path, orig_rel_path
                        FROM media_assets
                        WHERE pinned = 0
                          AND status_id != 0
                          AND status_id NOT IN (SELECT status_id FROM posts)
                        "#,
                    )
                    .map_err(|e| format!("Failed to prepare budget media cleanup: {e}"))?;
                let evicted_media: Vec<(String, Option<String>, Option<String>)> = m_stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(|e| format!("Failed to iterate budget media cleanup: {e}"))?
                    .filter_map(Result::ok)
                    .collect();
                drop(m_stmt);
                for (mid, trel, orel) in evicted_media {
                    if let Some(r) = trel {
                        files_to_remove.push(self.media_dir.join(r));
                    }
                    if let Some(r) = orel {
                        files_to_remove.push(self.media_dir.join(r));
                    }
                    tx.execute("DELETE FROM media_assets WHERE media_id = ?1", params![mid])
                        .map_err(|e| format!("Failed to delete budget-evicted media_asset: {e}"))?;
                }
            }

            tx.commit()
                .map_err(|e| format!("Failed to commit prune transaction: {e}"))?;
        }

        for path in files_to_remove {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }
}
