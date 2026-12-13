//! Rate-limited RSS 2.0 / Atom 1.0 / JSON Feed 1.1 HTTP client built on `reqwest` (rustls),
//! `feed-rs`, [`EndpointRateLimiter`], and HTML `<link rel="alternate">` autodiscovery.

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::{ACCEPT, CONTENT_TYPE, ETAG, LAST_MODIFIED, RETRY_AFTER, USER_AGENT};
use scry_core::decode_html_entities;
use scry_runtime::http::{
    SandboxRedirectDecision, SandboxRedirectGuard, apply_rate_limit_backoff, log_http_error,
    log_http_request, log_http_response,
};
pub use scry_runtime::http::is_loopback_url;
use scry_runtime::rate_limiter::{
    EndpointBucketConfig, EndpointRateLimitConfig, EndpointRateLimiter, RequestPriority,
};

use crate::model::autodiscover::discover_feed_urls;
use crate::model::{RssEntry, RssFeed, compute_entry_key};

const RSS_ACCEPT_HEADER: &str = "application/rss+xml, application/atom+xml, application/feed+json, application/xml, text/xml, text/html;q=0.8, */*;q=0.5";

/// Errors returned by [`RssClient`].
#[derive(Debug, Clone)]
pub enum RssClientError {
    SandboxBlocked(String),
    RateLimited { retry_after_secs: u64, message: String },
    Network(String),
    Parse(String),
}

impl std::fmt::Display for RssClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SandboxBlocked(m)
            | Self::RateLimited { message: m, .. }
            | Self::Network(m)
            | Self::Parse(m) => write!(f, "{m}"),
        }
    }
}

/// Pure-Rust RSS / Atom / JSON Feed HTTP client with per-host rate limiting and sandbox guard.
#[derive(Clone)]
pub struct RssClient {
    http: reqwest::Client,
    limiter: Arc<EndpointRateLimiter>,
    sandbox_guard: SandboxRedirectGuard,
}

impl RssClient {
    pub fn new(request_min_interval_ms: u64, is_sandboxed: bool) -> Self {
        let sandbox_guard = SandboxRedirectGuard::new(is_sandboxed, 5);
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
            enforce_rate_limits: true,
            default_bucket: EndpointBucketConfig {
                min_interval: Duration::from_millis(request_min_interval_ms.max(50)),
                burst: 2,
                background_floor: 1,
            },
            ..Default::default()
        };
        let limiter = Arc::new(EndpointRateLimiter::new(cfg));

