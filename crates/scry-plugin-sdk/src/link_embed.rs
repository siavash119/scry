//! Cookieless, proxy-routed, rate-limited [`LinkEmbedService`] for resolving YouTube and X
//! inline link preview cards (`oEmbed` metadata + YouTube `mqdefault.jpg` thumbnails) backed by
//! a bounded TTL rolling `<data_dir>/embed_cache/` (and strictly in-memory when `is_private`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use scry_core::{
    LinkEmbedData, LinkEmbedKey, LinkEmbedProvider, MediaKey, ProxyPolicy, decode_html_entities,
};
use serde::{Deserialize, Serialize};

use crate::http::{
    IMAGE_ACCEPT_HEADER, apply_rate_limit_backoff, build_public_cookieless_client_with_proxy,
    log_http_error, log_http_request, log_http_response, read_response_bytes_capped,
};
use crate::rate_limiter::{
    EndpointBucketConfig, EndpointRateLimitConfig, EndpointRateLimiter, RequestPriority,
};
use crate::verified_io::{sha256_hex, verify_media_payload, write_atomic_0600};

/// Default TTL (`24 hours`) for cached `LinkEmbed` metadata and thumbnails.
pub const DEFAULT_EMBED_CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// Default maximum entry count in the rolling `<data_dir>/embed_cache/` and private RAM cache.
pub const DEFAULT_EMBED_CACHE_MAX_ENTRIES: usize = 512;

/// Default HTTP request timeout for oEmbed and thumbnail fetches.
pub const DEFAULT_EMBED_HTTP_TIMEOUT: Duration = Duration::from_secs(12);

/// Hard byte cap (`64 KiB`) on oEmbed JSON responses.
pub const MAX_OEMBED_JSON_BYTES: usize = 64 * 1024;

/// Hard byte cap (`2 MiB`) on embed thumbnail image responses.
pub const MAX_EMBED_THUMB_BYTES: usize = 2 * 1024 * 1024;

/// Rate-limiter bucket for YouTube oEmbed and thumbnail fetches.
pub const EMBED_YOUTUBE_BUCKET: &str = "embed:youtube";

/// Rate-limiter bucket for X oEmbed fetches.
pub const EMBED_X_BUCKET: &str = "embed:x";

/// Default production YouTube oEmbed origin.
pub const DEFAULT_YOUTUBE_OEMBED_BASE: &str = "https://www.youtube.com";

/// Default production YouTube thumbnail CDN origin.
pub const DEFAULT_YOUTUBE_THUMB_BASE: &str = "https://i.ytimg.com";

/// Default production X oEmbed origin (`publish.x.com` directly avoids the `publish.twitter.com` 301).
pub const DEFAULT_X_OEMBED_BASE: &str = "https://publish.x.com";

/// Configurable upstream endpoint bases for [`LinkEmbedService`] (overrideable for loopback HTTP tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkEmbedEndpoints {
    pub youtube_oembed_base: String,
    pub youtube_thumb_base: String,
    pub x_oembed_base: String,
    pub allow_loopback_http: bool,
}

impl Default for LinkEmbedEndpoints {
    fn default() -> Self {
        Self {
            youtube_oembed_base: DEFAULT_YOUTUBE_OEMBED_BASE.to_string(),
            youtube_thumb_base: DEFAULT_YOUTUBE_THUMB_BASE.to_string(),
            x_oembed_base: DEFAULT_X_OEMBED_BASE.to_string(),
            allow_loopback_http: false,
        }
    }
}

/// Configuration for [`LinkEmbedService`].
#[derive(Debug, Clone)]
pub struct LinkEmbedServiceConfig {
    pub cache_dir: Option<PathBuf>,
    pub ttl: Duration,
    pub max_entries: usize,
    pub timeout: Duration,
    pub endpoints: LinkEmbedEndpoints,
    pub rate_limiter: EndpointRateLimiter,
}

impl LinkEmbedServiceConfig {
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        Self {
            cache_dir,
            ttl: DEFAULT_EMBED_CACHE_TTL,
            max_entries: DEFAULT_EMBED_CACHE_MAX_ENTRIES,
            timeout: DEFAULT_EMBED_HTTP_TIMEOUT,
            endpoints: LinkEmbedEndpoints::default(),
            rate_limiter: default_embed_rate_limiter(),
        }
    }
}

fn default_embed_rate_limiter() -> EndpointRateLimiter {
    let mut cfg = EndpointRateLimitConfig::default();
    let bucket_cfg = EndpointBucketConfig::new(Duration::from_millis(250)).with_burst(4);
    cfg.bucket_overrides
        .insert(EMBED_YOUTUBE_BUCKET.to_string(), bucket_cfg);
    cfg.bucket_overrides
        .insert(EMBED_X_BUCKET.to_string(), bucket_cfg);
    EndpointRateLimiter::new(cfg)
}

#[derive(Debug, Clone)]
struct CachedEmbedEntry {
    fetched_at_secs: u64,
    last_used_seq: u64,
    data: LinkEmbedData,
}

#[derive(Debug, Default)]
struct EmbedMemCache {
    next_seq: u64,
    entries: HashMap<String, CachedEmbedEntry>,
}

impl EmbedMemCache {
    fn get_fresh(&mut self, cache_key: &str, now_secs: u64, ttl_secs: u64) -> Option<LinkEmbedData> {
        let is_expired = self
            .entries
            .get(cache_key)
            .is_some_and(|e| now_secs.saturating_sub(e.fetched_at_secs) >= ttl_secs);
        if is_expired {
            self.entries.remove(cache_key);
            return None;
        }
        let seq = self.next_seq.wrapping_add(1);
        self.next_seq = seq;
        if let Some(entry) = self.entries.get_mut(cache_key) {
            entry.last_used_seq = seq;
            Some(entry.data.clone())
        } else {
            None
        }
    }

    fn peek_fresh(&self, cache_key: &str, now_secs: u64, ttl_secs: u64) -> Option<LinkEmbedData> {
        let entry = self.entries.get(cache_key)?;
        if now_secs.saturating_sub(entry.fetched_at_secs) >= ttl_secs {
            return None;
        }
        Some(entry.data.clone())
    }

    fn insert(
        &mut self,
        cache_key: String,
        data: LinkEmbedData,
        now_secs: u64,
        max_entries: usize,
    ) -> Vec<LinkEmbedData> {
        let seq = self.next_seq.wrapping_add(1);
        self.next_seq = seq;
        self.entries.insert(
            cache_key,
            CachedEmbedEntry {
                fetched_at_secs: now_secs,
                last_used_seq: seq,
                data,
            },
        );
        let cap = max_entries.max(1);
        let mut evicted = Vec::new();
        while self.entries.len() > cap {
            let oldest_key = self
                .entries
                .iter()
                .min_by_key(|(_, v)| (v.last_used_seq, v.fetched_at_secs))
                .map(|(k, _)| k.clone());
            let Some(k) = oldest_key else {
                break;
            };
            if let Some(removed) = self.entries.remove(&k) {
                evicted.push(removed.data);
            }
        }
        evicted
    }

