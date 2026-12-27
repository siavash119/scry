//! Headless `AgentBridge` and off-thread `ArchiveExplorer` operations for [`super::RedditCore`].

use std::path::{Path, PathBuf};

use scry_plugin_sdk::cookies::SharedCookieStore;
use scry_plugin_sdk::{
    AgentArchiveEntry, AgentDocument, AgentFetchOptions, AgentMediaItem,
    AgentPost, AgentSaveMediaResult, AgentSearchHit, AgentSearchOptions, AgentSearchScope,
    PluginAgentOps, PluginContext, sha256_hex, write_saved_media_to_path, write_saved_media_unique,
};

use crate::client::{DEFAULT_REDDIT_BASE_URL, RedditClient, reddit_cookie_domain_specs};
use crate::model::comment::{RedditComment, RedditCommentNode};
use crate::model::route::{RedditCommentSort, RedditRoute, RedditSearchSort};
use crate::model::settings::RedditSettings;
use crate::model::submission::{RedditMediaKind, RedditSubmission, is_gif_url};
use crate::store::{RedditStore, make_snippet};

use super::{REDDIT_PLUGIN_ID, find_comment_in_nodes, suggested_media_filename};

/// Stateless `PluginAgentOps` facet for `RedditCore`.
pub(crate) struct RedditAgentOps {
    base_url: String,
    default_settings: RedditSettings,
}

impl RedditAgentOps {
    pub(crate) fn new(base_url: impl Into<String>, default_settings: RedditSettings) -> Self {
        Self {
            base_url: base_url.into(),
            default_settings,
        }
    }

    fn load_agent_settings(&self, ctx: &PluginContext) -> RedditSettings {
        if let Ok(raw) = std::fs::read_to_string(&ctx.config_file)
            && let Ok(parsed) = serde_json::from_str::<RedditSettings>(&raw)
        {
            return parsed;
        }
        self.default_settings.clone()
    }

    fn open_agent_store(&self, ctx: &PluginContext, settings: &RedditSettings) -> RedditStore {
        let data_dir = settings
            .custom_data_dir
            .clone()
            .unwrap_or_else(|| ctx.plugin_data_dir.clone());
        RedditStore::new_with_rolling_dir(data_dir, ctx.rolling_cache_dir.clone())
    }

    fn build_agent_client(&self, ctx: &PluginContext, settings: &RedditSettings) -> RedditClient {
        let cookies = SharedCookieStore::load_from_path(
            ctx.plugin_data_dir.join("cookies.json"),
            "reddit.com",
            &reddit_cookie_domain_specs(),
        );
        let client = RedditClient::with_base_url(
            &self.base_url,
            cookies,
            settings.request_interval_ms,
            settings.enforce_rate_limits,
        );
        client.set_sandboxed(ctx.is_sandboxed);
        if let Err(err) = client.set_proxy_policy(&ctx.proxy_policy) {
            tracing::warn!(plugin = "reddit", error = %err, "AgentBridge failed to apply proxy policy");
        }
        client
    }
}

