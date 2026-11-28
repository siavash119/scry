pub mod card_spec;
pub mod composer;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use bough_core::{
    AuthRecoveryState, CardWidthMode, CookieDomainSpec, FeedItem, MediaKey, NavAction,
    PluginCliSubcommand, PluginKeybindSpec, PluginTabStore, STREAM_ACTION_ACTIVATE,
    STREAM_ACTION_BOTTOM, STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD, STREAM_ACTION_NEXT,
    STREAM_ACTION_PREV, STREAM_ACTION_TOP, STREAM_ACTION_ZOOM_MEDIA, StreamJumpEntry,
    StreamJumpList, StreamScrollTarget, TabBadge, TabId, VirtualStream, clamp_stream_item_key,
    default_stream_keybind_specs,
};
use bough_runtime::{
    ClipboardReadData, ClipboardReadKind, ClipboardReadRequest, CrossUrlMode,
    EndpointRateLimitConfig, EndpointRateLimiter, ExternalMediaPlayer, PluginContext, PluginCore,
    PluginEvent, PluginHeaderAction, PluginHeaderContext, PluginInputEvent, PluginOutcome,
    PluginPanelAction, PluginRouteMeta, PluginSettingsSection, PluginSnapshot, PluginStateRef,
    PluginSubscriptions, PluginTask, PluginTimerSpec, PluginUpdateContext, RequestPriority,
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, SearchStatus, SettingsButtonSpec,
    SettingsCardSpec, SettingsChoiceOption, SettingsControlSpec, SettingsSectionSpec,
    SettingsStatus, SettingsTone, SharedCookieStore, StreamScrollerKind,
};

use crate::cli::{X_CLI_SUBCOMMAND_SPECS, execute_x_cli_with_endpoints_and_woeid};
use crate::client::conversation::{
    ConversationFetchOutcome, fetch_conversation_thread_with_priority, fetch_reply_cursor_json,
    merge_cursor_expansion_into_thread,
};
use crate::client::graphql_ops::GraphQlOpsRegistry;
use crate::client::timelines::{
    fetch_bookmarks_timeline, fetch_bookmarks_timeline_with_priority, fetch_home_timeline,
    fetch_home_timeline_with_priority, fetch_list_timeline, fetch_list_timeline_with_priority,
    fetch_search_timeline, fetch_search_timeline_with_priority, fetch_user_profile_and_timeline,
    fetch_user_profile_and_timeline_with_priority,
};
use crate::client::trends::{
    fetch_explore_category_timeline, fetch_explore_category_timeline_with_priority,
    fetch_regional_trends_with_locations_with_priority,
};
use crate::client::{XClient, XClientError, XEndpoints};
use crate::model::cookie_store::{XCookieStore, x_cookie_domain_specs};
use crate::model::filter::{XFilterAction, XFilterKind, XFilterRule, evaluate_filter_rules};
use crate::model::post::{
    ConversationDisplayMode, ConversationThreadData, XMediaAttachment, XMediaKind, XPost,
    XStreamItem, XSubKey,
};
use crate::model::route::{ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute};
use crate::model::settings::{DEFAULT_AUTO_REFRESH_INTERVAL_SECS, XSettings};
use crate::model::store::{
    DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB, RetentionPolicy, XStore,
    collect_thread_attachments_with_status, fetch_verified_image_bytes, fetch_verified_mp4_bytes,
    now_unix_secs,
};
use crate::model::timeline::{
    TimelineData, TimelinePage, TrendLocation, TrendsFetchOutcome, UserProfileFetchOutcome,
    XUserProfile, fallback_common_trend_locations, resolve_trend_location,
};

pub use self::composer::{
    ACTION_ATTACH_COMPOSER_FILE, ACTION_BOOKMARK_FOCUSED, ACTION_DELETE_FOCUSED,
    ACTION_LIKE_FOCUSED, ACTION_OPEN_COMPOSER, ACTION_PASTE_COMPOSER_CLIPBOARD,
    ACTION_QUOTE_FOCUSED, ACTION_REPLY_FOCUSED, ACTION_REPOST_FOCUSED, ACTION_SUBMIT_COMPOSER,
    ACTION_TOGGLE_LONG_FORM, X_COMPOSER_PANEL_KEY, XComposerLane, XComposerState,
    composer_keybind_specs,
};

pub const X_PLUGIN_ID: &str = "x";

pub const ACTION_MEDIA_TILE_1: &str = "media_tile_1";
pub const ACTION_MEDIA_TILE_2: &str = "media_tile_2";
pub const ACTION_MEDIA_TILE_3: &str = "media_tile_3";
pub const ACTION_MEDIA_TILE_4: &str = "media_tile_4";
pub const ACTION_MEDIA_TILE_PREV: &str = "media_tile_prev";
pub const ACTION_MEDIA_TILE_NEXT: &str = "media_tile_next";
pub const ACTION_TOGGLE_INLINE_EXPAND: &str = "toggle_inline_expand";
pub const ACTION_ACTIVATE_QUOTED: &str = "activate_quoted_post";
pub const ACTION_TOGGLE_HIDE_REPOSTS: &str = "toggle_hide_reposts";
pub const ACTION_TOGGLE_MEDIA_ONLY: &str = "toggle_media_only";
pub const ACTION_TOGGLE_THREAD_MODE: &str = "toggle_thread_mode";
pub const ACTION_TOGGLE_AUTO_REFRESH: &str = "toggle_auto_refresh";
pub const ACTION_PREV_SUBTAB: &str = "prev_subtab";
pub const ACTION_NEXT_SUBTAB: &str = "next_subtab";
pub const ACTION_TOGGLE_LOCATION_PICKER: &str = "toggle_location_picker";
pub const ACTION_REFRESH_STREAM: &str = "refresh_stream";
pub const ACTION_TOGGLE_PIN_THREAD: &str = "toggle_pin_thread";

#[derive(Debug, Clone, Default)]
pub struct XTabState {
    pub display_mode: ConversationDisplayMode,
    pub thread: Option<ConversationThreadData>,
    pub timeline: Option<TimelineData>,
    pub user_profile: Option<XUserProfile>,
    pub trend_locations: Vec<TrendLocation>,
    pub location_picker_open: bool,
    pub location_filter_query: String,
    pub is_pinned: bool,
    pub loading: bool,
    pub loading_more: bool,
    pub expanding_cursors: HashSet<String>,
    pub error_message: Option<String>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub stream: VirtualStream<XSubKey>,
    pub jump_list: StreamJumpList<XSubKey>,
    pub revealed_sensitive_tiles: HashSet<(u64, u8)>,
    pub media_thumbs: HashMap<String, MediaKey>,
    pub media_origs: HashMap<String, MediaKey>,
    pub focal_focused_once: bool,
    pub search_cursor: usize,
    pub pending_repost_confirm: Option<u64>,
    pub pending_delete_confirm: Option<u64>,
    pub hide_reposts: bool,
    pub media_only: bool,
    pub expanded_filter_stubs: HashSet<u64>,
    pub is_merged_container: bool,
    pub container_descendants: Vec<(TabId, XRoute)>,
    pub auto_refresh: bool,
    pub initial_seen_seeded: bool,
    pub seen_status_ids: HashSet<u64>,
    pub unread_status_ids: HashSet<u64>,
    pub highlighted_status_ids: HashSet<u64>,
    pub pending_background_poll: bool,
}

impl XTabState {
    pub fn collect_all_posts(&self) -> Vec<XPost> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        if let Some(ref th) = self.thread {
            for anc in &th.ancestors {
                if anc.status_id != 0 && !anc.is_tombstone && seen.insert(anc.status_id) {
                    out.push(anc.clone());
                }
            }
            if let Some(ref fp) = th.focal_post
                && fp.status_id != 0
                && !fp.is_tombstone
                && seen.insert(fp.status_id)
            {
                out.push(fp.clone());
            }
            for (rp, _) in &th.replies {
                if rp.status_id != 0 && !rp.is_tombstone && seen.insert(rp.status_id) {
                    out.push(rp.clone());
                }
            }
        }
        if let Some(ref tl) = self.timeline {
            for p in &tl.posts {
                if p.status_id != 0 && !p.is_tombstone && seen.insert(p.status_id) {
                    out.push(p.clone());
                }
            }
        }
        out
    }

    pub fn compute_badge(&self) -> TabBadge {
        TabBadge {
            primary_count: self.unread_status_ids.len(),
            highlight_count: self.highlighted_status_ids.len(),
            ..Default::default()
        }
    }
    pub fn projected_items(&self) -> Vec<XStreamItem> {
        if let Some(ref th) = self.thread {
            return th.project_stream_items(self.display_mode);
        }
        if let Some(ref tl) = self.timeline {
            return tl.project_stream_items();
        }
        Vec::new()
    }

    pub fn projected_items_with_settings(&self, settings: &XSettings) -> Vec<XStreamItem> {
        let raw_items = self.projected_items();
        if !self.hide_reposts && !self.media_only && settings.filter_rules.is_empty() {
            return raw_items;
        }
        let mut out = Vec::with_capacity(raw_items.len());
        for item in raw_items {
            match item {
                XStreamItem::Post {
                    post,
                    depth,
                    is_focal,
                    is_ancestor,
                } => {
                    if self.hide_reposts && post.reposted_by.is_some() {
                        continue;
                    }
                    if self.media_only && post.media.is_empty() {
                        continue;
                    }
                    match evaluate_filter_rules(&settings.filter_rules, &post) {
                        Some((XFilterAction::Hide, _)) => continue,
                        Some((XFilterAction::CollapseStub, matched_rule_label))
                            if !self.expanded_filter_stubs.contains(&post.status_id) =>
                        {
                            out.push(XStreamItem::CollapsedFilterStub {
                                post,
                                matched_rule_label,
                                depth,
                            });
                        }
                        _ => {
                            out.push(XStreamItem::Post {
                                post,
                                depth,
                                is_focal,
                                is_ancestor,
                            });
                        }
                    }
                }
                other => out.push(other),
            }
        }
        out
    }

    pub fn has_loaded_content(&self) -> bool {
        self.thread.is_some() || self.timeline.is_some()
    }

    pub fn find_post(&self, status_id: u64) -> Option<&XPost> {
        if let Some(ref th) = self.thread
            && let Some(p) = th.find_post(status_id)
        {
            return Some(p);
        }
        if let Some(ref tl) = self.timeline
            && let Some(p) = tl.find_post(status_id)
        {
            return Some(p);
        }
        None
    }

    pub fn find_post_mut(&mut self, status_id: u64) -> Option<&mut XPost> {
        if let Some(ref mut th) = self.thread
            && let Some(p) = th.find_post_mut(status_id)
        {
            return Some(p);
        }
        if let Some(ref mut tl) = self.timeline
            && let Some(p) = tl.posts.iter_mut().find(|p| p.status_id == status_id)
        {
            return Some(p);
        }
        None
    }

    pub fn remove_post(&mut self, status_id: u64) {
        if let Some(ref mut th) = self.thread {
            th.remove_post(status_id);
        }
        if let Some(ref mut tl) = self.timeline {
            tl.posts.retain(|p| p.status_id != status_id);
        }
    }
}

#[derive(Debug, Clone)]
pub enum XMessage {
    Noop,
    RefreshTab(TabId),
    ToggleConversationMode(TabId),
    ConversationLoaded {
        tab_id: TabId,
        status_id: u64,
        result: Result<Box<ConversationFetchOutcome>, XClientError>,
    },
    TimelineLoaded {
        tab_id: TabId,
        expected_route: XRoute,
        append_cursor: Option<String>,
        result: Result<Box<TimelinePage>, XClientError>,
    },
    LoadNextTimelinePage(TabId),
    SwitchHomeMode {
        tab_id: TabId,
        mode: HomeTimelineMode,
    },
    SwitchSearchTab {
        tab_id: TabId,
        tab: SearchTab,
    },
    UserProfileLoaded {
        tab_id: TabId,
        expected_route: XRoute,
        append_cursor: Option<String>,
        result: Result<Box<UserProfileFetchOutcome>, XClientError>,
    },
    SwitchUserProfileTab {
        tab_id: TabId,
        tab: UserProfileTab,
    },
    TrendsLoaded {
        tab_id: TabId,
        expected_route: XRoute,
        result: Result<Box<TrendsFetchOutcome>, XClientError>,
    },
    ToggleTrendLocationPicker(TabId),
    SetTrendLocationFilter {
        tab_id: TabId,
        query: String,
    },
    SelectTrendLocation {
        tab_id: TabId,
        woeid: u32,
    },
    SwitchExploreCategory {
        tab_id: TabId,
        category: Option<ExploreCategory>,
    },
    SetDefaultTrendLocationInput(String),
    ActivateTrend {
        tab_id: TabId,
        query: String,
    },
    ExpandReplyCursor {
        tab_id: TabId,
        cursor: String,
    },
    ReplyCursorExpanded {
        tab_id: TabId,
        cursor: String,
        result: Result<serde_json::Value, XClientError>,
    },
    ActivateMediaTile {
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
    },
    ToggleMediaZoom {
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
    },
    RevealSensitiveTile {
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
    },
    MediaFetched {
        tab_id: TabId,
        media_id: String,
        is_orig: bool,
        is_private: bool,
        disk_path: Option<PathBuf>,
        bytes: Option<Vec<u8>>,
    },
    ActivateQuotedPost {
        tab_id: TabId,
        origin_status_id: u64,
        quoted_status_id: u64,
        quoted_author_handle: String,
    },
    OpenOutboundUrl {
        tab_id: TabId,
        url: String,
    },
    OpenAuthRecoveryBrowser(TabId),
    ImportCookiesFromBrowser(TabId),
    PasteCookiesFromClipboard(TabId),
    ClipboardCookiesRead(TabId, Option<String>),
    StreamFocusSynced {
        tab_id: TabId,
        focused_idx: usize,
        sub_focus: Option<XSubKey>,
        scroll_y: f32,
    },
    SetDefaultConversationMode(ConversationDisplayMode),
    SetCardWidthMode(CardWidthMode),
    ToggleBlurSensitive(bool),
    ToggleEnforceRateLimits(bool),
    SettingsImportBrowserCookies,
    TogglePinThread(TabId),
    SetRetentionPolicy(RetentionPolicy),
    ToggleAutoPinThreads(bool),
    StepRollingMaxAgeDays(i32),
    ResetRollingMaxAgeDays,
    StepRollingMaxSizeMib(i32),
    ResetRollingMaxSizeMib,
    SettingsPruneRollingCacheNow,
    SetFilterDraftKind(XFilterKind),
    SetFilterDraftAction(XFilterAction),
    SetFilterDraftPattern(String),
    AddDraftFilterRule,
    AddFilterRule(XFilterRule),
    ToggleFilterRuleEnabled {
        index: usize,
        enabled: bool,
    },
    RemoveFilterRule(usize),
    ClearFilterRules,
    ToggleHideReposts(TabId),
    ToggleMediaOnly(TabId),
    ToggleFilterStubExpanded {
        tab_id: TabId,
        status_id: u64,
    },
    ToggleAutoRefresh(TabId),
    AutoRefreshTick,
    StepAutoRefreshIntervalSecs(i32),
    ResetAutoRefreshIntervalSecs,
    ToggleComposerPanel,
    OpenComposerNewPost,
    OpenComposerReply {
        tab_id: Option<TabId>,
        status_id: u64,
        author_handle: String,
    },
    OpenComposerQuote {
        tab_id: Option<TabId>,
        status_id: u64,
        author_handle: String,
    },
    ResetComposerTargetToNew {
        is_private: bool,
    },
    ComposerTextChanged {
        is_private: bool,
        text: String,
    },
    ComposerToggleLongForm {
        is_private: bool,
        enabled: bool,
    },
    RequestDraftFilePicker {
        is_private: bool,
    },
    DraftFilePicked {
        is_private: bool,
        path: Option<PathBuf>,
    },
    PasteDraftFromClipboard {
        is_private: bool,
    },
    DraftClipboardRead {
        is_private: bool,
        data: ClipboardReadData,
    },
    SetDraftAttachmentAltText {
        is_private: bool,
        index: usize,
        alt_text: String,
    },
    RemoveDraftAttachment {
        is_private: bool,
        index: usize,
    },
    ClearComposerDraft {
        is_private: bool,
    },
    SubmitComposerDraft {
        is_private: bool,
        active_tab: Option<TabId>,
    },
    ComposerDraftSubmitted {
        is_private: bool,
        active_tab: Option<TabId>,
        result: Result<Box<XPost>, XClientError>,
    },
    ComposerOpenAuthRecoveryBrowser {
        is_private: bool,
    },
    ComposerImportCookiesFromBrowser {
        is_private: bool,
    },
    ComposerPasteCookiesFromClipboard {
        is_private: bool,
    },
    ComposerClipboardCookiesRead {
        is_private: bool,
        raw: Option<String>,
    },
    ToggleLikePost {
        tab_id: TabId,
        status_id: u64,
    },
    LikeMutationFinished {
        tab_id: TabId,
        status_id: u64,
        prev_liked: bool,
        prev_count: u64,
        result: Result<(), XClientError>,
    },
    ToggleBookmarkPost {
        tab_id: TabId,
        status_id: u64,
    },
    BookmarkMutationFinished {
        tab_id: TabId,
        status_id: u64,
        prev_bookmarked: bool,
        prev_count: u64,
        result: Result<(), XClientError>,
    },
    PromptRepostChoice {
        tab_id: TabId,
        status_id: u64,
    },
    CancelRepostPrompt {
        tab_id: TabId,
    },
    ConfirmRepost {
        tab_id: TabId,
        status_id: u64,
    },
    RepostMutationFinished {
        tab_id: TabId,
        status_id: u64,
        prev_reposted: bool,
        prev_count: u64,
        result: Result<(), XClientError>,
    },
    PromptDeletePost {
        tab_id: TabId,
        status_id: u64,
    },
    CancelDeletePrompt {
        tab_id: TabId,
    },
    ConfirmDeletePost {
        tab_id: TabId,
        status_id: u64,
    },
    DeletePostFinished {
        tab_id: TabId,
        status_id: u64,
        result: Result<(), XClientError>,
    },
}

