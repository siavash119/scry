//! [`RssCore`], [`RssTabSession`] (aliased as [`RssState`]), [`RssMessage`], and [`PluginCore`]
//! implementation for `scry-plugin-rss`.

pub mod agent_bridge;
pub mod card_spec;
mod keybinds;
pub mod page_spec;
pub mod settings_spec;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use scry_core::{
    ArchiveSettings, ArchiveToggleEffect, CardMediaTileKind, CardWidthMode, CustomColors, FeedItem,
    FeedMediaAttachment, FeedMediaLayout, MediaKey, NavAction, PluginCliSubcommand,
    PluginKeybindSpec, PluginTabStore, RetentionPolicy, ScreenshotCaptureScope,
    ScreenshotFilenameContext, TabId, ThreadArchiveState, VirtualStream,
};
use scry_plugin_sdk::plugin::{
    CrossUrlMode, CrossUrlRequest, PluginAgentOps, PluginCore, PluginEvent, PluginHeaderContext,
    PluginOutcome, PluginSnapshot, PluginStateRef, PluginTask, PluginUpdateContext,
    PreparedStreamScreenshot, SearchStatus,
};
use scry_plugin_sdk::{
    ArchiveSettingsAction, ArchiveSettingsDrafts, FileDialogRequest, PluginContext,
    PluginHeaderAction, PluginRouteMeta, PluginSettingsSection, ScrollAlignMode, ScrollIntent,
    ScrollOp, ScrollSlot, SettingsSectionSpec, SettingsStatus, StreamScrollerKind,
    format_post_timestamp, run_agent_async_blocking,
};

use crate::client::{RssClient, RssClientError};
use crate::model::opml::{export_opml, parse_opml};
use crate::model::{FeedSubscription, RssEntry, RssFeed, RssRoute, RssSettings};
use crate::store::{RssStore, RssStoreStats};

use agent_bridge::RssAgentOps;
use settings_spec::rss_settings_sections;

pub const RSS_PLUGIN_ID: &str = "rss";

/// Builds the canonical [`ScreenshotFilenameContext`] for an RSS feed or article capture
/// (shared between interactive GUI screenshots and headless CLI screenshots).
pub fn build_screenshot_filename_context(
    route: &RssRoute,
    title: String,
    full_article: bool,
    scope: ScreenshotCaptureScope,
    captured_entries: &[RssEntry],
) -> ScreenshotFilenameContext {
    let item_ids: Vec<u64> = captured_entries.iter().map(|e| e.key).collect();
    let author = captured_entries
        .iter()
        .find_map(|e| e.author.clone())
        .unwrap_or_default();

    let (site, collection, stream_slug) = match route {
        RssRoute::Subscriptions => (
            "rss".to_string(),
            "subscriptions".to_string(),
            "all".to_string(),
        ),
        RssRoute::Feed { url } => {
            let host = url::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(ToOwned::to_owned))
                .map(|h| scry_core::sanitize_filename_slug(&h))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "rss".to_string());
            let slug = scry_core::sanitize_filename_slug(&title);
            (
                host,
                "feed".to_string(),
                if slug.is_empty() {
                    "stream".to_string()
                } else {
                    slug
                },
            )
        }
        RssRoute::Article { feed_url, entry_id } => {
            let host = url::Url::parse(feed_url)
                .ok()
                .and_then(|u| u.host_str().map(ToOwned::to_owned))
                .map(|h| scry_core::sanitize_filename_slug(&h))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "rss".to_string());
            let slug = scry_core::sanitize_filename_slug(entry_id);
            (
                host,
                "article".to_string(),
                if slug.is_empty() {
                    "entry".to_string()
                } else {
                    slug
                },
            )
        }
    };

    ScreenshotFilenameContext {
        plugin: RSS_PLUGIN_ID.to_string(),
        site,
        collection,
        stream: stream_slug,
        author,
        title,
        mode: if full_article {
            "article".to_string()
        } else {
            "stream".to_string()
        },
        scope,
        item_ids,
        is_container: false,
    }
}

const RSS_CLI_SUBCOMMANDS: &[PluginCliSubcommand] = &[
    PluginCliSubcommand {
        name: "import-opml",
        args_synopsis: "<path.opml>",
        summary: "Import feed subscriptions from an OPML 1.0/2.0 file",
    },
    PluginCliSubcommand {
        name: "export-opml",
        args_synopsis: "<path.opml>",
        summary: "Export subscribed feeds to an OPML 2.0 file",
    },
    PluginCliSubcommand {
        name: "download",
        args_synopsis: "<feed_url>",
        summary: "Fetch and archive an RSS/Atom/JSON Feed into local SQLite storage",
    },
    PluginCliSubcommand {
        name: "subscriptions",
        args_synopsis: "",
        summary: "List all subscribed RSS/Atom/JSON feeds",
    },
    PluginCliSubcommand {
        name: "screenshot",
        args_synopsis: "<URL> [--posts <IDS>] [--width <PX>] [-o <PATH>] [--clipboard]",
        summary: "Render an RSS/Atom/JSON Feed or article to a chrome-free PNG screenshot",
    },
];

/// Classifies an RSS entry media URL as [`CardMediaTileKind::Gif`] or [`CardMediaTileKind::Image`].
pub fn rss_media_tile_kind(url: &str) -> CardMediaTileKind {
    let lower = url.to_ascii_lowercase();
    let path_only = lower
        .split(['?', '#'])
        .next()
        .unwrap_or(lower.as_str());
    if path_only.ends_with(".gif") || lower.contains("format=gif") {
        CardMediaTileKind::Gif
    } else {
        CardMediaTileKind::Image
    }
}

/// Per-tab state owned by [`RssCore`] for an open [`RssRoute`].
#[derive(Debug, Clone)]
pub struct RssTabSession {
    pub route: RssRoute,
    pub feed: Option<RssFeed>,
    pub entries: Vec<RssEntry>,
    pub subscriptions: Vec<FeedSubscription>,
    pub archive_state: ThreadArchiveState,
    pub full_media_inflight: usize,
    pub archived_media_urls: HashSet<String>,
    pub last_refreshed_unix: Option<i64>,
    pub loading: bool,
    pub error_message: Option<String>,
    pub unread_only: bool,
    pub filter_query: String,
    pub search_query: String,
    pub search_matches: Vec<usize>,
    pub search_cursor: Option<usize>,
    pub downloaded_media: HashMap<String, MediaKey>,
    pub stream: VirtualStream<String>,
}

/// Type alias matching the plugin spec naming convention.
pub type RssState = RssTabSession;

/// Toolkit-free offscreen capture snapshot for an [`RssCore`] stream or CLI screenshot job.
#[derive(Debug, Clone)]
pub struct RssScreenshotJob {
    pub tab_id: TabId,
    pub tab_state: RssTabSession,
    pub captured_entries: Vec<RssEntry>,
    pub settings: RssSettings,
    pub full_article: bool,
    pub is_private: bool,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
}

impl RssScreenshotJob {
    /// Projects this job into the canonical [`scry_core::StandardScreenshotJob`] rendered by
    /// `standard_screenshot_renderer()`.
    pub fn to_standard_screenshot_job(&self) -> scry_core::StandardScreenshotJob {
        let width_mode = if self.full_article {
            CardWidthMode::Expand
        } else {
            self.settings.card_width_mode
        };
        let max_card_w = self.settings.max_card_width;
        let cards = self
            .captured_entries
            .iter()
            .enumerate()
            .map(|(idx, entry)| {
                crate::core::page_spec::project_rss_entry_card_spec(
                    self.tab_id,
                    idx,
                    entry,
                    &self.tab_state,
                    width_mode,
                    max_card_w,
                    self.timestamp_display_mode,
                    false,
                    false,
                    self.full_article,
                    true,
                )
                .into_unit()
            })
            .collect();
        scry_core::StandardScreenshotJob {
            plugin_prefix: "rss",
            cards,
            max_visual_depth: 0,
            width_mode,
            max_card_width: max_card_w as f32,
            render_width: self.render_width.max(240.0),
            font_scale: self.font_scale.clamp(0.5, 3.0),
            crop_to_content_width: self.crop_to_content_width,
            effective_theme: self.effective_theme.clone(),
        }
    }
}

impl Default for RssTabSession {
    fn default() -> Self {
        Self::new(RssRoute::Subscriptions, false)
    }
}

impl RssTabSession {
    pub fn new(route: RssRoute, unread_only: bool) -> Self {
        Self {
            route,
            feed: None,
            entries: Vec::new(),
            subscriptions: Vec::new(),
            archive_state: ThreadArchiveState::new(),
            full_media_inflight: 0,
            archived_media_urls: HashSet::new(),
            last_refreshed_unix: None,
            loading: false,
            error_message: None,
            unread_only,
            filter_query: String::new(),
            search_query: String::new(),
            search_matches: Vec::new(),
            search_cursor: None,
            downloaded_media: HashMap::new(),
            stream: VirtualStream::new(),
        }
    }

    /// Returns indices into `self.entries` matching the active `unread_only` and `filter_query`,
    /// before applying `StreamSelection`'s `selected_only` filter.
    pub fn base_visible_entry_indices(&self) -> Vec<usize> {
        let q = self.filter_query.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if self.unread_only && e.is_read {
                    return false;
                }
                if !q.is_empty() {
                    let author_match = e
                        .author
                        .as_deref()
                        .is_some_and(|a| a.to_ascii_lowercase().contains(&q));
                    return e.title.to_ascii_lowercase().contains(&q)
                        || author_match
                        || e.summary.to_ascii_lowercase().contains(&q)
                        || e.content_text.to_ascii_lowercase().contains(&q);
                }
                true
            })
            .map(|(idx, _)| idx)
            .collect()
    }

    /// Returns indices into `self.entries` matching the active `unread_only`, `filter_query`,
    /// and (on `Subscriptions` / `Feed` streams) `StreamSelection`'s `selected_only` filter.
    pub fn visible_entry_indices(&self) -> Vec<usize> {
        let base = self.base_visible_entry_indices();
        if !self.stream.is_selected_only() || matches!(self.route, RssRoute::Article { .. }) {
            return base;
        }
        base.into_iter()
            .filter(|&idx| {
                self.entries
                    .get(idx)
                    .is_some_and(|e| self.stream.is_card_selected(e.key))
            })
            .collect()
    }

    /// Returns the currently focused visible [`RssEntry`], if any.
    pub fn focused_entry(&self) -> Option<&RssEntry> {
        let visible = self.visible_entry_indices();
        let idx = *visible.get(self.stream.focused_idx)?;
        self.entries.get(idx)
    }

    /// Returns the [`MediaKey`] cached in memory/disk for a downloaded media URL, if ready.
    pub fn media_key_for_url(&self, url: &str) -> Option<MediaKey> {
        self.downloaded_media.get(url).cloned()
    }

    /// Returns `true` when at least one entry in this tab has a media URL not yet archived locally.
    pub fn has_missing_archive_media(&self) -> bool {
        self.entries.iter().any(|e| {
            e.media_url
                .as_ref()
                .is_some_and(|u| !self.archived_media_urls.contains(u))
        })
    }

    /// Formats `last_refreshed_unix` for toolbar pill display.
    pub fn formatted_refreshed_pill(
        &self,
        mode: scry_core::TimestampDisplayMode,
    ) -> Option<String> {
        let ts = self.last_refreshed_unix?;
        if ts <= 0 {
            return None;
        }
        Some(format!(
            "Updated {}",
            format_post_timestamp(ts, mode, None)
        ))
    }
}

