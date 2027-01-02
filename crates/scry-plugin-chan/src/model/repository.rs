//! Privacy-scoped imageboard data and ingestion authority (`ChanRepository`).
//!
//! Consolidates `ChanSite` / `ExternalArchive` HTTP transport (`ChanClient`), local disk & SQLite
//! persistence (`ArchiveStore`), `SharedCookieStore`, ephemeral `PrivateTab` media bytes, and
//! shared public cross-thread / `(You)` caches behind:
//! - [`ChanRepository::scoped`]: returns a clonable [`ScopedChanRepo`] where `ArchiveStore` disk
//!   reads/writes, SQLite `(You)` queries, and shared public caches are structurally unrepresentable
//!   when `is_private == true`.
//! - [`ChanRepository::maintenance`]: returns a [`MaintenanceRepo`] driving CLI `download`,
//!   `screenshot` data prep, `rescan`, `rebuild-db`, and archive maintenance.
//! - [`ChanRepository::peek_media`]: zero-syscall in-memory [`MediaKey`] lookup for GUI views and
//!   offscreen `PostScreenshot` rasterizers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use scry_core::MediaKey;
use scry_plugin_sdk::{
    ClipboardPayload, ExternalMediaPlayer, SharedCookieStore, open_ephemeral_media_player_with,
};

use crate::model::api::catalog::{CatalogExt, CatalogResponse, CatalogThread};
use crate::model::api::client::{ChanClient, EphemeralMediaBytes, TransportOutcome};
use crate::model::api::endpoint::{BoardSpec, ChanDialect, SiteId, SiteRegistry};
use crate::model::api::index::IndexPage;
use crate::model::api::post::{MediaRef, Post, Thread, decode_archive_subpost_key};
use crate::model::api::posting::{
    CaptchaChallenge, DeletePostRequest, PassAuthOutcome, PostSubmissionOutcome,
    PostSubmissionRequest,
};
use crate::model::api::{
    ApiError, BoardsResponse, ChanSite, ChanTaskError, ExternalArchiveProvider, RateLimitConfig,
    RateLimitOrigin, RequestPriority, parse_site_catalog, parse_site_index_page,
};
use crate::model::archive_store::ArchiveStore;
use crate::model::db::{ArchivedThreadRecord, ScanReport};
use crate::model::session::{MergedPostItem, TabSession};
use crate::model::settings::AppSettings;
use crate::model::tab::{ChanRoute, ChildThreadInfo, TabId, TabKind};

/// Delivery phase of a two-phase off-thread tab ingestion pipeline (`CachedDisk` -> `RemoteSynced`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestionPhase {
    CachedDisk { needs_remote_catchup: bool },
    RemoteSynced,
    DirectSeed,
}

impl IngestionPhase {
    pub const fn needs_remote_catchup(self) -> bool {
        matches!(
            self,
            Self::CachedDisk {
                needs_remote_catchup: true
            }
        )
    }

    pub const fn is_cached_disk(self) -> bool {
        matches!(self, Self::CachedDisk { .. })
    }
}

#[derive(Debug, Clone)]
pub struct PreparedThreadData {
    pub thread: Thread,
    pub board_you_posts: Option<HashMap<u64, String>>,
    pub is_permanently_archived: bool,
    pub is_fully_archived: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FullMediaArchiveOutcome {
    pub downloaded_count: usize,
    pub already_present_count: usize,
    pub failed_count: usize,
    pub is_fully_archived: bool,
}

#[derive(Debug, Clone)]
pub struct PreparedThreadError {
    pub error: ChanTaskError,
    pub fallback_cached: Option<Box<PreparedThreadData>>,
}

#[derive(Debug, Clone)]
pub struct PreparedBoardData {
    pub page: IndexPage,
    pub board_you_posts: Option<HashMap<u64, String>>,
    pub refreshed_at_unix: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct PreparedCatalogData {
    pub threads: Vec<CatalogThread>,
    pub board_you_posts: Option<HashMap<u64, String>>,
    pub refreshed_at_unix: Option<i64>,
}

/// Returns whether a cached Board Index or Catalog page should trigger a background remote catch-up
/// fetch given its disk `mtime` (`refreshed_at_unix`), the user's configured `stale_after_mins`
/// (`0` = Off / manual refresh only), and `now_unix`.
pub fn is_cached_page_stale(
    refreshed_at_unix: Option<i64>,
    stale_after_mins: u32,
    now_unix: i64,
) -> bool {
    if stale_after_mins == 0 {
        return false;
    }
    match refreshed_at_unix {
        None => true,
        Some(ts) => scry_plugin_sdk::is_cache_stale(ts, stale_after_mins, now_unix),
    }
}

#[derive(Debug, Clone)]
pub struct PreparedMergedData {
    pub posts: Vec<MergedPostItem>,
    pub public_threads: Vec<(SiteId, String, u64, Arc<Thread>)>,
    pub per_site_board_you_posts: Option<HashMap<(SiteId, String), HashMap<u64, String>>>,
}

/// Dialect-unified CAPTCHA challenge fetch result returned by [`ScopedChanRepo::fetch_captcha_prompt`].
#[derive(Debug, Clone)]
pub enum FetchedCaptchaPrompt {
    FourChan(Result<CaptchaChallenge, String>),
    LynxChan(Result<crate::model::api::ImageTextCaptcha, crate::model::api::PostWriteError>),
    Unsupported(String),
}

#[derive(Debug, Clone)]
pub enum CrossQuoteFetchOutcome {
    Resolved {
        thread_no: u64,
        thread: Thread,
        board_you_posts: HashMap<u64, String>,
    },
    CloudflareChallenge {
        thread_no: Option<u64>,
        domain: String,
        url: String,
    },
    NotFound,
}

#[derive(Debug, Default)]
struct PublicRepoCaches {
    cross_threads: HashMap<(SiteId, String, u64), Arc<Thread>>,
    post_to_thread: HashMap<(SiteId, String, u64), u64>,
    negative_cross_posts: HashSet<(SiteId, String, u64)>,
    board_you_posts: HashMap<(SiteId, String), Arc<HashMap<u64, String>>>,
    boards_by_site: HashMap<SiteId, Vec<crate::model::api::Board>>,
}

impl PublicRepoCaches {
    fn index_thread(
        &mut self,
        site_id: &SiteId,
        board_code: &str,
        thread_no: u64,
        thread: &Arc<Thread>,
    ) {
        let clean = ArchiveStore::clean_board(board_code);
        if clean.is_empty() || thread_no == 0 {
            return;
        }
        for p in &thread.posts {
            if p.no > 0 {
                self.post_to_thread
                    .insert((site_id.clone(), clean.clone(), p.no), thread_no);
            }
        }
        self.cross_threads
            .insert((site_id.clone(), clean, thread_no), Arc::clone(thread));
    }

    fn evict_thread(&mut self, site_id: &SiteId, board_code: &str, thread_no: u64) {
        let clean = ArchiveStore::clean_board(board_code);
        self.cross_threads
            .remove(&(site_id.clone(), clean.clone(), thread_no));
        self.post_to_thread
            .retain(|(s, b, _), &mut t| !(s == site_id && b == &clean && t == thread_no));
    }
}

#[derive(Debug, Clone)]
enum RepoStorageScope {
    Public {
        archive: ArchiveStore,
        caches: Arc<RwLock<PublicRepoCaches>>,
    },
    Private,
}

impl RepoStorageScope {
    fn ingest_loaded_thread(
        &self,
        clean_board: &str,
        thread_no: u64,
        thread: &Thread,
        load_you_posts: bool,
    ) -> (Option<Arc<Thread>>, Option<HashMap<u64, String>>) {
        match self {
            RepoStorageScope::Public { archive, .. } => {
                let sid = archive.site_id().clone();
                self.ingest_loaded_thread_for_site(
                    &sid,
                    clean_board,
                    thread_no,
                    thread,
                    load_you_posts,
                )
            }
            RepoStorageScope::Private => {
                thread.warm_index();
                (None, None)
            }
        }
    }

    fn ingest_loaded_thread_for_site(
        &self,
        site_id: &SiteId,
        clean_board: &str,
        thread_no: u64,
        thread: &Thread,
        load_you_posts: bool,
    ) -> (Option<Arc<Thread>>, Option<HashMap<u64, String>>) {
        thread.warm_index();
        match self {
            RepoStorageScope::Public { archive, caches } => {
                let site_archive = archive.with_site_id(site_id);
                site_archive.warm_thread_media_cache(clean_board, thread_no, thread);
                let arc_t = Arc::new(thread.clone());
                let you = load_you_posts.then(|| {
                    let mut bm = site_archive.get_user_posts_for_board(clean_board);
                    bm.extend(site_archive.get_user_posts_for_thread(clean_board, thread_no));
                    bm
                });
                let mut guard = caches.write().unwrap_or_else(|e| e.into_inner());
                guard.index_thread(site_id, clean_board, thread_no, &arc_t);
                if let Some(ref bm) = you
                    && !clean_board.is_empty()
                {
                    guard
                        .board_you_posts
                        .entry((site_id.clone(), clean_board.to_string()))
                        .or_insert_with(|| Arc::new(bm.clone()));
                }
                (Some(arc_t), you)
            }
            RepoStorageScope::Private => (None, None),
        }
    }

    fn load_multi_site_board_you_posts(
        &self,
        targets: &[(SiteId, String, u64)],
    ) -> Option<HashMap<(SiteId, String), HashMap<u64, String>>> {
        match self {
            RepoStorageScope::Public { archive, caches } => {
                let mut by_site_board: HashMap<(SiteId, String), HashMap<u64, String>> =
                    HashMap::new();
                for (sid, clean_b, thread_no) in targets {
                    if clean_b.is_empty() {
                        continue;
                    }
                    let site_store = archive.with_site_id(sid);
                    let entry = by_site_board
                        .entry((sid.clone(), clean_b.clone()))
                        .or_insert_with(|| site_store.get_user_posts_for_board(clean_b));
                    entry.extend(site_store.get_user_posts_for_thread(clean_b, *thread_no));
                }
                if !by_site_board.is_empty() {
                    let mut guard = caches.write().unwrap_or_else(|e| e.into_inner());
                    for ((sid, clean_b), bm) in &by_site_board {
                        guard
                            .board_you_posts
                            .entry((sid.clone(), clean_b.clone()))
                            .or_insert_with(|| Arc::new(bm.clone()));
                    }
                }
                Some(by_site_board)
            }
            RepoStorageScope::Private => None,
        }
    }
}

/// Unified imageboard data and ingestion authority owning `ChanClient`, `ArchiveStore`,
/// `SiteRegistry`, `SharedCookieStore`, ephemeral `PrivateTab` media bytes, and shared public
/// cross-thread and `(You)` caches.
#[derive(Debug, Clone)]
pub struct ChanRepository {
    client: ChanClient,
    archive: ArchiveStore,
    sites: Arc<RwLock<SiteRegistry>>,
    public_caches: Arc<RwLock<PublicRepoCaches>>,
    media_player: Arc<RwLock<ExternalMediaPlayer>>,
    extra_flags_cache_dir: Arc<RwLock<PathBuf>>,
}

impl ChanRepository {
    pub(crate) fn new(client: ChanClient, archive: ArchiveStore) -> Self {
        let mut reg = SiteRegistry::new();
        reg.upsert_site(client.site.clone());
        Self::new_with_registry(client, archive, reg)
    }

    pub(crate) fn new_with_registry(
        client: ChanClient,
        archive: ArchiveStore,
        registry: SiteRegistry,
    ) -> Self {
        let extra_flags_cache_dir = archive.storage_dir().join("extra_flags_cache");
        Self {
            client,
            archive,
            sites: Arc::new(RwLock::new(registry)),
            public_caches: Arc::new(RwLock::new(PublicRepoCaches::default())),
            media_player: Arc::new(RwLock::new(ExternalMediaPlayer::new())),
            extra_flags_cache_dir: Arc::new(RwLock::new(extra_flags_cache_dir)),
        }
    }

    pub fn set_extra_flags_cache_dir(&self, dir: PathBuf) {
        if let Ok(mut guard) = self.extra_flags_cache_dir.write() {
            *guard = dir;
        }
    }

    pub fn set_media_player(&self, player: ExternalMediaPlayer) {
        if let Ok(mut guard) = self.media_player.write() {
            *guard = player;
        }
    }

    /// Rebuilds the underlying [`ChanClient`] HTTP clients live with `policy` (failing closed on
    /// invalid `Manual` policies) and updates the live [`scry_core::ProxyPolicy`] used by
    /// `PublicCookieless` companion/extra-flag fetches.
    pub fn set_proxy_policy(&self, policy: &scry_core::ProxyPolicy) -> Result<(), String> {
        self.client.set_proxy_policy(policy)
    }

    /// Returns a snapshot of the currently active [`scry_core::ProxyPolicy`].
    pub fn proxy_policy(&self) -> scry_core::ProxyPolicy {
        self.client.proxy_policy()
    }

    pub fn from_site(site: ChanSite, storage_dir: impl Into<PathBuf>) -> Self {
        let sid = site.id.clone();
        Self::new(
            ChanClient::new(site),
            ArchiveStore::with_site(storage_dir, sid),
        )
    }

    pub fn with_rate_limits(
        site: ChanSite,
        rate_limits: RateLimitConfig,
        storage_dir: impl Into<PathBuf>,
    ) -> Self {
        let sid = site.id.clone();
        Self::new(
            ChanClient::new_with_rate_limits(site, rate_limits),
            ArchiveStore::with_site(storage_dir, sid),
        )
    }

    pub fn with_fixtures(site: ChanSite, storage_dir: impl Into<PathBuf>) -> Self {
        let sid = site.id.clone();
        Self::new(
            ChanClient::with_fixtures(site),
            ArchiveStore::with_site(storage_dir, sid),
        )
    }

    pub fn with_fixtures_and_registry(
        site: ChanSite,
        registry: SiteRegistry,
        storage_dir: impl Into<PathBuf>,
    ) -> Self {
        let sid = site.id.clone();
        Self::new_with_registry(
            ChanClient::with_fixtures(site),
            ArchiveStore::with_site(storage_dir, sid),
            registry,
        )
    }

    pub async fn load_container_cached_or_remote(
        &self,
        is_private: bool,
        threads: Vec<ChildThreadInfo>,
        in_ram: HashMap<TabId, Thread>,
    ) -> (IngestionPhase, Result<PreparedMergedData, String>) {
        self.scoped(is_private)
            .load_container_cached_or_remote(threads, in_ram)
            .await
    }

    pub fn private_thread_thumbnail_key(board: &str, thread_no: u64, post: &Post) -> MediaKey {
        ChanClient::private_thread_thumbnail_key(board, thread_no, post)
    }

    pub fn private_thread_thumbnail_filename_key(
        board: &str,
        thread_no: u64,
        filename: &str,
    ) -> MediaKey {
        ChanClient::private_thread_thumbnail_filename_key(board, thread_no, filename)
    }

    /// Reads an archived/cached thread snapshot for offline full-text open-tab search.
    /// Always returns `None` for private tabs so private tabs never touch disk storage.
    pub fn cached_thread_for_search(
        &self,
        is_private: bool,
        board_code: &str,
        thread_no: u64,
    ) -> Option<Thread> {
        if is_private {
            return None;
        }
        self.archive.load_thread(board_code, thread_no)
    }

    pub fn from_settings(
        settings: &AppSettings,
        cookie_store: SharedCookieStore,
        force_fixture: bool,
    ) -> Self {
        let site = settings.default_site_config().clone();
        let sid = site.id.clone();
        let mut client = if force_fixture {
            ChanClient::with_fixtures(site)
        } else {
            ChanClient::new_with_rate_limits(site, settings.rate_limit_config())
        };
        client.set_cookie_store(cookie_store);
        settings.apply_to_client(&client, scry_core::ArchiveSettings::default());
        let archive = ArchiveStore::with_site_and_naming(
            &settings.storage_directory,
            sid,
            settings.archive_naming_config.clone(),
        )
        .with_rolling_cache_dir(settings.rolling_cache_dir.clone());
        Self::new_with_registry(client, archive, settings.site_registry.clone())
    }

    /// Resolves a [`ChanSite`] by [`SiteId`] from the registered [`SiteRegistry`].
    pub fn resolve_site(&self, site_id: &SiteId) -> ChanSite {
        if &self.client.site.id == site_id {
            return self.client.site.clone();
        }
        let guard = self.sites.read().unwrap_or_else(|e| e.into_inner());
        guard
            .get(site_id.as_str())
            .cloned()
            .unwrap_or_else(|| {
                ChanSite::builtin_preset(site_id).unwrap_or_else(|| self.client.site.clone())
            })
    }

    /// Returns the [`crate::model::draft::SiteCapabilities`] for `(site_id, board)`.
    pub fn capabilities(
        &self,
        site_id: &SiteId,
        _board: Option<&str>,
    ) -> crate::model::draft::SiteCapabilities {
        self.resolve_site(site_id).capabilities()
    }

    /// Returns a cloned [`ChanRepository`] handle bound to `site_id`, sharing transport,
    /// rate-limiter, cookie store, `ArchiveStore` caches, and `PublicRepoCaches`.
    pub fn for_site(&self, site_id: &SiteId) -> Self {
        let site = self.resolve_site(site_id);
        let eff_id = site.id.clone();
        Self {
            client: self.client.with_site(site),
            archive: self.archive.with_site_id(&eff_id),
            sites: Arc::clone(&self.sites),
            public_caches: Arc::clone(&self.public_caches),
            media_player: Arc::clone(&self.media_player),
            extra_flags_cache_dir: Arc::clone(&self.extra_flags_cache_dir),
        }
    }

    /// Builds a privacy-scoped [`scry_plugin_sdk::LightboxOriginalFetcher`] for on-demand full
    /// original image/GIF fetching inside `MediaLightbox`, keeping `.for_tab(is_private)` scoping
    /// encapsulated inside [`ChanRepository`].
    pub fn lightbox_original_fetcher(
        &self,
        site_id: &SiteId,
        is_private: bool,
        url: String,
        ext: Option<String>,
        archive_domain: Option<String>,
        expected_digest: Option<scry_plugin_sdk::ExpectedMediaDigest>,
    ) -> scry_plugin_sdk::LightboxOriginalFetcher {
        let client = self.for_site(site_id).client().for_tab(is_private);
        scry_plugin_sdk::LightboxOriginalFetcher::new(move || {
            let client = client.clone();
            let url = url.clone();
            let ext = ext.clone();
            let domain = archive_domain.clone();
            let digest = expected_digest.clone();
            async move {
                client
                    .fetch_verified_original_bytes(
                        &url,
                        ext.as_deref(),
                        domain.as_deref(),
                        digest.as_ref(),
                    )
                    .await
                    .map_err(|e| e.to_string())
            }
        })
    }

