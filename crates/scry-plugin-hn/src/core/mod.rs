//! Toolkit-independent [`PluginCore`] implementation for Hacker News (`HnCore`).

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
    ArchiveSettings, CardLayoutSettings, CardWidthMode, CatalogTileSpec, CustomColors, FeedItem,
    KeybindScope, ListingViewMode, NavAction, PluginCliSubcommand, PluginKeybindSpec,
    PluginTabStore, ScreenshotCaptureScope, ScreenshotFilenameContext, StreamJumpEntry, TabBadge,
    TabId, TimestampDisplayMode, VirtualStream,
};
use scry_plugin_sdk::plugin::{
    CrossUrlMode, CrossUrlRequest, PluginCore, PluginEvent, PluginOutcome, PluginSnapshot,
    PluginStateRef, PluginTask, PluginUpdateContext, PreparedStreamScreenshot,
};
use scry_plugin_sdk::{
    ArchiveMutationState, ArchiveMutationToken, ArchiveSettingsAction, CardLayoutSettingsAction,
    PluginContext, PluginRouteMeta, PluginSettingsSection, ScrollAlignMode, ScrollIntent, ScrollOp,
    ScrollSlot, SettingsSectionSpec, StoreCoordinator, StreamScreenshotIntent, StreamScrollerKind,
};

use crate::client::{DEFAULT_HN_ALGOLIA_BASE_URL, DEFAULT_HN_FIREBASE_BASE_URL, HnClient};
use crate::model::comment::{HnCommentTree, HnFlatCommentRow};
use crate::model::html::{HnLinkTarget, hn_html_to_plain_text};
use crate::model::route::{HnFeedKind, HnRoute, HnSearchSort, HnThreadSort};
use crate::model::settings::{
    HnFilterAction, HnSettings, HnThreadViewMode, parse_hn_filter_rules_text,
};
use crate::model::story::{HnListingPage, HnStory};
use crate::store::{HnStore, HnStoreStats};

use self::card_spec::{
    HnCardSpec, HnNestedCardNode, build_hn_nested_tree, project_comment_card, project_story_card,
    project_story_catalog_tile, project_user_profile_card,
};

pub const HN_PLUGIN_ID: &str = "hn";

/// Stable deterministic `u64` stream key from an HN card string key (`story:<id>`, `comment:<id>`, etc.).
pub fn hn_card_stream_key(key: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    "hn_card_v1".hash(&mut h);
    key.hash(&mut h);
    h.finish()
}

/// Offscreen PNG screenshot job prepared by [`HnCore::prepare_stream_screenshot`].
#[derive(Debug, Clone)]
pub struct HnScreenshotJob {
    pub tab_id: TabId,
    pub tab_state: HnTabSession,
    pub captured_cards: Vec<HnCardSpec>,
    pub settings: HnSettings,
    pub global_card_layout: CardLayoutSettings,
    pub is_private: bool,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
}

impl HnScreenshotJob {
    /// Projects this job into the canonical [`scry_core::StandardScreenshotJob`] rendered by
    /// `standard_screenshot_renderer()`.
    pub fn to_standard_screenshot_job(&self) -> scry_core::StandardScreenshotJob {
        let layout = self.settings.effective_card_layout(self.global_card_layout);
        let mut raw_cards: Vec<scry_core::StreamCardSpec<HnMessage>> = self
            .captured_cards
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                crate::core::page_spec::hn_card_to_stream_card(
                    spec,
                    self.tab_id,
                    i,
                    false,
                    false,
                    false,
                )
            })
            .collect();
        scry_core::mark_flat_nested_parent_quote_references(&mut raw_cards, &[]);
        let cards = raw_cards.into_iter().map(|c| c.into_unit()).collect();
        scry_core::StandardScreenshotJob {
            plugin_prefix: "hn",
            cards,
            max_visual_depth: self.settings.max_comment_indent_depth,
            width_mode: layout.card_width_mode,
            max_card_width: layout.max_card_width as f32,
            render_width: self.render_width,
            font_scale: self.font_scale,
            crop_to_content_width: self.crop_to_content_width,
            effective_theme: self.effective_theme.clone(),
        }
    }
}

/// Per-tab state owned by [`HnCore`] for an open [`HnRoute`].
#[derive(Debug, Clone)]
pub struct HnTabSession {
    pub route: HnRoute,
    pub listing: Option<HnListingPage>,
    pub thread: Option<HnCommentTree>,
    pub thread_sort: HnThreadSort,
    pub thread_view_mode_override: Option<HnThreadViewMode>,
    pub listing_view_mode_override: Option<ListingViewMode>,
    pub catalog_navigation_mode_override: Option<scry_core::CatalogNavigationMode>,
    pub is_loading: bool,
    pub is_loading_more: bool,
    pub error: Option<String>,
    pub last_refreshed_unix: Option<u64>,
    pub is_archived: bool,
    pub archive_mutation: ArchiveMutationState,
    pub collapsed_comments: HashSet<u64>,
    pub flat_expanded_replies: scry_core::FlatReplyTree<u64>,
    pub revealed_stubs: HashSet<String>,
    pub filter_query: String,
    pub stream: VirtualStream<String>,
    pub catalog_cols: usize,
    pub catalog_scroll_y: f32,
    pub load_more_focused: bool,
    pub selected_only_filter: bool,
    pub search_query: String,
    pub search_matches: Vec<u64>,
    pub search_cursor: Option<usize>,
    pub search_highlight: bool,
}

impl Default for HnTabSession {
    fn default() -> Self {
        Self::new(
            HnRoute::Feed {
                kind: HnFeedKind::Top,
            },
            &HnSettings::default(),
        )
    }
}

impl HnTabSession {
    pub fn new(route: HnRoute, settings: &HnSettings) -> Self {
        Self {
            route,
            listing: None,
            thread: None,
            thread_sort: settings.default_thread_sort,
            thread_view_mode_override: None,
            listing_view_mode_override: None,
            catalog_navigation_mode_override: None,
            is_loading: false,
            is_loading_more: false,
            error: None,
            last_refreshed_unix: None,
            is_archived: false,
            archive_mutation: ArchiveMutationState::default(),
            collapsed_comments: HashSet::new(),
            flat_expanded_replies: scry_core::FlatReplyTree::new(Self::MAX_FLAT_INLINE_NESTED_DEPTH),
            revealed_stubs: HashSet::new(),
            filter_query: String::new(),
            stream: VirtualStream::default(),
            catalog_cols: 3,
            catalog_scroll_y: 0.0,
            load_more_focused: false,
            selected_only_filter: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            search_cursor: None,
            search_highlight: true,
        }
    }

    pub const MAX_FLAT_INLINE_NESTED_DEPTH: usize = 10;

    pub fn flat_card_key_for_path(path: &[u64]) -> String {
        if path.len() <= 1 {
            format!("comment:{}", path.first().copied().unwrap_or(0))
        } else {
            let parts: Vec<String> = path.iter().map(u64::to_string).collect();
            format!("flat:{}", parts.join(":"))
        }
    }

    pub fn flat_expanded_replies_hash(&self) -> u64 {
        self.flat_expanded_replies.state_hash()
    }

    fn flat_children_by_parent(
        &self,
        settings: &HnSettings,
    ) -> HashMap<u64, Vec<HnFlatCommentRow>> {
        let Some(ref tree) = self.thread else {
            return HashMap::new();
        };
        let rows = tree.project_rows(
            true,
            self.thread_sort,
            settings.hide_dead_comments,
            &HashSet::new(),
            settings.max_comment_indent_depth,
        );
        let mut map: HashMap<u64, Vec<HnFlatCommentRow>> = HashMap::new();
        for row in rows {
            if let Some(pid) = row.parent_comment_id {
                let hidden = settings
                    .filter_rules
                    .iter()
                    .any(|r| r.matches_comment(&row.comment) && r.action == HnFilterAction::Hide);
                if !hidden {
                    map.entry(pid).or_default().push(row);
                }
            }
        }
        map
    }

    pub fn toggle_flat_replies_at_path(&mut self, path: Vec<u64>, settings: &HnSettings) -> bool {
        let children_map = self.flat_children_by_parent(settings);
        self.flat_expanded_replies
            .toggle_at_path(path, |p| {
                p.last()
                    .is_some_and(|leaf_id| children_map.get(leaf_id).is_some_and(|v| !v.is_empty()))
            })
            .is_expanded()
    }

    pub fn toggle_all_flat_replies(&mut self, settings: &HnSettings) -> bool {
        if !self.flat_expanded_replies.is_empty() {
            self.flat_expanded_replies.clear();
            return false;
        }
        let children_map = self.flat_children_by_parent(settings);
        self.flat_expanded_replies
            .toggle_all_roots(children_map.into_keys())
    }

