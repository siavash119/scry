//! Hybrid Hacker News HTTP client:
//! - **Firebase `v0`** (`https://hacker-news.firebaseio.com/v0/`): ranked feeds (`topstories.json`,
//!   `newstories.json`, `beststories.json`, `askstories.json`, `showstories.json`, `jobstories.json`),
//!   user profiles (`user/{handle}.json`), story hydration (`item/{id}.json`), and automatic
//!   recursive comment-tree fallback when Algolia has not indexed a brand-new item.
//! - **Algolia HN API** (`https://hn.algolia.com/api/v1/`): 1-request full comment trees
//!   (`items/{id}`) and full-text search (`search` / `search_by_date`).
//!
//! All outbound requests are paced through [`EndpointRateLimiter`] and guarded by
//! [`SandboxRedirectGuard`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT};
use scry_runtime::http::{
    SandboxRedirectGuard, log_http_error, log_http_request, log_http_response,
    read_response_bytes_capped,
};
use scry_runtime::rate_limiter::{
    EndpointBucketConfig, EndpointRateLimitConfig, EndpointRateLimiter, RequestPriority,
};
use serde_json::Value;

use crate::model::comment::{HnComment, HnCommentNode, HnCommentTree};
use crate::model::route::{HnFeedKind, HnSearchSort};
use crate::model::story::{HnListingPage, HnStory, HnUserProfile, extract_domain_from_url};

pub const DEFAULT_HN_FIREBASE_BASE_URL: &str = "https://hacker-news.firebaseio.com/v0";
pub const DEFAULT_HN_ALGOLIA_BASE_URL: &str = "https://hn.algolia.com/api/v1";
pub const HN_PAGE_SIZE: usize = 30;
const MAX_HN_JSON_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const MAX_FIREBASE_FALLBACK_NODES: usize = 400;
const MAX_FIREBASE_FALLBACK_DEPTH: u16 = 12;

#[derive(Debug, Clone)]
pub enum HnClientError {
    RateLimited { retry_after_secs: u64, message: String },
    Network(String),
    NotFound(String),
    Parse(String),
}

impl std::fmt::Display for HnClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RateLimited { message, .. } => write!(f, "{message}"),
            Self::Network(e) | Self::NotFound(e) | Self::Parse(e) => write!(f, "{e}"),
        }
    }
}

#[derive(Clone)]
pub struct HnClient {
    http: reqwest::Client,
    firebase_base_url: String,
    algolia_base_url: String,
    limiter: Arc<EndpointRateLimiter>,
    sandbox_guard: SandboxRedirectGuard,
}

impl HnClient {
    pub fn new(request_interval_ms: u64, enforce_rate_limits: bool) -> Self {
        Self::with_base_urls(
            DEFAULT_HN_FIREBASE_BASE_URL,
            DEFAULT_HN_ALGOLIA_BASE_URL,
            request_interval_ms,
            enforce_rate_limits,
        )
    }

    pub fn with_base_urls(
        firebase_base_url: impl Into<String>,
        algolia_base_url: impl Into<String>,
        request_interval_ms: u64,
        enforce_rate_limits: bool,
    ) -> Self {
        let fb = firebase_base_url.into().trim_end_matches('/').to_string();
        let ag = algolia_base_url.into().trim_end_matches('/').to_string();
        let sandbox_guard = SandboxRedirectGuard::new(scry_core::is_test_env(), 5);
        let http = scry_runtime::http::build_origin_http_client(
            Some(Duration::from_secs(20)),
            Some(sandbox_guard.clone()),
        )
        .unwrap_or_else(|_| reqwest::Client::new());

        let interval = if enforce_rate_limits {
            Duration::from_millis(request_interval_ms.max(25))
        } else {
            Duration::from_millis(0)
        };
        let cfg = EndpointRateLimitConfig {
            enforce_rate_limits,
            default_bucket: EndpointBucketConfig {
                min_interval: interval,
                burst: 6,
                background_floor: 1,
            },
            ..Default::default()
        };

        Self {
            http,
            firebase_base_url: fb,
            algolia_base_url: ag,
            limiter: Arc::new(EndpointRateLimiter::new(cfg)),
            sandbox_guard,
        }
    }