    /// Returns a privacy-scoped [`ScopedChanRepo`] handle (clonable for async tasks).
    /// When `is_private == true`, `ArchiveStore` disk reads/writes, SQLite `(You)` queries, and
    /// shared public caches are structurally unavailable.
    pub fn scoped(&self, is_private: bool) -> ScopedChanRepo {
        let storage = if is_private {
            RepoStorageScope::Private
        } else {
            RepoStorageScope::Public {
                archive: self.archive.clone(),
                caches: Arc::clone(&self.public_caches),
            }
        };
        ScopedChanRepo {
            client: self.client.for_tab(is_private),
            storage,
            sites: Arc::clone(&self.sites),
            media_player: Arc::clone(&self.media_player),
        }
    }

    /// Returns a privacy- and site-scoped [`ScopedChanRepo`] handle bound to `site_id`.
    pub fn scoped_for_site(&self, site_id: &SiteId, is_private: bool) -> ScopedChanRepo {
        self.for_site(site_id).scoped(is_private)
    }

    /// Returns a [`MaintenanceRepo`] authority for CLI `download`, `screenshot` data prep,
    /// `rescan`, `rebuild-db`, and local archive maintenance.
    pub fn maintenance(&self) -> MaintenanceRepo {
        MaintenanceRepo { repo: self.clone() }
    }

    pub fn maintenance_for_site(&self, site_id: &SiteId) -> MaintenanceRepo {
        MaintenanceRepo {
            repo: self.for_site(site_id),
        }
    }

    /// Zero-syscall in-memory [`MediaKey`] lookup consulting exclusively `EphemeralMediaBytes`
    /// when `is_private == true` and `ArchiveStore`'s validated media cache when `is_private == false`
    /// (falling back to public-ephemeral RAM media only when `auto_archive == false`).
    pub fn peek_media(&self, is_private: bool, media: &MediaRef) -> Option<MediaKey> {
        if media.is_empty() {
            return None;
        }
        if is_private {
            return self.client.for_tab(true).peek_ephemeral_media_ref(media);
        }
        let disk_hit = self.archive.peek_media_ref(media).map(MediaKey::Disk);
        disk_hit.or_else(|| self.client.for_tab(false).peek_ephemeral_media_ref(media))
    }

    pub fn site(&self) -> &ChanSite {
        &self.client.site
    }

    pub fn site_registry(&self) -> SiteRegistry {
        self.sites.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub async fn fetch_boards(&self) -> Result<BoardsResponse, ApiError> {
        let resp = self.client.fetch_boards(Some(&self.archive)).await?;
        self.public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .boards_by_site
            .insert(self.client.site.id.clone(), resp.boards.clone());
        Ok(resp)
    }

    /// Zero-syscall check for whether `board_code` has `[math]`/`[eqn]` TeX tags enabled
    /// (`Board.math_tags == Some(1)`), falling back to `"sci"` when `boards.json` metadata is not
    /// yet cached in memory (or for private tabs).
    pub fn board_has_math_tags(&self, is_private: bool, board_code: &str) -> bool {
        self.board_has_math_tags_for_site(&self.client.site.id, is_private, board_code)
    }

    /// Site-qualified variant of [`Self::board_has_math_tags`].
    pub fn board_has_math_tags_for_site(
        &self,
        site_id: &SiteId,
        is_private: bool,
        board_code: &str,
    ) -> bool {
        if is_private {
            return crate::model::api::board_has_math_tags(board_code, &[]);
        }
        let guard = self
            .public_caches
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let boards = guard
            .boards_by_site
            .get(site_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        crate::model::api::board_has_math_tags(board_code, boards)
    }

    pub fn clean_board(board: &str) -> String {
        ArchiveStore::clean_board(board)
    }

    pub fn resolve_thread_dir(&self, board: &str, op_time: u64, thread_no: u64) -> PathBuf {
        self.archive.resolve_thread_dir(board, op_time, thread_no)
    }

    pub fn extra_flags_cache_dir(&self) -> PathBuf {
        self.extra_flags_cache_dir
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| self.archive.storage_dir().join("extra_flags_cache"))
    }

    pub fn record_validated_media_key(&self, key: &MediaKey) {
        if let MediaKey::Disk(path) = key {
            self.archive.record_validated_media_path(path);
        }
    }

    pub fn is_fixture(&self) -> bool {
        self.client.is_fixture()
    }

    pub fn cookie_store(&self) -> &SharedCookieStore {
        self.client.cookie_store()
    }

    pub fn set_cookie_store(&mut self, cookie_store: SharedCookieStore) {
        self.client.set_cookie_store(cookie_store);
    }

    pub async fn send_conditional_get_with_origin(
        &self,
        origin: &RateLimitOrigin,
        url: &str,
        if_modified_since: Option<&str>,
        priority: RequestPriority,
    ) -> TransportOutcome {
        self.client
            .send_conditional_get_with_origin(
                origin,
                url,
                if_modified_since.map(str::to_string),
                priority,
            )
            .await
    }

    pub fn default_user_agent(&self) -> String {
        self.client.default_user_agent()
    }

    pub fn set_default_user_agent(&self, ua: impl Into<String>) {
        self.client.set_default_user_agent(ua);
    }

    pub fn use_account_cookies_in_private_tabs(&self) -> bool {
        self.client.use_account_cookies_in_private_tabs()
    }

    pub fn set_use_account_cookies_in_private_tabs(&self, enabled: bool) {
        self.client.set_use_account_cookies_in_private_tabs(enabled);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.client.is_sandboxed()
    }

    pub fn set_is_sandboxed(&self, sandboxed: bool) {
        self.client.set_is_sandboxed(sandboxed);
    }

    pub fn archive_settings(&self) -> scry_core::ArchiveSettings {
        self.client.archive_settings()
    }

    pub fn set_archive_settings(&self, settings: scry_core::ArchiveSettings) {
        self.client.set_archive_settings(settings);
    }

    pub fn archive_store(&self) -> &ArchiveStore {
        &self.archive
    }

    pub(crate) fn client(&self) -> &ChanClient {
        &self.client
    }

    pub fn external_archives(&self) -> Vec<ExternalArchiveProvider> {
        self.client.external_archives()
    }

    pub fn set_external_archives(&self, archives: Vec<ExternalArchiveProvider>) {
        self.client.set_external_archives(archives);
    }

    pub fn rate_limiter(&self) -> &scry_plugin_sdk::EndpointRateLimiter {
        self.client.rate_limiter()
    }

    pub fn rate_limit_config(&self) -> RateLimitConfig {
        self.client.rate_limit_config()
    }

    pub fn apply_rate_limits(&self, config: RateLimitConfig) {
        self.client.apply_rate_limits(config);
    }

    pub fn bind_private_bytes(&mut self, bytes: EphemeralMediaBytes) {
        self.client.bind_private_bytes(bytes);
    }

    pub fn private_bytes(&self) -> &EphemeralMediaBytes {
        self.client.private_bytes()
    }

    pub fn has_valid_private_media(&self, key: &MediaKey) -> bool {
        self.client.has_valid_private_media(key)
    }

    pub fn has_active_media_downloads(&self) -> bool {
        self.client.has_active_media_downloads()
    }

    pub fn media_notify(&self) -> Arc<tokio::sync::Notify> {
        self.client.media_notify()
    }

    pub fn take_media_updated(&self) -> bool {
        self.archive.invalidate_negative_caches();
        self.client.take_media_updated()
    }

    pub fn rebind_storage_directory(&mut self, storage_dir: impl Into<PathBuf>) {
        self.rebind_storage_and_rolling_cache(storage_dir, None);
    }

    pub fn rebind_storage_and_rolling_cache(
        &mut self,
        storage_dir: impl Into<PathBuf>,
        rolling_cache_dir: Option<PathBuf>,
    ) {
        let dir = storage_dir.into();
        let norm_rolling = rolling_cache_dir.filter(|p| !p.as_os_str().is_empty());
        let expected_rolling = norm_rolling
            .clone()
            .unwrap_or_else(|| dir.join("rolling_cache"));
        if self.archive.storage_dir() != dir || self.archive.rolling_cache_root() != expected_rolling {
            let naming = self.archive.naming_config();
            self.archive =
                ArchiveStore::with_site_and_naming(dir, self.client.site.id.clone(), naming)
                    .with_rolling_cache_dir(norm_rolling);
        }
    }

    pub fn archive_naming_config(&self) -> crate::model::archive_store::ArchiveNamingConfig {
        self.archive.naming_config()
    }

    pub fn set_archive_naming_config(
        &self,
        naming: crate::model::archive_store::ArchiveNamingConfig,
    ) {
        self.archive.set_naming_config(naming);
    }

    pub fn rebuild_transport(
        &mut self,
        settings: &AppSettings,
        cookie_store: SharedCookieStore,
        force_fixture: bool,
        external_archives: Vec<ExternalArchiveProvider>,
        global_archive: scry_core::ArchiveSettings,
    ) {
        let prev_private = self.client.private_bytes().clone();
        let site = settings.default_site_config().clone();
        let sid = site.id.clone();
        let mut next = if force_fixture {
            ChanClient::with_fixtures(site)
        } else {
            ChanClient::new_with_rate_limits(site, settings.rate_limit_config())
        };
        next.share_session_state_from(&self.client);
        next.set_cookie_store(cookie_store);
        settings.apply_to_client(&next, global_archive);
        next.set_external_archives(external_archives);
        next.bind_private_bytes(prev_private);
        self.client = next;
        self.archive = self.archive.with_site_id(&sid);
        if let Ok(mut guard) = self.sites.write() {
            *guard = settings.site_registry.clone();
        }
    }

    pub fn has_public_cross_thread(&self, board_code: &str, thread_no: u64) -> bool {
        self.has_public_cross_thread_for_site(&self.client.site.id, board_code, thread_no)
    }

    pub fn has_public_cross_thread_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        thread_no: u64,
    ) -> bool {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_caches
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .cross_threads
            .contains_key(&(site_id.clone(), clean, thread_no))
    }

    pub fn get_public_cross_thread(&self, board_code: &str, thread_no: u64) -> Option<Arc<Thread>> {
        self.get_public_cross_thread_for_site(&self.client.site.id, board_code, thread_no)
    }

    pub fn get_public_cross_thread_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        thread_no: u64,
    ) -> Option<Arc<Thread>> {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_caches
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .cross_threads
            .get(&(site_id.clone(), clean, thread_no))
            .cloned()
    }

    pub fn index_public_thread(&self, board_code: &str, thread_no: u64, thread: &Arc<Thread>) {
        self.index_public_thread_for_site(&self.client.site.id, board_code, thread_no, thread);
    }

    pub fn index_public_thread_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        thread_no: u64,
        thread: &Arc<Thread>,
    ) {
        self.public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .index_thread(site_id, board_code, thread_no, thread);
    }

    pub fn lookup_public_post_thread_no(&self, board_code: &str, raw_post_no: u64) -> Option<u64> {
        self.lookup_public_post_thread_no_for_site(&self.client.site.id, board_code, raw_post_no)
    }

    pub fn lookup_public_post_thread_no_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        raw_post_no: u64,
    ) -> Option<u64> {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_caches
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .post_to_thread
            .get(&(site_id.clone(), clean, raw_post_no))
            .copied()
    }

    pub fn record_public_post_to_thread(
        &self,
        board_code: &str,
        raw_post_no: u64,
        thread_no: u64,
    ) {
        self.record_public_post_to_thread_for_site(
            &self.client.site.id,
            board_code,
            raw_post_no,
            thread_no,
        );
    }

    pub fn record_public_post_to_thread_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        raw_post_no: u64,
        thread_no: u64,
    ) {
        let clean = ArchiveStore::clean_board(board_code);
        if !clean.is_empty() && raw_post_no > 0 && thread_no > 0 {
            self.public_caches
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .post_to_thread
                .insert((site_id.clone(), clean, raw_post_no), thread_no);
        }
    }

    pub fn is_public_negative_cross_post(&self, board_code: &str, raw_post_no: u64) -> bool {
        self.is_public_negative_cross_post_for_site(&self.client.site.id, board_code, raw_post_no)
    }

    pub fn is_public_negative_cross_post_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        raw_post_no: u64,
    ) -> bool {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_caches
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .negative_cross_posts
            .contains(&(site_id.clone(), clean, raw_post_no))
    }

    pub fn insert_public_negative_cross_post(&self, board_code: &str, raw_post_no: u64) {
        self.insert_public_negative_cross_post_for_site(
            &self.client.site.id,
            board_code,
            raw_post_no,
        );
    }

    pub fn insert_public_negative_cross_post_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        raw_post_no: u64,
    ) {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .negative_cross_posts
            .insert((site_id.clone(), clean, raw_post_no));
    }

    pub fn remove_public_negative_cross_post(&self, board_code: &str, raw_post_no: u64) {
        self.remove_public_negative_cross_post_for_site(
            &self.client.site.id,
            board_code,
            raw_post_no,
        );
    }

    pub fn remove_public_negative_cross_post_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        raw_post_no: u64,
    ) {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .negative_cross_posts
            .remove(&(site_id.clone(), clean, raw_post_no));
    }

    pub fn get_public_board_you_posts(&self, board_code: &str) -> Option<HashMap<u64, String>> {
        self.get_public_board_you_posts_for_site(&self.client.site.id, board_code)
    }

    pub fn get_public_board_you_posts_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
    ) -> Option<HashMap<u64, String>> {
        self.get_public_board_you_posts_arc_for_site(site_id, board_code)
            .map(|arc| (*arc).clone())
    }

    pub fn get_public_board_you_posts_arc(
        &self,
        board_code: &str,
    ) -> Option<Arc<HashMap<u64, String>>> {
        self.get_public_board_you_posts_arc_for_site(&self.client.site.id, board_code)
    }

    pub fn get_public_board_you_posts_arc_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
    ) -> Option<Arc<HashMap<u64, String>>> {
        let clean = ArchiveStore::clean_board(board_code);
        self.public_caches
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .board_you_posts
            .get(&(site_id.clone(), clean))
            .cloned()
    }

    pub fn set_public_board_you_posts(
        &self,
        board_code: &str,
        map: HashMap<u64, String>,
    ) -> Option<Arc<HashMap<u64, String>>> {
        self.set_public_board_you_posts_for_site(&self.client.site.id, board_code, map)
    }

    pub fn set_public_board_you_posts_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        map: HashMap<u64, String>,
    ) -> Option<Arc<HashMap<u64, String>>> {
        let clean = ArchiveStore::clean_board(board_code);
        if clean.is_empty() {
            return None;
        }
        let arc_map = Arc::new(map);
        self.public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .board_you_posts
            .insert((site_id.clone(), clean), Arc::clone(&arc_map));
        Some(arc_map)
    }

    pub fn set_public_board_you_posts_arc(
        &self,
        board_code: &str,
        arc_map: Arc<HashMap<u64, String>>,
    ) {
        self.set_public_board_you_posts_arc_for_site(&self.client.site.id, board_code, arc_map);
    }

    pub fn set_public_board_you_posts_arc_for_site(
        &self,
        site_id: &SiteId,
        board_code: &str,
        arc_map: Arc<HashMap<u64, String>>,
    ) {
        let clean = ArchiveStore::clean_board(board_code);
        if !clean.is_empty() {
            self.public_caches
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .board_you_posts
                .insert((site_id.clone(), clean), arc_map);
        }
    }

    pub fn evict_public_thread(&self, board_code: &str, thread_no: u64) {
        self.evict_public_thread_for_site(&self.client.site.id, board_code, thread_no);
    }

    pub fn evict_public_thread_for_site(&self, site_id: &SiteId, board_code: &str, thread_no: u64) {
        self.public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .evict_thread(site_id, board_code, thread_no);
    }

    pub fn mark_public_cross_archive_media_unavailable(
        &self,
        post_no: u64,
    ) -> Vec<(String, u64, Arc<Thread>)> {
        let matches_key =
            |p: &Post| p.stream_key() == post_no || (p.subnum == 0 && p.no == post_no);
        let is_archive_backed = |ext_src: Option<&String>, p: &Post| {
            ext_src.is_some() || p.archive_media_url.is_some() || p.archive_thumb_url.is_some()
        };
        let mut updated = Vec::new();
        let mut guard = self
            .public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner());
        for ((_site, board, t_no), th_arc) in &mut guard.cross_threads {
            if th_arc.posts.iter().any(|p| {
                matches_key(p) && is_archive_backed(th_arc.external_archive_source.as_ref(), p)
            }) {
                let th_mut = Arc::make_mut(th_arc);
                let ext_src = th_mut.external_archive_source.clone();
                for p in &mut th_mut.posts {
                    if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                        p.archive_media_unavailable = true;
                    }
                }
                updated.push((board.clone(), *t_no, Arc::clone(th_arc)));
            }
        }
        updated
    }
}

/// Privacy-scoped repository handle (`Public` vs `PrivateTab`).
/// Clonable and `'static` so background tasks capture a single capability-scoped handle rather
/// than paired `(ChanClient, Option<ArchiveStore>)` arguments.
#[derive(Debug, Clone)]
pub struct ScopedChanRepo {
    client: ChanClient,
    storage: RepoStorageScope,
    sites: Arc<RwLock<SiteRegistry>>,
    media_player: Arc<RwLock<ExternalMediaPlayer>>,
}

impl ScopedChanRepo {
    pub fn is_private(&self) -> bool {
        matches!(self.storage, RepoStorageScope::Private)
    }

    pub fn is_fixture(&self) -> bool {
        self.client.is_fixture()
    }

    pub fn proxy_policy(&self) -> scry_core::ProxyPolicy {
        self.client.proxy_policy()
    }

    pub fn cached_thread_for_search(&self, board_code: &str, thread_no: u64) -> Option<Thread> {
        let RepoStorageScope::Public { archive, .. } = &self.storage else {
            return None;
        };
        archive.load_thread(board_code, thread_no)
    }