    pub fn expand_full_flat_subtree_at_path(
        &mut self,
        start_path: Vec<u64>,
        settings: &HnSettings,
    ) -> usize {
        let children_map = self.flat_children_by_parent(settings);
        self.flat_expanded_replies
            .expand_full_subtree(start_path, |path| {
                path.last()
                    .and_then(|leaf_id| children_map.get(leaf_id))
                    .map(|kids| kids.iter().map(|c| c.comment.id).collect())
                    .unwrap_or_default()
            })
    }

    /// Uncollapses `root_comment_id` and all of its descendant comments in `Threaded` mode
    /// without disturbing collapsed state on unrelated branches.
    pub fn expand_threaded_subtree(&mut self, root_comment_id: u64) -> bool {
        let Some(ref tree) = self.thread else {
            return false;
        };
        fn collect_subtree_ids(
            nodes: &[crate::model::HnCommentNode],
            target: u64,
            inside: bool,
            out: &mut Vec<u64>,
        ) {
            for node in nodes {
                let now_inside = inside || node.comment.id == target;
                if now_inside {
                    out.push(node.comment.id);
                }
                collect_subtree_ids(&node.children, target, now_inside, out);
            }
        }
        let mut ids = Vec::new();
        collect_subtree_ids(&tree.roots, root_comment_id, false, &mut ids);
        let mut changed = false;
        for id in ids {
            if self.collapsed_comments.remove(&id) {
                changed = true;
            }
        }
        changed
    }

    pub fn effective_thread_view_mode(&self, settings: &HnSettings) -> HnThreadViewMode {
        self.thread_view_mode_override
            .unwrap_or(settings.thread_view_mode)
    }

    pub fn effective_listing_view_mode(&self, settings: &HnSettings) -> ListingViewMode {
        self.listing_view_mode_override
            .unwrap_or(settings.default_listing_view_mode)
    }

    pub fn effective_catalog_navigation_mode(
        &self,
        settings: &HnSettings,
        global_layout: CardLayoutSettings,
    ) -> scry_core::CatalogNavigationMode {
        self.catalog_navigation_mode_override.unwrap_or_else(|| {
            settings
                .effective_card_layout(global_layout)
                .catalog_navigation_mode
        })
    }

    pub fn has_more_listing(&self) -> bool {
        self.listing.as_ref().is_some_and(HnListingPage::has_more)
    }

    /// Projects the active tab into ordered `(stream_key, HnCardSpec)` stream cards.
    pub fn project_cards(
        &self,
        settings: &HnSettings,
        global_layout: CardLayoutSettings,
        ts_mode: TimestampDisplayMode,
    ) -> Vec<(u64, HnCardSpec)> {
        let mut cards: Vec<(u64, HnCardSpec)> = Vec::new();
        let filter_lower = self.filter_query.trim().to_ascii_lowercase();

        if let Some(ref tree) = self.thread {
            let root_card = project_story_card(
                &tree.story,
                None,
                true,
                false,
                settings,
                global_layout,
                ts_mode,
            );
            cards.push((root_card.stream_key, root_card));

            let flat_mode = self.effective_thread_view_mode(settings) == HnThreadViewMode::Flat;
            let rows: Vec<HnFlatCommentRow> = tree.project_rows(
                flat_mode,
                self.thread_sort,
                settings.hide_dead_comments,
                &self.collapsed_comments,
                settings.max_comment_indent_depth,
            );
            let flat_children = if flat_mode && !self.flat_expanded_replies.is_empty() {
                self.flat_children_by_parent(settings)
            } else {
                HashMap::new()
            };

            #[allow(clippy::too_many_arguments)]
            fn emit_inline_nested_replies(
                sess: &HnTabSession,
                parent_path: &[u64],
                story_author: &str,
                flat_children: &HashMap<u64, Vec<HnFlatCommentRow>>,
                settings: &HnSettings,
                global_layout: CardLayoutSettings,
                ts_mode: TimestampDisplayMode,
                out: &mut Vec<(u64, HnCardSpec)>,
            ) {
                if parent_path.len() >= HnTabSession::MAX_FLAT_INLINE_NESTED_DEPTH {
                    return;
                }
                let Some(&parent_id) = parent_path.last() else {
                    return;
                };
                let Some(kids) = flat_children.get(&parent_id) else {
                    return;
                };
                for child_row in kids {
                    if parent_path.contains(&child_row.comment.id) {
                        continue;
                    }
                    let mut child_path = parent_path.to_vec();
                    child_path.push(child_row.comment.id);
                    let card_key = HnTabSession::flat_card_key_for_path(&child_path);
                    let is_stub = settings.filter_rules.iter().any(|r| {
                        r.matches_comment(&child_row.comment)
                            && r.action == HnFilterAction::CollapseStub
                    }) && !sess.revealed_stubs.contains(&card_key);
                    let mut nested_row = child_row.clone();
                    nested_row.visual_depth =
                        (parent_path.len() as u16).min(settings.max_comment_indent_depth);
                    let is_expanded = sess.flat_expanded_replies.contains(&child_path);
                    let spec = project_comment_card(
                        &nested_row,
                        story_author,
                        is_stub,
                        child_path.clone(),
                        is_expanded,
                        settings,
                        global_layout,
                        ts_mode,
                    );
                    out.push((spec.stream_key, spec));
                    if is_expanded && !is_stub {
                        emit_inline_nested_replies(
                            sess,
                            &child_path,
                            story_author,
                            flat_children,
                            settings,
                            global_layout,
                            ts_mode,
                            out,
                        );
                    }
                }
            }

            for row in &rows {
                let mut filtered_action: Option<HnFilterAction> = None;
                for rule in &settings.filter_rules {
                    if rule.matches_comment(&row.comment) {
                        filtered_action = Some(rule.action);
                        break;
                    }
                }
                if filtered_action == Some(HnFilterAction::Hide) {
                    continue;
                }
                let card_key = format!("comment:{}", row.comment.id);
                let is_stub = filtered_action == Some(HnFilterAction::CollapseStub)
                    && !self.revealed_stubs.contains(&card_key);
                if !filter_lower.is_empty() && !is_stub {
                    let plain = hn_html_to_plain_text(&row.comment.text_html).to_ascii_lowercase();
                    let author = row.comment.author.to_ascii_lowercase();
                    if !plain.contains(&filter_lower) && !author.contains(&filter_lower) {
                        continue;
                    }
                }
                let flat_path = if flat_mode {
                    vec![row.comment.id]
                } else {
                    Vec::new()
                };
                let is_flat_expanded = flat_mode && self.flat_expanded_replies.contains(&flat_path);
                let spec = project_comment_card(
                    row,
                    &tree.story.author,
                    is_stub,
                    flat_path.clone(),
                    is_flat_expanded,
                    settings,
                    global_layout,
                    ts_mode,
                );
                cards.push((spec.stream_key, spec));
                if is_flat_expanded && !is_stub && !row.is_collapsed {
                    emit_inline_nested_replies(
                        self,
                        &flat_path,
                        &tree.story.author,
                        &flat_children,
                        settings,
                        global_layout,
                        ts_mode,
                        &mut cards,
                    );
                }
            }
        } else if let Some(ref page) = self.listing {
            if let Some(ref profile) = page.user_profile {
                let profile_card =
                    project_user_profile_card(profile, settings, global_layout, ts_mode);
                cards.push((profile_card.stream_key, profile_card));
            }
            for (idx, story) in page.stories.iter().enumerate() {
                let mut filtered_action: Option<HnFilterAction> = None;
                for rule in &settings.filter_rules {
                    if rule.matches_story(story) {
                        filtered_action = Some(rule.action);
                        break;
                    }
                }
                if filtered_action == Some(HnFilterAction::Hide) {
                    continue;
                }
                let card_key = format!("story:{}", story.id);
                let is_stub = filtered_action == Some(HnFilterAction::CollapseStub)
                    && !self.revealed_stubs.contains(&card_key);
                if !filter_lower.is_empty() && !is_stub {
                    let title_l = story.title.to_ascii_lowercase();
                    let author_l = story.author.to_ascii_lowercase();
                    let domain_l = story
                        .effective_domain()
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if !title_l.contains(&filter_lower)
                        && !author_l.contains(&filter_lower)
                        && !domain_l.contains(&filter_lower)
                    {
                        continue;
                    }
                }
                let rank = matches!(self.route, HnRoute::Feed { .. }).then_some(idx + 1);
                let spec = project_story_card(
                    story,
                    rank,
                    false,
                    is_stub,
                    settings,
                    global_layout,
                    ts_mode,
                );
                cards.push((spec.stream_key, spec));
            }
        }

        if self.selected_only_filter && !self.stream.selection.is_empty() {
            cards.retain(|(k, _)| self.stream.selection.contains(*k));
        }
        cards
    }

    /// Projects a thread view into `(Option<(root_card_idx, HnCardSpec)>, Vec<HnNestedCardNode>)`
    /// so `HnIcedView` and `HnEguiView` render replies **inside** their parent `UniversalCard`
    /// via nested rails in both `Threaded` mode and `Flat` mode (when inline replies are expanded).
    pub fn project_thread_tree(
        &self,
        settings: &HnSettings,
        global_layout: CardLayoutSettings,
        ts_mode: TimestampDisplayMode,
    ) -> (Option<(usize, HnCardSpec)>, Vec<HnNestedCardNode>) {
        let cards = self.project_cards(settings, global_layout, ts_mode);
        build_hn_nested_tree(cards)
    }

