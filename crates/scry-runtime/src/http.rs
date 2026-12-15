//! Shared HTTP challenge detection, [`AuthRecoveryState`] classification, loopback & sandboxed
//! redirect guards, rate-limit backoff wiring, and structured HTTP tracing helpers for web plugins
//! (`ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use scry_core::AuthRecoveryState;

use crate::rate_limiter::EndpointRateLimiter;

/// Shared `Accept` header for image/media fetches across web plugins (`webp`, `png`, `jpeg`, `gif`
/// without advertising `image/avif`, which `image` is built without).
pub const IMAGE_ACCEPT_HEADER: &str =
    "image/webp,image/png,image/jpeg,image/gif,image/*;q=0.8,*/*;q=0.5";

/// Returns `true` when `raw_url` uses `http://` or `https://` and targets a local loopback host
/// (`localhost`, `127.0.0.0/8`, or `[::1]`) without userinfo (`@`).
pub fn is_loopback_url(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else {
        let Some((scheme, after)) = trimmed.split_once("://") else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return false;
        }
        after
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }

    if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((ipv6_str, port_part)) = after_bracket.split_once(']') else {
            return false;
        };
        if !port_part.is_empty() {
            let Some(port_digits) = port_part.strip_prefix(':') else {
                return false;
            };
            if port_digits.parse::<u16>().is_err() {
                return false;
            }
        }
        return ipv6_str
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| ip.is_loopback());
    }

    let host = match authority.split_once(':') {
        Some((h, port_digits)) => {
            if port_digits.parse::<u16>().is_err() {
                return false;
            }
            h
        }
        None => authority,
    };

    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<Ipv4Addr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Outcome returned by [`SandboxRedirectGuard::check_redirect`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxRedirectDecision {
    Follow,
    Block(&'static str),
}

/// Thread-safe, live-updatable redirect policy guard shared between an HTTP client and its
/// redirect closure so toggling `sandboxed` immediately takes effect without rebuilding the client.
#[derive(Debug, Clone)]
pub struct SandboxRedirectGuard {
    sandboxed: Arc<AtomicBool>,
    max_hops: usize,
}

impl SandboxRedirectGuard {
    pub fn new(sandboxed: bool, max_hops: usize) -> Self {
        Self {
            sandboxed: Arc::new(AtomicBool::new(sandboxed)),
            max_hops,
        }
    }

    pub fn is_sandboxed(&self) -> bool {
        self.sandboxed.load(Ordering::Acquire)
    }

    pub fn set_sandboxed(&self, sandboxed: bool) {
        self.sandboxed.store(sandboxed, Ordering::Release);
    }

    pub fn check_redirect(&self, previous_hops: usize, next_url: &str) -> SandboxRedirectDecision {
        if previous_hops >= self.max_hops {
            SandboxRedirectDecision::Block("too many redirects")
        } else if self.is_sandboxed() && !is_loopback_url(next_url) {
            SandboxRedirectDecision::Block("redirect blocked outside loopback in sandboxed mode")
        } else {
            SandboxRedirectDecision::Follow
        }
    }
}

/// Returns `true` when an HTML/text response body contains Cloudflare Turnstile or interstitial
/// anti-bot challenge markers.
pub fn is_cloudflare_challenge_html(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("just a moment...")
        || lower.contains("cf-browser-verification")
        || lower.contains("challenge-platform")
        || lower.contains("cf_chl_opt")
        || lower.contains("attention required! | cloudflare")
        || lower.contains("challenges.cloudflare.com")
        || lower.contains("enable javascript and cookies to continue")
}

/// Returns `true` when an HTTP response indicates a Cloudflare/anti-bot challenge via either the
/// `cf-mitigated: challenge` header or challenge HTML markers on a `403`/`429`/`503` response.
pub fn is_cloudflare_challenge_response(
    status: u16,
    cf_mitigated: Option<&str>,
    content_type: Option<&str>,
    body: &str,
) -> bool {
    if let Some(val) = cf_mitigated
        && val.eq_ignore_ascii_case("challenge")
    {
        return true;
    }
    if matches!(status, 403 | 429 | 503) {
        let is_html = content_type
            .is_none_or(|ct| ct.to_ascii_lowercase().contains("text/html"));
        if is_html && is_cloudflare_challenge_html(body) {
            return true;
        }
    }
    false
}

/// Maps an HTTP error/challenge status into a standardized [`AuthRecoveryState`] banner for
/// `AuthRecoveryBanner` rendering across `iced` and `egui`.
pub fn classify_auth_recovery(
    domain: &str,
    url: &str,
    status: u16,
    is_challenge: bool,
) -> Option<AuthRecoveryState> {
    if is_challenge {
        return Some(AuthRecoveryState::cloudflare_challenge(domain, url));
    }
    match status {
        401 | 403 => Some(AuthRecoveryState::missing_session(domain, url)),
        _ => None,
    }
}

/// Parses `Retry-After` / `x-ratelimit-reset` headers on `429`/`503` responses and records the
/// resulting backoff window in `limiter` for `endpoint`.
pub fn apply_rate_limit_backoff(
    limiter: &EndpointRateLimiter,
    endpoint: &str,
    status: u16,
    retry_after: Option<&str>,
    reset_secs: Option<&str>,
) -> Option<Duration> {
    if !matches!(status, 429 | 503) {
        return None;
    }
    Some(limiter.record_backoff(endpoint, retry_after.or(reset_secs)))
}

/// Strips userinfo (`user:pass@`) and query/fragment parameters from a URL before logging so
/// private feed tokens, captcha tickets, or credentials are never emitted to logs.
pub fn redact_url_for_log(url: &str) -> String {
    let without_frag = url.split('#').next().unwrap_or(url);
    let base = without_frag.split('?').next().unwrap_or(without_frag);
    if let Some((scheme, rest)) = base.split_once("://") {
        let authority_end = rest.find('/').unwrap_or(rest.len());
        let (authority, path) = rest.split_at(authority_end);
        if let Some((_, host_port)) = authority.rsplit_once('@') {
            return format!("{scheme}://{host_port}{path}");
        }
    }
    base.to_string()
}

/// Emits a structured info trace for an outbound plugin HTTP request.
pub fn log_http_request(plugin: &str, method: &str, url: &str, context: &str) {
    let safe_url = redact_url_for_log(url);
    tracing::info!(
        plugin = plugin,
        method = method,
        url = %safe_url,
        context = context,
        "HTTP REQ"
    );
}

/// Emits a structured info trace for a completed plugin HTTP response (warn for non-2xx/304).
pub fn log_http_response(
    plugin: &str,
    method: &str,
    url: &str,
    status: u16,
    elapsed_ms: u128,
    bytes: usize,
) {
    let safe_url = redact_url_for_log(url);
    if (200..300).contains(&status) || status == 304 {
        tracing::info!(
            plugin = plugin,
            method = method,
            url = %safe_url,
            status = status,
            elapsed_ms = elapsed_ms,
            bytes = bytes,
            "HTTP RES"
        );
    } else {
        tracing::warn!(
            plugin = plugin,
            method = method,
            url = %safe_url,
            status = status,
            elapsed_ms = elapsed_ms,
            bytes = bytes,
            "HTTP response error"
        );
    }
}

/// Returns `true` if `ip` is loopback, link-local, private, CGNAT, documentation, broadcast,
/// multicast, unspecified, or IPv4-mapped non-public.
pub fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                // CGNAT 100.64.0.0/10
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // Unique local fc00::/7
                || (v6.segments()[0] & 0xFE00) == 0xFC00
                // Link-local fe80::/10
                || (v6.segments()[0] & 0xFFC0) == 0xFE80
                // IPv4-mapped ::ffff:a.b.c.d
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| is_non_public_ip(IpAddr::V4(v4)))
        }
    }
}

