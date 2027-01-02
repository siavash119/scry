//! Shared HTTP challenge detection, [`AuthRecoveryState`] classification, loopback & sandboxed
//! redirect guards, rate-limit backoff wiring, and structured HTTP tracing helpers for web plugins
//! (`ChanPlugin`, `XPlugin`, `RedditPlugin`, `RssPlugin`).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, RwLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use scry_core::{AuthRecoveryState, ProxyMode, ProxyPolicy, redact_proxy_error};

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

/// Returns `true` when `host` (with optional IPv6 brackets) is a loopback, link-local, private,
/// or local/internal hostname (`localhost`, `*.localhost`, `*.local`, `*.internal`) or a literal
/// non-public IP address.
pub fn is_non_public_host_literal(raw_host: &str) -> bool {
    let host = raw_host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if host.is_empty() {
        return true;
    }
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
    {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(is_non_public_ip)
}

/// Thread-safe, live-updatable redirect policy guard shared between an HTTP client and its
/// redirect closure so toggling `sandboxed` immediately takes effect without rebuilding the client.
#[derive(Debug, Clone)]
pub struct SandboxRedirectGuard {
    sandboxed: Arc<AtomicBool>,
    max_hops: usize,
    same_origin_only: bool,
}

impl SandboxRedirectGuard {
    pub fn new(sandboxed: bool, max_hops: usize) -> Self {
        Self {
            sandboxed: Arc::new(AtomicBool::new(sandboxed)),
            max_hops,
            same_origin_only: false,
        }
    }

    /// Creates a redirect guard that also blocks any cross-origin redirect (scheme/host/port
    /// mismatch against the initial request URL) so sensitive headers such as `x-csrf-token` can
    /// never leak to another origin.
    pub fn new_same_origin(sandboxed: bool, max_hops: usize) -> Self {
        Self {
            sandboxed: Arc::new(AtomicBool::new(sandboxed)),
            max_hops,
            same_origin_only: true,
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
            return SandboxRedirectDecision::Block("too many redirects");
        }
        if self.is_sandboxed() {
            if !is_loopback_url(next_url) {
                return SandboxRedirectDecision::Block(
                    "redirect blocked outside loopback in sandboxed mode",
                );
            }
            return SandboxRedirectDecision::Follow;
        }
        let Ok(parsed) = reqwest::Url::parse(next_url) else {
            return SandboxRedirectDecision::Block("invalid redirect URL");
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return SandboxRedirectDecision::Block("redirect to non-http/https scheme blocked");
        }
        let Some(host) = parsed.host_str() else {
            return SandboxRedirectDecision::Block("redirect URL missing host");
        };
        if is_non_public_host_literal(host) {
            return SandboxRedirectDecision::Block("redirect to non-public/local host blocked");
        }
        SandboxRedirectDecision::Follow
    }

    pub fn check_redirect_with_previous(
        &self,
        previous: &[reqwest::Url],
        next: &reqwest::Url,
    ) -> SandboxRedirectDecision {
        let base = self.check_redirect(previous.len(), next.as_str());
        if base != SandboxRedirectDecision::Follow {
            return base;
        }
        if self.same_origin_only
            && let Some(origin) = previous.first()
        {
            let same_scheme = origin.scheme().eq_ignore_ascii_case(next.scheme());
            let same_host = match (origin.host_str(), next.host_str()) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            };
            let same_port = origin.port_or_known_default() == next.port_or_known_default();
            if !(same_scheme && same_host && same_port) {
                return SandboxRedirectDecision::Block("cross-origin redirect blocked");
            }
        }
        SandboxRedirectDecision::Follow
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
    let normalized_reset: Option<String> = reset_secs.map(|raw| {
        let trimmed = raw.trim();
        if let Ok(val) = trimmed.parse::<u64>()
            && val > 1_000_000_000
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            return val.saturating_sub(now).max(1).to_string();
        }
        trimmed.to_string()
    });
    let header_val = retry_after.or(normalized_reset.as_deref());
    Some(limiter.record_backoff(endpoint, header_val))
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
                // "This network" 0.0.0.0/8 (RFC 1122 / RFC 6890)
                || v4.octets()[0] == 0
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

/// Default lightweight HTTPS probe target used by [`test_proxy_connectivity`].
pub const DEFAULT_PROXY_CONNECTIVITY_PROBE_URL: &str =
    "https://connectivitycheck.gstatic.com/generate_204";

fn apply_proxy_policy(
    builder: reqwest::ClientBuilder,
    proxy: &ProxyPolicy,
    is_sandboxed: bool,
) -> Result<reqwest::ClientBuilder, String> {
    match proxy.mode {
        ProxyMode::System => {
            if is_sandboxed {
                Ok(builder.no_proxy())
            } else {
                Ok(builder)
            }
        }
        ProxyMode::Direct => Ok(builder.no_proxy()),
        ProxyMode::Manual => {
            proxy.validate()?;
            let mut reqwest_proxy = reqwest::Proxy::all(proxy.url.trim()).map_err(|e| {
                format!(
                    "Invalid manual proxy '{}': {}",
                    proxy.redacted_display(),
                    redact_proxy_error(&e.to_string(), &proxy.url)
                )
            })?;
            let no_proxy_trimmed = proxy.no_proxy.trim();
            if !no_proxy_trimmed.is_empty() {
                reqwest_proxy =
                    reqwest_proxy.no_proxy(reqwest::NoProxy::from_string(no_proxy_trimmed));
            }
            // Clear inherited system proxies first so only the explicit Manual proxy applies
            // and requests fail closed if it is unreachable.
            Ok(builder.no_proxy().proxy(reqwest_proxy))
        }
    }
}

/// Builds an `OriginScoped` HTTP client with the canonical shell `User-Agent`, request timeout,
/// optional live-updatable [`SandboxRedirectGuard`] (`Some`) or strict `Policy::none()` (`None`),
/// and an explicit [`ProxyPolicy`].
pub fn build_origin_http_client_with_proxy(
    timeout: Option<Duration>,
    redirect_guard: Option<SandboxRedirectGuard>,
    proxy: &ProxyPolicy,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent(scry_core::DEFAULT_SHELL_USER_AGENT)
        .http1_title_case_headers();
    if let Some(t) = timeout {
        builder = builder.timeout(t);
    }
    let is_sandboxed = redirect_guard
        .as_ref()
        .is_some_and(SandboxRedirectGuard::is_sandboxed);
    builder = apply_proxy_policy(builder, proxy, is_sandboxed)?;
    let policy = match redirect_guard {
        Some(guard) => reqwest::redirect::Policy::custom(move |attempt| {
            match guard.check_redirect_with_previous(attempt.previous(), attempt.url()) {
                SandboxRedirectDecision::Follow => attempt.follow(),
                SandboxRedirectDecision::Block(reason) => attempt.error(reason),
            }
        }),
        None => reqwest::redirect::Policy::none(),
    };
    builder.redirect(policy).build().map_err(|e| {
        format!(
            "Failed to build origin HTTP client ({}): {}",
            proxy.redacted_display(),
            redact_proxy_error(&e.to_string(), &proxy.url)
        )
    })
}

/// Builds an `OriginScoped` HTTP client with the canonical shell `User-Agent`, request timeout,
/// and either a live-updatable [`SandboxRedirectGuard`] (`Some`) or strict `Policy::none()`
/// (`None`), using [`ProxyPolicy::system()`].
pub fn build_origin_http_client(
    timeout: Option<Duration>,
    redirect_guard: Option<SandboxRedirectGuard>,
) -> Result<reqwest::Client, String> {
    build_origin_http_client_with_proxy(timeout, redirect_guard, &ProxyPolicy::system())
}

/// Builds a `PublicCookieless` HTTP client with the canonical shell `User-Agent`, `Policy::none()`
/// (callers perform bounded per-hop redirect validation when redirects are permitted), timeout,
/// explicit [`ProxyPolicy`], and SSRF protection when `allow_loopback_http` is `false`.
///
/// In [`ProxyMode::Manual`], local DNS resolution/pinning is skipped so hostnames never leak via
/// local DNS, while `http`/`https` scheme checks and literal private/loopback IP host rejections
/// remain enforced.
pub async fn build_public_cookieless_client_with_proxy(
    url_str: &str,
    timeout: Duration,
    allow_loopback_http: bool,
    context_label: &str,
    proxy: &ProxyPolicy,
) -> Result<reqwest::Client, String> {
    let parsed = reqwest::Url::parse(url_str)
        .map_err(|e| format!("Invalid {context_label} URL '{}': {e}", redact_url_for_log(url_str)))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!(
            "Unsupported {context_label} URL scheme '{}' (expected http or https)",
            parsed.scheme()
        ));
    }
    let mut builder = reqwest::Client::builder()
        .user_agent(scry_core::DEFAULT_SHELL_USER_AGENT)
        .http1_title_case_headers()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout);
    builder = apply_proxy_policy(builder, proxy, allow_loopback_http)?;

    if !allow_loopback_http {
        let raw_host = parsed
            .host_str()
            .ok_or_else(|| format!("{context_label} URL missing host"))?;
        let host = raw_host.trim_start_matches('[').trim_end_matches(']');
        if is_non_public_host_literal(host) {
            return Err(format!(
                "{context_label} host '{host}' is blocked (non-public or local host)"
            ));
        }
        if proxy.mode != ProxyMode::Manual {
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
    }

    builder.build().map_err(|e| {
        format!(
            "Failed to build {context_label} HTTP client ({}): {}",
            proxy.redacted_display(),
            redact_proxy_error(&e.to_string(), &proxy.url)
        )
    })
}

