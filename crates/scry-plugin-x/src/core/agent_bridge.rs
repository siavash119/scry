use std::collections::HashSet;
use std::future::Future;
use std::path::Path;

use scry_plugin_sdk::{
    AgentArchiveEntry, AgentDocument, AgentFetchOptions, AgentMediaItem,
    AgentPost, AgentSaveMediaResult, AgentSearchHit, AgentSearchOptions, AgentSearchScope,
    EndpointRateLimiter, PluginContext, RequestPriority, sanitize_saved_media_filename, sha256_hex,
    sniff_media_extension, write_saved_media_to_path, write_saved_media_unique,
};

use crate::client::conversation::fetch_conversation_thread_with_priority;
use crate::client::graphql_ops::GraphQlOpsRegistry;
use crate::client::timelines::{
    fetch_bookmarks_timeline_with_priority, fetch_home_timeline_with_priority,
    fetch_list_timeline_with_priority, fetch_search_timeline_with_priority,
    fetch_user_profile_and_timeline_with_priority,
};
use crate::client::trends::{
    fetch_explore_category_timeline_with_priority,
    fetch_regional_trends_with_locations_with_priority,
};
use crate::client::{XClient, XEndpoints};
use crate::core::X_PLUGIN_ID;
use crate::model::cookie_store::XCookieStore;
use crate::model::post::{ConversationThreadData, XMediaAttachment, XMediaKind, XPost};
use crate::model::route::{SearchTab, XRoute};
use crate::model::settings::XSettings;
use crate::model::store::{XStore, fetch_verified_image_bytes, fetch_verified_mp4_bytes};
use crate::model::timeline::XTrendItem;

fn load_agent_settings(ctx: &PluginContext) -> XSettings {
    std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<XSettings>(&raw).ok())
        .unwrap_or_default()
}

fn open_agent_store(ctx: &PluginContext, settings: &XSettings) -> XStore {
    if settings.pinned_archive_dir.is_none() && !XStore::has_existing_db_in(&ctx.plugin_data_dir) {
        let archive_subdir = ctx.default_data_subdir("archive");
        if XStore::has_existing_db_in(&archive_subdir) {
            return XStore::with_config(
                archive_subdir,
                settings.effective_rolling_cache_dir_with_default(&ctx.rolling_cache_dir),
                settings.archive_naming.clone(),
            );
        }
    }
    XStore::from_settings_with_rolling_dir(&ctx.plugin_data_dir, &ctx.rolling_cache_dir, settings)
}

fn build_agent_client(ctx: &PluginContext, endpoints: &XEndpoints) -> XClient {
    let cookies = XCookieStore::load_from_path(ctx.plugin_data_dir.join("cookies.json"));
    cookies
        .shared()
        .set_default_user_agent(ctx.default_user_agent.clone());
    let ops = GraphQlOpsRegistry::load_or_default(Some(
        ctx.plugin_data_dir.join("graphql_ops_cache.json"),
    ));
    let client = XClient::new(
        endpoints.clone(),
        cookies,
        ops,
        EndpointRateLimiter::default(),
    );
    client.set_sandboxed(ctx.is_sandboxed);
    if let Err(err) = client.set_proxy_policy(&ctx.proxy_policy) {
        tracing::warn!(plugin = "x", error = %err, "AgentBridge failed to apply proxy policy");
    }
    client
}

fn run_agent_async<F, T>(fut: F) -> Result<T, String>
where
    F: Future<Output = Result<T, String>> + Send + 'static,
    T: Send + 'static,
{
    scry_plugin_sdk::run_agent_async_blocking(fut)?
}

fn summarize_first_line(text: &str, max_chars: usize) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    truncate_chars(first, max_chars)
}

fn summarize_snippet(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, max_chars)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in text.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn post_title(post: &XPost) -> String {
    let first = summarize_first_line(&post.text, 120);
    if !first.is_empty() {
        return first;
    }
    let handle = post.author.handle.trim();
    if handle.is_empty() {
        format!("Post #{}", post.status_id)
    } else {
        format!("@{handle} #{}", post.status_id)
    }
}

fn best_media_url(att: &XMediaAttachment) -> String {
    match att.kind {
        XMediaKind::Video | XMediaKind::Gif => att
            .video_mp4_url
            .clone()
            .or_else(|| att.full_urls.first().cloned())
            .unwrap_or_else(|| att.thumb_url.clone()),
        XMediaKind::Image => att
            .full_urls
            .first()
            .cloned()
            .unwrap_or_else(|| att.thumb_url.clone()),
    }
}