    /// Projects listing stories into `(HnRoute, CatalogTileSpec)` pairs for shared `CatalogGrid`.
    pub fn project_catalog_tiles(
        &self,
        settings: &HnSettings,
        ts_mode: TimestampDisplayMode,
        matched_keys: &HashSet<u64>,
    ) -> Vec<(HnRoute, CatalogTileSpec)> {
        let Some(ref page) = self.listing else {
            return Vec::new();
        };
        let filter_lower = self.filter_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for (idx, story) in page.stories.iter().enumerate() {
            let mut hidden = false;
            for rule in &settings.filter_rules {
                if rule.matches_story(story) && rule.action == HnFilterAction::Hide {
                    hidden = true;
                    break;
                }
            }
            if hidden {
                continue;
            }
            if !filter_lower.is_empty() {
                let title_l = story.title.to_ascii_lowercase();
                let author_l = story.author.to_ascii_lowercase();
                let domain_l = story
                    .effective_domain()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !title_l.contains(&filter_lower)
                    && !author_l.contains(&filter_lower)
                    && !domain_l.contains(&filter_lower)
                {
                    continue;
                }
            }
            let item_key = hn_card_stream_key(&format!("story:{}", story.id));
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
            let rank = matches!(self.route, HnRoute::Feed { .. }).then_some(idx + 1);
            let tile = project_story_catalog_tile(
                story,
                rank,
                is_focused,
                is_matched,
                is_selected,
                ts_mode,
            );
            out.push((HnRoute::Item { id: story.id }, tile));
        }
        out
    }
}

#[derive(Debug, Clone)]
pub enum HnMessage {
    RefreshTab(TabId),
    CacheHydrated {
        tab_id: TabId,
        route: HnRoute,
        thread: Option<Box<crate::store::CachedThreadRecord>>,
        listing: Option<Box<crate::store::CachedListingRecord>>,
    },
    LinkEmbedAction {
        tab_id: TabId,
        action: scry_plugin_sdk::LinkEmbedAction,
    },
    LinkEmbedResolved(scry_plugin_sdk::LinkEmbedResolvedEvent),
    ListingFetched {
        tab_id: TabId,
        route: HnRoute,
        result: Result<HnListingPage, String>,
    },
    LoadMoreListing(TabId),
    MoreStoriesFetched {
        tab_id: TabId,
        result: Result<(Vec<HnStory>, usize, Option<usize>), String>,
    },
    ThreadFetched {
        tab_id: TabId,
        story_id: u64,
        result: Result<HnCommentTree, String>,
    },
    /// Off-thread SQLite persistence result for a fetched or toggled HN thread.
    ThreadPersisted {
        tab_id: TabId,
        story_id: u64,
        token: ArchiveMutationToken,
        result: Result<bool, String>,
        stats_gen: u64,
        stats: HnStoreStats,
    },
    /// Off-thread SQLite store statistics refresh.
    StoreStatsLoaded {
        stats_gen: u64,
        stats: HnStoreStats,
    },
    SwitchFeed {
        tab_id: TabId,
        kind: HnFeedKind,
    },
    SelectThreadSort {
        tab_id: TabId,
        sort: HnThreadSort,
    },
    SelectSearchSort {
        tab_id: TabId,
        sort: HnSearchSort,
    },
    ToggleThreadViewMode(TabId),
    ToggleListingViewMode(TabId),
    ToggleCommentCollapse {
        tab_id: TabId,
        comment_id: u64,
    },
    ToggleFlatReplies {
        tab_id: TabId,
        path: Vec<u64>,
    },
    CollapseAllComments(TabId),
    ExpandAllComments(TabId),
    RevealStub {
        tab_id: TabId,
        card_key: String,
    },
    OpenLink {
        tab_id: TabId,
        target: HnLinkTarget,
        background: bool,
        force_external: bool,
    },
    Noop,
    FocusCard {
        tab_id: TabId,
        index: usize,
    },
    ToggleArchiveThread(TabId),
    UpdateFilterQuery {
        tab_id: TabId,
        query: String,
    },
    ToggleSelectedOnly(TabId),
    ClearSelection(TabId),
    ScreenshotSelected(TabId),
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
    // Settings messages
    SetDefaultListingViewMode(ListingViewMode),
    SetDefaultThreadViewMode(HnThreadViewMode),
    SetDefaultThreadSort(HnThreadSort),
    ToggleHideDeadComments(bool),
    StepMaxCommentIndentDepth(i32),
    SetMaxCommentIndentDepth(u16),
    StepAutoRefreshMins(i32),
    SetAutoRefreshMins(u32),
    CardLayoutSettings(CardLayoutSettingsAction),
    ArchiveSettings(ArchiveSettingsAction),
    ClearRollingCache,
    SetCustomDataDirText(String),
    ResetCustomDataDir,
    SetFilterRulesText(String),
}

/// Toolkit-independent [`PluginCore`] for Hacker News (`HnPlugin`).
pub struct HnCore {
    pub settings: HnSettings,
    pub client: HnClient,
    pub store_coord: StoreCoordinator<HnStore>,
    pub global_archive_settings: ArchiveSettings,
    pub global_card_layout: CardLayoutSettings,
    pub cached_store_stats: HnStoreStats,
    pub max_card_width_draft: String,
    pub filter_rules_draft: Option<String>,
    pub default_user_agent: String,
    pub is_sandboxed: bool,
    pub default_data_dir: PathBuf,
    pub last_content_size: Option<(f32, f32)>,
    pending_open_tab_focus: HashMap<TabId, u64>,
    pub link_embeds: scry_plugin_sdk::PluginLinkEmbedHost,
}

impl Default for HnCore {
    fn default() -> Self {
        Self::new()
    }
}

impl HnCore {
    pub fn new() -> Self {
        Self::with_base_urls(DEFAULT_HN_FIREBASE_BASE_URL, DEFAULT_HN_ALGOLIA_BASE_URL)
    }

    pub fn with_base_urls(
        firebase_base_url: impl Into<String>,
        algolia_base_url: impl Into<String>,
    ) -> Self {
        let settings = HnSettings::default();
        let client = HnClient::with_base_urls(
            firebase_base_url,
            algolia_base_url,
            settings.request_interval_ms,
            settings.enforce_rate_limits,
        );
        let default_data_dir = PathBuf::from(".");
        let store = HnStore::new(default_data_dir.clone());
        let global_card_layout = CardLayoutSettings::default();
        let max_card_width_draft = settings
            .effective_max_card_width_px(global_card_layout)
            .to_string();
        Self {
            settings,
            client,
            store_coord: StoreCoordinator::new(store),
            global_archive_settings: ArchiveSettings::default(),
            global_card_layout,
            cached_store_stats: HnStoreStats::default(),
            max_card_width_draft,
            filter_rules_draft: None,
            default_user_agent: crate::model::DEFAULT_HN_USER_AGENT.to_string(),
            is_sandboxed: false,
            default_data_dir,
            last_content_size: None,
            pending_open_tab_focus: HashMap::new(),
            link_embeds: scry_plugin_sdk::PluginLinkEmbedHost::new(),
        }
    }

    pub(crate) fn schedule_autoload_link_embeds_for_tab(
        &mut self,
        tab_id: TabId,
        is_private: bool,
        sess: &HnTabSession,
    ) -> PluginTask<HnMessage> {
        if self.link_embeds.effective_mode(is_private) != scry_core::LinkEmbedMode::AutoLoad {
            return PluginTask::none();
        }
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let keys: Vec<scry_core::LinkEmbedKey> = cards
            .iter()
            .flat_map(|(_, spec)| {
                scry_core::extract_embed_keys_in_order(&spec.body_spans)
                    .into_iter()
                    .map(|(k, _)| k)
            })
            .collect();
        self.link_embeds.schedule_autoload_for_keys(
            tab_id,
            is_private,
            keys,
            HnMessage::LinkEmbedResolved,
        )
    }

    pub fn store(&self) -> &HnStore {
        self.store_coord.store()
    }

    fn push_task(tasks: &mut PluginTask<HnMessage>, task: PluginTask<HnMessage>) {
        let prev = std::mem::replace(tasks, PluginTask::none());
        *tasks = PluginTask::batch([prev, task]);
    }

    fn spawn_store_stats_refresh(&mut self) -> PluginTask<HnMessage> {
        self.store_coord
            .spawn_stats(|store| store.stats(), |stats_gen, stats| {
                HnMessage::StoreStatsLoaded { stats_gen, stats }
            })
    }

