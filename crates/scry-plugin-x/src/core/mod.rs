mod agent_bridge;
pub mod card_spec;
pub mod composer;
mod containers;
mod keybinds;
mod media_tasks;
pub mod nested_replies;
pub mod page_spec;
mod media;
mod plugin_impl;
mod session;
mod settings_spec;
pub mod view_models;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use scry_core::{
    ArchiveToggleEffect, AuthRecoveryAction, AuthRecoveryState, CardWidthMode, CookieDomainSpec,
    CustomColors, FeedItem, FullMediaButtonState, MediaKey, NavAction, PluginCliSubcommand,
    PluginKeybindSpec, PluginTabStore, ScreenshotCaptureScope, ScreenshotFilenameContext,
    SharedStreamAction, StreamJumpEntry, TabBadge, TabId, ThreadArchiveState, VirtualStream,
    clamp_stream_item_key,
};
#[cfg(test)]
use scry_core::{STREAM_ACTION_NEXT, STREAM_ACTION_PREV};
use scry_plugin_sdk::{
    ArchiveSettingsAction, ArchiveSettingsDrafts, AuthRecoveryRequest, ClipboardReadData,
    CrossUrlMode, EndpointRateLimitConfig, EndpointRateLimiter, ExternalMediaPlayer,
    FileDialogRequest, LightboxOriginalFetcher, MediaBytesFetcher, MediaLightboxItem,
    MediaLightboxRequest, PluginContext, PluginCore, PluginEvent, PluginHeaderAction,
    PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginPanelAction, PluginRouteMeta,
    PluginSettingsSection, PluginSnapshot, PluginStateRef, PluginSubscriptions, PluginTask,
    PluginTimerSpec, PluginUpdateContext, PreparedStreamScreenshot, RequestPriority,
    SavedMediaExportRequest, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, SearchStatus,
    SettingsSectionSpec, SettingsStatus, SharedCookieStore, StreamScrollerKind,
    open_ephemeral_media_player_with, open_local_folder,
    stream_scroll_target_to_intent,
};

use crate::cli::X_CLI_SUBCOMMAND_SPECS;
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
use crate::model::filter::{
    XFilterAction, XFilterKind, XFilterRule, evaluate_filter_rules, format_x_filter_rules_text,
    parse_x_filter_rules_text, precompile_filter_rules,
};
use crate::model::post::{
    ConversationDisplayMode, ConversationThreadData, MAX_X_NESTED_DEPTH, XMediaAttachment,
    XMediaKind, XNestedPath, XPost, XStreamItem, XSubKey,
};
use crate::model::route::{ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute};
use crate::model::settings::{
    DEFAULT_AUTO_REFRESH_INTERVAL_SECS, DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS,
    MAX_AUTO_REFRESH_STALE_PAGES_MINS, XArchiveNamingConfig, XExternalPlaybackMode, XSettings,
};
use crate::model::store::{
    XStore, XStoreStats, fetch_verified_image_bytes, fetch_verified_mp4_bytes, now_unix_secs,
};
use crate::model::timeline::{
    TimelineData, TimelinePage, TrendLocation, TrendsFetchOutcome, UserProfileFetchOutcome,
    XUserProfile, fallback_common_trend_locations, resolve_trend_location,
};

pub use self::composer::{
    ACTION_BOOKMARK_FOCUSED, ACTION_LIKE_FOCUSED, ACTION_QUOTE_FOCUSED, ACTION_REPOST_FOCUSED,
    ACTION_RESET_COMPOSER_TO_NEW_POST, ACTION_TOGGLE_LONG_FORM, ACTION_TOGGLE_PIN_POST,
    X_COMPOSER_PANEL_KEY, XComposerLane, XComposerState, composer_keybind_specs,
};

pub const X_PLUGIN_ID: &str = "x";

pub const ACTION_ACTIVATE_QUOTED: &str = "activate_quoted_post";
pub const ACTION_OPEN_FOCUSED_AUTHOR: &str = "open_focused_author";
pub const ACTION_OPEN_FOCUSED_AUTHOR_BACKGROUND: &str = "open_focused_author_background";
pub const ACTION_FOCUS_X_SEARCH: &str = "focus_x_search";
pub const ACTION_VIEW_POST_QUOTES: &str = "view_post_quotes";
pub const X_LIVE_SEARCH_INPUT_ID: &str = "x_live_search_input";
pub const X_LIVE_SEARCH_INPUT_ROLE: &str = "x_live_search";

pub fn normalize_x_handle(handle: &str) -> Option<&str> {
    let clean = handle.trim().trim_start_matches('@');
    (!clean.is_empty() && clean != "unknown").then_some(clean)
}

/// Builds a profile-scoped X search query (`from:<handle> <draft>`), preserving the user's
/// query verbatim if it already contains a `from:` operator token (case-insensitive).
pub fn build_profile_search_query(handle: &str, raw_draft: &str) -> String {
    let trimmed = raw_draft.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let already_has_from = trimmed.split_whitespace().any(|tok| {
        let bare = tok.trim_start_matches(['(', '-', '!']);
        bare.len() > 5 && bare.as_bytes()[..5].eq_ignore_ascii_case(b"from:")
    });
    if already_has_from {
        return trimmed.to_string();
    }
    match normalize_x_handle(handle) {
        Some(clean) => format!("from:{clean} {trimmed}"),
        None => trimmed.to_string(),
    }
}

/// Shared compact read-only thumbnail dimensions `(width, height)` for embedded `QuotePost` media strips.
pub const fn quoted_media_tile_dims(count: usize) -> (f32, f32) {
    let w = match count {
        1 => 180.0,
        2 => 136.0,
        _ => 100.0,
    };
    (w, 110.0)
}

pub fn matches_handle_filter_rule(rule: &XFilterRule, clean_handle: &str) -> bool {
    rule.enabled
        && rule.kind == XFilterKind::Handle
        && rule
            .pattern
            .trim()
            .trim_start_matches('@')
            .eq_ignore_ascii_case(clean_handle)
}

pub fn is_author_handle_filtered(rules: &[XFilterRule], handle: &str) -> bool {
    let Some(clean) = normalize_x_handle(handle) else {
        return false;
    };
    rules.iter().any(|r| matches_handle_filter_rule(r, clean))
}

pub fn author_hint_id(status_id: u64) -> String {
    format!("x:author:{status_id}")
}

pub fn reposter_hint_id(status_id: u64) -> String {
    format!("x:reposter:{status_id}")
}

pub fn quoted_author_hint_id(origin_status_id: u64) -> String {
    format!("x:qauthor:{origin_status_id}")
}

pub fn nested_author_hint_id(path: &[u64]) -> String {
    let path_key = path
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("_");
    format!("x:nauthor:{path_key}")
}
pub const ACTION_TOGGLE_HIDE_REPOSTS: &str = "toggle_hide_reposts";
pub const ACTION_TOGGLE_THREAD_MODE: &str = "toggle_thread_mode";
pub const ACTION_PREV_SUBTAB: &str = "prev_subtab";
pub const ACTION_NEXT_SUBTAB: &str = "next_subtab";
pub const ACTION_TOGGLE_LOCATION_PICKER: &str = "toggle_location_picker";
pub const ACTION_LOAD_MORE_FOCAL: &str = "load_more_focal";
pub const ACTION_LOAD_MORE_SELECTED: &str = "load_more_selected";
pub const ACTION_TOGGLE_HIDE_BEFORE_OP: &str = "toggle_hide_before_op";

pub use session::{XScreenshotJob, XStreamProjection, XTabSession};

#[derive(Debug, Clone)]
pub struct XCacheHydrated {
    pub tab_id: TabId,
    pub route: XRoute,
    pub priority: RequestPriority,
    pub force_remote: bool,
    pub thread: Option<Box<crate::model::store::CachedThreadRecord>>,
    pub feed: Option<Box<crate::model::store::CachedFeedRecord>>,
}

#[derive(Debug, Clone)]
pub struct XDiskMediaPruned {
    pub tab_id: TabId,
    pub route: Option<XRoute>,
    pub evicted_thumbs: Vec<(String, PathBuf)>,
    pub evicted_origs: Vec<(String, PathBuf)>,
}