/// Messages processed by [`RssCore::update`].
#[derive(Debug, Clone)]
pub struct RssCacheHydrated {
    pub tab_id: TabId,
    pub route: RssRoute,
    pub cached: Option<(RssFeed, Vec<RssEntry>)>,
    pub downloaded_media: HashMap<String, MediaKey>,
    pub archived_media_urls: HashSet<String>,
}

#[derive(Debug, Clone)]
pub struct RssSubscriptionsLoaded {
    pub tab_id: TabId,
    pub subscriptions: Vec<FeedSubscription>,
    pub entries: Vec<RssEntry>,
    pub downloaded_media: HashMap<String, MediaKey>,
    pub archived_media_urls: HashSet<String>,
}

#[derive(Debug, Clone)]
pub enum RssMessage {
    Noop,
    RefreshTab(TabId),
    FeedFetched {
        tab_id: TabId,
        route: RssRoute,
        result: Box<Result<(RssFeed, Vec<RssEntry>), RssClientError>>,
    },
    SubscriptionsLoaded(Box<RssSubscriptionsLoaded>),
    CacheHydrated(Box<RssCacheHydrated>),
    ToggleEntryRead {
        tab_id: TabId,
        feed_url: String,
        entry_id: String,
    },
    MarkFeedAllRead(TabId),
    ToggleUnreadOnly(TabId),
    SetFilterQuery {
        tab_id: TabId,
        query: String,
    },
    SubscribeCurrentFeed(TabId),
    UnsubscribeFeed {
        tab_id: TabId,
        feed_url: String,
    },
    OpenArticle {
        tab_id: TabId,
        feed_url: String,
        entry_id: String,
    },
    OpenFeed {
        tab_id: TabId,
        url: String,
    },
    FocusEntry {
        tab_id: TabId,
        index: usize,
    },
    ToggleEntrySelection {
        tab_id: TabId,
        entry_key: u64,
    },
    ClearEntrySelection(TabId),
    ToggleSelectedOnly(TabId),
    SyncViewport {
        tab_id: TabId,
        scroll_y: f32,
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
    },
    ToggleMediaExpand {
        tab_id: TabId,
        entry_key: u64,
    },
    ToggleMediaZoom {
        tab_id: TabId,
        entry_key: u64,
    },
    OpenExternalUrl {
        tab_id: TabId,
        url: String,
    },
    ToggleArchiveFeed(TabId),
    ArchiveFeedFullMedia(TabId),
    ArchiveMediaPersisted {
        tab_id: TabId,
        url: String,
        persisted_path: Option<PathBuf>,
    },
    StoreStatsLoaded {
        stats_gen: u64,
        stats: RssStoreStats,
    },
    PruneRollingCache,
    // Settings messages
    SetStorageDirText(String),
    ResetStorageDir,
    ToggleShowUnreadOnlyDefault(bool),
    SetCardWidthMode(CardWidthMode),
    SetMaxCardWidthInput(String),
    CommitMaxCardWidthInput,
    StepMaxCardWidth(i32),
    SetMaxCardWidth(u32),
    StepAutoRefreshMinutes(i32),
    SetAutoRefreshMinutes(u32),
    ArchiveSettings(ArchiveSettingsAction),
    CardLayoutSettings(scry_plugin_sdk::CardLayoutSettingsAction),
    RequestImportOpmlDialog,
    RequestExportOpmlDialog,
    ImportOpmlFromPath(Option<PathBuf>),
    ExportOpmlToPath(Option<PathBuf>),
    OpmlImportCompleted(Result<(usize, usize), String>),
    OpmlExportCompleted(Result<(usize, PathBuf), String>),
    LinkEmbedAction {
        tab_id: TabId,
        action: scry_plugin_sdk::LinkEmbedAction,
    },
    LinkEmbedResolved(scry_plugin_sdk::LinkEmbedResolvedEvent),
}

/// Toolkit-independent headless core for `scry-plugin-rss`.
pub struct RssCore {
    pub settings: RssSettings,
    pub store_coord: scry_plugin_sdk::StoreCoordinator<RssStore>,
    pub client: RssClient,
    pub global_archive: ArchiveSettings,
    pub global_card_layout: scry_core::CardLayoutSettings,
    pub archive_drafts: ArchiveSettingsDrafts,
    pub max_card_width_draft: String,
    pub cached_store_stats: RssStoreStats,
    pub default_session: RssTabSession,
    default_data_dir: PathBuf,
    rolling_cache_dir: PathBuf,
    saved_media_dir: PathBuf,
    default_saved_media_dir: PathBuf,
    shell_user_agent: Option<String>,
    pub is_sandboxed: bool,
    pub pending_open_tab_focus: std::collections::HashMap<TabId, u64>,
    pub link_embeds: scry_plugin_sdk::PluginLinkEmbedHost,
}

impl Default for RssCore {
    fn default() -> Self {
        Self::new()
    }
}

impl RssCore {
    pub fn new() -> Self {
        let settings = RssSettings::default();
        let default_dir = std::env::temp_dir().join("scry-rss-uninit");
        let global_archive = ArchiveSettings::default();
        let archive_drafts = ArchiveSettingsDrafts::from_settings(settings.archive_override.settings);
        let max_card_width_draft = settings.max_card_width.to_string();
        let client = RssClient::new(settings.request_min_interval_ms, false);
        Self {
            settings,
            store_coord: scry_plugin_sdk::StoreCoordinator::new(RssStore::new(default_dir.clone())),
            client,
            global_archive,
            global_card_layout: scry_core::CardLayoutSettings::default(),
            archive_drafts,
            max_card_width_draft,
            cached_store_stats: RssStoreStats::default(),
            default_session: RssTabSession::default(),
            default_data_dir: default_dir.clone(),
            rolling_cache_dir: default_dir.join("rolling_media"),
            saved_media_dir: default_dir.join("saved_media"),
            default_saved_media_dir: default_dir.join("saved_media"),
            shell_user_agent: None,
            is_sandboxed: false,
            pending_open_tab_focus: std::collections::HashMap::new(),
            link_embeds: scry_plugin_sdk::PluginLinkEmbedHost::new(),
        }
    }

    fn push_task(tasks: &mut PluginTask<RssMessage>, task: PluginTask<RssMessage>) {
        let prev = std::mem::replace(tasks, PluginTask::none());
        *tasks = PluginTask::batch([prev, task]);
    }

    pub(crate) fn schedule_autoload_link_embeds_for_tab(
        &mut self,
        tab_id: TabId,
        is_private: bool,
        sess: &RssTabSession,
    ) -> PluginTask<RssMessage> {
        if self.link_embeds.effective_mode(is_private) != scry_core::LinkEmbedMode::AutoLoad {
            return PluginTask::none();
        }
        let mut keys = Vec::new();
        if matches!(sess.route, RssRoute::Article { .. }) {
            if let Some(entry) = sess.entries.first() {
                for (k, _) in scry_core::extract_embed_keys_from_text(entry.body_text()) {
                    keys.push(k);
                }
            }
        } else {
            for entry_idx in sess.visible_entry_indices() {
                if let Some(entry) = sess.entries.get(entry_idx) {
                    let snippet = crate::core::card_spec::entry_snippet(entry, 320);
                    for (k, _) in scry_core::extract_embed_keys_from_text(&snippet) {
                        keys.push(k);
                    }
                }
            }
        }
        self.link_embeds.schedule_autoload_for_keys(
            tab_id,
            is_private,
            keys,
            RssMessage::LinkEmbedResolved,
        )
    }

    pub fn effective_archive(&self) -> ArchiveSettings {
        self.settings
            .archive_override
            .resolve(self.global_archive)
    }

    pub fn effective_user_agent(&self) -> String {
        self.settings
            .effective_user_agent(self.shell_user_agent.as_deref())
    }

    fn sync_archive_drafts(&mut self) {
        self.archive_drafts
            .sync_from(self.settings.archive_override.settings);
    }

    fn sync_flat_archive_fields(&mut self) {
        let eff = self.effective_archive();
        self.settings.retention_policy = eff.retention_policy;
        self.settings.rolling_cache_max_age_days = eff.rolling_max_age_days;
        self.settings.rolling_cache_max_mb = eff.rolling_max_size_mib;
    }

    pub fn store(&self) -> &RssStore {
        self.store_coord.store()
    }

    fn refresh_store_path(&mut self) {
        let root = self
            .settings
            .storage_directory
            .clone()
            .unwrap_or_else(|| self.default_data_dir.clone());
        self.store_coord
            .replace_store(RssStore::new_with_rolling_dir(
                root,
                self.rolling_cache_dir.clone(),
            ));
    }