/// Builds a `PublicCookieless` HTTP client using [`ProxyPolicy::system()`].
pub async fn build_public_cookieless_client(
    url_str: &str,
    timeout: Duration,
    allow_loopback_http: bool,
    context_label: &str,
) -> Result<reqwest::Client, String> {
    build_public_cookieless_client_with_proxy(
        url_str,
        timeout,
        allow_loopback_http,
        context_label,
        &ProxyPolicy::system(),
    )
    .await
}

/// Options for [`fetch_public_url_bytes_with_redirects`].
#[derive(Debug, Clone)]
pub struct PublicFetchOptions<'a> {
    pub max_hops: usize,
    pub max_bytes: usize,
    pub timeout: Duration,
    pub label: &'a str,
    pub proxy: &'a ProxyPolicy,
    pub user_agent: Option<&'a str>,
    pub extra_headers: Vec<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>,
    pub is_sandboxed: bool,
}

/// Bounded response returned by [`fetch_public_url_bytes_with_redirects`].
#[derive(Debug, Clone)]
pub struct PublicFetchResponse {
    pub status: u16,
    pub final_url: String,
    pub content_type: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub retry_after: Option<String>,
    pub bytes: Vec<u8>,
}

/// Performs a cookieless, SSRF-safe HTTP GET following up to `opts.max_hops` redirects, validating
/// `http://`/`https://` scheme and DNS-pinned public IP eligibility on the initial URL and **every**
/// redirect hop via [`build_public_cookieless_client_with_proxy`], and capping the final response
/// body with [`read_response_bytes_capped`].
pub async fn fetch_public_url_bytes_with_redirects(
    initial_url: &str,
    opts: &PublicFetchOptions<'_>,
) -> Result<PublicFetchResponse, String> {
    let mut current_url = initial_url.trim().to_string();
    let max_hops = opts.max_hops.min(10);

    for hop in 0..=max_hops {
        let parsed = reqwest::Url::parse(&current_url).map_err(|e| {
            format!(
                "Invalid {} URL '{}': {e}",
                opts.label,
                redact_url_for_log(&current_url)
            )
        })?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(format!(
                "Unsupported {} URL scheme '{}' (expected http or https)",
                opts.label,
                parsed.scheme()
            ));
        }
        if opts.is_sandboxed && !is_loopback_url(&current_url) {
            if hop > 0 {
                return Err(format!(
                    "redirect blocked outside loopback in sandboxed mode ({})",
                    redact_url_for_log(&current_url)
                ));
            }
            return Err(format!(
                "Outbound {} request to '{}' blocked in sandboxed mode",
                opts.label,
                redact_url_for_log(&current_url)
            ));
        }

        let client = build_public_cookieless_client_with_proxy(
            &current_url,
            opts.timeout,
            opts.is_sandboxed,
            opts.label,
            opts.proxy,
        )
        .await?;

        let mut req = client.get(&current_url);
        if let Some(ua) = opts.user_agent
            && !ua.trim().is_empty()
        {
            req = req.header(reqwest::header::USER_AGENT, ua);
        }
        for (name, val) in &opts.extra_headers {
            req = req.header(name, val);
        }

        let resp = req.send().await.map_err(|e| {
            format!(
                "Failed to fetch {} '{}': {}",
                opts.label,
                redact_url_for_log(&current_url),
                redact_proxy_error(&e.to_string(), &opts.proxy.url)
            )
        })?;

        let status = resp.status();
        let status_u16 = status.as_u16();
        if matches!(status_u16, 301 | 302 | 303 | 307 | 308)
            && let Some(loc) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
        {
            if hop >= max_hops {
                return Err(format!(
                    "Too many redirects (>{max_hops}) fetching {}",
                    opts.label
                ));
            }
            let next = parsed.join(loc.trim()).map_err(|e| {
                format!(
                    "Invalid redirect Location '{}' for {}: {e}",
                    redact_url_for_log(loc),
                    opts.label
                )
            })?;
            if !matches!(next.scheme(), "http" | "https") {
                return Err(format!(
                    "Blocked redirect to non-http/https scheme '{}' for {}",
                    next.scheme(),
                    opts.label
                ));
            }
            current_url = next.to_string();
            continue;
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let last_modified = resp
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let cap = if status.is_success() {
            opts.max_bytes
        } else {
            opts.max_bytes.min(64 * 1024)
        };
        let bytes = read_response_bytes_capped(resp, cap, opts.label).await?;

        return Ok(PublicFetchResponse {
            status: status_u16,
            final_url: current_url,
            content_type,
            etag,
            last_modified,
            retry_after,
            bytes,
        });
    }

    Err(format!(
        "Too many redirects (>{max_hops}) fetching {}",
        opts.label
    ))
}