/// Builds an `OriginScoped` HTTP client with the canonical shell `User-Agent`, request timeout,
/// and either a live-updatable [`SandboxRedirectGuard`] (`Some`) or strict `Policy::none()`
/// (`None`).
pub fn build_origin_http_client(
    timeout: Option<Duration>,
    redirect_guard: Option<SandboxRedirectGuard>,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent(scry_core::DEFAULT_SHELL_USER_AGENT)
        .http1_title_case_headers();
    if let Some(t) = timeout {
        builder = builder.timeout(t);
    }
    let policy = match redirect_guard {
        Some(guard) => reqwest::redirect::Policy::custom(move |attempt| {
            match guard.check_redirect(attempt.previous().len(), attempt.url().as_str()) {
                SandboxRedirectDecision::Follow => attempt.follow(),
                SandboxRedirectDecision::Block(reason) => attempt.error(reason),
            }
        }),
        None => reqwest::redirect::Policy::none(),
    };
    builder
        .redirect(policy)
        .build()
        .map_err(|e| format!("Failed to build origin HTTP client: {e}"))
}

/// Builds a `PublicCookieless` HTTP client with the canonical shell `User-Agent`, `Policy::none()`
/// (callers perform bounded per-hop redirect validation when redirects are permitted), timeout,
/// and DNS-pinned public-IP SSRF validation when `allow_loopback_http` is `false`.
pub async fn build_public_cookieless_client(
    url_str: &str,
    timeout: Duration,
    allow_loopback_http: bool,
    context_label: &str,
) -> Result<reqwest::Client, String> {
    let parsed = reqwest::Url::parse(url_str)
        .map_err(|e| format!("Invalid {context_label} URL '{url_str}': {e}"))?;
    let mut builder = reqwest::Client::builder()
        .user_agent(scry_core::DEFAULT_SHELL_USER_AGENT)
        .http1_title_case_headers()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout);

    if !allow_loopback_http {
        let raw_host = parsed
            .host_str()
            .ok_or_else(|| format!("{context_label} URL missing host"))?;
        let host = raw_host.trim_start_matches('[').trim_end_matches(']');
        let port = parsed.port_or_known_default().unwrap_or(443);
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
            .await
            .map_err(|e| format!("Failed to resolve {context_label} host '{host}': {e}"))?
            .collect();
        if addrs.is_empty() {
            return Err(format!("{context_label} host '{host}' resolved to no IPs"));
        }
        for sock in &addrs {
            if is_non_public_ip(sock.ip()) {
                return Err(format!(
                    "{context_label} host '{host}' resolved to blocked non-public IP {}",
                    sock.ip()
                ));
            }
        }
        builder = builder.resolve_to_addrs(host, &addrs);
    }

    builder
        .build()
        .map_err(|e| format!("Failed to build {context_label} HTTP client: {e}"))
}