    fn spawn_refresh_store_stats(&mut self) -> PluginTask<RssMessage> {
        self.store_coord.spawn_stats(
            |store| store.stats(),
            |stats_gen, stats| RssMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    fn spawn_fetch_feed(&self, tab_id: TabId, route: RssRoute, feed_url: String) -> PluginTask<RssMessage> {
        let client = self.client.clone();
        let ua = self.effective_user_agent();
        PluginTask::future(async move {
            let result = Box::new(client.fetch_feed(&feed_url, &ua).await);
            RssMessage::FeedFetched {
                tab_id,
                route,
                result,
            }
        })
    }

    fn spawn_load_subscriptions(&self, tab_id: TabId, unread_only: bool) -> PluginTask<RssMessage> {
        let store = self.store().clone();
        PluginTask::future(async move {
            let (subscriptions, entries, downloaded_media, archived_media_urls) =
                tokio::task::spawn_blocking(move || {
                    let subs = store.list_subscriptions().unwrap_or_default();
                    let entries = store
                        .load_all_subscribed_entries(unread_only, 500)
                        .unwrap_or_default();
                    let mut downloaded = HashMap::new();
                    let mut archived = HashSet::new();
                    scry_plugin_sdk::media_hydration::seed_persisted_disk_media_urls(
                        false,
                        entries.iter().filter_map(|e| e.media_url.as_deref()),
                        |u| store.media_path_for_url(u),
                        |u| store.rolling_media_path_for_url(u),
                        &mut downloaded,
                        &mut archived,
                    );
                    (subs, entries, downloaded, archived)
                })
                .await
                .unwrap_or_else(|_| (Vec::new(), Vec::new(), HashMap::new(), HashSet::new()));
            RssMessage::SubscriptionsLoaded(Box::new(RssSubscriptionsLoaded {
                tab_id,
                subscriptions,
                entries,
                downloaded_media,
                archived_media_urls,
            }))
        })
    }

    fn seed_persisted_entry_media(
        &self,
        is_private: bool,
        sess: &mut RssTabSession,
        entries: &[RssEntry],
    ) {
        scry_plugin_sdk::media_hydration::seed_persisted_disk_media_urls(
            is_private,
            entries.iter().filter_map(|e| e.media_url.as_deref()),
            |u| self.store().media_path_for_url(u),
            |u| self.store().rolling_media_path_for_url(u),
            &mut sess.downloaded_media,
            &mut sess.archived_media_urls,
        );
    }

    fn spawn_cache_hydration(
        &self,
        tab_id: TabId,
        route: RssRoute,
        feed_url: String,
        entry_id_filter: Option<String>,
    ) -> PluginTask<RssMessage> {
        let store = self.store().clone();
        PluginTask::future(async move {
            let (cached, downloaded_media, archived_media_urls) =
                tokio::task::spawn_blocking(move || {
                    let mut downloaded = HashMap::new();
                    let mut archived = HashSet::new();
                    let cached = store
                        .load_feed_and_entries(&feed_url)
                        .ok()
                        .flatten()
                        .map(|(feed, entries)| {
                            let entries = match entry_id_filter {
                                Some(ref target_id) => entries
                                    .into_iter()
                                    .filter(|e| e.entry_id == *target_id)
                                    .collect(),
                                None => entries,
                            };
                            scry_plugin_sdk::media_hydration::seed_persisted_disk_media_urls(
                                false,
                                entries.iter().filter_map(|e| e.media_url.as_deref()),
                                |u| store.media_path_for_url(u),
                                |u| store.rolling_media_path_for_url(u),
                                &mut downloaded,
                                &mut archived,
                            );
                            (feed, entries)
                        });
                    (cached, downloaded, archived)
                })
                .await
                .unwrap_or_else(|_| (None, HashMap::new(), HashSet::new()));
            RssMessage::CacheHydrated(Box::new(RssCacheHydrated {
                tab_id,
                route,
                cached,
                downloaded_media,
                archived_media_urls,
            }))
        })
    }

    fn load_route_for_tab(
        &self,
        tab_id: TabId,
        route: &RssRoute,
        state: &mut PluginStateRef<'_, RssRoute, RssTabSession>,
        is_private: bool,
        force_remote: bool,
    ) -> PluginTask<RssMessage> {
        let unread_default = self.settings.show_unread_only_default;
        let sess = state.tab_or_default(tab_id, is_private);
        if sess.route != *route {
            *sess = RssTabSession::new(route.clone(), unread_default);
        }
        sess.error_message = None;

        match route {
            RssRoute::Subscriptions => {
                if is_private {
                    // PrivateTab: never read/write persistent SQLite subscriptions.
                    sess.loading = false;
                    PluginTask::none()
                } else {
                    sess.loading = true;
                    self.spawn_load_subscriptions(tab_id, sess.unread_only)
                }
            }
            RssRoute::Feed { url } => {
                sess.loading = true;
                if !force_remote && !is_private {
                    return self.spawn_cache_hydration(tab_id, route.clone(), url.clone(), None);
                }
                self.spawn_fetch_feed(tab_id, route.clone(), url.clone())
            }
            RssRoute::Article { feed_url, entry_id } => {
                sess.loading = true;
                if !force_remote && !is_private {
                    return self.spawn_cache_hydration(
                        tab_id,
                        route.clone(),
                        feed_url.clone(),
                        Some(entry_id.clone()),
                    );
                }
                self.spawn_fetch_feed(tab_id, route.clone(), feed_url.clone())
            }
        }
    }

    /// Projects visible entries of `tab_id` into [`scry_core::FeedItem`]s for `UnifiedFeed`.
    pub fn feed_items_for_tab(
        &self,
        tab_id: TabId,
        sess: &RssTabSession,
    ) -> Vec<FeedItem> {
        let source_label = sess
            .feed
            .as_ref()
            .map(|f| f.title.clone())
            .unwrap_or_else(|| sess.route.default_title());

        sess.visible_entry_indices()
            .into_iter()
            .filter_map(|idx| sess.entries.get(idx))
            .map(|entry| {
                let ts = entry.published_ts.unwrap_or(0);
                let ts_display = if ts > 0 {
                    format_post_timestamp(ts, scry_core::TimestampDisplayMode::SystemTime, None)
                } else {
                    String::new()
                };
                let media: Vec<FeedMediaAttachment> = entry
                    .media_url
                    .as_ref()
                    .map(|url| {
                        let key = sess.media_key_for_url(url);
                        vec![FeedMediaAttachment {
                            thumbnail: key.clone(),
                            full_media: key,
                            kind: rss_media_tile_kind(url),
                            external_url: Some(url.clone()),
                            ..FeedMediaAttachment::default()
                        }]
                    })
                    .unwrap_or_default();
                let target_url = entry.link.clone().unwrap_or_else(|| {
                    RssRoute::Article {
                        feed_url: entry.feed_url.clone(),
                        entry_id: entry.entry_id.clone(),
                    }
                    .canonical_url()
                });
                let body = entry.body_text();
                let body_summary = if body.chars().count() > 500 {
                    let truncated: String = body.chars().take(500).collect();
                    format!("{truncated}…")
                } else {
                    body.to_string()
                };
                FeedItem {
                    id: format!("rss:{}:{}", entry.feed_url, entry.entry_id),
                    plugin_id: RSS_PLUGIN_ID.to_string(),
                    plugin_badge: "RSS".to_string(),
                    source_tab_id: tab_id,
                    source_label: source_label.clone(),
                    author: entry.author.clone(),
                    title: Some(entry.title.clone()),
                    body_summary,
                    timestamp_unix: ts,
                    timestamp_display: ts_display,
                    media_layout: FeedMediaLayout::PostBodyGrid,
                    media,
                    is_unread: !entry.is_read,
                    target_url,
                    ..Default::default()
                }
            })
            .collect()
    }

    pub fn resolve_file_explorer_target(&self, is_private: bool) -> Option<PathBuf> {
        if is_private {
            return None;
        }
        Some(self.store().root_dir().to_path_buf())
    }

    fn spawn_full_media_archive_downloads(
        &self,
        tab_id: TabId,
        sess: &mut RssTabSession,
    ) -> PluginTask<RssMessage> {
        let mut urls: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for entry in &sess.entries {
            if let Some(ref url) = entry.media_url
                && (url.starts_with("http://") || url.starts_with("https://"))
                && seen.insert(url.clone())
                && !sess.archived_media_urls.contains(url)
            {
                if self.store().has_persisted_media(url) {
                    sess.archived_media_urls.insert(url.clone());
                    sess.downloaded_media
                        .insert(url.clone(), MediaKey::disk(self.store().media_path_for_url(url)));
                } else {
                    urls.push(url.clone());
                }
            }
        }
        if urls.is_empty() {
            sess.archive_state.finish_full_media_download(true);
            return PluginTask::none();
        }
        let ua = self.effective_user_agent();
        let mut tasks = Vec::with_capacity(urls.len());
        for url in urls {
            sess.full_media_inflight = sess.full_media_inflight.saturating_add(1);
            let client = self.client.clone();
            let store = self.store().clone();
            let ua_clone = ua.clone();
            tasks.push(PluginTask::future(async move {
                let persisted_path = match client.fetch_media_bytes(&url, &ua_clone).await {
                    Ok(bytes) => {
                        let url_bg = url.clone();
                        tokio::task::spawn_blocking(move || {
                            store.persist_verified_media(&url_bg, &bytes).ok()
                        })
                        .await
                        .ok()
                        .flatten()
                    }
                    Err(_) => None,
                };
                RssMessage::ArchiveMediaPersisted {
                    tab_id,
                    url,
                    persisted_path,
                }
            }));
        }
        PluginTask::batch(tasks)
    }
}

fn compute_search_matches(sess: &RssTabSession, query: &str) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    sess.visible_entry_indices()
        .into_iter()
        .enumerate()
        .filter_map(|(card_idx, entry_idx)| {
            let e = sess.entries.get(entry_idx)?;
            let matched = e.title.to_ascii_lowercase().contains(&q)
                || e.author
                    .as_deref()
                    .is_some_and(|a| a.to_ascii_lowercase().contains(&q))
                || e.summary.to_ascii_lowercase().contains(&q)
                || e.content_text.to_ascii_lowercase().contains(&q);
            matched.then_some(card_idx)
        })
        .collect()
}

fn open_cli_store(ctx: &PluginContext) -> (RssSettings, RssStore) {
    let settings = std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<RssSettings>(&raw).ok())
        .unwrap_or_default();
    let root = settings
        .storage_directory
        .clone()
        .unwrap_or_else(|| ctx.plugin_data_dir.clone());
    let store = RssStore::new_with_rolling_dir(root, ctx.rolling_cache_dir.clone());
    (settings, store)
}

impl PluginCore for RssCore {
    type Route = RssRoute;
    type TabState = RssTabSession;
    type Message = RssMessage;
    type Settings = RssSettings;