pub struct XCore {
    pub settings: XSettings,
    pub endpoints: XEndpoints,
    pub cookie_store: XCookieStore,
    pub ops_registry: GraphQlOpsRegistry,
    pub rate_limiter: EndpointRateLimiter,
    pub client: XClient,
    pub store: Option<XStore>,
    pub media_store: Option<bough_runtime::MediaStore>,
    pub data_dir: Option<PathBuf>,
    pub is_sandboxed: bool,
    pub last_external_media_played: Option<String>,
    pub composer: XComposerState,
    pub filter_draft_kind: XFilterKind,
    pub filter_draft_action: XFilterAction,
    pub filter_draft_pattern: String,
    pub filter_draft_error: Option<String>,
    pub merged_newest_first: bool,
}

pub type XPlugin = XCore;

impl Default for XCore {
    fn default() -> Self {
        Self::new()
    }
}

fn route_requires_session_immediately(route: &XRoute) -> bool {
    matches!(
        route,
        XRoute::HomeTimeline { .. }
            | XRoute::Search { .. }
            | XRoute::Bookmarks
            | XRoute::List { .. }
            | XRoute::UserProfile {
                tab: UserProfileTab::Replies | UserProfileTab::Media,
                ..
            }
            | XRoute::Trends {
                explore_tab: Some(_),
                ..
            }
    )
}

fn scroll_intent_from_target(
    tab_id: TabId,
    items: &[XStreamItem],
    target: StreamScrollTarget<XSubKey>,
) -> Option<ScrollIntent> {
    let key_at = |idx: usize| -> Option<u64> { items.get(idx).map(XStreamItem::stream_key) };
    match target {
        StreamScrollTarget::SnapStart => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::SnapTop,
        }),
        StreamScrollTarget::SnapEnd => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::SnapBottom,
        }),
        StreamScrollTarget::FocusStep { index, is_down, .. } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
        }),
        StreamScrollTarget::FocusBody { index, is_down, .. } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
        }),
        StreamScrollTarget::AlignEdge {
            index, align_top, ..
        } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
        }),
        StreamScrollTarget::AlignBody {
            index, align_top, ..
        } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
        }),
    }
}

impl XCore {
    pub fn new() -> Self {
        let settings = XSettings::default();
        let endpoints = XEndpoints::default();
        let cookie_store = XCookieStore::in_memory();
        let ops_registry = GraphQlOpsRegistry::default();
        let rate_limiter = EndpointRateLimiter::new(EndpointRateLimitConfig {
            enforce_rate_limits: settings.enforce_rate_limits,
            ..Default::default()
        });
        let client = XClient::new(
            endpoints.clone(),
            cookie_store.clone(),
            ops_registry.clone(),
            rate_limiter.clone(),
        );
        Self {
            settings,
            endpoints,
            cookie_store,
            ops_registry,
            rate_limiter,
            client,
            store: None,
            media_store: None,
            data_dir: None,
            is_sandboxed: false,
            last_external_media_played: None,
            composer: XComposerState::default(),
            filter_draft_kind: XFilterKind::Keyword,
            filter_draft_action: XFilterAction::Hide,
            filter_draft_pattern: String::new(),
            filter_draft_error: None,
            merged_newest_first: true,
        }
    }

    pub fn projected_items_for_tab(&self, tab: &XTabState) -> Vec<XStreamItem> {
        tab.projected_items_with_settings(&self.settings)
    }

    pub(crate) fn related_tab_ids(
        &self,
        tab_id: TabId,
        state: &PluginStateRef<'_, XRoute, XTabState>,
    ) -> Vec<TabId> {
        state
            .tabs
            .live_ids()
            .into_iter()
            .filter(|&tid| tid != tab_id)
            .collect()
    }

