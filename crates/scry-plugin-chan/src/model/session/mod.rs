use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::model::api::catalog::CatalogThread;
use crate::model::api::index::{IndexPage, PageThread};
use crate::model::api::post::{Post, QuoteTarget};
use crate::model::api::posting::{DeletePostRequest, PostSubmissionOutcome};
use crate::model::api::Thread;
use crate::model::db::ArchivedThreadRecord;
pub use crate::model::draft::{
    DeleteConfirmationState, PostDestination, PostDestinationOption, PostDraft,
};
use crate::model::filter::FilterRule;
pub use scry_core::{
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE, ScreenshotFilenameConfig, ScreenshotStorageMode,
    sanitize_filename_slug,
};
use crate::model::tab::{ChanRoute, TabKind};

mod actions;
mod filtering;
mod navigation;
mod types;
mod views;
#[cfg(test)]
mod tests;

pub use filtering::*;
pub use types::*;
pub use views::{EstimatedScrubTarget, HeadlessBoundsLayoutKey};

/// Toolkit-free per-tab domain session owning a route-typed [`RouteSession`], sibling [`PostDraft`],
/// embedded [`scry_core::VirtualStream`] (including [`scry_core::InlineReplyTree`], per-path
/// `active_attachments`, and [`scry_core::StreamJumpList`]), and monotonic [`SessionRevisions`]
/// for pull-based view reconciliation.
#[derive(Debug, Clone)]
pub struct TabSession {
    route: RouteSession,
    stream: scry_core::VirtualStream<NestedReplyPath>,
    draft: PostDraft,
    delete_confirm: Option<DeleteConfirmationState>,
    search_filter: String,
    active_poster_id: Option<String>,
    poster_id_filter_only: bool,
    view_mode: ThreadViewMode,
    last_interactively_expanded_media: Option<(NestedReplyPath, usize)>,
    unread_count: usize,
    in_page_search_query: String,
    in_page_search_matcher: scry_plugin_sdk::CompiledTextMatcher,
    in_page_search_highlight: bool,
    pending_scroll_target: Option<u64>,
    pending_scroll_target_seq: u64,
    followed_bottom_on_refresh: bool,
    pending_snap_bottom_on_activate: bool,
    you_map: YouPostMap,
    you_posts_loaded: bool,
    unread_you_count: usize,
    screenshot_status: Option<String>,
    screenshot_status_set_at: Option<std::time::Instant>,
    latest_screenshot_seq: u64,
    auth_recovery: Option<scry_core::AuthRecoveryState>,
    load_error: Option<String>,
    last_refreshed_unix: Option<i64>,
    manual_refresh: scry_core::RefreshWave,
    background_refresh: scry_core::RefreshWave,
    show_archive_subposts: bool,
    archive_state: scry_core::ThreadArchiveState,
    cross_quote_states: HashMap<u64, CrossQuoteState>,
    cross_threads: HashMap<(String, u64), std::sync::Arc<Thread>>,
    cross_threads_replies: HashMap<(String, u64), std::sync::Arc<ThreadRepliesMap>>,
    negative_cross_posts: std::collections::HashSet<(String, u64)>,
    link_embed_states: HashMap<String, scry_core::LinkEmbedState>,
    effective_link_embed_mode: scry_core::LinkEmbedMode,
    revisions: SessionRevisions,
    dirty_base_epoch: u64,
    dirty_all_epoch: u64,
    dirty_posts_buf: Vec<u64>,
    pub catalog_navigation_mode_override: Option<scry_core::CatalogNavigationMode>,
    stream_index_cache: std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<StreamIndexData>>>>,
    visibility_cache: std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<StreamVisibilityCache>>>>,
    headless_bounds_cache:
        std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<views::CachedHeadlessBounds>>>>,
    minimap_items_cache:
        std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<views::CachedMinimapItems>>>>,
}

/// Precomputed per-post backlink map (`post_key -> [reply_post_keys]`) for a cached thread.
pub type ThreadRepliesMap = HashMap<u64, Vec<u64>>;

impl Default for TabSession {
    fn default() -> Self {
        Self {
            route: RouteSession::Empty,
            stream: scry_core::VirtualStream::new(),
            draft: PostDraft::default(),
            delete_confirm: None,
            search_filter: String::new(),
            active_poster_id: None,
            poster_id_filter_only: false,
            view_mode: ThreadViewMode::All,
            last_interactively_expanded_media: None,
            unread_count: 0,
            in_page_search_query: String::new(),
            in_page_search_matcher: scry_plugin_sdk::CompiledTextMatcher::empty(),
            in_page_search_highlight: false,
            pending_scroll_target: None,
            pending_scroll_target_seq: 0,
            followed_bottom_on_refresh: false,
            pending_snap_bottom_on_activate: false,
            you_map: YouPostMap::default(),
            you_posts_loaded: false,
            unread_you_count: 0,
            screenshot_status: None,
            screenshot_status_set_at: None,
            latest_screenshot_seq: 0,
            auth_recovery: None,
            load_error: None,
            last_refreshed_unix: None,
            manual_refresh: scry_core::RefreshWave::default(),
            background_refresh: scry_core::RefreshWave::default(),
            show_archive_subposts: true,
            archive_state: scry_core::ThreadArchiveState::new(),
            cross_quote_states: HashMap::new(),
            cross_threads: HashMap::new(),
            cross_threads_replies: HashMap::new(),
            negative_cross_posts: std::collections::HashSet::new(),
            link_embed_states: HashMap::new(),
            effective_link_embed_mode: scry_core::LinkEmbedMode::default(),
            revisions: SessionRevisions::default(),
            dirty_base_epoch: 0,
            dirty_all_epoch: 0,
            dirty_posts_buf: Vec::new(),
            catalog_navigation_mode_override: None,
            stream_index_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
            visibility_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
            headless_bounds_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
            minimap_items_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
        }
    }
}