        Self {
            http,
            limiter,
            sandbox_guard,
        }
    }

    pub fn set_sandboxed(&mut self, is_sandboxed: bool) {
        self.sandbox_guard.set_sandboxed(is_sandboxed);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.sandbox_guard.is_sandboxed()
    }

    pub fn set_min_interval_ms(&self, request_min_interval_ms: u64) {
        let cfg = EndpointRateLimitConfig {
            enforce_rate_limits: true,
            default_bucket: EndpointBucketConfig {
                min_interval: Duration::from_millis(request_min_interval_ms.max(50)),
                burst: 2,
                background_floor: 1,
            },
            ..Default::default()
        };
        self.limiter.update_config(cfg);
    }

    fn check_sandbox_allowed(&self, url: &str) -> Result<(), RssClientError> {
        if self.sandbox_guard.is_sandboxed() && !is_loopback_url(url) {
            return Err(RssClientError::SandboxBlocked(format!(
                "Outbound RSS request to '{url}' blocked in sandboxed mode"
            )));
        }
        Ok(())
    }

    fn host_bucket(url: &str) -> String {
        url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|h| format!("rss:{h}")))
            .unwrap_or_else(|| "rss:default".to_string())
    }

    async fn fetch_raw(
        &self,
        url: &str,
        user_agent: &str,
        context: &str,
    ) -> Result<(String, Option<String>, Option<String>, Option<String>, Vec<u8>), RssClientError>
    {
        self.check_sandbox_allowed(url)?;
        let bucket = Self::host_bucket(url);
        let _permit = self
            .limiter
            .acquire(&bucket, RequestPriority::Interactive)
            .await;

        log_http_request("rss", "GET", url, context);
        let started = Instant::now();
        let resp = self
            .http
            .get(url)
            .header(USER_AGENT, user_agent)
            .header(ACCEPT, RSS_ACCEPT_HEADER)
            .send()
            .await
            .map_err(|e| {
                let msg = format!("RSS HTTP request failed for {url}: {e}");
                log_http_error("rss", "GET", url, &msg);
                RssClientError::Network(msg)
            })?;

        let status = resp.status().as_u16();
        let final_url = resp.url().to_string();
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let etag = resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let last_modified = resp
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let retry_after = resp
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let bytes = resp.bytes().await.map_err(|e| {
            let msg = format!("Failed to read RSS response body from {url}: {e}");
            log_http_error("rss", "GET", url, &msg);
            RssClientError::Network(msg)
        })?;

        log_http_response(
            "rss",
            "GET",
            &final_url,
            status,
            started.elapsed().as_millis(),
            bytes.len(),
        );

        if matches!(status, 429 | 503) {
            let backoff = apply_rate_limit_backoff(
                &self.limiter,
                &bucket,
                status,
                retry_after.as_deref(),
                None,
            );
            let retry_after_secs = backoff.map(|d| d.as_secs()).unwrap_or(30);
            return Err(RssClientError::RateLimited {
                retry_after_secs,
                message: format!("HTTP {status} rate limited on {final_url}"),
            });
        }

        if !(200..300).contains(&status) {
            return Err(RssClientError::Network(format!(
                "HTTP {status} fetching RSS feed {final_url}"
            )));
        }

        Ok((final_url, content_type, etag, last_modified, bytes.to_vec()))
    }

    /// Fetches a feed URL, parsing with `feed-rs`, and automatically falling back to HTML
    /// `<link rel="alternate">` autodiscovery + a second fetch when given a site homepage.
    pub async fn fetch_feed(
        &self,
        url: &str,
        user_agent: &str,
    ) -> Result<(RssFeed, Vec<RssEntry>), RssClientError> {
        let (final_url, content_type, etag, last_modified, bytes) =
            self.fetch_raw(url, user_agent, "fetch_feed").await?;
        let now_ts = chrono::Utc::now().timestamp();

        match parse_feed_bytes(&final_url, &bytes, now_ts) {
            Ok((mut feed, entries)) => {
                feed.etag = etag;
                feed.last_modified = last_modified;
                Ok((feed, entries))
            }
            Err(first_err) => {
                let looks_html = content_type
                    .as_deref()
                    .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"))
                    || looks_like_html(&bytes);
                if looks_html {
                    let html = String::from_utf8_lossy(&bytes);
                    let discovered = discover_feed_urls(&final_url, &html);
                    if let Some(discovered_url) = discovered.first() {
                        let (disc_final, _, disc_etag, disc_lm, disc_bytes) = self
                            .fetch_raw(discovered_url, user_agent, "autodiscovered_feed")
                            .await?;
                        let (mut feed, entries) =
                            parse_feed_bytes(&disc_final, &disc_bytes, now_ts)?;
                        feed.etag = disc_etag;
                        feed.last_modified = disc_lm;
                        return Ok((feed, entries));
                    }
                }
                Err(first_err)
            }
        }
    }

    /// Downloads raw image/media bytes for thumbnails or full-media archiving.
    pub async fn fetch_media_bytes(&self, url: &str, user_agent: &str) -> Result<Vec<u8>, String> {
        self.check_sandbox_allowed(url).map_err(|e| e.to_string())?;
        let bucket = Self::host_bucket(url);
        let _permit = self
            .limiter
            .acquire(&bucket, RequestPriority::Background)
            .await;

        let started = std::time::Instant::now();
        scry_runtime::http::log_http_request("rss", "GET", url, "media");
        let resp = self
            .http
            .get(url)
            .header(USER_AGENT, user_agent)
            .header(ACCEPT, scry_runtime::http::IMAGE_ACCEPT_HEADER)
            .send()
            .await
            .map_err(|e| {
                let msg = format!("Failed to fetch RSS media {url}: {e}");
                scry_runtime::http::log_http_error("rss", "GET", url, &msg);
                msg
            })?;
        let status_u16 = resp.status().as_u16();
        if !resp.status().is_success() {
            scry_runtime::http::log_http_response(
                "rss",
                "GET",
                url,
                status_u16,
                started.elapsed().as_millis(),
                0,
            );
            return Err(format!("HTTP {} fetching RSS media {url}", resp.status()));
        }
        let is_html_ct = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| {
                let lower = ct.to_ascii_lowercase();
                lower.starts_with("text/html") || lower.starts_with("application/xhtml")
            });
        let bytes = resp
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| format!("Failed to read RSS media body {url}: {e}"))?;
        scry_runtime::http::log_http_response(
            "rss",
            "GET",
            url,
            status_u16,
            started.elapsed().as_millis(),
            bytes.len(),
        );
        if is_html_ct || looks_like_html(&bytes) {
            return Err(format!("Rejected HTML response for RSS media {url}"));
        }
        Ok(bytes)
    }
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let prefix_len = bytes.len().min(2048);
    let prefix = String::from_utf8_lossy(&bytes[..prefix_len]).to_ascii_lowercase();
    prefix.contains("<html") || prefix.contains("<!doctype html") || prefix.contains("<head")
}

