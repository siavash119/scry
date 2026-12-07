mod agent_bridge;
pub mod card_spec;
pub mod composer;
mod containers;
mod media_tasks;
pub mod nested_replies;
mod settings_spec;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use scry_core::{
    ArchiveToggleEffect, AuthRecoveryAction, AuthRecoveryState, CardWidthMode, CookieDomainSpec,
    CustomColors, FeedItem, FullMediaButtonState, InlineNestedAdapter, MediaKey, NavAction,
    NestedPath, NestedStreamCommand, PluginCliSubcommand, PluginKeybindSpec, PluginTabStore,
    STREAM_ACTION_ACTIVATE, STREAM_ACTION_ALIGN_BOTTOM, STREAM_ACTION_ALIGN_TOP,
    STREAM_ACTION_BOTTOM, STREAM_ACTION_CLOSE_NESTED, STREAM_ACTION_COPY_TEXT,
    STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD, STREAM_ACTION_JUMP_TO_NESTED_POST,
    STREAM_ACTION_NEXT, STREAM_ACTION_NEXT_ATTACHMENT, STREAM_ACTION_NEXT_NESTED,
    STREAM_ACTION_OPEN_EXTERNAL_MEDIA, STREAM_ACTION_OPEN_FILE_EXPLORER,
    STREAM_ACTION_OPEN_IN_BROWSER, STREAM_ACTION_OPEN_LIGHTBOX, STREAM_ACTION_PAGE_DOWN,
    STREAM_ACTION_PAGE_UP,
    STREAM_ACTION_PREV, STREAM_ACTION_PREV_ATTACHMENT, STREAM_ACTION_PREV_NESTED,
    STREAM_ACTION_REFRESH, STREAM_ACTION_SAVE_FOCUSED_MEDIA, STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS,
    STREAM_ACTION_SCREENSHOT_SAVE_AS, STREAM_ACTION_SCREENSHOT_SELECTED,
    STREAM_ACTION_SCREENSHOT_STREAM, STREAM_ACTION_SCROLL_DOWN,
    STREAM_ACTION_SCROLL_UP, STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
    STREAM_ACTION_TOGGLE_AUTO_REFRESH, STREAM_ACTION_TOGGLE_INLINE_EXPAND,
    STREAM_ACTION_TOGGLE_MEDIA_ONLY, STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
    STREAM_ACTION_TOGGLE_POST_NESTING, STREAM_ACTION_TOGGLE_SUB_NESTING, STREAM_ACTION_TOP,
    STREAM_ACTION_ZOOM_MEDIA, ScreenshotCaptureScope, ScreenshotFilenameContext, StreamCommand,
    StreamJumpEntry, StreamScrollTarget, TabBadge, TabId, ThreadArchiveState, VirtualStream,
    clamp_stream_item_key,
};
use scry_runtime::{
    AuthRecoveryRequest, ClipboardPayload, ClipboardReadData, CrossUrlMode,
    EndpointRateLimitConfig, EndpointRateLimiter, ExternalMediaPlayer, FileDialogRequest,
    LightboxOriginalFetcher, MediaBytesFetcher, MediaLightboxItem, MediaLightboxRequest,
    PluginContext, PluginCore,
    PluginEvent, PluginHeaderAction, PluginHeaderContext,
    PluginInputEvent, PluginOutcome, PluginPanelAction, PluginRouteMeta, PluginSettingsSection,
    PluginSnapshot, PluginStateRef, PluginSubscriptions, PluginTask, PluginTimerSpec,
    PluginUpdateContext, PreparedStreamScreenshot, RequestPriority, SavedMediaExportRequest,
    ScrollAlignMode, ScrollIntent,
    ScrollOp, ScrollSlot, SearchStatus, SettingsSectionSpec, SettingsStatus, SharedCookieStore,
    StreamScreenshotIntent, StreamScrollerKind, clamp_rolling_age_days, clamp_rolling_size_mib,
    open_ephemeral_media_player_with, open_local_folder, step_rolling_age_days,
    step_rolling_size_mib,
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
    DEFAULT_ROLLING_MAX_AGE_DAYS, DEFAULT_ROLLING_MAX_SIZE_MIB, RetentionPolicy, XStore, XStoreStats,
    fetch_verified_image_bytes, fetch_verified_mp4_bytes, now_unix_secs,
};
use crate::model::timeline::{
    TimelineData, TimelinePage, TrendLocation, TrendsFetchOutcome, UserProfileFetchOutcome,
    XUserProfile, fallback_common_trend_locations, resolve_trend_location,
};

pub use self::composer::{
    ACTION_BOOKMARK_FOCUSED, ACTION_LIKE_FOCUSED, ACTION_QUOTE_FOCUSED, ACTION_REPOST_FOCUSED,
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
pub const ACTION_ACTIVATE_QUOTED: &str = "activate_quoted_post";
pub const ACTION_TOGGLE_HIDE_REPOSTS: &str = "toggle_hide_reposts";
pub const ACTION_TOGGLE_THREAD_MODE: &str = "toggle_thread_mode";
pub const ACTION_PREV_SUBTAB: &str = "prev_subtab";
pub const ACTION_NEXT_SUBTAB: &str = "next_subtab";
pub const ACTION_TOGGLE_LOCATION_PICKER: &str = "toggle_location_picker";
pub const ACTION_TOGGLE_PIN_THREAD: &str = "toggle_pin_thread";
pub const ACTION_OPEN_EXTERNAL_PLAYER: &str = "open_external_player";
pub const ACTION_LOAD_MORE_FOCAL: &str = "load_more_focal";
pub const ACTION_LOAD_MORE_SELECTED: &str = "load_more_selected";
pub const ACTION_TOGGLE_HIDE_BEFORE_OP: &str = "toggle_hide_before_op";

#[derive(Debug, Clone)]
pub struct XStreamProjection {
    pub revision: u64,
    pub items: Arc<[XStreamItem]>,
    pub by_id: Arc<HashMap<u64, XPost>>,
    pub backlinks: Arc<HashMap<u64, Vec<nested_replies::XReplyBacklink>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct XProjectionCacheKey {
    content_rev: u64,
    display_mode: ConversationDisplayMode,
    hide_reposts: bool,
    media_only: bool,
    selected_only: bool,
    selection_hash: u64,
    expanded_stubs_hash: u64,
    settings_filter_hash: u64,
}

#[derive(Debug, Clone)]
struct CachedXProjection {
    key: XProjectionCacheKey,
    projection: XStreamProjection,
}

#[derive(Debug, Clone, Default)]
struct ProjectionCacheState {
    next_rev: u64,
    cached: Option<CachedXProjection>,
}

#[derive(Default)]
struct ProjectionCacheCell(RwLock<ProjectionCacheState>);

impl std::fmt::Debug for ProjectionCacheCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let rev = self.0.read().ok().map(|g| g.next_rev);
        f.debug_struct("ProjectionCacheCell")
            .field("next_rev", &rev)
            .finish()
    }
}

impl Clone for ProjectionCacheCell {
    fn clone(&self) -> Self {
        let state = self
            .0
            .read()
            .ok()
            .map(|g| g.clone())
            .unwrap_or_default();
        Self(RwLock::new(state))
    }
}

impl ProjectionCacheCell {
    fn clear(&self) {
        if let Ok(mut guard) = self.0.write() {
            guard.cached = None;
        }
    }
}

fn hash_u64_set(set: &std::collections::BTreeSet<u64>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    set.len().hash(&mut h);
    for &sid in set {
        sid.hash(&mut h);
    }
    h.finish()
}

fn settings_filter_hash(settings: &XSettings) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    settings.hide_posts_before_op.hash(&mut h);
    settings.filter_rules.hash(&mut h);
    h.finish()
}

#[derive(Debug, Clone)]
pub struct XTabSession {
    display_mode: ConversationDisplayMode,
    thread: Option<ConversationThreadData>,
    timeline: Option<TimelineData>,
    pub user_profile: Option<XUserProfile>,
    pub trend_locations: Vec<TrendLocation>,
    pub location_picker_open: bool,
    pub location_filter_query: String,
    pub archive_state: ThreadArchiveState,
    pub pending_full_media_downloads: usize,
    pub pinned_post_ids: HashSet<u64>,
    pub loading: bool,
    pub loading_more: bool,
    pub expanding_cursors: HashSet<String>,
    pub error_message: Option<String>,
    pub auth_recovery: Option<AuthRecoveryState>,
    pub stream: VirtualStream<XSubKey>,
    pub media_thumbs: HashMap<String, MediaKey>,
    pub media_origs: HashMap<String, MediaKey>,
    pub focal_focused_once: bool,
    pub search_cursor: usize,
    pub search_query: String,
    pub search_highlight_enabled: bool,
    pub pending_repost_confirm: Option<u64>,
    pub pending_delete_confirm: Option<u64>,
    hide_reposts: bool,
    media_only: bool,
    inline_resolved_posts: HashMap<u64, XPost>,
    pub loading_inline_threads: HashSet<u64>,
    pub downloading_player_posts: HashSet<u64>,
    pub is_merged_container: bool,
    pub container_descendants: Vec<(TabId, XRoute)>,
    pub auto_refresh: bool,
    pub initial_seen_seeded: bool,
    pub seen_status_ids: HashSet<u64>,
    pub unread_status_ids: HashSet<u64>,
    pub highlighted_status_ids: HashSet<u64>,
    pub pending_background_poll: bool,
    pub last_refreshed_unix: Option<i64>,
    content_rev: u64,
    projection_cache: ProjectionCacheCell,
}

impl Default for XTabSession {
    fn default() -> Self {
        let mut stream = VirtualStream::new();
        stream.reply_tree =
            scry_core::InlineReplyTree::with_config(MAX_X_NESTED_DEPTH - 1, false, true);
        Self {
            display_mode: ConversationDisplayMode::default(),
            thread: None,
            timeline: None,
            user_profile: None,
            trend_locations: Vec::new(),
            location_picker_open: false,
            location_filter_query: String::new(),
            archive_state: ThreadArchiveState::new(),
            pending_full_media_downloads: 0,
            pinned_post_ids: HashSet::new(),
            loading: false,
            loading_more: false,
            expanding_cursors: HashSet::new(),
            error_message: None,
            auth_recovery: None,
            stream,
            media_thumbs: HashMap::new(),
            media_origs: HashMap::new(),
            focal_focused_once: false,
            search_cursor: 0,
            search_query: String::new(),
            search_highlight_enabled: false,
            pending_repost_confirm: None,
            pending_delete_confirm: None,
            hide_reposts: false,
            media_only: false,
            inline_resolved_posts: HashMap::new(),
            loading_inline_threads: HashSet::new(),
            downloading_player_posts: HashSet::new(),
            is_merged_container: false,
            container_descendants: Vec::new(),
            auto_refresh: false,
            initial_seen_seeded: false,
            seen_status_ids: HashSet::new(),
            unread_status_ids: HashSet::new(),
            highlighted_status_ids: HashSet::new(),
            pending_background_poll: false,
            last_refreshed_unix: None,
            content_rev: 0,
            projection_cache: ProjectionCacheCell::default(),
        }
    }
}

impl XTabSession {
    fn bump_content_revision(&mut self) {
        self.content_rev = self.content_rev.wrapping_add(1);
        self.projection_cache.clear();
    }

    pub fn thread(&self) -> Option<&ConversationThreadData> {
        self.thread.as_ref()
    }

    pub fn timeline(&self) -> Option<&TimelineData> {
        self.timeline.as_ref()
    }

    pub fn display_mode(&self) -> ConversationDisplayMode {
        self.display_mode
    }

    pub fn hide_reposts(&self) -> bool {
        self.hide_reposts
    }

    pub fn media_only(&self) -> bool {
        self.media_only
    }

    pub fn inline_resolved_posts(&self) -> &HashMap<u64, XPost> {
        &self.inline_resolved_posts
    }

    pub fn set_thread(&mut self, thread: Option<ConversationThreadData>) {
        self.thread = thread;
        self.bump_content_revision();
    }

    pub fn has_missing_full_media(&self) -> bool {
        let Some(ref thread) = self.thread else {
            return false;
        };
        for (_, att) in crate::model::store::collect_thread_attachments_with_status(thread) {
            let downloadable = match att.kind {
                XMediaKind::Image => !att.full_urls.is_empty(),
                XMediaKind::Video | XMediaKind::Gif => att.video_mp4_url.is_some(),
            };
            if !downloadable {
                continue;
            }
            let has_disk_orig = self
                .media_origs
                .get(&att.media_id)
                .is_some_and(|k| !k.is_ephemeral());
            if !has_disk_orig {
                return true;
            }
        }
        false
    }

    pub fn is_archived(&self) -> bool {
        self.archive_state.is_archived
    }

    pub fn is_full_media_complete(&self) -> bool {
        self.archive_state
            .full_media_button_state(self.has_missing_full_media())
            == FullMediaButtonState::Complete
    }

    pub fn thread_mut(&mut self) -> Option<&mut ConversationThreadData> {
        if self.thread.is_some() {
            self.bump_content_revision();
        }
        self.thread.as_mut()
    }

    pub fn take_thread(&mut self) -> Option<ConversationThreadData> {
        let taken = self.thread.take();
        if taken.is_some() {
            self.bump_content_revision();
        }
        taken
    }

    pub fn set_timeline(&mut self, timeline: Option<TimelineData>) {
        self.timeline = timeline;
        self.bump_content_revision();
    }

    pub fn timeline_mut(&mut self) -> Option<&mut TimelineData> {
        if self.timeline.is_some() {
            self.bump_content_revision();
        }
        self.timeline.as_mut()
    }

    pub fn set_display_mode(&mut self, mode: ConversationDisplayMode) {
        if self.display_mode != mode {
            self.display_mode = mode;
            self.bump_content_revision();
        }
    }

    pub fn set_hide_reposts(&mut self, hide_reposts: bool) {
        if self.hide_reposts != hide_reposts {
            self.hide_reposts = hide_reposts;
            self.bump_content_revision();
        }
    }

    pub fn set_media_only(&mut self, media_only: bool) {
        if self.media_only != media_only {
            self.media_only = media_only;
            self.bump_content_revision();
        }
    }

    pub fn inline_resolved_posts_mut(&mut self) -> &mut HashMap<u64, XPost> {
        self.bump_content_revision();
        &mut self.inline_resolved_posts
    }

    pub fn insert_inline_resolved_post(&mut self, status_id: u64, post: XPost) {
        self.inline_resolved_posts.insert(status_id, post);
        self.bump_content_revision();
    }

    pub fn clear_inline_resolved_posts(&mut self) {
        if !self.inline_resolved_posts.is_empty() {
            self.inline_resolved_posts.clear();
            self.bump_content_revision();
        }
    }

    fn projection_cache_key(&self, settings: &XSettings) -> XProjectionCacheKey {
        let selected_only = self.stream.is_selected_only();
        XProjectionCacheKey {
            content_rev: self.content_rev,
            display_mode: self.display_mode,
            hide_reposts: self.hide_reposts,
            media_only: self.media_only,
            selected_only,
            selection_hash: if selected_only {
                self.stream.selection.state_hash()
            } else {
                0
            },
            expanded_stubs_hash: hash_u64_set(&self.stream.expanded_filter_stubs),
            settings_filter_hash: settings_filter_hash(settings),
        }
    }

    pub fn projection(&self, settings: &XSettings) -> XStreamProjection {
        let key = self.projection_cache_key(settings);
        if let Ok(guard) = self.projection_cache.0.read()
            && let Some(ref cached) = guard.cached
            && cached.key == key
        {
            return cached.projection.clone();
        }
        let base = self.projected_items_unfiltered_by_selection(settings);
        let items_vec = if !self.stream.is_selected_only() {
            base
        } else {
            base.into_iter()
                .filter(|item| match item {
                    XStreamItem::Post { post, .. }
                    | XStreamItem::CollapsedFilterStub { post, .. } => {
                        self.stream.is_card_selected(post.status_id)
                    }
                    XStreamItem::Trend { .. } => self.stream.is_card_selected(item.stream_key()),
                    XStreamItem::ShowMoreReplies { .. } | XStreamItem::LoadMoreTimeline { .. } => {
                        false
                    }
                })
                .collect()
        };
        let items: Arc<[XStreamItem]> = items_vec.into();
        let (b, bl) =
            nested_replies::build_tab_reply_index_filtered(self, settings.hide_posts_before_op);
        let by_id = Arc::new(b);
        let backlinks = Arc::new(bl);
        if let Ok(mut guard) = self.projection_cache.0.write() {
            if let Some(ref cached) = guard.cached
                && cached.key == key
            {
                return cached.projection.clone();
            }
            guard.next_rev = guard.next_rev.wrapping_add(1);
            let projection = XStreamProjection {
                revision: guard.next_rev,
                items,
                by_id,
                backlinks,
            };
            guard.cached = Some(CachedXProjection {
                key,
                projection: projection.clone(),
            });
            return projection;
        }
        XStreamProjection {
            revision: self.content_rev,
            items,
            by_id,
            backlinks,
        }
    }
    pub fn is_nested_open(&self, parent_path: XNestedPath, target_sid: u64) -> bool {
        self.stream
            .reply_tree
            .contains_edge(parent_path.as_slice(), target_sid)
    }

    pub fn active_tile_for_nested_path(
        &self,
        path: XNestedPath,
        media_tile: Option<u8>,
        media_count: usize,
    ) -> u8 {
        let cap = media_count.min(4);
        if cap == 0 {
            return 0;
        }
        media_tile
            .filter(|&i| usize::from(i) < cap)
            .unwrap_or_else(|| self.stream.active_attachment_at_path(path.as_slice(), cap) as u8)
    }