fn extension_from_url_or_kind(url: &str, kind: XMediaKind) -> String {
    if let Some((_, query)) = url.split_once('?') {
        for pair in query.split('&') {
            if let Some(fmt) = pair.strip_prefix("format=") {
                let clean: String = fmt
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .take(8)
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                if !clean.is_empty() {
                    return clean;
                }
            }
        }
    }
    let without_query = url.split('?').next().unwrap_or(url);
    if let Some(seg) = without_query.rsplit('/').next()
        && let Some((_, ext)) = seg.rsplit_once('.')
    {
        let clean: String = ext
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if !clean.is_empty() {
            return clean;
        }
    }
    match kind {
        XMediaKind::Image => "jpg".to_string(),
        XMediaKind::Gif | XMediaKind::Video => "mp4".to_string(),
    }
}

fn media_item_from_attachment(
    status_id: u64,
    idx: usize,
    att: &XMediaAttachment,
    store: &XStore,
) -> AgentMediaItem {
    let local_path = store.find_orig_media_path(&att.media_id);
    let url = best_media_url(att);
    let filename = local_path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let ext = extension_from_url_or_kind(&url, att.kind);
            sanitize_saved_media_filename(&format!(
                "{}_{}_{}.{}",
                status_id,
                idx + 1,
                att.media_id,
                ext
            ))
        });
    let kind = match att.kind {
        XMediaKind::Image => "image",
        XMediaKind::Gif => "gif",
        XMediaKind::Video => "video",
    };
    AgentMediaItem {
        url,
        filename,
        kind: kind.to_string(),
        width: att.width,
        height: att.height,
        local_path,
    }
}

fn x_post_to_agent_post(
    post: &XPost,
    store: &XStore,
    endpoints: &XEndpoints,
    is_op: bool,
) -> AgentPost {
    let author = {
        let handle = post.author.handle.trim();
        if !handle.is_empty() {
            format!("@{handle}")
        } else if !post.author.name.trim().is_empty() {
            post.author.name.trim().to_string()
        } else {
            "@unknown".to_string()
        }
    };
    let parent_id = post.in_reply_to_status_id.map(|id| id.to_string());
    let reply_to_ids = parent_id.clone().into_iter().collect();
    let media = post
        .media
        .iter()
        .enumerate()
        .map(|(idx, att)| media_item_from_attachment(post.status_id, idx, att, store))
        .collect();
    AgentPost {
        id: post.status_id.to_string(),
        parent_id,
        reply_to_ids,
        author,
        subject: None,
        text: post.text.clone(),
        raw_html: None,
        timestamp_unix: post.created_at_unix,
        url: Some(endpoints.user_status_url(&post.author.handle, post.status_id)),
        media,
        is_op,
        score: Some(post.like_count as i64),
    }
}

fn trend_to_agent_post(idx: usize, trend: &XTrendItem) -> AgentPost {
    let query = if trend.query.trim().is_empty() {
        trend.name.clone()
    } else {
        trend.query.clone()
    };
    let route = XRoute::Search {
        query,
        tab: SearchTab::Top,
    };
    AgentPost {
        id: format!("trend_{}", if trend.rank > 0 { trend.rank } else { idx + 1 }),
        parent_id: None,
        reply_to_ids: Vec::new(),
        author: trend
            .domain_context
            .clone()
            .unwrap_or_else(|| "Trending".to_string()),
        subject: None,
        text: trend.name.clone(),
        raw_html: None,
        timestamp_unix: 0,
        url: Some(route.canonical_url()),
        media: Vec::new(),
        is_op: false,
        score: trend.tweet_volume.map(|v| v as i64),
    }
}

fn find_post_in_thread(thread: &ConversationThreadData, status_id: u64) -> Option<&XPost> {
    if let Some(ref fp) = thread.focal_post {
        if fp.status_id == status_id {
            return Some(fp);
        }
        if let Some(ref qp) = fp.quoted_post
            && qp.status_id == status_id
        {
            return Some(qp);
        }
    }
    for anc in &thread.ancestors {
        if anc.status_id == status_id {
            return Some(anc);
        }
        if let Some(ref qp) = anc.quoted_post
            && qp.status_id == status_id
        {
            return Some(qp);
        }
    }
    for (rep, _) in &thread.replies {
        if rep.status_id == status_id {
            return Some(rep);
        }
        if let Some(ref qp) = rep.quoted_post
            && qp.status_id == status_id
        {
            return Some(qp);
        }
    }
    None
}

