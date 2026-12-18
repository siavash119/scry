//! Headless `AgentBridge` and off-thread `ArchiveExplorer` operations for [`super::ForumCore`].

use std::path::Path;
use std::sync::Arc;

use scry_core::ArchiveSettings;
use scry_plugin_sdk::rate_limiter::{EndpointRateLimiter, RequestPriority};
use scry_plugin_sdk::{
    AgentArchiveEntry, AgentDocument, AgentFetchOptions, AgentPost, AgentSaveMediaResult,
    AgentSearchHit, AgentSearchOptions, PluginAgentOps, PluginContext, SharedCookieStore,
};

use crate::engine::ForumClient;
use crate::model::forum::ForumThreadState;
use crate::model::route::ForumRoute;
use crate::model::settings::ForumSettings;
use crate::store::ForumStore;

use super::FORUM_PLUGIN_ID;

pub(crate) struct ForumAgentOps {
    default_settings: ForumSettings,
    cookies: SharedCookieStore,
    rate_limiter: Arc<EndpointRateLimiter>,
}

impl ForumAgentOps {
    pub(crate) fn new(
        default_settings: ForumSettings,
        cookies: SharedCookieStore,
        rate_limiter: Arc<EndpointRateLimiter>,
    ) -> Self {
        Self {
            default_settings,
            cookies,
            rate_limiter,
        }
    }

    fn load_agent_settings(&self, ctx: &PluginContext) -> ForumSettings {
        if let Ok(raw) = std::fs::read_to_string(&ctx.config_file)
            && let Ok(mut parsed) = serde_json::from_str::<ForumSettings>(&raw)
        {
            parsed.site_registry.ensure_builtins();
            return parsed;
        }
        self.default_settings.clone()
    }

    fn open_agent_store(&self, ctx: &PluginContext, settings: &ForumSettings) -> ForumStore {
        let dir = settings
            .custom_data_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| ctx.plugin_data_dir.clone());
        ForumStore::new(&dir)
    }

    fn build_agent_client(&self, ctx: &PluginContext) -> ForumClient {
        self.cookies
            .set_default_user_agent(&ctx.default_user_agent);
        let client = ForumClient::new(
            Arc::clone(&self.rate_limiter),
            self.cookies.clone(),
            ctx.is_sandboxed,
        );
        if let Err(err) = client.set_proxy_policy(&ctx.proxy_policy) {
            tracing::warn!(plugin = "forum", error = %err, "AgentBridge failed to apply proxy policy");
        }
        client
    }
}