/// Probes connectivity using `policy` against [`DEFAULT_PROXY_CONNECTIVITY_PROBE_URL`], returning
/// a credential-redacted pass/fail status string suitable for UI display.
pub async fn test_proxy_connectivity(
    policy: &ProxyPolicy,
    timeout: Duration,
) -> Result<String, String> {
    test_proxy_connectivity_url(policy, DEFAULT_PROXY_CONNECTIVITY_PROBE_URL, timeout).await
}

/// Probes connectivity using `policy` against an explicit `probe_url`, returning a
/// credential-redacted pass/fail status string.
pub async fn test_proxy_connectivity_url(
    policy: &ProxyPolicy,
    probe_url: &str,
    timeout: Duration,
) -> Result<String, String> {
    policy.validate()?;
    let client = build_origin_http_client_with_proxy(Some(timeout), None, policy)?;
    let started = Instant::now();
    match client.get(probe_url).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let elapsed_ms = started.elapsed().as_millis();
            Ok(format!(
                "Connected via {} (HTTP {status}, {elapsed_ms} ms)",
                policy.redacted_display()
            ))
        }
        Err(e) => Err(format!(
            "Proxy test failed for {}: {}",
            policy.redacted_display(),
            redact_proxy_error(&e.to_string(), &policy.url)
        )),
    }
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

/// Accept-header profile for [`OriginHttpSession`] requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginHttpAccept {
    /// Browser HTML document navigation (`text/html,...` + `Sec-Fetch-*` + `Upgrade-Insecure-Requests`).
    Html,
    /// Structured JSON API request (`application/json`).
    Json,
    /// Explicit custom `Accept` header value (e.g. RSS/Atom/JSON Feed or image formats).
    Custom(&'static str),
}