#[derive(Debug, Clone)]
pub enum XMessage {
    Noop,
    RefreshTab(TabId),
    CacheHydrated(Box<XCacheHydrated>),
    DiskMediaPruned(Box<XDiskMediaPruned>),
    ToggleConversationMode(TabId),
    ToggleListingViewMode(TabId),
    SyncViewport {
        tab_id: TabId,
        scroll_y: f32,
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
    },
    OpenConversationThread {
        tab_id: TabId,
        status_id: u64,
        author_hint: Option<String>,
        background: bool,
    },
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
    SubmitTrendLocationFilter(TabId),
    SelectTrendLocation {
        tab_id: TabId,
        woeid: u32,
    },
    SwitchExploreCategory {
        tab_id: TabId,
        category: Option<ExploreCategory>,
    },
    SetDefaultTrendLocationInput(String),
    CommitDefaultTrendLocationInput,
    ResetDefaultTrendLocation,
    ActivateTrend {
        tab_id: TabId,
        query: String,
    },
    SetLiveSearchDraft {
        tab_id: TabId,
        query: String,
    },
    SubmitLiveSearch(TabId),
    ToggleFilterAuthor {
        tab_id: TabId,
        handle: String,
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
    OpenOutboundUrlBackground {
        tab_id: TabId,
        url: String,
    },
    ActivateMention {
        tab_id: TabId,
        handle: String,
    },
    ActivateMentionBackground {
        tab_id: TabId,
        handle: String,
    },
    ActivateHashtag {
        tab_id: TabId,
        tag: String,
    },
    ActivateHashtagBackground {
        tab_id: TabId,
        tag: String,
    },
    OpenAuthRecoveryBrowser(TabId),
    ImportCookiesFromBrowser(TabId),
    AuthRecovery {
        tab_id: Option<TabId>,
        is_private: bool,
        action: AuthRecoveryAction,
    },
    StreamFocusSynced {
        tab_id: TabId,
        focused_idx: usize,
        sub_focus: Option<XSubKey>,
        scroll_y: f32,
    },
    SetDefaultConversationMode(ConversationDisplayMode),
    SetDefaultListingViewMode(scry_core::ListingViewMode),
    CardLayoutSettings(scry_plugin_sdk::CardLayoutSettingsAction),
    SetCardWidthMode(CardWidthMode),
    SetMaxCardWidthInput(String),
    CommitMaxCardWidthInput,
    StepMaxCardWidth(i32),
    SetMaxCardWidth(u32),
    ToggleBlurSensitive(bool),
    ToggleShowCommunityNotes(bool),
    ViewPostQuotes {
        tab_id: TabId,
        status_id: u64,
    },
    ToggleEnforceRateLimits(bool),
    SettingsImportBrowserCookies,
    TogglePinThread(TabId),
    ArchiveThreadFullMedia(TabId),
    TogglePinPost {
        tab_id: TabId,
        status_id: u64,
    },
    ArchiveSettings(ArchiveSettingsAction),
    SettingsPruneRollingCacheNow,
    StoreStatsLoaded {
        stats_gen: u64,
        stats: XStoreStats,
    },
    RollingCachePruned {
        stats_gen: u64,
        result: Result<XStoreStats, String>,
    },
    ConversationPersisted {
        tab_id: TabId,
        status_id: u64,
        merged_thread: Box<ConversationThreadData>,
        cached_thumbs: HashMap<String, MediaKey>,
        cached_origs: HashMap<String, MediaKey>,
        pinned_post_ids: HashSet<u64>,
        is_archived: bool,
        is_full_media_archived: bool,
        stats_gen: u64,
        stats: XStoreStats,
    },
    PinnedThreadMarkedDeleted {
        tab_id: TabId,
        status_id: u64,
        preserved: Box<Option<crate::model::store::CachedThreadRecord>>,
        stats_gen: u64,
        stats: XStoreStats,
    },
    TimelinePersisted {
        tab_id: TabId,
        expected_route: XRoute,
        append_cursor: bool,
        hydrated_page: Box<TimelinePage>,
        cached_thumbs: HashMap<String, MediaKey>,
        cached_origs: HashMap<String, MediaKey>,
        pinned_post_ids: HashSet<u64>,
        stats_gen: u64,
        stats: XStoreStats,
    },
    FullMediaItemFailed {
        tab_id: TabId,
    },
    SetPinnedArchiveDirDraft(String),
    SavePinnedArchiveDir,
    BrowsePinnedArchiveDir,
    PinnedArchiveDirPicked(Option<PathBuf>),
    OpenPinnedArchiveFolder,
    ResetPinnedArchiveDir,
    SetRollingCacheDirDraft(String),
    SaveRollingCacheDir,
    BrowseRollingCacheDir,
    RollingCacheDirPicked(Option<PathBuf>),
    OpenRollingCacheFolder,
    ResetRollingCacheDir,
    SetThreadFolderTemplateDraft(String),
    SetMediaFilenameTemplateDraft(String),
    SaveArchiveNamingTemplates,
    ResetArchiveNamingTemplates,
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
    SetFilterRulesText(String),
    ToggleHideReposts(TabId),
    ToggleMediaOnly(TabId),
    ToggleFilterStubExpanded {
        tab_id: TabId,
        status_id: u64,
    },
    ToggleAutoRefresh(TabId),
    AutoRefreshTick,
    StepAutoRefreshIntervalSecs(i32),
    SetAutoRefreshIntervalSecsInput(String),
    CommitAutoRefreshIntervalSecsInput,
    ResetAutoRefreshIntervalSecs,
    StepAutoRefreshStalePagesMins(i32),
    SetAutoRefreshStalePagesMinsInput(String),
    CommitAutoRefreshStalePagesMinsInput,
    ResetAutoRefreshStalePagesMins,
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
    ToggleNestedTarget {
        tab_id: TabId,
        parent_path: XNestedPath,
        target_status_id: u64,
    },
    ExpandAllRepliesInline {
        tab_id: TabId,
        parent_path: XNestedPath,
    },
    UnnestPath {
        tab_id: TabId,
        path: XNestedPath,
    },
    InlineThreadFetched {
        tab_id: TabId,
        trigger_path: Option<XNestedPath>,
        focal_status_id: u64,
        auto_expand_replies: bool,
        result: Result<Box<ConversationFetchOutcome>, XClientError>,
    },
    ActivateNestedMediaTile {
        tab_id: TabId,
        path: XNestedPath,
        tile_idx: u8,
    },
    ToggleNestedMediaZoom {
        tab_id: TabId,
        path: XNestedPath,
        tile_idx: u8,
    },
    RevealNestedSensitiveTile {
        tab_id: TabId,
        path: XNestedPath,
        tile_idx: u8,
    },
    OpenPostInPlayer {
        tab_id: TabId,
        status_id: u64,
    },
    ExternalPlayerMediaReady {
        tab_id: TabId,
        status_id: u64,
        media_id: String,
        is_private: bool,
        disk_path: Option<PathBuf>,
        bytes: Option<Vec<u8>>,
        extension: String,
        fallback_url: String,
    },
    OpenPostInBrowser {
        tab_id: TabId,
        status_id: u64,
    },
    SetExternalPlaybackMode(XExternalPlaybackMode),
    TogglePreferStatusUrlForPlayer(bool),
    OpenMediaPlaybackSettings,
    ToggleHidePostsBeforeOp(bool),
    LoadMoreFocal(TabId),
    LoadMoreForPost {
        tab_id: TabId,
        status_id: u64,
        parent_path: Option<XNestedPath>,
    },
    TogglePostSelection {
        tab_id: TabId,
        status_id: u64,
    },
    ClearPostSelection(TabId),
    ToggleSelectedOnly(TabId),
    SavePostMedia {
        tab_id: TabId,
        status_id: u64,
        attachment_idx: usize,
        save_as: bool,
    },
}

pub struct XCore {
    pub settings: XSettings,
    pub global_archive: scry_core::ArchiveSettings,
    pub global_card_layout: scry_core::CardLayoutSettings,
    last_content_size: Option<(f32, f32)>,
    pub endpoints: XEndpoints,
    pub cookie_store: XCookieStore,
    pub ops_registry: GraphQlOpsRegistry,
    pub rate_limiter: EndpointRateLimiter,
    pub client: XClient,
    pub store_coord: scry_plugin_sdk::StoreCoordinator<Option<XStore>>,
    pub cached_store_stats: XStoreStats,
    pub media_store: Option<scry_plugin_sdk::MediaStore>,
    pub data_dir: Option<PathBuf>,
    pub default_rolling_cache_dir: Option<PathBuf>,
    pub saved_media_dir: PathBuf,
    pub default_saved_media_dir: Option<PathBuf>,
    pub is_sandboxed: bool,
    pub external_player_command: String,
    pub yt_dlp_command: String,
    pub last_external_media_played: Option<String>,
    pub composer: XComposerState,
    pub filter_draft_kind: XFilterKind,
    pub filter_draft_action: XFilterAction,
    pub filter_draft_pattern: String,
    pub filter_draft_error: Option<String>,
    pub filter_rules_text_draft: String,
    pub filter_rules_text_error: Option<String>,
    pub archive_drafts: ArchiveSettingsDrafts,
    pub auto_refresh_interval_secs_draft: String,
    pub auto_refresh_stale_pages_mins_draft: String,
    pub max_card_width_draft: String,
    pub default_trend_location_draft: String,
    pub pinned_archive_dir_draft: String,
    pub rolling_cache_dir_draft: String,
    pub archive_naming_draft: XArchiveNamingConfig,
    pub opened_folders: Vec<PathBuf>,
    pub merged_newest_first: bool,
    pub pending_open_tab_focus: HashMap<TabId, u64>,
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

fn feed_cache_key_for_route(route: &XRoute) -> Option<String> {
    match route {
        XRoute::HomeTimeline { .. }
        | XRoute::Search { .. }
        | XRoute::Bookmarks
        | XRoute::List { .. }
        | XRoute::UserProfile { .. }
        | XRoute::Trends {
            explore_tab: Some(_),
            ..
        } => Some(route.canonical_url()),
        XRoute::ConversationThread { .. }
        | XRoute::Trends {
            explore_tab: None, ..
        } => None,
    }
}

impl XCore {
    pub fn new() -> Self {
        let settings = XSettings::default();
        let endpoints = XEndpoints::default();
        let cookie_store = XCookieStore::in_memory();
        let ops_registry = GraphQlOpsRegistry::default();
        let mut media_concurrency_overrides = HashMap::new();
        media_concurrency_overrides.insert("twimg".to_string(), 16);
        let rate_limiter = EndpointRateLimiter::new(EndpointRateLimitConfig {
            enforce_rate_limits: settings.enforce_rate_limits,
            media_concurrency_overrides,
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
            global_archive: scry_core::ArchiveSettings::default(),
            global_card_layout: scry_core::CardLayoutSettings::default(),
            last_content_size: None,
            endpoints,
            cookie_store,
            ops_registry,
            rate_limiter,
            client,
            store_coord: scry_plugin_sdk::StoreCoordinator::new(None),
            cached_store_stats: XStoreStats::default(),
            media_store: None,
            data_dir: None,
            default_rolling_cache_dir: None,
            saved_media_dir: PathBuf::new(),
            default_saved_media_dir: None,
            is_sandboxed: false,
            external_player_command: scry_core::DEFAULT_EXTERNAL_PLAYER_COMMAND.to_string(),
            yt_dlp_command: scry_core::DEFAULT_YT_DLP_COMMAND.to_string(),
            last_external_media_played: None,
            composer: XComposerState::default(),
            filter_draft_kind: XFilterKind::Keyword,
            filter_draft_action: XFilterAction::Hide,
            filter_draft_pattern: String::new(),
            filter_draft_error: None,
            filter_rules_text_draft: String::new(),
            filter_rules_text_error: None,
            archive_drafts: ArchiveSettingsDrafts::from_settings(
                scry_core::ArchiveSettings::default(),
            ),
            auto_refresh_interval_secs_draft: DEFAULT_AUTO_REFRESH_INTERVAL_SECS.to_string(),
            auto_refresh_stale_pages_mins_draft: DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS.to_string(),
            max_card_width_draft: scry_core::DEFAULT_CARD_MAX_WIDTH.to_string(),
            default_trend_location_draft: "Worldwide".to_string(),
            pinned_archive_dir_draft: String::new(),
            rolling_cache_dir_draft: String::new(),
            archive_naming_draft: XArchiveNamingConfig::default(),
            opened_folders: Vec::new(),
            merged_newest_first: true,
            pending_open_tab_focus: HashMap::new(),
        }
    }

    pub fn store(&self) -> Option<&XStore> {
        self.store_coord.as_ref()
    }

    pub(crate) fn spawn_timeline_persist_task(
        &mut self,
        tab_id: TabId,
        cur_route: XRoute,
        profile: Option<crate::XUserProfile>,
        page: crate::TimelinePage,
        is_append: bool,
        avatar_media_id: Option<String>,
    ) -> Option<PluginTask<XMessage>> {
        let eff_archive = self.effective_archive_settings();
        let now = now_unix_secs();
        let feed_key = feed_cache_key_for_route(&cur_route);
        self.store_coord.spawn_with_stats_if_some(
            move |store| {
                let hydrated = if let Some(fk) = feed_key {
                    store
                        .ingest_feed_view(
                            &fk,
                            profile.as_ref(),
                            &page,
                            is_append,
                            eff_archive.retention_policy,
                            now,
                        )
                        .unwrap_or(page)
                } else {
                    let _ = store.ingest_posts(
                        &page.posts,
                        eff_archive.retention_policy,
                        false,
                        now,
                    );
                    page
                };
                if eff_archive.retention_policy.persists_rolling() {
                    let _ = store.prune_rolling_cache_throttled(
                        now,
                        eff_archive.rolling_max_age_days,
                        eff_archive.rolling_max_size_mib,
                    );
                }
                let (ct, co, pins) = store
                    .collect_media_and_pins_for_posts(&hydrated.posts, avatar_media_id.as_deref())
                    .unwrap_or_default();
                let stats = store.stats().unwrap_or_default();
                (hydrated, ct, co, pins, stats)
            },
            move |stats_gen, res| {
                let (hydrated_page, ct, co, pins, stats) = res.unwrap_or_default();
                XMessage::TimelinePersisted {
                    tab_id,
                    expected_route: cur_route,
                    append_cursor: is_append,
                    hydrated_page: Box::new(hydrated_page),
                    cached_thumbs: ct,
                    cached_origs: co,
                    pinned_post_ids: pins,
                    stats_gen,
                    stats,
                }
            },
        )
    }

    pub fn default_pinned_archive_dir(&self) -> PathBuf {
        self.data_dir.clone().unwrap_or_default()
    }

    pub fn default_rolling_cache_dir(&self) -> PathBuf {
        self.default_rolling_cache_dir
            .clone()
            .or_else(|| self.data_dir.as_ref().map(|d| d.join("rolling_cache")))
            .unwrap_or_else(|| PathBuf::from("rolling_cache"))
    }

    pub fn effective_pinned_archive_dir(&self) -> PathBuf {
        match &self.data_dir {
            Some(d) => self.settings.effective_pinned_archive_dir(d),
            None => self.settings.pinned_archive_dir.clone().unwrap_or_default(),
        }
    }

    pub fn effective_rolling_cache_dir(&self) -> PathBuf {
        self.settings
            .effective_rolling_cache_dir_with_default(&self.default_rolling_cache_dir())
    }

    pub fn effective_saved_media_dir(&self) -> PathBuf {
        if !self.saved_media_dir.as_os_str().is_empty() {
            self.saved_media_dir.clone()
        } else if let Some(ref default_dir) = self.default_saved_media_dir
            && !default_dir.as_os_str().is_empty()
        {
            default_dir.clone()
        } else if let Some(ref d) = self.data_dir {
            d.join("saved_media")
        } else {
            PathBuf::from("saved_media")
        }
    }

    /// Resolves the target directory for `Open in File Manager` (`STREAM_ACTION_OPEN_FILE_EXPLORER`)
    /// without creating any empty permanent folders:
    /// 1. Permanently archived `ConversationThread` → thread archive dir (or `pinned_archive_dir`),
    /// 2. `ConversationThread` present in `RollingCache` → `rolling_cache_dir`,
    /// 3. Else → `saved_media_dir` (or `pinned_archive_dir`).
    pub fn resolve_file_explorer_target_dir(
        &self,
        route: Option<&XRoute>,
        tab_is_archived: bool,
    ) -> PathBuf {
        if let Some(XRoute::ConversationThread { status_id, .. }) = route {
            let store_pinned = self
                .store()
                .is_some_and(|s| s.is_thread_pinned(*status_id).unwrap_or(false));
            if tab_is_archived || store_pinned {
                if let Some(store) = self.store()
                    && let Some(dir) = store.pinned_thread_archive_dir(*status_id)
                {
                    return dir;
                }
                return self.effective_pinned_archive_dir();
            }
            if let Some(store) = self.store()
                && store.has_rolling_thread(*status_id)
            {
                return store.rolling_cache_dir().to_path_buf();
            }
        }
        if !self.saved_media_dir.as_os_str().is_empty() {
            self.saved_media_dir.clone()
        } else {
            self.effective_pinned_archive_dir()
        }
    }

    fn focused_post_media_target(
        &self,
        state: &PluginStateRef<'_, XRoute, XTabSession>,
        tab_id: TabId,
    ) -> Option<(u64, usize)> {
        let tab = state.tab(tab_id)?;
        match tab.stream.sub_focus {
            Some(XSubKey::NestedPost { path, media_tile }) => {
                let post = tab.find_post(path.leaf_id())?;
                if post.media.is_empty() {
                    return None;
                }
                let media_len = post.media.len().min(scry_core::MAX_CARD_MEDIA_GRID_TILES);
                let ti = tab.active_tile_for_nested_path(path, media_tile, media_len);
                Some((post.status_id, usize::from(ti)))
            }
            Some(XSubKey::QuotedPost(quoted_sid)) => {
                let items = self.projected_items_for_tab(tab);
                let qp = if quoted_sid != 0 {
                    tab.find_post(quoted_sid)
                } else {
                    match items.get(tab.stream.focused_idx)? {
                        XStreamItem::Post { post, .. } => post.quoted_post.as_deref(),
                        _ => None,
                    }
                }?;
                (!qp.media.is_empty()).then_some((qp.status_id, 0))
            }
            _ => {
                let items = self.projected_items_for_tab(tab);
                let XStreamItem::Post { post, .. } = items.get(tab.stream.focused_idx)? else {
                    return None;
                };
                if post.media.is_empty() {
                    return None;
                }
                let media_len = post.media.len().min(scry_core::MAX_CARD_MEDIA_GRID_TILES);
                let ti = tab.active_tile_for_root_post(post.status_id, media_len);
                Some((post.status_id, usize::from(ti)))
            }
        }
    }

    pub fn effective_archive_settings(&self) -> scry_core::ArchiveSettings {
        self.settings.effective_archive_settings(self.global_archive)
    }

    pub(crate) fn sync_storage_and_stepper_drafts(&mut self) {
        let eff_arch = self.effective_archive_settings();
        self.archive_drafts.sync_from(eff_arch);
        self.auto_refresh_interval_secs_draft = self.settings.auto_refresh_interval_secs.to_string();
        self.auto_refresh_stale_pages_mins_draft =
            self.settings.auto_refresh_stale_pages_mins.to_string();
        self.max_card_width_draft = self.settings.max_card_width.to_string();
        self.default_trend_location_draft = self.settings.default_trend_location_label.clone();
        self.pinned_archive_dir_draft = self
            .effective_pinned_archive_dir()
            .to_string_lossy()
            .into_owned();
        self.rolling_cache_dir_draft = self
            .effective_rolling_cache_dir()
            .to_string_lossy()
            .into_owned();
        self.archive_naming_draft = self.settings.archive_naming.clone();
    }

    fn open_folder_sandbox_safe(&mut self, dir: PathBuf) -> PluginOutcome<XRoute, XMessage> {
        if self.data_dir.is_some() && !dir.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(&dir);
        }
        self.opened_folders.push(dir.clone());
        if !self.is_sandboxed {
            if open_local_folder(&dir) {
                PluginOutcome::none().with_settings_status(SettingsStatus::Success(format!(
                    "Opened folder {}",
                    dir.display()
                )))
            } else {
                PluginOutcome::none().with_settings_status(SettingsStatus::Error(format!(
                    "Failed to open folder {}",
                    dir.display()
                )))
            }
        } else {
            PluginOutcome::none().with_settings_status(SettingsStatus::Success(format!(
                "Opened folder {}",
                dir.display()
            )))
        }
    }