/// Parses raw RSS 2.0, Atom 1.0, or JSON Feed 1.1 bytes into `([RssFeed], Vec<[RssEntry]>)`.
pub fn parse_feed_bytes(
    feed_url: &str,
    bytes: &[u8],
    fetched_ts: i64,
) -> Result<(RssFeed, Vec<RssEntry>), RssClientError> {
    let parsed = feed_rs::parser::parse(bytes)
        .map_err(|e| RssClientError::Parse(format!("Failed to parse feed {feed_url}: {e}")))?;

    let feed_title = parsed
        .title
        .as_ref()
        .map(|t| html_to_plain_text(&t.content))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            url::Url::parse(feed_url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| feed_url.to_string())
        });

    let site_url = parsed
        .links
        .iter()
        .find(|l| l.rel.as_deref() == Some("alternate") || l.rel.is_none())
        .or_else(|| parsed.links.first())
        .map(|l| l.href.clone());

    let description = parsed
        .description
        .as_ref()
        .map(|d| html_to_plain_text(&d.content))
        .filter(|s| !s.is_empty());

    let icon_url = parsed
        .icon
        .as_ref()
        .map(|i| i.uri.clone())
        .or_else(|| parsed.logo.as_ref().map(|l| l.uri.clone()));

    let feed = RssFeed {
        url: feed_url.to_string(),
        title: feed_title,
        site_url: site_url.clone(),
        description,
        icon_url,
        last_fetched_ts: Some(fetched_ts),
        is_archived: false,
        is_full_media: false,
        etag: None,
        last_modified: None,
    };

    let base_for_rel = site_url.as_deref().unwrap_or(feed_url);
    let mut entries = Vec::with_capacity(parsed.entries.len());
    for (idx, item) in parsed.entries.into_iter().enumerate() {
        let link = item
            .links
            .iter()
            .find(|l| l.rel.as_deref() == Some("alternate") || l.rel.is_none())
            .or_else(|| item.links.first())
            .map(|l| l.href.clone());

        let entry_id = if !item.id.trim().is_empty() {
            item.id.trim().to_string()
        } else if let Some(ref l) = link {
            l.clone()
        } else {
            format!("entry-{idx}")
        };

        let title = item
            .title
            .as_ref()
            .map(|t| html_to_plain_text(&t.content))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "(Untitled)".to_string());

        let author = item
            .authors
            .first()
            .map(|a| a.name.trim().to_string())
            .filter(|s| !s.is_empty());

        let published_ts = item
            .published
            .or(item.updated)
            .map(|dt| dt.timestamp());

        let raw_summary = item.summary.as_ref().map(|s| s.content.as_str()).unwrap_or("");
        let raw_content = item
            .content
            .as_ref()
            .and_then(|c| c.body.as_deref())
            .unwrap_or("");

        let summary = html_to_plain_text(raw_summary);
        let content_text = html_to_plain_text(raw_content);

        let media_url = extract_entry_media_url(&item, raw_content, raw_summary, base_for_rel);

        let key = compute_entry_key(feed_url, &entry_id);
        entries.push(RssEntry {
            key,
            feed_url: feed_url.to_string(),
            entry_id,
            title,
            author,
            link,
            published_ts,
            summary,
            content_text,
            media_url,
            is_read: false,
        });
    }

    Ok((feed, entries))
}