/// Request specification executed by [`OriginHttpSession::get`].
#[derive(Debug, Clone)]
pub struct OriginHttpRequest<'a> {
    pub url: &'a str,
    pub bucket: &'a str,
    pub context: &'a str,
    pub accept: OriginHttpAccept,
    pub priority: crate::rate_limiter::RequestPriority,
    pub is_private: bool,
    pub max_bytes: usize,
    pub allow_account_cookies_in_private: Option<bool>,
    pub user_agent_override: Option<&'a str>,
    pub extra_headers: Vec<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>,
}

impl<'a> OriginHttpRequest<'a> {
    pub fn new(url: &'a str, bucket: &'a str, context: &'a str, max_bytes: usize) -> Self {
        Self {
            url,
            bucket,
            context,
            accept: OriginHttpAccept::Html,
            priority: crate::rate_limiter::RequestPriority::Interactive,
            is_private: false,
            max_bytes,
            allow_account_cookies_in_private: None,
            user_agent_override: None,
            extra_headers: Vec::new(),
        }
    }

    pub fn accept(mut self, accept: OriginHttpAccept) -> Self {
        self.accept = accept;
        self
    }

    pub fn priority(mut self, priority: crate::rate_limiter::RequestPriority) -> Self {
        self.priority = priority;
        self
    }

    pub fn is_private(mut self, is_private: bool) -> Self {
        self.is_private = is_private;
        self
    }

    pub fn allow_account_cookies_in_private(mut self, allow: bool) -> Self {
        self.allow_account_cookies_in_private = Some(allow);
        self
    }

    pub fn user_agent_override(mut self, ua: Option<&'a str>) -> Self {
        self.user_agent_override = ua;
        self
    }

    pub fn with_header(
        mut self,
        name: reqwest::header::HeaderName,
        value: reqwest::header::HeaderValue,
    ) -> Self {
        self.extra_headers.push((name, value));
        self
    }
}

/// Capped HTTP response returned by [`OriginHttpSession`].
#[derive(Debug, Clone)]
pub struct OriginHttpResponse {
    pub status: u16,
    pub final_url: String,
    pub content_type: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub bytes: Vec<u8>,
}

impl OriginHttpResponse {
    pub fn text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// Typed error returned by [`OriginHttpSession`], distinguishing sandbox blocks, CDN/auth
/// challenges, rate-limit backoffs, 404s, and transport failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginHttpError {
    SandboxBlocked(String),
    AuthOrChallenge {
        status: u16,
        final_url: String,
        detail: String,
        is_challenge: bool,
    },
    RateLimited {
        status: u16,
        retry_after_secs: u64,
        message: String,
    },
    NotFound {
        url: String,
        message: String,
    },
    HttpStatus {
        status: u16,
        final_url: String,
        message: String,
    },
    Network(String),
}

impl std::fmt::Display for OriginHttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SandboxBlocked(m)
            | Self::RateLimited { message: m, .. }
            | Self::NotFound { message: m, .. }
            | Self::HttpStatus { message: m, .. }
            | Self::Network(m) => write!(f, "{m}"),
            Self::AuthOrChallenge {
                status,
                final_url,
                detail,
                ..
            } => write!(f, "HTTP {status} ({detail}) for {final_url}"),
        }
    }
}

/// Deep HTTP execution module bundling `reqwest::Client` (HTTP/1.1 title-case headers),
/// [`EndpointRateLimiter`], optional [`crate::SharedCookieStore`], and [`SandboxRedirectGuard`].
///
/// Every request executed through [`OriginHttpSession`] automatically enforces:
/// 1. Sandbox loopback guard
/// 2. `EndpointRateLimiter` bucket pacing
/// 3. Per-request imported browser `User-Agent` matching (`effective_user_agent_for_url`)
/// 4. `PrivateTab`-aware `Cookie` header injection
/// 5. Browser navigation headers (`Upgrade-Insecure-Requests`, `Sec-Fetch-*` for HTML)
/// 6. Structured HTTP request/response tracing
/// 7. Response `Set-Cookie` ingestion (ephemeral overlay in `PrivateTab`, non-blocking save otherwise)
/// 8. `429`/`503` backoff recording, CDN `401`/`403` challenge classification, and capped body reads
#[derive(Clone)]
pub struct OriginHttpSession {
    plugin_id: &'static str,
    timeout: Option<Duration>,
    http: Arc<RwLock<Result<reqwest::Client, String>>>,
    proxy_policy: Arc<RwLock<ProxyPolicy>>,
    rate_limiter: std::sync::Arc<EndpointRateLimiter>,
    cookies: Option<crate::SharedCookieStore>,
    sandbox_guard: SandboxRedirectGuard,
}

impl OriginHttpSession {
    pub fn new(
        plugin_id: &'static str,
        timeout: Option<Duration>,
        rate_limiter: std::sync::Arc<EndpointRateLimiter>,
        cookies: Option<crate::SharedCookieStore>,
        is_sandboxed: bool,
    ) -> Self {
        let sandbox_guard = SandboxRedirectGuard::new(is_sandboxed, 5);
        let policy = ProxyPolicy::system();
        let http = build_origin_http_client_with_proxy(
            timeout,
            Some(sandbox_guard.clone()),
            &policy,
        );
        Self {
            plugin_id,
            timeout,
            http: Arc::new(RwLock::new(http)),
            proxy_policy: Arc::new(RwLock::new(policy)),
            rate_limiter,
            cookies,
            sandbox_guard,
        }
    }

