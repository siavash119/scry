//! Public Reddit `.json?raw_json=1` + `/api/morechildren.json` HTTP client with optional
//! [`SharedCookieStore`] session cookies, [`EndpointRateLimiter`] pacing, and shared
//! [`scry_runtime::http`] challenge / backoff / tracing handling.

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::{
    ACCEPT, CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, REFERER, RETRY_AFTER, USER_AGENT,
};
use scry_core::{AuthRecoveryState, CookieDomainSpec};
use scry_runtime::cookies::SharedCookieStore;
use scry_runtime::http::{
    SandboxRedirectDecision, SandboxRedirectGuard, apply_rate_limit_backoff,
    classify_auth_recovery, is_cloudflare_challenge_response, log_http_error, log_http_request,
    log_http_response,
};
use scry_runtime::rate_limiter::{
    EndpointBucketConfig, EndpointRateLimitConfig, EndpointRateLimiter, RequestPriority,
};
use serde_json::Value;

use crate::model::comment::{RedditCommentNode, RedditCommentTree, parse_morechildren_things};
use crate::model::html_scrape::parse_subreddit_html;
use crate::model::route::{RedditListingSort, RedditRoute, RedditTimeRange};
use crate::model::submission::{RedditListingPage, parse_submission_listing};

pub const DEFAULT_REDDIT_BASE_URL: &str = "https://www.reddit.com";

pub fn reddit_cookie_domain_specs() -> Vec<CookieDomainSpec> {
    vec![
        CookieDomainSpec::new("reddit.com")
            .with_aliases([
                "www.reddit.com",
                "old.reddit.com",
                "sh.reddit.com",
                "np.reddit.com",
                "m.reddit.com",
                "oauth.reddit.com",
            ])
            .with_access_cookies(["cf_clearance", "edgebucket", "over18"])
            .with_allowed_cookies([
                "reddit_session",
                "token_v2",
                "session_tracker",
                "loid",
                "edgebucket",
                "over18",
                "cf_clearance",
            ])
            .with_consolidate_to_primary_domain(true),
    ]
}

pub fn auth_recovery_title(kind: scry_core::AuthRecoveryKind) -> &'static str {
    match kind {
        scry_core::AuthRecoveryKind::MissingSession => "Reddit session required",
        scry_core::AuthRecoveryKind::CloudflareChallenge => "Security challenge required",
        scry_core::AuthRecoveryKind::SiteChallenge => "Reddit verification required",
        scry_core::AuthRecoveryKind::AccountLocked => "Reddit account check required",
        scry_core::AuthRecoveryKind::GuestPartialReplies => "Limited guest view",
    }
}

#[derive(Debug, Clone)]
pub enum RedditClientError {
    AuthRecovery(AuthRecoveryState),
    RateLimited { retry_after_secs: u64, message: String },
    Network(String),
    Parse(String),
}

impl std::fmt::Display for RedditClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AuthRecovery(st) => {
                write!(
                    f,
                    "{}",
                    st.detail
                        .as_deref()
                        .unwrap_or(auth_recovery_title(st.kind))
                )
            }
            Self::RateLimited { message, .. } => write!(f, "{message}"),
            Self::Network(e) | Self::Parse(e) => write!(f, "{e}"),
        }
    }
}

#[derive(Clone)]
pub struct RedditClient {
    http: reqwest::Client,
    base_url: String,
    cookies: SharedCookieStore,
    limiter: Arc<EndpointRateLimiter>,
    sandbox_guard: SandboxRedirectGuard,
}

impl RedditClient {
    pub fn new(cookies: SharedCookieStore, request_interval_ms: u64, enforce_rate_limits: bool) -> Self {
        Self::with_base_url(
            DEFAULT_REDDIT_BASE_URL,
            cookies,
            request_interval_ms,
            enforce_rate_limits,
        )
    }

