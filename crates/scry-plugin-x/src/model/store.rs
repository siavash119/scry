use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use scry_core::MediaKey;
use scry_runtime::rolling_cache::{RollingPruneItem, RollingPruneThrottle, plan_rolling_evictions};
use scry_runtime::{AgentArchiveEntry, AgentSearchHit, RequestPriority};
use rusqlite::{Connection, OptionalExtension, params};

use crate::client::conversation::{fetch_conversation_thread, fetch_expand_reply_cursor};
use crate::client::{XClient, XClientError};

use super::post::{ConversationThreadData, XMediaAttachment, XMediaKind, XPost};
use super::route::XRoute;
use super::settings::{XArchiveNamingConfig, XSettings};
use super::timeline::{TimelineData, TimelinePage, XUserProfile};

pub use scry_core::RetentionPolicy;

pub const DEFAULT_ROLLING_MAX_AGE_DAYS: u32 = 30;
pub const DEFAULT_ROLLING_MAX_SIZE_MIB: u32 = 2048;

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
    pub full_media_archived: bool,
    pub deleted: bool,
    pub is_full_thread: bool,
    pub cached_at_unix: i64,
    pub media_thumbs: HashMap<String, MediaKey>,
    pub media_origs: HashMap<String, MediaKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedFeedRecord {
    pub profile: Option<XUserProfile>,
    pub page: TimelinePage,
    pub cached_at_unix: i64,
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
struct TierPaths {
    root_dir: PathBuf,
    db_path: PathBuf,
    media_dir: PathBuf,
    thumbs_dir: PathBuf,
    orig_dir: PathBuf,
}

impl TierPaths {
    fn new(root_dir: PathBuf) -> Self {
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

    fn open_rw(&self) -> Result<Connection, String> {
        let conn = scry_runtime::open_sqlite_rw(&self.db_path)?;
        XStore::init_schema(&conn)?;
        Ok(conn)
    }

    fn open_if_exists(&self) -> Result<Option<Connection>, String> {
        if !self.db_path.is_file() {
            return Ok(None);
        }
        self.open_rw().map(Some)
    }

    fn resolve_media_path(&self, rel: &str) -> Option<PathBuf> {
        let rel_path = Path::new(rel);
        if rel_path.is_absolute() {
            return rel_path.is_file().then(|| rel_path.to_path_buf());
        }
        let from_root = self.root_dir.join(rel);
        if from_root.is_file() {
            return Some(from_root);
        }
        let from_media = self.media_dir.join(rel);
        if from_media.is_file() {
            return Some(from_media);
        }
        None
    }

    fn candidate_removal_paths(&self, rel: &str) -> Vec<PathBuf> {
        let rel_path = Path::new(rel);
        if rel_path.is_absolute() {
            vec![rel_path.to_path_buf()]
        } else {
            vec![self.root_dir.join(rel), self.media_dir.join(rel)]
        }
    }
}

#[derive(Debug, Clone)]
pub struct XStore {
    pinned: TierPaths,
    rolling: TierPaths,
    legacy_root: Option<TierPaths>,
    naming: XArchiveNamingConfig,
    prune_throttle: Arc<RollingPruneThrottle>,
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
    let fmt = scry_runtime::verify_media_payload(bytes, None).ok()?;
    fmt.is_raster_or_vector_image()
        .then(|| fmt.bare_extension())
}

pub fn verify_mp4_bytes(bytes: &[u8]) -> bool {
    matches!(
        scry_runtime::verify_media_payload(bytes, None),
        Ok(scry_runtime::SniffedMediaFormat::Mp4 | scry_runtime::SniffedMediaFormat::Webm)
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
            let _ = store
                .write_thumb_bytes_async(
                    owner_sid,
                    att.media_id.clone(),
                    ext.to_string(),
                    tbytes,
                    true,
                    now,
                )
                .await;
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
                    let _ = store
                        .write_orig_bytes_async(
                            owner_sid,
                            att.media_id.clone(),
                            suffix,
                            obytes,
                            true,
                            now,
                        )
                        .await;
                }
            }
            XMediaKind::Video | XMediaKind::Gif => {
                if let Some(ref mp4_url) = att.video_mp4_url
                    && let Some((vbytes, suffix)) =
                        fetch_verified_mp4_bytes(client, mp4_url, RequestPriority::Interactive)
                            .await
                {
                    let _ = store
                        .write_orig_bytes_async(
                            owner_sid,
                            att.media_id.clone(),
                            suffix,
                            vbytes,
                            true,
                            now,
                        )
                        .await;
                }
            }
        }
    }

    store
        .load_thread(focal_status_id)?
        .ok_or_else(|| format!("Archived thread #{focal_status_id} missing from store"))
}

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    scry_runtime::write_atomic_0600(target, bytes)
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

fn split_filename_suffix(suffix: &str) -> (String, String) {
    let clean: String = suffix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '.' | '_' | '-'))
        .take(64)
        .collect();
    if let Some((stem, ext)) = clean.rsplit_once('.') {
        (stem.to_string(), sanitize_ext(ext))
    } else if !clean.is_empty() {
        ("orig".to_string(), sanitize_ext(&clean))
    } else {
        ("orig".to_string(), "bin".to_string())
    }
}

fn orig_stem_from_attachment(att: &XMediaAttachment) -> String {
    let candidate = att
        .video_mp4_url
        .as_deref()
        .or_else(|| att.full_urls.first().map(String::as_str))
        .unwrap_or(&att.thumb_url);
    let without_query = candidate.split('?').next().unwrap_or(candidate);
    let base = without_query.rsplit('/').next().unwrap_or("orig");
    let stem = base.split('.').next().unwrap_or(base);
    sanitize_token(stem)
}

impl XStore {
    pub fn new(plugin_data_dir: impl AsRef<Path>) -> Self {
        let base = plugin_data_dir.as_ref().to_path_buf();
        Self {
            pinned: TierPaths::new(base.clone()),
            rolling: TierPaths::new(base.join("rolling_cache")),
            legacy_root: None,
            naming: XArchiveNamingConfig::default(),
            prune_throttle: Arc::new(RollingPruneThrottle::new()),
        }
    }

    pub fn with_config(
        pinned_archive_dir: impl AsRef<Path>,
        rolling_cache_dir: impl AsRef<Path>,
        naming: XArchiveNamingConfig,
    ) -> Self {
        Self {
            pinned: TierPaths::new(pinned_archive_dir.as_ref().to_path_buf()),
            rolling: TierPaths::new(rolling_cache_dir.as_ref().to_path_buf()),
            legacy_root: None,
            naming: naming.normalized(),
            prune_throttle: Arc::new(RollingPruneThrottle::new()),
        }
    }

    pub fn from_settings(plugin_data_dir: impl AsRef<Path>, settings: &XSettings) -> Self {
        let base = plugin_data_dir.as_ref();
        Self::from_settings_with_rolling_dir(base, base.join("rolling_cache"), settings)
    }