impl PluginAgentOps for RedditAgentOps {
    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::PluginArchiveScanOptions,
    ) -> Result<Vec<AgentArchiveEntry>, String> {
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        Ok(store.list_archived_threads(
            opts.query.as_deref(),
            opts.full_media_only,
            opts.max_rows,
            0,
        ))
    }

    fn agent_search(
        &self,
        ctx: &PluginContext,
        opts: &AgentSearchOptions,
    ) -> Result<Vec<AgentSearchHit>, String> {
        let query = opts.query.trim();
        if query.is_empty() || opts.limit == 0 {
            return Ok(Vec::new());
        }
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let target_sub = opts
            .target
            .as_deref()
            .map(|t| t.trim().trim_start_matches("r/").trim_matches('/'))
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut hits: Vec<AgentSearchHit> = Vec::new();
        if opts.scope.includes_archive() {
            let mut archive_hits = store.search_archived_threads(query, opts.limit);
            if let Some(ref sub) = target_sub {
                let needle = format!("/r/{}/", sub.to_ascii_lowercase());
                archive_hits.retain(|h| h.url.to_ascii_lowercase().contains(&needle));
            }
            hits.extend(archive_hits);
        }

        let allow_network = !ctx.is_sandboxed || self.base_url != DEFAULT_REDDIT_BASE_URL;
        if opts.scope.includes_live() && allow_network {
            let route = RedditRoute::Search {
                query: query.to_string(),
                subreddit: target_sub,
                sort: RedditSearchSort::Relevance,
                time: None,
            };
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            match run_blocking_async(client.fetch_listing(&route, None, &ua, false, false)) {
                Ok(Ok(page)) => {
                    for sub in page.submissions.into_iter().take(opts.limit) {
                        let snippet = if !sub.selftext.trim().is_empty() {
                            make_snippet(&sub.selftext, 240)
                        } else {
                            format!("r/{} · {}", sub.subreddit, sub.domain)
                        };
                        hits.push(AgentSearchHit {
                            plugin_id: REDDIT_PLUGIN_ID.to_string(),
                            source: "live".to_string(),
                            url: sub.full_permalink_url(),
                            title: sub.title.clone(),
                            snippet,
                            author: Some(sub.author.clone()),
                            timestamp_unix: sub.created_utc,
                            replies_count: Some(sub.num_comments),
                            is_archived: false,
                            is_full_media_archived: false,
                        });
                    }
                }
                Ok(Err(e)) => {
                    if opts.scope == AgentSearchScope::Live || hits.is_empty() {
                        return Err(e.to_string());
                    }
                }
                Err(e) => {
                    if opts.scope == AgentSearchScope::Live || hits.is_empty() {
                        return Err(e);
                    }
                }
            }
        }

        if hits.len() > opts.limit {
            hits.truncate(opts.limit);
        }
        Ok(hits)
    }

    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &AgentFetchOptions,
    ) -> Result<AgentDocument, String> {
        let route =
            RedditRoute::parse(url).ok_or_else(|| format!("Unrecognized Reddit URL: {url}"))?;
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let allow_network = !ctx.is_sandboxed || self.base_url != DEFAULT_REDDIT_BASE_URL;

        match route {
            RedditRoute::Thread {
                ref submission_id, ..
            } => {
                let (tree, is_archived, is_full_media_archived) =
                    if let Some(rec) = store.load_thread(submission_id)? {
                        (rec.tree, rec.archived, rec.full_media_archived)
                    } else if !allow_network {
                        return Err(format!(
                            "Reddit thread '{submission_id}' is not cached locally (sandboxed mode)"
                        ));
                    } else {
                        let client = self.build_agent_client(ctx, &settings);
                        let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                        let fetched =
                            run_blocking_async(client.fetch_thread(&route, &ua, false, false))?
                                .map_err(|e| e.to_string())?;
                        (fetched, false, false)
                    };

                let mut posts = Vec::new();
                posts.push(submission_to_agent_post(&tree.submission, &store, true));
                flatten_comments_for_agent(
                    &tree.roots,
                    &tree.submission.subreddit,
                    &tree.submission.id,
                    &store,
                    &mut posts,
                );
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: REDDIT_PLUGIN_ID.to_string(),
                    route_kind: "thread".to_string(),
                    url: tree.submission.full_permalink_url(),
                    title: tree.submission.title.clone(),
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived,
                    is_full_media_archived,
                })
            }
            RedditRoute::Subreddit { .. }
            | RedditRoute::User { .. }
            | RedditRoute::Search { .. } => {
                let cache_key = route.cache_key();
                let page = if let Some(rec) = store.load_listing(&cache_key)? {
                    rec.page
                } else if !allow_network {
                    return Err(format!(
                        "Reddit listing '{}' is not cached locally (sandboxed mode)",
                        route.canonical_url()
                    ));
                } else {
                    let client = self.build_agent_client(ctx, &settings);
                    let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                    run_blocking_async(client.fetch_listing(&route, None, &ua, false, false))?
                        .map_err(|e| e.to_string())?
                };
                let posts: Vec<AgentPost> = page
                    .submissions
                    .iter()
                    .map(|sub| submission_to_agent_post(sub, &store, true))
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                let route_kind = match route {
                    RedditRoute::Subreddit { .. } => "subreddit",
                    RedditRoute::User { .. } => "user",
                    RedditRoute::Search { .. } => "search",
                    RedditRoute::Thread { .. } => "thread",
                };
                Ok(AgentDocument {
                    plugin_id: REDDIT_PLUGIN_ID.to_string(),
                    route_kind: route_kind.to_string(),
                    url: route.canonical_url(),
                    title: route.default_title(),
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

    fn agent_save_media(
        &self,
        ctx: &PluginContext,
        url: &str,
        post_id: Option<&str>,
        attachment_idx: usize,
        output: Option<&Path>,
    ) -> Result<AgentSaveMediaResult, String> {
        let route =
            RedditRoute::parse(url).ok_or_else(|| format!("Unrecognized Reddit URL: {url}"))?;
        let RedditRoute::Thread {
            ref submission_id, ..
        } = route
        else {
            return Err(format!(
                "Reddit media export requires a thread URL (got '{url}')"
            ));
        };

        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let allow_network = !ctx.is_sandboxed || self.base_url != DEFAULT_REDDIT_BASE_URL;

        let tree = if let Some(rec) = store.load_thread(submission_id)? {
            rec.tree
        } else if !allow_network {
            return Err(format!(
                "Reddit thread '{submission_id}' is not cached locally (sandboxed mode)"
            ));
        } else {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            run_blocking_async(client.fetch_thread(&route, &ua, false, false))?
                .map_err(|e| e.to_string())?
        };

        let target_pid = post_id.map(str::trim).filter(|s| !s.is_empty());
        let media_items = match target_pid {
            None => submission_media_items(&tree.submission, &store),
            Some(pid) if pid == tree.submission.id || pid == tree.submission.fullname => {
                submission_media_items(&tree.submission, &store)
            }
            Some(pid) => {
                let cid = pid.strip_prefix("t1_").unwrap_or(pid);
                let comment = find_comment_in_nodes(&tree.roots, cid).ok_or_else(|| {
                    format!("Comment '{cid}' not found in Reddit thread '{submission_id}'")
                })?;
                comment_media_items(&tree.submission.subreddit, comment, &store)
            }
        };

        let media = media_items.get(attachment_idx).ok_or_else(|| {
            format!(
                "Attachment index {attachment_idx} out of range (found {} attachment(s))",
                media_items.len()
            )
        })?;

        let bytes = if let Some(ref local) = media.local_path
            && local.is_file()
        {
            std::fs::read(local)
                .map_err(|e| format!("Failed to read cached Reddit media {}: {e}", local.display()))?
        } else if !allow_network {
            return Err(format!(
                "Reddit media '{}' is not cached locally (sandboxed mode)",
                media.url
            ));
        } else {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            run_blocking_async(client.fetch_media_bytes(&media.url, &ua))??
        };

        let saved_path = if let Some(dest) = output {
            write_saved_media_to_path(dest, &bytes)?
        } else {
            write_saved_media_unique(&ctx.saved_media_dir, &media.filename, &bytes)?
        };
        let sha256 = sha256_hex(&bytes);
        Ok(AgentSaveMediaResult {
            plugin_id: REDDIT_PLUGIN_ID.to_string(),
            source_url: media.url.clone(),
            saved_path,
            bytes: bytes.len(),
            sha256,
        })
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<AgentArchiveEntry, String> {
        let route = RedditRoute::parse(url)
            .ok_or_else(|| format!("URL '{url}' is not a supported Reddit route"))?;
        let (subreddit, submission_id) = match route {
            RedditRoute::Thread {
                subreddit,
                submission_id,
                ..
            } => (subreddit, submission_id),
            _ => return Err(format!("URL '{url}' is not a Reddit thread URL")),
        };
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let allow_network = !ctx.is_sandboxed || self.base_url.contains("127.0.0.1");
        let tree = if let Ok(Some(cached)) = store.load_thread(&submission_id) {
            cached.tree
        } else if !allow_network {
            return Err(format!(
                "Reddit thread '{submission_id}' is not cached locally (sandboxed mode)"
            ));
        } else {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            let fetch_route = RedditRoute::Thread {
                subreddit: subreddit.clone(),
                submission_id: submission_id.clone(),
                slug: None,
                comment_id: None,
                sort: Some(RedditCommentSort::Best),
            };
            scry_plugin_sdk::run_agent_async_blocking(async move {
                client.fetch_thread(&fetch_route, &ua, false, false).await
            })?
            .map_err(|e| format!("Failed to fetch Reddit thread '{submission_id}': {e:?}"))?
        };
        let now_unix = scry_plugin_sdk::current_unix_timestamp() as i64;
        store.save_thread(
            &tree,
            scry_core::ArchiveSettings::default(),
            true,
            false,
            now_unix,
        )?;
        let _ = store.set_thread_archived(&tree.submission.id, true);
        Ok(AgentArchiveEntry {
            plugin_id: REDDIT_PLUGIN_ID.to_string(),
            site: "reddit".to_string(),
            container: tree.submission.subreddit.clone(),
            thread_id: tree.submission.id.clone(),
            url: format!(
                "https://www.reddit.com/r/{}/comments/{}/",
                tree.submission.subreddit, tree.submission.id
            ),
            title: tree.submission.title.clone(),
            author: Some(tree.submission.author.clone()),
            timestamp_unix: tree.submission.created_utc,
            replies_count: tree.submission.num_comments as u64,
            is_full_media_archived: false,
            folder_path: Some(store.root_dir().to_path_buf()),
            thumbnail_path: None,
        })
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        _site: &str,
        _container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        store.delete_thread(thread_id)
    }
}

fn run_blocking_async<F, T>(fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::scope(|s| {
            let handle = s.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("Failed to create async runtime: {e}"))?;
                Ok::<T, String>(rt.block_on(fut))
            });
            match handle.join() {
                Ok(res) => res,
                Err(_) => Err("Background async worker thread failed".to_string()),
            }
        })
    } else {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to create async runtime: {e}"))?;
        Ok(rt.block_on(fut))
    }
}