    pub fn set_sandboxed(&self, sandboxed: bool) {
        self.sandbox_guard.set_sandboxed(sandboxed);
    }

    pub fn firebase_base_url(&self) -> &str {
        &self.firebase_base_url
    }

    pub fn algolia_base_url(&self) -> &str {
        &self.algolia_base_url
    }

    async fn get_json(
        &self,
        bucket: &str,
        url: &str,
        user_agent: &str,
        priority: RequestPriority,
    ) -> Result<Value, HnClientError> {
        if self.sandbox_guard.is_sandboxed() && !scry_runtime::is_loopback_url(url) {
            return Err(HnClientError::Network(format!(
                "Blocked non-loopback request in sandboxed mode: {url}"
            )));
        }

        self.limiter.acquire(bucket, priority).await;

        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        if let Ok(ua) = HeaderValue::from_str(user_agent) {
            headers.insert(USER_AGENT, ua);
        }

        let started = Instant::now();
        log_http_request("hn", "GET", url, bucket);
        let resp = self
            .http
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| {
                log_http_error("hn", "GET", url, &e.to_string());
                HnClientError::Network(format!("HTTP request failed for {url}: {e}"))
            })?;

        let status = resp.status();
        let bytes = read_response_bytes_capped(resp, MAX_HN_JSON_RESPONSE_BYTES, url)
            .await
            .map_err(|e| HnClientError::Network(format!("Read body failed for {url}: {e}")))?;
        log_http_response(
            "hn",
            "GET",
            url,
            status.as_u16(),
            started.elapsed().as_millis(),
            bytes.len(),
        );

        if status.as_u16() == 429 {
            return Err(HnClientError::RateLimited {
                retry_after_secs: 5,
                message: format!("Rate limited (429) on {url}"),
            });
        }
        if status.as_u16() == 404 {
            return Err(HnClientError::NotFound(format!("Not found (404): {url}")));
        }
        if !status.is_success() {
            return Err(HnClientError::Network(format!(
                "HTTP {} for {url}",
                status.as_u16()
            )));
        }

