//! Rate-limited RSS 2.0 / Atom 1.0 / JSON Feed 1.1 HTTP client built on `reqwest` (rustls),
//! `feed-rs`, [`EndpointRateLimiter`], and HTML `<link rel="alternate">` autodiscovery.

use std::sync::Arc;
use std::time::Duration;

use scry_core::decode_html_entities;
pub use scry_plugin_sdk::http::is_loopback_url;
use scry_plugin_sdk::http::{
    OriginHttpSession, PublicFetchOptions, apply_rate_limit_backoff,
    fetch_public_url_bytes_with_redirects, log_http_error, log_http_request, log_http_response,
};
use scry_plugin_sdk::rate_limiter::{
    EndpointBucketConfig, EndpointRateLimitConfig, EndpointRateLimiter, RequestPriority,
};

const MAX_RSS_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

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
    session: OriginHttpSession,
}

impl RssClient {
    pub fn new(request_min_interval_ms: u64, is_sandboxed: bool) -> Self {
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
        let session = OriginHttpSession::new(
            "rss",
            Some(Duration::from_secs(20)),
            limiter,
            None,
            is_sandboxed,
        );

        Self { session }
    }

    pub fn set_sandboxed(&mut self, is_sandboxed: bool) {
        self.session.set_sandboxed(is_sandboxed);
    }

    pub fn is_sandboxed(&self) -> bool {
        self.session.is_sandboxed()
    }

    pub fn set_proxy_policy(&self, policy: &scry_core::ProxyPolicy) -> Result<(), String> {
        self.session.set_proxy_policy(policy)
    }

    pub fn proxy_policy(&self) -> scry_core::ProxyPolicy {
        self.session.proxy_policy()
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
        self.session.rate_limiter().update_config(cfg);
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
        if self.is_sandboxed() && !is_loopback_url(url) {
            return Err(RssClientError::SandboxBlocked(format!(
                "Outbound rss request to '{url}' blocked in sandboxed mode"
            )));
        }
        let bucket = Self::host_bucket(url);
        self.session
            .rate_limiter()
            .acquire(&bucket, RequestPriority::Interactive)
            .await;

        let proxy = self.proxy_policy();
        let extra_headers = vec![
            (
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static(RSS_ACCEPT_HEADER),
            ),
            (
                reqwest::header::ACCEPT_LANGUAGE,
                reqwest::header::HeaderValue::from_static("en-US,en;q=0.9"),
            ),
        ];
        let effective_ua = if user_agent.trim().is_empty() {
            scry_core::DEFAULT_SHELL_USER_AGENT
        } else {
            user_agent.trim()
        };
        let opts = PublicFetchOptions {
            max_hops: 5,
            max_bytes: MAX_RSS_RESPONSE_BYTES,
            timeout: Duration::from_secs(20),
            label: context,
            proxy: &proxy,
            user_agent: Some(effective_ua),
            extra_headers,
            is_sandboxed: self.is_sandboxed(),
        };

        let started = std::time::Instant::now();
        log_http_request("rss", "GET", url, context);
        let resp = match fetch_public_url_bytes_with_redirects(url, &opts).await {
            Ok(r) => r,
            Err(msg) => {
                log_http_error("rss", "GET", url, &msg);
                let lower = msg.to_ascii_lowercase();
                if lower.contains("sandboxed mode") || lower.contains("blocked outside loopback") {
                    return Err(RssClientError::SandboxBlocked(msg));
                }
                return Err(RssClientError::Network(msg));
            }
        };

        log_http_response(
            "rss",
            "GET",
            &resp.final_url,
            resp.status,
            started.elapsed().as_millis(),
            resp.bytes.len(),
        );

        if matches!(resp.status, 429 | 503) {
            let applied = apply_rate_limit_backoff(
                self.session.rate_limiter(),
                &bucket,
                resp.status,
                resp.retry_after.as_deref(),
                None,
            );
            let secs = applied.map(|d| d.as_secs().max(1)).unwrap_or(10);
            return Err(RssClientError::RateLimited {
                retry_after_secs: secs,
                message: format!("HTTP {} rate-limited (retry after {secs}s)", resp.status),
            });
        }

        if !(200..300).contains(&resp.status) {
            return Err(RssClientError::Network(format!(
                "HTTP {} for {}",
                resp.status, resp.final_url
            )));
        }

        self.session.rate_limiter().record_success(&bucket);

        Ok((
            resp.final_url,
            resp.content_type,
            resp.etag,
            resp.last_modified,
            resp.bytes,
        ))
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
        if self.is_sandboxed() && !is_loopback_url(url) {
            return Err(format!(
                "Outbound rss media request to '{url}' blocked in sandboxed mode"
            ));
        }
        let bucket = Self::host_bucket(url);
        self.session
            .rate_limiter()
            .acquire(&bucket, RequestPriority::Background)
            .await;
        let proxy = self.proxy_policy();
        let effective_ua = if user_agent.trim().is_empty() {
            scry_core::DEFAULT_SHELL_USER_AGENT
        } else {
            user_agent.trim()
        };
        let opts = PublicFetchOptions {
            max_hops: 5,
            max_bytes: 64 * 1024 * 1024,
            timeout: Duration::from_secs(20),
            label: "rss_media",
            proxy: &proxy,
            user_agent: Some(effective_ua),
            extra_headers: vec![(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static(
                    scry_plugin_sdk::http::IMAGE_ACCEPT_HEADER,
                ),
            )],
            is_sandboxed: self.is_sandboxed(),
        };
        let started = std::time::Instant::now();
        log_http_request("rss", "GET", url, "media");
        let resp = fetch_public_url_bytes_with_redirects(url, &opts)
            .await
            .inspect_err(|msg| log_http_error("rss", "GET", url, msg))?;
        log_http_response(
            "rss",
            "GET",
            &resp.final_url,
            resp.status,
            started.elapsed().as_millis(),
            resp.bytes.len(),
        );
        if !(200..300).contains(&resp.status) {
            return Err(format!("HTTP {} for RSS media {url}", resp.status));
        }
        let is_html_ct = resp.content_type.as_deref().is_some_and(|ct| {
            let lower = ct.to_ascii_lowercase();
            lower.starts_with("text/html") || lower.starts_with("application/xhtml")
        });
        let bytes = resp.bytes;
        if is_html_ct {
            return Err(format!("Rejected HTML response for RSS media {url}"));
        }
        scry_plugin_sdk::verified_io::verify_media_payload(&bytes, None)
            .map_err(|e| format!("Rejected invalid RSS media payload for {url}: {e}"))?;
        Ok(bytes)
    }
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let prefix_len = bytes.len().min(2048);
    let prefix = String::from_utf8_lossy(&bytes[..prefix_len]).to_ascii_lowercase();
    prefix.contains("<html") || prefix.contains("<!doctype html") || prefix.contains("<head")
}