fn local_media_path(store: &RedditStore, url: &str) -> Option<PathBuf> {
    let arch = store.media_path_for_url(url);
    if arch.is_file() {
        return Some(arch);
    }
    let roll = store.rolling_media_path_for_url(url);
    if roll.is_file() {
        return Some(roll);
    }
    None
}

fn submission_media_items(sub: &RedditSubmission, store: &RedditStore) -> Vec<AgentMediaItem> {
    match &sub.media {
        RedditMediaKind::SelfText | RedditMediaKind::ExternalLink { .. } => Vec::new(),
        RedditMediaKind::Image {
            url, width, height, ..
        } => vec![AgentMediaItem {
            url: url.clone(),
            filename: suggested_media_filename(&sub.subreddit, &sub.id, 0, url),
            kind: if is_gif_url(url) {
                "gif".to_string()
            } else {
                "image".to_string()
            },
            width: *width,
            height: *height,
            local_path: local_media_path(store, url),
        }],
        RedditMediaKind::Gallery { items } => items
            .iter()
            .enumerate()
            .map(|(idx, item)| AgentMediaItem {
                url: item.url.clone(),
                filename: suggested_media_filename(&sub.subreddit, &sub.id, idx, &item.url),
                kind: if is_gif_url(&item.url) {
                    "gif".to_string()
                } else {
                    "image".to_string()
                },
                width: item.width,
                height: item.height,
                local_path: local_media_path(store, &item.url),
            })
            .collect(),
        RedditMediaKind::Video {
            fallback_url,
            dash_url,
            hls_url,
            width,
            height,
            ..
        } => {
            let playback_url = crate::model::submission::preferred_reddit_video_playback_url(
                fallback_url,
                dash_url.as_deref(),
                hls_url.as_deref(),
            );
            vec![AgentMediaItem {
                filename: suggested_media_filename(&sub.subreddit, &sub.id, 0, &playback_url),
                local_path: local_media_path(store, &playback_url),
                url: playback_url,
                kind: "video".to_string(),
                width: *width,
                height: *height,
            }]
        }
    }
}

