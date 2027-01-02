//! Toolkit-independent [`PluginCore`] implementation for `ForumPlugin` (`ForumCore`).

pub mod agent_bridge;
pub mod card_spec;
pub mod keybinds;
pub mod page_spec;
pub mod settings_spec;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use scry_core::{
    ArchiveSettings, AuthRecoveryAction, AuthRecoveryState, CardLayoutSettings, CardMediaTileKind,
    CardWidthMode, CatalogTileSpec, CookieDomainSpec, CustomColors,
    FeedItem, ListingViewMode, MediaKey, NavAction,
    PluginCliSubcommand, PluginKeybindSpec, PluginTabStore, ScreenshotCaptureScope,
    ScreenshotFilenameContext, StreamJumpEntry, TabId, TimestampDisplayMode, VirtualStream,
};
use scry_plugin_sdk::plugin::{
    CrossUrlMode, CrossUrlRequest, PluginCore, PluginEvent, PluginOutcome, PluginSnapshot,
    PluginStateRef, PluginTask, PluginUpdateContext, PreparedStreamScreenshot, RouteInPlaceUpdate,
    SearchStatus,
};
use scry_plugin_sdk::rate_limiter::{EndpointRateLimiter, RequestPriority};
use scry_plugin_sdk::{
    ArchiveMutationState, ArchiveMutationToken, ArchiveSettingsAction, ArchiveSettingsDrafts,
    CardLayoutSettingsAction, CompiledTextMatcher, MediaLightboxItem, MediaLightboxRequest,
    PluginContext, PluginRouteMeta, PluginSettingsSection, ScrollAlignMode, ScrollIntent, ScrollOp,
    ScrollSlot, SettingsSectionSpec, SharedCookieStore, StoreCoordinator, StreamScreenshotIntent,
    StreamScrollerKind,
};

use crate::engine::{ForumClient, ForumFetchError, ProbedForumSite};
use crate::model::forum::{
    ForumLinkTarget, ForumListingPage, ForumMemberProfile, ForumPost, ForumSiteIndexPage,
    ForumThreadPage, ForumThreadState,
};
use crate::model::route::ForumRoute;
use crate::model::settings::{
    CompiledForumFilterRule, ForumFilterAction, ForumSettings, parse_forum_filter_rules_text,
};
use crate::model::site::{ForumSite, ForumSiteRegistry};
use crate::store::{ForumStore, ForumStoreStats};

use self::card_spec::{
    ForumCardSpec, ForumNestedCardNode, build_forum_nested_tree, project_member_card,
    project_post_card, project_site_index_cards, project_thread_catalog_tile,
    project_thread_summary_card,
};

pub const FORUM_PLUGIN_ID: &str = "forum";

pub fn build_forum_cookie_domains(registry: &ForumSiteRegistry) -> Vec<CookieDomainSpec> {
    let mut out = Vec::new();
    for site in &registry.sites {
        if !site.enabled {
            continue;
        }
        if let Some(domain) = site.cookie_domain() {
            let www_alias = format!("www.{domain}");
            out.push(
                CookieDomainSpec::new(domain)
                    .with_aliases([www_alias])
                    .with_access_cookies([
                        "cf_clearance",
                        "__cf_bm",
                        "_cfuvid",
                        "bunny_shield",
                        "bunny_shield_chk",
                    ]),
            );
        }
    }
    out
}

pub fn forum_card_stream_key(key: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}

/// Per-tab state for `ForumPlugin`.
#[derive(Debug, Clone)]
pub struct ForumTabSession {
    pub route: ForumRoute,
    /// Ephemeral probed site metadata for `PrivateTab` `forum:<url>` tabs (never persisted to settings).
    pub probed_site: Option<ForumSite>,
    pub site_index: Option<ForumSiteIndexPage>,
    pub listing: Option<ForumListingPage>,
    pub thread: Option<ForumThreadState>,
    pub member: Option<ForumMemberProfile>,
    pub is_loading: bool,
    pub is_loading_more: bool,
    pub archive_all_progress: Option<(u32, u32)>,
    pub error: Option<String>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub is_archived: bool,
    pub archive_mutation: ArchiveMutationState,
    pub listing_view_mode_override: Option<ListingViewMode>,
    pub catalog_navigation_mode_override: Option<scry_core::CatalogNavigationMode>,
    pub load_more_focused: bool,
    pub filter_query: String,
    pub search_query: String,
    pub search_matches: Vec<u64>,
    pub search_cursor: Option<usize>,
    pub search_highlight: bool,
    pub revealed_stubs: HashSet<String>,
    pub revealed_spoilers: HashSet<(u64, usize)>,
    pub expanded_media_urls: HashSet<String>,
    pub flat_expanded_replies: scry_core::FlatReplyTree<u64>,
    pub selected_only_filter: bool,
    pub stream: VirtualStream<u64>,
    pub jump_list: scry_core::StreamJumpList,
    pub catalog_cols: usize,
}

impl Default for ForumTabSession {
    fn default() -> Self {
        Self::new(
            ForumRoute::SiteIndex {
                site_id: "vi-control".to_string(),
            },
            &ForumSettings::default(),
        )
    }
}

impl ForumTabSession {
    pub const MAX_INLINE_NESTED_DEPTH: usize = 12;

    pub fn new(route: ForumRoute, _settings: &ForumSettings) -> Self {
        Self {
            route,
            probed_site: None,
            site_index: None,
            listing: None,
            thread: None,
            member: None,
            is_loading: false,
            is_loading_more: false,
            archive_all_progress: None,
            error: None,
            auth_recovery: None,
            is_archived: false,
            archive_mutation: ArchiveMutationState::default(),
            listing_view_mode_override: None,
            catalog_navigation_mode_override: None,
            load_more_focused: false,
            filter_query: String::new(),
            search_query: String::new(),
            search_matches: Vec::new(),
            search_cursor: None,
            search_highlight: true,
            revealed_stubs: HashSet::new(),
            revealed_spoilers: HashSet::new(),
            expanded_media_urls: HashSet::new(),
            flat_expanded_replies: scry_core::FlatReplyTree::new(Self::MAX_INLINE_NESTED_DEPTH),
            selected_only_filter: false,
            stream: VirtualStream::new(),
            jump_list: scry_core::StreamJumpList::default(),
            catalog_cols: 4,
        }
    }

    pub fn search_matched_set(&self) -> HashSet<u64> {
        if !self.search_highlight || self.search_query.trim().is_empty() {
            return HashSet::new();
        }
        self.search_matches.iter().copied().collect()
    }

    pub fn recompute_search_matches(
        &mut self,
        settings: &ForumSettings,
        global_layout: CardLayoutSettings,
    ) {
        let q = self.search_query.trim();
        if q.is_empty() {
            self.search_matches.clear();
            self.search_cursor = None;
            return;
        }
        let matcher = CompiledTextMatcher::compile_search(q);
        let cards = self.project_cards(settings, global_layout, TimestampDisplayMode::Relative);
        let mut matches = Vec::new();
        for (key, spec) in &cards {
            let body: String = spec.body_spans.iter().map(|s| s.text.as_str()).collect();
            let header_hit = spec
                .header_chips
                .iter()
                .any(|c| matcher.is_match(&c.text));
            if header_hit || matcher.is_match(&body) {
                matches.push(*key);
            }
        }
        self.search_matches = matches;
        if self.search_matches.is_empty() {
            self.search_cursor = None;
        } else {
            let cur = self
                .search_cursor
                .unwrap_or(0)
                .min(self.search_matches.len().saturating_sub(1));
            self.search_cursor = Some(cur);
        }
    }

    pub fn flat_card_key_for_path(path: &[u64]) -> String {
        let joined: Vec<String> = path.iter().map(|id| id.to_string()).collect();
        format!("post:inline:{}", joined.join("/"))
    }

    pub fn flat_expanded_replies_hash(&self) -> u64 {
        self.flat_expanded_replies.state_hash()
    }

    pub fn effective_listing_view_mode(&self, settings: &ForumSettings) -> ListingViewMode {
        self.listing_view_mode_override
            .unwrap_or(settings.default_listing_view_mode)
    }

    pub fn effective_catalog_navigation_mode(
        &self,
        settings: &ForumSettings,
        global_layout: CardLayoutSettings,
    ) -> scry_core::CatalogNavigationMode {
        self.catalog_navigation_mode_override.unwrap_or_else(|| {
            settings
                .effective_card_layout(global_layout)
                .catalog_navigation_mode
        })
    }

    pub fn has_more_listing(&self) -> bool {
        self.listing
            .as_ref()
            .is_some_and(|l| l.current_page < l.total_pages)
    }

    pub fn toggle_flat_replies_at_path(&mut self, path: Vec<u64>) -> bool {
        let thread = self.thread.as_ref();
        self.flat_expanded_replies
            .toggle_at_path(path, |p| {
                let Some(&post_id) = p.last() else {
                    return false;
                };
                thread.is_some_and(|t| !t.build_reply_graph().replies_for(post_id).is_empty())
            })
            .changed()
    }

    pub fn toggle_all_flat_replies(&mut self) -> bool {
        let Some(ref thread) = self.thread else {
            return false;
        };
        let graph = thread.build_reply_graph();
        let root_ids: Vec<u64> = thread
            .all_posts()
            .into_iter()
            .filter(|p| !graph.replies_for(p.post_id).is_empty())
            .map(|p| p.post_id)
            .collect();
        if root_ids.is_empty() {
            return false;
        }
        self.flat_expanded_replies.toggle_all_roots(root_ids);
        true
    }

    pub fn expand_full_flat_subtree_at_path(&mut self, start_path: Vec<u64>) -> bool {
        let Some(ref thread) = self.thread else {
            return false;
        };
        let graph = thread.build_reply_graph();
        self.flat_expanded_replies
            .expand_full_subtree(start_path, |path| {
                path.last()
                    .map(|&parent_id| graph.replies_for(parent_id).to_vec())
                    .unwrap_or_default()
            })
            > 0
    }