    fn spawn_save_listing(
        &mut self,
        cache_key: String,
        page: HnListingPage,
    ) -> PluginTask<HnMessage> {
        let arch = self.effective_archive_settings();
        self.store_coord.spawn_stats(
            move |store| {
                let _ = store.save_listing(&cache_key, &page, &arch);
                store.stats()
            },
            |stats_gen, stats| HnMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    fn effective_archive_settings(&self) -> ArchiveSettings {
        self.settings
            .effective_archive_settings(self.global_archive_settings)
    }

    fn effective_user_agent(&self) -> String {
        self.settings
            .effective_user_agent(Some(&self.default_user_agent))
    }

    fn spawn_fetch_for_route(
        &self,
        tab_id: TabId,
        route: HnRoute,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let client = self.client.clone();
        let ua = self.effective_user_agent();
        let task = match route.clone() {
            HnRoute::Feed { kind } => PluginTask::perform(
                async move {
                    let res = client
                        .fetch_feed(kind, &ua)
                        .await
                        .map_err(|e| e.to_string());
                    HnMessage::ListingFetched {
                        tab_id,
                        route,
                        result: res,
                    }
                },
                std::convert::identity,
            ),
            HnRoute::User { handle } => PluginTask::perform(
                async move {
                    let res = client
                        .fetch_user(&handle, &ua)
                        .await
                        .map_err(|e| e.to_string());
                    HnMessage::ListingFetched {
                        tab_id,
                        route,
                        result: res,
                    }
                },
                std::convert::identity,
            ),
            HnRoute::Search { query, sort } => PluginTask::perform(
                async move {
                    let res = client
                        .fetch_search(&query, sort, 0, &ua)
                        .await
                        .map_err(|e| e.to_string());
                    HnMessage::ListingFetched {
                        tab_id,
                        route,
                        result: res,
                    }
                },
                std::convert::identity,
            ),
            HnRoute::Item { id } => PluginTask::perform(
                async move {
                    let res = client
                        .fetch_thread(id, &ua)
                        .await
                        .map_err(|e| e.to_string());
                    HnMessage::ThreadFetched {
                        tab_id,
                        story_id: id,
                        result: res,
                    }
                },
                std::convert::identity,
            ),
        };
        let prev = std::mem::replace(&mut out.tasks, PluginTask::none());
        out.tasks = PluginTask::batch([prev, task]);
    }

    pub(crate) fn jump_to_comment_in_tab(
        &self,
        tab_id: TabId,
        comment_id: u64,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let target_key = hn_card_stream_key(&format!("comment:{comment_id}"));
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        if let Some(target_idx) = cards.iter().position(|(k, _)| *k == target_key) {
            if let Some((cur_key, _)) = cards.get(sess.stream.focused_idx) {
                sess.stream
                    .jump_list
                    .record_jump(StreamJumpEntry::root(*cur_key, sess.stream.scroll_y));
            }
            sess.stream.focused_idx = target_idx;
            out.scroll_intents.push(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: target_key,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                },
            });
        }
    }

    fn activate_tab_route(
        &mut self,
        tab_id: TabId,
        route: HnRoute,
        is_private: bool,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let already_loaded_and_fresh = state.tab(tab_id).is_some_and(|s| {
            if s.route != route {
                return false;
            }
            if s.is_loading {
                return true;
            }
            if s.listing.is_none() && s.thread.is_none() {
                return false;
            }
            if self.settings.auto_refresh_interval_mins > 0
                && let Some(last) = s.last_refreshed_unix
            {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let max_age = u64::from(self.settings.auto_refresh_interval_mins) * 60;
                if now.saturating_sub(last) >= max_age {
                    return false;
                }
            }
            true
        });
        if already_loaded_and_fresh {
            return;
        }
        let sess = state.tab_or_default(tab_id, is_private);
        if sess.route != route {
            sess.thread = None;
            sess.listing = None;
            sess.last_refreshed_unix = None;
            sess.is_archived = false;
            sess.archive_mutation.on_route_changed();
        }
        sess.route = route.clone();
        sess.thread_sort = self.settings.default_thread_sort;
        if let Some((cw, ch)) = self.last_content_size {
            sess.stream.set_viewport_size(cw, ch);
        }

        let cache_task = if !is_private && sess.thread.is_none() && sess.listing.is_none() {
            let cache_route = route.clone();
            let r_for_blocking = cache_route.clone();
            Some(self.store_coord.spawn_read(
                move |store| match &r_for_blocking {
                    HnRoute::Item { id } => (store.load_thread(*id).map(Box::new), None),
                    _ => (
                        None,
                        store.load_listing(&r_for_blocking.cache_key()).map(Box::new),
                    ),
                },
                move |(thread, listing)| HnMessage::CacheHydrated {
                    tab_id,
                    route: cache_route,
                    thread,
                    listing,
                },
            ))
        } else {
            None
        };

        sess.is_loading = true;
        self.spawn_fetch_for_route(tab_id, route, out);
        if let Some(cache_task) = cache_task {
            let fetch_task = std::mem::replace(&mut out.tasks, PluginTask::none());
            out.tasks = PluginTask::batch(vec![cache_task, fetch_task]);
        }
    }
}

pub fn build_screenshot_filename_context(
    route: &HnRoute,
    sess: &HnTabSession,
    scope: ScreenshotCaptureScope,
) -> ScreenshotFilenameContext {
    let (collection, stream, title) = match route {
        HnRoute::Feed { kind } => (
            kind.slug().to_string(),
            kind.slug().to_string(),
            kind.label().to_string(),
        ),
        HnRoute::Item { id } => (
            "item".to_string(),
            id.to_string(),
            sess.thread
                .as_ref()
                .map(|t| t.story.title.clone())
                .unwrap_or_else(|| format!("hn-{id}")),
        ),
        HnRoute::User { handle } => ("user".to_string(), handle.clone(), handle.clone()),
        HnRoute::Search { query, .. } => ("search".to_string(), query.clone(), query.clone()),
    };
    ScreenshotFilenameContext {
        plugin: HN_PLUGIN_ID.to_string(),
        site: "news.ycombinator.com".to_string(),
        collection,
        stream,
        author: sess
            .thread
            .as_ref()
            .map(|t| t.story.author.clone())
            .unwrap_or_default(),
        title,
        mode: "stream".to_string(),
        scope,
        item_ids: Vec::new(),
        is_container: false,
    }
}

impl HnCore {
    pub(crate) fn recompute_search_matches(&self, sess: &mut HnTabSession) {
        sess.search_matches.clear();
        let query = sess.search_query.trim();
        if query.is_empty() {
            sess.search_cursor = None;
            return;
        }
        let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(query);
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        for (key, spec) in &cards {
            if matcher.is_match(&spec.searchable_text()) {
                sess.search_matches.push(*key);
            }
        }
        if sess.search_matches.is_empty() {
            sess.search_cursor = None;
        } else if let Some(cur) = sess.search_cursor
            && cur >= sess.search_matches.len()
        {
            sess.search_cursor = Some(0);
        }
    }

    fn align_search_match(
        &self,
        tab_id: TabId,
        sess: &mut HnTabSession,
        target_key: u64,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        if let Some(idx) = cards.iter().position(|(k, _)| *k == target_key) {
            sess.stream.focused_idx = idx;
        }
        let scroller = if !matches!(sess.route, HnRoute::Item { .. })
            && sess.effective_listing_view_mode(&self.settings) == ListingViewMode::Catalog
        {
            StreamScrollerKind::Catalog
        } else {
            StreamScrollerKind::Primary
        };
        out.scroll_intents.push(ScrollIntent {
            tab_id,
            scroller,
            op: ScrollOp::AlignItem {
                item_key: target_key,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top: true },
            },
        });
    }
}

impl PluginCore for HnCore {
    type Route = HnRoute;
    type TabState = HnTabSession;
    type Message = HnMessage;
    type Settings = HnSettings;