/// Streams a [`reqwest::Response`] body into memory while enforcing a hard `max_bytes` cap so
/// malicious or oversized origins cannot exhaust RAM.
pub async fn read_response_bytes_capped(
    mut resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
) -> Result<Vec<u8>, String> {
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        return Err(format!("{label} too large ({len} bytes > {max_bytes} max)"));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Failed to read {label}: {e}"))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!("{label} exceeded {max_bytes} byte limit"));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Emits a structured error trace for a failed plugin HTTP request.
pub fn log_http_error(plugin: &str, method: &str, url: &str, err: &str) {
    let safe_url = redact_url_for_log(url);
    tracing::error!(
        plugin = plugin,
        method = method,
        url = %safe_url,
        error = err,
        "HTTP request error"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cloudflare_challenge_and_auth_recovery_classification() {
        assert!(is_cloudflare_challenge_response(
            403,
            Some("challenge"),
            Some("text/html"),
            "ok"
        ));
        assert!(is_cloudflare_challenge_response(
            503,
            None,
            Some("text/html; charset=utf-8"),
            "<html><title>Just a moment...</title></html>"
        ));
        assert!(!is_cloudflare_challenge_response(
            403,
            None,
            Some("application/json"),
            "{\"error\": 403}"
        ));

        let ch = classify_auth_recovery("reddit.com", "https://www.reddit.com/r/rust", 403, true)
            .expect("challenge");
        assert_eq!(ch.domain, "reddit.com");

        let unauth = classify_auth_recovery("reddit.com", "https://www.reddit.com/r/priv", 401, false)
            .expect("401");
        assert_eq!(unauth.domain, "reddit.com");

        assert!(classify_auth_recovery("reddit.com", "https://www.reddit.com/r/rust", 404, false).is_none());
    }

    #[test]
    fn test_apply_rate_limit_backoff_records_retry_after() {
        let limiter = EndpointRateLimiter::new(crate::rate_limiter::EndpointRateLimitConfig::default());
        let applied = apply_rate_limit_backoff(&limiter, "reddit:listing", 429, Some("12"), None);
        assert_eq!(applied, Some(Duration::from_secs(12)));
        assert!(
            apply_rate_limit_backoff(&limiter, "reddit:listing", 200, Some("12"), None).is_none()
        );
    }

    #[test]
    fn test_is_loopback_url_accepts_loopback_and_rejects_spoofs() {
        assert!(is_loopback_url("http://127.0.0.1/feed.xml"));
        assert!(is_loopback_url("https://127.0.0.1:8443/path?x=1"));
        assert!(is_loopback_url("http://127.42.0.9:8080/"));
        assert!(is_loopback_url("HTTP://LOCALHOST:3000/test"));
        assert!(is_loopback_url("http://[::1]:8080/api"));
        assert!(is_loopback_url("https://[::1]/"));

        assert!(!is_loopback_url("https://127.0.0.1.evil.com/"));
        assert!(!is_loopback_url("https://localhost.evil.com/"));
        assert!(!is_loopback_url("http://user@127.0.0.1/"));
        assert!(!is_loopback_url("file:///etc/passwd"));
        assert!(!is_loopback_url("http://[::2]:8080/"));
        assert!(!is_loopback_url("http://[::ffff:127.0.0.1]/"));
        assert!(!is_loopback_url("https://example.com/"));
        assert!(!is_loopback_url("http://127.0.0.1:notaport/"));
    }

    #[test]
    fn test_sandbox_redirect_guard_updates_live_and_enforces_hops() {
        let guard = SandboxRedirectGuard::new(false, 5);
        let cloned = guard.clone();

        assert_eq!(
            cloned.check_redirect(0, "https://example.com/next"),
            SandboxRedirectDecision::Follow
        );

        // Live toggle via original guard immediately affects cloned closure handle.
        guard.set_sandboxed(true);
        assert!(cloned.is_sandboxed());
        assert_eq!(
            cloned.check_redirect(0, "http://127.0.0.1:9999/ok"),
            SandboxRedirectDecision::Follow
        );
        assert!(matches!(
            cloned.check_redirect(0, "https://example.com/escape"),
            SandboxRedirectDecision::Block(msg) if msg.contains("loopback")
        ));
        assert!(matches!(
            cloned.check_redirect(5, "http://127.0.0.1:9999/loop"),
            SandboxRedirectDecision::Block(msg) if msg.contains("too many redirects")
        ));
    }

    #[test]
    fn test_is_non_public_ip_blocks_private_loopback_cgnat_and_allows_public() {
        assert!(is_non_public_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(is_non_public_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(is_non_public_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1))));
        assert!(is_non_public_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
        assert!(is_non_public_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(!is_non_public_ip(IpAddr::V4(Ipv4Addr::new(94, 130, 39, 251))));
        assert!(!is_non_public_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
    }

    #[tokio::test]
    async fn test_checked_http_clients_send_default_ua_and_reject_non_public_ip() {
        let blocked = build_public_cookieless_client(
            "http://127.0.0.1:8080/test",
            Duration::from_secs(2),
            false,
            "test",
        )
        .await;
        assert!(
            blocked.is_err(),
            "PublicCookieless client must reject loopback when allow_loopback_http=false"
        );

        let origin = build_origin_http_client(
            Some(Duration::from_secs(5)),
            Some(SandboxRedirectGuard::new(true, 3)),
        )
        .expect("OriginScoped client must build cleanly");

        // Verify loopback request sends default User-Agent and enforces read_response_bytes_capped.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let captured_req = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let captured_clone = std::sync::Arc::clone(&captured_req);
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for _ in 0..2 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if let Ok(mut guard) = captured_clone.lock() {
                        *guard = String::from_utf8_lossy(&buf[..n]).into_owned();
                    }
                    let body = b"0123456789";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
            }
        });

        let url = format!("http://127.0.0.1:{}/ok", addr.port());
        let resp = origin.get(&url).send().await.expect("loopback GET");
        let bytes = read_response_bytes_capped(resp, 16, "test body")
            .await
            .expect("under-limit body");
        assert_eq!(bytes, b"0123456789");
        let raw_req = captured_req.lock().expect("lock").to_ascii_lowercase();
        assert!(
            raw_req.contains("user-agent: mozilla/5.0"),
            "checked HTTP client must send default browser User-Agent, got: {raw_req}"
        );

        let resp2 = origin.get(&url).send().await.expect("loopback GET 2");
        let over = read_response_bytes_capped(resp2, 4, "test body").await;
        assert!(
            over.is_err(),
            "read_response_bytes_capped must reject payloads exceeding max_bytes"
        );
    }
}