    /// Projects the active tab into flat `(stream_key, ForumCardSpec)` cards in pre-order DFS.
    pub fn project_cards(
        &self,
        settings: &ForumSettings,
        global_layout: CardLayoutSettings,
        ts_mode: TimestampDisplayMode,
    ) -> Vec<(u64, ForumCardSpec)> {
        let filter_lower = self.filter_query.trim().to_ascii_lowercase();
        let compiled_rules = settings.compile_filter_rules();
        let mut cards: Vec<(u64, ForumCardSpec)> = Vec::new();

        if let Some(ref thread) = self.thread {
            let site = self
                .probed_site
                .as_ref()
                .filter(|s| s.site_id == thread.site_id)
                .or_else(|| settings.site_registry.by_id(&thread.site_id))
                .cloned()
                .unwrap_or_default();
            let posts = thread.all_posts();
            let graph = thread.build_reply_graph();
            let post_map: HashMap<u64, &ForumPost> =
                posts.iter().map(|p| (p.post_id, *p)).collect();

            #[allow(clippy::too_many_arguments)]
            fn emit_inline_replies(
                sess: &ForumTabSession,
                site: &ForumSite,
                parent_path: &[u64],
                graph: &crate::model::forum::PostReplyGraph,
                post_map: &HashMap<u64, &ForumPost>,
                compiled_rules: &[CompiledForumFilterRule],
                settings: &ForumSettings,
                global_layout: CardLayoutSettings,
                ts_mode: TimestampDisplayMode,
                out: &mut Vec<(u64, ForumCardSpec)>,
            ) {
                if parent_path.len() >= ForumTabSession::MAX_INLINE_NESTED_DEPTH {
                    return;
                }
                let Some(&parent_id) = parent_path.last() else {
                    return;
                };
                for &reply_id in graph.replies_for(parent_id) {
                    if parent_path.contains(&reply_id) {
                        continue;
                    }
                    let Some(child_post) = post_map.get(&reply_id) else {
                        continue;
                    };
                    let mut child_path = parent_path.to_vec();
                    child_path.push(reply_id);
                    let card_key = ForumTabSession::flat_card_key_for_path(&child_path);
                    let is_stub = compiled_rules.iter().any(|r| {
                        r.matches_post(child_post) && r.action == ForumFilterAction::CollapseStub
                    }) && !sess.revealed_stubs.contains(&card_key);
                    let is_expanded = sess.flat_expanded_replies.contains(&child_path);
                    let reply_cnt = graph.replies_for(reply_id).len();
                    let spec = project_post_card(
                        site,
                        child_post,
                        child_path.clone(),
                        reply_cnt,
                        is_expanded,
                        &sess.revealed_spoilers,
                        is_stub,
                        settings,
                        global_layout,
                        ts_mode,
                    );
                    out.push((spec.stream_key, spec));
                    if is_expanded && !is_stub {
                        emit_inline_replies(
                            sess,
                            site,
                            &child_path,
                            graph,
                            post_map,
                            compiled_rules,
                            settings,
                            global_layout,
                            ts_mode,
                            out,
                        );
                    }
                }
            }

            for post in &posts {
                let mut filtered_action: Option<ForumFilterAction> = None;
                for rule in &compiled_rules {
                    if rule.matches_post(post) {
                        filtered_action = Some(rule.action);
                        break;
                    }
                }
                if filtered_action == Some(ForumFilterAction::Hide) {
                    continue;
                }
                let card_key = format!("post:{}", post.post_id);
                let is_stub = filtered_action == Some(ForumFilterAction::CollapseStub)
                    && !self.revealed_stubs.contains(&card_key);
                if !filter_lower.is_empty() && !is_stub {
                    let body_l = post.plain_text.to_ascii_lowercase();
                    let auth_l = post.author.to_ascii_lowercase();
                    if !body_l.contains(&filter_lower) && !auth_l.contains(&filter_lower) {
                        continue;
                    }
                }
                let flat_path = vec![post.post_id];
                let is_expanded = self.flat_expanded_replies.contains(&flat_path);
                let reply_cnt = graph.replies_for(post.post_id).len();
                let spec = project_post_card(
                    &site,
                    post,
                    flat_path.clone(),
                    reply_cnt,
                    is_expanded,
                    &self.revealed_spoilers,
                    is_stub,
                    settings,
                    global_layout,
                    ts_mode,
                );
                cards.push((spec.stream_key, spec));
                if is_expanded && !is_stub {
                    emit_inline_replies(
                        self,
                        &site,
                        &flat_path,
                        &graph,
                        &post_map,
                        &compiled_rules,
                        settings,
                        global_layout,
                        ts_mode,
                        &mut cards,
                    );
                }
            }
        } else if let Some(ref listing) = self.listing {
            for t in &listing.threads {
                let mut filtered_action: Option<ForumFilterAction> = None;
                for rule in &compiled_rules {
                    if rule.matches_thread(t) {
                        filtered_action = Some(rule.action);
                        break;
                    }
                }
                if filtered_action == Some(ForumFilterAction::Hide) {
                    continue;
                }
                let card_key = format!("thread:{}:{}", listing.site_id, t.thread_id);
                let is_stub = filtered_action == Some(ForumFilterAction::CollapseStub)
                    && !self.revealed_stubs.contains(&card_key);
                if !filter_lower.is_empty() && !is_stub {
                    let title_l = t.title.to_ascii_lowercase();
                    let auth_l = t.author.to_ascii_lowercase();
                    if !title_l.contains(&filter_lower) && !auth_l.contains(&filter_lower) {
                        continue;
                    }
                }
                let spec = project_thread_summary_card(
                    &listing.site_id,
                    t,
                    is_stub,
                    settings,
                    global_layout,
                    ts_mode,
                );
                cards.push((spec.stream_key, spec));
            }
        } else if let Some(ref idx) = self.site_index {
            cards = project_site_index_cards(idx, &filter_lower, settings, global_layout, ts_mode);
        } else if let Some(ref prof) = self.member {
            let spec = project_member_card(prof, settings, global_layout);
            cards.push((spec.stream_key, spec));
        }

        if self.selected_only_filter && !self.stream.selection.is_empty() {
            cards.retain(|(k, _)| self.stream.selection.contains(*k));
        }
        for (_, spec) in &mut cards {
            if let Some(pid) = spec.post_id
                && self.stream.is_spoiler_revealed(pid)
            {
                scry_core::RichTextSpan::reveal_spoilers_in_spans(&mut spec.body_spans);
            }
        }
        cards
    }

    /// Projects a thread tab into recursive [`ForumNestedCardNode`]s for true nested rendering.
    pub fn project_thread_tree(
        &self,
        settings: &ForumSettings,
        global_layout: CardLayoutSettings,
        ts_mode: TimestampDisplayMode,
    ) -> Vec<ForumNestedCardNode> {
        let cards = self.project_cards(settings, global_layout, ts_mode);
        build_forum_nested_tree(cards)
    }

    /// Projects listing threads into `(ForumRoute, CatalogTileSpec)` pairs for shared `CatalogGrid`.
    pub fn project_catalog_tiles(
        &self,
        settings: &ForumSettings,
        ts_mode: TimestampDisplayMode,
        matched_keys: &HashSet<u64>,
    ) -> Vec<(ForumRoute, CatalogTileSpec)> {
        let Some(ref listing) = self.listing else {
            return Vec::new();
        };
        let filter_lower = self.filter_query.trim().to_ascii_lowercase();
        let compiled_rules = settings.compile_filter_rules();
        let mut out = Vec::new();
        for t in &listing.threads {
            if compiled_rules
                .iter()
                .any(|r| r.matches_thread(t) && r.action == ForumFilterAction::Hide)
            {
                continue;
            }
            if !filter_lower.is_empty()
                && !t.title.to_ascii_lowercase().contains(&filter_lower)
                && !t.author.to_ascii_lowercase().contains(&filter_lower)
            {
                continue;
            }
            let key = format!("thread:{}:{}", listing.site_id, t.thread_id);
            let item_key = forum_card_stream_key(&key);
            if self.selected_only_filter
                && !self.stream.selection.is_empty()
                && !self.stream.selection.contains(item_key)
            {
                continue;
            }
            let tile_idx = out.len();
            let is_focused = !self.load_more_focused && self.stream.focused_idx == tile_idx;
            let is_matched = matched_keys.contains(&item_key);
            let is_selected = self.stream.selection.contains(item_key);
            let tile = project_thread_catalog_tile(
                &listing.site_id,
                t,
                is_focused,
                is_matched,
                is_selected,
                ts_mode,
            );
            let route = ForumRoute::Thread {
                site_id: listing.site_id.clone(),
                thread_id: t.thread_id,
                slug: t.slug.clone(),
                page: 1,
                focus_post_id: None,
            };
            out.push((route, tile));
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct ForumCacheHydrated {
    pub tab_id: TabId,
    pub route: ForumRoute,
    pub site_index: Option<ForumSiteIndexPage>,
    pub listing: Option<ForumListingPage>,
    pub thread: Option<(ForumThreadState, bool)>,
    pub clear_loading: bool,
}

#[derive(Debug, Clone)]
pub enum ForumMessage {
    RefreshTab(TabId),
    CacheHydrated(Box<ForumCacheHydrated>),
    SiteIndexFetched {
        tab_id: TabId,
        site_id: String,
        result: Result<ForumSiteIndexPage, ForumFetchError>,
    },
    ListingFetched {
        tab_id: TabId,
        route: ForumRoute,
        append: bool,
        result: Result<ForumListingPage, ForumFetchError>,
    },
    ThreadPageFetched {
        tab_id: TabId,
        route: ForumRoute,
        append: bool,
        result: Result<ForumThreadPage, ForumFetchError>,
    },
    /// Off-thread SQLite persistence result for a fetched or toggled forum thread.
    ThreadPersisted {
        tab_id: TabId,
        site_id: String,
        thread_id: u64,
        token: ArchiveMutationToken,
        result: Result<bool, String>,
        stats_gen: u64,
        stats: ForumStoreStats,
    },
    /// Off-thread SQLite store statistics refresh.
    StoreStatsLoaded {
        stats_gen: u64,
        stats: ForumStoreStats,
    },
    MemberFetched {
        tab_id: TabId,
        result: Result<ForumMemberProfile, ForumFetchError>,
    },
    ProbeCompleted {
        tab_id: TabId,
        result: Result<ProbedForumSite, ForumFetchError>,
    },
    LoadNextPage(TabId),
    LoadPrevPage(TabId),
    ArchiveAllPages(TabId),
    ArchiveAllPagesStep {
        tab_id: TabId,
        site_id: String,
        thread_id: u64,
        slug: String,
        next_page: u32,
        target_max_page: u32,
        result: Result<ForumThreadPage, ForumFetchError>,
    },
    ToggleListingViewMode(TabId),
    ToggleArchiveThread(TabId),
    ToggleInlineReplies {
        tab_id: TabId,
        path: Vec<u64>,
    },
    LinkEmbedAction {
        tab_id: TabId,
        action: scry_plugin_sdk::LinkEmbedAction,
    },
    LinkEmbedResolved(scry_plugin_sdk::LinkEmbedResolvedEvent),
    ToggleSpoiler {
        tab_id: TabId,
        post_id: u64,
        spoiler_idx: usize,
    },
    ToggleMediaExpand {
        tab_id: TabId,
        url: String,
    },
    OpenMediaLightbox {
        tab_id: TabId,
        url: String,
        alt: String,
    },
    OpenLink {
        tab_id: TabId,
        target: ForumLinkTarget,
        background: bool,
        force_external: bool,
    },
    Noop,
    FocusCard {
        tab_id: TabId,
        index: usize,
    },
    RevealStub {
        tab_id: TabId,
        card_key: String,
    },
    StreamScrolled {
        tab_id: TabId,
        scroll_y: f32,
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
    },
    CatalogScrolled {
        tab_id: TabId,
        scroll_y: f32,
        cols: usize,
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
    },
    ToggleSelection {
        tab_id: TabId,
        item_key: u64,
    },
    ClearSelection(TabId),
    ToggleSelectedOnly(TabId),
    ScreenshotSelected(TabId),
    AuthRecoveryAction {
        tab_id: TabId,
        action: AuthRecoveryAction,
    },
    // Settings messages
    ToggleSiteEnabled(String),
    RemoveCustomSite(String),
    SetNewSiteName(String),
    SetNewSiteUrl(String),
    SetNewSiteCookiePrefix(String),
    AddCustomSite,
    SetDefaultListingViewMode(ListingViewMode),
    SetMaxNestedIndentDepth(u16),
    SetMaxArchiveAllPages(u32),
    SetAutoRefreshSecs(u64),
    SetFilterRulesText(String),
    CardLayoutAction(CardLayoutSettingsAction),
    ArchiveSettingsAction(ArchiveSettingsAction),
    ClearRollingCache,
    SetCustomDataDir(String),
}

/// Pure data payload handed to `ForumIcedView` / `ForumEguiView` offscreen screenshot renderers.
#[derive(Debug, Clone)]
pub struct ForumScreenshotJob {
    pub tab_id: TabId,
    pub captured_cards: Vec<ForumCardSpec>,
    pub expanded_media_urls: HashSet<String>,
    pub settings: ForumSettings,
    pub global_card_layout: CardLayoutSettings,
    pub render_width: f32,
    pub font_scale: f32,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
}

impl ForumScreenshotJob {
    /// Projects this job into the canonical [`scry_core::StandardScreenshotJob`] rendered by
    /// `standard_screenshot_renderer()`.
    pub fn to_standard_screenshot_job(&self) -> scry_core::StandardScreenshotJob {
        let layout = self.settings.effective_card_layout(self.global_card_layout);
        let mut raw_cards: Vec<scry_core::StreamCardSpec<ForumMessage>> = self
            .captured_cards
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                crate::core::page_spec::forum_card_to_stream_card(
                    spec,
                    self.tab_id,
                    i,
                    false,
                    false,
                    false,
                    Some(&self.expanded_media_urls),
                )
            })
            .collect();
        scry_core::mark_flat_nested_parent_quote_references(&mut raw_cards, &[]);
        let cards = raw_cards.into_iter().map(|c| c.into_unit()).collect();
        scry_core::StandardScreenshotJob {
            plugin_prefix: "forum",
            cards,
            max_visual_depth: self.settings.max_nested_indent_depth,
            width_mode: layout.card_width_mode,
            max_card_width: layout.max_card_width as f32,
            render_width: self.render_width,
            font_scale: self.font_scale,
            crop_to_content_width: self.crop_to_content_width,
            effective_theme: self.effective_theme.clone(),
        }
    }
}

pub fn build_screenshot_filename_context(
    route: &ForumRoute,
    sess: &ForumTabSession,
    scope: ScreenshotCaptureScope,
) -> ScreenshotFilenameContext {
    let site = route.site_id().unwrap_or("forum").to_string();
    let (collection, stream, title) = match route {
        ForumRoute::Thread {
            thread_id, slug, ..
        } => {
            let t = sess
                .thread
                .as_ref()
                .map(|st| st.title.clone())
                .unwrap_or_else(|| slug.clone());
            ("thread".to_string(), thread_id.to_string(), t)
        }
        ForumRoute::Subforum {
            subforum_id, slug, ..
        } => (
            "subforum".to_string(),
            subforum_id.map_or_else(|| slug.clone(), |id| id.to_string()),
            sess.listing
                .as_ref()
                .map(|l| l.title.clone())
                .unwrap_or_else(|| slug.clone()),
        ),
        ForumRoute::WhatsNew { .. } => (
            "whats-new".to_string(),
            "posts".to_string(),
            "whats-new".to_string(),
        ),
        ForumRoute::SiteIndex { .. } => ("index".to_string(), site.clone(), site.clone()),
        ForumRoute::Member {
            member_id, slug, ..
        } => ("member".to_string(), member_id.to_string(), slug.clone()),
        ForumRoute::ProbeUrl { raw_url } => ("probe".to_string(), "url".to_string(), raw_url.clone()),
    };
    ScreenshotFilenameContext {
        plugin: FORUM_PLUGIN_ID.to_string(),
        site,
        collection,
        stream,
        author: sess
            .thread
            .as_ref()
            .map(|t| t.first_author().to_string())
            .unwrap_or_default(),
        title,
        mode: "stream".to_string(),
        scope,
        item_ids: Vec::new(),
        is_container: false,
    }
}

/// Toolkit-independent core for `ForumPlugin`.
pub struct ForumCore {
    pub settings: ForumSettings,
    pub global_card_layout: CardLayoutSettings,
    pub global_archive_settings: ArchiveSettings,
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub is_sandboxed: bool,
    pub rate_limiter: Arc<EndpointRateLimiter>,
    pub cookies: SharedCookieStore,
    pub client: ForumClient,
    pub store_coord: StoreCoordinator<ForumStore>,
    pub cached_store_stats: ForumStoreStats,
    pub new_site_name: String,
    pub new_site_url: String,
    pub new_site_cookie_prefix: String,
    pub site_form_status: Option<String>,
    pub max_card_width_draft: String,
    pub archive_drafts: ArchiveSettingsDrafts,
    pub link_embeds: scry_plugin_sdk::PluginLinkEmbedHost,
}

impl Default for ForumCore {
    fn default() -> Self {
        Self::new()
    }
}

impl ForumCore {
    pub fn new() -> Self {
        let rate_limiter = Arc::new(EndpointRateLimiter::default());
        let cookies = SharedCookieStore::in_memory();
        let client = ForumClient::new(Arc::clone(&rate_limiter), cookies.clone(), false);
        let data_dir = PathBuf::from(".");
        let store = ForumStore::new(&data_dir);
        Self {
            settings: ForumSettings::default(),
            global_card_layout: CardLayoutSettings::default(),
            global_archive_settings: ArchiveSettings::default(),
            data_dir,
            config_file: PathBuf::from("forum.json"),
            is_sandboxed: false,
            rate_limiter,
            cookies,
            client,
            store_coord: StoreCoordinator::new(store),
            cached_store_stats: ForumStoreStats::default(),
            new_site_name: String::new(),
            new_site_url: String::new(),
            new_site_cookie_prefix: "xf_".to_string(),
            site_form_status: None,
            max_card_width_draft: CardLayoutSettings::default().max_card_width.to_string(),
            archive_drafts: ArchiveSettingsDrafts::from_settings(ArchiveSettings::default()),
            link_embeds: scry_plugin_sdk::PluginLinkEmbedHost::new(),
        }
    }