    fn id(&self) -> &'static str {
        RSS_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "RSS"
    }

    fn short_display_name(&self) -> &str {
        "RSS"
    }

    fn description(&self) -> &'static str {
        "Local-first RSS 2.0, Atom 1.0, and JSON Feed 1.1 reader, OPML manager, and archiver"
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.default_data_dir = ctx.plugin_data_dir.clone();
        self.rolling_cache_dir = ctx.rolling_cache_dir.clone();
        self.saved_media_dir = ctx.saved_media_dir.clone();
        self.default_saved_media_dir = ctx.saved_media_dir.clone();
        self.is_sandboxed = ctx.is_sandboxed;
        self.shell_user_agent = Some(ctx.default_user_agent.clone());
        self.settings = settings;
        self.max_card_width_draft = self.settings.max_card_width.to_string();
        self.sync_archive_drafts();
        self.refresh_store_path();
        self.client = RssClient::new(self.settings.request_min_interval_ms, self.is_sandboxed);
        self.on_proxy_policy_changed(&ctx.proxy_policy);
        self.link_embeds.sync_from_context(ctx);
        self.spawn_refresh_store_stats()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn apply_settings(
        &mut self,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        let data_dir_changed = self.settings.storage_directory != settings.storage_directory;
        self.settings = settings;
        self.max_card_width_draft = self.settings.max_card_width.to_string();
        self.sync_archive_drafts();
        if data_dir_changed {
            self.refresh_store_path();
            self.cached_store_stats = RssStoreStats::default();
        }
        self.client
            .set_min_interval_ms(self.settings.request_min_interval_ms);
    }

    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy) {
        self.link_embeds.sync_proxy_policy(policy);
        if let Err(err) = self.client.set_proxy_policy(policy) {
            tracing::warn!(
                plugin = "rss",
                proxy = %policy.redacted_display(),
                error = %err,
                "Failed to apply live ProxyPolicy; rss client failing closed"
            );
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.global_archive = settings.archive;
        self.global_card_layout = settings.card_layout;
        self.settings
            .sync_effective_card_layout(self.global_card_layout);
        if self.settings.card_layout_override.inherit_global {
            self.max_card_width_draft = self.global_card_layout.max_card_width.to_string();
        }
        self.saved_media_dir = settings
            .saved_media_dir_override
            .clone()
            .unwrap_or_else(|| self.default_saved_media_dir.clone());
        let trimmed_ua = settings.default_user_agent.trim();
        self.shell_user_agent = (!trimmed_ua.is_empty()).then(|| trimmed_ua.to_string());
        self.link_embeds.sync_shell_settings(settings);
    }

    fn on_shell_settings_changed_with_tabs(
        &mut self,
        settings: &scry_core::ShellSettings,
        tabs: &mut PluginTabStore<Self::TabState>,
        active_tab: Option<TabId>,
    ) -> PluginTask<Self::Message> {
        self.link_embeds.sync_shell_settings(settings);
        if let Some(tid) = active_tab
            && let Some(sess) = tabs.get(tid)
        {
            let is_private = tabs.is_tab_private(tid);
            return self.schedule_autoload_link_embeds_for_tab(tid, is_private, sess);
        }
        PluginTask::none()
    }

    fn on_tab_closed(&mut self, tab_id: TabId, _is_private: bool) {
        self.link_embeds.on_tab_closed(tab_id);
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(route.canonical_url()),
            default_title: route.default_title(),
            display_type: match route {
                RssRoute::Subscriptions => "Subscriptions".to_string(),
                RssRoute::Feed { .. } => "Feed".to_string(),
                RssRoute::Article { .. } => "Article".to_string(),
            },
            icon: "📰".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        raw: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let route = RssRoute::parse_route(raw)?;
        let title = route.default_title();
        Some((
            NavAction::FocusOrOpen {
                title,
                route,
                focus: true,
            },
            PluginTask::none(),
        ))
    }

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        vec![("RSS Subscriptions".to_string(), RssRoute::Subscriptions)]
    }

    fn sidebar_header_actions(&self, _ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        vec![PluginHeaderAction {
            action_id: "open_subscriptions".to_string(),
            icon: String::new(),
            label: "RSS".to_string(),
            is_active: false,
        }]
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        vec![
            PluginKeybindSpec::tab(
                "toggle_entry_read",
                "Toggle Entry Read / Unread",
                ["m"],
                Some("RSS"),
            ),
            PluginKeybindSpec::tab(
                "toggle_unread_only",
                "Toggle Unread Only Filter",
                ["U"],
                Some("RSS"),
            ),
            PluginKeybindSpec::tab(
                "mark_all_read",
                "Mark All Feed Entries Read",
                ["R"],
                Some("RSS"),
            ),
            PluginKeybindSpec::tab(
                "toggle_subscribe",
                "Subscribe / Unsubscribe Current Feed",
                ["s"],
                Some("RSS"),
            ),
        ]
    }

    fn preferred_card_width(&self) -> Option<(CardWidthMode, f32)> {
        Some((
            self.settings.card_width_mode,
            self.settings.max_card_width as f32,
        ))
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut out = PluginOutcome::none();

        match msg {
            RssMessage::Noop => {}
            RssMessage::CacheHydrated(payload) => {
                let RssCacheHydrated {
                    tab_id,
                    route,
                    cached,
                    downloaded_media,
                    archived_media_urls,
                } = *payload;
                if let Some(sess) = state.tab_mut(tab_id)
                    && sess.route == route
                    && sess.feed.is_none()
                    && sess.entries.is_empty()
                {
                    match &route {
                        RssRoute::Feed { url } => {
                            if let Some((feed, entries)) = cached {
                                sess.archive_state = ThreadArchiveState {
                                    is_archived: feed.is_archived,
                                    is_full_media_archived: feed.is_full_media,
                                    full_media_downloading: false,
                                    explicitly_unarchived: false,
                                };
                                sess.last_refreshed_unix = feed.last_fetched_ts;
                                sess.feed = Some(feed);
                                sess.downloaded_media.extend(downloaded_media);
                                sess.archived_media_urls.extend(archived_media_urls);
                                sess.entries = entries;
                                sess.loading = false;
                            } else {
                                sess.loading = true;
                                out.tasks =
                                    self.spawn_fetch_feed(tab_id, route.clone(), url.clone());
                            }
                        }
                        RssRoute::Article { feed_url, .. } => {
                            let mut hydrated = false;
                            if let Some((feed, filtered)) = cached {
                                sess.feed = Some(feed);
                                if !filtered.is_empty() {
                                    sess.downloaded_media.extend(downloaded_media);
                                    sess.archived_media_urls.extend(archived_media_urls);
                                    sess.entries = filtered;
                                    sess.loading = false;
                                    hydrated = true;
                                }
                            }
                            if !hydrated {
                                sess.loading = true;
                                out.tasks = self.spawn_fetch_feed(
                                    tab_id,
                                    route.clone(),
                                    feed_url.clone(),
                                );
                            }
                        }
                        RssRoute::Subscriptions => {}
                    }
                }
                if let Some(sess) = state.tab(tab_id) {
                    let is_priv = state.is_tab_private(tab_id);
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_priv, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            RssMessage::LinkEmbedAction { tab_id, action } => {
                let is_priv = state.is_tab_private(tab_id);
                let task = self.link_embeds.handle_action(
                    tab_id,
                    is_priv,
                    action,
                    state.media,
                    &mut out,
                    RssMessage::LinkEmbedResolved,
                );
                Self::push_task(&mut out.tasks, task);
            }
            RssMessage::LinkEmbedResolved(ev) => {
                if state.tab(ev.tab_id).is_some() {
                    self.link_embeds.handle_resolved(ev, state.media);
                }
            }
            RssMessage::RefreshTab(tab_id) => {
                if state.tab(tab_id).is_some_and(|s| s.loading) {
                    return out;
                }
                let is_priv = state.is_tab_private(tab_id);
                if let Some(route) = state.route(tab_id).cloned() {
                    out.tasks = self.load_route_for_tab(tab_id, &route, &mut state, is_priv, true);
                }
            }
            RssMessage::FeedFetched {
                tab_id,
                route,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let effective_archive = self.effective_archive();
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.loading = false;
                match *result {
                    Ok((feed, entries)) => {
                        sess.route = route.clone();
                        sess.error_message = None;
                        let feed_title = feed.title.clone();
                        let now = chrono::Utc::now().timestamp();
                        sess.last_refreshed_unix = Some(now);
                        if let RssRoute::Article { ref entry_id, .. } = route {
                            sess.entries = entries
                                .iter()
                                .filter(|e| e.entry_id == *entry_id)
                                .cloned()
                                .collect();
                        } else {
                            sess.entries = entries.clone();
                        }
                        sess.feed = Some(feed.clone());
                        if !is_priv {
                            let entries_snap = sess.entries.clone();
                            self.seed_persisted_entry_media(is_priv, sess, &entries_snap);
                        }

                        // Strict PrivateTab zero-disk-write isolation:
                        if !is_priv {
                            let should_persist = match effective_archive.retention_policy {
                                RetentionPolicy::ArchiveEverything => true,
                                RetentionPolicy::RollingWithArchived => true,
                                RetentionPolicy::ArchivedOnly => sess.archive_state.is_archived,
                            };
                            if should_persist {
                                let mut to_save = feed;
                                if effective_archive.retention_policy
                                    == RetentionPolicy::ArchiveEverything
                                {
                                    to_save.is_archived = true;
                                    sess.archive_state.is_archived = true;
                                }
                                out.tasks = self.store_coord.spawn_stats(
                                    move |store| {
                                        if let Err(e) =
                                            store.save_feed_and_entries(&to_save, &entries)
                                        {
                                            tracing::warn!(
                                                target: "scry::rss",
                                                "Failed to save RSS feed: {e}"
                                            );
                                        }
                                        let _ = store.prune_rolling_cache(effective_archive, now);
                                        store.stats()
                                    },
                                    |stats_gen, stats| RssMessage::StoreStatsLoaded {
                                        stats_gen,
                                        stats,
                                    },
                                );
                            }
                        }

                        if !feed_title.trim().is_empty() {
                            out.title_updates.push((tab_id, feed_title));
                        }
                    }
                    Err(err) => {
                        sess.error_message = Some(err.to_string());
                    }
                }
                if let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_priv, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            RssMessage::SubscriptionsLoaded(payload) => {
                let RssSubscriptionsLoaded {
                    tab_id,
                    subscriptions,
                    entries,
                    downloaded_media,
                    archived_media_urls,
                } = *payload;
                let is_priv = state.is_tab_private(tab_id);
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.loading = false;
                sess.subscriptions = subscriptions;
                if !is_priv {
                    sess.downloaded_media.extend(downloaded_media);
                    sess.archived_media_urls.extend(archived_media_urls);
                }
                sess.entries = entries;
                if let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_priv, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            RssMessage::ToggleEntryRead {
                tab_id,
                feed_url,
                entry_id,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(entry) = sess
                        .entries
                        .iter_mut()
                        .find(|e| e.feed_url == feed_url && e.entry_id == entry_id)
                {
                    entry.is_read = !entry.is_read;
                    let new_read = entry.is_read;
                    if !is_priv {
                        out.tasks = self.store_coord.spawn_stats(
                            move |store| {
                                let _ = store.set_entry_read(&feed_url, &entry_id, new_read);
                                store.stats()
                            },
                            |stats_gen, stats| RssMessage::StoreStatsLoaded { stats_gen, stats },
                        );
                    }
                }
            }
            RssMessage::MarkFeedAllRead(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id) {
                    let mut feed_urls: Vec<String> = Vec::new();
                    if let Some(feed) = sess.feed.as_ref() {
                        feed_urls.push(feed.url.clone());
                    } else {
                        let mut seen = std::collections::HashSet::new();
                        for entry in &sess.entries {
                            if seen.insert(entry.feed_url.clone()) {
                                feed_urls.push(entry.feed_url.clone());
                            }
                        }
                    }
                    for entry in &mut sess.entries {
                        entry.is_read = true;
                    }
                    if !is_priv && !feed_urls.is_empty() {
                        out.tasks = self.store_coord.spawn_stats(
                            move |store| {
                                for url in &feed_urls {
                                    let _ = store.mark_feed_all_read(url);
                                }
                                store.stats()
                            },
                            |stats_gen, stats| RssMessage::StoreStatsLoaded { stats_gen, stats },
                        );
                    }
                }
            }
            RssMessage::ToggleUnreadOnly(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.unread_only = !sess.unread_only;
                if sess.route == RssRoute::Subscriptions && !is_priv {
                    let unread = sess.unread_only;
                    out.tasks = self.spawn_load_subscriptions(tab_id, unread);
                }
            }
            RssMessage::SetFilterQuery { tab_id, query } => {
                let is_priv = state.is_tab_private(tab_id);
                state.tab_or_default(tab_id, is_priv).filter_query = query;
            }
            RssMessage::SubscribeCurrentFeed(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if !is_priv
                    && let Some(sess) = state.tab(tab_id)
                    && let Some(feed) = sess.feed.clone()
                {
                    let sub = FeedSubscription {
                        feed_url: feed.url,
                        title: feed.title,
                        site_url: feed.site_url,
                        category: None,
                        last_fetched_ts: feed.last_fetched_ts,
                        etag: feed.etag,
                        last_modified: feed.last_modified,
                    };
                    out.tasks = self.store_coord.spawn_stats(
                        move |store| {
                            let _ = store.upsert_subscription(&sub);
                            store.stats()
                        },
                        |stats_gen, stats| RssMessage::StoreStatsLoaded { stats_gen, stats },
                    );
                }
            }
            RssMessage::UnsubscribeFeed { tab_id, feed_url } => {
                let is_priv = state.is_tab_private(tab_id);
                if !is_priv {
                    if let Some(sess) = state.tab_mut(tab_id) {
                        sess.subscriptions.retain(|s| s.feed_url != feed_url);
                    }
                    out.tasks = self.store_coord.spawn_stats(
                        move |store| {
                            let _ = store.remove_subscription(&feed_url);
                            store.stats()
                        },
                        |stats_gen, stats| RssMessage::StoreStatsLoaded { stats_gen, stats },
                    );
                }
            }
            RssMessage::OpenArticle {
                tab_id,
                feed_url,
                entry_id,
            } => {
                let route = RssRoute::Article { feed_url, entry_id };
                let title = route.default_title();
                out.nav_actions
                    .push((Some(tab_id), NavAction::OpenNew { title, route }));
            }
            RssMessage::OpenFeed { tab_id, url } => {
                let route = RssRoute::Feed { url };
                let title = route.default_title();
                out.nav_actions.push((
                    Some(tab_id),
                    NavAction::FocusOrOpen {
                        title,
                        route,
                        focus: true,
                    },
                ));
            }
            RssMessage::FocusEntry { tab_id, index } => {
                let is_priv = state.is_tab_private(tab_id);
                let sess = state.tab_or_default(tab_id, is_priv);
                let vis_len = sess.visible_entry_indices().len();
                if vis_len > 0 {
                    sess.stream.focused_idx = index.min(vis_len - 1);
                }
            }
            RssMessage::ToggleEntrySelection { tab_id, entry_key } => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !matches!(sess.route, RssRoute::Article { .. })
                {
                    let _ = sess.stream.toggle_card_selected(entry_key);
                    let vis_len = sess.visible_entry_indices().len();
                    if vis_len > 0 {
                        sess.stream.focused_idx = sess.stream.focused_idx.min(vis_len - 1);
                    } else {
                        sess.stream.focused_idx = 0;
                    }
                }
            }
            RssMessage::ClearEntrySelection(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !matches!(sess.route, RssRoute::Article { .. })
                {
                    let _ = sess.stream.clear_selection();
                    let vis_len = sess.visible_entry_indices().len();
                    if vis_len > 0 {
                        sess.stream.focused_idx = sess.stream.focused_idx.min(vis_len - 1);
                    } else {
                        sess.stream.focused_idx = 0;
                    }
                }
            }
            RssMessage::ToggleSelectedOnly(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !matches!(sess.route, RssRoute::Article { .. })
                {
                    let _ = sess.stream.toggle_selected_only();
                    let vis_len = sess.visible_entry_indices().len();
                    if vis_len > 0 {
                        sess.stream.focused_idx = sess.stream.focused_idx.min(vis_len - 1);
                    } else {
                        sess.stream.focused_idx = 0;
                    }
                }
            }
            RssMessage::SyncViewport {
                tab_id,
                scroll_y,
                viewport_width,
                viewport_height,
                content_height,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let sess = state.tab_or_default(tab_id, is_priv);
                sess.stream.scroll_y = scroll_y.max(0.0);
                if viewport_width > 0.0 {
                    sess.stream.viewport_width = viewport_width;
                }
                if viewport_height > 0.0 {
                    sess.stream.viewport_height = viewport_height;
                }
                if content_height > 0.0 {
                    sess.stream.content_height = content_height;
                }
            }
            RssMessage::ToggleMediaExpand { tab_id, entry_key } => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(entry) = sess.entries.iter().find(|e| e.key == entry_key).cloned()
                    && let Some(ref media_url) = entry.media_url
                {
                    let is_expanded = sess.stream.toggle_media_expanded(entry_key, None);
                    if !is_expanded {
                        sess.stream.set_media_expansion_mode(
                            entry_key,
                            None,
                            scry_core::MediaExpansionMode::Thumbnail,
                        );
                    }
                    if let Some(mk) = sess.media_key_for_url(media_url) {
                        if is_expanded {
                            state.media.pin_tab_expanded(tab_id, &mk);
                        } else {
                            state.media.notify_media_collapsed(Some(tab_id), &mk);
                        }
                    }
                    out = out.with_scroll_intent(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: entry_key,
                            sub_path: None,
                            slot: ScrollSlot::for_media_attachment(0),
                            mode: ScrollAlignMode::ExpandedMedia {
                                is_expanded,
                                is_selected: true,
                            },
                        },
                    });
                }
            }
            RssMessage::ToggleMediaZoom { tab_id, entry_key } => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(entry) = sess.entries.iter().find(|e| e.key == entry_key).cloned()
                    && let Some(ref media_url) = entry.media_url
                    && rss_media_tile_kind(media_url) == CardMediaTileKind::Image
                {
                    let mode = sess.stream.toggle_media_zoom(entry_key, None);
                    if let Some(mk) = sess.media_key_for_url(media_url) {
                        if mode.is_expanded() {
                            state.media.pin_tab_expanded(tab_id, &mk);
                        } else {
                            state.media.notify_media_collapsed(Some(tab_id), &mk);
                        }
                    }
                    out = out.with_scroll_intent(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: entry_key,
                            sub_path: None,
                            slot: ScrollSlot::for_media_attachment(0),
                            mode: ScrollAlignMode::ExpandedMedia {
                                is_expanded: mode.is_full_resolution(),
                                is_selected: true,
                            },
                        },
                    });
                }
            }
            RssMessage::OpenExternalUrl { tab_id, url } => {
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: Some(tab_id),
                    url,
                    mode: CrossUrlMode::ForceExternal,
                });
            }
            RssMessage::ToggleArchiveFeed(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let effective = self.effective_archive();
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(feed) = sess.feed.clone()
                    && let Some(effect) = sess.archive_state.toggle_archive(is_priv, effective)
                {
                    let entries = sess.entries.clone();
                    let toast = match effect {
                        ArchiveToggleEffect::Archive {
                            download_full_media: true,
                        } => scry_core::TabToast::success("Archiving feed with full media..."),
                        ArchiveToggleEffect::Archive {
                            download_full_media: false,
                        } => scry_core::TabToast::success("Archived feed"),
                        ArchiveToggleEffect::DemoteToRolling
                        | ArchiveToggleEffect::RemoveFromArchive => {
                            scry_core::TabToast::info("Unarchived feed")
                        }
                    };
                    out.push_tab_toast(tab_id, toast, Some(std::time::Duration::from_secs(2)));
                    match effect {
                        ArchiveToggleEffect::Archive {
                            download_full_media,
                        } => {
                            let mut archived_feed = feed;
                            archived_feed.is_archived = true;
                            archived_feed.is_full_media = download_full_media;
                            let media_task = if download_full_media {
                                self.spawn_full_media_archive_downloads(tab_id, sess)
                            } else {
                                PluginTask::none()
                            };
                            let save_task = self.store_coord.spawn_stats(
                                move |store| {
                                    let _ =
                                        store.save_feed_and_entries(&archived_feed, &entries);
                                    let _ = store.set_feed_archive_flags(
                                        &archived_feed.url,
                                        true,
                                        download_full_media,
                                    );
                                    store.stats()
                                },
                                |stats_gen, stats| RssMessage::StoreStatsLoaded {
                                    stats_gen,
                                    stats,
                                },
                            );
                            out.tasks = PluginTask::batch(vec![save_task, media_task]);
                        }
                        ArchiveToggleEffect::DemoteToRolling => {
                            sess.archived_media_urls.clear();
                            sess.full_media_inflight = 0;
                            let url = feed.url;
                            out.tasks = self.store_coord.spawn_stats(
                                move |store| {
                                    let _ = store.set_feed_archive_flags(&url, false, false);
                                    store.stats()
                                },
                                |stats_gen, stats| RssMessage::StoreStatsLoaded {
                                    stats_gen,
                                    stats,
                                },
                            );
                        }
                        ArchiveToggleEffect::RemoveFromArchive => {
                            sess.archived_media_urls.clear();
                            sess.full_media_inflight = 0;
                            let url = feed.url;
                            out.tasks = self.store_coord.spawn_stats(
                                move |store| {
                                    let _ = store.delete_feed_archive(&url);
                                    store.stats()
                                },
                                |stats_gen, stats| RssMessage::StoreStatsLoaded {
                                    stats_gen,
                                    stats,
                                },
                            );
                        }
                    }
                }
            }
            RssMessage::ArchiveFeedFullMedia(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(mut feed) = sess.feed.clone()
                    && sess.archive_state.request_full_media(is_priv)
                {
                    feed.is_archived = true;
                    feed.is_full_media = true;
                    let entries = sess.entries.clone();
                    let media_task = self.spawn_full_media_archive_downloads(tab_id, sess);
                    let save_task = self.store_coord.spawn_stats(
                        move |store| {
                            let _ = store.save_feed_and_entries(&feed, &entries);
                            let _ = store.set_feed_archive_flags(&feed.url, true, true);
                            store.stats()
                        },
                        |stats_gen, stats| RssMessage::StoreStatsLoaded { stats_gen, stats },
                    );
                    out.tasks = PluginTask::batch(vec![save_task, media_task]);
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Archiving feed with full media..."),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            RssMessage::ArchiveMediaPersisted {
                tab_id,
                url,
                persisted_path,
            } => {
                let media_ref = state.media.shallow_static_clone();
                if let Some(sess) = state.tab_mut(tab_id) {
                    if !sess.archive_state.is_archived {
                        return PluginOutcome::none();
                    }
                    sess.full_media_inflight = sess.full_media_inflight.saturating_sub(1);
                    if let Some(path) = persisted_path
                        && path.is_file()
                    {
                        sess.archived_media_urls.insert(url.clone());
                        let disk_key = MediaKey::disk(path);
                        media_ref.invalidate_key(disk_key.clone());
                        sess.downloaded_media.insert(url, disk_key);
                    }
                    if sess.full_media_inflight == 0 {
                        let all_verified = !sess.has_missing_archive_media();
                        sess.archive_state.finish_full_media_download(all_verified);
                        out.tasks = self.spawn_refresh_store_stats();
                    }
                }
            }
            RssMessage::StoreStatsLoaded { stats_gen, stats } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                let media_ref = state.media.shallow_static_clone();
                let mut dead_keys = Vec::new();
                for (_, sess) in state.tabs.iter_live_mut() {
                    sess.downloaded_media.retain(|_, key| {
                        let alive = match key {
                            MediaKey::Disk(p) => p.is_file(),
                            MediaKey::Ephemeral(_) => true,
                        };
                        if !alive {
                            dead_keys.push(key.clone());
                        }
                        alive
                    });
                }
                for dk in dead_keys {
                    media_ref.invalidate_key(dk);
                }
            }
            RssMessage::PruneRollingCache => {
                let archive = self.effective_archive();
                let now = chrono::Utc::now().timestamp();
                out.tasks = self.store_coord.spawn_stats(
                    move |store| {
                        let _ = store.prune_rolling_cache(archive, now);
                        store.stats()
                    },
                    |stats_gen, stats| RssMessage::StoreStatsLoaded { stats_gen, stats },
                );
            }
            // Settings updates
            RssMessage::SetStorageDirText(raw) => {
                let trimmed = raw.trim();
                self.settings.storage_directory = if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                };
                self.refresh_store_path();
                out.save_settings = true;
                out.tasks = self.spawn_refresh_store_stats();
            }
            RssMessage::ResetStorageDir => {
                self.settings.storage_directory = None;
                self.refresh_store_path();
                out.save_settings = true;
                out.tasks = self.spawn_refresh_store_stats();
            }
            RssMessage::ToggleShowUnreadOnlyDefault(val) => {
                self.settings.show_unread_only_default = val;
                out.save_settings = true;
            }
            RssMessage::SetCardWidthMode(mode) => {
                self.settings.card_width_mode = mode;
                out.save_settings = true;
            }
            RssMessage::SetMaxCardWidthInput(raw) => {
                self.max_card_width_draft = raw;
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>()
                    && (parsed == 0 || parsed >= 240)
                {
                    self.settings.max_card_width = parsed;
                    out.save_settings = true;
                }
            }
            RssMessage::CommitMaxCardWidthInput => {
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>() {
                    let next = if parsed == 0 { 0 } else { parsed.max(240) };
                    self.settings.max_card_width = next;
                    self.max_card_width_draft = next.to_string();
                    out.save_settings = true;
                } else {
                    self.max_card_width_draft = self.settings.max_card_width.to_string();
                }
            }
            RssMessage::StepMaxCardWidth(delta) => {
                let cur = self.settings.max_card_width as i32;
                let next = if cur == 0 && delta > 0 {
                    240
                } else {
                    let sum = cur + delta;
                    if sum < 240 { 0 } else { sum as u32 }
                };
                self.settings.max_card_width = next;
                self.max_card_width_draft = next.to_string();
                out.save_settings = true;
            }
            RssMessage::SetMaxCardWidth(v) => {
                let next = if v == 0 { 0 } else { v.max(240) };
                self.settings.max_card_width = next;
                self.max_card_width_draft = next.to_string();
                out.save_settings = true;
            }
            RssMessage::StepAutoRefreshMinutes(delta) => {
                let next = (self.settings.auto_refresh_minutes as i32 + delta).clamp(0, 1440);
                self.settings.auto_refresh_minutes = next as u32;
                out.save_settings = true;
            }
            RssMessage::SetAutoRefreshMinutes(v) => {
                self.settings.auto_refresh_minutes = v.min(1440);
                out.save_settings = true;
            }
            RssMessage::ArchiveSettings(action) => {
                if scry_plugin_sdk::apply_plugin_archive_policy(
                    &mut self.settings.archive_override,
                    &mut self.archive_drafts,
                    self.global_archive,
                    action,
                    &mut out,
                ) {
                    self.sync_flat_archive_fields();
                }
            }
            RssMessage::CardLayoutSettings(action) => {
                scry_plugin_sdk::apply_plugin_card_layout_policy(
                    &mut self.settings.card_layout_override,
                    self.global_card_layout,
                    &mut self.max_card_width_draft,
                    action,
                    &mut out,
                );
                self.settings
                    .sync_effective_card_layout(self.global_card_layout);
            }
            RssMessage::RequestImportOpmlDialog => {
                if !self.is_sandboxed {
                    out.file_dialogs.push(FileDialogRequest::open_file(
                        "Import OPML Subscriptions",
                        None,
                        "OPML / XML",
                        ["opml", "xml"],
                        RssMessage::ImportOpmlFromPath,
                    ));
                }
            }
            RssMessage::RequestExportOpmlDialog => {
                if !self.is_sandboxed {
                    out.file_dialogs.push(FileDialogRequest::save_file(
                        "Export OPML Subscriptions",
                        None,
                        "OPML",
                        ["opml", "xml"],
                        RssMessage::ExportOpmlToPath,
                    ));
                }
            }
            RssMessage::ImportOpmlFromPath(Some(path)) => {
                let store = self.store().clone();
                out.tasks = PluginTask::perform(
                    async move {
                        let job = move || -> Result<(usize, usize), String> {
                            let xml = std::fs::read_to_string(&path).map_err(|e| {
                                format!("Failed to read OPML {}: {e}", path.display())
                            })?;
                            let outlines = parse_opml(&xml);
                            let total = outlines.len();
                            let mut imported = 0usize;
                            for outline in outlines {
                                if store
                                    .upsert_subscription(&FeedSubscription {
                                        feed_url: outline.xml_url,
                                        title: outline.title,
                                        site_url: outline.html_url,
                                        category: outline.category,
                                        last_fetched_ts: None,
                                        etag: None,
                                        last_modified: None,
                                    })
                                    .is_ok()
                                {
                                    imported += 1;
                                }
                            }
                            Ok((imported, total))
                        };
                        match tokio::runtime::Handle::try_current() {
                            Ok(handle) => handle
                                .spawn_blocking(job)
                                .await
                                .map_err(|e| format!("OPML import task failed: {e}"))?,
                            Err(_) => job(),
                        }
                    },
                    RssMessage::OpmlImportCompleted,
                );
            }
            RssMessage::ImportOpmlFromPath(None) => {}
            RssMessage::OpmlImportCompleted(Ok((imported, total))) => {
                let skipped = total.saturating_sub(imported);
                let msg = if skipped == 0 {
                    format!("Imported {imported} feed(s) from OPML")
                } else {
                    format!("Imported {imported} of {total} feed(s) ({skipped} failed)")
                };
                out.settings_status = Some(SettingsStatus::Success(msg));
                let mut tasks = vec![self.spawn_refresh_store_stats()];
                for tab in state.topology().open_tabs() {
                    if !tab.is_private && matches!(tab.route, RssRoute::Subscriptions) {
                        let unread_only = state
                            .tab(tab.tab_id)
                            .map(|s| s.unread_only)
                            .unwrap_or(self.settings.show_unread_only_default);
                        tasks.push(self.spawn_load_subscriptions(tab.tab_id, unread_only));
                    }
                }
                out.tasks = PluginTask::batch(tasks);
            }
            RssMessage::OpmlImportCompleted(Err(e)) => {
                out.settings_status = Some(SettingsStatus::Error(e));
            }
            RssMessage::ExportOpmlToPath(Some(path)) => {
                let store = self.store().clone();
                out.tasks = PluginTask::perform(
                    async move {
                        let job = move || -> Result<(usize, PathBuf), String> {
                            let subs = store.list_subscriptions()?;
                            let count = subs.len();
                            let xml = export_opml(&subs);
                            scry_plugin_sdk::verified_io::write_atomic_0600(&path, xml.as_bytes())
                                .map_err(|e| {
                                    format!("Failed to write OPML {}: {e}", path.display())
                                })?;
                            Ok((count, path))
                        };
                        match tokio::runtime::Handle::try_current() {
                            Ok(handle) => handle
                                .spawn_blocking(job)
                                .await
                                .map_err(|e| format!("OPML export task failed: {e}"))?,
                            Err(_) => job(),
                        }
                    },
                    RssMessage::OpmlExportCompleted,
                );
            }
            RssMessage::ExportOpmlToPath(None) => {}
            RssMessage::OpmlExportCompleted(Ok((count, path))) => {
                let msg = format!("Exported {count} subscription(s) to {}", path.display());
                out.settings_status = Some(SettingsStatus::Success(msg.clone()));
                if let Some(tid) = ctx.active_tab {
                    out.push_tab_toast(
                        tid,
                        scry_core::TabToast::success(msg),
                        Some(std::time::Duration::from_secs(3)),
                    );
                }
            }
            RssMessage::OpmlExportCompleted(Err(e)) => {
                out.settings_status = Some(SettingsStatus::Error(e.clone()));
                if let Some(tid) = ctx.active_tab {
                    out.push_tab_toast(
                        tid,
                        scry_core::TabToast::error(e),
                        Some(std::time::Duration::from_secs(3)),
                    );
                }
            }
        }
        if !self.pending_open_tab_focus.is_empty() {
            self.pending_open_tab_focus
                .retain(|&tid, _| state.route(tid).is_some());
            let pending: Vec<(TabId, u64)> = self
                .pending_open_tab_focus
                .iter()
                .map(|(&tid, &key)| (tid, key))
                .collect();
            for (tid, item_key) in pending {
                if let Some(sess) = state.tab_mut(tid)
                    && let Some(intent) = try_focus_rss_session_item(tid, sess, item_key)
                {
                    self.pending_open_tab_focus.remove(&tid);
                    out.scroll_intents.push(intent);
                }
            }
        }

        out
    }

    fn tab_scroll_restore(
        &self,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
    ) -> Option<(scry_plugin_sdk::StreamScrollerKind, f32)> {
        state.tab(tab_id).map(|s| {
            (
                scry_plugin_sdk::StreamScrollerKind::Primary,
                s.stream.scroll_y.max(0.0),
            )
        })
    }

    fn tab_refresh_wave(
        &self,
        tab_id: TabId,
        snapshot: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> scry_core::RefreshWave {
        snapshot
            .tabs
            .get(tab_id)
            .map_or_else(scry_core::RefreshWave::default, |s| {
                scry_core::RefreshWave::from_active(s.loading)
            })
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut out = PluginOutcome::none();
        match event {
            PluginEvent::WindowResized {
                content_width,
                content_height,
                ..
            } => {
                for (_, tab) in state.tabs.iter_live_mut() {
                    tab.stream.set_viewport_size(content_width, content_height);
                }
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            }
            | PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => {
                let already_loaded = state.tab(tab_id).is_some_and(|s| {
                    s.route == route && (s.feed.is_some() || !s.entries.is_empty() || s.loading)
                });
                if !already_loaded {
                    out.tasks =
                        self.load_route_for_tab(tab_id, &route, &mut state, is_private, false);
                } else if let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            PluginEvent::AllPrivateClosed => {
                self.link_embeds.on_all_private_closed();
            }
            PluginEvent::ProfilePathsChanged(ctx) => {
                self.default_data_dir = ctx.plugin_data_dir.clone();
                self.rolling_cache_dir = ctx.rolling_cache_dir.clone();
                self.saved_media_dir = ctx.saved_media_dir.clone();
                self.default_saved_media_dir = ctx.saved_media_dir.clone();
                self.is_sandboxed = ctx.is_sandboxed;
                self.shell_user_agent = Some(ctx.default_user_agent.clone());
                self.refresh_store_path();
                self.client =
                    RssClient::new(self.settings.request_min_interval_ms, self.is_sandboxed);
                self.on_proxy_policy_changed(&ctx.proxy_policy);
                self.link_embeds.sync_profile_paths(ctx.embed_cache_dir);
                out.tasks = self.spawn_refresh_store_stats();
            }
            PluginEvent::HeaderAction(action_id) => {
                if action_id == "open_subscriptions" {
                    let route = RssRoute::Subscriptions;
                    out.nav_actions.push((
                        ctx.active_tab,
                        NavAction::FocusOrOpen {
                            title: route.default_title(),
                            route,
                            focus: true,
                        },
                    ));
                }
            }
            PluginEvent::KeybindAction(action_id) => {
                return self.handle_keybind_action(ctx, state, &action_id, None);
            }
            PluginEvent::CountedKeybindAction { action_id, count } => {
                return self.handle_keybind_action(ctx, state, &action_id, Some(count));
            }
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.search_query = query.clone();
                    sess.search_matches = compute_search_matches(sess, &query);
                    if let Some(&first_idx) = sess.search_matches.first() {
                        sess.search_cursor = Some(0);
                        sess.stream.focused_idx = first_idx;
                        let item_key = sess
                            .visible_entry_indices()
                            .get(first_idx)
                            .and_then(|&ei| sess.entries.get(ei))
                            .map(|e| e.key)
                            .unwrap_or(first_idx as u64);
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    } else {
                        sess.search_cursor = None;
                    }
                }
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    if sess.search_query != query {
                        sess.search_query = query.clone();
                        sess.search_matches = compute_search_matches(sess, &query);
                    }
                    let count = sess.search_matches.len();
                    if count > 0 {
                        let next_cursor = match sess.search_cursor {
                            Some(cur) if forward => (cur + 1) % count,
                            Some(cur) => (cur + count - 1) % count,
                            None => 0,
                        };
                        sess.search_cursor = Some(next_cursor);
                        if let Some(&card_idx) = sess.search_matches.get(next_cursor) {
                            sess.stream.focused_idx = card_idx;
                            let item_key = sess
                                .visible_entry_indices()
                                .get(card_idx)
                                .and_then(|&ei| sess.entries.get(ei))
                                .map(|e| e.key)
                                .unwrap_or(card_idx as u64);
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                                },
                            });
                        }
                    }
                }
            }
            PluginEvent::SearchClosed { tab_id } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.search_query.clear();
                    sess.search_matches.clear();
                    sess.search_cursor = None;
                }
            }
            _ => {}
        }
        out
    }

    fn search_status(
        &self,
        tab_id: TabId,
        _query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        snap.tab(tab_id)
            .map(|sess| SearchStatus {
                match_count: sess.search_matches.len(),
                current_match_idx: sess.search_cursor,
            })
            .unwrap_or_default()
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        self.feed_items_for_tab(tab_id, sess)
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        rss_settings_sections()
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        self.build_settings_section_spec(section_id)
    }

    fn prepare_screenshot(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        effective_theme: CustomColors,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some(sess) = state.tab(tab_id) else {
            return Err("Tab is not open or has no loaded RSS stream".to_string());
        };
        let is_private = ctx.is_private || state.is_tab_private(tab_id);
        let route = state
            .route(tab_id)
            .cloned()
            .unwrap_or_else(|| sess.route.clone());
        let full_article = matches!(route, RssRoute::Article { .. });

        let captured_entries: Vec<RssEntry> = if full_article {
            sess.entries.first().cloned().into_iter().collect()
        } else {
            match scope {
                ScreenshotCaptureScope::SelectedOrFocused => {
                    if sess.stream.selected_count() > 0 {
                        sess.base_visible_entry_indices()
                            .into_iter()
                            .filter_map(|idx| sess.entries.get(idx))
                            .filter(|e| sess.stream.is_card_selected(e.key))
                            .cloned()
                            .collect()
                    } else {
                        let visible = sess.visible_entry_indices();
                        visible
                            .get(sess.stream.focused_idx)
                            .and_then(|&idx| sess.entries.get(idx))
                            .cloned()
                            .into_iter()
                            .collect()
                    }
                }
                ScreenshotCaptureScope::FullStream => sess
                    .visible_entry_indices()
                    .into_iter()
                    .filter_map(|idx| sess.entries.get(idx).cloned())
                    .collect(),
            }
        };

        if captured_entries.is_empty() {
            return Err("No RSS entries available to screenshot on this tab".to_string());
        }

        let tab_title = state
            .topology
            .tab_title(tab_id)
            .filter(|t| !t.trim().is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| sess.feed.as_ref().map(|f| f.title.clone()))
            .unwrap_or_else(|| route.default_title());

        let metadata = build_screenshot_filename_context(
            &route,
            tab_title,
            full_article,
            scope,
            &captured_entries,
        );

        let archive_screenshots_dir = if !is_private && sess.archive_state.is_archived {
            Some(self.store().screenshots_dir())
        } else {
            None
        };

        let render_width = render_width_override
            .map(|w| (w as f32).clamp(240.0, 4096.0))
            .unwrap_or_else(|| {
                if sess.stream.viewport_width >= 240.0 {
                    sess.stream.viewport_width.clamp(240.0, 4096.0)
                } else {
                    960.0
                }
            });
        let render_height = if sess.stream.viewport_height >= 240.0 {
            sess.stream.viewport_height.clamp(240.0, 4096.0)
        } else {
            720.0
        };

        let mut tab_state = sess.clone();
        tab_state.stream.sub_focus = None;
        tab_state.stream.viewport_width = render_width;
        tab_state.stream.viewport_height = render_height;

        let crop_to_content_width = !full_article
            && self.settings.card_width_mode != CardWidthMode::Expand
            && render_width_override.is_none();

        let job = RssScreenshotJob {
            tab_id,
            tab_state,
            captured_entries,
            settings: self.settings.clone(),
            full_article,
            is_private,
            render_width,
            render_height,
            font_scale: ctx.effective_post_font_scale(),
            timestamp_display_mode: ctx.timestamp_display_mode,
            crop_to_content_width,
            effective_theme,
        };

        let mut std_job = job.to_standard_screenshot_job();
        self.link_embeds.apply_to_screenshot_cards(
            "rss",
            tab_id,
            is_private,
            &mut std_job.cards,
            state.media,
        );
        Ok(PreparedStreamScreenshot {
            plugin_id: RSS_PLUGIN_ID.to_string(),
            tab_id,
            is_private,
            metadata,
            preformatted_filename: None,
            archive_screenshots_dir,
            payload: Box::new(std_job),
        })
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        RSS_CLI_SUBCOMMANDS
    }

    fn claims_cli_url(&self, _ctx: &PluginContext, url: &str) -> bool {
        RssRoute::parse_route(url).is_some()
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        let (settings, store) = open_cli_store(ctx);
        match subcommand {
            "import-opml" => {
                let Some(path) = args.first() else {
                    eprintln!("Usage: scry rss import-opml <path.opml>");
                    return Err(2);
                };
                let xml = match std::fs::read_to_string(path) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("Failed to read OPML file '{path}': {e}");
                        return Err(1);
                    }
                };
                let outlines = parse_opml(&xml);
                for outline in &outlines {
                    if let Err(e) = store.upsert_subscription(&FeedSubscription {
                        feed_url: outline.xml_url.clone(),
                        title: outline.title.clone(),
                        site_url: outline.html_url.clone(),
                        category: outline.category.clone(),
                        last_fetched_ts: None,
                        etag: None,
                        last_modified: None,
                    }) {
                        eprintln!("Failed to store subscription {}: {e}", outline.xml_url);
                        return Err(1);
                    }
                }
                println!("Imported {} RSS subscription(s) from {path}", outlines.len());
                Ok(())
            }
            "export-opml" => {
                let Some(path) = args.first() else {
                    eprintln!("Usage: scry rss export-opml <path.opml>");
                    return Err(2);
                };
                let subs = match store.list_subscriptions() {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("Failed to load subscriptions: {e}");
                        return Err(1);
                    }
                };
                let xml = export_opml(&subs);
                if let Err(e) = scry_plugin_sdk::verified_io::write_atomic_0600(
                    std::path::Path::new(path),
                    xml.as_bytes(),
                ) {
                    eprintln!("Failed to write OPML file '{path}': {e}");
                    return Err(1);
                }
                println!("Exported {} RSS subscription(s) to {path}", subs.len());
                Ok(())
            }
            "download" => {
                let Some(raw_url) = args.first() else {
                    eprintln!("Usage: scry rss download <feed_url>");
                    return Err(2);
                };
                let target_url = match RssRoute::parse_route(raw_url) {
                    Some(RssRoute::Feed { url }) => url,
                    Some(RssRoute::Article { feed_url, .. }) => feed_url,
                    _ => raw_url.clone(),
                };
                let client = RssClient::new(settings.request_min_interval_ms, ctx.is_sandboxed);
                let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                let fetched = run_agent_async_blocking(async move {
                    client.fetch_feed(&target_url, &ua).await
                });
                let (mut feed, entries) = match fetched {
                    Ok(Ok(pair)) => pair,
                    Ok(Err(e)) => {
                        eprintln!("Failed to fetch RSS feed: {e}");
                        return Err(1);
                    }
                    Err(e) => {
                        eprintln!("Failed to run RSS fetch runtime: {e}");
                        return Err(1);
                    }
                };
                feed.is_archived = true;
                if let Err(e) = store.save_feed_and_entries(&feed, &entries) {
                    eprintln!("Failed to save RSS feed: {e}");
                    return Err(1);
                }
                let _ = store.set_feed_archive_flags(&feed.url, true, false);
                println!(
                    "Archived RSS feed '{}' ({}) with {} entries",
                    feed.title,
                    feed.url,
                    entries.len()
                );
                Ok(())
            }
            "subscriptions" => {
                let subs = match store.list_subscriptions() {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("Failed to list subscriptions: {e}");
                        return Err(1);
                    }
                };
                if subs.is_empty() {
                    println!("No RSS subscriptions.");
                } else {
                    for sub in subs {
                        let cat = sub
                            .category
                            .as_deref()
                            .map(|c| format!(" [{c}]"))
                            .unwrap_or_default();
                        println!("{}{} — {}", sub.title, cat, sub.feed_url);
                    }
                }
                Ok(())
            }
            "screenshot" => crate::execute_rss_cli_screenshot_only(ctx, args),
            other => {
                eprintln!("Unknown rss subcommand: {other}");
                Err(2)
            }
        }
    }

    fn agent_ops(&self) -> Option<Arc<dyn PluginAgentOps>> {
        Some(Arc::new(RssAgentOps::new(self.settings.clone())))
    }

    fn search_open_tab(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
        matcher: &scry_plugin_sdk::CompiledTextMatcher,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_plugin_sdk::OpenTabMatch> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match_rss_entries_for_open_tab(&sess.entries, 0, matcher, &mut out);
        out
    }

    fn spawn_cold_open_tab_search_task(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
        query: String,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<
        std::pin::Pin<
            Box<dyn std::future::Future<Output = Vec<scry_plugin_sdk::OpenTabMatch>> + Send>,
        >,
    > {
        if is_private {
            return None;
        }
        if snap.tab(tab_id).is_some_and(|s| !s.entries.is_empty()) {
            return None;
        }
        let feed_url = match route {
            RssRoute::Feed { url } => url.clone(),
            RssRoute::Article { feed_url, .. } => feed_url.clone(),
            RssRoute::Subscriptions => return None,
        };
        let store = self.store().clone();
        Some(Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let Ok(Some((_feed, entries))) = store.load_feed_and_entries(&feed_url) else {
                    return Vec::new();
                };
                let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(&query);
                let mut out = Vec::new();
                match_rss_entries_for_open_tab(&entries, -5, &matcher, &mut out);
                out
            })
            .await
            .unwrap_or_default()
        }))
    }

    fn focus_item_in_tab(
        &mut self,
        tab_id: TabId,
        item_key: u64,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if let Some(sess) = state.tab_mut(tab_id)
            && let Some(intent) = try_focus_rss_session_item(tab_id, sess, item_key)
        {
            self.pending_open_tab_focus.remove(&tab_id);
            return PluginOutcome::none().with_scroll_intent(intent);
        }
        self.pending_open_tab_focus.insert(tab_id, item_key);
        PluginOutcome::none()
    }

    fn context_sidebar_capabilities(
        &self,
        _tab_id: TabId,
        _route: Option<&Self::Route>,
    ) -> scry_core::ContextSidebarCapabilities {
        scry_core::ContextSidebarCapabilities::MINIMAP_ONLY
    }

    fn project_context_sidebar(
        &self,
        tab_id: TabId,
        _route: Option<&Self::Route>,
        _is_private: bool,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::ContextSidebarPanelSpec> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let visible = sess.visible_entry_indices();
        if visible.is_empty() {
            return Vec::new();
        }
        let total = visible.len();
        let search_q = sess.search_query.trim().to_ascii_lowercase();
        let items: Vec<scry_core::MinimapItem> = visible
            .iter()
            .enumerate()
            .filter_map(|(idx, &entry_idx)| {
                let entry = sess.entries.get(entry_idx)?;
                let is_search_match = !search_q.is_empty()
                    && (entry.title.to_ascii_lowercase().contains(&search_q)
                        || entry.summary.to_ascii_lowercase().contains(&search_q)
                        || entry.content_text.to_ascii_lowercase().contains(&search_q));
                Some(scry_core::MinimapItem {
                    item_key: entry.key,
                    has_media: entry.media_url.is_some(),
                    is_search_match,
                    is_highlight: !entry.is_read,
                    density: 0.0,
                    tooltip: scry_core::MinimapItem::format_tooltip(idx, total, &entry.title),
                })
            })
            .collect();
        if items.is_empty() {
            return Vec::new();
        }
        vec![scry_core::ContextSidebarPanelSpec::minimap(
            scry_core::MinimapSpec::from_stream_items(
                items,
                Some(sess.stream.focused_idx),
                sess.stream.scroll_y,
                sess.stream.viewport_height,
                sess.stream.content_height,
                120.0,
                None,
            )
            .with_viewport_index_ratios(sess.stream.effective_viewport_index_ratios()),
        )]
    }

    fn on_context_sidebar_action(
        &mut self,
        tab_id: TabId,
        _route: Option<&Self::Route>,
        _is_private: bool,
        action: &scry_core::ContextSidebarAction,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let scry_core::ContextSidebarAction::MinimapScrubRatio(ratio) = *action else {
            return PluginOutcome::none();
        };
        let Some(sess) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let total = sess.visible_entry_indices().len();
        if total == 0 {
            return PluginOutcome::none();
        }
        let (_, target_y) = sess.stream.scrub_minimap_ratio(ratio, total, 120.0);
        PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::ScrollToY(target_y),
        })
    }

    fn collect_visible_hint_targets(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        _is_private: bool,
        _viewport_width: f32,
        viewport_height: f32,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::HintCandidate> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let is_private = snap.is_tab_private(tab_id);
        let page = crate::core::page_spec::project_rss_page_spec(
            self,
            tab_id,
            route,
            sess,
            is_private,
            false,
            scry_core::TimestampDisplayMode::Relative,
        );
        let plugin_id = self.id();
        page.collect_visible_hints(
            &sess.stream,
            plugin_id,
            tab_id,
            _viewport_width,
            viewport_height,
            |msg, hint_id, item_key| match msg {
                RssMessage::OpenArticle { .. } => {
                    let copy_url = sess
                        .entries
                        .iter()
                        .find(|e| e.key == item_key)
                        .and_then(|e| e.link.clone());
                    Some(scry_core::HintCandidate::plugin_action(
                        hint_id,
                        plugin_id,
                        tab_id,
                        format!("read:{item_key}"),
                        copy_url,
                    ))
                }
                RssMessage::OpenExternalUrl { url, .. } => {
                    Some(scry_core::HintCandidate::open_url(hint_id, url.trim()))
                }
                RssMessage::LinkEmbedAction { action, .. } => {
                    Some(scry_core::HintCandidate::plugin_action(
                        hint_id,
                        plugin_id,
                        tab_id,
                        scry_plugin_sdk::encode_link_embed_hint_payload(action),
                        None,
                    ))
                }
                _ => None,
            },
        )
    }

    fn activate_hint_target(
        &mut self,
        tab_id: TabId,
        _route: &Self::Route,
        is_private: bool,
        target_id: &str,
        kind: scry_core::HintActivationKind,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if let Some(action) = scry_plugin_sdk::decode_link_embed_hint_action(target_id, kind) {
            let update_ctx = PluginUpdateContext {
                active_tab: Some(tab_id),
                is_private,
                current_window: None,
                window_size: scry_core::Size2D::new(1200.0, 800.0),
                modifiers: scry_core::KeyModifiers::EMPTY,
                ..Default::default()
            };
            return self.update(
                update_ctx,
                state,
                RssMessage::LinkEmbedAction { tab_id, action },
            );
        }
        let Some(key_str) = target_id.strip_prefix("read:") else {
            return PluginOutcome::none();
        };
        let Ok(entry_key) = key_str.parse::<u64>() else {
            return PluginOutcome::none();
        };
        let found = state
            .tab(tab_id)
            .and_then(|s| s.entries.iter().find(|e| e.key == entry_key))
            .map(|e| (e.feed_url.clone(), e.entry_id.clone(), e.title.clone()));
        let Some((feed_url, entry_id, title)) = found else {
            return PluginOutcome::none();
        };
        let target_route = RssRoute::Article { feed_url, entry_id };
        let nav = match kind {
            scry_core::HintActivationKind::Secondary | scry_core::HintActivationKind::Background => {
                scry_core::NavAction::OpenBackground {
                    route: target_route,
                    title,
                }
            }
            _ => scry_core::NavAction::FocusOrOpen {
                route: target_route,
                title,
                focus: true,
            },
        };
        PluginOutcome::none().with_nav(Some(tab_id), nav)
    }
}