    fn remove_by_stems(&mut self, evicted_stems: &[String]) {
        if evicted_stems.is_empty() {
            return;
        }
        let stem_set: HashSet<&str> = evicted_stems.iter().map(String::as_str).collect();
        self.entries
            .retain(|cache_key, _| !stem_set.contains(entry_stem(cache_key).as_str()));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskEmbedRecord {
    fetched_at_secs: u64,
    #[serde(default)]
    fetched_at_micros: u64,
    data: LinkEmbedData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thumb_filename: Option<String>,
}

#[derive(Debug)]
struct LinkEmbedServiceInner {
    cache_dir: Option<PathBuf>,
    ttl_secs: u64,
    max_entries: usize,
    timeout: Duration,
    endpoints: LinkEmbedEndpoints,
    rate_limiter: EndpointRateLimiter,
    disk_cache_lock: Arc<Mutex<()>>,
    public_mem: Mutex<EmbedMemCache>,
    private_mem: Mutex<EmbedMemCache>,
    private_thumbs: Mutex<HashMap<String, Arc<[u8]>>>,
    private_generation: AtomicU64,
}

/// Shared cookieless, proxy-routed, rate-limited service for resolving YouTube and X
/// [`LinkEmbedData`] previews.
#[derive(Clone, Debug)]
pub struct LinkEmbedService {
    inner: Arc<LinkEmbedServiceInner>,
}

impl LinkEmbedService {
    /// Creates a service backed by `cache_dir` (e.g. `<data_dir>/embed_cache/`) with default
    /// production endpoints, 24h TTL, and 512-entry rolling cap.
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        Self::with_config(LinkEmbedServiceConfig::new(cache_dir))
    }

    /// Creates a service with explicit configuration (endpoints, TTL, max entries, rate limiter).
    pub fn with_config(config: LinkEmbedServiceConfig) -> Self {
        Self {
            inner: Arc::new(LinkEmbedServiceInner {
                cache_dir: config.cache_dir,
                ttl_secs: config.ttl.as_secs().max(1),
                max_entries: config.max_entries.max(1),
                timeout: config.timeout,
                endpoints: config.endpoints,
                rate_limiter: config.rate_limiter,
                disk_cache_lock: Arc::new(Mutex::new(())),
                public_mem: Mutex::new(EmbedMemCache::default()),
                private_mem: Mutex::new(EmbedMemCache::default()),
                private_thumbs: Mutex::new(HashMap::new()),
                private_generation: AtomicU64::new(0),
            }),
        }
    }

    /// Non-blocking $O(1)$ in-memory cache lookup suitable for `view()` and `PostScreenshot`.
    ///
    /// Never performs disk I/O or network requests. When `is_private == true`, reads exclusively
    /// from the private in-memory cache.
    pub fn peek_cached(&self, key: &LinkEmbedKey, is_private: bool) -> Option<LinkEmbedData> {
        let now = unix_now_secs();
        let cache_key = key.cache_key();
        let guard = if is_private {
            lock_unpoisoned(&self.inner.private_mem)
        } else {
            lock_unpoisoned(&self.inner.public_mem)
        };
        guard.peek_fresh(&cache_key, now, self.inner.ttl_secs)
    }

    /// Returns RAM-only verified thumbnail bytes stored for a `PrivateTab` [`MediaKey::Ephemeral`].
    pub fn peek_private_thumbnail_bytes(&self, media_key: &MediaKey) -> Option<Arc<[u8]>> {
        let key_str = media_key.as_ephemeral_key()?;
        let guard = lock_unpoisoned(&self.inner.private_thumbs);
        guard.get(key_str).cloned()
    }

    /// Purges all RAM-only `PrivateTab` metadata and thumbnail bytes.
    pub fn clear_private_cache(&self) {
        self.inner.private_generation.fetch_add(1, Ordering::AcqRel);
        let mut mem = lock_unpoisoned(&self.inner.private_mem);
        let mut thumbs = lock_unpoisoned(&self.inner.private_thumbs);
        mem.entries.clear();
        thumbs.clear();
    }

    /// Resolves `key` using the interactive priority lane, checking in-memory cache, rolling disk
    /// cache (skipped when `is_private == true`), and finally coalesced cookieless HTTP fetches.
    pub async fn resolve(
        &self,
        key: &LinkEmbedKey,
        is_private: bool,
        proxy: &ProxyPolicy,
    ) -> Result<LinkEmbedData, String> {
        self.resolve_with_priority(key, is_private, proxy, RequestPriority::Interactive)
            .await
    }

    /// Resolves `key` with an explicit [`RequestPriority`] lane (`Interactive` for click-to-load,
    /// `Background` for auto-load).
    pub async fn resolve_with_priority(
        &self,
        key: &LinkEmbedKey,
        is_private: bool,
        proxy: &ProxyPolicy,
        priority: RequestPriority,
    ) -> Result<LinkEmbedData, String> {
        let cache_key = key.cache_key();
        let now = unix_now_secs();

        // 1. In-memory cache hit check (strictly partitioned by `is_private`).
        {
            let mut guard = if is_private {
                lock_unpoisoned(&self.inner.private_mem)
            } else {
                lock_unpoisoned(&self.inner.public_mem)
            };
            if let Some(hit) = guard.get_fresh(&cache_key, now, self.inner.ttl_secs) {
                return Ok(hit);
            }
        }

        // 2. Rolling disk cache check (NEVER read or write disk when `is_private == true`).
        if !is_private && let Some(cache_dir) = self.inner.cache_dir.clone() {
            let ck = cache_key.clone();
            let ttl_secs = self.inner.ttl_secs;
            let disk_lock = Arc::clone(&self.inner.disk_cache_lock);
            let disk_hit = tokio::task::spawn_blocking(move || {
                let _guard = lock_unpoisoned(&disk_lock);
                read_disk_cache_entry(&cache_dir, &ck, now, ttl_secs)
            })
            .await
            .ok()
            .flatten();
            if let Some(data) = disk_hit {
                let mut guard = lock_unpoisoned(&self.inner.public_mem);
                guard.insert(cache_key, data.clone(), now, self.inner.max_entries);
                return Ok(data);
            }
        }

        // 3. Coalesced cookieless, proxy-routed, rate-limited upstream fetch.
        let captured_gen = self.inner.private_generation.load(Ordering::Acquire);
        let bucket = match key.provider {
            LinkEmbedProvider::YouTube => EMBED_YOUTUBE_BUCKET,
            LinkEmbedProvider::X => EMBED_X_BUCKET,
        };
        let coalesce_key = if is_private {
            format!("priv:{captured_gen}:{cache_key}")
        } else {
            format!("pub:{cache_key}")
        };
        let svc = self.clone();
        let owned_key = key.clone();
        let owned_proxy = proxy.clone();
        self.inner
            .rate_limiter
            .coalesce(bucket, &coalesce_key, priority, move |inflight| async move {
                svc.inner
                    .rate_limiter
                    .acquire_for_inflight(&inflight, priority)
                    .await;
                let fetched = match owned_key.provider {
                    LinkEmbedProvider::YouTube => {
                        svc.fetch_youtube(&owned_key, &owned_proxy).await?
                    }
                    LinkEmbedProvider::X => svc.fetch_x(&owned_key, &owned_proxy).await?,
                };
                svc.store_resolved(&owned_key, is_private, captured_gen, fetched)
                    .await
            })
            .await
    }

    async fn fetch_oembed_json(
        &self,
        url: &str,
        bucket: &str,
        context: &str,
        proxy: &ProxyPolicy,
    ) -> Result<Vec<u8>, String> {
        let label = if bucket == EMBED_YOUTUBE_BUCKET {
            "YouTube oEmbed"
        } else {
            "X oEmbed"
        };
        let client = build_public_cookieless_client_with_proxy(
            url,
            self.inner.timeout,
            self.inner.endpoints.allow_loopback_http,
            context,
            proxy,
        )
        .await?;

        log_http_request("link_embed", "GET", url, context);
        let started = std::time::Instant::now();
        let resp = client.get(url).send().await.map_err(|e| {
            let msg = format!("{label} request failed: {e}");
            log_http_error("link_embed", "GET", url, &msg);
            msg
        })?;

        let status = resp.status();
        let retry_after = header_str(resp.headers(), "retry-after");
        if matches!(status.as_u16(), 429 | 503) {
            apply_rate_limit_backoff(
                &self.inner.rate_limiter,
                bucket,
                status.as_u16(),
                retry_after.as_deref(),
                None,
            );
        }
        // Note: reqwest client has no cookie_store enabled, so all `Set-Cookie` headers are ignored.
        let body = read_response_bytes_capped(resp, MAX_OEMBED_JSON_BYTES, label).await?;
        log_http_response(
            "link_embed",
            "GET",
            url,
            status.as_u16(),
            started.elapsed().as_millis(),
            body.len(),
        );

        // Must check HTTP 200 OK before JSON parsing (YouTube returns 404 plain text, X returns HTML).
        if status != reqwest::StatusCode::OK {
            return Err(format!("{label} returned HTTP {}", status.as_u16()));
        }
        self.inner.rate_limiter.record_success(bucket);
        Ok(body)
    }

    async fn fetch_youtube(
        &self,
        key: &LinkEmbedKey,
        proxy: &ProxyPolicy,
    ) -> Result<(LinkEmbedData, Option<(Vec<u8>, &'static str)>), String> {
        let base = self.inner.endpoints.youtube_oembed_base.trim_end_matches('/');
        let encoded_url = percent_encode_query_value(&key.canonical_url);
        let oembed_url = format!("{base}/oembed?url={encoded_url}&format=json");

        let body = self
            .fetch_oembed_json(&oembed_url, EMBED_YOUTUBE_BUCKET, "youtube_oembed", proxy)
            .await?;

        let payload: YouTubeOEmbedResponse = serde_json::from_slice(&body)
            .map_err(|e| format!("Invalid YouTube oEmbed JSON: {e}"))?;

        let thumb_base = self.inner.endpoints.youtube_thumb_base.trim_end_matches('/');
        let thumb_url = format!("{thumb_base}/vi/{}/mqdefault.jpg", key.item_id);
        let verified_thumb = self.fetch_youtube_thumbnail(&thumb_url, proxy).await;

        let data = LinkEmbedData {
            provider: LinkEmbedProvider::YouTube,
            canonical_url: key.canonical_url.clone(),
            display_url: key.canonical_url.clone(),
            title: payload.title.trim().to_string(),
            author_name: payload.author_name.trim().to_string(),
            author_handle: None,
            body_text: None,
            timestamp_label: None,
            thumbnail_url: verified_thumb.as_ref().map(|_| thumb_url),
            thumbnail_media_key: None,
        };

        Ok((data, verified_thumb))
    }

    /// Fetches `mqdefault.jpg` from `i.ytimg.com` (or configured test base).
    ///
    /// **CRITICAL:** Strictly checks `status == 200 OK` **BEFORE** `verify_media_payload` so
    /// `i.ytimg.com`'s valid 1,097-byte HTTP `404` grey placeholder JPEG is always rejected.
    async fn fetch_youtube_thumbnail(
        &self,
        thumb_url: &str,
        proxy: &ProxyPolicy,
    ) -> Option<(Vec<u8>, &'static str)> {
        let client = build_public_cookieless_client_with_proxy(
            thumb_url,
            self.inner.timeout,
            self.inner.endpoints.allow_loopback_http,
            "youtube_thumb",
            proxy,
        )
        .await
        .ok()?;

        log_http_request("link_embed", "GET", thumb_url, "youtube_thumb");
        let started = std::time::Instant::now();
        let resp = match client
            .get(thumb_url)
            .header(reqwest::header::ACCEPT, IMAGE_ACCEPT_HEADER)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                log_http_error(
                    "link_embed",
                    "GET",
                    thumb_url,
                    &format!("YouTube thumbnail request failed: {e}"),
                );
                return None;
            }
        };

        let status = resp.status();
        let retry_after = header_str(resp.headers(), "retry-after");
        if matches!(status.as_u16(), 429 | 503) {
            apply_rate_limit_backoff(
                &self.inner.rate_limiter,
                EMBED_YOUTUBE_BUCKET,
                status.as_u16(),
                retry_after.as_deref(),
                None,
            );
        }

        // Reject non-200 BEFORE reading/sniffing magic bytes (blocks 404 placeholder JPEGs).
        if status != reqwest::StatusCode::OK {
            log_http_response(
                "link_embed",
                "GET",
                thumb_url,
                status.as_u16(),
                started.elapsed().as_millis(),
                0,
            );
            return None;
        }

        let bytes = read_response_bytes_capped(resp, MAX_EMBED_THUMB_BYTES, "YouTube thumbnail")
            .await
            .ok()?;
        log_http_response(
            "link_embed",
            "GET",
            thumb_url,
            status.as_u16(),
            started.elapsed().as_millis(),
            bytes.len(),
        );

        let fmt = verify_media_payload(&bytes, None).ok()?;
        Some((bytes, fmt.dot_extension()))
    }

    async fn fetch_x(
        &self,
        key: &LinkEmbedKey,
        proxy: &ProxyPolicy,
    ) -> Result<(LinkEmbedData, Option<(Vec<u8>, &'static str)>), String> {
        let normalized_url = normalize_x_oembed_url(&key.canonical_url);
        let base = self.inner.endpoints.x_oembed_base.trim_end_matches('/');
        let encoded_url = percent_encode_query_value(&normalized_url);
        let oembed_url = format!("{base}/oembed?url={encoded_url}&omit_script=true");

        let body = self
            .fetch_oembed_json(&oembed_url, EMBED_X_BUCKET, "x_oembed", proxy)
            .await?;

        let payload: XOEmbedResponse =
            serde_json::from_slice(&body).map_err(|e| format!("Invalid X oEmbed JSON: {e}"))?;

        let (body_text, timestamp_label) = parse_x_oembed_blockquote(&payload.html);
        let author_handle = extract_x_handle_from_author_url(payload.author_url.as_deref());
        let display_url = payload
            .url
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| normalized_url.clone());
        let author_name = decode_html_entities(payload.author_name.trim());
        let title = match &author_handle {
            Some(handle) => format!("{author_name} ({handle})"),
            None => author_name.clone(),
        };

        let data = LinkEmbedData {
            provider: LinkEmbedProvider::X,
            canonical_url: normalized_url,
            display_url,
            title,
            author_name,
            author_handle,
            body_text,
            timestamp_label,
            thumbnail_url: None,
            thumbnail_media_key: None,
        };

        Ok((data, None))
    }

