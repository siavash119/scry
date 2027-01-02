//! Pluggable [`ForumEngine`] adapter boundary and rate-limited HTTP client ([`ForumClient`]).

pub mod xenforo2;

use std::sync::Arc;
use std::time::Duration;

use scry_plugin_sdk::http::{
    OriginHttpError, OriginHttpSession, PublicFetchOptions, fetch_public_url_bytes_with_redirects,
    log_http_error, log_http_request, log_http_response,
};
use scry_plugin_sdk::rate_limiter::{EndpointRateLimiter, RequestPriority};
use scry_plugin_sdk::SharedCookieStore;
use url::Url;

use crate::model::forum::{
    ForumListingPage, ForumMemberProfile, ForumSiteIndexPage, ForumThreadPage,
};
use crate::model::site::{ForumEngineKind, ForumSite};

/// Maximum HTML response size accepted from a forum page (8 MiB).
pub const MAX_FORUM_HTML_BYTES: usize = 8 * 1024 * 1024;

/// Typed fetch error distinguishing CDN/auth `401`/`403` challenges from network/parse failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForumFetchError {
    AuthOrChallengeRequired {
        status: u16,
        site_id: String,
        url: String,
        detail: String,
    },
    NotFound(String),
    Network(String),
    Parse(String),
}

impl std::fmt::Display for ForumFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AuthOrChallengeRequired {
                status,
                site_id,
                detail,
                ..
            } => write!(
                f,
                "HTTP {status} from {site_id} ({detail}) — import browser cookies to continue"
            ),
            Self::NotFound(m) => write!(f, "Not found: {m}"),
            Self::Network(m) => write!(f, "Network error: {m}"),
            Self::Parse(m) => write!(f, "Parse error: {m}"),
        }
    }
}

/// Pluggable protocol/HTML parser adapter boundary for distinct forum software engines.
pub trait ForumEngine: Send + Sync {
    fn kind(&self) -> ForumEngineKind;
    fn detect(&self, html: &str) -> Option<(Option<String>, Option<String>)>;
    fn parse_site_index(&self, site: &ForumSite, html: &str, now: u64) -> ForumSiteIndexPage;
    fn parse_listing_page(
        &self,
        site: &ForumSite,
        html: &str,
        subforum_id: Option<u64>,
        fallback_title: &str,
        page: u32,
        now: u64,
    ) -> ForumListingPage;
    fn parse_thread_page(
        &self,
        site: &ForumSite,
        html: &str,
        thread_id: u64,
        slug: &str,
        page: u32,
        now: u64,
    ) -> ForumThreadPage;
    fn parse_member_page(
        &self,
        site: &ForumSite,
        html: &str,
        member_id: u64,
        slug: &str,
        now: u64,
    ) -> ForumMemberProfile;
}

static XENFORO2_ENGINE: xenforo2::XenForo2Engine = xenforo2::XenForo2Engine;

pub fn engine_for(kind: ForumEngineKind) -> &'static dyn ForumEngine {
    match kind {
        ForumEngineKind::XenForo2 => &XENFORO2_ENGINE,
    }
}

/// Result of probing an unregistered `forum:<url>` target.
#[derive(Debug, Clone)]
pub struct ProbedForumSite {
    pub site: ForumSite,
    pub final_url: String,
    pub html: String,
}

/// Rate-limited, cookie-aware HTTP client shared by all [`ForumEngine`] implementations.
#[derive(Clone)]
pub struct ForumClient {
    session: OriginHttpSession,
    cookies: SharedCookieStore,
}

impl ForumClient {
    pub fn new(
        rate_limiter: Arc<EndpointRateLimiter>,
        cookies: SharedCookieStore,
        is_sandboxed: bool,
    ) -> Self {
        let session = OriginHttpSession::new(
            "forum",
            Some(Duration::from_secs(20)),
            rate_limiter,
            Some(cookies.clone()),
            is_sandboxed,
        );
        Self { session, cookies }
    }

    pub fn cookies(&self) -> &SharedCookieStore {
        &self.cookies
    }

    pub fn set_proxy_policy(&self, policy: &scry_core::ProxyPolicy) -> Result<(), String> {
        self.session.set_proxy_policy(policy)
    }