    pub fn site(&self) -> &ChanSite {
        &self.client.site
    }

    pub fn site_registry(&self) -> SiteRegistry {
        self.sites.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub async fn fetch_boards(&self) -> Result<BoardsResponse, ApiError> {
        let resp = self.client.fetch_boards(self.archive_ref()).await?;
        if let RepoStorageScope::Public { caches, .. } = &self.storage {
            caches
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .boards_by_site
                .insert(self.client.site.id.clone(), resp.boards.clone());
        }
        Ok(resp)
    }

    pub fn clean_board(board: &str) -> String {
        ArchiveStore::clean_board(board)
    }

    pub fn cookie_store(&self) -> &SharedCookieStore {
        self.client.cookie_store()
    }

    pub fn set_cookie_store(&mut self, cookie_store: SharedCookieStore) {
        self.client.set_cookie_store(cookie_store);
    }

    pub async fn send_conditional_get_with_origin(
        &self,
        origin: &RateLimitOrigin,
        url: &str,
        if_modified_since: Option<&str>,
        priority: RequestPriority,
    ) -> TransportOutcome {
        self.client
            .send_conditional_get_with_origin(
                origin,
                url,
                if_modified_since.map(str::to_string),
                priority,
            )
            .await
    }

    pub fn effective_user_agent_for_url(&self, url: &str) -> String {
        self.client.effective_user_agent_for_url(url)
    }

    pub fn effective_cookie_header_for_url(&self, url: &str) -> Option<String> {
        self.client.effective_cookie_header_for_url(url)
    }

    pub fn get_private_media(&self, key: &MediaKey) -> Option<Arc<[u8]>> {
        self.client.get_private_media(key)
    }

    pub fn store_private_media(
        &self,
        key: impl Into<MediaKey>,
        bytes: impl Into<Arc<[u8]>>,
    ) {
        self.client.store_private_media(key, bytes);
    }

    pub fn has_valid_private_media(&self, key: &MediaKey) -> bool {
        self.client.has_valid_private_media(key)
    }

    fn archive_ref(&self) -> Option<&ArchiveStore> {
        match &self.storage {
            RepoStorageScope::Public { archive, .. } => Some(archive),
            RepoStorageScope::Private => None,
        }
    }

    fn media_save_archive_for_thread(&self, board: &str, thread_no: u64) -> Option<&ArchiveStore> {
        match &self.storage {
            RepoStorageScope::Public { archive, .. } => (self
                .client
                .archive_settings()
                .retention_policy
                != scry_core::RetentionPolicy::ArchivedOnly
                || archive.find_thread_dir(board, thread_no).is_some())
            .then_some(archive),
            RepoStorageScope::Private => None,
        }
    }

    /// Resolves already-downloaded thumbnail media for `(board, thread_no, post)` in this scope.
    pub fn resolve_thread_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<MediaKey> {
        self.client
            .resolve_thread_thumbnail(self.archive_ref(), board, thread_no, post)
    }

    /// Resolves already-downloaded original media for `(board, thread_no, post)` in this scope.
    pub fn resolve_thread_media(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<MediaKey> {
        self.client
            .resolve_thread_media(self.archive_ref(), board, thread_no, post)
    }

    pub fn is_valid_media(&self, key: &MediaKey) -> bool {
        self.client.is_valid_media(self.archive_ref(), key)
    }

    pub fn download_thread_media(&self, board: &str, thread: &Thread) {
        self.client
            .download_thread_media(self.archive_ref(), board, thread);
    }

    pub async fn fetch_thread_raw(
        &self,
        board: &str,
        thread_no: u64,
    ) -> Result<Thread, ApiError> {
        self.client
            .fetch_thread(board, thread_no, self.archive_ref())
            .await
    }

    pub async fn fetch_thread_with_priority_raw(
        &self,
        board: &str,
        thread_no: u64,
        priority: RequestPriority,
    ) -> Result<Thread, ApiError> {
        self.client
            .fetch_thread_with_priority(board, thread_no, self.archive_ref(), priority)
            .await
    }

    pub async fn download_and_save_original(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        url: &str,
        filename: &str,
    ) -> Result<MediaKey, String> {
        self.client
            .download_and_save_original(
                board,
                thread_no,
                op_time,
                url,
                filename,
                self.archive_ref(),
            )
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn download_and_save_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        url: &str,
        filename: &str,
    ) -> Result<MediaKey, String> {
        self.client
            .download_and_save_thumbnail(
                board,
                thread_no,
                op_time,
                url,
                filename,
                self.archive_ref(),
            )
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn resolve_post_thread_no_checked(
        &self,
        board: &str,
        post_key: u64,
        priority: RequestPriority,
    ) -> Result<u64, ApiError> {
        self.client
            .resolve_post_thread_no(board, post_key, self.archive_ref(), priority)
            .await
    }

    /// Updates `PublicRepoCaches::board_you_posts` immediately in RAM on the UI thread without
    /// blocking on SQLite I/O; returns `(had_board_in_ram, updated_arc_map)`.
    pub fn record_user_post_in_ram(
        &self,
        board: &str,
        post_no: u64,
        password: &str,
    ) -> (bool, Option<Arc<HashMap<u64, String>>>) {
        if let RepoStorageScope::Public { archive, caches } = &self.storage {
            let clean_b = ArchiveStore::clean_board(board);
            let sid = archive.site_id().clone();
            let mut guard = caches.write().unwrap_or_else(|e| e.into_inner());
            if let Some(bm_arc) = guard.board_you_posts.get_mut(&(sid, clean_b)) {
                Arc::make_mut(bm_arc).insert(post_no, password.to_string());
                return (true, Some(Arc::clone(bm_arc)));
            }
        }
        (false, None)
    }

    /// Persists a `(You)` post mark (`Some(password)`) or removal (`None`) to `archive.db`
    /// off-thread via `tokio::task::spawn_blocking` when `Public`; structurally a no-op when `Private`.
    pub async fn persist_user_post(
        &self,
        board: String,
        thread_no: u64,
        post_no: u64,
        password: Option<String>,
    ) {
        if let RepoStorageScope::Public { archive, .. } = &self.storage {
            let archive_cloned = archive.clone();
            let _ = tokio::task::spawn_blocking(move || {
                archive_cloned.set_user_post(&board, thread_no, post_no, password.as_deref());
            })
            .await;
        }
    }

    /// Toggles a `(You)` post in RAM (`PublicRepoCaches`) immediately on the UI thread without
    /// blocking on SQLite I/O, returning `(is_now_you, had_board_in_ram, updated_arc_map)`.
    pub fn site_id(&self) -> &SiteId {
        &self.client.site.id
    }

    pub fn apply_user_post_toggle_in_ram(
        &self,
        board: &str,
        post_no: u64,
        current_is_you: bool,
        password: &str,
    ) -> (bool, bool, Option<Arc<HashMap<u64, String>>>) {
        let is_now_you = !current_is_you;
        match &self.storage {
            RepoStorageScope::Private => (is_now_you, false, None),
            RepoStorageScope::Public { archive, caches } => {
                let clean_b = ArchiveStore::clean_board(board);
                let sid = archive.site_id().clone();
                let mut guard = caches.write().unwrap_or_else(|e| e.into_inner());
                if let Some(bm_arc) = guard.board_you_posts.get_mut(&(sid, clean_b)) {
                    let bm = Arc::make_mut(bm_arc);
                    if is_now_you {
                        bm.insert(post_no, password.to_string());
                    } else {
                        bm.remove(&post_no);
                    }
                    (is_now_you, true, Some(Arc::clone(bm_arc)))
                } else {
                    (is_now_you, false, None)
                }
            }
        }
    }

    /// Persists a `(You)` post toggle off-thread via `tokio::task::spawn_blocking`.
    /// When `known_current` was `Some`, writes the new state without a preliminary `SELECT`;
    /// when `known_current` was `None` (cold tab before initial DB load), toggles atomically in
    /// `archive.db` and returns `Some((board, post_no, actual_is_you, password))` if the DB state
    /// differed from `optimistic_is_now_you`.
    pub async fn persist_or_reconcile_user_post_toggle(
        &self,
        board: String,
        thread_no: u64,
        post_no: u64,
        known_current: Option<bool>,
        optimistic_is_now_you: bool,
        password: String,
    ) -> Option<(String, u64, bool, String)> {
        let RepoStorageScope::Public { archive, caches } = &self.storage else {
            return None;
        };
        let archive_cloned = archive.clone();
        let caches_cloned = Arc::clone(caches);
        tokio::task::spawn_blocking(move || match known_current {
            Some(cur) => {
                let next = !cur;
                archive_cloned.set_user_post(&board, thread_no, post_no, next.then_some(&password));
                None
            }
            None => {
                let actual = archive_cloned.toggle_user_post(&board, thread_no, post_no, &password);
                if actual != optimistic_is_now_you {
                    let clean_b = ArchiveStore::clean_board(&board);
                    let sid = archive_cloned.site_id().clone();
                    let mut guard = caches_cloned.write().unwrap_or_else(|e| e.into_inner());
                    if let Some(bm_arc) = guard.board_you_posts.get_mut(&(sid, clean_b)) {
                        let bm = Arc::make_mut(bm_arc);
                        if actual {
                            bm.insert(post_no, password.clone());
                        } else {
                            bm.remove(&post_no);
                        }
                    }
                    Some((board, post_no, actual, password))
                } else {
                    None
                }
            }
        })
        .await
        .ok()
        .flatten()
    }

    /// Synchronous post-fetch preparation helper (intended to run inside `spawn_blocking` or test
    /// fixtures): warms `ThreadIndex`, probes/warms `ArchiveStore` media caches, indexes into
    /// `PublicRepoCaches`, and queries SQLite `(You)` posts when `Public`.
    pub fn prepare_thread_result_blocking(
        &self,
        board_code: &str,
        thread_no: u64,
        res: Result<Thread, ChanTaskError>,
    ) -> Result<PreparedThreadData, PreparedThreadError> {
        let clean_b = ArchiveStore::clean_board(board_code);
        match res {
            Ok(thread) => {
                let (_, board_you_posts) =
                    self.storage
                        .ingest_loaded_thread(&clean_b, thread_no, &thread, true);
                let (is_permanently_archived, is_fully_archived) = match &self.storage {
                    RepoStorageScope::Public { archive, .. } => (
                        archive.is_thread_permanently_archived(&clean_b, thread_no),
                        archive.is_thread_fully_archived(&clean_b, thread_no),
                    ),
                    RepoStorageScope::Private => (false, false),
                };
                Ok(PreparedThreadData {
                    thread,
                    board_you_posts,
                    is_permanently_archived,
                    is_fully_archived,
                })
            }
            Err(error) => {
                let fallback_cached = match &self.storage {
                    RepoStorageScope::Public { archive, .. }
                        if !error.is_cloudflare_challenge() =>
                    {
                        archive.invalidate_negative_caches();
                        archive.load_thread(&clean_b, thread_no).map(|cached| {
                            if !cached.external_archive_synced {
                                self.client.download_thread_media(
                                    Some(archive),
                                    &clean_b,
                                    &cached,
                                );
                            }
                            let (_, board_you_posts) = self
                                .storage
                                .ingest_loaded_thread(&clean_b, thread_no, &cached, true);
                            let is_permanently_archived =
                                archive.is_thread_permanently_archived(&clean_b, thread_no);
                            let is_fully_archived =
                                archive.is_thread_fully_archived(&clean_b, thread_no);
                            Box::new(PreparedThreadData {
                                thread: cached,
                                board_you_posts,
                                is_permanently_archived,
                                is_fully_archived,
                            })
                        })
                    }
                    _ => None,
                };
                Err(PreparedThreadError {
                    error,
                    fallback_cached,
                })
            }
        }
    }

    pub fn prepare_board_data_blocking(&self, board_code: &str, index: IndexPage) -> PreparedBoardData {
        let clean_b = ArchiveStore::clean_board(board_code);
        for thread in &index.threads {
            thread.warm_index();
        }
        let board_you_posts = match &self.storage {
            RepoStorageScope::Public { archive, .. } => {
                archive.warm_board_media_cache(&clean_b, &index);
                let mut distinct_boards: Vec<String> = Vec::new();
                if let Some(spec) = BoardSpec::parse_for_dialect(&clean_b, self.client.site.dialect)
                {
                    for b in spec.boards() {
                        distinct_boards.push(b.as_str().to_string());
                    }
                }
                for thread in &index.threads {
                    if let Some(op) = thread.op() {
                        let eb = ArchiveStore::clean_board(op.effective_board(&clean_b));
                        if !eb.is_empty() && !distinct_boards.contains(&eb) {
                            distinct_boards.push(eb);
                        }
                    }
                }
                if distinct_boards.is_empty() && !clean_b.is_empty() {
                    distinct_boards.push(clean_b);
                }
                let mut merged_you = HashMap::new();
                for b in distinct_boards {
                    merged_you.extend(archive.get_user_posts_for_board(&b));
                }
                Some(merged_you)
            }
            RepoStorageScope::Private => None,
        };
        PreparedBoardData {
            page: index,
            board_you_posts,
            refreshed_at_unix: None,
        }
    }

    pub fn prepare_catalog_data_blocking(
        &self,
        board_code: &str,
        catalog: CatalogResponse,
    ) -> PreparedCatalogData {
        let clean_b = ArchiveStore::clean_board(board_code);
        let threads: Vec<_> = CatalogExt::all_threads(catalog.as_slice())
            .into_iter()
            .cloned()
            .collect();
        self.prepare_catalog_threads_blocking(&clean_b, threads)
    }

    pub fn prepare_catalog_threads_blocking(
        &self,
        clean_b: &str,
        threads: Vec<CatalogThread>,
    ) -> PreparedCatalogData {
        let board_you_posts = match &self.storage {
            RepoStorageScope::Public { archive, .. } => {
                archive.warm_catalog_media_cache(clean_b, &threads);
                let mut distinct_boards: Vec<String> = Vec::new();
                if let Some(spec) = BoardSpec::parse_for_dialect(clean_b, self.client.site.dialect) {
                    for b in spec.boards() {
                        distinct_boards.push(b.as_str().to_string());
                    }
                }
                for ct in &threads {
                    let eb = ArchiveStore::clean_board(ct.effective_board(clean_b));
                    if !eb.is_empty() && !distinct_boards.contains(&eb) {
                        distinct_boards.push(eb);
                    }
                }
                if distinct_boards.is_empty() && !clean_b.is_empty() {
                    distinct_boards.push(clean_b.to_string());
                }
                let mut merged_you = HashMap::new();
                for b in distinct_boards {
                    merged_you.extend(archive.get_user_posts_for_board(&b));
                }
                Some(merged_you)
            }
            RepoStorageScope::Private => None,
        };
        PreparedCatalogData {
            threads,
            board_you_posts,
            refreshed_at_unix: None,
        }
    }

    pub fn prepare_merged_posts_blocking(
        &self,
        posts: Vec<MergedPostItem>,
        children: &[ChildThreadInfo],
    ) -> PreparedMergedData {
        let per_site_board_you_posts = match &self.storage {
            RepoStorageScope::Public { archive, caches } => {
                let default_sid = archive.site_id().clone();
                let mut per_site_board: HashMap<(SiteId, String), HashMap<u64, String>> =
                    HashMap::new();
                let ram_guard = caches.read().unwrap_or_else(|e| e.into_inner());
                for item in &posts {
                    let cb = ArchiveStore::clean_board(&item.board_code);
                    let sid = item.site_id.clone();
                    if !cb.is_empty() && !per_site_board.contains_key(&(sid.clone(), cb.clone())) {
                        let site_store = archive.with_site_id(&sid);
                        let bm = ram_guard
                            .board_you_posts
                            .get(&(sid.clone(), cb.clone()))
                            .map(|arc| (**arc).clone())
                            .unwrap_or_else(|| site_store.get_user_posts_for_board(&cb));
                        per_site_board.insert((sid, cb), bm);
                    }
                }
                let reg = self.site_registry();
                for child in children {
                    if child.is_private {
                        continue;
                    }
                    let cb = ArchiveStore::clean_board(&child.board_code);
                    let sid = reg
                        .resolve_site_alias(&child.site)
                        .or_else(|| SiteId::parse(&child.site))
                        .unwrap_or_else(|| default_sid.clone());
                    if !cb.is_empty() {
                        let site_store = archive.with_site_id(&sid);
                        let entry = per_site_board
                            .entry((sid.clone(), cb.clone()))
                            .or_insert_with(|| {
                                ram_guard
                                    .board_you_posts
                                    .get(&(sid.clone(), cb.clone()))
                                    .map(|arc| (**arc).clone())
                                    .unwrap_or_else(|| site_store.get_user_posts_for_board(&cb))
                            });
                        entry.extend(site_store.get_user_posts_for_thread(&cb, child.thread_no));
                    }
                }
                Some(per_site_board)
            }
            RepoStorageScope::Private => None,
        };
        PreparedMergedData {
            posts,
            public_threads: Vec::new(),
            per_site_board_you_posts,
        }
    }

    /// Two-phase initial thread load:
    /// - When `Public` and cached `thread.json` exists on disk, reads & prepares it off-thread inside
    ///   `spawn_blocking` and returns `IngestionPhase::CachedDisk { needs_remote_catchup }` immediately
    ///   without waiting on network I/O.
    /// - Otherwise, runs live `ChanSite` + `ExternalArchive` fetch and returns `IngestionPhase::RemoteSynced`.
    pub async fn load_thread_cached_or_remote(
        &self,
        board_code: &str,
        thread_no: u64,
    ) -> (
        IngestionPhase,
        Result<PreparedThreadData, PreparedThreadError>,
    ) {
        let clean_b = ArchiveStore::clean_board(board_code);
        if let RepoStorageScope::Public { archive, .. } = &self.storage {
            let archive_cloned = archive.clone();
            let scope_cloned = self.storage.clone();
            let client_cloned = self.client.clone();
            let b_for_disk = clean_b.clone();
            let disk_hit = tokio::task::spawn_blocking(move || {
                archive_cloned.invalidate_negative_caches();
                let cached = archive_cloned
                    .load_thread(&b_for_disk, thread_no)
                    .filter(|t| {
                        !(!client_cloned.is_fixture()
                            && client_cloned.site.dialect == ChanDialect::LynxChan
                            && ChanClient::is_poisoned_bundled_fixture_thread(t))
                    })?;
                if !cached.external_archive_synced {
                    client_cloned.download_thread_media(
                        Some(&archive_cloned),
                        &b_for_disk,
                        &cached,
                    );
                }
                let (_, board_you_posts) =
                    scope_cloned.ingest_loaded_thread(&b_for_disk, thread_no, &cached, true);
                let needs_remote_catchup = !client_cloned.is_fixture()
                    && !(cached.is_dead() && cached.external_archive_synced);
                let is_permanently_archived =
                    archive_cloned.is_thread_permanently_archived(&b_for_disk, thread_no);
                let is_fully_archived =
                    archive_cloned.is_thread_fully_archived(&b_for_disk, thread_no);
                Some((
                    needs_remote_catchup,
                    PreparedThreadData {
                        thread: cached,
                        board_you_posts,
                        is_permanently_archived,
                        is_fully_archived,
                    },
                ))
            })
            .await
            .ok()
            .flatten();

            if let Some((needs_remote_catchup, prepared)) = disk_hit {
                return (
                    IngestionPhase::CachedDisk {
                        needs_remote_catchup,
                    },
                    Ok(prepared),
                );
            }
        }

        let res = self
            .fetch_thread_prepared(&clean_b, thread_no, None, RequestPriority::Interactive)
            .await;
        (IngestionPhase::RemoteSynced, res)
    }

    /// Background check for an inactive restored thread tab (`SessionTreeLoaded` / `TabRestored`):
    /// - Hydrates cached `thread.json` off-thread (`CachedDisk`) when present on disk, flagging
    ///   `needs_remote_catchup` when `allow_remote_poll` is enabled on a non-fixture site and the
    ///   cached thread is not already dead & synced.
    /// - When absent on disk, polls remotely at `RequestPriority::Background` only if
    ///   `allow_remote_poll` is enabled and transport is not offline bundled fixtures.
    pub async fn load_restored_thread_background(
        &self,
        board_code: &str,
        thread_no: u64,
        allow_remote_poll: bool,
    ) -> Option<(
        IngestionPhase,
        Result<PreparedThreadData, PreparedThreadError>,
    )> {
        let clean_b = ArchiveStore::clean_board(board_code);
        if let RepoStorageScope::Public { archive, .. } = &self.storage {
            let archive_cloned = archive.clone();
            let scope_cloned = self.storage.clone();
            let client_cloned = self.client.clone();
            let b_for_disk = clean_b.clone();
            let disk_hit = tokio::task::spawn_blocking(move || {
                archive_cloned.invalidate_negative_caches();
                let cached = archive_cloned
                    .load_thread(&b_for_disk, thread_no)
                    .filter(|t| {
                        !(!client_cloned.is_fixture()
                            && client_cloned.site.dialect == ChanDialect::LynxChan
                            && ChanClient::is_poisoned_bundled_fixture_thread(t))
                    })?;
                if !cached.external_archive_synced {
                    client_cloned.download_thread_media(
                        Some(&archive_cloned),
                        &b_for_disk,
                        &cached,
                    );
                }
                let (_, board_you_posts) =
                    scope_cloned.ingest_loaded_thread(&b_for_disk, thread_no, &cached, true);
                let needs_remote_catchup = allow_remote_poll
                    && !client_cloned.is_fixture()
                    && !(cached.is_dead() && cached.external_archive_synced);
                let is_permanently_archived =
                    archive_cloned.is_thread_permanently_archived(&b_for_disk, thread_no);
                let is_fully_archived =
                    archive_cloned.is_thread_fully_archived(&b_for_disk, thread_no);
                Some((
                    needs_remote_catchup,
                    PreparedThreadData {
                        thread: cached,
                        board_you_posts,
                        is_permanently_archived,
                        is_fully_archived,
                    },
                ))
            })
            .await
            .ok()
            .flatten();

            if let Some((needs_remote_catchup, prepared)) = disk_hit {
                return Some((
                    IngestionPhase::CachedDisk {
                        needs_remote_catchup,
                    },
                    Ok(prepared),
                ));
            }
        }

        if !allow_remote_poll || self.client.is_fixture() {
            return None;
        }

        let res = self
            .fetch_thread_prepared(&clean_b, thread_no, None, RequestPriority::Background)
            .await;
        Some((IngestionPhase::RemoteSynced, res))
    }

    /// Fetches a thread via the unified `ChanSite` + `ExternalArchive` pipeline and prepares
    /// `ThreadIndex`, media cache warmup, `PublicRepoCaches`, and SQLite `(You)` off-thread.
    pub async fn fetch_thread_prepared(
        &self,
        board_code: &str,
        thread_no: u64,
        existing_in_ram: Option<Thread>,
        priority: RequestPriority,
    ) -> Result<PreparedThreadData, PreparedThreadError> {
        self.fetch_thread_prepared_with_opt_out(
            board_code,
            thread_no,
            existing_in_ram,
            priority,
            false,
        )
        .await
    }

    /// Variant of [`Self::fetch_thread_prepared`] honoring `explicitly_unarchived` so tabs
    /// manually unarchived under `RetentionPolicy::ArchiveEverything` do not immediately re-archive.
    pub async fn fetch_thread_prepared_with_opt_out(
        &self,
        board_code: &str,
        thread_no: u64,
        existing_in_ram: Option<Thread>,
        priority: RequestPriority,
        explicitly_unarchived: bool,
    ) -> Result<PreparedThreadData, PreparedThreadError> {
        let clean_b = ArchiveStore::clean_board(board_code);
        let res = self
            .client
            .fetch_thread_with_existing_priority_and_opt_out(
                &clean_b,
                thread_no,
                self.archive_ref(),
                existing_in_ram,
                priority,
                explicitly_unarchived,
            )
            .await
            .map_err(ChanTaskError::from);
        let scoped = self.clone();
        match tokio::task::spawn_blocking(move || {
            scoped.prepare_thread_result_blocking(&clean_b, thread_no, res)
        })
        .await
        {
            Ok(prepared) => prepared,
            Err(join_err) => Err(PreparedThreadError {
                error: ChanTaskError::Other(join_err.to_string()),
                fallback_cached: None,
            }),
        }
    }

    /// Promotes a thread from `rolling_cache/` or RAM into permanent `ThreadArchive` and indexes
    /// it in `archive.db`. Strictly a no-op error in `PrivateTab`s.
    pub async fn archive_thread(
        &self,
        board_code: &str,
        thread_no: u64,
        thread: Option<Thread>,
    ) -> Result<bool, String> {
        let RepoStorageScope::Public { archive, .. } = &self.storage else {
            return Err("Private tabs cannot archive threads to disk.".to_string());
        };
        let archive_cloned = archive.clone();
        let clean_b = ArchiveStore::clean_board(board_code);
        tokio::task::spawn_blocking(move || {
            archive_cloned.archive_thread(&clean_b, thread_no, thread.as_ref())?;
            Ok(archive_cloned.is_thread_fully_archived(&clean_b, thread_no))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// Demotes or removes a permanently archived thread according to `policy`.
    /// Strictly a no-op error in `PrivateTab`s.
    pub async fn unarchive_thread(
        &self,
        board_code: &str,
        thread_no: u64,
        policy: scry_core::RetentionPolicy,
    ) -> Result<(), String> {
        let RepoStorageScope::Public { archive, .. } = &self.storage else {
            return Err("Private tabs cannot modify disk archives.".to_string());
        };
        let archive_cloned = archive.clone();
        let clean_b = ArchiveStore::clean_board(board_code);
        tokio::task::spawn_blocking(move || {
            archive_cloned.unarchive_thread(&clean_b, thread_no, policy)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// Ensures `(board_code, thread_no)` is permanently archived and downloads all missing original
    /// attachments (paced through `EndpointRateLimiter`), updating `archive.db` `is_fully_archived`.
    /// Strictly rejected in `PrivateTab`s.
    pub async fn archive_thread_full_media(
        &self,
        board_code: &str,
        thread_no: u64,
        thread: Thread,
    ) -> Result<FullMediaArchiveOutcome, String> {
        let RepoStorageScope::Public { archive, .. } = &self.storage else {
            return Err("Private tabs cannot archive full media to disk.".to_string());
        };
        let clean_b = ArchiveStore::clean_board(board_code);
        let archive_for_promote = archive.clone();
        let thread_for_promote = thread.clone();
        let b_for_promote = clean_b.clone();
        let thread_dir = tokio::task::spawn_blocking(move || {
            archive_for_promote.archive_thread(&b_for_promote, thread_no, Some(&thread_for_promote))
        })
        .await
        .map_err(|e| e.to_string())??;

        let op_time = thread.op().map(|op| op.time).unwrap_or(0);
        let from_ext_archive = thread.external_archive_source.is_some();
        let mut downloaded_count = 0usize;
        let mut already_present_count = 0usize;
        let mut failed_count = 0usize;

        for post in &thread.posts {
            if !post.has_file() {
                continue;
            }
            let eff_b = ArchiveStore::clean_board(post.effective_board(&clean_b));
            for att in post.effective_attachments().iter() {
                if archive
                    .get_existing_attachment_media_for_post(
                        &eff_b, thread_no, post.time, post.no, att,
                    )
                    .is_some()
                {
                    already_present_count = already_present_count.saturating_add(1);
                    continue;
                }
                let canonical_fname = att.original_filename();
                let filename = archive.format_attachment_filename(post.no, att);
                let res = if att.index == 0 {
                    self.client
                        .download_thread_post_original_with_fallback(
                            &eff_b,
                            thread_no,
                            op_time,
                            post,
                            from_ext_archive,
                            Some(archive),
                        )
                        .await
                } else {
                    let orig_url = att.resolved_original_url(&self.client.site, &eff_b);
                    let expected_dig =
                        ChanClient::expected_original_digest_for_attachment(att);
                    let dl_res = self
                        .client
                        .download_and_save_original_with_digest(
                            &eff_b,
                            thread_no,
                            op_time,
                            &orig_url,
                            &filename,
                            Some(archive),
                            expected_dig.as_ref(),
                        )
                        .await;
                    if let Ok(MediaKey::Disk(ref written)) = dl_res
                        && filename != canonical_fname
                    {
                        archive.record_media_alias(&thread_dir, &canonical_fname, written);
                    }
                    dl_res
                };
                match res {
                    Ok(_) => downloaded_count = downloaded_count.saturating_add(1),
                    Err(e) => {
                        tracing::warn!(
                            board = %eff_b,
                            thread_no,
                            post_no = post.no,
                            error = %e,
                            "background full-media archive attachment download failed"
                        );
                        failed_count = failed_count.saturating_add(1);
                    }
                }
            }
        }

        let archive_for_sync = archive.clone();
        let b_for_sync = clean_b.clone();
        let is_fully_archived = tokio::task::spawn_blocking(move || {
            archive_for_sync.warm_thread_media_cache(&b_for_sync, thread_no, &thread);
            archive_for_sync.sync_thread_in_db(&b_for_sync, thread_no);
            archive_for_sync.is_thread_fully_archived(&b_for_sync, thread_no)
        })
        .await
        .map_err(|e| e.to_string())?;

        Ok(FullMediaArchiveOutcome {
            downloaded_count,
            already_present_count,
            failed_count,
            is_fully_archived,
        })
    }

    /// Resolves `(board_code, post_no)` to its parent thread and fetches + prepares that thread.
    pub async fn resolve_post_url_thread_prepared(
        &self,
        board_code: &str,
        post_no: u64,
    ) -> (
        String,
        u64,
        Result<PreparedThreadData, PreparedThreadError>,
    ) {
        let clean_b = ArchiveStore::clean_board(board_code);
        let is_known_local_thread = match &self.storage {
            RepoStorageScope::Public { archive, .. } => {
                let archive_c = archive.clone();
                let b_c = clean_b.clone();
                tokio::task::spawn_blocking(move || {
                    archive_c.invalidate_negative_caches();
                    archive_c.find_thread_dir(&b_c, post_no).is_some()
                })
                .await
                .unwrap_or(false)
            }
            RepoStorageScope::Private => false,
        };
        let resolved_thread_no = if is_known_local_thread {
            post_no
        } else {
            match self
                .client
                .resolve_post_thread_no(
                    &clean_b,
                    post_no,
                    self.archive_ref(),
                    RequestPriority::Interactive,
                )
                .await
            {
                Ok(t_no) => t_no,
                Err(e) if e.is_cloudflare_challenge() => {
                    return (
                        clean_b,
                        post_no,
                        Err(PreparedThreadError {
                            error: ChanTaskError::from(e),
                            fallback_cached: None,
                        }),
                    );
                }
                Err(_) => post_no,
            }
        };
        let prepared = self
            .fetch_thread_prepared(&clean_b, resolved_thread_no, None, RequestPriority::Interactive)
            .await;
        (clean_b, resolved_thread_no, prepared)
    }

    fn load_multiboard_catalog_from_disk_blocking(
        archive: &ArchiveStore,
        client: &ChanClient,
        boards: &[crate::model::api::BoardCode],
        stale_after_mins: u32,
    ) -> Option<(Vec<CatalogThread>, Option<i64>, bool)> {
        archive.invalidate_negative_caches();
        let mut per_board = Vec::new();
        let mut max_mtime: Option<i64> = None;
        let mut min_mtime: Option<i64> = None;
        let mut any_missing_mtime = false;
        for b in boards {
            if let Some((cached_text, mtime)) =
                archive.load_cached_file_with_mtime(b.as_str(), "catalog.json")
                && let Ok(cat) = parse_site_catalog(&cached_text, &client.site, b.as_str())
            {
                match mtime {
                    Some(ts) => {
                        max_mtime = Some(max_mtime.map_or(ts, |prev| prev.max(ts)));
                        min_mtime = Some(min_mtime.map_or(ts, |prev| prev.min(ts)));
                    }
                    None => any_missing_mtime = true,
                }
                client.download_catalog_thumbnails(Some(archive), b.as_str(), &cat);
                let threads: Vec<CatalogThread> = CatalogExt::all_threads(cat.as_slice())
                    .into_iter()
                    .cloned()
                    .collect();
                per_board.push((b.as_str().to_string(), threads));
            }
        }
        if per_board.is_empty() {
            return None;
        }
        let has_missing_boards = per_board.len() < boards.len();
        let staleness_mtime = if any_missing_mtime { None } else { min_mtime };
        let merged = merge_and_bump_sort_multiboard_catalog(per_board, &client.site.id);
        let needs_remote_catchup = !client.is_fixture()
            && (has_missing_boards
                || is_cached_page_stale(
                    staleness_mtime,
                    stale_after_mins,
                    chrono::Utc::now().timestamp(),
                ));
        Some((merged, max_mtime, needs_remote_catchup))
    }

    /// Two-phase initial board index load (`CachedDisk` -> optional `RemoteSynced` when stale).
    pub async fn load_board_cached_or_remote(
        &self,
        board_code: &str,
        page: u32,
        stale_after_mins: u32,
    ) -> (IngestionPhase, Result<PreparedBoardData, String>) {
        let clean_b = ArchiveStore::clean_board(board_code);
        if matches!(
            self.client.site.dialect,
            ChanDialect::FourChan | ChanDialect::UmiGalaxy
        ) && let Some(BoardSpec::Multi(boards)) =
            BoardSpec::parse_for_dialect(&clean_b, self.client.site.dialect)
        {
            if let RepoStorageScope::Public { archive, .. } = &self.storage {
                let archive_cloned = archive.clone();
                let client_cloned = self.client.clone();
                let scoped = self.clone();
                let b_for_disk = clean_b.clone();
                let disk_hit = tokio::task::spawn_blocking(move || {
                    let (merged, max_mtime, needs_remote_catchup) =
                        Self::load_multiboard_catalog_from_disk_blocking(
                            &archive_cloned,
                            &client_cloned,
                            &boards,
                            stale_after_mins,
                        )?;
                    let index = synthesize_multiboard_index_page(&merged, page);
                    let mut prepared = scoped.prepare_board_data_blocking(&b_for_disk, index);
                    prepared.refreshed_at_unix = max_mtime;
                    Some((needs_remote_catchup, prepared))
                })
                .await
                .ok()
                .flatten();

                if let Some((needs_remote_catchup, prepared)) = disk_hit {
                    return (
                        IngestionPhase::CachedDisk {
                            needs_remote_catchup,
                        },
                        Ok(prepared),
                    );
                }
            }
            let res = self.fetch_board_prepared(&clean_b, page).await;
            return (IngestionPhase::RemoteSynced, res);
        }

        if let RepoStorageScope::Public { archive, .. } = &self.storage {
            let archive_cloned = archive.clone();
            let client_cloned = self.client.clone();
            let scoped = self.clone();
            let b_for_disk = clean_b.clone();
            let disk_hit = tokio::task::spawn_blocking(move || {
                archive_cloned.invalidate_negative_caches();
                let (cached_text, mtime_unix) = archive_cloned
                    .load_cached_file_with_mtime(&b_for_disk, &format!("index_page_{page}.json"))
                    .filter(|(c, _)| {
                        !(!client_cloned.is_fixture()
                            && client_cloned.site.dialect == ChanDialect::LynxChan
                            && ChanClient::is_poisoned_bundled_fixture_json(c))
                    })?;
                let index =
                    parse_site_index_page(&cached_text, &client_cloned.site, &b_for_disk).ok()?;
                client_cloned.download_index_thumbnails(
                    Some(&archive_cloned),
                    &b_for_disk,
                    &index,
                );
                let mut prepared = scoped.prepare_board_data_blocking(&b_for_disk, index);
                prepared.refreshed_at_unix = mtime_unix;
                let needs_remote_catchup = !client_cloned.is_fixture()
                    && is_cached_page_stale(
                        prepared.refreshed_at_unix,
                        stale_after_mins,
                        chrono::Utc::now().timestamp(),
                    );
                Some((needs_remote_catchup, prepared))
            })
            .await
            .ok()
            .flatten();

            if let Some((needs_remote_catchup, prepared)) = disk_hit {
                return (
                    IngestionPhase::CachedDisk {
                        needs_remote_catchup,
                    },
                    Ok(prepared),
                );
            }
        }

        let res = self.fetch_board_prepared(&clean_b, page).await;
        (IngestionPhase::RemoteSynced, res)
    }

    pub async fn fetch_board_prepared(
        &self,
        board_code: &str,
        page: u32,
    ) -> Result<PreparedBoardData, String> {
        let clean_b = ArchiveStore::clean_board(board_code);
        if matches!(
            self.client.site.dialect,
            ChanDialect::FourChan | ChanDialect::UmiGalaxy
        ) && matches!(
            BoardSpec::parse_for_dialect(&clean_b, self.client.site.dialect),
            Some(BoardSpec::Multi(_))
        )
        {
            let cat = self.fetch_multiboard_catalog_progressive(&clean_b, |_| {}).await?;
            let index = synthesize_multiboard_index_page(&cat.threads, page);
            let scoped = self.clone();
            return tokio::task::spawn_blocking(move || {
                let mut prepared = scoped.prepare_board_data_blocking(&clean_b, index);
                prepared.refreshed_at_unix = Some(chrono::Utc::now().timestamp());
                prepared
            })
            .await
            .map_err(|e| e.to_string());
        }

        let index = self
            .client
            .fetch_index_page(&clean_b, page, self.archive_ref())
            .await
            .map_err(|e| e.to_string())?;
        let scoped = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut prepared = scoped.prepare_board_data_blocking(&clean_b, index);
            prepared.refreshed_at_unix = Some(chrono::Utc::now().timestamp());
            prepared
        })
        .await
        .map_err(|e| e.to_string())
    }

    /// Two-phase initial catalog load (`CachedDisk` -> optional `RemoteSynced` when stale).
    pub async fn load_catalog_cached_or_remote(
        &self,
        board_code: &str,
        stale_after_mins: u32,
    ) -> (IngestionPhase, Result<PreparedCatalogData, String>) {
        let clean_b = ArchiveStore::clean_board(board_code);
        if let Some(BoardSpec::Multi(boards)) =
            BoardSpec::parse_for_dialect(&clean_b, self.client.site.dialect)
        {
            if let RepoStorageScope::Public { archive, .. } = &self.storage {
                let archive_cloned = archive.clone();
                let client_cloned = self.client.clone();
                let scoped = self.clone();
                let b_for_disk = clean_b.clone();
                let disk_hit = tokio::task::spawn_blocking(move || {
                    let (merged, max_mtime, needs_remote_catchup) =
                        Self::load_multiboard_catalog_from_disk_blocking(
                            &archive_cloned,
                            &client_cloned,
                            &boards,
                            stale_after_mins,
                        )?;
                    let mut prepared = scoped.prepare_catalog_threads_blocking(&b_for_disk, merged);
                    prepared.refreshed_at_unix = max_mtime;
                    Some((needs_remote_catchup, prepared))
                })
                .await
                .ok()
                .flatten();

                if let Some((needs_remote_catchup, prepared)) = disk_hit {
                    return (
                        IngestionPhase::CachedDisk {
                            needs_remote_catchup,
                        },
                        Ok(prepared),
                    );
                }
            }
            let res = self.fetch_catalog_prepared(&clean_b).await;
            return (IngestionPhase::RemoteSynced, res);
        }

        if let RepoStorageScope::Public { archive, .. } = &self.storage {
            let archive_cloned = archive.clone();
            let client_cloned = self.client.clone();
            let scoped = self.clone();
            let b_for_disk = clean_b.clone();
            let disk_hit = tokio::task::spawn_blocking(move || {
                archive_cloned.invalidate_negative_caches();
                let (cached_text, mtime_unix) = archive_cloned
                    .load_cached_file_with_mtime(&b_for_disk, "catalog.json")
                    .filter(|(c, _)| {
                        !(!client_cloned.is_fixture()
                            && client_cloned.site.dialect == ChanDialect::LynxChan
                            && ChanClient::is_poisoned_bundled_fixture_json(c))
                    })?;
                let catalog =
                    parse_site_catalog(&cached_text, &client_cloned.site, &b_for_disk).ok()?;
                client_cloned.download_catalog_thumbnails(
                    Some(&archive_cloned),
                    &b_for_disk,
                    &catalog,
                );
                let mut prepared = scoped.prepare_catalog_data_blocking(&b_for_disk, catalog);
                prepared.refreshed_at_unix = mtime_unix;
                let needs_remote_catchup = !client_cloned.is_fixture()
                    && is_cached_page_stale(
                        prepared.refreshed_at_unix,
                        stale_after_mins,
                        chrono::Utc::now().timestamp(),
                    );
                Some((needs_remote_catchup, prepared))
            })
            .await
            .ok()
            .flatten();

            if let Some((needs_remote_catchup, prepared)) = disk_hit {
                return (
                    IngestionPhase::CachedDisk {
                        needs_remote_catchup,
                    },
                    Ok(prepared),
                );
            }
        }

        let res = self.fetch_catalog_prepared(&clean_b).await;
        (IngestionPhase::RemoteSynced, res)
    }

    async fn fetch_single_catalog_prepared(
        &self,
        clean_b: &str,
    ) -> Result<PreparedCatalogData, String> {
        let catalog = self
            .client
            .fetch_catalog(clean_b, self.archive_ref())
            .await
            .map_err(|e| e.to_string())?;
        let scoped = self.clone();
        let board_owned = clean_b.to_string();
        tokio::task::spawn_blocking(move || {
            let mut prepared = scoped.prepare_catalog_data_blocking(&board_owned, catalog);
            prepared.refreshed_at_unix = Some(chrono::Utc::now().timestamp());
            prepared
        })
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn fetch_catalog_prepared(
        &self,
        board_code: &str,
    ) -> Result<PreparedCatalogData, String> {
        let clean_b = ArchiveStore::clean_board(board_code);
        if matches!(
            BoardSpec::parse_for_dialect(&clean_b, self.client.site.dialect),
            Some(BoardSpec::Multi(_))
        ) {
            return self.fetch_multiboard_catalog_progressive(&clean_b, |_| {}).await;
        }
        self.fetch_single_catalog_prepared(&clean_b).await
    }

    /// Fans out rate-limited conditional `catalog.json` fetches across all `2..=10` constituent
    /// boards of a composite `MultiBoard` (`/{b1}+{b2}+.../`), invoking `on_progress` progressively
    /// with the bump-sorted merged `PreparedCatalogData` as each board finishes.
    pub async fn fetch_multiboard_catalog_progressive<F>(
        &self,
        spec_code: &str,
        mut on_progress: F,
    ) -> Result<PreparedCatalogData, String>
    where
        F: FnMut(&PreparedCatalogData),
    {
        let clean_spec = ArchiveStore::clean_board(spec_code);
        let Some(BoardSpec::Multi(boards)) =
            BoardSpec::parse_for_dialect(&clean_spec, self.client.site.dialect)
        else {
            let single = self.fetch_single_catalog_prepared(&clean_spec).await?;
            on_progress(&single);
            return Ok(single);
        };

        let (tx, mut rx) =
            tokio::sync::mpsc::unbounded_channel::<(String, Result<PreparedCatalogData, String>)>();
        for board in &boards {
            let b_str = board.as_str().to_string();
            let scoped = self.clone();
            let tx_c = tx.clone();
            tokio::spawn(async move {
                let res = match scoped
                    .client
                    .fetch_catalog(&b_str, scoped.archive_ref())
                    .await
                {
                    Ok(cat) => {
                        let b_prep = b_str.clone();
                        tokio::task::spawn_blocking(move || {
                            scoped.prepare_catalog_data_blocking(&b_prep, cat)
                        })
                        .await
                        .map_err(|e| e.to_string())
                    }
                    Err(e) => Err(e.to_string()),
                };
                let _ = tx_c.send((b_str, res));
            });
        }
        drop(tx);

        let mut per_board: Vec<(String, Vec<CatalogThread>)> = Vec::with_capacity(boards.len());
        let mut merged_you: Option<HashMap<u64, String>> =
            (!self.is_private()).then(HashMap::new);
        let mut first_err: Option<String> = None;
        let site_id = self.client.site.id.clone();

        while let Some((b_str, res)) = rx.recv().await {
            match res {
                Ok(part) => {
                    if let (Some(acc), Some(by)) = (merged_you.as_mut(), part.board_you_posts) {
                        acc.extend(by);
                    }
                    per_board.push((b_str, part.threads));
                    let merged_threads =
                        merge_and_bump_sort_multiboard_catalog(per_board.clone(), &site_id);
                    let partial = PreparedCatalogData {
                        threads: merged_threads,
                        board_you_posts: merged_you.clone(),
                        refreshed_at_unix: Some(chrono::Utc::now().timestamp()),
                    };
                    on_progress(&partial);
                }
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }

        if per_board.is_empty() {
            return Err(first_err.unwrap_or_else(|| {
                format!("No constituent boards loaded for /{clean_spec}/")
            }));
        }

        let final_threads = merge_and_bump_sort_multiboard_catalog(per_board, &site_id);
        Ok(PreparedCatalogData {
            threads: final_threads,
            board_you_posts: merged_you,
            refreshed_at_unix: Some(chrono::Utc::now().timestamp()),
        })
    }

    fn resolve_child_site(&self, raw_site: &str) -> ChanSite {
        let guard = self.sites.read().unwrap_or_else(|e| e.into_inner());
        if raw_site.trim().is_empty() {
            return self.client.site.clone();
        }
        guard.site_for_route_str(raw_site).clone()
    }

    fn scope_for_site(&self, site: &ChanSite) -> RepoStorageScope {
        match &self.storage {
            RepoStorageScope::Public { archive, caches } => RepoStorageScope::Public {
                archive: archive.with_site_id(&site.id),
                caches: Arc::clone(caches),
            },
            RepoStorageScope::Private => RepoStorageScope::Private,
        }
    }

    /// Two-phase initial container load: checks off-thread cached `thread.json`s for any child
    /// threads not yet in RAM (`in_ram`), dispatching each child to its own `SiteId` (`ChanSite` +
    /// `{storage_dir}/{site_id}/{board}/`), emitting `CachedDisk` when warm on disk before `RemoteSynced`.
    pub async fn load_container_cached_or_remote(
        &self,
        threads: Vec<ChildThreadInfo>,
        in_ram: HashMap<TabId, Thread>,
    ) -> (IngestionPhase, Result<PreparedMergedData, String>) {
        let scoped = self.clone();
        let threads_for_disk = threads.clone();
        let disk_hit = tokio::task::spawn_blocking(move || {
            if let RepoStorageScope::Public { archive, .. } = &scoped.storage {
                archive.invalidate_negative_caches();
            }
            let mut all_satisfied_offline = !threads_for_disk.is_empty();
            let mut public_threads = Vec::new();
            let mut for_merge = Vec::with_capacity(threads_for_disk.len());
            let mut non_private_targets = Vec::new();

            for child in &threads_for_disk {
                let is_priv = child.is_private || scoped.client.is_private_scope();
                let child_site = scoped.resolve_child_site(&child.site);
                let child_sid = child_site.id.clone();
                let child_client = scoped.client.with_site(child_site.clone()).for_tab(is_priv);
                let child_scope = if is_priv {
                    RepoStorageScope::Private
                } else {
                    scoped.scope_for_site(&child_site)
                };
                let clean_b = ArchiveStore::clean_board(&child.board_code);
                if !is_priv {
                    non_private_targets.push((child_sid.clone(), clean_b.clone(), child.thread_no));
                }
                if let Some(mut ram_t) = in_ram.get(&child.tab_id).cloned() {
                    ram_t.stamp_context(&child_sid, &clean_b, child.thread_no);
                    if is_priv {
                        ram_t.warm_index();
                    } else if let (Some(arc_t), _) = child_scope.ingest_loaded_thread(
                        &clean_b,
                        child.thread_no,
                        &ram_t,
                        false,
                    ) {
                        public_threads.push((
                            child_sid.clone(),
                            child.board_code.clone(),
                            child.thread_no,
                            arc_t,
                        ));
                    }
                    if !child_client.is_fixture()
                        && !(ram_t.is_dead() && ram_t.external_archive_synced)
                    {
                        all_satisfied_offline = false;
                    }
                    for_merge.push((child_sid, child.board_code.clone(), child.thread_no, ram_t));
                } else if !is_priv
                    && let RepoStorageScope::Public { ref archive, .. } = child_scope
                    && let Some(disk_t) = archive.load_thread(&clean_b, child.thread_no)
                {
                    if !disk_t.external_archive_synced {
                        child_client.download_thread_media(Some(archive), &clean_b, &disk_t);
                    }
                    if let (Some(arc_t), _) = child_scope.ingest_loaded_thread(
                        &clean_b,
                        child.thread_no,
                        &disk_t,
                        false,
                    ) {
                        public_threads.push((
                            child_sid.clone(),
                            child.board_code.clone(),
                            child.thread_no,
                            arc_t,
                        ));
                    }
                    if !child_client.is_fixture()
                        && !(disk_t.is_dead() && disk_t.external_archive_synced)
                    {
                        all_satisfied_offline = false;
                    }
                    for_merge.push((child_sid, child.board_code.clone(), child.thread_no, disk_t));
                } else {
                    all_satisfied_offline = false;
                }
            }

            if for_merge.is_empty() {
                return None;
            }

            let per_site_board_you_posts =
                scoped.storage.load_multi_site_board_you_posts(&non_private_targets);
            let posts = TabSession::build_merged_posts_with_sites(for_merge);
            Some((
                !scoped.client.is_fixture() && !all_satisfied_offline,
                PreparedMergedData {
                    posts,
                    public_threads,
                    per_site_board_you_posts,
                },
            ))
        })
        .await
        .ok()
        .flatten();

        if let Some((needs_remote_catchup, prepared)) = disk_hit {
            return (
                IngestionPhase::CachedDisk {
                    needs_remote_catchup,
                },
                Ok(prepared),
            );
        }

        let res = self.fetch_container_prepared(threads).await;
        (IngestionPhase::RemoteSynced, res)
    }

    pub async fn fetch_container_prepared(
        &self,
        threads: Vec<ChildThreadInfo>,
    ) -> Result<PreparedMergedData, String> {
        let mut non_private_targets: Vec<(SiteId, String, u64)> = Vec::new();
        let mut handles = Vec::with_capacity(threads.len());
        for t in threads {
            let is_priv = t.is_private || self.is_private();
            let child_site = self.resolve_child_site(&t.site);
            let child_sid = child_site.id.clone();
            if !is_priv {
                non_private_targets.push((
                    child_sid.clone(),
                    ArchiveStore::clean_board(&t.board_code),
                    t.thread_no,
                ));
            }
            let c = self.client.with_site(child_site.clone()).for_tab(is_priv);
            let child_store = if is_priv {
                None
            } else {
                self.archive_ref().map(|a| a.with_site_id(&child_sid))
            };
            handles.push(tokio::spawn(async move {
                c.fetch_thread(&t.board_code, t.thread_no, child_store.as_ref())
                    .await
                    .ok()
                    .map(|mut thread| {
                        thread.stamp_context(&child_sid, &t.board_code, t.thread_no);
                        (child_sid, t.board_code, t.thread_no, is_priv, thread)
                    })
            }));
        }
        let mut fetched = Vec::with_capacity(handles.len());
        for h in handles {
            if let Ok(Some(item)) = h.await {
                fetched.push(item);
            }
        }
        let scoped = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut public_threads = Vec::new();
            let mut for_merge = Vec::with_capacity(fetched.len());
            for (child_sid, board_code, thread_no, is_priv, thread) in fetched {
                if is_priv {
                    thread.warm_index();
                } else {
                    let clean_b = ArchiveStore::clean_board(&board_code);
                    let child_site = scoped.resolve_child_site(child_sid.as_str());
                    let child_scope = scoped.scope_for_site(&child_site);
                    if let (Some(arc_t), _) =
                        child_scope.ingest_loaded_thread(&clean_b, thread_no, &thread, false)
                    {
                        public_threads.push((
                            child_sid.clone(),
                            board_code.clone(),
                            thread_no,
                            arc_t,
                        ));
                    }
                }
                for_merge.push((child_sid, board_code, thread_no, thread));
            }
            let per_site_board_you_posts =
                scoped.storage.load_multi_site_board_you_posts(&non_private_targets);
            let posts = TabSession::build_merged_posts_with_sites(for_merge);
            PreparedMergedData {
                posts,
                public_threads,
                per_site_board_you_posts,
            }
        })
        .await
        .map_err(|e| e.to_string())
    }

    /// Resolves `(board_code, post_key)` and fetches + prepares its thread via the unified
    /// cross-quote + `ExternalArchive` pipeline.
    pub async fn resolve_and_fetch_cross_quote_prepared(
        &self,
        board_code: &str,
        known_thread_no: Option<u64>,
        post_key: u64,
        existing_in_ram: Option<Thread>,
        force_refresh: bool,
        priority: RequestPriority,
    ) -> (String, CrossQuoteFetchOutcome) {
        let clean_board = ArchiveStore::clean_board(board_code);
        let raw_no = decode_archive_subpost_key(post_key)
            .map(|(n, _)| n)
            .unwrap_or(post_key);

        let resolved_thread_no = match known_thread_no.filter(|&t| t > 0) {
            Some(t_no) => t_no,
            None => {
                if self.client.is_fixture() {
                    raw_no
                } else {
                    match self
                        .client
                        .resolve_post_thread_no(
                            &clean_board,
                            post_key,
                            self.archive_ref(),
                            priority,
                        )
                        .await
                    {
                        Ok(t_no) => t_no,
                        Err(e) => {
                            if let Some((domain, url, _)) = e.cloudflare_challenge_details() {
                                return (
                                    clean_board,
                                    CrossQuoteFetchOutcome::CloudflareChallenge {
                                        thread_no: None,
                                        domain: domain.to_string(),
                                        url: url.to_string(),
                                    },
                                );
                            }
                            return (clean_board, CrossQuoteFetchOutcome::NotFound);
                        }
                    }
                }
            }
        };

        match self
            .client
            .fetch_thread_for_cross_quote(
                &clean_board,
                resolved_thread_no,
                post_key,
                self.archive_ref(),
                existing_in_ram,
                force_refresh,
                priority,
            )
            .await
        {
            Ok(thread) => {
                let b_you = clean_board.clone();
                let storage = self.storage.clone();
                let prepared_opt = tokio::task::spawn_blocking(move || {
                    thread.warm_index();
                    thread.find_post(post_key)?;
                    let (_, you_opt) =
                        storage.ingest_loaded_thread(&b_you, resolved_thread_no, &thread, true);
                    Some((thread, you_opt.unwrap_or_default()))
                })
                .await
                .ok()
                .flatten();

                match prepared_opt {
                    Some((thread, board_you_posts)) => (
                        clean_board,
                        CrossQuoteFetchOutcome::Resolved {
                            thread_no: resolved_thread_no,
                            thread,
                            board_you_posts,
                        },
                    ),
                    None => {
                        if let RepoStorageScope::Public { archive, caches } = &self.storage {
                            caches
                                .write()
                                .unwrap_or_else(|e| e.into_inner())
                                .negative_cross_posts
                                .insert((archive.site_id().clone(), clean_board.clone(), raw_no));
                        }
                        (clean_board, CrossQuoteFetchOutcome::NotFound)
                    }
                }
            }
            Err(e) => {
                if let Some((domain, url, _)) = e.cloudflare_challenge_details() {
                    (
                        clean_board,
                        CrossQuoteFetchOutcome::CloudflareChallenge {
                            thread_no: Some(resolved_thread_no),
                            domain: domain.to_string(),
                            url: url.to_string(),
                        },
                    )
                } else {
                    if let RepoStorageScope::Public { archive, caches } = &self.storage {
                        caches
                            .write()
                            .unwrap_or_else(|e| e.into_inner())
                            .negative_cross_posts
                            .insert((archive.site_id().clone(), clean_board.clone(), raw_no));
                    }
                    (clean_board, CrossQuoteFetchOutcome::NotFound)
                }
            }
        }
    }

    pub async fn resolve_post_thread_no(
        &self,
        board_code: &str,
        post_key: u64,
        priority: RequestPriority,
    ) -> (String, Option<u64>) {
        let clean_board = ArchiveStore::clean_board(board_code);
        let raw_no = decode_archive_subpost_key(post_key)
            .map(|(n, _)| n)
            .unwrap_or(post_key);
        let resolved = self
            .client
            .resolve_post_thread_no(&clean_board, raw_no, self.archive_ref(), priority)
            .await
            .ok();
        if let (Some(t_no), RepoStorageScope::Public { archive, caches }) =
            (resolved, &self.storage)
        {
            caches
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .post_to_thread
                .insert((archive.site_id().clone(), clean_board.clone(), raw_no), t_no);
        }
        (clean_board, resolved)
    }

    /// Loads `(SiteId, BoardCode)`-qualified SQLite `(You)` posts off-thread when `Public`;
    /// structurally returns an empty map when `Private`.
    pub async fn load_you_posts_for_tab(
        &self,
        expected_kind: TabKind,
        child_threads: Vec<ChildThreadInfo>,
    ) -> HashMap<(SiteId, String), HashMap<u64, String>> {
        let RepoStorageScope::Public { archive, .. } = &self.storage else {
            return HashMap::new();
        };
        let store = archive.clone();
        let scoped = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut per_site_board: HashMap<(SiteId, String), HashMap<u64, String>> =
                HashMap::new();
            match &expected_kind {
                TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    site,
                    ..
                }) => {
                    let clean_b = ArchiveStore::clean_board(board_code);
                    if !clean_b.is_empty() {
                        let resolved_site = scoped.resolve_child_site(site);
                        let site_store = store.with_site_id(&resolved_site.id);
                        let mut b_map = site_store.get_user_posts_for_board(&clean_b);
                        b_map.extend(site_store.get_user_posts_for_thread(&clean_b, *thread_no));
                        per_site_board.insert((resolved_site.id, clean_b), b_map);
                    }
                }
                TabKind::View(ChanRoute::Board {
                    board_code, site, ..
                })
                | TabKind::View(ChanRoute::Catalog {
                    board_code, site, ..
                }) => {
                    let clean_b = ArchiveStore::clean_board(board_code);
                    if !clean_b.is_empty() {
                        let resolved_site = scoped.resolve_child_site(site);
                        let sid = resolved_site.id.clone();
                        let site_store = store.with_site_id(&sid);
                        if let Some(BoardSpec::Multi(boards)) =
                            BoardSpec::parse_for_dialect(&clean_b, resolved_site.dialect)
                        {
                            let mut merged_map = HashMap::new();
                            for b in boards {
                                let sub = site_store.get_user_posts_for_board(b.as_str());
                                merged_map.extend(sub.clone());
                                per_site_board
                                    .insert((sid.clone(), b.as_str().to_string()), sub);
                            }
                            per_site_board.insert((sid, clean_b), merged_map);
                        } else {
                            per_site_board
                                .insert((sid, clean_b.clone()), site_store.get_user_posts_for_board(&clean_b));
                        }
                    }
                }
                TabKind::Container => {
                    for child in child_threads {
                        if child.is_private {
                            continue;
                        }
                        let clean_b = ArchiveStore::clean_board(&child.board_code);
                        if clean_b.is_empty() {
                            continue;
                        }
                        let child_site = scoped.resolve_child_site(&child.site);
                        let sid = child_site.id;
                        let site_store = store.with_site_id(&sid);
                        let entry = per_site_board
                            .entry((sid, clean_b.clone()))
                            .or_insert_with(|| site_store.get_user_posts_for_board(&clean_b));
                        entry.extend(site_store.get_user_posts_for_thread(&clean_b, child.thread_no));
                    }
                }
                _ => {}
            }
            per_site_board
        })
        .await
        .unwrap_or_default()
    }

    pub async fn download_thread_post_original(
        &self,
        board_code: String,
        thread_no: u64,
        op_time: u64,
        post: Post,
    ) -> (u64, Result<MediaKey, String>) {
        let p_key = post.stream_key();
        let from_ext = post.archive_media_url.is_some()
            || post.archive_thumb_url.is_some()
            || post.archive_media_unavailable;
        let save_store = self.media_save_archive_for_thread(&board_code, thread_no);
        match self
            .client
            .download_thread_post_original_with_fallback(
                &board_code,
                thread_no,
                op_time,
                &post,
                from_ext,
                save_store,
            )
            .await
        {
            Ok(key) => (p_key, Ok(key)),
            Err(e) => (p_key, Err(e.to_string())),
        }
    }

    pub fn load_media_clipboard_payload(&self, key: &MediaKey) -> Result<ClipboardPayload, String> {
        if !self.client.is_valid_media(self.archive_ref(), key) {
            return Err("Media file does not exist or is invalid".to_string());
        }

        let is_raster = key
            .extension()
            .map(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "gif" | "webp"
                )
            })
            .unwrap_or(false);

        if is_raster {
            let decoded = match key {
                MediaKey::Ephemeral(_) => self.client.get_private_media(key).and_then(|bytes| {
                    scry_plugin_sdk::media::decode_image_with_limits(
                        &bytes,
                        scry_plugin_sdk::media::MAX_DECODE_IMAGE_DIM,
                        scry_plugin_sdk::media::MAX_DECODE_ALLOC_BYTES,
                    )
                    .ok()
                }),
                MediaKey::Disk(path) => scry_plugin_sdk::media::decode_image_from_path_with_limits(
                    path,
                    scry_plugin_sdk::media::MAX_DECODE_IMAGE_DIM,
                    scry_plugin_sdk::media::MAX_DECODE_ALLOC_BYTES,
                )
                .ok(),
            };
            if let Some(dyn_img) = decoded {
                let rgba = dyn_img.to_rgba8();
                let width = rgba.width();
                let height = rgba.height();
                return Ok(ClipboardPayload::RgbaImage {
                    width,
                    height,
                    rgba: Arc::new(rgba.into_raw()),
                });
            }
        }

        let Some(disk_path) = key.as_disk_path() else {
            return Err("Cannot copy private non-raster media file path to clipboard".to_string());
        };

        Ok(ClipboardPayload::Files(vec![disk_path.to_path_buf()]))
    }

    pub async fn download_and_load_clipboard_media_payload(
        &self,
        board_code: String,
        thread_no: u64,
        op_time: u64,
        post: Post,
    ) -> (u64, Result<MediaKey, String>, Option<ClipboardPayload>) {
        let (post_no, result) = self
            .download_thread_post_original(board_code, thread_no, op_time, post)
            .await;
        let clipboard_payload = match &result {
            Ok(key) => {
                let key_cloned = key.clone();
                let scoped = self.clone();
                tokio::task::spawn_blocking(move || {
                    scoped.load_media_clipboard_payload(&key_cloned).ok()
                })
                .await
                .ok()
                .flatten()
            }
            Err(_) => None,
        };
        (post_no, result, clipboard_payload)
    }

    /// Reads raw bytes for an already-resolved [`MediaKey`] from disk or in-memory ephemeral storage.
    pub fn read_media_bytes(&self, key: &MediaKey) -> Result<Vec<u8>, String> {
        match key {
            MediaKey::Disk(path) => std::fs::read(path)
                .map_err(|e| format!("Failed to read media file {}: {e}", path.display())),
            MediaKey::Ephemeral(_) => self
                .client
                .get_private_media(key)
                .map(|bytes| bytes.as_ref().to_vec())
                .ok_or_else(|| "Ephemeral media bytes missing".to_string()),
        }
    }

    /// Reads original media bytes from local disk/ephemeral cache if already present, or fetches
    /// the original via this scoped repo (honoring `PrivateTab` and `RetentionPolicy` boundaries).
    pub async fn fetch_or_read_post_original_bytes(
        &self,
        board_code: String,
        thread_no: u64,
        op_time: u64,
        post: Post,
    ) -> Result<Vec<u8>, String> {
        if let Some(existing_key) = self.resolve_thread_media(&board_code, thread_no, &post) {
            let scoped = self.clone();
            if let Ok(Ok(bytes)) =
                tokio::task::spawn_blocking(move || scoped.read_media_bytes(&existing_key)).await
                && !bytes.is_empty()
            {
                return Ok(bytes);
            }
        }
        let (_, key_res) = self
            .download_thread_post_original(board_code, thread_no, op_time, post)
            .await;
        let key = key_res?;
        let scoped = self.clone();
        tokio::task::spawn_blocking(move || scoped.read_media_bytes(&key))
            .await
            .map_err(|e| format!("Media read task failed: {e}"))?
    }

    pub fn open_resolved_media_in_player(
        &self,
        key: &MediaKey,
        is_sandboxed: bool,
    ) -> Result<(), String> {
        let player = self
            .media_player
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        match key {
            MediaKey::Disk(disk_path) => player.play(&disk_path.to_string_lossy(), is_sandboxed),
            MediaKey::Ephemeral(_) => {
                let bytes = self
                    .client
                    .get_private_media(key)
                    .ok_or_else(|| "Ephemeral media bytes missing".to_string())?;
                open_ephemeral_media_player_with(&player, &bytes, key.extension(), is_sandboxed)
                    .map(|_| ())
            }
        }
    }

    /// Stages verified Soundpost companion audio (and private ephemeral media when needed) into
    /// owner-only `0600` temp files and launches `ExternalMediaPlayer::play_with_audio` (`mpv`).
    pub fn open_resolved_media_with_soundpost(
        &self,
        key: &MediaKey,
        audio_bytes: &[u8],
        audio_ext: &str,
        is_still_image: bool,
        is_sandboxed: bool,
    ) -> Result<(), String> {
        let player = self
            .media_player
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let audio_path =
            scry_plugin_sdk::stage_ephemeral_media_file(audio_bytes, Some(audio_ext), is_sandboxed)?;
        let (media_path, staged_ephemeral_media) = match key {
            MediaKey::Disk(disk_path) => (disk_path.clone(), false),
            MediaKey::Ephemeral(_) => {
                let bytes = match self.client.get_private_media(key) {
                    Some(b) => b,
                    None => {
                        let _ = std::fs::remove_file(&audio_path);
                        return Err("Ephemeral media bytes missing".to_string());
                    }
                };
                match scry_plugin_sdk::stage_ephemeral_media_file(
                    &bytes,
                    key.extension(),
                    is_sandboxed,
                ) {
                    Ok(p) => (p, true),
                    Err(e) => {
                        let _ = std::fs::remove_file(&audio_path);
                        return Err(e);
                    }
                }
            }
        };
        let res = player.play_with_audio(
            &media_path.to_string_lossy(),
            &audio_path.to_string_lossy(),
            is_still_image,
            is_sandboxed,
        );
        if res.is_err() {
            let _ = std::fs::remove_file(&audio_path);
            if staged_ephemeral_media {
                let _ = std::fs::remove_file(&media_path);
            }
        }
        res
    }

    /// Downloads and verifies Soundpost companion audio from an allowlisted HTTPS URL without
    /// sending any site cookies, enforcing `max_bytes`, per-hop redirect allowlist + SSRF checks
    /// (max 3 hops), and audio magic-byte validation, using [`scry_core::ProxyPolicy::system()`].
    pub async fn fetch_verified_soundpost_audio(
        url: &str,
        trusted_hosts: &[String],
        max_bytes: u64,
        allow_loopback_http: bool,
    ) -> Result<(Vec<u8>, &'static str), String> {
        Self::fetch_verified_soundpost_audio_with_proxy(
            url,
            trusted_hosts,
            max_bytes,
            allow_loopback_http,
            &scry_core::ProxyPolicy::system(),
        )
        .await
    }

    /// Downloads and verifies Soundpost companion audio using an explicit [`scry_core::ProxyPolicy`].
    pub async fn fetch_verified_soundpost_audio_with_proxy(
        url: &str,
        trusted_hosts: &[String],
        max_bytes: u64,
        allow_loopback_http: bool,
        proxy: &scry_core::ProxyPolicy,
    ) -> Result<(Vec<u8>, &'static str), String> {
        use crate::model::soundpost::{
            MAX_SOUNDPOST_REDIRECT_HOPS, validate_redirect_soundpost_url,
            validate_soundpost_url,
        };

        let mut current = validate_soundpost_url(url, trusted_hosts, allow_loopback_http)
            .map_err(|(_, reason)| reason)?;

        for hop in 0..=MAX_SOUNDPOST_REDIRECT_HOPS {
            let client = scry_plugin_sdk::http::build_public_cookieless_client_with_proxy(
                &current.normalized_url,
                std::time::Duration::from_secs(30),
                allow_loopback_http,
                "soundpost",
                proxy,
            )
            .await?;

            let started = std::time::Instant::now();
            scry_plugin_sdk::http::log_http_request("chan", "GET", &current.normalized_url, "soundpost");
            let mut resp = client
                .get(&current.normalized_url)
                .send()
                .await
                .map_err(|e| {
                    let redacted = scry_core::redact_proxy_error(&e.to_string(), &proxy.url);
                    let msg = format!("Soundpost audio request failed: {redacted}");
                    scry_plugin_sdk::http::log_http_error("chan", "GET", &current.normalized_url, &msg);
                    msg
                })?;
            scry_plugin_sdk::http::log_http_response(
                "chan",
                "GET",
                &current.normalized_url,
                resp.status().as_u16(),
                started.elapsed().as_millis(),
                resp.content_length().unwrap_or(0) as usize,
            );

            if resp.status().is_redirection() {
                if hop >= MAX_SOUNDPOST_REDIRECT_HOPS {
                    return Err(format!(
                        "Soundpost audio exceeded maximum {} redirects",
                        MAX_SOUNDPOST_REDIRECT_HOPS
                    ));
                }
                let loc = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "Soundpost redirect missing Location header".to_string())?;
                let base_url = reqwest::Url::parse(&current.normalized_url)
                    .map_err(|e| format!("Invalid soundpost base URL: {e}"))?;
                let resolved_next = base_url
                    .join(loc)
                    .map_err(|e| format!("Invalid soundpost redirect Location '{loc}': {e}"))?;
                current = validate_redirect_soundpost_url(
                    resolved_next.as_str(),
                    trusted_hosts,
                    allow_loopback_http,
                )
                .map_err(|(_, reason)| format!("Redirect blocked: {reason}"))?;
                continue;
            }

            if !resp.status().is_success() {
                return Err(format!(
                    "Soundpost audio HTTP {} from {}",
                    resp.status().as_u16(),
                    current.host
                ));
            }

            if let Some(cl) = resp.content_length()
                && cl > max_bytes
            {
                return Err(format!(
                    "Soundpost audio ({:.1} MiB) exceeds {} MiB safety limit",
                    cl as f64 / (1024.0 * 1024.0),
                    max_bytes / (1024 * 1024)
                ));
            }

            let mut buf = Vec::new();
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|e| format!("Failed reading soundpost audio stream: {e}"))?
            {
                if (buf.len() as u64).saturating_add(chunk.len() as u64) > max_bytes {
                    return Err(format!(
                        "Soundpost audio stream exceeded {} MiB safety limit",
                        max_bytes / (1024 * 1024)
                    ));
                }
                buf.extend_from_slice(&chunk);
            }

            let ext = scry_plugin_sdk::verify_audio_payload(&buf)?;
            return Ok((buf, ext));
        }

