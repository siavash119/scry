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

use bough_core::{AuthRecoveryKind, AuthRecoveryState};
use bough_runtime::{EndpointRateLimiter, RequestPriority};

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
        match self {
            Self::MissingSession => {
                Some(AuthRecoveryState::missing_session("x.com", fallback_browser_url))
            }
            Self::CloudflareChallenge { url } => {
                let target = if url.starts_with("https://x.com") {
                    url.as_str()
                } else {
                    fallback_browser_url
                };
                Some(AuthRecoveryState::cloudflare_challenge("x.com", target))
            }
            Self::AccountLocked { message, .. } => Some(
                AuthRecoveryState::account_locked("x.com", "https://x.com/account/access")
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
    pub http: reqwest::Client,
    pub endpoints: XEndpoints,
    pub cookies: XCookieStore,
    pub ops: GraphQlOpsRegistry,
    pub limiter: EndpointRateLimiter,
    pub signer: XTransactionSigner,
    tripped_breaker: Arc<RwLock<Option<AuthRecoveryKind>>>,
    guest_token: Arc<RwLock<Option<String>>>,
    trend_locations_cache: Arc<RwLock<CachedTrendLocations>>,
    explore_timeline_ids: Arc<RwLock<HashMap<ExploreCategory, String>>>,
}

impl XClient {
    pub fn new(
        endpoints: XEndpoints,
        cookies: XCookieStore,
        ops: GraphQlOpsRegistry,
        limiter: EndpointRateLimiter,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .unwrap_or_default();
        Self {
            http,
            endpoints,
            cookies,
            ops,
            limiter,
            signer: XTransactionSigner::new(),
            tripped_breaker: Arc::new(RwLock::new(None)),
            guest_token: Arc::new(RwLock::new(None)),
            trend_locations_cache: Arc::new(RwLock::new(None)),
            explore_timeline_ids: Arc::new(RwLock::new(HashMap::new())),
        }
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
        self.limiter.acquire("GuestActivate", priority).await;
        let resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
            .header("Content-Length", "0")
            .send()
            .await
            .map_err(|e| XClientError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp
            .text()
            .await
            .map_err(|e| XClientError::Network(e.to_string()))?;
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

            let bucket = format!("Guest:{operation_name}");
            self.limiter.acquire(&bucket, priority).await;

            let resp = self
                .http
                .get(req_url)
                .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
                .header("x-guest-token", &guest_tok)
                .header("x-twitter-active-user", "yes")
                .header("x-twitter-client-language", "en")
                .header("Referer", "https://x.com/")
                .send()
                .await
                .map_err(|e| XClientError::Network(e.to_string()))?;

            let status = resp.status().as_u16();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let body_text = resp
                .text()
                .await
                .map_err(|e| XClientError::Network(e.to_string()))?;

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
                let patched =
                    self.ops
                        .apply_missing_features_error(operation_name, &body_text, is_private);
                let refreshed = self
                    .ops
                    .refresh_from_web_bundles(&self.http, &self.endpoints, is_private)
                    .await
                    .unwrap_or(0);
                if patched || refreshed > 0 {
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

            let tx_id = match self
                .signer
                .sign_request(&self.http, &self.endpoints, "POST", &sign_path)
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

            let body_payload = serde_json::json!({
                "variables": variables,
                "features": spec.features,
                "queryId": spec.query_id,
            });
            let body_bytes = serde_json::to_vec(&body_payload)
                .map_err(|e| XClientError::Parse(e.to_string()))?;

            self.limiter
                .acquire(operation_name, RequestPriority::Interactive)
                .await;

            let mut req = self
                .http
                .post(&base_url)
                .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
                .header("Cookie", &session.cookie_header)
                .header("Content-Type", "application/json")
                .header("x-twitter-auth-type", "OAuth2Session")
                .header("x-twitter-active-user", "yes")
                .header("x-twitter-client-language", "en")
                .header("x-client-transaction-id", &tx_id)
                .header("Referer", "https://x.com/")
                .header("User-Agent", &session.user_agent)
                .body(body_bytes);

            if let Some(ref csrf) = session.csrf_token {
                req = req.header("x-csrf-token", csrf);
            }

            let resp = req
                .send()
                .await
                .map_err(|e| XClientError::Network(e.to_string()))?;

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

            let body_text = resp
                .text()
                .await
                .map_err(|e| XClientError::Network(e.to_string()))?;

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

            // Check JSON error codes even on 4xx before attempting bundle refresh, so 226/326/32 halt immediately!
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
                let patched =
                    self.ops
                        .apply_missing_features_error(operation_name, &body_text, is_private);
                let refreshed = self
                    .ops
                    .refresh_from_web_bundles(&self.http, &self.endpoints, is_private)
                    .await
                    .unwrap_or(0);
                if patched || refreshed > 0 {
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

            let tx_id = match self
                .signer
                .sign_request(&self.http, &self.endpoints, "GET", &sign_path)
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

            let vars_json =
                serde_json::to_string(&variables).map_err(|e| XClientError::Parse(e.to_string()))?;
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

            self.limiter.acquire(operation_name, priority).await;

            let mut req = self
                .http
                .get(req_url)
                .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
                .header("Cookie", &session.cookie_header)
                .header("x-twitter-auth-type", "OAuth2Session")
                .header("x-twitter-active-user", "yes")
                .header("x-twitter-client-language", "en")
                .header("x-client-transaction-id", &tx_id)
                .header("Referer", "https://x.com/")
                .header("User-Agent", &session.user_agent);

            if let Some(ref csrf) = session.csrf_token {
                req = req.header("x-csrf-token", csrf);
            }

            let resp = req
                .send()
                .await
                .map_err(|e| XClientError::Network(e.to_string()))?;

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

            let body_text = resp
                .text()
                .await
                .map_err(|e| XClientError::Network(e.to_string()))?;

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

            if matches!(status, 400 | 404) && attempt == 0 {
                let patched =
                    self.ops
                        .apply_missing_features_error(operation_name, &body_text, is_private);
                let refreshed = self
                    .ops
                    .refresh_from_web_bundles(&self.http, &self.endpoints, is_private)
                    .await
                    .unwrap_or(0);
                if patched || refreshed > 0 {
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
        let _permit = self.limiter.acquire_media_permit("twimg", priority).await;
        let resp = self
            .http
            .get(media_url)
            .send()
            .await
            .map_err(|e| XClientError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if matches!(status, 429 | 503) {
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok());
            self.limiter.record_backoff("twimg", retry_after);
            return Err(XClientError::RateLimited);
        }
        if status >= 400 {
            return Err(XClientError::Http {
                status,
                body: format!("Media HTTP {status}"),
            });
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| XClientError::Network(e.to_string()))?;
        Ok(bytes.to_vec())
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
