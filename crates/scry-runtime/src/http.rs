//! Shared HTTP challenge detection, [`AuthRecoveryState`] classification, loopback & sandboxed
//! redirect guards, rate-limit backoff wiring, and structured HTTP tracing helpers for web plugins
//! (`ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`).

use std::net::{Ipv4Addr, Ipv6Addr};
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
}