        Err("Soundpost redirect limit exceeded".to_string())
    }

    async fn read_response_bytes_capped(
        resp: reqwest::Response,
        max_bytes: usize,
        label: &str,
    ) -> Result<Vec<u8>, String> {
        scry_plugin_sdk::http::read_response_bytes_capped(resp, max_bytes, label).await
    }

    async fn build_extra_flags_http_client(
        url_str: &str,
        allow_loopback_http: bool,
        proxy: &scry_core::ProxyPolicy,
    ) -> Result<reqwest::Client, String> {
        use crate::model::extra_flags::EXTRA_FLAGS_REQUEST_TIMEOUT_SECS;

        scry_plugin_sdk::http::build_public_cookieless_client_with_proxy(
            url_str,
            std::time::Duration::from_secs(EXTRA_FLAGS_REQUEST_TIMEOUT_SECS),
            allow_loopback_http,
            "Extra Flags",
            proxy,
        )
        .await
    }

    /// Cookie-less batch fetch against `POST {api_base}/int/get_flags_api2.php` using
    /// [`scry_core::ProxyPolicy::system()`].
    pub async fn fetch_extra_flags_batch(
        api_base: &str,
        board: &str,
        post_nos: &[u64],
        allow_loopback_http: bool,
    ) -> Result<Vec<(u64, Vec<String>)>, String> {
        Self::fetch_extra_flags_batch_with_proxy(
            api_base,
            board,
            post_nos,
            allow_loopback_http,
            &scry_core::ProxyPolicy::system(),
        )
        .await
    }

    /// Cookie-less batch fetch against `POST {api_base}/int/get_flags_api2.php` with an explicit
    /// [`scry_core::ProxyPolicy`].
    pub async fn fetch_extra_flags_batch_with_proxy(
        api_base: &str,
        board: &str,
        post_nos: &[u64],
        allow_loopback_http: bool,
        proxy: &scry_core::ProxyPolicy,
    ) -> Result<Vec<(u64, Vec<String>)>, String> {
        use crate::model::extra_flags::{
            parse_get_flags_api2_response, validate_extra_flags_base_url,
        };

        if post_nos.is_empty() {
            return Ok(Vec::new());
        }
        let base = validate_extra_flags_base_url(api_base, allow_loopback_http)?;
        let url = format!("{base}/int/get_flags_api2.php");
        let client = Self::build_extra_flags_http_client(&url, allow_loopback_http, proxy).await?;
        let post_nrs_csv = post_nos
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let clean_board = board.trim().trim_matches('/').to_ascii_lowercase();
        let form_body = format!(
            "post_nrs={}&board={}",
            crate::model::extra_flags::percent_encode_path_segment(&post_nrs_csv),
            crate::model::extra_flags::percent_encode_path_segment(&clean_board),
        );
        let started = std::time::Instant::now();
        scry_plugin_sdk::http::log_http_request("chan", "POST", &url, "extra_flags_batch");
        let resp = client
            .post(&url)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form_body)
            .send()
            .await
            .map_err(|e| {
                let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy.url);
                let msg = format!("Extra Flags batch fetch failed: {safe_err}");
                scry_plugin_sdk::http::log_http_error("chan", "POST", &url, &msg);
                msg
            })?;
        let status_u16 = resp.status().as_u16();
        if !resp.status().is_success() {
            scry_plugin_sdk::http::log_http_response(
                "chan",
                "POST",
                &url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(format!("Extra Flags API returned HTTP {status_u16}"));
        }
        let bytes = Self::read_response_bytes_capped(resp, 4 * 1024 * 1024, "Extra Flags response")
            .await?;
        scry_plugin_sdk::http::log_http_response(
            "chan",
            "POST",
            &url,
            status_u16,
            started.elapsed().as_millis(),
            bytes.len(),
        );
        let text = String::from_utf8(bytes)
            .map_err(|e| format!("Extra Flags response is not valid UTF-8: {e}"))?;
        let rows = parse_get_flags_api2_response(&text)?;
        Ok(rows
            .into_iter()
            .map(|r| (r.post_no, r.region_chain))
            .collect())
    }

    /// Cookie-less submission against `POST {api_base}/int/post_flag_api2.php` (`regions[1..]`)
    /// using [`scry_core::ProxyPolicy::system()`].
    pub async fn submit_extra_flag(
        api_base: &str,
        board: &str,
        post_no: u64,
        full_region_chain: &[String],
        allow_loopback_http: bool,
    ) -> Result<(), String> {
        Self::submit_extra_flag_with_proxy(
            api_base,
            board,
            post_no,
            full_region_chain,
            allow_loopback_http,
            &scry_core::ProxyPolicy::system(),
        )
        .await
    }

    /// Cookie-less submission against `POST {api_base}/int/post_flag_api2.php` (`regions[1..]`)
    /// with an explicit [`scry_core::ProxyPolicy`].
    pub async fn submit_extra_flag_with_proxy(
        api_base: &str,
        board: &str,
        post_no: u64,
        full_region_chain: &[String],
        allow_loopback_http: bool,
        proxy: &scry_core::ProxyPolicy,
    ) -> Result<(), String> {
        use crate::model::extra_flags::{format_submit_regions, validate_extra_flags_base_url};

        let Some(regions_str) = format_submit_regions(full_region_chain) else {
            return Ok(());
        };
        let base = validate_extra_flags_base_url(api_base, allow_loopback_http)?;
        let url = format!("{base}/int/post_flag_api2.php");
        let client = Self::build_extra_flags_http_client(&url, allow_loopback_http, proxy).await?;
        let clean_board = board.trim().trim_matches('/').to_ascii_lowercase();
        let post_no_str = post_no.to_string();
        let form_body = format!(
            "post_nr={}&board={}&regions={}",
            crate::model::extra_flags::percent_encode_path_segment(&post_no_str),
            crate::model::extra_flags::percent_encode_path_segment(&clean_board),
            crate::model::extra_flags::percent_encode_path_segment(&regions_str),
        );
        let started = std::time::Instant::now();
        scry_plugin_sdk::http::log_http_request("chan", "POST", &url, "extra_flags_submit");
        let resp = client
            .post(&url)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form_body)
            .send()
            .await
            .map_err(|e| {
                let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy.url);
                let msg = format!("Extra Flag submit failed: {safe_err}");
                scry_plugin_sdk::http::log_http_error("chan", "POST", &url, &msg);
                msg
            })?;
        let status_u16 = resp.status().as_u16();
        scry_plugin_sdk::http::log_http_response(
            "chan",
            "POST",
            &url,
            status_u16,
            started.elapsed().as_millis(),
            0,
        );
        if !resp.status().is_success() {
            return Err(format!("Extra Flag submit returned HTTP {status_u16}"));
        }
        Ok(())
    }

    /// Fetches and caches a `16×11` Extra Flag PNG (verified PNG magic bytes, `0600` atomic write)
    /// using [`scry_core::ProxyPolicy::system()`].
    pub async fn fetch_extra_flag_png(
        assets_base: &str,
        cache_root: &std::path::Path,
        country_name: &str,
        chain: &[String],
        level_idx: usize,
        allow_loopback_http: bool,
    ) -> Result<Option<std::path::PathBuf>, String> {
        Self::fetch_extra_flag_png_with_proxy(
            assets_base,
            cache_root,
            country_name,
            chain,
            level_idx,
            allow_loopback_http,
            &scry_core::ProxyPolicy::system(),
        )
        .await
    }

    /// Fetches and caches a `16×11` Extra Flag PNG with an explicit [`scry_core::ProxyPolicy`].
    /// Returns `Ok(None)` when the remote server returns HTTP 404 (caller negative-caches the 404).
    pub async fn fetch_extra_flag_png_with_proxy(
        assets_base: &str,
        cache_root: &std::path::Path,
        country_name: &str,
        chain: &[String],
        level_idx: usize,
        allow_loopback_http: bool,
        proxy: &scry_core::ProxyPolicy,
    ) -> Result<Option<std::path::PathBuf>, String> {
        use crate::model::extra_flags::{
            build_flag_png_url, local_flag_png_path, validate_extra_flags_base_url,
        };

        let base = validate_extra_flags_base_url(assets_base, allow_loopback_http)?;
        let local_path = local_flag_png_path(cache_root, country_name, chain, level_idx)
            .ok_or_else(|| "Invalid Extra Flag segment for cache path".to_string())?;
        if local_path.is_file() {
            return Ok(Some(local_path));
        }
        let url = build_flag_png_url(&base, country_name, chain, level_idx)
            .ok_or_else(|| "Invalid Extra Flag segment for URL".to_string())?;
        let client = Self::build_extra_flags_http_client(&url, allow_loopback_http, proxy).await?;
        let started = std::time::Instant::now();
        scry_plugin_sdk::http::log_http_request("chan", "GET", &url, "extra_flags_png");
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| {
                let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy.url);
                let msg = format!("Extra Flag PNG fetch failed: {safe_err}");
                scry_plugin_sdk::http::log_http_error("chan", "GET", &url, &msg);
                msg
            })?;
        let status_u16 = resp.status().as_u16();
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            scry_plugin_sdk::http::log_http_response(
                "chan",
                "GET",
                &url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Ok(None);
        }
        if !resp.status().is_success() {
            scry_plugin_sdk::http::log_http_response(
                "chan",
                "GET",
                &url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(format!("Extra Flag PNG HTTP {status_u16}"));
        }
        let bytes =
            Self::read_response_bytes_capped(resp, 256 * 1024, "Extra Flag PNG").await?;
        scry_plugin_sdk::http::log_http_response(
            "chan",
            "GET",
            &url,
            status_u16,
            started.elapsed().as_millis(),
            bytes.len(),
        );
        let fmt = scry_plugin_sdk::verify_media_payload(&bytes, None)?;
        if fmt != scry_plugin_sdk::SniffedMediaFormat::Png {
            return Err(format!("Extra Flag asset is not PNG (got {fmt:?})"));
        }
        scry_plugin_sdk::write_atomic_0600(&local_path, &bytes)?;
        Ok(Some(local_path))
    }

    /// Fetches and caches a `flag_list.txt` subdivision list (returns empty `Vec` on HTTP 404)
    /// using [`scry_core::ProxyPolicy::system()`].
    pub async fn fetch_extra_flag_list(
        assets_base: &str,
        cache_root: &std::path::Path,
        path_segments: &[String],
        allow_loopback_http: bool,
    ) -> Result<Vec<String>, String> {
        Self::fetch_extra_flag_list_with_proxy(
            assets_base,
            cache_root,
            path_segments,
            allow_loopback_http,
            &scry_core::ProxyPolicy::system(),
        )
        .await
    }

    /// Fetches and caches a `flag_list.txt` subdivision list with an explicit
    /// [`scry_core::ProxyPolicy`].
    pub async fn fetch_extra_flag_list_with_proxy(
        assets_base: &str,
        cache_root: &std::path::Path,
        path_segments: &[String],
        allow_loopback_http: bool,
        proxy: &scry_core::ProxyPolicy,
    ) -> Result<Vec<String>, String> {
        use crate::model::extra_flags::{
            build_flag_list_url, local_flag_list_path, parse_flag_list_txt,
            validate_extra_flags_base_url,
        };

        let base = validate_extra_flags_base_url(assets_base, allow_loopback_http)?;
        let local_path = local_flag_list_path(cache_root, path_segments)
            .ok_or_else(|| "Invalid Extra Flag path segments".to_string())?;
        if let Ok(cached) = std::fs::read_to_string(&local_path) {
            return Ok(parse_flag_list_txt(&cached));
        }
        let url = build_flag_list_url(&base, path_segments)
            .ok_or_else(|| "Invalid Extra Flag list URL".to_string())?;
        let client = Self::build_extra_flags_http_client(&url, allow_loopback_http, proxy).await?;
        let started = std::time::Instant::now();
        scry_plugin_sdk::http::log_http_request("chan", "GET", &url, "extra_flags_list");
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| {
                let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy.url);
                let msg = format!("Extra Flag list fetch failed: {safe_err}");
                scry_plugin_sdk::http::log_http_error("chan", "GET", &url, &msg);
                msg
            })?;
        let status_u16 = resp.status().as_u16();
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            scry_plugin_sdk::http::log_http_response(
                "chan",
                "GET",
                &url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Ok(Vec::new());
        }
        if !resp.status().is_success() {
            scry_plugin_sdk::http::log_http_response(
                "chan",
                "GET",
                &url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(format!("Extra Flag list HTTP {status_u16}"));
        }
        let bytes =
            Self::read_response_bytes_capped(resp, 2 * 1024 * 1024, "Extra Flag list").await?;
        scry_plugin_sdk::http::log_http_response(
            "chan",
            "GET",
            &url,
            status_u16,
            started.elapsed().as_millis(),
            bytes.len(),
        );
        let text = String::from_utf8(bytes)
            .map_err(|e| format!("Extra Flag list is not valid UTF-8: {e}"))?;
        let _ = scry_plugin_sdk::write_atomic_0600(&local_path, text.as_bytes());
        Ok(parse_flag_list_txt(&text))
    }

    pub async fn download_and_open_video(
        &self,
        board_code: String,
        thread_no: u64,
        op_time: u64,
        post: Post,
        is_sandboxed: bool,
    ) -> (u64, Result<MediaKey, String>) {
        let (post_no, result) = self
            .download_thread_post_original(board_code, thread_no, op_time, post)
            .await;
        if let Ok(ref key) = result {
            let _ = self.open_resolved_media_in_player(key, is_sandboxed);
        }
        (post_no, result)
    }

    pub async fn fetch_captcha_prompt(
        &self,
        board: &str,
        thread_no: u64,
        ticket: Option<&str>,
    ) -> FetchedCaptchaPrompt {
        match self.client.site.dialect {
            ChanDialect::LynxChan => {
                FetchedCaptchaPrompt::LynxChan(self.fetch_lynxchan_captcha().await)
            }
            ChanDialect::FourChan => FetchedCaptchaPrompt::FourChan(
                self.fetch_captcha_with_ticket(board, thread_no, ticket)
                    .await,
            ),
            ChanDialect::UmiGalaxy => FetchedCaptchaPrompt::Unsupported(
                "Umi Galaxy is read-only; posting and CAPTCHA are unsupported.".to_string(),
            ),
        }
    }

    pub async fn fetch_captcha_with_ticket(
        &self,
        board: &str,
        thread_no: u64,
        ticket: Option<&str>,
    ) -> Result<CaptchaChallenge, String> {
        self.client
            .fetch_captcha_with_ticket(board, thread_no, ticket)
            .await
    }

    pub async fn fetch_lynxchan_captcha(
        &self,
    ) -> Result<crate::model::api::ImageTextCaptcha, crate::model::api::PostWriteError> {
        self.client.fetch_lynxchan_captcha().await
    }

    pub async fn solve_lynxchan_captcha(
        &self,
        captcha_id: &str,
        answer: &str,
    ) -> Result<Vec<String>, crate::model::api::PostWriteError> {
        self.client.solve_lynxchan_captcha(captcha_id, answer).await
    }

    pub async fn renew_lynxchan_bypass(
        &self,
        captcha_answer: &str,
    ) -> Result<crate::model::api::BypassRenewOutcome, crate::model::api::PostWriteError> {
        self.client.renew_lynxchan_bypass(captcha_answer).await
    }

    pub async fn submit_post_structured(
        &self,
        post_req: &PostSubmissionRequest,
    ) -> Result<PostSubmissionOutcome, crate::model::api::PostWriteError> {
        self.client.submit_post_structured(post_req).await
    }

    pub async fn submit_post(
        &self,
        post_req: &PostSubmissionRequest,
    ) -> Result<PostSubmissionOutcome, String> {
        self.client.submit_post(post_req).await
    }

    pub async fn authenticate_pass(
        &self,
        token: &str,
        pin: &str,
    ) -> Result<PassAuthOutcome, String> {
        self.client.authenticate_pass(token, pin).await
    }

    pub async fn delete_post_in_thread(
        &self,
        del_req: &DeletePostRequest,
        thread_no: Option<u64>,
    ) -> Result<(), String> {
        let eff_thread_no = thread_no.or(del_req.thread_no).or_else(|| {
            if let RepoStorageScope::Public { archive, caches } = &self.storage {
                let clean_b = ArchiveStore::clean_board(&del_req.board);
                let sid = archive.site_id();
                caches
                    .read()
                    .ok()
                    .and_then(|g| {
                        g.post_to_thread
                            .get(&(sid.clone(), clean_b.clone(), del_req.post_no))
                            .copied()
                    })
                    .or_else(|| archive.lookup_thread_no_for_post(&clean_b, del_req.post_no))
            } else {
                None
            }
        });
        self.client
            .delete_post_in_thread(del_req, eff_thread_no)
            .await
    }

    pub async fn delete_post(&self, del_req: &DeletePostRequest) -> Result<(), String> {
        self.delete_post_in_thread(del_req, None).await
    }
}