impl TabSession {
    /// Constructs a default `TabSession` seeded with initial viewport dimensions and archive-subpost visibility.
    pub fn with_default_viewport(
        show_archive_subposts: bool,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Self {
        let mut s = Self {
            show_archive_subposts,
            ..Default::default()
        };
        s.stream.viewport_width = viewport_width;
        s.stream.viewport_height = viewport_height;
        s
    }

    pub fn archive_state(&self) -> scry_core::ThreadArchiveState {
        self.archive_state
    }

    pub fn archive_state_mut(&mut self) -> &mut scry_core::ThreadArchiveState {
        &mut self.archive_state
    }

    pub fn link_embed_state(&self, key: &scry_core::LinkEmbedKey) -> Option<&scry_core::LinkEmbedState> {
        self.link_embed_states.get(&key.cache_key())
    }

    pub fn link_embed_states(&self) -> &HashMap<String, scry_core::LinkEmbedState> {
        &self.link_embed_states
    }

    pub fn clear_link_embed_states(&mut self) {
        if !self.link_embed_states.is_empty() {
            self.link_embed_states.clear();
            self.invalidate_all_layouts();
        }
    }

    pub fn set_link_embed_state(
        &mut self,
        key: &scry_core::LinkEmbedKey,
        state: scry_core::LinkEmbedState,
        post_no: u64,
    ) {
        let target_ck = key.cache_key();
        self.link_embed_states.insert(target_ck.clone(), state);

        // Invalidate every post in this tab referencing `key` (not just the triggering `post_no`),
        // so duplicate embed URLs across multiple posts never keep stale Unloaded heights.
        let mut affected: std::collections::HashSet<u64> = std::collections::HashSet::new();
        affected.insert(post_no);

        let comment_has_key = |raw_com: &str| -> bool {
            if !raw_com.contains(&key.item_id) {
                return false;
            }
            let clean = crate::model::api::clean_html_comment(raw_com);
            scry_core::extract_embed_keys_from_text(&clean)
                .iter()
                .any(|(k, _)| k.cache_key() == target_ck)
        };

        if let Some(thread) = self.thread_data() {
            for post in &thread.posts {
                if post.com.as_deref().is_some_and(comment_has_key) {
                    affected.insert(post.no);
                    affected.insert(post.stream_key());
                }
            }
        }
        for item in self.merged_posts() {
            if item.post.com.as_deref().is_some_and(comment_has_key) {
                affected.insert(item.post.no);
                affected.insert(item.post.stream_key());
            }
        }
        if let Some(bp) = self.board_data() {
            for th in &bp.threads {
                for post in &th.posts {
                    if post.com.as_deref().is_some_and(comment_has_key) {
                        affected.insert(post.no);
                    }
                }
            }
        }
        if let Some(catalog) = self.catalog_data() {
            for ct in catalog {
                if ct.com.as_deref().is_some_and(comment_has_key) {
                    affected.insert(ct.no);
                }
            }
        }
        // If any expanded nested reply references `key`, invalidate its root card as well.
        for (parent_path, quoted_no) in self.nested_quotes() {
            if let Some(&root_no) = parent_path.first()
                && affected.contains(quoted_no)
            {
                affected.insert(root_no);
            }
        }

        for no in affected {
            self.invalidate_post_layout(no);
        }
    }

    pub fn effective_link_embed_mode(&self) -> scry_core::LinkEmbedMode {
        self.effective_link_embed_mode
    }

    pub fn set_effective_link_embed_mode(&mut self, mode: scry_core::LinkEmbedMode) {
        if self.effective_link_embed_mode != mode {
            let toggled_off = (self.effective_link_embed_mode == scry_core::LinkEmbedMode::Off)
                != (mode == scry_core::LinkEmbedMode::Off);
            self.effective_link_embed_mode = mode;
            if toggled_off {
                self.revisions.comments_epoch = self.revisions.comments_epoch.saturating_add(1);
            }
            self.invalidate_all_layouts();
        }
    }

    pub fn is_permanently_archived(&self) -> bool {
        self.archive_state.is_archived
    }

    pub fn set_permanently_archived(&mut self, archived: bool) {
        self.archive_state.is_archived = archived;
        if !archived {
            self.archive_state.is_full_media_archived = false;
            self.archive_state.full_media_downloading = false;
        }
    }

    pub fn is_fully_archived(&self) -> bool {
        self.archive_state.is_full_media_archived
    }

    pub fn set_fully_archived(&mut self, full: bool) {
        self.archive_state.is_full_media_archived = full;
        if full {
            self.archive_state.is_archived = true;
        }
    }

    pub fn full_media_downloading(&self) -> bool {
        self.archive_state.full_media_downloading
    }

    pub fn set_full_media_downloading(&mut self, downloading: bool) {
        self.archive_state.full_media_downloading = downloading;
    }

    pub fn explicitly_unarchived(&self) -> bool {
        self.archive_state.explicitly_unarchived
    }

    pub fn set_explicitly_unarchived(&mut self, opt_out: bool) {
        self.archive_state.explicitly_unarchived = opt_out;
    }

    pub fn reset_archive_flags(&mut self) {
        self.archive_state = scry_core::ThreadArchiveState::new();
    }

    /// Returns the monotonic [`SessionRevisions`] counters for pull-based view cache reconciliation.
    pub fn revisions(&self) -> SessionRevisions {
        self.revisions
    }

    /// Returns the last `layout_epoch` at which all card layouts were invalidated (`DirtyPosts::All`).
    pub fn dirty_all_epoch(&self) -> u64 {
        self.dirty_all_epoch
    }

    /// Read-only view of the underlying [`scry_core::VirtualStream`].
    pub fn stream(&self) -> &scry_core::VirtualStream<NestedReplyPath> {
        &self.stream
    }

    pub fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }

    pub fn scroll_y(&self) -> f32 {
        self.stream.scroll_y
    }

    pub fn viewport_y(&self) -> f32 {
        self.stream.viewport_y
    }

    pub fn viewport_width(&self) -> f32 {
        self.stream.viewport_width
    }

    pub fn viewport_height(&self) -> f32 {
        self.stream.viewport_height
    }

    pub fn content_height(&self) -> f32 {
        self.stream.content_height
    }

    pub fn suppress_next_scroll_focus_clamp(&self) -> bool {
        self.stream.suppress_next_scroll_focus_clamp
    }

    pub fn draft(&self) -> &PostDraft {
        &self.draft
    }

    pub fn delete_confirm(&self) -> Option<&DeleteConfirmationState> {
        self.delete_confirm.as_ref()
    }

    pub fn search_filter(&self) -> &str {
        &self.search_filter
    }

    pub fn view_mode(&self) -> ThreadViewMode {
        self.view_mode
    }

    pub fn nested_quotes(&self) -> &[(NestedReplyPath, u64)] {
        self.stream.reply_tree.edges()
    }

    pub fn unread_count(&self) -> usize {
        self.unread_count
    }

    pub fn unread_you_count(&self) -> usize {
        self.unread_you_count
    }

    pub fn last_refreshed_unix(&self) -> Option<i64> {
        self.last_refreshed_unix
    }

    pub fn manual_refresh_wave(&self) -> scry_core::RefreshWave {
        self.manual_refresh
    }

    pub fn manual_refresh_mut(&mut self) -> &mut scry_core::RefreshWave {
        &mut self.manual_refresh
    }

    pub fn background_refresh_wave(&self) -> scry_core::RefreshWave {
        self.background_refresh
    }

    pub fn background_refresh_mut(&mut self) -> &mut scry_core::RefreshWave {
        &mut self.background_refresh
    }

    pub fn set_last_refreshed_unix(&mut self, ts: Option<i64>) {
        self.last_refreshed_unix = ts;
    }

    pub fn in_page_search_query(&self) -> &str {
        &self.in_page_search_query
    }

    pub fn in_page_search_matcher(&self) -> &scry_plugin_sdk::CompiledTextMatcher {
        &self.in_page_search_matcher
    }

    pub fn in_page_search_highlight(&self) -> bool {
        self.in_page_search_highlight
    }

    pub fn active_highlight_matcher(&self) -> Option<(&str, &scry_plugin_sdk::CompiledTextMatcher)> {
        let q = self.in_page_search_query.trim();
        (self.in_page_search_highlight && !q.is_empty() && !self.in_page_search_matcher.is_empty())
            .then_some((q, &self.in_page_search_matcher))
    }

    pub fn is_filter_stub_expanded(&self, item_key: u64) -> bool {
        self.stream.is_filter_stub_expanded(item_key)
    }

    pub fn toggle_filter_stub_expanded(&mut self, item_key: u64) -> bool {
        let expanded = self.stream.toggle_filter_stub_expanded(item_key);
        self.invalidate_post_layout(item_key);
        expanded
    }

    pub fn pending_scroll_target(&self) -> Option<u64> {
        self.pending_scroll_target
    }

    pub fn pending_scroll_target_seq(&self) -> u64 {
        self.pending_scroll_target_seq
    }

    pub fn jump_list(&self) -> &scry_core::StreamJumpList<NestedReplyPath> {
        &self.stream.jump_list
    }

    pub fn active_site_id(&self) -> &crate::model::api::SiteId {
        &self.you_map.active_site
    }