    pub(crate) fn sync_filter_rules_text(&mut self) {
        self.filter_rules_text_draft = format_x_filter_rules_text(&self.settings.filter_rules);
        self.filter_rules_text_error = None;
    }

    pub(crate) fn rebuild_store(&mut self) {
        let default_rolling = self.default_rolling_cache_dir();
        let next = self
            .data_dir
            .as_ref()
            .map(|d| XStore::from_settings_with_rolling_dir(d, &default_rolling, &self.settings));
        self.store_coord.replace_store(next);
    }

    pub(crate) fn spawn_store_stats_refresh(&mut self) -> PluginTask<XMessage> {
        self.store_coord.spawn_stats_if_some(
            |store| store.stats().unwrap_or_default(),
            |stats_gen, stats| XMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    pub(crate) fn spawn_store_write_and_stats<F>(&mut self, f: F) -> PluginTask<XMessage>
    where
        F: FnOnce(&XStore) + Send + 'static,
    {
        self.store_coord.spawn_stats_if_some(
            move |store| {
                f(&store);
                store.stats().unwrap_or_default()
            },
            |stats_gen, stats| XMessage::StoreStatsLoaded { stats_gen, stats },
        )
    }

    pub fn projected_items_for_tab(&self, tab: &XTabSession) -> Arc<[XStreamItem]> {
        tab.projection(&self.settings).items
    }

    pub(crate) fn related_tab_ids(
        &self,
        tab_id: TabId,
        state: &PluginStateRef<'_, XRoute, XTabSession>,
    ) -> Vec<TabId> {
        state
            .tabs
            .live_ids()
            .into_iter()
            .filter(|&tid| tid != tab_id)
            .collect()
    }

    pub fn with_endpoints(mut self, endpoints: XEndpoints) -> Self {
        self.endpoints = endpoints.clone();
        self.rebuild_client();
        self
    }

    fn rebuild_client(&mut self) {
        let prev_proxy = self.client.proxy_policy();
        self.client = XClient::new(
            self.endpoints.clone(),
            self.cookie_store.clone(),
            self.ops_registry.clone(),
            self.rate_limiter.clone(),
        );
        self.client.set_sandboxed(self.is_sandboxed);
        let _ = self.client.set_proxy_policy(&prev_proxy);
    }

    fn spawn_route_load(
        &self,
        tab_id: TabId,
        route: &XRoute,
        is_private: bool,
        tab: &mut XTabSession,
    ) -> PluginTask<XMessage> {
        self.spawn_route_load_with_priority(
            tab_id,
            route,
            RequestPriority::Interactive,
            is_private,
            false,
            tab,
        )
    }

    fn spawn_route_load_force_remote(
        &self,
        tab_id: TabId,
        route: &XRoute,
        is_private: bool,
        tab: &mut XTabSession,
    ) -> PluginTask<XMessage> {
        self.spawn_route_load_with_priority(
            tab_id,
            route,
            RequestPriority::Interactive,
            is_private,
            true,
            tab,
        )
    }

    fn spawn_route_load_with_priority(
        &self,
        tab_id: TabId,
        route: &XRoute,
        priority: RequestPriority,
        is_private: bool,
        force_remote: bool,
        tab: &mut XTabSession,
    ) -> PluginTask<XMessage> {
        // Offline-first hydration from isolated SQLite WAL store (`x_store.db`) off the UI thread.
        if !is_private && let Some(store) = self.store() {
            let need_thread =
                matches!(route, XRoute::ConversationThread { .. }) && tab.thread.is_none();
            let feed_key = if !need_thread && tab.timeline().is_none() {
                feed_cache_key_for_route(route)
            } else {
                None
            };
            if need_thread || feed_key.is_some() {
                tab.loading = true;
                tab.pending_background_poll = matches!(priority, RequestPriority::Background);
                let store = store.clone();
                let cache_route = route.clone();
                return PluginTask::future(async move {
                    let r_for_blocking = cache_route.clone();
                    let (thread, feed) = tokio::task::spawn_blocking(move || {
                        if let XRoute::ConversationThread { status_id, .. } = &r_for_blocking {
                            (
                                store.load_thread(*status_id).ok().flatten().map(Box::new),
                                None,
                            )
                        } else if let Some(fk) = feed_key {
                            (
                                None,
                                store.load_feed_view(&fk).ok().flatten().map(Box::new),
                            )
                        } else {
                            (None, None)
                        }
                    })
                    .await
                    .unwrap_or((None, None));
                    XMessage::CacheHydrated(Box::new(XCacheHydrated {
                        tab_id,
                        route: cache_route,
                        priority,
                        force_remote,
                        thread,
                        feed,
                    }))
                });
            }
        }

        self.spawn_remote_route_load(tab_id, route, priority, is_private, tab)
    }

    pub(super) fn apply_cache_hydrated_and_continue(
        &self,
        payload: XCacheHydrated,
        tab: &mut XTabSession,
    ) -> PluginTask<XMessage> {
        let XCacheHydrated {
            tab_id,
            route,
            priority,
            force_remote,
            thread,
            feed,
        } = payload;
        let already_loaded = (matches!(route, XRoute::ConversationThread { .. })
            && tab.thread.is_some())
            || (feed_cache_key_for_route(&route).is_some() && tab.timeline().is_some());
        if already_loaded && !force_remote {
            return PluginTask::none();
        }
        let mut hydrated_cached_at: Option<i64> = None;
        if let Some(cached) = thread {
            if tab.thread.is_none() {
                hydrated_cached_at = cached.is_full_thread.then_some(cached.cached_at_unix);
                if cached.is_full_thread {
                    tab.last_refreshed_unix = Some(cached.cached_at_unix);
                }
                tab.archive_state.is_archived = cached.pinned;
                tab.archive_state.is_full_media_archived = cached.full_media_archived;
                if cached.pinned {
                    for p in cached
                        .thread
                        .ancestors
                        .iter()
                        .chain(cached.thread.focal_post.iter())
                        .chain(cached.thread.replies.iter().map(|(r, _)| r))
                    {
                        tab.pinned_post_ids.insert(p.status_id);
                    }
                }
                tab.media_thumbs.extend(cached.media_thumbs);
                tab.media_origs.extend(cached.media_origs);
                tab.set_thread(Some(cached.thread));
                nested_replies::sync_threaded_auto_nested_replies(
                    tab,
                    self.settings.hide_posts_before_op,
                );
                let items = tab.projected_items_with_settings(&self.settings);
                if !tab.focal_focused_once && !items.is_empty() {
                    tab.focal_focused_once = true;
                    let focal_idx = tab
                        .thread()
                        .and_then(|t| t.focal_index_in(&items))
                        .unwrap_or(0);
                    let _ = tab.stream.set_focus(focal_idx, None);
                }
            }
        } else if let Some(cached_feed) = feed
            && tab.timeline().is_none()
        {
            hydrated_cached_at = Some(cached_feed.cached_at_unix);
            tab.last_refreshed_unix = Some(cached_feed.cached_at_unix);
            if let Some(prof) = cached_feed.profile {
                tab.user_profile = Some(prof);
            }
            tab.media_thumbs.extend(cached_feed.media_thumbs);
            tab.media_origs.extend(cached_feed.media_origs);
            tab.pinned_post_ids.extend(cached_feed.pinned_post_ids);
            tab.set_timeline(Some(TimelineData::from_page(cached_feed.page)));
        }

        let cached_thumb_task = if hydrated_cached_at.is_some() {
            self.spawn_missing_thumb_downloads_for_tab(tab_id, tab, false)
        } else {
            PluginTask::none()
        };

        if !force_remote
            && let Some(cached_at_unix) = hydrated_cached_at
            && !scry_plugin_sdk::is_cache_stale(
                cached_at_unix,
                self.settings.auto_refresh_stale_pages_mins,
                chrono::Utc::now().timestamp(),
            )
        {
            tab.loading = false;
            tab.pending_background_poll = false;
            return cached_thumb_task;
        }

        let remote_task = self.spawn_remote_route_load(tab_id, &route, priority, false, tab);
        PluginTask::batch(vec![cached_thumb_task, remote_task])
    }

    fn spawn_remote_route_load(
        &self,
        tab_id: TabId,
        route: &XRoute,
        priority: RequestPriority,
        is_private: bool,
        tab: &mut XTabSession,
    ) -> PluginTask<XMessage> {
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
                tab.live_search_draft = None;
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

    pub fn matching_indices_for_tab(&self, tab: &XTabSession, query: &str) -> Vec<usize> {
        let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(query);
        if matcher.is_empty() {
            return Vec::new();
        }
        self.projected_items_for_tab(tab)
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match item {
                XStreamItem::Post { post, .. } => {
                    let hit = matcher.is_match(&post.text)
                        || matcher.is_match(&post.author.handle)
                        || matcher.is_match(&post.author.name)
                        || post.quoted_post.as_ref().is_some_and(|qp| {
                            matcher.is_match(&qp.text)
                                || matcher.is_match(&qp.author.handle)
                                || matcher.is_match(&qp.author.name)
                        });
                    hit.then_some(idx)
                }
                XStreamItem::CollapsedFilterStub {
                    post,
                    matched_rule_label,
                    ..
                } => {
                    let hit = matcher.is_match(&post.author.handle)
                        || matcher.is_match(matched_rule_label);
                    hit.then_some(idx)
                }
                XStreamItem::Trend { trend } => {
                    let hit = matcher.is_match(&trend.name)
                        || matcher.is_match(&trend.query)
                        || trend
                            .domain_context
                            .as_deref()
                            .is_some_and(|c| matcher.is_match(c));
                    hit.then_some(idx)
                }
                XStreamItem::ShowMoreReplies { .. } | XStreamItem::LoadMoreTimeline { .. } => None,
            })
            .collect()
    }


    pub fn is_author_filtered(&self, handle: &str) -> bool {
        is_author_handle_filtered(&self.settings.filter_rules, handle)
    }

    fn canonical_post_url(&self, post: &XPost) -> String {
        if !post.author.handle.is_empty() && post.author.handle != "unknown" {
            self.endpoints
                .user_status_url(&post.author.handle, post.status_id)
        } else {
            self.endpoints.status_url(post.status_id)
        }
    }

    fn initiate_post_or_media_playback(
        &mut self,
        tab_id: TabId,
        post: XPost,
        tile_idx: Option<usize>,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_private = state.is_tab_private(tab_id);
        let player = self.build_media_player();
        let chosen_att = tile_idx
            .and_then(|i| post.media.get(i))
            .or_else(|| {
                post.media
                    .iter()
                    .find(|m| matches!(m.kind, XMediaKind::Video | XMediaKind::Gif))
            })
            .or_else(|| post.media.first())
            .cloned();

        // 1. If already archived on disk (or cached in PrivateTab RAM), open local media immediately.
        if let Some(ref att) = chosen_att
            && let Some(orig_key) = state
                .tabs
                .get(tab_id)
                .and_then(|t| t.media_origs.get(&att.media_id))
                .cloned()
        {
            if let Some(disk_path) = orig_key.as_disk_path().filter(|p| p.is_file()) {
                let target = disk_path.to_string_lossy().into_owned();
                self.last_external_media_played = Some(target.clone());
                let _ = player.play(&target, self.is_sandboxed);
                return PluginOutcome::none();
            }
            if is_private && let Some(bytes) = state.media.get_private_bytes(&orig_key) {
                let ext = match att.kind {
                    XMediaKind::Video | XMediaKind::Gif => Some("mp4"),
                    XMediaKind::Image => Some("jpg"),
                };
                if let Ok(staged) =
                    open_ephemeral_media_player_with(&player, &bytes, ext, self.is_sandboxed)
                {
                    self.last_external_media_played =
                        Some(staged.to_string_lossy().into_owned());
                    return PluginOutcome::none();
                }
            }
        }

        let canonical_url = self.canonical_post_url(&post);
        let direct_media_or_post_url = if let Some(att) = tile_idx.and_then(|i| post.media.get(i)) {
            if att.kind == XMediaKind::Image {
                att.full_urls
                    .first()
                    .cloned()
                    .unwrap_or_else(|| canonical_url.clone())
            } else {
                att.video_mp4_url
                    .clone()
                    .or_else(|| {
                        (!self.settings.prefer_status_url_for_player)
                            .then(|| att.full_urls.first().cloned())
                            .flatten()
                    })
                    .unwrap_or_else(|| canonical_url.clone())
            }
        } else if self.settings.prefer_status_url_for_player {
            canonical_url.clone()
        } else if let Some(ref att) = chosen_att {
            att.video_mp4_url
                .clone()
                .or_else(|| att.full_urls.first().cloned())
                .unwrap_or_else(|| canonical_url.clone())
        } else {
            canonical_url.clone()
        };

        // 2. Direct link mode: immediately open URL in the native media player.
        if self.settings.external_playback_mode == XExternalPlaybackMode::OpenLinkInPlayer {
            self.last_external_media_played = Some(direct_media_or_post_url.clone());
            let _ = player.play_url(&direct_media_or_post_url, self.is_sandboxed);
            return PluginOutcome::none();
        }

        // 3. Download & Archive (yt-dlp + HTTP fallback), then open local archived file in native media player.
        let (post_pinned, persist) = match state.tab_mut(tab_id) {
            Some(tab) => {
                if !tab.downloading_player_posts.insert(post.status_id) {
                    return PluginOutcome::none();
                }
                let pinned = tab.is_archived() || tab.pinned_post_ids.contains(&post.status_id);
                let persist = !is_private
                    && (pinned
                        || self
                            .effective_archive_settings()
                            .retention_policy
                            .persists_unpinned());
                (pinned, persist)
            }
            None => return PluginOutcome::none(),
        };

        let yt_dlp_cmd = self.yt_dlp_command.clone();
        let netscape_cookies = self.cookie_store.netscape_cookies_txt(is_private);
        let ua = Some(self.cookie_store.user_agent(is_private));
        let data_dir = self.data_dir.clone();
        let sandboxed = self.is_sandboxed;
        let client = self.client.clone();
        let store_opt = self.store().cloned();
        let retention = self.effective_archive_settings().retention_policy;
        let media_id = chosen_att
            .as_ref()
            .map(|a| a.media_id.clone())
            .unwrap_or_else(|| format!("ytdlp_{}", post.status_id));
        let fallback_url = direct_media_or_post_url;
        let post_status_id = post.status_id;

        PluginOutcome::from_task(PluginTask::future(async move {
            let post_url_for_ytdlp = canonical_url.clone();
            let proxy_policy_for_ytdlp = client.proxy_policy();
            let ytdlp_res = tokio::task::spawn_blocking(move || {
                scry_plugin_sdk::download_with_yt_dlp_blocking_with_proxy(
                    &yt_dlp_cmd,
                    &post_url_for_ytdlp,
                    tile_idx,
                    netscape_cookies.as_deref(),
                    ua.as_deref(),
                    data_dir.as_deref(),
                    is_private,
                    sandboxed,
                    &proxy_policy_for_ytdlp,
                )
            })
            .await
            .ok()
            .flatten();

            let resolved: Option<(Vec<u8>, String, String)> = if let Some(dl) = ytdlp_res {
                Some((dl.bytes, dl.filename_suffix, dl.extension))
            } else if let Some(ref att) = chosen_att {
                if let Some(ref mp4_url) = att.video_mp4_url
                    && let Some((bytes, suffix)) =
                        fetch_verified_mp4_bytes(&client, mp4_url, RequestPriority::Interactive)
                            .await
                {
                    Some((bytes, suffix, "mp4".to_string()))
                } else if !att.full_urls.is_empty()
                    && let Some((bytes, ext)) = fetch_verified_image_bytes(
                        &client,
                        &att.full_urls,
                        RequestPriority::Interactive,
                    )
                    .await
                {
                    Some((bytes, format!("orig.{ext}"), ext.to_string()))
                } else {
                    None
                }
            } else {
                None
            };

            if let Some((bytes, suffix, ext)) = resolved {
                if persist
                    && let Some(store) = store_opt
                {
                    let now = now_unix_secs();
                    let post_for_io = post.clone();
                    let media_id_for_io = media_id.clone();
                    let suffix_for_io = suffix.clone();
                    let bytes_for_io = bytes.clone();
                    let persisted = tokio::task::spawn_blocking(move || {
                        let _ = store.ingest_posts(
                            std::slice::from_ref(&post_for_io),
                            retention,
                            post_pinned,
                            now,
                        );
                        store.write_orig_bytes(
                            post_status_id,
                            &media_id_for_io,
                            &suffix_for_io,
                            &bytes_for_io,
                            post_pinned,
                            now,
                        )
                    })
                    .await;
                    if let Ok(Ok(disk_path)) = persisted {
                        return XMessage::ExternalPlayerMediaReady {
                            tab_id,
                            status_id: post_status_id,
                            media_id,
                            is_private,
                            disk_path: Some(disk_path),
                            bytes: None,
                            extension: ext,
                            fallback_url,
                        };
                    }
                }
                return XMessage::ExternalPlayerMediaReady {
                    tab_id,
                    status_id: post_status_id,
                    media_id,
                    is_private,
                    disk_path: None,
                    bytes: Some(bytes),
                    extension: ext,
                    fallback_url,
                };
            }

            XMessage::ExternalPlayerMediaReady {
                tab_id,
                status_id: post_status_id,
                media_id,
                is_private,
                disk_path: None,
                bytes: None,
                extension: "mp4".to_string(),
                fallback_url,
            }
        }))
    }

    fn spawn_inline_thread_fetch(
        &self,
        tab_id: TabId,
        trigger_path: Option<XNestedPath>,
        focal_status_id: u64,
        auto_expand_replies: bool,
        is_private: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginTask<XMessage> {
        if let Some(tab) = state.tab_mut(tab_id)
            && !tab.loading_inline_threads.insert(focal_status_id)
        {
            return PluginTask::none();
        }
        let client = self.client.clone();
        let sandboxed = self.is_sandboxed;
        PluginTask::future(async move {
            let result = fetch_conversation_thread_with_priority(
                &client,
                focal_status_id,
                RequestPriority::Interactive,
                is_private,
                sandboxed,
            )
            .await
            .map(Box::new);
            XMessage::InlineThreadFetched {
                tab_id,
                trigger_path,
                focal_status_id,
                auto_expand_replies,
                result,
            }
        })
    }

    fn handle_nested_media_tile_activation(
        &mut self,
        tab_id: TabId,
        path: XNestedPath,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let blur_pref = self.settings.blur_sensitive_media;
        let root_sid = path.root_id();
        let leaf_sid = path.leaf_id();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let Some(post) = tab.find_post(leaf_sid).cloned() else {
            return PluginOutcome::none();
        };
        let Some(att) = post.media.get(usize::from(tile_idx)).cloned() else {
            return PluginOutcome::none();
        };
        let sub_key = XSubKey::NestedPost {
            path,
            media_tile: Some(tile_idx),
        };
        if post.possibly_sensitive
            && blur_pref
            && !tab.stream.is_sensitive_revealed(root_sid, Some(&sub_key))
        {
            tab.stream.reveal_sensitive_media(root_sid, Some(sub_key));
            return PluginOutcome::none();
        }
        if !card_spec::attachment_is_inline_expandable(&att) {
            return self.initiate_post_or_media_playback(
                tab_id,
                post,
                Some(usize::from(tile_idx)),
                state,
            );
        }
        let pinned = tab.is_archived();
        let persist = pinned
            || self
                .effective_archive_settings()
                .retention_policy
                .persists_unpinned();
        let _ = tab.stream.set_active_attachment_at_path(
            path.as_slice().to_vec(),
            usize::from(tile_idx),
        );
        tab.stream.sub_focus = Some(sub_key);
        let is_expanded = tab
            .stream
            .toggle_media_expanded(clamp_stream_item_key(root_sid), Some(sub_key));
        if !is_expanded {
            tab.stream.set_media_expansion_mode(
                clamp_stream_item_key(root_sid),
                Some(sub_key),
                scry_core::MediaExpansionMode::Thumbnail,
            );
        }
        let existing_orig = tab
            .media_origs
            .get(&att.media_id)
            .filter(|k| card_spec::is_renderable_inline_orig_key(k))
            .cloned();
        let need_orig = Self::sync_attachment_expansion_residency(
            state.media,
            tab_id,
            existing_orig.as_ref(),
            is_expanded,
        );
        let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: clamp_stream_item_key(root_sid),
                sub_path: Some(path.as_slice().to_vec()),
                slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                mode: ScrollAlignMode::ExpandedMedia {
                    is_expanded,
                    is_selected: true,
                },
            },
        });
        if need_orig {
            out = out.with_task(self.spawn_orig_download(
                tab_id, leaf_sid, &att, persist, pinned, is_priv,
            ));
        }
        out
    }