/// Merges per-board [`CatalogThread`] lists for a single-site `MultiBoard`, stamping `(site_id, origin_board)`,
/// deduplicating `(origin_board, thread_no)`, and sorting by bump timestamp (`last_modified`) descending.
pub fn merge_and_bump_sort_multiboard_catalog(
    per_board: impl IntoIterator<Item = (String, Vec<CatalogThread>)>,
    site_id: &SiteId,
) -> Vec<CatalogThread> {
    let mut seen: HashSet<(String, u64)> = HashSet::new();
    let mut merged: Vec<CatalogThread> = Vec::new();
    for (board, threads) in per_board {
        let clean_b = ArchiveStore::clean_board(&board);
        for mut ct in threads {
            let eff_b = if let Some(ref ob) = ct.origin_board
                && !ob.is_empty()
            {
                ArchiveStore::clean_board(ob)
            } else {
                clean_b.clone()
            };
            if eff_b.is_empty() || ct.no == 0 || !seen.insert((eff_b.clone(), ct.no)) {
                continue;
            }
            ct.site_id = Some(site_id.clone());
            ct.origin_board = Some(eff_b);
            merged.push(ct);
        }
    }
    merged.sort_by_key(|ct| {
        std::cmp::Reverse((ct.last_modified.unwrap_or(ct.time), ct.time, ct.no))
    });
    merged
}

