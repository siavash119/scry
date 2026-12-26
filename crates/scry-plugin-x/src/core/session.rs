//! Per-tab session state ([`XTabSession`]), cached stream projections, and screenshot job
//! snapshots for `XPlugin`.

use super::*;

#[derive(Debug, Clone)]
pub struct XStreamProjection {
    pub revision: u64,
    pub items: Arc<[XStreamItem]>,
    pub by_id: Arc<HashMap<u64, XPost>>,
    pub backlinks: Arc<HashMap<u64, Vec<nested_replies::XReplyBacklink>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct XProjectionCacheKey {
    pub(super) content_rev: u64,
    pub(super) display_mode: ConversationDisplayMode,
    pub(super) hide_reposts: bool,
    pub(super) media_only: bool,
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
pub(super) struct ProjectionCacheCell(RwLock<ProjectionCacheState>);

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
    pub(super) display_mode: ConversationDisplayMode,
    listing_view_mode: Option<scry_core::ListingViewMode>,
    pub catalog_navigation_mode_override: Option<scry_core::CatalogNavigationMode>,
    pub(super) thread: Option<ConversationThreadData>,
    pub(super) timeline: Option<TimelineData>,
    pub user_profile: Option<XUserProfile>,
    pub trend_locations: Vec<TrendLocation>,
    pub location_picker_open: bool,
    pub location_filter_query: String,
    /// Draft query text for the toolbar `"Search X…"` input on `Search` and `Trends` tabs.
    /// `None` displays the active `XRoute::Search.query` (or empty on `Trends`); `Some("")`
    /// preserves an intentionally cleared box so Backspace/Delete never snaps back.
    pub live_search_draft: Option<String>,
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
    pub(super) hide_reposts: bool,
    pub(super) media_only: bool,
    pub(super) inline_resolved_posts: HashMap<u64, XPost>,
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
    pub manual_refresh: scry_core::RefreshWave,
    pub background_refresh: scry_core::RefreshWave,
    pub manual_refresh_pending_children: HashSet<TabId>,
    pub background_refresh_pending_children: HashSet<TabId>,
    pub last_refreshed_unix: Option<i64>,
    pub(super) content_rev: u64,
    pub(super) projection_cache: ProjectionCacheCell,
}

impl Default for XTabSession {
    fn default() -> Self {
        let mut stream = VirtualStream::new();
        stream.reply_tree =
            scry_core::InlineReplyTree::with_config(MAX_X_NESTED_DEPTH - 1, false, true);
        Self {
            display_mode: ConversationDisplayMode::default(),
            listing_view_mode: None,
            catalog_navigation_mode_override: None,
            thread: None,
            timeline: None,
            user_profile: None,
            trend_locations: Vec::new(),
            location_picker_open: false,
            location_filter_query: String::new(),
            live_search_draft: None,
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
            manual_refresh: scry_core::RefreshWave::default(),
            background_refresh: scry_core::RefreshWave::default(),
            manual_refresh_pending_children: HashSet::new(),
            background_refresh_pending_children: HashSet::new(),
            last_refreshed_unix: None,
            content_rev: 0,
            projection_cache: ProjectionCacheCell::default(),
        }
    }
}

impl XTabSession {
    pub(super) fn bump_content_revision(&mut self) {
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

    pub fn effective_listing_view_mode(
        &self,
        route: &XRoute,
        settings: &XSettings,
    ) -> scry_core::ListingViewMode {
        if !route.supports_catalog_view() {
            return scry_core::ListingViewMode::Stream;
        }
        self.listing_view_mode
            .unwrap_or(settings.default_listing_view_mode)
    }

    pub fn set_listing_view_mode(&mut self, mode: scry_core::ListingViewMode) {
        self.listing_view_mode = Some(mode);
        self.bump_content_revision();
    }

    pub fn effective_catalog_navigation_mode(
        &self,
        settings: &XSettings,
    ) -> scry_core::CatalogNavigationMode {
        self.catalog_navigation_mode_override
            .unwrap_or(settings.catalog_navigation_mode)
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

    /// Returns the active manual / initial-load [`scry_core::RefreshWave`] for the toolbar
    /// `Refresh` button. Background auto-refreshes are excluded so the button never flickers.
    pub fn effective_manual_refresh_wave(&self) -> scry_core::RefreshWave {
        if self.is_merged_container {
            self.manual_refresh
        } else if self.loading && !self.pending_background_poll {
            scry_core::RefreshWave::single_active()
        } else {
            scry_core::RefreshWave::default()
        }
    }

    /// Returns the active background auto-refresh [`scry_core::RefreshWave`] for the `Auto` pill.
    pub fn effective_background_refresh_wave(&self) -> scry_core::RefreshWave {
        if self.is_merged_container {
            self.background_refresh
        } else {
            scry_core::RefreshWave::default()
        }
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
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
}

