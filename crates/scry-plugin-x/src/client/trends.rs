use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use scry_plugin_sdk::PluginContext;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::cookie_store::XCookieStore;
use crate::model::post::unescape_x_html_entities;
use crate::model::route::ExploreCategory;
use crate::model::settings::XSettings;
use crate::model::timeline::{
    TimelinePage, TrendLocation, TrendsFetchOutcome, XTrendItem, resolve_trend_location,
};

use super::graphql_ops::GraphQlOpsRegistry;
use super::timelines::{parse_urt_timeline_response, percent_decode_component};
use super::transaction_id::is_cloudflare_challenge_html;
use super::{
    PUBLIC_WEB_BEARER_TOKEN, XClient, XClientError, XEndpoints, log_x_network_error, log_x_request,
    log_x_response,
};

const SEVEN_DAYS_SECS: i64 = 7 * 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedTrendLocationsCache {
    pub fetched_at_unix: i64,
    pub locations: Vec<TrendLocation>,
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Ensures base64 `timelineId` values passed to `GenericTimelineById` are `=`-padded to a
/// multiple of 4 characters (required by X's GraphQL schema since Nov 2026).
pub fn pad_base64_timeline_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let rem = trimmed.len() % 4;
    if rem == 0 {
        return trimmed.to_string();
    }
    let pad_needed = 4 - rem;
    let mut out = String::with_capacity(trimmed.len() + pad_needed);
    out.push_str(trimmed);
    for _ in 0..pad_needed {
        out.push('=');
    }
    out
}

pub fn parse_available_trend_locations_json(json: &Value) -> Vec<TrendLocation> {
    let Some(arr) = json.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(woeid) = item
            .get("woeid")
            .and_then(Value::as_u64)
            .and_then(|w| u32::try_from(w).ok())
            .filter(|&w| w > 0)
        else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let country = item
            .get("country")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let country_code = item
            .get("countryCode")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let parent_id = item
            .get("parentid")
            .and_then(Value::as_u64)
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or(0);
        let place_type = item
            .pointer("/placeType/name")
            .and_then(Value::as_str)
            .unwrap_or("Place")
            .to_string();
        out.push(TrendLocation {
            name,
            country,
            country_code,
            woeid,
            parent_id,
            place_type,
        });
    }
    out
}

pub fn parse_place_trends_json(json: &Value) -> TimelinePage {
    let root = json
        .as_array()
        .and_then(|a| a.first())
        .unwrap_or(json);
    let resolved_location_name = root
        .get("locations")
        .and_then(Value::as_array)
        .and_then(|locs| locs.first())
        .and_then(|l| l.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut trends = Vec::new();
    if let Some(arr) = root.get("trends").and_then(Value::as_array) {
        for item in arr {
            if item.get("promoted_content").is_some_and(|p| !p.is_null()) {
                continue;
            }
            let Some(raw_name) = item.get("name").and_then(Value::as_str).map(str::trim) else {
                continue;
            };
            if raw_name.is_empty() {
                continue;
            }
            let raw_query = item
                .get("query")
                .and_then(Value::as_str)
                .map(percent_decode_component)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| raw_name.to_string());
            let tweet_volume = item.get("tweet_volume").and_then(Value::as_u64);
            let rank = trends.len() + 1;
            trends.push(XTrendItem {
                rank,
                name: unescape_x_html_entities(raw_name),
                query: raw_query,
                tweet_volume,
                domain_context: None,
            });
        }
    }

    TimelinePage {
        posts: Vec::new(),
        trends,
        top_cursor: None,
        bottom_cursor: None,
        resolved_location_name,
    }
}

/// Fetches X's 467 WOEID `TrendLocation`s (`/1.1/trends/available.json`) using ONLY the public web
/// `Bearer` token (explicitly omitting `x-guest-token` and session mutation). Cached for 7 days on
/// disk in normal mode, and strictly RAM-only in `PrivateTab`s.
pub async fn fetch_available_trend_locations(
    client: &XClient,
    data_dir: Option<&Path>,
    is_private: bool,
) -> Result<Vec<TrendLocation>, XClientError> {
    fetch_available_trend_locations_with_priority(
        client,
        data_dir,
        scry_plugin_sdk::RequestPriority::Interactive,
        is_private,
    )
    .await
}