    pub(crate) fn rebuild_merged_container_tab(
        &self,
        container_id: TabId,
        descendants: &[(TabId, XRoute)],
        state: &mut PluginStateRef<'_, XRoute, XTabState>,
    ) {
        let is_priv = state.is_tab_private(container_id);
        let mut seen_ids = HashSet::new();
        let mut merged_posts: Vec<XPost> = Vec::new();
        let mut merged_thumbs: HashMap<String, MediaKey> = HashMap::new();
        let mut merged_origs: HashMap<String, MediaKey> = HashMap::new();
        let mut merged_revealed: HashSet<(u64, u8)> = HashSet::new();
        let mut any_loading = false;
        let mut first_auth_recovery: Option<AuthRecoveryState> = None;

        for (child_id, _) in descendants {
            let Some(child_tab) = state.tab(*child_id) else {
                continue;
            };
            any_loading |= child_tab.loading;
            if first_auth_recovery.is_none() {
                first_auth_recovery = child_tab.auth_recovery.clone();
            }
            merged_thumbs.extend(
                child_tab
                    .media_thumbs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            merged_origs.extend(
                child_tab
                    .media_origs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            merged_revealed.extend(child_tab.revealed_sensitive_tiles.iter().copied());

            if let Some(ref th) = child_tab.thread {
                for anc in &th.ancestors {
                    if anc.status_id != 0 && seen_ids.insert(anc.status_id) {
                        merged_posts.push(anc.clone());
                    }
                }
                if let Some(ref fp) = th.focal_post
                    && fp.status_id != 0
                    && seen_ids.insert(fp.status_id)
                {
                    merged_posts.push(fp.clone());
                }
                for (rp, _) in &th.replies {
                    if rp.status_id != 0 && seen_ids.insert(rp.status_id) {
                        merged_posts.push(rp.clone());
                    }
                }
            }
            if let Some(ref tl) = child_tab.timeline {
                for p in &tl.posts {
                    if p.status_id != 0 && seen_ids.insert(p.status_id) {
                        merged_posts.push(p.clone());
                    }
                }
            }
        }

        if self.merged_newest_first {
            merged_posts.sort_by(|a, b| {
                b.created_at_unix
                    .cmp(&a.created_at_unix)
                    .then_with(|| b.status_id.cmp(&a.status_id))
            });
        } else {
            merged_posts.sort_by(|a, b| {
                a.created_at_unix
                    .cmp(&b.created_at_unix)
                    .then_with(|| a.status_id.cmp(&b.status_id))
            });
        }

        let has_posts = !merged_posts.is_empty();
        let ctab = state.tab_or_default(container_id, is_priv);
        ctab.is_merged_container = true;
        ctab.container_descendants = descendants.to_vec();
        ctab.loading = any_loading;
        ctab.auth_recovery = if has_posts { None } else { first_auth_recovery };
        ctab.media_thumbs.extend(merged_thumbs);
        ctab.media_origs.extend(merged_origs);
        ctab.revealed_sensitive_tiles.extend(merged_revealed);
        ctab.thread = None;
        ctab.timeline = Some(TimelineData {
            posts: merged_posts,
            trends: Vec::new(),
            top_cursor: None,
            bottom_cursor: None,
            resolved_location_name: None,
        });
        self.clamp_tab_focus_after_filter_change(ctab);
    }

    pub(crate) fn sync_open_merged_containers(
        &self,
        state: &mut PluginStateRef<'_, XRoute, XTabState>,
    ) {
        let open_containers: Vec<(TabId, Vec<(TabId, XRoute)>)> = state
            .tabs
            .live_ids()
            .into_iter()
            .filter_map(|tid| {
                let t = state.tab(tid)?;
                t.is_merged_container
                    .then(|| (tid, t.container_descendants.clone()))
            })
            .collect();
        for (cid, descs) in open_containers {
            self.rebuild_merged_container_tab(cid, &descs, state);
        }
    }

    fn clamp_tab_focus_after_filter_change(&self, tab: &mut XTabState) {
        let len = tab.projected_items_with_settings(&self.settings).len();
        if len == 0 {
            tab.stream.focused_idx = 0;
            tab.stream.sub_focus = None;
        } else if tab.stream.focused_idx >= len {
            tab.stream.focused_idx = len - 1;
            tab.stream.sub_focus = None;
        }
    }

    pub fn with_endpoints(mut self, endpoints: XEndpoints) -> Self {
        self.endpoints = endpoints.clone();
        self.rebuild_client();
        self
    }

    fn rebuild_client(&mut self) {
        self.client = XClient::new(
            self.endpoints.clone(),
            self.cookie_store.clone(),
            self.ops_registry.clone(),
            self.rate_limiter.clone(),
        );
    }

    fn purge_private_tab_ephemeral_media(&self, tab_id: TabId) {
        let Some(ref ms) = self.media_store else {
            return;
        };
        let prefix = format!("x_{tab_id}_");
        let keys_to_purge: Vec<String> = match ms.private_bytes().read() {
            Ok(guard) => guard
                .keys()
                .filter(|k| k.starts_with(&prefix))
                .cloned()
                .collect(),
            Err(_) => Vec::new(),
        };
        if keys_to_purge.is_empty() {
            return;
        }
        if let Ok(mut guard) = ms.private_bytes().write() {
            for k in &keys_to_purge {
                guard.remove(k);
            }
        }
        for k in keys_to_purge {
            ms.invalidate_key(MediaKey::ephemeral(k));
        }
    }

    fn is_bucket_paused_for_background(&self, bucket: &str) -> bool {
        if !self.settings.enforce_rate_limits {
            return false;
        }
        if self.rate_limiter.should_pause_background(bucket) {
            return true;
        }
        let floor = self.rate_limiter.config().bucket_for(bucket).background_floor;
        self.rate_limiter
            .window_state(bucket)
            .and_then(|w| w.remaining)
            .is_some_and(|rem| rem <= floor)
    }

    pub fn should_skip_background_poll_for_route(&self, route: &XRoute, is_private: bool) -> bool {
        let has_session = self.cookie_store.has_authenticated_session(is_private);
        match route {
            XRoute::ConversationThread { .. } => {
                if has_session {
                    self.is_bucket_paused_for_background("TweetDetail")
                } else {
                    self.is_bucket_paused_for_background("SyndicationTweetResult")
                        || self.is_bucket_paused_for_background("AnonymousStatusSsr")
                }
            }
            XRoute::HomeTimeline {
                mode: HomeTimelineMode::Following,
            } => self.is_bucket_paused_for_background("HomeLatestTimeline"),
            XRoute::HomeTimeline {
                mode: HomeTimelineMode::ForYou,
            } => self.is_bucket_paused_for_background("HomeTimeline"),
            XRoute::Search { .. } => self.is_bucket_paused_for_background("SearchTimeline"),
            XRoute::Bookmarks => self.is_bucket_paused_for_background("Bookmarks"),
            XRoute::List { .. } => self.is_bucket_paused_for_background("ListLatestTweetsTimeline"),
            XRoute::UserProfile { tab, .. } => {
                if has_session {
                    let op = match tab {
                        UserProfileTab::Posts => "UserTweets",
                        UserProfileTab::Replies => "UserTweetsAndReplies",
                        UserProfileTab::Media => "UserMedia",
                    };
                    self.is_bucket_paused_for_background("UserByScreenName")
                        || self.is_bucket_paused_for_background(op)
                } else {
                    self.is_bucket_paused_for_background("Guest:UserByScreenName")
                        || self.is_bucket_paused_for_background("Guest:UserTweets")
                        || self.is_bucket_paused_for_background("SyndicationProfile")
                }
            }
            XRoute::Trends {
                explore_tab: None, ..
            } => {
                self.is_bucket_paused_for_background("TrendsAvailable")
                    || self.is_bucket_paused_for_background("TrendsPlace")
            }
            XRoute::Trends {
                explore_tab: Some(_),
                ..
            } => {
                self.is_bucket_paused_for_background("ExplorePage")
                    || self.is_bucket_paused_for_background("GenericTimelineById")
            }
        }
    }

    fn post_targets_logged_in_twid(&self, post: &XPost, is_private: bool, tab: &XTabState) -> bool {
        let Some(twid) = self.cookie_store.logged_in_twid(is_private) else {
            return false;
        };
        if post.author.rest_id.trim() == twid {
            return false;
        }
        if post
            .in_reply_to_user_id
            .as_deref()
            .map(str::trim)
            == Some(twid.as_str())
        {
            return true;
        }
        if post
            .quoted_post
            .as_ref()
            .is_some_and(|qp| qp.author.rest_id.trim() == twid)
        {
            return true;
        }
        post.in_reply_to_status_id
            .and_then(|pid| tab.find_post(pid))
            .is_some_and(|parent| parent.author.rest_id.trim() == twid)
    }

    fn reconcile_loaded_posts_and_badge(
        &self,
        is_active: bool,
        is_private: bool,
        tab: &mut XTabState,
    ) -> Option<TabBadge> {
        let all_posts = tab.collect_all_posts();
        if !tab.initial_seen_seeded {
            for p in &all_posts {
                tab.seen_status_ids.insert(p.status_id);
            }
            tab.initial_seen_seeded = true;
            tab.unread_status_ids.clear();
            tab.highlighted_status_ids.clear();
            return None;
        }
        if is_active {
            for p in &all_posts {
                tab.seen_status_ids.insert(p.status_id);
            }
            let had_unread =
                !tab.unread_status_ids.is_empty() || !tab.highlighted_status_ids.is_empty();
            tab.unread_status_ids.clear();
            tab.highlighted_status_ids.clear();
            return had_unread.then(TabBadge::default);
        }

        let mut changed = false;
        for p in &all_posts {
            if tab.seen_status_ids.insert(p.status_id) {
                tab.unread_status_ids.insert(p.status_id);
                if self.post_targets_logged_in_twid(p, is_private, tab) {
                    tab.highlighted_status_ids.insert(p.status_id);
                }
                changed = true;
            }
        }
        changed.then(|| tab.compute_badge())
    }

    fn spawn_route_load(
        &self,
        tab_id: TabId,
        route: &XRoute,
        is_private: bool,
        tab: &mut XTabState,
    ) -> PluginTask<XMessage> {
        self.spawn_route_load_with_priority(
            tab_id,
            route,
            RequestPriority::Interactive,
            is_private,
            tab,
        )
    }

    fn spawn_route_load_with_priority(
        &self,
        tab_id: TabId,
        route: &XRoute,
        priority: RequestPriority,
        is_private: bool,
        tab: &mut XTabState,
    ) -> PluginTask<XMessage> {
        // Offline-first hydration from isolated SQLite WAL store (`x_store.db`) for normal tabs
        if !is_private
            && let XRoute::ConversationThread { status_id, .. } = route
            && tab.thread.is_none()
            && let Some(ref store) = self.store
            && let Ok(Some(cached)) = store.load_thread(*status_id)
        {
            tab.is_pinned = cached.pinned;
            tab.media_thumbs.extend(cached.media_thumbs);
            tab.media_origs.extend(cached.media_origs);
            tab.thread = Some(cached.thread);
            let items = tab.projected_items_with_settings(&self.settings);
            if !tab.focal_focused_once && !items.is_empty() {
                tab.focal_focused_once = true;
                let focal_idx = tab
                    .thread
                    .as_ref()
                    .and_then(|t| t.focal_index_in(&items))
                    .unwrap_or(0);
                let _ = tab.stream.set_focus(focal_idx, None);
            }
        }

        if route_requires_session_immediately(route)
            && !self.cookie_store.has_authenticated_session(is_private)
        {
            tab.loading = false;
            tab.pending_background_poll = false;
            tab.auth_recovery = Some(AuthRecoveryState::missing_session(
                "x.com",
                route.canonical_url(),
            ));
            return PluginTask::none();
        }

        let is_bg = matches!(priority, RequestPriority::Background);
        tab.pending_background_poll = is_bg;

        match route {
            XRoute::ConversationThread { status_id, .. } => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let sid = *status_id;
                let sandboxed = self.is_sandboxed;
                PluginTask::future(async move {
                    let result = fetch_conversation_thread_with_priority(
                        &client, sid, priority, is_private, sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::ConversationLoaded {
                        tab_id,
                        status_id: sid,
                        result,
                    }
                })
            }
            XRoute::HomeTimeline { mode } => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let m = *mode;
                let expected = route.clone();
                let sandboxed = self.is_sandboxed;
                PluginTask::future(async move {
                    let result = fetch_home_timeline_with_priority(
                        &client, m, None, priority, is_private, sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: None,
                        result,
                    }
                })
            }
            XRoute::Search { query, tab: stab } => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let q = query.clone();
                let st = *stab;
                let expected = route.clone();
                let sandboxed = self.is_sandboxed;
                PluginTask::future(async move {
                    let result = fetch_search_timeline_with_priority(
                        &client, &q, st, None, priority, is_private, sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: None,
                        result,
                    }
                })
            }
            XRoute::Bookmarks => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let expected = route.clone();
                let sandboxed = self.is_sandboxed;
                PluginTask::future(async move {
                    let result = fetch_bookmarks_timeline_with_priority(
                        &client, None, priority, is_private, sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: None,
                        result,
                    }
                })
            }
            XRoute::List { list_id } => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let lid = *list_id;
                let expected = route.clone();
                let sandboxed = self.is_sandboxed;
                PluginTask::future(async move {
                    let result = fetch_list_timeline_with_priority(
                        &client, lid, None, priority, is_private, sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: None,
                        result,
                    }
                })
            }
            XRoute::UserProfile { handle, tab: ptab } => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let h = handle.clone();
                let pt = *ptab;
                let cached = tab.user_profile.clone();
                let expected = route.clone();
                let sandboxed = self.is_sandboxed;
                PluginTask::future(async move {
                    let result = fetch_user_profile_and_timeline_with_priority(
                        &client,
                        &h,
                        pt,
                        None,
                        cached,
                        priority,
                        is_private,
                        sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::UserProfileLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: None,
                        result,
                    }
                })
            }
            XRoute::Trends {
                woeid,
                explore_tab: None,
            } => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let w = *woeid;
                let data_dir = self.data_dir.clone();
                let expected = route.clone();
                PluginTask::future(async move {
                    let result = fetch_regional_trends_with_locations_with_priority(
                        &client,
                        w,
                        data_dir.as_deref(),
                        priority,
                        is_private,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TrendsLoaded {
                        tab_id,
                        expected_route: expected,
                        result,
                    }
                })
            }
            XRoute::Trends {
                explore_tab: Some(category),
                ..
            } => {
                tab.loading = true;
                if !is_bg {
                    tab.error_message = None;
                }
                let client = self.client.clone();
                let cat = *category;
                let expected = route.clone();
                let sandboxed = self.is_sandboxed;
                PluginTask::future(async move {
                    let result = fetch_explore_category_timeline_with_priority(
                        &client, cat, None, priority, is_private, sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: None,
                        result,
                    }
                })
            }
        }
    }

    fn spawn_timeline_cursor_load(
        &self,
        tab_id: TabId,
        route: &XRoute,
        cursor: String,
        cached_profile: Option<XUserProfile>,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let client = self.client.clone();
        let expected = route.clone();
        let sandboxed = self.is_sandboxed;
        match route {
            XRoute::HomeTimeline { mode } => {
                let m = *mode;
                PluginTask::future(async move {
                    let result =
                        fetch_home_timeline(&client, m, Some(&cursor), is_private, sandboxed)
                            .await
                            .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: Some(cursor),
                        result,
                    }
                })
            }
            XRoute::Search { query, tab: stab } => {
                let q = query.clone();
                let st = *stab;
                PluginTask::future(async move {
                    let result = fetch_search_timeline(
                        &client,
                        &q,
                        st,
                        Some(&cursor),
                        is_private,
                        sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: Some(cursor),
                        result,
                    }
                })
            }
            XRoute::Bookmarks => PluginTask::future(async move {
                let result =
                    fetch_bookmarks_timeline(&client, Some(&cursor), is_private, sandboxed)
                        .await
                        .map(Box::new);
                XMessage::TimelineLoaded {
                    tab_id,
                    expected_route: expected,
                    append_cursor: Some(cursor),
                    result,
                }
            }),
            XRoute::List { list_id } => {
                let lid = *list_id;
                PluginTask::future(async move {
                    let result =
                        fetch_list_timeline(&client, lid, Some(&cursor), is_private, sandboxed)
                            .await
                            .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: Some(cursor),
                        result,
                    }
                })
            }
            XRoute::UserProfile { handle, tab: ptab } => {
                let h = handle.clone();
                let pt = *ptab;
                PluginTask::future(async move {
                    let result = fetch_user_profile_and_timeline(
                        &client,
                        &h,
                        pt,
                        Some(&cursor),
                        cached_profile,
                        is_private,
                        sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::UserProfileLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: Some(cursor),
                        result,
                    }
                })
            }
            XRoute::Trends {
                explore_tab: Some(category),
                ..
            } => {
                let cat = *category;
                PluginTask::future(async move {
                    let result = fetch_explore_category_timeline(
                        &client,
                        cat,
                        Some(&cursor),
                        is_private,
                        sandboxed,
                    )
                    .await
                    .map(Box::new);
                    XMessage::TimelineLoaded {
                        tab_id,
                        expected_route: expected,
                        append_cursor: Some(cursor),
                        result,
                    }
                })
            }
            _ => PluginTask::none(),
        }
    }

    fn spawn_thumbnail_downloads_for_posts(
        &self,
        tab_id: TabId,
        posts: &[XPost],
        existing_thumbs: &HashMap<String, MediaKey>,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let mut attachments: Vec<(u64, XMediaAttachment)> = Vec::new();
        for p in posts {
            for m in &p.media {
                attachments.push((p.status_id, m.clone()));
            }
            if let Some(ref qp) = p.quoted_post {
                for m in &qp.media {
                    attachments.push((qp.status_id, m.clone()));
                }
            }
        }
        let persist_to_disk = self.settings.retention_policy.persists_unpinned();
        let pinned = self.settings.retention_policy.pins_all_ingested();
        self.spawn_thumbnail_downloads_for_attachments(
            tab_id,
            attachments,
            existing_thumbs,
            persist_to_disk,
            pinned,
            is_private,
        )
    }

    fn spawn_thumbnail_downloads_for_thread(
        &self,
        tab_id: TabId,
        thread: &ConversationThreadData,
        existing_thumbs: &HashMap<String, MediaKey>,
        persist_to_disk: bool,
        pinned: bool,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let attachments = collect_thread_attachments_with_status(thread);
        self.spawn_thumbnail_downloads_for_attachments(
            tab_id,
            attachments,
            existing_thumbs,
            persist_to_disk,
            pinned,
            is_private,
        )
    }

    fn spawn_thumbnail_downloads_for_attachments(
        &self,
        tab_id: TabId,
        attachments: Vec<(u64, XMediaAttachment)>,
        existing_thumbs: &HashMap<String, MediaKey>,
        persist_to_disk: bool,
        pinned: bool,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let mut tasks = Vec::new();
        let mut scheduled_ids = HashSet::new();
        for (owner_sid, att) in attachments {
            if att.thumb_url.is_empty()
                || existing_thumbs.contains_key(&att.media_id)
                || !scheduled_ids.insert(att.media_id.clone())
            {
                continue;
            }
            let client = self.client.clone();
            let media_id = att.media_id.clone();
            let thumb_url = att.thumb_url.clone();
            let store_opt = (!is_private && persist_to_disk)
                .then(|| self.store.clone())
                .flatten();

            tasks.push(PluginTask::future(async move {
                let Some((bytes, ext)) = fetch_verified_image_bytes(
                    &client,
                    std::slice::from_ref(&thumb_url),
                    RequestPriority::Background,
                )
                .await
                else {
                    return XMessage::Noop;
                };
                if is_private || store_opt.is_none() {
                    XMessage::MediaFetched {
                        tab_id,
                        media_id,
                        is_orig: false,
                        is_private: true,
                        disk_path: None,
                        bytes: Some(bytes),
                    }
                } else if let Some(store) = store_opt {
                    match store.write_thumb_bytes(
                        owner_sid,
                        &media_id,
                        ext,
                        &bytes,
                        pinned,
                        now_unix_secs(),
                    ) {
                        Ok(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id,
                            is_orig: false,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        Err(_) => XMessage::Noop,
                    }
                } else {
                    XMessage::Noop
                }
            }));
        }
        PluginTask::batch(tasks)
    }

    fn spawn_orig_download(
        &self,
        tab_id: TabId,
        owner_status_id: u64,
        att: &XMediaAttachment,
        persist_to_disk: bool,
        pinned: bool,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        if att.full_urls.is_empty() {
            return PluginTask::none();
        }
        let client = self.client.clone();
        let media_id = att.media_id.clone();
        let urls = att.full_urls.clone();
        let store_opt = (!is_private && persist_to_disk)
            .then(|| self.store.clone())
            .flatten();

        PluginTask::future(async move {
            let Some((bytes, ext)) =
                fetch_verified_image_bytes(&client, &urls, RequestPriority::Interactive).await
            else {
                return XMessage::Noop;
            };
            if is_private || store_opt.is_none() {
                XMessage::MediaFetched {
                    tab_id,
                    media_id,
                    is_orig: true,
                    is_private: true,
                    disk_path: None,
                    bytes: Some(bytes),
                }
            } else if let Some(store) = store_opt {
                let suffix = format!("orig.{ext}");
                match store.write_orig_bytes(
                    owner_status_id,
                    &media_id,
                    &suffix,
                    &bytes,
                    pinned,
                    now_unix_secs(),
                ) {
                    Ok(path) => XMessage::MediaFetched {
                        tab_id,
                        media_id,
                        is_orig: true,
                        is_private: false,
                        disk_path: Some(path),
                        bytes: None,
                    },
                    Err(_) => XMessage::Noop,
                }
            } else {
                XMessage::Noop
            }
        })
    }

    fn spawn_pin_archive_media_downloads(
        &self,
        tab_id: TabId,
        thread: &ConversationThreadData,
        existing_thumbs: &HashMap<String, MediaKey>,
        existing_origs: &HashMap<String, MediaKey>,
    ) -> PluginTask<XMessage> {
        let Some(ref store_ref) = self.store else {
            return PluginTask::none();
        };
        let attachments = collect_thread_attachments_with_status(thread);
        let mut tasks = Vec::new();

        for (owner_sid, att) in attachments {
            let need_thumb = !att.thumb_url.is_empty()
                && !existing_thumbs
                    .get(&att.media_id)
                    .is_some_and(|k| !k.is_ephemeral());
            if need_thumb {
                let client = self.client.clone();
                let store = store_ref.clone();
                let mid = att.media_id.clone();
                let turl = att.thumb_url.clone();
                tasks.push(PluginTask::future(async move {
                    let Some((bytes, ext)) = fetch_verified_image_bytes(
                        &client,
                        std::slice::from_ref(&turl),
                        RequestPriority::Interactive,
                    )
                    .await
                    else {
                        return XMessage::Noop;
                    };
                    match store.write_thumb_bytes(
                        owner_sid,
                        &mid,
                        ext,
                        &bytes,
                        true,
                        now_unix_secs(),
                    ) {
                        Ok(path) => XMessage::MediaFetched {
                            tab_id,
                            media_id: mid,
                            is_orig: false,
                            is_private: false,
                            disk_path: Some(path),
                            bytes: None,
                        },
                        Err(_) => XMessage::Noop,
                    }
                }));
            }

            let has_disk_orig = existing_origs
                .get(&att.media_id)
                .is_some_and(|k| !k.is_ephemeral());
            if has_disk_orig {
                continue;
            }
            match att.kind {
                XMediaKind::Image if !att.full_urls.is_empty() => {
                    tasks.push(self.spawn_orig_download(
                        tab_id,
                        owner_sid,
                        &att,
                        true,
                        true,
                        false,
                    ));
                }
                XMediaKind::Video | XMediaKind::Gif => {
                    if let Some(ref mp4_url) = att.video_mp4_url {
                        let client = self.client.clone();
                        let store = store_ref.clone();
                        let mid = att.media_id.clone();
                        let vurl = mp4_url.clone();
                        tasks.push(PluginTask::future(async move {
                            let Some((bytes, suffix)) =
                                fetch_verified_mp4_bytes(&client, &vurl, RequestPriority::Interactive)
                                    .await
                            else {
                                return XMessage::Noop;
                            };
                            match store.write_orig_bytes(
                                owner_sid,
                                &mid,
                                &suffix,
                                &bytes,
                                true,
                                now_unix_secs(),
                            ) {
                                Ok(path) => XMessage::MediaFetched {
                                    tab_id,
                                    media_id: mid,
                                    is_orig: true,
                                    is_private: false,
                                    disk_path: Some(path),
                                    bytes: None,
                                },
                                Err(_) => XMessage::Noop,
                            }
                        }));
                    }
                }
                _ => {}
            }
        }
        PluginTask::batch(tasks)
    }

    pub fn matching_indices_for_tab(&self, tab: &XTabState, query: &str) -> Vec<usize> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.projected_items_for_tab(tab)
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match item {
                XStreamItem::Post { post, .. } => {
                    let hit = post.text.to_ascii_lowercase().contains(&q)
                        || post.author.handle.to_ascii_lowercase().contains(&q)
                        || post.author.name.to_ascii_lowercase().contains(&q);
                    hit.then_some(idx)
                }
                XStreamItem::CollapsedFilterStub {
                    post,
                    matched_rule_label,
                    ..
                } => {
                    let hit = post.author.handle.to_ascii_lowercase().contains(&q)
                        || matched_rule_label.to_ascii_lowercase().contains(&q);
                    hit.then_some(idx)
                }
                XStreamItem::Trend { trend } => {
                    let hit = trend.name.to_ascii_lowercase().contains(&q)
                        || trend.query.to_ascii_lowercase().contains(&q)
                        || trend
                            .domain_context
                            .as_ref()
                            .is_some_and(|c| c.to_ascii_lowercase().contains(&q));
                    hit.then_some(idx)
                }
                XStreamItem::ShowMoreReplies { .. } | XStreamItem::LoadMoreTimeline { .. } => None,
            })
            .collect()
    }

    fn handle_media_tile_activation(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabState>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let blur_pref = self.settings.blur_sensitive_media;
        let settings_snap = self.settings.clone();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let items = tab.projected_items_with_settings(&settings_snap);
        let Some((post_idx, post)) = items.iter().enumerate().find_map(|(i, it)| match it {
            XStreamItem::Post { post, .. } if post.status_id == status_id => {
                Some((i, (**post).clone()))
            }
            _ => None,
        }) else {
            return PluginOutcome::none();
        };
        let Some(att) = post.media.get(usize::from(tile_idx)).cloned() else {
            return PluginOutcome::none();
        };

        if post.possibly_sensitive
            && blur_pref
            && !tab.revealed_sensitive_tiles.contains(&(status_id, tile_idx))
        {
            tab.revealed_sensitive_tiles.insert((status_id, tile_idx));
            return PluginOutcome::none();
        }

        match att.kind {
            XMediaKind::Video | XMediaKind::Gif => {
                let target = tab
                    .media_origs
                    .get(&att.media_id)
                    .and_then(|k| k.as_disk_path())
                    .filter(|p| p.is_file())
                    .map(|p| p.to_string_lossy().into_owned())
                    .or_else(|| att.video_mp4_url.clone())
                    .unwrap_or_else(|| att.thumb_url.clone());
                self.last_external_media_played = Some(target.clone());
                let _ = ExternalMediaPlayer::new().play(&target, self.is_sandboxed);
                PluginOutcome::none()
            }
            XMediaKind::Image => {
                let pinned = tab.is_pinned;
                let persist = pinned || self.settings.retention_policy.persists_unpinned();
                let sub = XSubKey::MediaTile(tile_idx);
                let _ = tab.stream.set_focus(post_idx, Some(sub));
                let is_expanded = tab
                    .stream
                    .toggle_media_expanded(clamp_stream_item_key(status_id), Some(sub));
                if !is_expanded {
                    tab.stream.set_media_expansion_mode(
                        clamp_stream_item_key(status_id),
                        Some(sub),
                        bough_core::MediaExpansionMode::Thumbnail,
                    );
                }
                let need_orig = is_expanded && !tab.media_origs.contains_key(&att.media_id);
                let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
                    tab_id,
                    scroller: StreamScrollerKind::Primary,
                    op: ScrollOp::AlignItem {
                        item_key: clamp_stream_item_key(status_id),
                        sub_path: Some(vec![u64::from(tile_idx)]),
                        slot: ScrollSlot::Media,
                        mode: ScrollAlignMode::ExpandedMedia {
                            is_expanded,
                            is_selected: true,
                        },
                    },
                });
                if need_orig {
                    out = out.with_task(self.spawn_orig_download(
                        tab_id, status_id, &att, persist, pinned, is_priv,
                    ));
                }
                out
            }
        }
    }

    fn handle_media_zoom_toggle(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabState>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let pinned = tab.is_pinned;
        let persist = pinned || self.settings.retention_policy.persists_unpinned();
        let Some(post) = tab.find_post(status_id).cloned() else {
            return PluginOutcome::none();
        };
        let Some(att) = post.media.get(usize::from(tile_idx)).cloned() else {
            return PluginOutcome::none();
        };
        if !matches!(att.kind, XMediaKind::Image) {
            return PluginOutcome::none();
        }
        let sub = XSubKey::MediaTile(tile_idx);
        let mode = tab
            .stream
            .toggle_media_zoom(clamp_stream_item_key(status_id), Some(sub));
        let need_orig = mode.is_expanded() && !tab.media_origs.contains_key(&att.media_id);
        let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: clamp_stream_item_key(status_id),
                sub_path: Some(vec![u64::from(tile_idx)]),
                slot: ScrollSlot::Media,
                mode: ScrollAlignMode::ExpandedMedia {
                    is_expanded: mode.is_full_resolution(),
                    is_selected: true,
                },
            },
        });
        if need_orig {
            out = out.with_task(self.spawn_orig_download(
                tab_id, status_id, &att, persist, pinned, is_priv,
            ));
        }
        out
    }

    fn cycle_focused_media_tile(
        &mut self,
        tab_id: TabId,
        forward: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabState>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let settings_snap = self.settings.clone();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let pinned = tab.is_pinned;
        let persist = pinned || self.settings.retention_policy.persists_unpinned();
        let items = tab.projected_items_with_settings(&settings_snap);
        let Some(XStreamItem::Post { post, .. }) = items.get(tab.stream.focused_idx).cloned() else {
            return PluginOutcome::none();
        };
        let count = post.media.len().min(4);
        if count == 0 {
            return PluginOutcome::none();
        }
        let cur_tile = match tab.stream.sub_focus {
            Some(XSubKey::MediaTile(i)) if usize::from(i) < count => usize::from(i),
            _ => 0,
        };
        let next_tile = if forward {
            (cur_tile + 1) % count
        } else if cur_tile == 0 {
            count - 1
        } else {
            cur_tile - 1
        };
        let next_u8 = next_tile as u8;
        let next_sub = XSubKey::MediaTile(next_u8);

        let any_was_expanded = (0..count).any(|i| {
            tab.stream
                .media_expansion_mode(post.status_id, Some(&XSubKey::MediaTile(i as u8)))
                .is_expanded()
        });
        tab.stream.sub_focus = Some(next_sub);
        let mut need_orig_att: Option<(u64, XMediaAttachment)> = None;
        if any_was_expanded {
            for i in 0..count {
                let m = if i == next_tile && matches!(post.media[i].kind, XMediaKind::Image) {
                    bough_core::MediaExpansionMode::Fit
                } else {
                    bough_core::MediaExpansionMode::Thumbnail
                };
                tab.stream
                    .set_media_expansion_mode(post.status_id, Some(XSubKey::MediaTile(i as u8)), m);
            }
            if matches!(post.media[next_tile].kind, XMediaKind::Image)
                && !tab.media_origs.contains_key(&post.media[next_tile].media_id)
            {
                need_orig_att = Some((post.status_id, post.media[next_tile].clone()));
            }
        }

        let mut out = PluginOutcome::none();
        if let Some((owner_sid, att)) = need_orig_att {
            out = out.with_task(self.spawn_orig_download(
                tab_id, owner_sid, &att, persist, pinned, is_priv,
            ));
        }
        out
    }

    fn cycle_route_subtab(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, XRoute, XTabState>,
        tab_id: TabId,
        forward: bool,
    ) -> PluginOutcome<XRoute, XMessage> {
        let Some(route) = state.route(tab_id).cloned() else {
            return PluginOutcome::none();
        };
        match route {
            XRoute::HomeTimeline { mode } => {
                let next_mode = match mode {
                    HomeTimelineMode::Following => HomeTimelineMode::ForYou,
                    HomeTimelineMode::ForYou => HomeTimelineMode::Following,
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchHomeMode {
                        tab_id,
                        mode: next_mode,
                    },
                )
            }
            XRoute::UserProfile { tab, .. } => {
                let order = [
                    UserProfileTab::Posts,
                    UserProfileTab::Replies,
                    UserProfileTab::Media,
                ];
                let idx = order.iter().position(|&t| t == tab).unwrap_or(0);
                let next_idx = if forward {
                    (idx + 1) % order.len()
                } else {
                    (idx + order.len() - 1) % order.len()
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchUserProfileTab {
                        tab_id,
                        tab: order[next_idx],
                    },
                )
            }
            XRoute::Search { tab, .. } => {
                let order = [SearchTab::Top, SearchTab::Latest, SearchTab::Media];
                let idx = order.iter().position(|&t| t == tab).unwrap_or(0);
                let next_idx = if forward {
                    (idx + 1) % order.len()
                } else {
                    (idx + order.len() - 1) % order.len()
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchSearchTab {
                        tab_id,
                        tab: order[next_idx],
                    },
                )
            }
            XRoute::Trends { explore_tab, .. } => {
                let mut order: Vec<Option<ExploreCategory>> = vec![None];
                for cat in ExploreCategory::ALL {
                    order.push(Some(cat));
                }
                let idx = order.iter().position(|&c| c == explore_tab).unwrap_or(0);
                let next_idx = if forward {
                    (idx + 1) % order.len()
                } else {
                    (idx + order.len() - 1) % order.len()
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchExploreCategory {
                        tab_id,
                        category: order[next_idx],
                    },
                )
            }
            XRoute::ConversationThread { .. } | XRoute::Bookmarks | XRoute::List { .. } => {
                PluginOutcome::none()
            }
        }
    }
}

