//! Headless `AgentBridge` and off-thread `ArchiveExplorer` operations for [`super::HnCore`].

use std::path::Path;

use scry_core::ArchiveSettings;
use scry_plugin_sdk::{
    AgentArchiveEntry, AgentDocument, AgentFetchOptions, AgentPost, AgentSaveMediaResult,
    AgentSearchHit, AgentSearchOptions, AgentSearchScope, PluginAgentOps, PluginContext,
};

use crate::client::{DEFAULT_HN_ALGOLIA_BASE_URL, DEFAULT_HN_FIREBASE_BASE_URL, HnClient};
use crate::model::comment::HnCommentNode;
use crate::model::html::hn_html_to_plain_text;
use crate::model::route::{HnRoute, HnSearchSort};
use crate::model::settings::HnSettings;
use crate::store::{HnStore, make_snippet};

use super::HN_PLUGIN_ID;

/// Stateless `PluginAgentOps` facet for `HnCore`.
pub(crate) struct HnAgentOps {
    firebase_base_url: String,
    algolia_base_url: String,
    default_settings: HnSettings,
}

impl HnAgentOps {
    pub(crate) fn new(
        firebase_base_url: impl Into<String>,
        algolia_base_url: impl Into<String>,
        default_settings: HnSettings,
    ) -> Self {
        Self {
            firebase_base_url: firebase_base_url.into(),
            algolia_base_url: algolia_base_url.into(),
            default_settings,
        }
    }

    fn load_agent_settings(&self, ctx: &PluginContext) -> HnSettings {
        if let Ok(raw) = std::fs::read_to_string(&ctx.config_file)
            && let Ok(parsed) = serde_json::from_str::<HnSettings>(&raw)
        {
            return parsed;
        }
        self.default_settings.clone()
    }

    fn open_agent_store(&self, ctx: &PluginContext, settings: &HnSettings) -> HnStore {
        let data_dir = settings
            .custom_data_dir
            .clone()
            .unwrap_or_else(|| ctx.plugin_data_dir.clone());
        HnStore::new(data_dir)
    }

    fn build_agent_client(&self, ctx: &PluginContext, settings: &HnSettings) -> HnClient {
        let client = HnClient::with_base_urls(
            &self.firebase_base_url,
            &self.algolia_base_url,
            settings.request_interval_ms,
            settings.enforce_rate_limits,
        );
        client.set_sandboxed(ctx.is_sandboxed);
        if let Err(err) = client.set_proxy_policy(&ctx.proxy_policy) {
            tracing::warn!(plugin = "hn", error = %err, "AgentBridge failed to apply proxy policy");
        }
        client
    }

    fn allow_network(&self, ctx: &PluginContext) -> bool {
        !ctx.is_sandboxed
            || self.firebase_base_url != DEFAULT_HN_FIREBASE_BASE_URL
            || self.algolia_base_url != DEFAULT_HN_ALGOLIA_BASE_URL
    }
}