    pub(crate) fn schedule_autoload_link_embeds_for_tab(
        &mut self,
        tab_id: TabId,
        is_private: bool,
        sess: &ForumTabSession,
    ) -> PluginTask<ForumMessage> {
        if self.link_embeds.effective_mode(is_private) != scry_core::LinkEmbedMode::AutoLoad {
            return PluginTask::none();
        }
        let Some(ref thread) = sess.thread else {
            return PluginTask::none();
        };
        let keys: Vec<scry_core::LinkEmbedKey> = thread
            .all_posts()
            .into_iter()
            .flat_map(|post| {
                scry_core::extract_embed_keys_in_order(&post.body_spans)
                    .into_iter()
                    .map(|(k, _)| k)
            })
            .collect();
        self.link_embeds.schedule_autoload_for_keys(
            tab_id,
            is_private,
            keys,
            ForumMessage::LinkEmbedResolved,
        )
    }

    fn push_task(tasks: &mut PluginTask<ForumMessage>, task: PluginTask<ForumMessage>) {
        let prev = std::mem::replace(tasks, PluginTask::none());
        *tasks = PluginTask::batch([prev, task]);
    }

    fn spawn_store_stats_refresh(&mut self) -> PluginTask<ForumMessage> {
        self.store_coord
            .spawn_stats(|store| store.stats(), |stats_gen, stats| {
                ForumMessage::StoreStatsLoaded { stats_gen, stats }
            })
    }

    fn spawn_save_thread(
        &mut self,
        tab_id: TabId,
        thread: ForumThreadState,
        canonical: String,
        explicit_archive: bool,
        token: ArchiveMutationToken,
    ) -> PluginTask<ForumMessage> {
        let arch = self.effective_archive_settings();
        let site_id = thread.site_id.clone();
        let thread_id = thread.thread_id;
        self.store_coord.spawn_write_and_stats(
            move |store| {
                let r = store.save_thread(&thread, &canonical, explicit_archive, &arch);
                (r, store.stats())
            },
            move |stats_gen, result, stats| ForumMessage::ThreadPersisted {
                tab_id,
                site_id,
                thread_id,
                token,
                result,
                stats_gen,
                stats,
            },
        )
    }

    pub fn effective_data_dir(&self) -> PathBuf {
        self.settings
            .custom_data_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.data_dir.clone())
    }

    pub fn store(&self) -> &ForumStore {
        self.store_coord.store()
    }

    pub fn rebuild_store(&mut self) {
        let dir = self.effective_data_dir();
        self.store_coord.replace_store(ForumStore::new(&dir));
    }

    pub fn sync_settings_drafts(&mut self) {
        let eff_layout = self.settings.effective_card_layout(self.global_card_layout);
        self.max_card_width_draft = eff_layout.max_card_width.to_string();
        let eff_arch = self.effective_archive_settings();
        self.archive_drafts = ArchiveSettingsDrafts::from_settings(eff_arch);
    }