impl PluginAgentOps for ForumAgentOps {
    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::PluginArchiveScanOptions,
    ) -> Result<Vec<AgentArchiveEntry>, String> {
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let q_lower = opts
            .query
            .as_deref()
            .map(|q| q.trim().to_ascii_lowercase())
            .filter(|q| !q.is_empty());
        let rows = store.list_archived_threads(opts.max_rows.max(1))?;
        let mut out = Vec::new();
        for r in rows {
            if let Some(ref q) = q_lower
                && !r.title.to_ascii_lowercase().contains(q)
                && !r.author.to_ascii_lowercase().contains(q)
                && !r.site_id.to_ascii_lowercase().contains(q)
            {
                continue;
            }
            out.push(AgentArchiveEntry {
                plugin_id: FORUM_PLUGIN_ID.to_string(),
                site: r.site_id.clone(),
                container: format!("forum:{}", r.subforum_id),
                thread_id: r.thread_id.to_string(),
                url: r.url,
                title: r.title,
                author: (!r.author.is_empty()).then_some(r.author),
                timestamp_unix: r.archived_at_unix as i64,
                replies_count: r.post_count.saturating_sub(1) as u64,
                is_full_media_archived: false,
                folder_path: None,
                thumbnail_path: None,
            });
        }
        Ok(out)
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
        let hits = store.search_threads(query, opts.scope.includes_archive() && !opts.scope.includes_live(), opts.limit)?;
        Ok(hits
            .into_iter()
            .map(|h| AgentSearchHit {
                plugin_id: FORUM_PLUGIN_ID.to_string(),
                source: if h.archived {
                    "archive".to_string()
                } else {
                    "cache".to_string()
                },
                url: h.url,
                title: h.title,
                snippet: h.snippet,
                author: (!h.author.is_empty()).then_some(h.author),
                timestamp_unix: 0,
                replies_count: None,
                is_archived: h.archived,
                is_full_media_archived: false,
            })
            .collect())
    }

    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &AgentFetchOptions,
    ) -> Result<AgentDocument, String> {
        let settings = self.load_agent_settings(ctx);
        let route = ForumRoute::parse(url, &settings.site_registry)
            .ok_or_else(|| format!("Unrecognized Forum URL: {url}"))?;
        let store = self.open_agent_store(ctx, &settings);
        let client = self.build_agent_client(ctx);
        let archive_cfg = settings.effective_archive_settings(&ArchiveSettings::default());

        match route {
            ForumRoute::Thread {
                ref site_id,
                thread_id,
                ref slug,
                page,
                focus_post_id,
            } => {
                let site = settings
                    .site_registry
                    .by_id(site_id)
                    .cloned()
                    .ok_or_else(|| format!("Unknown forum site: {site_id}"))?;
                let canonical = site.thread_url(slug, thread_id, page, focus_post_id);
                let slug_owned = slug.clone();
                let (state, is_archived) = match run_blocking_async(async move {
                    client
                        .fetch_thread_page(
                            &site,
                            thread_id,
                            &slug_owned,
                            page,
                            false,
                            RequestPriority::Interactive,
                        )
                        .await
                }) {
                    Ok(Ok(tp)) => {
                        let st = ForumThreadState::from_page(tp);
                        let _ = store.save_thread(&st, &canonical, false, &archive_cfg);
                        let arch = store.is_thread_archived(site_id, thread_id).unwrap_or(false);
                        (st, arch)
                    }
                    Ok(Err(e)) => {
                        if let Ok(Some(pair)) = store.load_thread(site_id, thread_id) {
                            pair
                        } else {
                            return Err(e.to_string());
                        }
                    }
                    Err(e) => return Err(e),
                };

                let posts: Vec<AgentPost> = state
                    .all_posts()
                    .into_iter()
                    .map(|p| AgentPost {
                        id: p.post_id.to_string(),
                        parent_id: p.quotes.first().and_then(|q| q.source_post_id).map(|id| id.to_string()),
                        reply_to_ids: p
                            .quotes
                            .iter()
                            .filter_map(|q| q.source_post_id.map(|id| id.to_string()))
                            .collect(),
                        author: p.author.clone(),
                        subject: p.is_op.then(|| state.title.clone()),
                        text: p.plain_text.clone(),
                        raw_html: None,
                        timestamp_unix: p.created_utc as i64,
                        url: Some(format!("{canonical}#post-{}", p.post_id)),
                        media: Vec::new(),
                        is_op: p.is_op,
                        score: None,
                    })
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: FORUM_PLUGIN_ID.to_string(),
                    route_kind: "thread".to_string(),
                    url: canonical,
                    title: state.title,
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived,
                    is_full_media_archived: false,
                })
            }
            ForumRoute::Subforum {
                ref site_id,
                subforum_id,
                ref slug,
                page,
            } => {
                let site = settings
                    .site_registry
                    .by_id(site_id)
                    .cloned()
                    .ok_or_else(|| format!("Unknown forum site: {site_id}"))?;
                let canonical = site.subforum_url(slug, subforum_id, page);
                let slug_owned = slug.clone();
                let listing = run_blocking_async(async move {
                    client
                        .fetch_subforum(&site, subforum_id, &slug_owned, page, false)
                        .await
                })?
                .map_err(|e| e.to_string())?;
                let posts: Vec<AgentPost> = listing
                    .threads
                    .iter()
                    .map(|t| AgentPost {
                        id: t.thread_id.to_string(),
                        parent_id: None,
                        reply_to_ids: Vec::new(),
                        author: t.author.clone(),
                        subject: Some(t.title.clone()),
                        text: t.title.clone(),
                        raw_html: None,
                        timestamp_unix: t.last_post_utc as i64,
                        url: settings
                            .site_registry
                            .by_id(site_id)
                            .map(|s| s.thread_url(&t.slug, t.thread_id, 1, None)),
                        media: Vec::new(),
                        is_op: true,
                        score: None,
                    })
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: FORUM_PLUGIN_ID.to_string(),
                    route_kind: "listing".to_string(),
                    url: canonical,
                    title: listing.title,
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived: false,
                    is_full_media_archived: false,
                })
            }
            ForumRoute::WhatsNew { ref site_id, page } => {
                let site = settings
                    .site_registry
                    .by_id(site_id)
                    .cloned()
                    .ok_or_else(|| format!("Unknown forum site: {site_id}"))?;
                let canonical = site.whats_new_url(page);
                let listing = run_blocking_async(async move {
                    client.fetch_whats_new(&site, page, false).await
                })?
                .map_err(|e| e.to_string())?;
                let posts: Vec<AgentPost> = listing
                    .threads
                    .iter()
                    .map(|t| AgentPost {
                        id: t.thread_id.to_string(),
                        parent_id: None,
                        reply_to_ids: Vec::new(),
                        author: t.author.clone(),
                        subject: Some(t.title.clone()),
                        text: t.title.clone(),
                        raw_html: None,
                        timestamp_unix: t.last_post_utc as i64,
                        url: settings
                            .site_registry
                            .by_id(site_id)
                            .map(|s| s.thread_url(&t.slug, t.thread_id, 1, None)),
                        media: Vec::new(),
                        is_op: true,
                        score: None,
                    })
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: FORUM_PLUGIN_ID.to_string(),
                    route_kind: "listing".to_string(),
                    url: canonical,
                    title: listing.title,
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived: false,
                    is_full_media_archived: false,
                })
            }
            ForumRoute::SiteIndex { ref site_id } => {
                let site = settings
                    .site_registry
                    .by_id(site_id)
                    .cloned()
                    .ok_or_else(|| format!("Unknown forum site: {site_id}"))?;
                let canonical = site.site_index_url();
                let idx = run_blocking_async(async move {
                    client.fetch_site_index(&site, false).await
                })?
                .map_err(|e| e.to_string())?;
                let posts: Vec<AgentPost> = idx
                    .categories
                    .iter()
                    .flat_map(|c| c.subforums.iter())
                    .map(|sf| AgentPost {
                        id: sf
                            .id
                            .map_or_else(|| sf.slug.clone(), |id| id.to_string()),
                        parent_id: None,
                        reply_to_ids: Vec::new(),
                        author: String::new(),
                        subject: Some(sf.title.clone()),
                        text: sf.description.clone(),
                        raw_html: None,
                        timestamp_unix: sf.latest_timestamp_unix.unwrap_or(0) as i64,
                        url: settings
                            .site_registry
                            .by_id(site_id)
                            .map(|s| s.subforum_url(&sf.slug, sf.id, 1)),
                        media: Vec::new(),
                        is_op: true,
                        score: None,
                    })
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: FORUM_PLUGIN_ID.to_string(),
                    route_kind: "site_index".to_string(),
                    url: canonical,
                    title: idx.site_title,
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived: false,
                    is_full_media_archived: false,
                })
            }
            ForumRoute::Member {
                ref site_id,
                member_id,
                ref slug,
            } => {
                let site = settings
                    .site_registry
                    .by_id(site_id)
                    .cloned()
                    .ok_or_else(|| format!("Unknown forum site: {site_id}"))?;
                let canonical = site.member_url(slug, member_id);
                let slug_owned = slug.clone();
                let prof = run_blocking_async(async move {
                    client
                        .fetch_member(&site, member_id, &slug_owned, false)
                        .await
                })?
                .map_err(|e| e.to_string())?;
                Ok(AgentDocument {
                    plugin_id: FORUM_PLUGIN_ID.to_string(),
                    route_kind: "member".to_string(),
                    url: canonical,
                    title: prof.username.clone(),
                    total_items: 1,
                    offset: 0,
                    limit: Some(1),
                    items: vec![AgentPost {
                        id: member_id.to_string(),
                        parent_id: None,
                        reply_to_ids: Vec::new(),
                        author: prof.username,
                        subject: prof.title,
                        text: prof.restricted_notice.or(prof.about_text).unwrap_or_default(),
                        raw_html: None,
                        timestamp_unix: prof.fetched_at_unix as i64,
                        url: None,
                        media: Vec::new(),
                        is_op: true,
                        score: None,
                    }],
                    is_archived: false,
                    is_full_media_archived: false,
                })
            }
            ForumRoute::ProbeUrl { ref raw_url } => {
                let raw_owned = raw_url.clone();
                let probed = run_blocking_async(async move {
                    client.probe_unregistered_url(&raw_owned, false).await
                })?
                .map_err(|e| e.to_string())?;
                let now = crate::engine::now_unix();
                let resolved = url::Url::parse(&probed.final_url)
                    .ok()
                    .and_then(|u| ForumRoute::parse_for_site(&u, &probed.site))
                    .unwrap_or(ForumRoute::SiteIndex {
                        site_id: probed.site.site_id.clone(),
                    });
                match resolved {
                    ForumRoute::Thread {
                        thread_id,
                        ref slug,
                        page,
                        ..
                    } => {
                        let tp = crate::engine::xenforo2::parse_thread_page(
                            &probed.site,
                            &probed.html,
                            thread_id,
                            slug,
                            page,
                            now,
                        );
                        let state = ForumThreadState::from_page(tp);
                        let posts: Vec<AgentPost> = state
                            .all_posts()
                            .into_iter()
                            .map(|p| AgentPost {
                                id: p.post_id.to_string(),
                                parent_id: p
                                    .quotes
                                    .first()
                                    .and_then(|q| q.source_post_id)
                                    .map(|id| id.to_string()),
                                reply_to_ids: p
                                    .quotes
                                    .iter()
                                    .filter_map(|q| q.source_post_id.map(|id| id.to_string()))
                                    .collect(),
                                author: p.author.clone(),
                                subject: p.is_op.then(|| state.title.clone()),
                                text: p.plain_text.clone(),
                                raw_html: None,
                                timestamp_unix: p.created_utc as i64,
                                url: Some(format!("{}#post-{}", probed.final_url, p.post_id)),
                                media: Vec::new(),
                                is_op: p.is_op,
                                score: None,
                            })
                            .collect();
                        let (total_items, items) = opts.apply_to_posts(posts);
                        Ok(AgentDocument {
                            plugin_id: FORUM_PLUGIN_ID.to_string(),
                            route_kind: "thread".to_string(),
                            url: probed.final_url,
                            title: state.title,
                            total_items,
                            offset: opts.offset,
                            limit: opts.limit,
                            items,
                            is_archived: false,
                            is_full_media_archived: false,
                        })
                    }
                    ForumRoute::Subforum {
                        subforum_id,
                        ref slug,
                        page,
                        ..
                    } => {
                        let listing = crate::engine::xenforo2::parse_listing_page(
                            &probed.site,
                            &probed.html,
                            subforum_id,
                            slug,
                            page,
                            now,
                        );
                        let posts: Vec<AgentPost> = listing
                            .threads
                            .iter()
                            .map(|t| AgentPost {
                                id: t.thread_id.to_string(),
                                parent_id: None,
                                reply_to_ids: Vec::new(),
                                author: t.author.clone(),
                                subject: Some(t.title.clone()),
                                text: t.title.clone(),
                                raw_html: None,
                                timestamp_unix: t.last_post_utc as i64,
                                url: Some(probed.site.thread_url(&t.slug, t.thread_id, 1, None)),
                                media: Vec::new(),
                                is_op: true,
                                score: None,
                            })
                            .collect();
                        let (total_items, items) = opts.apply_to_posts(posts);
                        Ok(AgentDocument {
                            plugin_id: FORUM_PLUGIN_ID.to_string(),
                            route_kind: "listing".to_string(),
                            url: probed.final_url,
                            title: listing.title,
                            total_items,
                            offset: opts.offset,
                            limit: opts.limit,
                            items,
                            is_archived: false,
                            is_full_media_archived: false,
                        })
                    }
                    ForumRoute::WhatsNew { page, .. } => {
                        let listing = crate::engine::xenforo2::parse_listing_page(
                            &probed.site,
                            &probed.html,
                            None,
                            "What's New",
                            page,
                            now,
                        );
                        let posts: Vec<AgentPost> = listing
                            .threads
                            .iter()
                            .map(|t| AgentPost {
                                id: t.thread_id.to_string(),
                                parent_id: None,
                                reply_to_ids: Vec::new(),
                                author: t.author.clone(),
                                subject: Some(t.title.clone()),
                                text: t.title.clone(),
                                raw_html: None,
                                timestamp_unix: t.last_post_utc as i64,
                                url: Some(probed.site.thread_url(&t.slug, t.thread_id, 1, None)),
                                media: Vec::new(),
                                is_op: true,
                                score: None,
                            })
                            .collect();
                        let (total_items, items) = opts.apply_to_posts(posts);
                        Ok(AgentDocument {
                            plugin_id: FORUM_PLUGIN_ID.to_string(),
                            route_kind: "listing".to_string(),
                            url: probed.final_url,
                            title: listing.title,
                            total_items,
                            offset: opts.offset,
                            limit: opts.limit,
                            items,
                            is_archived: false,
                            is_full_media_archived: false,
                        })
                    }
                    ForumRoute::Member {
                        member_id,
                        ref slug,
                        ..
                    } => {
                        let prof = crate::engine::xenforo2::parse_member_page(
                            &probed.site,
                            &probed.html,
                            member_id,
                            slug,
                            now,
                        );
                        Ok(AgentDocument {
                            plugin_id: FORUM_PLUGIN_ID.to_string(),
                            route_kind: "member".to_string(),
                            url: probed.final_url,
                            title: prof.username.clone(),
                            total_items: 1,
                            offset: 0,
                            limit: Some(1),
                            items: vec![AgentPost {
                                id: member_id.to_string(),
                                parent_id: None,
                                reply_to_ids: Vec::new(),
                                author: prof.username,
                                subject: prof.title,
                                text: prof.restricted_notice.or(prof.about_text).unwrap_or_default(),
                                raw_html: None,
                                timestamp_unix: prof.fetched_at_unix as i64,
                                url: None,
                                media: Vec::new(),
                                is_op: true,
                                score: None,
                            }],
                            is_archived: false,
                            is_full_media_archived: false,
                        })
                    }
                    ForumRoute::SiteIndex { .. } | ForumRoute::ProbeUrl { .. } => {
                        let idx = crate::engine::xenforo2::parse_site_index(
                            &probed.site,
                            &probed.html,
                            now,
                        );
                        let posts: Vec<AgentPost> = idx
                            .categories
                            .iter()
                            .flat_map(|c| c.subforums.iter())
                            .map(|sf| AgentPost {
                                id: sf
                                    .id
                                    .map_or_else(|| sf.slug.clone(), |id| id.to_string()),
                                parent_id: None,
                                reply_to_ids: Vec::new(),
                                author: String::new(),
                                subject: Some(sf.title.clone()),
                                text: sf.description.clone(),
                                raw_html: None,
                                timestamp_unix: sf.latest_timestamp_unix.unwrap_or(0) as i64,
                                url: Some(probed.site.subforum_url(&sf.slug, sf.id, 1)),
                                media: Vec::new(),
                                is_op: true,
                                score: None,
                            })
                            .collect();
                        let (total_items, items) = opts.apply_to_posts(posts);
                        Ok(AgentDocument {
                            plugin_id: FORUM_PLUGIN_ID.to_string(),
                            route_kind: "site_index".to_string(),
                            url: probed.final_url,
                            title: idx.site_title,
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
        }
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<AgentArchiveEntry, String> {
        let settings = self.load_agent_settings(ctx);
        let route = ForumRoute::parse(url, &settings.site_registry)
            .ok_or_else(|| format!("Unrecognized Forum URL: {url}"))?;
        let ForumRoute::Thread {
            site_id,
            thread_id,
            slug,
            page,
            focus_post_id,
        } = route
        else {
            return Err("Only forum thread URLs can be archived".to_string());
        };
        let site = settings
            .site_registry
            .by_id(&site_id)
            .cloned()
            .ok_or_else(|| format!("Unknown forum site: {site_id}"))?;
        let canonical = site.thread_url(&slug, thread_id, page, focus_post_id);
        let store = self.open_agent_store(ctx, &settings);
        let client = self.build_agent_client(ctx);
        let archive_cfg = settings.effective_archive_settings(&ArchiveSettings::default());
        let slug_owned = slug.clone();

        let state = match run_blocking_async(async move {
            client
                .fetch_thread_page(
                    &site,
                    thread_id,
                    &slug_owned,
                    page,
                    false,
                    RequestPriority::Interactive,
                )
                .await
        }) {
            Ok(Ok(tp)) => ForumThreadState::from_page(tp),
            Ok(Err(e)) => {
                if let Ok(Some((st, _))) = store.load_thread(&site_id, thread_id) {
                    st
                } else {
                    return Err(e.to_string());
                }
            }
            Err(e) => return Err(e),
        };
        store.save_thread(&state, &canonical, true, &archive_cfg)?;
        Ok(AgentArchiveEntry {
            plugin_id: FORUM_PLUGIN_ID.to_string(),
            site: site_id,
            container: format!("forum:{}", state.subforum_id.unwrap_or(0)),
            thread_id: thread_id.to_string(),
            url: canonical,
            title: state.title.clone(),
            author: (!state.first_author().is_empty()).then(|| state.first_author().to_string()),
            timestamp_unix: state.fetched_at_unix as i64,
            replies_count: state.post_count().saturating_sub(1) as u64,
            is_full_media_archived: false,
            folder_path: None,
            thumbnail_path: None,
        })
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        site: &str,
        _container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        let tid = thread_id
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("Invalid forum thread ID: {thread_id}"))?;
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let _ = store.delete_archived_thread(site, tid)?;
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
        Err("Use SavedMedia from the forum thread view to export embedded images".to_string())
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
            .map_err(|_| "Forum async worker thread panicked".to_string())?
    } else {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("build tokio runtime: {e}"))?;
        Ok(rt.block_on(fut))
    }
}