impl PluginCore for XCore {
    type Route = XRoute;
    type Settings = XSettings;
    type Message = XMessage;
    type TabState = XTabState;

    fn id(&self) -> &'static str {
        X_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "X"
    }

    fn description(&self) -> &'static str {
        "Personal-session X (x.com) browsing, location trends, publishing, and archiving."
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.settings = settings;
        self.data_dir = Some(ctx.plugin_data_dir.clone());
        self.store = Some(XStore::new(&ctx.plugin_data_dir));
        self.is_sandboxed = ctx.is_sandboxed;
        self.cookie_store = XCookieStore::load_from_path(ctx.plugin_data_dir.join("cookies.json"));
        self.cookie_store
            .shared()
            .set_default_user_agent(ctx.default_user_agent.clone());
        self.cookie_store
            .shared()
            .set_use_account_cookies_in_private_tabs(ctx.use_account_cookies_in_private_tabs);
        self.ops_registry =
            GraphQlOpsRegistry::load_or_default(Some(ctx.plugin_data_dir.join("graphql_ops_cache.json")));
        self.rate_limiter
            .set_enforce_rate_limits(self.settings.enforce_rate_limits);
        self.load_normal_draft_from_disk();
        self.rebuild_client();
        PluginTask::none()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn apply_settings(
        &mut self,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        self.rate_limiter
            .set_enforce_rate_limits(settings.enforce_rate_limits);
        self.settings = settings;
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(route.canonical_url()),
            default_title: route.default_title(),
            icon: "𝕏".to_string(),
            display_type: "X".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let mut route = XRoute::parse_claimed_url(input)?;
        if let XRoute::Trends {
            ref mut woeid,
            explore_tab: None,
        } = route
            && *woeid == 1
            && !XRoute::url_has_explicit_woeid(input)
            && self.settings.default_trend_woeid > 0
        {
            *woeid = self.settings.default_trend_woeid;
        }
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

    fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        vec![PluginHeaderAction {
            action_id: X_COMPOSER_PANEL_KEY.to_string(),
            icon: "✍".to_string(),
            label: "Compose X Post".to_string(),
            is_active: ctx.is_panel_open(X_COMPOSER_PANEL_KEY),
        }]
    }

    fn panel_default_geometry(&self, panel_key: &str) -> (f32, f32, f32, f32) {
        if panel_key == X_COMPOSER_PANEL_KEY {
            (460.0, 420.0, 340.0, 240.0)
        } else {
            (420.0, 380.0, 300.0, 180.0)
        }
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        let mut specs = default_stream_keybind_specs();
        for (action_id, label, key) in [
            (ACTION_MEDIA_TILE_1, "Expand Media Tile 1", "1"),
            (ACTION_MEDIA_TILE_2, "Expand Media Tile 2", "2"),
            (ACTION_MEDIA_TILE_3, "Expand Media Tile 3", "3"),
            (ACTION_MEDIA_TILE_4, "Expand Media Tile 4", "4"),
            (ACTION_MEDIA_TILE_PREV, "Previous Media Tile", "{"),
            (ACTION_MEDIA_TILE_NEXT, "Next Media Tile", "}"),
            (
                ACTION_TOGGLE_INLINE_EXPAND,
                "Expand / Collapse Focused Media or Stub",
                "e",
            ),
            (
                ACTION_ACTIVATE_QUOTED,
                "Jump to or Open Focused Quoted Post",
                "J",
            ),
            (
                ACTION_TOGGLE_HIDE_REPOSTS,
                "Toggle Hide Reposts on Tab",
                "H",
            ),
            (ACTION_TOGGLE_MEDIA_ONLY, "Toggle Media Only on Tab", "i"),
            (
                ACTION_TOGGLE_THREAD_MODE,
                "Toggle Threaded / Flat Chronological View",
                "t",
            ),
            (
                ACTION_TOGGLE_AUTO_REFRESH,
                "Toggle Background Auto-Refresh on Tab",
                "u",
            ),
            (ACTION_PREV_SUBTAB, "Previous Route Sub-Tab", "["),
            (ACTION_NEXT_SUBTAB, "Next Route Sub-Tab", "]"),
            (
                ACTION_TOGGLE_LOCATION_PICKER,
                "Toggle Trend Location Picker",
                "L",
            ),
            (ACTION_REFRESH_STREAM, "Refresh Current Stream", "r"),
            (
                ACTION_TOGGLE_PIN_THREAD,
                "Pin / Archive Current Thread",
                "p",
            ),
        ] {
            specs.push(PluginKeybindSpec {
                action_id: action_id.to_string(),
                label: label.to_string(),
                default_sequences: vec![key.to_string()],
                allow_while_input_focused: false,
                category: Some("X Stream & Media".to_string()),
            });
        }
        specs.extend(composer_keybind_specs());
        specs
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if self.media_store.is_none() {
            self.media_store = Some(state.media.shallow_static_clone());
        }
        match msg {
            XMessage::Noop => PluginOutcome::none(),
            XMessage::RefreshTab(tab_id) => {
                self.client.reset_circuit_breaker();
                if let Some(descendants) = state
                    .tab(tab_id)
                    .filter(|t| t.is_merged_container)
                    .map(|t| t.container_descendants.clone())
                {
                    let mut tasks = Vec::new();
                    for (child_id, child_route) in &descendants {
                        let child_priv = state.is_tab_private(*child_id);
                        let child_tab = state.tab_or_default(*child_id, child_priv);
                        tasks.push(self.spawn_route_load(
                            *child_id,
                            child_route,
                            child_priv,
                            child_tab,
                        ));
                    }
                    self.rebuild_merged_container_tab(tab_id, &descendants, &mut state);
                    return PluginOutcome::from_task(PluginTask::batch(tasks));
                }
                let is_priv = state.is_tab_private(tab_id);
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let tab = state.tab_or_default(tab_id, is_priv);
                let task = self.spawn_route_load(tab_id, &route, is_priv, tab);
                PluginOutcome::from_task(task)
            }
            XMessage::ToggleConversationMode(tab_id) => {
                let settings_snap = self.settings.clone();
                let Some(tab) = state.tab_mut(tab_id) else {
                    return PluginOutcome::none();
                };
                let prev_items = tab.projected_items_with_settings(&settings_snap);
                let prev_key = prev_items
                    .get(tab.stream.focused_idx)
                    .map(XStreamItem::stream_key);
                tab.display_mode = tab.display_mode.toggle();
                let new_items = tab.projected_items_with_settings(&settings_snap);
                if let Some(pk) = prev_key
                    && let Some(new_idx) = new_items.iter().position(|it| it.stream_key() == pk)
                {
                    let _ = tab.stream.set_focus(new_idx, None);
                    return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: pk,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::AlignEdge { align_top: true },
                        },
                    });
                }
                PluginOutcome::none()
            }
            XMessage::ConversationLoaded {
                tab_id,
                status_id,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let route_opt = state.route(tab_id).cloned();
                let Some(XRoute::ConversationThread {
                    status_id: cur_sid,
                    ref author_hint,
                }) = route_opt
                else {
                    return PluginOutcome::none();
                };
                if cur_sid != status_id {
                    return PluginOutcome::none();
                }

                match result {
                    Ok(outcome_box) => {
                        let outcome = *outcome_box;
                        let prior_pinned = state
                            .tab(tab_id)
                            .is_some_and(|t| t.is_pinned)
                            || (!is_priv
                                && self
                                    .store
                                    .as_ref()
                                    .and_then(|s| s.is_thread_pinned(status_id).ok())
                                    .unwrap_or(false));
                        let auto_pin = !is_priv
                            && (self.settings.retention_policy
                                == RetentionPolicy::ArchiveEverything
                                || (self.settings.retention_policy
                                    == RetentionPolicy::RollingWithPinned
                                    && self.settings.auto_pin_threads));
                        let effective_pin = prior_pinned || auto_pin;
                        let persist_to_disk = !is_priv
                            && (effective_pin
                                || self.settings.retention_policy.persists_unpinned());

                        let now = now_unix_secs();
                        let mut effective_thread = outcome.thread;
                        let mut cached_thumbs = HashMap::new();
                        let mut cached_origs = HashMap::new();
                        if !is_priv
                            && persist_to_disk
                            && let Some(ref store) = self.store
                        {
                            if let Ok(merged) = store.ingest_thread(
                                &effective_thread,
                                self.settings.retention_policy,
                                effective_pin,
                                now,
                            ) {
                                effective_thread = merged;
                            }
                            if self.settings.retention_policy
                                == RetentionPolicy::RollingWithPinned
                            {
                                let _ = store.prune_rolling_cache(
                                    now,
                                    self.settings.rolling_max_age_days,
                                    self.settings.rolling_max_size_mib,
                                );
                            }
                            if let Ok(Some(rec)) = store.load_thread(status_id) {
                                cached_thumbs = rec.media_thumbs;
                                cached_origs = rec.media_origs;
                            }
                        }

                        let mut existing_thumbs = state
                            .tab(tab_id)
                            .map(|t| t.media_thumbs.clone())
                            .unwrap_or_default();
                        existing_thumbs.extend(cached_thumbs.clone());
                        let thumb_task = self.spawn_thumbnail_downloads_for_thread(
                            tab_id,
                            &effective_thread,
                            &existing_thumbs,
                            persist_to_disk,
                            effective_pin,
                            is_priv,
                        );
                        let new_title = effective_thread
                            .focal_post
                            .as_ref()
                            .map(|fp| {
                                let preview: String = fp.text.chars().take(36).collect();
                                if preview.is_empty() {
                                    format!("@{} #{}", fp.author.handle, fp.status_id)
                                } else {
                                    format!("@{}: {}", fp.author.handle, preview)
                                }
                            });
                        let new_author_handle = effective_thread
                            .focal_post
                            .as_ref()
                            .map(|fp| fp.author.handle.clone())
                            .filter(|h| !h.is_empty() && h != "unknown");

                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.error_message = None;
                        tab.auth_recovery = outcome.auth_recovery;
                        tab.is_pinned = effective_pin;
                        tab.media_thumbs.extend(cached_thumbs);
                        tab.media_origs.extend(cached_origs);
                        tab.thread = Some(effective_thread);

                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        let items = tab.projected_items_with_settings(&self.settings);
                        let mut out = PluginOutcome::from_task(thumb_task);
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }

                        if !tab.focal_focused_once && !items.is_empty() {
                            tab.focal_focused_once = true;
                            let focal_idx = tab
                                .thread
                                .as_ref()
                                .and_then(|t| t.focal_index_in(&items))
                                .unwrap_or(0);
                            let _ = tab.stream.set_focus(focal_idx, None);
                            if !was_bg {
                                let item_key = items[focal_idx].stream_key();
                                out = out.with_scroll_intent(ScrollIntent {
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

                        if author_hint.is_none()
                            && let Some(resolved_handle) = new_author_handle
                        {
                            out = out.with_route_update(
                                tab_id,
                                XRoute::ConversationThread {
                                    status_id,
                                    author_hint: Some(resolved_handle),
                                },
                                new_title,
                                false,
                            );
                        } else if let Some(t) = new_title {
                            out = out.with_title(tab_id, t);
                        }
                        self.sync_open_merged_containers(&mut state);
                        out
                    }
                    Err(err) => {
                        let canonical = XRoute::ConversationThread {
                            status_id,
                            author_hint: author_hint.clone(),
                        }
                        .canonical_url();
                        if !is_priv
                            && matches!(err, XClientError::NotFound)
                            && let Some(ref store) = self.store
                            && let Ok(Some(preserved)) =
                                store.mark_pinned_thread_remotely_deleted(status_id, now_unix_secs())
                        {
                            let tab = state.tab_or_default(tab_id, false);
                            tab.loading = false;
                            tab.error_message = None;
                            tab.is_pinned = true;
                            tab.media_thumbs.extend(preserved.media_thumbs);
                            tab.media_origs.extend(preserved.media_origs);
                            tab.thread = Some(preserved.thread);
                            self.sync_open_merged_containers(&mut state);
                            return PluginOutcome::none();
                        }
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.auth_recovery = err.to_auth_recovery(&canonical);
                        if tab.thread.is_none() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
                        self.sync_open_merged_containers(&mut state);
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::TimelineLoaded {
                tab_id,
                expected_route,
                append_cursor,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(cur_route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                if cur_route != expected_route {
                    return PluginOutcome::none();
                }
                match result {
                    Ok(page_box) => {
                        let page = *page_box;
                        let existing_thumbs = state
                            .tab(tab_id)
                            .map(|t| t.media_thumbs.clone())
                            .unwrap_or_default();
                        let thumb_task = self.spawn_thumbnail_downloads_for_posts(
                            tab_id,
                            &page.posts,
                            &existing_thumbs,
                            is_priv,
                        );
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.error_message = None;
                        tab.auth_recovery = None;
                        if append_cursor.is_some() {
                            if let Some(ref mut tl) = tab.timeline {
                                let prev_focused = tab.stream.focused_idx;
                                let prev_scroll = tab.stream.scroll_y;
                                tl.append_page(page);
                                let new_len = tl.project_stream_items().len();
                                if new_len > 0 {
                                    tab.stream.focused_idx = prev_focused.min(new_len - 1);
                                }
                                tab.stream.scroll_y = prev_scroll;
                            } else {
                                tab.timeline = Some(TimelineData::from_page(page));
                            }
                        } else {
                            tab.thread = None;
                            tab.timeline = Some(TimelineData::from_page(page));
                        }
                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        self.sync_open_merged_containers(&mut state);
                        let mut out = PluginOutcome::from_task(thumb_task);
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }
                        out
                    }
                    Err(err) => {
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery = err.to_auth_recovery(&canonical);
                        if !was_bg || !tab.has_loaded_content() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
                        self.sync_open_merged_containers(&mut state);
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::LoadNextTimelinePage(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let (cursor_opt, cached_prof) = state
                    .tab_mut(tab_id)
                    .map(|t| {
                        if t.loading_more {
                            return (None, None);
                        }
                        let c = t.timeline.as_ref().and_then(|tl| tl.bottom_cursor.clone());
                        if c.is_some() {
                            t.loading_more = true;
                        }
                        (c, t.user_profile.clone())
                    })
                    .unwrap_or((None, None));
                let Some(cursor) = cursor_opt else {
                    return PluginOutcome::none();
                };
                PluginOutcome::from_task(self.spawn_timeline_cursor_load(
                    tab_id,
                    &route,
                    cursor,
                    cached_prof,
                    is_priv,
                ))
            }
            XMessage::UserProfileLoaded {
                tab_id,
                expected_route,
                append_cursor,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(cur_route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                if cur_route != expected_route {
                    return PluginOutcome::none();
                }
                match result {
                    Ok(outcome_box) => {
                        let outcome = *outcome_box;
                        let existing_thumbs = state
                            .tab(tab_id)
                            .map(|t| t.media_thumbs.clone())
                            .unwrap_or_default();
                        let mut attachments: Vec<(u64, XMediaAttachment)> = Vec::new();
                        if let Some(ref av_url) = outcome.profile.avatar_url {
                            attachments.push((
                                0,
                                XMediaAttachment {
                                    media_id: outcome.profile.avatar_media_id(),
                                    kind: XMediaKind::Image,
                                    thumb_url: av_url.clone(),
                                    full_urls: Vec::new(),
                                    video_mp4_url: None,
                                    alt_text: None,
                                    width: Some(72),
                                    height: Some(72),
                                    thumb_key: None,
                                    full_key: None,
                                },
                            ));
                        }
                        for p in &outcome.page.posts {
                            for m in &p.media {
                                attachments.push((p.status_id, m.clone()));
                            }
                            if let Some(ref qp) = p.quoted_post {
                                for m in &qp.media {
                                    attachments.push((qp.status_id, m.clone()));
                                }
                            }
                        }
                        let persist_to_disk = self.settings.retention_policy.persists_unpinned();
                        let pinned = self.settings.retention_policy.pins_all_ingested();
                        let thumb_task = self.spawn_thumbnail_downloads_for_attachments(
                            tab_id,
                            attachments,
                            &existing_thumbs,
                            persist_to_disk,
                            pinned,
                            is_priv,
                        );

                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.error_message = None;
                        tab.auth_recovery = None;
                        tab.user_profile = Some(outcome.profile);
                        if append_cursor.is_some() {
                            if let Some(ref mut tl) = tab.timeline {
                                let prev_focused = tab.stream.focused_idx;
                                let prev_scroll = tab.stream.scroll_y;
                                tl.append_page(outcome.page);
                                let new_len = tl.project_stream_items().len();
                                if new_len > 0 {
                                    tab.stream.focused_idx = prev_focused.min(new_len - 1);
                                }
                                tab.stream.scroll_y = prev_scroll;
                            } else {
                                tab.timeline = Some(TimelineData::from_page(outcome.page));
                            }
                        } else {
                            tab.thread = None;
                            tab.timeline = Some(TimelineData::from_page(outcome.page));
                        }
                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        self.sync_open_merged_containers(&mut state);
                        let mut out = PluginOutcome::from_task(thumb_task);
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }
                        out
                    }
                    Err(err) => {
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery = err.to_auth_recovery(&canonical);
                        if !was_bg || !tab.has_loaded_content() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::SwitchUserProfileTab {
                tab_id,
                tab: target_ptab,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(XRoute::UserProfile { handle, .. }) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let new_route = XRoute::UserProfile {
                    handle,
                    tab: target_ptab,
                };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.timeline = None;
                tab.thread = None;
                tab.auth_recovery = None;
                tab.error_message = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::TrendsLoaded {
                tab_id,
                expected_route,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(cur_route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                if cur_route != expected_route {
                    return PluginOutcome::none();
                }
                match result {
                    Ok(outcome_box) => {
                        let outcome = *outcome_box;
                        let new_title = outcome
                            .page
                            .resolved_location_name
                            .as_ref()
                            .map(|loc| format!("Trends ({loc})"));
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.error_message = None;
                        tab.auth_recovery = None;
                        tab.thread = None;
                        if !outcome.locations.is_empty() {
                            tab.trend_locations = outcome.locations;
                        }
                        tab.timeline = Some(TimelineData::from_page(outcome.page));
                        let mut out = PluginOutcome::none();
                        if let Some(t) = new_title {
                            out = out.with_title(tab_id, t);
                        }
                        out
                    }
                    Err(err) => {
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery = err.to_auth_recovery(&canonical);
                        tab.error_message = Some(format!("{err:?}"));
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::ToggleTrendLocationPicker(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.location_picker_open = !tab.location_picker_open;
                }
                PluginOutcome::none()
            }
            XMessage::SetTrendLocationFilter { tab_id, query } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.location_filter_query = query;
                    tab.location_picker_open = true;
                }
                PluginOutcome::none()
            }
            XMessage::SelectTrendLocation { tab_id, woeid } => {
                let is_priv = state.is_tab_private(tab_id);
                let new_route = XRoute::Trends {
                    woeid: woeid.max(1),
                    explore_tab: None,
                };
                let loc_title = state
                    .tab(tab_id)
                    .and_then(|t| {
                        t.trend_locations
                            .iter()
                            .find(|l| l.woeid == woeid)
                            .map(|l| format!("Trends ({})", l.name))
                    })
                    .unwrap_or_else(|| new_route.default_title());
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_picker_open = false;
                tab.timeline = None;
                tab.thread = None;
                tab.auth_recovery = None;
                tab.error_message = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(loc_title),
                    true,
                )
            }
            XMessage::SwitchExploreCategory { tab_id, category } => {
                let is_priv = state.is_tab_private(tab_id);
                let cur_woeid = match state.route(tab_id) {
                    Some(XRoute::Trends { woeid, .. }) => *woeid,
                    _ => self.settings.default_trend_woeid.max(1),
                };
                let new_route = XRoute::Trends {
                    woeid: cur_woeid,
                    explore_tab: category,
                };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_picker_open = false;
                tab.timeline = None;
                tab.thread = None;
                tab.auth_recovery = None;
                tab.error_message = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::SetDefaultTrendLocationInput(raw_input) => {
                let trimmed = raw_input.trim();
                self.settings.default_trend_location_label = trimmed.to_string();
                let cached_locs = self
                    .client
                    .cached_trend_locations()
                    .map(|(_, l)| l)
                    .unwrap_or_else(fallback_common_trend_locations);
                if trimmed.is_empty() {
                    self.settings.default_trend_woeid = 1;
                    self.settings.default_trend_location_label = "Worldwide".to_string();
                } else if let Some(matched) = resolve_trend_location(&cached_locs, trimmed) {
                    self.settings.default_trend_woeid = matched.woeid;
                    self.settings.default_trend_location_label = matched.name.clone();
                } else if let Ok(num) = trimmed.parse::<u32>()
                    && num > 0
                {
                    self.settings.default_trend_woeid = num;
                }
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SwitchHomeMode { tab_id, mode } => {
                let is_priv = state.is_tab_private(tab_id);
                let new_route = XRoute::HomeTimeline { mode };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.timeline = None;
                tab.thread = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::SwitchSearchTab { tab_id, tab: stab } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(XRoute::Search { query, .. }) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let new_route = XRoute::Search { query, tab: stab };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.timeline = None;
                tab.thread = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::ActivateTrend { tab_id, query } => {
                let route = XRoute::Search {
                    query,
                    tab: SearchTab::Top,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::ExpandReplyCursor { tab_id, cursor } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(focal_id) = state
                    .tab(tab_id)
                    .and_then(|t| t.thread.as_ref().map(|th| th.focal_status_id))
                else {
                    return PluginOutcome::none();
                };
                if let Some(tab) = state.tab_mut(tab_id)
                    && !tab.expanding_cursors.insert(cursor.clone())
                {
                    return PluginOutcome::none();
                }
                let client = self.client.clone();
                let sandboxed = self.is_sandboxed;
                PluginOutcome::from_task(PluginTask::future(async move {
                    let result =
                        fetch_reply_cursor_json(&client, focal_id, &cursor, is_private_flag(is_priv), sandboxed)
                            .await;
                    XMessage::ReplyCursorExpanded {
                        tab_id,
                        cursor,
                        result,
                    }
                }))
            }
            XMessage::ReplyCursorExpanded {
                tab_id,
                cursor,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let canonical = state
                    .route(tab_id)
                    .map(XRoute::canonical_url)
                    .unwrap_or_else(|| "https://x.com/".to_string());
                let endpoints = self.endpoints.clone();
                let mut thumb_task = PluginTask::none();
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.expanding_cursors.remove(&cursor);
                    match result {
                        Ok(json) => {
                            let pinned = tab.is_pinned;
                            let persist = !is_priv
                                && (pinned || self.settings.retention_policy.persists_unpinned());
                            if let Some(ref mut thread) = tab.thread {
                                merge_cursor_expansion_into_thread(
                                    thread,
                                    &cursor,
                                    &json,
                                    &endpoints,
                                );
                                if persist && let Some(ref store) = self.store {
                                    let _ = store.ingest_thread(
                                        thread,
                                        self.settings.retention_policy,
                                        pinned,
                                        now_unix_secs(),
                                    );
                                }
                                let existing = tab.media_thumbs.clone();
                                thumb_task = self.spawn_thumbnail_downloads_for_thread(
                                    tab_id,
                                    thread,
                                    &existing,
                                    persist,
                                    pinned,
                                    is_priv,
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(rec) = err.to_auth_recovery(&canonical) {
                                tab.auth_recovery = Some(rec);
                            }
                        }
                    }
                }
                self.sync_open_merged_containers(&mut state);
                PluginOutcome::from_task(thumb_task)
            }
            XMessage::ActivateMediaTile {
                tab_id,
                status_id,
                tile_idx,
            } => self.handle_media_tile_activation(tab_id, status_id, tile_idx, &mut state),
            XMessage::ToggleMediaZoom {
                tab_id,
                status_id,
                tile_idx,
            } => self.handle_media_zoom_toggle(tab_id, status_id, tile_idx, &mut state),
            XMessage::RevealSensitiveTile {
                tab_id,
                status_id,
                tile_idx,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.revealed_sensitive_tiles.insert((status_id, tile_idx));
                }
                self.sync_open_merged_containers(&mut state);
                PluginOutcome::none()
            }
            XMessage::MediaFetched {
                tab_id,
                media_id,
                is_orig,
                is_private,
                disk_path,
                bytes,
            } => {
                let key = if is_private {
                    let kind_tag = if is_orig { "orig" } else { "thumb" };
                    let eph = MediaKey::ephemeral(format!("x_{tab_id}_{kind_tag}_{media_id}"));
                    if let Some(raw_bytes) = bytes {
                        state.media.store_private_bytes(&eph, raw_bytes);
                    }
                    eph
                } else if let Some(p) = disk_path {
                    MediaKey::disk(p)
                } else {
                    return PluginOutcome::none();
                };
                if let Some(tab) = state.tab_mut(tab_id) {
                    if is_orig {
                        tab.media_origs.insert(media_id, key);
                    } else {
                        tab.media_thumbs.insert(media_id, key);
                    }
                }
                self.sync_open_merged_containers(&mut state);
                PluginOutcome::none()
            }
            XMessage::ActivateQuotedPost {
                tab_id,
                origin_status_id,
                quoted_status_id,
                quoted_author_handle,
            } => {
                let settings_snap = self.settings.clone();
                if let Some(tab) = state.tab_mut(tab_id) {
                    let items = tab.projected_items_with_settings(&settings_snap);
                    if let Some(target_idx) = items.iter().position(|it| {
                        matches!(it, XStreamItem::Post { post, .. } if post.status_id == quoted_status_id)
                    }) {
                        let origin_sub = tab.stream.sub_focus;
                        let origin_scroll = tab.stream.scroll_y;
                        tab.jump_list.record_jump(StreamJumpEntry::new(
                            origin_status_id,
                            origin_sub,
                            origin_scroll,
                        ));
                        let _ = tab.stream.set_focus(target_idx, None);
                        return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: clamp_stream_item_key(quoted_status_id),
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                }
                let hint = (!quoted_author_handle.trim().is_empty()
                    && quoted_author_handle != "unknown")
                    .then_some(quoted_author_handle.clone());
                let route = XRoute::ConversationThread {
                    status_id: quoted_status_id,
                    author_hint: hint,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::OpenOutboundUrl { tab_id, url } => {
                PluginOutcome::none().with_cross_url(Some(tab_id), url, CrossUrlMode::OpenChild)
            }
            XMessage::OpenAuthRecoveryBrowser(tab_id) => {
                let target_url = state
                    .tab(tab_id)
                    .and_then(|t| t.auth_recovery.as_ref().map(|r| r.browser_url.clone()))
                    .or_else(|| state.route(tab_id).map(XRoute::canonical_url))
                    .unwrap_or_else(|| "https://x.com/".to_string());
                PluginOutcome::none().with_cross_url(
                    Some(tab_id),
                    target_url,
                    CrossUrlMode::ForceExternal,
                )
            }
            XMessage::ImportCookiesFromBrowser(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let report = self
                    .cookie_store
                    .import_from_local_browsers(self.is_sandboxed, is_priv);
                if !is_priv && report.imported_count > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed);
                }
                self.client.reset_circuit_breaker();
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let tab = state.tab_or_default(tab_id, is_priv);
                PluginOutcome::from_task(self.spawn_route_load(tab_id, &route, is_priv, tab))
            }
            XMessage::PasteCookiesFromClipboard(tab_id) => {
                PluginOutcome::none().with_clipboard_read(ClipboardReadRequest::new(
                    ClipboardReadKind::Text,
                    move |data| XMessage::ClipboardCookiesRead(tab_id, data.text),
                ))
            }
            XMessage::ClipboardCookiesRead(tab_id, maybe_text) => {
                let Some(raw) = maybe_text.filter(|s| !s.trim().is_empty()) else {
                    return PluginOutcome::none();
                };
                let is_priv = state.is_tab_private(tab_id);
                let (cnt, _) = self.cookie_store.import_from_raw_str(&raw, is_priv);
                if !is_priv && cnt > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed);
                }
                self.client.reset_circuit_breaker();
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let tab = state.tab_or_default(tab_id, is_priv);
                PluginOutcome::from_task(self.spawn_route_load(tab_id, &route, is_priv, tab))
            }
            XMessage::StreamFocusSynced {
                tab_id,
                focused_idx,
                sub_focus,
                scroll_y,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.stream.focused_idx = focused_idx;
                    tab.stream.sub_focus = sub_focus;
                    tab.stream.scroll_y = scroll_y;
                }
                PluginOutcome::none()
            }
            XMessage::SetDefaultConversationMode(mode) => {
                self.settings.default_conversation_mode = mode;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetCardWidthMode(mode) => {
                self.settings.card_width_mode = mode;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ToggleBlurSensitive(val) => {
                self.settings.blur_sensitive_media = val;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ToggleEnforceRateLimits(val) => {
                self.settings.enforce_rate_limits = val;
                self.rate_limiter.set_enforce_rate_limits(val);
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SettingsImportBrowserCookies => {
                let report = self
                    .cookie_store
                    .import_from_local_browsers(self.is_sandboxed, false);
                if report.imported_count > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed);
                    self.client.reset_circuit_breaker();
                    PluginOutcome::none().with_settings_status(SettingsStatus::Success(format!(
                        "Imported {} .x.com session cookie(s)",
                        report.imported_count
                    )))
                } else {
                    PluginOutcome::none().with_settings_status(SettingsStatus::Error(
                        "No .x.com session cookies found in local browsers".to_string(),
                    ))
                }
            }
            XMessage::TogglePinThread(tab_id) => {
                if state.is_tab_private(tab_id) {
                    return PluginOutcome::none();
                }
                let Some((new_pin, thread_opt, existing_thumbs, existing_origs)) =
                    state.tab_mut(tab_id).map(|tab| {
                        tab.is_pinned = !tab.is_pinned;
                        (
                            tab.is_pinned,
                            tab.thread.clone(),
                            tab.media_thumbs.clone(),
                            tab.media_origs.clone(),
                        )
                    })
                else {
                    return PluginOutcome::none();
                };
                let Some(thread) = thread_opt else {
                    return PluginOutcome::none();
                };
                if let Some(ref store) = self.store {
                    let _ = store.set_thread_pinned(
                        thread.focal_status_id,
                        new_pin,
                        Some(&thread),
                        now_unix_secs(),
                    );
                }
                if new_pin {
                    let dl_task = self.spawn_pin_archive_media_downloads(
                        tab_id,
                        &thread,
                        &existing_thumbs,
                        &existing_origs,
                    );
                    return PluginOutcome::from_task(dl_task);
                }
                PluginOutcome::none()
            }
            XMessage::SetRetentionPolicy(policy) => {
                self.settings.retention_policy = policy;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ToggleAutoPinThreads(val) => {
                self.settings.auto_pin_threads = val;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::StepRollingMaxAgeDays(delta) => {
                let cur = i64::from(self.settings.rolling_max_age_days);
                self.settings.rolling_max_age_days =
                    (cur + i64::from(delta)).clamp(1, 3650) as u32;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ResetRollingMaxAgeDays => {
                self.settings.rolling_max_age_days = DEFAULT_ROLLING_MAX_AGE_DAYS;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::StepRollingMaxSizeMib(delta) => {
                let cur = i64::from(self.settings.rolling_max_size_mib);
                self.settings.rolling_max_size_mib =
                    (cur + i64::from(delta)).clamp(64, 65_536) as u32;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ResetRollingMaxSizeMib => {
                self.settings.rolling_max_size_mib = DEFAULT_ROLLING_MAX_SIZE_MIB;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SettingsPruneRollingCacheNow => {
                if let Some(ref store) = self.store {
                    match store.prune_rolling_cache(
                        now_unix_secs(),
                        self.settings.rolling_max_age_days,
                        self.settings.rolling_max_size_mib,
                    ) {
                        Ok(()) => PluginOutcome::none().with_settings_status(
                            SettingsStatus::Success(
                                "Pruned unpinned RollingCache entries within configured limits."
                                    .to_string(),
                            ),
                        ),
                        Err(e) => PluginOutcome::none().with_settings_status(SettingsStatus::Error(
                            format!("Failed to prune RollingCache: {e}"),
                        )),
                    }
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::SetFilterDraftKind(kind) => {
                self.filter_draft_kind = kind;
                self.filter_draft_error = None;
                PluginOutcome::none()
            }
            XMessage::SetFilterDraftAction(action) => {
                self.filter_draft_action = action;
                self.filter_draft_error = None;
                PluginOutcome::none()
            }
            XMessage::SetFilterDraftPattern(pat) => {
                self.filter_draft_pattern = pat;
                self.filter_draft_error = None;
                PluginOutcome::none()
            }
            XMessage::AddDraftFilterRule => {
                let candidate = XFilterRule::new(
                    self.filter_draft_kind,
                    self.filter_draft_pattern.clone(),
                    self.filter_draft_action,
                );
                match candidate.validate() {
                    Ok(()) => {
                        self.filter_draft_pattern.clear();
                        self.filter_draft_error = None;
                        self.settings.filter_rules.push(candidate);
                        let tids = state.tabs.live_ids();
                        for tid in tids {
                            if let Some(t) = state.tab_mut(tid) {
                                self.clamp_tab_focus_after_filter_change(t);
                            }
                        }
                        PluginOutcome::none()
                            .with_save_settings()
                            .with_settings_status(SettingsStatus::Success(
                                "Added local XFilterRule.".to_string(),
                            ))
                    }
                    Err(err) => {
                        self.filter_draft_error = Some(err.clone());
                        PluginOutcome::none().with_settings_status(SettingsStatus::Error(err))
                    }
                }
            }
            XMessage::AddFilterRule(rule) => match rule.validate() {
                Ok(()) => {
                    self.settings.filter_rules.push(rule);
                    self.filter_draft_error = None;
                    let tids = state.tabs.live_ids();
                    for tid in tids {
                        if let Some(t) = state.tab_mut(tid) {
                            self.clamp_tab_focus_after_filter_change(t);
                        }
                    }
                    PluginOutcome::none().with_save_settings()
                }
                Err(err) => {
                    self.filter_draft_error = Some(err.clone());
                    PluginOutcome::none().with_settings_status(SettingsStatus::Error(err))
                }
            },
            XMessage::ToggleFilterRuleEnabled { index, enabled } => {
                if let Some(rule) = self.settings.filter_rules.get_mut(index) {
                    rule.enabled = enabled;
                    let tids = state.tabs.live_ids();
                    for tid in tids {
                        if let Some(t) = state.tab_mut(tid) {
                            self.clamp_tab_focus_after_filter_change(t);
                        }
                    }
                    return PluginOutcome::none().with_save_settings();
                }
                PluginOutcome::none()
            }
            XMessage::RemoveFilterRule(index) => {
                if index < self.settings.filter_rules.len() {
                    self.settings.filter_rules.remove(index);
                    let tids = state.tabs.live_ids();
                    for tid in tids {
                        if let Some(t) = state.tab_mut(tid) {
                            self.clamp_tab_focus_after_filter_change(t);
                        }
                    }
                    return PluginOutcome::none().with_save_settings();
                }
                PluginOutcome::none()
            }
            XMessage::ClearFilterRules => {
                self.settings.filter_rules.clear();
                self.filter_draft_error = None;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ToggleHideReposts(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.hide_reposts = !tab.hide_reposts;
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleMediaOnly(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.media_only = !tab.media_only;
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleFilterStubExpanded { tab_id, status_id } => {
                if let Some(tab) = state.tab_mut(tab_id)
                    && !tab.expanded_filter_stubs.remove(&status_id)
                {
                    tab.expanded_filter_stubs.insert(status_id);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleAutoRefresh(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.auto_refresh = !tab.auto_refresh;
                PluginOutcome::none()
            }
            XMessage::AutoRefreshTick => {
                if self.client.tripped_recovery_kind().is_some() {
                    return PluginOutcome::none();
                }
                let mut tasks = Vec::new();
                let live_ids = state.tabs.live_ids();
                let mut polled_ids = HashSet::new();
                for tid in live_ids {
                    let Some((auto_on, is_loading, is_merged, descs)) = state.tab(tid).map(|t| {
                        (
                            t.auto_refresh,
                            t.loading,
                            t.is_merged_container,
                            t.container_descendants.clone(),
                        )
                    }) else {
                        continue;
                    };
                    if !auto_on || is_loading {
                        continue;
                    }
                    if is_merged {
                        for (child_id, child_route) in descs {
                            if !polled_ids.insert(child_id) {
                                continue;
                            }
                            let child_priv = state.is_tab_private(child_id);
                            if self.should_skip_background_poll_for_route(&child_route, child_priv)
                            {
                                continue;
                            }
                            if state.tab(child_id).is_some_and(|ct| ct.loading) {
                                continue;
                            }
                            let child_tab = state.tab_or_default(child_id, child_priv);
                            tasks.push(self.spawn_route_load_with_priority(
                                child_id,
                                &child_route,
                                RequestPriority::Background,
                                child_priv,
                                child_tab,
                            ));
                        }
                    } else if polled_ids.insert(tid)
                        && let Some(route) = state.route(tid).cloned()
                    {
                        let is_priv = state.is_tab_private(tid);
                        if self.should_skip_background_poll_for_route(&route, is_priv) {
                            continue;
                        }
                        let tab = state.tab_or_default(tid, is_priv);
                        tasks.push(self.spawn_route_load_with_priority(
                            tid,
                            &route,
                            RequestPriority::Background,
                            is_priv,
                            tab,
                        ));
                    }
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            XMessage::StepAutoRefreshIntervalSecs(delta) => {
                let cur = i64::from(self.settings.auto_refresh_interval_secs);
                self.settings.auto_refresh_interval_secs =
                    (cur + i64::from(delta)).clamp(15, 3600) as u32;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ResetAutoRefreshIntervalSecs => {
                self.settings.auto_refresh_interval_secs = DEFAULT_AUTO_REFRESH_INTERVAL_SECS;
                PluginOutcome::none().with_save_settings()
            }
            other => self
                .handle_composer_message(ctx.is_private, &mut state, other)
                .unwrap_or_else(PluginOutcome::none),
        }
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if self.media_store.is_none() {
            self.media_store = Some(state.media.shallow_static_clone());
        }
        match event {
            PluginEvent::ProfilePathsChanged(pctx) => {
                self.data_dir = Some(pctx.plugin_data_dir.clone());
                self.store = Some(XStore::new(&pctx.plugin_data_dir));
                self.is_sandboxed = pctx.is_sandboxed;
                self.cookie_store =
                    XCookieStore::load_from_path(pctx.plugin_data_dir.join("cookies.json"));
                self.ops_registry
                    .set_cache_path(Some(pctx.plugin_data_dir.join("graphql_ops_cache.json")));
                self.load_normal_draft_from_disk();
                self.rebuild_client();
                PluginOutcome::none()
            }
            PluginEvent::SessionTreeLoaded(tabs) => {
                let default_mode = self.settings.default_conversation_mode;
                let mut tasks = Vec::new();
                for (tid, route, _badge, is_priv) in tabs {
                    let tab = state.tab_or_default(tid, is_priv);
                    tab.display_mode = default_mode;
                    if tid == ctx.active_tab.unwrap_or(tid) {
                        tasks.push(self.spawn_route_load(tid, &route, is_priv, tab));
                    }
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => {
                let default_mode = self.settings.default_conversation_mode;
                let topo_unread = state
                    .topology
                    .tab_badge(tab_id)
                    .is_some_and(|b| b.primary_count > 0 || b.highlight_count > 0);
                let tab = state.tab_or_default(tab_id, is_private);
                let had_unread = !tab.unread_status_ids.is_empty()
                    || !tab.highlighted_status_ids.is_empty()
                    || topo_unread;
                for p in tab.collect_all_posts() {
                    tab.seen_status_ids.insert(p.status_id);
                }
                tab.unread_status_ids.clear();
                tab.highlighted_status_ids.clear();
                let mut out = PluginOutcome::none();
                if had_unread {
                    out = out.with_badge(tab_id, TabBadge::default());
                }
                if !tab.has_loaded_content() && !tab.loading {
                    tab.display_mode = default_mode;
                    let task = self.spawn_route_load(tab_id, &route, is_private, tab);
                    out = out.with_task(task);
                }
                out
            }
            PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            }
            | PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => {
                let default_mode = self.settings.default_conversation_mode;
                let tab = state.tab_or_default(tab_id, is_private);
                if !tab.has_loaded_content() && !tab.loading {
                    tab.display_mode = default_mode;
                    let task = self.spawn_route_load(tab_id, &route, is_private, tab);
                    return PluginOutcome::from_task(task);
                }
                PluginOutcome::none()
            }
            PluginEvent::AllPrivateClosed => {
                self.cookie_store.shared().clear_private_overlay();
                self.client.clear_guest_token();
                self.composer.private = XComposerLane::default();
                bough_runtime::purge_ephemeral_player_files();
                PluginOutcome::none()
            }
            PluginEvent::ContainerActivated {
                container_id,
                descendants,
                is_private,
            }
            | PluginEvent::ContainerChildrenChanged {
                container_id,
                descendants,
                is_private,
            } => {
                let default_mode = self.settings.default_conversation_mode;
                let mut tasks = Vec::new();
                for (child_id, child_route) in &descendants {
                    let child_priv = is_private || state.is_tab_private(*child_id);
                    let child_tab = state.tab_or_default(*child_id, child_priv);
                    if !child_tab.has_loaded_content() && !child_tab.loading {
                        child_tab.display_mode = default_mode;
                        tasks.push(self.spawn_route_load(
                            *child_id,
                            child_route,
                            child_priv,
                            child_tab,
                        ));
                    }
                }
                self.rebuild_merged_container_tab(container_id, &descendants, &mut state);
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            PluginEvent::HeaderAction(action_id) if action_id == X_COMPOSER_PANEL_KEY => {
                PluginOutcome::none().with_panel_action(PluginPanelAction::Toggle {
                    panel_key: X_COMPOSER_PANEL_KEY.to_string(),
                })
            }
            PluginEvent::FileDropped {
                active_tab, path, ..
            } => {
                let is_priv =
                    ctx.is_private || active_tab.is_some_and(|tid| state.is_tab_private(tid));
                self.attach_path_to_draft(is_priv, path);
                PluginOutcome::none().with_panel_action(PluginPanelAction::Open {
                    panel_key: X_COMPOSER_PANEL_KEY.to_string(),
                    pin_to_tab: None,
                })
            }
            PluginEvent::KeybindAction(action_id) => {
                if let Some(composer_out) = self.handle_composer_or_interaction_keybind(
                    action_id.as_str(),
                    ctx.active_tab,
                    ctx.is_private,
                    &mut state,
                ) {
                    return composer_out;
                }
                let Some(tab_id) = ctx.active_tab else {
                    return PluginOutcome::none();
                };
                match action_id.as_str() {
                    STREAM_ACTION_NEXT => {
                        let settings_snap = self.settings.clone();
                        let Some(tab) = state.tab_mut(tab_id) else {
                            return PluginOutcome::none();
                        };
                        let items = tab.projected_items_with_settings(&settings_snap);
                        if let Some(target) = tab.stream.navigate_next(items.len(), None)
                            && let Some(intent) = scroll_intent_from_target(tab_id, &items, target)
                        {
                            return PluginOutcome::none().with_scroll_intent(intent);
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_PREV => {
                        let settings_snap = self.settings.clone();
                        let Some(tab) = state.tab_mut(tab_id) else {
                            return PluginOutcome::none();
                        };
                        let items = tab.projected_items_with_settings(&settings_snap);
                        if let Some(target) = tab.stream.navigate_prev(items.len(), None)
                            && let Some(intent) = scroll_intent_from_target(tab_id, &items, target)
                        {
                            return PluginOutcome::none().with_scroll_intent(intent);
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_TOP => {
                        let settings_snap = self.settings.clone();
                        let Some(tab) = state.tab_mut(tab_id) else {
                            return PluginOutcome::none();
                        };
                        let items = tab.projected_items_with_settings(&settings_snap);
                        if tab.stream.focused_idx > 0
                            && let Some(cur_item) = items.get(tab.stream.focused_idx)
                        {
                            tab.jump_list.record_jump(StreamJumpEntry::new(
                                cur_item.stream_key(),
                                tab.stream.sub_focus,
                                tab.stream.scroll_y,
                            ));
                        }
                        if let Some(target) = tab.stream.navigate_top(items.len())
                            && let Some(intent) = scroll_intent_from_target(tab_id, &items, target)
                        {
                            return PluginOutcome::none().with_scroll_intent(intent);
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_BOTTOM => {
                        let settings_snap = self.settings.clone();
                        let Some(tab) = state.tab_mut(tab_id) else {
                            return PluginOutcome::none();
                        };
                        let items = tab.projected_items_with_settings(&settings_snap);
                        if tab.stream.focused_idx + 1 < items.len()
                            && let Some(cur_item) = items.get(tab.stream.focused_idx)
                        {
                            tab.jump_list.record_jump(StreamJumpEntry::new(
                                cur_item.stream_key(),
                                tab.stream.sub_focus,
                                tab.stream.scroll_y,
                            ));
                        }
                        if let Some(target) = tab.stream.navigate_bottom(items.len())
                            && let Some(intent) = scroll_intent_from_target(tab_id, &items, target)
                        {
                            return PluginOutcome::none().with_scroll_intent(intent);
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_ACTIVATE => {
                        if let Some(sid) =
                            state.tab(tab_id).and_then(|t| t.pending_repost_confirm)
                        {
                            return self.update(
                                ctx,
                                state,
                                XMessage::ConfirmRepost {
                                    tab_id,
                                    status_id: sid,
                                },
                            );
                        }
                        if let Some(sid) =
                            state.tab(tab_id).and_then(|t| t.pending_delete_confirm)
                        {
                            return self.update(
                                ctx,
                                state,
                                XMessage::ConfirmDeletePost {
                                    tab_id,
                                    status_id: sid,
                                },
                            );
                        }
                        let item_opt = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            items.get(t.stream.focused_idx).cloned()
                        });
                        match item_opt {
                            Some(XStreamItem::CollapsedFilterStub { post, .. }) => self.update(
                                ctx,
                                state,
                                XMessage::ToggleFilterStubExpanded {
                                    tab_id,
                                    status_id: post.status_id,
                                },
                            ),
                            Some(XStreamItem::ShowMoreReplies { cursor_item }) => self.update(
                                ctx,
                                state,
                                XMessage::ExpandReplyCursor {
                                    tab_id,
                                    cursor: cursor_item.cursor,
                                },
                            ),
                            Some(XStreamItem::LoadMoreTimeline { .. }) => {
                                self.update(ctx, state, XMessage::LoadNextTimelinePage(tab_id))
                            }
                            Some(XStreamItem::Trend { trend }) => self.update(
                                ctx,
                                state,
                                XMessage::ActivateTrend {
                                    tab_id,
                                    query: trend.query,
                                },
                            ),
                            Some(XStreamItem::Post { post, is_focal, .. }) if !is_focal => {
                                let route = XRoute::ConversationThread {
                                    status_id: post.status_id,
                                    author_hint: Some(post.author.handle.clone()),
                                };
                                let title = route.default_title();
                                PluginOutcome::none()
                                    .with_nav(Some(tab_id), NavAction::OpenNew { title, route })
                            }
                            _ => PluginOutcome::none(),
                        }
                    }
                    STREAM_ACTION_ZOOM_MEDIA => {
                        let target_opt = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            let XStreamItem::Post { post, .. } = items.get(t.stream.focused_idx)?
                            else {
                                return None;
                            };
                            let tile_idx = match t.stream.sub_focus {
                                Some(XSubKey::MediaTile(i))
                                    if usize::from(i) < post.media.len() =>
                                {
                                    i
                                }
                                _ => 0,
                            };
                            Some((post.status_id, tile_idx))
                        });
                        if let Some((status_id, tile_idx)) = target_opt {
                            return self.handle_media_zoom_toggle(
                                tab_id,
                                status_id,
                                tile_idx,
                                &mut state,
                            );
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_JUMP_BACK => {
                        let settings_snap = self.settings.clone();
                        let Some(tab) = state.tab_mut(tab_id) else {
                            return PluginOutcome::none();
                        };
                        let items = tab.projected_items_with_settings(&settings_snap);
                        let Some(cur_item) = items.get(tab.stream.focused_idx) else {
                            return PluginOutcome::none();
                        };
                        let cur_entry = StreamJumpEntry::new(
                            cur_item.stream_key(),
                            tab.stream.sub_focus,
                            tab.stream.scroll_y,
                        );
                        if let Some(prev_entry) = tab.jump_list.jump_backward(cur_entry)
                            && let Some(idx) = items
                                .iter()
                                .position(|it| it.stream_key() == prev_entry.item_key)
                        {
                            let _ = tab.stream.set_focus(idx, prev_entry.sub_key);
                            return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: prev_entry.item_key,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                                },
                            });
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_JUMP_FORWARD => {
                        let settings_snap = self.settings.clone();
                        let Some(tab) = state.tab_mut(tab_id) else {
                            return PluginOutcome::none();
                        };
                        let items = tab.projected_items_with_settings(&settings_snap);
                        if let Some(next_entry) = tab.jump_list.jump_forward()
                            && let Some(idx) = items
                                .iter()
                                .position(|it| it.stream_key() == next_entry.item_key)
                        {
                            let _ = tab.stream.set_focus(idx, next_entry.sub_key);
                            return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: next_entry.item_key,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                                },
                            });
                        }
                        PluginOutcome::none()
                    }
                    ACTION_MEDIA_TILE_1 | ACTION_MEDIA_TILE_2 | ACTION_MEDIA_TILE_3
                    | ACTION_MEDIA_TILE_4 => {
                        let tile_idx: u8 = match action_id.as_str() {
                            ACTION_MEDIA_TILE_1 => 0,
                            ACTION_MEDIA_TILE_2 => 1,
                            ACTION_MEDIA_TILE_3 => 2,
                            _ => 3,
                        };
                        let status_opt = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            match items.get(t.stream.focused_idx)? {
                                XStreamItem::Post { post, .. } => Some(post.status_id),
                                _ => None,
                            }
                        });
                        if let Some(sid) = status_opt {
                            return self.handle_media_tile_activation(
                                tab_id,
                                sid,
                                tile_idx,
                                &mut state,
                            );
                        }
                        PluginOutcome::none()
                    }
                    ACTION_MEDIA_TILE_PREV => {
                        self.cycle_focused_media_tile(tab_id, false, &mut state)
                    }
                    ACTION_MEDIA_TILE_NEXT => {
                        self.cycle_focused_media_tile(tab_id, true, &mut state)
                    }
                    ACTION_TOGGLE_INLINE_EXPAND => {
                        let item_opt = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            let it = items.get(t.stream.focused_idx)?.clone();
                            let tile_idx = match (&it, t.stream.sub_focus) {
                                (XStreamItem::Post { post, .. }, Some(XSubKey::MediaTile(i)))
                                    if usize::from(i) < post.media.len() =>
                                {
                                    i
                                }
                                _ => 0,
                            };
                            Some((it, tile_idx))
                        });
                        match item_opt {
                            Some((XStreamItem::CollapsedFilterStub { post, .. }, _)) => self
                                .update(
                                    ctx,
                                    state,
                                    XMessage::ToggleFilterStubExpanded {
                                        tab_id,
                                        status_id: post.status_id,
                                    },
                                ),
                            Some((XStreamItem::ShowMoreReplies { cursor_item }, _)) => self
                                .update(
                                    ctx,
                                    state,
                                    XMessage::ExpandReplyCursor {
                                        tab_id,
                                        cursor: cursor_item.cursor,
                                    },
                                ),
                            Some((XStreamItem::LoadMoreTimeline { .. }, _)) => {
                                self.update(ctx, state, XMessage::LoadNextTimelinePage(tab_id))
                            }
                            Some((XStreamItem::Post { post, .. }, tile_idx))
                                if !post.media.is_empty() =>
                            {
                                self.handle_media_tile_activation(
                                    tab_id,
                                    post.status_id,
                                    tile_idx,
                                    &mut state,
                                )
                            }
                            _ => PluginOutcome::none(),
                        }
                    }
                    ACTION_ACTIVATE_QUOTED => {
                        let quoted_target = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            let XStreamItem::Post { post, .. } = items.get(t.stream.focused_idx)?
                            else {
                                return None;
                            };
                            let qp = post.quoted_post.as_ref()?;
                            Some((post.status_id, qp.status_id, qp.author.handle.clone()))
                        });
                        if let Some((origin_sid, quoted_sid, q_handle)) = quoted_target {
                            return self.update(
                                ctx,
                                state,
                                XMessage::ActivateQuotedPost {
                                    tab_id,
                                    origin_status_id: origin_sid,
                                    quoted_status_id: quoted_sid,
                                    quoted_author_handle: q_handle,
                                },
                            );
                        }
                        PluginOutcome::none()
                    }
                    ACTION_TOGGLE_HIDE_REPOSTS => {
                        self.update(ctx, state, XMessage::ToggleHideReposts(tab_id))
                    }
                    ACTION_TOGGLE_MEDIA_ONLY => {
                        self.update(ctx, state, XMessage::ToggleMediaOnly(tab_id))
                    }
                    ACTION_TOGGLE_THREAD_MODE => {
                        self.update(ctx, state, XMessage::ToggleConversationMode(tab_id))
                    }
                    ACTION_TOGGLE_AUTO_REFRESH => {
                        self.update(ctx, state, XMessage::ToggleAutoRefresh(tab_id))
                    }
                    ACTION_PREV_SUBTAB => self.cycle_route_subtab(ctx, state, tab_id, false),
                    ACTION_NEXT_SUBTAB => self.cycle_route_subtab(ctx, state, tab_id, true),
                    ACTION_TOGGLE_LOCATION_PICKER => {
                        if matches!(state.route(tab_id), Some(XRoute::Trends { .. })) {
                            return self.update(
                                ctx,
                                state,
                                XMessage::ToggleTrendLocationPicker(tab_id),
                            );
                        }
                        PluginOutcome::none()
                    }
                    ACTION_REFRESH_STREAM => self.update(ctx, state, XMessage::RefreshTab(tab_id)),
                    ACTION_TOGGLE_PIN_THREAD => {
                        self.update(ctx, state, XMessage::TogglePinThread(tab_id))
                    }
                    _ => PluginOutcome::none(),
                }
            }
            PluginEvent::SearchQueryChanged { tab_id, .. }
            | PluginEvent::SearchClosed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                let matches = state
                    .tab(tab_id)
                    .map(|t| self.matching_indices_for_tab(t, &query))
                    .unwrap_or_default();
                let settings_snap = self.settings.clone();
                if let Some(tab) = state.tab_mut(tab_id)
                    && let Some(target) = tab.stream.step_search_match(&matches, forward)
                {
                    let items = tab.projected_items_with_settings(&settings_snap);
                    tab.search_cursor = matches
                        .iter()
                        .position(|&i| i == tab.stream.focused_idx)
                        .unwrap_or(0);
                    if let Some(intent) = scroll_intent_from_target(tab_id, &items, target) {
                        return PluginOutcome::none().with_scroll_intent(intent);
                    }
                }
                PluginOutcome::none()
            }
            _ => PluginOutcome::none(),
        }
    }

    fn on_input(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        match input {
            PluginInputEvent::CloseOverlay { is_input_focused } => {
                if is_input_focused {
                    return None;
                }
                let tab_id = ctx.active_tab?;
                let settings_snap = self.settings.clone();
                let tab = state.tab_mut(tab_id)?;
                if tab.pending_repost_confirm.take().is_some() {
                    return Some(PluginOutcome::none());
                }
                if tab.pending_delete_confirm.take().is_some() {
                    return Some(PluginOutcome::none());
                }
                if tab.location_picker_open {
                    tab.location_picker_open = false;
                    return Some(PluginOutcome::none());
                }
                let items = tab.projected_items_with_settings(&settings_snap);
                if let Some(XStreamItem::Post { post, .. }) = items.get(tab.stream.focused_idx) {
                    let count = post.media.len().min(4);
                    let any_exp = (0..count).any(|i| {
                        tab.stream
                            .media_expansion_mode(post.status_id, Some(&XSubKey::MediaTile(i as u8)))
                            .is_expanded()
                    });
                    if any_exp {
                        for i in 0..count {
                            tab.stream.set_media_expansion_mode(
                                clamp_stream_item_key(post.status_id),
                                Some(XSubKey::MediaTile(i as u8)),
                                bough_core::MediaExpansionMode::Thumbnail,
                            );
                        }
                        return Some(PluginOutcome::none());
                    }
                }
                None
            }
            PluginInputEvent::RawKeyPress {
                input: key_input,
                is_input_focused: _,
            } => {
                if !state.topology.is_panel_open(X_COMPOSER_PANEL_KEY) {
                    return None;
                }
                // Handle composer chords when the X composer panel is docked over a non-X tab or detached
                let active_is_x = ctx
                    .active_tab
                    .is_some_and(|tid| state.route(tid).is_some() || state.tab(tid).is_some_and(|t| t.is_merged_container));
                if active_is_x {
                    return None;
                }
                if key_input.has_ctrl_or_cmd()
                    && !key_input.alt
                    && !key_input.shift
                    && matches!(
                        key_input.code,
                        bough_core::DomainKeyCode::Enter | bough_core::DomainKeyCode::KeyS
                    )
                {
                    return self.handle_composer_or_interaction_keybind(
                        ACTION_SUBMIT_COMPOSER,
                        ctx.active_tab,
                        ctx.is_private,
                        &mut state,
                    );
                }
                if key_input.alt && !key_input.ctrl && !key_input.shift {
                    let act = match key_input.code {
                        bough_core::DomainKeyCode::KeyM => Some(ACTION_TOGGLE_LONG_FORM),
                        bough_core::DomainKeyCode::KeyV => Some(ACTION_PASTE_COMPOSER_CLIPBOARD),
                        bough_core::DomainKeyCode::KeyA => Some(ACTION_ATTACH_COMPOSER_FILE),
                        _ => None,
                    };
                    if let Some(action_id) = act {
                        return self.handle_composer_or_interaction_keybind(
                            action_id,
                            ctx.active_tab,
                            ctx.is_private,
                            &mut state,
                        );
                    }
                }
                None
            }
            PluginInputEvent::MouseNav { .. } => None,
        }
    }

    fn search_status(
        &self,
        tab_id: TabId,
        query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        let Some(tab) = snap.tab(tab_id) else {
            return SearchStatus::default();
        };
        let matches = self.matching_indices_for_tab(tab, query);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx: (!matches.is_empty())
                .then(|| tab.search_cursor.min(matches.len() - 1)),
        }
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let Some(tab) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let source_items = if let Some(ref thread) = tab.thread {
            thread.project_stream_items(ConversationDisplayMode::FlatChronological)
        } else if let Some(ref tl) = tab.timeline {
            tl.project_stream_items()
        } else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in source_items {
            if let XStreamItem::Post { post, .. } = item {
                if tab.hide_reposts && post.reposted_by.is_some() {
                    continue;
                }
                if tab.media_only && post.media.is_empty() {
                    continue;
                }
                if matches!(
                    evaluate_filter_rules(&self.settings.filter_rules, &post),
                    Some((XFilterAction::Hide, _))
                ) {
                    continue;
                }
                let thumb = post
                    .media
                    .first()
                    .and_then(|m| tab.media_thumbs.get(&m.media_id).cloned());
                out.push(FeedItem {
                    id: format!("x:{}", post.status_id),
                    plugin_id: X_PLUGIN_ID.to_string(),
                    plugin_badge: "𝕏".to_string(),
                    source_tab_id: tab_id,
                    source_label: format!("@{}", post.author.handle),
                    author: Some(format!("{} (@{})", post.author.name, post.author.handle)),
                    title: None,
                    body_summary: post.text.clone(),
                    timestamp_unix: post.created_at_unix,
                    timestamp_display: post.created_at_display.clone(),
                    thumbnail_path: thumb,
                    is_unread: tab.unread_status_ids.contains(&post.status_id),
                    is_highlighted: tab.highlighted_status_ids.contains(&post.status_id),
                    target_url: format!(
                        "https://x.com/{}/status/{}",
                        post.author.handle, post.status_id
                    ),
                });
            }
        }
        out
    }

    fn on_tab_closed(&mut self, tab_id: TabId, is_private: bool) {
        if is_private {
            self.purge_private_tab_ephemeral_media(tab_id);
        }
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        vec![
            PluginSettingsSection {
                id: "reading".to_string(),
                label: "Reading & Streams".to_string(),
            },
            PluginSettingsSection {
                id: "session".to_string(),
                label: "Session & Auth".to_string(),
            },
            PluginSettingsSection {
                id: "storage".to_string(),
                label: "Storage & Archiving".to_string(),
            },
            PluginSettingsSection {
                id: "filters".to_string(),
                label: "Filters".to_string(),
            },
        ]
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        match section_id {
            "filters" => {
                let placeholder = match self.filter_draft_kind {
                    XFilterKind::Keyword => "e.g. giveaway",
                    XFilterKind::Regex => "e.g. (?i)episode\\s+\\d+\\s+spoiler",
                    XFilterKind::Hashtag => "e.g. #ad",
                    XFilterKind::Handle => "e.g. @noisy_bot",
                };
                let mut add_controls = vec![
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Rule Match Kind".to_string()),
                        description: Some(
                            "Match case-insensitive keywords, Rust regular expressions, #hashtags, or @handles locally."
                                .to_string(),
                        ),
                        options: [
                            XFilterKind::Keyword,
                            XFilterKind::Regex,
                            XFilterKind::Hashtag,
                            XFilterKind::Handle,
                        ]
                        .into_iter()
                        .map(|k| {
                            SettingsChoiceOption::new(
                                format!("kind_{k:?}").to_ascii_lowercase(),
                                k.label(),
                                self.filter_draft_kind == k,
                                XMessage::SetFilterDraftKind(k),
                            )
                        })
                        .collect(),
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Match Action".to_string()),
                        description: Some(
                            "Hide matching XCards completely or collapse them into a 1-line stub expandable via click or Enter."
                                .to_string(),
                        ),
                        options: [XFilterAction::Hide, XFilterAction::CollapseStub]
                            .into_iter()
                            .map(|a| {
                                SettingsChoiceOption::new(
                                    format!("action_{a:?}").to_ascii_lowercase(),
                                    a.label(),
                                    self.filter_draft_action == a,
                                    XMessage::SetFilterDraftAction(a),
                                )
                            })
                            .collect(),
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::TextInput {
                        label: "Pattern".to_string(),
                        description: None,
                        value: self.filter_draft_pattern.clone(),
                        placeholder: placeholder.to_string(),
                        is_password: false,
                        input_width: None,
                        on_input: std::sync::Arc::new(XMessage::SetFilterDraftPattern),
                        on_submit: Some(XMessage::AddDraftFilterRule),
                        trailing_button: Some(SettingsButtonSpec::primary(
                            "Add Rule",
                            XMessage::AddDraftFilterRule,
                        )),
                        reset: None,
                    },
                ];
                if let Some(ref err_txt) = self.filter_draft_error {
                    add_controls.push(SettingsControlSpec::InfoCallout {
                        id: None,
                        text: err_txt.clone(),
                        tone: SettingsTone::Danger,
                        trailing_button: None,
                    });
                }
                add_controls.push(SettingsControlSpec::toggle(
                    "Blur Sensitive Media Thumbnails",
                    Some(
                        "Blur thumbnails flagged possibly_sensitive until clicked."
                            .to_string(),
                    ),
                    self.settings.blur_sensitive_media,
                    XMessage::ToggleBlurSensitive,
                ));

                let mut list_controls: Vec<SettingsControlSpec<Self::Message>> = Vec::new();
                if self.settings.filter_rules.is_empty() {
                    list_controls.push(SettingsControlSpec::InfoCallout {
                        id: None,
                        text: "No local XFilterRules configured yet.".to_string(),
                        tone: SettingsTone::Muted,
                        trailing_button: None,
                    });
                } else {
                    for (idx, rule) in self.settings.filter_rules.iter().enumerate() {
                        let row_lbl = format!(
                            "{} · {}",
                            rule.summary_label(),
                            rule.action.label()
                        );
                        list_controls.push(SettingsControlSpec::toggle(
                            row_lbl.clone(),
                            None,
                            rule.enabled,
                            move |en| XMessage::ToggleFilterRuleEnabled { index: idx, enabled: en },
                        ));
                        list_controls.push(SettingsControlSpec::ButtonRow {
                            label: None,
                            description: None,
                            buttons: vec![SettingsButtonSpec::danger(
                                format!("Remove #{}", idx + 1),
                                XMessage::RemoveFilterRule(idx),
                            )],
                        });
                    }
                    list_controls.push(SettingsControlSpec::ButtonRow {
                        label: Some("Bulk Actions".to_string()),
                        description: None,
                        buttons: vec![SettingsButtonSpec::secondary(
                            "Clear All Filter Rules",
                            XMessage::ClearFilterRules,
                        )],
                    });
                }

                SettingsSectionSpec::new(vec![
                    SettingsCardSpec::new("Add Local XFilterRule", add_controls),
                    SettingsCardSpec::new(
                        format!(
                            "Configured XFilterRules ({})",
                            self.settings.filter_rules.len()
                        ),
                        list_controls,
                    ),
                ])
            }
            "storage" => {
                let stats = self
                    .store
                    .as_ref()
                    .and_then(|s| s.stats().ok())
                    .unwrap_or_default();
                let summary_text = format!(
                    "PinnedArchive: {} thread(s), {} post(s) · RollingCache: {} thread(s), {} post(s) ({:.1} MiB media). Private tabs never touch SQLite or disk.",
                    stats.pinned_threads,
                    stats.pinned_posts,
                    stats.rolling_threads,
                    stats.rolling_posts,
                    (stats.rolling_media_bytes as f64) / (1024.0 * 1024.0),
                );
                let card = SettingsCardSpec::new(
                    "Two-Tier Persistence & Media Retention",
                    vec![
                        SettingsControlSpec::InfoCallout {
                            id: None,
                            text: summary_text,
                            tone: SettingsTone::Info,
                            trailing_button: None,
                        },
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Retention Policy".to_string()),
                            description: Some(
                                "Choose bounded RollingCache + PinnedArchive, permanent ArchiveEverything (preserving remotely deleted posts), or RAM-first PinnedOnly."
                                    .to_string(),
                            ),
                            options: vec![
                                SettingsChoiceOption::new(
                                    "rolling_with_pinned",
                                    "Rolling + Pinned",
                                    self.settings.retention_policy
                                        == RetentionPolicy::RollingWithPinned,
                                    XMessage::SetRetentionPolicy(
                                        RetentionPolicy::RollingWithPinned,
                                    ),
                                ),
                                SettingsChoiceOption::new(
                                    "archive_everything",
                                    "Archive Everything",
                                    self.settings.retention_policy
                                        == RetentionPolicy::ArchiveEverything,
                                    XMessage::SetRetentionPolicy(
                                        RetentionPolicy::ArchiveEverything,
                                    ),
                                ),
                                SettingsChoiceOption::new(
                                    "pinned_only",
                                    "Pinned Only",
                                    self.settings.retention_policy == RetentionPolicy::PinnedOnly,
                                    XMessage::SetRetentionPolicy(RetentionPolicy::PinnedOnly),
                                ),
                            ],
                            trailing_badges: Vec::new(),
                            reset: None,
                        },
                        SettingsControlSpec::toggle(
                            "Auto-Pin Opened Conversation Threads",
                            Some(
                                "Automatically promote every opened normal-tab ConversationThread into eviction-exempt PinnedArchive."
                                    .to_string(),
                            ),
                            self.settings.auto_pin_threads,
                            XMessage::ToggleAutoPinThreads,
                        ),
                        SettingsControlSpec::simple_stepper(
                            "Rolling Cache Max Age",
                            Some(
                                "Evict unpinned RollingCache rows and thumbnails older than this window."
                                    .to_string(),
                            ),
                            format!("{} days", self.settings.rolling_max_age_days),
                            Some(XMessage::StepRollingMaxAgeDays(-5)),
                            Some(XMessage::StepRollingMaxAgeDays(5)),
                            (self.settings.rolling_max_age_days != DEFAULT_ROLLING_MAX_AGE_DAYS)
                                .then_some(XMessage::ResetRollingMaxAgeDays),
                        ),
                        SettingsControlSpec::simple_stepper(
                            "Rolling Cache Disk Budget",
                            Some(
                                "Maximum disk budget for unpinned RollingCache items before oldest-first pruning."
                                    .to_string(),
                            ),
                            format!("{} MiB", self.settings.rolling_max_size_mib),
                            Some(XMessage::StepRollingMaxSizeMib(-256)),
                            Some(XMessage::StepRollingMaxSizeMib(256)),
                            (self.settings.rolling_max_size_mib != DEFAULT_ROLLING_MAX_SIZE_MIB)
                                .then_some(XMessage::ResetRollingMaxSizeMib),
                        ),
                        SettingsControlSpec::ButtonRow {
                            label: Some("Maintenance".to_string()),
                            description: Some(
                                "Immediately prune expired or over-budget unpinned RollingCache items."
                                    .to_string(),
                            ),
                            buttons: vec![SettingsButtonSpec::secondary(
                                "Prune Rolling Cache Now",
                                XMessage::SettingsPruneRollingCacheNow,
                            )],
                        },
                    ],
                );
                SettingsSectionSpec::new(vec![card])
            }
            "session" => {
                let has_auth = self.cookie_store.has_authenticated_session(false);
                let twid = self
                    .cookie_store
                    .logged_in_twid(false)
                    .map(|id| format!(" (user #{id})"))
                    .unwrap_or_default();
                let status_text = if has_auth {
                    format!("Active .x.com session loaded{twid}.")
                } else {
                    "No active .x.com session imported; public threads use Guest Syndication + SSR preview.".to_string()
                };
                let card = SettingsCardSpec::new(
                    "Personal X Browser Session",
                    vec![
                        SettingsControlSpec::InfoCallout {
                            id: None,
                            text: status_text,
                            tone: if has_auth {
                                SettingsTone::Success
                            } else {
                                SettingsTone::Info
                            },
                            trailing_button: None,
                        },
                        SettingsControlSpec::ButtonRow {
                            label: Some("Import Browser Cookies".to_string()),
                            description: Some(
                                "Import auth_token, ct0, twid, and kdt from Firefox/Gecko or Linux Chromium."
                                    .to_string(),
                            ),
                            buttons: vec![SettingsButtonSpec::primary(
                                "Import from Browser",
                                XMessage::SettingsImportBrowserCookies,
                            )],
                        },
                        SettingsControlSpec::toggle(
                            "Enforce Endpoint Rate Limits",
                            Some(
                                "Honor server x-rate-limit-remaining windows and Retry-After backoffs."
                                    .to_string(),
                            ),
                            self.settings.enforce_rate_limits,
                            XMessage::ToggleEnforceRateLimits,
                        ),
                    ],
                );
                SettingsSectionSpec::new(vec![card])
            }
            _ => {
                let card = SettingsCardSpec::new(
                    "Conversation & Card Display",
                    vec![
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Default Conversation Layout".to_string()),
                            description: Some(
                                "Choose indented Threaded Tree or Flat Chronological order for opened ConversationThreads."
                                    .to_string(),
                            ),
                            options: vec![
                                SettingsChoiceOption::new(
                                    "threaded",
                                    "Threaded Tree",
                                    self.settings.default_conversation_mode
                                        == ConversationDisplayMode::ThreadedTree,
                                    XMessage::SetDefaultConversationMode(
                                        ConversationDisplayMode::ThreadedTree,
                                    ),
                                ),
                                SettingsChoiceOption::new(
                                    "flat",
                                    "Flat Chronological",
                                    self.settings.default_conversation_mode
                                        == ConversationDisplayMode::FlatChronological,
                                    XMessage::SetDefaultConversationMode(
                                        ConversationDisplayMode::FlatChronological,
                                    ),
                                ),
                            ],
                            trailing_badges: Vec::new(),
                            reset: None,
                        },
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Card Width Mode".to_string()),
                            description: None,
                            options: vec![
                                SettingsChoiceOption::new(
                                    "tight",
                                    "Tight",
                                    self.settings.card_width_mode == CardWidthMode::Tight,
                                    XMessage::SetCardWidthMode(CardWidthMode::Tight),
                                ),
                                SettingsChoiceOption::new(
                                    "fixed",
                                    "Fixed",
                                    self.settings.card_width_mode == CardWidthMode::Fixed,
                                    XMessage::SetCardWidthMode(CardWidthMode::Fixed),
                                ),
                                SettingsChoiceOption::new(
                                    "expand",
                                    "Expand",
                                    self.settings.card_width_mode == CardWidthMode::Expand,
                                    XMessage::SetCardWidthMode(CardWidthMode::Expand),
                                ),
                            ],
                            trailing_badges: Vec::new(),
                            reset: None,
                        },
                        SettingsControlSpec::toggle(
                            "Blur Sensitive Media Thumbnails",
                            Some(
                                "Blur thumbnails marked possibly_sensitive until explicitly clicked."
                                    .to_string(),
                            ),
                            self.settings.blur_sensitive_media,
                            XMessage::ToggleBlurSensitive,
                        ),
                        SettingsControlSpec::text_input(
                            "Default Trend Location",
                            Some(
                                format!(
                                    "City, country, or numeric WOEID used when opening Trends (currently WOEID {}). Never mutates server-side X settings.",
                                    self.settings.default_trend_woeid
                                ),
                            ),
                            self.settings.default_trend_location_label.clone(),
                            "Worldwide",
                            XMessage::SetDefaultTrendLocationInput,
                        ),
                        SettingsControlSpec::simple_stepper(
                            "Background Auto-Refresh Interval",
                            Some(
                                "Polling interval for tabs with opt-in 🔄 Auto enabled (uses RequestPriority::Background and skips polls when remaining <= 5)."
                                    .to_string(),
                            ),
                            format!("{}s", self.settings.auto_refresh_interval_secs),
                            Some(XMessage::StepAutoRefreshIntervalSecs(-15)),
                            Some(XMessage::StepAutoRefreshIntervalSecs(15)),
                            (self.settings.auto_refresh_interval_secs
                                != DEFAULT_AUTO_REFRESH_INTERVAL_SECS)
                                .then_some(XMessage::ResetAutoRefreshIntervalSecs),
                        ),
                    ],
                );
                SettingsSectionSpec::new(vec![card])
            }
        }
    }

    fn subscriptions(
        &self,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> PluginSubscriptions<Self::Message> {
        let any_auto = snap.tabs.iter_live().any(|(_, t)| t.auto_refresh);
        if !any_auto {
            return PluginSubscriptions::none();
        }
        let secs = u64::from(self.settings.auto_refresh_interval_secs.max(15));
        PluginSubscriptions::new().with_timer(PluginTimerSpec::new(
            "x_auto_refresh",
            Duration::from_secs(secs),
            || XMessage::AutoRefreshTick,
        ))
    }

    fn supports_custom_container(&self) -> bool {
        true
    }

    fn cookie_store(&self) -> Option<SharedCookieStore> {
        Some(self.cookie_store.shared())
    }

    fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
        x_cookie_domain_specs()
    }

    fn on_cookies_updated(&mut self) {
        self.cookie_store.normalize_in_place();
        self.client.reset_circuit_breaker();
    }

    fn on_shell_settings_changed(&mut self, settings: &bough_core::ShellSettings) {
        self.cookie_store
            .shared()
            .sync_shell_privacy_policy(settings);
        self.merged_newest_first = settings.unified_feed_newest_first;
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        X_CLI_SUBCOMMAND_SPECS
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        execute_x_cli_with_endpoints_and_woeid(
            ctx,
            &self.endpoints,
            self.settings.default_trend_woeid,
            subcommand,
            args,
        )
    }
}

const fn is_private_flag(is_priv: bool) -> bool {
    is_priv
}
