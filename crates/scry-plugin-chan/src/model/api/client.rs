use super::external_archive::{
    ExternalArchiveProvider, FoolFuukaPostLookup, default_external_archive_providers,
    parse_foolfuuka_post_response, parse_foolfuuka_thread_response,
};
use super::post::{MediaRef, Post, sanitize_flag_id};
pub use super::{RateLimitConfig, RateLimitOrigin, RequestPriority};
use super::{
    parse_site_boards, parse_site_catalog, parse_site_index_page, parse_site_thread, parse_thread,
    ApiError, BoardsResponse, CatalogPage, CatalogResponse, CatalogThread, ChanDialect, ChanSite,
    IndexPage, SiteId, Thread,
};
use crate::model::archive_store::{ArchiveStore, VALID_1X1_JPEG, VALID_1X1_PNG};
use scry_core::MediaKey;
use scry_plugin_sdk::{EndpointInflightHandle, EndpointRateLimiter};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

#[derive(Debug, Clone)]
enum CoalescedThreadError {
    NotFound(String),
    InvalidFormat(String),
    CloudflareChallenge {
        domain: String,
        url: String,
        message: String,
    },
}

impl From<ApiError> for CoalescedThreadError {
    fn from(err: ApiError) -> Self {
        match err {
            ApiError::NotFound(m) => Self::NotFound(m),
            ApiError::Json(e) => Self::InvalidFormat(e.to_string()),
            ApiError::InvalidFormat(m) => Self::InvalidFormat(m),
            ApiError::CloudflareChallenge {
                domain,
                url,
                message,
            } => Self::CloudflareChallenge {
                domain,
                url,
                message,
            },
        }
    }
}

impl From<CoalescedThreadError> for ApiError {
    fn from(err: CoalescedThreadError) -> Self {
        match err {
            CoalescedThreadError::NotFound(m) => Self::NotFound(m),
            CoalescedThreadError::InvalidFormat(m) => Self::InvalidFormat(m),
            CoalescedThreadError::CloudflareChallenge {
                domain,
                url,
                message,
            } => Self::CloudflareChallenge {
                domain,
                url,
                message,
            },
        }
    }
}

fn fallback_background_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RT: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        let worker_threads = scry_plugin_sdk::default_io_worker_threads();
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
/// matching `scry_plugin_sdk::SharedPrivateBytes` without introducing any GUI dependency.
pub type EphemeralMediaBytes = Arc<RwLock<HashMap<String, Arc<[u8]>>>>;

type SharedHttpValidators = Arc<RwLock<HashMap<(SiteId, bool, String), String>>>;

#[derive(Debug, Default)]
struct DownloadTracker {
    active_count: AtomicUsize,
    media_updated: AtomicBool,
    media_notify: Arc<tokio::sync::Notify>,
    in_flight: Mutex<HashSet<MediaKey>>,
    catalog_thumb_gen: Mutex<HashMap<(String, bool), u64>>,
}

pub const FIXTURE_INDEX_PAGE: &str = include_str!("../../../tests/fixtures/index_page.json");
pub const FIXTURE_THREAD: &str = include_str!("../../../tests/fixtures/thread.json");
pub const FIXTURE_THREAD_110111460: &str =
    include_str!("../../../tests/fixtures/thread_110111460.json");
pub const FIXTURE_CATALOG: &str = include_str!("../../../tests/fixtures/catalog.json");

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
        reason: Option<String>,
    },
    Unavailable,
}

#[derive(Debug, Clone)]
struct ReqwestClients {
    client: reqwest::Client,
    no_redirect: reqwest::Client,
}

#[derive(Debug, Clone)]
enum HttpTransport {
    Reqwest {
        clients: Arc<RwLock<Result<ReqwestClients, String>>>,
    },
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
/// (`Reqwest` vs offline `Fixture`), origin-scoped [`scry_plugin_sdk::SharedCookieStore`],
/// in-flight download tracking, and ephemeral private-tab media bytes.
#[derive(Debug, Clone)]
pub(crate) struct ChanClient {
    transport: HttpTransport,
    pub site: ChanSite,
    tracker: Arc<DownloadTracker>,
    private_bytes: EphemeralMediaBytes,
    http_validators: SharedHttpValidators,
    rate_limiter: EndpointRateLimiter,
    external_archives: Arc<RwLock<Vec<ExternalArchiveProvider>>>,
    archive_settings: Arc<RwLock<scry_core::ArchiveSettings>>,
    cookie_store: scry_plugin_sdk::SharedCookieStore,
    sandbox_guard: scry_plugin_sdk::SandboxRedirectGuard,
    proxy_policy: Arc<RwLock<scry_core::ProxyPolicy>>,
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

/// Helper to log HTTP request errors with tracing with rich diagnostic details,
/// redacting any embedded credentials matching `proxy_url`.
pub fn log_web_error_with_proxy(method: &str, url: &str, err: &reqwest::Error, proxy_url: &str) {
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

    let safe_err = scry_core::redact_proxy_error(&err.to_string(), proxy_url);
    details.push(format!("error: \"{safe_err}\""));

    let mut curr = std::error::Error::source(err);
    let mut depth = 1;
    while let Some(src) = curr {
        let safe_src = scry_core::redact_proxy_error(&src.to_string(), proxy_url);
        details.push(format!("cause[{depth}]: \"{safe_src}\""));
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

/// Helper to log HTTP request errors with tracing with rich diagnostic details.
pub fn log_web_error(method: &str, url: &str, err: &reqwest::Error) {
    log_web_error_with_proxy(method, url, err, "");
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
        let sandbox_guard = scry_plugin_sdk::SandboxRedirectGuard::new(false, 10);
        let policy = scry_core::ProxyPolicy::system();
        let clients = Self::build_reqwest_clients(&sandbox_guard, &policy);
        let default_archives = default_external_archive_providers();
        let specs = site.all_cookie_domain_specs(&default_archives);
        let fallback_dom = site.primary_cookie_domain();
        Self {
            transport: HttpTransport::Reqwest {
                clients: Arc::new(RwLock::new(clients)),
            },
            site,
            tracker: Arc::new(DownloadTracker::default()),
            private_bytes: Arc::new(RwLock::new(HashMap::new())),
            http_validators: Arc::new(RwLock::new(HashMap::new())),
            rate_limiter: EndpointRateLimiter::new(rate_limits.to_endpoint_config()),
            external_archives: Arc::new(RwLock::new(default_archives)),
            archive_settings: Arc::new(RwLock::new(scry_core::ArchiveSettings::default())),
            cookie_store: scry_plugin_sdk::SharedCookieStore::in_memory_with_specs(
                &fallback_dom,
                &specs,
            ),
            sandbox_guard,
            proxy_policy: Arc::new(RwLock::new(policy)),
            is_private_scope: false,
        }
    }

    fn build_reqwest_clients(
        sandbox_guard: &scry_plugin_sdk::SandboxRedirectGuard,
        policy: &scry_core::ProxyPolicy,
    ) -> Result<ReqwestClients, String> {
        let default_timeout = Some(std::time::Duration::from_secs(30));
        let client = scry_plugin_sdk::http::build_origin_http_client_with_proxy(
            default_timeout,
            Some(sandbox_guard.clone()),
            policy,
        )?;
        let no_redirect = scry_plugin_sdk::http::build_origin_http_client_with_proxy(
            default_timeout,
            None,
            policy,
        )?;
        Ok(ReqwestClients {
            client,
            no_redirect,
        })
    }

    /// Rebuilds the underlying `reqwest::Client` instances live with `policy`.
    /// If `policy` is invalid or fails to build, this client **fails closed** by storing the
    /// redacted error so subsequent requests return an error instead of falling back to direct.
    pub fn set_proxy_policy(&self, policy: &scry_core::ProxyPolicy) -> Result<(), String> {
        if let Ok(mut guard) = self.proxy_policy.write() {
            *guard = policy.clone();
        }
        match &self.transport {
            HttpTransport::Fixture => policy.validate(),
            HttpTransport::Reqwest { clients } => {
                let built = Self::build_reqwest_clients(&self.sandbox_guard, policy);
                match built {
                    Ok(next) => {
                        if let Ok(mut guard) = clients.write() {
                            *guard = Ok(next);
                        }
                        Ok(())
                    }
                    Err(err) => {
                        if let Ok(mut guard) = clients.write() {
                            *guard = Err(err.clone());
                        }
                        Err(err)
                    }
                }
            }
        }
    }

    /// Returns a snapshot of the active [`scry_core::ProxyPolicy`].
    pub fn proxy_policy(&self) -> scry_core::ProxyPolicy {
        match self.proxy_policy.read() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    fn reqwest_clients_snapshot(&self) -> Result<Option<ReqwestClients>, String> {
        match &self.transport {
            HttpTransport::Fixture => Ok(None),
            HttpTransport::Reqwest { clients } => {
                let snap = match clients.read() {
                    Ok(g) => g.clone(),
                    Err(p) => p.into_inner().clone(),
                };
                snap.map(Some)
            }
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
            http_validators: Arc::new(RwLock::new(HashMap::new())),
            rate_limiter: EndpointRateLimiter::new(RateLimitConfig::default().to_endpoint_config()),
            external_archives: Arc::new(RwLock::new(default_archives)),
            archive_settings: Arc::new(RwLock::new(scry_core::ArchiveSettings::default())),
            cookie_store: scry_plugin_sdk::SharedCookieStore::in_memory_with_specs(
                &fallback_dom,
                &specs,
            ),
            sandbox_guard: scry_plugin_sdk::SandboxRedirectGuard::new(true, 10),
            proxy_policy: Arc::new(RwLock::new(scry_core::ProxyPolicy::system())),
            is_private_scope: false,
        }
    }

    /// Returns a cloned [`ChanClient`] handle scoped to `is_private` (`PrivateTab` vs normal tab),
    /// sharing all rate-limiters, cookie stores, `User-Agent` state, and media buffers.
    pub fn for_tab(&self, is_private: bool) -> Self {
        let mut cloned = self.clone();
        if self.is_sandboxed() && !self.site.is_loopback() {
            cloned.transport = HttpTransport::Fixture;
        }
        cloned.is_private_scope = is_private;
        cloned
    }

    /// Returns a cloned [`ChanClient`] bound to `site`, sharing transport, rate-limiter,
    /// cookie store, download tracker, and ephemeral media buffers.
    pub fn with_site(&self, site: ChanSite) -> Self {
        let mut cloned = self.clone();
        if self.is_sandboxed() && !site.is_loopback() {
            cloned.transport = HttpTransport::Fixture;
        }
        cloned.site = site;
        cloned
    }

    pub fn site_rate_limit_origin(&self) -> RateLimitOrigin {
        RateLimitOrigin::for_site(&self.site.id)
    }

    pub fn is_private_scope(&self) -> bool {
        self.is_private_scope
    }

    pub fn cookie_store(&self) -> &scry_plugin_sdk::SharedCookieStore {
        &self.cookie_store
    }

    pub fn set_cookie_store(&mut self, store: scry_plugin_sdk::SharedCookieStore) {
        self.cookie_store = store;
    }

    pub fn default_user_agent(&self) -> String {
        self.cookie_store.default_user_agent()
    }

    pub fn set_default_user_agent(&self, ua: impl Into<String>) {
        self.cookie_store.set_default_user_agent(ua);
    }

    pub fn use_account_cookies_in_private_tabs(&self) -> bool {
        self.cookie_store.use_account_cookies_in_private_tabs()
    }

    pub fn set_use_account_cookies_in_private_tabs(&self, enabled: bool) {
        self.cookie_store.set_use_account_cookies_in_private_tabs(enabled);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.sandbox_guard.is_sandboxed()
    }

    pub fn set_is_sandboxed(&self, sandboxed: bool) {
        self.sandbox_guard.set_sandboxed(sandboxed);
    }

    /// Resolves the outgoing `User-Agent` for `url`, preferring any per-domain bound `User-Agent`
    /// in [`scry_plugin_sdk::SharedCookieStore`] over the global `default_user_agent`.
    pub fn effective_user_agent_for_url(&self, url: &str) -> String {
        self.cookie_store
            .effective_user_agent_for_url(url, self.is_private_scope)
    }

    /// Resolves the outgoing RFC 6265 domain-matched `Cookie` header for `url` under this handle's
    /// `(is_private_scope, use_account_cookies_in_private_tabs)` policy.
    pub fn effective_cookie_header_for_url(&self, url: &str) -> Option<String> {
        self.cookie_store
            .effective_cookie_header_for_url(url, self.is_private_scope)
    }

    fn cookie_domain_for_url(&self, url: &str) -> String {
        let specs = self.cookie_store.domain_specs();
        if let Some(host) = scry_core::extract_url_host(url) {
            let resolved = scry_core::resolve_domain_key(&host, &specs);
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

    pub(crate) fn is_poisoned_bundled_fixture_json(raw: &str) -> bool {
        raw.contains("\"semantic_url\": \"official-rust-desktop-client-development\"")
            || raw.contains("Welcome to the official thread for <strong>scry-chan</strong>")
            || (raw.contains("\"no\": 100000000")
                && raw.contains("Official Rust Desktop Client Development"))
    }

    pub(crate) fn is_poisoned_bundled_fixture_thread(thread: &Thread) -> bool {
        let Some(op) = thread.op() else {
            return false;
        };
        if op.no == 100_000_000
            && op.sub.as_deref() == Some("Official Rust Desktop Client Development")
        {
            return true;
        }
        op.com.as_deref().is_some_and(|c| {
            c.contains("Welcome to the official thread for <strong>scry-chan</strong>")
                || (c.starts_with("Discussion thread #")
                    && thread
                        .posts
                        .get(1)
                        .and_then(|r| r.com.as_deref())
                        .is_some_and(|rc| rc.contains("First reply in the thread!")))
        })
    }

    fn challenge_message_for_status(status: u16, reason: Option<String>) -> String {
        reason.unwrap_or_else(|| format!("HTTP {status} Cloudflare challenge"))
    }

    fn browser_open_url_for_challenge(&self, raw_url: &str) -> String {
        if self.site.dialect != ChanDialect::LynxChan {
            return raw_url.to_string();
        }
        let base = self.site.api_base.trim_end_matches('/');
        let Some(rest) = raw_url.strip_prefix(base) else {
            return raw_url.to_string();
        };
        if rest == "/webring.json" || rest == "/index.json" || rest.starts_with("/boards.js") {
            return format!("{base}/");
        }
        if let Some(board) = rest
            .strip_prefix('/')
            .and_then(|s| s.strip_suffix("/catalog.json"))
            && !board.is_empty()
        {
            return format!("{base}/{board}/catalog.html");
        }
        if let Some(mid) = rest.strip_prefix('/').and_then(|s| s.strip_suffix(".json")) {
            if let Some((board, tno)) = mid.split_once("/res/")
                && !board.is_empty()
                && !tno.is_empty()
            {
                return format!("{base}/{board}/res/{tno}.html");
            }
            if let Some((board, page_str)) = mid.rsplit_once('/')
                && !board.is_empty()
                && !page_str.is_empty()
                && page_str.chars().all(|c| c.is_ascii_digit())
            {
                return if page_str == "1" {
                    format!("{base}/{board}/")
                } else {
                    format!("{base}/{board}/{page_str}.html")
                };
            }
        }
        raw_url.to_string()
    }

    fn is_powblock_challenge_response(headers: &reqwest::header::HeaderMap, body: &str) -> bool {
        if headers
            .get("x-powblock-status")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("required"))
        {
            return true;
        }
        let is_html = headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"));
        is_html
            && (body.contains("<title>POWBlock Check")
                || body.contains("/.NULL/POW")
                || body.contains("<title>Terms of Service")
                || body.contains("/.static/pages/disclaimer.html"))
    }

    fn is_cloudflare_challenge_response(
        status: reqwest::StatusCode,
        headers: &reqwest::header::HeaderMap,
        body: &str,
    ) -> bool {
        if Self::is_powblock_challenge_response(headers, body) {
            return true;
        }
        if matches!(
            status,
            reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::SERVICE_UNAVAILABLE
        ) && body.to_ascii_lowercase().contains("powblock")
        {
            return true;
        }
        let cf_mitigated = headers.get("cf-mitigated").and_then(|v| v.to_str().ok());
        let content_type = headers.get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok());
        scry_plugin_sdk::http::is_cloudflare_challenge_response(
            status.as_u16(),
            cf_mitigated,
            content_type,
            body,
        )
    }

    fn detect_site_html_or_pow_gate(
        &self,
        url: &str,
        headers: &reqwest::header::HeaderMap,
        body: &str,
    ) -> Option<&'static str> {
        if headers
            .get("x-powblock-status")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("required"))
        {
            return Some("HTTP 200 anti-bot POWBlock check required");
        }
        let is_html = headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"));
        if is_html && (body.contains("<title>POWBlock Check") || body.contains("/.NULL/POW")) {
            return Some("HTTP 200 anti-bot POWBlock check required");
        }
        if is_html
            && (body.contains("<title>Terms of Service")
                || body.contains("/.static/pages/disclaimer.html"))
        {
            return Some(
                "Terms of Service gate — open in browser, accept Terms of Service, then import cookies",
            );
        }
        if self.site.dialect == ChanDialect::LynxChan
            && is_html
            && (url.ends_with(".json") || url.contains("json=1"))
            && !body.trim_start().starts_with(['{', '['])
        {
            return Some(
                "HTML site gate returned instead of JSON — open in browser, complete verification, then import cookies",
            );
        }
        None
    }

    fn detect_challenge_response(
        &self,
        url: &str,
        status: reqwest::StatusCode,
        headers: &reqwest::header::HeaderMap,
        body: &str,
    ) -> Option<String> {
        if let Some(reason) = self.detect_site_html_or_pow_gate(url, headers, body) {
            return Some(reason.to_string());
        }
        if status != reqwest::StatusCode::FORBIDDEN
            && status != reqwest::StatusCode::SERVICE_UNAVAILABLE
        {
            return None;
        }
        if body.to_ascii_lowercase().contains("powblock") {
            return Some(format!(
                "HTTP {} anti-bot POWBlock challenge",
                status.as_u16()
            ));
        }
        if headers
            .get("cf-mitigated")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().contains("challenge"))
            || body.contains("Just a moment...")
            || body.contains("__cf_chl_opt")
            || body.contains("_cf_chl_opt")
            || body.contains("cf-browser-verification")
            || body.contains("Attention Required! | Cloudflare")
            || body.contains("challenge-platform")
        {
            return Some(format!("HTTP {} Cloudflare challenge", status.as_u16()));
        }
        if status == reqwest::StatusCode::FORBIDDEN && self.site.dialect == ChanDialect::LynxChan {
            return Some(
                "HTTP 403 site gate — open in browser, complete verification, then import cookies"
                    .to_string(),
            );
        }
        None
    }