fn comment_media_items(
    subreddit: &str,
    comment: &RedditComment,
    store: &RedditStore,
) -> Vec<AgentMediaItem> {
    comment
        .inline_media
        .iter()
        .enumerate()
        .map(|(idx, m)| AgentMediaItem {
            url: m.url.clone(),
            filename: suggested_media_filename(subreddit, &comment.id, idx, &m.url),
            kind: if m.is_gif || is_gif_url(&m.url) {
                "gif".to_string()
            } else {
                "image".to_string()
            },
            width: m.width,
            height: m.height,
            local_path: local_media_path(store, &m.url),
        })
        .collect()
}

fn submission_to_agent_post(
    sub: &RedditSubmission,
    store: &RedditStore,
    is_op: bool,
) -> AgentPost {
    let text = if !sub.selftext.is_empty() {
        sub.selftext.clone()
    } else if let RedditMediaKind::ExternalLink { ref url, .. } = sub.media {
        url.clone()
    } else {
        String::new()
    };
    AgentPost {
        id: sub.id.clone(),
        parent_id: None,
        reply_to_ids: Vec::new(),
        author: sub.author.clone(),
        subject: Some(sub.title.clone()),
        text,
        raw_html: None,
        timestamp_unix: sub.created_utc,
        url: Some(sub.full_permalink_url()),
        media: submission_media_items(sub, store),
        is_op,
        score: Some(sub.score),
    }
}