    fn id(&self) -> &'static str {
        HN_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "Hacker News"
    }

    fn short_display_name(&self) -> &str {
        "HN"
    }

    fn description(&self) -> &'static str {
        "Read-only Hacker News (news.ycombinator.com) browsing, comment trees, and SQLite archiving"
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.is_sandboxed = ctx.is_sandboxed;
        self.default_data_dir = ctx.plugin_data_dir.clone();
        if !ctx.default_user_agent.trim().is_empty() {
            self.default_user_agent = ctx.default_user_agent.clone();
        }
        self.settings = settings;
        let data_dir = self
            .settings
            .custom_data_dir
            .clone()
            .unwrap_or_else(|| ctx.plugin_data_dir.clone());
        self.store_coord.replace_store(HnStore::new(data_dir));
        self.client.set_sandboxed(ctx.is_sandboxed);
        self.client.set_rate_limit_config(
            self.settings.request_interval_ms,
            self.settings.enforce_rate_limits,
        );
        self.on_proxy_policy_changed(&ctx.proxy_policy);
        self.link_embeds.sync_from_context(ctx);
        self.max_card_width_draft = self
            .settings
            .effective_max_card_width_px(self.global_card_layout)
            .to_string();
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
        if data_dir_changed {
            let data_dir = self
                .settings
                .custom_data_dir
                .clone()
                .unwrap_or_else(|| self.default_data_dir.clone());
            self.store_coord.replace_store(HnStore::new(data_dir));
            self.cached_store_stats = HnStoreStats::default();
        }
        self.client.set_rate_limit_config(
            self.settings.request_interval_ms,
            self.settings.enforce_rate_limits,
        );
        self.max_card_width_draft = self
            .settings
            .effective_max_card_width_px(self.global_card_layout)
            .to_string();
    }

    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy) {
        self.link_embeds.sync_proxy_policy(policy);
        if let Err(err) = self.client.set_proxy_policy(policy) {
            tracing::warn!(
                plugin = "hn",
                proxy = %policy.redacted_display(),
                error = %err,
                "Failed to apply live ProxyPolicy; hn client failing closed"
            );
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.global_archive_settings = settings.archive;
        self.global_card_layout = settings.card_layout;
        if !settings.default_user_agent.trim().is_empty() {
            self.default_user_agent = settings.default_user_agent.clone();
        }
        if self.settings.card_layout.inherit_global {
            self.max_card_width_draft = settings.card_layout.max_card_width.to_string();
        }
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
        let eff = self.settings.card_layout.resolve(self.global_card_layout);
        Some((eff.card_width_mode, eff.max_card_width as f32))
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(route.canonical_url()),
            default_title: route.display_title(),
            display_type: match route {
                HnRoute::Feed { .. } => "Feed".to_string(),
                HnRoute::Item { .. } => "Thread".to_string(),
                HnRoute::User { .. } => "User".to_string(),
                HnRoute::Search { .. } => "Search".to_string(),
            },
            icon: "Y".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let route = HnRoute::parse(input)?;
        let title = route.display_title();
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
        let make = |action_id: &str, label: &str, seq: &str| PluginKeybindSpec {
            action_id: action_id.to_string(),
            label: label.to_string(),
            default_sequences: vec![seq.to_string()],
            allow_while_input_focused: false,
            category: Some("Hacker News".to_string()),
            scope: KeybindScope::Tab,
        };
        vec![
            make(
                "toggle_thread_mode",
                "Toggle Flat / Threaded View",
                "v",
            ),
            make("cycle_sort", "Cycle HN Thread / Search Sort", "s"),
            make("load_more_listing", "Load More HN Stories", "m"),
            make(
                "open_external_url",
                "Open Focused Story External Article",
                "O",
            ),
        ]
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        settings_spec::hn_settings_sections()
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        self.build_settings_section_spec(section_id)
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut out = PluginOutcome::none();

        match msg {
            HnMessage::CacheHydrated {
                tab_id,
                route,
                thread,
                listing,
            } => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && sess.route == route
                    && sess.thread.is_none()
                    && sess.listing.is_none()
                {
                    if let Some(rec) = thread {
                        let rec = *rec;
                        out.title_updates
                            .push((tab_id, rec.tree.story.title.clone()));
                        sess.is_archived = rec.archived;
                        sess.last_refreshed_unix = Some(rec.cached_at_unix.max(0) as u64);
                        sess.thread = Some(rec.tree);
                    } else if let Some(rec) = listing {
                        let rec = *rec;
                        sess.last_refreshed_unix = Some(rec.cached_at_unix.max(0) as u64);
                        sess.listing = Some(rec.page);
                    }
                }
                if let Some(sess) = state.tab(tab_id) {
                    let is_private = state.topology.is_tab_private(tab_id);
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            HnMessage::LinkEmbedAction { tab_id, action } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let task = self.link_embeds.handle_action(
                    tab_id,
                    is_private,
                    action,
                    state.media,
                    &mut out,
                    HnMessage::LinkEmbedResolved,
                );
                Self::push_task(&mut out.tasks, task);
            }
            HnMessage::LinkEmbedResolved(ev) => {
                if state.tab(ev.tab_id).is_some() {
                    self.link_embeds.handle_resolved(ev, state.media);
                }
            }
            HnMessage::RefreshTab(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let route = sess.route.clone();
                    sess.is_loading = true;
                    sess.error = None;
                    self.spawn_fetch_for_route(tab_id, route, &mut out);
                }
            }
            HnMessage::ListingFetched {
                tab_id,
                route,
                result,
            } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let mut fetched_ok = false;
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.is_loading = false;
                    match result {
                        Ok(page) => {
                            sess.error = None;
                            sess.last_refreshed_unix = Some(page.fetched_at_unix);
                            if !is_private {
                                let task = self.spawn_save_listing(route.cache_key(), page.clone());
                                Self::push_task(&mut out.tasks, task);
                            }
                            sess.listing = Some(page);
                            self.recompute_search_matches(sess);
                            out.badge_updates.push((tab_id, TabBadge::default()));
                            fetched_ok = true;
                        }
                        Err(e) => {
                            sess.error = Some(e);
                        }
                    }
                }
                if fetched_ok && let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            HnMessage::LoadMoreListing(tab_id) => {
                let req = state.tab_mut(tab_id).and_then(|sess| {
                    if sess.is_loading_more {
                        return None;
                    }
                    let page = sess.listing.as_ref()?;
                    if !page.has_more() {
                        return None;
                    }
                    sess.is_loading_more = true;
                    Some((sess.route.clone(), page.all_ids.clone(), page.next_offset))
                });
                if let Some((route, all_ids, offset)) = req {
                    let client = self.client.clone();
                    let ua = self.effective_user_agent();
                    let prev = std::mem::replace(&mut out.tasks, PluginTask::none());
                    out.tasks = PluginTask::batch([
                        prev,
                        PluginTask::perform(
                            async move {
                                let res = match route {
                                    HnRoute::Search { query, sort } => client
                                        .fetch_search(&query, sort, offset, &ua)
                                        .await
                                        .map(|p| (p.stories, p.next_offset, p.total_pages))
                                        .map_err(|e| e.to_string()),
                                    _ => client
                                        .fetch_more_from_ids(&all_ids, offset, &ua)
                                        .await
                                        .map(|(stories, next)| (stories, next, None))
                                        .map_err(|e| e.to_string()),
                                };
                                HnMessage::MoreStoriesFetched {
                                    tab_id,
                                    result: res,
                                }
                            },
                            std::convert::identity,
                        ),
                    ]);
                }
            }
            HnMessage::MoreStoriesFetched { tab_id, result } => {
                let is_private = state.topology.is_tab_private(tab_id);
                let mut fetched_ok = false;
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.is_loading_more = false;
                    match result {
                        Ok((more, next_offset, total_pages)) => {
                            if let Some(ref mut page) = sess.listing {
                                let existing: HashSet<u64> =
                                    page.stories.iter().map(|s| s.id).collect();
                                for story in more {
                                    if !existing.contains(&story.id) {
                                        page.stories.push(story);
                                    }
                                }
                                page.next_offset = next_offset;
                                if total_pages.is_some() {
                                    page.total_pages = total_pages;
                                }
                                if !is_private {
                                    let task = self.spawn_save_listing(
                                        sess.route.cache_key(),
                                        page.clone(),
                                    );
                                    Self::push_task(&mut out.tasks, task);
                                }
                            }
                            sess.load_more_focused = false;
                            self.recompute_search_matches(sess);
                            fetched_ok = true;
                        }
                        Err(e) => {
                            sess.error = Some(e);
                        }
                    }
                }
                if fetched_ok && let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            HnMessage::ThreadFetched {
                tab_id,
                story_id: _,
                result,
            } => {
                let is_private = state.topology.is_tab_private(tab_id);
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.is_loading = false;
                    match result {
                        Ok(tree) => {
                            sess.error = None;
                            sess.last_refreshed_unix = Some(tree.fetched_at_unix);
                            out.title_updates
                                .push((tab_id, tree.story.title.clone()));
                            if !is_private {
                                let arch = self.effective_archive_settings();
                                let tree_bg = tree.clone();
                                let story_id = tree.story.id;
                                let token = sess.archive_mutation.begin_background_persist();
                                let task = self.store_coord.spawn_write_and_stats(
                                    move |store| {
                                        let res = store
                                            .save_thread(&tree_bg, false, &arch)
                                            .map_err(|e| e.to_string());
                                        (res, store.stats())
                                    },
                                    move |stats_gen, result, stats| HnMessage::ThreadPersisted {
                                        tab_id,
                                        story_id,
                                        token,
                                        result,
                                        stats_gen,
                                        stats,
                                    },
                                );
                                Self::push_task(&mut out.tasks, task);
                            }
                            sess.thread = Some(tree);
                            self.recompute_search_matches(sess);
                            if let Some(pending_key) = self.pending_open_tab_focus.remove(&tab_id) {
                                let cards = sess.project_cards(
                                    &self.settings,
                                    self.global_card_layout,
                                    TimestampDisplayMode::Relative,
                                );
                                if let Some(idx) = cards.iter().position(|(k, _)| *k == pending_key)
                                {
                                    sess.stream.focused_idx = idx;
                                    out.scroll_intents.push(ScrollIntent {
                                        tab_id,
                                        scroller: StreamScrollerKind::Primary,
                                        op: ScrollOp::AlignItem {
                                            item_key: pending_key,
                                            sub_path: None,
                                            slot: ScrollSlot::Card,
                                            mode: ScrollAlignMode::AlignEdge { align_top: true },
                                        },
                                    });
                                }
                            }
                        }
                        Err(e) => {
                            sess.error = Some(e);
                        }
                    }
                }
                if let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            HnMessage::SwitchFeed { tab_id, kind } => {
                let new_route = HnRoute::Feed { kind };
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.route = new_route.clone();
                    sess.thread = None;
                    sess.listing = None;
                    sess.is_loading = true;
                    sess.error = None;
                    sess.load_more_focused = false;
                    sess.stream.focused_idx = 0;
                    sess.stream.scroll_y = 0.0;
                }
                out.nav_actions.push((
                    Some(tab_id),
                    NavAction::ReplaceActive {
                        route: new_route.clone(),
                        title: new_route.display_title(),
                    },
                ));
                self.spawn_fetch_for_route(tab_id, new_route, &mut out);
            }
            HnMessage::SelectThreadSort { tab_id, sort } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.thread_sort = sort;
                    self.recompute_search_matches(sess);
                }
            }
            HnMessage::SelectSearchSort { tab_id, sort } => {
                let new_route = state.tab(tab_id).and_then(|sess| match &sess.route {
                    HnRoute::Search { query, .. } => Some(HnRoute::Search {
                        query: query.clone(),
                        sort,
                    }),
                    _ => None,
                });
                if let Some(route) = new_route {
                    if let Some(sess) = state.tab_mut(tab_id) {
                        sess.route = route.clone();
                        sess.is_loading = true;
                        sess.error = None;
                    }
                    out.nav_actions.push((
                        Some(tab_id),
                        NavAction::ReplaceActive {
                            route: route.clone(),
                            title: route.display_title(),
                        },
                    ));
                    self.spawn_fetch_for_route(tab_id, route, &mut out);
                }
            }
            HnMessage::ToggleThreadViewMode(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !sess.route.is_listing()
                {
                    let cur = sess.effective_thread_view_mode(&self.settings);
                    sess.thread_view_mode_override = Some(cur.toggle());
                    self.recompute_search_matches(sess);
                }
            }
            HnMessage::ToggleListingViewMode(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && sess.route.is_listing()
                {
                    let cur = sess.effective_listing_view_mode(&self.settings);
                    sess.listing_view_mode_override = Some(cur.toggle());
                    sess.load_more_focused = false;
                }
            }
            HnMessage::ToggleCommentCollapse { tab_id, comment_id } => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !sess.selected_only_filter
                    && !sess.collapsed_comments.remove(&comment_id)
                {
                    sess.collapsed_comments.insert(comment_id);
                }
            }
            HnMessage::ToggleFlatReplies { tab_id, path } => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !sess.selected_only_filter
                {
                    let expanded = sess.toggle_flat_replies_at_path(path.clone(), &self.settings);
                    let target_key = hn_card_stream_key(&HnTabSession::flat_card_key_for_path(&path));
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    if let Some(idx) = cards.iter().position(|(k, _)| *k == target_key) {
                        sess.stream.focused_idx = idx;
                    }
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: target_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: if expanded {
                                ScrollAlignMode::ExpandedCard
                            } else {
                                ScrollAlignMode::CollapsedCard
                            },
                        },
                    });
                }
            }
            HnMessage::CollapseAllComments(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !sess.selected_only_filter
                    && let Some(ref tree) = sess.thread
                {
                    for root in &tree.roots {
                        sess.collapsed_comments.insert(root.comment.id);
                    }
                }
            }
            HnMessage::ExpandAllComments(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && !sess.selected_only_filter
                {
                    sess.collapsed_comments.clear();
                }
            }
            HnMessage::RevealStub { tab_id, card_key } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.revealed_stubs.insert(card_key);
                    self.recompute_search_matches(sess);
                }
            }
            HnMessage::OpenLink {
                tab_id,
                target,
                background,
                force_external,
            } => {
                let bg = background || ctx.modifiers.command() || ctx.modifiers.alt;
                match target {
                    HnLinkTarget::Item(id) => {
                        let route = HnRoute::Item { id };
                        let title = route.display_title();
                        out.nav_actions.push((
                            Some(tab_id),
                            if bg {
                                NavAction::OpenBackground { route, title }
                            } else {
                                NavAction::OpenNew { route, title }
                            },
                        ));
                    }
                    HnLinkTarget::User(handle) => {
                        let route = HnRoute::User { handle };
                        let title = route.display_title();
                        out.nav_actions.push((
                            Some(tab_id),
                            if bg {
                                NavAction::OpenBackground { route, title }
                            } else {
                                NavAction::OpenNew { route, title }
                            },
                        ));
                    }
                    HnLinkTarget::JumpToComment(cid) => {
                        self.jump_to_comment_in_tab(tab_id, cid, &mut state, &mut out);
                    }
                    HnLinkTarget::ToggleFlatReplies(path) => {
                        return self.update(
                            ctx,
                            state,
                            HnMessage::ToggleFlatReplies { tab_id, path },
                        );
                    }
                    HnLinkTarget::ExternalUrl(url) => {
                        let mode = if force_external {
                            CrossUrlMode::ForceExternal
                        } else if bg {
                            CrossUrlMode::OpenChildBackground
                        } else {
                            CrossUrlMode::OpenChild
                        };
                        out.cross_url_actions.push(CrossUrlRequest {
                            source_tab: Some(tab_id),
                            url,
                            mode,
                        });
                    }
                }
            }
            HnMessage::Noop => {}
            HnMessage::FocusCard { tab_id, index } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.load_more_focused = false;
                    sess.stream.focused_idx = index;
                }
            }
            HnMessage::ThreadPersisted {
                tab_id,
                story_id,
                token,
                result,
                stats_gen,
                stats,
            } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                if let Some(sess) = state.tab_mut(tab_id)
                    && matches!(sess.route, HnRoute::Item { id } if id == story_id)
                {
                    let outcome = sess
                        .archive_mutation
                        .reconcile(token, result, &mut sess.is_archived);
                    if let Some(toast) = outcome.error_toast {
                        out.push_tab_toast(tab_id, toast, Some(std::time::Duration::from_secs(3)));
                    }
                }
            }
            HnMessage::StoreStatsLoaded { stats_gen, stats } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
            }
            HnMessage::ToggleArchiveThread(tab_id) => {
                let is_private = state.topology.is_tab_private(tab_id);
                if !is_private
                    && let Some(sess) = state.tab_mut(tab_id)
                    && let Some(ref tree) = sess.thread
                {
                    let (token, new_archived, toast) =
                        sess.archive_mutation.begin_optimistic_toggle(&mut sess.is_archived);
                    let story_id = tree.story.id;
                    let tree_bg = tree.clone();
                    let arch = self.effective_archive_settings();
                    out.push_tab_toast(tab_id, toast, Some(std::time::Duration::from_secs(2)));
                    let task = self.store_coord.spawn_write_and_stats(
                        move |store| {
                            let res = if new_archived {
                                store
                                    .save_thread(&tree_bg, true, &arch)
                                    .map(|_| true)
                                    .map_err(|e| e.to_string())
                            } else {
                                store
                                    .set_thread_archived(story_id, false)
                                    .map(|_| false)
                                    .map_err(|e| e.to_string())
                            };
                            (res, store.stats())
                        },
                        move |stats_gen, result, stats| HnMessage::ThreadPersisted {
                            tab_id,
                            story_id,
                            token,
                            result,
                            stats_gen,
                            stats,
                        },
                    );
                    Self::push_task(&mut out.tasks, task);
                }
            }
            HnMessage::UpdateFilterQuery { tab_id, query } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.filter_query = query;
                    sess.stream.focused_idx = 0;
                    sess.load_more_focused = false;
                    self.recompute_search_matches(sess);
                }
            }
            HnMessage::ToggleSelectedOnly(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.selected_only_filter = !sess.selected_only_filter;
                    self.recompute_search_matches(sess);
                }
            }
            HnMessage::ClearSelection(tab_id) => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.stream.selection.clear();
                    sess.selected_only_filter = false;
                    self.recompute_search_matches(sess);
                }
            }
            HnMessage::ScreenshotSelected(tab_id) => {
                out.stream_screenshot_intents
                    .push(StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::SelectedOrFocused,
                    });
            }
            HnMessage::StreamScrolled {
                tab_id,
                scroll_y,
                viewport_width,
                viewport_height,
                content_height,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.stream.scroll_y = scroll_y;
                    if viewport_width > 0.0 && viewport_height > 0.0 {
                        sess.stream.set_viewport_size(viewport_width, viewport_height);
                    }
                    if content_height > 0.0 {
                        sess.stream.content_height = content_height;
                    }
                }
            }
            HnMessage::CatalogScrolled {
                tab_id,
                scroll_y,
                cols,
                viewport_width,
                viewport_height,
                content_height,
            } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.catalog_scroll_y = scroll_y;
                    sess.stream.scroll_y = scroll_y;
                    if cols > 0 {
                        sess.catalog_cols = cols;
                    }
                    if viewport_width > 0.0 && viewport_height > 0.0 {
                        sess.stream.set_viewport_size(viewport_width, viewport_height);
                    }
                    if content_height.is_finite() && content_height > 0.0 {
                        sess.stream.content_height = content_height;
                    }
                }
            }
            // Settings
            HnMessage::SetDefaultListingViewMode(mode) => {
                self.settings.default_listing_view_mode = mode;
                out.save_settings = true;
            }
            HnMessage::SetDefaultThreadViewMode(mode) => {
                self.settings.thread_view_mode = mode;
                for (_, sess) in state.tabs.iter_live_mut() {
                    self.recompute_search_matches(sess);
                }
                out.save_settings = true;
            }
            HnMessage::SetDefaultThreadSort(sort) => {
                self.settings.default_thread_sort = sort;
                out.save_settings = true;
            }
            HnMessage::ToggleHideDeadComments(enabled) => {
                self.settings.hide_dead_comments = enabled;
                for (_, sess) in state.tabs.iter_live_mut() {
                    self.recompute_search_matches(sess);
                }
                out.save_settings = true;
            }
            HnMessage::StepMaxCommentIndentDepth(delta) => {
                let next = (i32::from(self.settings.max_comment_indent_depth) + delta).clamp(1, 16)
                    as u16;
                self.settings.max_comment_indent_depth = next;
                out.save_settings = true;
            }
            HnMessage::SetMaxCommentIndentDepth(depth) => {
                self.settings.max_comment_indent_depth = depth.clamp(1, 16);
                out.save_settings = true;
            }
            HnMessage::StepAutoRefreshMins(delta) => {
                let next = (self.settings.auto_refresh_interval_mins as i32 + delta).clamp(0, 120)
                    as u32;
                self.settings.auto_refresh_interval_mins = next;
                out.save_settings = true;
            }
            HnMessage::SetAutoRefreshMins(mins) => {
                self.settings.auto_refresh_interval_mins = mins.min(120);
                out.save_settings = true;
            }
            HnMessage::CardLayoutSettings(action) => {
                scry_plugin_sdk::apply_plugin_card_layout_policy(
                    &mut self.settings.card_layout,
                    self.global_card_layout,
                    &mut self.max_card_width_draft,
                    action,
                    &mut out,
                );
            }
            HnMessage::ArchiveSettings(action) => {
                let mut drafts = scry_plugin_sdk::ArchiveSettingsDrafts::from_settings(
                    self.settings
                        .effective_archive_settings(self.global_archive_settings),
                );
                scry_plugin_sdk::apply_plugin_archive_policy(
                    &mut self.settings.archive_override,
                    &mut drafts,
                    self.global_archive_settings,
                    action,
                    &mut out,
                );
            }
            HnMessage::ClearRollingCache => {
                let task = self.store_coord.spawn_stats(
                    |store| {
                        let _ = store.clear_rolling_cache();
                        store.stats()
                    },
                    |stats_gen, stats| HnMessage::StoreStatsLoaded { stats_gen, stats },
                );
                Self::push_task(&mut out.tasks, task);
            }
            HnMessage::SetCustomDataDirText(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    self.settings.custom_data_dir = None;
                    self.store_coord
                        .replace_store(HnStore::new(self.default_data_dir.clone()));
                } else {
                    let path = PathBuf::from(trimmed);
                    self.settings.custom_data_dir = Some(path.clone());
                    self.store_coord.replace_store(HnStore::new(path));
                }
                let task = self.spawn_store_stats_refresh();
                Self::push_task(&mut out.tasks, task);
                out.save_settings = true;
            }
            HnMessage::ResetCustomDataDir => {
                self.settings.custom_data_dir = None;
                self.store_coord
                    .replace_store(HnStore::new(self.default_data_dir.clone()));
                let task = self.spawn_store_stats_refresh();
                Self::push_task(&mut out.tasks, task);
                out.save_settings = true;
            }
            HnMessage::SetFilterRulesText(text) => {
                self.settings.filter_rules = parse_hn_filter_rules_text(&text);
                self.filter_rules_draft = Some(text);
                for (_, sess) in state.tabs.iter_live_mut() {
                    self.recompute_search_matches(sess);
                }
                out.save_settings = true;
            }
        }

        out
    }

    fn tab_scroll_restore(
        &self,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
    ) -> Option<(scry_plugin_sdk::StreamScrollerKind, f32)> {
        let sess = state.tab(tab_id)?;
        let scroller = if !matches!(sess.route, HnRoute::Item { .. })
            && sess.effective_listing_view_mode(&self.settings) == ListingViewMode::Catalog
        {
            scry_plugin_sdk::StreamScrollerKind::Catalog
        } else {
            scry_plugin_sdk::StreamScrollerKind::Primary
        };
        Some((scroller, sess.stream.scroll_y.max(0.0)))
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
                if content_width.is_finite()
                    && content_width > 0.0
                    && content_height.is_finite()
                    && content_height > 0.0
                {
                    self.last_content_size = Some((content_width, content_height));
                }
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
                self.activate_tab_route(tab_id, route, is_private, &mut state, &mut out);
                if let Some(sess) = state.tab(tab_id) {
                    let task = self.schedule_autoload_link_embeds_for_tab(tab_id, is_private, sess);
                    Self::push_task(&mut out.tasks, task);
                }
            }
            PluginEvent::AllPrivateClosed => {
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
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.search_query = query;
                    sess.search_cursor = None;
                    self.recompute_search_matches(sess);
                    if let Some(&first_key) = sess.search_matches.first() {
                        sess.search_cursor = Some(0);
                        self.align_search_match(tab_id, sess, first_key, &mut out);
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
                        sess.search_query = query;
                        sess.search_cursor = None;
                        self.recompute_search_matches(sess);
                    }
                    let total = sess.search_matches.len();
                    if total > 0 {
                        let next_idx = match sess.search_cursor {
                            None => {
                                if forward {
                                    0
                                } else {
                                    total - 1
                                }
                            }
                            Some(cur) => {
                                if forward {
                                    (cur + 1) % total
                                } else if cur == 0 {
                                    total - 1
                                } else {
                                    cur - 1
                                }
                            }
                        };
                        sess.search_cursor = Some(next_idx);
                        if let Some(&target_key) = sess.search_matches.get(next_idx) {
                            self.align_search_match(tab_id, sess, target_key, &mut out);
                        }
                    }
                }
            }
            PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.search_highlight = enabled;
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
        query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> scry_plugin_sdk::SearchStatus {
        let Some(sess) = snap.tab(tab_id) else {
            return scry_plugin_sdk::SearchStatus::default();
        };
        if query.trim().is_empty() {
            return scry_plugin_sdk::SearchStatus::default();
        }
        if sess.search_query == query {
            return scry_plugin_sdk::SearchStatus {
                match_count: sess.search_matches.len(),
                current_match_idx: if sess.search_matches.is_empty() {
                    None
                } else {
                    sess.search_cursor
                },
            };
        }
        let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(query);
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let count = cards
            .iter()
            .filter(|(_, spec)| matcher.is_match(&spec.searchable_text()))
            .count();
        scry_plugin_sdk::SearchStatus {
            match_count: count,
            current_match_idx: (count > 0).then_some(0),
        }
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let Some(ref page) = sess.listing else {
            return Vec::new();
        };
        let source_label = route.display_title();
        page.stories
            .iter()
            .map(|s| {
                let body_summary = s
                    .text_html
                    .as_deref()
                    .map(hn_html_to_plain_text)
                    .or_else(|| s.effective_domain())
                    .unwrap_or_default();
                let mut badges = vec![format!("▲ {} pts", s.score)];
                if !s.is_job() {
                    badges.push(format!("{} comments", s.descendants));
                }
                if let Some(dom) = s.effective_domain() {
                    badges.push(dom);
                }
                FeedItem {
                    id: format!("hn:{}", s.id),
                    plugin_id: HN_PLUGIN_ID.to_string(),
                    plugin_badge: "HN".to_string(),
                    source_tab_id: tab_id,
                    source_label: source_label.clone(),
                    author: Some(s.author.clone()),
                    title: Some(s.title.clone()),
                    body_summary,
                    timestamp_unix: s.created_utc as i64,
                    timestamp_display: String::new(),
                    footer_badges: badges,
                    target_url: s.discussion_url(),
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
        match route {
            HnRoute::Item { id } => Some(self.store().thread_screenshots_dir(*id)),
            _ => None,
        }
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
            .ok_or_else(|| format!("HN tab {tab_id:?} not found"))?;
        let route = &sess.route;
        let all_cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            ctx.timestamp_display_mode,
        );
        if all_cards.is_empty() {
            return Err("No Hacker News cards available to capture".to_string());
        }

        let mut captured_cards: Vec<HnCardSpec> = match scope {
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
            let min_nest = captured_cards
                .iter()
                .map(|c| c.nesting_depth)
                .min()
                .unwrap_or(0);
            if min_raw > 0 || min_nest > 0 {
                for c in &mut captured_cards {
                    c.raw_depth = c.raw_depth.saturating_sub(min_raw);
                    c.nesting_depth = c.nesting_depth.saturating_sub(min_nest);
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
        let render_height = if sess.stream.viewport_height >= 240.0 {
            sess.stream.viewport_height.clamp(240.0, 4096.0)
        } else {
            720.0
        };

        let mut tab_state = sess.clone();
        tab_state.stream.sub_focus = None;
        tab_state.stream.viewport_width = render_width;
        tab_state.stream.viewport_height = render_height;

        let layout = self
            .settings
            .effective_card_layout(self.global_card_layout);
        let crop_to_content_width =
            layout.card_width_mode != CardWidthMode::Expand && render_width_override.is_none();

        let metadata = build_screenshot_filename_context(route, sess, scope);
        let archive_screenshots_dir = match route {
            HnRoute::Item { id } if !is_private => Some(self.store().thread_screenshots_dir(*id)),
            _ => None,
        };

        let job = HnScreenshotJob {
            tab_id,
            tab_state,
            captured_cards,
            settings: self.settings.clone(),
            global_card_layout: self.global_card_layout,
            is_private,
            render_width,
            render_height,
            font_scale: ctx.effective_post_font_scale(),
            crop_to_content_width,
            effective_theme,
        };

        let mut std_job = job.to_standard_screenshot_job();
        self.link_embeds.apply_to_screenshot_cards(
            "hn",
            tab_id,
            is_private,
            &mut std_job.cards,
            state.media,
        );
        Ok(PreparedStreamScreenshot {
            plugin_id: HN_PLUGIN_ID.to_string(),
            tab_id,
            is_private,
            metadata,
            preformatted_filename: None,
            archive_screenshots_dir,
            payload: Box::new(std_job),
        })
    }

    fn agent_ops(&self) -> Option<Arc<dyn scry_plugin_sdk::PluginAgentOps>> {
        Some(Arc::new(agent_bridge::HnAgentOps::new(
            self.client.firebase_base_url(),
            self.client.algolia_base_url(),
            self.settings.clone(),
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
        let mut out = Vec::new();
        let Some(sess) = snap.tab(tab_id) else {
            return out;
        };
        if let Some(ref tree) = sess.thread {
            let root_key = hn_card_stream_key(&format!("story:{}", tree.story.id));
            if let Some(m) = matcher.first_match_range(&tree.story.title) {
                out.push(scry_plugin_sdk::OpenTabMatch {
                    item_key: root_key,
                    author: tree.story.author.clone(),
                    snippet: scry_core::build_search_snippet(&tree.story.title, Some(m.0), 140),
                    score: 110,
                });
            }
            let rows = tree.project_rows(
                true,
                self.settings.default_thread_sort,
                self.settings.hide_dead_comments,
                &HashSet::new(),
                self.settings.max_comment_indent_depth,
            );
            for row in rows {
                let plain = hn_html_to_plain_text(&row.comment.text_html);
                if let Some(m) = matcher.first_match_range(&plain) {
                    out.push(scry_plugin_sdk::OpenTabMatch {
                        item_key: hn_card_stream_key(&format!("comment:{}", row.comment.id)),
                        author: row.comment.author.clone(),
                        snippet: scry_core::build_search_snippet(&plain, Some(m.0), 140),
                        score: 95,
                    });
                }
            }
        } else if let Some(ref page) = sess.listing {
            for story in &page.stories {
                let key = hn_card_stream_key(&format!("story:{}", story.id));
                if let Some(m) = matcher.first_match_range(&story.title) {
                    out.push(scry_plugin_sdk::OpenTabMatch {
                        item_key: key,
                        author: story.author.clone(),
                        snippet: scry_core::build_search_snippet(&story.title, Some(m.0), 140),
                        score: 110,
                    });
                } else if matcher.first_match_range(&story.author).is_some() {
                    out.push(scry_plugin_sdk::OpenTabMatch {
                        item_key: key,
                        author: story.author.clone(),
                        snippet: scry_core::build_search_snippet(&story.title, None, 140),
                        score: 85,
                    });
                }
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
        if let Some(sess) = state.tab_mut(tab_id) {
            let cards = sess.project_cards(
                &self.settings,
                self.global_card_layout,
                TimestampDisplayMode::Relative,
            );
            if let Some(idx) = cards.iter().position(|(k, _)| *k == item_key) {
                sess.stream.focused_idx = idx;
                self.pending_open_tab_focus.remove(&tab_id);
                let mut out = PluginOutcome::none();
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
                return out;
            }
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
                    .title
                    .as_deref()
                    .or_else(|| card.header_chips.first().map(|c| c.text.as_str()))
                    .unwrap_or("");
                let is_search_match = !search_q.is_empty()
                    && (card
                        .title
                        .as_deref()
                        .is_some_and(|t| t.to_ascii_lowercase().contains(&search_q))
                        || card
                            .body_spans
                            .iter()
                            .any(|s| s.text.to_ascii_lowercase().contains(&search_q)));
                scry_core::MinimapItem {
                    item_key: *item_key,
                    has_media: false,
                    is_search_match,
                    is_highlight: idx == 0,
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
        let (_, target_y) = sess.stream.scrub_minimap_ratio(ratio, total, 120.0);
        let scroller = if !matches!(sess.route, HnRoute::Item { .. })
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
        let page = crate::core::page_spec::project_hn_page_spec(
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
                HnMessage::OpenLink {
                    target: HnLinkTarget::ExternalUrl(u),
                    ..
                } => Some(scry_core::HintCandidate::open_url(hint_id, u.clone())),
                HnMessage::OpenLink {
                    target: HnLinkTarget::Item(id),
                    ..
                } => {
                    let url = HnRoute::Item { id: *id }.canonical_url();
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
                HnMessage::OpenLink {
                    target: HnLinkTarget::User(handle),
                    ..
                } => Some(scry_core::HintCandidate::open_url(
                    hint_id,
                    HnRoute::User {
                        handle: handle.clone(),
                    }
                    .canonical_url(),
                )),
                HnMessage::OpenLink {
                    target: HnLinkTarget::JumpToComment(cid),
                    ..
                } => Some(scry_core::HintCandidate::plugin_action(
                    hint_id,
                    plugin_id,
                    tab_id,
                    format!("jump:{cid}"),
                    None,
                )),
                HnMessage::LinkEmbedAction { action, .. } => {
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
            return self.update(update_ctx, state, HnMessage::LoadMoreListing(tab_id));
        }
        if let Some(action) = scry_plugin_sdk::decode_link_embed_hint_action(target_id, kind) {
            return self.update(
                update_ctx,
                state,
                HnMessage::LinkEmbedAction { tab_id, action },
            );
        }
        if let Some(cid_str) = target_id.strip_prefix("jump:")
            && let Ok(cid) = cid_str.parse::<u64>()
        {
            let mut out = PluginOutcome::none();
            self.jump_to_comment_in_tab(tab_id, cid, &mut state, &mut out);
            return out;
        }
        if let Some(key_str) = target_id.strip_prefix("cat:")
            && let Ok(item_key) = key_str.parse::<u64>()
            && let Some(sess) = state.tab(tab_id)
        {
            let empty_matches = HashSet::new();
            let projected = sess.project_catalog_tiles(
                &self.settings,
                TimestampDisplayMode::Relative,
                &empty_matches,
            );
            if let Some((target_route, _)) =
                projected.into_iter().find(|(_, t)| t.item_key == item_key)
            {
                let bg = matches!(
                    kind,
                    scry_core::HintActivationKind::Secondary
                        | scry_core::HintActivationKind::Background
                );
                let title = target_route.display_title();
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
        crate::cli::HN_CLI_SUBCOMMAND_SPECS
    }

    fn claims_cli_url(&self, _ctx: &PluginContext, url: &str) -> bool {
        HnRoute::parse(url).is_some()
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        crate::cli::execute_hn_cli_with_base_urls(
            ctx,
            self.client.firebase_base_url(),
            self.client.algolia_base_url(),
            subcommand,
            args,
        )
    }
}

#[cfg(test)]
mod proxy_wiring_tests {
    use super::*;
    use scry_plugin_sdk::PluginCore;

    #[test]
    fn hn_core_on_proxy_policy_changed_updates_client_live() {
        let mut core = HnCore::new();
        let manual = scry_core::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "");
        core.on_proxy_policy_changed(&manual);
        assert_eq!(core.client.proxy_policy(), manual);
        core.on_proxy_policy_changed(&scry_core::ProxyPolicy::direct());
        assert_eq!(core.client.proxy_policy(), scry_core::ProxyPolicy::direct());
    }
}