    fn resolve_ims_validator(
        &self,
        url: &str,
        store: Option<&ArchiveStore>,
        fallback_path: Option<&Path>,
    ) -> Option<String> {
        let key = (
            self.site.id.clone(),
            self.is_private_scope,
            url.to_string(),
        );
        if let Ok(guard) = self.http_validators.read()
            && let Some(val) = guard.get(&key)
        {
            return Some(val.clone());
        }
        if let Some(s) = store
            && let Some(persisted) = s.load_http_validator(url)
        {
            if let Ok(mut guard) = self.http_validators.write() {
                guard.insert(key, persisted.clone());
            }
            return Some(persisted);
        }
        if self.site.dialect == ChanDialect::FourChan {
            return fallback_path.and_then(ArchiveStore::if_modified_since);
        }
        None
    }

    fn record_last_modified_header(&self, url: &str, headers: &reqwest::header::HeaderMap) {
        if let Some(lm) = headers
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Ok(mut guard) = self.http_validators.write()
        {
            guard.insert(
                (
                    self.site.id.clone(),
                    self.is_private_scope,
                    url.to_string(),
                ),
                lm.to_string(),
            );
        }
    }

    fn flush_validator_to_store(&self, url: &str, store: Option<&ArchiveStore>) {
        let Some(s) = store else { return };
        let key = (
            self.site.id.clone(),
            self.is_private_scope,
            url.to_string(),
        );
        if let Ok(guard) = self.http_validators.read()
            && let Some(lm) = guard.get(&key)
        {
            s.save_http_validator(url, lm);
        }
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
            let norm_src = scry_core::normalize_cookie_domain(src_dom);
            let archives = self.external_archives();
            let base = archives
                .iter()
                .find(|p| {
                    scry_core::normalize_cookie_domain(&p.domain) == norm_src
                        || scry_core::normalize_cookie_domain(&p.base_url) == norm_src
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
        self.tracker = Arc::clone(&other.tracker);
        self.private_bytes = Arc::clone(&other.private_bytes);
        self.http_validators = Arc::clone(&other.http_validators);
        self.rate_limiter = other.rate_limiter.clone();
        self.external_archives = Arc::clone(&other.external_archives);
        self.archive_settings = Arc::clone(&other.archive_settings);
        self.cookie_store = other.cookie_store.clone();
        self.sandbox_guard = other.sandbox_guard.clone();
        self.proxy_policy = Arc::clone(&other.proxy_policy);
        if matches!(self.transport, HttpTransport::Reqwest { .. })
            && matches!(other.transport, HttpTransport::Reqwest { .. })
        {
            self.transport = other.transport.clone();
        }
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

    pub fn set_archive_settings(&self, settings: scry_core::ArchiveSettings) {
        if let Ok(mut g) = self.archive_settings.write() {
            *g = settings;
        }
    }

    pub fn archive_settings(&self) -> scry_core::ArchiveSettings {
        match self.archive_settings.read() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        }
    }

    pub fn rate_limiter(&self) -> &EndpointRateLimiter {
        &self.rate_limiter
    }

    pub fn apply_rate_limits(&self, config: RateLimitConfig) {
        self.rate_limiter.update_config(config.to_endpoint_config());
    }

    pub fn rate_limit_config(&self) -> RateLimitConfig {
        RateLimitConfig::from_endpoint_config(&self.rate_limiter.config())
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
                return RateLimitOrigin::for_site(&self.site.id);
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
            RateLimitOrigin::for_site(&self.site.id)
        } else {
            RateLimitOrigin::ExternalArchive(host)
        }
    }

    /// Returns `true` when this client uses the offline [`HttpTransport::Fixture`] adapter.
    pub fn is_fixture(&self) -> bool {
        matches!(self.transport, HttpTransport::Fixture)
    }

    /// Binds this client's ephemeral private-media byte map to an external shared map (such as
    /// `scry_iced::MediaCache::private_bytes().clone()`) so private downloads and `clear_private`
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
        bytes: impl Into<Arc<[u8]>>,
    ) {
        if let MediaKey::Ephemeral(k) = key.into()
            && let Ok(mut guard) = self.private_bytes.write()
        {
            guard.insert(k, bytes.into());
        }
        self.mark_media_updated(None);
    }

    pub fn get_private_media(&self, key: &MediaKey) -> Option<Arc<[u8]>> {
        let k = key.as_ephemeral_key()?;
        self.private_bytes.read().ok()?.get(k).cloned()
    }

    pub fn has_valid_private_media(&self, key: &MediaKey) -> bool {
        let Some(k) = key.as_ephemeral_key() else {
            return false;
        };
        let ext = key.extension().unwrap_or("");
        self.private_bytes
            .read()
            .ok()
            .and_then(|map| map.get(k).map(|b| ArchiveStore::is_valid_attachment_bytes(b, ext)))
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

    pub fn private_flag_filename_key(filename: &str) -> MediaKey {
        MediaKey::ephemeral(format!("flags/{}", filename.to_lowercase()))
    }

    pub fn private_flag_key(code: &str) -> MediaKey {
        Self::private_flag_filename_key(&format!("{}.gif", code.to_lowercase()))
    }

    fn wrap_scoped_ephemeral(&self, key: MediaKey) -> MediaKey {
        self.wrap_scoped_ephemeral_for_site(Some(&self.site.id), key)
    }

    fn wrap_scoped_ephemeral_for_site(
        &self,
        site_id: Option<&super::SiteId>,
        key: MediaKey,
    ) -> MediaKey {
        let eff_site = site_id.unwrap_or(&self.site.id);
        let site_scoped = if eff_site == super::endpoint::FOUR_CHAN_SITE_ID {
            key
        } else {
            match key {
                MediaKey::Ephemeral(raw) => {
                    let prefix = format!("sites/{}/", eff_site.as_str());
                    if raw.starts_with(&prefix) {
                        MediaKey::Ephemeral(raw)
                    } else {
                        MediaKey::ephemeral(format!("{prefix}{raw}"))
                    }
                }
                other => other,
            }
        };
        if self.is_private_scope {
            site_scoped
        } else {
            match site_scoped {
                MediaKey::Ephemeral(raw) => MediaKey::ephemeral(format!("pub-eph/{raw}")),
                other => other,
            }
        }
    }

    fn strip_thumb_ext(stem: &str) -> &str {
        let trimmed = stem.trim();
        for ext in [".jpg", ".webp", ".png", ".gif", ".bmp"] {
            let stem_len = trimmed.len().saturating_sub(ext.len());
            if trimmed.len() > ext.len()
                && let Some(suffix) = trimmed.get(stem_len..)
                && suffix.eq_ignore_ascii_case(ext)
                && let Some(prefix) = trimmed.get(..stem_len)
            {
                return prefix;
            }
        }
        trimmed
    }

    fn url_known_thumb_ext(url: &str) -> Option<&'static str> {
        let clean = url.split(['?', '#']).next().unwrap_or(url);
        for ext in [".jpg", ".webp", ".png", ".gif", ".bmp"] {
            if clean.len() > ext.len()
                && clean.as_bytes()[clean.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
            {
                return Some(ext);
            }
        }
        None
    }

    /// Zero-syscall in-memory lookup for any [`MediaRef`] inside `EphemeralMediaBytes`.
    pub fn peek_ephemeral_media_ref(&self, media: &MediaRef) -> Option<MediaKey> {
        let thumb_exts = [".jpg", ".webp", ".png", ".gif", ".bmp"];
        let flag_exts = [".gif", ".png", ".webp", ".jpg"];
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
                let clean_b = ArchiveStore::clean_board(board);
                let clean_stem = Self::strip_thumb_ext(thumb_stem);
                if clean_stem.is_empty() {
                    return None;
                }
                for ext in thumb_exts {
                    let cand = self.wrap_scoped_ephemeral_for_site(
                        site.as_ref(),
                        MediaKey::ephemeral(format!(
                            "{clean_b}/threads/{thread_no}/thumbnails/{clean_stem}{ext}"
                        )),
                    );
                    if self.has_valid_private_media(&cand) {
                        return Some(cand);
                    }
                }
                let ym = ArchiveStore::year_month_from_timestamp(*post_time);
                for ext in thumb_exts {
                    let cand = self.wrap_scoped_ephemeral_for_site(
                        site.as_ref(),
                        MediaKey::ephemeral(format!(
                            "{clean_b}/{ym}/index/thumbnails/{clean_stem}{ext}"
                        )),
                    );
                    if self.has_valid_private_media(&cand) {
                        return Some(cand);
                    }
                }
                if let Some(orig_fname) = fallback_orig_filename {
                    let cand = self.wrap_scoped_ephemeral_for_site(
                        site.as_ref(),
                        MediaKey::ephemeral(format!("{clean_b}/threads/{thread_no}/{orig_fname}")),
                    );
                    if self.has_valid_private_media(&cand) {
                        return Some(cand);
                    }
                }
                None
            }
            MediaRef::ThreadOriginal {
                site,
                board,
                thread_no,
                filename,
                ..
            } => {
                let clean_b = ArchiveStore::clean_board(board);
                let cand = self.wrap_scoped_ephemeral_for_site(
                    site.as_ref(),
                    MediaKey::ephemeral(format!("{clean_b}/threads/{thread_no}/{filename}")),
                );
                self.has_valid_private_media(&cand).then_some(cand)
            }
            MediaRef::BoardThumbnail {
                site,
                board,
                post_time,
                thumb_stem,
            } => {
                let clean_b = ArchiveStore::clean_board(board);
                let ym = ArchiveStore::year_month_from_timestamp(*post_time);
                let clean_stem = Self::strip_thumb_ext(thumb_stem);
                for ext in thumb_exts {
                    let cand = self.wrap_scoped_ephemeral_for_site(
                        site.as_ref(),
                        MediaKey::ephemeral(format!(
                            "{clean_b}/{ym}/index/thumbnails/{clean_stem}{ext}"
                        )),
                    );
                    if self.has_valid_private_media(&cand) {
                        return Some(cand);
                    }
                }
                None
            }
            MediaRef::BoardOriginal {
                site,
                board,
                op_time,
                filename,
            } => {
                let clean_b = ArchiveStore::clean_board(board);
                let ym = ArchiveStore::year_month_from_timestamp(*op_time);
                let cand = self.wrap_scoped_ephemeral_for_site(
                    site.as_ref(),
                    MediaKey::ephemeral(format!("{clean_b}/{ym}/index/{filename}")),
                );
                self.has_valid_private_media(&cand).then_some(cand)
            }
            MediaRef::CatalogThumbnail {
                site,
                board,
                thread_no,
                post_time,
                thumb_stem,
            } => {
                let clean_b = ArchiveStore::clean_board(board);
                let ym = ArchiveStore::year_month_from_timestamp(*post_time);
                let clean_stem = Self::strip_thumb_ext(thumb_stem);
                for ext in thumb_exts {
                    let cand = self.wrap_scoped_ephemeral_for_site(
                        site.as_ref(),
                        MediaKey::ephemeral(format!(
                            "{clean_b}/{ym}/index/thumbnails/{clean_stem}{ext}"
                        )),
                    );
                    if self.has_valid_private_media(&cand) {
                        return Some(cand);
                    }
                }
                for ext in thumb_exts {
                    let cand = self.wrap_scoped_ephemeral_for_site(
                        site.as_ref(),
                        MediaKey::ephemeral(format!(
                            "{clean_b}/threads/{thread_no}/thumbnails/{clean_stem}{ext}"
                        )),
                    );
                    if self.has_valid_private_media(&cand) {
                        return Some(cand);
                    }
                }
                None
            }
            MediaRef::Flag { site, flag_id } => {
                let slug = sanitize_flag_id(flag_id);
                if slug.is_empty() {
                    return None;
                }
                for ext in flag_exts {
                    let cand = self.wrap_scoped_ephemeral_for_site(
                        site.as_ref(),
                        MediaKey::ephemeral(format!("flags/{slug}{ext}")),
                    );
                    if self.has_valid_private_media(&cand) {
                        return Some(cand);
                    }
                }
                None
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
    pub(crate) fn scoped_flag_filename_key(&self, filename: &str) -> MediaKey {
        self.wrap_scoped_ephemeral(Self::private_flag_filename_key(filename))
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
                || self.archive_settings().retention_policy
                    != scry_core::RetentionPolicy::ArchivedOnly
                || s.find_thread_dir(board, thread_no).is_some()
            {
                return None;
            }
        }
        self.peek_ephemeral_media_ref(&post.thread_thumb_ref(board, thread_no))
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
                || self.archive_settings().retention_policy
                    != scry_core::RetentionPolicy::ArchivedOnly
                || s.find_thread_dir(board, thread_no).is_some()
            {
                return None;
            }
        }
        self.peek_ephemeral_media_ref(&post.thread_original_ref(board, thread_no))
    }