    pub fn set_active_site(&mut self, site_id: crate::model::api::SiteId) {
        if self.you_map.active_site != site_id {
            self.you_map.active_site = site_id;
        }
    }

    pub fn you_posts(&self) -> &HashMap<u64, String> {
        &self.you_map.flat_you_posts
    }

    pub fn site_board_you_posts(
        &self,
    ) -> &HashMap<(crate::model::api::SiteId, String), std::sync::Arc<HashMap<u64, String>>> {
        &self.you_map.by_site_board
    }

    pub fn you_map(&self) -> &YouPostMap {
        &self.you_map
    }

    pub fn you_posts_loaded(&self) -> bool {
        self.you_posts_loaded
    }

    pub fn selected_posts(&self) -> &std::collections::BTreeSet<u64> {
        self.stream.selected_keys()
    }

    pub fn screenshot_status(&self) -> Option<&str> {
        self.screenshot_status.as_deref()
    }

    pub fn screenshot_status_set_at(&self) -> Option<std::time::Instant> {
        self.screenshot_status_set_at
    }

    pub fn latest_screenshot_seq(&self) -> u64 {
        self.latest_screenshot_seq
    }

    pub fn auth_recovery(&self) -> Option<&scry_core::AuthRecoveryState> {
        self.auth_recovery.as_ref()
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    pub fn show_archive_subposts(&self) -> bool {
        self.show_archive_subposts
    }

    pub fn cross_quote_states(&self) -> &HashMap<u64, CrossQuoteState> {
        &self.cross_quote_states
    }

    pub fn cross_threads(&self) -> &HashMap<(String, u64), std::sync::Arc<Thread>> {
        &self.cross_threads
    }

    pub fn cross_threads_replies(&self) -> &HashMap<(String, u64), std::sync::Arc<ThreadRepliesMap>> {
        &self.cross_threads_replies
    }

    pub fn negative_cross_posts(&self) -> &std::collections::HashSet<(String, u64)> {
        &self.negative_cross_posts
    }

    /// Returns the dirty post numbers accumulated since `seen_epoch` (`revisions().layout_epoch`),
    /// degrading to [`DirtyPosts::All`] when a full-tab invalidation occurred after `seen_epoch`
    /// or when `seen_epoch` fell behind [`DIRTY_POST_RING_CAPACITY`].
    pub fn dirty_posts_since(&self, seen_epoch: u64) -> DirtyPosts<'_> {
        if seen_epoch >= self.revisions.layout_epoch {
            return DirtyPosts::None;
        }
        if seen_epoch < self.dirty_all_epoch || seen_epoch < self.dirty_base_epoch {
            return DirtyPosts::All;
        }
        let offset = (seen_epoch - self.dirty_base_epoch) as usize;
        if offset >= self.dirty_posts_buf.len() {
            DirtyPosts::None
        } else {
            DirtyPosts::Posts(&self.dirty_posts_buf[offset..])
        }
    }

    /// Marks a single root post `post_no` layout-dirty in $O(1)$, advancing `layout_epoch`.
    pub fn invalidate_post_layout(&mut self, post_no: u64) {
        if self.dirty_posts_buf.last() == Some(&post_no)
            && self.revisions.layout_epoch > self.dirty_all_epoch
        {
            self.revisions.layout_epoch = self.revisions.layout_epoch.saturating_add(1);
            if self.dirty_posts_buf.len() >= DIRTY_POST_RING_CAPACITY {
                self.dirty_posts_buf.remove(0);
                self.dirty_base_epoch = self.dirty_base_epoch.saturating_add(1);
            }
            self.dirty_posts_buf.push(post_no);
            return;
        }
        if self.dirty_posts_buf.len() >= DIRTY_POST_RING_CAPACITY {
            self.dirty_posts_buf.remove(0);
            self.dirty_base_epoch = self.dirty_base_epoch.saturating_add(1);
        }
        self.dirty_posts_buf.push(post_no);
        self.revisions.layout_epoch = self.revisions.layout_epoch.saturating_add(1);
    }

    /// Marks a slice of root posts layout-dirty, automatically upgrading to [`Self::invalidate_all_layouts`]
    /// if `post_nos.len()` exceeds [`DIRTY_POST_RING_CAPACITY`].
    pub fn invalidate_posts_layout(&mut self, post_nos: &[u64]) {
        if post_nos.is_empty() {
            return;
        }
        if post_nos.len() > DIRTY_POST_RING_CAPACITY {
            self.invalidate_all_layouts();
            return;
        }
        for &no in post_nos {
            self.invalidate_post_layout(no);
        }
    }

    /// Invalidates all cached card layouts on this tab (`DirtyPosts::All`), advancing `layout_epoch`.
    pub fn invalidate_all_layouts(&mut self) {
        self.revisions.layout_epoch = self.revisions.layout_epoch.saturating_add(1);
        self.dirty_all_epoch = self.revisions.layout_epoch;
        self.dirty_base_epoch = self.revisions.layout_epoch;
        self.dirty_posts_buf.clear();
        self.stream.viewport_index_band = None;
    }

    /// Invalidates layouts of all root posts that currently have expanded media on this tab.
    pub fn invalidate_expanded_media_layouts(&mut self) {
        if self.stream.expanded_media.is_empty() {
            return;
        }
        let mut roots: Vec<u64> = self
            .stream
            .expanded_media
            .iter()
            .map(|k| k.item_key)
            .collect();
        roots.sort_unstable();
        roots.dedup();
        self.invalidate_posts_layout(&roots);
    }

    pub(crate) fn bump_route_epoch(&mut self) {
        self.revisions.route_epoch = self.revisions.route_epoch.saturating_add(1);
        self.revisions.stream_items_epoch = self.revisions.stream_items_epoch.saturating_add(1);
        self.revisions.comments_epoch = self.revisions.comments_epoch.saturating_add(1);
        self.invalidate_all_layouts();
    }

    pub(crate) fn bump_stream_items_epoch(&mut self) {
        self.revisions.stream_items_epoch = self.revisions.stream_items_epoch.saturating_add(1);
    }

    pub(crate) fn bump_comments_for_posts(&mut self, post_nos: &[u64]) {
        self.revisions.comments_epoch = self.revisions.comments_epoch.saturating_add(1);
        self.invalidate_posts_layout(post_nos);
    }

    pub(crate) fn bump_all_comments_and_layouts(&mut self) {
        self.revisions.comments_epoch = self.revisions.comments_epoch.saturating_add(1);
        self.invalidate_all_layouts();
    }

    pub(crate) fn bump_draft_epoch(&mut self) {
        self.revisions.draft_epoch = self.revisions.draft_epoch.saturating_add(1);
    }

    pub(crate) fn bump_focus_epoch(&mut self) {
        self.revisions.focus_epoch = self.revisions.focus_epoch.saturating_add(1);
    }

    /// Ensures default viewport dimensions are populated when restoring or activating a tab.
    pub fn ensure_default_viewport(&mut self, default_width: f32, default_height: f32) {
        if self.stream.viewport_width <= 0.0 {
            self.stream.viewport_width = default_width;
        }
        if self.stream.viewport_height <= 0.0 {
            self.stream.viewport_height = default_height;
        }
    }