/// Synthesizes a paginated `IndexPage` (`15` threads per page) from bump-sorted [`CatalogThread`]s
/// and their `last_replies` preview posts.
pub fn synthesize_multiboard_index_page(sorted_catalog: &[CatalogThread], page: u32) -> IndexPage {
    const PER_PAGE: usize = 15;
    let start = (page.max(1) as usize)
        .saturating_sub(1)
        .saturating_mul(PER_PAGE);
    if start >= sorted_catalog.len() {
        return IndexPage {
            threads: Vec::new(),
        };
    }
    let end = start.saturating_add(PER_PAGE).min(sorted_catalog.len());
    let threads = sorted_catalog[start..end]
        .iter()
        .map(|ct| {
            let pt = ct.to_page_thread(ct.effective_board(""));
            pt.warm_index();
            pt
        })
        .collect();
    IndexPage { threads }
}

/// Maintenance authority over `ArchiveStore` and `ChanClient` for CLI `download`, `screenshot`
/// preparation, `rescan`, `rebuild-db`, and local archive management.
#[derive(Debug, Clone)]
pub struct MaintenanceRepo {
    repo: ChanRepository,
}

impl MaintenanceRepo {
    pub fn for_site(&self, site_id: &SiteId) -> Self {
        Self {
            repo: self.repo.for_site(site_id),
        }
    }