    pub fn from_settings_with_rolling_dir(
        plugin_data_dir: impl AsRef<Path>,
        default_rolling_dir: impl AsRef<Path>,
        settings: &XSettings,
    ) -> Self {
        let base = plugin_data_dir.as_ref();
        let pinned_dir = settings.effective_pinned_archive_dir(base);
        let rolling_dir =
            settings.effective_rolling_cache_dir_with_default(default_rolling_dir.as_ref());
        let legacy_root = (pinned_dir != base && rolling_dir != base)
            .then(|| TierPaths::new(base.to_path_buf()));
        Self {
            pinned: TierPaths::new(pinned_dir),
            rolling: TierPaths::new(rolling_dir),
            legacy_root,
            naming: settings.archive_naming.clone().normalized(),
            prune_throttle: Arc::new(RollingPruneThrottle::new()),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.pinned.root_dir
    }

    pub fn pinned_archive_dir(&self) -> &Path {
        &self.pinned.root_dir
    }

    /// Returns `true` when `x_store.db` already exists inside `dir`.
    pub fn has_existing_db_in(dir: &Path) -> bool {
        dir.join("x_store.db").is_file()
    }

    pub fn rolling_cache_dir(&self) -> &Path {
        &self.rolling.root_dir
    }

    pub fn db_path(&self) -> &Path {
        &self.pinned.db_path
    }

    pub fn rolling_db_path(&self) -> &Path {
        &self.rolling.db_path
    }

    pub fn thumbs_dir(&self) -> &Path {
        &self.pinned.thumbs_dir
    }

    pub fn orig_dir(&self) -> &Path {
        &self.pinned.orig_dir
    }

    pub fn archive_naming(&self) -> &XArchiveNamingConfig {
        &self.naming
    }

    fn read_tiers(&self) -> Vec<&TierPaths> {
        let mut out = vec![&self.pinned];
        if self.rolling.db_path != self.pinned.db_path {
            out.push(&self.rolling);
        }
        if let Some(ref leg) = self.legacy_root
            && leg.db_path != self.pinned.db_path
            && leg.db_path != self.rolling.db_path
        {
            out.push(leg);
        }
        out
    }

    fn resolve_stored_thread_folder(&self, focal_status_id: u64) -> Option<(PathBuf, String)> {
        for tier in [&self.pinned].into_iter().chain(self.legacy_root.iter()) {
            let Ok(Some(conn)) = tier.open_if_exists() else {
                continue;
            };
            let row: Option<(i64, Option<String>, String)> = conn
                .query_row(
                    "SELECT pinned, archive_rel_dir, thread_json FROM threads WHERE focal_status_id = ?1",
                    params![focal_status_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .ok()
                .flatten();
            if let Some((pinned_int, rel_opt, thread_json)) = row {
                if let Some(rel) = rel_opt.filter(|s| !s.trim().is_empty()) {
                    return Some((tier.root_dir.clone(), rel));
                }
                if pinned_int != 0 {
                    let legacy_cand = format!("threads/{focal_status_id}");
                    if tier.root_dir.join(&legacy_cand).is_dir() {
                        return Some((tier.root_dir.clone(), legacy_cand));
                    }
                    if let Ok(parsed) = serde_json::from_str::<ConversationThreadData>(&thread_json)
                    {
                        let rel = self.naming.format_thread_folder(&parsed, now_unix_secs());
                        return Some((tier.root_dir.clone(), rel));
                    }
                }
            }
        }
        None
    }

    pub fn thread_screenshots_dir(&self, focal_status_id: u64) -> PathBuf {
        if let Some((base_root, rel)) = self.resolve_stored_thread_folder(focal_status_id) {
            return base_root.join(rel).join("screenshots");
        }
        self.pinned
            .root_dir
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

    /// Resolves the existing on-disk archive directory for a permanently archived (pinned) thread
    /// without creating any empty folders, falling back to `pinned_archive_dir`.
    pub fn pinned_thread_archive_dir(&self, focal_status_id: u64) -> Option<PathBuf> {
        if !self.is_thread_pinned(focal_status_id).ok().unwrap_or(false) {
            return None;
        }
        if let Some((base_root, rel)) = self.resolve_stored_thread_folder(focal_status_id) {
            let candidate = base_root.join(rel);
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
        Some(self.pinned.root_dir.clone())
    }

    /// Returns `true` if `focal_status_id` has a row in the `RollingCache` SQLite database.
    pub fn has_rolling_thread(&self, focal_status_id: u64) -> bool {
        let Ok(Some(conn)) = self.rolling.open_if_exists() else {
            return false;
        };
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM threads WHERE focal_status_id = ?1 LIMIT 1",
                params![focal_status_id as i64],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        found.is_some()
    }

    /// Looks up an existing on-disk full-resolution (`orig`) media file path across read tiers.
    pub fn find_orig_media_path(&self, media_id: &str) -> Option<PathBuf> {
        for tier in self.read_tiers() {
            let Ok(Some(conn)) = tier.open_if_exists() else {
                continue;
            };
            let orig_rel: Option<String> = conn
                .query_row(
                    "SELECT orig_rel_path FROM media_assets WHERE media_id = ?1",
                    params![media_id],
                    |r| r.get(0),
                )
                .optional()
                .ok()
                .flatten();
            if let Some(rel) = orig_rel
                && let Some(full_p) = tier.resolve_media_path(&rel)
                && full_p.is_file()
            {
                return Some(full_p);
            }
        }
        None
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
                thread_json TEXT NOT NULL,
                archive_rel_dir TEXT,
                full_media_archived INTEGER NOT NULL DEFAULT 0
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
        .map_err(|e| format!("Failed to initialize x_store.db schema: {e}"))?;
        let _ = conn.execute("ALTER TABLE threads ADD COLUMN archive_rel_dir TEXT", []);
        let _ = conn.execute(
            "ALTER TABLE threads ADD COLUMN full_media_archived INTEGER NOT NULL DEFAULT 0",
            [],
        );
        Ok(())
    }

    pub fn journal_mode(&self) -> Result<String, String> {
        let conn = if self.pinned.db_path.is_file() {
            self.pinned.open_rw()?
        } else if self.rolling.db_path.is_file() {
            self.rolling.open_rw()?
        } else {
            self.pinned.open_rw()?
        };
        conn.query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Failed to query journal_mode: {e}"))
    }

    pub fn is_thread_full_media_archived(&self, focal_status_id: u64) -> Result<bool, String> {
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            let flag: Option<i64> = conn
                .query_row(
                    "SELECT full_media_archived FROM threads WHERE focal_status_id = ?1 AND pinned != 0",
                    params![focal_status_id as i64],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to query thread full_media_archived state: {e}"))?;
            if flag.unwrap_or(0) != 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn set_thread_full_media_archived(
        &self,
        focal_status_id: u64,
        full_media: bool,
    ) -> Result<(), String> {
        let Some(conn) = self.pinned.open_if_exists()? else {
            return Ok(());
        };
        conn.execute(
            "UPDATE threads SET full_media_archived = ?2 WHERE focal_status_id = ?1",
            params![focal_status_id as i64, if full_media { 1i64 } else { 0i64 }],
        )
        .map_err(|e| format!("Failed to update thread full_media_archived flag: {e}"))?;
        Ok(())
    }

    pub fn is_thread_pinned(&self, focal_status_id: u64) -> Result<bool, String> {
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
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
            if post_flag.unwrap_or(0) != 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn is_post_pinned(&self, status_id: u64) -> Result<bool, String> {
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            let post_flag: Option<i64> = conn
                .query_row(
                    "SELECT pinned FROM posts WHERE status_id = ?1",
                    params![status_id as i64],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to query post pin state: {e}"))?;
            if post_flag.unwrap_or(0) != 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn is_status_pinned_anywhere(&self, status_id: u64) -> Result<bool, String> {
        for tier in [&self.pinned].into_iter().chain(self.legacy_root.iter()) {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            let pflag: Option<i64> = conn
                .query_row(
                    "SELECT pinned FROM posts WHERE status_id = ?1",
                    params![status_id as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to check post pin: {e}"))?;
            if pflag.unwrap_or(0) != 0 {
                return Ok(true);
            }
            let in_pinned_thread: Option<i64> = conn
                .query_row(
                    r#"
                    SELECT 1 FROM thread_posts tp
                    JOIN threads t ON t.focal_status_id = tp.focal_status_id
                    WHERE tp.status_id = ?1 AND t.pinned = 1
                    LIMIT 1
                    "#,
                    params![status_id as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to check thread_posts pin: {e}"))?;
            if in_pinned_thread.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn lookup_pinned_media_context(
        &self,
        conn: &Connection,
        status_id: u64,
        media_id: &str,
    ) -> (Option<String>, String, usize, String) {
        let mut handle = "unknown".to_string();
        let mut idx_one_based = 1usize;
        let mut orig_stem = "orig".to_string();

        if let Ok(Some(post_json)) = conn
            .query_row(
                "SELECT post_json FROM posts WHERE status_id = ?1",
                params![status_id as i64],
                |r| r.get::<_, String>(0),
            )
            .optional()
            && let Ok(post) = serde_json::from_str::<XPost>(&post_json)
        {
            if !post.author.handle.trim().is_empty() {
                handle = post.author.handle.clone();
            }
            if let Some((pos, att)) = post
                .media
                .iter()
                .enumerate()
                .find(|(_, m)| m.media_id == media_id)
            {
                idx_one_based = pos + 1;
                orig_stem = orig_stem_from_attachment(att);
            } else if let Some(ref qp) = post.quoted_post
                && let Some((pos, att)) = qp
                    .media
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.media_id == media_id)
            {
                if !qp.author.handle.trim().is_empty() {
                    handle = qp.author.handle.clone();
                }
                idx_one_based = pos + 1;
                orig_stem = orig_stem_from_attachment(att);
            }
        }

        let thread_rel: Option<String> = conn
            .query_row(
                r#"
                SELECT t.archive_rel_dir, t.thread_json
                FROM threads t
                JOIN thread_posts tp ON tp.focal_status_id = t.focal_status_id
                WHERE tp.status_id = ?1 AND t.pinned = 1
                ORDER BY t.ingested_at_unix DESC
                LIMIT 1
                "#,
                params![status_id as i64],
                |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|(rel_opt, tjson)| {
                if let Some(rel) = rel_opt.filter(|s| !s.trim().is_empty()) {
                    Some(rel)
                } else {
                    serde_json::from_str::<ConversationThreadData>(&tjson)
                        .ok()
                        .map(|th| self.naming.format_thread_folder(&th, now_unix_secs()))
                }
            });

        (thread_rel, handle, idx_one_based, orig_stem)
    }

    fn promote_rolling_media_for_statuses(&self, status_ids: &[u64], now_unix: i64) {
        if self.rolling.db_path == self.pinned.db_path || status_ids.is_empty() {
            return;
        }
        let Ok(Some(rolling_conn)) = self.rolling.open_if_exists() else {
            return;
        };
        let mut to_remove_files = Vec::new();
        let mut promoted_media_ids = Vec::new();
        for &sid in status_ids {
            let Ok(mut stmt) = rolling_conn.prepare(
                "SELECT media_id, thumb_rel_path, orig_rel_path FROM media_assets WHERE status_id = ?1",
            ) else {
                continue;
            };
            let rows: Vec<(String, Option<String>, Option<String>)> = stmt
                .query_map(params![sid as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .ok()
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .collect();
            for (mid, trel, orel) in rows {
                if let Some(ref rel) = trel
                    && let Some(src_path) = self.rolling.resolve_media_path(rel)
                    && let Ok(bytes) = std::fs::read(&src_path)
                {
                    let ext = src_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("jpg");
                    if self
                        .write_thumb_bytes(sid, &mid, ext, &bytes, true, now_unix)
                        .is_ok()
                    {
                        to_remove_files.push(src_path);
                    }
                }
                if let Some(ref rel) = orel
                    && let Some(src_path) = self.rolling.resolve_media_path(rel)
                    && let Ok(bytes) = std::fs::read(&src_path)
                {
                    let suffix = src_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .and_then(|n| n.split_once('_').map(|(_, s)| s.to_string()))
                        .unwrap_or_else(|| {
                            let ext = src_path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("bin");
                            format!("orig.{ext}")
                        });
                    if self
                        .write_orig_bytes(sid, &mid, &suffix, &bytes, true, now_unix)
                        .is_ok()
                    {
                        to_remove_files.push(src_path);
                    }
                }
                promoted_media_ids.push(mid);
            }
        }
        for mid in promoted_media_ids {
            let _ = rolling_conn.execute("DELETE FROM media_assets WHERE media_id = ?1", params![mid]);
        }
        for p in to_remove_files {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn set_post_pinned(
        &self,
        post: &XPost,
        pinned: bool,
        now_unix: i64,
    ) -> Result<bool, String> {
        if pinned {
            let mut conn = self.pinned.open_rw()?;
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin set_post_pinned transaction: {e}"))?;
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
            tx.commit()
                .map_err(|e| format!("Failed to commit set_post_pinned: {e}"))?;

            let mut sids = vec![post.status_id];
            if let Some(ref qp) = post.quoted_post {
                sids.push(qp.status_id);
            }
            self.promote_rolling_media_for_statuses(&sids, now_unix);
        } else {
            for tier in self.read_tiers() {
                let Some(mut conn) = tier.open_if_exists()? else {
                    continue;
                };
                let tx = conn
                    .transaction()
                    .map_err(|e| format!("Failed to begin unpin transaction: {e}"))?;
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
                tx.commit()
                    .map_err(|e| format!("Failed to commit set_post_pinned: {e}"))?;
            }
        }
        self.is_post_pinned(post.status_id)
    }

    fn lookup_post_across_tiers(&self, status_id: u64) -> Result<Option<XPost>, String> {
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            let raw_opt: Option<String> = conn
                .query_row(
                    "SELECT post_json FROM posts WHERE status_id = ?1",
                    params![status_id as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to read ingested post {status_id}: {e}"))?;
            if let Some(raw_j) = raw_opt
                && let Ok(parsed) = serde_json::from_str::<XPost>(&raw_j)
            {
                return Ok(Some(parsed));
            }
        }
        Ok(None)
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

        let mut hydrated_posts = Vec::with_capacity(page.posts.len());
        for p in &page.posts {
            if let Some(stored) = self.lookup_post_across_tiers(p.status_id)? {
                hydrated_posts.push(stored);
            } else {
                hydrated_posts.push(p.clone());
            }
        }
        let mut effective_page = page.clone();
        effective_page.posts = hydrated_posts;

        let target_tier = if policy.pins_all_ingested() {
            &self.pinned
        } else {
            &self.rolling
        };
        let mut conn = target_tier.open_rw()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin ingest_feed_view transaction: {e}"))?;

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
        let mut media_ids: Vec<String> = Vec::new();
        if let Some(av_id) = avatar_media_id {
            media_ids.push(av_id.to_string());
        }
        for p in posts {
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
        let mut pinned_post_ids = HashSet::new();

        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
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
            }
            for mid in &media_ids {
                if thumbs.contains_key(mid) && origs.contains_key(mid) {
                    continue;
                }
                let row_opt: Option<(Option<String>, Option<String>)> = conn
                    .query_row(
                        "SELECT thumb_rel_path, orig_rel_path FROM media_assets WHERE media_id = ?1",
                        params![mid],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(|e| format!("Failed to query media_assets for {mid}: {e}"))?;
                if let Some((thumb_rel, orig_rel)) = row_opt {
                    if !thumbs.contains_key(mid)
                        && let Some(rel) = thumb_rel
                        && let Some(full_p) = tier.resolve_media_path(&rel)
                    {
                        thumbs.insert(mid.clone(), MediaKey::disk(full_p));
                    }
                    if !origs.contains_key(mid)
                        && let Some(rel) = orig_rel
                        && let Some(full_p) = tier.resolve_media_path(&rel)
                    {
                        origs.insert(mid.clone(), MediaKey::disk(full_p));
                    }
                }
            }
        }
        Ok((thumbs, origs, pinned_post_ids))
    }

    pub fn load_feed_view(&self, route_key: &str) -> Result<Option<CachedFeedRecord>, String> {
        let mut best: Option<(i64, Option<String>, String)> = None;
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            let row_opt: Option<(i64, Option<String>, String)> = conn
                .query_row(
                    "SELECT updated_at_unix, profile_json, page_json FROM feed_views WHERE route_key = ?1",
                    params![route_key],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(|e| format!("Failed to query feed_view {route_key}: {e}"))?;
            if let Some((upd, prof, page_j)) = row_opt
                && best.as_ref().is_none_or(|(prev_upd, _, _)| upd > *prev_upd)
            {
                best = Some((upd, prof, page_j));
            }
        }
        let Some((cached_at_unix, prof_json_opt, page_json)) = best else {
            return Ok(None);
        };
        let profile: Option<XUserProfile> = prof_json_opt
            .as_deref()
            .and_then(|s| serde_json::from_str::<XUserProfile>(s).ok());
        let mut page: TimelinePage = serde_json::from_str(&page_json)
            .map_err(|e| format!("Failed to decode cached feed_view {route_key}: {e}"))?;

        let mut live_posts = Vec::with_capacity(page.posts.len());
        for cached_p in &page.posts {
            if let Some(fresh_p) = self.lookup_post_across_tiers(cached_p.status_id)? {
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
            cached_at_unix,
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

        let target_tier = if pin { &self.pinned } else { &self.rolling };
        let mut conn = target_tier.open_rw()?;
        let existing_rel_dir: Option<String> = if pin {
            conn.query_row(
                "SELECT archive_rel_dir FROM threads WHERE focal_status_id = ?1",
                params![effective_thread.focal_status_id as i64],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten()
            .filter(|s| !s.trim().is_empty())
        } else {
            None
        };
        let archive_rel_dir = pin.then(|| {
            existing_rel_dir.unwrap_or_else(|| {
                self.naming
                    .format_thread_folder(&effective_thread, now_unix)
            })
        });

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
            INSERT INTO threads (focal_status_id, ingested_at_unix, pinned, deleted, thread_json, archive_rel_dir)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(focal_status_id) DO UPDATE SET
                ingested_at_unix = excluded.ingested_at_unix,
                pinned = MAX(threads.pinned, excluded.pinned),
                deleted = excluded.deleted,
                thread_json = excluded.thread_json,
                archive_rel_dir = COALESCE(threads.archive_rel_dir, excluded.archive_rel_dir)
            "#,
            params![
                effective_thread.focal_status_id as i64,
                now_unix,
                pin_int,
                thread_del_int,
                thread_json,
                archive_rel_dir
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

        let mut member_status_ids = Vec::with_capacity(all_posts.len() * 2);
        for post in all_posts {
            member_status_ids.push(post.status_id);
            Self::upsert_post_row(&tx, post, pin, now_unix)?;
            tx.execute(
                "INSERT OR IGNORE INTO thread_posts (focal_status_id, status_id) VALUES (?1, ?2)",
                params![effective_thread.focal_status_id as i64, post.status_id as i64],
            )
            .map_err(|e| format!("Failed to link thread_posts: {e}"))?;
            if let Some(ref qp) = post.quoted_post {
                member_status_ids.push(qp.status_id);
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

        if let Some(ref rel_dir) = archive_rel_dir {
            if let Ok(pretty_json) = serde_json::to_vec_pretty(&effective_thread) {
                let snapshot_path = self.pinned.root_dir.join(rel_dir).join("thread.json");
                let _ = write_file_atomic(&snapshot_path, &pretty_json);
            }
            self.promote_rolling_media_for_statuses(&member_status_ids, now_unix);
            if self.rolling.db_path != self.pinned.db_path
                && let Ok(Some(mut rconn)) = self.rolling.open_if_exists()
                && let Ok(rtx) = rconn.transaction()
            {
                let fid = effective_thread.focal_status_id as i64;
                let _ = rtx.execute(
                    r#"
                    DELETE FROM posts
                    WHERE pinned = 0
                      AND status_id IN (SELECT status_id FROM thread_posts WHERE focal_status_id = ?1)
                      AND status_id NOT IN (SELECT status_id FROM thread_posts WHERE focal_status_id != ?1)
                    "#,
                    params![fid],
                );
                let _ = rtx.execute("DELETE FROM thread_posts WHERE focal_status_id = ?1", params![fid]);
                let _ = rtx.execute("DELETE FROM threads WHERE focal_status_id = ?1", params![fid]);
                let _ = rtx.commit();
            }
        }

        Ok(effective_thread)
    }

    pub fn set_thread_pinned(
        &self,
        focal_status_id: u64,
        pinned: bool,
        thread_fallback: Option<&ConversationThreadData>,
        now_unix: i64,
    ) -> Result<bool, String> {
        if pinned {
            if let Some(th) = thread_fallback {
                let _ = self.ingest_thread(th, RetentionPolicy::ArchiveEverything, true, now_unix)?;
                return Ok(true);
            }
            if let Some(cached) = self.load_thread(focal_status_id)? {
                let _ = self.ingest_thread(
                    &cached.thread,
                    RetentionPolicy::ArchiveEverything,
                    true,
                    now_unix,
                )?;
                return Ok(true);
            }
            return Ok(false);
        }

        let mut updated_any = false;
        for tier in self.read_tiers() {
            let Some(mut conn) = tier.open_if_exists()? else {
                continue;
            };
            updated_any = true;
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin pin update transaction: {e}"))?;
            tx.execute(
                "UPDATE threads SET pinned = 0 WHERE focal_status_id = ?1",
                params![focal_status_id as i64],
            )
            .map_err(|e| format!("Failed to update thread pin: {e}"))?;
            tx.execute(
                r#"
                UPDATE posts SET pinned = 0
                WHERE status_id = ?1
                   OR status_id IN (SELECT status_id FROM thread_posts WHERE focal_status_id = ?1)
                "#,
                params![focal_status_id as i64],
            )
            .map_err(|e| format!("Failed to update thread posts pin: {e}"))?;
            tx.execute(
                r#"
                UPDATE media_assets SET pinned = 0
                WHERE status_id = ?1
                   OR status_id IN (SELECT status_id FROM thread_posts WHERE focal_status_id = ?1)
                "#,
                params![focal_status_id as i64],
            )
            .map_err(|e| format!("Failed to update thread media pin: {e}"))?;
            tx.commit()
                .map_err(|e| format!("Failed to commit pin update: {e}"))?;
        }
        let _ = updated_any;
        Ok(false)
    }

    /// Unarchives a thread according to the active [`RetentionPolicy`]:
    /// - `RollingWithArchived`: demotes from permanent `ThreadArchive` back to `RollingCache`.
    /// - `ArchivedOnly` / `ArchiveEverything`: removes from disk while caller keeps tab in RAM.
    pub fn unarchive_thread(
        &self,
        focal_status_id: u64,
        policy: RetentionPolicy,
        thread_fallback: Option<&ConversationThreadData>,
        now_unix: i64,
    ) -> Result<(), String> {
        let snapshot = thread_fallback.cloned().or_else(|| {
            self.load_thread(focal_status_id)
                .ok()
                .flatten()
                .map(|r| r.thread)
        });
        match policy {
            RetentionPolicy::RollingWithArchived => {
                if self.pinned.db_path == self.rolling.db_path {
                    let _ = self.set_thread_pinned(focal_status_id, false, None, now_unix)?;
                } else {
                    self.delete_thread_from_tier(&self.pinned, focal_status_id)?;
                    if let Some(ref leg) = self.legacy_root
                        && leg.db_path != self.rolling.db_path
                        && leg.db_path != self.pinned.db_path
                    {
                        self.delete_thread_from_tier(leg, focal_status_id)?;
                    }
                    if let Some(ref th) = snapshot {
                        let _ = self.ingest_thread(
                            th,
                            RetentionPolicy::RollingWithArchived,
                            false,
                            now_unix,
                        )?;
                    }
                }
            }
            RetentionPolicy::ArchivedOnly | RetentionPolicy::ArchiveEverything => {
                self.delete_thread_from_tier(&self.pinned, focal_status_id)?;
                if self.rolling.db_path != self.pinned.db_path {
                    self.delete_thread_from_tier(&self.rolling, focal_status_id)?;
                }
                if let Some(ref leg) = self.legacy_root
                    && leg.db_path != self.pinned.db_path
                    && leg.db_path != self.rolling.db_path
                {
                    self.delete_thread_from_tier(leg, focal_status_id)?;
                }
            }
        }
        Ok(())
    }

    fn delete_thread_from_tier(
        &self,
        tier: &TierPaths,
        focal_status_id: u64,
    ) -> Result<(), String> {
        let Some(mut conn) = tier.open_if_exists()? else {
            return Ok(());
        };
        let fid = focal_status_id as i64;
        let archive_rel_dir: Option<String> = conn
            .query_row(
                "SELECT archive_rel_dir FROM threads WHERE focal_status_id = ?1",
                params![fid],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten()
            .filter(|s| !s.trim().is_empty());

        let mut files_to_remove: Vec<PathBuf> = Vec::new();
        {
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin unarchive transaction: {e}"))?;
            {
                let mut stmt = tx
                    .prepare(
                        r#"
                        SELECT media_id, thumb_rel_path, orig_rel_path
                        FROM media_assets
                        WHERE status_id IN (
                            SELECT status_id FROM thread_posts WHERE focal_status_id = ?1
                        )
                          AND status_id NOT IN (
                            SELECT status_id FROM thread_posts WHERE focal_status_id != ?1
                        )
                        "#,
                    )
                    .map_err(|e| format!("Failed to prepare unarchive media query: {e}"))?;
                let rows: Vec<(String, Option<String>, Option<String>)> = stmt
                    .query_map(params![fid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(|e| format!("Failed to iterate unarchive media: {e}"))?
                    .filter_map(Result::ok)
                    .collect();
                for (mid, trel, orel) in rows {
                    if let Some(r) = trel {
                        files_to_remove.extend(tier.candidate_removal_paths(&r));
                    }
                    if let Some(r) = orel {
                        files_to_remove.extend(tier.candidate_removal_paths(&r));
                    }
                    tx.execute("DELETE FROM media_assets WHERE media_id = ?1", params![mid])
                        .map_err(|e| format!("Failed to delete unarchived media_asset: {e}"))?;
                }
            }
            tx.execute(
                r#"
                DELETE FROM posts
                WHERE status_id IN (SELECT status_id FROM thread_posts WHERE focal_status_id = ?1)
                  AND status_id NOT IN (SELECT status_id FROM thread_posts WHERE focal_status_id != ?1)
                "#,
                params![fid],
            )
            .map_err(|e| format!("Failed to delete unarchived thread posts: {e}"))?;
            tx.execute(
                "DELETE FROM thread_posts WHERE focal_status_id = ?1",
                params![fid],
            )
            .map_err(|e| format!("Failed to delete unarchived thread_posts: {e}"))?;
            tx.execute(
                "DELETE FROM threads WHERE focal_status_id = ?1",
                params![fid],
            )
            .map_err(|e| format!("Failed to delete unarchived thread: {e}"))?;
            tx.commit()
                .map_err(|e| format!("Failed to commit unarchive delete: {e}"))?;
        }

        if let Some(rel_dir) = archive_rel_dir {
            let _ = std::fs::remove_file(tier.root_dir.join(rel_dir).join("thread.json"));
        }
        for path in files_to_remove {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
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

        let mut conn = self.pinned.open_rw()?;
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

        if let Some((base_root, rel)) = self.resolve_stored_thread_folder(focal_status_id)
            && let Ok(pretty_json) = serde_json::to_vec_pretty(&cached.thread)
        {
            let _ = write_file_atomic(&base_root.join(rel).join("thread.json"), &pretty_json);
        }
        Ok(Some(cached))
    }

    pub fn stats(&self) -> Result<XStoreStats, String> {
        let mut total = XStoreStats::default();
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            total.rolling_posts = total.rolling_posts.saturating_add(
                conn.query_row("SELECT COUNT(*) FROM posts WHERE pinned = 0", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap_or(0)
                .max(0) as usize,
            );
            total.pinned_posts = total.pinned_posts.saturating_add(
                conn.query_row("SELECT COUNT(*) FROM posts WHERE pinned = 1", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap_or(0)
                .max(0) as usize,
            );
            total.rolling_threads = total.rolling_threads.saturating_add(
                conn.query_row("SELECT COUNT(*) FROM threads WHERE pinned = 0", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap_or(0)
                .max(0) as usize,
            );
            total.pinned_threads = total.pinned_threads.saturating_add(
                conn.query_row("SELECT COUNT(*) FROM threads WHERE pinned = 1", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap_or(0)
                .max(0) as usize,
            );
            total.rolling_media_bytes = total.rolling_media_bytes.saturating_add(
                conn.query_row(
                    "SELECT COALESCE(SUM(thumb_bytes + orig_bytes), 0) FROM media_assets WHERE pinned = 0",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                .max(0) as u64,
            );
            total.pinned_media_bytes = total.pinned_media_bytes.saturating_add(
                conn.query_row(
                    "SELECT COALESCE(SUM(thumb_bytes + orig_bytes), 0) FROM media_assets WHERE pinned = 1",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                .max(0) as u64,
            );
        }
        Ok(total)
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
        let target_tier = if pin { &self.pinned } else { &self.rolling };
        let mut conn = target_tier.open_rw()?;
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
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            let row_opt: Option<(i64, i64, i64, String, i64)> = conn
                .query_row(
                    "SELECT pinned, full_media_archived, deleted, thread_json, ingested_at_unix FROM threads WHERE focal_status_id = ?1",
                    params![focal_status_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()
                .map_err(|e| format!("Failed to query thread {focal_status_id}: {e}"))?;
            if let Some((pinned_int, full_media_int, del_int, thread_json, ingested_at_unix)) = row_opt {
                let thread: ConversationThreadData = serde_json::from_str(&thread_json)
                    .map_err(|e| format!("Failed to decode cached thread {focal_status_id}: {e}"))?;
                let (media_thumbs, media_origs) = self.collect_media_keys_for_thread(&thread)?;
                return Ok(Some(CachedThreadRecord {
                    thread,
                    pinned: pinned_int != 0,
                    full_media_archived: pinned_int != 0 && full_media_int != 0,
                    deleted: del_int != 0,
                    is_full_thread: true,
                    cached_at_unix: ingested_at_unix,
                    media_thumbs,
                    media_origs,
                }));
            }
        }

        // Fallback: check if `focal_status_id` exists as an individual cached `XPost` in `posts`
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            let post_row: Option<(i64, i64, String, i64)> = conn
                .query_row(
                    "SELECT pinned, deleted, post_json, ingested_at_unix FROM posts WHERE status_id = ?1",
                    params![focal_status_id as i64],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()
                .map_err(|e| format!("Failed to query post {focal_status_id}: {e}"))?;
            let Some((pinned_int, del_int, post_json, ingested_at_unix)) = post_row else {
                continue;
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
                };
                let Some(parent_post) = self.lookup_post_across_tiers(pid)? else {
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
            let (media_thumbs, media_origs) = self.collect_media_keys_for_thread(&thread)?;
            return Ok(Some(CachedThreadRecord {
                thread,
                pinned: pinned_int != 0,
                full_media_archived: false,
                deleted: del_int != 0,
                is_full_thread: false,
                cached_at_unix: ingested_at_unix,
                media_thumbs,
                media_origs,
            }));
        }
        Ok(None)
    }

    fn collect_media_keys_for_thread(
        &self,
        thread: &ConversationThreadData,
    ) -> Result<MediaKeyMaps, String> {
        let mut media_ids: Vec<String> = Vec::new();
        let mut push_post = |p: &XPost| {
            for m in &p.media {
                media_ids.push(m.media_id.clone());
            }
            if let Some(ref qp) = p.quoted_post {
                for m in &qp.media {
                    media_ids.push(m.media_id.clone());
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

        let mut thumbs = HashMap::new();
        let mut origs = HashMap::new();
        for tier in self.read_tiers() {
            let Some(conn) = tier.open_if_exists()? else {
                continue;
            };
            for mid in &media_ids {
                if thumbs.contains_key(mid) && origs.contains_key(mid) {
                    continue;
                }
                let row_opt: Option<(Option<String>, Option<String>)> = conn
                    .query_row(
                        "SELECT thumb_rel_path, orig_rel_path FROM media_assets WHERE media_id = ?1",
                        params![mid],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(|e| format!("Failed to query media_assets for {mid}: {e}"))?;
                if let Some((thumb_rel, orig_rel)) = row_opt {
                    if !thumbs.contains_key(mid)
                        && let Some(rel) = thumb_rel
                        && let Some(full_p) = tier.resolve_media_path(&rel)
                    {
                        thumbs.insert(mid.clone(), MediaKey::disk(full_p));
                    }
                    if !origs.contains_key(mid)
                        && let Some(rel) = orig_rel
                        && let Some(full_p) = tier.resolve_media_path(&rel)
                    {
                        origs.insert(mid.clone(), MediaKey::disk(full_p));
                    }
                }
            }
        }
        Ok((thumbs, origs))
    }

    /// Offloads [`Self::write_thumb_bytes`] onto Tokio's blocking thread pool so SQLite/disk I/O
    /// never stalls async network workers.
    pub async fn write_thumb_bytes_async(
        &self,
        status_id: u64,
        media_id: String,
        ext: String,
        bytes: Vec<u8>,
        pinned: bool,
        now_unix: i64,
    ) -> Result<PathBuf, String> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            store.write_thumb_bytes(status_id, &media_id, &ext, &bytes, pinned, now_unix)
        })
        .await
        .map_err(|e| format!("spawn_blocking join error: {e}"))?
    }

    /// Offloads [`Self::write_orig_bytes`] onto Tokio's blocking thread pool so SQLite/disk I/O
    /// never stalls async network workers.
    pub async fn write_orig_bytes_async(
        &self,
        status_id: u64,
        media_id: String,
        suffix: String,
        bytes: Vec<u8>,
        pinned: bool,
        now_unix: i64,
    ) -> Result<PathBuf, String> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            store.write_orig_bytes(status_id, &media_id, &suffix, &bytes, pinned, now_unix)
        })
        .await
        .map_err(|e| format!("spawn_blocking join error: {e}"))?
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
        let safe_ext = sanitize_ext(ext);
        let eff_pin = pinned || self.is_status_pinned_anywhere(status_id)?;

        if eff_pin {
            let conn = self.pinned.open_rw()?;
            let (thread_rel_opt, handle, idx, orig_stem) =
                self.lookup_pinned_media_context(&conn, status_id, media_id);
            let stem = self
                .naming
                .format_media_stem(status_id, idx, media_id, &handle, &orig_stem);
            let (rel, target) = if let Some(thread_rel) = thread_rel_opt {
                let r = format!("{thread_rel}/thumbs/{stem}_small.{safe_ext}");
                let t = self.pinned.root_dir.join(&r);
                (r, t)
            } else {
                let r = format!("thumbs/{stem}_small.{safe_ext}");
                let t = self.pinned.media_dir.join(&r);
                (r, t)
            };
            write_file_atomic(&target, bytes)?;
            conn.execute(
                r#"
                INSERT INTO media_assets (media_id, status_id, thumb_rel_path, orig_rel_path, thumb_bytes, orig_bytes, updated_at_unix, pinned)
                VALUES (?1, ?2, ?3, NULL, ?4, 0, ?5, 1)
                ON CONFLICT(media_id) DO UPDATE SET
                    thumb_rel_path = excluded.thumb_rel_path,
                    thumb_bytes = excluded.thumb_bytes,
                    updated_at_unix = excluded.updated_at_unix,
                    pinned = 1
                "#,
                params![media_id, status_id as i64, rel, bytes.len() as i64, now_unix],
            )
            .map_err(|e| format!("Failed to record pinned thumb media_asset {media_id}: {e}"))?;
            Ok(target)
        } else {
            let safe_id = sanitize_token(media_id);
            let rel = format!("thumbs/{safe_id}_small.{safe_ext}");
            let target = self.rolling.media_dir.join(&rel);
            write_file_atomic(&target, bytes)?;
            let conn = self.rolling.open_rw()?;
            conn.execute(
                r#"
                INSERT INTO media_assets (media_id, status_id, thumb_rel_path, orig_rel_path, thumb_bytes, orig_bytes, updated_at_unix, pinned)
                VALUES (?1, ?2, ?3, NULL, ?4, 0, ?5, 0)
                ON CONFLICT(media_id) DO UPDATE SET
                    thumb_rel_path = excluded.thumb_rel_path,
                    thumb_bytes = excluded.thumb_bytes,
                    updated_at_unix = excluded.updated_at_unix,
                    pinned = MAX(media_assets.pinned, excluded.pinned)
                "#,
                params![media_id, status_id as i64, rel, bytes.len() as i64, now_unix],
            )
            .map_err(|e| format!("Failed to record rolling thumb media_asset {media_id}: {e}"))?;
            Ok(target)
        }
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
        let eff_pin = pinned || self.is_status_pinned_anywhere(status_id)?;

        if eff_pin {
            let conn = self.pinned.open_rw()?;
            let (thread_rel_opt, handle, idx, ctx_orig_stem) =
                self.lookup_pinned_media_context(&conn, status_id, media_id);
            let (suffix_stem, ext) = split_filename_suffix(filename_suffix);
            let effective_orig = if suffix_stem != "orig" && suffix_stem != "bin" {
                suffix_stem.as_str()
            } else {
                ctx_orig_stem.as_str()
            };
            let stem =
                self.naming
                    .format_media_stem(status_id, idx, media_id, &handle, effective_orig);
            let has_orig_token = self
                .naming
                .effective_media_filename_template()
                .contains("{orig}");
            let file_name = if !has_orig_token
                && !suffix_stem.is_empty()
                && suffix_stem != "orig"
                && suffix_stem != "bin"
            {
                format!("{stem}_{suffix_stem}.{ext}")
            } else {
                format!("{stem}.{ext}")
            };
            let (rel, target) = if let Some(thread_rel) = thread_rel_opt {
                let r = format!("{thread_rel}/{file_name}");
                let t = self.pinned.root_dir.join(&r);
                (r, t)
            } else {
                let r = format!("orig/{file_name}");
                let t = self.pinned.media_dir.join(&r);
                (r, t)
            };
            write_file_atomic(&target, bytes)?;
            conn.execute(
                r#"
                INSERT INTO media_assets (media_id, status_id, thumb_rel_path, orig_rel_path, thumb_bytes, orig_bytes, updated_at_unix, pinned)
                VALUES (?1, ?2, NULL, ?3, 0, ?4, ?5, 1)
                ON CONFLICT(media_id) DO UPDATE SET
                    orig_rel_path = excluded.orig_rel_path,
                    orig_bytes = excluded.orig_bytes,
                    updated_at_unix = excluded.updated_at_unix,
                    pinned = 1
                "#,
                params![media_id, status_id as i64, rel, bytes.len() as i64, now_unix],
            )
            .map_err(|e| format!("Failed to record pinned orig media_asset {media_id}: {e}"))?;
            Ok(target)
        } else {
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
            let target = self.rolling.media_dir.join(&rel);
            write_file_atomic(&target, bytes)?;
            let conn = self.rolling.open_rw()?;
            conn.execute(
                r#"
                INSERT INTO media_assets (media_id, status_id, thumb_rel_path, orig_rel_path, thumb_bytes, orig_bytes, updated_at_unix, pinned)
                VALUES (?1, ?2, NULL, ?3, 0, ?4, ?5, 0)
                ON CONFLICT(media_id) DO UPDATE SET
                    orig_rel_path = excluded.orig_rel_path,
                    orig_bytes = excluded.orig_bytes,
                    updated_at_unix = excluded.updated_at_unix,
                    pinned = MAX(media_assets.pinned, excluded.pinned)
                "#,
                params![media_id, status_id as i64, rel, bytes.len() as i64, now_unix],
            )
            .map_err(|e| format!("Failed to record rolling orig media_asset {media_id}: {e}"))?;
            Ok(target)
        }
    }

    /// Automatic rolling-cache prune invoked during background ingests.
    /// Throttled to at most once every 30 seconds (`DEFAULT_ROLLING_PRUNE_THROTTLE_SECS`).
    pub fn prune_rolling_cache_throttled(
        &self,
        now_unix: i64,
        max_age_days: u32,
        max_size_mib: u32,
    ) -> Result<bool, String> {
        if !self.prune_throttle.should_run_default(now_unix) {
            return Ok(false);
        }
        self.prune_rolling_cache(now_unix, max_age_days, max_size_mib)?;
        Ok(true)
    }

    pub fn prune_rolling_cache(
        &self,
        now_unix: i64,
        max_age_days: u32,
        max_size_mib: u32,
    ) -> Result<(), String> {
        let budget_bytes = if max_size_mib == 0 {
            0
        } else {
            u64::from(max_size_mib).saturating_mul(1024 * 1024)
        };
        self.prune_rolling_cache_with_budget_bytes(now_unix, max_age_days, budget_bytes)
    }

    pub fn prune_rolling_cache_with_budget_bytes(
        &self,
        now_unix: i64,
        max_age_days: u32,
        max_size_bytes: u64,
    ) -> Result<(), String> {
        self.prune_tier_rolling_cache(&self.rolling, now_unix, max_age_days, max_size_bytes)?;
        if self.pinned.db_path != self.rolling.db_path {
            self.prune_tier_rolling_cache(&self.pinned, now_unix, max_age_days, max_size_bytes)?;
        }
        if let Some(ref leg) = self.legacy_root
            && leg.db_path != self.rolling.db_path
            && leg.db_path != self.pinned.db_path
        {
            self.prune_tier_rolling_cache(leg, now_unix, max_age_days, max_size_bytes)?;
        }
        Ok(())
    }

    fn prune_tier_rolling_cache(
        &self,
        tier: &TierPaths,
        now_unix: i64,
        max_age_days: u32,
        max_size_bytes: u64,
    ) -> Result<(), String> {
        enum PruneEntryKind {
            Thread(i64),
            StandalonePost(i64),
            OrphanMedia {
                media_id: String,
                thumb_rel: Option<String>,
                orig_rel: Option<String>,
            },
        }

        let Some(mut conn) = tier.open_if_exists()? else {
            return Ok(());
        };
        let cutoff_unix = if max_age_days == 0 {
            None
        } else {
            Some(now_unix.saturating_sub(i64::from(max_age_days).saturating_mul(86_400)))
        };

        let mut files_to_remove: Vec<PathBuf> = Vec::new();
        {
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin prune transaction: {e}"))?;

            // 1. Prune expired `feed_views` snapshots when max_age_days > 0
            if let Some(cut) = cutoff_unix {
                tx.execute(
                    "DELETE FROM feed_views WHERE updated_at_unix < ?1",
                    params![cut],
                )
                .map_err(|e| format!("Failed to delete expired feed_views: {e}"))?;
            }

            // 2. Collect all unpinned eviction-eligible entries across threads, standalone posts, and orphan media
            let mut items: Vec<RollingPruneItem> = Vec::new();
            let mut kinds: Vec<PruneEntryKind> = Vec::new();

            {
                let mut stmt = tx
                    .prepare(
                        r#"
                        SELECT t.focal_status_id, t.ingested_at_unix,
                            COALESCE((
                                SELECT SUM(LENGTH(p.post_json))
                                FROM posts p
                                WHERE p.pinned = 0
                                  AND p.status_id IN (
                                      SELECT tp.status_id FROM thread_posts tp WHERE tp.focal_status_id = t.focal_status_id
                                  )
                                  AND p.status_id NOT IN (
                                      SELECT tp2.status_id
                                      FROM thread_posts tp2
                                      JOIN threads t2 ON t2.focal_status_id = tp2.focal_status_id
                                      WHERE t2.pinned = 1
                                  )
                            ), 0) +
                            COALESCE((
                                SELECT SUM(m.thumb_bytes + m.orig_bytes)
                                FROM media_assets m
                                WHERE m.pinned = 0
                                  AND m.status_id IN (
                                      SELECT tp.status_id FROM thread_posts tp WHERE tp.focal_status_id = t.focal_status_id
                                  )
                                  AND m.status_id NOT IN (SELECT p2.status_id FROM posts p2 WHERE p2.pinned = 1)
                            ), 0)
                        FROM threads t
                        WHERE t.pinned = 0
                        "#,
                    )
                    .map_err(|e| format!("Failed to prepare rolling threads prune query: {e}"))?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
                    })
                    .map_err(|e| format!("Failed to iterate rolling threads: {e}"))?;
                for row in rows.flatten() {
                    let (fid, ingested_at, bytes) = row;
                    items.push(RollingPruneItem {
                        key: format!("t:{fid}"),
                        cached_at_unix: ingested_at,
                        byte_len: bytes.max(0) as u64,
                    });
                    kinds.push(PruneEntryKind::Thread(fid));
                }
            }

            {
                let mut stmt = tx
                    .prepare(
                        r#"
                        SELECT p.status_id, p.ingested_at_unix,
                            LENGTH(p.post_json) + COALESCE((
                                SELECT SUM(m.thumb_bytes + m.orig_bytes)
                                FROM media_assets m
                                WHERE m.pinned = 0 AND m.status_id = p.status_id
                            ), 0)
                        FROM posts p
                        WHERE p.pinned = 0
                          AND p.status_id NOT IN (SELECT status_id FROM thread_posts)
                        "#,
                    )
                    .map_err(|e| format!("Failed to prepare rolling posts prune query: {e}"))?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
                    })
                    .map_err(|e| format!("Failed to iterate rolling posts: {e}"))?;
                for row in rows.flatten() {
                    let (pid, ingested_at, bytes) = row;
                    items.push(RollingPruneItem {
                        key: format!("p:{pid}"),
                        cached_at_unix: ingested_at,
                        byte_len: bytes.max(0) as u64,
                    });
                    kinds.push(PruneEntryKind::StandalonePost(pid));
                }
            }

            {
                let mut stmt = tx
                    .prepare(
                        r#"
                        SELECT media_id, updated_at_unix, thumb_bytes + orig_bytes, thumb_rel_path, orig_rel_path
                        FROM media_assets
                        WHERE pinned = 0
                          AND (status_id = 0 OR status_id NOT IN (SELECT status_id FROM posts))
                        "#,
                    )
                    .map_err(|e| format!("Failed to prepare orphan rolling media query: {e}"))?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, Option<String>>(3)?,
                            r.get::<_, Option<String>>(4)?,
                        ))
                    })
                    .map_err(|e| format!("Failed to iterate orphan rolling media: {e}"))?;
                for row in rows.flatten() {
                    let (mid, updated_at, bytes, trel, orel) = row;
                    items.push(RollingPruneItem {
                        key: format!("m:{mid}"),
                        cached_at_unix: updated_at,
                        byte_len: bytes.max(0) as u64,
                    });
                    kinds.push(PruneEntryKind::OrphanMedia {
                        media_id: mid,
                        thumb_rel: trel,
                        orig_rel: orel,
                    });
                }
            }

            // 3. Plan age-cutoff + oldest-first byte-budget evictions via shared scry-runtime planner
            let evicted_indices =
                plan_rolling_evictions(&items, max_age_days, max_size_bytes, now_unix);
            for idx in evicted_indices {
                let Some(kind) = kinds.get(idx) else {
                    continue;
                };
                match kind {
                    PruneEntryKind::Thread(fid) => {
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
                    }
                    PruneEntryKind::StandalonePost(pid) => {
                        tx.execute(
                            "DELETE FROM posts WHERE status_id = ?1 AND pinned = 0",
                            params![pid],
                        )
                        .map_err(|e| format!("Failed to delete evicted post: {e}"))?;
                    }
                    PruneEntryKind::OrphanMedia {
                        media_id,
                        thumb_rel,
                        orig_rel,
                    } => {
                        if let Some(r) = thumb_rel {
                            files_to_remove.extend(tier.candidate_removal_paths(r));
                        }
                        if let Some(r) = orig_rel {
                            files_to_remove.extend(tier.candidate_removal_paths(r));
                        }
                        tx.execute("DELETE FROM media_assets WHERE media_id = ?1", params![media_id])
                            .map_err(|e| format!("Failed to delete evicted media: {e}"))?;
                    }
                }
            }

            // 4. Clean up unpinned media_assets orphaned by evicted threads/posts or expired by age
            {
                let cut = cutoff_unix.unwrap_or(i64::MIN);
                let mut m_stmt = tx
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
                    .map_err(|e| format!("Failed to prepare budget media cleanup: {e}"))?;
                let evicted_media: Vec<(String, Option<String>, Option<String>)> = m_stmt
                    .query_map(params![cut], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(|e| format!("Failed to iterate budget media cleanup: {e}"))?
                    .filter_map(Result::ok)
                    .collect();
                drop(m_stmt);
                for (mid, trel, orel) in evicted_media {
                    if let Some(r) = trel {
                        files_to_remove.extend(tier.candidate_removal_paths(&r));
                    }
                    if let Some(r) = orel {
                        files_to_remove.extend(tier.candidate_removal_paths(&r));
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

    /// Queries permanently archived (`pinned != 0`) X threads from SQLite, ordered newest-first.
    pub fn list_archived_threads(
        &self,
        query: Option<&str>,
        full_media_only: bool,
        limit: usize,
        offset: usize,
    ) -> Vec<AgentArchiveEntry> {
        if limit == 0 {
            return Vec::new();
        }
        let needle = query
            .map(|q| q.trim().to_ascii_lowercase())
            .filter(|q| !q.is_empty());

        let mut seen_ids: HashSet<u64> = HashSet::new();
        let mut entries: Vec<(i64, u64, AgentArchiveEntry)> = Vec::new();

        for tier in [&self.pinned].into_iter().chain(self.legacy_root.iter()) {
            let Ok(Some(conn)) = tier.open_if_exists() else {
                continue;
            };
            let Ok(mut stmt) = conn.prepare(
                r#"
                SELECT focal_status_id, ingested_at_unix, full_media_archived, archive_rel_dir, thread_json
                FROM threads
                WHERE pinned != 0
                ORDER BY ingested_at_unix DESC, focal_status_id DESC
                "#,
            ) else {
                continue;
            };
            let rows: Vec<(i64, i64, i64, Option<String>, String)> = stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                    ))
                })
                .ok()
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .collect();

            for (fid_i64, ingested_at, full_media_int, archive_rel_dir, thread_json) in rows {
                let Ok(focal_id) = u64::try_from(fid_i64) else {
                    continue;
                };
                if !seen_ids.insert(focal_id) {
                    continue;
                }
                let is_full_media = full_media_int != 0;
                if full_media_only && !is_full_media {
                    continue;
                }
                let Ok(thread) = serde_json::from_str::<ConversationThreadData>(&thread_json)
                else {
                    continue;
                };
                let rep_post = thread
                    .focal_post
                    .as_ref()
                    .or_else(|| thread.ancestors.first());
                let handle = rep_post
                    .map(|p| p.author.handle.trim())
                    .filter(|h| !h.is_empty());
                let author_hint = handle.map(str::to_string);
                let route = XRoute::ConversationThread {
                    status_id: focal_id,
                    author_hint: author_hint.clone(),
                };
                let url = route.canonical_url();
                let title = rep_post
                    .map(|p| summarize_first_line(&p.text, 120))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| route.default_title());
                let timestamp_unix = rep_post
                    .map(|p| p.created_at_unix)
                    .filter(|&ts| ts > 0)
                    .unwrap_or(ingested_at);

                if let Some(ref q) = needle {
                    let id_str = focal_id.to_string();
                    let matches_meta = id_str.contains(q.as_str())
                        || title.to_ascii_lowercase().contains(q.as_str())
                        || url.to_ascii_lowercase().contains(q.as_str())
                        || handle.is_some_and(|h| h.to_ascii_lowercase().contains(q.as_str()));
                    let matches_post = thread
                        .focal_post
                        .as_ref()
                        .is_some_and(|p| post_matches_needle(p, q))
                        || thread.ancestors.iter().any(|p| post_matches_needle(p, q))
                        || thread
                            .replies
                            .iter()
                            .any(|(p, _)| post_matches_needle(p, q));
                    if !matches_meta && !matches_post {
                        continue;
                    }
                }

                let folder_path = archive_rel_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|rel| tier.root_dir.join(rel))
                    .filter(|p| p.is_dir())
                    .or_else(|| self.pinned_thread_archive_dir(focal_id));

                let entry = AgentArchiveEntry {
                    plugin_id: crate::core::X_PLUGIN_ID.to_string(),
                    site: "x.com".to_string(),
                    container: handle
                        .map(|h| format!("@{h}"))
                        .unwrap_or_else(|| "x".to_string()),
                    thread_id: focal_id.to_string(),
                    url,
                    title,
                    author: handle.map(|h| format!("@{h}")),
                    timestamp_unix,
                    replies_count: thread.replies.len() as u64,
                    is_full_media_archived: is_full_media,
                    folder_path,
                    thumbnail_path: None,
                };
                entries.push((timestamp_unix, focal_id, entry));
            }
        }

        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        entries
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(_, _, entry)| entry)
            .collect()
    }

    /// Searches permanently archived (`pinned != 0`) X threads and posts in SQLite.
    pub fn search_archived_threads(&self, query: &str, limit: usize) -> Vec<AgentSearchHit> {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() || limit == 0 {
            return Vec::new();
        }

        let mut seen_thread_ids: HashSet<u64> = HashSet::new();
        let mut seen_status_ids: HashSet<u64> = HashSet::new();
        let mut hits: Vec<(i64, u64, AgentSearchHit)> = Vec::new();

        for tier in [&self.pinned].into_iter().chain(self.legacy_root.iter()) {
            let Ok(Some(conn)) = tier.open_if_exists() else {
                continue;
            };
            if let Ok(mut stmt) = conn.prepare(
                r#"
                SELECT focal_status_id, ingested_at_unix, full_media_archived, thread_json
                FROM threads
                WHERE pinned != 0
                ORDER BY ingested_at_unix DESC, focal_status_id DESC
                "#,
            ) {
                let rows: Vec<(i64, i64, i64, String)> = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .ok()
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .collect();

                for (fid_i64, ingested_at, full_media_int, thread_json) in rows {
                    let Ok(focal_id) = u64::try_from(fid_i64) else {
                        continue;
                    };
                    if !seen_thread_ids.insert(focal_id) {
                        continue;
                    }
                    let Ok(thread) = serde_json::from_str::<ConversationThreadData>(&thread_json)
                    else {
                        continue;
                    };

                    if let Some(ref fp) = thread.focal_post {
                        seen_status_ids.insert(fp.status_id);
                    }
                    for anc in &thread.ancestors {
                        seen_status_ids.insert(anc.status_id);
                    }
                    for (rep, _) in &thread.replies {
                        seen_status_ids.insert(rep.status_id);
                    }

                    let matched_post = thread
                        .focal_post
                        .as_ref()
                        .filter(|p| post_matches_needle(p, &needle))
                        .or_else(|| {
                            thread
                                .replies
                                .iter()
                                .map(|(p, _)| p)
                                .find(|p| post_matches_needle(p, &needle))
                        })
                        .or_else(|| {
                            thread
                                .ancestors
                                .iter()
                                .find(|p| post_matches_needle(p, &needle))
                        });

                    let id_matches = focal_id.to_string().contains(needle.as_str());
                    let Some(snippet_post) = matched_post.or_else(|| {
                        if id_matches {
                            thread
                                .focal_post
                                .as_ref()
                                .or_else(|| thread.ancestors.first())
                        } else {
                            None
                        }
                    }) else {
                        continue;
                    };

                    let rep_post = thread
                        .focal_post
                        .as_ref()
                        .or_else(|| thread.ancestors.first());
                    let handle = rep_post
                        .map(|p| p.author.handle.trim())
                        .filter(|h| !h.is_empty());
                    let route = XRoute::ConversationThread {
                        status_id: focal_id,
                        author_hint: handle.map(str::to_string),
                    };
                    let title = rep_post
                        .map(|p| summarize_first_line(&p.text, 120))
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| route.default_title());
                    let timestamp_unix = if snippet_post.created_at_unix > 0 {
                        snippet_post.created_at_unix
                    } else {
                        ingested_at
                    };
                    let author = {
                        let h = snippet_post.author.handle.trim();
                        if !h.is_empty() {
                            Some(format!("@{h}"))
                        } else {
                            handle.map(|fh| format!("@{fh}"))
                        }
                    };

                    hits.push((
                        timestamp_unix,
                        focal_id,
                        AgentSearchHit {
                            plugin_id: crate::core::X_PLUGIN_ID.to_string(),
                            source: "archive".to_string(),
                            url: route.canonical_url(),
                            title,
                            snippet: summarize_snippet(&snippet_post.text, 240),
                            author,
                            timestamp_unix,
                            replies_count: Some(thread.replies.len() as u64),
                            is_archived: true,
                            is_full_media_archived: full_media_int != 0,
                        },
                    ));
                }
            }

            if let Ok(mut stmt) = conn.prepare(
                r#"
                SELECT status_id, ingested_at_unix, post_json
                FROM posts
                WHERE pinned != 0
                ORDER BY created_at_unix DESC, status_id DESC
                "#,
            ) {
                let rows: Vec<(i64, i64, String)> = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .ok()
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .collect();

                for (sid_i64, ingested_at, post_json) in rows {
                    let Ok(status_id) = u64::try_from(sid_i64) else {
                        continue;
                    };
                    if !seen_status_ids.insert(status_id) {
                        continue;
                    }
                    let Ok(post) = serde_json::from_str::<XPost>(&post_json) else {
                        continue;
                    };
                    if !post_matches_needle(&post, &needle)
                        && !status_id.to_string().contains(needle.as_str())
                    {
                        continue;
                    }
                    let handle = (!post.author.handle.trim().is_empty())
                        .then(|| post.author.handle.trim().to_string());
                    let route = XRoute::ConversationThread {
                        status_id,
                        author_hint: handle.clone(),
                    };
                    let title = {
                        let first = summarize_first_line(&post.text, 120);
                        if first.is_empty() {
                            route.default_title()
                        } else {
                            first
                        }
                    };
                    let timestamp_unix = if post.created_at_unix > 0 {
                        post.created_at_unix
                    } else {
                        ingested_at
                    };
                    hits.push((
                        timestamp_unix,
                        status_id,
                        AgentSearchHit {
                            plugin_id: crate::core::X_PLUGIN_ID.to_string(),
                            source: "archive".to_string(),
                            url: route.canonical_url(),
                            title,
                            snippet: summarize_snippet(&post.text, 240),
                            author: handle.map(|h| format!("@{h}")),
                            timestamp_unix,
                            replies_count: Some(post.reply_count),
                            is_archived: true,
                            is_full_media_archived: false,
                        },
                    ));
                }
            }
        }

        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        hits.into_iter()
            .take(limit)
            .map(|(_, _, hit)| hit)
            .collect()
    }
}

fn post_matches_needle(post: &XPost, needle_lower: &str) -> bool {
    post.text.to_ascii_lowercase().contains(needle_lower)
        || post.author.handle.to_ascii_lowercase().contains(needle_lower)
        || post.author.name.to_ascii_lowercase().contains(needle_lower)
        || post
            .quoted_post
            .as_deref()
            .is_some_and(|qp| post_matches_needle(qp, needle_lower))
}

fn summarize_first_line(text: &str, max_chars: usize) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    truncate_chars(first, max_chars)
}

fn summarize_snippet(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, max_chars)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in text.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}