    /// Updates viewport dimensions, invalidating expanded media layouts when height changes.
    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        let h_changed = (self.stream.viewport_height - height).abs() >= 1.0;
        self.stream.viewport_width = width;
        self.stream.viewport_height = height;
        self.stream.grid_inner_width = None;
        if h_changed && !self.stream.expanded_media.is_empty() {
            self.invalidate_expanded_media_layouts();
        }
    }

    pub fn grid_inner_width(&self) -> Option<f32> {
        self.stream.grid_inner_width
    }

    pub fn set_grid_inner_width(&mut self, width: Option<f32>) {
        self.stream.grid_inner_width = width;
    }

    pub fn set_content_height(&mut self, content_height: f32) {
        self.stream.content_height = content_height;
    }

    pub fn set_scroll_y(&mut self, scroll_y: f32) {
        self.stream.scroll_y = scroll_y.max(0.0);
    }

    pub fn update_viewport_index_band(
        &mut self,
        raw_bounds: &[(usize, f32, f32)],
        raw_total_h: f32,
    ) {
        self.stream
            .update_viewport_index_ratios_from_bounds(raw_bounds, raw_total_h);
    }

    pub fn scrub_minimap_ratio(&mut self, ratio: f32, total: usize, avg_item_h: f32) -> (usize, f32) {
        let (target_idx, target_y) = self
            .stream
            .scrub_minimap_ratio(ratio, total, avg_item_h);
        self.bump_focus_epoch();
        (target_idx, target_y)
    }

    pub fn scroll_by_delta(&mut self, delta: f32) {
        self.stream.scroll_y = (self.stream.scroll_y + delta).max(0.0);
    }

    pub fn reset_scroll_and_focus(&mut self) {
        self.stream.scroll_y = 0.0;
        self.stream.viewport_index_band = None;
        self.stream.focused_idx = 0;
        self.stream.sub_focus = None;
        self.stream.active_attachments.clear();
        self.bump_focus_epoch();
    }

    pub fn focus_item(&mut self, idx: usize) {
        if self.stream.focused_idx != idx || self.stream.sub_focus.is_some() {
            self.stream.focused_idx = idx;
            self.stream.sub_focus = None;
            self.bump_focus_epoch();
        }
    }

    pub fn focus_reply_item(&mut self, idx: usize, nested_path: NestedReplyPath) {
        if self.stream.focused_idx != idx
            || self.stream.sub_focus.as_deref() != Some(nested_path.as_slice())
        {
            self.stream.focused_idx = idx;
            self.stream.sub_focus = Some(nested_path);
            self.bump_focus_epoch();
        }
    }

    pub fn set_suppress_next_scroll_focus_clamp(&mut self, suppress: bool) {
        self.stream.suppress_next_scroll_focus_clamp = suppress;
    }

    pub fn take_suppress_next_scroll_focus_clamp(&mut self) -> bool {
        std::mem::take(&mut self.stream.suppress_next_scroll_focus_clamp)
    }

    /// Updates stream viewport metrics from a scrolled event and returns deadband & clamp flags.
    pub fn record_scrolled_viewport(
        &mut self,
        scroll_y: f32,
        viewport_y: f32,
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
        extra_suppress_clamp: bool,
    ) -> ScrolledViewportInfo {
        let effective_content_h = if content_height > 0.0 {
            content_height
        } else {
            self.stream.content_height
        };
        let y_unchanged = (self.stream.scroll_y - scroll_y).abs() < 0.5;
        let within_deadband = self.stream.is_within_scroll_deadband(
            scroll_y,
            viewport_width,
            viewport_height,
            effective_content_h,
        );
        let suppress_clamp =
            std::mem::take(&mut self.stream.suppress_next_scroll_focus_clamp) || extra_suppress_clamp;
        self.stream.scroll_y = scroll_y;
        self.stream.viewport_y = viewport_y;
        self.stream.viewport_height = viewport_height;
        self.stream.viewport_width = viewport_width;
        self.stream.content_height = effective_content_h;
        ScrolledViewportInfo {
            within_deadband,
            y_unchanged,
            suppress_clamp,
        }
    }

    /// Applies a resolved two-phase widget placement scroll `delta` to `scroll_y`, updating
    /// `content_height`/`viewport_height` and arming `suppress_next_scroll_focus_clamp`.
    pub fn apply_resolved_scroll_delta(
        &mut self,
        delta: f32,
        live_content_height: Option<f32>,
        live_viewport_height: Option<f32>,
        clear_realign: bool,
    ) {
        if let Some(h) = live_content_height.filter(|&h| h > 0.0) {
            self.stream.content_height = h;
        }
        if let Some(vh) = live_viewport_height.filter(|&vh| vh > 0.0) {
            self.stream.viewport_height = vh;
        }
        let max_scroll = (self.stream.content_height - self.stream.viewport_height).max(0.0);
        let base_y = if self.stream.content_height > 0.0
            && self.stream.scroll_y >= self.stream.content_height
        {
            max_scroll
        } else {
            self.stream.scroll_y
        };
        self.stream.scroll_y = if max_scroll > 0.0 && delta > 0.0 {
            (base_y + delta).clamp(0.0, max_scroll)
        } else {
            (base_y + delta).max(0.0)
        };
        self.stream.viewport_index_band = None;
        if clear_realign {
            self.stream.pending_scroll_realign = None;
        }
        self.stream.suppress_next_scroll_focus_clamp = true;
    }

    /// Clamps `focused_idx` against precomputed `(orig_idx, top, bottom)` bounds, clearing
    /// `sub_focus` and advancing `focus_epoch` if focus moved.
    pub fn clamp_focus_to_bounds(
        &mut self,
        raw_bounds: &[(usize, f32, f32)],
        raw_total_height: f32,
    ) -> bool {
        if self
            .stream
            .clamp_focus_to_viewport_bounds(raw_bounds, raw_total_height)
        {
            self.stream.sub_focus = None;
            self.bump_focus_epoch();
            true
        } else {
            false
        }
    }

    /// Mutates the tab's [`PostDraft`] and atomically advances `draft_epoch` whenever editor-visible
    /// or CAPTCHA-visible state changes.
    pub fn update_draft<R>(&mut self, f: impl FnOnce(&mut PostDraft) -> R) -> R {
        let prev_open = self.draft.is_open;
        let prev_collapsed = self.draft.is_collapsed;
        let prev_preview = self.draft.preview_mode;
        let prev_captcha_focused = self.draft.captcha_focused;
        let prev_comment = self.draft.comment.clone();
        let prev_challenge_id = self
            .draft
            .captcha_challenge
            .as_ref()
            .map(|c| c.challenge.clone());
        let out = f(&mut self.draft);
        let next_challenge_id = self
            .draft
            .captcha_challenge
            .as_ref()
            .map(|c| c.challenge.as_str());
        if self.draft.is_open != prev_open
            || self.draft.is_collapsed != prev_collapsed
            || self.draft.preview_mode != prev_preview
            || self.draft.captcha_focused != prev_captcha_focused
            || self.draft.comment != prev_comment
            || prev_challenge_id.as_deref() != next_challenge_id
        {
            self.bump_draft_epoch();
        }
        out
    }

    /// Synchronizes `draft.comment` and `draft.comment_cursor` from an interactive toolkit editor
    /// without forcing a synthetic editor recreation on the originating view.
    pub fn sync_draft_from_editor(
        &mut self,
        new_comment: Option<String>,
        start_byte: usize,
        end_byte: usize,
    ) {
        if let Some(text) = new_comment
            && self.draft.comment != text
        {
            self.draft.comment = text;
            self.bump_draft_epoch();
        }
        self.draft.set_comment_cursor_bytes(start_byte, end_byte);
    }

    /// Seeds unread counts from a persisted/shell [`scry_core::TabBadge`] when `unread_count == 0`.
    pub fn seed_unread_from_badge(&mut self, primary_count: usize, highlight_count: usize) {
        if self.unread_count == 0 && primary_count > 0 {
            self.unread_count = primary_count;
            self.unread_you_count = highlight_count;
        }
    }

    /// Restores unread counts and dead-tab flag from a persisted [`scry_core::TabBadge`].
    pub fn restore_persisted_badge(&mut self, badge: &scry_core::TabBadge) {
        let is_dead = badge.alert_label.is_some();
        if badge.primary_count > 0 || badge.highlight_count > 0 || is_dead {
            self.unread_count = badge.primary_count;
            self.unread_you_count = badge.highlight_count;
            if is_dead {
                self.mark_dead();
            }
        }
    }

    pub fn set_view_mode_raw(&mut self, mode: ThreadViewMode) {
        if self.view_mode != mode {
            self.view_mode = mode;
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn set_search_filter(&mut self, query: String) {
        if self.search_filter != query {
            self.search_filter = query;
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn set_in_page_search_query(&mut self, query: String) {
        if self.in_page_search_query != query {
            self.in_page_search_matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(&query);
            self.in_page_search_query = query;
            if self.in_page_search_highlight {
                self.invalidate_all_layouts();
            }
        }
    }

    pub fn set_in_page_search_highlight(&mut self, enabled: bool) {
        if self.in_page_search_highlight != enabled {
            self.in_page_search_highlight = enabled;
            self.invalidate_all_layouts();
        }
    }

    pub fn set_show_archive_subposts(&mut self, show: bool) {
        if self.show_archive_subposts != show {
            self.show_archive_subposts = show;
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn set_auth_recovery(&mut self, banner: Option<scry_core::AuthRecoveryState>) {
        if self.auth_recovery != banner {
            self.auth_recovery = banner;
            self.invalidate_all_layouts();
        }
    }

    pub fn set_auth_recovery_status_feedback(&mut self, feedback: Option<String>) {
        if let Some(ref mut rec) = self.auth_recovery {
            let prev = rec.status_feedback.clone();
            rec.set_status_feedback(feedback);
            if rec.status_feedback != prev {
                self.invalidate_all_layouts();
            }
        }
    }

    pub fn set_load_error(&mut self, err: Option<String>) {
        if self.load_error != err {
            self.load_error = err;
            self.invalidate_all_layouts();
        }
    }

    pub fn ingest_route_load_error(&mut self, error: &crate::model::api::ChanTaskError) {
        if let crate::model::api::ChanTaskError::CloudflareChallenge {
            domain,
            url,
            message,
        } = error
        {
            self.load_error = None;
            self.set_auth_recovery(Some(chan_auth_recovery_for_challenge(
                domain,
                url,
                Some(message.as_str()),
            )));
        } else {
            self.auth_recovery = None;
            self.set_load_error(Some(error.to_string()));
        }
    }

    pub fn set_latest_screenshot_seq(&mut self, seq: u64) {
        self.latest_screenshot_seq = seq;
    }

    pub fn set_you_posts_loaded(&mut self, loaded: bool) {
        self.you_posts_loaded = loaded;
    }

    pub fn sync_cross_board_you_map(&mut self, board_code: &str, map: HashMap<u64, String>) {
        self.sync_cross_board_you_arc(board_code, std::sync::Arc::new(map));
    }

    pub fn sync_cross_board_you_arc(
        &mut self,
        board_code: &str,
        map: std::sync::Arc<HashMap<u64, String>>,
    ) {
        let site = self.you_map.active_site.clone();
        self.sync_site_board_you_arc(&site, board_code, map);
    }

    pub fn sync_site_board_you_arc(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: &str,
        map: std::sync::Arc<HashMap<u64, String>>,
    ) {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        if clean_b.is_empty() {
            return;
        }
        let prev = self
            .you_map
            .by_site_board
            .insert((site_id.clone(), clean_b), std::sync::Arc::clone(&map));
        let same = prev
            .as_ref()
            .is_some_and(|p| std::sync::Arc::ptr_eq(p, &map) || **p == *map);
        if !same {
            self.bump_all_comments_and_layouts();
        }
    }

    pub fn update_cross_board_you_post(
        &mut self,
        board_code: &str,
        post_no: u64,
        password: Option<String>,
        shared_arc: Option<std::sync::Arc<HashMap<u64, String>>>,
    ) {
        let site = self.you_map.active_site.clone();
        self.update_cross_board_you_post_for_site(&site, board_code, post_no, password, shared_arc);
    }

    pub fn update_cross_board_you_post_for_site(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: &str,
        post_no: u64,
        password: Option<String>,
        shared_arc: Option<std::sync::Arc<HashMap<u64, String>>>,
    ) {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        let key = (site_id.clone(), clean_b.clone());
        if let Some(arc_map) = shared_arc {
            if let std::collections::hash_map::Entry::Occupied(mut entry) =
                self.you_map.by_site_board.entry(key)
            {
                let prev = entry.insert(std::sync::Arc::clone(&arc_map));
                let changed = *prev != *arc_map;
                if changed || self.cross_quote_states.values().any(|cs| cs.board_code() == clean_b) {
                    self.bump_all_comments_and_layouts();
                }
            }
            return;
        }
        if let Some(bm_arc) = self.you_map.by_site_board.get_mut(&key) {
            let bm = std::sync::Arc::make_mut(bm_arc);
            let changed = match password {
                Some(pwd) => bm.insert(post_no, pwd).is_none(),
                None => bm.remove(&post_no).is_some(),
            };
            if changed || self.cross_quote_states.values().any(|cs| cs.board_code() == clean_b) {
                self.bump_all_comments_and_layouts();
            }
        }
    }

    pub fn insert_negative_cross_post(&mut self, board_code: String, raw_no: u64) {
        self.negative_cross_posts.insert((board_code, raw_no));
    }

    pub fn remove_negative_cross_post(&mut self, board_code: &str, raw_no: u64) {
        self.negative_cross_posts
            .remove(&(board_code.to_string(), raw_no));
    }

    fn collapse_unavailable_archive_media_paths(&mut self, post_no: u64) {
        let cross_keys: Vec<u64> = self
            .cross_quote_states
            .iter()
            .filter_map(|(&ck, cs)| {
                let raw_ck_post =
                    crate::model::api::post::decode_archive_subpost_key(cs.post_key())
                        .map(|(n, _)| n)
                        .unwrap_or(cs.post_key());
                (cs.post_key() == post_no || raw_ck_post == post_no).then_some(ck)
            })
            .collect();
        self.retain_media_paths(|p| {
            p.last()
                .is_none_or(|&tip| tip != post_no && !cross_keys.contains(&tip))
        });
        self.bump_all_comments_and_layouts();
    }

    /// Replaces an already-loaded cross-thread `Arc<Thread>` snapshot with an updated shared `Arc`
    /// from `PublicRepoCaches` (avoiding duplicate `Arc::make_mut` deep-clones across public tabs).
    pub fn sync_updated_cross_thread(
        &mut self,
        board_code: &str,
        thread_no: u64,
        updated_thread: std::sync::Arc<Thread>,
        unavailable_post_no: u64,
    ) -> bool {
        let clean = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        if let Some(slot) = self.cross_threads.get_mut(&(clean, thread_no)) {
            *slot = updated_thread;
            self.collapse_unavailable_archive_media_paths(unavailable_post_no);
            true
        } else {
            false
        }
    }

    /// Marks an archive-backed post's original media unavailable on download failure and collapses
    /// any expanded media paths pointing to it.
    pub fn mark_archive_media_unavailable(&mut self, post_no: u64) -> bool {
        self.mark_archive_media_unavailable_scoped(post_no, true)
    }

    /// Scoped variant of [`Self::mark_archive_media_unavailable`]: when `mutate_cross_threads` is
    /// `false` (public tabs backed by `PublicRepoCaches`), only mutates the tab's primary `Thread`
    /// while `sync_updated_cross_thread` swaps shared `Arc<Thread>` handles in `O(1)`.
    pub fn mark_archive_media_unavailable_scoped(
        &mut self,
        post_no: u64,
        mutate_cross_threads: bool,
    ) -> bool {
        let matches_key = |p: &Post| p.stream_key() == post_no || (p.subnum == 0 && p.no == post_no);
        let is_archive_backed = |ext_src: Option<&String>, p: &Post| {
            ext_src.is_some() || p.archive_media_url.is_some() || p.archive_thumb_url.is_some()
        };

        let mut changed_any = false;
        if let Some(td) = self.thread_data_mut() {
            let ext_src = td.external_archive_source.clone();
            for p in &mut td.posts {
                if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                    p.archive_media_unavailable = true;
                    changed_any = true;
                }
            }
        }
        if mutate_cross_threads {
            for th_arc in self.cross_threads.values_mut() {
                if th_arc.posts.iter().any(|p| {
                    matches_key(p) && is_archive_backed(th_arc.external_archive_source.as_ref(), p)
                }) {
                    let th_mut = std::sync::Arc::make_mut(th_arc);
                    let ext_src = th_mut.external_archive_source.clone();
                    for p in &mut th_mut.posts {
                        if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                            p.archive_media_unavailable = true;
                            changed_any = true;
                        }
                    }
                }
            }
        }
        if changed_any {
            self.collapse_unavailable_archive_media_paths(post_no);
        }
        changed_any
    }

    /// Invalidates the appropriate layout cache entries after an original media file finishes downloading.
    pub fn on_original_media_downloaded(&mut self, post_no: u64) {
        if self.archive_threads().is_some()
            || self.stream.expanded_media.iter().any(|k| k.sub_key.is_some())
        {
            self.invalidate_all_layouts();
        } else {
            self.invalidate_post_layout(post_no);
        }
    }

    pub fn clear_expanded_media(&mut self) {
        self.invalidate_expanded_media_layouts();
        self.last_interactively_expanded_media = None;
        self.stream.clear_expanded_media();
    }

    pub fn clear_pending_post_layout_check(&mut self) {
        self.stream.pending_post_layout_check = None;
    }

    pub fn set_body_expanded(&mut self, post_no: u64, expanded: bool) -> bool {
        let changed = self.stream.set_body_expanded(post_no, None, expanded);
        if changed {
            self.bump_comments_for_posts(&[post_no]);
        }
        changed
    }

    /// Computes the current [`scry_core::TabBadge`] for this tab (`unread_count`, `(You)` highlight, and `"404"` alert).
    pub fn tab_badge(&self, external_dead: bool) -> scry_core::TabBadge {
        let effective_dead = external_dead || self.is_dead();
        let effective_you = if self.unread_count > 0 {
            self.unread_you_count
        } else {
            0
        };
        scry_core::TabBadge {
            primary_count: self.unread_count,
            highlight_count: effective_you,
            highlight_label: (effective_you > 0).then(|| "(You)".to_string()),
            alert_label: effective_dead.then(|| "404".to_string()),
        }
    }

    /// Sets `unread_count` and `unread_you_count` directly (e.g. when restoring persisted badge state).
    pub fn set_unread_counts(&mut self, unread_count: usize, unread_you_count: usize) {
        self.unread_count = unread_count;
        self.unread_you_count = if unread_count > 0 {
            unread_you_count
        } else {
            0
        };
    }

    fn affected_posts_for_you_change(&self, post_no: u64) -> Option<Vec<u64>> {
        if self.board_data().is_some() || !self.cross_threads.is_empty() {
            return None;
        }
        let mut affected = vec![post_no];
        if self.post_stream_with_board("").is_some() {
            let idx = self.stream_index();
            if let Some(replies) = idx.replies_map.get(&post_no) {
                for &r in replies {
                    if !affected.contains(&r) {
                        affected.push(r);
                    }
                    if affected.len() > DIRTY_POST_RING_CAPACITY {
                        return None;
                    }
                }
            }
            for (parent_path, q) in self.stream.reply_tree.edges() {
                if (affected.contains(q) || parent_path.iter().any(|p| affected.contains(p)))
                    && let Some(&root) = parent_path.first()
                    && !affected.contains(&root)
                {
                    affected.push(root);
                    if affected.len() > DIRTY_POST_RING_CAPACITY {
                        return None;
                    }
                }
            }
        }
        Some(affected)
    }

    /// Converts a [`scry_core::StreamScrollTarget`] into a toolkit-free [`scry_plugin_sdk::ScrollOp`]
    /// honoring this tab's active `view_mode` and `tab_kind`.
    pub fn scroll_target_to_op(
        &self,
        tab_kind: &TabKind,
        target: &scry_core::StreamScrollTarget<NestedReplyPath>,
    ) -> scry_plugin_sdk::ScrollOp {
        use scry_core::StreamScrollTarget;
        use scry_plugin_sdk::{ScrollAlignMode, ScrollOp, ScrollSlot};
        match target {
            StreamScrollTarget::SnapStart => ScrollOp::SnapTop,
            StreamScrollTarget::SnapEnd => ScrollOp::SnapBottom,
            StreamScrollTarget::FocusStep {
                index,
                sub_key,
                is_down,
            } => {
                let slot = if matches!(
                    tab_kind,
                    TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
                ) && self.view_mode != ThreadViewMode::Gallery
                {
                    ScrollSlot::Body
                } else {
                    ScrollSlot::Card
                };
                ScrollOp::AlignItem {
                    item_key: *index as u64,
                    sub_path: sub_key.clone(),
                    slot,
                    mode: ScrollAlignMode::FocusStep { is_down: *is_down },
                }
            }
            StreamScrollTarget::FocusBody {
                index,
                sub_key,
                is_down,
            } => ScrollOp::AlignItem {
                item_key: *index as u64,
                sub_path: sub_key.clone(),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: *is_down },
            },
            StreamScrollTarget::AlignEdge {
                index,
                sub_key,
                align_top,
            } => ScrollOp::AlignItem {
                item_key: *index as u64,
                sub_path: sub_key.clone(),
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge {
                    align_top: *align_top,
                },
            },
            StreamScrollTarget::AlignBody {
                index,
                sub_key,
                align_top,
            } => ScrollOp::AlignItem {
                item_key: *index as u64,
                sub_path: sub_key.clone(),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::AlignEdge {
                    align_top: *align_top,
                },
            },
        }
    }

    pub(crate) fn apply_scroll_target_transition(
        &mut self,
        tab_kind: &TabKind,
        target: scry_core::StreamScrollTarget<NestedReplyPath>,
    ) -> SessionTransition {
        use scry_core::StreamScrollTarget;
        let op = self.scroll_target_to_op(tab_kind, &target);
        self.bump_focus_epoch();
        let mut badge = None;
        match target {
            StreamScrollTarget::SnapStart => {
                self.stream.scroll_y = 0.0;
                self.stream.viewport_index_band = None;
                self.stream.pending_scroll_realign = None;
                self.stream.suppress_next_scroll_focus_clamp = true;
            }
            StreamScrollTarget::SnapEnd => {
                self.stream.scroll_y = self.stream.content_height.max(1_000_000.0);
                self.stream.viewport_index_band = None;
                self.stream.pending_scroll_realign = None;
                self.stream.suppress_next_scroll_focus_clamp = true;
                if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                    let _ = self.update_unread_count();
                    badge = Some(self.tab_badge(false));
                }
            }
            StreamScrollTarget::FocusStep { .. }
            | StreamScrollTarget::FocusBody { .. }
            | StreamScrollTarget::AlignEdge { .. }
            | StreamScrollTarget::AlignBody { .. } => {
                self.stream.pending_scroll_realign = Some(target);
                self.stream.suppress_next_scroll_focus_clamp = true;
                if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                    let _ = self.update_unread_count();
                    badge = Some(self.tab_badge(false));
                }
            }
        }
        SessionTransition {
            scroll: Some(op),
            badge,
            auto_title: None,
        }
    }

    /// Returns a reference to any active two-phase scroll realignment target.
    pub fn pending_scroll_realign(
        &self,
    ) -> Option<&scry_core::StreamScrollTarget<NestedReplyPath>> {
        self.stream.pending_scroll_realign.as_ref()
    }

    /// Clears any active two-phase scroll realignment target.
    pub fn clear_pending_scroll_realign(&mut self) {
        self.stream.pending_scroll_realign = None;
    }

    /// Sets an explicit [`scry_core::StreamScrollTarget`] for two-phase scroll realignment.
    pub fn set_pending_scroll_realign_target(
        &mut self,
        target: Option<scry_core::StreamScrollTarget<NestedReplyPath>>,
    ) {
        self.stream.pending_scroll_realign = target;
    }

    /// Consumes a pending two-phase scroll realignment target during a scroll event; when
    /// `should_reemit` is `true`, re-arms realignment and returns the follow-up [`SessionTransition`].
    pub fn resolve_scroll_realign_after_hydration(
        &mut self,
        tab_kind: &TabKind,
        should_reemit: bool,
    ) -> Option<SessionTransition> {
        let target = self.stream.pending_scroll_realign.take()?;
        if should_reemit {
            Some(self.apply_scroll_target_transition(tab_kind, target))
        } else {
            None
        }
    }
    fn stream_key_to_path(key: &scry_core::StreamItemKey<NestedReplyPath>) -> NestedReplyPath {
        match &key.sub_key {
            Some(sub) => sub.clone(),
            None => vec![key.item_key],
        }
    }

    pub fn focused_nested_path(&self) -> Option<&[u64]> {
        self.stream.sub_focus.as_deref()
    }

    pub fn set_focused_nested_path(&mut self, path: Option<NestedReplyPath>) {
        if self.stream.sub_focus != path {
            self.stream.sub_focus = path;
            self.bump_focus_epoch();
        }
    }

    /// Deterministic widget/scroll item key for a `Gallery` attachment tile (`post_key` when
    /// `attachment_idx == 0` for 100% single-file compatibility, hashed `< VIRTUAL_STREAM_SENTINEL_START`
    /// when `attachment_idx >= 1`).
    pub fn gallery_tile_item_key(post_key: u64, attachment_idx: usize) -> u64 {
        if attachment_idx == 0 {
            return post_key;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        "gallery_tile".hash(&mut h);
        post_key.hash(&mut h);
        attachment_idx.hash(&mut h);
        scry_core::clamp_stream_item_key(h.finish())
    }

    /// Returns the active attachment index (`0..attachment_count`) at `path`, defaulting to `0`.
    pub fn active_attachment_at_path(&self, path: &[u64], attachment_count: usize) -> usize {
        self.stream
            .active_attachment_at_path(path, attachment_count)
    }

    /// Sets the active attachment index at `path`, bumping `focus_epoch` and invalidating `root_no` layout.
    pub fn set_active_attachment_at_path(
        &mut self,
        path: NestedReplyPath,
        attachment_idx: usize,
    ) -> bool {
        let root_no = path.first().copied();
        if !self
            .stream
            .set_active_attachment_at_path(path, attachment_idx)
        {
            return false;
        }
        self.bump_focus_epoch();
        if let Some(r_no) = root_no {
            self.invalidate_post_layout(r_no);
        }
        true
    }

    pub fn is_media_expansion_empty(&self) -> bool {
        self.stream.expanded_media.is_empty()
    }

    pub fn set_media_expanded_at_path(&mut self, path: &[u64], expanded: bool) -> bool {
        self.set_attachment_expanded_at_path(path, 0, expanded)
    }

    pub fn set_attachment_expanded_at_path(
        &mut self,
        path: &[u64],
        attachment_idx: usize,
        expanded: bool,
    ) -> bool {
        let Some(&root_no) = path.first() else {
            return false;
        };
        let sub_key = (path.len() > 1).then(|| path.to_vec());
        let changed = self
            .stream
            .set_attachment_expanded(root_no, sub_key, attachment_idx, expanded);
        if changed {
            self.invalidate_post_layout(root_no);
        }
        changed
    }

    pub fn expanded_media_paths(&self) -> Vec<NestedReplyPath> {
        let mut paths: Vec<NestedReplyPath> = self
            .stream
            .expanded_media
            .iter()
            .map(Self::stream_key_to_path)
            .collect();
        paths.sort();
        paths.dedup();
        paths
    }

    /// Returns `true` if any currently expanded media path in this session (across `Thread`,
    /// `Container` merged stream, `Board` index, `Archive`, or resolved inline cross-thread quotes)
    /// points to a `.gif` attachment.
    pub fn has_expanded_gif(&self) -> bool {
        if self.stream.expanded_media.is_empty() {
            return false;
        }
        let is_gif_ext = |ext: Option<&str>| ext.is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
        let post_att_is_gif = |p: &Post, att_idx: usize| -> bool {
            if let Some(att) = p.attachments.get(att_idx) {
                is_gif_ext(Some(att.ext.as_str()))
            } else {
                att_idx == 0 && is_gif_ext(p.ext.as_deref())
            }
        };
        let targets: Vec<(u64, usize)> = self
            .stream
            .expanded_media
            .iter()
            .filter_map(|k| {
                let raw = Self::stream_key_to_path(k).last().copied()?;
                let resolved = self
                    .cross_quote_states
                    .get(&raw)
                    .map_or(raw, |cs| cs.post_key());
                Some((resolved, k.attachment_idx))
            })
            .collect();

        if let Some(thread) = self.thread_data()
            && thread.posts.iter().any(|p| {
                targets.iter().any(|&(t_no, att_idx)| {
                    (p.no == t_no || p.stream_key() == t_no) && post_att_is_gif(p, att_idx)
                })
            })
        {
            return true;
        }
        if self.merged_posts().iter().any(|item| {
            targets.iter().any(|&(t_no, att_idx)| {
                (item.post.no == t_no || item.post.stream_key() == t_no)
                    && post_att_is_gif(&item.post, att_idx)
            })
        }) {
            return true;
        }
        if self.cross_threads.values().any(|ct| {
            ct.posts.iter().any(|p| {
                targets
                    .iter()
                    .any(|&(t_no, att_idx)| p.no == t_no && post_att_is_gif(p, att_idx))
            })
        }) {
            return true;
        }
        if let Some(board) = self.board_data()
            && board.threads.iter().any(|t| {
                t.posts.iter().any(|p| {
                    targets
                        .iter()
                        .any(|&(t_no, att_idx)| p.no == t_no && post_att_is_gif(p, att_idx))
                })
            })
        {
            return true;
        }
        if let Some(records) = self.archive_threads()
            && records.iter().any(|r| {
                targets.iter().any(|&(t_no, att_idx)| {
                    att_idx == 0 && r.thread_no == t_no && is_gif_ext(r.op_media_ext.as_deref())
                })
            })
        {
            return true;
        }
        false
    }

    pub fn retain_media_paths(&mut self, mut pred: impl FnMut(&[u64]) -> bool) {
        self.stream
            .expanded_media
            .retain(|k| pred(&Self::stream_key_to_path(k)));
        self.stream
            .zoomed_media
            .retain(|k| pred(&Self::stream_key_to_path(k)));
        self.stream.retain_active_attachments(&mut pred);
        if self
            .last_interactively_expanded_media
            .as_ref()
            .is_some_and(|(path, _)| !pred(path))
        {
            self.last_interactively_expanded_media = None;
        }
    }

    pub fn last_interactively_expanded_media(&self) -> Option<(&[u64], usize)> {
        self.last_interactively_expanded_media
            .as_ref()
            .map(|(p, idx)| (p.as_slice(), *idx))
    }

    pub fn set_pending_scroll_target(&mut self, post_no: u64) {
        self.pending_scroll_target = Some(post_no);
        self.pending_scroll_target_seq = self.pending_scroll_target_seq.wrapping_add(1);
        self.stream.suppress_next_scroll_focus_clamp = true;
    }

    pub fn set_pending_media_check(&mut self, path: NestedReplyPath) {
        let attachment_idx = self
            .stream
            .active_attachments
            .get(&path)
            .copied()
            .unwrap_or(0);
        self.set_pending_attachment_media_check(path, attachment_idx);
    }

    pub fn set_pending_attachment_media_check(
        &mut self,
        path: NestedReplyPath,
        attachment_idx: usize,
    ) {
        let item_key = path.first().copied().unwrap_or(0);
        let is_expanded = self
            .attachment_expansion_mode_at_path(&path, attachment_idx)
            .is_expanded();
        let sub_key = (path.len() > 1).then_some(path);
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.stream
            .set_post_layout_check(scry_core::StreamPostLayoutCheck::ExpandedMedia {
                index: self.stream.focused_idx,
                item_key,
                sub_key,
                attachment_idx,
                is_expanded,
            });
    }

    pub fn set_pending_expand_check(&mut self, path: NestedReplyPath) {
        let item_key = path.first().copied().unwrap_or(0);
        let sub_key = (path.len() > 1).then_some(path);
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.stream
            .set_post_layout_check(scry_core::StreamPostLayoutCheck::ExpandedCard {
                index: self.stream.focused_idx,
                item_key,
                sub_key,
            });
    }

    pub fn set_pending_collapse_check(&mut self, path: NestedReplyPath) {
        let item_key = path.first().copied().unwrap_or(0);
        let sub_key = (path.len() > 1).then_some(path);
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.stream
            .set_post_layout_check(scry_core::StreamPostLayoutCheck::CollapsedCard {
                index: self.stream.focused_idx,
                item_key,
                sub_key,
            });
    }

    pub fn pending_media_check_path(&self) -> Option<NestedReplyPath> {
        match &self.stream.pending_post_layout_check {
            Some(scry_core::StreamPostLayoutCheck::ExpandedMedia {
                item_key, sub_key, ..
            }) => Some(sub_key.clone().unwrap_or_else(|| vec![*item_key])),
            _ => None,
        }
    }

    pub fn pending_expand_check_path(&self) -> Option<NestedReplyPath> {
        match &self.stream.pending_post_layout_check {
            Some(scry_core::StreamPostLayoutCheck::ExpandedCard {
                item_key, sub_key, ..
            }) => Some(sub_key.clone().unwrap_or_else(|| vec![*item_key])),
            _ => None,
        }
    }

    pub fn pending_collapse_check_path(&self) -> Option<NestedReplyPath> {
        match &self.stream.pending_post_layout_check {
            Some(scry_core::StreamPostLayoutCheck::CollapsedCard {
                item_key, sub_key, ..
            }) => Some(sub_key.clone().unwrap_or_else(|| vec![*item_key])),
            _ => None,
        }
    }

    pub fn set_cross_quote_state(&mut self, child_key: u64, state: CrossQuoteState) {
        self.cross_quote_states.insert(child_key, state);
        let mut roots = Vec::new();
        for (parent_path, q) in self.stream.reply_tree.edges() {
            if (*q == child_key || parent_path.contains(&child_key))
                && let Some(&root) = parent_path.first()
                && !roots.contains(&root)
            {
                roots.push(root);
            }
        }
        if roots.is_empty() {
            self.bump_all_comments_and_layouts();
        } else {
            self.bump_comments_for_posts(&roots);
        }
    }

    pub fn insert_cross_thread(
        &mut self,
        board_code: &str,
        thread_no: u64,
        thread: std::sync::Arc<Thread>,
    ) {
        let clean = board_code.trim().trim_matches('/').to_ascii_lowercase();
        let rmap = thread.replies_map();
        self.cross_threads
            .insert((clean.clone(), thread_no), thread);
        self.cross_threads_replies.insert((clean, thread_no), rmap);
        self.bump_all_comments_and_layouts();
    }

    /// Resolves a cross-thread child key (`CROSS_THREAD_KEY_TAG`) to `(&Post, thread_no, board_code)`
    /// when its target thread is loaded in `self.cross_threads`.
    pub fn cross_post_by_child_key(&self, child_key: u64) -> Option<(&Post, u64, &str)> {
        let CrossQuoteState::Resolved {
            board_code,
            thread_no,
            post_key,
        } = self.cross_quote_states.get(&child_key)?
        else {
            return None;
        };
        let thread = self
            .cross_threads
            .get(&(board_code.clone(), *thread_no))?;
        let post = thread.find_post(*post_key)?;
        Some((post, *thread_no, board_code.as_str()))
    }

    /// Resolves the post, board code, thread number, and owning `Thread` (when single-thread or cross-thread)
    /// at the tip of `path`.
    pub fn post_and_thread_at_path<'a>(
        &'a self,
        tab_kind: &'a TabKind,
        path: &[u64],
    ) -> Option<(&'a Post, String, u64, Option<&'a Thread>)> {
        let &last_key = path.last()?;
        if crate::model::api::post::is_cross_thread_child_key(last_key) {
            let CrossQuoteState::Resolved {
                board_code,
                thread_no,
                post_key,
            } = self.cross_quote_states.get(&last_key)?
            else {
                return None;
            };
            let thread = self
                .cross_threads
                .get(&(board_code.clone(), *thread_no))?;
            let post = thread.find_post(*post_key)?;
            return Some((post, board_code.clone(), *thread_no, Some(thread.as_ref())));
        }
        let stream = self.post_stream(tab_kind)?;
        let item = stream.find_by_no(last_key)?;
        let opt_thread = match stream {
            PostStream::SingleThread { thread, .. } => Some(thread),
            PostStream::MergedContainer(_) => None,
        };
        Some((
            item.post,
            item.board_code.to_string(),
            item.thread_no,
            opt_thread,
        ))
    }

    pub fn with_thread(thread: Thread) -> Self {
        let mut s = Self {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(thread),
                ..Default::default()
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_board(page: IndexPage) -> Self {
        let mut s = Self {
            route: RouteSession::Board(BoardSession { page: Some(page) }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_catalog(threads: Vec<CatalogThread>) -> Self {
        let mut s = Self {
            route: RouteSession::Catalog(CatalogSession {
                threads: Some(threads),
                sort: CatalogSort::BumpOrder,
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_archive(threads: Vec<ArchivedThreadRecord>) -> Self {
        let mut s = Self {
            route: RouteSession::Archive(ArchiveSession {
                threads: Some(threads),
                ..Default::default()
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_merged(posts: Vec<MergedPostItem>) -> Self {
        let mut s = Self {
            route: RouteSession::ContainerMerged(ContainerMergedSession {
                posts,
                thread_ids: Vec::new(),
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

}
