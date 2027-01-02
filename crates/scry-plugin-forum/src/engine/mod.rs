//! Pluggable [`ForumEngine`] adapter boundary and rate-limited HTTP client ([`ForumClient`]).

pub mod xenforo2;

use std::sync::Arc;
use std::time::Duration;

use scry_plugin_sdk::http::{
    OriginHttpAccept, OriginHttpError, OriginHttpRequest, OriginHttpSession, PublicFetchOptions,
    fetch_public_url_bytes_with_redirects, log_http_error, log_http_request, log_http_response,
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

    /// Fetches and magic-byte-verifies remote media bytes for `MediaLightbox` / `SavedMedia` export.
    ///
    /// - When `url` targets a same-origin registered `ForumSite` cookie domain, fetches through
    ///   [`OriginHttpSession::get`] so `SharedCookieStore` session / `cf_clearance` / Bunny Shield
    ///   cookies are sent (honoring `is_private`, `SandboxRedirectGuard`, and capped body reads).
    /// - When `url` targets a third-party embedded `[img]` host, fetches via cookieless
    ///   [`fetch_public_url_bytes_with_redirects`] with zero cookie leakage and DNS-pinned SSRF
    ///   protection.
    pub async fn fetch_media_bytes(&self, url: &str, is_private: bool) -> Result<Vec<u8>, String> {
        let parsed = Url::parse(url).map_err(|e| format!("Invalid media URL '{url}': {e}"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(format!(
                "Unsupported media URL scheme '{}' for '{url}'",
                parsed.scheme()
            ));
        }
        let host = parsed
            .host_str()
            .unwrap_or("forum.invalid")
            .to_ascii_lowercase();
        const MAX_FORUM_MEDIA_BYTES: usize = 64 * 1024 * 1024;

        let is_same_origin_site = self
            .cookies
            .domain_specs()
            .iter()
            .any(|spec| spec.matches_host(&host));

        let bytes = if is_same_origin_site {
            let req = OriginHttpRequest::new(url, &host, "forum_media", MAX_FORUM_MEDIA_BYTES)
                .accept(OriginHttpAccept::Custom("*/*"))
                .is_private(is_private)
                .priority(RequestPriority::Interactive);
            let resp = self
                .session
                .get(req)
                .await
                .map_err(|e| format!("Failed to fetch forum media {url}: {e}"))?;
            resp.bytes
        } else {
            self.session
                .rate_limiter()
                .acquire(&host, RequestPriority::Interactive)
                .await;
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
            resp.bytes
        };

        scry_plugin_sdk::verified_io::verify_media_payload(&bytes, None)
            .map_err(|e| format!("Invalid forum media payload for {url}: {e}"))?;
        Ok(bytes)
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

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::CookieDomainSpec;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const VALID_1X1_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[tokio::test]
    async fn fetch_media_bytes_sends_cookies_same_origin_and_zero_cookies_cross_origin() {
        let same_origin_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind origin");
        let same_origin_port = same_origin_listener.local_addr().expect("addr").port();

        let third_party_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind third party");
        let third_party_port = third_party_listener.local_addr().expect("addr").port();

        let origin_srv = tokio::spawn(async move {
            let (mut sock, _) = same_origin_listener.accept().await.expect("accept origin");
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let has_cookie = req
                .lines()
                .any(|l| l.to_ascii_lowercase().starts_with("cookie:") && l.contains("xf_session=forum_secret"));
            if has_cookie {
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    VALID_1X1_PNG.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(VALID_1X1_PNG).await;
            } else {
                let _ = sock
                    .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            }
            req
        });

        let third_party_srv = tokio::spawn(async move {
            let (mut sock, _) = third_party_listener
                .accept()
                .await
                .expect("accept third party");
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                VALID_1X1_PNG.len()
            );
            let _ = sock.write_all(hdr.as_bytes()).await;
            let _ = sock.write_all(VALID_1X1_PNG).await;
            req
        });

        let specs = vec![CookieDomainSpec::new("127.0.0.1")];
        let cookies = SharedCookieStore::in_memory_with_specs("127.0.0.1", &specs);
        let (imported, _) =
            cookies.import_from_str("xf_session=forum_secret", Some("127.0.0.1"), "", false);
        assert_eq!(imported, 1);

        let limiter = Arc::new(EndpointRateLimiter::new(Default::default()));
        let client = ForumClient::new(limiter, cookies, true);

        // 1. Same-origin attachment fetch must send SharedCookieStore cookies and succeed.
        let same_origin_url = format!("http://127.0.0.1:{same_origin_port}/attachments/123.jpg");
        let origin_bytes = client
            .fetch_media_bytes(&same_origin_url, false)
            .await
            .expect("same-origin attachment fetch must succeed with cookies");
        assert_eq!(origin_bytes, VALID_1X1_PNG);
        let origin_req = origin_srv.await.expect("origin server join");
        assert!(
            origin_req.contains("xf_session=forum_secret"),
            "same-origin attachment request must include xf_session cookie, got:\n{origin_req}"
        );

        // 2. Different-origin host (localhost != 127.0.0.1 cookie domain) must receive ZERO cookies.
        let third_party_url = format!("http://localhost:{third_party_port}/embed.png");
        let tp_bytes = client
            .fetch_media_bytes(&third_party_url, false)
            .await
            .expect("third-party embed fetch must succeed");
        assert_eq!(tp_bytes, VALID_1X1_PNG);
        let tp_req = third_party_srv.await.expect("third-party server join");
        assert!(
            !tp_req
                .lines()
                .any(|l| l.to_ascii_lowercase().starts_with("cookie:")),
            "third-party media fetch must send ZERO cookies, got:\n{tp_req}"
        );
    }
}