    pub fn storage_dir(&self) -> &Path {
        self.repo.archive.storage_dir()
    }

    pub fn upsert_extra_flags(&self, site: &str, board: &str, entries: &[(u64, String)]) {
        if let Ok(db) = self.repo.archive.open_db() {
            let _ = db.upsert_extra_flags(site, board, entries);
        }
    }

    pub fn get_extra_flags_for_posts(
        &self,
        site: &str,
        board: &str,
        post_nos: &[u64],
    ) -> HashMap<u64, Vec<String>> {
        if !self.repo.archive.has_archive_db() {
            return HashMap::new();
        }
        self.repo
            .archive
            .open_db()
            .map(|db| db.get_extra_flags_for_posts(site, board, post_nos))
            .unwrap_or_default()
    }

    pub fn archive(&self) -> &ArchiveStore {
        &self.repo.archive
    }

    pub fn mark_media_updated(&self) {
        self.repo.client.mark_media_updated(Some(&self.repo.archive));
    }

    pub fn is_valid_media_key(&self, key: &MediaKey) -> bool {
        self.repo.client.is_valid_media(Some(&self.repo.archive), key)
    }

    pub async fn download_thread_post_original_with_fallback(
        &self,
        board_code: &str,
        thread_no: u64,
        op_time: u64,
        post: &Post,
        from_ext_archive: bool,
    ) -> Result<MediaKey, String> {
        self.repo
            .client
            .download_thread_post_original_with_fallback(
                board_code,
                thread_no,
                op_time,
                post,
                from_ext_archive,
                Some(&self.repo.archive),
            )
            .await
            .map_err(|e| e.to_string())
    }