    pub fn proxy_policy(&self) -> scry_core::ProxyPolicy {
        self.session.proxy_policy()
    }

    /// Fetches a forum HTML page through [`OriginHttpSession`] with rate limiting,
    /// per-request imported `User-Agent`, `PrivateTab`-aware cookies, capped body reads,
    /// and `401`/`403` / CDN challenge detection.
    pub async fn fetch_html(
        &self,
        site_id: &str,
        url: &str,
        is_private: bool,
        priority: RequestPriority,
    ) -> Result<(String, String), ForumFetchError> {
        let parsed_url = Url::parse(url)
            .map_err(|e| ForumFetchError::Network(format!("Invalid URL '{url}': {e}")))?;
        let host = parsed_url
            .host_str()
            .unwrap_or("forum.invalid")
            .to_ascii_lowercase();

        let resp = match self
            .session
            .fetch_html(
                url,
                &host,
                site_id,
                is_private,
                priority,
                MAX_FORUM_HTML_BYTES,
            )
            .await
        {
            Ok(r) => r,
            Err(OriginHttpError::AuthOrChallenge {
                status,
                final_url,
                detail,
                ..
            }) => {
                return Err(ForumFetchError::AuthOrChallengeRequired {
                    status,
                    site_id: site_id.to_string(),
                    url: final_url,
                    detail,
                });
            }
            Err(OriginHttpError::NotFound { message, .. }) => {
                return Err(ForumFetchError::NotFound(message));
            }
            Err(other) => return Err(ForumFetchError::Network(other.to_string())),
        };

        let final_url = resp.final_url.clone();
        let html = resp.text_lossy();

        // Detect HTTP 200 CDN challenge interstitials (never solve/bypass; surface AuthRecoveryBanner).
        if is_cdn_challenge_interstitial(&html) {
            return Err(ForumFetchError::AuthOrChallengeRequired {
                status: 403,
                site_id: site_id.to_string(),
                url: final_url,
                detail: "CDN challenge interstitial".to_string(),
            });
        }

        Ok((final_url, html))
    }

    /// Fetches and magic-byte-verifies remote media bytes for `MediaLightbox` / `SavedMedia` export,
    /// using bounded per-hop SSRF-safe public fetches with `EndpointRateLimiter`.
    pub async fn fetch_media_bytes(&self, url: &str, is_private: bool) -> Result<Vec<u8>, String> {
        let parsed = Url::parse(url).map_err(|e| format!("Invalid media URL '{url}': {e}"))?;
        let host = parsed
            .host_str()
            .unwrap_or("forum.invalid")
            .to_ascii_lowercase();
        self.session
            .rate_limiter()
            .acquire(&host, RequestPriority::Interactive)
            .await;
        const MAX_FORUM_MEDIA_BYTES: usize = 64 * 1024 * 1024;
        let ua = self.cookies.effective_user_agent_for_url(url, is_private);
        let proxy = self.proxy_policy();
        let opts = PublicFetchOptions {
            max_hops: 5,
            max_bytes: MAX_FORUM_MEDIA_BYTES,
            timeout: Duration::from_secs(20),
            label: "forum_media",
            proxy: &proxy,
            user_agent: Some(&ua),
            extra_headers: vec![(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static("*/*"),
            )],
            is_sandboxed: self.session.is_sandboxed(),
        };
        let started = std::time::Instant::now();
        log_http_request("forum", "GET", url, "forum_media");
        let resp = fetch_public_url_bytes_with_redirects(url, &opts)
            .await
            .map_err(|e| {
                log_http_error("forum", "GET", url, &e);
                format!("Failed to fetch forum media {url}: {e}")
            })?;
        log_http_response(
            "forum",
            "GET",
            &resp.final_url,
            resp.status,
            started.elapsed().as_millis(),
            resp.bytes.len(),
        );
        if !(200..300).contains(&resp.status) {
            return Err(format!(
                "Failed to fetch forum media {url}: HTTP {}",
                resp.status
            ));
        }
        scry_plugin_sdk::verified_io::verify_media_payload(&resp.bytes, None)
            .map_err(|e| format!("Invalid forum media payload for {url}: {e}"))?;
        Ok(resp.bytes)
    }