fn match_rss_entries_for_open_tab(
    entries: &[crate::model::RssEntry],
    score_delta: i32,
    matcher: &scry_plugin_sdk::CompiledTextMatcher,
    out: &mut Vec<scry_plugin_sdk::OpenTabMatch>,
) {
    for entry in entries {
        let author = entry.author.clone().unwrap_or_default();
        if let Some(m) = matcher.first_match_range(&entry.title) {
            out.push(scry_plugin_sdk::OpenTabMatch {
                item_key: entry.key,
                author,
                snippet: scry_core::build_search_snippet(&entry.title, Some(m.0), 140),
                score: 110 + score_delta,
            });
        } else if let Some(m) = matcher.first_match_range(&entry.summary) {
            out.push(scry_plugin_sdk::OpenTabMatch {
                item_key: entry.key,
                author,
                snippet: scry_core::build_search_snippet(&entry.summary, Some(m.0), 140),
                score: 95 + score_delta,
            });
        } else if let Some(m) = matcher.first_match_range(&entry.content_text) {
            out.push(scry_plugin_sdk::OpenTabMatch {
                item_key: entry.key,
                author,
                snippet: scry_core::build_search_snippet(&entry.content_text, Some(m.0), 140),
                score: 90 + score_delta,
            });
        } else if !author.is_empty() && matcher.first_match_range(&author).is_some() {
            out.push(scry_plugin_sdk::OpenTabMatch {
                item_key: entry.key,
                author,
                snippet: scry_core::build_search_snippet(&entry.title, None, 140),
                score: 85 + score_delta,
            });
        }
    }
}