fn sanitize_http_url(raw: &str, base_url: Option<&str>) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
            return Some(parsed.to_string());
        }
        return None;
    }
    let base = base_url?;
    let base_parsed = url::Url::parse(base).ok()?;
    let joined = base_parsed.join(trimmed).ok()?;
    if matches!(joined.scheme(), "http" | "https") && joined.host_str().is_some() {
        Some(joined.to_string())
    } else {
        None
    }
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
        .and_then(|l| sanitize_http_url(&l.href, Some(feed_url)));

    let description = parsed
        .description
        .as_ref()
        .map(|d| html_to_plain_text(&d.content))
        .filter(|s| !s.is_empty());

    let icon_url = parsed
        .icon
        .as_ref()
        .and_then(|i| sanitize_http_url(&i.uri, Some(feed_url)))
        .or_else(|| {
            parsed
                .logo
                .as_ref()
                .and_then(|l| sanitize_http_url(&l.uri, Some(feed_url)))
        });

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
            .and_then(|l| sanitize_http_url(&l.href, Some(base_for_rel)));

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
            .and_then(|a| a.name.as_deref())
            .map(|n| n.trim().to_string())
            .filter(|s| !s.is_empty());

        let published_ts = item
            .published
            .as_ref()
            .or(item.updated.as_ref())
            .map(|dt| dt.timestamp().as_second());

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
                if (mime_ok || is_image_url(&s))
                    && let Some(safe) = sanitize_http_url(&s, Some(base_url))
                {
                    return Some(safe);
                }
            }
        }
        if let Some(thumb) = media.thumbnails.first()
            && let Some(safe) = sanitize_http_url(&thumb.image.uri, Some(base_url))
        {
            return Some(safe);
        }
    }

    // 2. RSS/Atom enclosures (`rel="enclosure"`)
    for link in &entry.links {
        if link.rel.as_deref() == Some("enclosure") {
            let mime_ok = link.media_type.as_deref().is_some_and(is_image_mime);
            if (mime_ok || is_image_url(&link.href))
                && let Some(safe) = sanitize_http_url(&link.href, Some(base_url))
            {
                return Some(safe);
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

enum HtmlWalkStep<'a> {
    Element(scraper::ElementRef<'a>),
    Text(&'a str),
    EndBlock,
}

fn walk_html_element_to_plain_text(root: scraper::ElementRef<'_>, out: &mut String) {
    let mut stack: Vec<HtmlWalkStep<'_>> = Vec::with_capacity(64);
    stack.push(HtmlWalkStep::Element(root));
    while let Some(step) = stack.pop() {
        match step {
            HtmlWalkStep::Text(text) => out.push_str(text),
            HtmlWalkStep::EndBlock => {
                if !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
            }
            HtmlWalkStep::Element(el) => {
                let tag = el.value().name();
                if tag.eq_ignore_ascii_case("script") || tag.eq_ignore_ascii_case("style") {
                    continue;
                }
                if tag.eq_ignore_ascii_case("br") {
                    out.push('\n');
                    continue;
                }
                let is_block = matches!(
                    tag.to_ascii_lowercase().as_str(),
                    "p" | "div"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "blockquote"
                        | "pre"
                        | "tr"
                );
                let is_li = tag.eq_ignore_ascii_case("li");
                if is_li {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("• ");
                } else if is_block && !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
                if is_block || is_li {
                    stack.push(HtmlWalkStep::EndBlock);
                }
                let start_len = stack.len();
                for child in el.children() {
                    if let Some(child_el) = scraper::ElementRef::wrap(child) {
                        stack.push(HtmlWalkStep::Element(child_el));
                    } else if let scraper::Node::Text(t) = child.value() {
                        stack.push(HtmlWalkStep::Text(&t.text));
                    }
                }
                stack[start_len..].reverse();
            }
        }
    }
}

/// Converts HTML fragments into clean, readable plain text (stripping `<script>`/`<style>`,
/// preserving paragraph/line breaks, decoding HTML entities via `scraper`/`html5ever`, and
/// collapsing excess whitespace).
pub fn html_to_plain_text(html: &str) -> String {
    if html.trim().is_empty() {
        return String::new();
    }
    // Preserve an unclosed trailing `<tag ...` (no `>` anywhere after `<`) as literal text
    // instead of letting HTML5's EOF-in-tag-name state drop it.
    let prepared: std::borrow::Cow<'_, str> = if let Some(lt) = html.rfind('<')
        && !html[lt..].contains('>')
    {
        let mut s = String::with_capacity(html.len() + 3);
        s.push_str(&html[..lt]);
        s.push_str("&lt;");
        s.push_str(&html[lt + 1..]);
        std::borrow::Cow::Owned(s)
    } else {
        std::borrow::Cow::Borrowed(html)
    };
    let frag = scraper::Html::parse_fragment(&prepared);
    let mut out = String::with_capacity(html.len());
    walk_html_element_to_plain_text(frag.root_element(), &mut out);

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
    fn test_html_to_plain_text_caps_deeply_nested_html_without_stack_overflow() {
        let depth = 5_000;
        let mut html = String::with_capacity(depth * 11 + 32);
        html.push_str("<p>outer</p>");
        for _ in 0..depth {
            html.push_str("<div>");
        }
        html.push_str("deep text");
        for _ in 0..depth {
            html.push_str("</div>");
        }
        let text = html_to_plain_text(&html);
        assert!(text.contains("outer"));
        assert!(
            text.contains("deep text"),
            "explicit heap worklist must preserve deeply nested text without stack overflow"
        );

        // 100-level nested newsletter HTML must preserve inner text (not truncated at depth 64).
        let mut newsletter = String::new();
        for _ in 0..100 {
            newsletter.push_str("<div>");
        }
        newsletter.push_str("newsletter inner body");
        for _ in 0..100 {
            newsletter.push_str("</div>");
        }
        let nl_text = html_to_plain_text(&newsletter);
        assert_eq!(nl_text, "newsletter inner body");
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
            RssClientError::SandboxBlocked(msg) => {
                assert!(
                    msg.contains("redirect blocked outside loopback in sandboxed mode"),
                    "unexpected sandbox error message: {msg}"
                );
            }
            other => panic!("expected SandboxBlocked error from blocked redirect, got {other:?}"),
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

    #[test]
    fn parse_feed_bytes_rejects_non_http_schemes_in_links_and_media() {
        let rss = br#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Untrusted Feed</title>
    <link>JavaScript:alert(1)</link>
    <image><url>file:///etc/passwd</url><title>icon</title><link>scry://settings</link></image>
    <item>
      <guid>evil-1</guid>
      <title>Evil Link</title>
      <link>JavaScript:alert(1)</link>
      <enclosure url="file:///etc/passwd" type="image/png" length="123" />
    </item>
    <item>
      <guid>evil-2</guid>
      <title>Scry Link</title>
      <link>scry://settings</link>
      <description>&lt;img src=&quot;file:///etc/passwd&quot;/&gt;</description>
    </item>
    <item>
      <guid>evil-3</guid>
      <title>File Link</title>
      <link>file:///etc/passwd</link>
    </item>
  </channel>
</rss>"#;
        let (feed, entries) = parse_feed_bytes("https://example.com/rss.xml", rss, 1_700_000_000)
            .expect("parse untrusted rss");
        assert_eq!(feed.site_url, None, "site_url must reject JavaScript:");
        assert_eq!(feed.icon_url, None, "icon_url must reject file:///");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].link, None, "entry link must reject JavaScript:");
        assert_eq!(entries[0].media_url, None, "enclosure must reject file:///");
        assert_eq!(entries[1].link, None, "entry link must reject scry://");
        assert_eq!(entries[1].media_url, None, "img src must reject file:///");
        assert_eq!(entries[2].link, None, "entry link must reject file:///");
    }

    #[tokio::test]
    async fn rss_client_rejects_loopback_and_private_ip_when_unsandboxed() {
        let client = RssClient::new(50, false);
        let err = client
            .fetch_feed("http://127.0.0.1:8080/feed.xml", "scry-test")
            .await
            .expect_err("unsandboxed RSS fetch must reject loopback IP");
        assert!(matches!(err, RssClientError::Network(_)), "got: {err:?}");

        let media_err = client
            .fetch_media_bytes("http://169.254.169.254/latest/meta-data/", "scry-test")
            .await
            .expect_err("unsandboxed RSS media fetch must reject link-local IP");
        assert!(
            media_err.contains("blocked"),
            "expected blocked SSRF error, got: {media_err}"
        );
    }

    #[tokio::test]
    async fn rss_client_empty_user_agent_falls_back_to_default_and_maps_sandbox_redirect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let srv = tokio::spawn(async move {
            // Request 1: feed fetch checking default User-Agent
            let (mut s1, _) = listener.accept().await.expect("accept 1");
            let mut buf = [0u8; 4096];
            let n = s1.read(&mut buf).await.unwrap_or(0);
            let req1 = String::from_utf8_lossy(&buf[..n]).into_owned();
            let rss = br#"<?xml version="1.0"?><rss version="2.0"><channel><title>UA</title></channel></rss>"#;
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                rss.len()
            );
            let _ = s1.write_all(hdr.as_bytes()).await;
            let _ = s1.write_all(rss).await;

            // Request 2: redirect outside loopback in sandboxed mode
            let (mut s2, _) = listener.accept().await.expect("accept 2");
            let mut buf2 = [0u8; 4096];
            let _ = s2.read(&mut buf2).await;
            let _ = s2
                .write_all(
                    b"HTTP/1.1 302 Found\r\nLocation: https://example.com/feed.xml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            req1
        });

        let client = RssClient::new(50, true);
        let feed_url = format!("http://{addr}/feed.xml");
        let (feed, _) = client
            .fetch_feed(&feed_url, "   ")
            .await
            .expect("feed with empty user_agent must succeed");
        assert_eq!(feed.title, "UA");

        let redir_url = format!("http://{addr}/redir");
        let err = client
            .fetch_feed(&redir_url, "")
            .await
            .expect_err("redirect outside loopback in sandbox must fail");
        assert!(
            matches!(err, RssClientError::SandboxBlocked(_)),
            "sandboxed redirect rejection must map to SandboxBlocked, got: {err:?}"
        );

        let captured_req = srv.await.expect("srv join");
        let expected_ua_line = format!("user-agent: {}", scry_core::DEFAULT_SHELL_USER_AGENT).to_ascii_lowercase();
        assert!(
            captured_req
                .lines()
                .any(|l| l.to_ascii_lowercase().trim() == expected_ua_line),
            "expected DEFAULT_USER_AGENT header when user_agent is empty, got:\n{captured_req}"
        );
    }
}