fn is_image_mime(mime: &str) -> bool {
    mime.to_ascii_lowercase().starts_with("image/")
}

fn is_image_url(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    path.ends_with(".jpg")
        || path.ends_with(".jpeg")
        || path.ends_with(".png")
        || path.ends_with(".gif")
        || path.ends_with(".webp")
}

fn extract_entry_media_url(
    entry: &feed_rs::model::Entry,
    raw_content: &str,
    raw_summary: &str,
    base_url: &str,
) -> Option<String> {
    // 1. media:content / media:thumbnail
    for media in &entry.media {
        for content in &media.content {
            if let Some(ref u) = content.url {
                let s = u.to_string();
                let mime_ok = content
                    .content_type
                    .as_ref()
                    .is_some_and(|m| is_image_mime(m.as_ref()));
                if mime_ok || is_image_url(&s) {
                    return Some(s);
                }
            }
        }
        if let Some(thumb) = media.thumbnails.first() {
            return Some(thumb.image.uri.clone());
        }
    }

    // 2. RSS/Atom enclosures (`rel="enclosure"`)
    for link in &entry.links {
        if link.rel.as_deref() == Some("enclosure") {
            let mime_ok = link.media_type.as_deref().is_some_and(is_image_mime);
            if mime_ok || is_image_url(&link.href) {
                return Some(link.href.clone());
            }
        }
    }

    // 3. First <img src="..."> in content or summary HTML
    extract_first_img_src(raw_content, Some(base_url))
        .or_else(|| extract_first_img_src(raw_summary, Some(base_url)))
}

