//! Headless `AgentBridge` and off-thread `ArchiveExplorer` operations for [`super::RssCore`].

use scry_plugin_sdk::{
    AgentArchiveEntry, AgentDocument, AgentFetchOptions, AgentMediaItem,
    AgentPost, AgentSearchHit, AgentSearchOptions, PluginAgentOps, PluginContext,
    run_agent_async_blocking, sanitize_saved_media_filename, truncate_agent_snippet,
};

use crate::client::{RssClient, is_loopback_url};
use crate::model::{RssEntry, RssRoute, RssSettings};
use crate::store::RssStore;

use super::RSS_PLUGIN_ID;

/// Stateless `PluginAgentOps` facet for `RssCore`.
pub struct RssAgentOps {
    default_settings: RssSettings,
}

impl RssAgentOps {
    pub fn new(default_settings: RssSettings) -> Self {
        Self { default_settings }
    }

    fn load_agent_settings(&self, ctx: &PluginContext) -> RssSettings {
        if let Ok(raw) = std::fs::read_to_string(&ctx.config_file)
            && let Ok(parsed) = serde_json::from_str::<RssSettings>(&raw)
        {
            return parsed;
        }
        self.default_settings.clone()
    }

    fn open_agent_store(&self, ctx: &PluginContext, settings: &RssSettings) -> RssStore {
        let root = settings
            .storage_directory
            .clone()
            .unwrap_or_else(|| ctx.plugin_data_dir.clone());
        RssStore::new_with_rolling_dir(root, ctx.rolling_cache_dir.clone())
    }

    fn build_agent_client(&self, ctx: &PluginContext, settings: &RssSettings) -> RssClient {
        let client = RssClient::new(settings.request_min_interval_ms, ctx.is_sandboxed);
        if let Err(err) = client.set_proxy_policy(&ctx.proxy_policy) {
            tracing::warn!(plugin = "rss", error = %err, "AgentBridge failed to apply proxy policy");
        }
        client
    }
}

fn entry_to_agent_post(entry: &RssEntry, store: &RssStore) -> AgentPost {
    let media = entry
        .media_url
        .as_ref()
        .map(|url| {
            let local = store.media_path_for_url(url);
            vec![AgentMediaItem {
                url: url.clone(),
                filename: sanitize_saved_media_filename(&format!("rss_{}.jpg", entry.key)),
                kind: "image".to_string(),
                width: None,
                height: None,
                local_path: local.is_file().then_some(local),
            }]
        })
        .unwrap_or_default();

    AgentPost {
        id: entry.entry_id.clone(),
        parent_id: None,
        reply_to_ids: Vec::new(),
        author: entry.author.clone().unwrap_or_default(),
        subject: Some(entry.title.clone()),
        text: entry.body_text().to_string(),
        raw_html: None,
        timestamp_unix: entry.published_ts.unwrap_or(0),
        url: entry.link.clone(),
        media,
        is_op: false,
        score: None,
    }
}