    pub fn active_tile_for_root_post(&self, status_id: u64, media_count: usize) -> u8 {
        let cap = media_count.min(4);
        if cap == 0 {
            return 0;
        }
        match self.stream.sub_focus {
            Some(XSubKey::MediaTile(i)) if usize::from(i) < cap => i,
            _ => self.stream.active_attachment_at_path(&[status_id], cap) as u8,
        }
    }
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
        for p in self.inline_resolved_posts.values() {
            if p.status_id != 0 && !p.is_tombstone && seen.insert(p.status_id) {
                out.push(p.clone());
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
    pub fn has_more_focal_posts(&self) -> bool {
        if let Some(ref th) = self.thread {
            return th
                .bottom_cursor
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
                || !th.reply_cursors.is_empty();
        }
        if let Some(ref tl) = self.timeline {
            return tl
                .bottom_cursor
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty());
        }
        false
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

    pub fn projected_items_unfiltered_by_selection(&self, settings: &XSettings) -> Vec<XStreamItem> {
        let raw_items = self.projected_items();
        let pre_op_hidden = if settings.hide_posts_before_op {
            self.thread
                .as_ref()
                .map(nested_replies::collect_pre_op_hidden_ids)
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        if !self.hide_reposts
            && !self.media_only
            && pre_op_hidden.is_empty()
            && settings.filter_rules.is_empty()
        {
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
                    if !is_ancestor && !is_focal && pre_op_hidden.contains(&post.status_id) {
                        continue;
                    }
                    if self.hide_reposts && post.reposted_by.is_some() {
                        continue;
                    }
                    if self.media_only && post.media.is_empty() {
                        continue;
                    }
                    match evaluate_filter_rules(&settings.filter_rules, &post) {
                        Some((XFilterAction::Hide, _)) => continue,
                        Some((XFilterAction::CollapseStub, matched_rule_label))
                            if !self.stream.is_filter_stub_expanded(post.status_id) =>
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
                XStreamItem::ShowMoreReplies { cursor_item }
                    if cursor_item
                        .parent_status_id
                        .is_some_and(|pid| pre_op_hidden.contains(&pid)) =>
                {
                    continue;
                }
                other => out.push(other),
            }
        }
        out
    }

    pub fn projected_items_with_settings(&self, settings: &XSettings) -> Arc<[XStreamItem]> {
        self.projection(settings).items
    }

    pub fn has_loaded_content(&self) -> bool {
        self.thread.is_some() || self.timeline.is_some()
    }

    pub fn find_post(&self, status_id: u64) -> Option<&XPost> {
        if let Some(ref th) = self.thread {
            if let Some(p) = th.find_post(status_id) {
                return Some(p);
            }
            for anc in &th.ancestors {
                if let Some(ref qp) = anc.quoted_post
                    && qp.status_id == status_id
                {
                    return Some(qp);
                }
            }
            if let Some(ref fp) = th.focal_post
                && let Some(ref qp) = fp.quoted_post
                && qp.status_id == status_id
            {
                return Some(qp);
            }
            for (rp, _) in &th.replies {
                if let Some(ref qp) = rp.quoted_post
                    && qp.status_id == status_id
                {
                    return Some(qp);
                }
            }
        }
        if let Some(ref tl) = self.timeline {
            if let Some(p) = tl.find_post(status_id) {
                return Some(p);
            }
            for p in &tl.posts {
                if let Some(ref qp) = p.quoted_post
                    && qp.status_id == status_id
                {
                    return Some(qp);
                }
            }
        }
        if let Some(p) = self.inline_resolved_posts.get(&status_id) {
            return Some(p);
        }
        for p in self.inline_resolved_posts.values() {
            if let Some(ref qp) = p.quoted_post
                && qp.status_id == status_id
            {
                return Some(qp);
            }
        }
        None
    }

    pub fn find_post_mut(&mut self, status_id: u64) -> Option<&mut XPost> {
        if let Some(ref mut th) = self.thread
            && let Some(p) = th.find_post_mut(status_id)
        {
            self.content_rev = self.content_rev.wrapping_add(1);
            self.projection_cache.clear();
            return Some(p);
        }
        if let Some(ref mut tl) = self.timeline
            && let Some(p) = tl.posts.iter_mut().find(|p| p.status_id == status_id)
        {
            self.content_rev = self.content_rev.wrapping_add(1);
            self.projection_cache.clear();
            return Some(p);
        }
        if let Some(p) = self.inline_resolved_posts.get_mut(&status_id) {
            self.content_rev = self.content_rev.wrapping_add(1);
            self.projection_cache.clear();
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
        self.inline_resolved_posts.remove(&status_id);
        self.stream
            .reply_tree
            .retain_edges(|p, sid| sid != status_id && !p.contains(&status_id));
        if self.stream.selection.selected_keys.remove(&status_id)
            && self.stream.selection.selected_keys.is_empty()
        {
            self.stream.selection.selected_only = false;
        }
        self.bump_content_revision();
    }
}

/// Toolkit-free offscreen capture snapshot for an [`XCore`] stream or CLI screenshot job.
#[derive(Debug, Clone)]
pub struct XScreenshotJob {
    pub tab_id: TabId,
    pub tab_state: XTabSession,
    pub captured_items: Vec<XStreamItem>,
    pub settings: XSettings,
    pub own_author_ids: HashSet<String>,
    pub is_private: bool,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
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
    SetCardWidthMode(CardWidthMode),
    SetMaxCardWidthInput(String),
    CommitMaxCardWidthInput,
    StepMaxCardWidth(i32),
    SetMaxCardWidth(u32),
    ToggleBlurSensitive(bool),
    ToggleEnforceRateLimits(bool),
    SettingsImportBrowserCookies,
    TogglePinThread(TabId),
    ArchiveThreadFullMedia(TabId),
    TogglePinPost {
        tab_id: TabId,
        status_id: u64,
    },
    ToggleArchiveInheritGlobal(bool),
    ToggleArchiveFullMediaByDefault(bool),
    SetRetentionPolicy(RetentionPolicy),
    StepRollingMaxAgeDays(i32),
    SetRollingMaxAgeDaysInput(String),
    CommitRollingMaxAgeDaysInput,
    ResetRollingMaxAgeDays,
    StepRollingMaxSizeMib(i32),
    SetRollingMaxSizeMibInput(String),
    CommitRollingMaxSizeMibInput,
    ResetRollingMaxSizeMib,
    SettingsPruneRollingCacheNow,
    StoreStatsLoaded(XStoreStats),
    RollingCachePruned(Result<XStoreStats, String>),
    ConversationPersisted {
        tab_id: TabId,
        status_id: u64,
        merged_thread: Box<ConversationThreadData>,
        cached_thumbs: HashMap<String, MediaKey>,
        cached_origs: HashMap<String, MediaKey>,
        pinned_post_ids: HashSet<u64>,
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
    pub endpoints: XEndpoints,
    pub cookie_store: XCookieStore,
    pub ops_registry: GraphQlOpsRegistry,
    pub rate_limiter: EndpointRateLimiter,
    pub client: XClient,
    pub store: Option<XStore>,
    pub cached_store_stats: XStoreStats,
    pub media_store: Option<scry_runtime::MediaStore>,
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
    pub rolling_max_age_days_draft: String,
    pub rolling_max_size_mib_draft: String,
    pub auto_refresh_interval_secs_draft: String,
    pub auto_refresh_stale_pages_mins_draft: String,
    pub max_card_width_draft: String,
    pub default_trend_location_draft: String,
    pub pinned_archive_dir_draft: String,
    pub rolling_cache_dir_draft: String,
    pub archive_naming_draft: XArchiveNamingConfig,
    pub opened_folders: Vec<PathBuf>,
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

fn scroll_intent_from_target(
    tab_id: TabId,
    items: &[XStreamItem],
    target: StreamScrollTarget<XSubKey>,
) -> Option<ScrollIntent> {
    let key_at = |idx: usize| -> Option<u64> { items.get(idx).map(XStreamItem::stream_key) };
    let sub_path_of = |sub: Option<XSubKey>| -> Option<Vec<u64>> {
        match sub {
            Some(XSubKey::NestedPost { path, .. }) if path.len >= 2 => {
                Some(path.as_slice().to_vec())
            }
            _ => None,
        }
    };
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
        StreamScrollTarget::FocusStep {
            index,
            sub_key,
            is_down,
        } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: sub_path_of(sub_key),
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
        }),
        StreamScrollTarget::FocusBody {
            index,
            sub_key,
            is_down,
        } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: sub_path_of(sub_key),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
        }),
        StreamScrollTarget::AlignEdge {
            index,
            sub_key,
            align_top,
        } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: sub_path_of(sub_key),
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
        }),
        StreamScrollTarget::AlignBody {
            index,
            sub_key,
            align_top,
        } => Some(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: key_at(index)?,
                sub_path: sub_path_of(sub_key),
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
            global_archive: scry_core::ArchiveSettings::default(),
            endpoints,
            cookie_store,
            ops_registry,
            rate_limiter,
            client,
            store: None,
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
            rolling_max_age_days_draft: DEFAULT_ROLLING_MAX_AGE_DAYS.to_string(),
            rolling_max_size_mib_draft: DEFAULT_ROLLING_MAX_SIZE_MIB.to_string(),
            auto_refresh_interval_secs_draft: DEFAULT_AUTO_REFRESH_INTERVAL_SECS.to_string(),
            auto_refresh_stale_pages_mins_draft: DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS.to_string(),
            max_card_width_draft: scry_core::DEFAULT_CARD_MAX_WIDTH.to_string(),
            default_trend_location_draft: "Worldwide".to_string(),
            pinned_archive_dir_draft: String::new(),
            rolling_cache_dir_draft: String::new(),
            archive_naming_draft: XArchiveNamingConfig::default(),
            opened_folders: Vec::new(),
            merged_newest_first: true,
        }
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
                .store
                .as_ref()
                .is_some_and(|s| s.is_thread_pinned(*status_id).unwrap_or(false));
            if tab_is_archived || store_pinned {
                if let Some(ref store) = self.store
                    && let Some(dir) = store.pinned_thread_archive_dir(*status_id)
                {
                    return dir;
                }
                return self.effective_pinned_archive_dir();
            }
            if let Some(ref store) = self.store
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
                let ti = tab.active_tile_for_nested_path(path, media_tile, post.media.len());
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
                let ti = tab.active_tile_for_root_post(post.status_id, post.media.len());
                Some((post.status_id, usize::from(ti)))
            }
        }
    }

    pub fn effective_archive_settings(&self) -> scry_core::ArchiveSettings {
        self.settings.effective_archive_settings(self.global_archive)
    }

    fn ensure_custom_archive_override(&mut self) -> &mut scry_core::ArchiveSettings {
        if self.settings.archive_override.inherit_global {
            self.settings.archive_override =
                scry_core::PluginArchiveOverride::custom(self.global_archive);
        }
        &mut self.settings.archive_override.settings
    }

    pub(crate) fn sync_storage_and_stepper_drafts(&mut self) {
        let eff_arch = self.effective_archive_settings();
        self.rolling_max_age_days_draft = eff_arch.rolling_max_age_days.to_string();
        self.rolling_max_size_mib_draft = eff_arch.rolling_max_size_mib.to_string();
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
        self.store = self
            .data_dir
            .as_ref()
            .map(|d| XStore::from_settings_with_rolling_dir(d, &default_rolling, &self.settings));
    }

    pub(crate) fn spawn_store_stats_refresh(&self) -> PluginTask<XMessage> {
        let Some(store) = self.store.clone() else {
            return PluginTask::none();
        };
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || store.stats().unwrap_or_default())
                .await
                .unwrap_or_default();
            XMessage::StoreStatsLoaded(stats)
        })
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
        self.client = XClient::new(
            self.endpoints.clone(),
            self.cookie_store.clone(),
            self.ops_registry.clone(),
            self.rate_limiter.clone(),
        );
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
        // Offline-first hydration from isolated SQLite WAL store (`x_store.db`) for normal tabs
        let mut hydrated_cached_at: Option<i64> = None;
        if !is_private
            && let XRoute::ConversationThread { status_id, .. } = route
            && tab.thread.is_none()
            && let Some(ref store) = self.store
            && let Ok(Some(cached)) = store.load_thread(*status_id)
        {
            hydrated_cached_at = cached.is_full_thread.then_some(cached.cached_at_unix);
            if cached.is_full_thread {
                tab.last_refreshed_unix = Some(cached.cached_at_unix);
            }
            tab.archive_state.is_archived = cached.pinned;
            tab.archive_state.is_full_media_archived = cached.full_media_archived;
            if cached.pinned {
                for p in cached.thread.ancestors.iter().chain(cached.thread.focal_post.iter()).chain(cached.thread.replies.iter().map(|(r, _)| r)) {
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
        } else if !is_private
            && let Some(feed_key) = feed_cache_key_for_route(route)
            && tab.timeline().is_none()
            && let Some(ref store) = self.store
            && let Ok(Some(cached_feed)) = store.load_feed_view(&feed_key)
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

        if !force_remote
            && let Some(cached_at_unix) = hydrated_cached_at
            && !scry_runtime::is_cache_stale(
                cached_at_unix,
                self.settings.auto_refresh_stale_pages_mins,
                chrono::Utc::now().timestamp(),
            )
        {
            tab.loading = false;
            tab.pending_background_poll = false;
            return PluginTask::none();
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

    pub fn matching_indices_for_tab(&self, tab: &XTabSession, query: &str) -> Vec<usize> {
        let matcher = scry_runtime::CompiledTextMatcher::compile_search(query);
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

    fn handle_media_tile_activation(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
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

        let tile_sub = XSubKey::MediaTile(tile_idx);
        if post.possibly_sensitive
            && blur_pref
            && !tab.stream.is_sensitive_revealed(status_id, Some(&tile_sub))
        {
            tab.stream.reveal_sensitive_media(status_id, Some(tile_sub));
            return PluginOutcome::none();
        }

        match att.kind {
            XMediaKind::Video | XMediaKind::Gif => {
                self.initiate_post_or_media_playback(
                    tab_id,
                    post,
                    Some(usize::from(tile_idx)),
                    state,
                )
            }
            XMediaKind::Image => {
                let pinned = tab.is_archived();
                let persist =
                    pinned || self.effective_archive_settings().retention_policy.persists_unpinned();
                let sub = XSubKey::MediaTile(tile_idx);
                let _ = tab
                    .stream
                    .set_active_attachment_at_path(vec![status_id], usize::from(tile_idx));
                let _ = tab.stream.set_focus(post_idx, Some(sub));
                let is_expanded = tab
                    .stream
                    .toggle_media_expanded(clamp_stream_item_key(status_id), Some(sub));
                if !is_expanded {
                    tab.stream.set_media_expansion_mode(
                        clamp_stream_item_key(status_id),
                        Some(sub),
                        scry_core::MediaExpansionMode::Thumbnail,
                    );
                }
                let existing_orig = tab.media_origs.get(&att.media_id).cloned();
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
                        item_key: clamp_stream_item_key(status_id),
                        sub_path: Some(vec![u64::from(tile_idx)]),
                        slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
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

    fn build_lightbox_request(
        &self,
        tab: &XTabSession,
        is_private: bool,
    ) -> Option<MediaLightboxRequest> {
        let items_projected = self.projected_items_for_tab(tab);

        // Determine focused post & active attachment tile (nested reply takes precedence over root).
        let focused_nested = match tab.stream.sub_focus {
            Some(XSubKey::NestedPost { path, media_tile }) => {
                let count = tab.find_post(path.leaf_id()).map_or(1, |p| p.media.len());
                let ti = usize::from(tab.active_tile_for_nested_path(path, media_tile, count));
                Some((path.leaf_id(), ti))
            }
            _ => None,
        };
        let focused_root = if focused_nested.is_none() {
            items_projected
                .get(tab.stream.focused_idx)
                .and_then(|item| match item {
                    XStreamItem::Post { post, .. } => {
                        let ti = usize::from(
                            tab.active_tile_for_root_post(post.status_id, post.media.len()),
                        );
                        Some((tab.stream.focused_idx, ti))
                    }
                    _ => None,
                })
        } else {
            None
        };

        let mut lb_items: Vec<MediaLightboxItem> = Vec::new();
        let mut initial_index = 0usize;

        let mut push_post_media =
            |post: &XPost, is_focused_post: bool, focused_tile: usize| -> bool {
                let mut matched = false;
                let clamped_tile = focused_tile.min(post.media.len().saturating_sub(1));
                for (att_i, att) in post.media.iter().enumerate() {
                    let tk = tab.media_thumbs.get(&att.media_id).cloned();
                    let fk = tab
                        .media_origs
                        .get(&att.media_id)
                        .filter(|k| {
                            !k.is_ephemeral()
                                || self
                                    .media_store
                                    .as_ref()
                                    .is_none_or(|ms| ms.has_private_bytes(k))
                        })
                        .cloned();
                    let kind = card_spec::to_core_tile_kind(att.kind);
                    let (media_key, original_fetcher) = if let Some(full_key) = fk {
                        (full_key, None)
                    } else if kind != scry_core::CardMediaTileKind::Video
                        && let Some(orig_url) =
                            att.full_urls.first().filter(|u| !u.trim().is_empty())
                    {
                        let client = self.client.clone();
                        let urls = att.full_urls.clone();
                        let fetcher = LightboxOriginalFetcher::new(move || {
                            let client = client.clone();
                            let urls = urls.clone();
                            async move {
                                crate::model::store::fetch_verified_image_bytes(
                                    &client,
                                    &urls,
                                    RequestPriority::Interactive,
                                )
                                .await
                                .map(|(bytes, _)| bytes)
                                .ok_or_else(|| "Failed to fetch original media".to_string())
                            }
                        });
                        (
                            MediaKey::Ephemeral(format!("lightbox:x:{orig_url}")),
                            Some(fetcher),
                        )
                    } else if let Some(thumb_key) = tk.clone() {
                        (thumb_key, None)
                    } else {
                        continue;
                    };
                    if is_focused_post && att_i == clamped_tile {
                        initial_index = lb_items.len();
                        matched = true;
                    }
                    let ext = match kind {
                        scry_core::CardMediaTileKind::Video => "mp4",
                        scry_core::CardMediaTileKind::Gif => "gif",
                        scry_core::CardMediaTileKind::Image => "jpg",
                    };
                    let handle = post.author.handle.trim_start_matches('@');
                    let suggested_filename = if handle.is_empty() {
                        format!("x_{}_{}.{}", post.status_id, att_i + 1, ext)
                    } else {
                        format!("{}_{}_{}.{}", handle, post.status_id, att_i + 1, ext)
                    };
                    let title = if !post.author.name.trim().is_empty() {
                        format!("{} (@{})", post.author.name.trim(), handle)
                    } else if !handle.is_empty() {
                        format!("@{handle}")
                    } else {
                        format!("Post {}", post.status_id)
                    };
                    let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                    let subtitle = match dims {
                        Some((w, h)) => format!("@{handle} · {w}×{h}"),
                        None => format!("@{handle} · {}", post.status_id),
                    };
                    let external_url = att
                        .video_mp4_url
                        .clone()
                        .or_else(|| att.full_urls.first().cloned())
                        .or_else(|| (!att.thumb_url.is_empty()).then(|| att.thumb_url.clone()));
                    lb_items.push(MediaLightboxItem {
                        media_key,
                        fallback_thumbnail: tk,
                        kind,
                        title,
                        subtitle,
                        suggested_filename,
                        external_url,
                        natural_dims: dims,
                        original_fetcher,
                    });
                }
                matched
            };

        let mut matched_focus = false;
        for (item_i, item) in items_projected.iter().enumerate() {
            if let XStreamItem::Post { post, .. } = item {
                let (is_focused, focused_tile) = if let Some((sid, ti)) = focused_nested {
                    (post.status_id == sid, ti)
                } else if let Some((fi, ti)) = focused_root {
                    (item_i == fi, ti)
                } else {
                    (false, 0)
                };
                if push_post_media(post, is_focused, focused_tile) {
                    matched_focus = true;
                }
            }
        }

        if !matched_focus
            && let Some((sid, ti)) = focused_nested
            && let Some(nested_post) = tab.find_post(sid)
        {
            let _ = push_post_media(nested_post, true, ti);
        }

        if lb_items.is_empty() {
            return None;
        }
        Some(MediaLightboxRequest {
            items: lb_items,
            initial_index,
            is_private,
        })
    }

    fn handle_media_zoom_toggle(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let pinned = tab.is_archived();
        let persist =
            pinned || self.effective_archive_settings().retention_policy.persists_unpinned();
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
        let _ = tab
            .stream
            .set_active_attachment_at_path(vec![status_id], usize::from(tile_idx));
        let mode = tab
            .stream
            .toggle_media_zoom(clamp_stream_item_key(status_id), Some(sub));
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
                item_key: clamp_stream_item_key(status_id),
                sub_path: Some(vec![u64::from(tile_idx)]),
                slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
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

    fn sync_attachment_expansion_residency(
        media: &scry_runtime::MediaStore,
        tab_id: TabId,
        existing_orig_key: Option<&MediaKey>,
        is_expanded: bool,
    ) -> bool {
        let orig_valid =
            existing_orig_key.is_some_and(|k| !k.is_ephemeral() || media.has_private_bytes(k));
        if let Some(ok) = existing_orig_key {
            if is_expanded {
                media.pin_tab_expanded(tab_id, ok);
            } else {
                media.notify_media_collapsed(Some(tab_id), ok);
            }
        }
        is_expanded && !orig_valid
    }

    fn rehydrate_evicted_expanded_originals(
        &self,
        tab_id: TabId,
        is_priv: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginTask<XMessage> {
        let media_ref = state.media.shallow_static_clone();
        let Some(tab) = state.tab(tab_id) else {
            return PluginTask::none();
        };
        if tab.stream.expanded_media.is_empty() {
            return PluginTask::none();
        }
        let pinned = tab.is_archived();
        let persist =
            pinned || self.effective_archive_settings().retention_policy.persists_unpinned();
        let mut scheduled_ids = HashSet::new();
        let mut tasks = Vec::new();
        for sk in &tab.stream.expanded_media {
            let (owner_sid, tile_idx) = match sk.sub_key {
                Some(XSubKey::NestedPost { path, media_tile }) => {
                    (path.leaf_id(), media_tile.unwrap_or(0))
                }
                Some(XSubKey::MediaTile(i)) => (sk.item_key, i),
                Some(XSubKey::QuotedPost(_)) => continue,
                None => (sk.item_key, 0),
            };
            let Some(post) = tab.find_post(owner_sid) else {
                continue;
            };
            let Some(att) = post.media.get(usize::from(tile_idx)) else {
                continue;
            };
            if !matches!(att.kind, XMediaKind::Image) {
                continue;
            }
            let need_orig = Self::sync_attachment_expansion_residency(
                &media_ref,
                tab_id,
                tab.media_origs.get(&att.media_id),
                true,
            );
            if need_orig && scheduled_ids.insert(att.media_id.clone()) {
                tasks.push(self.spawn_orig_download(
                    tab_id, owner_sid, att, persist, pinned, is_priv,
                ));
            }
        }
        PluginTask::batch(tasks)
    }

    fn build_media_player(&self) -> ExternalMediaPlayer {
        let cmd = self.external_player_command.trim();
        if cmd.is_empty() {
            ExternalMediaPlayer::new()
        } else {
            ExternalMediaPlayer::with_command(cmd)
        }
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
            att.video_mp4_url
                .clone()
                .or_else(|| {
                    (!self.settings.prefer_status_url_for_player)
                        .then(|| att.full_urls.first().cloned())
                        .flatten()
                })
                .unwrap_or_else(|| canonical_url.clone())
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
        let store_opt = self.store.clone();
        let retention = self.effective_archive_settings().retention_policy;
        let media_id = chosen_att
            .as_ref()
            .map(|a| a.media_id.clone())
            .unwrap_or_else(|| format!("ytdlp_{}", post.status_id));
        let fallback_url = direct_media_or_post_url;
        let post_status_id = post.status_id;

        PluginOutcome::from_task(PluginTask::future(async move {
            let post_url_for_ytdlp = canonical_url.clone();
            let ytdlp_res = tokio::task::spawn_blocking(move || {
                scry_runtime::download_with_yt_dlp_blocking(
                    &yt_dlp_cmd,
                    &post_url_for_ytdlp,
                    tile_idx,
                    netscape_cookies.as_deref(),
                    ua.as_deref(),
                    data_dir.as_deref(),
                    is_private,
                    sandboxed,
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
                    && let Some(ref store) = store_opt
                {
                    let now = now_unix_secs();
                    let _ = store.ingest_posts(
                        std::slice::from_ref(&post),
                        retention,
                        post_pinned,
                        now,
                    );
                    if let Ok(disk_path) = store.write_orig_bytes(
                        post_status_id,
                        &media_id,
                        &suffix,
                        &bytes,
                        post_pinned,
                        now,
                    ) {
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
        match att.kind {
            XMediaKind::Video | XMediaKind::Gif => {
                self.initiate_post_or_media_playback(
                    tab_id,
                    post,
                    Some(usize::from(tile_idx)),
                    state,
                )
            }
            XMediaKind::Image => {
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
                let existing_orig = tab.media_origs.get(&att.media_id).cloned();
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
        }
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
        if !matches!(att.kind, XMediaKind::Image) {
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
                .filter(|(_, m)| matches!(m.kind, XMediaKind::Image))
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
                    tab.media_origs.get(&att.media_id),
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
            .filter(|(_, m)| matches!(m.kind, XMediaKind::Image))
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
                tab.media_origs.get(&att.media_id),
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
                    if matches!(att.kind, XMediaKind::Image) {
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
                            if matches!(att.kind, XMediaKind::Image) {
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
                tab.media_origs.get(&att.media_id),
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
        let is_priv = state.is_tab_private(tab_id);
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
            let Some(post) = tab.find_post(path.leaf_id()).cloned() else {
                return PluginOutcome::none();
            };
            let count = post.media.len().min(4);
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
            let leaf_sid = path.leaf_id();
            let any_was_expanded = (0..count).any(|i| {
                tab.stream
                    .media_expansion_mode(
                        root_id,
                        Some(&XSubKey::NestedPost {
                            path,
                            media_tile: Some(i as u8),
                        }),
                    )
                    .is_expanded()
            });
            tab.stream.sub_focus = Some(XSubKey::NestedPost {
                path,
                media_tile: Some(next_u8),
            });
            let mut need_orig_att: Option<(u64, XMediaAttachment)> = None;
            let mut now_expanded = false;
            if any_was_expanded {
                for i in 0..count {
                    let m = if i == next_tile && matches!(post.media[i].kind, XMediaKind::Image) {
                        now_expanded = true;
                        scry_core::MediaExpansionMode::Fit
                    } else {
                        scry_core::MediaExpansionMode::Thumbnail
                    };
                    tab.stream.set_media_expansion_mode(
                        clamp_stream_item_key(root_id),
                        Some(XSubKey::NestedPost {
                            path,
                            media_tile: Some(i as u8),
                        }),
                        m,
                    );
                }
                if matches!(post.media[next_tile].kind, XMediaKind::Image)
                    && !tab.media_origs.contains_key(&post.media[next_tile].media_id)
                {
                    need_orig_att = Some((leaf_sid, post.media[next_tile].clone()));
                }
            }
            let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: clamp_stream_item_key(root_id),
                    sub_path: Some(path.as_slice().to_vec()),
                    slot: ScrollSlot::for_media_attachment(next_tile),
                    mode: if now_expanded {
                        ScrollAlignMode::ExpandedMedia {
                            is_expanded: true,
                            is_selected: true,
                        }
                    } else {
                        ScrollAlignMode::FocusStep { is_down: forward }
                    },
                },
            });
            if let Some((owner_sid, att)) = need_orig_att {
                out = out.with_task(self.spawn_orig_download(
                    tab_id, owner_sid, &att, persist, pinned, is_priv,
                ));
            }
            return out;
        }

        let items = tab.projected_items_with_settings(&settings_snap);
        let Some(XStreamItem::Post { post, .. }) = items.get(tab.stream.focused_idx).cloned() else {
            return PluginOutcome::none();
        };
        let count = post.media.len().min(4);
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

        let any_was_expanded = (0..count).any(|i| {
            tab.stream
                .media_expansion_mode(post.status_id, Some(&XSubKey::MediaTile(i as u8)))
                .is_expanded()
        });
        tab.stream.sub_focus = Some(next_sub);
        let mut need_orig_att: Option<(u64, XMediaAttachment)> = None;
        let mut now_expanded = false;
        if any_was_expanded {
            for i in 0..count {
                let m = if i == next_tile && matches!(post.media[i].kind, XMediaKind::Image) {
                    now_expanded = true;
                    scry_core::MediaExpansionMode::Fit
                } else {
                    scry_core::MediaExpansionMode::Thumbnail
                };
                tab.stream.set_media_expansion_mode(
                    clamp_stream_item_key(post.status_id),
                    Some(XSubKey::MediaTile(i as u8)),
                    m,
                );
            }
            if matches!(post.media[next_tile].kind, XMediaKind::Image)
                && !tab.media_origs.contains_key(&post.media[next_tile].media_id)
            {
                need_orig_att = Some((post.status_id, post.media[next_tile].clone()));
            }
        }

        let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: clamp_stream_item_key(post.status_id),
                sub_path: Some(vec![u64::from(next_u8)]),
                slot: ScrollSlot::for_media_attachment(next_tile),
                mode: if now_expanded {
                    ScrollAlignMode::ExpandedMedia {
                        is_expanded: true,
                        is_selected: true,
                    }
                } else {
                    ScrollAlignMode::FocusStep { is_down: forward }
                },
            },
        });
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
        state: PluginStateRef<'_, XRoute, XTabSession>,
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
    type TabState = XTabSession;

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
        precompile_filter_rules(&settings.filter_rules);
        self.settings = settings;
        self.sync_filter_rules_text();
        self.data_dir = Some(ctx.plugin_data_dir.clone());
        self.default_rolling_cache_dir = Some(ctx.rolling_cache_dir.clone());
        self.saved_media_dir = ctx.saved_media_dir.clone();
        self.default_saved_media_dir = Some(ctx.saved_media_dir.clone());
        self.sync_storage_and_stepper_drafts();
        self.rebuild_store();
        self.is_sandboxed = ctx.is_sandboxed;
        self.external_player_command = ctx.external_player_command.clone();
        self.yt_dlp_command = ctx.yt_dlp_command.clone();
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
        self.rate_limiter
            .set_enforce_rate_limits(settings.enforce_rate_limits);
        precompile_filter_rules(&settings.filter_rules);
        self.settings = settings;
        self.sync_filter_rules_text();
        self.sync_storage_and_stepper_drafts();
        self.rebuild_store();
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

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn legacy_shared_keybind_migrations(&self) -> &'static [(&'static str, &'static str)] {
        &[
            (STREAM_ACTION_NEXT, STREAM_ACTION_NEXT),
            (STREAM_ACTION_PREV, STREAM_ACTION_PREV),
            ("scroll_top", STREAM_ACTION_TOP),
            (STREAM_ACTION_TOP, STREAM_ACTION_TOP),
            ("scroll_bottom", STREAM_ACTION_BOTTOM),
            (STREAM_ACTION_BOTTOM, STREAM_ACTION_BOTTOM),
            (STREAM_ACTION_ALIGN_TOP, STREAM_ACTION_ALIGN_TOP),
            (STREAM_ACTION_ALIGN_BOTTOM, STREAM_ACTION_ALIGN_BOTTOM),
            (STREAM_ACTION_SCROLL_UP, STREAM_ACTION_SCROLL_UP),
            (STREAM_ACTION_SCROLL_DOWN, STREAM_ACTION_SCROLL_DOWN),
            (STREAM_ACTION_PAGE_UP, STREAM_ACTION_PAGE_UP),
            (STREAM_ACTION_PAGE_DOWN, STREAM_ACTION_PAGE_DOWN),
            (STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_BACK),
            (STREAM_ACTION_JUMP_FORWARD, STREAM_ACTION_JUMP_FORWARD),
            (
                STREAM_ACTION_TOGGLE_POST_NESTING,
                STREAM_ACTION_TOGGLE_POST_NESTING,
            ),
            (
                STREAM_ACTION_TOGGLE_SUB_NESTING,
                STREAM_ACTION_TOGGLE_SUB_NESTING,
            ),
            (STREAM_ACTION_NEXT_NESTED, STREAM_ACTION_NEXT_NESTED),
            (STREAM_ACTION_PREV_NESTED, STREAM_ACTION_PREV_NESTED),
            (STREAM_ACTION_CLOSE_NESTED, STREAM_ACTION_CLOSE_NESTED),
            (
                STREAM_ACTION_JUMP_TO_NESTED_POST,
                STREAM_ACTION_JUMP_TO_NESTED_POST,
            ),
            (STREAM_ACTION_ACTIVATE, STREAM_ACTION_ACTIVATE),
            (
                STREAM_ACTION_TOGGLE_INLINE_EXPAND,
                STREAM_ACTION_TOGGLE_INLINE_EXPAND,
            ),
            (
                STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
                STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
            ),
            (
                STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
                STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
            ),
            (STREAM_ACTION_ZOOM_MEDIA, STREAM_ACTION_ZOOM_MEDIA),
            (STREAM_ACTION_OPEN_LIGHTBOX, STREAM_ACTION_OPEN_LIGHTBOX),
            (ACTION_MEDIA_TILE_PREV, STREAM_ACTION_PREV_ATTACHMENT),
            (STREAM_ACTION_PREV_ATTACHMENT, STREAM_ACTION_PREV_ATTACHMENT),
            (ACTION_MEDIA_TILE_NEXT, STREAM_ACTION_NEXT_ATTACHMENT),
            (STREAM_ACTION_NEXT_ATTACHMENT, STREAM_ACTION_NEXT_ATTACHMENT),
            (
                ACTION_OPEN_EXTERNAL_PLAYER,
                STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
            ),
            (
                STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
                STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
            ),
            (STREAM_ACTION_OPEN_IN_BROWSER, STREAM_ACTION_OPEN_IN_BROWSER),
            ("refresh_stream", STREAM_ACTION_REFRESH),
            (STREAM_ACTION_REFRESH, STREAM_ACTION_REFRESH),
            (
                STREAM_ACTION_TOGGLE_AUTO_REFRESH,
                STREAM_ACTION_TOGGLE_AUTO_REFRESH,
            ),
            (
                STREAM_ACTION_TOGGLE_MEDIA_ONLY,
                STREAM_ACTION_TOGGLE_MEDIA_ONLY,
            ),
            (STREAM_ACTION_COPY_TEXT, STREAM_ACTION_COPY_TEXT),
            ("delete_focused_post", scry_core::STREAM_ACTION_DELETE_POST),
            (
                scry_core::STREAM_ACTION_DELETE_POST,
                scry_core::STREAM_ACTION_DELETE_POST,
            ),
            (
                scry_core::STREAM_ACTION_OPEN_COMPOSER,
                scry_core::STREAM_ACTION_OPEN_COMPOSER,
            ),
            ("reply_focused_post", scry_core::STREAM_ACTION_REPLY_POST),
            (
                scry_core::STREAM_ACTION_REPLY_POST,
                scry_core::STREAM_ACTION_REPLY_POST,
            ),
            (
                "submit_composer",
                scry_core::STREAM_ACTION_SUBMIT_COMPOSER,
            ),
            (
                scry_core::STREAM_ACTION_SUBMIT_COMPOSER,
                scry_core::STREAM_ACTION_SUBMIT_COMPOSER,
            ),
            (
                scry_core::STREAM_ACTION_PASTE_COMPOSER,
                scry_core::STREAM_ACTION_PASTE_COMPOSER,
            ),
            (
                scry_core::STREAM_ACTION_ATTACH_COMPOSER,
                scry_core::STREAM_ACTION_ATTACH_COMPOSER,
            ),
            (
                ACTION_TOGGLE_PIN_THREAD,
                scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
            ),
            (
                scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
                scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
            ),
            (
                scry_core::STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
                scry_core::STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
            ),
        ]
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        const CAT: Option<&str> = Some("X Stream & Media");
        let mut specs = vec![
            PluginKeybindSpec::tab(ACTION_MEDIA_TILE_1, "Expand Media Tile 1", ["1"], CAT),
            PluginKeybindSpec::tab(ACTION_MEDIA_TILE_2, "Expand Media Tile 2", ["2"], CAT),
            PluginKeybindSpec::tab(ACTION_MEDIA_TILE_3, "Expand Media Tile 3", ["3"], CAT),
            PluginKeybindSpec::tab(ACTION_MEDIA_TILE_4, "Expand Media Tile 4", ["4"], CAT),
            PluginKeybindSpec::tab(
                ACTION_ACTIVATE_QUOTED,
                "Jump to or Open Focused Quoted Post",
                ["Alt+q"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_HIDE_REPOSTS,
                "Toggle Hide Reposts on Tab",
                ["H"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_HIDE_BEFORE_OP,
                "Toggle Hide Posts Written Before OP (Ads)",
                ["B"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_THREAD_MODE,
                "Toggle Threaded / Flat Chronological View",
                ["v"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_LOAD_MORE_FOCAL,
                "Load More Posts for Focal Post / Feed",
                ["m"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_LOAD_MORE_SELECTED,
                "Load More Replies for Selected Post",
                ["M"],
                CAT,
            ),
            PluginKeybindSpec::tab(ACTION_PREV_SUBTAB, "Previous Route Sub-Tab", ["["], CAT),
            PluginKeybindSpec::tab(ACTION_NEXT_SUBTAB, "Next Route Sub-Tab", ["]"], CAT),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_LOCATION_PICKER,
                "Toggle Trend Location Picker",
                ["L"],
                CAT,
            ),
        ];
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
                        tasks.push(self.spawn_route_load_force_remote(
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
                let task = self.spawn_route_load_force_remote(tab_id, &route, is_priv, tab);
                PluginOutcome::from_task(task)
            }
            XMessage::ToggleConversationMode(tab_id) => {
                let settings_snap = self.settings.clone();
                let Some(tab) = state.tab_mut(tab_id) else {
                    return PluginOutcome::none();
                };
                let prev_items = tab.projected_items_with_settings(&settings_snap);
                let prev_focused_sid = match tab.stream.sub_focus {
                    Some(XSubKey::NestedPost { path, .. }) => Some(path.leaf_id()),
                    _ => prev_items
                        .get(tab.stream.focused_idx)
                        .map(XStreamItem::stream_key),
                };
                tab.set_display_mode(tab.display_mode().toggle());
                nested_replies::sync_threaded_auto_nested_replies(
                    tab,
                    settings_snap.hide_posts_before_op,
                );
                let new_items = tab.projected_items_with_settings(&settings_snap);
                if let Some(pk) = prev_focused_sid {
                    if let Some(new_idx) = new_items.iter().position(|it| it.stream_key() == pk) {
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
                    // If `pk` became an auto-nested sub-reply inside a root reply card, focus that root card + nested path!
                    for (idx, it) in new_items.iter().enumerate() {
                        if let XStreamItem::Post { post, .. } = it {
                            let dfs =
                                nested_replies::collect_dfs_nested_paths(tab, post.status_id);
                            if let Some(&nested_path) = dfs.iter().find(|p| p.leaf_id() == pk) {
                                let _ = tab.stream.set_focus(
                                    idx,
                                    Some(XSubKey::NestedPost {
                                        path: nested_path,
                                        media_tile: None,
                                    }),
                                );
                                return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                    tab_id,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: clamp_stream_item_key(post.status_id),
                                        sub_path: Some(nested_path.as_slice().to_vec()),
                                        slot: ScrollSlot::Card,
                                        mode: ScrollAlignMode::AlignEdge { align_top: true },
                                    },
                                });
                            }
                        }
                    }
                }
                if !new_items.is_empty() && tab.stream.focused_idx >= new_items.len() {
                    let _ = tab.stream.set_focus(new_items.len() - 1, None);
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
                        let eff_archive = self.effective_archive_settings();
                        let now = now_unix_secs();
                        let effective_thread = outcome.thread;

                        let (stored_archived, stored_full_media) = if !is_priv
                            && !state
                                .tab(tab_id)
                                .is_some_and(|t| t.archive_state.explicitly_unarchived)
                            && let Some(ref store) = self.store
                        {
                            let a = store.is_thread_pinned(status_id).unwrap_or(false);
                            let fm = a
                                && store
                                    .is_thread_full_media_archived(status_id)
                                    .unwrap_or(false);
                            (a, fm)
                        } else {
                            (false, false)
                        };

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
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = outcome.auth_recovery;
                        tab.set_thread(Some(effective_thread.clone()));
                        let has_missing_media = tab.has_missing_full_media();
                        let effect = tab.archive_state.on_thread_refreshed(
                            is_priv,
                            eff_archive,
                            stored_archived,
                            stored_full_media,
                            has_missing_media,
                        );
                        let effective_pin = effect.persist_permanent;
                        let persist_to_disk = effect.persist_permanent || effect.persist_rolling;
                        let effective_full_media = tab.archive_state.is_full_media_archived;
                        if effective_pin {
                            for p in effective_thread
                                .ancestors
                                .iter()
                                .chain(effective_thread.focal_post.iter())
                                .chain(effective_thread.replies.iter().map(|(r, _)| r))
                            {
                                tab.pinned_post_ids.insert(p.status_id);
                            }
                        }
                        let existing_thumbs = tab.media_thumbs.clone();
                        let existing_origs = tab.media_origs.clone();

                        nested_replies::sync_threaded_auto_nested_replies(
                            tab,
                            self.settings.hide_posts_before_op,
                        );

                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        let items = tab.projected_items_with_settings(&self.settings);

                        let mut tasks = Vec::new();
                        if !is_priv
                            && persist_to_disk
                            && let Some(store) = self.store.clone()
                        {
                            let thread_for_bg = effective_thread.clone();
                            tasks.push(PluginTask::future(async move {
                                let (merged, ct, co, pins, stats) =
                                    tokio::task::spawn_blocking(move || {
                                        let merged = store
                                            .ingest_thread(
                                                &thread_for_bg,
                                                eff_archive.retention_policy,
                                                effective_pin,
                                                now,
                                            )
                                            .unwrap_or(thread_for_bg);
                                        if effective_pin && effective_full_media {
                                            let _ = store
                                                .set_thread_full_media_archived(status_id, true);
                                        }
                                        if effect.persist_rolling {
                                            let _ = store.prune_rolling_cache_throttled(
                                                now,
                                                eff_archive.rolling_max_age_days,
                                                eff_archive.rolling_max_size_mib,
                                            );
                                        }
                                        let (ct, co) = store
                                            .load_thread(status_id)
                                            .ok()
                                            .flatten()
                                            .map(|r| (r.media_thumbs, r.media_origs))
                                            .unwrap_or_default();
                                        let pins = if effective_pin {
                                            HashSet::new()
                                        } else {
                                            let all_posts: Vec<XPost> = merged
                                                .ancestors
                                                .iter()
                                                .chain(merged.focal_post.iter())
                                                .chain(merged.replies.iter().map(|(r, _)| r))
                                                .cloned()
                                                .collect();
                                            store
                                                .collect_media_and_pins_for_posts(&all_posts, None)
                                                .map(|(_, _, p)| p)
                                                .unwrap_or_default()
                                        };
                                        let stats = store.stats().unwrap_or_default();
                                        (merged, ct, co, pins, stats)
                                    })
                                    .await
                                    .unwrap_or_else(|_| {
                                        (
                                            ConversationThreadData {
                                                focal_status_id: status_id,
                                                ancestors: Vec::new(),
                                                focal_post: None,
                                                replies: Vec::new(),
                                                reply_cursors: Vec::new(),
                                                bottom_cursor: None,
                                            },
                                            HashMap::new(),
                                            HashMap::new(),
                                            HashSet::new(),
                                            XStoreStats::default(),
                                        )
                                    });
                                XMessage::ConversationPersisted {
                                    tab_id,
                                    status_id,
                                    merged_thread: Box::new(merged),
                                    cached_thumbs: ct,
                                    cached_origs: co,
                                    pinned_post_ids: pins,
                                    stats,
                                }
                            }));
                        }

                        let media_task = if effect.download_missing_full_media {
                            let (orig_count, task) = self
                                .spawn_pin_archive_media_downloads_with_priority(
                                    tab_id,
                                    &effective_thread,
                                    &existing_thumbs,
                                    &existing_origs,
                                    RequestPriority::Background,
                                );
                            if orig_count == 0 {
                                tab.archive_state
                                    .finish_full_media_download(!tab.has_missing_full_media());
                            } else {
                                tab.pending_full_media_downloads =
                                    tab.pending_full_media_downloads.saturating_add(orig_count);
                            }
                            task
                        } else {
                            self.spawn_thumbnail_downloads_for_thread(
                                tab_id,
                                &effective_thread,
                                &existing_thumbs,
                                persist_to_disk,
                                effective_pin,
                                is_priv,
                            )
                        };
                        tasks.push(media_task);

                        let mut out = PluginOutcome::from_task(PluginTask::batch(tasks));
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
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, status_id, error = ?err, "failed to load X conversation thread");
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
                            tab.archive_state.is_archived = true;
                            tab.archive_state.is_full_media_archived =
                                preserved.full_media_archived;
                            tab.media_thumbs.extend(preserved.media_thumbs);
                            tab.media_origs.extend(preserved.media_origs);
                            tab.set_thread(Some(preserved.thread));
                            return PluginOutcome::from_task(self.spawn_store_stats_refresh());
                        }
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
                        if tab.thread.is_none() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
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
                        let eff_archive = self.effective_archive_settings();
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
                        let mut tasks = vec![thumb_task];
                        if !is_priv && let Some(store) = self.store.clone() {
                            let now = now_unix_secs();
                            let feed_key = feed_cache_key_for_route(&cur_route);
                            let is_append = append_cursor.is_some();
                            let page_for_bg = page.clone();
                            let route_for_bg = cur_route.clone();
                            tasks.push(PluginTask::future(async move {
                                let (hydrated_page, ct, co, pins, stats) =
                                    tokio::task::spawn_blocking(move || {
                                        let hydrated = if let Some(fk) = feed_key {
                                            store
                                                .ingest_feed_view(
                                                    &fk,
                                                    None,
                                                    &page_for_bg,
                                                    is_append,
                                                    eff_archive.retention_policy,
                                                    now,
                                                )
                                                .unwrap_or(page_for_bg)
                                        } else {
                                            let _ = store.ingest_posts(
                                                &page_for_bg.posts,
                                                eff_archive.retention_policy,
                                                false,
                                                now,
                                            );
                                            page_for_bg
                                        };
                                        if eff_archive.retention_policy.persists_rolling() {
                                            let _ = store.prune_rolling_cache_throttled(
                                                now,
                                                eff_archive.rolling_max_age_days,
                                                eff_archive.rolling_max_size_mib,
                                            );
                                        }
                                        let (ct, co, pins) = store
                                            .collect_media_and_pins_for_posts(&hydrated.posts, None)
                                            .unwrap_or_default();
                                        let stats = store.stats().unwrap_or_default();
                                        (hydrated, ct, co, pins, stats)
                                    })
                                    .await
                                    .unwrap_or_default();
                                XMessage::TimelinePersisted {
                                    tab_id,
                                    expected_route: route_for_bg,
                                    append_cursor: is_append,
                                    hydrated_page: Box::new(hydrated_page),
                                    cached_thumbs: ct,
                                    cached_origs: co,
                                    pinned_post_ids: pins,
                                    stats,
                                }
                            }));
                        }
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = None;
                        if append_cursor.is_some() {
                            if tab.timeline().is_some() {
                                let prev_focused = tab.stream.focused_idx;
                                let prev_scroll = tab.stream.scroll_y;
                                let new_len = if let Some(tl) = tab.timeline_mut() {
                                    tl.append_page(page);
                                    tl.project_stream_items().len()
                                } else {
                                    0
                                };
                                if new_len > 0 {
                                    tab.stream.focused_idx = prev_focused.min(new_len - 1);
                                }
                                tab.stream.scroll_y = prev_scroll;
                            } else {
                                tab.set_timeline(Some(TimelineData::from_page(page)));
                            }
                        } else {
                            tab.set_thread(None);
                            tab.set_timeline(Some(TimelineData::from_page(page)));
                        }
                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        let mut out = PluginOutcome::from_task(PluginTask::batch(tasks));
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, route = ?cur_route, error = ?err, "failed to load X timeline");
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
                        if !was_bg || !tab.has_loaded_content() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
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
                        let mut outcome = *outcome_box;
                        let mut cached_thumbs = HashMap::new();
                        let mut cached_origs = HashMap::new();
                        let mut pinned_ids = HashSet::new();
                        let av_id = outcome.profile.avatar_media_id();
                        let eff_archive = self.effective_archive_settings();
                        if !is_priv && let Some(ref store) = self.store {
                            let now = now_unix_secs();
                            if let Some(feed_key) = feed_cache_key_for_route(&cur_route) {
                                if let Ok(hydrated_page) = store.ingest_feed_view(
                                    &feed_key,
                                    Some(&outcome.profile),
                                    &outcome.page,
                                    append_cursor.is_some(),
                                    eff_archive.retention_policy,
                                    now,
                                ) {
                                    outcome.page = hydrated_page;
                                }
                            } else {
                                let _ = store.ingest_posts(
                                    &outcome.page.posts,
                                    eff_archive.retention_policy,
                                    false,
                                    now,
                                );
                            }
                            if eff_archive.retention_policy == RetentionPolicy::RollingWithArchived
                            {
                                let _ = store.prune_rolling_cache(
                                    now,
                                    eff_archive.rolling_max_age_days,
                                    eff_archive.rolling_max_size_mib,
                                );
                            }
                            if let Ok((ct, co, pins)) = store
                                .collect_media_and_pins_for_posts(&outcome.page.posts, Some(&av_id))
                            {
                                cached_thumbs = ct;
                                cached_origs = co;
                                pinned_ids = pins;
                            }
                        }
                        let mut existing_thumbs = state
                            .tab(tab_id)
                            .map(|t| t.media_thumbs.clone())
                            .unwrap_or_default();
                        existing_thumbs.extend(cached_thumbs.clone());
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
                        let persist_to_disk = eff_archive.retention_policy.persists_unpinned();
                        let pinned = eff_archive.retention_policy.pins_all_ingested();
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
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = outcome.auth_recovery;
                        tab.media_thumbs.extend(cached_thumbs);
                        tab.media_origs.extend(cached_origs);
                        tab.pinned_post_ids.extend(pinned_ids);
                        tab.user_profile = Some(outcome.profile);
                        if append_cursor.is_some() {
                            if tab.timeline().is_some() {
                                let prev_focused = tab.stream.focused_idx;
                                let prev_scroll = tab.stream.scroll_y;
                                let new_len = if let Some(tl) = tab.timeline_mut() {
                                    tl.append_page(outcome.page);
                                    tl.project_stream_items().len()
                                } else {
                                    0
                                };
                                if new_len > 0 {
                                    tab.stream.focused_idx = prev_focused.min(new_len - 1);
                                }
                                tab.stream.scroll_y = prev_scroll;
                            } else {
                                tab.set_timeline(Some(TimelineData::from_page(outcome.page)));
                            }
                        } else {
                            tab.set_thread(None);
                            tab.set_timeline(Some(TimelineData::from_page(outcome.page)));
                        }
                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        let mut out = PluginOutcome::from_task(thumb_task);
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, route = ?cur_route, error = ?err, "failed to load X user profile");
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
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
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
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
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = None;
                        tab.set_thread(None);
                        if !outcome.locations.is_empty() {
                            tab.trend_locations = outcome.locations;
                        }
                        tab.set_timeline(Some(TimelineData::from_page(outcome.page)));
                        let mut out = PluginOutcome::none();
                        if let Some(t) = new_title {
                            out = out.with_title(tab_id, t);
                        }
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, route = ?cur_route, error = ?err, "failed to load X regional trends");
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
                        tab.error_message = Some(format!("{err:?}"));
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::ToggleTrendLocationPicker(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_picker_open = !tab.location_picker_open;
                PluginOutcome::none()
            }
            XMessage::SetTrendLocationFilter { tab_id, query } => {
                let is_priv = state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_filter_query = query;
                tab.location_picker_open = true;
                PluginOutcome::none()
            }
            XMessage::SubmitTrendLocationFilter(tab_id) => {
                let query = state
                    .tab(tab_id)
                    .map(|t| t.location_filter_query.trim().to_string())
                    .unwrap_or_default();
                let locs = state
                    .tab(tab_id)
                    .filter(|t| !t.trend_locations.is_empty())
                    .map(|t| t.trend_locations.clone())
                    .or_else(|| self.client.cached_trend_locations().map(|(_, l)| l))
                    .unwrap_or_else(fallback_common_trend_locations);
                let target_woeid = if let Some(matched) = resolve_trend_location(&locs, &query) {
                    Some(matched.woeid)
                } else {
                    query.parse::<u32>().ok().filter(|&n| n > 0)
                };
                if let Some(woeid) = target_woeid {
                    return self.update(
                        ctx,
                        state,
                        XMessage::SelectTrendLocation { tab_id, woeid },
                    );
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
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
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
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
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
                self.default_trend_location_draft = raw_input.clone();
                let trimmed = raw_input.trim();
                let cached_locs = self
                    .client
                    .cached_trend_locations()
                    .map(|(_, l)| l)
                    .unwrap_or_else(fallback_common_trend_locations);
                if trimmed.is_empty() {
                    self.settings.default_trend_woeid = 1;
                    self.settings.default_trend_location_label = "Worldwide".to_string();
                    return PluginOutcome::none().with_save_settings();
                }
                if let Ok(num) = trimmed.parse::<u32>()
                    && num > 0
                {
                    self.settings.default_trend_woeid = num;
                    self.settings.default_trend_location_label = cached_locs
                        .iter()
                        .find(|l| l.woeid == num)
                        .map(|l| l.name.clone())
                        .unwrap_or_else(|| format!("WOEID {num}"));
                    return PluginOutcome::none().with_save_settings();
                }
                let lower = trimmed.to_ascii_lowercase();
                if let Some(exact) = cached_locs.iter().find(|l| {
                    l.name.to_ascii_lowercase() == lower
                        || (l
                            .country_code
                            .as_ref()
                            .is_some_and(|cc| cc.to_ascii_lowercase() == lower)
                            && l.place_type.eq_ignore_ascii_case("Country"))
                }) {
                    self.settings.default_trend_woeid = exact.woeid;
                    self.settings.default_trend_location_label = exact.name.clone();
                    return PluginOutcome::none().with_save_settings();
                }
                PluginOutcome::none()
            }
            XMessage::CommitDefaultTrendLocationInput => {
                let trimmed = self.default_trend_location_draft.trim().to_string();
                let cached_locs = self
                    .client
                    .cached_trend_locations()
                    .map(|(_, l)| l)
                    .unwrap_or_else(fallback_common_trend_locations);
                if trimmed.is_empty() {
                    self.settings.default_trend_woeid = 1;
                    self.settings.default_trend_location_label = "Worldwide".to_string();
                    self.default_trend_location_draft = "Worldwide".to_string();
                } else if let Some(matched) = resolve_trend_location(&cached_locs, &trimmed) {
                    self.settings.default_trend_woeid = matched.woeid;
                    self.settings.default_trend_location_label = matched.name.clone();
                    self.default_trend_location_draft = matched.name.clone();
                } else if let Ok(num) = trimmed.parse::<u32>()
                    && num > 0
                {
                    self.settings.default_trend_woeid = num;
                    self.settings.default_trend_location_label = format!("WOEID {num}");
                    self.default_trend_location_draft = num.to_string();
                } else {
                    self.default_trend_location_draft =
                        self.settings.default_trend_location_label.clone();
                }
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ResetDefaultTrendLocation => {
                self.settings.default_trend_woeid = 1;
                self.settings.default_trend_location_label = "Worldwide".to_string();
                self.default_trend_location_draft = "Worldwide".to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SwitchHomeMode { tab_id, mode } => {
                let is_priv = state.is_tab_private(tab_id);
                let new_route = XRoute::HomeTimeline { mode };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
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
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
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
                    .unwrap_or_else(|| self.endpoints.web_home_url());
                let endpoints = self.endpoints.clone();
                let mut tasks = Vec::new();
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.expanding_cursors.remove(&cursor);
                    match result {
                        Ok(json) => {
                            let eff_archive = self.effective_archive_settings();
                            let existing = tab.media_thumbs.clone();
                            let existing_origs = tab.media_origs.clone();
                            if let Some(thread) = tab.thread_mut() {
                                merge_cursor_expansion_into_thread(
                                    thread,
                                    &cursor,
                                    &json,
                                    &endpoints,
                                );
                            }
                            let has_missing_media = tab.has_missing_full_media();
                            let effect = tab.archive_state.on_thread_refreshed(
                                is_priv,
                                eff_archive,
                                false,
                                false,
                                has_missing_media,
                            );
                            let pinned = effect.persist_permanent;
                            let persist = effect.persist_permanent || effect.persist_rolling;
                            if let Some(thread) = tab.thread().cloned() {
                                if persist && !is_priv && let Some(store) = self.store.clone() {
                                    let now = now_unix_secs();
                                    let thread_bg = thread.clone();
                                    tasks.push(PluginTask::future(async move {
                                        let stats = tokio::task::spawn_blocking(move || {
                                            let _ = store.ingest_thread(
                                                &thread_bg,
                                                eff_archive.retention_policy,
                                                pinned,
                                                now,
                                            );
                                            if effect.persist_rolling {
                                                let _ = store.prune_rolling_cache_throttled(
                                                    now,
                                                    eff_archive.rolling_max_age_days,
                                                    eff_archive.rolling_max_size_mib,
                                                );
                                            }
                                            store.stats().unwrap_or_default()
                                        })
                                        .await
                                        .unwrap_or_default();
                                        XMessage::StoreStatsLoaded(stats)
                                    }));
                                }
                                if effect.download_missing_full_media {
                                    let (orig_count, task) = self
                                        .spawn_pin_archive_media_downloads_with_priority(
                                            tab_id,
                                            &thread,
                                            &existing,
                                            &existing_origs,
                                            RequestPriority::Background,
                                        );
                                    if orig_count == 0 {
                                        tab.archive_state.finish_full_media_download(
                                            !tab.has_missing_full_media(),
                                        );
                                    } else {
                                        tab.pending_full_media_downloads = tab
                                            .pending_full_media_downloads
                                            .saturating_add(orig_count);
                                    }
                                    tasks.push(task);
                                } else {
                                    tasks.push(self.spawn_thumbnail_downloads_for_thread(
                                        tab_id,
                                        &thread,
                                        &existing,
                                        persist,
                                        pinned,
                                        is_priv,
                                    ));
                                }
                            }
                            nested_replies::sync_threaded_auto_nested_replies(
                                tab,
                                self.settings.hide_posts_before_op,
                            );
                        }
                        Err(err) => {
                            if let Some(rec) =
                                err.to_auth_recovery_with_endpoints(&endpoints, &canonical)
                            {
                                tab.auth_recovery = Some(rec);
                            }
                        }
                    }
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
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
                    tab.stream
                        .reveal_sensitive_media(status_id, Some(XSubKey::MediaTile(tile_idx)));
                }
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
                let real_private_tab = state.is_tab_private(tab_id);
                let key = if is_private {
                    let kind_tag = if is_orig { "orig" } else { "thumb" };
                    let role = if is_orig {
                        scry_core::EphemeralMediaRole::FullOriginal
                    } else {
                        scry_core::EphemeralMediaRole::Thumbnail
                    };
                    let eph = MediaKey::ephemeral(format!("x_{tab_id}_{kind_tag}_{media_id}"));
                    if let Some(raw_bytes) = bytes {
                        state.media.store_ephemeral_bytes(
                            tab_id,
                            role,
                            real_private_tab,
                            &eph,
                            raw_bytes,
                        );
                    }
                    eph
                } else if let Some(p) = disk_path {
                    let dk = MediaKey::disk(p);
                    if is_orig {
                        state.media.pin_tab_expanded(tab_id, &dk);
                    }
                    dk
                } else {
                    return PluginOutcome::none();
                };
                if let Some(tab) = state.tab_mut(tab_id) {
                    if is_orig {
                        tab.media_origs.insert(media_id, key);
                        if tab.archive_state.full_media_downloading {
                            tab.pending_full_media_downloads =
                                tab.pending_full_media_downloads.saturating_sub(1);
                            if tab.pending_full_media_downloads == 0
                                || !tab.has_missing_full_media()
                            {
                                tab.pending_full_media_downloads = 0;
                                tab.archive_state
                                    .finish_full_media_download(!tab.has_missing_full_media());
                            }
                        }
                    } else {
                        tab.media_thumbs.insert(media_id, key);
                    }
                }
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
                        tab.stream.jump_list.record_jump(StreamJumpEntry::new(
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
            XMessage::OpenOutboundUrlBackground { tab_id, url } => PluginOutcome::none()
                .with_cross_url(Some(tab_id), url, CrossUrlMode::OpenChildBackground),
            XMessage::ActivateMention { tab_id, handle } => {
                let clean = handle.trim().trim_start_matches('@').to_string();
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::UserProfile {
                    handle: clean,
                    tab: UserProfileTab::Posts,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::ActivateMentionBackground { tab_id, handle } => {
                let clean = handle.trim().trim_start_matches('@').to_string();
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::UserProfile {
                    handle: clean,
                    tab: UserProfileTab::Posts,
                };
                let title = route.default_title();
                PluginOutcome::none()
                    .with_nav(Some(tab_id), NavAction::OpenBackground { title, route })
            }
            XMessage::ActivateHashtag { tab_id, tag } => {
                let clean = tag.trim().trim_start_matches('#');
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::Search {
                    query: format!("#{clean}"),
                    tab: SearchTab::Top,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::ActivateHashtagBackground { tab_id, tag } => {
                let clean = tag.trim().trim_start_matches('#');
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::Search {
                    query: format!("#{clean}"),
                    tab: SearchTab::Top,
                };
                let title = route.default_title();
                PluginOutcome::none()
                    .with_nav(Some(tab_id), NavAction::OpenBackground { title, route })
            }
            XMessage::OpenAuthRecoveryBrowser(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let target_url = state
                    .tab(tab_id)
                    .and_then(|t| t.auth_recovery.as_ref().map(|r| r.browser_url.clone()))
                    .or_else(|| state.route(tab_id).map(XRoute::canonical_url))
                    .unwrap_or_else(|| self.endpoints.web_home_url());
                PluginOutcome::none().with_auth_recovery(AuthRecoveryRequest {
                    tab_id: Some(tab_id),
                    sub_key: None,
                    is_private: is_priv,
                    domain: "x.com".to_string(),
                    browser_url: target_url,
                    action: AuthRecoveryAction::OpenBrowser,
                    sandbox_browser_dirs: Vec::new(),
                })
            }
            XMessage::AuthRecovery {
                tab_id,
                is_private,
                action,
            } => {
                let eff_priv =
                    is_private || tab_id.is_some_and(|tid| state.is_tab_private(tid));
                let target_url = if let Some(tid) = tab_id {
                    state
                        .tab(tid)
                        .and_then(|t| t.auth_recovery.as_ref().map(|r| r.browser_url.clone()))
                        .or_else(|| state.route(tid).map(XRoute::canonical_url))
                        .unwrap_or_else(|| self.endpoints.web_home_url())
                } else {
                    self.composer_lane(eff_priv)
                        .auth_recovery
                        .as_ref()
                        .map(|r| r.browser_url.clone())
                        .unwrap_or_else(|| self.endpoints.web_home_url())
                };
                PluginOutcome::none().with_auth_recovery(AuthRecoveryRequest {
                    tab_id,
                    sub_key: None,
                    is_private: eff_priv,
                    domain: "x.com".to_string(),
                    browser_url: target_url,
                    action,
                    sandbox_browser_dirs: Vec::new(),
                })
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
                PluginOutcome::from_task(
                    self.spawn_route_load_force_remote(tab_id, &route, is_priv, tab),
                )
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
            XMessage::SetMaxCardWidthInput(raw) => {
                self.max_card_width_draft = raw;
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>() {
                    let next = if parsed == 0 { 0 } else { parsed.max(240) };
                    if parsed == 0 || parsed >= 240 {
                        self.settings.max_card_width = next;
                        return PluginOutcome::none().with_save_settings();
                    }
                }
                PluginOutcome::none()
            }
            XMessage::CommitMaxCardWidthInput => {
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>() {
                    let next = if parsed == 0 { 0 } else { parsed.max(240) };
                    self.settings.max_card_width = next;
                    self.max_card_width_draft = next.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.max_card_width_draft = self.settings.max_card_width.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::StepMaxCardWidth(delta) => {
                let cur = self.settings.max_card_width as i32;
                let next = if cur == 0 && delta > 0 {
                    240
                } else {
                    let sum = cur + delta;
                    if sum < 240 { 0 } else { sum as u32 }
                };
                self.settings.max_card_width = next;
                self.max_card_width_draft = next.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetMaxCardWidth(val) => {
                let next = if val == 0 { 0 } else { val.max(240) };
                self.settings.max_card_width = next;
                self.max_card_width_draft = next.to_string();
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
                let is_priv = state.is_tab_private(tab_id);
                if is_priv {
                    return PluginOutcome::none();
                }
                let eff_archive = self.effective_archive_settings();
                let Some((effect, thread_opt, existing_thumbs, existing_origs)) =
                    state.tab_mut(tab_id).and_then(|tab| {
                        let effect = tab.archive_state.toggle_archive(is_priv, eff_archive)?;
                        Some((
                            effect,
                            tab.thread.clone(),
                            tab.media_thumbs.clone(),
                            tab.media_origs.clone(),
                        ))
                    })
                else {
                    return PluginOutcome::none();
                };
                let Some(thread) = thread_opt else {
                    return PluginOutcome::none();
                };
                let now = now_unix_secs();
                let mut tasks = Vec::new();
                match effect {
                    ArchiveToggleEffect::Archive {
                        download_full_media,
                    } => {
                        if let Some(tab) = state.tab_mut(tab_id) {
                            for p in thread
                                .ancestors
                                .iter()
                                .chain(thread.focal_post.iter())
                                .chain(thread.replies.iter().map(|(r, _)| r))
                            {
                                tab.pinned_post_ids.insert(p.status_id);
                            }
                        }
                        if let Some(store) = self.store.clone() {
                            let thread_bg = thread.clone();
                            tasks.push(PluginTask::future(async move {
                                let stats = tokio::task::spawn_blocking(move || {
                                    let _ = store.set_thread_pinned(
                                        thread_bg.focal_status_id,
                                        true,
                                        Some(&thread_bg),
                                        now,
                                    );
                                    if download_full_media {
                                        let _ = store.set_thread_full_media_archived(
                                            thread_bg.focal_status_id,
                                            true,
                                        );
                                    }
                                    store.stats().unwrap_or_default()
                                })
                                .await
                                .unwrap_or_default();
                                XMessage::StoreStatsLoaded(stats)
                            }));
                        }
                        if download_full_media {
                            let (orig_count, dl_task) = self.spawn_pin_archive_media_downloads(
                                tab_id,
                                &thread,
                                &existing_thumbs,
                                &existing_origs,
                            );
                            if let Some(tab) = state.tab_mut(tab_id) {
                                if orig_count == 0 {
                                    tab.archive_state
                                        .finish_full_media_download(!tab.has_missing_full_media());
                                } else {
                                    tab.pending_full_media_downloads =
                                        tab.pending_full_media_downloads.saturating_add(orig_count);
                                }
                            }
                            tasks.push(dl_task);
                        } else {
                            tasks.push(self.spawn_thumbnail_downloads_for_thread(
                                tab_id,
                                &thread,
                                &existing_thumbs,
                                true,
                                true,
                                false,
                            ));
                        }
                    }
                    ArchiveToggleEffect::DemoteToRolling
                    | ArchiveToggleEffect::RemoveFromArchive => {
                        if let Some(tab) = state.tab_mut(tab_id) {
                            tab.pinned_post_ids.clear();
                            tab.pending_full_media_downloads = 0;
                        }
                        if let Some(store) = self.store.clone() {
                            let thread_bg = thread.clone();
                            tasks.push(PluginTask::future(async move {
                                let stats = tokio::task::spawn_blocking(move || {
                                    let _ = store.unarchive_thread(
                                        thread_bg.focal_status_id,
                                        eff_archive.retention_policy,
                                        Some(&thread_bg),
                                        now,
                                    );
                                    store.stats().unwrap_or_default()
                                })
                                .await
                                .unwrap_or_default();
                                XMessage::StoreStatsLoaded(stats)
                            }));
                        }
                    }
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            XMessage::ArchiveThreadFullMedia(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if is_priv {
                    return PluginOutcome::none();
                }
                let Some((thread_opt, existing_thumbs, existing_origs)) =
                    state.tab_mut(tab_id).and_then(|tab| {
                        if !tab.archive_state.request_full_media(is_priv) {
                            return None;
                        }
                        Some((
                            tab.thread.clone(),
                            tab.media_thumbs.clone(),
                            tab.media_origs.clone(),
                        ))
                    })
                else {
                    return PluginOutcome::none();
                };
                let Some(thread) = thread_opt else {
                    if let Some(tab) = state.tab_mut(tab_id) {
                        tab.archive_state.finish_full_media_download(false);
                    }
                    return PluginOutcome::none();
                };
                let now = now_unix_secs();
                let mut tasks = Vec::new();
                if let Some(tab) = state.tab_mut(tab_id) {
                    for p in thread
                        .ancestors
                        .iter()
                        .chain(thread.focal_post.iter())
                        .chain(thread.replies.iter().map(|(r, _)| r))
                    {
                        tab.pinned_post_ids.insert(p.status_id);
                    }
                }
                if let Some(store) = self.store.clone() {
                    let thread_bg = thread.clone();
                    tasks.push(PluginTask::future(async move {
                        let stats = tokio::task::spawn_blocking(move || {
                            let _ = store.set_thread_pinned(
                                thread_bg.focal_status_id,
                                true,
                                Some(&thread_bg),
                                now,
                            );
                            let _ = store
                                .set_thread_full_media_archived(thread_bg.focal_status_id, true);
                            store.stats().unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default();
                        XMessage::StoreStatsLoaded(stats)
                    }));
                }
                let (orig_count, dl_task) = self.spawn_pin_archive_media_downloads(
                    tab_id,
                    &thread,
                    &existing_thumbs,
                    &existing_origs,
                );
                if let Some(tab) = state.tab_mut(tab_id) {
                    if orig_count == 0 {
                        tab.archive_state
                            .finish_full_media_download(!tab.has_missing_full_media());
                    } else {
                        tab.pending_full_media_downloads =
                            tab.pending_full_media_downloads.saturating_add(orig_count);
                    }
                }
                tasks.push(dl_task);
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            XMessage::TogglePinPost { tab_id, status_id } => {
                if state.is_tab_private(tab_id) {
                    return PluginOutcome::none();
                }
                let Some((post, target_pin, existing_thumbs, existing_origs)) =
                    state.tab(tab_id).and_then(|tab| {
                        let p = tab.find_post(status_id)?.clone();
                        let currently_pinned =
                            tab.is_archived() || tab.pinned_post_ids.contains(&status_id);
                        Some((
                            p,
                            !currently_pinned,
                            tab.media_thumbs.clone(),
                            tab.media_origs.clone(),
                        ))
                    })
                else {
                    return PluginOutcome::none();
                };
                if let Some(tab) = state.tab_mut(tab_id) {
                    if target_pin {
                        tab.pinned_post_ids.insert(status_id);
                    } else {
                        tab.pinned_post_ids.remove(&status_id);
                    }
                }
                let mut tasks = Vec::new();
                if let Some(store) = self.store.clone() {
                    let post_bg = post.clone();
                    let now = now_unix_secs();
                    tasks.push(PluginTask::future(async move {
                        let stats = tokio::task::spawn_blocking(move || {
                            let _ = store.set_post_pinned(&post_bg, target_pin, now);
                            store.stats().unwrap_or_default()
                        })
                        .await
                        .unwrap_or_default();
                        XMessage::StoreStatsLoaded(stats)
                    }));
                }
                if target_pin {
                    tasks.push(self.spawn_pin_post_media_downloads(
                        tab_id,
                        &post,
                        &existing_thumbs,
                        &existing_origs,
                    ));
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            XMessage::ToggleArchiveInheritGlobal(inherit) => {
                if inherit {
                    self.settings.archive_override.inherit_global = true;
                } else {
                    let eff = self.effective_archive_settings();
                    self.settings.archive_override = scry_core::PluginArchiveOverride::custom(eff);
                }
                self.sync_storage_and_stepper_drafts();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ToggleArchiveFullMediaByDefault(val) => {
                self.ensure_custom_archive_override()
                    .archive_full_media_by_default = val;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetRetentionPolicy(policy) => {
                self.ensure_custom_archive_override().retention_policy = policy;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::StepRollingMaxAgeDays(delta) => {
                let arch = self.ensure_custom_archive_override();
                arch.rolling_max_age_days = step_rolling_age_days(arch.rolling_max_age_days, delta);
                let updated = arch.rolling_max_age_days;
                self.rolling_max_age_days_draft = updated.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetRollingMaxAgeDaysInput(raw) => {
                let mut saved = false;
                if let Ok(parsed) = raw.trim().parse::<u32>() {
                    self.ensure_custom_archive_override().rolling_max_age_days =
                        clamp_rolling_age_days(parsed);
                    saved = true;
                }
                self.rolling_max_age_days_draft = raw;
                if saved {
                    PluginOutcome::none().with_save_settings()
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::CommitRollingMaxAgeDaysInput => {
                if let Ok(parsed) = self.rolling_max_age_days_draft.trim().parse::<u32>() {
                    let clamped = clamp_rolling_age_days(parsed);
                    self.ensure_custom_archive_override().rolling_max_age_days = clamped;
                    self.rolling_max_age_days_draft = clamped.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.rolling_max_age_days_draft =
                        self.effective_archive_settings().rolling_max_age_days.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::ResetRollingMaxAgeDays => {
                self.ensure_custom_archive_override().rolling_max_age_days =
                    DEFAULT_ROLLING_MAX_AGE_DAYS;
                self.rolling_max_age_days_draft = DEFAULT_ROLLING_MAX_AGE_DAYS.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::StepRollingMaxSizeMib(delta) => {
                let arch = self.ensure_custom_archive_override();
                arch.rolling_max_size_mib = step_rolling_size_mib(arch.rolling_max_size_mib, delta);
                let updated = arch.rolling_max_size_mib;
                self.rolling_max_size_mib_draft = updated.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetRollingMaxSizeMibInput(raw) => {
                let mut saved = false;
                if let Ok(parsed) = raw.trim().parse::<u32>() {
                    self.ensure_custom_archive_override().rolling_max_size_mib =
                        clamp_rolling_size_mib(parsed);
                    saved = true;
                }
                self.rolling_max_size_mib_draft = raw;
                if saved {
                    PluginOutcome::none().with_save_settings()
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::CommitRollingMaxSizeMibInput => {
                if let Ok(parsed) = self.rolling_max_size_mib_draft.trim().parse::<u32>() {
                    let clamped = clamp_rolling_size_mib(parsed);
                    self.ensure_custom_archive_override().rolling_max_size_mib = clamped;
                    self.rolling_max_size_mib_draft = clamped.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.rolling_max_size_mib_draft =
                        self.effective_archive_settings().rolling_max_size_mib.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::ResetRollingMaxSizeMib => {
                self.ensure_custom_archive_override().rolling_max_size_mib =
                    DEFAULT_ROLLING_MAX_SIZE_MIB;
                self.rolling_max_size_mib_draft = DEFAULT_ROLLING_MAX_SIZE_MIB.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SettingsPruneRollingCacheNow => {
                let eff_archive = self.effective_archive_settings();
                if let Some(store) = self.store.clone() {
                    let now = now_unix_secs();
                    PluginOutcome::from_task(PluginTask::future(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            store.prune_rolling_cache(
                                now,
                                eff_archive.rolling_max_age_days,
                                eff_archive.rolling_max_size_mib,
                            )?;
                            Ok(store.stats().unwrap_or_default())
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Prune task failed: {e}")));
                        XMessage::RollingCachePruned(res)
                    }))
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::StoreStatsLoaded(stats) => {
                self.cached_store_stats = stats;
                PluginOutcome::none()
            }
            XMessage::RollingCachePruned(res) => match res {
                Ok(stats) => {
                    self.cached_store_stats = stats;
                    PluginOutcome::none().with_settings_status(SettingsStatus::Success(
                        "Pruned unarchived RollingCache entries within configured limits."
                            .to_string(),
                    ))
                }
                Err(e) => PluginOutcome::none().with_settings_status(SettingsStatus::Error(
                    format!("Failed to prune RollingCache: {e}"),
                )),
            },
            XMessage::ConversationPersisted {
                tab_id,
                status_id,
                merged_thread,
                cached_thumbs,
                cached_origs,
                pinned_post_ids,
                stats,
            } => {
                self.cached_store_stats = stats;
                let still_matching = matches!(
                    state.route(tab_id),
                    Some(XRoute::ConversationThread { status_id: cur, .. }) if *cur == status_id
                );
                if still_matching && let Some(tab) = state.tab_mut(tab_id) {
                    tab.media_thumbs.extend(cached_thumbs);
                    tab.media_origs.extend(cached_origs);
                    tab.pinned_post_ids.extend(pinned_post_ids);
                    if merged_thread.focal_post.is_some() || !merged_thread.replies.is_empty() {
                        tab.set_thread(Some(*merged_thread));
                        nested_replies::sync_threaded_auto_nested_replies(
                            tab,
                            self.settings.hide_posts_before_op,
                        );
                    }
                    if tab.archive_state.full_media_downloading && !tab.has_missing_full_media() {
                        tab.pending_full_media_downloads = 0;
                        tab.archive_state.finish_full_media_download(true);
                    }
                }
                PluginOutcome::none()
            }
            XMessage::TimelinePersisted {
                tab_id,
                expected_route,
                append_cursor,
                hydrated_page,
                cached_thumbs,
                cached_origs,
                pinned_post_ids,
                stats,
            } => {
                self.cached_store_stats = stats;
                if state.route(tab_id) == Some(&expected_route)
                    && let Some(tab) = state.tab_mut(tab_id)
                {
                    tab.media_thumbs.extend(cached_thumbs);
                    tab.media_origs.extend(cached_origs);
                    tab.pinned_post_ids.extend(pinned_post_ids);
                    if !append_cursor && !hydrated_page.posts.is_empty() {
                        tab.set_timeline(Some(TimelineData::from_page(*hydrated_page)));
                    }
                }
                PluginOutcome::none()
            }
            XMessage::FullMediaItemFailed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id)
                    && tab.archive_state.full_media_downloading
                {
                    tab.pending_full_media_downloads =
                        tab.pending_full_media_downloads.saturating_sub(1);
                    if tab.pending_full_media_downloads == 0 {
                        tab.archive_state
                            .finish_full_media_download(!tab.has_missing_full_media());
                    }
                }
                PluginOutcome::none()
            }
            XMessage::SetPinnedArchiveDirDraft(raw) => {
                self.pinned_archive_dir_draft = raw;
                PluginOutcome::none()
            }
            XMessage::SavePinnedArchiveDir => {
                let trimmed = self.pinned_archive_dir_draft.trim();
                let default_dir = self.default_pinned_archive_dir();
                if trimmed.is_empty() || std::path::Path::new(trimmed) == default_dir {
                    self.settings.pinned_archive_dir = None;
                } else {
                    self.settings.pinned_archive_dir = Some(PathBuf::from(trimmed));
                }
                self.pinned_archive_dir_draft = self
                    .effective_pinned_archive_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Saved Pinned Archive directory: {}",
                        self.pinned_archive_dir_draft
                    )))
            }
            XMessage::BrowsePinnedArchiveDir => {
                let start = self.effective_pinned_archive_dir();
                PluginOutcome::none().with_file_dialog(FileDialogRequest::pick_directory(
                    "Select Pinned Archive Directory",
                    (!start.as_os_str().is_empty()).then_some(start),
                    XMessage::PinnedArchiveDirPicked,
                ))
            }
            XMessage::PinnedArchiveDirPicked(picked) => {
                let Some(path) = picked else {
                    return PluginOutcome::none();
                };
                let default_dir = self.default_pinned_archive_dir();
                if path == default_dir {
                    self.settings.pinned_archive_dir = None;
                } else {
                    self.settings.pinned_archive_dir = Some(path);
                }
                self.pinned_archive_dir_draft = self
                    .effective_pinned_archive_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Updated Pinned Archive directory: {}",
                        self.pinned_archive_dir_draft
                    )))
            }
            XMessage::OpenPinnedArchiveFolder => {
                let dir = self.effective_pinned_archive_dir();
                self.open_folder_sandbox_safe(dir)
            }
            XMessage::ResetPinnedArchiveDir => {
                self.settings.pinned_archive_dir = None;
                self.pinned_archive_dir_draft = self
                    .effective_pinned_archive_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Reset Pinned Archive directory to default.".to_string(),
                    ))
            }
            XMessage::SetRollingCacheDirDraft(raw) => {
                self.rolling_cache_dir_draft = raw;
                PluginOutcome::none()
            }
            XMessage::SaveRollingCacheDir => {
                let trimmed = self.rolling_cache_dir_draft.trim();
                let default_dir = self.default_rolling_cache_dir();
                if trimmed.is_empty() || std::path::Path::new(trimmed) == default_dir {
                    self.settings.rolling_cache_dir = None;
                } else {
                    self.settings.rolling_cache_dir = Some(PathBuf::from(trimmed));
                }
                self.rolling_cache_dir_draft = self
                    .effective_rolling_cache_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Saved Rolling Cache directory: {}",
                        self.rolling_cache_dir_draft
                    )))
            }
            XMessage::BrowseRollingCacheDir => {
                let start = self.effective_rolling_cache_dir();
                PluginOutcome::none().with_file_dialog(FileDialogRequest::pick_directory(
                    "Select Rolling Cache Directory",
                    (!start.as_os_str().is_empty()).then_some(start),
                    XMessage::RollingCacheDirPicked,
                ))
            }
            XMessage::RollingCacheDirPicked(picked) => {
                let Some(path) = picked else {
                    return PluginOutcome::none();
                };
                let default_dir = self.default_rolling_cache_dir();
                if path == default_dir {
                    self.settings.rolling_cache_dir = None;
                } else {
                    self.settings.rolling_cache_dir = Some(path);
                }
                self.rolling_cache_dir_draft = self
                    .effective_rolling_cache_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Updated Rolling Cache directory: {}",
                        self.rolling_cache_dir_draft
                    )))
            }
            XMessage::OpenRollingCacheFolder => {
                let dir = self.effective_rolling_cache_dir();
                self.open_folder_sandbox_safe(dir)
            }
            XMessage::ResetRollingCacheDir => {
                self.settings.rolling_cache_dir = None;
                self.rolling_cache_dir_draft = self
                    .effective_rolling_cache_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Reset Rolling Cache directory to default.".to_string(),
                    ))
            }
            XMessage::SetThreadFolderTemplateDraft(raw) => {
                self.archive_naming_draft.thread_folder_template = raw;
                PluginOutcome::none()
            }
            XMessage::SetMediaFilenameTemplateDraft(raw) => {
                self.archive_naming_draft.media_filename_template = raw;
                PluginOutcome::none()
            }
            XMessage::SaveArchiveNamingTemplates => {
                let normalized = self.archive_naming_draft.clone().normalized();
                self.settings.archive_naming = normalized.clone();
                self.archive_naming_draft = normalized;
                self.rebuild_store();
                PluginOutcome::none()
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Saved X archive naming templates.".to_string(),
                    ))
            }
            XMessage::ResetArchiveNamingTemplates => {
                let defaults = XArchiveNamingConfig::default();
                self.settings.archive_naming = defaults.clone();
                self.archive_naming_draft = defaults;
                self.rebuild_store();
                PluginOutcome::none()
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Reset X archive naming templates to defaults.".to_string(),
                    ))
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
                        self.sync_filter_rules_text();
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
                    self.sync_filter_rules_text();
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
                    if enabled {
                        rule.precompile();
                    }
                    self.sync_filter_rules_text();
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
                    self.sync_filter_rules_text();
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
                self.sync_filter_rules_text();
                let tids = state.tabs.live_ids();
                for tid in tids {
                    if let Some(t) = state.tab_mut(tid) {
                        self.clamp_tab_focus_after_filter_change(t);
                    }
                }
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetFilterRulesText(raw) => {
                self.filter_rules_text_draft = raw.clone();
                match parse_x_filter_rules_text(&raw) {
                    Ok(rules) => {
                        self.filter_rules_text_error = None;
                        self.settings.filter_rules = rules;
                        let tids = state.tabs.live_ids();
                        for tid in tids {
                            if let Some(t) = state.tab_mut(tid) {
                                self.clamp_tab_focus_after_filter_change(t);
                            }
                        }
                        PluginOutcome::none().with_save_settings()
                    }
                    Err(err) => {
                        self.filter_rules_text_error = Some(err.clone());
                        PluginOutcome::none().with_settings_status(SettingsStatus::Error(err))
                    }
                }
            }
            XMessage::ToggleHideReposts(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.set_hide_reposts(!tab.hide_reposts());
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleMediaOnly(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.set_media_only(!tab.media_only());
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleFilterStubExpanded { tab_id, status_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.toggle_filter_stub_expanded(status_id);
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
                                true,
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
                            true,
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
                self.auto_refresh_interval_secs_draft =
                    self.settings.auto_refresh_interval_secs.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetAutoRefreshIntervalSecsInput(raw) => {
                let mut saved = false;
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && (15..=3600).contains(&parsed)
                {
                    self.settings.auto_refresh_interval_secs = parsed;
                    saved = true;
                }
                self.auto_refresh_interval_secs_draft = raw;
                if saved {
                    PluginOutcome::none().with_save_settings()
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::CommitAutoRefreshIntervalSecsInput => {
                if let Ok(parsed) = self.auto_refresh_interval_secs_draft.trim().parse::<i64>() {
                    let clamped = parsed.clamp(15, 3600) as u32;
                    self.settings.auto_refresh_interval_secs = clamped;
                    self.auto_refresh_interval_secs_draft = clamped.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.auto_refresh_interval_secs_draft =
                        self.settings.auto_refresh_interval_secs.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::ResetAutoRefreshIntervalSecs => {
                self.settings.auto_refresh_interval_secs = DEFAULT_AUTO_REFRESH_INTERVAL_SECS;
                self.auto_refresh_interval_secs_draft =
                    DEFAULT_AUTO_REFRESH_INTERVAL_SECS.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::StepAutoRefreshStalePagesMins(delta) => {
                let cur = i64::from(self.settings.auto_refresh_stale_pages_mins);
                self.settings.auto_refresh_stale_pages_mins =
                    (cur + i64::from(delta)).clamp(0, i64::from(MAX_AUTO_REFRESH_STALE_PAGES_MINS))
                        as u32;
                self.auto_refresh_stale_pages_mins_draft =
                    self.settings.auto_refresh_stale_pages_mins.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetAutoRefreshStalePagesMinsInput(raw) => {
                let mut saved = false;
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && parsed <= MAX_AUTO_REFRESH_STALE_PAGES_MINS
                {
                    self.settings.auto_refresh_stale_pages_mins = parsed;
                    saved = true;
                }
                self.auto_refresh_stale_pages_mins_draft = raw;
                if saved {
                    PluginOutcome::none().with_save_settings()
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::CommitAutoRefreshStalePagesMinsInput => {
                if let Ok(parsed) = self
                    .auto_refresh_stale_pages_mins_draft
                    .trim()
                    .parse::<i64>()
                {
                    let clamped =
                        parsed.clamp(0, i64::from(MAX_AUTO_REFRESH_STALE_PAGES_MINS)) as u32;
                    self.settings.auto_refresh_stale_pages_mins = clamped;
                    self.auto_refresh_stale_pages_mins_draft = clamped.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.auto_refresh_stale_pages_mins_draft =
                        self.settings.auto_refresh_stale_pages_mins.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::ResetAutoRefreshStalePagesMins => {
                self.settings.auto_refresh_stale_pages_mins =
                    DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS;
                self.auto_refresh_stale_pages_mins_draft =
                    DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetExternalPlaybackMode(mode) => {
                self.settings.external_playback_mode = mode;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::TogglePreferStatusUrlForPlayer(enabled) => {
                self.settings.prefer_status_url_for_player = enabled;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::OpenMediaPlaybackSettings => PluginOutcome::none().with_open_settings("media"),
            XMessage::ToggleHidePostsBeforeOp(enabled) => {
                self.settings.hide_posts_before_op = enabled;
                let hide = self.settings.hide_posts_before_op;
                let tids = state.tabs.live_ids();
                for tid in tids {
                    if let Some(t) = state.tab_mut(tid) {
                        nested_replies::sync_threaded_auto_nested_replies(t, hide);
                        self.clamp_tab_focus_after_filter_change(t);
                    }
                }
                PluginOutcome::none().with_save_settings()
            }
            XMessage::LoadMoreFocal(tab_id) => {
                let thread_cursor = state.tab(tab_id).and_then(|t| {
                    let th = t.thread.as_ref()?;
                    if let Some(ref bc) = th.bottom_cursor
                        && !bc.trim().is_empty()
                    {
                        return Some(Ok(bc.clone()));
                    }
                    if let Some(c) = th
                        .reply_cursors
                        .iter()
                        .find(|c| c.parent_status_id == Some(th.focal_status_id))
                        .or_else(|| th.reply_cursors.first())
                    {
                        return Some(Ok(c.cursor.clone()));
                    }
                    Some(Err(th.focal_status_id))
                });
                match thread_cursor {
                    Some(Ok(cursor)) => {
                        return self.update(
                            ctx,
                            state,
                            XMessage::ExpandReplyCursor { tab_id, cursor },
                        );
                    }
                    Some(Err(_focal_sid)) => {
                        return self.update(ctx, state, XMessage::RefreshTab(tab_id));
                    }
                    None => {}
                }
                if state
                    .tab(tab_id)
                    .and_then(|t| t.timeline.as_ref())
                    .and_then(|tl| tl.bottom_cursor.as_ref())
                    .is_some_and(|c| !c.trim().is_empty())
                {
                    return self.update(ctx, state, XMessage::LoadNextTimelinePage(tab_id));
                }
                PluginOutcome::none()
            }
            XMessage::LoadMoreForPost {
                tab_id,
                status_id,
                parent_path,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let matching_cursor = state.tab(tab_id).and_then(|t| {
                    let th = t.thread.as_ref()?;
                    if let Some(c) = th
                        .reply_cursors
                        .iter()
                        .find(|c| c.parent_status_id == Some(status_id))
                    {
                        return Some(c.cursor.clone());
                    }
                    if th.focal_status_id == status_id
                        && let Some(ref bc) = th.bottom_cursor
                        && !bc.trim().is_empty()
                    {
                        return Some(bc.clone());
                    }
                    None
                });
                if let Some(cursor) = matching_cursor {
                    return self.update(
                        ctx,
                        state,
                        XMessage::ExpandReplyCursor { tab_id, cursor },
                    );
                }
                let eff_path = parent_path.unwrap_or_else(|| XNestedPath::root(status_id));
                PluginOutcome::from_task(self.spawn_inline_thread_fetch(
                    tab_id,
                    Some(eff_path),
                    status_id,
                    true,
                    is_priv,
                    &mut state,
                ))
            }
            XMessage::OpenPostInPlayer { tab_id, status_id } => {
                let target_opt = state.tab(tab_id).and_then(|tab| {
                    let post = tab.find_post(status_id)?.clone();
                    let tile = if post.media.is_empty() {
                        None
                    } else {
                        match tab.stream.sub_focus {
                            Some(XSubKey::NestedPost { path, media_tile })
                                if path.leaf_id() == status_id =>
                            {
                                Some(usize::from(tab.active_tile_for_nested_path(
                                    path,
                                    media_tile,
                                    post.media.len(),
                                )))
                            }
                            _ => Some(usize::from(
                                tab.active_tile_for_root_post(status_id, post.media.len()),
                            )),
                        }
                    };
                    Some((post, tile))
                });
                if let Some((post, tile)) = target_opt {
                    return self.initiate_post_or_media_playback(tab_id, post, tile, &mut state);
                }
                PluginOutcome::none()
            }
            XMessage::ExternalPlayerMediaReady {
                tab_id,
                status_id,
                media_id,
                is_private,
                disk_path,
                bytes,
                extension,
                fallback_url,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.downloading_player_posts.remove(&status_id);
                }
                let player = self.build_media_player();
                if let Some(p) = disk_path {
                    let target = p.to_string_lossy().into_owned();
                    let key = MediaKey::disk(p);
                    if let Some(tab) = state.tab_mut(tab_id) {
                        tab.media_origs.insert(media_id, key);
                    }
                    self.last_external_media_played = Some(target.clone());
                    let _ = player.play(&target, self.is_sandboxed);
                    return PluginOutcome::none();
                }
                if let Some(raw_bytes) = bytes {
                    if is_private {
                        let eph =
                            MediaKey::ephemeral(format!("x_{tab_id}_orig_{media_id}"));
                        state.media.store_private_bytes(&eph, raw_bytes.clone());
                        if let Some(tab) = state.tab_mut(tab_id) {
                            tab.media_origs.insert(media_id, eph);
                        }
                    }
                    if let Ok(staged) = open_ephemeral_media_player_with(
                        &player,
                        &raw_bytes,
                        Some(&extension),
                        self.is_sandboxed,
                    ) {
                        self.last_external_media_played =
                            Some(staged.to_string_lossy().into_owned());
                        return PluginOutcome::none();
                    }
                }
                self.last_external_media_played = Some(fallback_url.clone());
                let _ = player.play_url(&fallback_url, self.is_sandboxed);
                PluginOutcome::none()
            }
            XMessage::OpenPostInBrowser { tab_id, status_id } => {
                let url = state
                    .tab(tab_id)
                    .and_then(|t| t.find_post(status_id))
                    .map(|p| {
                        if !p.author.handle.is_empty() && p.author.handle != "unknown" {
                            self.endpoints.user_status_url(&p.author.handle, p.status_id)
                        } else {
                            self.endpoints.status_url(p.status_id)
                        }
                    })
                    .unwrap_or_else(|| self.endpoints.status_url(status_id));
                PluginOutcome::none().with_cross_url(
                    Some(tab_id),
                    url,
                    CrossUrlMode::ForceExternal,
                )
            }
            XMessage::ToggleNestedTarget {
                tab_id,
                parent_path,
                target_status_id,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let mut need_fetch = false;
                if let Some(tab) = state.tab_mut(tab_id) {
                    let expanded = nested_replies::toggle_single_nested_target(
                        tab,
                        parent_path,
                        target_status_id,
                    );
                    if expanded && tab.find_post(target_status_id).is_none() {
                        need_fetch = true;
                    }
                }
                if need_fetch {
                    return PluginOutcome::from_task(self.spawn_inline_thread_fetch(
                        tab_id,
                        None,
                        target_status_id,
                        false,
                        is_priv,
                        &mut state,
                    ));
                }
                PluginOutcome::none()
            }
            XMessage::ExpandAllRepliesInline {
                tab_id,
                parent_path,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let fetch_sid = state.tab_mut(tab_id).and_then(|tab| {
                    let (_expanded_any, missing) =
                        nested_replies::toggle_all_nested_under_path(tab, parent_path);
                    missing
                });
                if let Some(sid) = fetch_sid {
                    return PluginOutcome::from_task(self.spawn_inline_thread_fetch(
                        tab_id,
                        Some(parent_path),
                        sid,
                        sid == parent_path.leaf_id(),
                        is_priv,
                        &mut state,
                    ));
                }
                PluginOutcome::none()
            }
            XMessage::UnnestPath { tab_id, path } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = nested_replies::unnest_at_path_and_advance_focus(tab, path);
                }
                PluginOutcome::none()
            }
            XMessage::InlineThreadFetched {
                tab_id,
                trigger_path,
                focal_status_id,
                auto_expand_replies,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let mut thumb_task = PluginTask::none();
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.loading_inline_threads.remove(&focal_status_id);
                    if let Ok(outcome_box) = result {
                        let fetched = outcome_box.thread;
                        let mut new_posts = Vec::new();
                        for anc in &fetched.ancestors {
                            if anc.status_id != 0 && !anc.is_tombstone {
                                tab.insert_inline_resolved_post(anc.status_id, anc.clone());
                                new_posts.push(anc.clone());
                            }
                        }
                        if let Some(ref fp) = fetched.focal_post
                            && fp.status_id != 0
                            && !fp.is_tombstone
                        {
                            tab.insert_inline_resolved_post(fp.status_id, fp.clone());
                            new_posts.push(fp.clone());
                        }
                        for (rp, _) in &fetched.replies {
                            if rp.status_id != 0 && !rp.is_tombstone {
                                tab.insert_inline_resolved_post(rp.status_id, rp.clone());
                                new_posts.push(rp.clone());
                            }
                        }
                        if auto_expand_replies
                            && let Some(p_path) = trigger_path
                        {
                            let proj = tab.projection(&self.settings);
                            if let Some(post) = tab.find_post(p_path.leaf_id()).cloned() {
                                let targets = nested_replies::direct_nestable_targets_for_post(
                                    &post,
                                    &p_path,
                                    &proj.backlinks,
                                );
                                let _ = tab
                                    .stream
                                    .reply_tree
                                    .expand_targets(p_path.as_slice().to_vec(), targets);
                            }
                        }
                        let existing_thumbs = tab.media_thumbs.clone();
                        thumb_task = self.spawn_thumbnail_downloads_for_posts(
                            tab_id,
                            &new_posts,
                            &existing_thumbs,
                            is_priv,
                        );
                    }
                }
                PluginOutcome::from_task(thumb_task)
            }
            XMessage::ActivateNestedMediaTile {
                tab_id,
                path,
                tile_idx,
            } => self.handle_nested_media_tile_activation(tab_id, path, tile_idx, &mut state),
            XMessage::ToggleNestedMediaZoom {
                tab_id,
                path,
                tile_idx,
            } => self.handle_nested_media_zoom_toggle(tab_id, path, tile_idx, &mut state),
            XMessage::RevealNestedSensitiveTile {
                tab_id,
                path,
                tile_idx,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.stream.reveal_sensitive_media(
                        path.root_id(),
                        Some(XSubKey::NestedPost {
                            path,
                            media_tile: Some(tile_idx),
                        }),
                    );
                }
                PluginOutcome::none()
            }
            XMessage::TogglePostSelection { tab_id, status_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.toggle_card_selected(status_id);
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ClearPostSelection(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.clear_selection();
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleSelectedOnly(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.toggle_selected_only();
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::SavePostMedia {
                tab_id,
                status_id,
                attachment_idx,
                save_as,
            } => {
                let is_private = ctx.is_private || state.is_tab_private(tab_id);
                let Some(post) = state.tab(tab_id).and_then(|t| t.find_post(status_id).cloned())
                else {
                    return PluginOutcome::none();
                };
                let eff_idx = if attachment_idx < post.media.len() {
                    attachment_idx
                } else {
                    0
                };
                let Some(att) = post.media.get(eff_idx).cloned() else {
                    return PluginOutcome::none();
                };

                let orig_key_opt = state
                    .tab(tab_id)
                    .and_then(|t| t.media_origs.get(&att.media_id))
                    .cloned();
                let disk_candidates: Vec<PathBuf> = Vec::new();
                let local_disk_path = (!is_private)
                    .then(|| {
                        orig_key_opt
                            .as_ref()
                            .and_then(|k| k.as_disk_path())
                            .map(std::path::Path::to_path_buf)
                    })
                    .flatten();
                let ext_override = orig_key_opt
                    .as_ref()
                    .and_then(|k| state.media.get_private_bytes(k))
                    .and_then(|b| {
                        crate::model::store::verify_image_bytes(&b)
                            .or_else(|| crate::model::store::verify_mp4_bytes(&b).then_some("mp4"))
                    });
                let suggested_filename = media_tasks::suggested_saved_media_filename(
                    &post,
                    eff_idx,
                    &att,
                    local_disk_path.as_deref(),
                    ext_override,
                );

                let store_opt = (!is_private).then(|| self.store.clone()).flatten();
                let has_remote = store_opt.is_some()
                    || (matches!(att.kind, XMediaKind::Video | XMediaKind::Gif)
                        && (att.video_mp4_url.is_some() || !att.full_urls.is_empty()))
                    || !att.full_urls.is_empty()
                    || !att.thumb_url.is_empty();
                let remote_fetcher = has_remote.then(|| {
                    let client = self.client.clone();
                    let att_for_fetch = att.clone();
                    let post_status_id = post.status_id;
                    MediaBytesFetcher::new(move || {
                        let client = client.clone();
                        let att = att_for_fetch.clone();
                        let store_for_task = store_opt.clone();
                        async move {
                            // Check XStore SQLite/disk tiers off the GUI thread first.
                            if let Some(store) = store_for_task {
                                let mid = att.media_id.clone();
                                let disk_hit = match tokio::runtime::Handle::try_current() {
                                    Ok(h) => h
                                        .spawn_blocking(move || {
                                            store
                                                .find_orig_media_path(&mid)
                                                .and_then(|p| std::fs::read(p).ok())
                                                .filter(|b| !b.is_empty())
                                        })
                                        .await
                                        .ok()
                                        .flatten(),
                                    Err(_) => store
                                        .find_orig_media_path(&mid)
                                        .and_then(|p| std::fs::read(p).ok())
                                        .filter(|b| !b.is_empty()),
                                };
                                if let Some(bytes) = disk_hit {
                                    return Ok(bytes);
                                }
                            }
                            let fetched = if matches!(att.kind, XMediaKind::Video | XMediaKind::Gif)
                            {
                                if let Some(ref mp4_url) = att.video_mp4_url {
                                    fetch_verified_mp4_bytes(
                                        &client,
                                        mp4_url,
                                        RequestPriority::Interactive,
                                    )
                                    .await
                                    .map(|(b, _)| b)
                                } else if !att.full_urls.is_empty() {
                                    fetch_verified_image_bytes(
                                        &client,
                                        &att.full_urls,
                                        RequestPriority::Interactive,
                                    )
                                    .await
                                    .map(|(b, _)| b)
                                } else {
                                    None
                                }
                            } else if !att.full_urls.is_empty() {
                                fetch_verified_image_bytes(
                                    &client,
                                    &att.full_urls,
                                    RequestPriority::Interactive,
                                )
                                .await
                                .map(|(b, _)| b)
                            } else if !att.thumb_url.is_empty() {
                                fetch_verified_image_bytes(
                                    &client,
                                    std::slice::from_ref(&att.thumb_url),
                                    RequestPriority::Interactive,
                                )
                                .await
                                .map(|(b, _)| b)
                            } else {
                                None
                            };
                            fetched.ok_or_else(|| {
                                format!(
                                    "Failed to load media attachment {eff_idx} for post {post_status_id}"
                                )
                            })
                        }
                    })
                });

                PluginOutcome::none().with_saved_media_export(SavedMediaExportRequest {
                    tab_id: Some(tab_id),
                    cached_key: orig_key_opt,
                    fallback_key: None,
                    disk_candidates,
                    remote_fetcher,
                    suggested_filename,
                    save_as,
                    from_lightbox: false,
                })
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
                self.default_rolling_cache_dir = Some(pctx.rolling_cache_dir.clone());
                self.saved_media_dir = pctx.saved_media_dir.clone();
                self.default_saved_media_dir = Some(pctx.saved_media_dir.clone());
                self.sync_storage_and_stepper_drafts();
                self.rebuild_store();
                self.is_sandboxed = pctx.is_sandboxed;
                self.external_player_command = pctx.external_player_command.clone();
                self.yt_dlp_command = pctx.yt_dlp_command.clone();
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
                    tab.set_display_mode(default_mode);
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
                    tab.set_display_mode(default_mode);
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
                let eff_priv = is_private || state.is_tab_private(tab_id);
                let default_mode = self.settings.default_conversation_mode;
                let tab = state.tab_or_default(tab_id, eff_priv);
                if !tab.has_loaded_content() && !tab.loading {
                    tab.set_display_mode(default_mode);
                    let task = self.spawn_route_load(tab_id, &route, eff_priv, tab);
                    return PluginOutcome::from_task(task);
                }
                PluginOutcome::from_task(
                    self.rehydrate_evicted_expanded_originals(tab_id, eff_priv, &mut state),
                )
            }
            PluginEvent::AllPrivateClosed => {
                self.cookie_store.shared().clear_private_overlay();
                self.client.clear_guest_token();
                self.composer.private = XComposerLane::default();
                scry_runtime::purge_ephemeral_player_files();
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
            }
            | PluginEvent::ContainerInputsChanged {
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
                        child_tab.set_display_mode(default_mode);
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
                if let Some(nested_cmd) = NestedStreamCommand::from_action_name(action_id.as_str())
                {
                    struct XInlineNestedAdapter<'a> {
                        items: &'a [XStreamItem],
                        by_id: &'a HashMap<u64, XPost>,
                        backlinks: &'a HashMap<u64, Vec<nested_replies::XReplyBacklink>>,
                    }

                    impl InlineNestedAdapter<XSubKey> for XInlineNestedAdapter<'_> {
                        fn nested_path<'a>(&self, sub: &'a XSubKey) -> Option<&'a [u64]> {
                            match sub {
                                XSubKey::NestedPost { path, .. } if path.len >= 2 => {
                                    Some(path.as_slice())
                                }
                                _ => None,
                            }
                        }

                        fn make_nested_sub_key(&self, path: NestedPath) -> Option<XSubKey> {
                            XNestedPath::from_slice(&path).map(|p| XSubKey::NestedPost {
                                path: p,
                                media_tile: None,
                            })
                        }

                        fn can_step_into_child(&self, sub: Option<&XSubKey>) -> bool {
                            !matches!(sub, Some(XSubKey::QuotedPost(_)))
                        }

                        fn lazy_child_targets(
                            &self,
                            _root_idx: usize,
                            parent_slice: &[u64],
                        ) -> Vec<u64> {
                            let Some(parent_path) = XNestedPath::from_slice(parent_slice) else {
                                return Vec::new();
                            };
                            let Some(parent_post) = self.by_id.get(&parent_path.leaf_id()) else {
                                return Vec::new();
                            };
                            let mut targets = nested_replies::direct_nestable_targets_for_post(
                                parent_post,
                                &parent_path,
                                self.backlinks,
                            );
                            // At root, an embedded quoted_post is already rendered inline on the
                            // root card; exclude it from auto-expanded reply targets unless it is
                            // also a direct reply target so quote-only posts fall through to
                            // `XSubKey::QuotedPost`.
                            if parent_path.len == 1
                                && let Some(ref qp) = parent_post.quoted_post
                                && parent_post.in_reply_to_status_id != Some(qp.status_id)
                                && !self.backlinks.get(&parent_post.status_id).is_some_and(|bls| {
                                    bls.iter().any(|b| b.status_id == qp.status_id)
                                })
                            {
                                targets.retain(|&id| id != qp.status_id);
                            }
                            targets
                        }

                        fn jump_target_key(&self, root_idx: usize, sub: &XSubKey) -> Option<u64> {
                            match sub {
                                XSubKey::NestedPost { path, .. } => {
                                    let sid = path.leaf_id();
                                    (sid != 0).then_some(sid)
                                }
                                XSubKey::QuotedPost(quoted_sid) => {
                                    let sid = if *quoted_sid != 0 {
                                        Some(*quoted_sid)
                                    } else {
                                        self.items.get(root_idx).and_then(|it| match it {
                                            XStreamItem::Post { post, .. } => {
                                                post.quoted_post.as_ref().map(|qp| qp.status_id)
                                            }
                                            _ => None,
                                        })
                                    };
                                    sid.filter(|&id| id != 0)
                                }
                                _ => None,
                            }
                        }
                    }

                    let settings_snap = self.settings.clone();
                    let mut activate_quoted: Option<(u64, u64, String)> = None;
                    let mut open_thread_fallback: Option<(u64, Option<String>)> = None;
                    let outcome = if let Some(tab) = state.tab_mut(tab_id) {
                        let proj = tab.projection(&settings_snap);
                        let items = &proj.items;
                        if nested_cmd == NestedStreamCommand::Stream(StreamCommand::ToggleSelection)
                        {
                            if items.is_empty() {
                                return PluginOutcome::none();
                            }
                            tab.stream.clamp_focus_index(items.len());
                            if matches!(
                                items.get(tab.stream.focused_idx),
                                Some(
                                    XStreamItem::ShowMoreReplies { .. }
                                        | XStreamItem::LoadMoreTimeline { .. }
                                ) | None
                            ) {
                                return PluginOutcome::none();
                            }
                        }
                        let item_keys: Vec<u64> =
                            items.iter().map(XStreamItem::stream_key).collect();
                        let adapter = XInlineNestedAdapter {
                            items,
                            by_id: &proj.by_id,
                            backlinks: &proj.backlinks,
                        };
                        let res = tab.stream.execute_inline_nested_command(
                            nested_cmd,
                            &item_keys,
                            &adapter,
                            80.0,
                        );
                        if res.expanded_children {
                            tab.bump_content_revision();
                        }

                        if !res.handled {
                            match nested_cmd {
                                NestedStreamCommand::NestChild => {
                                    if !matches!(
                                        tab.stream.sub_focus,
                                        Some(
                                            XSubKey::NestedPost { .. } | XSubKey::QuotedPost(_)
                                        )
                                    ) && let Some(XStreamItem::Post { post, .. }) =
                                        items.get(tab.stream.focused_idx)
                                        && let Some(ref qp) = post.quoted_post
                                        && qp.status_id != 0
                                    {
                                        tab.stream.sub_focus =
                                            Some(XSubKey::QuotedPost(qp.status_id));
                                        return PluginOutcome::none().with_scroll_intent(
                                            ScrollIntent {
                                                tab_id,
                                                scroller: StreamScrollerKind::Primary,
                                                op: ScrollOp::AlignItem {
                                                    item_key: clamp_stream_item_key(
                                                        post.status_id,
                                                    ),
                                                    sub_path: None,
                                                    slot: ScrollSlot::Body,
                                                    mode: ScrollAlignMode::FocusStep {
                                                        is_down: true,
                                                    },
                                                },
                                            },
                                        );
                                    }
                                    return PluginOutcome::none();
                                }
                                NestedStreamCommand::NestParent => {
                                    if matches!(tab.stream.sub_focus, Some(XSubKey::QuotedPost(_)))
                                        && let Some(XStreamItem::Post { post, .. }) =
                                            items.get(tab.stream.focused_idx)
                                    {
                                        tab.stream.sub_focus = None;
                                        return PluginOutcome::none().with_scroll_intent(
                                            ScrollIntent {
                                                tab_id,
                                                scroller: StreamScrollerKind::Primary,
                                                op: ScrollOp::AlignItem {
                                                    item_key: clamp_stream_item_key(
                                                        post.status_id,
                                                    ),
                                                    sub_path: None,
                                                    slot: ScrollSlot::Body,
                                                    mode: ScrollAlignMode::FocusStep {
                                                        is_down: false,
                                                    },
                                                },
                                            },
                                        );
                                    }
                                    return PluginOutcome::none();
                                }
                                NestedStreamCommand::NextNested => {
                                    if let Some(XStreamItem::Post { post, .. }) =
                                        items.get(tab.stream.focused_idx)
                                        && let Some(ref qp) = post.quoted_post
                                    {
                                        activate_quoted = Some((
                                            post.status_id,
                                            qp.status_id,
                                            qp.author.handle.clone(),
                                        ));
                                    }
                                }
                                NestedStreamCommand::PrevNested => {
                                    tab.stream.sub_focus = None;
                                    return PluginOutcome::none();
                                }
                                NestedStreamCommand::JumpToNestedPost => {
                                    if let Some(target_sid) = res.jump_target_not_local {
                                        let hint = tab
                                            .find_post(target_sid)
                                            .map(|p| p.author.handle.clone())
                                            .or_else(|| {
                                                items.get(tab.stream.focused_idx).and_then(|it| {
                                                    match it {
                                                        XStreamItem::Post { post, .. } => post
                                                            .quoted_post
                                                            .as_ref()
                                                            .filter(|qp| qp.status_id == target_sid)
                                                            .map(|qp| qp.author.handle.clone()),
                                                        _ => None,
                                                    }
                                                })
                                            });
                                        open_thread_fallback = Some((target_sid, hint));
                                    }
                                }
                                _ => {}
                            }
                            None
                        } else if matches!(
                            nested_cmd,
                            NestedStreamCommand::Stream(
                                StreamCommand::ToggleSelection
                                    | StreamCommand::ClearSelection
                                    | StreamCommand::ToggleSelectedOnly
                            )
                        ) {
                            if res.selection_changed {
                                self.clamp_tab_focus_after_filter_change(tab);
                            }
                            Some(PluginOutcome::none())
                        } else if let Some(y) = res.scroll_to_y {
                            Some(PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::ScrollToY(y),
                            }))
                        } else if let Some(delta) = res.scroll_delta {
                            let vp_w = tab.stream.viewport_width.max(320.0);
                            let vp_h = tab.stream.viewport_height.max(240.0);
                            let empty_own = HashSet::new();
                            let est_heights: Vec<f32> = items
                                .iter()
                                .map(|it| {
                                    let spec = card_spec::build_stream_item_card_spec_with_index(
                                        it,
                                        tab,
                                        &settings_snap,
                                        1.0,
                                        false,
                                        scry_core::TimestampDisplayMode::SystemTime,
                                        &proj.by_id,
                                        &proj.backlinks,
                                        &empty_own,
                                        ctx.is_private,
                                        &|_| false,
                                    );
                                    scry_core::compute_universal_card_geometry(
                                        &spec,
                                        settings_snap.card_width_mode,
                                        settings_snap.max_card_width as f32,
                                        vp_w,
                                        vp_h,
                                        32.0,
                                        false,
                                        None,
                                    )
                                    .2
                                    .max(24.0)
                                })
                                .collect();
                            let _ = tab.stream.clamp_focus_to_viewport(
                                &est_heights,
                                scry_core::VIRTUAL_STREAM_CARD_SPACING,
                                16.0,
                            );
                            Some(PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::ScrollBy(delta),
                            }))
                        } else if let Some(target) = res.scroll_target {
                            Some(
                                scroll_intent_from_target(tab_id, items, target).map_or_else(
                                    PluginOutcome::none,
                                    |intent| PluginOutcome::none().with_scroll_intent(intent),
                                ),
                            )
                        } else {
                            Some(PluginOutcome::none())
                        }
                    } else {
                        Some(PluginOutcome::none())
                    };
                    if let Some(out) = outcome {
                        return out;
                    }
                    if let Some((origin_sid, quoted_sid, q_handle)) = activate_quoted {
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
                    if let Some((target_status_id, author_hint)) = open_thread_fallback {
                        let hint =
                            author_hint.filter(|h| !h.trim().is_empty() && h != "unknown");
                        let route = XRoute::ConversationThread {
                            status_id: target_status_id,
                            author_hint: hint,
                        };
                        let title = route.default_title();
                        return PluginOutcome::none()
                            .with_nav(Some(tab_id), NavAction::OpenNew { title, route });
                    }
                    return PluginOutcome::none();
                }
                match action_id.as_str() {
                    STREAM_ACTION_ACTIVATE
                    | scry_core::STREAM_ACTION_OPEN_BACKGROUND
                    | scry_core::STREAM_ACTION_OPEN_PRIVATE
                    | scry_core::STREAM_ACTION_OPEN_PRIVATE_BACKGROUND => {
                        let is_plain_activate = action_id == STREAM_ACTION_ACTIVATE;
                        let in_background = matches!(
                            action_id.as_str(),
                            scry_core::STREAM_ACTION_OPEN_BACKGROUND
                                | scry_core::STREAM_ACTION_OPEN_PRIVATE_BACKGROUND
                        );
                        let force_private = matches!(
                            action_id.as_str(),
                            scry_core::STREAM_ACTION_OPEN_PRIVATE
                                | scry_core::STREAM_ACTION_OPEN_PRIVATE_BACKGROUND
                        );
                        let make_nav_outcome =
                            |title: String, route: XRoute| -> PluginOutcome<XRoute, XMessage> {
                                let nav = if in_background {
                                    NavAction::OpenBackground { title, route }
                                } else {
                                    NavAction::OpenNew { title, route }
                                };
                                if force_private {
                                    PluginOutcome::none().with_private_nav(Some(tab_id), nav)
                                } else {
                                    PluginOutcome::none().with_nav(Some(tab_id), nav)
                                }
                            };
                        if is_plain_activate {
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
                        }
                        if let Some(nested_post) = state.tab(tab_id).and_then(|t| {
                            let Some(XSubKey::NestedPost { path, .. }) = t.stream.sub_focus else {
                                return None;
                            };
                            t.find_post(path.leaf_id()).cloned()
                        }) {
                            let route = XRoute::ConversationThread {
                                status_id: nested_post.status_id,
                                author_hint: Some(nested_post.author.handle),
                            };
                            let title = route.default_title();
                            return make_nav_outcome(title, route);
                        }
                        let item_opt = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            items.get(t.stream.focused_idx).cloned()
                        });
                        match item_opt {
                            Some(XStreamItem::CollapsedFilterStub { post, .. })
                                if is_plain_activate =>
                            {
                                self.update(
                                    ctx,
                                    state,
                                    XMessage::ToggleFilterStubExpanded {
                                        tab_id,
                                        status_id: post.status_id,
                                    },
                                )
                            }
                            Some(XStreamItem::ShowMoreReplies { cursor_item })
                                if is_plain_activate =>
                            {
                                self.update(
                                    ctx,
                                    state,
                                    XMessage::ExpandReplyCursor {
                                        tab_id,
                                        cursor: cursor_item.cursor,
                                    },
                                )
                            }
                            Some(XStreamItem::LoadMoreTimeline { .. }) if is_plain_activate => {
                                self.update(ctx, state, XMessage::LoadNextTimelinePage(tab_id))
                            }
                            Some(XStreamItem::Trend { trend }) => {
                                if is_plain_activate {
                                    self.update(
                                        ctx,
                                        state,
                                        XMessage::ActivateTrend {
                                            tab_id,
                                            query: trend.query,
                                        },
                                    )
                                } else {
                                    let route = XRoute::Search {
                                        query: trend.query,
                                        tab: Default::default(),
                                    };
                                    let title = route.default_title();
                                    make_nav_outcome(title, route)
                                }
                            }
                            Some(XStreamItem::Post { post, is_focal, .. })
                                if !is_focal || force_private =>
                            {
                                let route = XRoute::ConversationThread {
                                    status_id: post.status_id,
                                    author_hint: Some(post.author.handle.clone()),
                                };
                                let title = route.default_title();
                                make_nav_outcome(title, route)
                            }
                            _ => PluginOutcome::none(),
                        }
                    }
                    STREAM_ACTION_ZOOM_MEDIA => {
                        if let Some((path, tile_idx)) = state.tab(tab_id).and_then(|t| {
                            let Some(XSubKey::NestedPost { path, media_tile }) = t.stream.sub_focus
                            else {
                                return None;
                            };
                            let count = t.find_post(path.leaf_id()).map_or(1, |p| p.media.len());
                            let ti = t.active_tile_for_nested_path(path, media_tile, count);
                            Some((path, ti))
                        }) {
                            return self.handle_nested_media_zoom_toggle(
                                tab_id,
                                path,
                                tile_idx,
                                &mut state,
                            );
                        }
                        let target_opt = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            let XStreamItem::Post { post, .. } = items.get(t.stream.focused_idx)?
                            else {
                                return None;
                            };
                            let tile_idx =
                                t.active_tile_for_root_post(post.status_id, post.media.len());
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
                    STREAM_ACTION_OPEN_LIGHTBOX => {
                        let is_private = state.is_tab_private(tab_id);
                        let req_opt = state.tab(tab_id).and_then(|t| {
                            self.build_lightbox_request(t, is_private)
                        });
                        if let Some(req) = req_opt {
                            PluginOutcome::none().with_open_lightbox(req)
                        } else {
                            PluginOutcome::none()
                        }
                    }
                    ACTION_MEDIA_TILE_1 | ACTION_MEDIA_TILE_2 | ACTION_MEDIA_TILE_3
                    | ACTION_MEDIA_TILE_4 => {
                        let tile_idx: u8 = match action_id.as_str() {
                            ACTION_MEDIA_TILE_1 => 0,
                            ACTION_MEDIA_TILE_2 => 1,
                            ACTION_MEDIA_TILE_3 => 2,
                            _ => 3,
                        };
                        if let Some(path) = state.tab(tab_id).and_then(|t| match t.stream.sub_focus {
                            Some(XSubKey::NestedPost { path, .. }) => Some(path),
                            _ => None,
                        }) {
                            return self.handle_nested_media_tile_activation(
                                tab_id,
                                path,
                                tile_idx,
                                &mut state,
                            );
                        }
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
                    STREAM_ACTION_PREV_ATTACHMENT | ACTION_MEDIA_TILE_PREV => {
                        self.cycle_focused_media_tile(tab_id, false, &mut state)
                    }
                    STREAM_ACTION_NEXT_ATTACHMENT | ACTION_MEDIA_TILE_NEXT => {
                        self.cycle_focused_media_tile(tab_id, true, &mut state)
                    }
                    STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND => {
                        self.handle_toggle_post_media_expand(tab_id, &mut state)
                    }
                    STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND => {
                        self.handle_toggle_all_media_expand(tab_id, &mut state)
                    }
                    STREAM_ACTION_COPY_TEXT => {
                        if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                            let text = if !post.text.trim().is_empty() {
                                post.text
                            } else {
                                self.canonical_post_url(&post)
                            };
                            if !text.is_empty() {
                                return PluginOutcome::none()
                                    .with_clipboard(ClipboardPayload::Text(text));
                            }
                        } else if let Some(trend_txt) = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            match items.get(t.stream.focused_idx)? {
                                XStreamItem::Trend { trend } => Some(trend.name.clone()),
                                _ => None,
                            }
                        })
                            && !trend_txt.is_empty()
                        {
                            return PluginOutcome::none()
                                .with_clipboard(ClipboardPayload::Text(trend_txt));
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_TOGGLE_INLINE_EXPAND => {
                        if let Some((path, tile_idx)) = state.tab(tab_id).and_then(|t| {
                            let Some(XSubKey::NestedPost { path, media_tile }) = t.stream.sub_focus
                            else {
                                return None;
                            };
                            let post = t.find_post(path.leaf_id())?;
                            let ti = t.active_tile_for_nested_path(path, media_tile, post.media.len());
                            (!post.media.is_empty()).then_some((path, ti))
                        }) {
                            return self.handle_nested_media_tile_activation(
                                tab_id,
                                path,
                                tile_idx,
                                &mut state,
                            );
                        }
                        let item_opt = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            let it = items.get(t.stream.focused_idx)?.clone();
                            let tile_idx = match &it {
                                XStreamItem::Post { post, .. } => {
                                    t.active_tile_for_root_post(post.status_id, post.media.len())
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
                            Some((XStreamItem::Post { post, .. }, _))
                                if state
                                    .tab(tab_id)
                                    .is_some_and(|t| t.stream.is_filter_stub_expanded(post.status_id)) =>
                            {
                                self.update(
                                    ctx,
                                    state,
                                    XMessage::ToggleFilterStubExpanded {
                                        tab_id,
                                        status_id: post.status_id,
                                    },
                                )
                            }
                            _ => PluginOutcome::none(),
                        }
                    }
                    STREAM_ACTION_TOGGLE_POST_NESTING => {
                        let root_sid = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            match items.get(t.stream.focused_idx)? {
                                XStreamItem::Post { post, .. } => Some(post.status_id),
                                _ => None,
                            }
                        });
                        if let Some(sid) = root_sid {
                            return self.update(
                                ctx,
                                state,
                                XMessage::ExpandAllRepliesInline {
                                    tab_id,
                                    parent_path: XNestedPath::root(sid),
                                },
                            );
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_TOGGLE_SUB_NESTING => {
                        let target_path = state.tab(tab_id).and_then(|t| {
                            if let Some(XSubKey::NestedPost { path, .. }) = t.stream.sub_focus {
                                return Some(path);
                            }
                            let items = self.projected_items_for_tab(t);
                            match items.get(t.stream.focused_idx)? {
                                XStreamItem::Post { post, .. } => Some(XNestedPath::root(post.status_id)),
                                _ => None,
                            }
                        });
                        if let Some(path) = target_path {
                            return self.update(
                                ctx,
                                state,
                                XMessage::ExpandAllRepliesInline {
                                    tab_id,
                                    parent_path: path,
                                },
                            );
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_CLOSE_NESTED => {
                        let focused_path = state.tab(tab_id).and_then(|t| match t.stream.sub_focus {
                            Some(XSubKey::NestedPost { path, .. }) if path.len >= 2 => Some(path),
                            _ => None,
                        });
                        if let Some(path) = focused_path {
                            return self.update(ctx, state, XMessage::UnnestPath { tab_id, path });
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_OPEN_EXTERNAL_MEDIA | ACTION_OPEN_EXTERNAL_PLAYER => {
                        if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                            return self.update(
                                ctx,
                                state,
                                XMessage::OpenPostInPlayer {
                                    tab_id,
                                    status_id: post.status_id,
                                },
                            );
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_OPEN_IN_BROWSER => {
                        if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                            return self.update(
                                ctx,
                                state,
                                XMessage::OpenPostInBrowser {
                                    tab_id,
                                    status_id: post.status_id,
                                },
                            );
                        }
                        if let Some(route) = state.route(tab_id).cloned() {
                            return PluginOutcome::none().with_cross_url(
                                Some(tab_id),
                                route.canonical_url(),
                                CrossUrlMode::ForceExternal,
                            );
                        }
                        PluginOutcome::none()
                    }
                    ACTION_ACTIVATE_QUOTED => {
                        let quoted_target = self.focused_post_in_tab(&state, tab_id).and_then(|p| {
                            let qp = p.quoted_post.as_ref()?;
                            Some((p.status_id, qp.status_id, qp.author.handle.clone()))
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
                    STREAM_ACTION_TOGGLE_MEDIA_ONLY => {
                        self.update(ctx, state, XMessage::ToggleMediaOnly(tab_id))
                    }
                    ACTION_TOGGLE_THREAD_MODE => {
                        self.update(ctx, state, XMessage::ToggleConversationMode(tab_id))
                    }
                    ACTION_LOAD_MORE_FOCAL => {
                        self.update(ctx, state, XMessage::LoadMoreFocal(tab_id))
                    }
                    ACTION_LOAD_MORE_SELECTED => {
                        let selected = state.tab(tab_id).and_then(|t| {
                            if let Some(XSubKey::NestedPost { path, .. }) = t.stream.sub_focus {
                                return Some((path.leaf_id(), Some(path)));
                            }
                            let items = self.projected_items_for_tab(t);
                            match items.get(t.stream.focused_idx)? {
                                XStreamItem::Post { post, .. } => {
                                    Some((post.status_id, Some(XNestedPath::root(post.status_id))))
                                }
                                XStreamItem::ShowMoreReplies { cursor_item } => {
                                    cursor_item.parent_status_id.map(|pid| (pid, None))
                                }
                                _ => None,
                            }
                        });
                        if let Some(cursor) = state.tab(tab_id).and_then(|t| {
                            let items = self.projected_items_for_tab(t);
                            match items.get(t.stream.focused_idx)? {
                                XStreamItem::ShowMoreReplies { cursor_item } => {
                                    Some(cursor_item.cursor.clone())
                                }
                                _ => None,
                            }
                        }) {
                            return self.update(
                                ctx,
                                state,
                                XMessage::ExpandReplyCursor { tab_id, cursor },
                            );
                        }
                        if let Some((sid, p_opt)) = selected {
                            return self.update(
                                ctx,
                                state,
                                XMessage::LoadMoreForPost {
                                    tab_id,
                                    status_id: sid,
                                    parent_path: p_opt,
                                },
                            );
                        }
                        PluginOutcome::none()
                    }
                    ACTION_TOGGLE_HIDE_BEFORE_OP => self.update(
                        ctx,
                        state,
                        XMessage::ToggleHidePostsBeforeOp(!self.settings.hide_posts_before_op),
                    ),
                    STREAM_ACTION_TOGGLE_AUTO_REFRESH => {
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
                    STREAM_ACTION_REFRESH => self.update(ctx, state, XMessage::RefreshTab(tab_id)),
                    scry_core::STREAM_ACTION_TOGGLE_ARCHIVE_THREAD | ACTION_TOGGLE_PIN_THREAD => {
                        self.update(ctx, state, XMessage::TogglePinThread(tab_id))
                    }
                    scry_core::STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA => {
                        self.update(ctx, state, XMessage::ArchiveThreadFullMedia(tab_id))
                    }
                    STREAM_ACTION_SCREENSHOT_SELECTED => {
                        PluginOutcome::none().with_stream_screenshot(
                            StreamScreenshotIntent::Capture {
                                tab_id,
                                scope: ScreenshotCaptureScope::SelectedOrFocused,
                            },
                        )
                    }
                    STREAM_ACTION_SCREENSHOT_STREAM => {
                        PluginOutcome::none().with_stream_screenshot(
                            StreamScreenshotIntent::Capture {
                                tab_id,
                                scope: ScreenshotCaptureScope::FullStream,
                            },
                        )
                    }
                    STREAM_ACTION_SCREENSHOT_SAVE_AS => PluginOutcome::none()
                        .with_stream_screenshot(StreamScreenshotIntent::SaveAs { tab_id }),
                    STREAM_ACTION_OPEN_FILE_EXPLORER => {
                        if ctx.is_private || state.is_tab_private(tab_id) {
                            return PluginOutcome::none();
                        }
                        let tab_is_archived = state.tab(tab_id).is_some_and(|t| t.is_archived());
                        let target = self.resolve_file_explorer_target_dir(
                            state.route(tab_id),
                            tab_is_archived,
                        );
                        if target.as_os_str().is_empty() {
                            return PluginOutcome::none();
                        }
                        self.opened_folders.push(target.clone());
                        if !self.is_sandboxed {
                            let _ = open_local_folder(&target);
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_SAVE_FOCUSED_MEDIA => {
                        if let Some((status_id, attachment_idx)) =
                            self.focused_post_media_target(&state, tab_id)
                        {
                            return self.update(
                                ctx,
                                state,
                                XMessage::SavePostMedia {
                                    tab_id,
                                    status_id,
                                    attachment_idx,
                                    save_as: false,
                                },
                            );
                        }
                        PluginOutcome::none()
                    }
                    STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS => {
                        if let Some((status_id, attachment_idx)) =
                            self.focused_post_media_target(&state, tab_id)
                        {
                            return self.update(
                                ctx,
                                state,
                                XMessage::SavePostMedia {
                                    tab_id,
                                    status_id,
                                    attachment_idx,
                                    save_as: true,
                                },
                            );
                        }
                        PluginOutcome::none()
                    }
                    _ => PluginOutcome::none(),
                }
            }
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
                    tab.search_query = query;
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_highlight_enabled = enabled;
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchClosed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
                    tab.search_highlight_enabled = false;
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_query = query.clone();
                }
                let matches = state
                    .tab(tab_id)
                    .map(|t| self.matching_indices_for_tab(t, &query))
                    .unwrap_or_default();
                let settings_snap = self.settings.clone();
                if let Some(tab) = state.tab_mut(tab_id) {
                    let items = tab.projected_items_with_settings(&settings_snap);
                    tab.stream.clamp_focus_index(items.len());
                    let prev_idx = tab.stream.focused_idx;
                    let prev_sub = tab.stream.sub_focus;
                    let prev_scroll_y = tab.stream.scroll_y;
                    if let Some(target) = tab.stream.step_search_match(&matches, forward) {
                        if (tab.stream.focused_idx != prev_idx || prev_sub.is_some())
                            && let Some(prev_item) = items.get(prev_idx)
                        {
                            tab.stream.jump_list.record_jump(StreamJumpEntry::new(
                                prev_item.stream_key(),
                                prev_sub,
                                prev_scroll_y,
                            ));
                        }
                        tab.search_cursor = matches
                            .iter()
                            .position(|&i| i == tab.stream.focused_idx)
                            .unwrap_or(0);
                        if let Some(intent) = scroll_intent_from_target(tab_id, &items, target) {
                            return PluginOutcome::none().with_scroll_intent(intent);
                        }
                    }
                }
                PluginOutcome::none()
            }
            PluginEvent::AuthRecoveryResolved(res) => {
                self.client.reset_circuit_breaker();
                if let Some(tid) = res.tab_id {
                    let eff_priv = res.is_private || state.is_tab_private(tid);
                    if res.imported_count > 0 || res.is_manual_retry {
                        let Some(route) = state.route(tid).cloned() else {
                            if let Some(tab) = state.tab_mut(tid) {
                                tab.auth_recovery = None;
                            }
                            return PluginOutcome::none();
                        };
                        let tab = state.tab_or_default(tid, eff_priv);
                        tab.auth_recovery = None;
                        return PluginOutcome::from_task(self.spawn_route_load_force_remote(
                            tid, &route, eff_priv, tab,
                        ));
                    }
                    if let Some(tab) = state.tab_mut(tid)
                        && let Some(ref mut rec) = tab.auth_recovery
                    {
                        rec.set_status_feedback(res.status_feedback);
                    }
                    return PluginOutcome::none();
                }

                // Composer panel or global Session & Privacy cookie import
                if res.imported_count > 0 || res.is_manual_retry {
                    let lane = self.composer_lane_mut(res.is_private);
                    lane.auth_recovery = None;
                    lane.status_error = None;
                    if !res.is_private && !res.is_manual_retry {
                        let live_blocked: Vec<(TabId, XRoute)> = state
                            .topology
                            .open_tabs()
                            .iter()
                            .filter_map(|lt| {
                                if lt.is_private {
                                    return None;
                                }
                                let has_rec = state
                                    .tab(lt.tab_id)
                                    .is_some_and(|t| t.auth_recovery.is_some());
                                has_rec.then(|| (lt.tab_id, lt.route.clone()))
                            })
                            .collect();
                        let mut tasks = Vec::new();
                        for (tid, route) in live_blocked {
                            let tab = state.tab_or_default(tid, false);
                            tab.auth_recovery = None;
                            tasks.push(self.spawn_route_load_force_remote(tid, &route, false, tab));
                        }
                        if !tasks.is_empty() {
                            return PluginOutcome::from_task(PluginTask::batch(tasks));
                        }
                    }
                } else if let Some(ref mut rec) =
                    self.composer_lane_mut(res.is_private).auth_recovery
                {
                    rec.set_status_feedback(res.status_feedback);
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
                if tab.stream.clear_selection() {
                    self.clamp_tab_focus_after_filter_change(tab);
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
                                scry_core::MediaExpansionMode::Thumbnail,
                            );
                        }
                        return Some(PluginOutcome::none());
                    }
                }
                None
            }
            PluginInputEvent::RawKeyPress { .. } => None,
            PluginInputEvent::MouseNav { forward } => {
                let action = if forward {
                    STREAM_ACTION_JUMP_FORWARD
                } else {
                    STREAM_ACTION_JUMP_BACK
                };
                Some(self.on_event(ctx, state, PluginEvent::KeybindAction(action.to_string())))
            }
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
        self.build_feed_items(tab_id, snap)
    }

    fn has_feed_items(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        self.tab_has_feed_items(tab_id, snap)
    }

    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)> {
        Some((
            self.settings.card_width_mode,
            self.settings.max_card_width as f32,
        ))
    }

    fn on_tab_closed(&mut self, tab_id: TabId, is_private: bool) {
        if !is_private
            && let Some(ref ms) = self.media_store
        {
            let _ = ms.purge_tab_ephemeral_originals(tab_id);
        }
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        self.build_settings_sections()
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        self.build_settings_section_spec(section_id)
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
        self.client.reset_circuit_breaker();
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.cookie_store
            .shared()
            .sync_shell_privacy_policy(settings);
        self.merged_newest_first = settings.unified_feed_newest_first;
        self.external_player_command = settings.external_player_command.clone();
        self.yt_dlp_command = settings.yt_dlp_command.clone();
        self.global_archive = settings.archive;
        if let Some(ref override_dir) = settings.saved_media_dir_override
            && !override_dir.as_os_str().is_empty()
        {
            self.saved_media_dir = override_dir.clone();
        } else if let Some(ref default_dir) = self.default_saved_media_dir {
            self.saved_media_dir = default_dir.clone();
        }
        if self.settings.archive_override.inherit_global {
            self.rolling_max_age_days_draft = self.global_archive.rolling_max_age_days.to_string();
            self.rolling_max_size_mib_draft = self.global_archive.rolling_max_size_mib.to_string();
        }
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
        if let XRoute::ConversationThread { status_id, .. } = route {
            let tab_pinned = snap.tab(tab_id).is_some_and(|t| t.is_archived());
            if let Some(ref store) = self.store {
                if tab_pinned {
                    return Some(store.thread_screenshots_dir(*status_id));
                }
                return store.pinned_thread_screenshots_dir(*status_id);
            }
            if tab_pinned {
                return self
                    .data_dir
                    .as_ref()
                    .map(|d| d.join("threads").join(status_id.to_string()).join("screenshots"));
            }
        }
        None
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
        let Some(tab) = state.tab(tab_id) else {
            return Err("Tab is not open or has no loaded X stream".to_string());
        };
        let is_private = ctx.is_private || state.is_tab_private(tab_id);
        let route_opt = state.route(tab_id).cloned();

        let base_items = tab.projected_items_unfiltered_by_selection(&self.settings);
        let visible_items = tab.projected_items_with_settings(&self.settings);

        let promote_item = |item: XStreamItem| -> Option<XStreamItem> {
            match item {
                p @ XStreamItem::Post { .. } | p @ XStreamItem::Trend { .. } => Some(p),
                XStreamItem::CollapsedFilterStub { post, depth, .. } => Some(XStreamItem::Post {
                    post,
                    depth,
                    is_focal: false,
                    is_ancestor: false,
                }),
                XStreamItem::ShowMoreReplies { .. } | XStreamItem::LoadMoreTimeline { .. } => None,
            }
        };

        let captured_items: Vec<XStreamItem> = match scope {
            ScreenshotCaptureScope::SelectedOrFocused => {
                if tab.stream.selected_count() > 0 {
                    base_items
                        .into_iter()
                        .filter(|item| match item {
                            XStreamItem::Post { post, .. }
                            | XStreamItem::CollapsedFilterStub { post, .. } => {
                                tab.stream.is_card_selected(post.status_id)
                            }
                            XStreamItem::Trend { .. } => {
                                tab.stream.is_card_selected(item.stream_key())
                            }
                            XStreamItem::ShowMoreReplies { .. }
                            | XStreamItem::LoadMoreTimeline { .. } => false,
                        })
                        .filter_map(promote_item)
                        .collect()
                } else {
                    visible_items
                        .get(tab.stream.focused_idx)
                        .cloned()
                        .and_then(promote_item)
                        .into_iter()
                        .collect()
                }
            }
            ScreenshotCaptureScope::FullStream => visible_items
                .iter()
                .filter(|item| matches!(item, XStreamItem::Post { .. } | XStreamItem::Trend { .. }))
                .cloned()
                .collect(),
        };

        if captured_items.is_empty() {
            return Err("No posts or cards available to screenshot on this tab".to_string());
        }

        let item_ids: Vec<u64> = captured_items
            .iter()
            .map(|item| match item {
                XStreamItem::Post { post, .. }
                | XStreamItem::CollapsedFilterStub { post, .. } => post.status_id,
                XStreamItem::Trend { trend } => trend.rank as u64,
                _ => item.stream_key(),
            })
            .collect();

        let author = captured_items
            .iter()
            .find_map(|item| match item {
                XStreamItem::Post { post, .. } => Some(post.author.handle.clone()),
                _ => None,
            })
            .unwrap_or_default();

        let tab_title = state
            .topology
            .tab_title(tab_id)
            .unwrap_or_default()
            .to_string();

        let (collection, stream_slug, is_container) = if tab.is_merged_container {
            (
                "container".to_string(),
                scry_core::sanitize_filename_slug(&tab_title),
                true,
            )
        } else {
            match &route_opt {
                Some(XRoute::ConversationThread {
                    status_id,
                    author_hint,
                }) => {
                    let handle = author_hint
                        .clone()
                        .or_else(|| {
                            tab.thread
                                .as_ref()
                                .and_then(|t| t.focal_post.as_ref().map(|fp| fp.author.handle.clone()))
                        })
                        .filter(|h| !h.is_empty())
                        .unwrap_or_else(|| "thread".to_string());
                    (handle, status_id.to_string(), false)
                }
                Some(XRoute::UserProfile { handle, tab: ptab }) => {
                    let sub = match ptab {
                        UserProfileTab::Posts => "posts",
                        UserProfileTab::Replies => "replies",
                        UserProfileTab::Media => "media",
                    };
                    ("profile".to_string(), format!("{handle}_{sub}"), false)
                }
                Some(XRoute::HomeTimeline { mode }) => {
                    let sub = match mode {
                        HomeTimelineMode::Following => "following",
                        HomeTimelineMode::ForYou => "for_you",
                    };
                    ("home".to_string(), sub.to_string(), false)
                }
                Some(XRoute::Search { query, .. }) => (
                    "search".to_string(),
                    scry_core::sanitize_filename_slug(query),
                    false,
                ),
                Some(XRoute::Bookmarks) => ("bookmarks".to_string(), "saved".to_string(), false),
                Some(XRoute::List { list_id }) => ("list".to_string(), list_id.to_string(), false),
                Some(XRoute::Trends { woeid, explore_tab }) => (
                    "trends".to_string(),
                    explore_tab
                        .map(|c| c.canonical_slug().to_string())
                        .unwrap_or_else(|| woeid.to_string()),
                    false,
                ),
                None => ("stream".to_string(), tab_id.to_string(), false),
            }
        };

        let mode_slug = match tab.display_mode {
            ConversationDisplayMode::ThreadedTree => "nested",
            ConversationDisplayMode::FlatChronological => "flat",
        };

        let metadata = ScreenshotFilenameContext {
            plugin: X_PLUGIN_ID.to_string(),
            site: "x".to_string(),
            collection,
            stream: stream_slug,
            author,
            title: tab_title,
            mode: mode_slug.to_string(),
            scope,
            item_ids,
            is_container,
        };

        let archive_screenshots_dir = if !is_private
            && let Some(XRoute::ConversationThread { status_id, .. }) = &route_opt
        {
            let tab_pinned = tab.is_archived();
            if let Some(ref store) = self.store {
                if tab_pinned {
                    Some(store.thread_screenshots_dir(*status_id))
                } else {
                    store.pinned_thread_screenshots_dir(*status_id)
                }
            } else if tab_pinned {
                self.data_dir
                    .as_ref()
                    .map(|d| d.join("threads").join(status_id.to_string()).join("screenshots"))
            } else {
                None
            }
        } else {
            None
        };

        let render_width = render_width_override
            .map(|w| (w as f32).clamp(240.0, 4096.0))
            .unwrap_or_else(|| {
                if tab.stream.viewport_width >= 240.0 {
                    tab.stream.viewport_width.clamp(240.0, 4096.0)
                } else {
                    960.0
                }
            });
        let render_height = if tab.stream.viewport_height >= 240.0 {
            tab.stream.viewport_height.clamp(240.0, 4096.0)
        } else {
            720.0
        };

        let mut own_author_ids = HashSet::new();
        if let Some(twid) = self.cookie_store.logged_in_twid(is_private) {
            own_author_ids.insert(twid);
        }

        let mut tab_state = tab.clone();
        tab_state.stream.sub_focus = None;
        tab_state.pending_repost_confirm = None;
        tab_state.pending_delete_confirm = None;
        tab_state.stream.viewport_width = render_width;
        tab_state.stream.viewport_height = render_height;

        let crop_to_content_width = self.settings.card_width_mode != CardWidthMode::Expand;

        let job = XScreenshotJob {
            tab_id,
            tab_state,
            captured_items,
            settings: self.settings.clone(),
            own_author_ids,
            is_private,
            render_width,
            render_height,
            font_scale: 1.0,
            crop_to_content_width,
            effective_theme,
        };

        Ok(PreparedStreamScreenshot {
            plugin_id: X_PLUGIN_ID.to_string(),
            tab_id,
            is_private,
            metadata,
            preformatted_filename: None,
            archive_screenshots_dir,
            payload: Box::new(job),
        })
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        X_CLI_SUBCOMMAND_SPECS
    }

    fn claims_cli_url(&self, ctx: &PluginContext, url: &str) -> bool {
        if XRoute::parse_claimed_url_with_web_origin(url, &self.endpoints.web_origin).is_some() {
            return true;
        }
        if ctx.config_file.exists()
            && let Ok(raw) = std::fs::read_to_string(&ctx.config_file)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            let cfg_origin = val
                .get("web_origin")
                .and_then(serde_json::Value::as_str)
                .or_else(|| {
                    val.get("endpoints")
                        .and_then(|e| e.get("web_origin"))
                        .and_then(serde_json::Value::as_str)
                });
            if let Some(origin) = cfg_origin.map(str::trim).filter(|s| !s.is_empty()) {
                return XRoute::parse_claimed_url_with_web_origin(url, origin).is_some();
            }
        }
        false
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        crate::execute_x_cli_with_context(
            ctx,
            &self.endpoints,
            self.settings.default_trend_woeid,
            subcommand,
            args,
        )
    }

    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &scry_runtime::AgentFetchOptions,
    ) -> Result<scry_runtime::AgentDocument, String> {
        agent_bridge::agent_fetch(ctx, &self.endpoints, url, opts)
    }

    fn agent_search(
        &self,
        ctx: &PluginContext,
        opts: &scry_runtime::AgentSearchOptions,
    ) -> Result<Vec<scry_runtime::AgentSearchHit>, String> {
        agent_bridge::agent_search(ctx, &self.endpoints, opts)
    }

    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_runtime::AgentArchiveListOptions,
    ) -> Result<Vec<scry_runtime::AgentArchiveEntry>, String> {
        agent_bridge::agent_list_archives(ctx, opts)
    }

    fn agent_save_media(
        &self,
        ctx: &PluginContext,
        url: &str,
        post_id: Option<&str>,
        attachment_idx: usize,
        output: Option<&std::path::Path>,
    ) -> Result<scry_runtime::AgentSaveMediaResult, String> {
        agent_bridge::agent_save_media(ctx, &self.endpoints, url, post_id, attachment_idx, output)
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<scry_runtime::AgentArchiveEntry, String> {
        agent_bridge::agent_archive_thread(ctx, &self.endpoints, url)
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        _site: &str,
        _container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        agent_bridge::delete_archive_entry(ctx, thread_id)
    }

    fn archive_runner(&self) -> Option<Arc<dyn scry_runtime::PluginArchiveRunner>> {
        Some(Arc::new(XArchiveRunner))
    }
}

struct XArchiveRunner;

impl scry_runtime::PluginArchiveRunner for XArchiveRunner {
    fn list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_runtime::AgentArchiveListOptions,
    ) -> Result<Vec<scry_runtime::AgentArchiveEntry>, String> {
        agent_bridge::agent_list_archives(ctx, opts)
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        _site: &str,
        _container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        agent_bridge::delete_archive_entry(ctx, thread_id)
    }
}

const fn is_private_flag(is_priv: bool) -> bool {
    is_priv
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
        assert!(!scry_runtime::is_cache_stale(1_700_000_000, 0, 1_700_000_000));
        assert!(!scry_runtime::is_cache_stale(1_000_000_000, 0, 1_800_000_000));

        // stale_after_mins > 0 => stale iff age >= stale_after_mins * 60
        assert!(!scry_runtime::is_cache_stale(1_700_000_000, 15, 1_700_000_000 + 15 * 60 - 1));
        assert!(scry_runtime::is_cache_stale(1_700_000_000, 15, 1_700_000_000 + 15 * 60));
        assert!(scry_runtime::is_cache_stale(1_700_000_000, 15, 1_700_000_000 + 3600));

        // None / non-positive timestamps produce None
        let now_local = chrono::Local
            .with_ymd_and_hms(2026, 6, 15, 14, 30, 0)
            .single()
            .expect("valid local datetime");
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(None, scry_core::TimestampDisplayMode::SystemTime, now_local),
            None
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(Some(0), scry_core::TimestampDisplayMode::Relative, now_local),
            None
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(Some(-5), scry_core::TimestampDisplayMode::RelativeRecent, now_local),
            None
        );

        // Same local date => "Refreshed HH:MM" in SystemTime, relative in Relative / RelativeRecent
        let same_day = chrono::Local
            .with_ymd_and_hms(2026, 6, 15, 9, 5, 0)
            .single()
            .expect("valid same-day datetime");
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            ),
            Some("Refreshed 09:05".to_string())
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::Relative,
                now_local,
            ),
            Some("Refreshed 5h ago".to_string())
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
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
            scry_runtime::format_last_refreshed_pill_at(
                Some(earlier_this_year.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            ),
            Some("Refreshed Mar 04 21:15".to_string())
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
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
            scry_runtime::format_last_refreshed_pill_at(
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

    #[test]
    fn test_cached_sqlite_hydration_skips_remote_unless_stale_or_manual_refresh() {
        use crate::model::post::XAuthor;

        let tmp_dir = std::env::temp_dir().join(format!(
            "scry_x_stale_refresh_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let store = XStore::new(&tmp_dir);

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
            .ingest_thread(&thread, RetentionPolicy::RollingWithArchived, false, cached_ts)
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
                RetentionPolicy::RollingWithArchived,
                cached_ts,
            )
            .expect("ingest cached feed");

        let mut core = XCore::new();
        core.store = Some(store);
        core.is_sandboxed = true;
        core.settings.auto_refresh_stale_pages_mins = 0;

        // 1. Cached thread with auto_refresh_stale_pages_mins == 0 => hydrates & returns empty task
        let thread_route = XRoute::ConversationThread {
            author_hint: Some("rustlang".to_string()),
            status_id: 9001,
        };
        let mut thread_tab = XTabSession::default();
        let task_thread_off = core.spawn_route_load(1, &thread_route, false, &mut thread_tab);
        assert!(task_thread_off.is_empty(), "expected no remote fetch when stale-refresh is Off");
        assert!(!thread_tab.loading);
        assert_eq!(thread_tab.last_refreshed_unix, Some(cached_ts));
        assert!(thread_tab.thread().is_some());

        // 2. Cached timeline with auto_refresh_stale_pages_mins == 0 => hydrates & returns empty task
        let mut feed_tab = XTabSession::default();
        let task_feed_off = core.spawn_route_load(2, &feed_route, false, &mut feed_tab);
        assert!(task_feed_off.is_empty(), "expected no remote fetch for cached timeline when Off");
        assert!(!feed_tab.loading);
        assert_eq!(feed_tab.last_refreshed_unix, Some(cached_ts));
        assert!(feed_tab.timeline().is_some());

        // 3. With auto_refresh_stale_pages_mins = 60 (30m old < 60m) => still fresh, no remote fetch
        core.settings.auto_refresh_stale_pages_mins = 60;
        let mut fresh_tab = XTabSession::default();
        let task_fresh = core.spawn_route_load(3, &thread_route, false, &mut fresh_tab);
        assert!(task_fresh.is_empty(), "30m-old cache should be fresh under 60m threshold");
        assert_eq!(fresh_tab.last_refreshed_unix, Some(cached_ts));

        // 4. With auto_refresh_stale_pages_mins = 15 (30m old >= 15m) => stale, spawns remote fetch!
        core.settings.auto_refresh_stale_pages_mins = 15;
        let mut stale_tab = XTabSession::default();
        let task_stale = core.spawn_route_load(4, &thread_route, false, &mut stale_tab);
        assert!(!task_stale.is_empty(), "30m-old cache should trigger remote refresh under 15m threshold");
        assert!(stale_tab.loading);
        assert_eq!(stale_tab.last_refreshed_unix, Some(cached_ts));

        // 5. Explicit XMessage::RefreshTab ALWAYS spawns a remote refresh even when Off (0)
        core.settings.auto_refresh_stale_pages_mins = 0;
        let pr = scry_runtime::PluginRoute::from_typed(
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
        let mut workspace = scry_runtime::ShellWorkspace::new();
        let _ = workspace.open_window(
            scry_runtime::RuntimeWindowId::unique(),
            tree,
            scry_core::WindowGeometry::default(),
            true,
        );
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        tabs.insert(tab_id, thread_tab, false);
        let mut media = scry_runtime::MediaStore::new();
        let state_ref = PluginStateRef {
            tabs: &mut tabs,
            topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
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

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_default_trend_location_editing_and_card_max_width_input() {
        let mut core = XCore::new();
        let workspace = scry_runtime::ShellWorkspace::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = scry_runtime::MediaStore::new();
        let ctx = PluginUpdateContext::default();

        // 1. Backspacing "Worldwide" must NOT snap the draft back mid-keystroke
        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetDefaultTrendLocationInput("Worldwid".to_string()),
        );
        assert_eq!(core.default_trend_location_draft, "Worldwid");

        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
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
                topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetDefaultTrendLocationInput("united".to_string()),
        );
        assert_eq!(core.default_trend_location_draft, "united");

        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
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
                topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
                media: &mut media,
            },
            XMessage::SetMaxCardWidthInput("920".to_string()),
        );
        assert_eq!(core.settings.max_card_width, 920);
        let _ = core.update(
            ctx,
            PluginStateRef {
                tabs: &mut tabs,
                topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, None, &[]),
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
        let workspace = scry_runtime::ShellWorkspace::new();
        let mut tabs: PluginTabStore<XTabSession> = PluginTabStore::new();
        let mut media = scry_runtime::MediaStore::new();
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
                        media: &mut scry_runtime::MediaStore,
                        action: &str| {
            core.on_event(
                ctx,
                PluginStateRef {
                    tabs,
                    topology: scry_runtime::PluginTopology::new(&workspace, X_PLUGIN_ID, Some(tab_id), &[]),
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
}