fn flatten_comments_for_agent(
    nodes: &[RedditCommentNode],
    subreddit: &str,
    submission_id: &str,
    store: &RedditStore,
    out: &mut Vec<AgentPost>,
) {
    for node in nodes {
        if let RedditCommentNode::Comment { comment, replies } = node {
            let parent = comment
                .parent_id
                .strip_prefix("t1_")
                .or_else(|| comment.parent_id.strip_prefix("t3_"))
                .unwrap_or(comment.parent_id.as_str())
                .trim();
            let parent_id = if parent.is_empty() {
                Some(submission_id.to_string())
            } else {
                Some(parent.to_string())
            };
            let reply_to_ids = parent_id.clone().into_iter().collect();

            let permalink = comment.permalink.trim();
            let comment_url =
                if permalink.starts_with("http://") || permalink.starts_with("https://") {
                    permalink.to_string()
                } else if !permalink.is_empty() {
                    if permalink.starts_with('/') {
                        format!("https://www.reddit.com{permalink}")
                    } else {
                        format!("https://www.reddit.com/{permalink}")
                    }
                } else {
                    format!(
                        "https://www.reddit.com/r/{subreddit}/comments/{submission_id}/_/{}/",
                        comment.id
                    )
                };

            out.push(AgentPost {
                id: comment.id.clone(),
                parent_id,
                reply_to_ids,
                author: comment.author.clone(),
                subject: None,
                text: comment.body.clone(),
                raw_html: None,
                timestamp_unix: comment.created_utc,
                url: Some(comment_url),
                media: comment_media_items(subreddit, comment, store),
                is_op: false,
                score: Some(comment.score),
            });
            flatten_comments_for_agent(replies, subreddit, submission_id, store, out);
        }
    }
}