    async fn store_resolved(
        &self,
        key: &LinkEmbedKey,
        is_private: bool,
        captured_gen: u64,
        (mut data, thumb): (LinkEmbedData, Option<(Vec<u8>, &'static str)>),
    ) -> Result<LinkEmbedData, String> {
        let now = unix_now_secs();
        let cache_key = key.cache_key();

        if is_private {
            // Strictly in-memory: ZERO disk reads or writes!
            // Lock `private_mem` first (matching `clear_private_cache` lock order) and verify
            // `private_generation` so an in-flight private fetch can never repopulate caches
            // after `clear_private_cache()`.
            let mut guard = lock_unpoisoned(&self.inner.private_mem);
            if self.inner.private_generation.load(Ordering::Acquire) != captured_gen {
                return Ok(data);
            }
            if let Some((bytes, _ext)) = thumb {
                let eph_key = format!("embed:thumb:{cache_key}");
                lock_unpoisoned(&self.inner.private_thumbs)
                    .insert(eph_key.clone(), Arc::from(bytes));
                data.thumbnail_media_key = Some(MediaKey::Ephemeral(eph_key));
            }
            let evicted = guard.insert(cache_key, data.clone(), now, self.inner.max_entries);
            if !evicted.is_empty() {
                let mut thumbs = lock_unpoisoned(&self.inner.private_thumbs);
                for item in evicted {
                    if let Some(MediaKey::Ephemeral(ek)) = item.thumbnail_media_key {
                        thumbs.remove(&ek);
                    }
                }
            }
            return Ok(data);
        }

        // Public mode: persist to rolling `<data_dir>/embed_cache/` if configured.
        let mut evicted_stems = Vec::new();
        if let Some(cache_dir) = self.inner.cache_dir.clone() {
            let ck = cache_key.clone();
            let max_entries = self.inner.max_entries;
            let data_for_disk = data.clone();
            let disk_lock = Arc::clone(&self.inner.disk_cache_lock);
            let (persisted, evicted) = tokio::task::spawn_blocking(move || {
                let _guard = lock_unpoisoned(&disk_lock);
                write_disk_cache_entry(&cache_dir, &ck, data_for_disk, thumb, now, max_entries)
            })
            .await
            .map_err(|e| format!("Embed cache persistence task failed: {e}"))??;
            data = persisted;
            evicted_stems = evicted;
        }

        {
            let mut guard = lock_unpoisoned(&self.inner.public_mem);
            guard.remove_by_stems(&evicted_stems);
            guard.insert(cache_key, data.clone(), now, self.inner.max_entries);
        }
        Ok(data)
    }
}

// ---------------------------------------------------------------------------
// Upstream DTOs & HTML/URL helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct YouTubeOEmbedResponse {
    #[serde(default)]
    title: String,
    #[serde(default)]
    author_name: String,
}

#[derive(Debug, Deserialize)]
struct XOEmbedResponse {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    author_name: String,
    #[serde(default)]
    author_url: Option<String>,
    #[serde(default)]
    html: String,
}

fn normalize_x_oembed_url(url: &str) -> String {
    if let Some(idx) = url.find("/i/web/status/") {
        let before = &url[..idx];
        let after = &url[idx + "/i/web/status/".len()..];
        format!("{before}/i/status/{after}")
    } else {
        url.to_string()
    }
}

fn extract_x_handle_from_author_url(author_url: Option<&str>) -> Option<String> {
    let raw = author_url?.trim().trim_end_matches('/');
    let (_, handle) = raw.rsplit_once('/')?;
    let clean = handle.trim_start_matches('@');
    if clean.is_empty()
        || clean.len() > 32
        || !clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    Some(format!("@{clean}"))
}

/// Extracts `(tweet_text, timestamp_label)` from X oEmbed's `<blockquote class="twitter-tweet">`
/// HTML payload, converting `<br>` to newlines, stripping tags, and decoding HTML entities.
pub(crate) fn parse_x_oembed_blockquote(html: &str) -> (Option<String>, Option<String>) {
    let lower = html.to_ascii_lowercase();

    // 1. Extract tweet body inside `<p ...>...</p>`.
    let mut p_end_byte: usize = 0;
    let body_text = if let Some(p_open) = lower.find("<p")
        && let Some(rel_gt) = html[p_open..].find('>')
    {
        let content_start = p_open + rel_gt + 1;
        if let Some(rel_close) = lower[content_start..].find("</p>") {
            let content_end = content_start + rel_close;
            p_end_byte = content_end + "</p>".len();
            let raw_inner = &html[content_start..content_end];
            let cleaned = strip_html_tags_preserving_br(raw_inner);
            let decoded = decode_html_entities(&cleaned).trim().to_string();
            if decoded.is_empty() {
                None
            } else {
                Some(decoded)
            }
        } else {
            None
        }
    } else {
        None
    };

    // 2. Extract trailing date string inside the last `<a ...>...</a>` after `</p>`.
    let tail = if p_end_byte <= html.len() && html.is_char_boundary(p_end_byte) {
        &html[p_end_byte..]
    } else {
        html
    };
    let tail_lower = tail.to_ascii_lowercase();
    let timestamp_label = if let Some(a_open) = tail_lower.rfind("<a")
        && let Some(rel_gt) = tail[a_open..].find('>')
    {
        let text_start = a_open + rel_gt + 1;
        if let Some(rel_close) = tail_lower[text_start..].find("</a>") {
            let raw_date = &tail[text_start..text_start + rel_close];
            let cleaned = strip_html_tags_preserving_br(raw_date);
            let decoded = decode_html_entities(&cleaned).trim().to_string();
            if decoded.is_empty() {
                None
            } else {
                Some(decoded)
            }
        } else {
            None
        }
    } else {
        None
    };

    (body_text, timestamp_label)
}

fn strip_html_tags_preserving_br(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after_lt = &rest[lt + 1..];
        let Some(gt) = after_lt.find('>') else {
            break;
        };
        let tag = after_lt[..gt].trim();
        let tag_lower = tag.to_ascii_lowercase();
        if tag_lower == "br"
            || tag_lower == "br/"
            || tag_lower.starts_with("br ")
            || tag_lower.starts_with("br/")
        {
            out.push('\n');
        }
        rest = &after_lt[gt + 1..];
    }
    out.push_str(rest);
    out
}

fn percent_encode_query_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(char::from(HEX[(b >> 4) as usize]));
            out.push(char::from(HEX[(b & 0x0F) as usize]));
        }
    }
    out
}

fn header_str(headers: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

// ---------------------------------------------------------------------------
// Bounded rolling disk cache (`<data_dir>/embed_cache/`)
// ---------------------------------------------------------------------------

fn entry_stem(cache_key: &str) -> String {
    sha256_hex(cache_key.as_bytes())
}

fn is_safe_single_filename(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\'])
        && Path::new(name).file_name() == Some(std::ffi::OsStr::new(name))
}

fn read_disk_cache_entry(
    cache_dir: &Path,
    cache_key: &str,
    now_secs: u64,
    ttl_secs: u64,
) -> Option<LinkEmbedData> {
    let stem = entry_stem(cache_key);
    let json_path = cache_dir.join(format!("{stem}.json"));
    let raw = std::fs::read(&json_path).ok()?;
    let mut record: DiskEmbedRecord = serde_json::from_slice(&raw).ok()?;

    let safe_thumb_filename = record
        .thumb_filename
        .as_deref()
        .filter(|tf| is_safe_single_filename(tf));

    if now_secs.saturating_sub(record.fetched_at_secs) >= ttl_secs {
        let _ = std::fs::remove_file(&json_path);
        if let Some(tf) = safe_thumb_filename {
            let _ = std::fs::remove_file(cache_dir.join(tf));
        }
        return None;
    }

    if let Some(tf) = safe_thumb_filename {
        let thumb_path = cache_dir.join(tf);
        if thumb_path.exists() {
            record.data.thumbnail_media_key = Some(MediaKey::Disk(thumb_path));
        } else {
            record.data.thumbnail_media_key = None;
        }
    } else {
        record.data.thumbnail_media_key = None;
    }
    Some(record.data)
}

fn write_disk_cache_entry(
    cache_dir: &Path,
    cache_key: &str,
    mut data: LinkEmbedData,
    thumb: Option<(Vec<u8>, &'static str)>,
    now_secs: u64,
    max_entries: usize,
) -> Result<(LinkEmbedData, Vec<String>), String> {
    std::fs::create_dir_all(cache_dir)
        .map_err(|e| format!("Failed to create embed cache dir: {e}"))?;

    let stem = entry_stem(cache_key);
    let thumb_filename = if let Some((bytes, dot_ext)) = thumb {
        let filename = format!("{stem}{dot_ext}");
        let thumb_path = cache_dir.join(&filename);
        write_atomic_0600(&thumb_path, &bytes)
            .map_err(|e| format!("Failed to write embed thumbnail: {e}"))?;
        data.thumbnail_media_key = Some(MediaKey::Disk(thumb_path));
        Some(filename)
    } else {
        None
    };

    let now_micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_micros() % 1_000_000) as u64)
        .unwrap_or(0);
    let record = DiskEmbedRecord {
        fetched_at_secs: now_secs,
        fetched_at_micros: now_micros,
        data: data.clone(),
        thumb_filename,
    };
    let json_bytes = serde_json::to_vec(&record)
        .map_err(|e| format!("Failed to serialize embed cache record: {e}"))?;
    let json_path = cache_dir.join(format!("{stem}.json"));
    write_atomic_0600(&json_path, &json_bytes)
        .map_err(|e| format!("Failed to write embed cache record: {e}"))?;

    let evicted_stems = enforce_disk_cache_cap(cache_dir, max_entries, &stem);
    Ok((data, evicted_stems))
}

struct DiskCacheEntryMeta {
    is_kept: bool,
    ts_secs: u64,
    ts_micros: u64,
    json_path: PathBuf,
    stem: Option<String>,
    thumb_filename: Option<String>,
}

fn enforce_disk_cache_cap(cache_dir: &Path, max_entries: usize, keep_stem: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
        return Vec::new();
    };
    let keep_filename = format!("{keep_stem}.json");
    let mut records: Vec<DiskCacheEntryMeta> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let is_kept = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == keep_filename);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string);
        let (ts_secs, ts_micros, thumb_filename) = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<DiskEmbedRecord>(&b).ok())
            .map(|r| (r.fetched_at_secs, r.fetched_at_micros, r.thumb_filename))
            .unwrap_or_else(|| {
                let mtime = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                (mtime, 0, None)
            });
        records.push(DiskCacheEntryMeta {
            is_kept,
            ts_secs,
            ts_micros,
            json_path: path,
            stem,
            thumb_filename,
        });
    }

    let cap = max_entries.max(1);
    if records.len() <= cap {
        return Vec::new();
    }
    // Never evict the just-written entry (`is_kept == true` sorts last); otherwise evict oldest first.
    records.sort_by(|a, b| {
        (a.is_kept, a.ts_secs, a.ts_micros, &a.json_path)
            .cmp(&(b.is_kept, b.ts_secs, b.ts_micros, &b.json_path))
    });
    let to_remove = records.len().saturating_sub(cap);
    let mut evicted_stems = Vec::with_capacity(to_remove);
    for meta in records.into_iter().take(to_remove) {
        let _ = std::fs::remove_file(&meta.json_path);
        if let Some(tf) = meta
            .thumb_filename
            .as_deref()
            .filter(|name| is_safe_single_filename(name))
        {
            let _ = std::fs::remove_file(cache_dir.join(tf));
        }
        if let Some(stem) = meta.stem {
            evicted_stems.push(stem);
        }
    }
    evicted_stems
}

// ---------------------------------------------------------------------------
// Shared `PluginLinkEmbedHost` coordinator for `StandardPluginView` plugins
// ---------------------------------------------------------------------------

/// User-initiated action emitted by an interleaved `BodyBlock::LinkEmbed` card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEmbedAction {
    /// Click-to-load or retry resolving an `Unloaded` / `Failed` embed card.
    Load { key: LinkEmbedKey, raw_url: String },
    /// Primary click on a `Loaded` embed card (YouTube -> `ExternalMediaPlayer`; X -> `XPlugin`).
    OpenPrimary { key: LinkEmbedKey, raw_url: String },
    /// Secondary "Open in Browser" click (`CrossUrlMode::ForceExternal`).
    OpenBrowser { url: String },
}

/// Async completion payload produced by [`PluginLinkEmbedHost::handle_action`] and
/// [`PluginLinkEmbedHost::schedule_autoload_for_keys`].
#[derive(Debug, Clone)]
pub struct LinkEmbedResolvedEvent {
    pub tab_id: scry_core::TabId,
    pub key: LinkEmbedKey,
    pub is_private: bool,
    pub private_generation: u64,
    pub result: Result<Box<LinkEmbedData>, String>,
}