    pub fn resolve_site<'a>(
        &'a self,
        probed_site: Option<&'a ForumSite>,
        site_id: &str,
    ) -> Option<&'a ForumSite> {
        probed_site
            .filter(|s| s.site_id == site_id)
            .or_else(|| self.settings.site_registry.by_id(site_id))
    }

    /// Resolves a canonical `https://...` URL for `route`, honoring a `PrivateTab`'s ephemeral
    /// `probed_site` when the site is not in the persistent `site_registry`.
    pub fn canonical_url_for_tab(
        &self,
        sess: Option<&ForumTabSession>,
        route: &ForumRoute,
    ) -> String {
        if let Some(probed) = sess.and_then(|s| s.probed_site.as_ref())
            && route.site_id() == Some(probed.site_id.as_str())
        {
            let mut reg = self.settings.site_registry.clone();
            if reg.by_id(&probed.site_id).is_none() {
                reg.sites.push(probed.clone());
            }
            return route.canonical_url(&reg);
        }
        route.canonical_url(&self.settings.site_registry)
    }

    /// Returns a URL suitable for `CrossUrlRequest` child-tab routing (prefixed with `forum:`
    /// when the target site is an unregistered `PrivateTab`-probed site).
    pub fn nav_url_for_tab(&self, sess: Option<&ForumTabSession>, route: &ForumRoute) -> String {
        let url = self.canonical_url_for_tab(sess, route);
        if let Some(sid) = route.site_id()
            && self.settings.site_registry.by_id(sid).is_none()
            && !url.starts_with("forum:")
        {
            return format!("forum:{url}");
        }
        url
    }

    pub fn effective_archive_settings(&self) -> ArchiveSettings {
        self.settings
            .effective_archive_settings(&self.global_archive_settings)
    }

    pub(crate) fn spawn_fetch_for_route(
        &self,
        tab_id: TabId,
        route: &ForumRoute,
        probed_site: Option<&ForumSite>,
        is_private: bool,
        append: bool,
    ) -> Option<PluginTask<ForumMessage>> {
        let client = self.client.clone();
        match route.clone() {
            ForumRoute::SiteIndex { site_id } => {
                let site = self.resolve_site(probed_site, &site_id)?.clone();
                Some(PluginTask::perform(
                    async move {
                        let result = client.fetch_site_index(&site, is_private).await;
                        ForumMessage::SiteIndexFetched {
                            tab_id,
                            site_id,
                            result,
                        }
                    },
                    std::convert::identity,
                ))
            }
            ForumRoute::Subforum {
                site_id,
                subforum_id,
                slug,
                page,
            } => {
                let site = self.resolve_site(probed_site, &site_id)?.clone();
                let route_clone = route.clone();
                Some(PluginTask::perform(
                    async move {
                        let result = client
                            .fetch_subforum(&site, subforum_id, &slug, page, is_private)
                            .await;
                        ForumMessage::ListingFetched {
                            tab_id,
                            route: route_clone,
                            append,
                            result,
                        }
                    },
                    std::convert::identity,
                ))
            }
            ForumRoute::WhatsNew { site_id, page } => {
                let site = self.resolve_site(probed_site, &site_id)?.clone();
                let route_clone = route.clone();
                Some(PluginTask::perform(
                    async move {
                        let result = client.fetch_whats_new(&site, page, is_private).await;
                        ForumMessage::ListingFetched {
                            tab_id,
                            route: route_clone,
                            append,
                            result,
                        }
                    },
                    std::convert::identity,
                ))
            }
            ForumRoute::Thread {
                site_id,
                thread_id,
                slug,
                page,
                ..
            } => {
                let site = self.resolve_site(probed_site, &site_id)?.clone();
                let route_clone = route.clone();
                Some(PluginTask::perform(
                    async move {
                        let result = client
                            .fetch_thread_page(
                                &site,
                                thread_id,
                                &slug,
                                page,
                                is_private,
                                RequestPriority::Interactive,
                            )
                            .await;
                        ForumMessage::ThreadPageFetched {
                            tab_id,
                            route: route_clone,
                            append,
                            result,
                        }
                    },
                    std::convert::identity,
                ))
            }
            ForumRoute::Member {
                site_id,
                member_id,
                slug,
            } => {
                let site = self.resolve_site(probed_site, &site_id)?.clone();
                Some(PluginTask::perform(
                    async move {
                        let result = client
                            .fetch_member(&site, member_id, &slug, is_private)
                            .await;
                        ForumMessage::MemberFetched { tab_id, result }
                    },
                    std::convert::identity,
                ))
            }
            ForumRoute::ProbeUrl { raw_url } => Some(PluginTask::perform(
                async move {
                    let result = client.probe_unregistered_url(&raw_url, is_private).await;
                    ForumMessage::ProbeCompleted { tab_id, result }
                },
                std::convert::identity,
            )),
        }
    }

    fn apply_fetch_error(&self, sess: &mut ForumTabSession, err: ForumFetchError) {
        match err {
            ForumFetchError::AuthOrChallengeRequired {
                status,
                site_id,
                url,
                detail,
            } => {
                let domain = self
                    .resolve_site(sess.probed_site.as_ref(), &site_id)
                    .and_then(ForumSite::cookie_domain)
                    .or_else(|| {
                        url::Url::parse(&url)
                            .ok()
                            .and_then(|u| u.host_str().map(crate::model::site::normalize_host))
                    })
                    .unwrap_or_else(|| site_id.clone());
                let is_challenge = detail.contains("challenge") || detail.contains("WAF");
                sess.auth_recovery =
                    scry_plugin_sdk::http::classify_auth_recovery(&domain, &url, status, is_challenge);
                sess.error = Some(format!("HTTP {status} ({detail}) — browser cookies required"));
            }
            other => {
                sess.error = Some(other.to_string());
            }
        }
    }

    fn activate_tab_route(
        &mut self,
        tab_id: TabId,
        route: ForumRoute,
        is_private: bool,
        state: &mut PluginStateRef<'_, ForumRoute, ForumTabSession>,
        outcome: &mut PluginOutcome<ForumRoute, ForumMessage>,
    ) {
        // Preserve already-loaded tab state (scroll, focus, expanded replies, loaded pages)
        // when switching back to a live tab; only re-fetch if stale per `auto_refresh_secs`.
        if let Some(existing) = state.tabs.get_mut(tab_id) {
            let route_matches = existing.route == route
                || (matches!(route, ForumRoute::ProbeUrl { .. }) && existing.probed_site.is_some());
            if route_matches {
                if existing.is_loading {
                    return;
                }
                let last_fetched = existing
                    .thread
                    .as_ref()
                    .map(|t| t.fetched_at_unix)
                    .or_else(|| existing.listing.as_ref().map(|l| l.fetched_at_unix))
                    .or_else(|| existing.site_index.as_ref().map(|i| i.fetched_at_unix))
                    .or_else(|| existing.member.as_ref().map(|m| m.fetched_at_unix));
                if let Some(ts) = last_fetched {
                    let refresh_secs = self.settings.auto_refresh_secs;
                    let is_stale = refresh_secs > 0
                        && crate::engine::now_unix().saturating_sub(ts) >= refresh_secs;
                    if is_stale && !existing.is_loading {
                        let active_route = existing.route.clone();
                        let probed = existing.probed_site.clone();
                        existing.is_loading = true;
                        if let Some(task) = self.spawn_fetch_for_route(
                            tab_id,
                            &active_route,
                            probed.as_ref(),
                            is_private,
                            false,
                        ) {
                            outcome.tasks = task;
                        }
                    }
                    return;
                }
            }
        }

        let mut sess = ForumTabSession::new(route.clone(), &self.settings);

        let fetch_task = self.spawn_fetch_for_route(tab_id, &route, None, is_private, false);
        let clear_loading = fetch_task.is_none();

        // Offline-first hydration from SQLite off the UI thread (strictly skipped for PrivateTab!)
        let cache_task = if !is_private
            && !matches!(route, ForumRoute::Member { .. } | ForumRoute::ProbeUrl { .. })
        {
            let store = self.store().clone();
            let cache_route = route.clone();
            Some(PluginTask::future(async move {
                let r_for_blocking = cache_route.clone();
                let (site_index, listing, thread) =
                    tokio::task::spawn_blocking(move || match &r_for_blocking {
                        ForumRoute::SiteIndex { site_id } => {
                            (store.load_site_index(site_id).ok().flatten(), None, None)
                        }
                        ForumRoute::Subforum {
                            site_id,
                            subforum_id,
                            slug,
                            page,
                        } => {
                            let sf_key =
                                subforum_id.map_or_else(|| slug.clone(), |id| id.to_string());
                            let key = format!("subforum:{site_id}:{sf_key}:{page}");
                            (None, store.load_listing(&key).ok().flatten(), None)
                        }
                        ForumRoute::WhatsNew { site_id, page } => {
                            let key = format!("whats_new:{site_id}:{page}");
                            (None, store.load_listing(&key).ok().flatten(), None)
                        }
                        ForumRoute::Thread {
                            site_id, thread_id, ..
                        } => (
                            None,
                            None,
                            store.load_thread(site_id, *thread_id).ok().flatten(),
                        ),
                        ForumRoute::Member { .. } | ForumRoute::ProbeUrl { .. } => {
                            (None, None, None)
                        }
                    })
                    .await
                    .unwrap_or((None, None, None));
                ForumMessage::CacheHydrated(Box::new(ForumCacheHydrated {
                    tab_id,
                    route: cache_route,
                    site_index,
                    listing,
                    thread,
                    clear_loading,
                }))
            }))
        } else {
            None
        };

        sess.is_loading = fetch_task.is_some() || cache_task.is_some();
        let mut tasks = Vec::new();
        if let Some(ct) = cache_task {
            tasks.push(ct);
        }
        if let Some(task) = fetch_task {
            tasks.push(task);
        }
        if !tasks.is_empty() {
            outcome.tasks = PluginTask::batch(tasks);
        }
        state.tabs.insert(tab_id, sess, is_private);
    }

    pub(crate) fn jump_to_post_in_tab(
        &self,
        tab_id: TabId,
        sess: &mut ForumTabSession,
        target_post_id: u64,
        outcome: &mut PluginOutcome<ForumRoute, ForumMessage>,
    ) -> bool {
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        if let Some((idx, (item_key, _))) = cards
            .iter()
            .enumerate()
            .find(|(_, (_, s))| s.post_id == Some(target_post_id) && !s.is_inline_nested)
        {
            let cur_key = cards
                .get(sess.stream.focused_idx)
                .map(|(k, _)| *k)
                .unwrap_or(0);
            sess.jump_list.record_jump(StreamJumpEntry {
                item_key: cur_key,
                sub_key: None,
                scroll_y: sess.stream.scroll_y,
            });
            sess.stream.focused_idx = idx;
            outcome.scroll_intents.push(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: *item_key,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                },
            });
            true
        } else {
            false
        }
    }
}

impl ForumCore {
    pub(crate) fn build_lightbox_item(
        &self,
        url: &str,
        filename_hint: &str,
        title_hint: &str,
        is_private: bool,
    ) -> MediaLightboxItem {
        let raw_name = if !filename_hint.is_empty() {
            filename_hint
        } else {
            url.rsplit('/')
                .next()
                .and_then(|s| s.split('?').next())
                .filter(|s| !s.is_empty())
                .unwrap_or("image.jpg")
        };
        let filename = scry_plugin_sdk::sanitize_saved_media_filename(raw_name);
        let fetcher_client = self.client.clone();
        let fetcher_url = url.to_string();
        let fetcher = scry_plugin_sdk::MediaBytesFetcher::new(move || {
            let client = fetcher_client.clone();
            let u = fetcher_url.clone();
            async move { client.fetch_media_bytes(&u, is_private).await }
        });
        MediaLightboxItem {
            media_key: MediaKey::ephemeral(url.to_string()),
            fallback_thumbnail: None,
            kind: CardMediaTileKind::Image,
            title: if title_hint.is_empty() {
                filename.clone()
            } else {
                title_hint.to_string()
            },
            subtitle: url.to_string(),
            suggested_filename: filename,
            external_url: Some(url.to_string()),
            natural_dims: None,
            original_fetcher: Some(fetcher),
            source_item_key: None,
        }
    }
}

impl PluginCore for ForumCore {
    type Route = ForumRoute;
    type TabState = ForumTabSession;
    type Message = ForumMessage;
    type Settings = ForumSettings;