pub(crate) fn agent_list_archives(
    ctx: &PluginContext,
    opts: &scry_plugin_sdk::PluginArchiveScanOptions,
) -> Result<Vec<AgentArchiveEntry>, String> {
    let settings = load_agent_settings(ctx);
    let store = open_agent_store(ctx, &settings);
    Ok(store.list_archived_threads(opts.query.as_deref(), opts.full_media_only, opts.max_rows, 0))
}

pub(crate) fn agent_search(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    opts: &AgentSearchOptions,
) -> Result<Vec<AgentSearchHit>, String> {
    let query_trimmed = opts.query.trim();
    if query_trimmed.is_empty() || opts.limit == 0 {
        return Ok(Vec::new());
    }

    let settings = load_agent_settings(ctx);
    let store = open_agent_store(ctx, &settings);
    let target_handle = opts
        .target
        .as_deref()
        .map(|t| t.trim().trim_start_matches('@'))
        .filter(|t| !t.is_empty())
        .map(str::to_string);

    let mut hits: Vec<AgentSearchHit> = Vec::new();
    let mut seen_urls: HashSet<String> = HashSet::new();

    if opts.scope.includes_archive() {
        let mut archive_hits = store.search_archived_threads(query_trimmed, opts.limit);
        if let Some(ref wanted_handle) = target_handle {
            let wanted_lower = wanted_handle.to_ascii_lowercase();
            archive_hits.retain(|hit| {
                hit.author.as_deref().is_some_and(|a| {
                    a.trim()
                        .trim_start_matches('@')
                        .eq_ignore_ascii_case(&wanted_lower)
                })
            });
        }
        for hit in archive_hits {
            if seen_urls.insert(hit.url.clone()) {
                hits.push(hit);
            }
        }
    }

    let is_custom_origin = endpoints != &XEndpoints::default();
    if opts.scope.includes_live() && (!ctx.is_sandboxed || is_custom_origin) {
        let effective_query = match target_handle {
            Some(ref h) => format!("from:{h} {query_trimmed}"),
            None => query_trimmed.to_string(),
        };
        let client = build_agent_client(ctx, endpoints);
        let is_sandboxed = ctx.is_sandboxed;
        let fetch_res = run_agent_async(async move {
            fetch_search_timeline_with_priority(
                &client,
                &effective_query,
                SearchTab::Top,
                None,
                RequestPriority::Interactive,
                false,
                is_sandboxed,
            )
            .await
            .map_err(|err| format!("Failed to search X live: {err:?}"))
        });

        match fetch_res {
            Ok(page) => {
                for post in page.posts {
                    let url = endpoints.user_status_url(&post.author.handle, post.status_id);
                    if !seen_urls.insert(url.clone()) {
                        continue;
                    }
                    let author = (!post.author.handle.trim().is_empty())
                        .then(|| format!("@{}", post.author.handle.trim()));
                    let is_archived = store.is_thread_pinned(post.status_id).unwrap_or(false);
                    let is_full_media_archived = store
                        .is_thread_full_media_archived(post.status_id)
                        .unwrap_or(false);
                    hits.push(AgentSearchHit {
                        plugin_id: X_PLUGIN_ID.to_string(),
                        source: "live".to_string(),
                        url,
                        title: post_title(&post),
                        snippet: summarize_snippet(&post.text, 240),
                        author,
                        timestamp_unix: post.created_at_unix,
                        replies_count: Some(post.reply_count),
                        is_archived,
                        is_full_media_archived,
                    });
                    if hits.len() >= opts.limit {
                        break;
                    }
                }
            }
            Err(err) => {
                if opts.scope == AgentSearchScope::Live {
                    return Err(err);
                }
                tracing::warn!(error = %err, "live X agent_search failed; returning archive hits");
            }
        }
    }

    hits.truncate(opts.limit);
    Ok(hits)
}

