//! Public Reddit `.json?raw_json=1` + `/api/morechildren.json` HTTP client with optional
//! [`SharedCookieStore`] session cookies, [`EndpointRateLimiter`] pacing, and shared
//! [`scry_plugin_sdk::http`] challenge / backoff / tracing handling.

use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, REFERER, USER_AGENT};
use scry_core::{AuthRecoveryState, CookieDomainSpec};
use scry_plugin_sdk::cookies::SharedCookieStore;
use scry_plugin_sdk::http::{
    OriginHttpAccept, OriginHttpError, OriginHttpRequest, OriginHttpSession,
    classify_auth_recovery,
};
use scry_plugin_sdk::rate_limiter::{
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
    session: OriginHttpSession,
    base_url: String,
    cookies: SharedCookieStore,
    limiter: Arc<EndpointRateLimiter>,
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
        let session = OriginHttpSession::new(
            "reddit",
            Some(Duration::from_secs(20)),
            Arc::clone(&limiter),
            Some(cookies.clone()),
            scry_core::is_test_env(),
        );

        Self {
            session,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            cookies,
            limiter,
        }
    }

    pub fn set_proxy_policy(&self, policy: &scry_core::ProxyPolicy) -> Result<(), String> {
        self.session.set_proxy_policy(policy)
    }

    pub fn proxy_policy(&self) -> scry_core::ProxyPolicy {
        self.session.proxy_policy()
    }

    pub fn set_sandboxed(&self, sandboxed: bool) {
        self.session.set_sandboxed(sandboxed);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.session.is_sandboxed()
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
        if self.session.is_sandboxed() && !scry_plugin_sdk::is_loopback_url(url) {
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
        let specs = reddit_cookie_domain_specs();
        let resolved_ua = self.cookies.read(|store| {
            store.user_agent_for_url_in_context(url, user_agent, is_private, &specs)
        });
        let req = OriginHttpRequest::new(url, endpoint_bucket, endpoint_bucket, 16 * 1024 * 1024)
            .accept(if is_html_nav {
                OriginHttpAccept::Html
            } else {
                OriginHttpAccept::Json
            })
            .is_private(is_private)
            .allow_account_cookies_in_private(!is_private || allow_account_cookies_in_private)
            .user_agent_override(Some(&resolved_ua));

        match self.session.get(req).await {
            Ok(resp) => Ok(resp.text_lossy()),
            Err(OriginHttpError::AuthOrChallenge {
                status,
                final_url,
                is_challenge,
                ..
            }) => {
                if let Some(recovery) =
                    classify_auth_recovery("reddit.com", &final_url, status, is_challenge)
                {
                    Err(RedditClientError::AuthRecovery(recovery))
                } else {
                    Err(RedditClientError::Network(format!(
                        "Reddit returned HTTP {status} for {final_url}"
                    )))
                }
            }
            Err(OriginHttpError::RateLimited {
                status,
                retry_after_secs,
                ..
            }) => Err(RedditClientError::RateLimited {
                retry_after_secs,
                message: format!(
                    "Reddit rate-limited (HTTP {status}); backing off for {retry_after_secs}s."
                ),
            }),
            Err(other) => Err(RedditClientError::Network(other.to_string())),
        }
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
            HeaderValue::from_static(scry_plugin_sdk::http::IMAGE_ACCEPT_HEADER),
        );
        headers.insert(REFERER, HeaderValue::from_static("https://www.reddit.com/"));
        let started = std::time::Instant::now();
        scry_plugin_sdk::http::log_http_request("reddit", "GET", url, "media");
        let http = self.session.checked_client().inspect_err(|msg| {
            scry_plugin_sdk::http::log_http_error("reddit", "GET", url, msg);
        })?;
        let active_proxy_url = self.session.proxy_policy().url;
        let resp = http
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| {
                let redacted = scry_core::redact_proxy_error(&e.to_string(), &active_proxy_url);
                let msg = format!("Media fetch failed for {url}: {redacted}");
                scry_plugin_sdk::http::log_http_error("reddit", "GET", url, &msg);
                msg
            })?;
        let status_u16 = resp.status().as_u16();
        if !resp.status().is_success() {
            scry_plugin_sdk::http::log_http_response(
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
            scry_plugin_sdk::http::log_http_response(
                "reddit",
                "GET",
                url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(format!("Media response was HTML for {url}"));
        }
        const MAX_MEDIA_BYTES: usize = 64 * 1024 * 1024;
        let bytes = scry_plugin_sdk::http::read_response_bytes_capped(resp, MAX_MEDIA_BYTES, url)
            .await
            .map_err(|e| format!("Media read failed for {url}: {e}"))?;
        scry_plugin_sdk::http::log_http_response(
            "reddit",
            "GET",
            url,
            status_u16,
            started.elapsed().as_millis(),
            bytes.len(),
        );
        scry_plugin_sdk::verified_io::verify_media_payload(&bytes, None)
            .map_err(|e| format!("Media verification failed for {url}: {e}"))?;
        Ok(bytes)
    }

    /// Fetches `/r/<sub>/about.json?raw_json=1` and best-effort `/r/<sub>/about/rules.json?raw_json=1`
    /// paced through `EndpointRateLimiter`, respecting sandbox loopback rules and `PrivateTab`
    /// cookie scoping.
    pub async fn fetch_subreddit_info(
        &self,
        subreddit: &str,
        user_agent: &str,
        is_private: bool,
        allow_account_cookies_in_private: bool,
    ) -> Result<crate::model::RedditSubredditInfo, RedditClientError> {
        let sub = subreddit.trim();
        if !crate::model::is_fetchable_subreddit(sub) {
            return Err(RedditClientError::Parse(format!(
                "Invalid subreddit identifier for about.json: {sub}"
            )));
        }
        let base = self.base_url.trim_end_matches('/');
        let about_url = format!("{base}/r/{sub}/about.json?raw_json=1");
        let rules_url = format!("{base}/r/{sub}/about/rules.json?raw_json=1");

        let about_raw = self
            .fetch_text(
                "reddit:subreddit_about",
                &about_url,
                false,
                user_agent,
                is_private,
                allow_account_cookies_in_private,
            )
            .await?;

        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut info = crate::model::parse_subreddit_about_json(sub, &about_raw, now_unix)
            .map_err(RedditClientError::Parse)?;

        if let Ok(rules_raw) = self
            .fetch_text(
                "reddit:subreddit_rules",
                &rules_url,
                false,
                user_agent,
                is_private,
                allow_account_cookies_in_private,
            )
            .await
        {
            info.rules = crate::model::parse_subreddit_rules_json(&rules_raw);
        }

        Ok(info)
    }
}