impl PluginAgentOps for HnAgentOps {
    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::PluginArchiveScanOptions,
    ) -> Result<Vec<AgentArchiveEntry>, String> {
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        Ok(store.list_archived_threads(opts.query.as_deref(), opts.max_rows, 0))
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

        let mut hits: Vec<AgentSearchHit> = Vec::new();
        if opts.scope.includes_archive() {
            hits.extend(store.search_archived_threads(query, opts.limit));
        }

        if opts.scope.includes_live() && self.allow_network(ctx) {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            let query_owned = query.to_string();
            match run_blocking_async(async move {
                client
                    .fetch_search(&query_owned, HnSearchSort::Relevance, 0, &ua)
                    .await
            }) {
                Ok(Ok(page)) => {
                    for story in page.stories.into_iter().take(opts.limit) {
                        let snippet = if let Some(ref html) = story.text_html {
                            make_snippet(&hn_html_to_plain_text(html), 240)
                        } else if let Some(ref dom) = story.effective_domain() {
                            format!("{dom} · ▲ {} pts", story.score)
                        } else {
                            format!("▲ {} pts", story.score)
                        };
                        hits.push(AgentSearchHit {
                            plugin_id: HN_PLUGIN_ID.to_string(),
                            source: "live".to_string(),
                            url: story.discussion_url(),
                            title: story.title.clone(),
                            snippet,
                            author: Some(story.author.clone()),
                            timestamp_unix: story.created_utc as i64,
                            replies_count: Some(story.descendants),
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
            HnRoute::parse(url).ok_or_else(|| format!("Unrecognized Hacker News URL: {url}"))?;
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let allow_network = self.allow_network(ctx);
        let archive_cfg = settings.effective_archive_settings(ArchiveSettings::default());

        match route {
            HnRoute::Item { id } => {
                let (tree, is_archived) = if !allow_network {
                    let rec = store.load_thread(id).ok_or_else(|| {
                        format!("Sandbox offline mode: thread #{id} not cached locally")
                    })?;
                    (rec.tree, rec.archived)
                } else {
                    let client = self.build_agent_client(ctx, &settings);
                    let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                    match run_blocking_async(async move { client.fetch_thread(id, &ua).await }) {
                        Ok(Ok(tree)) => {
                            let archived = store
                                .save_thread(&tree, false, &archive_cfg)
                                .unwrap_or(false);
                            (tree, archived)
                        }
                        Ok(Err(e)) => {
                            if let Some(rec) = store.load_thread(id) {
                                (rec.tree, rec.archived)
                            } else {
                                return Err(e.to_string());
                            }
                        }
                        Err(e) => return Err(e),
                    }
                };

                let mut posts = Vec::new();
                let mut root_body = String::new();
                if let Some(ref ext) = tree.story.url {
                    root_body.push_str(ext);
                }
                if let Some(ref html) = tree.story.text_html {
                    let plain = hn_html_to_plain_text(html);
                    if !plain.is_empty() {
                        if !root_body.is_empty() {
                            root_body.push_str("\n\n");
                        }
                        root_body.push_str(&plain);
                    }
                }
                posts.push(AgentPost {
                    id: tree.story.id.to_string(),
                    parent_id: None,
                    reply_to_ids: Vec::new(),
                    author: tree.story.author.clone(),
                    subject: Some(tree.story.title.clone()),
                    text: root_body,
                    raw_html: tree.story.text_html.clone(),
                    timestamp_unix: tree.story.created_utc as i64,
                    url: Some(tree.story.discussion_url()),
                    media: Vec::new(),
                    is_op: true,
                    score: Some(tree.story.score),
                });

                fn push_comments(nodes: &[HnCommentNode], out: &mut Vec<AgentPost>) {
                    for node in nodes {
                        out.push(AgentPost {
                            id: node.comment.id.to_string(),
                            parent_id: Some(node.comment.parent_id.to_string()),
                            reply_to_ids: vec![node.comment.parent_id.to_string()],
                            author: node.comment.author.clone(),
                            subject: None,
                            text: hn_html_to_plain_text(&node.comment.text_html),
                            raw_html: Some(node.comment.text_html.clone()),
                            timestamp_unix: node.comment.created_utc as i64,
                            url: Some(node.comment.permalink_url()),
                            media: Vec::new(),
                            is_op: false,
                            score: None,
                        });
                        push_comments(&node.children, out);
                    }
                }
                push_comments(&tree.roots, &mut posts);
                let (total_items, items) = opts.apply_to_posts(posts);

                Ok(AgentDocument {
                    plugin_id: HN_PLUGIN_ID.to_string(),
                    route_kind: "thread".to_string(),
                    url: tree.story.discussion_url(),
                    title: tree.story.title.clone(),
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived,
                    is_full_media_archived: false,
                })
            }
            HnRoute::Feed { kind } => {
                let cache_key = route.cache_key();
                let page = if !allow_network {
                    store
                        .load_listing(&cache_key)
                        .map(|r| r.page)
                        .ok_or_else(|| {
                            format!("Hacker News feed '{}' not cached locally", kind.label())
                        })?
                } else {
                    let client = self.build_agent_client(ctx, &settings);
                    let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                    match run_blocking_async(async move { client.fetch_feed(kind, &ua).await }) {
                        Ok(Ok(page)) => {
                            let _ = store.save_listing(&cache_key, &page, &archive_cfg);
                            page
                        }
                        Ok(Err(e)) => {
                            if let Some(rec) = store.load_listing(&cache_key) {
                                rec.page
                            } else {
                                return Err(e.to_string());
                            }
                        }
                        Err(e) => return Err(e),
                    }
                };
                Ok(listing_to_agent_document(&route, &page, opts))
            }
            HnRoute::User { ref handle } => {
                let cache_key = route.cache_key();
                let page = if !allow_network {
                    store
                        .load_listing(&cache_key)
                        .map(|r| r.page)
                        .ok_or_else(|| {
                            format!("Hacker News user '{handle}' not cached locally")
                        })?
                } else {
                    let client = self.build_agent_client(ctx, &settings);
                    let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                    let handle_owned = handle.clone();
                    match run_blocking_async(async move {
                        client.fetch_user(&handle_owned, &ua).await
                    }) {
                        Ok(Ok(page)) => {
                            let _ = store.save_listing(&cache_key, &page, &archive_cfg);
                            page
                        }
                        Ok(Err(e)) => return Err(e.to_string()),
                        Err(e) => return Err(e),
                    }
                };
                Ok(listing_to_agent_document(&route, &page, opts))
            }
            HnRoute::Search { ref query, sort } => {
                let client = self.build_agent_client(ctx, &settings);
                let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                let query_owned = query.clone();
                let page = match run_blocking_async(async move {
                    client.fetch_search(&query_owned, sort, 0, &ua).await
                }) {
                    Ok(Ok(p)) => p,
                    Ok(Err(e)) => return Err(e.to_string()),
                    Err(e) => return Err(e),
                };
                Ok(listing_to_agent_document(&route, &page, opts))
            }
        }
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<AgentArchiveEntry, String> {
        let route =
            HnRoute::parse(url).ok_or_else(|| format!("Unrecognized Hacker News URL: {url}"))?;
        let HnRoute::Item { id } = route else {
            return Err(
                "Only Hacker News discussion threads (`item?id=<N>`) can be archived".to_string(),
            );
        };
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let archive_cfg = settings.effective_archive_settings(ArchiveSettings::default());
        let tree = if self.allow_network(ctx) {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            match run_blocking_async(async move { client.fetch_thread(id, &ua).await }) {
                Ok(Ok(t)) => t,
                Ok(Err(e)) => {
                    if let Some(rec) = store.load_thread(id) {
                        rec.tree
                    } else {
                        return Err(e.to_string());
                    }
                }
                Err(e) => return Err(e),
            }
        } else {
            store
                .load_thread(id)
                .map(|r| r.tree)
                .ok_or_else(|| format!("Thread #{id} is not cached locally"))?
        };
        store.save_thread(&tree, true, &archive_cfg)?;
        let count = tree.total_comment_count() as u64;
        let domain = tree
            .story
            .effective_domain()
            .unwrap_or_else(|| "hn".to_string());
        Ok(AgentArchiveEntry {
            plugin_id: HN_PLUGIN_ID.to_string(),
            site: "news.ycombinator.com".to_string(),
            container: domain,
            thread_id: id.to_string(),
            url: tree.story.discussion_url(),
            title: tree.story.title.clone(),
            author: (!tree.story.author.is_empty()).then(|| tree.story.author.clone()),
            timestamp_unix: tree.fetched_at_unix as i64,
            replies_count: count,
            is_full_media_archived: false,
            folder_path: None,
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
        let id = thread_id
            .trim()
            .trim_start_matches("hn:")
            .parse::<u64>()
            .map_err(|_| format!("Invalid Hacker News thread ID: {thread_id}"))?;
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let _ = store.delete_thread(id)?;
        Ok(())
    }

    fn agent_save_media(
        &self,
        _ctx: &PluginContext,
        _url: &str,
        _post_id: Option<&str>,
        _attachment_idx: usize,
        _output: Option<&Path>,
    ) -> Result<AgentSaveMediaResult, String> {
        Err("Hacker News stories do not host embedded media attachments".to_string())
    }
}

fn listing_to_agent_document(
    route: &HnRoute,
    page: &crate::model::HnListingPage,
    opts: &AgentFetchOptions,
) -> AgentDocument {
    let posts: Vec<AgentPost> = page
        .stories
        .iter()
        .map(|s| {
            let mut body = s.title.clone();
            if let Some(ref ext) = s.url {
                body.push('\n');
                body.push_str(ext);
            }
            if let Some(ref html) = s.text_html {
                let plain = hn_html_to_plain_text(html);
                if !plain.is_empty() {
                    body.push_str("\n\n");
                    body.push_str(&plain);
                }
            }
            AgentPost {
                id: s.id.to_string(),
                parent_id: None,
                reply_to_ids: Vec::new(),
                author: s.author.clone(),
                subject: Some(s.title.clone()),
                text: body,
                raw_html: s.text_html.clone(),
                timestamp_unix: s.created_utc as i64,
                url: Some(s.discussion_url()),
                media: Vec::new(),
                is_op: true,
                score: Some(s.score),
            }
        })
        .collect();
    let (total_items, items) = opts.apply_to_posts(posts);

    AgentDocument {
        plugin_id: HN_PLUGIN_ID.to_string(),
        route_kind: "listing".to_string(),
        url: route.canonical_url(),
        title: route.display_title(),
        total_items,
        offset: opts.offset,
        limit: opts.limit,
        items,
        is_archived: false,
        is_full_media_archived: false,
    }
}

pub(crate) fn run_blocking_async<F, T>(fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    if tokio::runtime::Handle::try_current().is_ok() {
        let handle = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("build tokio runtime: {e}"))?;
            Ok(rt.block_on(fut))
        });
        handle
            .join()
            .map_err(|_| "HN async worker thread panicked".to_string())?
    } else {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("build tokio runtime: {e}"))?;
        Ok(rt.block_on(fut))
    }
}