/// Hydrates an ephemeral `private://` thumbnail byte buffer from [`LinkEmbedService`] into
/// `media` scoped to `tab_id` via [`crate::media::MediaStore::store_ephemeral_bytes`], ensuring
/// per-tab ephemeral eviction (`MediaStore::purge_tab_ephemeral`) reclaims private embed
/// thumbnails on tab close while keeping `PrivateTab` rendering zero-disk.
pub fn hydrate_private_embed_thumbnail_for_tab(
    service: &LinkEmbedService,
    media: &crate::media::MediaStore,
    tab_id: scry_core::TabId,
    is_private: bool,
    data: &LinkEmbedData,
) {
    if is_private
        && let Some(ref mk) = data.thumbnail_media_key
        && let Some(bytes) = service.peek_private_thumbnail_bytes(mk)
    {
        media.store_ephemeral_bytes(
            tab_id,
            scry_core::EphemeralMediaRole::Thumbnail,
            true,
            mk,
            bytes,
        );
    }
}

/// Resolves the playback/browser URL for a [`LinkEmbedKey`], preserving any YouTube `&t=` start
/// timestamp parsed from `raw_url`.
pub fn resolve_embed_browser_url(key: &LinkEmbedKey, raw_url: &str) -> String {
    let start_secs = scry_core::parse_link_embed_url(raw_url).and_then(|p| p.start_seconds);
    key.playback_url(start_secs)
}

/// Encodes a [`LinkEmbedAction`] into a deterministic `HintMode` action payload string.
pub fn encode_link_embed_hint_payload(action: &LinkEmbedAction) -> String {
    match action {
        LinkEmbedAction::Load { raw_url, .. } => format!("link_embed:load:{raw_url}"),
        LinkEmbedAction::OpenPrimary { raw_url, .. } => format!("link_embed:primary:{raw_url}"),
        LinkEmbedAction::OpenBrowser { url } => format!("link_embed:browser:{url}"),
    }
}

/// Decodes a `HintMode` action payload produced by [`encode_link_embed_hint_payload`].
pub fn decode_link_embed_hint_payload(payload: &str) -> Option<LinkEmbedAction> {
    if let Some(raw_url) = payload.strip_prefix("link_embed:load:") {
        let key = LinkEmbedKey::parse(raw_url)?;
        return Some(LinkEmbedAction::Load {
            key,
            raw_url: raw_url.to_string(),
        });
    }
    if let Some(raw_url) = payload.strip_prefix("link_embed:primary:") {
        let key = LinkEmbedKey::parse(raw_url)?;
        return Some(LinkEmbedAction::OpenPrimary {
            key,
            raw_url: raw_url.to_string(),
        });
    }
    if let Some(url) = payload.strip_prefix("link_embed:browser:") {
        return Some(LinkEmbedAction::OpenBrowser {
            url: url.to_string(),
        });
    }
    None
}

/// Decodes a `HintMode` target payload produced by [`encode_link_embed_hint_payload`], honoring
/// [`scry_core::HintActivationKind::Secondary`] by opening the resolved browser URL (preserving
/// YouTube `&t=` start timestamps) for both unloaded and loaded embed cards.
pub fn decode_link_embed_hint_action(
    target_id: &str,
    kind: scry_core::HintActivationKind,
) -> Option<LinkEmbedAction> {
    let action = decode_link_embed_hint_payload(target_id)?;
    if kind == scry_core::HintActivationKind::Secondary {
        let url = match action {
            LinkEmbedAction::Load { key, raw_url }
            | LinkEmbedAction::OpenPrimary { key, raw_url } => {
                resolve_embed_browser_url(&key, &raw_url)
            }
            LinkEmbedAction::OpenBrowser { url } => url,
        };
        Some(LinkEmbedAction::OpenBrowser { url })
    } else {
        Some(action)
    }
}

#[derive(Debug, Default)]
struct TabLinkEmbedState {
    is_private: bool,
    revision: u64,
    states: HashMap<String, scry_core::LinkEmbedState>,
}

/// Reusable, toolkit-free per-plugin coordinator for interleaved `BodyBlock::LinkEmbed` state,
/// `AutoLoad` scheduling, `PrivateTab` isolation, `ExternalMediaPlayer` / `CrossUrlRequest`
/// dispatch, and `StandardScreenshotJob` private thumbnail hydration.
#[derive(Debug)]
pub struct PluginLinkEmbedHost {
    service: LinkEmbedService,
    mode: scry_core::LinkEmbedMode,
    media_player: crate::player::ExternalMediaPlayer,
    proxy_policy: ProxyPolicy,
    is_sandboxed: bool,
    global_revision: u64,
    private_generation: u64,
    tabs: HashMap<scry_core::TabId, TabLinkEmbedState>,
}

impl Default for PluginLinkEmbedHost {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginLinkEmbedHost {
    pub fn new() -> Self {
        Self {
            service: LinkEmbedService::new(None),
            mode: scry_core::LinkEmbedMode::default(),
            media_player: crate::player::ExternalMediaPlayer::new(),
            proxy_policy: ProxyPolicy::system(),
            is_sandboxed: false,
            global_revision: 0,
            private_generation: 0,
            tabs: HashMap::new(),
        }
    }

    pub fn service(&self) -> &LinkEmbedService {
        &self.service
    }

    pub fn set_service(&mut self, service: LinkEmbedService) {
        self.service = service;
        self.global_revision = self.global_revision.wrapping_add(1);
    }

    pub fn mode(&self) -> scry_core::LinkEmbedMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: scry_core::LinkEmbedMode) {
        if self.mode != mode {
            self.mode = mode;
            self.global_revision = self.global_revision.wrapping_add(1);
        }
    }

    pub fn effective_mode(&self, is_private: bool) -> scry_core::LinkEmbedMode {
        self.mode.effective_for_privacy(is_private)
    }

    pub fn sync_from_context(&mut self, ctx: &crate::profile::PluginContext) {
        self.service = LinkEmbedService::new(Some(ctx.embed_cache_dir.clone()));
        self.tabs.clear();
        self.private_generation = self.private_generation.wrapping_add(1);
        self.mode = ctx.link_embed_mode;
        self.proxy_policy = ctx.proxy_policy.clone();
        self.is_sandboxed = ctx.is_sandboxed;
        self.media_player = crate::player::ExternalMediaPlayer::with_command(
            &ctx.external_player_command,
        )
        .with_proxy_policy(ctx.proxy_policy.clone());
        self.global_revision = self.global_revision.wrapping_add(1);
    }

    pub fn sync_shell_settings(&mut self, settings: &scry_core::ShellSettings) {
        if self.mode != settings.link_embed_mode {
            self.mode = settings.link_embed_mode;
            self.global_revision = self.global_revision.wrapping_add(1);
        }
        self.media_player = crate::player::ExternalMediaPlayer::with_command(
            &settings.external_player_command,
        )
        .with_proxy_policy(self.proxy_policy.clone());
    }

    pub fn sync_proxy_policy(&mut self, policy: &ProxyPolicy) {
        self.proxy_policy = policy.clone();
        self.media_player = self.media_player.clone().with_proxy_policy(policy.clone());
    }

    pub fn sync_profile_paths(&mut self, embed_cache_dir: PathBuf) {
        self.service = LinkEmbedService::new(Some(embed_cache_dir));
        self.tabs.clear();
        self.private_generation = self.private_generation.wrapping_add(1);
        self.global_revision = self.global_revision.wrapping_add(1);
    }

    pub fn on_tab_closed(&mut self, tab_id: scry_core::TabId) {
        self.tabs.remove(&tab_id);
    }

    pub fn on_all_private_closed(&mut self) {
        self.service.clear_private_cache();
        self.tabs.retain(|_, st| !st.is_private);
        self.private_generation = self.private_generation.wrapping_add(1);
        self.global_revision = self.global_revision.wrapping_add(1);
    }

    /// Monotonic revision token for `tab_id` suitable for mixing into `StreamPageSpec::state_hash`.
    pub fn tab_revision(&self, tab_id: scry_core::TabId) -> u64 {
        let local = self.tabs.get(&tab_id).map_or(0, |st| st.revision);
        self.global_revision
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(local)
    }

    /// Deterministic salt mixing `tab_revision(tab_id)` and `effective_mode(is_private)` for
    /// `StreamPageSpec::state_hash` invalidation across all plugins.
    pub fn state_hash_salt(&self, tab_id: scry_core::TabId, is_private: bool) -> u64 {
        self.tab_revision(tab_id)
            .wrapping_mul(0x517C_C1B7_2722_0A95)
            ^ (self.effective_mode(is_private) as u64).rotate_left(13)
    }

    /// Returns the current [`scry_core::LinkEmbedState`] for `key` on `tab_id`, falling back to
    /// an O(1) RAM cache hit in [`LinkEmbedService::peek_cached`].
    pub fn state_for(
        &self,
        tab_id: scry_core::TabId,
        key: &LinkEmbedKey,
        is_private: bool,
    ) -> scry_core::LinkEmbedState {
        let ck = key.cache_key();
        if let Some(st) = self.tabs.get(&tab_id).and_then(|t| t.states.get(&ck)) {
            return st.clone();
        }
        if let Some(cached) = self.service.peek_cached(key, is_private) {
            return scry_core::LinkEmbedState::loaded(cached);
        }
        scry_core::LinkEmbedState::Unloaded
    }

    /// Hydrates an ephemeral `private://` thumbnail byte buffer from [`LinkEmbedService`] into
    /// `media` scoped to `tab_id` so per-tab ephemeral cleanup reclaims it on tab close.
    pub fn hydrate_private_thumbnail_for_tab(
        &self,
        media: &crate::media::MediaStore,
        tab_id: scry_core::TabId,
        is_private: bool,
        data: &LinkEmbedData,
    ) {
        hydrate_private_embed_thumbnail_for_tab(&self.service, media, tab_id, is_private, data);
    }

    /// Projects `spans` into interleaved [`scry_core::BodyBlock`]s for a `StreamCardSpec`.
    ///
    /// Returns an empty `Vec` when `effective_mode(is_private) == LinkEmbedMode::Off` or when
    /// `spans` contains no embeddable YouTube/X URLs (so `StandardPluginView` falls back directly
    /// to `StreamCardSpec::body_spans` with zero overhead).
    pub fn project_body_blocks<M: Clone>(
        &self,
        prefix: &str,
        tab_id: scry_core::TabId,
        item_key: u64,
        is_private: bool,
        spans: &[scry_core::RichTextSpan<M>],
        map_action: impl Fn(LinkEmbedAction) -> M,
    ) -> Vec<scry_core::BodyBlock<M>> {
        if self.effective_mode(is_private) == scry_core::LinkEmbedMode::Off {
            return Vec::new();
        }
        if scry_core::extract_embed_keys_in_order(spans).is_empty() {
            return Vec::new();
        }
        scry_core::split_text_into_body_blocks(spans.to_vec(), |key, raw_url, embed_idx| {
            let state = self.state_for(tab_id, &key, is_private);
            let browser_url = resolve_embed_browser_url(&key, &raw_url);
            scry_core::LinkEmbedSpec {
                key: key.clone(),
                raw_url: raw_url.clone(),
                state,
                on_load: Some(map_action(LinkEmbedAction::Load {
                    key: key.clone(),
                    raw_url: raw_url.clone(),
                })),
                on_primary: Some(map_action(LinkEmbedAction::OpenPrimary {
                    key,
                    raw_url,
                })),
                on_open_browser: Some(map_action(LinkEmbedAction::OpenBrowser {
                    url: browser_url,
                })),
                hint_id: Some(scry_core::stream_link_embed_hint_id(
                    prefix, item_key, embed_idx,
                )),
            }
        })
    }

