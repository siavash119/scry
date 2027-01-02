pub mod conversation;
pub mod endpoints;
pub mod graphql_ops;
pub mod publish;
pub mod timelines;
pub mod transaction_id;
pub mod trends;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use scry_core::{AuthRecoveryKind, AuthRecoveryState};
use scry_plugin_sdk::http::SandboxRedirectGuard;
use scry_plugin_sdk::{EndpointRateLimiter, RequestPriority};

use crate::model::cookie_store::XCookieStore;
use crate::model::route::ExploreCategory;
use crate::model::timeline::TrendLocation;

pub use self::endpoints::XEndpoints;
pub use self::graphql_ops::{GraphQlOperationSpec, GraphQlOpsRegistry};
pub use self::transaction_id::{
    SignerError, TransactionBootstrap, XTransactionSigner, is_cloudflare_challenge_html,
};

/// X Responsive Web OAuth2 public client bearer token.
pub const PUBLIC_WEB_BEARER_TOKEN: &str = "AAAAAAAAAAAAAAAAAAAAANRILgAAAAAAnNwIzUejRCOuH5E6I8xnZz4puTs%3D1Zv7ttfk8LF81IUq16cHjhLTvJu4FA33AGWWjCpTnA";

pub(crate) fn log_x_request(method: &str, url: &str) {
    tracing::info!(method, url, "HTTP REQ");
}