fn try_focus_rss_session_item(
    tab_id: TabId,
    sess: &mut RssTabSession,
    item_key: u64,
) -> Option<ScrollIntent> {
    let visible = sess.visible_entry_indices();
    let vis_pos = visible
        .iter()
        .position(|&entry_idx| sess.entries.get(entry_idx).is_some_and(|e| e.key == item_key))?;
    let _ = sess.stream.set_focus(vis_pos, None);
    Some(ScrollIntent {
        tab_id,
        scroller: StreamScrollerKind::Primary,
        op: ScrollOp::AlignItem {
            item_key,
            sub_path: None,
            slot: ScrollSlot::Card,
            mode: ScrollAlignMode::AlignEdge { align_top: true },
        },
    })
}

#[cfg(test)]
mod proxy_wiring_tests {
    use super::*;
    use scry_plugin_sdk::PluginCore;

    #[test]
    fn rss_core_on_proxy_policy_changed_updates_client_live() {
        let mut core = RssCore::new();
        let manual = scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        core.on_proxy_policy_changed(&manual);
        assert_eq!(core.client.proxy_policy(), manual);
        core.on_proxy_policy_changed(&scry_core::ProxyPolicy::direct());
        assert_eq!(core.client.proxy_policy(), scry_core::ProxyPolicy::direct());
    }
}