impl PluginAgentOps for RssAgentOps {
    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::PluginArchiveScanOptions,
    ) -> Result<Vec<AgentArchiveEntry>, String> {
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        store.list_archived_feeds(opts.query.as_deref(), opts.full_media_only, opts.max_rows, 0)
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
        let entries = store.search_entries(query, opts.target.as_deref(), opts.limit)?;
        let mut feed_flags: std::collections::HashMap<String, (bool, bool)> =
            std::collections::HashMap::new();
        let hits = entries
            .into_iter()
            .map(|e| {
                let (is_archived, is_full_media_archived) = *feed_flags
                    .entry(e.feed_url.clone())
                    .or_insert_with(|| {
                        store
                            .load_feed_and_entries(&e.feed_url)
                            .ok()
                            .flatten()
                            .map(|(f, _)| (f.is_archived, f.is_full_media))
                            .unwrap_or((false, false))
                    });
                AgentSearchHit {
                    plugin_id: RSS_PLUGIN_ID.to_string(),
                    source: if is_archived {
                        "archive".to_string()
                    } else {
                        "rolling_cache".to_string()
                    },
                    url: e.link.clone().unwrap_or_else(|| e.feed_url.clone()),
                    title: e.title.clone(),
                    snippet: truncate_agent_snippet(e.body_text(), 240),
                    author: e.author,
                    timestamp_unix: e.published_ts.unwrap_or(0),
                    replies_count: None,
                    is_archived,
                    is_full_media_archived,
                }
            })
            .collect();
        Ok(hits)
    }

    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &AgentFetchOptions,
    ) -> Result<AgentDocument, String> {
        let route = RssRoute::parse_route(url)
            .ok_or_else(|| format!("Unrecognized RSS URL: {url}"))?;
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);

        match route {
            RssRoute::Subscriptions => {
                let entries = store.load_all_subscribed_entries(false, 500)?;
                let posts: Vec<AgentPost> = entries
                    .iter()
                    .map(|e| entry_to_agent_post(e, &store))
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: RSS_PLUGIN_ID.to_string(),
                    route_kind: "subscriptions".to_string(),
                    url: RssRoute::Subscriptions.canonical_url(),
                    title: "RSS Subscriptions".to_string(),
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived: false,
                    is_full_media_archived: false,
                })
            }
            RssRoute::Feed { ref url } => {
                let (feed, entries) = if let Some(cached) = store.load_feed_and_entries(url)? {
                    cached
                } else if ctx.is_sandboxed && !is_loopback_url(url) {
                    return Err(format!(
                        "RSS feed '{url}' is not cached locally (sandboxed mode)"
                    ));
                } else {
                    let client = self.build_agent_client(ctx, &settings);
                    let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                    let target = url.clone();
                    run_agent_async_blocking(async move { client.fetch_feed(&target, &ua).await })?
                        .map_err(|e| e.to_string())?
                };
                let posts: Vec<AgentPost> = entries
                    .iter()
                    .map(|e| entry_to_agent_post(e, &store))
                    .collect();
                let (total_items, items) = opts.apply_to_posts(posts);
                Ok(AgentDocument {
                    plugin_id: RSS_PLUGIN_ID.to_string(),
                    route_kind: "feed".to_string(),
                    url: feed.url,
                    title: feed.title,
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived: feed.is_archived,
                    is_full_media_archived: feed.is_full_media,
                })
            }
            RssRoute::Article {
                ref feed_url,
                ref entry_id,
            } => {
                let (feed, entries) =
                    if let Some(cached) = store.load_feed_and_entries(feed_url)? {
                        cached
                    } else if ctx.is_sandboxed && !is_loopback_url(feed_url) {
                        return Err(format!(
                            "RSS feed '{feed_url}' is not cached locally (sandboxed mode)"
                        ));
                    } else {
                        let client = self.build_agent_client(ctx, &settings);
                        let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                        let target = feed_url.clone();
                        run_agent_async_blocking(
                            async move { client.fetch_feed(&target, &ua).await },
                        )?
                        .map_err(|e| e.to_string())?
                    };
                let matched: Vec<AgentPost> = entries
                    .iter()
                    .filter(|e| e.entry_id == *entry_id)
                    .map(|e| entry_to_agent_post(e, &store))
                    .collect();
                let title = matched
                    .first()
                    .and_then(|p| p.subject.clone())
                    .unwrap_or_else(|| feed.title.clone());
                let (total_items, items) = opts.apply_to_posts(matched);
                Ok(AgentDocument {
                    plugin_id: RSS_PLUGIN_ID.to_string(),
                    route_kind: "article".to_string(),
                    url: route.canonical_url(),
                    title,
                    total_items,
                    offset: opts.offset,
                    limit: opts.limit,
                    items,
                    is_archived: feed.is_archived,
                    is_full_media_archived: feed.is_full_media,
                })
            }
        }
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<AgentArchiveEntry, String> {
        let route = RssRoute::parse_route(url)
            .ok_or_else(|| format!("URL '{url}' is not a supported RSS route"))?;
        let feed_url = match route {
            RssRoute::Feed { url } => url,
            RssRoute::Article { feed_url, .. } => feed_url,
            RssRoute::Subscriptions => {
                return Err("Cannot archive rss://subscriptions directly; pass a feed URL".to_string());
            }
        };
        let settings = self.load_agent_settings(ctx);
        let store = self.open_agent_store(ctx, &settings);
        let (mut feed, entries) = if let Some(cached) = store.load_feed_and_entries(&feed_url)? {
            cached
        } else if ctx.is_sandboxed && !is_loopback_url(&feed_url) {
            return Err(format!(
                "RSS feed '{feed_url}' is not cached locally (sandboxed mode)"
            ));
        } else {
            let client = self.build_agent_client(ctx, &settings);
            let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
            let target = feed_url.clone();
            run_agent_async_blocking(async move { client.fetch_feed(&target, &ua).await })?
                .map_err(|e| e.to_string())?
        };

        feed.is_archived = true;
        store.save_feed_and_entries(&feed, &entries)?;
        store.set_feed_archive_flags(&feed.url, true, feed.is_full_media)?;

        let host = url::Url::parse(&feed.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "rss".to_string());

        Ok(AgentArchiveEntry {
            plugin_id: RSS_PLUGIN_ID.to_string(),
            site: "rss".to_string(),
            container: host,
            thread_id: feed.url.clone(),
            url: feed.url,
            title: feed.title,
            author: None,
            timestamp_unix: feed.last_fetched_ts.unwrap_or(0),
            replies_count: entries.len() as u64,
            is_full_media_archived: feed.is_full_media,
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
        store.delete_feed_archive(thread_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_bridge_client_honors_ctx_proxy_policy() {
        let sandbox = scry_core::TestSandbox::new("rss_agent_bridge_proxy");
        let ops = RssAgentOps::new(RssSettings::default());
        let profile =
            scry_plugin_sdk::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let mut ctx = profile.plugin_context("rss");
        let valid_manual = scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        ctx.proxy_policy = valid_manual.clone();
        let client = ops.build_agent_client(&ctx, &RssSettings::default());
        assert_eq!(client.proxy_policy(), valid_manual);

        let invalid_manual =
            scry_core::ProxyPolicy::manual("ftp://alice:s3cr3tAgentPass@proxy.local:8080", "");
        ctx.proxy_policy = invalid_manual;
        let bad_client = ops.build_agent_client(&ctx, &RssSettings::default());
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let err = rt
            .block_on(bad_client.fetch_feed("http://127.0.0.1:1/feed.xml", "scry-test"))
            .expect_err("invalid manual proxy must fail closed");
        let msg = err.to_string();
        assert!(
            !msg.contains("s3cr3tAgentPass"),
            "error must redact proxy password: {msg}"
        );
    }
}