    /// Pure lookup for a board-index OP or reply thumbnail.
    #[allow(dead_code)]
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
            None => self.peek_ephemeral_media_ref(&op_or_post.board_thumb_ref(board)),
        }
    }

    /// Pure lookup for an already-downloaded original media resource on a board index page.
    #[allow(dead_code)]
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
            None => self.peek_ephemeral_media_ref(&post.board_original_ref(board, op_time)),
        }
    }

    /// Pure lookup for a country flag icon.
    pub fn resolve_flag(&self, store: Option<&ArchiveStore>, code: &str) -> Option<MediaKey> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return None;
        }
        match store {
            Some(s) => s.resolve_flag_path(trimmed).map(MediaKey::Disk),
            None => self.peek_ephemeral_media_ref(&MediaRef::flag(Some(self.site.id.clone()), trimmed)),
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
        inflight: Option<&EndpointInflightHandle>,
    ) -> TransportOutcome {
        let bucket = origin.bucket_key();
        let client = match self.reqwest_clients_snapshot() {
            Ok(Some(rc)) => rc.client,
            Ok(None) => return TransportOutcome::Unavailable,
            Err(proxy_err) => {
                scry_plugin_sdk::http::log_http_error("chan", "GET", url, &proxy_err);
                return TransportOutcome::Unavailable;
            }
        };
        {
            let client = &client;
                for attempt in 0..2_u8 {
                    if attempt == 0
                        && let Some(handle) = inflight
                    {
                        self.rate_limiter
                            .acquire_for_inflight(handle, priority)
                            .await;
                    } else {
                        let eff_prio = inflight
                            .map(|h| h.effective_priority(priority))
                            .unwrap_or(priority);
                        self.rate_limiter.acquire(&bucket, eff_prio).await;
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
                        Err(e) => {
                            log_web_error_with_proxy("GET", url, e, &self.proxy_policy().url)
                        }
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
                            let body = scry_plugin_sdk::http::read_response_bytes_capped(
                                resp,
                                64 * 1024,
                                url,
                            )
                            .await
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                            .unwrap_or_default();
                            self.ingest_response_cookies_from_headers(url, &headers, false);
                            if let Some(reason) =
                                self.detect_challenge_response(url, status, &headers, &body)
                            {
                                let domain = self.cookie_domain_for_url(url);
                                self.cookie_store.mark_cf_challenged(&domain);
                                return TransportOutcome::CloudflareChallenge {
                                    domain,
                                    url: self.browser_open_url_for_challenge(url),
                                    status: status.as_u16(),
                                    reason: Some(reason),
                                };
                            }
                            if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                                self.rate_limiter
                                    .record_backoff(&bucket, retry_after.as_deref());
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
                            self.rate_limiter.record_backoff(&bucket, retry_after);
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
                            let domain = self.cookie_domain_for_url(url);
                            self.cookie_store.clear_cf_challenged(&domain);
                            self.rate_limiter.record_success(&bucket);
                            return TransportOutcome::NotModified;
                        }
                        Ok(resp) if resp.status().is_success() => {
                            let status = resp.status();
                            let headers = resp.headers().clone();
                            let Ok(text_bytes) = scry_plugin_sdk::http::read_response_bytes_capped(
                                resp,
                                16 * 1024 * 1024,
                                url,
                            )
                            .await
                            else {
                                return TransportOutcome::Unavailable;
                            };
                            let text = String::from_utf8_lossy(&text_bytes).into_owned();
                            if let Some(reason) =
                                self.detect_site_html_or_pow_gate(url, &headers, &text)
                            {
                                self.ingest_response_cookies_from_headers(url, &headers, false);
                                let domain = self.cookie_domain_for_url(url);
                                self.cookie_store.mark_cf_challenged(&domain);
                                return TransportOutcome::CloudflareChallenge {
                                    domain,
                                    url: self.browser_open_url_for_challenge(url),
                                    status: status.as_u16(),
                                    reason: Some(reason.to_string()),
                                };
                            }
                            if self.site.dialect == ChanDialect::UmiGalaxy
                                && super::umi_galaxy::is_soft_404(&text)
                            {
                                self.ingest_response_cookies_from_headers(url, &headers, false);
                                let domain = self.cookie_domain_for_url(url);
                                self.cookie_store.clear_cf_challenged(&domain);
                                self.rate_limiter.record_success(&bucket);
                                return TransportOutcome::NotFound;
                            }
                            self.ingest_response_cookies_from_headers(url, &headers, true);
                            let domain = self.cookie_domain_for_url(url);
                            self.cookie_store.clear_cf_challenged(&domain);
                            self.record_last_modified_header(url, &headers);
                            self.rate_limiter.record_success(&bucket);
                            return TransportOutcome::Ok(text);
                        }
                        Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
                            self.ingest_response_cookies_from_headers(url, resp.headers(), false);
                            let domain = self.cookie_domain_for_url(url);
                            self.cookie_store.clear_cf_challenged(&domain);
                            self.rate_limiter.record_success(&bucket);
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
        let is_fixture = self.is_fixture();
        let has_poisoned_cache = !is_fixture
            && self.site.dialect == ChanDialect::LynxChan
            && store
                .and_then(|s| s.load_cached_file(cache_scope, cache_filename))
                .is_some_and(|c| Self::is_poisoned_bundled_fixture_json(&c));
        let has_valid_cached = !has_poisoned_cache
            && store
                .and_then(|s| s.load_cached_file(cache_scope, cache_filename))
                .is_some_and(|c| parser(&c).is_ok());
        let fallback_path = store.map(|s| s.cached_file_path(cache_scope, cache_filename));
        let ims = if has_valid_cached {
            self.resolve_ims_validator(url, store, fallback_path.as_deref())
        } else {
            None
        };
        let outcome = self.send_conditional_get(url, ims).await;
        let saw_not_found = matches!(outcome, TransportOutcome::NotFound);
        let mut last_parse_err: Option<ApiError> = None;

        match outcome {
            TransportOutcome::NotModified => {
                if !has_poisoned_cache
                    && let Some(s) = store
                    && let Some(cached) = s.load_cached_file(cache_scope, cache_filename)
                    && let Ok(parsed) = parser(&cached)
                {
                    return Ok(parsed);
                }
            }
            TransportOutcome::Ok(text) => match parser(&text) {
                Ok(parsed) => {
                    self.flush_validator_to_store(url, store);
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
                Err(e) => {
                    last_parse_err = Some(e);
                }
            },
            TransportOutcome::RateLimited(msg) => {
                return Err(ApiError::InvalidFormat(msg));
            }
            TransportOutcome::CloudflareChallenge {
                domain,
                url,
                status,
                reason,
            } => {
                return Err(ApiError::CloudflareChallenge {
                    domain,
                    url,
                    message: Self::challenge_message_for_status(status, reason),
                });
            }
            TransportOutcome::NotFound | TransportOutcome::Unavailable => {}
        }

        if !has_poisoned_cache
            && let Some(s) = store
            && let Some(cached) = s.load_cached_file(cache_scope, cache_filename)
            && let Ok(parsed) = parser(&cached)
        {
            return Ok(parsed);
        }

        if !is_fixture {
            if saw_not_found {
                return Err(ApiError::NotFound(format!("404 Not Found: {url}")));
            }
            return Err(last_parse_err
                .unwrap_or_else(|| ApiError::InvalidFormat(format!("Failed to fetch {url}"))));
        }

        let parsed = parser(fixture_json)?;
        if let Some(s) = store {
            s.save_cached_file(cache_scope, cache_filename, fixture_json);
        }
        Ok(parsed)
    }

    /// Fetches the site's board directory (`/boards.json` on `FourChan`; `/webring.json` ->
    /// `/index.json` -> `/boards.js?json=1&page=1` on `LynxChan`).
    pub async fn fetch_boards(
        &self,
        store: Option<&ArchiveStore>,
    ) -> Result<BoardsResponse, ApiError> {
        let site = self.site.clone();
        match site.dialect {
            ChanDialect::FourChan | ChanDialect::UmiGalaxy => {
                let url = site.boards_url();
                let cache_fname = if site.dialect == ChanDialect::UmiGalaxy {
                    "boards.html"
                } else {
                    "boards.json"
                };
                let has_cached_boards = store
                    .and_then(|s| s.load_cached_file("_meta", cache_fname))
                    .is_some_and(|c| {
                        parse_site_boards(&c, &site).is_ok_and(|p| !p.boards.is_empty())
                    });
                let fallback_path = store.map(|s| s.cached_file_path("_meta", cache_fname));
                let ims = if has_cached_boards {
                    self.resolve_ims_validator(&url, store, fallback_path.as_deref())
                } else {
                    None
                };
                match self.send_conditional_get(&url, ims).await {
                    TransportOutcome::NotModified => {
                        if let Some(s) = store
                            && let Some(cached) = s.load_cached_file("_meta", cache_fname)
                            && let Ok(parsed) = parse_site_boards(&cached, &site)
                            && !parsed.boards.is_empty()
                        {
                            return Ok(parsed);
                        }
                    }
                    TransportOutcome::Ok(text) => {
                        let parsed = parse_site_boards(&text, &site)?;
                        self.flush_validator_to_store(&url, store);
                        if let Some(s) = store {
                            s.save_cached_file("_meta", cache_fname, &text);
                        }
                        return Ok(parsed);
                    }
                    TransportOutcome::CloudflareChallenge {
                        domain,
                        url,
                        status,
                        reason,
                    } => {
                        return Err(ApiError::CloudflareChallenge {
                            domain,
                            url,
                            message: Self::challenge_message_for_status(status, reason),
                        });
                    }
                    TransportOutcome::RateLimited(msg) => {
                        return Err(ApiError::InvalidFormat(msg));
                    }
                    TransportOutcome::NotFound | TransportOutcome::Unavailable => {}
                }
                if let Some(s) = store
                    && let Some(cached) = s.load_cached_file("_meta", cache_fname)
                    && let Ok(parsed) = parse_site_boards(&cached, &site)
                    && !parsed.boards.is_empty()
                {
                    return Ok(parsed);
                }
                Err(ApiError::NotFound(format!(
                    "Boards directory unavailable on {}",
                    site.id
                )))
            }
            ChanDialect::LynxChan => {
                let candidates = [
                    (site.boards_url(), "webring.json"),
                    (site.lynxchan_index_json_url(), "index.json"),
                    (site.lynxchan_boards_js_url(1), "boards_js_1.json"),
                ];
                let mut last_err: Option<ApiError> = None;
                for (url, cache_fname) in candidates {
                    let has_cached_boards = store
                        .and_then(|s| s.load_cached_file("_meta", cache_fname))
                        .is_some_and(|c| {
                            parse_site_boards(&c, &site).is_ok_and(|p| !p.boards.is_empty())
                        });
                    let ims = if has_cached_boards {
                        self.resolve_ims_validator(&url, store, None)
                    } else {
                        None
                    };
                    match self.send_conditional_get(&url, ims).await {
                        TransportOutcome::NotModified => {
                            if let Some(s) = store
                                && let Some(cached) = s.load_cached_file("_meta", cache_fname)
                                && let Ok(parsed) = parse_site_boards(&cached, &site)
                                && !parsed.boards.is_empty()
                            {
                                return Ok(parsed);
                            }
                        }
                        TransportOutcome::Ok(text) => match parse_site_boards(&text, &site) {
                            Ok(parsed) if !parsed.boards.is_empty() => {
                                self.flush_validator_to_store(&url, store);
                                if let Some(s) = store {
                                    s.save_cached_file("_meta", cache_fname, &text);
                                }
                                return Ok(parsed);
                            }
                            Ok(_) => {}
                            Err(e) => last_err = Some(e),
                        },
                        TransportOutcome::CloudflareChallenge {
                            domain,
                            url,
                            status,
                            reason,
                        } => {
                            return Err(ApiError::CloudflareChallenge {
                                domain,
                                url,
                                message: Self::challenge_message_for_status(status, reason),
                            });
                        }
                        TransportOutcome::RateLimited(msg) => {
                            return Err(ApiError::InvalidFormat(msg));
                        }
                        TransportOutcome::NotFound | TransportOutcome::Unavailable => {}
                    }
                }
                for (_, cache_fname) in [
                    ("", "webring.json"),
                    ("", "index.json"),
                    ("", "boards_js_1.json"),
                ] {
                    if let Some(s) = store
                        && let Some(cached) = s.load_cached_file("_meta", cache_fname)
                        && let Ok(parsed) = parse_site_boards(&cached, &site)
                        && !parsed.boards.is_empty()
                    {
                        return Ok(parsed);
                    }
                }
                Err(last_err.unwrap_or_else(|| {
                    ApiError::NotFound(format!("Boards directory unavailable on {}", site.id))
                }))
            }
        }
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
        let site = self.site.clone();
        let b_for_parse = clean_board.clone();

        let index = self
            .fetch_cached_json(
                &url,
                store,
                &clean_board,
                &filename,
                FIXTURE_INDEX_PAGE,
                move |raw| parse_site_index_page(raw, &site, &b_for_parse),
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
        self.fetch_thread_with_existing_priority_and_opt_out(
            board,
            thread_no,
            store,
            existing_in_ram,
            priority,
            false,
        )
        .await
    }

    pub async fn fetch_thread_with_existing_priority_and_opt_out(
        &self,
        board: &str,
        thread_no: u64,
        store: Option<&ArchiveStore>,
        existing_in_ram: Option<Thread>,
        priority: RequestPriority,
        explicitly_unarchived: bool,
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
                    explicitly_unarchived,
                )
                .await;
        }

        let bucket = self.site_rate_limit_origin().bucket_key();
        let coalesce_key = format!(
            "thread:{clean_board}:{thread_no}:store={}:priv={}:optout={explicitly_unarchived}",
            store.is_some(),
            self.is_private_scope
        );
        let client_cloned = self.clone();
        let store_cloned = store.cloned();
        self.rate_limiter
            .coalesce_or_else(
                &bucket,
                &coalesce_key,
                priority,
                move |handle| async move {
                    client_cloned
                        .fetch_thread_unified(
                            &clean_board,
                            thread_no,
                            store_cloned.as_ref(),
                            existing_in_ram,
                            priority,
                            ThreadFetchGoal::Standard,
                            Some(&handle),
                            explicitly_unarchived,
                        )
                        .await
                        .map_err(CoalescedThreadError::from)
                },
                || {
                    CoalescedThreadError::InvalidFormat(
                        "In-flight thread request aborted".to_string(),
                    )
                },
            )
            .await
            .map_err(ApiError::from)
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
        if self.site.dialect == ChanDialect::LynxChan {
            let clean_board = ArchiveStore::clean_board(board);
            let url = self.site.archive_url(&clean_board);
            return match self
                .send_conditional_get_with_origin(
                    &self.site_rate_limit_origin(),
                    &url,
                    None,
                    priority,
                )
                .await
            {
                TransportOutcome::Ok(body) => super::lynxchan::find_thread_in_lynxchan_archives_js(
                    &body,
                    &self.site.id,
                    &clean_board,
                    thread_no,
                )
                .ok_or_else(|| {
                    ApiError::NotFound(format!(
                        "Thread /{clean_board}/{thread_no} not found in LynxChan /archives.js"
                    ))
                }),
                TransportOutcome::CloudflareChallenge {
                    domain,
                    url,
                    status,
                    reason,
                } => Err(ApiError::CloudflareChallenge {
                    domain,
                    url,
                    message: Self::challenge_message_for_status(status, reason),
                }),
                TransportOutcome::RateLimited(msg) => Err(ApiError::InvalidFormat(msg)),
                _ => Err(ApiError::NotFound(format!(
                    "Thread /{clean_board}/{thread_no} not found in LynxChan /archives.js"
                ))),
            };
        }
        if self.site.dialect != ChanDialect::FourChan {
            return Err(ApiError::NotFound(
                "FoolFuuka ExternalArchive is 4chan-only".to_string(),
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
                    reason,
                } => {
                    if first_cf_challenge.is_none() {
                        first_cf_challenge = Some(ApiError::CloudflareChallenge {
                            domain,
                            url,
                            message: Self::challenge_message_for_status(status, reason),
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
        if self.site.dialect != ChanDialect::FourChan {
            return Err(ApiError::NotFound(
                "FoolFuuka ExternalArchive is 4chan-only".to_string(),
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
                    reason,
                } => {
                    if first_cf_challenge.is_none() {
                        first_cf_challenge = Some(ApiError::CloudflareChallenge {
                            domain,
                            url,
                            message: Self::challenge_message_for_status(status, reason),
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
            false,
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
        inflight: Option<&EndpointInflightHandle>,
        explicitly_unarchived: bool,
    ) -> Result<Thread, ApiError> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum ThreadSaveMode {
            Permanent,
            Rolling,
            RamOnly,
        }

        let is_fixture = matches!(self.transport, HttpTransport::Fixture);
        let raw_disk_existing = store.and_then(|s| s.load_thread(clean_board, thread_no));
        let had_poisoned_disk_thread = !is_fixture
            && self.site.dialect == ChanDialect::LynxChan
            && raw_disk_existing
                .as_ref()
                .is_some_and(Self::is_poisoned_bundled_fixture_thread);
        let disk_existing = raw_disk_existing.filter(|_| !had_poisoned_disk_thread);
        let has_disk_json = disk_existing.is_some();
        let is_permanently_archived = !had_poisoned_disk_thread
            && store.is_some_and(|s| s.is_thread_permanently_archived(clean_board, thread_no));
        let arch_settings = self.archive_settings();
        let save_mode = match store {
            None => ThreadSaveMode::RamOnly,
            Some(_) if is_permanently_archived => ThreadSaveMode::Permanent,
            Some(_) => match arch_settings.retention_policy {
                scry_core::RetentionPolicy::ArchiveEverything => {
                    if explicitly_unarchived {
                        ThreadSaveMode::RamOnly
                    } else {
                        ThreadSaveMode::Permanent
                    }
                }
                scry_core::RetentionPolicy::RollingWithArchived => ThreadSaveMode::Rolling,
                scry_core::RetentionPolicy::ArchivedOnly => ThreadSaveMode::RamOnly,
            },
        };
        let save_store = store.filter(|_| save_mode != ThreadSaveMode::RamOnly);
        let persist_thread = |ss: &ArchiveStore, thread: &Thread| {
            match save_mode {
                ThreadSaveMode::Permanent => {
                    let _ = ss.save_thread(clean_board, thread_no, thread);
                }
                ThreadSaveMode::Rolling => {
                    let _ = ss.save_thread_to_rolling_cache(clean_board, thread_no, thread);
                    ss.maybe_prune_rolling_cache(
                        arch_settings.rolling_max_age_days,
                        arch_settings.rolling_max_size_mib,
                    );
                }
                ThreadSaveMode::RamOnly => {}
            }
        };
        let persist_thread_json = |ss: &ArchiveStore, raw_json: &str| {
            match save_mode {
                ThreadSaveMode::Permanent => {
                    let _ = ss.save_thread_json(clean_board, thread_no, raw_json);
                }
                ThreadSaveMode::Rolling => {
                    let _ = ss.save_thread_json_to_rolling_cache(clean_board, thread_no, raw_json);
                    ss.maybe_prune_rolling_cache(
                        arch_settings.rolling_max_age_days,
                        arch_settings.rolling_max_size_mib,
                    );
                }
                ThreadSaveMode::RamOnly => {}
            }
        };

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

        let skip_ims_and_poll_guard = !is_fixture
            && matches!(
                goal,
                ThreadFetchGoal::CrossQuote { force_refresh, .. } if force_refresh || has_disk_json
            );

        let site_origin = self.site_rate_limit_origin();
        let site_bucket = site_origin.bucket_key();
        let poll_resource_key = format!("thread:{clean_board}:{thread_no}");

        if !is_fixture && !skip_ims_and_poll_guard {
            self.rate_limiter
                .await_resource_poll_guard(&site_bucket, &poll_resource_key, priority, inflight)
                .await;
        }
        let url = self.site.thread_url(clean_board, thread_no);
        // Never send `If-Modified-Since` when we have no local thread body (`existing_opt.is_none()`):
        // if `archive.db::http_validators` still holds a `Last-Modified` for an unarchived or
        // rolling-cache-evicted thread, a `304 Not Modified` response leaves us with zero posts to
        // render and traps the tab permanently on "Loading thread posts...".
        let ims = if had_poisoned_disk_thread
            || skip_ims_and_poll_guard
            || existing_opt.is_none()
        {
            None
        } else {
            let fallback_thread_json = store
                .and_then(|s| s.find_thread_dir(clean_board, thread_no))
                .map(|d| d.join("thread.json"));
            self.resolve_ims_validator(&url, store, fallback_thread_json.as_deref())
        };
        let mut last_parse_err: Option<ApiError> = None;

        match self
            .send_conditional_get_internal(&site_origin, &url, ims, priority, inflight)
            .await
        {
            TransportOutcome::NotModified => {
                self.rate_limiter
                    .record_resource_poll(&site_bucket, &poll_resource_key);
                let mut loaded = store
                    .and_then(|s| s.load_thread(clean_board, thread_no))
                    .filter(|_| !had_poisoned_disk_thread)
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
                            persist_thread(ss, thread);
                        }
                    }
                    if let Some(s) = save_store
                        && save_mode == ThreadSaveMode::Permanent
                    {
                        s.promote_board_thumbnails_for_thread(clean_board, thread);
                    }
                    self.download_thread_thumbnails(save_store, clean_board, thread);
                    return Ok(thread.clone());
                }
            }
            TransportOutcome::Ok(text) => {
                self.rate_limiter
                    .record_resource_poll(&site_bucket, &poll_resource_key);
                match parse_site_thread(&text, &self.site, clean_board, thread_no) {
                    Ok(remote_thread) => {
                        self.flush_validator_to_store(&url, save_store);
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
                            if self.site.dialect != ChanDialect::FourChan
                                || existing_opt.is_some()
                                || supplemented_from_ext
                            {
                                persist_thread(ss, &final_thread);
                            } else {
                                persist_thread_json(ss, &text);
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
                    Err(e) => {
                        last_parse_err = Some(e);
                    }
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
                            persist_thread(ss, &merged);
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
                        persist_thread(ss, &existing_thread);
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
                                persist_thread(s, &archive_thread);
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

                if is_fixture
                    && matches!(goal, ThreadFetchGoal::Standard)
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
                reason,
            } => {
                return Err(ApiError::CloudflareChallenge {
                    domain,
                    url,
                    message: Self::challenge_message_for_status(status, reason),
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

        if !had_poisoned_disk_thread
            && let Some(s) = store
            && let Some(thread) = s.load_thread(clean_board, thread_no)
        {
            s.promote_board_thumbnails_for_thread(clean_board, &thread);
            self.download_thread_thumbnails(Some(s), clean_board, &thread);
            return Ok(thread);
        }

        if !is_fixture {
            return Err(last_parse_err.unwrap_or_else(|| {
                ApiError::InvalidFormat(format!(
                    "Failed to fetch thread /{clean_board}/{thread_no} from {}",
                    self.site.id
                ))
            }));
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
        let site = self.site.clone();
        let b_for_parse = clean_board.clone();

        let catalog = match self
            .fetch_cached_json(
                &url,
                store,
                &clean_board,
                "catalog.json",
                FIXTURE_CATALOG,
                move |raw| parse_site_catalog(raw, &site, &b_for_parse),
            )
            .await
        {
            Ok(cat) => cat,
            Err(ApiError::NotFound(_))
                if self.site.dialect == ChanDialect::LynxChan
                    && (clean_board == "overboard" || clean_board == "sfw") =>
            {
                let page1 = self.fetch_index_page(&clean_board, 1, store).await?;
                let threads: Vec<CatalogThread> = page1
                    .threads
                    .iter()
                    .filter_map(|pt| CatalogThread::from_page_thread(pt, &clean_board))
                    .collect();
                vec![CatalogPage { page: 1, threads }]
            }
            Err(e) => return Err(e),
        };

        self.download_catalog_thumbnails(store, &clean_board, &catalog);
        Ok(catalog)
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
        if let Some(s) = store
            && s.is_thread_permanently_archived(&clean_board, thread_no)
        {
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
        let op_title = thread
            .op()
            .and_then(|op| op.clean_sub().or_else(|| op.clean_com()));

        self.spawn_background_download(async move {
            if let Some(ref s) = store_cloned {
                if let Some(existing) = s.find_thread_dir(&b, thread_no) {
                    let _ = std::fs::create_dir_all(existing.join("thumbnails"));
                } else if client.archive_settings().retention_policy.archives_all_visited() {
                    let _ = s.ensure_thread_dir(&b, op_time, thread_no, op_title.as_deref());
                } else if client.archive_settings().retention_policy.persists_rolling() {
                    let _ = s.ensure_rolling_thread_dir(&b, op_time, thread_no, op_title.as_deref());
                }
            }

            for p in posts {
                let eff_b = ArchiveStore::clean_board(p.effective_board(&b));
                for att in p.effective_attachments().iter() {
                    let already_has_thumb = match store_cloned.as_ref() {
                        Some(s) => s
                            .resolve_attachment_thumbnail_for_post(
                                &eff_b, thread_no, p.time, p.no, att,
                            )
                            .is_some(),
                        None => client.peek_ephemeral_media_ref(&att.thumb).is_some(),
                    };
                    if !already_has_thumb {
                        if att.index == 0 {
                            let _ = client
                                .download_thread_post_thumbnail(
                                    &eff_b,
                                    thread_no,
                                    op_time,
                                    &p,
                                    from_ext_archive,
                                    store_cloned.as_ref(),
                                )
                                .await;
                        } else {
                            let t_url =
                                att.resolved_thumb_url(&client.site, &eff_b, p.custom_spoiler);
                            let canonical_stem = att.thumb_stem();
                            let stem = match store_cloned.as_ref() {
                                Some(s) => s.format_attachment_thumb_stem(p.no, att),
                                None => canonical_stem.clone(),
                            };
                            let fname = match Self::url_known_thumb_ext(&t_url) {
                                Some(ext) => format!("{stem}{ext}"),
                                None => stem.clone(),
                            };
                            if let Ok(MediaKey::Disk(written)) = client
                                .download_and_save_thumbnail(
                                    &eff_b,
                                    thread_no,
                                    op_time,
                                    &t_url,
                                    &fname,
                                    store_cloned.as_ref(),
                                )
                                .await
                                && let Some(ref s) = store_cloned
                                && stem != canonical_stem
                                && let Some(t_dir) = written.parent().and_then(|d| d.parent())
                            {
                                s.record_media_alias(t_dir, &canonical_stem, &written);
                            }
                        }
                    }
                }

                if !from_ext_archive {
                    if let Some(ref f_override) = p.flag_url_override {
                        if client
                            .resolve_flag(store_cloned.as_ref(), f_override)
                            .is_none()
                        {
                            let _ = client
                                .download_and_save_flag_with_url(
                                    f_override,
                                    Some(f_override),
                                    store_cloned.as_ref(),
                                )
                                .await;
                        }
                    } else if let Some(code) = &p.country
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
                for p in thread.posts {
                    let eff_b = ArchiveStore::clean_board(p.effective_board(&b));
                    let ym = ArchiveStore::year_month_from_timestamp(p.time);
                    if let Some(ref s) = store_cloned {
                        let thumb_dir = s.board_index_thumbnails_dir(&eff_b, &ym);
                        let media_dir = s.board_index_media_dir(&eff_b, &ym);
                        let _ = std::fs::create_dir_all(&thumb_dir);
                        let _ = std::fs::create_dir_all(&media_dir);
                    }
                    for att in p.effective_attachments().iter() {
                        let b_ref = MediaRef::BoardThumbnail {
                            site: Some(site.id.clone()),
                            board: eff_b.clone(),
                            post_time: p.time,
                            thumb_stem: att.thumb_stem(),
                        };
                        let already_present = match store_cloned.as_ref() {
                            Some(s) => s
                                .board_index_thumbnails_dir(&eff_b, &ym)
                                .exists()
                                && s.peek_media_ref(&b_ref).is_some(),
                            None => client.peek_ephemeral_media_ref(&b_ref).is_some(),
                        };
                        if !already_present {
                            let t_url = att.resolved_thumb_url(&site, &eff_b, p.custom_spoiler);
                            let stem = att.thumb_stem();
                            let fname = match Self::url_known_thumb_ext(&t_url) {
                                Some(ext) => format!("{stem}{ext}"),
                                None => stem,
                            };
                            let _ = client
                                .download_and_save_board_thumbnail(
                                    &eff_b,
                                    &ym,
                                    &t_url,
                                    &fname,
                                    store_cloned.as_ref(),
                                )
                                .await;
                        }
                    }

                    if let Some(ref f_override) = p.flag_url_override {
                        if client
                            .resolve_flag(store_cloned.as_ref(), f_override)
                            .is_none()
                        {
                            let _ = client
                                .download_and_save_flag_with_url(
                                    f_override,
                                    Some(f_override),
                                    store_cloned.as_ref(),
                                )
                                .await;
                        }
                    } else if let Some(code) = &p.country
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
        let gen_key = (clean_board.clone(), store.is_none());
        let my_gen = {
            let mut gens = match self.tracker.catalog_thumb_gen.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let entry = gens.entry(gen_key.clone()).or_insert(0);
            *entry = entry.saturating_add(1);
            *entry
        };
        let store_cloned = store.cloned();
        let site = self.site.clone();
        let client = self.clone();
        let pages = catalog.to_vec();
        let b = clean_board;

        self.spawn_background_download(async move {
            let mut ensured_dirs: HashSet<(String, String)> = HashSet::new();
            'outer: for page in pages {
                for thread in page.threads {
                    let is_current = match client.tracker.catalog_thumb_gen.lock() {
                        Ok(g) => g.get(&gen_key).copied() == Some(my_gen),
                        Err(p) => p.into_inner().get(&gen_key).copied() == Some(my_gen),
                    };
                    if !is_current {
                        break 'outer;
                    }
                    if let (Some(stem), Some(t_url)) = (
                        thread.thumb_stem(),
                        thread.thumbnail_url(&site, thread.effective_board(&b)),
                    ) {
                        let eff_b = ArchiveStore::clean_board(thread.effective_board(&b));
                        let ym = ArchiveStore::year_month_from_timestamp(thread.time);
                        if let Some(ref s) = store_cloned
                            && ensured_dirs.insert((eff_b.clone(), ym.clone()))
                        {
                            let dir = s.board_index_thumbnails_dir(&eff_b, &ym);
                            let _ = tokio::task::spawn_blocking(move || {
                                let _ = std::fs::create_dir_all(dir);
                            })
                            .await;
                        }
                        let fname = match Self::url_known_thumb_ext(&t_url) {
                            Some(ext) => format!("{stem}{ext}"),
                            None => stem.clone(),
                        };
                        let c_ref = thread.thumb_ref(&eff_b);
                        let already_present = match store_cloned.as_ref() {
                            Some(s) => s.peek_media_ref(&c_ref).is_some(),
                            None => client.peek_ephemeral_media_ref(&c_ref).is_some(),
                        };
                        if !already_present {
                            let _ = client
                                .download_and_save_board_thumbnail(
                                    &eff_b,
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
        self.download_bytes_with_priority_source_and_digest(
            url,
            dest,
            store,
            retries,
            priority,
            archive_source_domain,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_bytes_with_priority_source_and_digest(
        &self,
        url: &str,
        dest: &MediaKey,
        store: Option<&ArchiveStore>,
        retries: usize,
        priority: RequestPriority,
        archive_source_domain: Option<&str>,
        expected_digest: Option<&scry_plugin_sdk::ExpectedMediaDigest>,
    ) -> Result<MediaKey, ApiError> {
        let client = match self.reqwest_clients_snapshot() {
            Ok(Some(rc)) => rc.client,
            Ok(None) => {
                return Err(ApiError::InvalidFormat(
                    "Offline fixture transport".to_string(),
                ));
            }
            Err(proxy_err) => {
                scry_plugin_sdk::http::log_http_error("chan", "GET", url, &proxy_err);
                return Err(ApiError::InvalidFormat(proxy_err));
            }
        };

        let origin_bucket = self.origin_for_url(url).bucket_key();
        let mut attempts = 0;
        let max_attempts = retries.max(1);
        let mut rate_limit_retried = false;
        let last_err: String;

        loop {
            attempts += 1;
            let permit = self
                .rate_limiter
                .acquire_media_permit(&origin_bucket, priority)
                .await;
            let (ua, referer) = self.resolve_archive_media_headers(url, archive_source_domain);
            let mut req = client
                .get(url)
                .header("User-Agent", ua)
                .header("Referer", referer)
                .header("Accept", scry_plugin_sdk::http::IMAGE_ACCEPT_HEADER)
                .header("Accept-Language", "en-US,en;q=0.9");
            if let Some(cookie_hdr) = self.effective_cookie_header_for_url(url) {
                req = req.header("Cookie", cookie_hdr);
            }

            log_web_request("GET", url);
            let send_res = req.send().await;
            match &send_res {
                Ok(resp) => log_web_response("GET", url, resp.status()),
                Err(e) => log_web_error_with_proxy("GET", url, e, &self.proxy_policy().url),
            }

            match send_res {
                Ok(res) => {
                    let status = res.status();
                    if status.is_success() {
                        let headers = res.headers().clone();
                        if headers
                            .get("x-powblock-status")
                            .and_then(|v| v.to_str().ok())
                            .is_some_and(|v| v.trim().eq_ignore_ascii_case("required"))
                        {
                            self.ingest_response_cookies_from_headers(url, &headers, false);
                            drop(permit);
                            let domain = self.cookie_domain_for_url(url);
                            self.cookie_store.mark_cf_challenged(&domain);
                            return Err(ApiError::CloudflareChallenge {
                                domain,
                                url: url.to_string(),
                                message: format!("HTTP {status} POWBlock challenge"),
                            });
                        }
                        self.ingest_response_cookies_from_headers(url, &headers, true);
                        let bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                            res,
                            100 * 1024 * 1024,
                            url,
                        )
                        .await
                        .map_err(|e| {
                            ApiError::InvalidFormat(format!("Failed reading response stream: {}", e))
                        })?;
                        drop(permit);
                        let declared_ext = match dest {
                            MediaKey::Disk(path) => path.extension().and_then(|e| e.to_str()),
                            MediaKey::Ephemeral(raw) => {
                                Path::new(raw).extension().and_then(|e| e.to_str())
                            }
                        };
                        if let Err(verify_err) = scry_plugin_sdk::verify_attachment_payload(
                            &bytes,
                            declared_ext,
                            expected_digest,
                        ) {
                            return Err(ApiError::InvalidFormat(verify_err));
                        }
                        self.rate_limiter.record_media_success(&origin_bucket);
                        match (dest, store) {
                            (MediaKey::Disk(path), Some(s)) => {
                                let store_for_write = s.clone();
                                let path_for_write = path.clone();
                                let bytes_for_write = bytes.clone();
                                let written_path = tokio::task::spawn_blocking(move || {
                                    if path_for_write.extension().is_none()
                                        && let (Some(parent), Some(stem)) = (
                                            path_for_write.parent(),
                                            path_for_write.file_name().and_then(|n| n.to_str()),
                                        )
                                    {
                                        store_for_write.write_sniffed_thumbnail(
                                            parent,
                                            stem,
                                            &bytes_for_write,
                                        )
                                    } else {
                                        store_for_write
                                            .write_media_file(&path_for_write, &bytes_for_write)?;
                                        Ok(path_for_write)
                                    }
                                })
                                .await
                                .map_err(|e| {
                                    ApiError::InvalidFormat(format!(
                                        "media write worker failed: {e}"
                                    ))
                                })?
                                .map_err(ApiError::InvalidFormat)?;
                                self.mark_media_updated(None);
                                return Ok(MediaKey::Disk(written_path));
                            }
                            (MediaKey::Ephemeral(raw), _) => {
                                let final_key = if Path::new(raw).extension().is_none() {
                                    let ext = ArchiveStore::sniff_media_extension(&bytes)
                                        .ok_or_else(|| {
                                            ApiError::InvalidFormat(
                                                "Unrecognized media magic bytes".to_string(),
                                            )
                                        })?;
                                    MediaKey::ephemeral(format!("{raw}{ext}"))
                                } else {
                                    dest.clone()
                                };
                                self.store_private_media(final_key.clone(), bytes.to_vec());
                                return Ok(final_key);
                            }
                            (MediaKey::Disk(_), None) => {
                                return Err(ApiError::InvalidFormat(
                                    "Cannot write disk MediaKey without ArchiveStore".to_string(),
                                ));
                            }
                        }
                    } else if status == reqwest::StatusCode::FORBIDDEN
                        || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                    {
                        let headers = res.headers().clone();
                        let retry_after = headers
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        let body = scry_plugin_sdk::http::read_response_bytes_capped(
                            res,
                            64 * 1024,
                            url,
                        )
                        .await
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default();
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
                                .record_media_backoff(&origin_bucket, retry_after.as_deref());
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
                            .record_media_backoff(&origin_bucket, retry_after);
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
                    let safe_err =
                        scry_core::redact_proxy_error(&e.to_string(), &self.proxy_policy().url);
                    last_err = format!("Network error: {}", safe_err);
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
        let clean_board = ArchiveStore::clean_board(post.effective_board(board));
        let atts = post.effective_attachments();
        let (canonical_thumb_stem, thumb_stem, thumb_fname) = match atts.first() {
            Some(att) => {
                let canonical = att.thumb_stem();
                let stem = match store {
                    Some(s) => s.format_attachment_thumb_stem(post.no, att),
                    None => canonical.clone(),
                };
                let t_url = att.resolved_thumb_url(&self.site, &clean_board, post.custom_spoiler);
                let fname = match Self::url_known_thumb_ext(&t_url) {
                    Some(ext) => format!("{stem}{ext}"),
                    None => stem.clone(),
                };
                (canonical, stem, fname)
            }
            None => {
                let tim = post.tim.unwrap_or(post.no);
                let stem = format!("{tim}s");
                let fname = format!("{stem}.jpg");
                (stem.clone(), stem, fname)
            }
        };
        let record_thumb_alias = |key: &MediaKey| {
            if let (Some(s), MediaKey::Disk(written)) = (store, key)
                && thumb_stem != canonical_thumb_stem
                && let Some(t_dir) = written.parent().and_then(|d| d.parent())
            {
                s.record_media_alias(t_dir, &canonical_thumb_stem, written);
            }
        };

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
            record_thumb_alias(&key);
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
            record_thumb_alias(&key);
            return Ok(key);
        }

        // Fallback across enabled ExternalArchives for this board (4chan only)
        if self.site.dialect == ChanDialect::FourChan {
            for provider in self
                .external_archives()
                .iter()
                .filter(|p| p.covers_board(&clean_board))
            {
                let origin = RateLimitOrigin::external_archive(&provider.domain);
                let url = provider.foolfuuka_post_url(&clean_board, post.no);
                if let TransportOutcome::Ok(body) = self
                    .send_conditional_get_with_origin(
                        &origin,
                        &url,
                        None,
                        RequestPriority::Background,
                    )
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
                    record_thumb_alias(&key);
                    return Ok(key);
                }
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
        let clean_board = ArchiveStore::clean_board(post.effective_board(board));
        if let Some(existing) = self.resolve_thread_media(store, &clean_board, thread_no, post) {
            return Ok(existing);
        }

        let canonical_filename = ArchiveStore::post_original_filename(post);
        let filename = match store {
            Some(s) => s.format_post_original_filename(post),
            None => canonical_filename.clone(),
        };
        let record_orig_alias = |key: &MediaKey| {
            if let (Some(s), MediaKey::Disk(written)) = (store, key)
                && filename != canonical_filename
                && let Some(t_dir) = written.parent()
            {
                s.record_media_alias(t_dir, &canonical_filename, written);
            }
        };
        let eff_op_time = if op_time > 0 { op_time } else { post.time };
        let expected_digest = Self::expected_original_digest_for_post(post);

        if let Some(ref arch_media) = post.archive_media_url
            && !arch_media.is_empty()
            && let Ok(key) = self
                .download_and_save_original_with_source_and_digest(
                    &clean_board,
                    thread_no,
                    eff_op_time,
                    arch_media,
                    &filename,
                    store,
                    post.archive_source_domain.as_deref(),
                    expected_digest.as_ref(),
                )
                .await
        {
            record_orig_alias(&key);
            return Ok(key);
        }

        if !from_external_archive && post.archive_media_url.is_none() {
            let site_url = post
                .image_url(&self.site, &clean_board)
                .unwrap_or_else(|| {
                    let tim = post.tim.unwrap_or(post.no);
                    let ext = post.ext.as_deref().unwrap_or(".jpg");
                    self.site.image_url(&clean_board, tim, ext)
                });
            if let Ok(key) = self
                .download_and_save_original_with_source_and_digest(
                    &clean_board,
                    thread_no,
                    eff_op_time,
                    &site_url,
                    &filename,
                    store,
                    None,
                    expected_digest.as_ref(),
                )
                .await
            {
                record_orig_alias(&key);
                return Ok(key);
            }
        }

        // Consult enabled `files`-capable ExternalArchives for this board (4chan only)
        if self.site.dialect == ChanDialect::FourChan {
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
                {
                    let alt_digest = expected_digest
                        .clone()
                        .or_else(|| Self::expected_original_digest_for_post(&lookup.post));
                    if let Ok(key) = self
                        .download_and_save_original_with_source_and_digest(
                            &clean_board,
                            thread_no,
                            eff_op_time,
                            alt_media,
                            &filename,
                            store,
                            Some(&provider.domain),
                            alt_digest.as_ref(),
                        )
                        .await
                    {
                        record_orig_alias(&key);
                        return Ok(key);
                    }
                }
            }
        }

        Err(ApiError::NotFound(
            "File unavailable on archive".to_string(),
        ))
    }

    pub fn expected_original_digest_for_attachment(
        att: &crate::model::api::post::PostAttachment,
    ) -> Option<scry_plugin_sdk::ExpectedMediaDigest> {
        if let Some(sha) = att
            .sha256
            .as_deref()
            .map(str::trim)
            .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
        {
            return Some(scry_plugin_sdk::ExpectedMediaDigest::Sha256(sha.to_string()));
        }
        if let Some(md5) = att.md5.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(scry_plugin_sdk::ExpectedMediaDigest::Md5(md5.to_string()));
        }
        None
    }

    pub fn expected_original_digest_for_post(
        post: &Post,
    ) -> Option<scry_plugin_sdk::ExpectedMediaDigest> {
        if let Some(att) = post.attachments.first()
            && let Some(dig) = Self::expected_original_digest_for_attachment(att)
        {
            return Some(dig);
        }
        post.md5
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|m| scry_plugin_sdk::ExpectedMediaDigest::Md5(m.to_string()))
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
        self.download_and_save_original_with_source_and_digest(
            board,
            thread_no,
            op_time,
            media_url,
            filename,
            store,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn download_and_save_original_with_digest(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
        expected_digest: Option<&scry_plugin_sdk::ExpectedMediaDigest>,
    ) -> Result<MediaKey, ApiError> {
        self.download_and_save_original_with_source_and_digest(
            board,
            thread_no,
            op_time,
            media_url,
            filename,
            store,
            None,
            expected_digest,
        )
        .await
    }

    pub(crate) async fn fetch_verified_original_bytes(
        &self,
        url: &str,
        declared_ext: Option<&str>,
        archive_source_domain: Option<&str>,
        expected_digest: Option<&scry_plugin_sdk::ExpectedMediaDigest>,
    ) -> Result<Vec<u8>, ApiError> {
        let ext_suffix = declared_ext
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(|e| {
                if e.starts_with('.') {
                    e.to_ascii_lowercase()
                } else {
                    format!(".{}", e.to_ascii_lowercase())
                }
            })
            .unwrap_or_default();
        let eph_key = MediaKey::ephemeral(format!(
            "agent_save_media_{}{}",
            scry_plugin_sdk::sha256_hex(url.as_bytes()),
            ext_suffix
        ));
        let key = self
            .download_bytes_with_priority_source_and_digest(
                url,
                &eph_key,
                None,
                2,
                RequestPriority::Interactive,
                archive_source_domain,
                expected_digest,
            )
            .await?;
        let bytes = self.get_private_media(&key).ok_or_else(|| {
            ApiError::InvalidFormat("Downloaded media bytes missing from buffer".to_string())
        })?;
        Ok(bytes.to_vec())
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_and_save_original_with_source_and_digest(
        &self,
        board: &str,
        thread_no: u64,
        op_time: u64,
        media_url: &str,
        filename: &str,
        store: Option<&ArchiveStore>,
        archive_source_domain: Option<&str>,
        expected_digest: Option<&scry_plugin_sdk::ExpectedMediaDigest>,
    ) -> Result<MediaKey, ApiError> {
        let mut is_permanent_dest = false;
        let dest = match store {
            Some(s) => {
                let policy = self.archive_settings().retention_policy;
                if s.is_thread_permanently_archived(board, thread_no)
                    || policy.archives_all_visited()
                {
                    is_permanent_dest = true;
                    let dir = s
                        .ensure_thread_dir(board, op_time, thread_no, None)
                        .unwrap_or_else(|_| s.resolve_thread_dir(board, op_time, thread_no));
                    MediaKey::Disk(dir.join(filename))
                } else if policy.persists_rolling() {
                    let dir = s
                        .find_rolling_thread_dir(board, thread_no)
                        .or_else(|| {
                            s.ensure_rolling_thread_dir(board, op_time, thread_no, None)
                                .ok()
                        })
                        .unwrap_or_else(|| {
                            s.rolling_thread_dir_with_title(board, op_time, thread_no, None)
                        });
                    MediaKey::Disk(dir.join(filename))
                } else {
                    self.scoped_thread_original_filename_key(board, thread_no, filename)
                }
            }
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
            .download_bytes_with_priority_source_and_digest(
                media_url,
                &dest,
                store,
                3,
                RequestPriority::Interactive,
                archive_source_domain,
                expected_digest,
            )
            .await;
        if res.is_ok()
            && is_permanent_dest
            && let Some(s) = store
        {
            s.sync_thread_in_db(board, thread_no);
        }
        res
    }

    /// Downloads and saves a country or custom poster flag icon into `{storage_dir}/{site}/flags/`
    /// (or `private_bytes` when `store` is `None`).
    pub async fn download_and_save_flag(
        &self,
        code: &str,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        self.download_and_save_flag_with_url(code, None, store).await
    }

    pub async fn download_and_save_flag_with_url(
        &self,
        code_or_id: &str,
        url_override: Option<&str>,
        store: Option<&ArchiveStore>,
    ) -> Result<MediaKey, ApiError> {
        if let Some(existing) = self.resolve_flag(store, code_or_id) {
            return Ok(existing);
        }
        let slug = sanitize_flag_id(code_or_id);
        if slug.is_empty() {
            return Err(ApiError::InvalidFormat("Empty flag identifier".to_string()));
        }
        if let Some(override_path) = url_override.filter(|s| !s.trim().is_empty()) {
            let Some(full_url) = self.site.resolve_media_or_static_url(override_path) else {
                return Err(ApiError::InvalidFormat(format!(
                    "Rejected untrusted flag URL override for site '{}'",
                    self.site.id
                )));
            };
            let stem_dest = match store {
                Some(s) => MediaKey::Disk(s.flags_dir().join(&slug)),
                None => self.wrap_scoped_ephemeral(MediaKey::ephemeral(format!("flags/{slug}"))),
            };
            return self.download_bytes(&full_url, &stem_dest, store, 1).await;
        }
        let flag_key = match store {
            Some(s) => MediaKey::Disk(s.country_flag_path(code_or_id)),
            None => self.scoped_flag_key(code_or_id),
        };
        if self.is_valid_media(store, &flag_key) {
            return Ok(flag_key);
        }
        let url1 = self.site.country_flag_url(code_or_id);
        match self.download_bytes(&url1, &flag_key, store, 1).await {
            Ok(p) => Ok(p),
            Err(_) => {
                let url2 = self.site.troll_flag_url(code_or_id);
                self.download_bytes(&url2, &flag_key, store, 1).await
            }
        }
    }

    /// Fetches a 4chan T-Captcha challenge with an optional persisted `ticket` token.
    pub async fn fetch_captcha_with_ticket(
        &self,
        board: &str,
        thread_no: u64,
        ticket: Option<&str>,
    ) -> Result<super::posting::CaptchaChallenge, String> {
        let url = self.site.captcha_url_with_ticket(board, thread_no, ticket);
        match self.reqwest_clients_snapshot() {
            Err(proxy_err) => Err(proxy_err),
            Ok(None) => {
                let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
                let json = format!(
                    r#"{{"c":"fixture_challenge_token","ttl":180,"cd":3,"img":"{}","img_width":220,"img_height":80,"bg":"{}","bg_width":270}}"#,
                    png_b64, png_b64
                );
                super::posting::parse_captcha_json(&json)
            }
            Ok(Some(ReqwestClients { client, .. })) => {
                self.rate_limiter
                    .acquire(
                        &self.site_rate_limit_origin().bucket_key(),
                        RequestPriority::Interactive,
                    )
                    .await;
                let safe_captcha_url = scry_plugin_sdk::http::redact_url_for_log(&url);
                log_web_request("GET", &safe_captcha_url);
                let eff_ua = self.effective_user_agent_for_url(&url);
                let eff_cookies = self.effective_cookie_header_for_url(&url);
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
                    let proxy_url = self.proxy_policy().url;
                    log_web_error_with_proxy("GET", &url, &e, &proxy_url);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                    format!("Failed to load captcha: {safe_err}")
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("GET", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                    resp,
                    16 * 1024 * 1024,
                    &url,
                )
                .await
                .map_err(|e| format!("Failed to read captcha response: {}", e))?;
                let body = String::from_utf8_lossy(&body_bytes).into_owned();
                if status == reqwest::StatusCode::FORBIDDEN
                    || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                        let domain = self.cookie_domain_for_url(&url);
                        self.cookie_store.mark_cf_challenged(&domain);
                    }
                    return Err(format!(
                        "HTTP {} (Cloudflare challenge) — import your browser's cf_clearance and matching User-Agent in Settings → Session & Privacy.",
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

    fn read_stored_cookie_for_site(&self, cookie_name: &str) -> Option<String> {
        let dom = self.site.primary_cookie_domain();
        let allow_acct = self.cookie_store.use_account_cookies_in_private_tabs();
        let is_priv = self.is_private_scope;
        self.cookie_store.read(|store| {
            if is_priv
                && let Some(ov) = store.private_overlay.get(&dom)
                && let Some(c) = ov.get(cookie_name)
            {
                return Some(c.value.clone());
            }
            store
                .origins
                .get(&dom)
                .and_then(|jar| jar.cookies.get(cookie_name))
                .filter(|c| !is_priv || c.class == scry_core::CookieClass::Access || allow_acct)
                .map(|c| c.value.clone())
        })
    }

    /// Fetches a LynxChan 6-character distorted image CAPTCHA (`GET /captcha.js`), capturing
    /// `Set-Cookie: captchaid=...` on the `302 Found` redirect before fetching `Location: /.global/captchas/{id}`.
    pub async fn fetch_lynxchan_captcha(
        &self,
    ) -> Result<super::posting::ImageTextCaptcha, super::posting::PostWriteError> {
        use super::lynxchan::extract_captcha_id_from_redirect_or_cookies;
        use super::posting::{ImageTextCaptcha, PostWriteError};

        let url = self.site.lynxchan_captcha_url();
        match self.reqwest_clients_snapshot() {
            Err(proxy_err) => Err(PostWriteError::Message(proxy_err)),
            Ok(None) => {
                let set_cookies =
                    vec!["captchaid=65f0a1b2c3d4e5f601234567fixture_session; Path=/".to_string()];
                self.cookie_store.ingest_set_cookie_headers_for_url(
                    &url,
                    &set_cookies,
                    true,
                    self.is_private_scope,
                );
                Ok(ImageTextCaptcha {
                    captcha_id: "65f0a1b2c3d4e5f601234567fixture_session".to_string(),
                    image_bytes: VALID_1X1_PNG.to_vec(),
                    width: 300,
                    height: 100,
                    ttl_secs: 300,
                    pre_solved: false,
                    set_cookies,
                })
            }
            Ok(Some(ReqwestClients {
                client,
                no_redirect,
            })) => {
                self.rate_limiter
                    .acquire(
                        &self.site_rate_limit_origin().bucket_key(),
                        RequestPriority::Interactive,
                    )
                    .await;
                let safe_captcha_url = scry_plugin_sdk::http::redact_url_for_log(&url);
                log_web_request("GET", &safe_captcha_url);
                let eff_ua = self.effective_user_agent_for_url(&url);
                let eff_cookies = self.effective_cookie_header_for_url(&url);
                let mut req = no_redirect
                    .get(&url)
                    .header("User-Agent", &eff_ua)
                    .header("Accept", scry_plugin_sdk::http::IMAGE_ACCEPT_HEADER)
                    .header("Referer", self.site.board_referer_url(""));
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    let proxy_url = self.proxy_policy().url;
                    log_web_error_with_proxy("GET", &url, &e, &proxy_url);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                    PostWriteError::Message(format!("Failed to load /captcha.js: {safe_err}"))
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("GET", &url, status);
                let mut set_cookies: Vec<String> = headers
                    .get_all(reqwest::header::SET_COOKIE)
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(str::to_string))
                    .collect();

                if status.is_redirection() {
                    self.ingest_response_cookies_from_headers(&url, &headers, true);
                    let location = headers
                        .get(reqwest::header::LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    let Some(loc_str) = location.as_deref().filter(|s| !s.trim().is_empty()) else {
                        return Err(PostWriteError::Message(
                            "/captcha.js redirect missing Location header".to_string(),
                        ));
                    };
                    let Some(img_url) = self.site.resolve_media_or_static_url(loc_str) else {
                        return Err(PostWriteError::Message(format!(
                            "Rejected untrusted /captcha.js redirect Location for site '{}'",
                            self.site.id
                        )));
                    };
                    log_web_request("GET", &img_url);
                    let img_cookies = self.effective_cookie_header_for_url(&img_url);
                    let mut img_req = client
                        .get(&img_url)
                        .header("User-Agent", &eff_ua)
                        .header("Accept", scry_plugin_sdk::http::IMAGE_ACCEPT_HEADER)
                        .header("Referer", self.site.board_referer_url(""));
                    if let Some(ref cookies) = img_cookies
                        && !cookies.trim().is_empty()
                    {
                        img_req = img_req.header("Cookie", cookies.as_str());
                    }
                    let img_resp = img_req.send().await.map_err(|e| {
                        let proxy_url = self.proxy_policy().url;
                        log_web_error_with_proxy("GET", &img_url, &e, &proxy_url);
                        let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                        PostWriteError::Message(format!("Failed to fetch CAPTCHA image: {safe_err}"))
                    })?;
                    let img_status = img_resp.status();
                    let img_headers = img_resp.headers().clone();
                    log_web_response("GET", &img_url, img_status);
                    for v in img_headers.get_all(reqwest::header::SET_COOKIE) {
                        if let Ok(s) = v.to_str() {
                            set_cookies.push(s.to_string());
                        }
                    }
                    let img_bytes_raw = scry_plugin_sdk::http::read_response_bytes_capped(
                        img_resp,
                        8 * 1024 * 1024,
                        &img_url,
                    )
                    .await
                    .map_err(|e| {
                        PostWriteError::Message(format!("Failed to read CAPTCHA image bytes: {e}"))
                    })?;
                    let probe_str = String::from_utf8_lossy(
                        &img_bytes_raw[..img_bytes_raw.len().min(2048)],
                    );
                    if Self::is_cloudflare_challenge_response(img_status, &img_headers, &probe_str)
                    {
                        self.ingest_response_cookies_from_headers(&img_url, &img_headers, false);
                        let domain = self.cookie_domain_for_url(&img_url);
                        self.cookie_store.mark_cf_challenged(&domain);
                        return Err(PostWriteError::BrowserClearanceRequired {
                            domain,
                            open_url: self.site.html_base_url(),
                            message: "Anti-bot challenge (POWBlock / Cloudflare) blocked /captcha.js."
                                .to_string(),
                        });
                    }
                    if !img_status.is_success() {
                        return Err(PostWriteError::Message(format!(
                            "Failed to load CAPTCHA image (HTTP {img_status})"
                        )));
                    }
                    self.ingest_response_cookies_from_headers(&img_url, &img_headers, true);
                    let image_bytes = img_bytes_raw.to_vec();
                    let (width, height) = image::ImageReader::new(std::io::Cursor::new(&image_bytes))
                        .with_guessed_format()
                        .ok()
                        .and_then(|r| r.into_dimensions().ok())
                        .map(|(w, h)| (w.max(1), h.max(1)))
                        .unwrap_or((300, 100));
                    let captcha_id =
                        extract_captcha_id_from_redirect_or_cookies(Some(loc_str), &set_cookies);
                    return Ok(ImageTextCaptcha {
                        captcha_id,
                        image_bytes,
                        width,
                        height,
                        ttl_secs: 300,
                        pre_solved: false,
                        set_cookies,
                    });
                }

                let raw_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                    resp,
                    8 * 1024 * 1024,
                    &url,
                )
                .await
                .map_err(|e| {
                    PostWriteError::Message(format!("Failed to read /captcha.js body: {e}"))
                })?;
                let probe_str =
                    String::from_utf8_lossy(&raw_bytes[..raw_bytes.len().min(2048)]);
                if Self::is_cloudflare_challenge_response(status, &headers, &probe_str) {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    let domain = self.cookie_domain_for_url(&url);
                    self.cookie_store.mark_cf_challenged(&domain);
                    return Err(PostWriteError::BrowserClearanceRequired {
                        domain,
                        open_url: self.site.html_base_url(),
                        message: "Anti-bot challenge (POWBlock / Cloudflare) blocked /captcha.js."
                            .to_string(),
                    });
                }
                if !status.is_success() {
                    return Err(PostWriteError::Message(format!(
                        "/captcha.js failed with HTTP {status}"
                    )));
                }
                self.ingest_response_cookies_from_headers(&url, &headers, true);
                let image_bytes = raw_bytes.to_vec();
                let (width, height) = image::ImageReader::new(std::io::Cursor::new(&image_bytes))
                    .with_guessed_format()
                    .ok()
                    .and_then(|r| r.into_dimensions().ok())
                    .map(|(w, h)| (w.max(1), h.max(1)))
                    .unwrap_or((300, 100));
                let captcha_id = extract_captcha_id_from_redirect_or_cookies(None, &set_cookies);
                Ok(ImageTextCaptcha {
                    captcha_id,
                    image_bytes,
                    width,
                    height,
                    ttl_secs: 300,
                    pre_solved: false,
                    set_cookies,
                })
            }
        }
    }

    /// Pre-validates a LynxChan 6-character CAPTCHA answer via `POST /solveCaptcha.js?json=1`.
    pub async fn solve_lynxchan_captcha(
        &self,
        captcha_id: &str,
        answer: &str,
    ) -> Result<Vec<String>, super::posting::PostWriteError> {
        use super::lynxchan::{build_lynxchan_multipart_form, parse_lynxchan_form_status};
        use super::posting::PostWriteError;

        let url = self.site.lynxchan_solve_captcha_url();
        let eff_id = self
            .read_stored_cookie_for_site("captchaid")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| captcha_id.trim().to_string());
        let form = build_lynxchan_multipart_form(&[
            ("captchaId", eff_id.as_str()),
            ("answer", answer.trim()),
        ]);

        match self.reqwest_clients_snapshot() {
            Err(proxy_err) => Err(PostWriteError::Message(proxy_err)),
            Ok(None) => {
                if answer.trim().is_empty() || answer.trim().eq_ignore_ascii_case("wrong") {
                    return Err(PostWriteError::Message("Wrong captcha.".to_string()));
                }
                Ok(Vec::new())
            }
            Ok(Some(ReqwestClients { client, .. })) => {
                self.rate_limiter
                    .acquire(
                        &self.site_rate_limit_origin().bucket_key(),
                        RequestPriority::Interactive,
                    )
                    .await;
                log_web_request("POST", &url);
                let eff_ua = self.effective_user_agent_for_url(&url);
                let eff_cookies = self.effective_cookie_header_for_url(&url);
                let mut req = client
                    .post(&url)
                    .header("User-Agent", eff_ua)
                    .header("Accept", "application/json, text/plain, */*")
                    .header("Origin", self.site.site_origin_url())
                    .header("Referer", self.site.board_referer_url(""))
                    .multipart(form);
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    let proxy_url = self.proxy_policy().url;
                    log_web_error_with_proxy("POST", &url, &e, &proxy_url);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                    PostWriteError::Message(format!("solveCaptcha.js failed: {safe_err}"))
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all(reqwest::header::SET_COOKIE)
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(str::to_string))
                    .collect();
                let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                    resp,
                    16 * 1024 * 1024,
                    &url,
                )
                .await
                .map_err(|e| {
                    PostWriteError::Message(format!("Failed to read solveCaptcha.js response: {e}"))
                })?;
                let body = String::from_utf8_lossy(&body_bytes).into_owned();
                let domain = self.cookie_domain_for_url(&url);
                if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    self.cookie_store.mark_cf_challenged(&domain);
                    return Err(PostWriteError::BrowserClearanceRequired {
                        domain,
                        open_url: self.site.html_base_url(),
                        message: "Anti-bot challenge blocked solveCaptcha.js.".to_string(),
                    });
                }
                self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                let existing_bypass = self.read_stored_cookie_for_site("bypass");
                let _ = parse_lynxchan_form_status(
                    &body,
                    &domain,
                    &self.site.html_base_url(),
                    existing_bypass.as_deref(),
                )?;
                Ok(set_cookies)
            }
        }
    }

    /// Renews a LynxChan `bypass` cookie via `POST /renewBypass.js?json=1` using a solved `/captcha.js` answer.
    /// Never solves attack-mode PoW (`bypass.len() > 372`), returning [`super::posting::BypassRenewOutcome::RequiresBrowserPow`].
    pub async fn renew_lynxchan_bypass(
        &self,
        captcha_answer: &str,
    ) -> Result<super::posting::BypassRenewOutcome, super::posting::PostWriteError> {
        use super::lynxchan::{
            build_lynxchan_multipart_form, extract_cookie_value_from_set_cookies,
            parse_lynxchan_form_status,
        };
        use super::posting::{BypassRenewOutcome, PostWriteError};

        let url = self.site.lynxchan_renew_bypass_url();
        let form = build_lynxchan_multipart_form(&[("captcha", captcha_answer.trim())]);

        match self.reqwest_clients_snapshot() {
            Err(proxy_err) => Err(PostWriteError::Message(proxy_err)),
            Ok(None) => {
                if captcha_answer.trim().is_empty()
                    || captcha_answer.trim().eq_ignore_ascii_case("wrong")
                {
                    return Err(PostWriteError::Message("Wrong captcha.".to_string()));
                }
                let set_cookies =
                    vec!["bypass=65f0a1b2c3d4e5f601234567fixture_bypass; Path=/".to_string()];
                self.cookie_store.ingest_set_cookie_headers_for_url(
                    &url,
                    &set_cookies,
                    true,
                    self.is_private_scope,
                );
                Ok(BypassRenewOutcome::Active { set_cookies })
            }
            Ok(Some(ReqwestClients { client, .. })) => {
                self.rate_limiter
                    .acquire(
                        &self.site_rate_limit_origin().bucket_key(),
                        RequestPriority::Interactive,
                    )
                    .await;
                log_web_request("POST", &url);
                let eff_ua = self.effective_user_agent_for_url(&url);
                let eff_cookies = self.effective_cookie_header_for_url(&url);
                let mut req = client
                    .post(&url)
                    .header("User-Agent", eff_ua)
                    .header("Accept", "application/json, text/plain, */*")
                    .header("Origin", self.site.site_origin_url())
                    .header("Referer", self.site.board_referer_url(""))
                    .multipart(form);
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    let proxy_url = self.proxy_policy().url;
                    log_web_error_with_proxy("POST", &url, &e, &proxy_url);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                    PostWriteError::Message(format!("renewBypass.js failed: {safe_err}"))
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all(reqwest::header::SET_COOKIE)
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(str::to_string))
                    .collect();
                let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                    resp,
                    16 * 1024 * 1024,
                    &url,
                )
                .await
                .map_err(|e| {
                    PostWriteError::Message(format!("Failed to read renewBypass.js response: {e}"))
                })?;
                let body = String::from_utf8_lossy(&body_bytes).into_owned();
                let domain = self.cookie_domain_for_url(&url);
                let open_url = self.site.html_base_url();
                if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                    self.ingest_response_cookies_from_headers(&url, &headers, false);
                    self.cookie_store.mark_cf_challenged(&domain);
                    return Err(PostWriteError::BrowserClearanceRequired {
                        domain,
                        open_url,
                        message: "Anti-bot challenge blocked renewBypass.js.".to_string(),
                    });
                }
                self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                let _ = parse_lynxchan_form_status(&body, &domain, &open_url, None)?;

                let bypass_val = extract_cookie_value_from_set_cookies(&set_cookies, "bypass")
                    .or_else(|| self.read_stored_cookie_for_site("bypass"))
                    .unwrap_or_default();
                if bypass_val.len() > 372 {
                    Ok(BypassRenewOutcome::RequiresBrowserPow {
                        domain,
                        open_url,
                        set_cookies,
                    })
                } else {
                    Ok(BypassRenewOutcome::Active { set_cookies })
                }
            }
        }
    }

    /// Submits a new thread (`resto == 0`) or reply (`resto > 0`), preserving structured
    /// [`super::posting::PostWriteError`] variants across both `FourChan` and `LynxChan`.
    pub async fn submit_post_structured(
        &self,
        post_req: &super::posting::PostSubmissionRequest,
    ) -> Result<super::posting::PostSubmissionOutcome, super::posting::PostWriteError> {
        use super::posting::{PostSubmissionOutcome, PostWriteError};

        if self.site.dialect == ChanDialect::LynxChan {
            let url = if post_req.resto == 0 {
                self.site.lynxchan_new_thread_url()
            } else {
                self.site.lynxchan_reply_thread_url()
            };
            let stored_cap = self.read_stored_cookie_for_site("captchaid");
            let form = super::lynxchan::build_lynxchan_multipart_post_form(
                post_req,
                stored_cap.as_deref(),
            )?;

            return match self.reqwest_clients_snapshot() {
                Err(proxy_err) => Err(PostWriteError::Message(proxy_err)),
                Ok(None) => {
                    if post_req.comment.trim().is_empty()
                        && post_req.effective_attachments().is_empty()
                    {
                        return Err(PostWriteError::Message(
                            "Message or file required.".to_string(),
                        ));
                    }
                    if post_req.resto == 0 && post_req.comment.trim().is_empty() {
                        return Err(PostWriteError::Message(
                            "Message is mandatory on new threads.".to_string(),
                        ));
                    }
                    if post_req.captcha_response.trim().eq_ignore_ascii_case("wrong") {
                        return Err(PostWriteError::Message("Wrong captcha.".to_string()));
                    }
                    let id = if post_req.resto == 0 {
                        888_001
                    } else {
                        post_req.resto.saturating_add(42)
                    };
                    let thread_no = if post_req.resto == 0 {
                        id
                    } else {
                        post_req.resto
                    };
                    Ok(PostSubmissionOutcome {
                        board: post_req.board.trim_matches('/').to_string(),
                        thread_no,
                        post_no: id,
                        set_cookies: Vec::new(),
                    })
                }
                Ok(Some(ReqwestClients { client, .. })) => {
                    self.rate_limiter
                        .acquire(
                            &self.site_rate_limit_origin().bucket_key(),
                            RequestPriority::Interactive,
                        )
                        .await;
                    log_web_request("POST", &url);
                    let eff_ua = self.effective_user_agent_for_url(&url);
                    let eff_cookies = self.effective_cookie_header_for_url(&url);
                    let mut req = client
                        .post(&url)
                        .header("User-Agent", eff_ua)
                        .header("Accept", "application/json, text/plain, */*")
                        .header("Accept-Language", "en-US,en;q=0.9")
                        .header("Origin", self.site.site_origin_url())
                        .header("Referer", self.site.board_referer_url(&post_req.board))
                        .multipart(form);
                    if let Some(ref cookies) = eff_cookies
                        && !cookies.trim().is_empty()
                    {
                        req = req.header("Cookie", cookies.as_str());
                    }
                    let resp = req.send().await.map_err(|e| {
                        let proxy_url = self.proxy_policy().url;
                        log_web_error_with_proxy("POST", &url, &e, &proxy_url);
                        let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                        PostWriteError::Message(format!("Post submission failed: {safe_err}"))
                    })?;
                    let status = resp.status();
                    let headers = resp.headers().clone();
                    log_web_response("POST", &url, status);
                    let set_cookies: Vec<String> = headers
                        .get_all(reqwest::header::SET_COOKIE)
                        .iter()
                        .filter_map(|v| v.to_str().ok().map(str::to_string))
                        .collect();
                    let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                        resp,
                        16 * 1024 * 1024,
                        &url,
                    )
                    .await
                    .map_err(|e| {
                        PostWriteError::Message(format!("Failed to read post response: {e}"))
                    })?;
                    let body = String::from_utf8_lossy(&body_bytes).into_owned();
                    let domain = self.cookie_domain_for_url(&url);
                    let open_url = self.site.board_referer_url(&post_req.board);
                    if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                        self.ingest_response_cookies_from_headers(&url, &headers, false);
                        self.cookie_store.mark_cf_challenged(&domain);
                        return Err(PostWriteError::BrowserClearanceRequired {
                            domain,
                            open_url,
                            message: "Anti-bot challenge (POWBlock / Cloudflare) blocked post submission."
                                .to_string(),
                        });
                    }
                    self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                    let existing_bypass = self.read_stored_cookie_for_site("bypass");
                    super::lynxchan::parse_lynxchan_post_response(
                        &post_req.board,
                        post_req.resto,
                        &body,
                        set_cookies,
                        &domain,
                        &open_url,
                        existing_bypass.as_deref(),
                    )
                }
            };
        }

        let url = self.site.post_url(&post_req.board);
        let form =
            super::posting::build_multipart_post_form(post_req).map_err(PostWriteError::Message)?;

        let fourchan_res = match self.reqwest_clients_snapshot() {
            Err(proxy_err) => Err(proxy_err),
            Ok(None) => {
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
                    )
                    .map_err(PostWriteError::Message);
                }
                if post_req.captcha_response.trim().eq_ignore_ascii_case("wrong") {
                    let err_html = r#"<html><body><span id="errmsg">Error: You seem to have mistyped the CAPTCHA. Please try again.</span></body></html>"#;
                    return super::posting::parse_post_response_html(
                        &post_req.board,
                        post_req.resto,
                        err_html,
                        Vec::new(),
                    )
                    .map_err(PostWriteError::Message);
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
            Ok(Some(ReqwestClients { client, .. })) => {
                self.rate_limiter
                    .acquire(
                        &self.site_rate_limit_origin().bucket_key(),
                        RequestPriority::Interactive,
                    )
                    .await;
                log_web_request("POST", &url);
                let eff_ua = self.effective_user_agent_for_url(&url);
                let eff_cookies = self.effective_cookie_header_for_url(&url);
                let mut req = client
                    .post(&url)
                    .header("User-Agent", eff_ua)
                    .header(
                        "Accept",
                        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8",
                    )
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .header("Origin", self.site.site_origin_url())
                    .header("Referer", &url)
                    .header("Sec-Fetch-Dest", "document")
                    .header("Sec-Fetch-Mode", "navigate")
                    .header("Sec-Fetch-Site", "none")
                    .header("Sec-Fetch-User", "?1")
                    .multipart(form);
                if let Some(ref cookies) = eff_cookies
                    && !cookies.trim().is_empty()
                {
                    req = req.header("Cookie", cookies.as_str());
                }
                let resp = req.send().await.map_err(|e| {
                    let proxy_url = self.proxy_policy().url;
                    log_web_error_with_proxy("POST", &url, &e, &proxy_url);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                    PostWriteError::Message(format!("Post submission failed: {safe_err}"))
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let html_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                    resp,
                    16 * 1024 * 1024,
                    &url,
                )
                .await
                .map_err(|e| PostWriteError::Message(format!("Failed to read post response: {e}")))?;
                let html = String::from_utf8_lossy(&html_bytes).into_owned();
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
        };

        fourchan_res.map_err(|raw_err| {
            match crate::model::draft::classify_raw_posting_error(&raw_err, &self.site) {
                crate::model::draft::QuickReplyErrorKind::EmailVerificationRequired => {
                    PostWriteError::EmailVerificationRequired { message: raw_err }
                }
                crate::model::draft::QuickReplyErrorKind::BrowserClearanceRequired {
                    domain,
                    open_url,
                } => PostWriteError::BrowserClearanceRequired {
                    domain,
                    open_url,
                    message: raw_err,
                },
                crate::model::draft::QuickReplyErrorKind::Generic => PostWriteError::Message(raw_err),
            }
        })
    }

    /// Submits a new thread (`resto == 0`) or reply (`resto > 0`) to the configured `ChanSite`.
    pub async fn submit_post(
        &self,
        post_req: &super::posting::PostSubmissionRequest,
    ) -> Result<super::posting::PostSubmissionOutcome, String> {
        self.submit_post_structured(post_req)
            .await
            .map_err(|e| e.to_string())
    }

    /// Authenticates a 4chan Pass Token and PIN against `{sys_base}/auth`.
    pub async fn authenticate_pass(
        &self,
        token: &str,
        pin: &str,
    ) -> Result<super::posting::PassAuthOutcome, String> {
        let url = self.site.auth_url();
        let form_body = format!(
            "act=do_login&id={}&pin={}&long_login=1",
            super::posting::url_encode_form_value(token.trim()),
            super::posting::url_encode_form_value(pin.trim())
        );

        match self.reqwest_clients_snapshot() {
            Err(proxy_err) => Err(proxy_err),
            Ok(None) => {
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
            Ok(Some(ReqwestClients { client, .. })) => {
                self.rate_limiter
                    .acquire(
                        &self.site_rate_limit_origin().bucket_key(),
                        RequestPriority::Interactive,
                    )
                    .await;
                log_web_request("POST", &url);
                let eff_ua = self.effective_user_agent_for_url(&url);
                let eff_cookies = self.effective_cookie_header_for_url(&url);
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
                    let proxy_url = self.proxy_policy().url;
                    log_web_error_with_proxy("POST", &url, &e, &proxy_url);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                    format!("4chan Pass request failed: {safe_err}")
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let set_cookies: Vec<String> = headers
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
                    .collect();
                let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                    resp,
                    16 * 1024 * 1024,
                    &url,
                )
                .await
                .map_err(|e| format!("Failed to read auth response: {}", e))?;
                let body = String::from_utf8_lossy(&body_bytes).into_owned();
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

    /// Deletes a post or its file attachment (`mode=usrdel` on `FourChan`, `POST /contentActions.js?json=1` on `LynxChan`).
    #[allow(dead_code)]
    pub async fn delete_post(
        &self,
        del_req: &super::posting::DeletePostRequest,
    ) -> Result<(), String> {
        self.delete_post_in_thread(del_req, del_req.thread_no).await
    }

    /// Deletes a post or its file attachment with explicit parent `thread_no` context (`Some(thread_no)` for replies on `LynxChan`).
    pub async fn delete_post_in_thread(
        &self,
        del_req: &super::posting::DeletePostRequest,
        thread_no: Option<u64>,
    ) -> Result<(), String> {
        if self.site.dialect == ChanDialect::LynxChan {
            let url = self.site.lynxchan_content_actions_url();
            let form = super::lynxchan::build_lynxchan_delete_multipart_form(del_req, thread_no);

            return match self.reqwest_clients_snapshot() {
                Err(proxy_err) => Err(proxy_err),
                Ok(None) => {
                    if del_req.password.trim().is_empty() || del_req.password.trim() == "wrong" {
                        return Err("Could not delete content (wrong password).".to_string());
                    }
                    Ok(())
                }
                Ok(Some(ReqwestClients { client, .. })) => {
                    self.rate_limiter
                        .acquire(
                            &self.site_rate_limit_origin().bucket_key(),
                            RequestPriority::Interactive,
                        )
                        .await;
                    log_web_request("POST", &url);
                    let eff_ua = self.effective_user_agent_for_url(&url);
                    let eff_cookies = self.effective_cookie_header_for_url(&url);
                    let mut req = client
                        .post(&url)
                        .header("User-Agent", eff_ua)
                        .header("Accept", "application/json, text/plain, */*")
                        .header("Accept-Language", "en-US,en;q=0.9")
                        .header("Origin", self.site.site_origin_url())
                        .header("Referer", self.site.board_referer_url(&del_req.board))
                        .multipart(form);
                    if let Some(ref cookies) = eff_cookies
                        && !cookies.trim().is_empty()
                    {
                        req = req.header("Cookie", cookies.as_str());
                    }
                    let resp = req.send().await.map_err(|e| {
                        let proxy_url = self.proxy_policy().url;
                        log_web_error_with_proxy("POST", &url, &e, &proxy_url);
                        let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                        format!("Delete request failed: {safe_err}")
                    })?;
                    let status = resp.status();
                    let headers = resp.headers().clone();
                    log_web_response("POST", &url, status);
                    let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                        resp,
                        16 * 1024 * 1024,
                        &url,
                    )
                    .await
                    .map_err(|e| format!("Failed to read contentActions.js response: {e}"))?;
                    let body = String::from_utf8_lossy(&body_bytes).into_owned();
                    let domain = self.cookie_domain_for_url(&url);
                    if Self::is_cloudflare_challenge_response(status, &headers, &body) {
                        self.ingest_response_cookies_from_headers(&url, &headers, false);
                        self.cookie_store.mark_cf_challenged(&domain);
                        return Err(format!(
                            "Anti-bot challenge on {domain} blocked post deletion — import browser cookies in Settings."
                        ));
                    }
                    self.ingest_response_cookies_from_headers(&url, &headers, status.is_success());
                    super::lynxchan::parse_lynxchan_form_status(
                        &body,
                        &domain,
                        &self.site.board_referer_url(&del_req.board),
                        None,
                    )
                    .map(|_| ())
                    .map_err(|e| e.to_string())
                }
            };
        }

        let url = self.site.delete_url(&del_req.board);
        let form_body = super::posting::build_delete_form_body(del_req);

        match self.reqwest_clients_snapshot() {
            Err(proxy_err) => Err(proxy_err),
            Ok(None) => {
                if del_req.password.trim().is_empty() || del_req.password.trim() == "wrong" {
                    let err_html = r#"<html><body><span id="errmsg">Error: Password incorrect.</span></body></html>"#;
                    return super::posting::parse_delete_response_html(err_html);
                }
                super::posting::parse_delete_response_html("<html><body></body></html>")
            }
            Ok(Some(ReqwestClients { client, .. })) => {
                self.rate_limiter
                    .acquire(
                        &self.site_rate_limit_origin().bucket_key(),
                        RequestPriority::Interactive,
                    )
                    .await;
                log_web_request("POST", &url);
                let eff_ua = self.effective_user_agent_for_url(&url);
                let eff_cookies = self.effective_cookie_header_for_url(&url);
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
                    let proxy_url = self.proxy_policy().url;
                    log_web_error_with_proxy("POST", &url, &e, &proxy_url);
                    let safe_err = scry_core::redact_proxy_error(&e.to_string(), &proxy_url);
                    format!("Delete request failed: {safe_err}")
                })?;
                let status = resp.status();
                let headers = resp.headers().clone();
                log_web_response("POST", &url, status);
                let html_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                    resp,
                    16 * 1024 * 1024,
                    &url,
                )
                .await
                .map_err(|e| format!("Failed to read delete response: {}", e))?;
                let html = String::from_utf8_lossy(&html_bytes).into_owned();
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
    use crate::model::api::parse_index_page;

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

    #[tokio::test]
    async fn test_download_original_under_rolling_with_archived_never_creates_permanent_archive_or_db_row() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        // Valid 1x1 PNG bytes so magic-byte payload verification succeeds.
        const PNG_1X1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let server_task = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    PNG_1X1.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(PNG_1X1).await;
                let _ = sock.shutdown().await;
            }
        });

        let sandbox = scry_core::TestSandbox::new("chan_rolling_orig");
        let storage_dir = sandbox.root().join("storage");
        let rolling_dir = sandbox.root().join("rolling_cache");
        let store = ArchiveStore::with_site_and_naming(
            &storage_dir,
            SiteId::four_chan(),
            crate::model::archive_store::ArchiveNamingConfig::default(),
        )
        .with_rolling_cache_dir(Some(rolling_dir.clone()));

        let client = ChanClient::new(ChanSite::four_chan());
        client.set_archive_settings(scry_core::ArchiveSettings {
            retention_policy: scry_core::RetentionPolicy::RollingWithArchived,
            ..scry_core::ArchiveSettings::default()
        });

        let media_url = format!("http://{addr}/g/1725000001234.png");
        let key = client
            .download_and_save_original_with_digest(
                "g",
                1001,
                1_725_000_000,
                &media_url,
                "1725000001234.png",
                Some(&store),
                None,
            )
            .await
            .expect("download original under RollingWithArchived");

        let disk_path = match key {
            MediaKey::Disk(p) => p,
            other => panic!("expected MediaKey::Disk in rolling_cache, got {other:?}"),
        };
        assert!(
            disk_path.starts_with(&rolling_dir),
            "downloaded original must live inside rolling_cache ({}), got {}",
            rolling_dir.display(),
            disk_path.display()
        );
        assert!(disk_path.exists());
        assert!(
            !store.is_thread_permanently_archived("g", 1001),
            "downloading original under RollingWithArchived must NOT permanently archive thread"
        );
        assert!(
            store.find_permanent_thread_dir("g", 1001).is_none(),
            "permanent storage_dir must NOT contain a thread folder"
        );

        // Even if thread.json exists in rolling_cache and sync_thread_in_db is called, archive.db stays empty.
        let rolling_thread_dir = store
            .find_rolling_thread_dir("g", 1001)
            .expect("rolling thread dir exists");
        std::fs::write(
            rolling_thread_dir.join("thread.json"),
            r#"{"posts":[{"no":1001,"time":1725000000,"com":"rolling only"}]}"#,
        )
        .expect("write rolling thread.json");
        store.sync_thread_in_db("g", 1001);
        let db = store.open_db().expect("open archive.db");
        let rows = db.list_threads(None, None, None).expect("list threads");
        assert!(
            rows.is_empty(),
            "sync_thread_in_db must NEVER index rolling_cache threads into permanent archive.db"
        );

        // Under ArchivedOnly, downloading an original for an unarchived thread stays in RAM ephemeral storage.
        client.set_archive_settings(scry_core::ArchiveSettings {
            retention_policy: scry_core::RetentionPolicy::ArchivedOnly,
            ..scry_core::ArchiveSettings::default()
        });
        let ephem_key = client
            .download_and_save_original_with_digest(
                "g",
                2002,
                1_725_000_000,
                &media_url,
                "1725000009999.png",
                Some(&store),
                None,
            )
            .await
            .expect("download original under ArchivedOnly");
        assert!(
            matches!(ephem_key, MediaKey::Ephemeral(_)),
            "ArchivedOnly unarchived thread must store original in RAM ephemeral cache, got {ephem_key:?}"
        );
        assert!(store.find_permanent_thread_dir("g", 2002).is_none());
        assert!(store.find_rolling_thread_dir("g", 2002).is_none());

        server_task.abort();
    }

    #[tokio::test]
    async fn chan_client_live_proxy_policy_and_fail_closed() {
        let client = ChanClient::new(ChanSite::four_chan());
        let cloned = client.for_tab(false);

        let direct = scry_core::ProxyPolicy::direct();
        client.set_proxy_policy(&direct).expect("set direct");
        assert_eq!(client.proxy_policy(), direct);
        assert_eq!(cloned.proxy_policy(), direct);

        // Invalid manual proxy fails closed with redacted credentials on both original and clone.
        let bad_manual = scry_core::ProxyPolicy::manual("ftp://alice:s3cr3t@127.0.0.1:21", "");
        let err = client
            .set_proxy_policy(&bad_manual)
            .expect_err("invalid manual proxy must fail closed");
        assert!(!err.contains("s3cr3t") && !err.contains("alice"), "got: {err}");
        assert_eq!(cloned.proxy_policy(), bad_manual);

        let dl_err = cloned
            .download_bytes(
                "http://127.0.0.1:1/test.png",
                &MediaKey::Ephemeral("fail-closed".to_string()),
                None,
                1,
            )
            .await
            .expect_err("download after invalid manual proxy must fail closed");
        let dl_err_str = dl_err.to_string();
        assert!(
            !dl_err_str.contains("s3cr3t") && !dl_err_str.contains("alice"),
            "fail-closed download error must redact credentials, got: {dl_err_str}"
        );

        // Restoring a valid policy recovers cleanly.
        let valid_manual = scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        client
            .set_proxy_policy(&valid_manual)
            .expect("restore valid manual");
        assert_eq!(cloned.proxy_policy(), valid_manual);
        assert!(cloned.reqwest_clients_snapshot().is_ok());

        // Reconfiguring a fresh ChanClient via share_session_state_from must preserve proxy_policy
        // and share the live Reqwest transport handle so subsequent live updates propagate too.
        let mut rebuilt = ChanClient::new(ChanSite::four_chan());
        rebuilt.share_session_state_from(&client);
        assert_eq!(rebuilt.proxy_policy(), valid_manual);
        let direct2 = scry_core::ProxyPolicy::direct();
        client.set_proxy_policy(&direct2).expect("set direct2");
        assert_eq!(rebuilt.proxy_policy(), direct2);
    }

    #[tokio::test]
    async fn test_umi_galaxy_skips_external_archive_fallbacks() {
        let client = ChanClient::new(ChanSite::umi_galaxy());
        let thread_err = client
            .fetch_from_external_archives("technology", 3721, RequestPriority::Interactive)
            .await
            .expect_err("UmiGalaxy must skip 4chan-only ExternalArchive thread fallbacks");
        assert!(
            thread_err.is_not_found(),
            "expected NotFound for UmiGalaxy ExternalArchive thread fallback, got: {thread_err}"
        );

        let post_err = client
            .resolve_post_from_external_archives("anime-manga", 133, false, RequestPriority::Interactive)
            .await
            .expect_err("UmiGalaxy must skip 4chan-only ExternalArchive post lookups");
        assert!(
            post_err.is_not_found(),
            "expected NotFound for UmiGalaxy ExternalArchive post lookup, got: {post_err}"
        );
    }
}