    fn handle_nested_media_zoom_toggle(
        &mut self,
        tab_id: TabId,
        path: XNestedPath,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let root_sid = path.root_id();
        let leaf_sid = path.leaf_id();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let pinned = tab.is_archived();
        let persist = pinned
            || self
                .effective_archive_settings()
                .retention_policy
                .persists_unpinned();
        let Some(post) = tab.find_post(leaf_sid).cloned() else {
            return PluginOutcome::none();
        };
        let Some(att) = post.media.get(usize::from(tile_idx)).cloned() else {
            return PluginOutcome::none();
        };
        if card_spec::attachment_tile_kind(&att) != scry_core::CardMediaTileKind::Image {
            return PluginOutcome::none();
        }
        let sub_key = XSubKey::NestedPost {
            path,
            media_tile: Some(tile_idx),
        };
        let _ = tab.stream.set_active_attachment_at_path(
            path.as_slice().to_vec(),
            usize::from(tile_idx),
        );
        tab.stream.sub_focus = Some(sub_key);
        let mode = tab
            .stream
            .toggle_media_zoom(clamp_stream_item_key(root_sid), Some(sub_key));
        let existing_orig = tab.media_origs.get(&att.media_id).cloned();
        let need_orig = Self::sync_attachment_expansion_residency(
            state.media,
            tab_id,
            existing_orig.as_ref(),
            mode.is_expanded(),
        );
        let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: clamp_stream_item_key(root_sid),
                sub_path: Some(path.as_slice().to_vec()),
                slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                mode: ScrollAlignMode::ExpandedMedia {
                    is_expanded: mode.is_full_resolution(),
                    is_selected: true,
                },
            },
        });
        if need_orig {
            out = out.with_task(self.spawn_orig_download(
                tab_id, leaf_sid, &att, persist, pinned, is_priv,
            ));
        }
        out
    }

    fn handle_toggle_post_media_expand(
        &mut self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let media_ref = state.media.shallow_static_clone();
        let settings_snap = self.settings.clone();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let pinned = tab.is_archived();
        let persist = pinned
            || self
                .effective_archive_settings()
                .retention_policy
                .persists_unpinned();

        if let Some(XSubKey::NestedPost { path, media_tile }) = tab.stream.sub_focus {
            let root_sid = path.root_id();
            let leaf_sid = path.leaf_id();
            let Some(post) = tab.find_post(leaf_sid).cloned() else {
                return PluginOutcome::none();
            };
            let img_tiles: Vec<(u8, XMediaAttachment)> = post
                .media
                .iter()
                .take(4)
                .enumerate()
                .filter(|(_, m)| card_spec::attachment_is_inline_expandable(m))
                .map(|(i, m)| (i as u8, m.clone()))
                .collect();
            if img_tiles.is_empty() {
                return PluginOutcome::none();
            }
            let all_expanded = img_tiles.iter().all(|(idx, _)| {
                tab.stream
                    .media_expansion_mode(
                        root_sid,
                        Some(&XSubKey::NestedPost {
                            path,
                            media_tile: Some(*idx),
                        }),
                    )
                    .is_expanded()
            });
            let target_mode = if all_expanded {
                scry_core::MediaExpansionMode::Thumbnail
            } else {
                scry_core::MediaExpansionMode::Fit
            };
            let active_tile = tab.active_tile_for_nested_path(path, media_tile, post.media.len());
            let target_tile = img_tiles
                .iter()
                .find(|(idx, _)| *idx == active_tile)
                .map_or(img_tiles[0].0, |(idx, _)| *idx);
            let mut tasks = Vec::new();
            for (idx, att) in &img_tiles {
                let sub = XSubKey::NestedPost {
                    path,
                    media_tile: Some(*idx),
                };
                if !all_expanded {
                    tab.stream.reveal_sensitive_media(root_sid, Some(sub));
                }
                tab.stream.set_media_expansion_mode(
                    clamp_stream_item_key(root_sid),
                    Some(sub),
                    target_mode,
                );
                if Self::sync_attachment_expansion_residency(
                    &media_ref,
                    tab_id,
                    tab.media_origs
                        .get(&att.media_id)
                        .filter(|k| card_spec::is_renderable_inline_orig_key(k)),
                    !all_expanded,
                ) {
                    tasks.push(self.spawn_orig_download(
                        tab_id, leaf_sid, att, persist, pinned, is_priv,
                    ));
                }
            }
            let scroll = ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: clamp_stream_item_key(root_sid),
                    sub_path: Some(path.as_slice().to_vec()),
                    slot: ScrollSlot::for_media_attachment(usize::from(target_tile)),
                    mode: ScrollAlignMode::ExpandedMedia {
                        is_expanded: !all_expanded,
                        is_selected: true,
                    },
                },
            };
            return PluginOutcome::from_task(PluginTask::batch(tasks)).with_scroll_intent(scroll);
        }

        let items = tab.projected_items_with_settings(&settings_snap);
        let Some(XStreamItem::Post { post, .. }) = items.get(tab.stream.focused_idx).cloned() else {
            return PluginOutcome::none();
        };
        let img_tiles: Vec<(u8, XMediaAttachment)> = post
            .media
            .iter()
            .take(4)
            .enumerate()
            .filter(|(_, m)| card_spec::attachment_is_inline_expandable(m))
            .map(|(i, m)| (i as u8, m.clone()))
            .collect();
        if img_tiles.is_empty() {
            return PluginOutcome::none();
        }
        let all_expanded = img_tiles.iter().all(|(idx, _)| {
            tab.stream
                .media_expansion_mode(post.status_id, Some(&XSubKey::MediaTile(*idx)))
                .is_expanded()
        });
        let target_mode = if all_expanded {
            scry_core::MediaExpansionMode::Thumbnail
        } else {
            scry_core::MediaExpansionMode::Fit
        };
        let target_tile = match tab.stream.sub_focus {
            Some(XSubKey::MediaTile(ti)) if img_tiles.iter().any(|(idx, _)| *idx == ti) => ti,
            _ => img_tiles[0].0,
        };
        let mut tasks = Vec::new();
        for (idx, att) in &img_tiles {
            let sub = XSubKey::MediaTile(*idx);
            if !all_expanded {
                tab.stream.reveal_sensitive_media(post.status_id, Some(sub));
            }
            tab.stream.set_media_expansion_mode(
                clamp_stream_item_key(post.status_id),
                Some(sub),
                target_mode,
            );
            if Self::sync_attachment_expansion_residency(
                &media_ref,
                tab_id,
                tab.media_origs
                    .get(&att.media_id)
                    .filter(|k| card_spec::is_renderable_inline_orig_key(k)),
                !all_expanded,
            ) {
                tasks.push(self.spawn_orig_download(
                    tab_id,
                    post.status_id,
                    att,
                    persist,
                    pinned,
                    is_priv,
                ));
            }
        }
        let scroll = ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: clamp_stream_item_key(post.status_id),
                sub_path: Some(vec![u64::from(target_tile)]),
                slot: ScrollSlot::for_media_attachment(usize::from(target_tile)),
                mode: ScrollAlignMode::ExpandedMedia {
                    is_expanded: !all_expanded,
                    is_selected: true,
                },
            },
        };
        PluginOutcome::from_task(PluginTask::batch(tasks)).with_scroll_intent(scroll)
    }

    fn handle_toggle_all_media_expand(
        &mut self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let media_ref = state.media.shallow_static_clone();
        let settings_snap = self.settings.clone();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let pinned = tab.is_archived();
        let persist = pinned
            || self
                .effective_archive_settings()
                .retention_policy
                .persists_unpinned();
        let items = tab.projected_items_with_settings(&settings_snap);
        if items.is_empty() {
            return PluginOutcome::none();
        }
        tab.stream.clamp_focus_index(items.len());

        let mut targets: Vec<(u64, u64, XSubKey, XMediaAttachment)> = Vec::new();
        for item in items.iter() {
            if let XStreamItem::Post { post, .. } = item {
                for (i, att) in post.media.iter().take(4).enumerate() {
                    if card_spec::attachment_is_inline_expandable(att) {
                        targets.push((
                            post.status_id,
                            post.status_id,
                            XSubKey::MediaTile(i as u8),
                            att.clone(),
                        ));
                    }
                }
                for nested_path in nested_replies::collect_dfs_nested_paths(tab, post.status_id) {
                    if let Some(np) = tab.find_post(nested_path.leaf_id()).cloned() {
                        for (i, att) in np.media.iter().take(4).enumerate() {
                            if card_spec::attachment_is_inline_expandable(att) {
                                targets.push((
                                    post.status_id,
                                    np.status_id,
                                    XSubKey::NestedPost {
                                        path: nested_path,
                                        media_tile: Some(i as u8),
                                    },
                                    att.clone(),
                                ));
                            }
                        }
                    }
                }
            }
        }
        if targets.is_empty() {
            return PluginOutcome::none();
        }

        let all_expanded = targets.iter().all(|(root_sid, _, sub, _)| {
            tab.stream
                .media_expansion_mode(*root_sid, Some(sub))
                .is_expanded()
        });
        let target_mode = if all_expanded {
            scry_core::MediaExpansionMode::Thumbnail
        } else {
            scry_core::MediaExpansionMode::Fit
        };
        let mut scheduled_ids = HashSet::new();
        let mut tasks = Vec::new();
        for (root_sid, owner_sid, sub, att) in &targets {
            if !all_expanded {
                tab.stream.reveal_sensitive_media(*root_sid, Some(*sub));
            }
            tab.stream.set_media_expansion_mode(
                clamp_stream_item_key(*root_sid),
                Some(*sub),
                target_mode,
            );
            let need_orig = Self::sync_attachment_expansion_residency(
                &media_ref,
                tab_id,
                tab.media_origs
                    .get(&att.media_id)
                    .filter(|k| card_spec::is_renderable_inline_orig_key(k)),
                !all_expanded,
            );
            if need_orig && scheduled_ids.insert(att.media_id.clone()) {
                tasks.push(self.spawn_orig_download(
                    tab_id, *owner_sid, att, persist, pinned, is_priv,
                ));
            }
        }

        let (focused_key, focused_sub) = match tab.stream.sub_focus {
            Some(XSubKey::NestedPost { path, .. }) if path.len >= 2 => (
                clamp_stream_item_key(path.root_id()),
                Some(path.as_slice().to_vec()),
            ),
            _ => (
                items
                    .get(tab.stream.focused_idx)
                    .map_or(0, XStreamItem::stream_key),
                None,
            ),
        };
        let scroll = ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: focused_key,
                sub_path: focused_sub,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top: true },
            },
        };
        PluginOutcome::from_task(PluginTask::batch(tasks)).with_scroll_intent(scroll)
    }

    fn cycle_focused_media_tile(
        &mut self,
        tab_id: TabId,
        forward: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let settings_snap = self.settings.clone();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };

        if let Some(XSubKey::NestedPost { path, media_tile }) = tab.stream.sub_focus {
            let Some(post) = tab.find_post(path.leaf_id()).cloned() else {
                return PluginOutcome::none();
            };
            let count = post.media.len().min(scry_core::MAX_CARD_MEDIA_GRID_TILES);
            if count == 0 {
                return PluginOutcome::none();
            }
            let cur_tile = usize::from(tab.active_tile_for_nested_path(path, media_tile, count));
            let _ = tab
                .stream
                .set_active_attachment_at_path(path.as_slice().to_vec(), cur_tile);
            let next_tile = tab
                .stream
                .cycle_attachment_at_path(path.as_slice().to_vec(), count, forward)
                .unwrap_or(0);
            let next_u8 = next_tile as u8;
            let root_id = path.root_id();
            let next_is_expanded = tab
                .stream
                .media_expansion_mode(
                    root_id,
                    Some(&XSubKey::NestedPost {
                        path,
                        media_tile: Some(next_u8),
                    }),
                )
                .is_expanded();
            tab.stream.sub_focus = Some(XSubKey::NestedPost {
                path,
                media_tile: Some(next_u8),
            });
            let mut out = PluginOutcome::none();
            if next_is_expanded {
                out = out.with_scroll_intent(ScrollIntent {
                    tab_id,
                    scroller: StreamScrollerKind::Primary,
                    op: ScrollOp::AlignItem {
                        item_key: clamp_stream_item_key(root_id),
                        sub_path: Some(path.as_slice().to_vec()),
                        slot: ScrollSlot::for_media_attachment(next_tile),
                        mode: ScrollAlignMode::ExpandedMedia {
                            is_expanded: true,
                            is_selected: true,
                        },
                    },
                });
            }
            return out;
        }

        let items = tab.projected_items_with_settings(&settings_snap);
        let Some(XStreamItem::Post { post, .. }) = items.get(tab.stream.focused_idx).cloned() else {
            return PluginOutcome::none();
        };
        let count = post.media.len().min(scry_core::MAX_CARD_MEDIA_GRID_TILES);
        if count == 0 {
            return PluginOutcome::none();
        }
        let cur_tile = usize::from(tab.active_tile_for_root_post(post.status_id, count));
        let _ = tab
            .stream
            .set_active_attachment_at_path(vec![post.status_id], cur_tile);
        let next_tile = tab
            .stream
            .cycle_attachment_at_path(vec![post.status_id], count, forward)
            .unwrap_or(0);
        let next_u8 = next_tile as u8;
        let next_sub = XSubKey::MediaTile(next_u8);

        let next_is_expanded = tab
            .stream
            .media_expansion_mode(post.status_id, Some(&next_sub))
            .is_expanded();
        tab.stream.sub_focus = Some(next_sub);

        let mut out = PluginOutcome::none();
        if next_is_expanded {
            out = out.with_scroll_intent(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: clamp_stream_item_key(post.status_id),
                    sub_path: Some(vec![u64::from(next_u8)]),
                    slot: ScrollSlot::for_media_attachment(next_tile),
                    mode: ScrollAlignMode::ExpandedMedia {
                        is_expanded: true,
                        is_selected: true,
                    },
                },
            });
        }
        out
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{STREAM_ACTION_NEST_CHILD, STREAM_ACTION_NEST_PARENT};
    use crate::model::filter::{XFilterKind, XFilterRule};
    use crate::model::post::{XAuthor, XMediaAttachment, XMediaKind};

    fn mk_post(id: u64, text: &str, in_reply_to: Option<u64>) -> XPost {
        XPost {
            status_id: id,
            author: XAuthor {
                rest_id: format!("u{id}"),
                handle: format!("user{id}"),
                name: format!("User {id}"),
                ..Default::default()
            },
            text: text.to_string(),
            in_reply_to_status_id: in_reply_to,
            created_at_unix: id as i64,
            ..Default::default()
        }
    }

    fn mk_photo(id: &str) -> XMediaAttachment {
        XMediaAttachment {
            media_id: id.to_string(),
            kind: XMediaKind::Image,
            thumb_url: format!("https://example.invalid/{id}_thumb.jpg"),
            full_urls: vec![format!("https://example.invalid/{id}_orig.jpg")],
            video_mp4_url: None,
            alt_text: None,
            width: Some(800),
            height: Some(600),
            thumb_key: None,
            full_key: None,
        }
    }

    #[test]
    fn tab_session_projection_cache_hits_and_invalidates_on_every_mutation() {
        let mut settings = XSettings::default();
        let mut tab = XTabSession::default();

        let focal = mk_post(100, "Focal post", None);
        let mut repost = mk_post(101, "Repost reply", Some(100));
        repost.reposted_by = Some(XAuthor {
            handle: "booster".to_string(),
            name: "Booster".to_string(),
            ..Default::default()
        });
        let mut media_reply = mk_post(102, "Media reply with spamword", Some(100));
        media_reply.media.push(mk_photo("m102"));
        let nested_sub = mk_post(103, "Nested sub-reply", Some(102));

        tab.set_thread(Some(ConversationThreadData {
            focal_status_id: 100,
            ancestors: Vec::new(),
            focal_post: Some(focal),
            replies: vec![(repost, 1), (media_reply, 1), (nested_sub, 2)],
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        }));
        tab.set_display_mode(ConversationDisplayMode::ThreadedTree);

        // 1. Repeated calls hit the O(1) cache and return identical Arc allocations.
        let p1 = tab.projection(&settings);
        let p2 = tab.projection(&settings);
        assert_eq!(p1.revision, p2.revision);
        assert!(Arc::ptr_eq(&p1.items, &p2.items));
        assert!(Arc::ptr_eq(&p1.by_id, &p2.by_id));
        assert!(Arc::ptr_eq(&p1.backlinks, &p2.backlinks));
        assert_eq!(p1.items.len(), 3); // ThreadedTree hides depth >= 2 sub-reply (103)

        // 2. set_hide_reposts invalidates and removes the repost (101).
        tab.set_hide_reposts(true);
        let p3 = tab.projection(&settings);
        assert_ne!(p3.revision, p1.revision);
        assert!(!Arc::ptr_eq(&p3.items, &p1.items));
        assert_eq!(p3.items.len(), 2);
        tab.set_hide_reposts(false);

        // 3. set_media_only invalidates and keeps only the media post (102).
        tab.set_media_only(true);
        let p4 = tab.projection(&settings);
        assert_ne!(p4.revision, p3.revision);
        assert_eq!(p4.items.len(), 1);
        assert_eq!(p4.items[0].stream_key(), 102);
        tab.set_media_only(false);

        // 4. set_display_mode invalidates and exposes depth-2 reply (103) in FlatChronological.
        tab.set_display_mode(ConversationDisplayMode::FlatChronological);
        let p5 = tab.projection(&settings);
        assert_ne!(p5.revision, p4.revision);
        assert_eq!(p5.items.len(), 4);

        // 5. thread_mut invalidates and reflects newly appended reply (104).
        if let Some(th) = tab.thread_mut() {
            th.replies.push((mk_post(104, "Appended reply", Some(100)), 1));
        }
        let p6 = tab.projection(&settings);
        assert_ne!(p6.revision, p5.revision);
        assert_eq!(p6.items.len(), 5);
        assert!(p6.by_id.contains_key(&104));

        // 6. insert_inline_resolved_post invalidates and updates by_id/backlinks.
        tab.insert_inline_resolved_post(200, mk_post(200, "Inline resolved", Some(100)));
        let p7 = tab.projection(&settings);
        assert_ne!(p7.revision, p6.revision);
        assert!(p7.by_id.contains_key(&200));

        // 7. remove_post invalidates and removes post 104.
        tab.remove_post(104);
        let p8 = tab.projection(&settings);
        assert_ne!(p8.revision, p7.revision);
        assert_eq!(p8.items.len(), 4);
        assert!(!p8.by_id.contains_key(&104));

        // 8. Changing settings.filter_rules invalidates and collapses post 102 into a stub.
        settings.filter_rules.push(XFilterRule::new(
            XFilterKind::Keyword,
            "spamword",
            XFilterAction::CollapseStub,
        ));
        let p9 = tab.projection(&settings);
        assert_ne!(p9.revision, p8.revision);
        assert!(p9.items.iter().any(|it| matches!(
            it,
            XStreamItem::CollapsedFilterStub { post, .. } if post.status_id == 102
        )));

        // 9. Changing stream.expanded_filter_stubs invalidates and expands stub 102.
        tab.stream.toggle_filter_stub_expanded(102);
        let p10 = tab.projection(&settings);
        assert_ne!(p10.revision, p9.revision);
        assert!(p10.items.iter().any(|it| matches!(
            it,
            XStreamItem::Post { post, .. } if post.status_id == 102
        )));

        // 10. Changing stream.selection in selected-only mode invalidates and filters items.
        tab.stream.selection.selected_keys.insert(100);
        tab.stream.selection.selected_only = true;
        let p11 = tab.projection(&settings);
        assert_ne!(p11.revision, p10.revision);
        assert_eq!(p11.items.len(), 1);
        assert_eq!(p11.items[0].stream_key(), 100);
    }

    #[test]
    fn test_is_x_cache_stale_and_last_refreshed_pill_formatting() {
        use chrono::TimeZone;

        // stale_after_mins == 0 => never stale (manual refresh only)
        assert!(!scry_plugin_sdk::is_cache_stale(1_700_000_000, 0, 1_700_000_000));
        assert!(!scry_plugin_sdk::is_cache_stale(1_000_000_000, 0, 1_800_000_000));

        // stale_after_mins > 0 => stale iff age >= stale_after_mins * 60
        assert!(!scry_plugin_sdk::is_cache_stale(1_700_000_000, 15, 1_700_000_000 + 15 * 60 - 1));
        assert!(scry_plugin_sdk::is_cache_stale(1_700_000_000, 15, 1_700_000_000 + 15 * 60));
        assert!(scry_plugin_sdk::is_cache_stale(1_700_000_000, 15, 1_700_000_000 + 3600));

        // None / non-positive timestamps produce None
        let now_local = chrono::Local
            .with_ymd_and_hms(2026, 6, 15, 14, 30, 0)
            .single()
            .expect("valid local datetime");
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(None, scry_core::TimestampDisplayMode::SystemTime, now_local),
            None
        );
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(Some(0), scry_core::TimestampDisplayMode::Relative, now_local),
            None
        );
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(Some(-5), scry_core::TimestampDisplayMode::RelativeRecent, now_local),
            None
        );

        // Same local date => "Refreshed HH:MM" in SystemTime, relative in Relative / RelativeRecent
        let same_day = chrono::Local
            .with_ymd_and_hms(2026, 6, 15, 9, 5, 0)
            .single()
            .expect("valid same-day datetime");
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            ),
            Some("Refreshed 09:05".to_string())
        );
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::Relative,
                now_local,
            ),
            Some("Refreshed 5h ago".to_string())
        );
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::RelativeRecent,
                now_local,
            ),
            Some("Refreshed 5h ago".to_string())
        );

        // Same local year, different date => "Refreshed %b %d %H:%M" in SystemTime & RelativeRecent
        let earlier_this_year = chrono::Local
            .with_ymd_and_hms(2026, 3, 4, 21, 15, 0)
            .single()
            .expect("valid same-year datetime");
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(
                Some(earlier_this_year.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            ),
            Some("Refreshed Mar 04 21:15".to_string())
        );
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(
                Some(earlier_this_year.timestamp()),
                scry_core::TimestampDisplayMode::RelativeRecent,
                now_local,
            ),
            Some("Refreshed Mar 04 21:15".to_string())
        );

        // Earlier year => "Refreshed %Y-%m-%d %H:%M"
        let prev_year = chrono::Local
            .with_ymd_and_hms(2025, 12, 31, 23, 59, 0)
            .single()
            .expect("valid previous-year datetime");
        assert_eq!(
            scry_plugin_sdk::format_last_refreshed_pill_at(
                Some(prev_year.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            ),
            Some("Refreshed 2025-12-31 23:59".to_string())
        );
    }

    #[test]
    fn test_auto_refresh_stale_pages_setting_default_and_json_roundtrip() {
        let default_settings = XSettings::default();
        assert_eq!(default_settings.auto_refresh_stale_pages_mins, 0);

        let custom = XSettings {
            auto_refresh_stale_pages_mins: 45,
            ..XSettings::default()
        };
        let json = serde_json::to_string(&custom).expect("serialize XSettings");
        let parsed: XSettings = serde_json::from_str(&json).expect("deserialize XSettings");
        assert_eq!(parsed.auto_refresh_stale_pages_mins, 45);

        // Missing field in older settings JSON defaults to 0
        let mut val: serde_json::Value = serde_json::from_str(&json).expect("parse Value");
        val.as_object_mut()
            .expect("object")
            .remove("auto_refresh_stale_pages_mins");
        let back: XSettings = serde_json::from_value(val).expect("deserialize legacy XSettings");
        assert_eq!(back.auto_refresh_stale_pages_mins, 0);
    }

    #[tokio::test]
    async fn test_cached_sqlite_hydration_skips_remote_unless_stale_or_manual_refresh() {
        use crate::model::post::XAuthor;

        let sandbox = scry_core::TestSandbox::new("x_stale_refresh_test");
        let store = XStore::new(sandbox.path());

        let now = chrono::Utc::now().timestamp();
        let cached_ts = now - 30 * 60; // 30 minutes ago

        let focal = XPost {
            status_id: 9001,
            author: XAuthor {
                name: "Rust".to_string(),
                handle: "rustlang".to_string(),
                ..XAuthor::default()
            },
            text: "Cached focal post".to_string(),
            created_at_unix: cached_ts - 60,
            ..XPost::default()
        };
        let thread = ConversationThreadData {
            focal_status_id: 9001,
            ancestors: Vec::new(),
            focal_post: Some(focal.clone()),
            replies: Vec::new(),
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        };
        store
            .ingest_thread(
                &thread,
                crate::model::store::RetentionPolicy::RollingWithArchived,
                false,
                cached_ts,
            )
            .expect("ingest cached thread");

        let feed_route = XRoute::UserProfile {
            handle: "rustlang".to_string(),
            tab: UserProfileTab::Posts,
        };
        let feed_key = feed_cache_key_for_route(&feed_route).expect("feed key");
        let page = TimelinePage {
            posts: vec![focal],
            trends: Vec::new(),
            resolved_location_name: None,
            top_cursor: None,
            bottom_cursor: None,
        };
        store
            .ingest_feed_view(
                &feed_key,
                None,
                &page,
                false,
                crate::model::store::RetentionPolicy::RollingWithArchived,
                cached_ts,
            )
            .expect("ingest cached feed");

        let mut core = XCore::new();
        core.store_coord.replace_store(Some(store));
        core.is_sandboxed = true;
        core.settings.auto_refresh_stale_pages_mins = 0;

        async fn settle_cache(
            core: &XCore,
            task: PluginTask<XMessage>,
            tab: &mut XTabSession,
        ) -> PluginTask<XMessage> {
            let msgs = task.collect_all().await;
            assert_eq!(msgs.len(), 1, "expected single CacheHydrated message");
            match msgs.into_iter().next().expect("msg") {
                XMessage::CacheHydrated(payload) => {
                    core.apply_cache_hydrated_and_continue(*payload, tab)
                }
                other => panic!("expected XMessage::CacheHydrated, got {other:?}"),
            }
        }

        // 1. Cached thread with auto_refresh_stale_pages_mins == 0 => non-blocking cache task,
        //    then hydrates & returns empty remote task
        let thread_route = XRoute::ConversationThread {
            author_hint: Some("rustlang".to_string()),
            status_id: 9001,
        };
        let mut thread_tab = XTabSession::default();
        let cache_task_off = core.spawn_route_load(1, &thread_route, false, &mut thread_tab);
        assert!(
            thread_tab.thread().is_none(),
            "must not synchronously read SQLite on UI thread"
        );
        let task_thread_off = settle_cache(&core, cache_task_off, &mut thread_tab).await;
        assert!(task_thread_off.is_empty(), "expected no remote fetch when stale-refresh is Off");
        assert!(!thread_tab.loading);
        assert_eq!(thread_tab.last_refreshed_unix, Some(cached_ts));
        assert!(thread_tab.thread().is_some());

        // 2. Cached timeline with auto_refresh_stale_pages_mins == 0 => hydrates & returns empty task
        let mut feed_tab = XTabSession::default();
        let cache_feed_off = core.spawn_route_load(2, &feed_route, false, &mut feed_tab);
        assert!(
            feed_tab.timeline().is_none(),
            "must not synchronously read SQLite on UI thread"
        );
        let task_feed_off = settle_cache(&core, cache_feed_off, &mut feed_tab).await;
        assert!(task_feed_off.is_empty(), "expected no remote fetch for cached timeline when Off");
        assert!(!feed_tab.loading);
        assert_eq!(feed_tab.last_refreshed_unix, Some(cached_ts));
        assert!(feed_tab.timeline().is_some());

        // 3. With auto_refresh_stale_pages_mins = 60 (30m old < 60m) => still fresh, no remote fetch
        core.settings.auto_refresh_stale_pages_mins = 60;
        let mut fresh_tab = XTabSession::default();
        let cache_fresh = core.spawn_route_load(3, &thread_route, false, &mut fresh_tab);
        let task_fresh = settle_cache(&core, cache_fresh, &mut fresh_tab).await;
        assert!(task_fresh.is_empty(), "30m-old cache should be fresh under 60m threshold");
        assert_eq!(fresh_tab.last_refreshed_unix, Some(cached_ts));

        // 4. With auto_refresh_stale_pages_mins = 15 (30m old >= 15m) => stale, spawns remote fetch!
        core.settings.auto_refresh_stale_pages_mins = 15;
        let mut stale_tab = XTabSession::default();
        let cache_stale = core.spawn_route_load(4, &thread_route, false, &mut stale_tab);
        let task_stale = settle_cache(&core, cache_stale, &mut stale_tab).await;
        assert!(!task_stale.is_empty(), "30m-old cache should trigger remote refresh under 15m threshold");
        assert!(stale_tab.loading);
        assert_eq!(stale_tab.last_refreshed_unix, Some(cached_ts));

        // 5. Explicit XMessage::RefreshTab ALWAYS spawns a remote refresh even when Off (0)
        core.settings.auto_refresh_stale_pages_mins = 0;
        let pr = scry_plugin_sdk::PluginRoute::from_typed(
            X_PLUGIN_ID,
            core.route_meta(&thread_route),
            &thread_route,
        )
        .expect("plugin route");
        let mut tree = scry_core::TabTree::new();
        let tab_id: TabId = 1;
        tree.nodes.insert(
            tab_id,
            scry_core::TabNode::new(
                tab_id,
                None,
                thread_route.default_title(),
                scry_core::ShellTabKind::View(pr),
            ),
        );
        tree.root_tabs.push(tab_id);
        tree.active_tab_id = Some(tab_id);
        let mut workspace = scry_plugin_sdk::ShellWorkspace::new();
        let _ = workspace.open_window(
            scry_plugin_sdk::RuntimeWindowId::unique(),
            tree,
            scry_core::WindowGeometry::default(),
            true,
        );
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        tabs.insert(tab_id, thread_tab, false);
        let mut media = scry_plugin_sdk::MediaStore::new();
        let state_ref = PluginStateRef {
            tabs: &mut tabs,
            topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
            media: &mut media,
        };
        let update_ctx = PluginUpdateContext {
            active_tab: Some(tab_id),
            ..PluginUpdateContext::default()
        };
        let outcome = core.update(update_ctx, state_ref, XMessage::RefreshTab(tab_id));
        assert!(
            !outcome.tasks.is_empty(),
            "explicit RefreshTab must always spawn a remote refresh"
        );
        assert!(tabs.get(tab_id).is_some_and(|t| t.loading));
    }

    #[test]
    fn test_default_trend_location_editing_and_card_max_width_input() {
        let mut core = XCore::new();
        let workspace = scry_plugin_sdk::ShellWorkspace::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = scry_plugin_sdk::MediaStore::new();
        let ctx = PluginUpdateContext::default();

        // 1. Backspacing "Worldwide" must NOT snap the draft back mid-keystroke
        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetDefaultTrendLocationInput("Worldwid".to_string()),
        );
        assert_eq!(core.default_trend_location_draft, "Worldwid");

        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetDefaultTrendLocationInput(String::new()),
        );
        assert_eq!(core.default_trend_location_draft, "");
        assert_eq!(core.settings.default_trend_woeid, 1);

        // 2. Typing partial name "united" keeps draft untouched, then Enter/Apply resolves United States
        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetDefaultTrendLocationInput("united".to_string()),
        );
        assert_eq!(core.default_trend_location_draft, "united");

        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::CommitDefaultTrendLocationInput,
        );
        assert_eq!(core.settings.default_trend_woeid, 23424977);
        assert_eq!(core.settings.default_trend_location_label, "United States");
        assert_eq!(core.default_trend_location_draft, "United States");

        let parsed = core
            .parse_url("https://x.com/explore", None, false)
            .expect("x.com/explore parses");
        assert_eq!(
            *parsed.0.route(),
            XRoute::Trends {
                woeid: 23424977,
                explore_tab: None
            }
        );

        // 3. Card max / fixed width inline input + 0 (No Cap)
        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetMaxCardWidthInput("920".to_string()),
        );
        assert_eq!(core.settings.max_card_width, 920);
        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetMaxCardWidth(0),
        );
        assert_eq!(core.settings.max_card_width, 0);
        assert_eq!(core.max_card_width_draft, "0");
    }

    #[test]
    fn test_nest_parent_child_sibling_navigation_and_quote_fallback() {
        let mut core = XCore::new();
        let workspace = scry_plugin_sdk::ShellWorkspace::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = scry_plugin_sdk::MediaStore::new();
        let tab_id: TabId = 77;

        let make_post = |status_id: u64,
                         in_reply_to: Option<u64>,
                         created_at_unix: i64,
                         quoted: Option<XPost>|
         -> XPost {
            XPost {
                status_id,
                author: crate::model::post::XAuthor {
                    handle: format!("user{status_id}"),
                    name: format!("User {status_id}"),
                    ..Default::default()
                },
                text: format!("Post {status_id}"),
                created_at_unix,
                in_reply_to_status_id: in_reply_to,
                quoted_post: quoted.map(Box::new),
                ..Default::default()
            }
        };

        let root_post = make_post(100, None, 1_700_000_000, None);
        let reply_1 = make_post(201, Some(100), 1_700_000_010, None);
        let reply_2 = make_post(202, Some(100), 1_700_000_020, None);
        let sub_1 = make_post(301, Some(201), 1_700_000_030, None);
        let sub_2 = make_post(302, Some(201), 1_700_000_040, None);
        let quoted_target = make_post(999, None, 1_699_999_000, None);
        let quote_only_post = make_post(400, None, 1_700_000_050, Some(quoted_target));

        let mut tab = XTabSession::default();
        tab.set_display_mode(ConversationDisplayMode::FlatChronological);
        tab.set_thread(Some(ConversationThreadData {
            focal_status_id: 100,
            focal_post: Some(root_post),
            ancestors: Vec::new(),
            replies: vec![
                (reply_1, 0),
                (reply_2, 0),
                (sub_1, 1),
                (sub_2, 1),
                (quote_only_post, 0),
            ],
            reply_cursors: Vec::new(),
            bottom_cursor: None,
        }));
        tabs.insert(tab_id, tab, false);

        let ctx = PluginUpdateContext {
            active_tab: Some(tab_id),
            ..PluginUpdateContext::default()
        };
        let dispatch = |core: &mut XCore,
                        tabs: &mut PluginTabStore<XTabSession>,
                        media: &mut scry_plugin_sdk::MediaStore,
                        action: &str| {
            core.on_event(
                ctx,
                PluginStateRef {
                    tabs,
                    topology: scry_plugin_sdk::PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_id), &[]),
                    media,
                },
                PluginEvent::KeybindAction(action.to_string()),
            )
        };

        // Start at root post 100 (`focused_idx == 0`, `sub_focus == None`)
        assert_eq!(tabs.get(tab_id).map(|t| t.stream.focused_idx), Some(0));
        assert_eq!(tabs.get(tab_id).and_then(|t| t.stream.sub_focus), None);
        let rev_before = tabs.get(tab_id).map_or(0, |t| t.content_rev);

        // `h` at root is a safe no-op
        let out_h_root = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_PARENT);
        assert!(out_h_root.scroll_intents.is_empty());
        assert_eq!(tabs.get(tab_id).and_then(|t| t.stream.sub_focus), None);

        // `l` auto-expands direct replies [201, 202] and focuses first child [100, 201]
        let out_l1 = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_CHILD);
        let p_100_201 = XNestedPath::from_slice(&[100, 201]).expect("path");
        let p_100_202 = XNestedPath::from_slice(&[100, 202]).expect("path");
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_201,
                media_tile: None,
            })
        );
        assert!(
            tabs.get(tab_id).map_or(0, |t| t.content_rev) > rev_before,
            "auto-expanding replies on `l` must bump session revision"
        );
        assert!(matches!(
            out_l1.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::AlignItem {
                item_key: 100,
                sub_path: Some(vec![100, 201]),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            }
        ));

        // `k` at first sibling [100, 201] clamps (does not exit nesting or change focused_idx)
        let out_k_clamp = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_PREV);
        assert!(out_k_clamp.scroll_intents.is_empty());
        assert_eq!(tabs.get(tab_id).map(|t| t.stream.focused_idx), Some(0));
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_201,
                media_tile: None,
            })
        );

        // `j` steps to sibling [100, 202]
        let out_j_sib = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEXT);
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_202,
                media_tile: None,
            })
        );
        assert!(matches!(
            out_j_sib.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::AlignItem {
                item_key: 100,
                sub_path: Some(vec![100, 202]),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            }
        ));

        // `j` at last sibling [100, 202] clamps
        let out_j_clamp = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEXT);
        assert!(out_j_clamp.scroll_intents.is_empty());
        assert_eq!(tabs.get(tab_id).map(|t| t.stream.focused_idx), Some(0));
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_202,
                media_tile: None,
            })
        );

        // `k` steps back to [100, 201]
        let out_k_sib = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_PREV);
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_201,
                media_tile: None,
            })
        );
        assert!(!out_k_sib.scroll_intents.is_empty());

        // Nested `l` enters depth 2: [100, 201, 301]
        let out_l2 = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_CHILD);
        let p_100_201_301 = XNestedPath::from_slice(&[100, 201, 301]).expect("path");
        let p_100_201_302 = XNestedPath::from_slice(&[100, 201, 302]).expect("path");
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_201_301,
                media_tile: None,
            })
        );
        assert!(!out_l2.scroll_intents.is_empty());

        // `j` at depth 2 steps to sibling [100, 201, 302] and clamps on next `j`
        let _ = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEXT);
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_201_302,
                media_tile: None,
            })
        );
        let out_j2_clamp = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEXT);
        assert!(out_j2_clamp.scroll_intents.is_empty());
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_201_302,
                media_tile: None,
            })
        );

        // `h` steps up: depth 2 -> depth 1 -> root -> safe no-op (leaving replies open)
        let out_h1 = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_PARENT);
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::NestedPost {
                path: p_100_201,
                media_tile: None,
            })
        );
        assert!(!out_h1.scroll_intents.is_empty());

        let out_h2 = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_PARENT);
        assert_eq!(tabs.get(tab_id).and_then(|t| t.stream.sub_focus), None);
        assert!(matches!(
            out_h2.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::AlignItem {
                item_key: 100,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: false },
            }
        ));

        let out_h3 = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_PARENT);
        assert!(out_h3.scroll_intents.is_empty());
        assert_eq!(tabs.get(tab_id).and_then(|t| t.stream.sub_focus), None);
        assert_eq!(
            tabs.get(tab_id)
                .map(|t| t.stream.reply_tree.children_at(&[100])),
            Some(vec![201, 202]),
            "`h` at root must never collapse open replies"
        );

        // Move focus to quote-only post 400 (index 5 in flat stream: [100, 201, 202, 301, 302, 400])
        if let Some(t) = tabs.get_mut(tab_id) {
            let _ = t.stream.set_focus(5, None);
        }
        let out_l_quote = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_CHILD);
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::QuotedPost(999))
        );
        assert!(matches!(
            out_l_quote.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::AlignItem {
                item_key: 400,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            }
        ));

        // `h` from QuotedPost returns to root card
        let out_h_quote = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_PARENT);
        assert_eq!(tabs.get(tab_id).and_then(|t| t.stream.sub_focus), None);
        assert!(matches!(
            out_h_quote.scroll_intents.as_slice(),
            [si] if si.op == ScrollOp::AlignItem {
                item_key: 400,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: false },
            }
        ));

        // Re-focus QuotedPost(999) and verify `k` preserves root-card stepping
        let _ = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_NEST_CHILD);
        assert_eq!(
            tabs.get(tab_id).and_then(|t| t.stream.sub_focus),
            Some(XSubKey::QuotedPost(999))
        );
        let _ = dispatch(&mut core, &mut tabs, &mut media, STREAM_ACTION_PREV);
        assert_eq!(tabs.get(tab_id).map(|t| t.stream.focused_idx), Some(4));
        assert_eq!(tabs.get(tab_id).and_then(|t| t.stream.sub_focus), None);
    }

    #[test]
    fn test_x_media_fetched_none_does_not_poison_and_tab_activated_prunes_evicted_keys() {
        use scry_plugin_sdk::{MediaStore, PluginTopology, ShellWorkspace};

        let mut core = XCore::new();
        let ws = ShellWorkspace::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let tab_id: TabId = 77;
        let _ = tabs.entry_or_default(tab_id, true);
        let route = XRoute::HomeTimeline {
            mode: HomeTimelineMode::Following,
        };

        // 1. MediaFetched with is_private=true and bytes=None must NOT insert dangling keys.
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            XMessage::MediaFetched {
                tab_id,
                media_id: "m_none".to_string(),
                is_orig: true,
                is_private: true,
                disk_path: None,
                bytes: None,
            },
        );
        assert!(
            tabs.get(tab_id)
                .is_none_or(|t| !t.media_origs.contains_key("m_none")),
            "MediaFetched with bytes=None must not poison media_origs with a dangling ephemeral key"
        );

        // 2. MediaFetched with bytes=Some inserts key AND pins expanded original; after eviction,
        //    TabActivated prunes the stale key so it can be re-downloaded.
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            XMessage::MediaFetched {
                tab_id,
                media_id: "m_ok".to_string(),
                is_orig: true,
                is_private: true,
                disk_path: None,
                bytes: Some(vec![0x89, b'P', b'N', b'G']),
            },
        );
        let key = tabs
            .get(tab_id)
            .and_then(|t| t.media_origs.get("m_ok"))
            .cloned()
            .expect("media_origs must contain m_ok");
        assert!(media.is_key_resident(&key));

        // Seed loaded content so TabActivated takes the already-loaded rehydration branch.
        if let Some(tab) = tabs.get_mut(tab_id) {
            tab.timeline = Some(TimelineData {
                posts: vec![XPost {
                    status_id: 999,
                    author: XAuthor::default(),
                    text: "post".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        let _ = media.purge_tab_ephemeral(tab_id);
        assert!(!media.is_key_resident(&key));

        let _ = core.on_event(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private: true,
            },
        );
        assert!(
            tabs.get(tab_id)
                .is_none_or(|t| !t.media_origs.contains_key("m_ok")),
            "TabActivated must prune evicted ephemeral keys from XTabSession::media_origs"
        );
    }

    #[test]
    fn x_cycle_attachment_preserves_multi_expanded_tiles_and_scrolls_on_expanded() {
        use scry_plugin_sdk::{MediaStore, PluginTopology, ShellWorkspace};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let ws = ShellWorkspace::new();
        let tab_id: TabId = 42;
        let post = XPost {
            status_id: 777,
            author: XAuthor::default(),
            text: "2 images".to_string(),
            media: vec![
                XMediaAttachment {
                    media_id: "img0".to_string(),
                    kind: XMediaKind::Image,
                    thumb_url: "https://media.example.test/img0.jpg".to_string(),
                    full_urls: vec!["https://media.example.test/img0.jpg".to_string()],
                    video_mp4_url: None,
                    thumb_key: None,
                    full_key: None,
                    width: Some(800),
                    height: Some(600),
                    alt_text: None,
                },
                XMediaAttachment {
                    media_id: "img1".to_string(),
                    kind: XMediaKind::Image,
                    thumb_url: "https://media.example.test/img1.jpg".to_string(),
                    full_urls: vec!["https://media.example.test/img1.jpg".to_string()],
                    video_mp4_url: None,
                    thumb_key: None,
                    full_key: None,
                    width: Some(800),
                    height: Some(600),
                    alt_text: None,
                },
            ],
            ..Default::default()
        };
        {
            let tab = tabs.entry_or_default(tab_id, false);
            tab.timeline = Some(TimelineData {
                posts: vec![post],
                ..Default::default()
            });
            tab.stream.set_media_expansion_mode(
                777,
                Some(XSubKey::MediaTile(0)),
                scry_core::MediaExpansionMode::Fit,
            );
            tab.stream.set_media_expansion_mode(
                777,
                Some(XSubKey::MediaTile(1)),
                scry_core::MediaExpansionMode::Fit,
            );
        }
        let out = core.on_event(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(scry_core::STREAM_ACTION_NEXT_ATTACHMENT.to_string()),
        );
        let tab = tabs.get(tab_id).expect("tab");
        assert_eq!(tab.stream.sub_focus, Some(XSubKey::MediaTile(1)));
        assert!(
            tab.stream
                .media_expansion_mode(777, Some(&XSubKey::MediaTile(0)))
                .is_expanded(),
            "Cycling `}}` must preserve tile 0's expanded state"
        );
        assert!(
            tab.stream
                .media_expansion_mode(777, Some(&XSubKey::MediaTile(1)))
                .is_expanded(),
            "Tile 1 must remain expanded"
        );
        assert!(
            !out.scroll_intents.is_empty(),
            "Cycling `}}` onto an already-expanded tile must emit a scroll intent"
        );
    }

    fn make_test_workspace(
        core: &XCore,
        entries: &[(TabId, XRoute)],
    ) -> scry_plugin_sdk::ShellWorkspace {
        let mut tree = scry_core::TabTree::new();
        for (idx, (tid, route)) in entries.iter().enumerate() {
            let pr = scry_plugin_sdk::PluginRoute::from_typed(
                X_PLUGIN_ID,
                core.route_meta(route),
                route,
            )
            .expect("plugin route");
            let mut node = scry_core::TabNode::new(
                *tid,
                None,
                route.default_title(),
                scry_core::ShellTabKind::View(pr),
            );
            node.is_private = false;
            tree.nodes.insert(*tid, node);
            tree.root_tabs.push(*tid);
            if idx == 0 {
                tree.active_tab_id = Some(*tid);
            }
        }
        let mut ws = scry_plugin_sdk::ShellWorkspace::new();
        let _ = ws.open_window(
            scry_plugin_sdk::RuntimeWindowId::unique(),
            tree,
            scry_core::WindowGeometry::default(),
            true,
        );
        ws
    }

    #[test]
    fn x_open_focused_author_keybinds_open_foreground_and_background_profile() {
        use scry_plugin_sdk::{MediaStore, PluginTopology, ShellWorkspace};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let ws = ShellWorkspace::new();
        let tab_id: TabId = 101;
        let post = XPost {
            status_id: 9001,
            author: XAuthor {
                name: "Alice".to_string(),
                handle: "alice_dev".to_string(),
                ..Default::default()
            },
            text: "hello".to_string(),
            ..Default::default()
        };
        tabs.entry_or_default(tab_id, false).timeline = Some(TimelineData {
            posts: vec![post],
            ..Default::default()
        });

        let fg = core.on_event(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(ACTION_OPEN_FOCUSED_AUTHOR.to_string()),
        );
        assert!(matches!(
            fg.nav_actions.as_slice(),
            [(
                Some(101),
                NavAction::OpenNew {
                    route: XRoute::UserProfile {
                        handle,
                        tab: UserProfileTab::Posts
                    },
                    ..
                }
            )] if handle == "alice_dev"
        ));

        let bg = core.on_event(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(ACTION_OPEN_FOCUSED_AUTHOR_BACKGROUND.to_string()),
        );
        assert!(matches!(
            bg.nav_actions.as_slice(),
            [(
                Some(101),
                NavAction::OpenBackground {
                    route: XRoute::UserProfile {
                        handle,
                        tab: UserProfileTab::Posts
                    },
                    ..
                }
            )] if handle == "alice_dev"
        ));
    }

    #[test]
    fn x_focus_live_search_keybind_focuses_on_search_and_trends_only() {
        use scry_plugin_sdk::{FocusTarget, MediaStore, PluginInputRole, PluginTopology};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let search_tab: TabId = 201;
        let trends_tab: TabId = 202;
        let home_tab: TabId = 203;
        let ws = make_test_workspace(
            &core,
            &[
            (
                search_tab,
                XRoute::Search {
                    query: "rust".to_string(),
                    tab: SearchTab::Top,
                },
            ),
            (
                trends_tab,
                XRoute::Trends {
                    woeid: 1,
                    explore_tab: None,
                },
            ),
            (
                home_tab,
                XRoute::HomeTimeline {
                    mode: HomeTimelineMode::Following,
                },
            ),
        ],
        );

        for tid in [search_tab, trends_tab] {
            let out = core.on_event(
                PluginUpdateContext {
                    active_tab: Some(tid),
                    ..Default::default()
                },
                PluginStateRef {
                    tabs: &mut tabs,
                    topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tid), &[]),
                    media: &mut media,
                },
                PluginEvent::KeybindAction(ACTION_FOCUS_X_SEARCH.to_string()),
            );
            assert_eq!(
                out.focus_target,
                Some(FocusTarget::PluginInput {
                    role: PluginInputRole::Custom(X_LIVE_SEARCH_INPUT_ROLE),
                    select_all: true,
                })
            );
        }

        let home_out = core.on_event(
            PluginUpdateContext {
                active_tab: Some(home_tab),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(home_tab), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(ACTION_FOCUS_X_SEARCH.to_string()),
        );
        assert_eq!(home_out.focus_target, None);
    }

    #[test]
    fn x_submit_live_search_replaces_on_search_and_opens_new_on_trends() {
        use scry_plugin_sdk::{MediaStore, PluginTopology};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let search_tab: TabId = 301;
        let trends_tab: TabId = 302;
        let ws = make_test_workspace(
            &core,
            &[
            (
                search_tab,
                XRoute::Search {
                    query: "old".to_string(),
                    tab: SearchTab::Latest,
                },
            ),
            (
                trends_tab,
                XRoute::Trends {
                    woeid: 1,
                    explore_tab: None,
                },
            ),
        ],
        );

        // Clearing the draft on Search preserves "" in the toolbar (never snaps back to route query).
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(search_tab), &[]),
                media: &mut media,
            },
            XMessage::SetLiveSearchDraft {
                tab_id: search_tab,
                query: String::new(),
            },
        );
        let search_route = XRoute::Search {
            query: "old".to_string(),
            tab: SearchTab::Latest,
        };
        let cleared_tb = crate::core::page_spec::build_x_toolbar_spec(
            &core,
            search_tab,
            &search_route,
            tabs.get(search_tab),
            false,
            false,
            scry_core::TimestampDisplayMode::default(),
        );
        let cleared_input_val = cleared_tb.right.iter().find_map(|item| match item {
            scry_core::ToolbarItem::FilterInput(f)
                if f.custom_id == Some(X_LIVE_SEARCH_INPUT_ID) =>
            {
                Some(f.value.clone())
            }
            _ => None,
        });
        assert_eq!(
            cleared_input_val.as_deref(),
            Some(""),
            "Clearing live search input must not snap back to route query"
        );

        // Empty/whitespace draft is ignored.
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(search_tab), &[]),
                media: &mut media,
            },
            XMessage::SetLiveSearchDraft {
                tab_id: search_tab,
                query: "   ".to_string(),
            },
        );
        let empty_out = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(search_tab), &[]),
                media: &mut media,
            },
            XMessage::SubmitLiveSearch(search_tab),
        );
        assert!(empty_out.route_updates.is_empty());
        assert!(empty_out.nav_actions.is_empty());

        // On Search route: replaces active tab preserving SearchTab::Latest.
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(search_tab), &[]),
                media: &mut media,
            },
            XMessage::SetLiveSearchDraft {
                tab_id: search_tab,
                query: "  scry browser  ".to_string(),
            },
        );
        let search_out = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(search_tab), &[]),
                media: &mut media,
            },
            XMessage::SubmitLiveSearch(search_tab),
        );
        assert!(matches!(
            search_out.route_updates.as_slice(),
            [scry_plugin_sdk::RouteInPlaceUpdate {
                tab_id,
                route: XRoute::Search {
                    query,
                    tab: SearchTab::Latest
                },
                new_title: Some(_),
                record_history: true,
            }] if *tab_id == search_tab && query == "scry browser"
        ));

        // On Trends route: opens a new child Search(Top) tab.
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(trends_tab), &[]),
                media: &mut media,
            },
            XMessage::SetLiveSearchDraft {
                tab_id: trends_tab,
                query: "rustlang".to_string(),
            },
        );
        let trends_out = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(trends_tab), &[]),
                media: &mut media,
            },
            XMessage::SubmitLiveSearch(trends_tab),
        );
        assert!(matches!(
            trends_out.nav_actions.as_slice(),
            [(
                Some(tid),
                NavAction::OpenNew {
                    route: XRoute::Search {
                        query,
                        tab: SearchTab::Top
                    },
                    ..
                }
            )] if *tid == trends_tab && query == "rustlang"
        ));
    }

    #[test]
    fn x_toggle_filter_author_adds_and_removes_handle_rule_case_insensitively() {
        use scry_plugin_sdk::{MediaStore, PluginTopology, ShellWorkspace};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let ws = ShellWorkspace::new();
        let tab_id: TabId = 55;

        assert!(!core.is_author_filtered("spam_bot"));

        let added = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            XMessage::ToggleFilterAuthor {
                tab_id,
                handle: "@Spam_Bot".to_string(),
            },
        );
        assert!(core.is_author_filtered("spam_bot"));
        assert!(core.is_author_filtered("@SPAM_BOT"));
        assert!(!added.tab_toasts.is_empty());
        assert_eq!(core.settings.filter_rules.len(), 1);
        assert_eq!(core.settings.filter_rules[0].kind, XFilterKind::Handle);
        assert_eq!(
            core.settings.filter_rules[0].action,
            XFilterAction::CollapseStub
        );

        let removed = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            XMessage::ToggleFilterAuthor {
                tab_id,
                handle: "SPAM_BOT".to_string(),
            },
        );
        assert!(!core.is_author_filtered("spam_bot"));
        assert!(!removed.tab_toasts.is_empty());
        assert!(core.settings.filter_rules.is_empty());
    }

    #[test]
    fn x_hint_candidates_include_authors_reposter_quoted_nested_and_trends() {
        use scry_plugin_sdk::{MediaStore, PluginSnapshot, PluginTopology, ShellWorkspace};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let ws = ShellWorkspace::new();
        let tab_id: TabId = 88;
        let route = XRoute::HomeTimeline {
            mode: HomeTimelineMode::Following,
        };
        let quoted = XPost {
            status_id: 2002,
            author: XAuthor {
                name: "Quoter".to_string(),
                handle: "quoted_user".to_string(),
                ..Default::default()
            },
            text: "quoted body".to_string(),
            ..Default::default()
        };
        let root_post = XPost {
            status_id: 1001,
            author: XAuthor {
                name: "Root".to_string(),
                handle: "root_author".to_string(),
                ..Default::default()
            },
            reposted_by: Some(XAuthor {
                name: "Booster".to_string(),
                handle: "reposter_u".to_string(),
                ..Default::default()
            }),
            quoted_post: Some(Box::new(quoted)),
            text: "main post".to_string(),
            ..Default::default()
        };
        let reply_post = XPost {
            status_id: 1002,
            author: XAuthor {
                name: "Replier".to_string(),
                handle: "nested_user".to_string(),
                ..Default::default()
            },
            in_reply_to_status_id: Some(1001),
            text: "reply body".to_string(),
            ..Default::default()
        };
        {
            let tab = tabs.entry_or_default(tab_id, false);
            tab.timeline = Some(TimelineData {
                posts: vec![root_post, reply_post],
                trends: vec![crate::XTrendItem {
                    rank: 1,
                    name: "#RustLang".to_string(),
                    query: "\"#RustLang\"".to_string(),
                    tweet_volume: Some(12_000),
                    domain_context: Some("Technology".to_string()),
                }],
                ..Default::default()
            });
            let _ = tab
                .stream
                .reply_tree
                .toggle_single(XNestedPath::root(1001).as_slice().to_vec(), 1002);
        }

        let snap = PluginSnapshot {
            tabs: &tabs,
            topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
            media: &media,
        };
        let hints = core.collect_visible_hint_targets(tab_id, &route, false, 1200.0, 900.0, snap);
        let ids: Vec<&str> = hints.iter().map(|h| h.id.as_str()).collect();
        assert!(
            ids.contains(&"x:author:1001"),
            "missing root author hint: {ids:?}"
        );
        assert!(
            ids.contains(&"x:reposter:1001"),
            "missing reposter hint: {ids:?}"
        );
        assert!(
            ids.contains(&"x:qauthor:1001"),
            "missing quoted author hint: {ids:?}"
        );
        assert!(
            ids.contains(&"x:nauthor:1001_1002"),
            "missing nested author hint: {ids:?}"
        );
        assert!(
            hints.iter().any(|h| matches!(
                &h.action,
                scry_core::HintTargetAction::PluginAction { target_id, .. }
                    if target_id == "trend:\"#RustLang\""
            )),
            "missing trend hint candidate: {hints:?}"
        );

        let activated = core.activate_hint_target(
            tab_id,
            &route,
            false,
            "trend:\"#RustLang\"",
            scry_core::HintActivationKind::Primary,
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
        );
        assert!(matches!(
            activated.nav_actions.as_slice(),
            [(
                Some(88),
                NavAction::OpenNew {
                    route: XRoute::Search {
                        query,
                        tab: SearchTab::Top
                    },
                    ..
                }
            )] if query == "\"#RustLang\""
        ));
    }

    #[test]
    fn x_birdwatch_pivot_parses_community_note_and_expands_entity_urls() {
        let ep = XEndpoints::default();
        let raw = serde_json::json!({
            "__typename": "TweetWithVisibilityResults",
            "tweet": {
                "__typename": "Tweet",
                "rest_id": "424242",
                "core": {
                    "user_results": {
                        "result": {
                            "rest_id": "99",
                            "legacy": { "name": "Demo", "screen_name": "demo_u" }
                        }
                    }
                },
                "legacy": {
                    "full_text": "Claim text",
                    "created_at": "Thu Dec 25 12:00:00 +0000 2026"
                },
                "birdwatch_pivot": {
                    "shorttitle": "Readers added context",
                    "subtitle": {
                        // Leading spaces + non-BMP emoji (2 UTF-16 code units) before URL:
                        // "  " (2) + "🚨" (2 UTF-16) + " See: " (6) = 10..29
                        "text": "  🚨 See: https://t.co/abc123",
                        "entities": [
                            {
                                "fromIndex": 10,
                                "toIndex": 29,
                                "ref": { "url": "https://example.org/verified-source" }
                            }
                        ]
                    }
                }
            }
        });
        let post = crate::client::conversation::parse_graphql_tweet_node(&raw, &ep, 0)
            .expect("parsed post");
        let note = post.community_note.expect("community_note parsed");
        assert_eq!(note.subtitle, "Readers added context");
        assert_eq!(note.text, "🚨 See: https://example.org/verified-source");
    }

    #[test]
    fn x_show_community_notes_setting_defaults_true_and_toggles() {
        use scry_plugin_sdk::{MediaStore, PluginTopology, ShellWorkspace};

        let mut core = XCore::new();
        assert!(core.settings.show_community_notes);
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let ws = ShellWorkspace::new();
        let out = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::ToggleShowCommunityNotes(false),
        );
        assert!(!core.settings.show_community_notes);
        assert!(out.save_settings);
    }

    #[test]
    fn x_view_post_quotes_keybind_opens_quoted_tweet_id_search() {
        use scry_plugin_sdk::{MediaStore, PluginTopology, ShellWorkspace};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let ws = ShellWorkspace::new();
        let tab_id: TabId = 155;
        tabs.entry_or_default(tab_id, false).timeline = Some(TimelineData {
            posts: vec![XPost {
                status_id: 777888,
                author: XAuthor {
                    name: "Bob".to_string(),
                    handle: "bob".to_string(),
                    ..Default::default()
                },
                text: "hot take".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let out = core.on_event(
            PluginUpdateContext {
                active_tab: Some(tab_id),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(tab_id), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(ACTION_VIEW_POST_QUOTES.to_string()),
        );
        assert!(matches!(
            out.nav_actions.as_slice(),
            [(
                Some(155),
                NavAction::OpenNew {
                    route: XRoute::Search {
                        query,
                        tab: SearchTab::Latest
                    },
                    ..
                }
            )] if query == "quoted_tweet_id:777888"
        ));
    }

    #[test]
    fn x_profile_live_search_prepends_from_handle_without_duplicating_existing_from() {
        use scry_plugin_sdk::{FocusTarget, MediaStore, PluginInputRole, PluginTopology};

        let mut core = XCore::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = MediaStore::new();
        let prof_tab: TabId = 401;
        let ws = make_test_workspace(
            &core,
            &[(
                prof_tab,
                XRoute::UserProfile {
                    handle: "rustlang".to_string(),
                    tab: UserProfileTab::Posts,
                },
            )],
        );

        // Alt+/ focuses the live search input on UserProfile.
        let focus_out = core.on_event(
            PluginUpdateContext {
                active_tab: Some(prof_tab),
                ..Default::default()
            },
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(prof_tab), &[]),
                media: &mut media,
            },
            PluginEvent::KeybindAction(ACTION_FOCUS_X_SEARCH.to_string()),
        );
        assert_eq!(
            focus_out.focus_target,
            Some(FocusTarget::PluginInput {
                role: PluginInputRole::Custom(X_LIVE_SEARCH_INPUT_ROLE),
                select_all: true,
            })
        );

        // Plain query prepends `from:rustlang `.
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(prof_tab), &[]),
                media: &mut media,
            },
            XMessage::SetLiveSearchDraft {
                tab_id: prof_tab,
                query: "async traits".to_string(),
            },
        );
        let out1 = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(prof_tab), &[]),
                media: &mut media,
            },
            XMessage::SubmitLiveSearch(prof_tab),
        );
        assert!(matches!(
            out1.nav_actions.as_slice(),
            [(
                Some(401),
                NavAction::OpenNew {
                    route: XRoute::Search {
                        query,
                        tab: SearchTab::Top
                    },
                    ..
                }
            )] if query == "from:rustlang async traits"
        ));

        // Multi-byte UTF-8 tokens > 5 bytes must never panic.
        assert_eq!(
            build_profile_search_query("rustlang", "日本語 🚀rust"),
            "from:rustlang 日本語 🚀rust"
        );

        // Existing `from:` operator is preserved verbatim without double-prepending.
        let _ = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(prof_tab), &[]),
                media: &mut media,
            },
            XMessage::SetLiveSearchDraft {
                tab_id: prof_tab,
                query: "FROM:other_user cargo".to_string(),
            },
        );
        let out2 = core.update(
            PluginUpdateContext::default(),
            PluginStateRef {
                tabs: &mut tabs,
                topology: PluginTopology::new(&ws, X_PLUGIN_ID, Some(prof_tab), &[]),
                media: &mut media,
            },
            XMessage::SubmitLiveSearch(prof_tab),
        );
        assert!(matches!(
            out2.nav_actions.as_slice(),
            [(
                Some(401),
                NavAction::OpenNew {
                    route: XRoute::Search {
                        query,
                        tab: SearchTab::Top
                    },
                    ..
                }
            )] if query == "FROM:other_user cargo"
        ));
    }
}