pub(crate) fn log_x_response(method: &str, url: &str, status: reqwest::StatusCode) {
    if status.is_success() || status == reqwest::StatusCode::NOT_MODIFIED {
        tracing::info!(method, url, status = %status, "HTTP RES");
    } else {
        let reason = match status.as_u16() {
            401 => "401 Unauthorized (Missing or expired X session)",
            403 => "403 Forbidden (Cloudflare challenge or X access restriction)",
            404 => "404 Not Found (Post / GraphQL queryId missing)",
            429 => "429 Too Many Requests (Rate limited by X)",
            500 => "500 Internal Server Error",
            502 => "502 Bad Gateway",
            503 => "503 Service Unavailable (Backoff or gateway challenge)",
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

pub(crate) fn log_x_network_error_with_proxy(
    method: &str,
    url: &str,
    err: &reqwest::Error,
    proxy_url: &str,
) {
    let safe_err = scry_core::redact_proxy_error(&err.to_string(), proxy_url);
    tracing::error!(
        method,
        url,
        error = %safe_err,
        timeout = err.is_timeout(),
        connect = err.is_connect(),
        "HTTP request error"
    );
}

pub(crate) fn log_x_network_error(method: &str, url: &str, err: &reqwest::Error) {
    log_x_network_error_with_proxy(method, url, err, "");
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XClientError {
    MissingSession,
    CloudflareChallenge { url: String },
    AccountLocked { code: i64, message: String },
    AutomatedRequestRejected { message: String },
    CircuitBreakerHalted { kind: AuthRecoveryKind },
    RateLimited,
    NotFound,
    Http { status: u16, body: String },
    Validation(String),
    Network(String),
    Parse(String),
}

impl XClientError {
    pub fn to_auth_recovery(&self, fallback_browser_url: &str) -> Option<AuthRecoveryState> {
        self.to_auth_recovery_with_endpoints(&XEndpoints::default(), fallback_browser_url)
    }

    pub fn to_auth_recovery_with_endpoints(
        &self,
        endpoints: &XEndpoints,
        fallback_browser_url: &str,
    ) -> Option<AuthRecoveryState> {
        match self {
            Self::MissingSession => {
                Some(AuthRecoveryState::missing_session("x.com", fallback_browser_url))
            }
            Self::CloudflareChallenge { url } => {
                let target = if endpoints.is_web_origin(url) {
                    url.as_str()
                } else {
                    fallback_browser_url
                };
                Some(AuthRecoveryState::cloudflare_challenge("x.com", target))
            }
            Self::AccountLocked { message, .. } => Some(
                AuthRecoveryState::account_locked("x.com", endpoints.account_access_url())
                    .with_detail(message.clone()),
            ),
            Self::AutomatedRequestRejected { message } => Some(
                AuthRecoveryState::account_locked("x.com", fallback_browser_url)
                    .with_detail(message.clone()),
            ),
            Self::CircuitBreakerHalted { kind } => {
                Some(AuthRecoveryState::new(*kind, "x.com", fallback_browser_url))
            }
            _ => None,
        }
    }
}

type CachedTrendLocations = Option<(i64, Vec<TrendLocation>)>;

#[derive(Clone)]
pub struct XClient {
    http: Arc<RwLock<Result<reqwest::Client, String>>>,
    proxy_policy: Arc<RwLock<scry_core::ProxyPolicy>>,
    pub endpoints: XEndpoints,
    pub cookies: XCookieStore,
    pub ops: GraphQlOpsRegistry,
    pub limiter: EndpointRateLimiter,
    pub signer: XTransactionSigner,
    tripped_breaker: Arc<RwLock<Option<AuthRecoveryKind>>>,
    guest_token: Arc<RwLock<Option<String>>>,
    trend_locations_cache: Arc<RwLock<CachedTrendLocations>>,
    explore_timeline_ids: Arc<RwLock<HashMap<ExploreCategory, String>>>,
    sandbox_guard: SandboxRedirectGuard,
}

impl XClient {
    pub fn new(
        endpoints: XEndpoints,
        cookies: XCookieStore,
        ops: GraphQlOpsRegistry,
        limiter: EndpointRateLimiter,
    ) -> Self {
        // Enforce same-origin redirects on authenticated X API clients so `x-csrf-token`,
        // `Authorization`, and `.x.com` cookies can never leak across origins.
        let sandbox_guard = SandboxRedirectGuard::new_same_origin(scry_core::is_test_env(), 5);
        let policy = scry_core::ProxyPolicy::system();
        let http = scry_plugin_sdk::http::build_origin_http_client_with_proxy(
            Some(Duration::from_secs(20)),
            Some(sandbox_guard.clone()),
            &policy,
        );
        Self {
            http: Arc::new(RwLock::new(http)),
            proxy_policy: Arc::new(RwLock::new(policy)),
            endpoints,
            cookies,
            ops,
            limiter,
            signer: XTransactionSigner::new(),
            tripped_breaker: Arc::new(RwLock::new(None)),
            guest_token: Arc::new(RwLock::new(None)),
            trend_locations_cache: Arc::new(RwLock::new(None)),
            explore_timeline_ids: Arc::new(RwLock::new(HashMap::new())),
            sandbox_guard,
        }
    }

    /// Rebuilds the underlying `reqwest::Client` live with `policy`.
    /// If `policy` is invalid or fails to build, this client **fails closed** by storing the
    /// redacted error so subsequent requests return an error instead of falling back to direct.
    pub fn set_proxy_policy(&self, policy: &scry_core::ProxyPolicy) -> Result<(), String> {
        if let Ok(mut guard) = self.proxy_policy.write() {
            *guard = policy.clone();
        }
        let built = scry_plugin_sdk::http::build_origin_http_client_with_proxy(
            Some(Duration::from_secs(20)),
            Some(self.sandbox_guard.clone()),
            policy,
        );
        match built {
            Ok(next_client) => {
                if let Ok(mut guard) = self.http.write() {
                    *guard = Ok(next_client);
                }
                Ok(())
            }
            Err(err) => {
                if let Ok(mut guard) = self.http.write() {
                    *guard = Err(err.clone());
                }
                Err(err)
            }
        }
    }

    /// Returns a snapshot of the currently active [`scry_core::ProxyPolicy`].
    pub fn proxy_policy(&self) -> scry_core::ProxyPolicy {
        match self.proxy_policy.read() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    /// Redacts any configured proxy credentials from a transport error message.
    pub(crate) fn redact_err(&self, err: impl std::fmt::Display) -> String {
        scry_core::redact_proxy_error(&err.to_string(), &self.proxy_policy().url)
    }

    /// Logs a redacted transport error for this client.
    pub(crate) fn log_network_error(&self, method: &str, url: &str, err: &reqwest::Error) {
        log_x_network_error_with_proxy(method, url, err, &self.proxy_policy().url);
    }

    /// Logs a redacted transport error and converts it into a redacted [`XClientError::Network`].
    pub(crate) fn network_err(&self, method: &str, url: &str, err: &reqwest::Error) -> XClientError {
        self.log_network_error(method, url, err);
        XClientError::Network(self.redact_err(err))
    }

    /// Clones a handle to the current `reqwest::Client` under a short read lock (never held across
    /// `.await`), returning the stored redacted proxy error if in a fail-closed state.
    pub fn checked_http(&self) -> Result<reqwest::Client, XClientError> {
        match self.http.read() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
        .map_err(XClientError::Network)
    }

    pub fn set_sandboxed(&self, sandboxed: bool) {
        self.sandbox_guard.set_sandboxed(sandboxed);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.sandbox_guard.is_sandboxed()
    }

    pub fn cached_trend_locations(&self) -> Option<(i64, Vec<TrendLocation>)> {
        let g = match self.trend_locations_cache.read() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        g.clone()
    }

    pub fn set_cached_trend_locations(&self, fetched_at_unix: i64, locations: Vec<TrendLocation>) {
        if let Ok(mut g) = self.trend_locations_cache.write() {
            *g = Some((fetched_at_unix, locations));
        }
    }

    pub fn cached_explore_timeline_id(&self, category: ExploreCategory) -> Option<String> {
        let g = match self.explore_timeline_ids.read() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        g.get(&category).cloned()
    }

    pub fn set_cached_explore_timeline_id(&self, category: ExploreCategory, padded_id: String) {
        if let Ok(mut g) = self.explore_timeline_ids.write() {
            g.insert(category, padded_id);
        }
    }

    pub fn cached_guest_token(&self) -> Option<String> {
        let g = match self.guest_token.read() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        g.clone()
    }

    pub fn clear_guest_token(&self) {
        if let Ok(mut g) = self.guest_token.write() {
            *g = None;
        }
    }

    pub(crate) fn check_sandbox_url(&self, url: &str) -> Result<(), XClientError> {
        if self.is_sandboxed() && !scry_plugin_sdk::is_loopback_url(url) {
            return Err(XClientError::Network(format!(
                "Sandboxed XClient refused non-loopback request to {url}"
            )));
        }
        Ok(())
    }
}

pub(crate) const X_MAX_TEXT_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

pub(crate) async fn read_x_text_capped(
    resp: reqwest::Response,
    max_bytes: usize,
    context: &str,
) -> Result<String, XClientError> {
    let bytes = scry_plugin_sdk::http::read_response_bytes_capped(resp, max_bytes, context)
        .await
        .map_err(XClientError::Network)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl XClient {

    pub async fn ensure_guest_token(&self) -> Result<String, XClientError> {
        self.ensure_guest_token_with_priority(RequestPriority::Interactive)
            .await
    }

    pub async fn ensure_guest_token_with_priority(
        &self,
        priority: RequestPriority,
    ) -> Result<String, XClientError> {
        if let Some(tok) = self.cached_guest_token() {
            return Ok(tok);
        }
        let url = self.endpoints.guest_activate_url();
        self.check_sandbox_url(&url)?;
        self.limiter.acquire("GuestActivate", priority).await;
        log_x_request("POST", &url);
        let http = self.checked_http()?;
        let resp = http
            .post(&url)
            .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
            .header("Content-Length", "0")
            .send()
            .await
            .map_err(|e| self.network_err("POST", &url, &e))?;
        log_x_response("POST", &url, resp.status());
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
            resp,
            2 * 1024 * 1024,
            &url,
        )
        .await
        .map_err(XClientError::Network)?;
        let body = String::from_utf8_lossy(&body_bytes).into_owned();
        if is_cloudflare_challenge_html(status, &body) {
            self.trip_breaker(AuthRecoveryKind::CloudflareChallenge);
            return Err(XClientError::CloudflareChallenge { url });
        }
        if matches!(status, 429 | 503) {
            self.limiter
                .record_backoff("GuestActivate", retry_after.as_deref());
            return Err(XClientError::RateLimited);
        }
        if status >= 400 {
            return Err(XClientError::Http { status, body });
        }
        let parsed: serde_json::Value =
            serde_json::from_str(&body).map_err(|e| XClientError::Parse(e.to_string()))?;
        let tok = parsed
            .get("guest_token")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| XClientError::Parse("Missing guest_token in activate response".into()))?
            .to_string();
        if let Ok(mut g) = self.guest_token.write() {
            *g = Some(tok.clone());
        }
        Ok(tok)
    }

    pub async fn graphql_guest_get(
        &self,
        operation_name: &str,
        variables: serde_json::Value,
        is_private: bool,
    ) -> Result<serde_json::Value, XClientError> {
        self.graphql_guest_get_with_priority(
            operation_name,
            variables,
            RequestPriority::Interactive,
            is_private,
        )
        .await
    }

    pub async fn graphql_guest_get_with_priority(
        &self,
        operation_name: &str,
        variables: serde_json::Value,
        priority: RequestPriority,
        is_private: bool,
    ) -> Result<serde_json::Value, XClientError> {
        if let Some(kind) = self.tripped_recovery_kind() {
            return Err(XClientError::CircuitBreakerHalted { kind });
        }

        for attempt in 0..2 {
            let guest_tok = self.ensure_guest_token_with_priority(priority).await?;
            let spec = self.ops.get(operation_name).ok_or_else(|| {
                XClientError::Parse(format!("Unknown GraphQL operation: {operation_name}"))
            })?;
            let base_url = self.endpoints.graphql_url(&spec.query_id, operation_name);
            let vars_json = serde_json::to_string(&variables)
                .map_err(|e| XClientError::Parse(e.to_string()))?;
            let features_json = serde_json::to_string(&spec.features)
                .map_err(|e| XClientError::Parse(e.to_string()))?;
            let toggles_json = serde_json::to_string(&spec.field_toggles)
                .map_err(|e| XClientError::Parse(e.to_string()))?;

            let mut req_url = url::Url::parse(&base_url)
                .map_err(|e| XClientError::Parse(format!("Invalid GraphQL URL {base_url}: {e}")))?;
            req_url
                .query_pairs_mut()
                .append_pair("variables", &vars_json)
                .append_pair("features", &features_json)
                .append_pair("fieldToggles", &toggles_json);

            self.check_sandbox_url(&base_url)?;
            let bucket = format!("Guest:{operation_name}");
            self.limiter.acquire(&bucket, priority).await;
            log_x_request("GET", &base_url);
            let http = self.checked_http()?;

            let resp = http
                .get(req_url)
                .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
                .header("x-guest-token", &guest_tok)
                .header("x-twitter-active-user", "yes")
                .header("x-twitter-client-language", "en")
                .header("Referer", self.endpoints.web_referer())
                .send()
                .await
                .map_err(|e| self.network_err("GET", &base_url, &e))?;

            log_x_response("GET", &base_url, resp.status());
            let status = resp.status().as_u16();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                resp,
                16 * 1024 * 1024,
                &base_url,
            )
            .await
            .map_err(XClientError::Network)?;
            let body_text = String::from_utf8_lossy(&body_bytes).into_owned();

            if is_cloudflare_challenge_html(status, &body_text) {
                self.trip_breaker(AuthRecoveryKind::CloudflareChallenge);
                return Err(XClientError::CloudflareChallenge { url: base_url });
            }
            if matches!(status, 401 | 403) && attempt == 0 {
                self.clear_guest_token();
                continue;
            }
            if matches!(status, 429 | 503) {
                self.limiter
                    .record_backoff(&bucket, retry_after.as_deref());
                return Err(XClientError::RateLimited);
            }
            if matches!(status, 400 | 404) && attempt == 0 {
                let signer_invalidated = if status == 404 {
                    self.signer.invalidate();
                    true
                } else {
                    false
                };
                let patched =
                    self.ops
                        .apply_missing_features_error(operation_name, &body_text, is_private);
                let refreshed = self
                    .ops
                    .refresh_from_web_bundles(
                        &http,
                        &self.endpoints,
                        is_private,
                        self.is_sandboxed(),
                    )
                    .await
                    .unwrap_or(0);
                if patched || refreshed > 0 || signer_invalidated {
                    tracing::info!(
                        operation = operation_name,
                        patched,
                        refreshed,
                        signer_invalidated,
                        "self-healed X GraphQL operation/signer metadata; retrying"
                    );
                    continue;
                }
            }
            if status >= 400 {
                return Err(XClientError::Http {
                    status,
                    body: body_text,
                });
            }
            self.limiter.record_success(&bucket);
            let parsed: serde_json::Value = serde_json::from_str(&body_text)
                .map_err(|e| XClientError::Parse(format!("Invalid Guest GraphQL JSON: {e}")))?;
            if let Some(err) = self.inspect_graphql_errors(&parsed) {
                return Err(err);
            }
            return Ok(parsed);
        }

        Err(XClientError::Http {
            status: 400,
            body: "Guest GraphQL self-healing exhausted".to_string(),
        })
    }

    pub fn reset_circuit_breaker(&self) {
        if let Ok(mut g) = self.tripped_breaker.write() {
            *g = None;
        }
    }

    pub fn tripped_recovery_kind(&self) -> Option<AuthRecoveryKind> {
        match self.tripped_breaker.read() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        }
    }

    fn trip_breaker(&self, kind: AuthRecoveryKind) {
        tracing::warn!(?kind, "X auth/challenge circuit breaker tripped");
        if let Ok(mut g) = self.tripped_breaker.write() {
            *g = Some(kind);
        }
    }

    pub(crate) fn trip_breaker_internal(&self, kind: AuthRecoveryKind) {
        self.trip_breaker(kind);
    }

    pub(crate) fn check_graphql_or_rest_errors(
        &self,
        json: &serde_json::Value,
    ) -> Option<XClientError> {
        self.inspect_graphql_errors(json)
    }

    pub async fn graphql_post(
        &self,
        operation_name: &str,
        variables: serde_json::Value,
        is_private: bool,
        is_sandboxed: bool,
    ) -> Result<serde_json::Value, XClientError> {
        self.execute_authenticated_graphql(
            "POST",
            operation_name,
            variables,
            RequestPriority::Interactive,
            is_private,
            is_sandboxed,
        )
        .await
    }

    pub async fn graphql_get(
        &self,
        operation_name: &str,
        variables: serde_json::Value,
        is_private: bool,
        is_sandboxed: bool,
    ) -> Result<serde_json::Value, XClientError> {
        self.graphql_get_with_priority(
            operation_name,
            variables,
            RequestPriority::Interactive,
            is_private,
            is_sandboxed,
        )
        .await
    }

    pub async fn graphql_get_with_priority(
        &self,
        operation_name: &str,
        variables: serde_json::Value,
        priority: RequestPriority,
        is_private: bool,
        is_sandboxed: bool,
    ) -> Result<serde_json::Value, XClientError> {
        self.execute_authenticated_graphql(
            "GET",
            operation_name,
            variables,
            priority,
            is_private,
            is_sandboxed,
        )
        .await
    }

    async fn execute_authenticated_graphql(
        &self,
        method: &str,
        operation_name: &str,
        variables: serde_json::Value,
        priority: RequestPriority,
        is_private: bool,
        is_sandboxed: bool,
    ) -> Result<serde_json::Value, XClientError> {
        if let Some(kind) = self.tripped_recovery_kind() {
            return Err(XClientError::CircuitBreakerHalted { kind });
        }

        for attempt in 0..2 {
            let spec = self.ops.get(operation_name).ok_or_else(|| {
                XClientError::Parse(format!("Unknown GraphQL operation: {operation_name}"))
            })?;

            let base_url = self.endpoints.graphql_url(&spec.query_id, operation_name);
            let sign_path = XEndpoints::graphql_path(&spec.query_id, operation_name);

            let session = self
                .cookies
                .session_headers_for_url(&base_url, &self.endpoints, is_private)
                .ok_or(XClientError::MissingSession)?;

            let http = self.checked_http()?;
            let tx_id = match self
                .signer
                .sign_request(
                    &http,
                    &self.endpoints,
                    method,
                    &sign_path,
                    self.is_sandboxed(),
                )
                .await
            {
                Ok(tok) => tok,
                Err(SignerError::CloudflareChallenge(u)) => {
                    self.trip_breaker(AuthRecoveryKind::CloudflareChallenge);
                    return Err(XClientError::CloudflareChallenge { url: u });
                }
                Err(SignerError::BootstrapFailed(msg)) => {
                    return Err(XClientError::Network(msg));
                }
            };

            let mut req = if method == "POST" {
                let body_payload = serde_json::json!({
                    "variables": variables,
                    "features": spec.features,
                    "queryId": spec.query_id,
                });
                let body_bytes = serde_json::to_vec(&body_payload)
                    .map_err(|e| XClientError::Parse(e.to_string()))?;
                http.post(&base_url)
                    .header("Content-Type", "application/json")
                    .body(body_bytes)
            } else {
                let vars_json = serde_json::to_string(&variables)
                    .map_err(|e| XClientError::Parse(e.to_string()))?;
                let features_json = serde_json::to_string(&spec.features)
                    .map_err(|e| XClientError::Parse(e.to_string()))?;
                let toggles_json = serde_json::to_string(&spec.field_toggles)
                    .map_err(|e| XClientError::Parse(e.to_string()))?;

                let mut req_url = url::Url::parse(&base_url).map_err(|e| {
                    XClientError::Parse(format!("Invalid GraphQL URL {base_url}: {e}"))
                })?;
                req_url
                    .query_pairs_mut()
                    .append_pair("variables", &vars_json)
                    .append_pair("features", &features_json)
                    .append_pair("fieldToggles", &toggles_json);
                http.get(req_url)
            };

            self.limiter.acquire(operation_name, priority).await;

            req = req
                .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
                .header("Cookie", &session.cookie_header)
                .header("x-twitter-auth-type", "OAuth2Session")
                .header("x-twitter-active-user", "yes")
                .header("x-twitter-client-language", "en")
                .header("x-client-transaction-id", &tx_id)
                .header("Referer", self.endpoints.web_referer())
                .header("User-Agent", &session.user_agent);

            if let Some(ref csrf) = session.csrf_token {
                req = req.header("x-csrf-token", csrf);
            }

            self.check_sandbox_url(&base_url)?;
            log_x_request(method, &base_url);
            let resp = req
                .send()
                .await
                .map_err(|e| self.network_err(method, &base_url, &e))?;

            log_x_response(method, &base_url, resp.status());
            let status = resp.status().as_u16();
            let header_pairs: Vec<(String, String)> = resp
                .headers()
                .iter()
                .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
                .collect();
            self.limiter.record_response_headers(
                operation_name,
                header_pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
            );

            let set_cookies: Vec<String> = header_pairs
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
                .map(|(_, v)| v.clone())
                .collect();
            let retry_after = header_pairs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
                .map(|(_, v)| v.as_str());

            let body_bytes = scry_plugin_sdk::http::read_response_bytes_capped(
                resp,
                16 * 1024 * 1024,
                &base_url,
            )
            .await
            .map_err(XClientError::Network)?;
            let body_text = String::from_utf8_lossy(&body_bytes).into_owned();

            if is_cloudflare_challenge_html(status, &body_text) {
                self.trip_breaker(AuthRecoveryKind::CloudflareChallenge);
                return Err(XClientError::CloudflareChallenge { url: base_url });
            }

            if !set_cookies.is_empty() {
                self.cookies.ingest_response_set_cookies(
                    &base_url,
                    &set_cookies,
                    (200..300).contains(&status),
                    is_private,
                    is_sandboxed,
                );
            }

            if matches!(status, 429 | 503) {
                self.limiter.record_backoff(operation_name, retry_after);
                return Err(XClientError::RateLimited);
            }

            if status == 401 {
                self.trip_breaker(AuthRecoveryKind::MissingSession);
                return Err(XClientError::MissingSession);
            }

            // Inspect JSON error codes (226, 326, 32, 88) even on 4xx BEFORE attempting bundle self-healing!
            if let Ok(err_json) = serde_json::from_str::<serde_json::Value>(&body_text)
                && let Some(api_err) = self.inspect_graphql_errors(&err_json)
                && matches!(
                    api_err,
                    XClientError::MissingSession
                        | XClientError::AutomatedRequestRejected { .. }
                        | XClientError::AccountLocked { .. }
                        | XClientError::RateLimited
                )
            {
                return Err(api_err);
            }

            if matches!(status, 400 | 404) && attempt == 0 {
                let signer_invalidated = if status == 404 {
                    self.signer.invalidate();
                    true
                } else {
                    false
                };
                let patched =
                    self.ops
                        .apply_missing_features_error(operation_name, &body_text, is_private);
                let refreshed = self
                    .ops
                    .refresh_from_web_bundles(
                        &http,
                        &self.endpoints,
                        is_private,
                        self.is_sandboxed(),
                    )
                    .await
                    .unwrap_or(0);
                if patched || refreshed > 0 || signer_invalidated {
                    tracing::info!(
                        operation = operation_name,
                        patched,
                        refreshed,
                        signer_invalidated,
                        "self-healed X GraphQL operation/signer metadata; retrying"
                    );
                    continue;
                }
            }

            if status >= 400 {
                return Err(XClientError::Http {
                    status,
                    body: body_text,
                });
            }

            self.limiter.record_success(operation_name);
            let parsed: serde_json::Value = serde_json::from_str(&body_text)
                .map_err(|e| XClientError::Parse(format!("Invalid GraphQL JSON: {e}")))?;

            if let Some(err) = self.inspect_graphql_errors(&parsed) {
                return Err(err);
            }

            return Ok(parsed);
        }

        Err(XClientError::Http {
            status: 400,
            body: "GraphQL self-healing exhausted".to_string(),
        })
    }

    /// Downloads media bytes from `twimg.com` (or configured loopback CDN origin) using the media
    /// concurrency semaphore and strictly withholding all `.x.com` cookies and `Authorization`
    /// headers so session tokens never leak to CDN origins.
    pub async fn download_media_bytes(&self, media_url: &str) -> Result<Vec<u8>, XClientError> {
        self.download_media_bytes_with_priority(media_url, RequestPriority::Interactive)
            .await
    }

    pub async fn download_media_bytes_with_priority(
        &self,
        media_url: &str,
        priority: RequestPriority,
    ) -> Result<Vec<u8>, XClientError> {
        self.check_sandbox_url(media_url)?;
        let _permit = self.limiter.acquire_media_permit("twimg", priority).await;
        log_x_request("GET", media_url);
        let ua = self.cookies.user_agent(false);
        let proxy = self.proxy_policy();
        let opts = scry_plugin_sdk::http::PublicFetchOptions {
            max_hops: 5,
            max_bytes: 64 * 1024 * 1024,
            timeout: Duration::from_secs(20),
            label: "x_media",
            proxy: &proxy,
            user_agent: (!ua.trim().is_empty()).then_some(ua.as_str()),
            extra_headers: vec![(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static(
                    scry_plugin_sdk::http::IMAGE_ACCEPT_HEADER,
                ),
            )],
            is_sandboxed: self.is_sandboxed(),
        };
        let resp = scry_plugin_sdk::http::fetch_public_url_bytes_with_redirects(media_url, &opts)
            .await
            .map_err(XClientError::Network)?;
        let status_code = reqwest::StatusCode::from_u16(resp.status)
            .unwrap_or(reqwest::StatusCode::INTERNAL_SERVER_ERROR);
        log_x_response("GET", &resp.final_url, status_code);
        if matches!(resp.status, 429 | 503) {
            self.limiter
                .record_backoff("twimg", resp.retry_after.as_deref());
            return Err(XClientError::RateLimited);
        }
        if resp.status >= 400 {
            return Err(XClientError::Http {
                status: resp.status,
                body: format!("Media HTTP {}", resp.status),
            });
        }
        Ok(resp.bytes)
    }

    fn inspect_graphql_errors(&self, json: &serde_json::Value) -> Option<XClientError> {
        let errors = json.get("errors")?.as_array()?;
        let has_data = json.get("data").is_some_and(|d| !d.is_null());
        for err in errors {
            let code = err.get("code").and_then(serde_json::Value::as_i64).unwrap_or(0);
            let msg = err
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("X API error")
                .to_string();
            match code {
                32 => {
                    self.trip_breaker(AuthRecoveryKind::MissingSession);
                    return Some(XClientError::MissingSession);
                }
                88 => {
                    return Some(XClientError::RateLimited);
                }
                226 => {
                    self.trip_breaker(AuthRecoveryKind::AccountLocked);
                    return Some(XClientError::AutomatedRequestRejected { message: msg });
                }
                326 => {
                    self.trip_breaker(AuthRecoveryKind::AccountLocked);
                    return Some(XClientError::AccountLocked { code, message: msg });
                }
                _ => {
                    if !has_data {
                        return Some(XClientError::Http {
                            status: 200,
                            body: msg,
                        });
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod proxy_tests {
    use super::*;

    #[tokio::test]
    async fn x_client_live_proxy_policy_and_fail_closed() {
        let client = XClient::new(
            XEndpoints::default(),
            XCookieStore::in_memory(),
            GraphQlOpsRegistry::default(),
            EndpointRateLimiter::new(scry_plugin_sdk::EndpointRateLimitConfig::default()),
        );
        let cloned = client.clone();

        let direct = scry_core::ProxyPolicy::direct();
        client.set_proxy_policy(&direct).expect("set direct");
        assert_eq!(client.proxy_policy(), direct);
        assert_eq!(cloned.proxy_policy(), direct);
        assert!(cloned.checked_http().is_ok());

        // Invalid manual proxy fails closed with redacted credentials on both original and clone.
        let bad_manual = scry_core::ProxyPolicy::manual("ftp://alice:s3cr3t@127.0.0.1:21", "");
        let err = client
            .set_proxy_policy(&bad_manual)
            .expect_err("invalid manual proxy must fail closed");
        assert!(!err.contains("s3cr3t") && !err.contains("alice"), "got: {err}");
        assert_eq!(cloned.proxy_policy(), bad_manual);

        let req_err = cloned
            .download_media_bytes("http://127.0.0.1:1/media.jpg")
            .await
            .expect_err("media request after invalid manual proxy must fail closed");
        let req_err_str = format!("{req_err:?}");
        assert!(
            !req_err_str.contains("s3cr3t") && !req_err_str.contains("alice"),
            "fail-closed error must redact credentials, got: {req_err_str}"
        );

        // Restoring a valid policy recovers cleanly.
        let valid_manual = scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        client
            .set_proxy_policy(&valid_manual)
            .expect("restore valid manual");
        assert_eq!(cloned.proxy_policy(), valid_manual);
        assert!(cloned.checked_http().is_ok());
    }
}