    /// Rebuilds the underlying `reqwest::Client` live with `policy` without restarting.
    /// If `policy` is invalid or fails to build, this session **fails closed** by storing the
    /// redacted error so subsequent requests return an error rather than falling back to direct.
    pub fn set_proxy_policy(&self, policy: &ProxyPolicy) -> Result<(), String> {
        let built = build_origin_http_client_with_proxy(
            self.timeout,
            Some(self.sandbox_guard.clone()),
            policy,
        );
        if let Ok(mut guard) = self.proxy_policy.write() {
            *guard = policy.clone();
        }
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

    /// Returns a snapshot of the currently active [`ProxyPolicy`].
    pub fn proxy_policy(&self) -> ProxyPolicy {
        self.proxy_policy
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_sandboxed(&self, sandboxed: bool) {
        self.sandbox_guard.set_sandboxed(sandboxed);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.sandbox_guard.is_sandboxed()
    }

    pub fn rate_limiter(&self) -> &std::sync::Arc<EndpointRateLimiter> {
        &self.rate_limiter
    }

    pub fn cookies(&self) -> Option<&crate::SharedCookieStore> {
        self.cookies.as_ref()
    }

    /// Clones a handle to the current `reqwest::Client` under a short read lock (never held across
    /// `.await`), returning the stored redacted proxy error if this session is in a fail-closed
    /// state.
    pub fn checked_client(&self) -> Result<reqwest::Client, String> {
        match self.http.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub async fn fetch_html(
        &self,
        url: &str,
        bucket: &str,
        context: &str,
        is_private: bool,
        priority: crate::rate_limiter::RequestPriority,
        max_bytes: usize,
    ) -> Result<OriginHttpResponse, OriginHttpError> {
        self.get(
            OriginHttpRequest::new(url, bucket, context, max_bytes)
                .accept(OriginHttpAccept::Html)
                .is_private(is_private)
                .priority(priority),
        )
        .await
    }

    pub async fn fetch_json(
        &self,
        url: &str,
        bucket: &str,
        context: &str,
        is_private: bool,
        priority: crate::rate_limiter::RequestPriority,
        max_bytes: usize,
    ) -> Result<OriginHttpResponse, OriginHttpError> {
        self.get(
            OriginHttpRequest::new(url, bucket, context, max_bytes)
                .accept(OriginHttpAccept::Json)
                .is_private(is_private)
                .priority(priority),
        )
        .await
    }

    pub async fn get(
        &self,
        req_spec: OriginHttpRequest<'_>,
    ) -> Result<OriginHttpResponse, OriginHttpError> {
        if self.sandbox_guard.is_sandboxed() && !is_loopback_url(req_spec.url) {
            return Err(OriginHttpError::SandboxBlocked(format!(
                "Outbound {} request to '{}' blocked in sandboxed mode",
                self.plugin_id, req_spec.url
            )));
        }

        self.rate_limiter
            .acquire(req_spec.bucket, req_spec.priority)
            .await;

        let effective_ua = if let Some(explicit) = req_spec.user_agent_override {
            explicit.to_string()
        } else if let Some(ref cookies) = self.cookies {
            cookies.effective_user_agent_for_url(req_spec.url, req_spec.is_private)
        } else {
            scry_core::DEFAULT_SHELL_USER_AGENT.to_string()
        };

        let accept_hdr = match req_spec.accept {
            OriginHttpAccept::Html => {
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8"
            }
            OriginHttpAccept::Json => "application/json, text/plain;q=0.9, */*;q=0.5",
            OriginHttpAccept::Custom(v) => v,
        };

        let http = match self.checked_client() {
            Ok(c) => c,
            Err(msg) => {
                log_http_error(self.plugin_id, "GET", req_spec.url, &msg);
                return Err(OriginHttpError::Network(msg));
            }
        };
        let active_proxy_url = self.proxy_policy().url;
        let mut req = http
            .get(req_spec.url)
            .header(reqwest::header::USER_AGENT, effective_ua)
            .header(reqwest::header::ACCEPT, accept_hdr)
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9");

        if matches!(req_spec.accept, OriginHttpAccept::Html) {
            req = req
                .header("Upgrade-Insecure-Requests", "1")
                .header("Sec-Fetch-Dest", "document")
                .header("Sec-Fetch-Mode", "navigate")
                .header("Sec-Fetch-Site", "none");
        }

        if let Some(ref cookies) = self.cookies {
            let allow_acct = req_spec
                .allow_account_cookies_in_private
                .unwrap_or_else(|| cookies.use_account_cookies_in_private_tabs());
            if let Some(cookie_hdr) =
                cookies.cookie_header_for_url(req_spec.url, req_spec.is_private, allow_acct)
            {
                req = req.header(reqwest::header::COOKIE, cookie_hdr);
            }
        }

        for (k, v) in req_spec.extra_headers {
            req = req.header(k, v);
        }

        let started = std::time::Instant::now();
        log_http_request(self.plugin_id, "GET", req_spec.url, req_spec.context);
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                let redacted = redact_proxy_error(&e.to_string(), &active_proxy_url);
                log_http_error(self.plugin_id, "GET", req_spec.url, &redacted);
                return Err(OriginHttpError::Network(redacted));
            }
        };

        let status = resp.status();
        let status_u16 = status.as_u16();
        let final_url = resp.url().to_string();

        if let Some(ref cookies) = self.cookies {
            let set_cookies: Vec<String> = resp
                .headers()
                .get_all(reqwest::header::SET_COOKIE)
                .iter()
                .filter_map(|v| v.to_str().ok().map(str::to_string))
                .collect();
            if !set_cookies.is_empty() {
                let mutated = cookies.ingest_set_cookie_headers_for_url(
                    &final_url,
                    &set_cookies,
                    status.is_success(),
                    req_spec.is_private,
                );
                if mutated && !req_spec.is_private {
                    cookies.save_nonblocking(self.sandbox_guard.is_sandboxed());
                }
            }
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let last_modified = resp
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let retry_after_hdr = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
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
        let ratelimit_reset_hdr = resp
            .headers()
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let server_hdr = resp
            .headers()
            .get(reqwest::header::SERVER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        if status_u16 == 429 || status_u16 == 503 {
            let body_snippet = read_response_bytes_capped(resp, 64 * 1024, req_spec.url)
                .await
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            log_http_response(
                self.plugin_id,
                "GET",
                req_spec.url,
                status_u16,
                started.elapsed().as_millis(),
                body_snippet.len(),
            );
            if is_cloudflare_challenge_response(
                status_u16,
                cf_mitigated.as_deref(),
                content_type.as_deref(),
                &body_snippet,
            )
            {
                return Err(OriginHttpError::AuthOrChallenge {
                    status: status_u16,
                    final_url,
                    detail: "Cloudflare challenge".to_string(),
                    is_challenge: true,
                });
            }
            let applied = apply_rate_limit_backoff(
                &self.rate_limiter,
                req_spec.bucket,
                status_u16,
                retry_after_hdr.as_deref(),
                ratelimit_reset_hdr.as_deref(),
            );
            let secs = applied.map(|d| d.as_secs().max(1)).unwrap_or(10);
            return Err(OriginHttpError::RateLimited {
                status: status_u16,
                retry_after_secs: secs,
                message: format!("HTTP {status_u16} rate-limited (retry after {secs}s)"),
            });
        }

        if status_u16 == 401 || status_u16 == 403 {
            let body_snippet = read_response_bytes_capped(resp, 64 * 1024, req_spec.url)
                .await
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            log_http_response(
                self.plugin_id,
                "GET",
                req_spec.url,
                status_u16,
                started.elapsed().as_millis(),
                body_snippet.len(),
            );
            let is_cf = is_cloudflare_challenge_response(
                status_u16,
                cf_mitigated.as_deref(),
                content_type.as_deref(),
                &body_snippet,
            );
            let is_bunny = bunny_challenge.is_some()
                || server_hdr.contains("BunnyCDN")
                || body_snippet.contains("Bunny Shield");
            let detail = if is_cf {
                "Cloudflare challenge".to_string()
            } else if is_bunny {
                "Bunny Shield challenge".to_string()
            } else if status_u16 == 401 {
                "Authentication required".to_string()
            } else {
                "Access forbidden / CDN WAF gate".to_string()
            };
            return Err(OriginHttpError::AuthOrChallenge {
                status: status_u16,
                final_url,
                detail,
                is_challenge: is_cf || is_bunny,
            });
        }

        if status_u16 == 404 {
            log_http_response(
                self.plugin_id,
                "GET",
                req_spec.url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(OriginHttpError::NotFound {
                url: req_spec.url.to_string(),
                message: format!("HTTP 404 for {}", req_spec.url),
            });
        }

        if !status.is_success() {
            log_http_response(
                self.plugin_id,
                "GET",
                req_spec.url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(OriginHttpError::HttpStatus {
                status: status_u16,
                final_url,
                message: format!("HTTP {status_u16} for {}", req_spec.url),
            });
        }

        self.rate_limiter.record_success(req_spec.bucket);

        let bytes = read_response_bytes_capped(resp, req_spec.max_bytes, req_spec.url)
            .await
            .map_err(OriginHttpError::Network)?;

        log_http_response(
            self.plugin_id,
            "GET",
            req_spec.url,
            status_u16,
            started.elapsed().as_millis(),
            bytes.len(),
        );

        Ok(OriginHttpResponse {
            status: status_u16,
            final_url,
            content_type,
            etag,
            last_modified,
            bytes,
        })
    }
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
    fn test_sandbox_redirect_guard_blocks_ssrf_and_non_http_when_unsandboxed() {
        let guard = SandboxRedirectGuard::new(false, 5);
        assert!(matches!(
            guard.check_redirect(0, "http://127.0.0.1/secret"),
            SandboxRedirectDecision::Block(_)
        ));
        assert!(matches!(
            guard.check_redirect(0, "http://169.254.169.254/latest/meta-data/"),
            SandboxRedirectDecision::Block(_)
        ));
        assert!(matches!(
            guard.check_redirect(0, "http://localhost:8080/admin"),
            SandboxRedirectDecision::Block(_)
        ));
        assert!(matches!(
            guard.check_redirect(0, "http://sub.localhost/admin"),
            SandboxRedirectDecision::Block(_)
        ));
        assert!(matches!(
            guard.check_redirect(0, "http://printer.local/"),
            SandboxRedirectDecision::Block(_)
        ));
        assert!(matches!(
            guard.check_redirect(0, "http://metadata.google.internal/"),
            SandboxRedirectDecision::Block(_)
        ));
        assert!(matches!(
            guard.check_redirect(0, "file:///etc/passwd"),
            SandboxRedirectDecision::Block(_)
        ));
        assert_eq!(
            guard.check_redirect(0, "https://cdn.example.com/image.png"),
            SandboxRedirectDecision::Follow
        );

        let same_origin = SandboxRedirectGuard::new_same_origin(false, 5);
        let origin = reqwest::Url::parse("https://x.com/i/api/graphql/abc").expect("origin");
        let same = reqwest::Url::parse("https://x.com/home").expect("same");
        let cross = reqwest::Url::parse("https://evil.example/steal-csrf").expect("cross");
        assert_eq!(
            same_origin.check_redirect_with_previous(std::slice::from_ref(&origin), &same),
            SandboxRedirectDecision::Follow
        );
        assert!(matches!(
            same_origin.check_redirect_with_previous(&[origin], &cross),
            SandboxRedirectDecision::Block(msg) if msg.contains("cross-origin")
        ));
    }

    #[tokio::test]
    async fn test_fetch_public_url_rejects_loopback_and_private_ips_when_unsandboxed() {
        let proxy = ProxyPolicy::direct();
        let opts = PublicFetchOptions {
            max_hops: 5,
            max_bytes: 1024 * 1024,
            timeout: Duration::from_secs(2),
            label: "untrusted_fetch",
            proxy: &proxy,
            user_agent: None,
            extra_headers: Vec::new(),
            is_sandboxed: false,
        };
        for target in [
            "http://127.0.0.1:8080/feed.xml",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/internal",
            "http://localhost/secret",
            "file:///etc/passwd",
        ] {
            let res = fetch_public_url_bytes_with_redirects(target, &opts).await;
            assert!(
                res.is_err(),
                "fetch_public_url_bytes_with_redirects must reject {target} when !is_sandboxed"
            );
        }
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

    #[test]
    fn test_origin_http_client_has_http2_enabled() {
        // Compile-time & runtime guard: `reqwest`'s `http2` feature MUST stay enabled so TLS ALPN
        // negotiates HTTP/2 with Cloudflare-fronted origins (e.g. vi-control.net thread routes
        // return 403 Cf-Mitigated: challenge on HTTP/1.1 while serving HTTP/2 200).
        let client = reqwest::Client::builder()
            .http2_adaptive_window(true)
            .build();
        assert!(client.is_ok(), "reqwest HTTP/2 client must build cleanly");
    }

    /// Spawns a minimal local HTTP proxy server that handles `max_conns` requests, records each
    /// raw request line, and returns `200 OK` with `response_body`.
    fn spawn_loopback_http_proxy(
        max_conns: usize,
        response_body: &'static [u8],
    ) -> (SocketAddr, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback proxy");
        let addr = listener.local_addr().expect("proxy local_addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen);
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for _ in 0..max_conns {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                    if let Ok(mut guard) = seen_clone.lock() {
                        guard.push(raw);
                    }
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        response_body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.write_all(response_body);
                    let _ = stream.flush();
                }
            }
        });
        (addr, seen)
    }

    #[tokio::test]
    async fn test_manual_proxy_routes_through_loopback_http_proxy_and_fails_closed() {
        let (proxy_addr, seen) = spawn_loopback_http_proxy(2, b"proxied-ok");
        let proxy_url = format!("http://127.0.0.1:{}", proxy_addr.port());
        let manual = ProxyPolicy::manual(&proxy_url, "");

        // 1. Origin HTTP client in Manual mode routes requests through the local HTTP proxy even
        // for a non-resolvable target host (proving traffic goes to the proxy).
        let client = build_origin_http_client_with_proxy(
            Some(Duration::from_secs(5)),
            None,
            &manual,
        )
        .expect("manual proxy client must build");
        let resp = client
            .get("http://scry-proxy-test.invalid/hello")
            .send()
            .await
            .expect("request via loopback HTTP proxy must succeed");
        assert_eq!(resp.status().as_u16(), 200);
        assert_eq!(resp.text().await.expect("body"), "proxied-ok");

        let recorded = seen.lock().expect("lock").clone();
        assert_eq!(recorded.len(), 1);
        assert!(
            recorded[0].starts_with("GET http://scry-proxy-test.invalid/hello HTTP/1.1"),
            "proxy must receive absolute-form HTTP proxy request, got: {}",
            recorded[0]
        );

        // 2. test_proxy_connectivity_url succeeds through the loopback proxy with redacted display.
        let probe_ok = test_proxy_connectivity_url(
            &manual,
            "http://scry-proxy-test.invalid/probe",
            Duration::from_secs(5),
        )
        .await
        .expect("connectivity probe via loopback proxy");
        assert!(probe_ok.contains("HTTP 200"), "got: {probe_ok}");
        assert!(probe_ok.contains(&proxy_url), "got: {probe_ok}");

        // 3. Invalid manual proxy fails closed with redacted credentials.
        let bad_manual = ProxyPolicy::manual("ftp://alice:s3cr3t@127.0.0.1:8080", "");
        let err = build_origin_http_client_with_proxy(None, None, &bad_manual)
            .expect_err("invalid manual proxy must fail closed");
        assert!(
            !err.contains("s3cr3t") && !err.contains("alice"),
            "error must redact proxy credentials, got: {err}"
        );

        // 4. Unreachable manual proxy fails closed and redacts credentials in probe errors.
        let closed_listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind temp port");
        let closed_port = closed_listener.local_addr().expect("addr").port();
        drop(closed_listener);
        let dead_manual = ProxyPolicy::manual(
            format!("http://alice:s3cr3t@127.0.0.1:{closed_port}"),
            "",
        );
        let probe_err = test_proxy_connectivity_url(
            &dead_manual,
            "http://scry-proxy-test.invalid/probe",
            Duration::from_secs(2),
        )
        .await
        .expect_err("unreachable manual proxy must fail closed");
        assert!(
            !probe_err.contains("s3cr3t") && !probe_err.contains("alice"),
            "unreachable proxy error must redact credentials, got: {probe_err}"
        );
        assert!(
            probe_err.contains(&format!("http://***@127.0.0.1:{closed_port}")),
            "expected redacted proxy URL in error, got: {probe_err}"
        );
    }

    #[tokio::test]
    async fn test_public_cookieless_manual_proxy_blocks_literal_private_ips_without_local_dns() {
        let manual = ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");

        // Literal private/loopback IPs and localhost are still blocked when allow_loopback_http=false.
        for blocked_url in [
            "http://127.0.0.1:8080/secret",
            "http://0.1.2.3/secret",
            "http://10.0.0.1/internal",
            "http://[::1]:8080/local",
            "http://localhost:3000/admin",
            "http://localhost./",
            "http://metadata.google.internal./",
            "file:///etc/passwd",
        ] {
            let res = build_public_cookieless_client_with_proxy(
                blocked_url,
                Duration::from_secs(2),
                false,
                "test",
                &manual,
            )
            .await;
            assert!(
                res.is_err(),
                "PublicCookieless in Manual mode must reject '{blocked_url}'"
            );
        }

        assert!(
            is_non_public_host_literal("localhost."),
            "trailing-dot localhost must be non-public"
        );
        assert!(
            is_non_public_host_literal("metadata.google.internal."),
            "trailing-dot .internal must be non-public"
        );
        assert!(
            is_non_public_ip(IpAddr::V4(Ipv4Addr::new(0, 1, 2, 3))),
            "0.0.0.0/8 must be non-public"
        );

        // Non-resolvable domain succeeds in building without attempting local DNS resolution!
        let ok = build_public_cookieless_client_with_proxy(
            "https://nonexistent.invalid/media.jpg",
            Duration::from_secs(2),
            false,
            "test",
            &manual,
        )
        .await;
        assert!(
            ok.is_ok(),
            "PublicCookieless in Manual mode must skip local DNS resolution, got: {:?}",
            ok.err()
        );
    }

    #[tokio::test]
    async fn test_origin_http_session_live_set_proxy_policy_swaps_without_restart() {
        let (direct_addr, direct_seen) = spawn_loopback_http_proxy(1, b"direct-ok");
        let (proxy_addr, proxy_seen) = spawn_loopback_http_proxy(1, b"live-proxy-ok");

        let limiter = Arc::new(EndpointRateLimiter::new(
            crate::rate_limiter::EndpointRateLimitConfig::default(),
        ));
        let session = OriginHttpSession::new(
            "test",
            Some(Duration::from_secs(5)),
            limiter,
            None,
            false,
        );

        // Start in Direct mode and fetch directly from loopback server.
        session
            .set_proxy_policy(&ProxyPolicy::direct())
            .expect("set direct");
        assert_eq!(session.proxy_policy(), ProxyPolicy::direct());
        let direct_url = format!("http://127.0.0.1:{}/direct", direct_addr.port());
        let r1 = session
            .fetch_html(
                &direct_url,
                "default",
                "direct-test",
                false,
                crate::rate_limiter::RequestPriority::Interactive,
                1024,
            )
            .await
            .expect("direct request");
        assert_eq!(r1.text_lossy(), "direct-ok");
        assert_eq!(direct_seen.lock().expect("lock").len(), 1);

        // Live-swap to Manual proxy without restarting; subsequent request routes through proxy.
        let manual = ProxyPolicy::manual(format!("http://127.0.0.1:{}", proxy_addr.port()), "");
        session.set_proxy_policy(&manual).expect("set manual");
        assert_eq!(session.proxy_policy(), manual);

        let r2 = session
            .fetch_html(
                "http://live-swap.invalid/page",
                "default",
                "manual-test",
                false,
                crate::rate_limiter::RequestPriority::Interactive,
                1024,
            )
            .await
            .expect("live-swapped manual proxy request");
        assert_eq!(r2.text_lossy(), "live-proxy-ok");
        assert_eq!(proxy_seen.lock().expect("lock").len(), 1);

        // Invalid manual policy fails closed: subsequent requests fail with a redacted error
        // instead of silently falling back to the previous or direct client.
        let bad_manual = ProxyPolicy::manual("ftp://alice:s3cr3t@bad.local:21", "");
        let err = session
            .set_proxy_policy(&bad_manual)
            .expect_err("invalid manual policy must error");
        assert!(
            !err.contains("s3cr3t") && !err.contains("alice"),
            "error must redact credentials, got: {err}"
        );
        assert_eq!(session.proxy_policy(), bad_manual);
        let req_err = session
            .fetch_html(
                &direct_url,
                "default",
                "fail-closed-test",
                false,
                crate::rate_limiter::RequestPriority::Interactive,
                1024,
            )
            .await
            .expect_err("request after invalid manual proxy must fail closed");
        let req_err_str = req_err.to_string();
        assert!(
            !req_err_str.contains("s3cr3t") && !req_err_str.contains("alice"),
            "fail-closed request error must redact credentials, got: {req_err_str}"
        );
        assert_eq!(
            direct_seen.lock().expect("lock").len(),
            1,
            "fail-closed request must not fall back to direct"
        );

        // Restoring a valid policy recovers cleanly.
        session.set_proxy_policy(&manual).expect("restore manual");
        assert_eq!(session.proxy_policy(), manual);
    }
}