/// Extracts the first `<img src="...">` URL from HTML, resolving relative paths against `base_url`.
pub fn extract_first_img_src(html: &str, base_url: Option<&str>) -> Option<String> {
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let rel_lt = html[i..].find('<')?;
        i += rel_lt;
        let tag_start = i + 1;
        let mut j = tag_start;
        let mut in_quote: Option<u8> = None;
        while j < len {
            let b = bytes[j];
            if let Some(q) = in_quote {
                if b == q {
                    in_quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                in_quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        if j >= len {
            break;
        }
        let tag_end = j;
        i = j + 1;

        if !html.is_char_boundary(tag_start) || !html.is_char_boundary(tag_end) {
            continue;
        }
        let body = html[tag_start..tag_end].trim();
        let lower_prefix: String = body.chars().take(4).collect::<String>().to_ascii_lowercase();
        if !(lower_prefix.starts_with("img ") || lower_prefix.starts_with("img\t") || lower_prefix.starts_with("img\n")) {
            continue;
        }
        if let Some(src) = find_html_attr_value(body, "src") {
            let trimmed = src.trim();
            if trimmed.is_empty() || trimmed.starts_with("data:") {
                continue;
            }
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                return Some(trimmed.to_string());
            }
            if let Some(base) = base_url
                && let Ok(base_parsed) = url::Url::parse(base)
                && let Ok(joined) = base_parsed.join(trimmed)
                && matches!(joined.scheme(), "http" | "https")
            {
                return Some(joined.to_string());
            }
        }
    }
    None
}

fn find_html_attr_value(tag_body: &str, target_attr: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    let needle = format!("{target_attr}=");
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&needle) {
        let pos = search_from + rel;
        let boundary_ok = pos == 0
            || tag_body.as_bytes()[pos - 1].is_ascii_whitespace();
        let val_start = pos + needle.len();
        search_from = val_start;
        if !boundary_ok || val_start >= tag_body.len() || !tag_body.is_char_boundary(val_start) {
            continue;
        }
        let rest = tag_body[val_start..].trim_start();
        if let Some(after_q) = rest.strip_prefix('"') {
            if let Some(end) = after_q.find('"') {
                return Some(decode_html_entities(&after_q[..end]));
            }
        } else if let Some(after_q) = rest.strip_prefix('\'') {
            if let Some(end) = after_q.find('\'') {
                return Some(decode_html_entities(&after_q[..end]));
            }
        } else {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
                .unwrap_or(rest.len());
            if end > 0 {
                return Some(decode_html_entities(&rest[..end]));
            }
        }
    }
    None
}