    pub fn with_base_url(
        base_url: impl Into<String>,
        cookies: SharedCookieStore,
        request_interval_ms: u64,
        enforce_rate_limits: bool,
    ) -> Self {
        let sandbox_guard = SandboxRedirectGuard::new(scry_core::is_test_env(), 5);
        let redirect_guard = sandbox_guard.clone();
        let redirect_policy = reqwest::redirect::Policy::custom(move |attempt| {
            match redirect_guard.check_redirect(attempt.previous().len(), attempt.url().as_str()) {
                SandboxRedirectDecision::Follow => attempt.follow(),
                SandboxRedirectDecision::Block(reason) => attempt.error(reason),
            }
        });
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(redirect_policy)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let cfg = EndpointRateLimitConfig {
            enforce_rate_limits,
            default_bucket: EndpointBucketConfig {
                min_interval: Duration::from_millis(request_interval_ms.max(100)),
                burst: 2,
                background_floor: 1,
            },
            ..Default::default()
        };
        let limiter = Arc::new(EndpointRateLimiter::new(cfg));

        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            cookies,
            limiter,
            sandbox_guard,
        }
    }

    pub fn set_sandboxed(&self, sandboxed: bool) {
        self.sandbox_guard.set_sandboxed(sandboxed);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.sandbox_guard.is_sandboxed()
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn rate_limiter(&self) -> &Arc<EndpointRateLimiter> {
        &self.limiter
    }

    pub fn set_rate_limit_config(&self, request_interval_ms: u64, enforce_rate_limits: bool) {
        let cfg = EndpointRateLimitConfig {
            enforce_rate_limits,
            default_bucket: EndpointBucketConfig {
                min_interval: Duration::from_millis(request_interval_ms.max(100)),
                burst: 2,
                background_floor: 1,
            },
            ..Default::default()
        };
        self.limiter.update_config(cfg);
    }

    /// Builds the `.json?raw_json=1` URL for a [`RedditRoute`] + optional `after` pagination cursor.
    pub fn route_json_url(&self, route: &RedditRoute, after: Option<&str>) -> String {
        let base = &self.base_url;
        let mut url = match route {
            RedditRoute::Subreddit {
                subreddit,
                sort,
                time,
            } => {
                let mut u = format!("{base}/r/{subreddit}/{}.json?raw_json=1&limit=25", sort.slug());
                if *sort == RedditListingSort::Top
                    && let Some(t) = time
                {
                    u.push_str(&format!("&t={}", t.slug()));
                }
                u
            }
            RedditRoute::Thread {
                subreddit,
                submission_id,
                comment_id,
                sort,
                ..
            } => {
                let mut u = if let Some(cid) = comment_id {
                    format!(
                        "{base}/r/{subreddit}/comments/{submission_id}/_/{cid}.json?raw_json=1"
                    )
                } else {
                    format!("{base}/r/{subreddit}/comments/{submission_id}.json?raw_json=1")
                };
                if let Some(s) = sort {
                    u.push_str(&format!("&sort={}", s.slug()));
                }
                u
            }
            RedditRoute::User {
                username,
                tab,
                sort,
                time,
            } => {
                let mut u = format!(
                    "{base}/user/{username}/{}.json?raw_json=1&sort={}&limit=25",
                    tab.slug(),
                    sort.slug()
                );
                if *sort == RedditListingSort::Top
                    && let Some(t) = time
                {
                    u.push_str(&format!("&t={}", t.slug()));
                }
                u
            }
            RedditRoute::Search {
                query,
                subreddit,
                sort,
                time,
            } => {
                let enc: String =
                    url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
                let mut u = if let Some(sub) = subreddit {
                    format!(
                        "{base}/r/{sub}/search.json?raw_json=1&q={enc}&restrict_sr=1&sort={}&limit=25",
                        sort.slug()
                    )
                } else {
                    format!(
                        "{base}/search.json?raw_json=1&q={enc}&sort={}&limit=25",
                        sort.slug()
                    )
                };
                if let Some(t) = time {
                    u.push_str(&format!("&t={}", t.slug()));
                }
                u
            }
        };
        if let Some(cursor) = after
            && !cursor.is_empty()
        {
            let enc: String = url::form_urlencoded::byte_serialize(cursor.as_bytes()).collect();
            url.push_str(&format!("&after={enc}"));
        }
        url
    }

    /// Builds the Old Reddit HTML page URL for a [`RedditRoute::Subreddit`] so subreddit listings
    /// scrape a full ~25-post HTML page directly instead of hitting the blocked `hot.json` endpoint
    /// or Shreddit's ~2-3 post above-the-fold SSR stub.
    ///
    /// When `self.base_url` is the production `www.reddit.com` / `reddit.com` origin, this targets
    /// `https://old.reddit.com` (which shares the same `reddit.com` cookies). Custom test/loopback
    /// base URLs are preserved verbatim.
    pub fn subreddit_html_url(
        &self,
        subreddit: &str,
        sort: RedditListingSort,
        time: Option<RedditTimeRange>,
        after: Option<&str>,
    ) -> String {
        let base_trimmed = self.base_url.trim_end_matches('/');
        let html_base = if base_trimmed.eq_ignore_ascii_case("https://www.reddit.com")
            || base_trimmed.eq_ignore_ascii_case("https://reddit.com")
        {
            "https://old.reddit.com"
        } else {
            base_trimmed
        };

        let mut u = format!("{html_base}/r/{subreddit}/{}/", sort.slug());
        let mut has_query = false;
        if sort == RedditListingSort::Top
            && let Some(t) = time
        {
            u.push_str(&format!("?t={}", t.slug()));
            has_query = true;
        }
        if let Some(cursor) = after
            && !cursor.is_empty()
        {
            let enc_cursor: String =
                url::form_urlencoded::byte_serialize(cursor.as_bytes()).collect();
            let sep = if has_query { '&' } else { '?' };
            u.push_str(&format!("{sep}count=25&after={enc_cursor}"));
        }
        u
    }

    fn check_sandbox_allowed(&self, url: &str) -> Result<(), String> {
        if self.sandbox_guard.is_sandboxed() && !scry_runtime::is_loopback_url(url) {
            return Err(format!(
                "Blocked non-loopback Reddit request in sandbox mode: {url}"
            ));
        }
        Ok(())
    }

    async fn fetch_text(
        &self,
        endpoint_bucket: &str,
        url: &str,
        is_html_nav: bool,
        user_agent: &str,
        is_private: bool,
        allow_account_cookies_in_private: bool,
    ) -> Result<String, RedditClientError> {
        self.check_sandbox_allowed(url)
            .map_err(RedditClientError::Network)?;
        self.limiter
            .acquire(endpoint_bucket, RequestPriority::Interactive)
            .await;

        let specs = reddit_cookie_domain_specs();
        let resolved_ua = self.cookies.read(|store| {
            store.user_agent_for_url_in_context(url, user_agent, is_private, &specs)
        });
        let mut headers = HeaderMap::new();
        if let Ok(ua_val) = HeaderValue::from_str(&resolved_ua) {
            headers.insert(USER_AGENT, ua_val);
        }
        let accept = if is_html_nav {
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
        } else {
            "application/json"
        };
        headers.insert(reqwest::header::ACCEPT, HeaderValue::from_static(accept));
        if is_html_nav {
            headers.insert(
                reqwest::header::ACCEPT_LANGUAGE,
                HeaderValue::from_static("en-US,en;q=0.9"),
            );
            headers.insert("sec-fetch-mode", HeaderValue::from_static("navigate"));
            headers.insert("sec-fetch-dest", HeaderValue::from_static("document"));
        }

        let include_account = !is_private || allow_account_cookies_in_private;
        if let Some(cookie_hdr) = self
            .cookies
            .cookie_header_for_url(url, is_private, include_account)
            && let Ok(cv) = HeaderValue::from_str(&cookie_hdr)
        {
            headers.insert(COOKIE, cv);
        }

        log_http_request("reddit", "GET", url, endpoint_bucket);
        let started = Instant::now();
        let resp = self.http.get(url).headers(headers).send().await.map_err(|e| {
            let msg = format!("Reddit network error: {e}");
            log_http_error("reddit", "GET", url, &msg);
            RedditClientError::Network(msg)
        })?;

        let status = resp.status().as_u16();
        let resp_headers = resp.headers().clone();
        let body = resp.text().await.map_err(|e| {
            let msg = format!("Failed to read Reddit response body: {e}");
            log_http_error("reddit", "GET", url, &msg);
            RedditClientError::Network(msg)
        })?;
        log_http_response(
            "reddit",
            "GET",
            url,
            status,
            started.elapsed().as_millis(),
            body.len(),
        );

        let cf_mitigated = resp_headers
            .get("cf-mitigated")
            .and_then(|v| v.to_str().ok());
        let content_type = resp_headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok());
        let retry_after = resp_headers
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok());
        let rl_reset = resp_headers
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok());

        let is_challenge =
            is_cloudflare_challenge_response(status, cf_mitigated, content_type, &body);
        let backoff_opt =
            apply_rate_limit_backoff(&self.limiter, endpoint_bucket, status, retry_after, rl_reset);
        if is_challenge
            && let Some(recovery) = classify_auth_recovery("reddit.com", url, status, true)
        {
            return Err(RedditClientError::AuthRecovery(recovery));
        }
        if let Some(backoff) = backoff_opt {
            return Err(RedditClientError::RateLimited {
                retry_after_secs: backoff.as_secs(),
                message: format!(
                    "Reddit rate-limited (HTTP {status}); backing off for {}s.",
                    backoff.as_secs()
                ),
            });
        }
        if let Some(recovery) = classify_auth_recovery("reddit.com", url, status, false) {
            return Err(RedditClientError::AuthRecovery(recovery));
        }
        if !(200..300).contains(&status) {
            return Err(RedditClientError::Network(format!(
                "Reddit returned HTTP {status} for {url}"
            )));
        }

        Ok(body)
    }

    async fn fetch_json(
        &self,
        endpoint_bucket: &str,
        url: &str,
        user_agent: &str,
        is_private: bool,
        allow_account_cookies_in_private: bool,
    ) -> Result<Value, RedditClientError> {
        let body = self
            .fetch_text(
                endpoint_bucket,
                url,
                false,
                user_agent,
                is_private,
                allow_account_cookies_in_private,
            )
            .await?;
        serde_json::from_str::<Value>(&body)
            .map_err(|e| RedditClientError::Parse(format!("Invalid Reddit JSON: {e}")))
    }

    pub async fn fetch_listing(
        &self,
        route: &RedditRoute,
        after: Option<&str>,
        user_agent: &str,
        is_private: bool,
        allow_account_cookies_in_private: bool,
    ) -> Result<RedditListingPage, RedditClientError> {
        if let RedditRoute::Subreddit {
            subreddit,
            sort,
            time,
        } = route
        {
            let url = self.subreddit_html_url(subreddit, *sort, *time, after);
            let body = self
                .fetch_text(
                    "reddit:listing",
                    &url,
                    true,
                    user_agent,
                    is_private,
                    allow_account_cookies_in_private,
                )
                .await?;
            if let Some(page) = parse_subreddit_html(&body, subreddit) {
                return Ok(page);
            }
            if let Ok(val) = serde_json::from_str::<Value>(&body) {
                return Ok(parse_submission_listing(&val));
            }
            let mut rec = AuthRecoveryState::missing_session("reddit.com", route.canonical_url());
            rec.detail = Some(
                "Reddit returned a login or verification page instead of subreddit posts. Import your reddit.com browser cookies to load this subreddit."
                    .to_string(),
            );
            return Err(RedditClientError::AuthRecovery(rec));
        }

        let url = self.route_json_url(route, after);
        let val = self
            .fetch_json(
                "reddit:listing",
                &url,
                user_agent,
                is_private,
                allow_account_cookies_in_private,
            )
            .await?;
        Ok(parse_submission_listing(&val))
    }

    pub async fn fetch_thread(
        &self,
        route: &RedditRoute,
        user_agent: &str,
        is_private: bool,
        allow_account_cookies_in_private: bool,
    ) -> Result<RedditCommentTree, RedditClientError> {
        let url = self.route_json_url(route, None);
        let val = self
            .fetch_json(
                "reddit:thread",
                &url,
                user_agent,
                is_private,
                allow_account_cookies_in_private,
            )
            .await?;
        RedditCommentTree::from_thread_json(&val).ok_or_else(|| {
            RedditClientError::Parse("Unexpected Reddit thread JSON shape".to_string())
        })
    }

    pub async fn fetch_more_children(
        &self,
        link_fullname: &str,
        children_ids: &[String],
        base_depth: u16,
        user_agent: &str,
        is_private: bool,
        allow_account_cookies_in_private: bool,
    ) -> Result<Vec<RedditCommentNode>, RedditClientError> {
        if children_ids.is_empty() {
            return Ok(Vec::new());
        }
        let batch = children_ids
            .iter()
            .take(50)
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        let enc_link: String =
            url::form_urlencoded::byte_serialize(link_fullname.as_bytes()).collect();
        let enc_batch: String = url::form_urlencoded::byte_serialize(batch.as_bytes()).collect();
        let url = format!(
            "{}/api/morechildren.json?api_type=json&raw_json=1&link_id={enc_link}&children={enc_batch}",
            self.base_url
        );
        let val = self
            .fetch_json(
                "reddit:morechildren",
                &url,
                user_agent,
                is_private,
                allow_account_cookies_in_private,
            )
            .await?;
        Ok(parse_morechildren_things(&val, base_depth))
    }

    pub async fn fetch_media_bytes(
        &self,
        url: &str,
        user_agent: &str,
    ) -> Result<Vec<u8>, String> {
        self.check_sandbox_allowed(url)?;
        let _permit = self
            .limiter
            .acquire_media_permit("reddit:media", RequestPriority::Background)
            .await;
        let specs = reddit_cookie_domain_specs();
        // Reuse the imported `reddit.com` browser User-Agent on Reddit CDN/media hosts
        // (`i.redd.it`, `preview.redd.it`, `*.redditmedia.com`, etc.) as well as direct URLs,
        // so media fetches do not fall back to the bare default desktop-reader UA.
        let resolved_ua = self.cookies.read(|store| {
            let direct = store.user_agent_for_url_in_context(url, user_agent, false, &specs);
            if direct != user_agent {
                direct
            } else {
                store.user_agent_for_url_in_context(
                    DEFAULT_REDDIT_BASE_URL,
                    user_agent,
                    false,
                    &specs,
                )
            }
        });
        let mut headers = HeaderMap::new();
        if let Ok(ua_val) = HeaderValue::from_str(&resolved_ua) {
            headers.insert(USER_AGENT, ua_val);
        }
        // Request formats decoded by `image` (`webp`, `png`, `jpeg`, `gif`) without advertising
        // `image/avif` so Reddit/external CDNs do not serve unsupported AVIF payloads.
        headers.insert(
            ACCEPT,
            HeaderValue::from_static(scry_runtime::http::IMAGE_ACCEPT_HEADER),
        );
        headers.insert(REFERER, HeaderValue::from_static("https://www.reddit.com/"));
        let started = std::time::Instant::now();
        scry_runtime::http::log_http_request("reddit", "GET", url, "media");
        let resp = self
            .http
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| {
                let msg = format!("Media fetch failed for {url}: {e}");
                scry_runtime::http::log_http_error("reddit", "GET", url, &msg);
                msg
            })?;
        let status_u16 = resp.status().as_u16();
        if !resp.status().is_success() {
            scry_runtime::http::log_http_response(
                "reddit",
                "GET",
                url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(format!("Media HTTP {} for {url}", resp.status()));
        }
        let is_html = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"));
        if is_html {
            scry_runtime::http::log_http_response(
                "reddit",
                "GET",
                url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(format!("Media response was HTML for {url}"));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Media read failed for {url}: {e}"))?;
        scry_runtime::http::log_http_response(
            "reddit",
            "GET",
            url,
            status_u16,
            started.elapsed().as_millis(),
            bytes.len(),
        );
        let trimmed = bytes.iter().copied().find(|b| !b.is_ascii_whitespace());
        if trimmed == Some(b'<') {
            return Err(format!("Media payload looks like HTML/XML for {url}"));
        }
        Ok(bytes.to_vec())
    }
}
