use std::collections::HashSet;

use serde_json::Value;

use crate::model::post::{XEntityUrl, unescape_x_html_entities, unwrap_tco_urls};
use crate::model::route::{HomeTimelineMode, SearchTab, UserProfileTab};
use crate::model::timeline::{TimelinePage, UserProfileFetchOutcome, XTrendItem, XUserProfile};

use super::conversation::parse_graphql_tweet_node;
use super::{XClient, XClientError, XEndpoints};

pub fn extract_urt_instructions(json: &Value) -> Vec<Value> {
    let pointers = [
        "/data/home/home_timeline_urt/instructions",
        "/data/search_by_raw_query/search_timeline/timeline/instructions",
        "/data/bookmark_timeline_v2/timeline/instructions",
        "/data/list/tweets_timeline/timeline/instructions",
        "/data/list/timeline_response/timeline/instructions",
        "/data/user/result/timeline_v2/timeline/instructions",
        "/data/user/result/timeline/timeline/instructions",
        "/data/timeline/timeline/instructions",
        "/data/timeline_by_id/timeline/instructions",
        "/data/generic_timeline_by_id/timeline/instructions",
        "/data/explore_page/body/initialTimeline/timeline/timeline/instructions",
    ];
    for ptr in pointers {
        if let Some(arr) = json.pointer(ptr).and_then(Value::as_array) {
            return arr.clone();
        }
    }
    Vec::new()
}

pub fn percent_decode_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