/// Converts HTML fragments into clean, readable plain text (stripping `<script>`/`<style>`,
/// preserving paragraph/line breaks, decoding HTML entities, and collapsing excess whitespace).
pub fn html_to_plain_text(html: &str) -> String {
    if html.trim().is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(html.len());
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut skip_tag: Option<&'static str> = None;

    while i < len {
        if bytes[i] == b'<' {
            let tag_start = i + 1;
            let starts_tag_like = tag_start < len
                && (bytes[tag_start].is_ascii_alphabetic()
                    || matches!(bytes[tag_start], b'/' | b'!' | b'?'));
            if !starts_tag_like {
                if skip_tag.is_none() {
                    out.push('<');
                }
                i += 1;
                continue;
            }
            let mut j = tag_start;
            let mut in_quote: Option<u8> = None;
            while j < len {
                let b = bytes[j];
                if let Some(q) = in_quote {
                    if b == q {
                        in_quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    in_quote = Some(b);
                } else if b == b'>' {
                    break;
                }
                j += 1;
            }
            if j >= len {
                // No closing `>` exists anywhere in the remainder; emit tail verbatim in O(N).
                if skip_tag.is_none()
                    && let Some(tail) = html.get(i..)
                {
                    out.push_str(tail);
                }
                break;
            }
            let tag_end = j;
            i = j + 1;

            if !html.is_char_boundary(tag_start) || !html.is_char_boundary(tag_end) {
                continue;
            }
            let raw_tag = html[tag_start..tag_end].trim();
            let is_closing = raw_tag.starts_with('/');
            let name_part = raw_tag.trim_start_matches('/').trim_end_matches('/');
            let tag_name = name_part
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if let Some(skip) = skip_tag {
                if is_closing && tag_name == skip {
                    skip_tag = None;
                }
                continue;
            }

            if !is_closing {
                match tag_name.as_str() {
                    "script" => {
                        skip_tag = Some("script");
                        continue;
                    }
                    "style" => {
                        skip_tag = Some("style");
                        continue;
                    }
                    "br" => out.push('\n'),
                    "li" => {
                        if !out.ends_with('\n') && !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str("• ");
                    }
                    "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote"
                    | "pre" | "tr"
                        if !out.ends_with('\n') && !out.is_empty() =>
                    {
                        out.push('\n');
                    }
                    _ => {}
                }
            } else {
                match tag_name.as_str() {
                    "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                    | "blockquote" | "pre" | "tr"
                        if !out.ends_with('\n') && !out.is_empty() =>
                    {
                        out.push('\n');
                    }
                    _ => {}
                }
            }
        } else {
            let next_lt = html[i..].find('<').map(|rel| i + rel).unwrap_or(len);
            if skip_tag.is_none()
                && html.is_char_boundary(i)
                && html.is_char_boundary(next_lt)
            {
                let decoded = decode_html_entities(&html[i..next_lt]);
                out.push_str(&decoded);
            }
            i = next_lt;
        }
    }

    // Normalize whitespace per line and collapse >2 consecutive newlines.
    let mut normalized = String::with_capacity(out.len());
    let mut blank_run = 0usize;
    for line in out.lines() {
        let collapsed: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            if !normalized.is_empty() && blank_run == 0 {
                normalized.push('\n');
                blank_run += 1;
            }
        } else {
            if !normalized.is_empty() {
                normalized.push('\n');
            }
            normalized.push_str(&collapsed);
            blank_run = 0;
        }
    }
    normalized.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn test_html_to_plain_text_strips_scripts_and_preserves_breaks() {
        let html = r#"<style>body{color:red}</style><p>Hello &amp; <b>world</b>!</p><script>alert(1)</script><p>Second<br/>line</p><ul><li>Item 1</li><li>Item 2</li></ul>"#;
        let text = html_to_plain_text(html);
        assert!(text.contains("Hello & world!"));
        assert!(text.contains("Second\nline"));
        assert!(text.contains("• Item 1"));
        assert!(text.contains("• Item 2"));
        assert!(!text.contains("alert"));
        assert!(!text.contains("color:red"));
    }

    #[test]
    fn test_extract_first_img_src_resolves_relative() {
        let html = r#"<p>Lead <img alt="pic" src="/images/hero.png"></p>"#;
        let url = extract_first_img_src(html, Some("https://example.com/posts/1"));
        assert_eq!(url.as_deref(), Some("https://example.com/images/hero.png"));
    }

    #[test]
    fn test_parse_rss2_atom_and_json_feed() {
        let rss = br#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test RSS</title>
    <link>https://example.com/</link>
    <description>RSS feed description</description>
    <item>
      <guid>item-1</guid>
      <title>First Post</title>
      <link>https://example.com/1</link>
      <description>&lt;p&gt;Hello &lt;img src=&quot;https://example.com/a.jpg&quot;/&gt;&lt;/p&gt;</description>
    </item>
  </channel>
</rss>"#;
        let (feed, entries) = parse_feed_bytes("https://example.com/rss.xml", rss, 1_700_000_000)
            .expect("parse rss");
        assert_eq!(feed.title, "Test RSS");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "First Post");
        assert_eq!(entries[0].summary, "Hello");
        assert_eq!(
            entries[0].media_url.as_deref(),
            Some("https://example.com/a.jpg")
        );

        let atom = br#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Test Atom</title>
  <id>urn:uuid:feed</id>
  <entry>
    <title>Atom Entry</title>
    <id>urn:uuid:e1</id>
    <link href="https://example.com/atom/1"/>
    <summary>Atom summary text</summary>
  </entry>
</feed>"#;
        let (atom_feed, atom_entries) =
            parse_feed_bytes("https://example.com/atom.xml", atom, 1_700_000_000)
                .expect("parse atom");
        assert_eq!(atom_feed.title, "Test Atom");
        assert_eq!(atom_entries.len(), 1);
        assert_eq!(atom_entries[0].summary, "Atom summary text");

        let json_feed = br#"{
  "version": "https://jsonfeed.org/version/1.1",
  "title": "Test JSON Feed",
  "home_page_url": "https://example.com/",
  "items": [
    {
      "id": "jf-1",
      "url": "https://example.com/jf/1",
      "title": "JSON Entry",
      "content_text": "Plain text body"
    }
  ]
}"#;
        let (jf, jf_entries) =
            parse_feed_bytes("https://example.com/feed.json", json_feed, 1_700_000_000)
                .expect("parse json feed");
        assert_eq!(jf.title, "Test JSON Feed");
        assert_eq!(jf_entries.len(), 1);
        assert_eq!(jf_entries[0].content_text, "Plain text body");
    }

    #[tokio::test]
    async fn test_fetch_feed_sandbox_blocks_remote_and_autodiscovers_loopback() {
        let client = RssClient::new(50, true);
        let blocked = client
            .fetch_feed("https://example.com/feed.xml", "scry-test")
            .await;
        assert!(matches!(blocked, Err(RssClientError::SandboxBlocked(_))));

        // Spin up local loopback server serving HTML homepage + /feed.xml
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 2048];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    if first_line.contains("GET /feed.xml") {
                        let body = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Local Feed</title><item><guid>g1</guid><title>Local Entry</title><description>From loopback</description></item></channel></rss>"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else {
                        let body = r#"<!doctype html><html><head><link rel="alternate" type="application/rss+xml" href="/feed.xml"></head><body>Hi</body></html>"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    }
                }
            }
        });

        let homepage_url = format!("http://{addr}/");
        let (feed, entries) = client
            .fetch_feed(&homepage_url, "scry-test")
            .await
            .expect("autodiscover loopback feed");
        assert_eq!(feed.title, "Local Feed");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Local Entry");
        let _ = server.await;
    }

    #[tokio::test]
    async fn test_set_sandboxed_live_blocks_loopback_redirect_to_remote_host() {
        let mut client = RssClient::new(50, false);
        assert!(!client.is_sandboxed());
        client.set_sandboxed(true);
        assert!(client.is_sandboxed());

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let resp = "HTTP/1.1 302 Found\r\nLocation: https://example.com/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let redirect_url = format!("http://{addr}/redirect");
        let err = client
            .fetch_feed(&redirect_url, "scry-test")
            .await
            .expect_err("redirect to non-loopback host must be blocked after set_sandboxed(true)");
        match err {
            RssClientError::Network(msg) => {
                assert!(
                    msg.contains("error following redirect")
                        || msg.contains("redirect blocked outside loopback in sandboxed mode"),
                    "unexpected network error message: {msg}"
                );
            }
            other => panic!("expected Network error from blocked redirect, got {other:?}"),
        }
        let _ = server.await;
    }

    #[test]
    fn html_to_plain_text_preserves_plain_text_less_than_comparisons_and_unclosed_angle() {
        assert_eq!(
            html_to_plain_text("a < b && c > d"),
            "a < b && c > d"
        );
        assert_eq!(
            html_to_plain_text("Price < 10 dollars and <b>bold</b>"),
            "Price < 10 dollars and bold"
        );
        assert_eq!(
            html_to_plain_text("unclosed <tag without end keeps text"),
            "unclosed <tag without end keeps text"
        );
    }

    #[tokio::test]
    async fn fetch_media_bytes_sends_image_accept_and_rejects_html_200() {
        let client = RssClient::new(50, true);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            let mut captured = String::new();
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                if let Ok(n) = sock.read(&mut buf).await {
                    captured = String::from_utf8_lossy(&buf[..n]).to_string();
                }
                let body = "<!DOCTYPE html><html><body>blocked</body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
            captured
        });

        let url = format!("http://{addr}/img.png");
        let err = client
            .fetch_media_bytes(&url, "scry-test")
            .await
            .expect_err("HTML 200 media response must be rejected");
        assert!(err.contains("Rejected HTML response"), "unexpected err: {err}");
        let req = server.await.expect("server join");
        assert!(
            req.to_ascii_lowercase().contains("accept: image/webp,image/png"),
            "expected image Accept header, got: {req}"
        );
    }
}