    fn id(&self) -> &'static str {
        FORUM_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "Forums"
    }

    fn short_display_name(&self) -> &str {
        "Forums"
    }

    fn description(&self) -> &'static str {
        "Multi-engine desktop forum reader (XenForo 2.x) with quote-backlink recursive nesting and SQLite archiving"
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.settings = settings;
        self.settings.site_registry.ensure_builtins();
        self.data_dir = ctx.plugin_data_dir.clone();
        self.config_file = ctx.config_file.clone();
        self.is_sandboxed = ctx.is_sandboxed;
        let primary_domain = self
            .settings
            .site_registry
            .sites
            .first()
            .and_then(ForumSite::cookie_domain)
            .unwrap_or_else(|| "localhost".to_string());
        self.cookies = SharedCookieStore::load_from_path(
            ctx.plugin_data_dir.join("cookies.json"),
            &primary_domain,
            &self.cookie_domains(),
        );
        self.cookies.set_default_user_agent(&ctx.default_user_agent);
        self.client = ForumClient::new(
            Arc::clone(&self.rate_limiter),
            self.cookies.clone(),
            ctx.is_sandboxed,
        );
        self.on_proxy_policy_changed(&ctx.proxy_policy);
        self.link_embeds.sync_from_context(ctx);
        self.rebuild_store();
        self.sync_settings_drafts();
        self.spawn_store_stats_refresh()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn apply_settings(
        &mut self,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        let data_dir_changed = self.settings.custom_data_dir != settings.custom_data_dir;
        self.settings = settings;
        self.settings.site_registry.ensure_builtins();
        if data_dir_changed {
            self.rebuild_store();
            self.cached_store_stats = ForumStoreStats::default();
        }
        self.sync_settings_drafts();
    }

    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy) {
        self.link_embeds.sync_proxy_policy(policy);
        if let Err(err) = self.client.set_proxy_policy(policy) {
            tracing::warn!(
                plugin = "forum",
                proxy = %policy.redacted_display(),
                error = %err,
                "Failed to apply live ProxyPolicy; forum client failing closed"
            );
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.global_card_layout = settings.card_layout;
        self.global_archive_settings = settings.archive;
        self.cookies
            .set_default_user_agent(&settings.default_user_agent);
        self.link_embeds.sync_shell_settings(settings);
        self.sync_settings_drafts();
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

    fn cookie_store(&self) -> Option<SharedCookieStore> {
        Some(self.cookies.clone())
    }

    fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
        build_forum_cookie_domains(&self.settings.site_registry)
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(route.canonical_url(&self.settings.site_registry)),
            default_title: route.display_title(&self.settings.site_registry),
            display_type: match route {
                ForumRoute::SiteIndex { .. } => "Forum Index".to_string(),
                ForumRoute::Subforum { .. } => "Subforum".to_string(),
                ForumRoute::WhatsNew { .. } => "What's New".to_string(),
                ForumRoute::Thread { .. } => "Forum Thread".to_string(),
                ForumRoute::Member { .. } => "Forum Member".to_string(),
                ForumRoute::ProbeUrl { .. } => "Forum".to_string(),
            },
            icon: "F".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        raw: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let route = ForumRoute::parse(raw, &self.settings.site_registry)?;
        let title = route.display_title(&self.settings.site_registry);
        Some((
            NavAction::FocusOrOpen {
                title,
                route,
                focus: true,
            },
            PluginTask::none(),
        ))
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        keybinds::default_forum_keybind_specs()
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        settings_spec::forum_settings_sections()
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        self.build_settings_section_spec(section_id)
    }

    fn update(
        &mut self,
        _ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut outcome = PluginOutcome::none();

        match msg {
            ForumMessage::CacheHydrated(payload) => {
                let ForumCacheHydrated {
                    tab_id,
                    route,
                    site_index,
                    listing,
                    thread,
                    clear_loading,
                } = *payload;
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && sess.route == route
                {
                    if sess.site_index.is_none()
                        && let Some(idx) = site_index
                    {
                        sess.site_index = Some(idx);
                    }
                    if sess.listing.is_none()
                        && let Some(l) = listing
                    {
                        sess.listing = Some(l);
                    }
                    if sess.thread.is_none()
                        && let Some((st, archived)) = thread
                    {
                        sess.is_archived = archived;
                        sess.thread = Some(st);
                    }
                    if clear_loading {
                        sess.is_loading = false;
                    }
                }
                if let Some(sess) = state.tabs.get(tab_id) {
                    let is_private = state.topology.is_tab_private(tab_id);
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            ForumMessage::LinkEmbedAction { tab_id, action } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let task = self.link_embeds.handle_action(
                    tab_id,
                    is_private,
                    action,
                    state.media,
                    &mut outcome,
                    ForumMessage::LinkEmbedResolved,
                );
                Self::push_task(&mut outcome.tasks, task);
            }
            ForumMessage::LinkEmbedResolved(ev) => {
                if state.tabs.get(ev.tab_id).is_some() {
                    self.link_embeds.handle_resolved(ev, state.media);
                }
            }
            ForumMessage::RefreshTab(tab_id) => {
                let is_private = state.topology.is_tab_private(tab_id);
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    if sess.is_loading {
                        return outcome;
                    }
                    let route = sess.route.clone();
                    let probed = sess.probed_site.clone();
                    sess.is_loading = true;
                    sess.error = None;
                    sess.auth_recovery = None;
                    if let Some(task) = self.spawn_fetch_for_route(
                        tab_id,
                        &route,
                        probed.as_ref(),
                        is_private,
                        false,
                    ) {
                        outcome.tasks = task;
                    }
                }
            }
            ForumMessage::SiteIndexFetched {
                tab_id,
                site_id,
                result,
            } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let mut persist_page: Option<(String, ForumSiteIndexPage)> = None;
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.is_loading = false;
                    match result {
                        Ok(page) => {
                            sess.error = None;
                            sess.auth_recovery = None;
                            outcome.title_updates.push((tab_id, page.site_title.clone()));
                            if !is_private {
                                persist_page = Some((site_id.clone(), page.clone()));
                            }
                            sess.site_index = Some(page);
                            if !sess.search_query.is_empty() {
                                sess.recompute_search_matches(
                                    &self.settings,
                                    self.global_card_layout,
                                );
                            }
                        }
                        Err(e) => self.apply_fetch_error(sess, e),
                    }
                }
                if let Some((sid, page_bg)) = persist_page {
                    let arch = self.effective_archive_settings();
                    let task = self.store_coord.spawn_stats(
                        move |store| {
                            let _ = store.save_site_index(&sid, &page_bg, &arch);
                            store.stats()
                        },
                        |stats_gen, stats| ForumMessage::StoreStatsLoaded { stats_gen, stats },
                    );
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            ForumMessage::ListingFetched {
                tab_id,
                route,
                append,
                result,
            } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let mut persist_listing: Option<(String, ForumListingPage)> = None;
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.is_loading = false;
                    sess.is_loading_more = false;
                    match result {
                        Ok(page) => {
                            sess.error = None;
                            sess.auth_recovery = None;
                            outcome.title_updates.push((tab_id, page.title.clone()));
                            if !is_private {
                                let cache_key = match &route {
                                    ForumRoute::Subforum {
                                        site_id,
                                        subforum_id,
                                        slug,
                                        ..
                                    } => {
                                        let sf_key = subforum_id
                                            .map_or_else(|| slug.clone(), |id| id.to_string());
                                        format!("subforum:{site_id}:{sf_key}:{}", page.current_page)
                                    }
                                    ForumRoute::WhatsNew { site_id, .. } => {
                                        format!("whats_new:{site_id}:{}", page.current_page)
                                    }
                                    _ => format!("listing:{}:{}", page.site_id, page.current_page),
                                };
                                persist_listing = Some((cache_key, page.clone()));
                            }
                            if append && let Some(ref mut existing) = sess.listing {
                                let mut seen: HashSet<u64> =
                                    existing.threads.iter().map(|t| t.thread_id).collect();
                                for t in page.threads {
                                    if seen.insert(t.thread_id) {
                                        existing.threads.push(t);
                                    }
                                }
                                existing.current_page = page.current_page;
                                existing.total_pages = existing.total_pages.max(page.total_pages);
                                existing.fetched_at_unix = page.fetched_at_unix;
                            } else {
                                sess.listing = Some(page);
                            }
                            if !sess.search_query.is_empty() {
                                sess.recompute_search_matches(
                                    &self.settings,
                                    self.global_card_layout,
                                );
                            }
                        }
                        Err(e) => self.apply_fetch_error(sess, e),
                    }
                }
                if let Some((cache_key, page_bg)) = persist_listing {
                    let arch = self.effective_archive_settings();
                    let task = self.store_coord.spawn_stats(
                        move |store| {
                            let _ = store.save_listing(
                                &cache_key,
                                &page_bg.site_id,
                                &page_bg,
                                &arch,
                            );
                            store.stats()
                        },
                        |stats_gen, stats| ForumMessage::StoreStatsLoaded { stats_gen, stats },
                    );
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            ForumMessage::ThreadPageFetched {
                tab_id,
                route,
                append,
                result,
            } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let focus_post = match &route {
                    ForumRoute::Thread { focus_post_id, .. } => *focus_post_id,
                    _ => None,
                };
                let mut persist_thread: Option<(ForumThreadState, String, bool, ArchiveMutationToken)> =
                    None;
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.is_loading = false;
                    sess.is_loading_more = false;
                    match result {
                        Ok(tp) => {
                            sess.error = None;
                            sess.auth_recovery = None;
                            outcome.title_updates.push((tab_id, tp.title.clone()));
                            let canonical = route.canonical_url(&self.settings.site_registry);
                            if append && let Some(ref mut existing) = sess.thread {
                                existing.merge_page(tp);
                            } else {
                                sess.thread = Some(ForumThreadState::from_page(tp));
                            }
                            if !is_private && let Some(ref st) = sess.thread {
                                persist_thread = Some((
                                    st.clone(),
                                    canonical,
                                    sess.is_archived,
                                    sess.archive_mutation.begin_background_persist(),
                                ));
                            }
                            if !sess.search_query.is_empty() {
                                sess.recompute_search_matches(
                                    &self.settings,
                                    self.global_card_layout,
                                );
                            }
                            if let Some(pid) = focus_post {
                                let _ = self.jump_to_post_in_tab(tab_id, sess, pid, &mut outcome);
                            }
                        }
                        Err(e) => self.apply_fetch_error(sess, e),
                    }
                }
                if let Some((st, canonical, archived_flag, token)) = persist_thread {
                    let task =
                        self.spawn_save_thread(tab_id, st, canonical, archived_flag, token);
                    Self::push_task(&mut outcome.tasks, task);
                }
                if let Some(sess) = state.tabs.get(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            ForumMessage::ThreadPersisted {
                tab_id,
                site_id,
                thread_id,
                token,
                result,
                stats_gen,
                stats,
            } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && sess.thread.as_ref().is_some_and(|t| {
                        t.site_id == site_id && t.thread_id == thread_id
                    })
                {
                    let res = sess
                        .archive_mutation
                        .reconcile(token, result, &mut sess.is_archived);
                    if let Some(toast) = res.error_toast {
                        outcome.push_tab_toast(
                            tab_id,
                            toast,
                            Some(std::time::Duration::from_secs(3)),
                        );
                    }
                }
            }
            ForumMessage::StoreStatsLoaded { stats_gen, stats } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
            }
            ForumMessage::MemberFetched { tab_id, result } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.is_loading = false;
                    match result {
                        Ok(prof) => {
                            sess.error = None;
                            sess.auth_recovery = None;
                            outcome.title_updates.push((tab_id, prof.username.clone()));
                            sess.member = Some(prof);
                        }
                        Err(e) => self.apply_fetch_error(sess, e),
                    }
                }
            }
            ForumMessage::ProbeCompleted { tab_id, result } => {
                let is_private = state.topology.is_tab_private(tab_id);
                match result {
                    Ok(probed) => {
                        // PrivateTab Isolation: never mutate persistent site_registry or trigger
                        // save_settings when probing inside a PrivateTab!
                        if !is_private
                            && !self
                                .settings
                                .site_registry
                                .sites
                                .iter()
                                .any(|s| s.site_id == probed.site.site_id)
                        {
                            self.settings.site_registry.sites.push(probed.site.clone());
                            outcome.save_settings = true;
                        }
                        let resolved_route = url::Url::parse(&probed.final_url)
                            .ok()
                            .and_then(|u| ForumRoute::parse_for_site(&u, &probed.site))
                            .unwrap_or(ForumRoute::SiteIndex {
                                site_id: probed.site.site_id.clone(),
                            });
                        if let Some(sess) = state.tabs.get_mut(tab_id) {
                            sess.is_loading = false;
                            sess.error = None;
                            sess.probed_site = Some(probed.site.clone());
                            sess.route = resolved_route.clone();
                            let now = crate::engine::now_unix();
                            let mut resolved_title: Option<String> = None;
                            match resolved_route {
                                ForumRoute::SiteIndex { .. } => {
                                    let idx = crate::engine::xenforo2::parse_site_index(
                                        &probed.site,
                                        &probed.html,
                                        now,
                                    );
                                    resolved_title = Some(idx.site_title.clone());
                                    outcome.title_updates.push((tab_id, idx.site_title.clone()));
                                    sess.site_index = Some(idx);
                                }
                                ForumRoute::Subforum {
                                    subforum_id,
                                    ref slug,
                                    page,
                                    ..
                                } => {
                                    let l = crate::engine::xenforo2::parse_listing_page(
                                        &probed.site,
                                        &probed.html,
                                        subforum_id,
                                        slug,
                                        page,
                                        now,
                                    );
                                    resolved_title = Some(l.title.clone());
                                    outcome.title_updates.push((tab_id, l.title.clone()));
                                    sess.listing = Some(l);
                                }
                                ForumRoute::WhatsNew { page, .. } => {
                                    let l = crate::engine::xenforo2::parse_listing_page(
                                        &probed.site,
                                        &probed.html,
                                        None,
                                        "What's New",
                                        page,
                                        now,
                                    );
                                    resolved_title = Some(l.title.clone());
                                    outcome.title_updates.push((tab_id, l.title.clone()));
                                    sess.listing = Some(l);
                                }
                                ForumRoute::Thread {
                                    thread_id,
                                    ref slug,
                                    page,
                                    focus_post_id,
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
                                    resolved_title = Some(tp.title.clone());
                                    outcome.title_updates.push((tab_id, tp.title.clone()));
                                    sess.thread = Some(ForumThreadState::from_page(tp));
                                    if let Some(pid) = focus_post_id {
                                        let _ = self.jump_to_post_in_tab(
                                            tab_id,
                                            sess,
                                            pid,
                                            &mut outcome,
                                        );
                                    }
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
                                    resolved_title = Some(prof.username.clone());
                                    outcome.title_updates.push((tab_id, prof.username.clone()));
                                    sess.member = Some(prof);
                                }
                                ForumRoute::ProbeUrl { .. } => {}
                            }
                            outcome.route_updates.push(RouteInPlaceUpdate {
                                tab_id,
                                route: resolved_route,
                                new_title: resolved_title,
                                record_history: false,
                            });
                        }
                    }
                    Err(e) => {
                        if let Some(sess) = state.tabs.get_mut(tab_id) {
                            sess.is_loading = false;
                            self.apply_fetch_error(sess, e);
                        }
                    }
                }
            }
            ForumMessage::LoadNextPage(tab_id) => {
                let is_private = state.topology.is_tab_private(tab_id);
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && !sess.is_loading_more
                {
                    let probed = sess.probed_site.clone();
                    let next_route = if let Some(ref thread) = sess.thread {
                        if thread.has_next_page() {
                            Some(ForumRoute::Thread {
                                site_id: thread.site_id.clone(),
                                thread_id: thread.thread_id,
                                slug: thread.slug.clone(),
                                page: thread.highest_loaded_page().saturating_add(1),
                                focus_post_id: None,
                            })
                        } else {
                            None
                        }
                    } else if let Some(ref listing) = sess.listing {
                        if listing.current_page < listing.total_pages {
                            match &sess.route {
                                ForumRoute::Subforum {
                                    site_id,
                                    subforum_id,
                                    slug,
                                    ..
                                } => Some(ForumRoute::Subforum {
                                    site_id: site_id.clone(),
                                    subforum_id: *subforum_id,
                                    slug: slug.clone(),
                                    page: listing.current_page.saturating_add(1),
                                }),
                                ForumRoute::WhatsNew { site_id, .. } => {
                                    Some(ForumRoute::WhatsNew {
                                        site_id: site_id.clone(),
                                        page: listing.current_page.saturating_add(1),
                                    })
                                }
                                _ => None,
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(nr) = next_route {
                        sess.is_loading_more = true;
                        if let Some(task) = self.spawn_fetch_for_route(
                            tab_id,
                            &nr,
                            probed.as_ref(),
                            is_private,
                            true,
                        ) {
                            outcome.tasks = task;
                        }
                    }
                }
            }
            ForumMessage::LoadPrevPage(tab_id) => {
                let is_private = state.topology.is_tab_private(tab_id);
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && !sess.is_loading_more
                    && let Some(ref thread) = sess.thread
                    && thread.has_prev_page()
                {
                    let probed = sess.probed_site.clone();
                    let prev_route = ForumRoute::Thread {
                        site_id: thread.site_id.clone(),
                        thread_id: thread.thread_id,
                        slug: thread.slug.clone(),
                        page: thread.lowest_loaded_page().saturating_sub(1).max(1),
                        focus_post_id: None,
                    };
                    sess.is_loading_more = true;
                    if let Some(task) = self.spawn_fetch_for_route(
                        tab_id,
                        &prev_route,
                        probed.as_ref(),
                        is_private,
                        true,
                    ) {
                        outcome.tasks = task;
                    }
                }
            }
            ForumMessage::ToggleArchiveThread(tab_id) => {
                if state.topology.is_tab_private(tab_id) {
                    return outcome;
                }
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && let Some(ref thread) = sess.thread
                {
                    let (token, new_archived, toast) =
                        sess.archive_mutation.begin_optimistic_toggle(&mut sess.is_archived);
                    if !new_archived {
                        sess.archive_all_progress = None;
                    }
                    let canonical = sess.route.canonical_url(&self.settings.site_registry);
                    let thread_bg = thread.clone();
                    let site_id = thread.site_id.clone();
                    let thread_id = thread.thread_id;
                    let arch = self.effective_archive_settings();
                    outcome.push_tab_toast(tab_id, toast, Some(std::time::Duration::from_secs(2)));
                    let task = self.store_coord.spawn_write_and_stats(
                        move |store| {
                            let r = if new_archived {
                                store
                                    .save_thread(&thread_bg, &canonical, true, &arch)
                                    .map(|_| true)
                                    .map_err(|e| e.to_string())
                            } else {
                                store
                                    .set_thread_archived(&thread_bg.site_id, thread_id, false)
                                    .map(|_| false)
                                    .map_err(|e| e.to_string())
                            };
                            (r, store.stats())
                        },
                        move |stats_gen, result, stats| ForumMessage::ThreadPersisted {
                            tab_id,
                            site_id,
                            thread_id,
                            token,
                            result,
                            stats_gen,
                            stats,
                        },
                    );
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            ForumMessage::ArchiveAllPages(tab_id) => {
                if state.topology.is_tab_private(tab_id) {
                    return outcome;
                }
                let mut persist_req: Option<(ForumThreadState, String, ArchiveMutationToken)> =
                    None;
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && sess.archive_all_progress.is_none()
                    && let Some(ref thread) = sess.thread
                {
                    let cap = self.settings.max_archive_all_pages.max(1);
                    let target_max = thread.total_pages.min(cap);
                    let canonical = sess.route.canonical_url(&self.settings.site_registry);
                    let token = sess
                        .archive_mutation
                        .begin_optimistic_archive(&mut sess.is_archived);
                    persist_req = Some((thread.clone(), canonical, token));

                    // Find first unloaded page in 1..=target_max
                    if let Some(next_page) = (1..=target_max).find(|p| !thread.pages.contains_key(p))
                        && let Some(site) = self.settings.site_registry.by_id(&thread.site_id).cloned()
                    {
                        let site_id = thread.site_id.clone();
                        let thread_id = thread.thread_id;
                        let slug = thread.slug.clone();
                        sess.archive_all_progress = Some((thread.pages.len() as u32, target_max));
                        let client = self.client.clone();
                        Self::push_task(
                            &mut outcome.tasks,
                            PluginTask::perform(
                                async move {
                                    let result = client
                                        .fetch_thread_page(
                                            &site,
                                            thread_id,
                                            &slug,
                                            next_page,
                                            false,
                                            RequestPriority::Background,
                                        )
                                        .await;
                                    ForumMessage::ArchiveAllPagesStep {
                                        tab_id,
                                        site_id,
                                        thread_id,
                                        slug,
                                        next_page,
                                        target_max_page: target_max,
                                        result,
                                    }
                                },
                                std::convert::identity,
                            ),
                        );
                    }
                }
                if let Some((thread_bg, canonical, token)) = persist_req {
                    let task =
                        self.spawn_save_thread(tab_id, thread_bg, canonical, true, token);
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            ForumMessage::ArchiveAllPagesStep {
                tab_id,
                site_id,
                thread_id,
                slug,
                next_page: _,
                target_max_page,
                result,
            } => {
                if state.topology.is_tab_private(tab_id) {
                    return outcome;
                }
                let mut persist_req: Option<(ForumThreadState, String, ArchiveMutationToken)> =
                    None;
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    if !sess.is_archived || sess.archive_all_progress.is_none() {
                        sess.archive_all_progress = None;
                        return outcome;
                    }
                    match result {
                        Ok(tp) => {
                            let canonical = sess.route.canonical_url(&self.settings.site_registry);
                            if let Some(ref mut thread) = sess.thread
                                && thread.site_id == site_id
                                && thread.thread_id == thread_id
                            {
                                thread.merge_page(tp);
                                persist_req = Some((
                                    thread.clone(),
                                    canonical,
                                    sess.archive_mutation.begin_background_persist(),
                                ));
                                let loaded = thread.pages.len() as u32;
                                let eff_max = thread.total_pages.min(target_max_page);
                                if let Some(next_p) =
                                    (1..=eff_max).find(|p| !thread.pages.contains_key(p))
                                    && let Some(site) =
                                        self.settings.site_registry.by_id(&site_id).cloned()
                                {
                                    sess.archive_all_progress = Some((loaded, eff_max));
                                    let client = self.client.clone();
                                    let slug_c = slug.clone();
                                    Self::push_task(
                                        &mut outcome.tasks,
                                        PluginTask::perform(
                                            async move {
                                                let res = client
                                                    .fetch_thread_page(
                                                        &site,
                                                        thread_id,
                                                        &slug_c,
                                                        next_p,
                                                        false,
                                                        RequestPriority::Background,
                                                    )
                                                    .await;
                                                ForumMessage::ArchiveAllPagesStep {
                                                    tab_id,
                                                    site_id,
                                                    thread_id,
                                                    slug: slug_c,
                                                    next_page: next_p,
                                                    target_max_page: eff_max,
                                                    result: res,
                                                }
                                            },
                                            std::convert::identity,
                                        ),
                                    );
                                } else {
                                    sess.archive_all_progress = None;
                                }
                            } else {
                                sess.archive_all_progress = None;
                            }
                        }
                        Err(e) => {
                            sess.archive_all_progress = None;
                            self.apply_fetch_error(sess, e);
                        }
                    }
                }
                if let Some((thread_bg, canonical, token)) = persist_req {
                    let task =
                        self.spawn_save_thread(tab_id, thread_bg, canonical, true, token);
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            ForumMessage::ToggleListingViewMode(tab_id) => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let cur = sess.effective_listing_view_mode(&self.settings);
                    sess.listing_view_mode_override = Some(if cur == ListingViewMode::Catalog {
                        ListingViewMode::Stream
                    } else {
                        ListingViewMode::Catalog
                    });
                    sess.load_more_focused = false;
                }
            }
            ForumMessage::ToggleInlineReplies { tab_id, path } => {
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && !sess.selected_only_filter
                {
                    sess.toggle_flat_replies_at_path(path);
                }
            }
            ForumMessage::ToggleSpoiler {
                tab_id,
                post_id,
                spoiler_idx,
            } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let key = (post_id, spoiler_idx);
                    if !sess.revealed_spoilers.remove(&key) {
                        sess.revealed_spoilers.insert(key);
                    }
                }
            }
            ForumMessage::ToggleMediaExpand { tab_id, url } => {
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && !sess.expanded_media_urls.remove(&url)
                {
                    sess.expanded_media_urls.insert(url);
                }
            }
            ForumMessage::OpenMediaLightbox { tab_id, url, alt } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let item = self.build_lightbox_item(&url, "", &alt, is_private);
                outcome.open_lightbox = Some(MediaLightboxRequest {
                    items: vec![item],
                    initial_index: 0,
                    is_private,
                });
            }
            ForumMessage::OpenLink {
                tab_id,
                target,
                background,
                force_external,
            } => match target {
                ForumLinkTarget::Route(route) => {
                    let sess_ref = state.tabs.get(tab_id);
                    let url = if force_external {
                        self.canonical_url_for_tab(sess_ref, &route)
                    } else {
                        self.nav_url_for_tab(sess_ref, &route)
                    };
                    if force_external {
                        outcome.cross_url_actions.push(CrossUrlRequest {
                            source_tab: Some(tab_id),
                            url,
                            mode: CrossUrlMode::ForceExternal,
                        });
                    } else {
                        outcome.cross_url_actions.push(CrossUrlRequest {
                            source_tab: Some(tab_id),
                            url,
                            mode: if background {
                                CrossUrlMode::OpenChildBackground
                            } else {
                                CrossUrlMode::OpenChild
                            },
                        });
                    }
                }
                ForumLinkTarget::JumpToPost(pid) => {
                    if let Some(sess) = state.tabs.get_mut(tab_id) {
                        let _ = self.jump_to_post_in_tab(tab_id, sess, pid, &mut outcome);
                    }
                }
                ForumLinkTarget::ToggleInlineReplies(path) => {
                    if let Some(sess) = state.tabs.get_mut(tab_id)
                        && !sess.selected_only_filter
                    {
                        sess.toggle_flat_replies_at_path(path);
                    }
                }
                ForumLinkTarget::ToggleSpoiler {
                    post_id,
                    spoiler_idx,
                } => {
                    if let Some(sess) = state.tabs.get_mut(tab_id) {
                        let key = (post_id, spoiler_idx);
                        if !sess.revealed_spoilers.remove(&key) {
                            sess.revealed_spoilers.insert(key);
                        }
                    }
                }
                ForumLinkTarget::ExternalUrl(url) => {
                    outcome.cross_url_actions.push(CrossUrlRequest {
                        source_tab: Some(tab_id),
                        url,
                        mode: if force_external {
                            CrossUrlMode::ForceExternal
                        } else if background {
                            CrossUrlMode::OpenChildBackground
                        } else {
                            CrossUrlMode::OpenChild
                        },
                    });
                }
            },
            ForumMessage::Noop => {}
            ForumMessage::FocusCard { tab_id, index } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.stream.focused_idx = index;
                    sess.load_more_focused = false;
                }
            }
            ForumMessage::RevealStub { tab_id, card_key } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.revealed_stubs.insert(card_key);
                }
            }
            ForumMessage::StreamScrolled {
                tab_id,
                scroll_y,
                viewport_width,
                viewport_height,
                content_height,
            } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    if scroll_y.is_finite() {
                        sess.stream.scroll_y = scroll_y.max(0.0);
                    }
                    if viewport_width.is_finite() && viewport_width > 0.0 {
                        sess.stream.viewport_width = viewport_width;
                    }
                    if viewport_height.is_finite() && viewport_height > 0.0 {
                        sess.stream.viewport_height = viewport_height;
                    }
                    if content_height.is_finite() && content_height > 0.0 {
                        sess.stream.content_height = content_height;
                    }
                }
            }
            ForumMessage::CatalogScrolled {
                tab_id,
                scroll_y,
                cols,
                viewport_width,
                viewport_height,
                content_height,
            } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    if scroll_y.is_finite() {
                        sess.stream.scroll_y = scroll_y.max(0.0);
                    }
                    sess.catalog_cols = cols.max(1);
                    if viewport_width.is_finite() && viewport_width > 0.0 {
                        sess.stream.viewport_width = viewport_width;
                    }
                    if viewport_height.is_finite() && viewport_height > 0.0 {
                        sess.stream.viewport_height = viewport_height;
                    }
                    if content_height.is_finite() && content_height > 0.0 {
                        sess.stream.content_height = content_height;
                    }
                }
            }
            ForumMessage::ToggleSelection { tab_id, item_key } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.stream.selection.toggle(item_key);
                    if sess.stream.selection.is_empty() {
                        sess.selected_only_filter = false;
                    }
                }
            }
            ForumMessage::ClearSelection(tab_id) => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.stream.selection.clear();
                    sess.selected_only_filter = false;
                }
            }
            ForumMessage::ToggleSelectedOnly(tab_id) => {
                if let Some(sess) = state.tabs.get_mut(tab_id)
                    && !sess.stream.selection.is_empty()
                {
                    sess.selected_only_filter = !sess.selected_only_filter;
                }
            }
            ForumMessage::ScreenshotSelected(tab_id) => {
                outcome
                    .stream_screenshot_intents
                    .push(StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::SelectedOrFocused,
                    });
            }
            ForumMessage::AuthRecoveryAction { tab_id, action } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let fallback_site = self.settings.site_registry.sites.first();
                let fallback_domain = fallback_site
                    .and_then(ForumSite::cookie_domain)
                    .unwrap_or_else(|| "localhost".to_string());
                let fallback_url = fallback_site
                    .map(ForumSite::site_index_url)
                    .unwrap_or_else(|| "https://localhost/".to_string());
                let (domain, browser_url) = state
                    .tabs
                    .get(tab_id)
                    .map(|s| {
                        let dom = s
                            .auth_recovery
                            .as_ref()
                            .map(|r| r.domain.clone())
                            .or_else(|| {
                                s.route
                                    .site_id()
                                    .and_then(|sid| self.resolve_site(s.probed_site.as_ref(), sid))
                                    .and_then(ForumSite::cookie_domain)
                            })
                            .unwrap_or_else(|| fallback_domain.clone());
                        let url = s
                            .auth_recovery
                            .as_ref()
                            .map(|r| r.browser_url.clone())
                            .unwrap_or_else(|| s.route.canonical_url(&self.settings.site_registry));
                        (dom, url)
                    })
                    .unwrap_or_else(|| (fallback_domain, fallback_url));
                match scry_plugin_sdk::classify_auth_recovery_action(
                    Some(tab_id),
                    None,
                    is_private,
                    domain,
                    browser_url,
                    action,
                    Vec::new(),
                    true,
                ) {
                    scry_plugin_sdk::AuthRecoveryActionEffect::RetryNow => {
                        if let Some(sess) = state.tabs.get_mut(tab_id) {
                            let route = sess.route.clone();
                            let probed = sess.probed_site.clone();
                            sess.auth_recovery = None;
                            sess.error = None;
                            sess.is_loading = true;
                            if let Some(task) = self.spawn_fetch_for_route(
                                tab_id,
                                &route,
                                probed.as_ref(),
                                is_private,
                                false,
                            ) {
                                outcome.tasks = task;
                            }
                        }
                    }
                    scry_plugin_sdk::AuthRecoveryActionEffect::EmitRequest(req) => {
                        outcome.auth_recovery_requests.push(req);
                    }
                }
            }
            ForumMessage::ToggleSiteEnabled(site_id) => {
                if let Some(site) = self.settings.site_registry.by_id_mut(&site_id) {
                    site.enabled = !site.enabled;
                    outcome.save_settings = true;
                }
            }
            ForumMessage::RemoveCustomSite(site_id) => {
                if self.settings.site_registry.remove_custom_site(&site_id) {
                    outcome.save_settings = true;
                }
            }
            ForumMessage::SetNewSiteName(v) => self.new_site_name = v,
            ForumMessage::SetNewSiteUrl(v) => self.new_site_url = v,
            ForumMessage::SetNewSiteCookiePrefix(v) => self.new_site_cookie_prefix = v,
            ForumMessage::AddCustomSite => {
                match self.settings.site_registry.add_custom_site(
                    self.new_site_name.clone(),
                    self.new_site_url.clone(),
                    self.new_site_cookie_prefix.clone(),
                ) {
                    Ok(site) => {
                        self.site_form_status =
                            Some(format!("Added '{}' ({})", site.name, site.base_url));
                        self.new_site_name.clear();
                        self.new_site_url.clear();
                        self.new_site_cookie_prefix = "xf_".to_string();
                        outcome.save_settings = true;
                    }
                    Err(e) => {
                        self.site_form_status = Some(e);
                    }
                }
            }
            ForumMessage::SetDefaultListingViewMode(m) => {
                self.settings.default_listing_view_mode = m;
                outcome.save_settings = true;
            }
            ForumMessage::SetMaxNestedIndentDepth(d) => {
                self.settings.max_nested_indent_depth = d.clamp(1, 12);
                outcome.save_settings = true;
            }
            ForumMessage::SetMaxArchiveAllPages(cap) => {
                self.settings.max_archive_all_pages = cap.clamp(5, 200);
                outcome.save_settings = true;
            }
            ForumMessage::SetAutoRefreshSecs(secs) => {
                self.settings.auto_refresh_secs = secs.min(3600);
                outcome.save_settings = true;
            }
            ForumMessage::SetFilterRulesText(text) => {
                self.settings.filter_rules = parse_forum_filter_rules_text(&text);
                outcome.save_settings = true;
            }
            ForumMessage::CardLayoutAction(action) => {
                scry_plugin_sdk::apply_plugin_card_layout_policy(
                    &mut self.settings.card_layout_override,
                    self.global_card_layout,
                    &mut self.max_card_width_draft,
                    action,
                    &mut outcome,
                );
            }
            ForumMessage::ArchiveSettingsAction(action) => {
                scry_plugin_sdk::apply_plugin_archive_policy(
                    &mut self.settings.archive_override,
                    &mut self.archive_drafts,
                    self.global_archive_settings,
                    action,
                    &mut outcome,
                );
            }
            ForumMessage::ClearRollingCache => {
                let task = self.store_coord.spawn_stats(
                    |store| {
                        let _ = store.clear_rolling_cache();
                        store.stats()
                    },
                    |stats_gen, stats| ForumMessage::StoreStatsLoaded { stats_gen, stats },
                );
                Self::push_task(&mut outcome.tasks, task);
            }
            ForumMessage::SetCustomDataDir(dir) => {
                let trimmed = dir.trim();
                self.settings.custom_data_dir = (!trimmed.is_empty()).then(|| trimmed.to_string());
                self.rebuild_store();
                let task = self.spawn_store_stats_refresh();
                Self::push_task(&mut outcome.tasks, task);
                outcome.save_settings = true;
            }
        }

        outcome
    }

    fn tab_scroll_restore(
        &self,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
    ) -> Option<(StreamScrollerKind, f32)> {
        let sess = state.tab(tab_id)?;
        let scroller = if sess.route.is_listing()
            && sess.effective_listing_view_mode(&self.settings) == ListingViewMode::Catalog
        {
            StreamScrollerKind::Catalog
        } else {
            StreamScrollerKind::Primary
        };
        Some((scroller, sess.stream.scroll_y.max(0.0)))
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
                scry_core::RefreshWave::from_active(s.is_loading)
            })
    }

    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)> {
        let eff = self.settings.effective_card_layout(self.global_card_layout);
        Some((eff.card_width_mode, eff.max_card_width as f32))
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut outcome = PluginOutcome::none();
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
                self.activate_tab_route(tab_id, route, is_private, &mut state, &mut outcome);
                if let Some(sess) = state.tabs.get(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut outcome.tasks, task);
                }
            }
            PluginEvent::AllPrivateClosed => {
                self.cookies.clear_private_overlay();
                self.link_embeds.on_all_private_closed();
            }
            PluginEvent::ProfilePathsChanged(ctx) => {
                self.link_embeds.sync_profile_paths(ctx.embed_cache_dir);
            }
            PluginEvent::KeybindAction(action_id) => {
                return self.handle_keybind_action(ctx, state, &action_id, None);
            }
            PluginEvent::CountedKeybindAction { action_id, count } => {
                return self.handle_keybind_action(ctx, state, &action_id, Some(count));
            }
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.search_query = query;
                    sess.search_cursor = None;
                    sess.recompute_search_matches(&self.settings, self.global_card_layout);
                    if let Some(&first_key) = sess.search_matches.first() {
                        let cards = sess.project_cards(
                            &self.settings,
                            self.global_card_layout,
                            TimestampDisplayMode::Relative,
                        );
                        if let Some(idx) = cards.iter().position(|(k, _)| *k == first_key) {
                            sess.stream.focused_idx = idx;
                        }
                        let scroller = if sess.route.is_listing()
                            && sess.effective_listing_view_mode(&self.settings)
                                == ListingViewMode::Catalog
                        {
                            StreamScrollerKind::Catalog
                        } else {
                            StreamScrollerKind::Primary
                        };
                        outcome.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller,
                            op: ScrollOp::AlignItem {
                                item_key: first_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                }
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    if sess.search_query != query {
                        sess.search_query = query;
                        sess.recompute_search_matches(&self.settings, self.global_card_layout);
                    }
                    let count = sess.search_matches.len();
                    if count > 0 {
                        let next_idx = match sess.search_cursor {
                            Some(cur) if forward => (cur + 1) % count,
                            Some(cur) => cur.checked_sub(1).unwrap_or(count - 1),
                            None if forward => 0,
                            None => count - 1,
                        };
                        sess.search_cursor = Some(next_idx);
                        if let Some(&item_key) = sess.search_matches.get(next_idx) {
                            let cards = sess.project_cards(
                                &self.settings,
                                self.global_card_layout,
                                TimestampDisplayMode::Relative,
                            );
                            if let Some(idx) = cards.iter().position(|(k, _)| *k == item_key) {
                                sess.stream.focused_idx = idx;
                            }
                            let scroller = if sess.route.is_listing()
                                && sess.effective_listing_view_mode(&self.settings)
                                    == ListingViewMode::Catalog
                            {
                                StreamScrollerKind::Catalog
                            } else {
                                StreamScrollerKind::Primary
                            };
                            outcome.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller,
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
            PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.search_highlight = enabled;
                }
            }
            PluginEvent::SearchClosed { tab_id } => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.search_query.clear();
                    sess.search_matches.clear();
                    sess.search_cursor = None;
                }
            }
            PluginEvent::AuthRecoveryResolved(res) => {
                let mut retry_info: Option<(TabId, bool, ForumRoute, Option<ForumSite>)> = None;
                let _ = scry_plugin_sdk::apply_auth_recovery_resolved(
                    &res,
                    state.tabs,
                    |tid| state.topology.is_tab_private(tid),
                    true,
                    |s| &mut s.auth_recovery,
                    |tid, is_priv, sess| {
                        sess.error = None;
                        sess.is_loading = true;
                        retry_info = Some((tid, is_priv, sess.route.clone(), sess.probed_site.clone()));
                    },
                );
                if let Some((tid, is_priv, route, probed)) = retry_info
                    && let Some(task) =
                        self.spawn_fetch_for_route(tid, &route, probed.as_ref(), is_priv, false)
                {
                    outcome.tasks = task;
                }
            }
            _ => {}
        }
        outcome
    }

    fn search_status(
        &self,
        tab_id: TabId,
        _query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        let Some(sess) = snap.tab(tab_id) else {
            return SearchStatus::default();
        };
        SearchStatus {
            match_count: sess.search_matches.len(),
            current_match_idx: sess.search_cursor,
        }
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        if snap.is_tab_private(tab_id) {
            return Vec::new();
        }
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let Some(ref listing) = sess.listing else {
            return Vec::new();
        };
        let source_label = route.display_title(&self.settings.site_registry);
        listing
            .threads
            .iter()
            .map(|t| {
                let target_route = ForumRoute::Thread {
                    site_id: listing.site_id.clone(),
                    thread_id: t.thread_id,
                    slug: t.slug.clone(),
                    page: 1,
                    focus_post_id: None,
                };
                FeedItem {
                    id: format!("forum:{}:{}", listing.site_id, t.thread_id),
                    plugin_id: FORUM_PLUGIN_ID.to_string(),
                    plugin_badge: "FORUM".to_string(),
                    source_tab_id: tab_id,
                    source_label: source_label.clone(),
                    author: (!t.author.is_empty()).then(|| t.author.clone()),
                    title: Some(t.title.clone()),
                    body_summary: t.snippet.clone().unwrap_or_default(),
                    timestamp_unix: t.last_post_utc.max(t.created_utc) as i64,
                    timestamp_display: String::new(),
                    footer_badges: vec![format!("{} replies", t.reply_count)],
                    target_url: target_route.canonical_url(&self.settings.site_registry),
                    ..Default::default()
                }
            })
            .collect()
    }

    fn archive_screenshot_dir(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<PathBuf> {
        if snap.is_tab_private(tab_id) {
            return None;
        }
        let site = route.site_id()?;
        Some(self.effective_data_dir().join("screenshots").join(site))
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
        let is_private = ctx.is_private || state.is_tab_private(tab_id);
        let sess = state
            .tab(tab_id)
            .ok_or_else(|| format!("Forum tab {tab_id:?} not found"))?;
        let all_cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            ctx.timestamp_display_mode,
        );
        if all_cards.is_empty() {
            return Err("No forum cards available to capture".to_string());
        }
        let mut captured_cards: Vec<ForumCardSpec> = match scope {
            ScreenshotCaptureScope::SelectedOrFocused => {
                scry_core::collect_selected_or_focused_with_inline_children(
                    &all_cards,
                    sess.stream.focused_idx,
                    |(k, _)| sess.stream.selection.contains(*k),
                    |(_, spec)| spec.is_inline_nested,
                )
                .into_iter()
                .map(|idx| all_cards[idx].1.clone())
                .collect()
            }
            ScreenshotCaptureScope::FullStream => {
                all_cards.into_iter().map(|(_, s)| s).collect()
            }
        };
        if scope == ScreenshotCaptureScope::SelectedOrFocused && !captured_cards.is_empty() {
            let min_raw = captured_cards
                .iter()
                .map(|c| c.raw_depth)
                .min()
                .unwrap_or(0);
            if min_raw > 0 {
                for c in &mut captured_cards {
                    c.raw_depth = c.raw_depth.saturating_sub(min_raw);
                }
            }
        }
        let render_width = if let Some(w) = render_width_override {
            (w as f32).clamp(240.0, 4096.0)
        } else if sess.stream.viewport_width >= 240.0 {
            sess.stream.viewport_width.clamp(240.0, 4096.0)
        } else {
            960.0
        };
        let layout = self
            .settings
            .effective_card_layout(self.global_card_layout);
        let metadata = build_screenshot_filename_context(&sess.route, sess, scope);
        let archive_screenshots_dir = (!is_private)
            .then(|| {
                sess.route
                    .site_id()
                    .map(|s| self.effective_data_dir().join("screenshots").join(s))
            })
            .flatten();
        let job = ForumScreenshotJob {
            tab_id,
            captured_cards,
            expanded_media_urls: sess.expanded_media_urls.clone(),
            settings: self.settings.clone(),
            global_card_layout: self.global_card_layout,
            render_width,
            font_scale: ctx.effective_post_font_scale(),
            crop_to_content_width: layout.card_width_mode != CardWidthMode::Expand
                && render_width_override.is_none(),
            effective_theme,
        };
        let mut std_job = job.to_standard_screenshot_job();
        self.link_embeds.apply_to_screenshot_cards(
            "forum",
            tab_id,
            is_private,
            &mut std_job.cards,
            state.media,
        );
        Ok(PreparedStreamScreenshot {
            plugin_id: FORUM_PLUGIN_ID.to_string(),
            tab_id,
            is_private,
            metadata,
            preformatted_filename: None,
            archive_screenshots_dir,
            payload: Box::new(std_job),
        })
    }

    fn agent_ops(&self) -> Option<Arc<dyn scry_plugin_sdk::PluginAgentOps>> {
        Some(Arc::new(agent_bridge::ForumAgentOps::new(
            self.settings.clone(),
            self.cookies.clone(),
            Arc::clone(&self.rate_limiter),
        )))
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
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let mut out = Vec::new();
        for (key, spec) in cards {
            let text: String = spec.body_spans.iter().map(|s| s.text.as_str()).collect();
            let author = spec
                .header_chips
                .first()
                .map(|c| c.text.as_str())
                .unwrap_or("");
            if let Some(m) = matcher.first_match_range(&text) {
                out.push(scry_plugin_sdk::OpenTabMatch {
                    item_key: key,
                    author: author.to_string(),
                    snippet: scry_core::build_search_snippet(&text, Some(m.0), 140),
                    score: 100,
                });
            } else if matcher.first_match_range(author).is_some() {
                out.push(scry_plugin_sdk::OpenTabMatch {
                    item_key: key,
                    author: author.to_string(),
                    snippet: scry_core::build_search_snippet(&text, None, 140),
                    score: 85,
                });
            }
        }
        out
    }

    fn focus_item_in_tab(
        &mut self,
        tab_id: TabId,
        item_key: u64,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut outcome = PluginOutcome::none();
        if let Some(sess) = state.tab_mut(tab_id) {
            let cards = sess.project_cards(
                &self.settings,
                self.global_card_layout,
                TimestampDisplayMode::Relative,
            );
            if let Some(idx) = cards.iter().position(|(k, _)| *k == item_key) {
                sess.stream.focused_idx = idx;
                outcome.scroll_intents.push(ScrollIntent {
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
        outcome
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
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        if cards.is_empty() {
            return Vec::new();
        }
        let total = cards.len();
        let search_q = if sess.search_highlight && !sess.search_query.trim().is_empty() {
            sess.search_query.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
        let items: Vec<scry_core::MinimapItem> = cards
            .iter()
            .enumerate()
            .map(|(idx, (item_key, card))| {
                let preview = card
                    .header_chips
                    .first()
                    .map(|c| c.text.as_str())
                    .unwrap_or("");
                let is_search_match = !search_q.is_empty()
                    && (card
                        .header_chips
                        .iter()
                        .any(|c| c.text.to_ascii_lowercase().contains(&search_q))
                        || card
                            .body_spans
                            .iter()
                            .any(|s| s.text.to_ascii_lowercase().contains(&search_q)));
                scry_core::MinimapItem {
                    item_key: *item_key,
                    has_media: !card.media.is_empty(),
                    is_search_match,
                    is_highlight: idx == 0 || card.is_op || card.is_sticky,
                    density: (card.raw_depth as f32 / 6.0).clamp(0.0, 1.0),
                    tooltip: scry_core::MinimapItem::format_tooltip(idx, total, preview),
                }
            })
            .collect();
        vec![scry_core::ContextSidebarPanelSpec::minimap(
            scry_core::MinimapSpec::from_stream_items(
                items,
                Some(sess.stream.focused_idx),
                sess.stream.scroll_y,
                sess.stream.viewport_height,
                sess.stream.content_height,
                140.0,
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
        let total = sess
            .project_cards(
                &self.settings,
                self.global_card_layout,
                TimestampDisplayMode::Relative,
            )
            .len();
        if total == 0 {
            return PluginOutcome::none();
        }
        let (_, target_y) = sess.stream.scrub_minimap_ratio(ratio, total, 140.0);
        let scroller = if sess.route.is_listing()
            && sess.effective_listing_view_mode(&self.settings) == ListingViewMode::Catalog
        {
            StreamScrollerKind::Catalog
        } else {
            StreamScrollerKind::Primary
        };
        PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller,
            op: ScrollOp::ScrollToY(target_y),
        })
    }

    fn collect_visible_hint_targets(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
        viewport_width: f32,
        viewport_height: f32,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::HintCandidate> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let page = crate::core::page_spec::project_forum_page_spec(
            self,
            tab_id,
            route,
            sess,
            is_private,
            TimestampDisplayMode::Relative,
        );
        let plugin_id = self.id();
        page.collect_visible_hints(
            &sess.stream,
            plugin_id,
            tab_id,
            viewport_width,
            viewport_height,
            |msg, hint_id, _item_key| match msg {
                ForumMessage::OpenLink {
                    target: ForumLinkTarget::Route(r),
                    ..
                } => {
                    let url = self.nav_url_for_tab(Some(sess), r);
                    if hint_id.starts_with("cat:") {
                        Some(scry_core::HintCandidate::plugin_action(
                            hint_id.clone(),
                            plugin_id,
                            tab_id,
                            hint_id,
                            Some(url),
                        ))
                    } else {
                        Some(scry_core::HintCandidate::open_url(hint_id, url))
                    }
                }
                ForumMessage::OpenLink {
                    target: ForumLinkTarget::ExternalUrl(u),
                    ..
                } => Some(scry_core::HintCandidate::open_url(hint_id, u.clone())),
                ForumMessage::OpenLink {
                    target: ForumLinkTarget::JumpToPost(pid),
                    ..
                } => Some(scry_core::HintCandidate::plugin_action(
                    hint_id,
                    plugin_id,
                    tab_id,
                    format!("jump:{pid}"),
                    None,
                )),
                ForumMessage::LinkEmbedAction { action, .. } => {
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
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let update_ctx = PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private,
            current_window: None,
            window_size: scry_core::Size2D::new(1200.0, 800.0),
            modifiers: scry_core::KeyModifiers::EMPTY,
            ..Default::default()
        };
        if target_id == "cat:load_more" {
            return self.update(update_ctx, state, ForumMessage::LoadNextPage(tab_id));
        }
        if let Some(action) = scry_plugin_sdk::decode_link_embed_hint_action(target_id, kind) {
            return self.update(
                update_ctx,
                state,
                ForumMessage::LinkEmbedAction { tab_id, action },
            );
        }
        if let Some(pid_str) = target_id.strip_prefix("jump:")
            && let Ok(pid) = pid_str.parse::<u64>()
        {
            let mut out = PluginOutcome::none();
            if let Some(sess) = state.tab_mut(tab_id) {
                let _ = self.jump_to_post_in_tab(tab_id, sess, pid, &mut out);
            }
            return out;
        }
        if let Some(key_str) = target_id.strip_prefix("cat:")
            && let Ok(item_key) = key_str.parse::<u64>()
            && let Some(sess) = state.tab(tab_id)
        {
            let empty = HashSet::new();
            let projected = sess.project_catalog_tiles(
                &self.settings,
                TimestampDisplayMode::Relative,
                &empty,
            );
            if let Some((target_route, _)) =
                projected.into_iter().find(|(_, t)| t.item_key == item_key)
            {
                let bg = matches!(
                    kind,
                    scry_core::HintActivationKind::Secondary
                        | scry_core::HintActivationKind::Background
                );
                let title = target_route.display_title(&self.settings.site_registry);
                let mut out = PluginOutcome::none();
                out.nav_actions.push((
                    Some(tab_id),
                    if bg {
                        NavAction::OpenBackground {
                            route: target_route,
                            title,
                        }
                    } else {
                        NavAction::OpenNew {
                            route: target_route,
                            title,
                        }
                    },
                ));
                return out;
            }
        }
        PluginOutcome::none()
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        crate::cli::FORUM_CLI_SUBCOMMAND_SPECS
    }

    fn claims_cli_url(&self, _ctx: &PluginContext, url: &str) -> bool {
        ForumRoute::parse(url, &self.settings.site_registry).is_some()
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        crate::cli::execute_forum_cli(ctx, subcommand, args)
    }
}

#[cfg(test)]
mod proxy_wiring_tests {
    use super::*;
    use scry_plugin_sdk::PluginCore;

    #[test]
    fn forum_core_on_proxy_policy_changed_updates_client_live() {
        let mut core = ForumCore::new();
        let manual = scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        core.on_proxy_policy_changed(&manual);
        assert_eq!(core.client.proxy_policy(), manual);
        core.on_proxy_policy_changed(&scry_core::ProxyPolicy::direct());
        assert_eq!(core.client.proxy_policy(), scry_core::ProxyPolicy::direct());
    }
}