        serde_json::from_slice(&bytes)
            .map_err(|e| HnClientError::Parse(format!("Invalid JSON from {url}: {e}")))
    }

    /// Fetches a ranked Firebase feed (`topstories.json`, etc.) and hydrates the first page of 30 stories.
    pub async fn fetch_feed(
        &self,
        kind: HnFeedKind,
        user_agent: &str,
    ) -> Result<HnListingPage, HnClientError> {
        let ids_url = format!("{}/{}", self.firebase_base_url, kind.firebase_endpoint());
        let val = self
            .get_json("hn_firebase", &ids_url, user_agent, RequestPriority::Interactive)
            .await?;
        let all_ids: Vec<u64> = val
            .as_array()
            .ok_or_else(|| HnClientError::Parse("Expected JSON array of story IDs".to_string()))?
            .iter()
            .filter_map(Value::as_u64)
            .collect();

        let page_ids: Vec<u64> = all_ids.iter().copied().take(HN_PAGE_SIZE).collect();
        let next_offset = page_ids.len();
        let stories = self.hydrate_stories(&page_ids, user_agent).await;

        Ok(HnListingPage {
            stories,
            all_ids,
            next_offset,
            total_pages: None,
            user_profile: None,
            fetched_at_unix: now_unix_u64(),
        })
    }

    /// Hydrates the next page of 30 stories from an existing Firebase ID list.
    pub async fn fetch_more_from_ids(
        &self,
        all_ids: &[u64],
        offset: usize,
        user_agent: &str,
    ) -> Result<(Vec<HnStory>, usize), HnClientError> {
        if offset >= all_ids.len() {
            return Ok((Vec::new(), offset));
        }
        let end = offset.saturating_add(HN_PAGE_SIZE).min(all_ids.len());
        let slice = &all_ids[offset..end];
        let stories = self.hydrate_stories(slice, user_agent).await;
        Ok((stories, end))
    }

    /// Hydrates a slice of Firebase item IDs into [`HnStory`] records (preserving input order).
    async fn hydrate_stories(&self, ids: &[u64], user_agent: &str) -> Vec<HnStory> {
        let mut out = Vec::with_capacity(ids.len());
        // Bounded batch concurrency (6 concurrent fetches) for fast yet polite hydration.
        for chunk in ids.chunks(6) {
            let mut handles = Vec::with_capacity(chunk.len());
            for &id in chunk {
                let client = self.clone();
                let ua = user_agent.to_string();
                handles.push(tokio::spawn(async move {
                    let url = format!("{}/item/{id}.json", client.firebase_base_url);
                    let val = client
                        .get_json("hn_firebase", &url, &ua, RequestPriority::Interactive)
                        .await
                        .ok()?;
                    parse_firebase_story(&val)
                }));
            }
            for handle in handles {
                if let Ok(Some(story)) = handle.await
                    && !story.deleted
                    && !story.dead
                {
                    out.push(story);
                }
            }
        }
        out
    }

    /// Fetches a user profile from Firebase and hydrates their first 30 submitted stories.
    pub async fn fetch_user(
        &self,
        handle: &str,
        user_agent: &str,
    ) -> Result<HnListingPage, HnClientError> {
        let encoded_handle = percent_encode_param(handle);
        let url = format!("{}/user/{encoded_handle}.json", self.firebase_base_url);
        let val = self
            .get_json("hn_firebase", &url, user_agent, RequestPriority::Interactive)
            .await?;
        if val.is_null() {
            return Err(HnClientError::NotFound(format!(
                "Hacker News user '{handle}' not found"
            )));
        }
        let submitted: Vec<u64> = val
            .get("submitted")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        let profile = HnUserProfile {
            id: val
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(handle)
                .to_string(),
            created_utc: val.get("created").and_then(Value::as_u64).unwrap_or(0),
            karma: val.get("karma").and_then(Value::as_i64).unwrap_or(0),
            about_html: val
                .get("about")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string),
            submitted: submitted.clone(),
        };

        let page_ids: Vec<u64> = submitted.iter().copied().take(HN_PAGE_SIZE).collect();
        let next_offset = page_ids.len();
        let stories = self.hydrate_stories(&page_ids, user_agent).await;

        Ok(HnListingPage {
            stories,
            all_ids: submitted,
            next_offset,
            total_pages: None,
            user_profile: Some(profile),
            fetched_at_unix: now_unix_u64(),
        })
    }

    /// Queries Algolia HN search (`search` or `search_by_date`) for stories matching `query`.
    pub async fn fetch_search(
        &self,
        query: &str,
        sort: HnSearchSort,
        page: usize,
        user_agent: &str,
    ) -> Result<HnListingPage, HnClientError> {
        let encoded_q = percent_encode_param(query);
        let url = format!(
            "{}/{}?query={encoded_q}&tags=story&page={page}&hitsPerPage={HN_PAGE_SIZE}",
            self.algolia_base_url,
            sort.algolia_endpoint(),
        );
        let val = self
            .get_json("hn_algolia", &url, user_agent, RequestPriority::Interactive)
            .await?;
        let hits = val
            .get("hits")
            .and_then(Value::as_array)
            .ok_or_else(|| HnClientError::Parse("Algolia search missing `hits` array".to_string()))?;
        let nb_pages = val
            .get("nbPages")
            .and_then(Value::as_u64)
            .unwrap_or(1) as usize;

        let mut stories = Vec::with_capacity(hits.len());
        for hit in hits {
            if let Some(story) = parse_algolia_hit_story(hit) {
                stories.push(story);
            }
        }

        Ok(HnListingPage {
            stories,
            all_ids: Vec::new(),
            next_offset: page.saturating_add(1),
            total_pages: Some(nb_pages),
            user_profile: None,
            fetched_at_unix: now_unix_u64(),
        })
    }

    /// Fetches a full HN discussion thread:
    /// 1. Primary: single HTTP request to Algolia `items/{id}`.
    /// 2. Fallback: if Algolia returns 404/network/parse error (e.g. brand-new story not yet indexed),
    ///    automatically falls back to Firebase `item/{id}.json` + recursive kids hydration.
    pub async fn fetch_thread(
        &self,
        story_id: u64,
        user_agent: &str,
    ) -> Result<HnCommentTree, HnClientError> {
        let algolia_url = format!("{}/items/{story_id}", self.algolia_base_url);
        if let Ok(val) = self
            .get_json("hn_algolia", &algolia_url, user_agent, RequestPriority::Interactive)
            .await
            && let Some(tree) = parse_algolia_item_tree(&val, story_id)
        {
            return Ok(tree);
        }

        // Automatic Firebase fallback
        self.fetch_thread_via_firebase(story_id, user_agent).await
    }

    async fn fetch_thread_via_firebase(
        &self,
        story_id: u64,
        user_agent: &str,
    ) -> Result<HnCommentTree, HnClientError> {
        let url = format!("{}/item/{story_id}.json", self.firebase_base_url);
        let val = self
            .get_json("hn_firebase", &url, user_agent, RequestPriority::Interactive)
            .await?;
        if val.is_null() {
            return Err(HnClientError::NotFound(format!(
                "Hacker News item #{story_id} not found"
            )));
        }
        let story = parse_firebase_story(&val).ok_or_else(|| {
            HnClientError::Parse(format!("Could not parse Firebase item #{story_id}"))
        })?;
        let mut remaining_budget = MAX_FIREBASE_FALLBACK_NODES;
        let roots = self
            .fetch_firebase_kids_recursive(
                &story.kids,
                story.id,
                0,
                user_agent,
                &mut remaining_budget,
            )
            .await;
        Ok(HnCommentTree {
            story,
            roots,
            fetched_at_unix: now_unix_u64(),
            source: "firebase".to_string(),
        })
    }

    fn fetch_firebase_kids_recursive<'a>(
        &'a self,
        kids: &'a [u64],
        parent_id: u64,
        depth: u16,
        user_agent: &'a str,
        remaining_budget: &'a mut usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<HnCommentNode>> + Send + 'a>> {
        Box::pin(async move {
            if kids.is_empty() || depth > MAX_FIREBASE_FALLBACK_DEPTH || *remaining_budget == 0 {
                return Vec::new();
            }
            let mut nodes = Vec::new();
            for &kid_id in kids {
                if *remaining_budget == 0 {
                    break;
                }
                *remaining_budget = remaining_budget.saturating_sub(1);
                let url = format!("{}/item/{kid_id}.json", self.firebase_base_url);
                let Ok(val) = self
                    .get_json("hn_firebase", &url, user_agent, RequestPriority::Interactive)
                    .await
                else {
                    continue;
                };
                if val.is_null() {
                    continue;
                }
                let child_kids: Vec<u64> = val
                    .get("kids")
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().filter_map(Value::as_u64).collect())
                    .unwrap_or_default();
                let comment = HnComment {
                    id: val.get("id").and_then(Value::as_u64).unwrap_or(kid_id),
                    parent_id: val.get("parent").and_then(Value::as_u64).unwrap_or(parent_id),
                    author: val
                        .get("by")
                        .and_then(Value::as_str)
                        .unwrap_or("[deleted]")
                        .to_string(),
                    created_utc: val.get("time").and_then(Value::as_u64).unwrap_or(0),
                    text_html: val
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    dead: val.get("dead").and_then(Value::as_bool).unwrap_or(false),
                    deleted: val.get("deleted").and_then(Value::as_bool).unwrap_or(false),
                    depth,
                };
                let children = self
                    .fetch_firebase_kids_recursive(
                        &child_kids,
                        comment.id,
                        depth.saturating_add(1),
                        user_agent,
                        remaining_budget,
                    )
                    .await;
                nodes.push(HnCommentNode { comment, children });
            }
            nodes
        })
    }
}