    pub fn invalidate_negative_caches(&self) {
        self.repo.archive.invalidate_negative_caches();
    }

    pub fn warm_thread_media(&self, board: &str, thread_no: u64, thread: &Thread) {
        self.repo
            .archive
            .warm_thread_media_cache(board, thread_no, thread);
    }

    pub fn warm_archive_records_media(&self, records: &[ArchivedThreadRecord]) {
        self.repo.archive.warm_archive_records_media_cache(records);
    }

    pub fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
        ArchiveStore::write_atomic(dest, bytes)
    }

    pub fn rescan_archive(&self, clean_rebuild: bool) -> Result<ScanReport, String> {
        self.repo.archive.rescan_archive(clean_rebuild)
    }

    pub fn list_indexed_threads_filtered(
        &self,
        site: Option<&str>,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<crate::model::archive_store::FilteredArchiveListing, String> {
        let (threads, sites, boards) = self
            .repo
            .archive
            .list_indexed_threads_filtered(site, board, limit, offset)?;
        self.repo.archive.warm_archive_records_media_cache(&threads);
        Ok((threads, sites, boards))
    }

    pub fn list_indexed_threads(
        &self,
        board: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<(Vec<ArchivedThreadRecord>, Vec<String>), String> {
        let (threads, _sites, boards) =
            self.list_indexed_threads_filtered(None, board, limit, offset)?;
        Ok((threads, boards))
    }

    pub fn rescan_and_list_indexed_threads_filtered(
        &self,
        site: Option<&str>,
        board: Option<&str>,
        clean_rebuild: bool,
    ) -> Result<crate::model::archive_store::FilteredArchiveRescanListing, String> {
        let (report, threads, sites, boards) = self
            .repo
            .archive
            .rescan_and_list_indexed_threads_filtered(site, board, clean_rebuild)?;
        self.repo.archive.warm_archive_records_media_cache(&threads);
        Ok((report, threads, sites, boards))
    }

    pub fn rescan_and_list_indexed_threads(
        &self,
        board: Option<&str>,
        clean_rebuild: bool,
    ) -> Result<(ScanReport, Vec<ArchivedThreadRecord>, Vec<String>), String> {
        let (report, threads, _sites, boards) =
            self.rescan_and_list_indexed_threads_filtered(None, board, clean_rebuild)?;
        Ok((report, threads, boards))
    }

    pub fn delete_thread_for_site(&self, site: &str, board: &str, thread_no: u64) {
        let sid = SiteId::parse(site).unwrap_or_else(|| self.repo.archive.site_id().clone());
        self.repo
            .archive
            .delete_thread_for_site(sid.as_str(), board, thread_no);
        self.repo
            .public_caches
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .evict_thread(&sid, board, thread_no);
    }

    pub fn delete_thread(&self, board: &str, thread_no: u64) {
        let sid = self.repo.archive.site_id().clone();
        self.delete_thread_for_site(sid.as_str(), board, thread_no);
    }

    /// Resolves `(board, post_no)` to its parent `thread_no` consulting `ArchiveStore` (when
    /// `consult_local_store` is `true`) and enabled `ExternalArchive` providers.
    pub async fn resolve_post_thread_no(
        &self,
        board: &str,
        post_no: u64,
        consult_local_store: bool,
    ) -> Result<u64, String> {
        let lookup_store = consult_local_store.then_some(&self.repo.archive);
        self.repo
            .client
            .resolve_post_thread_no(board, post_no, lookup_store, RequestPriority::Interactive)
            .await
            .map_err(|e| format!("Failed to resolve post /{}/#{}: {}", board, post_no, e))
    }

    /// Downloads a thread's JSON, all thumbnails, flags, and all original media into `ArchiveStore`
    /// and synchronizes `archive.db` (`FullMediaArchive`).
    pub async fn download_thread_archive(
        &self,
        board_code: &str,
        thread_no: u64,
    ) -> Result<(Thread, usize, usize, PathBuf), String> {
        let clean_board = ArchiveStore::clean_board(board_code);
        let store = &self.repo.archive;
        let client = &self.repo.client;
        client.set_archive_settings(scry_core::ArchiveSettings {
            retention_policy: scry_core::RetentionPolicy::ArchiveEverything,
            ..client.archive_settings()
        });

        let mut thread = client
            .fetch_thread(&clean_board, thread_no, Some(store))
            .await
            .map_err(|e| format!("Failed to fetch thread /{}/{}: {}", clean_board, thread_no, e))?;

        let op_time = thread.op().map(|op| op.time).unwrap_or(0);
        let op_title = thread
            .op()
            .and_then(|op| op.clean_sub().or_else(|| op.clean_com()));
        let thread_dir = store
            .ensure_thread_dir(&clean_board, op_time, thread_no, op_title.as_deref())
            .unwrap_or_else(|_| store.thread_dir(&clean_board, op_time, thread_no));

        let from_ext_archive = thread.external_archive_source.is_some();
        let media_post_indices: Vec<usize> = thread
            .posts
            .iter()
            .enumerate()
            .filter_map(|(idx, p)| p.has_file().then_some(idx))
            .collect();

        let mut thumbnails_downloaded = 0usize;
        for &idx in &media_post_indices {
            let post = &thread.posts[idx];
            let eff_b = ArchiveStore::clean_board(post.effective_board(&clean_board));
            for att in post.effective_attachments().iter() {
                let res = if att.index == 0 {
                    client
                        .download_thread_post_thumbnail(
                            &eff_b,
                            thread_no,
                            op_time,
                            post,
                            from_ext_archive,
                            Some(store),
                        )
                        .await
                } else {
                    let t_url = att.resolved_thumb_url(&client.site, &eff_b, post.custom_spoiler);
                    let canonical_stem = att.thumb_stem();
                    let stem = store.format_attachment_thumb_stem(post.no, att);
                    let ext_opt = [".jpg", ".webp", ".png", ".gif", ".bmp"]
                        .into_iter()
                        .find(|ext| t_url.to_ascii_lowercase().ends_with(ext));
                    let fname = match ext_opt {
                        Some(ext) => format!("{stem}{ext}"),
                        None => stem.clone(),
                    };
                    let dl_res = client
                        .download_and_save_thumbnail(
                            &eff_b,
                            thread_no,
                            op_time,
                            &t_url,
                            &fname,
                            Some(store),
                        )
                        .await;
                    if let Ok(MediaKey::Disk(ref written)) = dl_res
                        && stem != canonical_stem
                    {
                        store.record_media_alias(&thread_dir, &canonical_stem, written);
                    }
                    dl_res
                };
                match res {
                    Ok(_) => thumbnails_downloaded += 1,
                    Err(e) => {
                        tracing::warn!(post = post.no, error = %e, "failed downloading thumbnail")
                    }
                }
            }
            if !from_ext_archive {
                if let Some(ref f_override) = post.flag_url_override {
                    let _ = client
                        .download_and_save_flag_with_url(f_override, Some(f_override), Some(store))
                        .await;
                } else if let Some(ref code) = post.country {
                    let _ = client.download_and_save_flag(code, Some(store)).await;
                }
            }
        }

        let mut originals_downloaded = 0usize;
        let mut marked_unavailable = false;
        let total = media_post_indices.len();
        for (i, &idx) in media_post_indices.iter().enumerate() {
            let post = thread.posts[idx].clone();
            let eff_b = ArchiveStore::clean_board(post.effective_board(&clean_board));
            for att in post.effective_attachments().iter() {
                if store
                    .get_existing_attachment_media_for_post(
                        &eff_b, thread_no, post.time, post.no, att,
                    )
                    .is_some()
                {
                    originals_downloaded += 1;
                    continue;
                }
                let canonical_fname = att.original_filename();
                let filename = store.format_attachment_filename(post.no, att);
                let res = if att.index == 0 {
                    client
                        .download_thread_post_original_with_fallback(
                            &eff_b,
                            thread_no,
                            op_time,
                            &post,
                            from_ext_archive,
                            Some(store),
                        )
                        .await
                } else {
                    let orig_url = att.resolved_original_url(&client.site, &eff_b);
                    let expected_dig =
                        crate::model::api::ChanClient::expected_original_digest_for_attachment(att);
                    let dl_res = client
                        .download_and_save_original_with_digest(
                            &eff_b,
                            thread_no,
                            op_time,
                            &orig_url,
                            &filename,
                            Some(store),
                            expected_dig.as_ref(),
                        )
                        .await;
                    if let Ok(MediaKey::Disk(ref written)) = dl_res
                        && filename != canonical_fname
                    {
                        store.record_media_alias(&thread_dir, &canonical_fname, written);
                    }
                    dl_res
                };
                match res {
                    Ok(_) => {
                        tracing::info!(
                            index = i + 1,
                            total,
                            file = %filename,
                            "downloaded original media file"
                        );
                        originals_downloaded += 1;
                    }
                    Err(e) => {
                        if from_ext_archive && att.index == 0 {
                            thread.posts[idx].archive_media_unavailable = true;
                            marked_unavailable = true;
                        }
                        tracing::error!(
                            index = i + 1,
                            total,
                            file = %filename,
                            error = %e,
                            "failed downloading original media file"
                        );
                    }
                }
            }
        }

        if marked_unavailable {
            let _ = store.save_thread(&clean_board, thread_no, &thread);
        }
        store.warm_thread_media_cache(&clean_board, thread_no, &thread);
        store.sync_thread_in_db(&clean_board, thread_no);
        Ok((
            thread,
            thumbnails_downloaded,
            originals_downloaded,
            thread_dir,
        ))
    }

    /// Fetches `thread` and ensures all required thumbnails (and optional expanded original images)
    /// are downloaded into this `MaintenanceRepo`'s `ArchiveStore` for CLI `screenshot` rendering.
    #[allow(clippy::too_many_arguments)]
    pub async fn prepare_screenshot_thread_and_media(
        &self,
        clean_board: &str,
        thread_no: u64,
        posts: &[u64],
        mode: crate::model::session::ThreadViewMode,
        expand_images: bool,
        width: u32,
        filename_cfg: &scry_core::ScreenshotFilenameConfig,
        persist_unavailable_flags: bool,
    ) -> Result<Thread, String> {
        let store = &self.repo.archive;
        let client = &self.repo.client;
        let mut thread = client
            .fetch_thread(clean_board, thread_no, Some(store))
            .await
            .map_err(|e| format!("Failed to fetch thread /{}/{}: {}", clean_board, thread_no, e))?;

        let op_time = thread.op().map(|op| op.time).unwrap_or(0);
        let from_ext_archive = thread.external_archive_source.is_some();
        let mut marked_unavailable = false;

        let (session, tab_kind, plan) = TabSession::from_cli_screenshot_request_with_config(
            clean_board,
            thread_no,
            thread.clone(),
            posts,
            mode,
            expand_images,
            width as f32,
            filename_cfg,
        )?;

        for post in session.required_media_posts(&tab_kind, &plan) {
            if store
                .resolve_thread_thumbnail(clean_board, thread_no, &post)
                .is_none()
            {
                let _ = client
                    .download_thread_post_thumbnail(
                        clean_board,
                        thread_no,
                        op_time,
                        &post,
                        from_ext_archive,
                        Some(store),
                    )
                    .await;
            }

            if expand_images
                && !post.is_video()
                && store
                    .get_existing_thread_media(clean_board, thread_no, &post)
                    .is_none()
                && client
                    .download_thread_post_original_with_fallback(
                        clean_board,
                        thread_no,
                        op_time,
                        &post,
                        from_ext_archive,
                        Some(store),
                    )
                    .await
                    .is_err()
                && from_ext_archive
                && let Some(tp) = thread
                    .posts
                    .iter_mut()
                    .find(|p| p.stream_key() == post.stream_key())
            {
                tp.archive_media_unavailable = true;
                marked_unavailable = true;
            }
        }

        if marked_unavailable && persist_unavailable_flags {
            let _ = store.save_thread(clean_board, thread_no, &thread);
        }
        store.warm_thread_media_cache(clean_board, thread_no, &thread);
        Ok(thread)
    }
}

#[cfg(test)]
mod stale_refresh_tests {
    use super::*;
    use scry_core::TestSandbox;

    #[test]
    fn test_is_cached_page_stale_behavior() {
        let now = 1_750_000_000_i64;
        // 0 = Off / manual refresh only -> never stale, even if timestamp is None or ancient
        assert!(!is_cached_page_stale(None, 0, now));
        assert!(!is_cached_page_stale(Some(0), 0, now));
        assert!(!is_cached_page_stale(Some(now - 999_999), 0, now));

        // Non-zero threshold: None timestamp is treated as stale
        assert!(is_cached_page_stale(None, 15, now));

        // Fresh vs exact boundary vs stale
        assert!(!is_cached_page_stale(Some(now - 14 * 60 - 59), 15, now));
        assert!(is_cached_page_stale(Some(now - 15 * 60), 15, now));
        assert!(is_cached_page_stale(Some(now - 30 * 60), 15, now));

        // Future timestamp (clock skew) is not stale
        assert!(!is_cached_page_stale(Some(now + 600), 15, now));
    }

    #[test]
    fn test_cached_board_and_catalog_respect_stale_after_mins() {
        let sandbox = TestSandbox::new("chan_stale_cache");
        let archive = ArchiveStore::new(sandbox.path().to_path_buf());
        let client = ChanClient::new(ChanSite::four_chan());
        let repo = ChanRepository::new(client, archive.clone());
        let scoped = repo.scoped_for_site(&SiteId::four_chan(), false);

        let index_json = r#"{"threads":[{"posts":[{"no":1001,"now":"01/01/25(Wed)00:00:00","name":"Anonymous","sub":"Cached OP","com":"Hello cached index","time":1735689600,"resto":0}]}]}"#;
        let catalog_json = r#"[{"page":1,"threads":[{"no":1001,"now":"01/01/25(Wed)00:00:00","name":"Anonymous","sub":"Cached Cat","com":"Hello cached catalog","time":1735689600,"replies":2,"images":1}]}]"#;

        archive.save_cached_file("g", "index_page_1.json", index_json);
        archive.save_cached_file("g", "catalog.json", catalog_json);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        // 1. Default stale_after_mins == 0 -> CachedDisk with needs_remote_catchup: false
        let (board_phase_off, board_res_off) =
            rt.block_on(scoped.load_board_cached_or_remote("g", 1, 0));
        assert_eq!(
            board_phase_off,
            IngestionPhase::CachedDisk {
                needs_remote_catchup: false
            }
        );
        let board_off = board_res_off.expect("cached board should load");
        assert!(board_off.refreshed_at_unix.is_some());

        let (cat_phase_off, cat_res_off) =
            rt.block_on(scoped.load_catalog_cached_or_remote("g", 0));
        assert_eq!(
            cat_phase_off,
            IngestionPhase::CachedDisk {
                needs_remote_catchup: false
            }
        );
        let cat_off = cat_res_off.expect("cached catalog should load");
        assert!(cat_off.refreshed_at_unix.is_some());

        // 2. Fresh file with stale_after_mins == 60 -> still needs_remote_catchup: false
        let (board_phase_fresh, _) =
            rt.block_on(scoped.load_board_cached_or_remote("g", 1, 60));
        assert_eq!(
            board_phase_fresh,
            IngestionPhase::CachedDisk {
                needs_remote_catchup: false
            }
        );
        let (cat_phase_fresh, _) =
            rt.block_on(scoped.load_catalog_cached_or_remote("g", 60));
        assert_eq!(
            cat_phase_fresh,
            IngestionPhase::CachedDisk {
                needs_remote_catchup: false
            }
        );

        // 3. Backdate cached files by 2 hours -> stale_after_mins == 0 STILL false, stale_after_mins == 30 -> true!
        let two_hours_ago =
            std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
        for fname in ["index_page_1.json", "catalog.json"] {
            let p = archive.cached_file_path("g", fname);
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(two_hours_ago)
                .unwrap();
        }

        let (board_phase_old_off, _) =
            rt.block_on(scoped.load_board_cached_or_remote("g", 1, 0));
        assert_eq!(
            board_phase_old_off,
            IngestionPhase::CachedDisk {
                needs_remote_catchup: false
            }
        );
        let (board_phase_stale, board_res_stale) =
            rt.block_on(scoped.load_board_cached_or_remote("g", 1, 30));
        assert_eq!(
            board_phase_stale,
            IngestionPhase::CachedDisk {
                needs_remote_catchup: true
            }
        );
        assert!(board_res_stale.unwrap().refreshed_at_unix.is_some());

        let (cat_phase_stale, cat_res_stale) =
            rt.block_on(scoped.load_catalog_cached_or_remote("g", 30));
        assert_eq!(
            cat_phase_stale,
            IngestionPhase::CachedDisk {
                needs_remote_catchup: true
            }
        );
        assert!(cat_res_stale.unwrap().refreshed_at_unix.is_some());
    }
}