    /// Recursively populates `StreamCardSpec::body_blocks` across a tree of projected
    /// [`scry_core::NestedCardNode`]s (root cards and all nested children).
    pub fn apply_to_nested_nodes<M: Clone>(
        &self,
        prefix: &str,
        tab_id: scry_core::TabId,
        is_private: bool,
        roots: &mut [scry_core::NestedCardNode<scry_core::StreamCardSpec<M>>],
        map_action: &impl Fn(LinkEmbedAction) -> M,
    ) {
        if self.effective_mode(is_private) == scry_core::LinkEmbedMode::Off {
            return;
        }
        for node in roots {
            if !node.spec.is_filtered_stub && node.spec.body_blocks.is_empty() {
                node.spec.body_blocks = self.project_body_blocks(
                    prefix,
                    tab_id,
                    node.spec.item_key,
                    is_private,
                    &node.spec.body_spans,
                    map_action,
                );
            }
            if !node.children.is_empty() {
                self.apply_to_nested_nodes(
                    prefix,
                    tab_id,
                    is_private,
                    &mut node.children,
                    map_action,
                );
            }
        }
    }

    /// Populates `StreamCardSpec::body_blocks` for offscreen [`scry_core::StandardScreenshotJob`]
    /// cards using ONLY already-cached [`scry_core::LinkEmbedState::Loaded`] entries (never
    /// triggering live network fetches), and hydrates any private ephemeral thumbnails into
    /// `media` scoped to `tab_id` (zero disk writes).
    pub fn apply_to_screenshot_cards(
        &self,
        prefix: &str,
        tab_id: scry_core::TabId,
        is_private: bool,
        cards: &mut [scry_core::StreamCardSpec<()>],
        media: &crate::media::MediaStore,
    ) {
        if self.effective_mode(is_private) == scry_core::LinkEmbedMode::Off {
            return;
        }
        for card in cards {
            if card.is_filtered_stub || !card.body_blocks.is_empty() {
                continue;
            }
            if scry_core::extract_embed_keys_in_order(&card.body_spans).is_empty() {
                continue;
            }
            let item_key = card.item_key;
            card.body_blocks = scry_core::split_text_into_body_blocks(
                card.body_spans.clone(),
                |key, raw_url, embed_idx| {
                    let state = match self.state_for(tab_id, &key, is_private) {
                        scry_core::LinkEmbedState::Loaded(data) => {
                            self.hydrate_private_thumbnail_for_tab(media, tab_id, is_private, &data);
                            scry_core::LinkEmbedState::Loaded(data)
                        }
                        other => other,
                    };
                    scry_core::LinkEmbedSpec {
                        key,
                        raw_url,
                        state,
                        on_load: None,
                        on_primary: None,
                        on_open_browser: None,
                        hint_id: Some(scry_core::stream_link_embed_hint_id(
                            prefix, item_key, embed_idx,
                        )),
                    }
                },
            );
        }
    }

