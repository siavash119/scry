use super::external_archive::{
    ExternalArchiveProvider, FoolFuukaPostLookup, default_external_archive_providers,
    parse_foolfuuka_post_response, parse_foolfuuka_thread_response,
};
use super::post::Post;
use super::rate_limiter::{CoalesceThreadKey, InflightThreadHandle};
pub use super::rate_limiter::{RateLimitConfig, RateLimitOrigin, RateLimiter, RequestPriority};
use super::{
    parse_archive, parse_boards, parse_catalog, parse_index_page, parse_thread, ApiError, Archive,
    BoardsResponse, CatalogPage, CatalogResponse, ChanSite, IndexPage, Thread,
};
use crate::model::archive_store::{ArchiveStore, VALID_1X1_JPEG, VALID_1X1_PNG};
use bough_core::MediaKey;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

fn fallback_background_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RT: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        let worker_threads = bough_runtime::default_io_worker_threads();
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(worker_threads)
            .thread_name("chan-client-bg")
            .enable_all()
            .build()
            .ok()
    })
    .as_ref()
}

/// Shared in-memory byte map for ephemeral private-tab media (`MediaKey::Ephemeral` keys),
/// matching `bough_iced::SharedPrivateBytes` without introducing any GUI dependency.
pub type EphemeralMediaBytes = Arc<RwLock<HashMap<String, Arc<Vec<u8>>>>>;

#[derive(Debug, Default)]
struct DownloadTracker {
    active_count: AtomicUsize,
    media_updated: AtomicBool,
    media_notify: Arc<tokio::sync::Notify>,
    in_flight: Mutex<HashSet<MediaKey>>,
}

pub const FIXTURE_INDEX_PAGE: &str = include_str!("../../../../../tests/fixtures/index_page.json");
pub const FIXTURE_THREAD: &str = include_str!("../../../../../tests/fixtures/thread.json");
pub const FIXTURE_THREAD_110111460: &str =
    include_str!("../../../../../tests/fixtures/thread_110111460.json");
pub const FIXTURE_CATALOG: &str = include_str!("../../../../../tests/fixtures/catalog.json");
pub const FIXTURE_BOARDS: &str = include_str!("../../../../../tests/fixtures/boards.json");
pub const FIXTURE_ARCHIVE: &str = include_str!("../../../../../tests/fixtures/archive.json");

#[derive(Debug, Clone)]
pub enum TransportOutcome {
    NotModified,
    Ok(String),
    NotFound,
    RateLimited(String),
    CloudflareChallenge {
        domain: String,
        url: String,
        status: u16,
    },
    Unavailable,
}

#[derive(Debug, Clone)]
enum HttpTransport {
    Reqwest(reqwest::Client),
    Fixture,
}

#[derive(Debug, Clone, Copy)]
enum ThreadFetchGoal {
    Standard,
    CrossQuote {
        target_post_key: u64,
        force_refresh: bool,
    },
}

/// Instance-owned imageboard client parameterized over [`ChanSite`], [`HttpTransport`]
/// (`Reqwest` vs offline `Fixture`), origin-scoped [`bough_runtime::SharedCookieStore`],
/// in-flight download tracking, and ephemeral private-tab media bytes.
#[derive(Debug, Clone)]
pub struct ChanClient {
    transport: HttpTransport,
    pub site: ChanSite,
    tracker: Arc<DownloadTracker>,
    private_bytes: EphemeralMediaBytes,
    rate_limiter: Arc<RateLimiter>,
    external_archives: Arc<RwLock<Vec<ExternalArchiveProvider>>>,
    auto_archive: Arc<AtomicBool>,
    cookie_store: bough_runtime::SharedCookieStore,
    default_user_agent: Arc<RwLock<String>>,
    use_account_cookies_in_private_tabs: Arc<AtomicBool>,
    is_sandboxed: Arc<AtomicBool>,
    is_private_scope: bool,
}

/// Helper to log outgoing HTTP requests with tracing.
pub fn log_web_request(method: &str, url: &str) {
    tracing::info!(method, url, "HTTP REQ");
}

/// Helper to log HTTP responses with tracing, showing detailed error info on failure.
pub fn log_web_response(method: &str, url: &str, status: reqwest::StatusCode) {
    if status.is_success() || status == reqwest::StatusCode::NOT_MODIFIED {
        tracing::info!(method, url, status = %status, "HTTP RES");
    } else {
        let reason = match status.as_u16() {
            403 => "403 Forbidden (Cloudflare protection / IP block)",
            404 => "404 Not Found (Thread / resource deleted or pruned)",
            429 => "429 Too Many Requests (Rate limited by server)",
            500 => "500 Internal Server Error (Server-side crash)",
            502 => "502 Bad Gateway (Upstream server unreachable)",
            503 => "503 Service Unavailable (Cloudflare challenge or server maintenance)",
            _ => status.canonical_reason().unwrap_or("HTTP error"),
        };
        tracing::warn!(
            method,
            url,
            status = %status,
            reason,
            "HTTP response error"
        );
    }
}

/// Helper to log HTTP request errors with tracing with rich diagnostic details.
pub fn log_web_error(method: &str, url: &str, err: &reqwest::Error) {
    let mut details = Vec::new();

    if let Some(status) = err.status() {
        let reason = match status.as_u16() {
            403 => "403 Forbidden (Cloudflare protection / IP block)",
            404 => "404 Not Found (Thread / resource deleted or pruned)",
            429 => "429 Too Many Requests (Rate limited by server)",
            500 => "500 Internal Server Error (Server-side crash)",
            502 => "502 Bad Gateway (Upstream server unreachable)",
            503 => "503 Service Unavailable (Cloudflare challenge or server maintenance)",
            _ => status.canonical_reason().unwrap_or("HTTP error"),
        };
        details.push(format!("status: {} ({})", status, reason));
    }

    if err.is_timeout() {
        details.push("category: Timeout (connection or read deadline exceeded)".to_string());
    } else if err.is_connect() {
        details.push(
            "category: Connection Failure (DNS resolution failed or host unreachable)".to_string(),
        );
    } else if err.is_decode() {
        details.push("category: Decode Error (unable to decode response payload)".to_string());
    } else if err.is_body() {
        details.push("category: Body Error (error reading streaming payload bytes)".to_string());
    } else if err.is_request() {
        details.push("category: Request Error (invalid URL or malformed headers)".to_string());
    }

    details.push(format!("error: \"{}\"", err));

    let mut curr = std::error::Error::source(err);
    let mut depth = 1;
    while let Some(src) = curr {
        details.push(format!("cause[{}]: \"{}\"", depth, src));
        curr = src.source();
        depth += 1;
    }

    tracing::error!(
        method,
        url,
        details = %details.join(" | "),
        "HTTP request error"
    );
}

impl Default for ChanClient {
    fn default() -> Self {
        Self::new(ChanSite::four_chan())
    }
}

impl ChanClient {
    pub fn new(site: ChanSite) -> Self {
        Self::new_with_rate_limits(site, RateLimitConfig::default())
    }