pub async fn fetch_available_trend_locations_with_priority(
    client: &XClient,
    data_dir: Option<&Path>,
    priority: scry_plugin_sdk::RequestPriority,
    is_private: bool,
) -> Result<Vec<TrendLocation>, XClientError> {
    let now = now_unix_secs();
    if let Some((cached_at, locs)) = client.cached_trend_locations()
        && !locs.is_empty()
        && now.saturating_sub(cached_at) < SEVEN_DAYS_SECS
    {
        return Ok(locs);
    }

    if !is_private
        && let Some(dir) = data_dir
    {
        let cache_file = dir.join("trend_locations_cache.json");
        if let Ok(raw) = std::fs::read_to_string(&cache_file)
            && let Ok(persisted) = serde_json::from_str::<PersistedTrendLocationsCache>(&raw)
            && !persisted.locations.is_empty()
            && now.saturating_sub(persisted.fetched_at_unix) < SEVEN_DAYS_SECS
        {
            client.set_cached_trend_locations(persisted.fetched_at_unix, persisted.locations.clone());
            return Ok(persisted.locations);
        }
    }

    if let Some(kind) = client.tripped_recovery_kind() {
        return Err(XClientError::CircuitBreakerHalted { kind });
    }

    let url = client.endpoints.trends_available_url();
    client.check_sandbox_url(&url)?;
    client.limiter.acquire("TrendsAvailable", priority).await;
    log_x_request("GET", &url);

    // Strictly send ONLY the public web Bearer token — NEVER `x-guest-token`!
    let resp = client
        .http
        .get(&url)
        .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
        .send()
        .await
        .map_err(|e| {
            log_x_network_error("GET", &url, &e);
            XClientError::Network(e.to_string())
        })?;

    log_x_response("GET", &url, resp.status());
    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = crate::client::read_x_text_capped(
        resp,
        crate::client::X_MAX_TEXT_RESPONSE_BYTES,
        &url,
    )
    .await?;

    if is_cloudflare_challenge_html(status, &body) {
        client.trip_breaker_internal(scry_core::AuthRecoveryKind::CloudflareChallenge);
        return Err(XClientError::CloudflareChallenge { url });
    }
    if matches!(status, 429 | 503) {
        client
            .limiter
            .record_backoff("TrendsAvailable", retry_after.as_deref());
        return Err(XClientError::RateLimited);
    }
    if let Ok(err_json) = serde_json::from_str::<Value>(&body)
        && let Some(api_err) = client.check_graphql_or_rest_errors(&err_json)
    {
        return Err(api_err);
    }
    if status >= 400 {
        return Err(XClientError::Http { status, body });
    }

    let parsed: Value =
        serde_json::from_str(&body).map_err(|e| XClientError::Parse(e.to_string()))?;
    let locations = parse_available_trend_locations_json(&parsed);
    if !locations.is_empty() {
        client.set_cached_trend_locations(now, locations.clone());
        if !is_private
            && let Some(dir) = data_dir
        {
            let _ = std::fs::create_dir_all(dir);
            let cache_obj = PersistedTrendLocationsCache {
                fetched_at_unix: now,
                locations: locations.clone(),
            };
            if let Ok(json_str) = serde_json::to_string_pretty(&cache_obj) {
                let _ = std::fs::write(dir.join("trend_locations_cache.json"), json_str);
            }
        }
    }
    Ok(locations)
}

/// Fetches regional trends for `woeid` (`/1.1/trends/place.json?id=<woeid>`) using ONLY the public
/// web `Bearer` token (never sending `x-guest-token` so the `180/15m` rate limit is preserved, and
/// never mutating server-side account Explore settings).
pub async fn fetch_place_trends(
    client: &XClient,
    woeid: u32,
) -> Result<TimelinePage, XClientError> {
    fetch_place_trends_with_priority(client, woeid, scry_plugin_sdk::RequestPriority::Interactive)
        .await
}

