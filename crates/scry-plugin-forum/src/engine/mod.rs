//! Pluggable [`ForumEngine`] adapter boundary and rate-limited HTTP client ([`ForumClient`]).

pub mod xenforo2;

use std::sync::Arc;
use std::time::Duration;

use scry_runtime::http::{
    SandboxRedirectGuard, build_origin_http_client, log_http_error, log_http_request,
    log_http_response, read_response_bytes_capped,
};
use scry_runtime::rate_limiter::{EndpointRateLimiter, RequestPriority};
use scry_runtime::SharedCookieStore;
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
    http: reqwest::Client,
    rate_limiter: Arc<EndpointRateLimiter>,
    cookies: SharedCookieStore,
    is_sandboxed: bool,
}

impl ForumClient {
    pub fn new(
        rate_limiter: Arc<EndpointRateLimiter>,
        cookies: SharedCookieStore,
        is_sandboxed: bool,
    ) -> Self {
        let http = build_origin_http_client(
            Some(Duration::from_secs(20)),
            Some(SandboxRedirectGuard::new(is_sandboxed, 5)),
        )
        .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            rate_limiter,
            cookies,
            is_sandboxed,
        }
    }

    pub fn cookies(&self) -> &SharedCookieStore {
        &self.cookies
    }

    /// Fetches a forum HTML page with rate limiting, optional `SharedCookieStore` injection,
    /// capped body read, and `401`/`403` / CDN challenge detection.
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

        self.rate_limiter.acquire(&host, priority).await;

        let effective_ua = self.cookies.effective_user_agent_for_url(url, is_private);
        let mut req = self
            .http
            .get(url)
            .header(reqwest::header::USER_AGENT, effective_ua)
            .header(
                reqwest::header::ACCEPT,
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
            )
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
            .header("Upgrade-Insecure-Requests", "1")
            .header("Sec-Fetch-Dest", "document")
            .header("Sec-Fetch-Mode", "navigate")
            .header("Sec-Fetch-Site", "none");

        if let Some(cookie_hdr) = self.cookies.cookie_header_for_url(url, is_private, true) {
            req = req.header(reqwest::header::COOKIE, cookie_hdr);
        }

        let started = std::time::Instant::now();
        log_http_request("forum", "GET", url, site_id);
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                log_http_error("forum", "GET", url, &e.to_string());
                return Err(ForumFetchError::Network(format!("{e}")));
            }
        };

        let status = resp.status();
        let final_url = resp.url().to_string();
        let set_cookies: Vec<String> = resp
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_string))
            .collect();
        if !set_cookies.is_empty() {
            let mutated = self.cookies.ingest_set_cookie_headers_for_url(
                &final_url,
                &set_cookies,
                status.is_success(),
                is_private,
            );
            if mutated && !is_private {
                self.cookies.save_nonblocking(self.is_sandboxed);
            }
        }
        let cf_mitigated = resp
            .headers()
            .get("cf-mitigated")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let bunny_challenge = resp
            .headers()
            .get("cdn-challenge")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let server_hdr = resp
            .headers()
            .get(reqwest::header::SERVER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        log_http_response(
            "forum",
            "GET",
            url,
            status.as_u16(),
            started.elapsed().as_millis(),
            0,
        );

        if status.as_u16() == 401 || status.as_u16() == 403 {
            let detail = if cf_mitigated.is_some() {
                "Cloudflare challenge".to_string()
            } else if bunny_challenge.is_some() || server_hdr.contains("BunnyCDN") {
                "Bunny Shield challenge".to_string()
            } else if status.as_u16() == 401 {
                "Authentication required".to_string()
            } else {
                "Access forbidden / CDN WAF gate".to_string()
            };
            return Err(ForumFetchError::AuthOrChallengeRequired {
                status: status.as_u16(),
                site_id: site_id.to_string(),
                url: final_url,
                detail,
            });
        }
        if status.as_u16() == 404 {
            return Err(ForumFetchError::NotFound(format!("HTTP 404 for {url}")));
        }
        if !status.is_success() {
            return Err(ForumFetchError::Network(format!(
                "HTTP {} for {url}",
                status.as_u16()
            )));
        }

        let bytes = read_response_bytes_capped(resp, MAX_FORUM_HTML_BYTES, url)
            .await
            .map_err(ForumFetchError::Network)?;
        let html = String::from_utf8_lossy(&bytes).into_owned();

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