    pub fn new_with_rate_limits(site: ChanSite, rate_limits: RateLimitConfig) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(bough_core::DEFAULT_SHELL_USER_AGENT)
            .build()
            .unwrap_or_default();
        let default_archives = default_external_archive_providers();
        let specs = site.all_cookie_domain_specs(&default_archives);
        let fallback_dom = site.primary_cookie_domain();
        Self {
            transport: HttpTransport::Reqwest(client),
            site,
            tracker: Arc::new(DownloadTracker::default()),
            private_bytes: Arc::new(RwLock::new(HashMap::new())),
            rate_limiter: Arc::new(RateLimiter::new(rate_limits)),
            external_archives: Arc::new(RwLock::new(default_archives)),
            auto_archive: Arc::new(AtomicBool::new(true)),
            cookie_store: bough_runtime::SharedCookieStore::in_memory_with_specs(
                &fallback_dom,
                &specs,
            ),
            default_user_agent: Arc::new(RwLock::new(
                bough_core::DEFAULT_SHELL_USER_AGENT.to_string(),
            )),
            use_account_cookies_in_private_tabs: Arc::new(AtomicBool::new(false)),
            is_sandboxed: Arc::new(AtomicBool::new(false)),
            is_private_scope: false,
        }
    }

    /// Creates an offline fixture-backed client that resolves resources exclusively from local
    /// `ArchiveStore` or bundled fixtures without network I/O.
    pub fn with_fixtures(site: ChanSite) -> Self {
        let default_archives = default_external_archive_providers();
        let specs = site.all_cookie_domain_specs(&default_archives);
        let fallback_dom = site.primary_cookie_domain();
        Self {
            transport: HttpTransport::Fixture,
            site,
            tracker: Arc::new(DownloadTracker::default()),
            private_bytes: Arc::new(RwLock::new(HashMap::new())),
            rate_limiter: Arc::new(RateLimiter::default()),
            external_archives: Arc::new(RwLock::new(default_archives)),
            auto_archive: Arc::new(AtomicBool::new(true)),
            cookie_store: bough_runtime::SharedCookieStore::in_memory_with_specs(
                &fallback_dom,
                &specs,
            ),
            default_user_agent: Arc::new(RwLock::new(
                bough_core::DEFAULT_SHELL_USER_AGENT.to_string(),
            )),
            use_account_cookies_in_private_tabs: Arc::new(AtomicBool::new(false)),
            is_sandboxed: Arc::new(AtomicBool::new(true)),
            is_private_scope: false,
        }
    }

    /// Returns a cloned [`ChanClient`] handle scoped to `is_private` (`PrivateTab` vs normal tab),
    /// sharing all rate-limiters, cookie stores, `User-Agent` state, and media buffers.
    pub fn for_tab(&self, is_private: bool) -> Self {
        let mut cloned = self.clone();
        cloned.is_private_scope = is_private;
        cloned
    }

    pub fn is_private_scope(&self) -> bool {
        self.is_private_scope
    }

    pub fn cookie_store(&self) -> &bough_runtime::SharedCookieStore {
        &self.cookie_store
    }

    pub fn set_cookie_store(&mut self, store: bough_runtime::SharedCookieStore) {
        self.cookie_store = store;
    }

    pub fn default_user_agent(&self) -> String {
        self.default_user_agent
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_default_user_agent(&self, ua: impl Into<String>) {
        let cleaned = ua
            .into()
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect::<String>();
        let trimmed = cleaned.trim();
        let next = if trimmed.is_empty() {
            bough_core::DEFAULT_SHELL_USER_AGENT.to_string()
        } else {
            trimmed.to_string()
        };
        let mut guard = self
            .default_user_agent
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *guard = next;
    }

    pub fn use_account_cookies_in_private_tabs(&self) -> bool {
        self.use_account_cookies_in_private_tabs
            .load(Ordering::Acquire)
    }

    pub fn set_use_account_cookies_in_private_tabs(&self, enabled: bool) {
        self.use_account_cookies_in_private_tabs
            .store(enabled, Ordering::Release);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.is_sandboxed.load(Ordering::Acquire)
    }

    pub fn set_is_sandboxed(&self, sandboxed: bool) {
        self.is_sandboxed.store(sandboxed, Ordering::Release);
    }

    /// Resolves the outgoing `User-Agent` for `url`, preferring any per-domain bound `User-Agent`
    /// in [`bough_runtime::SharedCookieStore`] over `default_user_agent`.
    pub fn effective_user_agent_for_url(&self, url: &str) -> String {
        let fallback = self.default_user_agent();
        self.cookie_store
            .user_agent_for_url_in_context(url, &fallback, self.is_private_scope)
    }

    /// Resolves the outgoing RFC 6265 domain-matched `Cookie` header for `url` under this handle's
    /// `(is_private_scope, use_account_cookies_in_private_tabs)` policy.
    pub fn effective_cookie_header_for_url(&self, url: &str) -> Option<String> {
        self.cookie_store.cookie_header_for_url(
            url,
            self.is_private_scope,
            self.use_account_cookies_in_private_tabs(),
        )
    }

    fn cookie_domain_for_url(&self, url: &str) -> String {
        let specs = self.cookie_store.domain_specs();
        if let Some(host) = bough_core::extract_url_host(url) {
            let resolved = bough_core::resolve_domain_key(&host, &specs);
            if !resolved.is_empty() {
                return resolved;
            }
        }
        self.site.primary_cookie_domain()
    }

    fn ingest_response_cookies_from_headers(
        &self,
        url: &str,
        headers: &reqwest::header::HeaderMap,
        is_successful: bool,
    ) {
        let set_cookies: Vec<String> = headers
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_string))
            .collect();
        let mutated = self.cookie_store.ingest_set_cookie_headers_for_url(
            url,
            &set_cookies,
            is_successful,
            self.is_private_scope,
        );
        if mutated && !self.is_private_scope {
            self.cookie_store.save_nonblocking(self.is_sandboxed());
        }
    }

    fn is_cloudflare_challenge_response(
        status: reqwest::StatusCode,
        headers: &reqwest::header::HeaderMap,
        body: &str,
    ) -> bool {
        if status != reqwest::StatusCode::FORBIDDEN
            && status != reqwest::StatusCode::SERVICE_UNAVAILABLE
        {
            return false;
        }
        if headers
            .get("cf-mitigated")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().contains("challenge"))
        {
            return true;
        }
        body.contains("Just a moment...")
            || body.contains("__cf_chl_opt")
            || body.contains("_cf_chl_opt")
            || body.contains("cf-browser-verification")
            || body.contains("Attention Required! | Cloudflare")
            || body.contains("challenge-platform")
    }

    fn resolve_archive_media_headers(
        &self,
        url: &str,
        archive_source_domain: Option<&str>,
    ) -> (String, String) {
        if let Some(src_dom) = archive_source_domain
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let norm_src = bough_core::normalize_cookie_domain(src_dom);
            let archives = self.external_archives();
            let base = archives
                .iter()
                .find(|p| {
                    bough_core::normalize_cookie_domain(&p.domain) == norm_src
                        || bough_core::normalize_cookie_domain(&p.base_url) == norm_src
                })
                .map(|p| p.base_url.trim().trim_end_matches('/').to_string())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| format!("https://{norm_src}"));
            let archive_ua = self.cookie_store.user_agent_for_url_in_context(
                &base,
                &self.default_user_agent(),
                self.is_private_scope,
            );
            let ua = self.cookie_store.user_agent_for_url_in_context(
                url,
                &archive_ua,
                self.is_private_scope,
            );
            let referer = format!("{base}/");
            (ua, referer)
        } else {
            (
                self.effective_user_agent_for_url(url),
                self.site.board_referer_url(""),
            )
        }
    }

    pub fn share_session_state_from(&mut self, other: &ChanClient) {
        self.rate_limiter = Arc::clone(&other.rate_limiter);
        self.cookie_store = other.cookie_store.clone();
        self.default_user_agent = Arc::clone(&other.default_user_agent);
        self.use_account_cookies_in_private_tabs =
            Arc::clone(&other.use_account_cookies_in_private_tabs);
        self.is_sandboxed = Arc::clone(&other.is_sandboxed);
    }

    pub fn set_external_archives(&self, archives: Vec<ExternalArchiveProvider>) {
        if let Ok(mut g) = self.external_archives.write() {
            *g = archives;
        }
    }

    pub fn external_archives(&self) -> Vec<ExternalArchiveProvider> {
        match self.external_archives.read() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    pub fn set_auto_archive(&self, enabled: bool) {
        self.auto_archive.store(enabled, Ordering::Release);
    }

    pub fn auto_archive(&self) -> bool {
        self.auto_archive.load(Ordering::Acquire)
    }

    pub fn apply_rate_limits(&self, config: RateLimitConfig) {
        self.rate_limiter.update_config(config);
    }

    pub fn rate_limit_config(&self) -> RateLimitConfig {
        self.rate_limiter.config()
    }

    pub fn rate_limiter(&self) -> &Arc<RateLimiter> {
        &self.rate_limiter
    }

    pub fn share_rate_limiter_from(&mut self, other: &ChanClient) {
        self.rate_limiter = Arc::clone(&other.rate_limiter);
    }

    pub fn origin_for_url(&self, url: &str) -> RateLimitOrigin {
        let trimmed = url.trim();
        for base in [
            &self.site.api_base,
            &self.site.image_base,
            &self.site.static_base,
            &self.site.sys_base,
        ] {
            let b = base.trim().trim_end_matches('/');
            if !b.is_empty() && trimmed.starts_with(b) {
                return RateLimitOrigin::ChanSite;
            }
        }
        for arch in self.external_archives() {
            let b = arch.base_url.trim().trim_end_matches('/');
            if !b.is_empty() && trimmed.starts_with(b) && !arch.domain.trim().is_empty() {
                return RateLimitOrigin::external_archive(&arch.domain);
            }
        }
        let host = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or(trimmed)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if host.is_empty() {
            RateLimitOrigin::ChanSite
        } else {
            RateLimitOrigin::ExternalArchive(host)
        }
    }

    /// Returns `true` when this client uses the offline [`HttpTransport::Fixture`] adapter.
    pub fn is_fixture(&self) -> bool {
        matches!(self.transport, HttpTransport::Fixture)
    }

    /// Binds this client's ephemeral private-media byte map to an external shared map (such as
    /// `bough_iced::MediaCache::private_bytes().clone()`) so private downloads and `clear_private`
    /// share the exact same in-memory buffer without touching disk.
    pub fn bind_private_bytes(&mut self, bytes: EphemeralMediaBytes) {
        if !Arc::ptr_eq(&self.private_bytes, &bytes) {
            self.private_bytes = bytes;
        }
    }

    pub fn private_bytes(&self) -> &EphemeralMediaBytes {
        &self.private_bytes
    }

    pub fn store_private_media(
        &self,
        key: impl Into<MediaKey>,
        bytes: impl Into<Arc<Vec<u8>>>,
    ) {
        if let MediaKey::Ephemeral(k) = key.into()
            && let Ok(mut guard) = self.private_bytes.write()
        {
            guard.insert(k, bytes.into());
        }
        self.mark_media_updated(None);
    }

    pub fn get_private_media(&self, key: &MediaKey) -> Option<Arc<Vec<u8>>> {
        let k = key.as_ephemeral_key()?;
        self.private_bytes.read().ok()?.get(k).cloned()
    }

    pub fn has_valid_private_media(&self, key: &MediaKey) -> bool {
        let Some(k) = key.as_ephemeral_key() else {
            return false;
        };
        self.private_bytes
            .read()
            .ok()
            .and_then(|map| map.get(k).map(|b| ArchiveStore::check_magic_bytes_slice(b)))
            .unwrap_or(false)
    }

    /// Checks whether `key` is a valid media resource in `store` (`MediaKey::Disk`) or in-memory
    /// `private_bytes` (`MediaKey::Ephemeral`).
    pub fn is_valid_media(&self, store: Option<&ArchiveStore>, key: &MediaKey) -> bool {
        match key {
            MediaKey::Ephemeral(_) => self.has_valid_private_media(key),
            MediaKey::Disk(path) => store.is_some_and(|s| s.is_valid_media(path)),
        }
    }

    /// Checks if there are active background downloads or newly completed media ready for UI refresh.
    pub fn has_active_media_downloads(&self) -> bool {
        self.tracker.active_count.load(Ordering::Acquire) > 0
            || self.tracker.media_updated.load(Ordering::Acquire)
    }

    /// Signals that a background download has written media and invalidates any store negative caches.
    pub fn mark_media_updated(&self, store: Option<&ArchiveStore>) {
        if let Some(s) = store {
            s.invalidate_negative_caches();
        }
        self.tracker.media_updated.store(true, Ordering::Release);
        self.tracker.media_notify.notify_waiters();
    }

    /// Returns the shared `Notify` signaled whenever background media downloads complete.
    pub fn media_notify(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.tracker.media_notify)
    }

    /// Resets the media-updated notification flag and returns its previous state.
    pub fn take_media_updated(&self) -> bool {
        self.tracker.media_updated.swap(false, Ordering::AcqRel)
    }

    pub fn private_thread_thumbnail_key(board: &str, thread_no: u64, post: &Post) -> MediaKey {
        let tim = post.tim.unwrap_or(post.no);
        Self::private_thread_thumbnail_filename_key(board, thread_no, &format!("{}s.jpg", tim))
    }

    pub fn private_thread_thumbnail_filename_key(
        board: &str,
        thread_no: u64,
        filename: &str,
    ) -> MediaKey {
        MediaKey::ephemeral(format!(
            "{}/threads/{}/thumbnails/{}",
            ArchiveStore::clean_board(board),
            thread_no,
            filename
        ))
    }

    pub fn private_thread_original_key(board: &str, thread_no: u64, post: &Post) -> MediaKey {
        Self::private_thread_original_filename_key(
            board,
            thread_no,
            &ArchiveStore::post_original_filename(post),
        )
    }

    pub fn private_thread_original_filename_key(
        board: &str,
        thread_no: u64,
        filename: &str,
    ) -> MediaKey {
        MediaKey::ephemeral(format!(
            "{}/threads/{}/{}",
            ArchiveStore::clean_board(board),
            thread_no,
            filename
        ))
    }

    pub fn private_board_thumbnail_key(board: &str, op_or_post: &Post) -> MediaKey {
        let tim = op_or_post.tim.unwrap_or(op_or_post.no);
        let ym = ArchiveStore::year_month_from_timestamp(op_or_post.time);
        Self::private_board_thumbnail_filename_key(board, &ym, &format!("{}s.jpg", tim))
    }

    pub fn private_board_thumbnail_filename_key(
        board: &str,
        year_month: &str,
        filename: &str,
    ) -> MediaKey {
        MediaKey::ephemeral(format!(
            "{}/{}/index/thumbnails/{}",
            ArchiveStore::clean_board(board),
            year_month,
            filename
        ))
    }

    pub fn private_board_original_filename_key(
        board: &str,
        year_month: &str,
        filename: &str,
    ) -> MediaKey {
        MediaKey::ephemeral(format!(
            "{}/{}/index/{}",
            ArchiveStore::clean_board(board),
            year_month,
            filename
        ))
    }

    pub fn private_flag_key(code: &str) -> MediaKey {
        MediaKey::ephemeral(format!("flags/{}.gif", code.to_lowercase()))
    }

    fn wrap_scoped_ephemeral(&self, key: MediaKey) -> MediaKey {
        if self.is_private_scope {
            key
        } else {
            match key {
                MediaKey::Ephemeral(raw) => MediaKey::ephemeral(format!("pub-eph/{raw}")),
                other => other,
            }
        }
    }

    pub(crate) fn scoped_thread_thumbnail_key(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_thread_thumbnail_key(board, thread_no, post))
    }

    pub(crate) fn scoped_thread_thumbnail_filename_key(
        &self,
        board: &str,
        thread_no: u64,
        filename: &str,
    ) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_thread_thumbnail_filename_key(
            board, thread_no, filename,
        ))
    }

    pub(crate) fn scoped_thread_original_key(
        &self,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_thread_original_key(board, thread_no, post))
    }

    pub(crate) fn scoped_thread_original_filename_key(
        &self,
        board: &str,
        thread_no: u64,
        filename: &str,
    ) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_thread_original_filename_key(
            board, thread_no, filename,
        ))
    }

    pub(crate) fn scoped_board_thumbnail_key(&self, board: &str, op_or_post: &Post) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_board_thumbnail_key(board, op_or_post))
    }

    pub(crate) fn scoped_board_thumbnail_filename_key(
        &self,
        board: &str,
        year_month: &str,
        filename: &str,
    ) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_board_thumbnail_filename_key(
            board, year_month, filename,
        ))
    }

    pub(crate) fn scoped_board_original_filename_key(
        &self,
        board: &str,
        year_month: &str,
        filename: &str,
    ) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_board_original_filename_key(
            board, year_month, filename,
        ))
    }

    pub(crate) fn scoped_flag_key(&self, code: &str) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_flag_key(code))
    }

    /// Pure lookup for a thread post's thumbnail (`Some(store)` for public tabs, `None` for private tabs).
    /// Never spawns network requests.
    pub fn resolve_thread_thumbnail(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<MediaKey> {
        if !post.has_file() {
            return None;
        }
        if let Some(s) = store {
            if let Some(disk_path) = s.resolve_thread_thumbnail(board, thread_no, post) {
                return Some(MediaKey::Disk(disk_path));
            }
            if self.is_private_scope
                || self.auto_archive()
                || s.find_thread_dir(board, thread_no).is_some()
            {
                return None;
            }
        }
        let primary = self.scoped_thread_thumbnail_key(board, thread_no, post);
        if self.has_valid_private_media(&primary) {
            return Some(primary);
        }
        let board_thumb = self.scoped_board_thumbnail_key(board, post);
        if self.has_valid_private_media(&board_thumb) {
            return Some(board_thumb);
        }
        if let Some(ref ext) = post.ext
            && (ext.eq_ignore_ascii_case(".jpg")
                || ext.eq_ignore_ascii_case(".png")
                || ext.eq_ignore_ascii_case(".gif"))
        {
            let orig = self.scoped_thread_original_key(board, thread_no, post);
            if self.has_valid_private_media(&orig) {
                return Some(orig);
            }
        }
        None
    }

    /// Zero-syscall in-memory lookup for a thread post's cached thumbnail key.
    pub fn peek_thread_thumbnail(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<MediaKey> {
        if !post.has_file() {
            return None;
        }
        match store {
            Some(s) => s
                .peek_cached_thread_thumbnail(board, thread_no, post)
                .map(MediaKey::Disk),
            None => self.resolve_thread_thumbnail(None, board, thread_no, post),
        }
    }

    /// Pure lookup for an already-downloaded original media resource for a thread post.
    pub fn resolve_thread_media(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        thread_no: u64,
        post: &Post,
    ) -> Option<MediaKey> {
        if !post.has_file() {
            return None;
        }
        if let Some(s) = store {
            if let Some(disk_path) = s.get_existing_thread_media(board, thread_no, post) {
                return Some(MediaKey::Disk(disk_path));
            }
            if self.is_private_scope
                || self.auto_archive()
                || s.find_thread_dir(board, thread_no).is_some()
            {
                return None;
            }
        }
        let candidate = self.scoped_thread_original_key(board, thread_no, post);
        self.has_valid_private_media(&candidate).then_some(candidate)
    }

    /// Pure lookup for a board-index OP or reply thumbnail.
    pub fn resolve_board_thumbnail(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        op_or_post: &Post,
    ) -> Option<MediaKey> {
        if !op_or_post.has_file() {
            return None;
        }
        match store {
            Some(s) => s
                .resolve_board_thumbnail(board, op_or_post)
                .map(MediaKey::Disk),
            None => {
                let candidate = self.scoped_board_thumbnail_key(board, op_or_post);
                self.has_valid_private_media(&candidate).then_some(candidate)
            }
        }
    }

    /// Zero-syscall in-memory lookup for a board-index OP or reply thumbnail.
    pub fn peek_board_thumbnail(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        op_or_post: &Post,
    ) -> Option<MediaKey> {
        if !op_or_post.has_file() {
            return None;
        }
        match store {
            Some(s) => s
                .peek_cached_board_thumbnail(board, op_or_post)
                .map(MediaKey::Disk),
            None => self.resolve_board_thumbnail(None, board, op_or_post),
        }
    }

    /// Pure lookup for an already-downloaded original media resource on a board index page.
    pub fn resolve_board_media(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        op_time: u64,
        post: &Post,
    ) -> Option<MediaKey> {
        if !post.has_file() {
            return None;
        }
        let ym = ArchiveStore::year_month_from_timestamp(op_time);
        let fname = ArchiveStore::post_original_filename(post);
        match store {
            Some(s) => {
                let candidate = s.board_index_media_dir(board, &ym).join(fname);
                s.is_valid_media(&candidate)
                    .then_some(MediaKey::Disk(candidate))
            }
            None => {
                let candidate = self.scoped_board_original_filename_key(board, &ym, &fname);
                self.has_valid_private_media(&candidate).then_some(candidate)
            }
        }
    }

    /// Pure lookup for a country flag icon.
    pub fn resolve_flag(&self, store: Option<&ArchiveStore>, code: &str) -> Option<MediaKey> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return None;
        }
        match store {
            Some(s) => {
                let candidate = s.country_flag_path(trimmed);
                s.is_valid_media(&candidate)
                    .then_some(MediaKey::Disk(candidate))
            }
            None => {
                let candidate = self.scoped_flag_key(trimmed);
                self.has_valid_private_media(&candidate).then_some(candidate)
            }
        }
    }

    fn populate_private_mock_thread_media(&self, board: &str, thread_no: u64, thread: &Thread) {
        for post in &thread.posts {
            if post.has_file() {
                let thumb = self.scoped_thread_thumbnail_key(board, thread_no, post);
                let orig = self.scoped_thread_original_key(board, thread_no, post);
                let is_png = post
                    .ext
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(".png"));
                let orig_bytes = if is_png {
                    VALID_1X1_PNG.to_vec()
                } else {
                    VALID_1X1_JPEG.to_vec()
                };
                self.store_private_media(thumb, VALID_1X1_JPEG.to_vec());
                self.store_private_media(orig, orig_bytes);
            }
        }
    }

    async fn send_conditional_get(&self, url: &str, ims: Option<String>) -> TransportOutcome {
        let origin = self.origin_for_url(url);
        self.send_conditional_get_with_origin(&origin, url, ims, RequestPriority::Interactive)
            .await
    }

    pub async fn send_conditional_get_with_origin(
        &self,
        origin: &RateLimitOrigin,
        url: &str,
        ims: Option<String>,
        priority: RequestPriority,
    ) -> TransportOutcome {
        self.send_conditional_get_internal(origin, url, ims, priority, None)
            .await
    }

    async fn send_conditional_get_internal(
        &self,
        origin: &RateLimitOrigin,
        url: &str,
        ims: Option<String>,
        priority: RequestPriority,
        inflight: Option<&InflightThreadHandle>,
    ) -> TransportOutcome {
        match &self.transport {
            HttpTransport::Fixture => TransportOutcome::Unavailable,
            HttpTransport::Reqwest(client) => {
                for attempt in 0..2_u8 {
                    if attempt == 0
                        && let Some(handle) = inflight
                    {
                        self.rate_limiter
                            .acquire_api_slot_for_inflight(handle, priority)
                            .await;
                    } else {
                        let eff_prio = inflight
                            .map(|h| h.effective_priority(priority))
                            .unwrap_or(priority);
                        self.rate_limiter.acquire_api_slot(origin, eff_prio).await;
                    }

                    let ua = self.effective_user_agent_for_url(url);
                    let mut req = client
                        .get(url)
                        .header("User-Agent", ua)
                        .header("Accept", "application/json, text/javascript, */*; q=0.01")
                        .header("Accept-Language", "en-US,en;q=0.9");
                    if let Some(cookie_hdr) = self.effective_cookie_header_for_url(url) {
                        req = req.header("Cookie", cookie_hdr);
                    }
                    if let Some(ref ims_val) = ims {
                        req = req.header("If-Modified-Since", ims_val.as_str());
                    }

                    log_web_request("GET", url);
                    let net_result = req.send().await;
                    match &net_result {
                        Ok(resp) => log_web_response("GET", url, resp.status()),
                        Err(e) => log_web_error("GET", url, e),
                    }

                    match net_result {
                        Ok(resp)
                            if resp.status() == reqwest::StatusCode::FORBIDDEN
                                || resp.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE =>
                        {
                            let status = resp.status();
                            let headers = resp.headers().clone();
                            let retry_after = headers
                                .get("retry-after")
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string);
                            let body = resp.text().await.unwrap_or_default();
                            self.ingest_response_cookies_from_headers(url, &headers, false);
                            if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                                let domain = self.cookie_domain_for_url(url);
                                self.cookie_store.mark_cf_challenged(&domain);
                                return TransportOutcome::CloudflareChallenge {
                                    domain,
                                    url: url.to_string(),
                                    status: status.as_u16(),
                                };
                            }
                            if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                                self.rate_limiter
                                    .record_rate_limit_backoff(origin, retry_after.as_deref());
                                if attempt == 0 {
                                    continue;
                                }
                                return TransportOutcome::RateLimited(format!(
                                    "HTTP {} rate limited for {}",
                                    status, url
                                ));
                            }
                            return TransportOutcome::Unavailable;
                        }
                        Ok(resp) if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS => {
                            let status = resp.status();
                            let headers = resp.headers().clone();
                            let retry_after = headers
                                .get("retry-after")
                                .and_then(|v| v.to_str().ok());
                            self.ingest_response_cookies_from_headers(url, &headers, false);
                            self.rate_limiter
                                .record_rate_limit_backoff(origin, retry_after);
                            if attempt == 0 {
                                continue;
                            }
                            return TransportOutcome::RateLimited(format!(
                                "HTTP {} rate limited for {}",
                                status, url
                            ));
                        }
                        Ok(resp) if resp.status() == reqwest::StatusCode::NOT_MODIFIED => {
                            self.ingest_response_cookies_from_headers(url, resp.headers(), true);
                            self.rate_limiter.record_success(origin);
                            return TransportOutcome::NotModified;
                        }
                        Ok(resp) if resp.status().is_success() => {
                            self.ingest_response_cookies_from_headers(url, resp.headers(), true);
                            self.rate_limiter.record_success(origin);
                            return match resp.text().await {
                                Ok(text) => TransportOutcome::Ok(text),
                                Err(_) => TransportOutcome::Unavailable,
                            };
                        }
                        Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
                            self.ingest_response_cookies_from_headers(url, resp.headers(), false);
                            let domain = self.cookie_domain_for_url(url);
                            self.cookie_store.clear_cf_challenged(&domain);
                            self.rate_limiter.record_success(origin);
                            return TransportOutcome::NotFound;
                        }
                        Ok(resp) => {
                            self.ingest_response_cookies_from_headers(url, resp.headers(), false);
                            return TransportOutcome::Unavailable;
                        }
                        Err(_) => return TransportOutcome::Unavailable,
                    }
                }
                TransportOutcome::Unavailable
            }
        }
    }

    async fn fetch_cached_json<T, F>(
        &self,
        url: &str,
        store: Option<&ArchiveStore>,
        cache_scope: &str,
        cache_filename: &str,
        fixture_json: &str,
        parser: F,
    ) -> Result<T, ApiError>
    where
        F: Fn(&str) -> Result<T, ApiError>,
    {
        let ims = store.and_then(|s| {
            ArchiveStore::if_modified_since(&s.cached_file_path(cache_scope, cache_filename))
        });

        match self.send_conditional_get(url, ims).await {
            TransportOutcome::NotModified => {
                if let Some(s) = store
                    && let Some(cached) = s.load_cached_file(cache_scope, cache_filename)
                    && let Ok(parsed) = parser(&cached)
                {
                    return Ok(parsed);
                }
            }
            TransportOutcome::Ok(text) => {
                if let Ok(parsed) = parser(&text) {
                    if let Some(s) = store {
                        s.save_cached_file(cache_scope, cache_filename, &text);
                        if let Some(saved) = s.load_cached_file(cache_scope, cache_filename)
                            && let Ok(reloaded) = parser(&saved)
                        {
                            return Ok(reloaded);
                        }
                    }
                    return Ok(parsed);
                }
            }
            TransportOutcome::RateLimited(msg) => {
                return Err(ApiError::InvalidFormat(msg));
            }
            TransportOutcome::CloudflareChallenge {
                domain,
                url,
                status,
            } => {
                return Err(ApiError::CloudflareChallenge {
                    domain,
                    url,
                    message: format!("HTTP {status} Cloudflare challenge"),
                });
            }
            TransportOutcome::NotFound | TransportOutcome::Unavailable => {}
        }

        if let Some(s) = store
            && let Some(cached) = s.load_cached_file(cache_scope, cache_filename)
            && let Ok(parsed) = parser(&cached)
        {
            return Ok(parsed);
        }

        let parsed = parser(fixture_json)?;
        if let Some(s) = store {
            s.save_cached_file(cache_scope, cache_filename, fixture_json);
        }
        Ok(parsed)
    }

    fn load_bundled_thread_fixture(
        &self,
        store: Option<&ArchiveStore>,
        clean_board: &str,
        thread_no: u64,
    ) -> Option<Thread> {
        let fixture_str = match thread_no {
            110111460 => Some(FIXTURE_THREAD_110111460),
            100000000 => Some(FIXTURE_THREAD),
            _ => None,
        }?;
        let thread = parse_thread(fixture_str).ok()?;
        if let Some(s) = store {
            s.save_thread_json(clean_board, thread_no, fixture_str);
            self.download_thread_thumbnails(Some(s), clean_board, &thread);
            s.save_mock_thread_media(clean_board, thread_no);
        } else {
            self.download_thread_thumbnails(None, clean_board, &thread);
            self.populate_private_mock_thread_media(clean_board, thread_no, &thread);
        }
        Some(thread)
    }

    /// Fetches a board's index page from the remote API endpoint, stores it locally when `store`
    /// is `Some`, downloads thumbnails in the background, and returns the parsed `IndexPage`.
    pub async fn fetch_index_page(
        &self,
        board: &str,
        page: u32,
        store: Option<&ArchiveStore>,
    ) -> Result<IndexPage, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let url = self.site.index_page_url(&clean_board, page);
        let filename = format!("index_page_{}.json", page);

        let index = self
            .fetch_cached_json(
                &url,
                store,
                &clean_board,
                &filename,
                FIXTURE_INDEX_PAGE,
                parse_index_page,
            )
            .await?;

        self.download_index_thumbnails(store, &clean_board, &index);
        Ok(index)
    }

    /// Fetches a thread's posts from the remote API endpoint, merges remote updates into
    /// the local archive (`GhostPost` preservation) when `store` is `Some`, handles 404 local
    /// recovery by marking cached threads dead (`archived = Some(1)`), and returns the `Thread`.
    pub async fn fetch_thread(
        &self,
        board: &str,
        thread_no: u64,
        store: Option<&ArchiveStore>,
    ) -> Result<Thread, ApiError> {
        self.fetch_thread_with_priority(board, thread_no, store, RequestPriority::Interactive)
            .await
    }

    pub async fn fetch_thread_with_priority(
        &self,
        board: &str,
        thread_no: u64,
        store: Option<&ArchiveStore>,
        priority: RequestPriority,
    ) -> Result<Thread, ApiError> {
        self.fetch_thread_with_existing_and_priority(board, thread_no, store, None, priority)
            .await
    }

    pub async fn fetch_thread_with_existing_and_priority(
        &self,
        board: &str,
        thread_no: u64,
        store: Option<&ArchiveStore>,
        existing_in_ram: Option<Thread>,
        priority: RequestPriority,
    ) -> Result<Thread, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        if matches!(self.transport, HttpTransport::Fixture) {
            return self
                .fetch_thread_unified(
                    &clean_board,
                    thread_no,
                    store,
                    existing_in_ram,
                    priority,
                    ThreadFetchGoal::Standard,
                    None,
                )
                .await;
        }

        let key = CoalesceThreadKey {
            origin: RateLimitOrigin::ChanSite,
            board: clean_board.clone(),
            thread_no,
            has_store: store.is_some(),
            is_private: self.is_private_scope,
        };
        let client_cloned = self.clone();
        let store_cloned = store.cloned();
        self.rate_limiter
            .coalesce_thread_fetch(key, priority, move |handle| async move {
                client_cloned
                    .fetch_thread_unified(
                        &clean_board,
                        thread_no,
                        store_cloned.as_ref(),
                        existing_in_ram,
                        priority,
                        ThreadFetchGoal::Standard,
                        Some(&handle),
                    )
                    .await
            })
            .await
    }

    /// Sequentially queries enabled `ExternalArchive` providers covering `board` in priority order
    /// via FoolFuuka `/_/api/chan/thread/?board=<board>&num=<thread_no>`.
    pub async fn fetch_from_external_archives(
        &self,
        board: &str,
        thread_no: u64,
        priority: RequestPriority,
    ) -> Result<Thread, ApiError> {
        if matches!(self.transport, HttpTransport::Fixture) {
            return Err(ApiError::NotFound(
                "ExternalArchive disabled in offline fixture mode".to_string(),
            ));
        }
        let clean_board = ArchiveStore::clean_board(board);
        let archives = self.external_archives();
        let any_files_archive = archives.iter().any(|p| p.covers_files(&clean_board));
        let mut first_cf_challenge: Option<ApiError> = None;
        let mut last_err: Option<ApiError> = None;

        for provider in archives.iter().filter(|p| p.covers_board(&clean_board)) {
            let origin = RateLimitOrigin::external_archive(&provider.domain);
            let url = provider.foolfuuka_thread_url(&clean_board, thread_no);
            match self
                .send_conditional_get_with_origin(&origin, &url, None, priority)
                .await
            {
                TransportOutcome::Ok(body) => {
                    match parse_foolfuuka_thread_response(
                        &body,
                        &clean_board,
                        thread_no,
                        &provider.domain,
                        any_files_archive,
                    ) {
                        Ok(thread) => return Ok(thread),
                        Err(e) => last_err = Some(e),
                    }
                }
                TransportOutcome::CloudflareChallenge {
                    domain,
                    url,
                    status,
                } => {
                    if first_cf_challenge.is_none() {
                        first_cf_challenge = Some(ApiError::CloudflareChallenge {
                            domain,
                            url,
                            message: format!("HTTP {status} Cloudflare challenge"),
                        });
                    }
                }
                TransportOutcome::RateLimited(msg) => {
                    last_err = Some(ApiError::InvalidFormat(msg));
                }
                TransportOutcome::NotFound | TransportOutcome::Unavailable | TransportOutcome::NotModified => {}
            }
        }

        if let Some(cf_err) = first_cf_challenge {
            return Err(cf_err);
        }

        Err(last_err.unwrap_or_else(|| {
            ApiError::NotFound(format!(
                "Thread /{clean_board}/{thread_no} not found on any enabled ExternalArchive"
            ))
        }))
    }

    /// Queries enabled `ExternalArchive` providers covering `board` via FoolFuuka
    /// `/_/api/chan/post/?board=<board>&num=<post_no>`.
    pub async fn resolve_post_from_external_archives(
        &self,
        board: &str,
        post_no: u64,
        files_only: bool,
        priority: RequestPriority,
    ) -> Result<(FoolFuukaPostLookup, String), ApiError> {
        if matches!(self.transport, HttpTransport::Fixture) {
            return Err(ApiError::NotFound(
                "ExternalArchive disabled in offline fixture mode".to_string(),
            ));
        }
        let clean_board = ArchiveStore::clean_board(board);
        let archives = self.external_archives();
        let mut first_cf_challenge: Option<ApiError> = None;
        let mut last_err: Option<ApiError> = None;

        for provider in archives.iter().filter(|p| {
            if files_only {
                p.covers_files(&clean_board)
            } else {
                p.covers_board(&clean_board)
            }
        }) {
            let origin = RateLimitOrigin::external_archive(&provider.domain);
            let url = provider.foolfuuka_post_url(&clean_board, post_no);
            match self
                .send_conditional_get_with_origin(&origin, &url, None, priority)
                .await
            {
                TransportOutcome::Ok(body) => match parse_foolfuuka_post_response(&body, &clean_board) {
                    Ok(mut lookup) => {
                        lookup.post.archive_source_domain = Some(provider.domain.clone());
                        return Ok((lookup, provider.domain.clone()));
                    }
                    Err(e) => last_err = Some(e),
                },
                TransportOutcome::CloudflareChallenge {
                    domain,
                    url,
                    status,
                } => {
                    if first_cf_challenge.is_none() {
                        first_cf_challenge = Some(ApiError::CloudflareChallenge {
                            domain,
                            url,
                            message: format!("HTTP {status} Cloudflare challenge"),
                        });
                    }
                }
                TransportOutcome::RateLimited(msg) => {
                    last_err = Some(ApiError::InvalidFormat(msg));
                }
                _ => {}
            }
        }

        if let Some(cf_err) = first_cf_challenge {
            return Err(cf_err);
        }

        Err(last_err.unwrap_or_else(|| {
            ApiError::NotFound(format!(
                "Post /{clean_board}/#{post_no} not found on any enabled ExternalArchive"
            ))
        }))
    }

    /// Resolves `(board, post_no)` to its parent `thread_no` using:
    /// 1. Local `ArchiveStore` SQLite `post_index` (plus local archived folders when `store` is `Some`);
    /// 2. FoolFuuka `ExternalArchive` `/_/api/chan/post/?board=<board>&num=<post_no>`.
    ///
    /// (Caller step 1 checks `<a href>` anchor metadata before calling this helper.)
    pub async fn resolve_post_thread_no(
        &self,
        board: &str,
        post_no: u64,
        store: Option<&ArchiveStore>,
        priority: RequestPriority,
    ) -> Result<u64, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let raw_no = super::post::decode_archive_subpost_key(post_no)
            .map(|(n, _)| n)
            .unwrap_or(post_no);

        if let Some(s) = store {
            let store_cloned = s.clone();
            let board_cloned = clean_board.clone();
            if let Ok(Some(t_no)) = tokio::task::spawn_blocking(move || {
                store_cloned
                    .lookup_thread_no_for_post(&board_cloned, raw_no)
                    .or_else(|| {
                        store_cloned
                            .find_thread_dir(&board_cloned, raw_no)
                            .map(|_| raw_no)
                    })
            })
            .await
            {
                return Ok(t_no);
            }
        }

        match self
            .resolve_post_from_external_archives(&clean_board, raw_no, false, priority)
            .await
        {
            Ok((lookup, _)) => return Ok(lookup.thread_no),
            Err(e @ ApiError::CloudflareChallenge { .. }) => return Err(e),
            Err(_) => {}
        }

        Err(ApiError::NotFound(format!(
            "Post /{clean_board}/#{raw_no} not found in local post_index or external archives"
        )))
    }

    /// Fetches or stale-cache-refreshes `(board, thread_no)` to resolve `target_post_key` for an
    /// inline cross-thread quote expansion, honoring `priority`, `auto_archive`, and `PrivateTab`
    /// (`store == None`) isolation.
    #[allow(clippy::too_many_arguments)]
    pub async fn fetch_thread_for_cross_quote(
        &self,
        board: &str,
        thread_no: u64,
        target_post_key: u64,
        store: Option<&ArchiveStore>,
        existing_in_ram: Option<Thread>,
        force_refresh: bool,
        priority: RequestPriority,
    ) -> Result<Thread, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        self.fetch_thread_unified(
            &clean_board,
            thread_no,
            store,
            existing_in_ram,
            priority,
            ThreadFetchGoal::CrossQuote {
                target_post_key,
                force_refresh,
            },
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_thread_unified(
        &self,
        clean_board: &str,
        thread_no: u64,
        store: Option<&ArchiveStore>,
        existing_in_ram: Option<Thread>,
        priority: RequestPriority,
        goal: ThreadFetchGoal,
        inflight: Option<&InflightThreadHandle>,
    ) -> Result<Thread, ApiError> {
        let disk_existing = store.and_then(|s| s.load_thread(clean_board, thread_no));
        let has_disk_json = disk_existing.is_some();
        let has_disk_archive = has_disk_json
            || store.is_some_and(|s| s.find_thread_dir(clean_board, thread_no).is_some());
        let save_store = store.filter(|_| self.auto_archive() || has_disk_archive);

        if let ThreadFetchGoal::CrossQuote {
            target_post_key,
            force_refresh: false,
        } = goal
            && let Some(ref local_t) = disk_existing
        {
            if local_t.find_post(target_post_key).is_some() {
                self.download_thread_thumbnails(save_store, clean_board, local_t);
                return Ok(local_t.clone());
            }
            if local_t.is_dead() && local_t.external_archive_synced {
                return Err(ApiError::NotFound(format!(
                    "Post /{clean_board}/#{target_post_key} absent from dead synced thread #{thread_no}"
                )));
            }
        }

        let existing_opt = match (disk_existing, existing_in_ram) {
            (Some(d), Some(r)) => Some(super::merge_thread_posts(&d, &r)),
            (Some(d), None) => Some(d),
            (None, Some(r)) => Some(r),
            (None, None) => None,
        };

        // Offline fast-path: once a thread is dead (404) AND synced with ExternalArchives
        // (either on disk or in TabSession RAM), subsequent opens/refreshes remain 100% offline!
        if let Some(ref existing) = existing_opt
            && existing.is_dead()
            && existing.external_archive_synced
        {
            if let ThreadFetchGoal::CrossQuote {
                target_post_key, ..
            } = goal
                && existing.find_post(target_post_key).is_none()
            {
                return Err(ApiError::NotFound(format!(
                    "Post /{clean_board}/#{target_post_key} absent from dead synced thread #{thread_no}"
                )));
            }
            return Ok(existing.clone());
        }

        let is_fixture = matches!(self.transport, HttpTransport::Fixture);
        let skip_ims_and_poll_guard = !is_fixture
            && matches!(
                goal,
                ThreadFetchGoal::CrossQuote { force_refresh, .. } if force_refresh || has_disk_json
            );

        if !is_fixture && !skip_ims_and_poll_guard {
            self.rate_limiter
                .await_same_thread_poll_guard(clean_board, thread_no, priority, inflight)
                .await;
        }
        let url = self.site.thread_url(clean_board, thread_no);
        let ims = if skip_ims_and_poll_guard {
            None
        } else {
            store
                .and_then(|s| s.find_thread_dir(clean_board, thread_no))
                .and_then(|d| ArchiveStore::if_modified_since(&d.join("thread.json")))
        };

        match self
            .send_conditional_get_internal(
                &RateLimitOrigin::ChanSite,
                &url,
                ims,
                priority,
                inflight,
            )
            .await
        {
            TransportOutcome::NotModified => {
                self.rate_limiter.record_thread_poll(clean_board, thread_no);
                let mut loaded = store
                    .and_then(|s| s.load_thread(clean_board, thread_no))
                    .or_else(|| existing_opt.clone());
                if let Some(ref mut thread) = loaded {
                    if let ThreadFetchGoal::CrossQuote {
                        target_post_key, ..
                    } = goal
                        && thread.find_post(target_post_key).is_none()
                        && !thread.external_archive_synced
                        && !is_fixture
                        && let Ok(ext_t) = self
                            .fetch_from_external_archives(clean_board, thread_no, priority)
                            .await
                    {
                        let was_dead = thread.is_dead();
                        *thread = super::merge_thread_posts(thread, &ext_t);
                        if !was_dead {
                            if let Some(op) = thread.posts.first_mut() {
                                op.archived = None;
                            }
                            thread.external_archive_synced = false;
                        }
                        if let Some(ss) = save_store {
                            let _ = ss.save_thread(clean_board, thread_no, thread);
                        }
                    }
                    if let Some(s) = store {
                        s.promote_board_thumbnails_for_thread(clean_board, thread);
                    }
                    self.download_thread_thumbnails(save_store.or(store), clean_board, thread);
                    return Ok(thread.clone());
                }
            }
            TransportOutcome::Ok(text) => {
                self.rate_limiter.record_thread_poll(clean_board, thread_no);
                match parse_thread(&text) {
                    Ok(remote_thread) => {
                        let mut final_thread = match &existing_opt {
                            Some(existing_thread) => {
                                super::merge_thread_posts(existing_thread, &remote_thread)
                            }
                            None => remote_thread,
                        };
                        let mut supplemented_from_ext = false;
                        if let ThreadFetchGoal::CrossQuote {
                            target_post_key, ..
                        } = goal
                            && final_thread.find_post(target_post_key).is_none()
                            && !final_thread.external_archive_synced
                            && !is_fixture
                            && let Ok(ext_t) = self
                                .fetch_from_external_archives(clean_board, thread_no, priority)
                                .await
                        {
                            let was_dead = final_thread.is_dead();
                            final_thread = super::merge_thread_posts(&final_thread, &ext_t);
                            if !was_dead {
                                if let Some(op) = final_thread.posts.first_mut() {
                                    op.archived = None;
                                }
                                final_thread.external_archive_synced = false;
                            }
                            supplemented_from_ext = true;
                        }

                        if let Some(ss) = save_store {
                            if existing_opt.is_some() || supplemented_from_ext {
                                if ss.save_thread(clean_board, thread_no, &final_thread).is_none() {
                                    ss.save_thread_json(clean_board, thread_no, &text);
                                }
                            } else {
                                ss.save_thread_json(clean_board, thread_no, &text);
                            }
                        }
                        self.download_thread_thumbnails(save_store, clean_board, &final_thread);
                        if matches!(goal, ThreadFetchGoal::Standard)
                            && let Some(s) = save_store
                            && let Some(reloaded) = s.load_thread(clean_board, thread_no)
                        {
                            return Ok(reloaded);
                        }
                        return Ok(final_thread);
                    }
                    Err(e) if matches!(goal, ThreadFetchGoal::CrossQuote { .. }) => {
                        return Err(e);
                    }
                    Err(_) => {}
                }
            }
            TransportOutcome::NotFound => {
                // Warm-404: thread was previously cached in local ArchiveStore OR loaded in RAM (PrivateTab / !auto_archive)
                if let Some(mut existing_thread) = existing_opt {
                    if !existing_thread.external_archive_synced
                        && !is_fixture
                        && let Ok(archive_thread) = self
                            .fetch_from_external_archives(clean_board, thread_no, priority)
                            .await
                    {
                        let mut merged =
                            super::merge_thread_posts(&existing_thread, &archive_thread);
                        if let Some(op) = merged.posts.first_mut() {
                            op.archived = Some(1);
                        }
                        merged.external_archive_synced = true;
                        if let Some(ss) = save_store {
                            let _ = ss.save_thread(clean_board, thread_no, &merged);
                        }
                        self.download_thread_thumbnails(save_store, clean_board, &merged);
                        return Ok(merged);
                    }
                    if let Some(op) = existing_thread.posts.first_mut() {
                        op.archived = Some(1);
                    }
                    if !is_fixture {
                        existing_thread.external_archive_synced = true;
                    }
                    if let Some(ss) = save_store {
                        let _ = ss.save_thread(clean_board, thread_no, &existing_thread);
                    }
                    self.download_thread_thumbnails(save_store, clean_board, &existing_thread);
                    return Ok(existing_thread);
                }

                // Cold-404: not in local ArchiveStore or TabSession RAM -> query ExternalArchives
                if !is_fixture {
                    match self
                        .fetch_from_external_archives(clean_board, thread_no, priority)
                        .await
                    {
                        Ok(mut archive_thread) => {
                            if let Some(op) = archive_thread.posts.first_mut() {
                                op.archived = Some(1);
                            }
                            archive_thread.external_archive_synced = true;
                            if let Some(s) = save_store {
                                let _ = s.save_thread(clean_board, thread_no, &archive_thread);
                            }
                            self.download_thread_thumbnails(
                                save_store,
                                clean_board,
                                &archive_thread,
                            );
                            return Ok(archive_thread);
                        }
                        Err(e @ ApiError::CloudflareChallenge { .. }) => {
                            return Err(e);
                        }
                        Err(_) => {}
                    }
                }

                if matches!(goal, ThreadFetchGoal::Standard)
                    && let Some(thread) =
                        self.load_bundled_thread_fixture(store, clean_board, thread_no)
                {
                    return Ok(thread);
                }

                return Err(ApiError::NotFound(format!(
                    "Thread /{clean_board}/{thread_no} returned 404 Not Found"
                )));
            }
            TransportOutcome::CloudflareChallenge {
                domain,
                url,
                status,
            } => {
                return Err(ApiError::CloudflareChallenge {
                    domain,
                    url,
                    message: format!("HTTP {status} Cloudflare challenge"),
                });
            }
            TransportOutcome::RateLimited(msg) => {
                return Err(ApiError::InvalidFormat(msg));
            }
            TransportOutcome::Unavailable => {
                if skip_ims_and_poll_guard {
                    return existing_opt.ok_or_else(|| {
                        ApiError::InvalidFormat(format!(
                            "Thread /{clean_board}/{thread_no} unavailable during refresh"
                        ))
                    });
                }
            }
        }

        if let Some(s) = store
            && let Some(thread) = s.load_thread(clean_board, thread_no)
        {
            s.promote_board_thumbnails_for_thread(clean_board, &thread);
            self.download_thread_thumbnails(Some(s), clean_board, &thread);
            return Ok(thread);
        }

        if let Some(thread) = self.load_bundled_thread_fixture(store, clean_board, thread_no) {
            return Ok(thread);
        }

        let mut fallback_thread = parse_thread(FIXTURE_THREAD)?;
        if let Some(op) = fallback_thread.posts.first_mut() {
            op.no = thread_no;
            op.sub = Some(format!("/{clean_board}/ - Thread #{thread_no}"));
            op.com = Some(format!("Discussion thread #{thread_no} on /{clean_board}/."));
        }
        for post in fallback_thread.posts.iter_mut().skip(1) {
            post.resto = thread_no;
            post.no = thread_no + (post.no % 100);
        }
        if let Some(s) = store {
            let _ = s.save_thread(clean_board, thread_no, &fallback_thread);
            self.download_thread_thumbnails(Some(s), clean_board, &fallback_thread);
            s.save_mock_thread_media(clean_board, thread_no);
        } else {
            self.download_thread_thumbnails(None, clean_board, &fallback_thread);
            self.populate_private_mock_thread_media(clean_board, thread_no, &fallback_thread);
        }
        Ok(fallback_thread)
    }

    /// Fetches catalog from remote API endpoint, stores it locally when `store` is `Some`,
    /// and returns the catalog.
    pub async fn fetch_catalog(
        &self,
        board: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<CatalogResponse, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let url = self.site.catalog_url(&clean_board);

        let catalog = self
            .fetch_cached_json(
                &url,
                store,
                &clean_board,
                "catalog.json",
                FIXTURE_CATALOG,
                parse_catalog,
            )
            .await?;

        self.download_catalog_thumbnails(store, &clean_board, &catalog);
        Ok(catalog)
    }

    /// Fetches boards list from remote API endpoint, stores it locally when `store` is `Some`,
    /// and returns the boards.
    pub async fn fetch_boards(
        &self,
        store: Option<&ArchiveStore>,
    ) -> Result<BoardsResponse, ApiError> {
        let url = self.site.boards_url();
        self.fetch_cached_json(
            &url,
            store,
            "global",
            "boards.json",
            FIXTURE_BOARDS,
            parse_boards,
        )
        .await
    }

    /// Fetches archive of closed threads from remote API endpoint, stores it locally when `store`
    /// is `Some`, and returns the archive.
    pub async fn fetch_archive(
        &self,
        board: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<Archive, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let url = self.site.archive_url(&clean_board);
        self.fetch_cached_json(
            &url,
            store,
            &clean_board,
            "archive.json",
            FIXTURE_ARCHIVE,
            parse_archive,
        )
        .await
    }

    fn spawn_background_download(&self, fut: impl Future<Output = ()> + Send + 'static) {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            self.tracker.active_count.fetch_add(1, Ordering::SeqCst);
            handle.spawn(fut);
        } else if let Some(rt) = fallback_background_runtime() {
            self.tracker.active_count.fetch_add(1, Ordering::SeqCst);
            rt.spawn(fut);
        }
    }

    /// Asynchronously downloads thumbnails and country flags for a thread into `store` (when `Some`)
    /// or ephemeral `private_bytes` (when `None`).
    pub fn download_thread_media(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        thread: &Thread,
    ) {
        let clean_board = ArchiveStore::clean_board(board);
        let thread_no = thread.op().map(|op| op.no).unwrap_or(0);
        if thread_no == 0 {
            return;
        }
        if let Some(s) = store {
            s.promote_board_thumbnails_for_thread(&clean_board, thread);
        }
        if matches!(self.transport, HttpTransport::Fixture) {
            return;
        }

        let store_cloned = store.cloned();
        let client = self.clone();
        let posts = thread.posts.clone();
        let from_ext_archive = thread.external_archive_source.is_some();
        let b = clean_board;
        let op_time = thread.op().map(|op| op.time).unwrap_or(0);

        self.spawn_background_download(async move {
            if let Some(ref s) = store_cloned {
                let thumb_dir = s.thread_thumbnails_dir(&b, op_time, thread_no);
                let thread_dir = s.thread_dir(&b, op_time, thread_no);
                let _ = std::fs::create_dir_all(&thumb_dir);
                let _ = std::fs::create_dir_all(&thread_dir);
            }

            for p in posts {
                if p.has_file()
                    && client
                        .resolve_thread_thumbnail(store_cloned.as_ref(), &b, thread_no, &p)
                        .is_none()
                {
                    let _ = client
                        .download_thread_post_thumbnail(
                            &b,
                            thread_no,
                            op_time,
                            &p,
                            from_ext_archive,
                            store_cloned.as_ref(),
                        )
                        .await;
                }

                if !from_ext_archive
                    && let Some(code) = &p.country
                    && client.resolve_flag(store_cloned.as_ref(), code).is_none()
                {
                    let _ = client
                        .download_and_save_flag(code, store_cloned.as_ref())
                        .await;
                }
            }
            client.tracker.active_count.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Asynchronously downloads thumbnails and country flags for a thread.
    pub fn download_thread_thumbnails(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        thread: &Thread,
    ) {
        self.download_thread_media(store, board, thread);
    }

    /// Asynchronously downloads OP and reply thumbnails for a board index page.
    pub fn download_index_thumbnails(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        index: &IndexPage,
    ) {
        if matches!(self.transport, HttpTransport::Fixture) {
            return;
        }
        let clean_board = ArchiveStore::clean_board(board);
        let store_cloned = store.cloned();
        let site = self.site.clone();
        let client = self.clone();
        let index_threads = index.threads.clone();
        let b = clean_board;

        self.spawn_background_download(async move {
            for thread in index_threads {
                let Some(op) = thread.op() else { continue };
                let ym = ArchiveStore::year_month_from_timestamp(op.time);
                if let Some(ref s) = store_cloned {
                    let thumb_dir = s.board_index_thumbnails_dir(&b, &ym);
                    let media_dir = s.board_index_media_dir(&b, &ym);
                    let _ = std::fs::create_dir_all(&thumb_dir);
                    let _ = std::fs::create_dir_all(&media_dir);
                }

                for p in thread.posts {
                    if p.has_file() {
                        let tim = p.tim.unwrap_or(p.no);
                        let fname = format!("{}s.jpg", tim);
                        if client
                            .resolve_board_thumbnail(store_cloned.as_ref(), &b, &p)
                            .is_none()
                            && let Some(t_url) = p.thumbnail_url(&site, &b)
                        {
                            let _ = client
                                .download_and_save_board_thumbnail(
                                    &b,
                                    &ym,
                                    &t_url,
                                    &fname,
                                    store_cloned.as_ref(),
                                )
                                .await;
                        }
                    }

                    if let Some(code) = &p.country
                        && client.resolve_flag(store_cloned.as_ref(), code).is_none()
                    {
                        let _ = client
                            .download_and_save_flag(code, store_cloned.as_ref())
                            .await;
                    }
                }
            }
            client.tracker.active_count.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Asynchronously downloads thumbnails for all threads in the catalog.
    pub fn download_catalog_thumbnails(
        &self,
        store: Option<&ArchiveStore>,
        board: &str,
        catalog: &[CatalogPage],
    ) {
        if matches!(self.transport, HttpTransport::Fixture) {
            return;
        }
        let clean_board = ArchiveStore::clean_board(board);
        let store_cloned = store.cloned();
        let site = self.site.clone();
        let client = self.clone();
        let pages = catalog.to_vec();
        let b = clean_board;

        self.spawn_background_download(async move {
            for page in pages {
                for thread in page.threads {
                    if let Some(tim) = thread.tim {
                        let ym = ArchiveStore::year_month_from_timestamp(thread.time);
                        if let Some(ref s) = store_cloned {
                            let _ = std::fs::create_dir_all(s.board_index_thumbnails_dir(&b, &ym));
                        }
                        let fname = format!("{}s.jpg", tim);
                        let already_present = match store_cloned.as_ref() {
                            Some(s) => {
                                let p = s.board_index_thumbnails_dir(&b, &ym).join(&fname);
                                s.is_valid_media(&p)
                            }
                            None => {
                                let k =
                                    client.scoped_board_thumbnail_filename_key(&b, &ym, &fname);
                                client.has_valid_private_media(&k)
                            }
                        };
                        if !already_present {
                            let t_url = site.thumbnail_url(&b, tim);
                            let _ = client
                                .download_and_save_board_thumbnail(
                                    &b,
                                    &ym,
                                    &t_url,
                                    &fname,
                                    store_cloned.as_ref(),
                                )
                                .await;
                        }
                    }
                }
            }
            client.tracker.active_count.fetch_sub(1, Ordering::SeqCst);
        });
    }

    async fn download_bytes(
        &self,
        url: &str,
        dest: &MediaKey,
        store: Option<&ArchiveStore>,
        retries: usize,
    ) -> Result<MediaKey, ApiError> {
        self.download_bytes_with_priority_and_source(
            url,
            dest,
            store,
            retries,
            RequestPriority::Background,
            None,
        )
        .await
    }

    async fn download_bytes_with_priority_and_source(
        &self,
        url: &str,
        dest: &MediaKey,
        store: Option<&ArchiveStore>,
        retries: usize,
        priority: RequestPriority,
        archive_source_domain: Option<&str>,
    ) -> Result<MediaKey, ApiError> {
        let HttpTransport::Reqwest(ref client) = self.transport else {
            return Err(ApiError::InvalidFormat(
                "Offline fixture transport".to_string(),
            ));
        };

        let origin = self.origin_for_url(url);
        let mut attempts = 0;
        let max_attempts = retries.max(1);
        let mut rate_limit_retried = false;
        let last_err: String;

        loop {
            attempts += 1;
            let permit = self
                .rate_limiter
                .acquire_media_permit(&origin, priority)
                .await;
            let (ua, referer) = self.resolve_archive_media_headers(url, archive_source_domain);
            let mut req = client
                .get(url)
                .header("User-Agent", ua)
                .header("Referer", referer)
                .header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")
                .header("Accept-Language", "en-US,en;q=0.9");
            if let Some(cookie_hdr) = self.effective_cookie_header_for_url(url) {
                req = req.header("Cookie", cookie_hdr);
            }

            log_web_request("GET", url);
            let send_res = req.send().await;
            match &send_res {
                Ok(resp) => log_web_response("GET", url, resp.status()),
                Err(e) => log_web_error("GET", url, e),
            }

            match send_res {
                Ok(res) => {
                    let status = res.status();
                    if status.is_success() {
                        self.ingest_response_cookies_from_headers(url, res.headers(), true);
                        let bytes = res.bytes().await.map_err(|e| {
                            ApiError::InvalidFormat(format!("Failed reading response stream: {}", e))
                        })?;
                        drop(permit);
                        self.rate_limiter.record_success(&origin);
                        match (dest, store) {
                            (MediaKey::Disk(path), Some(s)) => {
                                s.write_media_file(path, &bytes)
                                    .map_err(ApiError::InvalidFormat)?;
                                self.mark_media_updated(Some(s));
                            }
                            (MediaKey::Ephemeral(_), _) => {
                                self.store_private_media(dest.clone(), bytes.to_vec());
                            }
                            (MediaKey::Disk(_), None) => {
                                return Err(ApiError::InvalidFormat(
                                    "Cannot write disk MediaKey without ArchiveStore".to_string(),
                                ));
                            }
                        }
                        return Ok(dest.clone());
                    } else if status == reqwest::StatusCode::FORBIDDEN
                        || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                    {
                        let headers = res.headers().clone();
                        let retry_after = headers
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        let body = res.text().await.unwrap_or_default();
                        self.ingest_response_cookies_from_headers(url, &headers, false);
                        drop(permit);
                        if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                            let domain = self.cookie_domain_for_url(url);
                            self.cookie_store.mark_cf_challenged(&domain);
                            return Err(ApiError::CloudflareChallenge {
                                domain,
                                url: url.to_string(),
                                message: format!("HTTP {status} Cloudflare challenge"),
                            });
                        }
                        if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                            self.rate_limiter
                                .record_rate_limit_backoff(&origin, retry_after.as_deref());
                            if !rate_limit_retried {
                                rate_limit_retried = true;
                                continue;
                            }
                        }
                        last_err = format!("HTTP {} (attempt {})", status, attempts);
                        break;
                    } else if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                        let headers = res.headers().clone();
                        let retry_after = headers
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok());
                        self.ingest_response_cookies_from_headers(url, &headers, false);
                        drop(permit);
                        self.rate_limiter
                            .record_rate_limit_backoff(&origin, retry_after);
                        if !rate_limit_retried {
                            rate_limit_retried = true;
                            continue;
                        }
                        last_err = format!("HTTP {} (attempt {})", status, attempts);
                        break;
                    } else {
                        self.ingest_response_cookies_from_headers(url, res.headers(), false);
                        drop(permit);
                        last_err = format!("HTTP {}", status);
                        break;
                    }
                }
                Err(e) => {
                    drop(permit);
                    if attempts < max_attempts {
                        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                        continue;
                    }
                    last_err = format!("Network error: {}", e);
                    break;
                }
            }
        }

        Err(ApiError::InvalidFormat(last_err))
    }

    /// Downloads a thumbnail for board view into `store` (when `Some`) or `private_bytes` (when `None`).
    pub async fn download_and_save_board_thumbnail(
        &self,
        board: &str,
        year_month: &str,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        let dest = match store {
            Some(s) => MediaKey::Disk(s.board_index_thumbnails_dir(board, year_month).join(filename)),
            None => self.scoped_board_thumbnail_filename_key(board, year_month, filename),
        };
        if self.is_valid_media(store, &dest) {
            return Ok(dest);
        }
        self.download_bytes(media_url, &dest, store, 1).await
    }

    /// Downloads original media for board view into `store` (when `Some`) or `private_bytes` (when `None`).
    pub async fn download_and_save_board_original(
        &self,
        board: &str,
        year_month: &str,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        let dest = match store {
            Some(s) => MediaKey::Disk(s.board_index_media_dir(board, year_month).join(filename)),
            None => self.scoped_board_original_filename_key(board, year_month, filename),
        };
        if self.is_valid_media(store, &dest) {
            return Ok(dest);
        }
        self.download_bytes(media_url, &dest, store, 3).await
    }

    /// Downloads a thumbnail into the thread's dedicated `thumbnails/` folder (or `private_bytes`).
    pub async fn download_and_save_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        self.download_and_save_thumbnail_with_source(
            board,
            thread_no,
            op_time,
            media_url,
            filename,
            store,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_and_save_thumbnail_with_source(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
        archive_source_domain: Option<&str>,
    ) -> Result<MediaKey, ApiError> {
        let Some(s) = store else {
            let dest = self.scoped_thread_thumbnail_filename_key(board, thread_no, filename);
            if self.has_valid_private_media(&dest) {
                return Ok(dest);
            }
            let ym = ArchiveStore::year_month_from_timestamp(op_time);
            let board_thumb = self.scoped_board_thumbnail_filename_key(board, &ym, filename);
            if let Some(bytes) = self.get_private_media(&board_thumb)
                && ArchiveStore::check_magic_bytes_slice(&bytes)
            {
                self.store_private_media(dest.clone(), bytes);
                return Ok(dest);
            }
            return self
                .download_bytes_with_priority_and_source(
                    media_url,
                    &dest,
                    None,
                    1,
                    RequestPriority::Background,
                    archive_source_domain,
                )
                .await;
        };

        let thread_dir = s.resolve_thread_dir(board, op_time, thread_no);
        let thumb_dir = thread_dir.join("thumbnails");
        let dest_path = thumb_dir.join(filename);
        let dest = MediaKey::Disk(dest_path.clone());

        if s.is_valid_media(&dest_path) {
            return Ok(dest);
        }

        if let Some(ym_os) = thread_dir
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
        {
            let board_thumb = s.board_index_thumbnails_dir(board, ym_os).join(filename);
            if s.is_valid_media(&board_thumb) {
                let _ = std::fs::create_dir_all(&thumb_dir);
                if std::fs::copy(&board_thumb, &dest_path).is_ok() {
                    s.invalidate_negative_caches();
                    if s.is_valid_media(&dest_path) {
                        s.sync_thread_in_db(board, thread_no);
                        self.mark_media_updated(Some(s));
                        return Ok(dest);
                    }
                }
            }
        }

        let res = self
            .download_bytes_with_priority_and_source(
                media_url,
                &dest,
                Some(s),
                1,
                RequestPriority::Background,
                archive_source_domain,
            )
            .await;
        if res.is_ok() {
            s.sync_thread_in_db(board, thread_no);
        }
        res
    }

    /// Downloads a thread post's thumbnail, preferring `post.archive_thumb_url` when present and
    /// falling back to other enabled `ExternalArchive` providers if needed.
    pub async fn download_thread_post_thumbnail(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        post: &Post,
        from_external_archive: bool,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        let tim = post.tim.unwrap_or(post.no);
        let thumb_fname = format!("{tim}s.jpg");

        if let Some(existing) = self.resolve_thread_thumbnail(store, &clean_board, thread_no, post)
        {
            return Ok(existing);
        }

        if let Some(ref arch_thumb) = post.archive_thumb_url
            && !arch_thumb.is_empty()
            && let Ok(key) = self
                .download_and_save_thumbnail_with_source(
                    &clean_board,
                    thread_no,
                    op_time,
                    arch_thumb,
                    &thumb_fname,
                    store,
                    post.archive_source_domain.as_deref(),
                )
                .await
        {
            return Ok(key);
        }

        if !from_external_archive
            && post.archive_thumb_url.is_none()
            && let Some(site_thumb) = post.thumbnail_url(&self.site, &clean_board)
            && let Ok(key) = self
                .download_and_save_thumbnail(
                    &clean_board,
                    thread_no,
                    op_time,
                    &site_thumb,
                    &thumb_fname,
                    store,
                )
                .await
        {
            return Ok(key);
        }

        // Fallback across enabled ExternalArchives for this board
        for provider in self
            .external_archives()
            .iter()
            .filter(|p| p.covers_board(&clean_board))
        {
            let origin = RateLimitOrigin::external_archive(&provider.domain);
            let url = provider.foolfuuka_post_url(&clean_board, post.no);
            if let TransportOutcome::Ok(body) = self
                .send_conditional_get_with_origin(&origin, &url, None, RequestPriority::Background)
                .await
                && let Ok(lookup) = parse_foolfuuka_post_response(&body, &clean_board)
                && let Some(ref alt_thumb) = lookup.post.archive_thumb_url
                && post.archive_thumb_url.as_ref() != Some(alt_thumb)
                && let Ok(key) = self
                    .download_and_save_thumbnail_with_source(
                        &clean_board,
                        thread_no,
                        op_time,
                        alt_thumb,
                        &thumb_fname,
                        store,
                        Some(&provider.domain),
                    )
                    .await
            {
                return Ok(key);
            }
        }

        Err(ApiError::NotFound(format!(
            "Thumbnail unavailable for /{clean_board}/#{}",
            post.no
        )))
    }

    /// Downloads a thread post's full-size original media, preferring `post.archive_media_url`
    /// when present and falling back across enabled `files`-capable `ExternalArchive` providers
    /// when the primary text archive lacks `files` coverage or returns null/404.
    pub async fn download_thread_post_original_with_fallback(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        post: &Post,
        from_external_archive: bool,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        let clean_board = ArchiveStore::clean_board(board);
        if let Some(existing) = self.resolve_thread_media(store, &clean_board, thread_no, post) {
            return Ok(existing);
        }

        let filename = ArchiveStore::post_original_filename(post);
        let eff_op_time = if op_time > 0 { op_time } else { post.time };

        if let Some(ref arch_media) = post.archive_media_url
            && !arch_media.is_empty()
            && let Ok(key) = self
                .download_and_save_original_with_source(
                    &clean_board,
                    thread_no,
                    eff_op_time,
                    arch_media,
                    &filename,
                    store,
                    post.archive_source_domain.as_deref(),
                )
                .await
        {
            return Ok(key);
        }

        if !from_external_archive && post.archive_media_url.is_none() {
            let tim = post.tim.unwrap_or(post.no);
            let ext = post.ext.as_deref().unwrap_or(".jpg");
            let site_url = self.site.image_url(&clean_board, tim, ext);
            if let Ok(key) = self
                .download_and_save_original(
                    &clean_board,
                    thread_no,
                    eff_op_time,
                    &site_url,
                    &filename,
                    store,
                )
                .await
            {
                return Ok(key);
            }
        }

        // Consult enabled `files`-capable ExternalArchives for this board
        for provider in self
            .external_archives()
            .iter()
            .filter(|p| p.covers_files(&clean_board))
        {
            let origin = RateLimitOrigin::external_archive(&provider.domain);
            let url = provider.foolfuuka_post_url(&clean_board, post.no);
            if let TransportOutcome::Ok(body) = self
                .send_conditional_get_with_origin(
                    &origin,
                    &url,
                    None,
                    RequestPriority::Interactive,
                )
                .await
                && let Ok(lookup) = parse_foolfuuka_post_response(&body, &clean_board)
                && let Some(ref alt_media) = lookup.post.archive_media_url
                && !alt_media.is_empty()
                && post.archive_media_url.as_ref() != Some(alt_media)
                && let Ok(key) = self
                    .download_and_save_original_with_source(
                        &clean_board,
                        thread_no,
                        eff_op_time,
                        alt_media,
                        &filename,
                        store,
                        Some(&provider.domain),
                    )
                    .await
            {
                return Ok(key);
            }
        }

        Err(ApiError::NotFound(
            "File unavailable on archive".to_string(),
        ))
    }

    /// Downloads an original full-resolution image or video into the thread's archive folder
    /// (or `private_bytes` when `store` is `None`).
    pub async fn download_and_save_original(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        self.download_and_save_original_with_source(
            board,
            thread_no,
            op_time,
            media_url,
            filename,
            store,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_and_save_original_with_source(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
        archive_source_domain: Option<&str>,
    ) -> Result<MediaKey, ApiError> {
        let dest = match store {
            Some(s) => MediaKey::Disk(
                s.resolve_thread_dir(board, op_time, thread_no)
                    .join(filename),
            ),
            None => self.scoped_thread_original_filename_key(board, thread_no, filename),
        };

        if self.is_valid_media(store, &dest) {
            return Ok(dest);
        }

        {
            let mut in_flight = match self.tracker.in_flight.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !in_flight.insert(dest.clone()) {
                return Ok(dest);
            }
            self.tracker.active_count.fetch_add(1, Ordering::SeqCst);
        }

        struct DownloadGuard<'a> {
            tracker: &'a DownloadTracker,
            store: Option<&'a ArchiveStore>,
            dest: MediaKey,
        }
        impl Drop for DownloadGuard<'_> {
            fn drop(&mut self) {
                if let Ok(mut dl) = self.tracker.in_flight.lock() {
                    dl.remove(&self.dest);
                }
                self.tracker.active_count.fetch_sub(1, Ordering::SeqCst);
                if let Some(s) = self.store {
                    s.invalidate_negative_caches();
                }
                self.tracker.media_updated.store(true, Ordering::Release);
                self.tracker.media_notify.notify_waiters();
            }
        }
        let _guard = DownloadGuard {
            tracker: &self.tracker,
            store,
            dest: dest.clone(),
        };

        let res = self
            .download_bytes_with_priority_and_source(
                media_url,
                &dest,
                store,
                3,
                RequestPriority::Interactive,
                archive_source_domain,
            )
            .await;
        if res.is_ok()
            && let Some(s) = store
        {
            s.sync_thread_in_db(board, thread_no);
        }
        res
    }

    /// Downloads media (delegating to thumbnail or original based on filename).
    pub async fn download_and_save_media(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        if filename.ends_with("s.jpg") || filename.ends_with("s.png") {
            self.download_and_save_thumbnail(
                board, thread_no, op_time, media_url, filename, store,
            )
            .await
        } else {
            self.download_and_save_original(
                board, thread_no, op_time, media_url, filename, store,
            )
            .await
        }
    }

    /// Downloads and saves a country flag icon into `{storage_dir}/flags/{code}.gif`
    /// (or `private_bytes` when `store` is `None`).
    pub async fn download_and_save_flag(
        &self,
        code: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        let flag_key = match store {
            Some(s) => MediaKey::Disk(s.country_flag_path(code)),
            None => self.scoped_flag_key(code),
        };
        if self.is_valid_media(store, &flag_key) {
            return Ok(flag_key);
        }
        let url1 = self.site.country_flag_url(code);
        match self.download_bytes(&url1, &flag_key, store, 1).await {
            Ok(p) => Ok(p),
            Err(_) => {
                let url2 = self.site.troll_flag_url(code);
                self.download_bytes(&url2, &flag_key, store, 1).await
            }
        }
    }

    /// Fetches a 4chan T-Captcha challenge for `(board, thread_no)` through the active `HttpTransport`.
    pub async fn fetch_captcha(
        &self,
        board: &str,
        thread_no: u64,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::CaptchaChallenge, String> {
        self.fetch_captcha_with_ticket(board, thread_no, None, user_agent, cookie_header)
            .await
    }

    /// Fetches a 4chan T-Captcha challenge with an optional persisted `ticket` token.
    pub async fn fetch_captcha_with_ticket(
        &self,
        board: &str,
        thread_no: u64,
        ticket: Option<&str>,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::CaptchaChallenge, String> {
        let url = self.site.captcha_url_with_ticket(board, thread_no, ticket);
        match &self.transport {
            HttpTransport::Fixture => {
                let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
                let json = format!(
                    r#"{{"c":"fixture_challenge_token","ttl":180,"cd":3,"img":"{}","img_width":220,"img_height":80,"bg":"{}","bg_width":270}}"#,
                    png_b64, png_b64
                );
                super::posting::parse_captcha_json(&json)
            }
            HttpTransport::Reqwest(client) => {
                self.rate_limiter
                    .acquire_api_slot(&RateLimitOrigin::ChanSite, RequestPriority::Interactive)
                    .await;
                log_web_request("GET", &url);
                let eff_ua = if user_agent.trim().is_empty() {
                    self.effective_user_agent_for_url(&url)
                } else {
                    user_agent.to_string()
                };
                let eff_cookies = cookie_header
                    .map(str::to_string)
                    .or_else(|| self.effective_cookie_header_for_url(&url));
                let mut req = client
                    .get(&url)
                    .header("User-Agent", eff_ua)
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .header("Accept", "application/json, text/html, */*")
                    .header("Referer", self.site.board_referer_url(board));
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("GET", &url, &e);
                    format!("Failed to load captcha: {}", e)
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("GET", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let body = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read captcha response: {}", e))?;
                if status == reqwest::StatusCode::FORBIDDEN
                    || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                        let domain = self.cookie_domain_for_url(&url);
                        self.cookie_store.mark_cf_challenged(&domain);
                    }
                    return Err(format!(
                        "HTTP {} (Cloudflare challenge) — copy your browser's requestHeaders / cf_clearance and matching User-Agent into Settings → Auth & Posting.",
                        status
                    ));
                }
                self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                let mut challenge = super::posting::parse_captcha_json(&body)?;
                challenge.set_cookies = set_cookies;
                Ok(challenge)
            }
        }
    }

    /// Submits a new thread (`resto == 0`) or reply (`resto > 0`) to `{sys_base}/{board}/post`.
    pub async fn submit_post(
        &self,
        post_req: &super::posting::PostSubmissionRequest,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::PostSubmissionOutcome, String> {
        let url = self.site.post_url(&post_req.board);
        let (content_type, body_bytes) = super::posting::build_multipart_post_body(post_req)?;

        match &self.transport {
            HttpTransport::Fixture => {
                if post_req.comment.trim().is_empty()
                    && post_req.file_path.is_none()
                    && post_req.clipboard_image_png.is_none()
                {
                    let err_html = r#"<html><body><span id="errmsg">Error: No text or file entered.</span></body></html>"#;
                    return super::posting::parse_post_response_html(
                        &post_req.board,
                        post_req.resto,
                        err_html,
                        Vec::new(),
                    );
                }
                if post_req.captcha_response.trim().eq_ignore_ascii_case("wrong") {
                    let err_html = r#"<html><body><span id="errmsg">Error: You seem to have mistyped the CAPTCHA. Please try again.</span></body></html>"#;
                    return super::posting::parse_post_response_html(
                        &post_req.board,
                        post_req.resto,
                        err_html,
                        Vec::new(),
                    );
                }
                let post_no = if post_req.resto == 0 {
                    999001
                } else {
                    post_req.resto.saturating_add(77)
                };
                let thread_no = if post_req.resto == 0 {
                    post_no
                } else {
                    post_req.resto
                };
                let html = format!(
                    r#"<html><body>Post successful!<!-- thread:{},no:{} --></body></html>"#,
                    thread_no, post_no
                );
                super::posting::parse_post_response_html(
                    &post_req.board,
                    post_req.resto,
                    &html,
                    Vec::new(),
                )
            }
            HttpTransport::Reqwest(client) => {
                self.rate_limiter
                    .acquire_api_slot(&RateLimitOrigin::ChanSite, RequestPriority::Interactive)
                    .await;
                log_web_request("POST", &url);
                let eff_ua = if user_agent.trim().is_empty() {
                    self.effective_user_agent_for_url(&url)
                } else {
                    user_agent.to_string()
                };
                let eff_cookies = cookie_header
                    .map(str::to_string)
                    .or_else(|| self.effective_cookie_header_for_url(&url));
                let mut req = client
                    .post(&url)
                    .header("User-Agent", eff_ua)
                    .header(
                        "Accept",
                        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8",
                    )
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .header("Content-Type", content_type)
                    .header("Origin", self.site.site_origin_url())
                    .header("Referer", &url)
                    .header("Sec-Fetch-Dest", "document")
                    .header("Sec-Fetch-Mode", "navigate")
                    .header("Sec-Fetch-Site", "none")
                    .header("Sec-Fetch-User", "?1")
                    .body(body_bytes);
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("POST", &url, &e);
                    format!("Post submission failed: {}", e)
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let html = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read post response: {}", e))?;
                if Self::is_cloudflare_challenge_response(status, &headers, &html) {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    let domain = self.cookie_domain_for_url(&url);
                    self.cookie_store.mark_cf_challenged(&domain);
                } else {
                    self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                }
                super::posting::parse_post_response_html(
                    &post_req.board,
                    post_req.resto,
                    &html,
                    set_cookies,
                )
            }
        }
    }

    /// Authenticates a 4chan Pass Token and PIN against `{sys_base}/auth`.
    pub async fn authenticate_pass(
        &self,
        token: &str,
        pin: &str,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<super::posting::PassAuthOutcome, String> {
        let url = self.site.auth_url();
        let form_body = format!(
            "act=do_login&id={}&pin={}&long_login=1",
            super::posting::url_encode_form_value(token.trim()),
            super::posting::url_encode_form_value(pin.trim())
        );

        match &self.transport {
            HttpTransport::Fixture => {
                if token.trim().is_empty() || pin.trim().is_empty() {
                    return Err("Error: You have left one or more fields blank.".to_string());
                }
                let dom = self.site.primary_cookie_domain();
                let set_cookies = vec![
                    format!("pass_id={}_session; Path=/; Domain=.{dom}", token.trim()),
                    format!("pass_enabled=1; Path=/; Domain=.{dom}"),
                ];
                super::posting::parse_pass_auth_response(
                    r#"{"status":"SUCCESS","message":"Your device is now authorized."}"#,
                    set_cookies,
                )
            }
            HttpTransport::Reqwest(client) => {
                self.rate_limiter
                    .acquire_api_slot(&RateLimitOrigin::ChanSite, RequestPriority::Interactive)
                    .await;
                log_web_request("POST", &url);
                let eff_ua = if user_agent.trim().is_empty() {
                    self.effective_user_agent_for_url(&url)
                } else {
                    user_agent.to_string()
                };
                let eff_cookies = cookie_header
                    .map(str::to_string)
                    .or_else(|| self.effective_cookie_header_for_url(&url));
                let mut req = client
                    .post(&url)
                    .header("User-Agent", eff_ua)
                    .header("Accept", "application/json, text/html, */*; q=0.8")
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .header("Origin", &self.site.sys_base)
                    .header("Referer", &url)
                    .body(form_body);
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("POST", &url, &e);
                    format!("4chan Pass request failed: {}", e)
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let body = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read auth response: {}", e))?;
                if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    let domain = self.cookie_domain_for_url(&url);
                    self.cookie_store.mark_cf_challenged(&domain);
                } else {
                    self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                }
                super::posting::parse_pass_auth_response(&body, set_cookies)
            }
        }
    }

    /// Deletes a post or its file attachment via `{sys_base}/{board}/imgboard.php` (`mode=usrdel`).
    pub async fn delete_post(
        &self,
        del_req: &super::posting::DeletePostRequest,
        user_agent: &str,
        cookie_header: Option<&str>,
    ) -> Result<(), String> {
        let url = self.site.delete_url(&del_req.board);
        let form_body = super::posting::build_delete_form_body(del_req);

        match &self.transport {
            HttpTransport::Fixture => {
                if del_req.password.trim().is_empty() || del_req.password.trim() == "wrong" {
                    let err_html = r#"<html><body><span id="errmsg">Error: Password incorrect.</span></body></html>"#;
                    return super::posting::parse_delete_response_html(err_html);
                }
                super::posting::parse_delete_response_html("<html><body></body></html>")
            }
            HttpTransport::Reqwest(client) => {
                self.rate_limiter
                    .acquire_api_slot(&RateLimitOrigin::ChanSite, RequestPriority::Interactive)
                    .await;
                log_web_request("POST", &url);
                let eff_ua = if user_agent.trim().is_empty() {
                    self.effective_user_agent_for_url(&url)
                } else {
                    user_agent.to_string()
                };
                let eff_cookies = cookie_header
                    .map(str::to_string)
                    .or_else(|| self.effective_cookie_header_for_url(&url));
                let mut req = client
                    .post(&url)
                    .header("User-Agent", eff_ua)
                    .header("Accept", "text/html,application/xhtml+xml,*/*;q=0.8")
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .header("Origin", self.site.site_origin_url())
                    .header("Referer", self.site.board_referer_url(&del_req.board))
                    .body(form_body);
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    log_web_error("POST", &url, &e);
                    format!("Delete request failed: {}", e)
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let html = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read delete response: {}", e))?;
                if Self::is_cloudflare_challenge_response(status, &headers, &html) {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    let domain = self.cookie_domain_for_url(&url);
                    self.cookie_store.mark_cf_challenged(&domain);
                } else {
                    self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                }
                super::posting::parse_delete_response_html(&html)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_download_background_methods_never_panic_without_active_tokio_reactor() {
        let handle = std::thread::spawn(|| {
            assert!(
                tokio::runtime::Handle::try_current().is_err(),
                "test thread must not have an active Tokio reactor"
            );
            let client = ChanClient::new(ChanSite::four_chan());
            let mut thread = parse_thread(FIXTURE_THREAD).expect("parse fixture thread");
            for p in &mut thread.posts {
                p.tim = None;
                p.ext = None;
                p.country = None;
            }
            let mut index = parse_index_page(FIXTURE_INDEX_PAGE).expect("parse fixture index");
            for t in &mut index.threads {
                for p in &mut t.posts {
                    p.tim = None;
                    p.ext = None;
                    p.country = None;
                }
            }
            let catalog = vec![CatalogPage {
                page: 1,
                threads: Vec::new(),
            }];

            client.download_thread_media(None, "g", &thread);
            client.download_index_thumbnails(None, "g", &index);
            client.download_catalog_thumbnails(None, "g", &catalog);
        });
        handle
            .join()
            .expect("background download methods must never panic without Tokio reactor");
    }
}