pub async fn fetch_place_trends_with_priority(
    client: &XClient,
    woeid: u32,
    priority: scry_plugin_sdk::RequestPriority,
) -> Result<TimelinePage, XClientError> {
    if let Some(kind) = client.tripped_recovery_kind() {
        return Err(XClientError::CircuitBreakerHalted { kind });
    }

    let url = client.endpoints.trends_place_url(woeid.max(1));
    client.check_sandbox_url(&url)?;
    client.limiter.acquire("TrendsPlace", priority).await;
    log_x_request("GET", &url);

    let resp = client
        .http
        .get(&url)
        .header("Authorization", format!("Bearer {PUBLIC_WEB_BEARER_TOKEN}"))
        .send()
        .await
        .map_err(|e| {
            log_x_network_error("GET", &url, &e);
            XClientError::Network(e.to_string())
        })?;

    log_x_response("GET", &url, resp.status());
    let status = resp.status().as_u16();
    let header_pairs: Vec<(String, String)> = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
        .collect();
    client.limiter.record_response_headers(
        "TrendsPlace",
        header_pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
    );
    let retry_after = header_pairs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
        .map(|(_, v)| v.as_str());

    let body = crate::client::read_x_text_capped(
        resp,
        crate::client::X_MAX_TEXT_RESPONSE_BYTES,
        &url,
    )
    .await?;

    if is_cloudflare_challenge_html(status, &body) {
        client.trip_breaker_internal(scry_core::AuthRecoveryKind::CloudflareChallenge);
        return Err(XClientError::CloudflareChallenge { url });
    }
    if matches!(status, 429 | 503) {
        client.limiter.record_backoff("TrendsPlace", retry_after);
        return Err(XClientError::RateLimited);
    }
    if let Ok(err_json) = serde_json::from_str::<Value>(&body)
        && let Some(api_err) = client.check_graphql_or_rest_errors(&err_json)
    {
        return Err(api_err);
    }
    if status >= 400 {
        return Err(XClientError::Http { status, body });
    }
    client.limiter.record_success("TrendsPlace");
    let parsed: Value =
        serde_json::from_str(&body).map_err(|e| XClientError::Parse(e.to_string()))?;
    Ok(parse_place_trends_json(&parsed))
}

pub async fn fetch_regional_trends_with_locations(
    client: &XClient,
    woeid: u32,
    data_dir: Option<&Path>,
    is_private: bool,
) -> Result<TrendsFetchOutcome, XClientError> {
    fetch_regional_trends_with_locations_with_priority(
        client,
        woeid,
        data_dir,
        scry_plugin_sdk::RequestPriority::Interactive,
        is_private,
    )
    .await
}

pub async fn fetch_regional_trends_with_locations_with_priority(
    client: &XClient,
    woeid: u32,
    data_dir: Option<&Path>,
    priority: scry_plugin_sdk::RequestPriority,
    is_private: bool,
) -> Result<TrendsFetchOutcome, XClientError> {
    let locations =
        fetch_available_trend_locations_with_priority(client, data_dir, priority, is_private)
            .await
            .unwrap_or_default();
    let page = fetch_place_trends_with_priority(client, woeid, priority).await?;
    Ok(TrendsFetchOutcome { locations, page })
}

fn match_explore_category(id_or_slug: &str, label: &str) -> Option<ExploreCategory> {
    if let Some(cat) = ExploreCategory::from_slug(id_or_slug) {
        return Some(cat);
    }
    ExploreCategory::from_slug(label)
}