    /// Handles a user-triggered [`LinkEmbedAction`] on `tab_id`.
    pub fn handle_action<R, M: Send + 'static>(
        &mut self,
        tab_id: scry_core::TabId,
        is_private: bool,
        action: LinkEmbedAction,
        media: &crate::media::MediaStore,
        out: &mut crate::plugin::PluginOutcome<R, M>,
        map_resolved: impl Fn(LinkEmbedResolvedEvent) -> M + Send + Sync + 'static,
    ) -> crate::plugin::PluginTask<M> {
        match action {
            LinkEmbedAction::Load { key, .. } => {
                if self.effective_mode(is_private) == scry_core::LinkEmbedMode::Off {
                    return crate::plugin::PluginTask::none();
                }
                let ck = key.cache_key();
                if let Some(existing) = self.tabs.get(&tab_id).and_then(|t| t.states.get(&ck))
                    && matches!(
                        existing,
                        scry_core::LinkEmbedState::Loading | scry_core::LinkEmbedState::Loaded(_)
                    )
                {
                    return crate::plugin::PluginTask::none();
                }
                if let Some(cached) = self.service.peek_cached(&key, is_private) {
                    self.hydrate_private_thumbnail_for_tab(media, tab_id, is_private, &cached);
                    self.set_tab_state(
                        tab_id,
                        is_private,
                        ck,
                        scry_core::LinkEmbedState::loaded(cached),
                    );
                    return crate::plugin::PluginTask::none();
                }
                self.set_tab_state(tab_id, is_private, ck, scry_core::LinkEmbedState::Loading);
                let svc = self.service.clone();
                let proxy = self.proxy_policy.clone();
                let req_key = key.clone();
                let private_generation = self.private_generation;
                crate::plugin::PluginTask::perform(
                    async move { svc.resolve(&req_key, is_private, &proxy).await },
                    move |result| {
                        map_resolved(LinkEmbedResolvedEvent {
                            tab_id,
                            key,
                            is_private,
                            private_generation,
                            result: result.map(Box::new),
                        })
                    },
                )
            }
            LinkEmbedAction::OpenPrimary { key, raw_url } => {
                match key.provider {
                    LinkEmbedProvider::YouTube => {
                        let play_url = resolve_embed_browser_url(&key, &raw_url);
                        if let Err(err) = self.media_player.play_url(&play_url, self.is_sandboxed) {
                            out.push_tab_toast(
                                tab_id,
                                scry_core::TabToast::error(format!(
                                    "Failed to launch media player: {err}"
                                )),
                                None,
                            );
                        }
                    }
                    LinkEmbedProvider::X => {
                        out.cross_url_actions.push(crate::plugin::CrossUrlRequest {
                            source_tab: Some(tab_id),
                            url: key.canonical_url,
                            mode: if is_private {
                                crate::plugin::CrossUrlMode::OpenPrivateChild
                            } else {
                                crate::plugin::CrossUrlMode::OpenChild
                            },
                        });
                    }
                }
                crate::plugin::PluginTask::none()
            }
            LinkEmbedAction::OpenBrowser { url } => {
                out.cross_url_actions.push(crate::plugin::CrossUrlRequest {
                    source_tab: Some(tab_id),
                    url,
                    mode: crate::plugin::CrossUrlMode::ForceExternal,
                });
                crate::plugin::PluginTask::none()
            }
        }
    }

    /// Applies an async [`LinkEmbedResolvedEvent`] to `tab_id` and hydrates any private thumbnail.
    ///
    /// Drops stale private completions whose `private_generation` predates the latest
    /// [`Self::on_all_private_closed`] purge so closed private sessions can never repopulate
    /// `self.tabs` or `MediaStore`.
    pub fn handle_resolved(
        &mut self,
        event: LinkEmbedResolvedEvent,
        media: &crate::media::MediaStore,
    ) {
        if event.is_private && event.private_generation != self.private_generation {
            return;
        }
        if !self.tabs.contains_key(&event.tab_id) {
            return;
        }
        let ck = event.key.cache_key();
        match event.result {
            Ok(data) => {
                self.hydrate_private_thumbnail_for_tab(media, event.tab_id, event.is_private, &data);
                self.set_tab_state(
                    event.tab_id,
                    event.is_private,
                    ck,
                    scry_core::LinkEmbedState::Loaded(data),
                );
            }
            Err(err) => {
                self.set_tab_state(
                    event.tab_id,
                    event.is_private,
                    ck,
                    scry_core::LinkEmbedState::Failed(err),
                );
            }
        }
    }

    /// Schedules background `AutoLoad` resolution for `keys` on `tab_id` when
    /// `effective_mode(is_private) == LinkEmbedMode::AutoLoad`.
    ///
    /// Always returns `PluginTask::none()` for `PrivateTab`s because `AutoLoad` is clamped to
    /// `ClickToLoad` in private mode.
    pub fn schedule_autoload_for_keys<M: Send + 'static>(
        &mut self,
        tab_id: scry_core::TabId,
        is_private: bool,
        keys: impl IntoIterator<Item = LinkEmbedKey>,
        map_resolved: impl Fn(LinkEmbedResolvedEvent) -> M + Send + Sync + 'static,
    ) -> crate::plugin::PluginTask<M> {
        if self.effective_mode(is_private) != scry_core::LinkEmbedMode::AutoLoad {
            return crate::plugin::PluginTask::none();
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut to_fetch: Vec<LinkEmbedKey> = Vec::new();
        for key in keys {
            let ck = key.cache_key();
            if !seen.insert(ck.clone()) {
                continue;
            }
            if self
                .tabs
                .get(&tab_id)
                .is_some_and(|t| t.states.contains_key(&ck))
            {
                continue;
            }
            if let Some(cached) = self.service.peek_cached(&key, is_private) {
                self.set_tab_state(
                    tab_id,
                    is_private,
                    ck,
                    scry_core::LinkEmbedState::loaded(cached),
                );
                continue;
            }
            self.set_tab_state(tab_id, is_private, ck, scry_core::LinkEmbedState::Loading);
            to_fetch.push(key);
        }
        if to_fetch.is_empty() {
            return crate::plugin::PluginTask::none();
        }
        let map_fn = Arc::new(map_resolved);
        let private_generation = self.private_generation;
        let mut tasks = Vec::with_capacity(to_fetch.len());
        for key in to_fetch {
            let svc = self.service.clone();
            let proxy = self.proxy_policy.clone();
            let req_key = key.clone();
            let mf = Arc::clone(&map_fn);
            tasks.push(crate::plugin::PluginTask::perform(
                async move {
                    svc.resolve_with_priority(
                        &req_key,
                        is_private,
                        &proxy,
                        RequestPriority::Background,
                    )
                    .await
                },
                move |result| {
                    mf(LinkEmbedResolvedEvent {
                        tab_id,
                        key,
                        is_private,
                        private_generation,
                        result: result.map(Box::new),
                    })
                },
            ));
        }
        crate::plugin::PluginTask::batch(tasks)
    }

    fn set_tab_state(
        &mut self,
        tab_id: scry_core::TabId,
        is_private: bool,
        cache_key: String,
        state: scry_core::LinkEmbedState,
    ) {
        let entry = self.tabs.entry(tab_id).or_default();
        entry.is_private = is_private;
        entry.states.insert(cache_key, state);
        entry.revision = entry.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Minimal valid JPEG bytes (SOI + APP0 + EOI) accepted by `verify_media_payload`.
    const SAMPLE_JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xFF\xD9";

    #[derive(Clone)]
    struct MockResponse {
        status_line: &'static str,
        content_type: &'static str,
        extra_headers: Vec<(&'static str, &'static str)>,
        body: Vec<u8>,
    }

    async fn spawn_loopback_server<F>(handler: F) -> (String, Arc<AtomicUsize>)
    where
        F: Fn(&str, &str) -> MockResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let h = Arc::clone(&handler);
                let hits_req = Arc::clone(&hits_bg);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    hits_req.fetch_add(1, Ordering::SeqCst);

                    let resp = h(path, &req);
                    let mut head = format!(
                        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        resp.status_line,
                        resp.content_type,
                        resp.body.len()
                    );
                    for (k, v) in resp.extra_headers {
                        head.push_str(&format!("{k}: {v}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(&resp.body).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        (format!("http://{addr}"), hits)
    }

    fn loopback_service(
        base: &str,
        cache_dir: Option<PathBuf>,
        ttl: Duration,
        max_entries: usize,
    ) -> LinkEmbedService {
        let mut cfg = LinkEmbedServiceConfig::new(cache_dir);
        cfg.ttl = ttl;
        cfg.max_entries = max_entries;
        cfg.endpoints = LinkEmbedEndpoints {
            youtube_oembed_base: base.to_string(),
            youtube_thumb_base: base.to_string(),
            x_oembed_base: base.to_string(),
            allow_loopback_http: true,
        };
        // Fast rate limiter for deterministic unit tests.
        let rl = EndpointRateLimitConfig {
            enforce_rate_limits: true,
            default_bucket: EndpointBucketConfig::new(Duration::ZERO).with_burst(16),
            ..Default::default()
        };
        cfg.rate_limiter = EndpointRateLimiter::new(rl);
        LinkEmbedService::with_config(cfg)
    }

    #[tokio::test]
    async fn test_youtube_oembed_and_thumb_http_200_and_404_jpeg_rejected() {
        let (base, hits) = spawn_loopback_server(|path, _req| {
            if path.starts_with("/oembed?") && path.contains("dQw4w9WgXcQ") {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "application/json",
                    extra_headers: vec![],
                    body: br#"{"title":"Rick Astley - Never Gonna Give You Up","author_name":"Rick Astley"}"#.to_vec(),
                }
            } else if path == "/vi/dQw4w9WgXcQ/mqdefault.jpg" {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "image/jpeg",
                    extra_headers: vec![],
                    body: SAMPLE_JPEG.to_vec(),
                }
            } else if path.starts_with("/oembed?") && path.contains("NO_THUMB_11") {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "application/json",
                    extra_headers: vec![],
                    body: br#"{"title":"Video With 404 Placeholder Thumb","author_name":"Tester"}"#.to_vec(),
                }
            } else if path == "/vi/NO_THUMB_11/mqdefault.jpg" {
                // Simulates i.ytimg.com returning a valid JPEG body with HTTP 404!
                MockResponse {
                    status_line: "404 Not Found",
                    content_type: "image/jpeg",
                    extra_headers: vec![],
                    body: SAMPLE_JPEG.to_vec(),
                }
            } else {
                MockResponse {
                    status_line: "404 Not Found",
                    content_type: "application/json; charset=UTF-8",
                    extra_headers: vec![],
                    body: b"Not Found".to_vec(),
                }
            }
        })
        .await;

        let sandbox = scry_core::TestSandbox::new("link_embed_yt");
        let cache_dir = sandbox.join("embed_cache");
        let svc = loopback_service(&base, Some(cache_dir.clone()), DEFAULT_EMBED_CACHE_TTL, 32);

        // 1. Valid YouTube video -> oEmbed + mqdefault.jpg persisted to disk cache.
        let key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ?si=track").expect("yt key");
        assert!(svc.peek_cached(&key, false).is_none());
        let resolved = svc
            .resolve(&key, false, &ProxyPolicy::direct())
            .await
            .expect("resolve valid yt");
        assert_eq!(resolved.title, "Rick Astley - Never Gonna Give You Up");
        assert_eq!(resolved.author_name, "Rick Astley");
        let thumb_path = resolved
            .thumbnail_media_key
            .as_ref()
            .and_then(MediaKey::as_disk_path)
            .expect("disk thumbnail path");
        assert!(thumb_path.exists());
        assert_eq!(std::fs::read(thumb_path).expect("read thumb"), SAMPLE_JPEG);
        assert!(svc.peek_cached(&key, false).is_some());

        // 2. HTTP 404 returning valid JPEG bytes MUST be rejected before magic-byte sniffing.
        let key_404_thumb =
            LinkEmbedKey::parse("https://www.youtube.com/watch?v=NO_THUMB_11").expect("key");
        let resolved_404_thumb = svc
            .resolve(&key_404_thumb, false, &ProxyPolicy::direct())
            .await
            .expect("oembed succeeds even when thumb 404s");
        assert!(
            resolved_404_thumb.thumbnail_media_key.is_none(),
            "404 JPEG placeholder must be rejected"
        );
        assert!(resolved_404_thumb.thumbnail_url.is_none());

        // 3. Deleted/nonexistent video returning HTTP 404 plain text fails cleanly.
        let missing =
            LinkEmbedKey::parse("https://www.youtube.com/watch?v=00000000000").expect("missing");
        let err = svc
            .resolve(&missing, false, &ProxyPolicy::direct())
            .await
            .expect_err("404 oEmbed should fail");
        assert!(err.contains("404"), "err={err}");
        assert!(hits.load(Ordering::SeqCst) >= 5);
    }

    #[tokio::test]
    async fn test_x_oembed_cookieless_entity_decoding_i_web_normalization_and_404() {
        let saw_cookie_header = Arc::new(AtomicUsize::new(0));
        let saw_i_web_path = Arc::new(AtomicUsize::new(0));
        let saw_cookie_bg = Arc::clone(&saw_cookie_header);
        let saw_i_web_bg = Arc::clone(&saw_i_web_path);

        let (base, _hits) = spawn_loopback_server(move |path, req| {
            if req.to_ascii_lowercase().contains("\ncookie:") {
                saw_cookie_bg.fetch_add(1, Ordering::SeqCst);
            }
            if path.contains("%2Fi%2Fweb%2Fstatus%2F") || path.contains("/i/web/status/") {
                saw_i_web_bg.fetch_add(1, Ordering::SeqCst);
            }
            if path.starts_with("/oembed?") && path.contains("omit_script=true") && path.contains("status%2F20") {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "application/json; charset=utf-8",
                    extra_headers: vec![
                        ("Set-Cookie", "guest_id=v1%3A999; Domain=.x.com; Path=/"),
                        ("Set-Cookie", "personalization_id=abc; Path=/"),
                    ],
                    body: br#"{
                        "url": "https://x.com/jack/status/20",
                        "author_name": "jack &amp; co",
                        "author_url": "https://x.com/jack",
                        "html": "<blockquote class=\"twitter-tweet\"><p lang=\"en\" dir=\"ltr\">just setting up my twttr &amp; &lt;3<br>line 2 <a href=\"https://t.co/x\">link</a></p>&mdash; jack (@jack) <a href=\"https://x.com/jack/status/20?ref_src=twsrc%5Etfw\">March 21, 2006</a></blockquote>\n"
                    }"#.to_vec(),
                }
            } else {
                MockResponse {
                    status_line: "404 Not Found",
                    content_type: "text/html; charset=utf-8",
                    extra_headers: vec![],
                    body: b"<!DOCTYPE html><html><body>Not Found</body></html>".to_vec(),
                }
            }
        })
        .await;

        let sandbox = scry_core::TestSandbox::new("link_embed_x");
        let svc = loopback_service(
            &base,
            Some(sandbox.join("embed_cache")),
            DEFAULT_EMBED_CACHE_TTL,
            32,
        );

        // `/i/web/status/20` is normalized to `/i/status/20` before querying oEmbed.
        let key = LinkEmbedKey::parse("https://x.com/i/web/status/20").expect("x key");
        assert_eq!(key.canonical_url, "https://x.com/i/status/20");

        let resolved = svc
            .resolve(&key, false, &ProxyPolicy::direct())
            .await
            .expect("resolve x oembed");
        assert_eq!(resolved.author_name, "jack & co");
        assert_eq!(resolved.author_handle.as_deref(), Some("@jack"));
        assert_eq!(
            resolved.body_text.as_deref(),
            Some("just setting up my twttr & <3\nline 2 link")
        );
        assert_eq!(resolved.timestamp_label.as_deref(), Some("March 21, 2006"));
        assert_eq!(saw_i_web_path.load(Ordering::SeqCst), 0);

        // Second request (404 tweet) must never send back Set-Cookie headers from the first response.
        let missing = LinkEmbedKey::parse("https://x.com/jack/status/999999").expect("missing x");
        let err = svc
            .resolve(&missing, false, &ProxyPolicy::direct())
            .await
            .expect_err("404 HTML error page rejected");
        assert!(err.contains("404"), "err={err}");
        assert_eq!(
            saw_cookie_header.load(Ordering::SeqCst),
            0,
            "cookieless client must ignore Set-Cookie and never send Cookie headers"
        );
    }

    #[tokio::test]
    async fn test_rolling_disk_cache_hit_ttl_expiry_and_eviction() {
        let (base, hits) = spawn_loopback_server(|path, _req| {
            if path.starts_with("/oembed?") {
                let id = if path.contains("AAAAAAAAAAA") {
                    "AAA"
                } else if path.contains("BBBBBBBBBBB") {
                    "BBB"
                } else {
                    "CCC"
                };
                MockResponse {
                    status_line: "200 OK",
                    content_type: "application/json",
                    extra_headers: vec![],
                    body: format!(r#"{{"title":"Title {id}","author_name":"Author {id}"}}"#)
                        .into_bytes(),
                }
            } else {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "image/jpeg",
                    extra_headers: vec![],
                    body: SAMPLE_JPEG.to_vec(),
                }
            }
        })
        .await;

        let sandbox = scry_core::TestSandbox::new("link_embed_cache");
        let cache_dir = sandbox.join("embed_cache");

        // Cap at 2 entries.
        let svc1 = loopback_service(&base, Some(cache_dir.clone()), Duration::from_secs(3600), 2);
        let k1 = LinkEmbedKey::parse("https://youtu.be/AAAAAAAAAAA").expect("k1");
        let k2 = LinkEmbedKey::parse("https://youtu.be/BBBBBBBBBBB").expect("k2");
        let k3 = LinkEmbedKey::parse("https://youtu.be/CCCCCCCCCCC").expect("k3");

        let _ = svc1
            .resolve(&k1, false, &ProxyPolicy::direct())
            .await
            .expect("k1");
        let hits_after_k1 = hits.load(Ordering::SeqCst);

        // Fresh service instance with empty RAM cache hits rolling disk cache with 0 network requests!
        let svc2 = loopback_service(&base, Some(cache_dir.clone()), Duration::from_secs(3600), 2);
        let from_disk = svc2
            .resolve(&k1, false, &ProxyPolicy::direct())
            .await
            .expect("disk cache hit");
        assert_eq!(from_disk.title, "Title AAA");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            hits_after_k1,
            "disk cache hit must not issue HTTP requests"
        );

        // Insert k2 and k3 -> cap of 2 evicts oldest entry on disk.
        let _ = svc1
            .resolve(&k2, false, &ProxyPolicy::direct())
            .await
            .expect("k2");
        let _ = svc1
            .resolve(&k3, false, &ProxyPolicy::direct())
            .await
            .expect("k3");
        let json_count = std::fs::read_dir(&cache_dir)
            .expect("read cache dir")
            .flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
            .count();
        assert_eq!(json_count, 2, "rolling disk cache must stay bounded at max_entries=2");

        // TTL expiry: backdate an entry's fetched_at_secs and verify fresh service refetches it.
        let k3_json = cache_dir.join(format!("{}.json", entry_stem(&k3.cache_key())));
        let mut rec: DiskEmbedRecord =
            serde_json::from_slice(&std::fs::read(&k3_json).expect("read k3 json"))
                .expect("parse k3 json");
        rec.fetched_at_secs = 1; // expired long ago
        write_atomic_0600(&k3_json, &serde_json::to_vec(&rec).expect("ser")).expect("write");

        let hits_before_expired = hits.load(Ordering::SeqCst);
        let svc3 = loopback_service(&base, Some(cache_dir), Duration::from_secs(60), 2);
        let _ = svc3
            .resolve(&k3, false, &ProxyPolicy::direct())
            .await
            .expect("refetch expired k3");
        assert!(
            hits.load(Ordering::SeqCst) > hits_before_expired,
            "expired disk entry must trigger a fresh upstream fetch"
        );
    }

    #[tokio::test]
    async fn test_private_tab_zero_disk_write_and_isolation() {
        let (base, _hits) = spawn_loopback_server(|path, _req| {
            if path.starts_with("/oembed?") {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "application/json",
                    extra_headers: vec![],
                    body: br#"{"title":"Private Video","author_name":"Secret"}"#.to_vec(),
                }
            } else {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "image/jpeg",
                    extra_headers: vec![],
                    body: SAMPLE_JPEG.to_vec(),
                }
            }
        })
        .await;

        let sandbox = scry_core::TestSandbox::new("link_embed_private");
        let cache_dir = sandbox.join("embed_cache");
        let svc = loopback_service(&base, Some(cache_dir.clone()), DEFAULT_EMBED_CACHE_TTL, 32);

        let key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
        let resolved = svc
            .resolve(&key, true, &ProxyPolicy::direct())
            .await
            .expect("private resolve");
        assert_eq!(resolved.title, "Private Video");

        // Zero disk directory or files created in PrivateTab mode.
        assert!(
            !cache_dir.exists(),
            "PrivateTab embed resolution must never create or write to disk cache"
        );

        // Thumbnail is stored strictly in RAM under MediaKey::Ephemeral.
        let thumb_key = resolved
            .thumbnail_media_key
            .as_ref()
            .expect("ephemeral thumb key");
        assert!(thumb_key.is_ephemeral());
        assert_eq!(
            svc.peek_private_thumbnail_bytes(thumb_key)
                .as_deref(),
            Some(SAMPLE_JPEG)
        );

        // Partitioned from public cache.
        assert!(svc.peek_cached(&key, true).is_some());
        assert!(svc.peek_cached(&key, false).is_none());

        // Teardown clears all private data.
        svc.clear_private_cache();
        assert!(svc.peek_cached(&key, true).is_none());
        assert!(svc.peek_private_thumbnail_bytes(thumb_key).is_none());
    }

    #[tokio::test]
    async fn test_disk_eviction_purges_matching_mru_entry_from_public_mem() {
        let (base, _hits) = spawn_loopback_server(|path, _req| {
            if path.starts_with("/oembed?") {
                let id = if path.contains("AAAAAAAAAAA") {
                    "AAA"
                } else if path.contains("BBBBBBBBBBB") {
                    "BBB"
                } else {
                    "CCC"
                };
                MockResponse {
                    status_line: "200 OK",
                    content_type: "application/json",
                    extra_headers: vec![],
                    body: format!(r#"{{"title":"Title {id}","author_name":"Author {id}"}}"#)
                        .into_bytes(),
                }
            } else {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "image/jpeg",
                    extra_headers: vec![],
                    body: SAMPLE_JPEG.to_vec(),
                }
            }
        })
        .await;

        let sandbox = scry_core::TestSandbox::new("link_embed_eviction_sync");
        let cache_dir = sandbox.join("embed_cache");
        let svc = loopback_service(&base, Some(cache_dir.clone()), Duration::from_secs(3600), 2);

        let k1 = LinkEmbedKey::parse("https://youtu.be/AAAAAAAAAAA").expect("k1");
        let k2 = LinkEmbedKey::parse("https://youtu.be/BBBBBBBBBBB").expect("k2");
        let k3 = LinkEmbedKey::parse("https://youtu.be/CCCCCCCCCCC").expect("k3");

        let d1 = svc
            .resolve(&k1, false, &ProxyPolicy::direct())
            .await
            .expect("k1");
        let k1_thumb = d1
            .thumbnail_media_key
            .as_ref()
            .and_then(MediaKey::as_disk_path)
            .expect("k1 disk thumb")
            .to_path_buf();
        assert!(k1_thumb.exists());

        // Ensure k1 has strictly older disk timestamp than k2.
        let k1_json = cache_dir.join(format!("{}.json", entry_stem(&k1.cache_key())));
        let mut rec1: DiskEmbedRecord =
            serde_json::from_slice(&std::fs::read(&k1_json).expect("read k1 json"))
                .expect("parse k1 json");
        rec1.fetched_at_secs = rec1.fetched_at_secs.saturating_sub(10);
        write_atomic_0600(&k1_json, &serde_json::to_vec(&rec1).expect("ser")).expect("write");

        let _d2 = svc
            .resolve(&k2, false, &ProxyPolicy::direct())
            .await
            .expect("k2");

        // Touch k1 so it becomes MRU in `public_mem` while remaining oldest FIFO on disk.
        let _ = svc
            .resolve(&k1, false, &ProxyPolicy::direct())
            .await
            .expect("touch k1 MRU");

        // Insert k3: disk cap (=2) evicts oldest FIFO (k1) + its thumbnail; `public_mem` MUST
        // also purge k1 so it never holds a dangling `MediaKey::Disk` path!
        let _d3 = svc
            .resolve(&k3, false, &ProxyPolicy::direct())
            .await
            .expect("k3");

        assert!(!k1_thumb.exists(), "k1 thumbnail should be evicted from disk");
        assert!(
            svc.peek_cached(&k1, false).is_none(),
            "k1 must be purged from public_mem after disk eviction"
        );

        for key in [&k1, &k2, &k3] {
            if let Some(cached) = svc.peek_cached(key, false)
                && let Some(path) = cached
                    .thumbnail_media_key
                    .as_ref()
                    .and_then(MediaKey::as_disk_path)
            {
                assert!(
                    path.exists(),
                    "public_mem entry {} must never hold a dangling MediaKey::Disk path: {}",
                    key.cache_key(),
                    path.display()
                );
            }
        }
    }

    #[test]
    fn test_plugin_link_embed_host_privacy_actions_and_hint_payload_roundtrip() {
        let sandbox = scry_core::TestSandbox::new("plugin_link_embed_host");
        let embed_dir = sandbox.join("embed_cache");
        let mut host = PluginLinkEmbedHost::new();
        host.sync_profile_paths(embed_dir.clone());
        host.set_mode(scry_core::LinkEmbedMode::AutoLoad);

        // PrivateTab clamps AutoLoad -> ClickToLoad and schedules zero AutoLoad tasks.
        assert_eq!(host.effective_mode(false), scry_core::LinkEmbedMode::AutoLoad);
        assert_eq!(
            host.effective_mode(true),
            scry_core::LinkEmbedMode::ClickToLoad
        );
        let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ?t=42s").expect("yt");
        let x_key = LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x");
        let priv_task = host.schedule_autoload_for_keys(1, true, [yt_key.clone()], |ev| ev);
        assert!(priv_task.is_empty());
        assert!(!embed_dir.exists(), "PrivateTab must never create embed_cache dir");

        // Primary X action emits CrossUrlRequest (OpenChild vs OpenPrivateChild).
        let media = crate::media::MediaStore::new();
        let mut out: crate::plugin::PluginOutcome<(), ()> = crate::plugin::PluginOutcome::none();
        let _ = host.handle_action(
            7,
            false,
            LinkEmbedAction::OpenPrimary {
                key: x_key.clone(),
                raw_url: "https://x.com/jack/status/20".into(),
            },
            &media,
            &mut out,
            |_| (),
        );
        assert_eq!(out.cross_url_actions.len(), 1);
        assert_eq!(out.cross_url_actions[0].url, "https://x.com/jack/status/20");
        assert!(matches!(
            out.cross_url_actions[0].mode,
            crate::plugin::CrossUrlMode::OpenChild
        ));

        let mut priv_out: crate::plugin::PluginOutcome<(), ()> =
            crate::plugin::PluginOutcome::none();
        let _ = host.handle_action(
            8,
            true,
            LinkEmbedAction::OpenPrimary {
                key: x_key,
                raw_url: "https://x.com/jack/status/20".into(),
            },
            &media,
            &mut priv_out,
            |_| (),
        );
        assert_eq!(priv_out.cross_url_actions.len(), 1);
        assert!(matches!(
            priv_out.cross_url_actions[0].mode,
            crate::plugin::CrossUrlMode::OpenPrivateChild
        ));

        // OpenBrowser preserves YouTube &t= start timestamp via ForceExternal.
        let browser_url =
            resolve_embed_browser_url(&yt_key, "https://youtu.be/dQw4w9WgXcQ?t=42s");
        assert_eq!(browser_url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s");
        let mut browser_out: crate::plugin::PluginOutcome<(), ()> =
            crate::plugin::PluginOutcome::none();
        let _ = host.handle_action(
            7,
            false,
            LinkEmbedAction::OpenBrowser {
                url: browser_url.clone(),
            },
            &media,
            &mut browser_out,
            |_| (),
        );
        assert_eq!(browser_out.cross_url_actions.len(), 1);
        assert_eq!(browser_out.cross_url_actions[0].url, browser_url);
        assert!(matches!(
            browser_out.cross_url_actions[0].mode,
            crate::plugin::CrossUrlMode::ForceExternal
        ));

        // Hint payload round-trip for Load, OpenPrimary, OpenBrowser + Secondary hint activation.
        for act in [
            LinkEmbedAction::Load {
                key: yt_key.clone(),
                raw_url: "https://youtu.be/dQw4w9WgXcQ?t=42s".into(),
            },
            LinkEmbedAction::OpenPrimary {
                key: yt_key,
                raw_url: "https://youtu.be/dQw4w9WgXcQ?t=42s".into(),
            },
            LinkEmbedAction::OpenBrowser {
                url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s".into(),
            },
        ] {
            let encoded = encode_link_embed_hint_payload(&act);
            assert_eq!(decode_link_embed_hint_payload(&encoded), Some(act.clone()));
            assert_eq!(
                decode_link_embed_hint_action(&encoded, scry_core::HintActivationKind::Primary),
                Some(act)
            );
            assert_eq!(
                decode_link_embed_hint_action(&encoded, scry_core::HintActivationKind::Secondary),
                Some(LinkEmbedAction::OpenBrowser {
                    url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s".into(),
                }),
                "secondary hint activation must open browser with &t= preserved"
            );
        }

        // Off mode produces empty body_blocks.
        host.set_mode(scry_core::LinkEmbedMode::Off);
        let spans = vec![scry_core::RichTextSpan::<()>::plain(
            "Watch https://youtu.be/dQw4w9WgXcQ",
        )];
        assert!(
            host.project_body_blocks("demo", 1, 10, false, &spans, |_| ())
                .is_empty()
        );
    }

    #[test]
    fn test_plugin_link_embed_host_tab_close_and_stale_private_generation_guard() {
        let mut host = PluginLinkEmbedHost::new();
        let mut media = crate::media::MediaStore::new();
        let yt_key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt");
        let make_data = |title: &str, thumb: Option<MediaKey>| LinkEmbedData {
            provider: LinkEmbedProvider::YouTube,
            canonical_url: yt_key.canonical_url.clone(),
            display_url: yt_key.canonical_url.clone(),
            title: title.to_string(),
            author_name: "Author".to_string(),
            author_handle: None,
            body_text: None,
            timestamp_label: None,
            thumbnail_url: None,
            thumbnail_media_key: thumb,
        };

        // (a) `on_tab_closed(tab_id)` evicts only that tab's embed state without disturbing others.
        host.set_tab_state(10, false, yt_key.cache_key(), scry_core::LinkEmbedState::Loading);
        host.set_tab_state(11, false, yt_key.cache_key(), scry_core::LinkEmbedState::Loading);
        host.handle_resolved(
            LinkEmbedResolvedEvent {
                tab_id: 10,
                key: yt_key.clone(),
                is_private: false,
                private_generation: host.private_generation,
                result: Ok(Box::new(make_data("Tab 10 Video", None))),
            },
            &media,
        );
        host.handle_resolved(
            LinkEmbedResolvedEvent {
                tab_id: 11,
                key: yt_key.clone(),
                is_private: false,
                private_generation: host.private_generation,
                result: Ok(Box::new(make_data("Tab 11 Video", None))),
            },
            &media,
        );
        assert!(host.state_for(10, &yt_key, false).is_loaded());
        assert!(host.state_for(11, &yt_key, false).is_loaded());

        host.on_tab_closed(10);
        assert!(
            matches!(
                host.state_for(10, &yt_key, false),
                scry_core::LinkEmbedState::Unloaded
            ),
            "closed tab embed state must be evicted"
        );
        assert!(
            host.state_for(11, &yt_key, false).is_loaded(),
            "other open tabs must remain undisturbed"
        );

        // (a2) Delivering `handle_resolved` after `on_tab_closed(tab_id)` must NOT resurrect the
        // closed tab in `self.tabs` or hydrate private bytes into `MediaStore`.
        let closed_thumb = MediaKey::Ephemeral(format!("embed:thumb:{}", yt_key.cache_key()));
        lock_unpoisoned(&host.service.inner.private_thumbs).insert(
            closed_thumb
                .as_ephemeral_key()
                .expect("ephemeral key")
                .to_string(),
            Arc::from(SAMPLE_JPEG),
        );
        host.handle_resolved(
            LinkEmbedResolvedEvent {
                tab_id: 10,
                key: yt_key.clone(),
                is_private: true,
                private_generation: host.private_generation,
                result: Ok(Box::new(make_data(
                    "Zombie Closed Tab Video",
                    Some(closed_thumb.clone()),
                ))),
            },
            &media,
        );
        assert!(
            !host.tabs.contains_key(&10),
            "handle_resolved after on_tab_closed must never re-insert tab_id into host.tabs"
        );
        assert!(
            media.get_private_bytes(&closed_thumb).is_none(),
            "handle_resolved after on_tab_closed must never hydrate closed tab thumbnails into MediaStore"
        );
        lock_unpoisoned(&host.service.inner.private_thumbs).clear();

        // (b) Stale private `LinkEmbedResolvedEvent` from before `on_all_private_closed()` is
        // ignored and never repopulates `self.tabs` or `MediaStore`.
        let stale_gen = host.private_generation;
        let thumb_key = MediaKey::Ephemeral(format!("embed:thumb:{}", yt_key.cache_key()));
        // Simulate private thumbnail bytes residing in `service.private_thumbs` before purge.
        lock_unpoisoned(&host.service.inner.private_thumbs).insert(
            thumb_key
                .as_ephemeral_key()
                .expect("ephemeral key")
                .to_string(),
            Arc::from(SAMPLE_JPEG),
        );
        host.set_tab_state(20, true, yt_key.cache_key(), scry_core::LinkEmbedState::Loading);
        host.handle_resolved(
            LinkEmbedResolvedEvent {
                tab_id: 20,
                key: yt_key.clone(),
                is_private: true,
                private_generation: stale_gen,
                result: Ok(Box::new(make_data(
                    "Private Video",
                    Some(thumb_key.clone()),
                ))),
            },
            &media,
        );
        assert!(host.state_for(20, &yt_key, true).is_loaded());
        assert!(media.get_private_bytes(&thumb_key).is_some());

        // Close all private tabs and clear ephemeral media.
        host.on_all_private_closed();
        media.clear_private();
        assert_ne!(host.private_generation, stale_gen);
        assert!(matches!(
            host.state_for(20, &yt_key, true),
            scry_core::LinkEmbedState::Unloaded
        ));
        assert!(media.get_private_bytes(&thumb_key).is_none());

        // Re-seed private_thumbs as if an in-flight private fetch finished writing right after
        // `on_all_private_closed()`, then deliver the stale completion event.
        lock_unpoisoned(&host.service.inner.private_thumbs).insert(
            thumb_key
                .as_ephemeral_key()
                .expect("ephemeral key")
                .to_string(),
            Arc::from(SAMPLE_JPEG),
        );
        host.handle_resolved(
            LinkEmbedResolvedEvent {
                tab_id: 20,
                key: yt_key.clone(),
                is_private: true,
                private_generation: stale_gen,
                result: Ok(Box::new(make_data(
                    "Stale Private Video",
                    Some(thumb_key.clone()),
                ))),
            },
            &media,
        );
        assert!(
            !host.tabs.contains_key(&20),
            "stale private completion must never repopulate host.tabs"
        );
        assert!(
            media.get_private_bytes(&thumb_key).is_none(),
            "stale private completion must never repopulate MediaStore"
        );

        // Fresh private completion matching the new `private_generation` is accepted normally.
        host.set_tab_state(21, true, yt_key.cache_key(), scry_core::LinkEmbedState::Loading);
        host.handle_resolved(
            LinkEmbedResolvedEvent {
                tab_id: 21,
                key: yt_key.clone(),
                is_private: true,
                private_generation: host.private_generation,
                result: Ok(Box::new(make_data(
                    "Fresh Private Video",
                    Some(thumb_key.clone()),
                ))),
            },
            &media,
        );
        assert!(host.state_for(21, &yt_key, true).is_loaded());
        assert!(media.get_private_bytes(&thumb_key).is_some());
    }

    #[tokio::test]
    async fn test_clear_private_cache_during_inflight_resolve_never_repopulates_private_caches() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let base = format!("http://{addr}");

        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let entered_bg = Arc::clone(&entered);
        let release_bg = Arc::clone(&release);

        tokio::spawn(async move {
            let mut held_once = false;
            while let Ok((mut sock, _)) = listener.accept().await {
                let entered_req = Arc::clone(&entered_bg);
                let release_req = Arc::clone(&release_bg);
                let should_hold = !held_once;
                held_once = true;
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    if should_hold && path.starts_with("/oembed?") {
                        entered_req.notify_one();
                        release_req.notified().await;
                    }
                    let (ct, body): (&str, Vec<u8>) = if path.starts_with("/oembed?") {
                        (
                            "application/json",
                            br#"{"title":"Inflight Private Video","author_name":"Secret"}"#
                                .to_vec(),
                        )
                    } else {
                        ("image/jpeg", SAMPLE_JPEG.to_vec())
                    };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(&body).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let sandbox = scry_core::TestSandbox::new("link_embed_private_gen_race");
        let cache_dir = sandbox.join("embed_cache");
        let svc = loopback_service(&base, Some(cache_dir), DEFAULT_EMBED_CACHE_TTL, 32);
        let key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");

        // Start a private resolution that pauses inside the upstream oEmbed request.
        let svc_task = svc.clone();
        let key_task = key.clone();
        let resolve_handle = tokio::spawn(async move {
            svc_task
                .resolve(&key_task, true, &ProxyPolicy::direct())
                .await
        });

        // Wait until the upstream fetch is in-flight, then purge private caches.
        entered.notified().await;
        svc.clear_private_cache();
        release.notify_one();

        let resolved = resolve_handle
            .await
            .expect("join resolve")
            .expect("resolve completes");
        assert_eq!(resolved.title, "Inflight Private Video");

        // Stale in-flight private resolution must NOT repopulate `private_mem` or `private_thumbs`.
        assert!(
            svc.peek_cached(&key, true).is_none(),
            "clear_private_cache during in-flight resolve must prevent private_mem repopulation"
        );
        assert!(
            lock_unpoisoned(&svc.inner.private_thumbs).is_empty(),
            "clear_private_cache during in-flight resolve must prevent private_thumbs repopulation"
        );

        // Also verify a subsequent fresh private resolution after the purge succeeds and caches normally.
        let fresh = svc
            .resolve(&key, true, &ProxyPolicy::direct())
            .await
            .expect("fresh private resolve");
        assert!(svc.peek_cached(&key, true).is_some());
        let thumb_key = fresh
            .thumbnail_media_key
            .as_ref()
            .expect("fresh ephemeral thumb key");
        assert_eq!(
            svc.peek_private_thumbnail_bytes(thumb_key).as_deref(),
            Some(SAMPLE_JPEG)
        );
    }

    #[test]
    fn test_disk_cache_rejects_path_traversal_thumb_filename() {
        let sandbox = scry_core::TestSandbox::new("link_embed_thumb_traversal");
        let cache_dir = sandbox.join("embed_cache");
        std::fs::create_dir_all(&cache_dir).expect("create cache dir");

        let outside_file = sandbox.join("escape.jpg");
        std::fs::write(&outside_file, SAMPLE_JPEG).expect("write outside sentinel");

        let key = LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt key");
        let ck = key.cache_key();
        let stem = entry_stem(&ck);
        let json_path = cache_dir.join(format!("{stem}.json"));

        let base_data = LinkEmbedData {
            provider: LinkEmbedProvider::YouTube,
            canonical_url: key.canonical_url.clone(),
            display_url: key.canonical_url.clone(),
            title: "Crafted".into(),
            author_name: "Author".into(),
            author_handle: None,
            body_text: None,
            timestamp_label: None,
            thumbnail_url: None,
            thumbnail_media_key: None,
        };

        // 1. Fresh record with traversal `thumb_filename` must NOT expose outside file.
        let now = unix_now_secs();
        let fresh_rec = DiskEmbedRecord {
            fetched_at_secs: now,
            fetched_at_micros: 0,
            data: base_data.clone(),
            thumb_filename: Some("../escape.jpg".to_string()),
        };
        write_atomic_0600(&json_path, &serde_json::to_vec(&fresh_rec).expect("ser"))
            .expect("write fresh crafted json");
        let loaded = read_disk_cache_entry(&cache_dir, &ck, now, 3600).expect("record loads");
        assert!(
            loaded.thumbnail_media_key.is_none(),
            "traversal thumb_filename must be rejected and not exposed as MediaKey::Disk"
        );
        assert!(outside_file.exists(), "outside file must remain untouched");

        // 2. Expired record with traversal `thumb_filename` must NOT delete outside file.
        let expired_rec = DiskEmbedRecord {
            fetched_at_secs: 1,
            fetched_at_micros: 0,
            data: base_data.clone(),
            thumb_filename: Some("../escape.jpg".to_string()),
        };
        write_atomic_0600(&json_path, &serde_json::to_vec(&expired_rec).expect("ser"))
            .expect("write expired crafted json");
        assert!(read_disk_cache_entry(&cache_dir, &ck, now, 60).is_none());
        assert!(
            outside_file.exists(),
            "expired record with traversal thumb_filename must never delete outside files"
        );

        // 3. Eviction with traversal `thumb_filename` must NOT delete outside file.
        write_atomic_0600(&json_path, &serde_json::to_vec(&expired_rec).expect("ser"))
            .expect("write eviction crafted json");
        let keep_stem = entry_stem("yt:BBBBBBBBBBB");
        let keep_json = cache_dir.join(format!("{keep_stem}.json"));
        let keep_rec = DiskEmbedRecord {
            fetched_at_secs: now,
            fetched_at_micros: 0,
            data: base_data,
            thumb_filename: None,
        };
        write_atomic_0600(&keep_json, &serde_json::to_vec(&keep_rec).expect("ser"))
            .expect("write keep json");
        let _ = enforce_disk_cache_cap(&cache_dir, 1, &keep_stem);
        assert!(
            outside_file.exists(),
            "cache eviction with traversal thumb_filename must never delete outside files"
        );
    }
}