    pub async fn fetch_site_index(
        &self,
        site: &ForumSite,
        is_private: bool,
    ) -> Result<ForumSiteIndexPage, ForumFetchError> {
        let url = site.site_index_url();
        let (_final_url, html) = self
            .fetch_html(&site.site_id, &url, is_private, RequestPriority::Interactive)
            .await?;
        let now = now_unix();
        Ok(engine_for(site.engine).parse_site_index(site, &html, now))
    }

    pub async fn fetch_subforum(
        &self,
        site: &ForumSite,
        subforum_id: Option<u64>,
        slug: &str,
        page: u32,
        is_private: bool,
    ) -> Result<ForumListingPage, ForumFetchError> {
        let url = site.subforum_url(slug, subforum_id, page);
        let (_final_url, html) = self
            .fetch_html(&site.site_id, &url, is_private, RequestPriority::Interactive)
            .await?;
        let now = now_unix();
        Ok(engine_for(site.engine).parse_listing_page(site, &html, subforum_id, slug, page, now))
    }

    pub async fn fetch_whats_new(
        &self,
        site: &ForumSite,
        page: u32,
        is_private: bool,
    ) -> Result<ForumListingPage, ForumFetchError> {
        let url = site.whats_new_url(page);
        let (_final_url, html) = self
            .fetch_html(&site.site_id, &url, is_private, RequestPriority::Interactive)
            .await?;
        let now = now_unix();
        Ok(engine_for(site.engine).parse_listing_page(site, &html, None, "What's New", page, now))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn fetch_thread_page(
        &self,
        site: &ForumSite,
        thread_id: u64,
        slug: &str,
        page: u32,
        is_private: bool,
        priority: RequestPriority,
    ) -> Result<ForumThreadPage, ForumFetchError> {
        let url = site.thread_url(slug, thread_id, page, None);
        let (_final_url, html) = self
            .fetch_html(&site.site_id, &url, is_private, priority)
            .await?;
        let now = now_unix();
        Ok(engine_for(site.engine).parse_thread_page(site, &html, thread_id, slug, page, now))
    }

    pub async fn fetch_member(
        &self,
        site: &ForumSite,
        member_id: u64,
        slug: &str,
        is_private: bool,
    ) -> Result<ForumMemberProfile, ForumFetchError> {
        let url = site.member_url(slug, member_id);
        let (_final_url, html) = self
            .fetch_html(&site.site_id, &url, is_private, RequestPriority::Interactive)
            .await?;
        let now = now_unix();
        Ok(engine_for(site.engine).parse_member_page(site, &html, member_id, slug, now))
    }

    /// Probes an unregistered `forum:<url>` target to auto-detect XenForo 2.x.
    pub async fn probe_unregistered_url(
        &self,
        raw_url: &str,
        is_private: bool,
    ) -> Result<ProbedForumSite, ForumFetchError> {
        let (final_url, html) = self
            .fetch_html("probe", raw_url, is_private, RequestPriority::Interactive)
            .await?;
        let engine = engine_for(ForumEngineKind::XenForo2);
        let Some((title, cookie_prefix)) = engine.detect(&html) else {
            return Err(ForumFetchError::Parse(format!(
                "URL '{final_url}' does not appear to be a supported XenForo 2.x forum"
            )));
        };
        let site = crate::model::route::ForumRoute::derive_probed_site(
            &final_url,
            title.as_deref(),
            cookie_prefix.as_deref(),
        )
        .ok_or_else(|| ForumFetchError::Parse(format!("Could not derive site from '{final_url}'")))?;
        Ok(ProbedForumSite {
            site,
            final_url,
            html,
        })
    }
}

fn is_cdn_challenge_interstitial(html: &str) -> bool {
    let head_len = html.len().min(4096);
    let mut end = head_len;
    while end > 0 && !html.is_char_boundary(end) {
        end -= 1;
    }
    let prefix = &html[..end];
    prefix.contains("shield-challenge.js")
        || prefix.contains("data-pow=")
        || prefix.contains("cf-browser-verification")
        || prefix.contains("challenges.cloudflare.com")
        || (prefix.contains("<title>Just a moment...</title>") && !prefix.contains("id=\"XF\""))
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