pub fn parse_explore_page_timeline_ids(json: &Value) -> Vec<(ExploreCategory, String)> {
    let mut out = Vec::new();
    let candidates = [
        json.pointer("/data/explore_page/body/timelines"),
        json.pointer("/data/explore_page/timelines"),
    ];
    for arr_opt in candidates {
        let Some(arr) = arr_opt.and_then(Value::as_array) else {
            continue;
        };
        for entry in arr {
            let slug = entry
                .get("id")
                .or_else(|| entry.get("slug"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let label = entry
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("");
            let raw_tl_id = entry
                .pointer("/timeline/id")
                .or_else(|| entry.get("timelineId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if let Some(cat) = match_explore_category(slug, label) {
                let padded = pad_base64_timeline_id(raw_tl_id);
                if !padded.is_empty() && !out.iter().any(|(c, _)| *c == cat) {
                    out.push((cat, padded));
                }
            }
        }
    }
    out
}

pub async fn fetch_explore_category_timeline(
    client: &XClient,
    category: ExploreCategory,
    cursor: Option<&str>,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    fetch_explore_category_timeline_with_priority(
        client,
        category,
        cursor,
        scry_plugin_sdk::RequestPriority::Interactive,
        is_private,
        is_sandboxed,
    )
    .await
}

pub async fn fetch_explore_category_timeline_with_priority(
    client: &XClient,
    category: ExploreCategory,
    cursor: Option<&str>,
    priority: scry_plugin_sdk::RequestPriority,
    is_private: bool,
    is_sandboxed: bool,
) -> Result<TimelinePage, XClientError> {
    if !client.cookies.has_authenticated_session(is_private) {
        return Err(XClientError::MissingSession);
    }

    let padded_timeline_id = if let Some(cached_id) = client.cached_explore_timeline_id(category) {
        cached_id
    } else {
        let explore_json = client
            .graphql_get_with_priority(
                "ExplorePage",
                serde_json::json!({}),
                priority,
                is_private,
                is_sandboxed,
            )
            .await?;
        let discovered = parse_explore_page_timeline_ids(&explore_json);
        for (cat, tl_id) in &discovered {
            client.set_cached_explore_timeline_id(*cat, tl_id.clone());
        }
        if let Some((_, found)) = discovered.into_iter().find(|(c, _)| *c == category) {
            found
        } else {
            let inline = parse_urt_timeline_response(&explore_json, &client.endpoints);
            if !inline.posts.is_empty() || !inline.trends.is_empty() {
                return Ok(inline);
            }
            return Err(XClientError::NotFound);
        }
    };

    let mut vars = serde_json::json!({
        "timelineId": pad_base64_timeline_id(&padded_timeline_id),
        "count": 20,
        "withQuickPromoteEligibilityTweetFields": true
    });
    if let Some(c) = cursor.filter(|s| !s.trim().is_empty())
        && let Some(obj) = vars.as_object_mut()
    {
        obj.insert("cursor".to_string(), Value::String(c.to_string()));
    }

    let json = client
        .graphql_get_with_priority(
            "GenericTimelineById",
            vars,
            priority,
            is_private,
            is_sandboxed,
        )
        .await?;
    Ok(parse_urt_timeline_response(&json, &client.endpoints))
}

pub fn execute_trends_cli_command(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    fallback_default_woeid: u32,
    args: &[String],
) -> Result<String, String> {
    let cli_prefix = crate::cli::x_cli_invocation_prefix(ctx);
    let mut query_parts = Vec::new();
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                return Err(format!("Usage: {cli_prefix} trends [<LOCATION_OR_WOEID>]"));
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for trends: {other}"));
            }
            pos => query_parts.push(pos.trim()),
        }
    }
    let location_arg = query_parts.join(" ");

    let configured_woeid = std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<XSettings>(&raw).ok())
        .map(|s| s.default_trend_woeid)
        .unwrap_or(fallback_default_woeid)
        .max(1);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Failed to initialize async runtime: {e}"))?;

    let cookie_store = XCookieStore::load_from_path(ctx.plugin_data_dir.join("cookies.json"));
    let ops = GraphQlOpsRegistry::load_or_default(Some(
        ctx.plugin_data_dir.join("graphql_ops_cache.json"),
    ));
    let client = XClient::new(
        endpoints.clone(),
        cookie_store,
        ops,
        scry_plugin_sdk::EndpointRateLimiter::default(),
    );

    rt.block_on(async move {
        let locations =
            fetch_available_trend_locations(&client, Some(&ctx.plugin_data_dir), false)
                .await
                .map_err(|e| format!("Failed to fetch available trend locations: {e:?}"))?;

        let (target_woeid, target_label) = if location_arg.trim().is_empty() {
            let lbl = locations
                .iter()
                .find(|l| l.woeid == configured_woeid)
                .map(|l| l.name.clone())
                .unwrap_or_else(|| {
                    if configured_woeid == 1 {
                        "Worldwide".to_string()
                    } else {
                        format!("WOEID {configured_woeid}")
                    }
                });
            (configured_woeid, lbl)
        } else if let Some(matched) = resolve_trend_location(&locations, &location_arg) {
            (matched.woeid, matched.display_label())
        } else if let Ok(raw_id) = location_arg.trim().parse::<u32>()
            && raw_id > 0
        {
            (raw_id, format!("WOEID {raw_id}"))
        } else {
            return Err(format!(
                "Unknown TrendLocation '{}'. Try 'Worldwide', a country/city name (e.g. 'Tokyo', 'United States'), or a numeric WOEID.",
                location_arg.trim()
            ));
        };

        let page = fetch_place_trends(&client, target_woeid)
            .await
            .map_err(|e| format!("Failed to fetch trends for {target_label}: {e:?}"))?;

        let header_loc = page
            .resolved_location_name
            .as_deref()
            .unwrap_or(&target_label);
        let mut out = format!("X Trends — {header_loc} (WOEID {target_woeid})\n");
        if page.trends.is_empty() {
            out.push_str("  (No active trends returned)\n");
        } else {
            for tr in &page.trends {
                match tr.tweet_volume {
                    Some(v) => {
                        out.push_str(&format!("  {:>2}. {} ({} posts)\n", tr.rank, tr.name, v));
                    }
                    None => {
                        out.push_str(&format!("  {:>2}. {}\n", tr.rank, tr.name));
                    }
                }
            }
        }
        Ok(out)
    })
}