pub(crate) fn agent_fetch(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    url: &str,
    opts: &AgentFetchOptions,
) -> Result<AgentDocument, String> {
    let route = XRoute::parse_claimed_url_with_web_origin(url, &endpoints.web_origin)
        .ok_or_else(|| format!("Unrecognized X URL: {url}"))?;
    let settings = load_agent_settings(ctx);
    let store = open_agent_store(ctx, &settings);

    match route.clone() {
        XRoute::ConversationThread { status_id, .. } => {
            let (thread, is_archived, is_full_media_archived) =
                if let Some(rec) = store.load_thread(status_id)? {
                    (rec.thread, rec.pinned, rec.full_media_archived)
                } else {
                    let client = build_agent_client(ctx, endpoints);
                    let is_sandboxed = ctx.is_sandboxed;
                    let outcome = run_agent_async(async move {
                        fetch_conversation_thread_with_priority(
                            &client,
                            status_id,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map_err(|err| format!("Failed to fetch X conversation #{status_id}: {err:?}"))
                    })?;
                    (outcome.thread, false, false)
                };

            let mut posts = Vec::with_capacity(
                thread.ancestors.len()
                    + usize::from(thread.focal_post.is_some())
                    + thread.replies.len(),
            );
            for anc in &thread.ancestors {
                posts.push(x_post_to_agent_post(anc, &store, endpoints, false));
            }
            if let Some(ref fp) = thread.focal_post {
                posts.push(x_post_to_agent_post(fp, &store, endpoints, true));
            }
            for (rep, _) in &thread.replies {
                posts.push(x_post_to_agent_post(rep, &store, endpoints, false));
            }

            let title = thread
                .focal_post
                .as_ref()
                .map(post_title)
                .unwrap_or_else(|| route.default_title());
            let canonical_url = thread
                .focal_post
                .as_ref()
                .map(|fp| endpoints.user_status_url(&fp.author.handle, status_id))
                .unwrap_or_else(|| route.canonical_url());
            let (total_items, items) = opts.apply_to_posts(posts);

            Ok(AgentDocument {
                plugin_id: X_PLUGIN_ID.to_string(),
                route_kind: "thread".to_string(),
                url: canonical_url,
                title,
                total_items,
                offset: opts.offset,
                limit: opts.limit,
                items,
                is_archived,
                is_full_media_archived,
            })
        }
        other_route => {
            let route_key = other_route.canonical_url();
            let cached = store.load_feed_view(&route_key).ok().flatten();
            let page = if let Some(rec) = cached
                && (!rec.page.posts.is_empty() || !rec.page.trends.is_empty())
            {
                rec.page
            } else {
                let client = build_agent_client(ctx, endpoints);
                let is_sandboxed = ctx.is_sandboxed;
                let data_dir = ctx.plugin_data_dir.clone();
                let route_for_task = other_route.clone();
                run_agent_async(async move {
                    match route_for_task {
                        XRoute::HomeTimeline { mode } => fetch_home_timeline_with_priority(
                            &client,
                            mode,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map_err(|err| format!("Failed to fetch X home timeline: {err:?}")),
                        XRoute::UserProfile { handle, tab } => {
                            fetch_user_profile_and_timeline_with_priority(
                                &client,
                                &handle,
                                tab,
                                None,
                                None,
                                RequestPriority::Interactive,
                                false,
                                is_sandboxed,
                            )
                            .await
                            .map(|out| out.page)
                            .map_err(|err| format!("Failed to fetch X profile @{handle}: {err:?}"))
                        }
                        XRoute::Search { query, tab } => fetch_search_timeline_with_priority(
                            &client,
                            &query,
                            tab,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map_err(|err| format!("Failed to fetch X search '{query}': {err:?}")),
                        XRoute::Bookmarks => fetch_bookmarks_timeline_with_priority(
                            &client,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map_err(|err| format!("Failed to fetch X bookmarks: {err:?}")),
                        XRoute::List { list_id } => fetch_list_timeline_with_priority(
                            &client,
                            list_id,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map_err(|err| format!("Failed to fetch X list #{list_id}: {err:?}")),
                        XRoute::Trends {
                            woeid: _,
                            explore_tab: Some(cat),
                        } => fetch_explore_category_timeline_with_priority(
                            &client,
                            cat,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map_err(|err| format!("Failed to fetch X explore {}: {err:?}", cat.label())),
                        XRoute::Trends {
                            woeid,
                            explore_tab: None,
                        } => fetch_regional_trends_with_locations_with_priority(
                            &client,
                            woeid,
                            Some(data_dir.as_path()),
                            RequestPriority::Interactive,
                            false,
                        )
                        .await
                        .map(|out| out.page)
                        .map_err(|err| format!("Failed to fetch X trends (WOEID {woeid}): {err:?}")),
                        XRoute::ConversationThread { .. } => {
                            Err("Unexpected ConversationThread in timeline branch".to_string())
                        }
                    }
                })?
            };

            let posts: Vec<AgentPost> = if !page.posts.is_empty() {
                page.posts
                    .iter()
                    .map(|p| x_post_to_agent_post(p, &store, endpoints, false))
                    .collect()
            } else {
                page.trends
                    .iter()
                    .enumerate()
                    .map(|(idx, tr)| trend_to_agent_post(idx, tr))
                    .collect()
            };
            let (total_items, items) = opts.apply_to_posts(posts);

            Ok(AgentDocument {
                plugin_id: X_PLUGIN_ID.to_string(),
                route_kind: "timeline".to_string(),
                url: route_key,
                title: other_route.default_title(),
                total_items,
                offset: opts.offset,
                limit: opts.limit,
                items,
                is_archived: false,
                is_full_media_archived: false,
            })
        }
    }
}

pub(crate) fn agent_save_media(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    url: &str,
    post_id: Option<&str>,
    attachment_idx: usize,
    output: Option<&Path>,
) -> Result<AgentSaveMediaResult, String> {
    let status_id = match XRoute::parse_claimed_url_with_web_origin(url, &endpoints.web_origin) {
        Some(XRoute::ConversationThread { status_id, .. }) => status_id,
        Some(_) => {
            return Err(format!(
                "Expected an X status/thread URL for save-media, got: {url}"
            ));
        }
        None => return Err(format!("Unrecognized X URL: {url}")),
    };

    let target_status_id = match post_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => raw
            .parse::<u64>()
            .map_err(|_| format!("Invalid X status ID '{raw}'"))?,
        None => status_id,
    };

    let settings = load_agent_settings(ctx);
    let store = open_agent_store(ctx, &settings);

    let thread = if let Some(rec) = store.load_thread(status_id)? {
        rec.thread
    } else {
        let client = build_agent_client(ctx, endpoints);
        let is_sandboxed = ctx.is_sandboxed;
        run_agent_async(async move {
            fetch_conversation_thread_with_priority(
                &client,
                status_id,
                RequestPriority::Interactive,
                false,
                is_sandboxed,
            )
            .await
            .map(|out| out.thread)
            .map_err(|err| format!("Failed to fetch X conversation #{status_id}: {err:?}"))
        })?
    };

    let target_post = find_post_in_thread(&thread, target_status_id).ok_or_else(|| {
        format!("Post #{target_status_id} not found in X conversation #{status_id}")
    })?;
    let att = target_post.media.get(attachment_idx).ok_or_else(|| {
        format!(
            "Post #{target_status_id} has no media attachment at index {attachment_idx} (found {})",
            target_post.media.len()
        )
    })?;

    let source_url = best_media_url(att);
    let (bytes, ext) = if let Some(local_path) = store.find_orig_media_path(&att.media_id)
        && let Ok(local_bytes) = std::fs::read(&local_path)
        && !local_bytes.is_empty()
    {
        let ext = sniff_media_extension(&local_bytes)
            .map(|e| e.trim_start_matches('.').to_string())
            .or_else(|| {
                local_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
            })
            .unwrap_or_else(|| extension_from_url_or_kind(&source_url, att.kind));
        (local_bytes, ext)
    } else {
        let client = build_agent_client(ctx, endpoints);
        let att_cloned = att.clone();
        let fallback_url = source_url.clone();
        run_agent_async(async move {
            match att_cloned.kind {
                XMediaKind::Image => {
                    let urls = if !att_cloned.full_urls.is_empty() {
                        att_cloned.full_urls.clone()
                    } else if !att_cloned.thumb_url.is_empty() {
                        vec![att_cloned.thumb_url.clone()]
                    } else {
                        Vec::new()
                    };
                    if let Some((b, ext)) =
                        fetch_verified_image_bytes(&client, &urls, RequestPriority::Interactive).await
                    {
                        Ok((b, ext.to_string()))
                    } else {
                        let raw = client
                            .download_media_bytes_with_priority(
                                &fallback_url,
                                RequestPriority::Interactive,
                            )
                            .await
                            .map_err(|err| {
                                format!("Failed to download X media '{fallback_url}': {err:?}")
                            })?;
                        let ext = sniff_media_extension(&raw)
                            .map(|e| e.trim_start_matches('.').to_string())
                            .unwrap_or_else(|| {
                                extension_from_url_or_kind(&fallback_url, att_cloned.kind)
                            });
                        Ok((raw, ext))
                    }
                }
                XMediaKind::Video | XMediaKind::Gif => {
                    let mp4_url = att_cloned
                        .video_mp4_url
                        .as_deref()
                        .unwrap_or(&fallback_url);
                    if let Some((b, _)) =
                        fetch_verified_mp4_bytes(&client, mp4_url, RequestPriority::Interactive)
                            .await
                    {
                        Ok((b, "mp4".to_string()))
                    } else {
                        let raw = client
                            .download_media_bytes_with_priority(
                                mp4_url,
                                RequestPriority::Interactive,
                            )
                            .await
                            .map_err(|err| {
                                format!("Failed to download X video '{mp4_url}': {err:?}")
                            })?;
                        let ext = sniff_media_extension(&raw)
                            .map(|e| e.trim_start_matches('.').to_string())
                            .unwrap_or_else(|| {
                                extension_from_url_or_kind(mp4_url, att_cloned.kind)
                            });
                        Ok((raw, ext))
                    }
                }
            }
        })?
    };

    let suggested_name = sanitize_saved_media_filename(&format!(
        "{}_{}_{}.{}",
        target_post.status_id,
        attachment_idx + 1,
        att.media_id,
        ext
    ));
    let saved_path = match output {
        Some(dest) => write_saved_media_to_path(dest, &bytes)?,
        None => write_saved_media_unique(&ctx.saved_media_dir, &suggested_name, &bytes)?,
    };
    let sha256 = sha256_hex(&bytes);

    Ok(AgentSaveMediaResult {
        plugin_id: X_PLUGIN_ID.to_string(),
        source_url,
        saved_path,
        bytes: bytes.len(),
        sha256,
    })
}

/// Implements silent `PluginCore::agent_archive_thread` for `XCore` (never writes to stdout).
pub(crate) fn agent_archive_thread(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    url: &str,
) -> Result<AgentArchiveEntry, String> {
    let route = XRoute::parse_claimed_url_with_web_origin(url, &endpoints.web_origin)
        .or_else(|| XRoute::parse_claimed_url(url))
        .ok_or_else(|| format!("URL '{url}' is not a supported X thread route"))?;
    let (status_id, handle_hint) = match route {
        XRoute::ConversationThread {
            status_id,
            author_hint,
        } => (status_id, author_hint),
        _ => return Err(format!("URL '{url}' is not an X status/thread URL")),
    };
    let settings = load_agent_settings(ctx);
    let store = open_agent_store(ctx, &settings);
    let client = build_agent_client(ctx, endpoints);
    let is_sandboxed = ctx.is_sandboxed;
    let folder = store.pinned_archive_dir().to_path_buf();
    let record = run_agent_async(async move {
        crate::model::store::archive_thread_and_all_media(
            &store,
            &client,
            status_id,
            true,
            is_sandboxed,
        )
        .await
    })?;
    let author = handle_hint
        .or_else(|| {
            record
                .thread
                .focal_post
                .as_ref()
                .map(|p| p.author.handle.clone())
        })
        .unwrap_or_else(|| "i".to_string());
    let focal_text = record
        .thread
        .focal_post
        .as_ref()
        .map(|p| p.text.as_str())
        .unwrap_or("");
    let created_unix = record
        .thread
        .focal_post
        .as_ref()
        .map(|p| p.created_at_unix)
        .unwrap_or(record.cached_at_unix);
    Ok(AgentArchiveEntry {
        plugin_id: X_PLUGIN_ID.to_string(),
        site: "x".to_string(),
        container: author.clone(),
        thread_id: status_id.to_string(),
        url: format!(
            "{}/{author}/status/{status_id}",
            endpoints.web_origin.trim_end_matches('/')
        ),
        title: scry_plugin_sdk::truncate_agent_snippet(focal_text, 120),
        author: Some(format!("@{author}")),
        timestamp_unix: created_unix,
        replies_count: record.thread.replies.len() as u64,
        is_full_media_archived: record.full_media_archived,
        folder_path: Some(folder),
        thumbnail_path: None,
    })
}

/// Implements `PluginCore::delete_archive_entry` for `XCore`.
pub(crate) fn delete_archive_entry(ctx: &PluginContext, thread_id: &str) -> Result<(), String> {
    let status_id = thread_id
        .trim()
        .parse::<u64>()
        .map_err(|_| format!("Invalid X status ID '{thread_id}'"))?;
    let settings = load_agent_settings(ctx);
    let store = open_agent_store(ctx, &settings);
    let now = scry_plugin_sdk::current_unix_timestamp() as i64;
    store.unarchive_thread(
        status_id,
        scry_core::RetentionPolicy::ArchivedOnly,
        None,
        now,
    )
}