fn parse_firebase_story(val: &Value) -> Option<HnStory> {
    if val.is_null() {
        return None;
    }
    let id = val.get("id")?.as_u64()?;
    let item_type = val
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("story")
        .to_string();
    // Skip comments when hydrating user `submitted` lists unless explicitly requested as root item.
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            if item_type == "comment" {
                format!("Comment #{id}")
            } else {
                format!("HN Item #{id}")
            }
        });
    let url = val
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_string);
    let domain = url.as_deref().and_then(extract_domain_from_url);
    let kids = val
        .get("kids")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();

    Some(HnStory {
        id,
        title,
        author: val
            .get("by")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        score: val.get("score").and_then(Value::as_i64).unwrap_or(0),
        descendants: val.get("descendants").and_then(Value::as_u64).unwrap_or(0),
        created_utc: val.get("time").and_then(Value::as_u64).unwrap_or(0),
        url,
        domain,
        text_html: val
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string),
        item_type,
        dead: val.get("dead").and_then(Value::as_bool).unwrap_or(false),
        deleted: val.get("deleted").and_then(Value::as_bool).unwrap_or(false),
        kids,
    })
}

fn parse_algolia_hit_story(hit: &Value) -> Option<HnStory> {
    let id = hit
        .get("objectID")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| hit.get("story_id").and_then(Value::as_u64))?;
    let title = hit
        .get("title")
        .and_then(Value::as_str)
        .or_else(|| hit.get("story_title").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }
    let url = hit
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_string);
    let domain = url.as_deref().and_then(extract_domain_from_url);
    Some(HnStory {
        id,
        title,
        author: hit
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        score: hit.get("points").and_then(Value::as_i64).unwrap_or(0),
        descendants: hit.get("num_comments").and_then(Value::as_u64).unwrap_or(0),
        created_utc: hit.get("created_at_i").and_then(Value::as_u64).unwrap_or(0),
        url,
        domain,
        text_html: hit
            .get("story_text")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string),
        item_type: "story".to_string(),
        dead: false,
        deleted: false,
        kids: Vec::new(),
    })
}