fn extract_query_from_trend_url(raw_url: &str) -> Option<String> {
    if let Some(q_idx) = raw_url.find("query=") {
        let rest = &raw_url[q_idx + 6..];
        let val = rest.split('&').next().unwrap_or(rest);
        let decoded = percent_decode_component(val).trim().to_string();
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    if let Some(q_idx) = raw_url.find("q=") {
        let rest = &raw_url[q_idx + 2..];
        let val = rest.split('&').next().unwrap_or(rest);
        let decoded = percent_decode_component(val).trim().to_string();
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    None
}

fn parse_urt_trend_item(ic: &Value, next_rank: usize) -> Option<XTrendItem> {
    let item_type = ic
        .get("itemType")
        .or_else(|| ic.get("__typename"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !item_type.contains("Trend") {
        return None;
    }
    let name = ic.get("name").and_then(Value::as_str)?.trim();
    if name.is_empty() {
        return None;
    }
    let url_str = ic
        .pointer("/trend_url/url")
        .or_else(|| ic.pointer("/trendUrl/url"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let query = extract_query_from_trend_url(url_str).unwrap_or_else(|| name.to_string());
    let domain_context = ic
        .pointer("/trend_metadata/domain_context")
        .or_else(|| ic.pointer("/trendMetadata/domainContext"))
        .or_else(|| ic.pointer("/social_context/text"))
        .and_then(Value::as_str)
        .map(unescape_x_html_entities)
        .filter(|s| !s.trim().is_empty());

    let meta_desc = ic
        .pointer("/trend_metadata/meta_description")
        .or_else(|| ic.pointer("/trendMetadata/metaDescription"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let tweet_volume = parse_compact_volume(meta_desc);

    let rank = ic
        .get("rank")
        .and_then(|r| r.as_u64().or_else(|| r.as_str()?.parse::<u64>().ok()))
        .map(|r| r as usize)
        .unwrap_or(next_rank);

    Some(XTrendItem {
        rank,
        name: unescape_x_html_entities(name),
        query,
        tweet_volume,
        domain_context,
    })
}

fn parse_compact_volume(desc: &str) -> Option<u64> {
    let token = desc.split_whitespace().next()?;
    let cleaned = token.replace(',', "");
    if let Some(num) = cleaned.strip_suffix('K').or_else(|| cleaned.strip_suffix('k')) {
        let v: f64 = num.parse().ok()?;
        return Some((v * 1_000.0).round() as u64);
    }
    if let Some(num) = cleaned.strip_suffix('M').or_else(|| cleaned.strip_suffix('m')) {
        let v: f64 = num.parse().ok()?;
        return Some((v * 1_000_000.0).round() as u64);
    }
    cleaned.parse::<u64>().ok()
}

fn inspect_cursor_node(
    entry_id: &str,
    node: &Value,
    top_cursor: &mut Option<String>,
    bottom_cursor: &mut Option<String>,
) -> bool {
    let item_type = node
        .get("itemType")
        .or_else(|| node.get("entryType"))
        .or_else(|| node.get("__typename"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !item_type.contains("Cursor") && !entry_id.starts_with("cursor-") {
        return false;
    }
    let Some(val) = node.get("value").and_then(Value::as_str).map(str::trim) else {
        return false;
    };
    if val.is_empty() {
        return false;
    }
    let ctype = node
        .get("cursorType")
        .and_then(Value::as_str)
        .unwrap_or("");
    if ctype.eq_ignore_ascii_case("Bottom") || entry_id.starts_with("cursor-bottom") {
        *bottom_cursor = Some(val.to_string());
        return true;
    }
    if ctype.eq_ignore_ascii_case("Top") || entry_id.starts_with("cursor-top") {
        *top_cursor = Some(val.to_string());
        return true;
    }
    false
}

struct UrtAccumulator {
    seen_ids: HashSet<u64>,
    page: TimelinePage,
}

impl UrtAccumulator {
    fn new() -> Self {
        Self {
            seen_ids: HashSet::new(),
            page: TimelinePage::default(),
        }
    }

    fn inspect_cursor(&mut self, entry_id: &str, node: &Value) -> bool {
        inspect_cursor_node(
            entry_id,
            node,
            &mut self.page.top_cursor,
            &mut self.page.bottom_cursor,
        )
    }

    fn collect_item(&mut self, entry_id: &str, ic: &Value, endpoints: &XEndpoints) {
        if self.inspect_cursor(entry_id, ic) {
            return;
        }
        if let Some(tr) = parse_urt_trend_item(ic, self.page.trends.len() + 1) {
            if !self
                .page
                .trends
                .iter()
                .any(|existing| existing.name == tr.name)
            {
                self.page.trends.push(tr);
            }
            return;
        }
        if let Some(res) = ic.pointer("/tweet_results/result")
            && let Some(post) = parse_graphql_tweet_node(res, endpoints, 0)
            && !post.is_tombstone
            && self.seen_ids.insert(post.status_id)
        {
            self.page.posts.push(post);
        }
    }
}

pub fn parse_urt_timeline_response(json: &Value, endpoints: &XEndpoints) -> TimelinePage {
    let instructions = extract_urt_instructions(json);
    parse_urt_timeline_instructions(&instructions, endpoints)
}

pub fn parse_urt_timeline_instructions(
    instructions: &[Value],
    endpoints: &XEndpoints,
) -> TimelinePage {
    let mut acc = UrtAccumulator::new();

    for inst in instructions {
        let inst_type = inst
            .get("type")
            .or_else(|| inst.get("__typename"))
            .and_then(Value::as_str)
            .unwrap_or("");

        if (inst_type == "TimelinePinEntry" || inst_type == "TimelineReplaceEntry")
            && let Some(entry) = inst.get("entry")
        {
            let entry_id = entry.get("entryId").and_then(Value::as_str).unwrap_or("");
            if let Some(content) = entry.get("content") {
                if acc.inspect_cursor(entry_id, content) {
                    continue;
                }
                if let Some(ic) = content.get("itemContent") {
                    acc.collect_item(entry_id, ic, endpoints);
                }
            }
        } else if inst_type == "TimelineAddEntries"
            && let Some(entries) = inst.get("entries").and_then(Value::as_array)
        {
            for entry in entries {
                let entry_id = entry.get("entryId").and_then(Value::as_str).unwrap_or("");
                if entry_id.starts_with("promoted-") || entry_id.starts_with("who-to-follow-") {
                    continue;
                }
                let Some(content) = entry.get("content") else {
                    continue;
                };
                if acc.inspect_cursor(entry_id, content) {
                    continue;
                }
                if let Some(ic) = content.get("itemContent") {
                    acc.collect_item(entry_id, ic, endpoints);
                } else if let Some(items) = content.get("items").and_then(Value::as_array) {
                    for m_item in items {
                        let m_id = m_item
                            .get("entryId")
                            .and_then(Value::as_str)
                            .unwrap_or(entry_id);
                        if m_id.contains("promoted") {
                            continue;
                        }
                        if let Some(ic) = m_item.pointer("/item/itemContent") {
                            acc.collect_item(m_id, ic, endpoints);
                        }
                    }
                }
            }
        } else if inst_type == "TimelineAddToModule"
            && let Some(items) = inst.get("moduleItems").and_then(Value::as_array)
        {
            for m_item in items {
                let m_id = m_item.get("entryId").and_then(Value::as_str).unwrap_or("");
                if let Some(ic) = m_item.pointer("/item/itemContent") {
                    acc.collect_item(m_id, ic, endpoints);
                }
            }
        }
    }

    acc.page
}

pub async fn fetch_home_timeline(
    client: &XClient,
    mode: HomeTimelineMode,
    cursor: Option<&str>,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    fetch_home_timeline_with_priority(
        client,
        mode,
        cursor,
        bough_runtime::RequestPriority::Interactive,
        is_private,
        is_sandboxed,
    )
    .await
}

pub async fn fetch_home_timeline_with_priority(
    client: &XClient,
    mode: HomeTimelineMode,
    cursor: Option<&str>,
    priority: bough_runtime::RequestPriority,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    let op_name = match mode {
        HomeTimelineMode::Following => "HomeLatestTimeline",
        HomeTimelineMode::ForYou => "HomeTimeline",
    };
    let mut vars = serde_json::json!({
        "count": 20,
        "includePromotedContent": false,
        "latestControlAvailable": true,
        "requestContext": "launch"
    });
    if let Some(c) = cursor.filter(|s| !s.trim().is_empty())
        && let Some(obj) = vars.as_object_mut()
    {
        obj.insert("cursor".to_string(), Value::String(c.to_string()));
    }
    let json = client
        .graphql_get_with_priority(op_name, vars, priority, is_private, is_sandboxed)
        .await?;
    Ok(parse_urt_timeline_response(&json, &client.endpoints))
}

pub async fn fetch_search_timeline(
    client: &XClient,
    query: &str,
    tab: SearchTab,
    cursor: Option<&str>,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    fetch_search_timeline_with_priority(
        client,
        query,
        tab,
        cursor,
        bough_runtime::RequestPriority::Interactive,
        is_private,
        is_sandboxed,
    )
    .await
}

pub async fn fetch_search_timeline_with_priority(
    client: &XClient,
    query: &str,
    tab: SearchTab,
    cursor: Option<&str>,
    priority: bough_runtime::RequestPriority,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    let product = match tab {
        SearchTab::Top => "Top",
        SearchTab::Latest => "Latest",
        SearchTab::Media => "Media",
    };
    let mut vars = serde_json::json!({
        "rawQuery": query,
        "count": 20,
        "querySource": "typed_query",
        "product": product
    });
    if let Some(c) = cursor.filter(|s| !s.trim().is_empty())
        && let Some(obj) = vars.as_object_mut()
    {
        obj.insert("cursor".to_string(), Value::String(c.to_string()));
    }
    let json = client
        .graphql_get_with_priority("SearchTimeline", vars, priority, is_private, is_sandboxed)
        .await?;
    Ok(parse_urt_timeline_response(&json, &client.endpoints))
}

pub async fn fetch_bookmarks_timeline(
    client: &XClient,
    cursor: Option<&str>,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    fetch_bookmarks_timeline_with_priority(
        client,
        cursor,
        bough_runtime::RequestPriority::Interactive,
        is_private,
        is_sandboxed,
    )
    .await
}

pub async fn fetch_bookmarks_timeline_with_priority(
    client: &XClient,
    cursor: Option<&str>,
    priority: bough_runtime::RequestPriority,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    let mut vars = serde_json::json!({
        "count": 20,
        "includePromotedContent": false
    });
    if let Some(c) = cursor.filter(|s| !s.trim().is_empty())
        && let Some(obj) = vars.as_object_mut()
    {
        obj.insert("cursor".to_string(), Value::String(c.to_string()));
    }
    let json = client
        .graphql_get_with_priority("Bookmarks", vars, priority, is_private, is_sandboxed)
        .await?;
    Ok(parse_urt_timeline_response(&json, &client.endpoints))
}

pub async fn fetch_list_timeline(
    client: &XClient,
    list_id: u64,
    cursor: Option<&str>,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    fetch_list_timeline_with_priority(
        client,
        list_id,
        cursor,
        bough_runtime::RequestPriority::Interactive,
        is_private,
        is_sandboxed,
    )
    .await
}

pub async fn fetch_list_timeline_with_priority(
    client: &XClient,
    list_id: u64,
    cursor: Option<&str>,
    priority: bough_runtime::RequestPriority,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    let mut vars = serde_json::json!({
        "listId": list_id.to_string(),
        "count": 20
    });
    if let Some(c) = cursor.filter(|s| !s.trim().is_empty())
        && let Some(obj) = vars.as_object_mut()
    {
        obj.insert("cursor".to_string(), Value::String(c.to_string()));
    }
    let json = client
        .graphql_get_with_priority(
            "ListLatestTweetsTimeline",
            vars,
            priority,
            is_private,
            is_sandboxed,
        )
        .await?;
    Ok(parse_urt_timeline_response(&json, &client.endpoints))
}

fn rewrite_profile_cdn_url(raw_url: &str, endpoints: &XEndpoints) -> String {
    let trimmed = raw_url.trim();
    for prefix in ["https://pbs.twimg.com", "http://pbs.twimg.com"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return format!("{}{rest}", endpoints.pbs_origin.trim_end_matches('/'));
        }
    }
    trimmed.to_string()
}

fn parse_entity_url_slice(urls_val: Option<&Value>) -> Vec<XEntityUrl> {
    let Some(arr) = urls_val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|u| {
            let short = u.get("url")?.as_str()?.to_string();
            let expanded = u
                .get("expanded_url")
                .and_then(Value::as_str)
                .unwrap_or(&short)
                .to_string();
            let display = u
                .get("display_url")
                .and_then(Value::as_str)
                .unwrap_or(&expanded)
                .to_string();
            Some(XEntityUrl {
                short_url: short,
                expanded_url: expanded,
                display_url: display,
            })
        })
        .collect()
}

pub fn parse_user_profile_response(json: &Value, endpoints: &XEndpoints) -> Option<XUserProfile> {
    let mut u = json.pointer("/data/user/result")?;
    if u.get("__typename").and_then(Value::as_str) == Some("UserUnavailable") {
        return None;
    }
    if let Some(inner) = u.get("user") {
        u = inner;
    }
    let rest_id = u.get("rest_id").and_then(Value::as_str)?.trim().to_string();
    if rest_id.is_empty() {
        return None;
    }
    let legacy = u.get("legacy");
    let core = u.get("core");
    let name = core
        .and_then(|c| c.get("name"))
        .or_else(|| legacy.and_then(|l| l.get("name")))
        .and_then(Value::as_str)
        .unwrap_or("Unknown");
    let handle = core
        .and_then(|c| c.get("screen_name"))
        .or_else(|| legacy.and_then(|l| l.get("screen_name")))
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();

    let raw_bio = legacy
        .and_then(|l| l.get("description"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let bio_urls =
        parse_entity_url_slice(legacy.and_then(|l| l.pointer("/entities/description/urls")));
    let bio = unwrap_tco_urls(raw_bio, &bio_urls);

    let site_urls = parse_entity_url_slice(legacy.and_then(|l| l.pointer("/entities/url/urls")));
    let website_url = site_urls
        .first()
        .map(|e| e.expanded_url.clone())
        .or_else(|| {
            legacy
                .and_then(|l| l.get("url"))
                .and_then(Value::as_str)
                .map(|raw| unwrap_tco_urls(raw, &site_urls))
                .filter(|s| !s.trim().is_empty())
        });

    let avatar_url = u
        .pointer("/avatar/image_url")
        .or_else(|| legacy.and_then(|l| l.get("profile_image_url_https")))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|raw| rewrite_profile_cdn_url(raw, endpoints));

    let verified = u
        .get("is_blue_verified")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || legacy
            .and_then(|l| l.get("verified"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let protected = u
        .pointer("/privacy/protected")
        .or_else(|| legacy.and_then(|l| l.get("protected")))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let followers_count = legacy
        .and_then(|l| l.get("followers_count"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let following_count = legacy
        .and_then(|l| l.get("friends_count"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let statuses_count = legacy
        .and_then(|l| l.get("statuses_count"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    Some(XUserProfile {
        rest_id,
        name: unescape_x_html_entities(name),
        handle,
        bio,
        website_url,
        avatar_url,
        followers_count,
        following_count,
        statuses_count,
        verified,
        protected,
    })
}

async fn fetch_syndication_profile_fallback(
    client: &XClient,
    handle: &str,
    priority: bough_runtime::RequestPriority,
) -> Result<UserProfileFetchOutcome, XClientError> {
    let url = client.endpoints.syndication_profile_url(handle);
    client.limiter.acquire("SyndicationProfile", priority).await;
    let resp = client
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| XClientError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(XClientError::RateLimited);
    }
    let html = resp
        .text()
        .await
        .map_err(|e| XClientError::Network(e.to_string()))?;
    let marker = r#"id="__NEXT_DATA__" type="application/json">"#;
    let Some(start) = html.find(marker) else {
        return Err(XClientError::RateLimited);
    };
    let tail = &html[start + marker.len()..];
    let Some(end) = tail.find("</script>") else {
        return Err(XClientError::RateLimited);
    };
    let val: Value =
        serde_json::from_str(&tail[..end]).map_err(|_| XClientError::RateLimited)?;
    let entries = val
        .pointer("/props/pageProps/timeline/entries")
        .and_then(Value::as_array)
        .ok_or(XClientError::RateLimited)?;
    let mut posts = Vec::new();
    for entry in entries {
        if let Some(tweet_val) = entry.pointer("/content/tweet")
            && let Some(p) = parse_graphql_tweet_node(tweet_val, &client.endpoints, 0)
        {
            posts.push(p);
        }
    }
    let profile = XUserProfile {
        rest_id: String::new(),
        name: handle.to_string(),
        handle: handle.to_string(),
        ..Default::default()
    };
    Ok(UserProfileFetchOutcome {
        profile,
        page: TimelinePage {
            posts,
            ..Default::default()
        },
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_user_profile_and_timeline(
    client: &XClient,
    handle: &str,
    tab: UserProfileTab,
    cursor: Option<&str>,
    cached_profile: Option<XUserProfile>,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<UserProfileFetchOutcome, XClientError> {
    fetch_user_profile_and_timeline_with_priority(
        client,
        handle,
        tab,
        cursor,
        cached_profile,
        bough_runtime::RequestPriority::Interactive,
        is_private,
        is_sandboxed,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_user_profile_and_timeline_with_priority(
    client: &XClient,
    handle: &str,
    tab: UserProfileTab,
    cursor: Option<&str>,
    cached_profile: Option<XUserProfile>,
    priority: bough_runtime::RequestPriority,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<UserProfileFetchOutcome, XClientError> {
    let clean_handle = handle.trim().trim_start_matches('@');
    let has_session = client.cookies.has_authenticated_session(is_private);
    if !has_session && !matches!(tab, UserProfileTab::Posts) {
        return Err(XClientError::MissingSession);
    }

    let profile = match cached_profile.filter(|p| {
        p.handle.eq_ignore_ascii_case(clean_handle) && !p.rest_id.is_empty()
    }) {
        Some(existing) => existing,
        None => {
            let user_vars = serde_json::json!({
                "screen_name": clean_handle,
                "withSafetyModeUserFields": true
            });
            let user_json = if has_session {
                client
                    .graphql_get_with_priority(
                        "UserByScreenName",
                        user_vars,
                        priority,
                        is_private,
                        is_sandboxed,
                    )
                    .await?
            } else {
                match client
                    .graphql_guest_get_with_priority(
                        "UserByScreenName",
                        user_vars,
                        priority,
                        is_private,
                    )
                    .await
                {
                    Ok(j) => j,
                    Err(XClientError::RateLimited) => {
                        return fetch_syndication_profile_fallback(client, clean_handle, priority)
                            .await;
                    }
                    Err(e) => return Err(e),
                }
            };
            parse_user_profile_response(&user_json, &client.endpoints)
                .ok_or(XClientError::NotFound)?
        }
    };

    let op_name = match tab {
        UserProfileTab::Posts => "UserTweets",
        UserProfileTab::Replies => "UserTweetsAndReplies",
        UserProfileTab::Media => "UserMedia",
    };

    let mut tl_vars = serde_json::json!({
        "userId": profile.rest_id,
        "count": 20,
        "includePromotedContent": false,
        "withQuickPromoteEligibilityTweetFields": true,
        "withVoice": true
    });
    if let Some(c) = cursor.filter(|s| !s.trim().is_empty())
        && let Some(obj) = tl_vars.as_object_mut()
    {
        obj.insert("cursor".to_string(), Value::String(c.to_string()));
    }

    let tl_json = if has_session {
        client
            .graphql_get_with_priority(op_name, tl_vars, priority, is_private, is_sandboxed)
            .await?
    } else {
        match client
            .graphql_guest_get_with_priority("UserTweets", tl_vars, priority, is_private)
            .await
        {
            Ok(j) => j,
            Err(XClientError::RateLimited) if cursor.is_none() => {
                return fetch_syndication_profile_fallback(client, clean_handle, priority).await;
            }
            Err(e) => return Err(e),
        }
    };

    let page = parse_urt_timeline_response(&tl_json, &client.endpoints);
    Ok(UserProfileFetchOutcome { profile, page })
}