fn parse_algolia_item_tree(val: &Value, _expected_id: u64) -> Option<HnCommentTree> {
    let id = val.get("id").and_then(Value::as_u64)?;
    let item_type = val
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("story")
        .to_string();
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("HN Item #{id}"));
    let url = val
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_string);
    let domain = url.as_deref().and_then(extract_domain_from_url);

    let roots = val
        .get("children")
        .and_then(Value::as_array)
        .map(|arr| parse_algolia_children(arr, id, 0))
        .unwrap_or_default();

    let total_comments = count_tree_nodes(&roots) as u64;
    let story = HnStory {
        id,
        title,
        author: val
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        score: val.get("points").and_then(Value::as_i64).unwrap_or(0),
        descendants: total_comments,
        created_utc: val.get("created_at_i").and_then(Value::as_u64).unwrap_or(0),
        url,
        domain,
        text_html: val
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string),
        item_type,
        dead: false,
        deleted: false,
        kids: roots.iter().map(|n| n.comment.id).collect(),
    };

    Some(HnCommentTree {
        story,
        roots,
        fetched_at_unix: now_unix_u64(),
        source: "algolia".to_string(),
    })
}

fn parse_algolia_children(arr: &[Value], parent_id: u64, depth: u16) -> Vec<HnCommentNode> {
    let mut out = Vec::new();
    for item in arr {
        let Some(id) = item.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let author_opt = item.get("author").and_then(Value::as_str);
        let text_opt = item.get("text").and_then(Value::as_str);
        let deleted = author_opt.is_none() && text_opt.is_none();
        let text_html = text_opt.unwrap_or("").to_string();
        let dead = text_html.trim() == "[dead]" || text_html.trim() == "[flagged]";
        let children = item
            .get("children")
            .and_then(Value::as_array)
            .map(|c| parse_algolia_children(c, id, depth.saturating_add(1)))
            .unwrap_or_default();
        out.push(HnCommentNode {
            comment: HnComment {
                id,
                parent_id: item
                    .get("parent_id")
                    .and_then(Value::as_u64)
                    .unwrap_or(parent_id),
                author: author_opt.unwrap_or("[deleted]").to_string(),
                created_utc: item.get("created_at_i").and_then(Value::as_u64).unwrap_or(0),
                text_html,
                dead,
                deleted,
                depth,
            },
            children,
        });
    }
    out
}

fn count_tree_nodes(nodes: &[HnCommentNode]) -> usize {
    nodes.iter().map(|n| 1 + count_tree_nodes(&n.children)).sum()
}

fn percent_encode_param(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else if byte == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn now_unix_u64() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
