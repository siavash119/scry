use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use scry_core::{PluginTabStore, StreamItemKey, TabId};
use scry_iced::{
    BodyInteractionOutcome, ContentGeneration, HydratedBodyEntry, HydratedBodyPool,
    MeasuredLayoutCache, SelectableBodyEvent,
};

use crate::gui::components::post_card::{
    compute_stream_post_card_geometry, estimate_post_card_height,
    layout_geometry_key_with_card_width, stream_item_cache_key,
};
use crate::gui::components::quick_reply::QuickReplyComposerCache;
use crate::gui::components::rich_comment::chan_body_highlighter;
use crate::model::api::post::QuoteTarget;
use crate::model::filter::FilterRule;
pub use crate::model::session::{
    ArchiveSession, BoardSession, CatalogSession, CatalogSort,
    ContainerMergedSession, DirtyPosts, ExternalAction, MediaToggleOutcome,
    MergedPostItem, NestedReplyPath, PendingFrameRequest, PostStream, RouteSession, ScreenshotPlan,
    ScreenshotScope, SelectionAction, SessionRevisions, SessionTransition, StreamIndexData,
    StreamPostRef, TabSession, ThreadSession, ThreadViewMode, is_catalog_thread_visible,
    is_post_visible, is_thread_visible, matches_filter,
};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::TabKind;

/// Outcome of a read-only `SelectableBodyEvent` or `text_editor::Action` on a post comment buffer.
#[derive(Debug, Clone, PartialEq)]
pub enum CommentInteractionOutcome {
    None,
    ScrollDelta(f32),
    QuoteClicked(QuoteTarget),
    QuoteSecondaryClicked(QuoteTarget),
}

/// Path-addressed adapter over scry's window-hydrated [`HydratedBodyPool`] mapping root post
/// paths (`&[post_no]`) to `StreamItemKey::root(post_no)` and inline nested reply paths
/// (`&[root_no, ..., child_no]`) to `StreamItemKey::sub(root_no, path)`.
#[derive(Debug, Clone, Default)]
pub struct ChanBodyPool(pub HydratedBodyPool<NestedReplyPath>);

impl ChanBodyPool {
    pub fn new() -> Self {
        Self(HydratedBodyPool::new())
    }

    pub fn split_path(path: &[u64]) -> Option<(u64, Option<NestedReplyPath>)> {
        let &root = path.first()?;
        if path.len() == 1 {
            Some((root, None))
        } else {
            Some((root, Some(path.to_vec())))
        }
    }

    pub fn pool(&self) -> &HydratedBodyPool<NestedReplyPath> {
        &self.0
    }

    pub fn pool_mut(&mut self) -> &mut HydratedBodyPool<NestedReplyPath> {
        &mut self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn contains_key(&self, path: &[u64]) -> bool {
        Self::split_path(path).is_some_and(|(root, sub)| self.0.contains(root, sub.as_ref()))
    }

    pub fn entry(&self, path: &[u64]) -> Option<&HydratedBodyEntry> {
        self.entry_chunk(path, 0)
    }

    pub fn entry_chunk(&self, path: &[u64], chunk_idx: usize) -> Option<&HydratedBodyEntry> {
        let (root, sub) = Self::split_path(path)?;
        self.0.get_chunk(root, sub.as_ref(), chunk_idx)
    }

    pub fn get(&self, path: &[u64]) -> Option<&iced::widget::text_editor::Content> {
        self.entry(path).map(|e| &e.content)
    }

    pub fn ensure(&mut self, path: &[u64], text: &str) {
        self.ensure_with_embeds(path, text, false);
    }

    /// Ensures hydrated buffer(s) for `path`. For posts with no embeddable URLs (95%+ of posts)
    /// or when `embeds_enabled == false`, uses a single buffer at `attachment_idx = 0` and clears
    /// any stale `chunk_idx >= 1` entries. For posts with interleaved `LinkEmbed`s, keys each
    /// `BodyBlock::Text` chunk at `attachment_idx = chunk_idx` and trims any trailing stale chunks.
    pub fn ensure_with_embeds(&mut self, path: &[u64], text: &str, embeds_enabled: bool) {
        let Some((root, sub)) = Self::split_path(path) else {
            return;
        };
        if !embeds_enabled || scry_core::extract_embed_keys_from_text(text).is_empty() {
            self.0.ensure_entry(root, sub.clone(), text);
            self.0.truncate_chunks_from(root, sub.as_ref(), 1);
            return;
        }
        let blocks = scry_core::split_text_into_body_blocks(
            vec![scry_core::RichTextSpan::<()>::plain(text)],
            |key, raw_url, _| scry_core::LinkEmbedSpec {
                key,
                raw_url,
                state: scry_core::LinkEmbedState::Unloaded,
                on_load: None,
                on_primary: None,
                on_open_browser: None,
                hint_id: None,
            },
        );
        let mut chunk_idx = 0usize;
        for block in blocks {
            if let scry_core::BodyBlock::Text(spans) = block {
                let chunk_text: String = spans.into_iter().map(|s| s.text).collect();
                self.0
                    .ensure_chunk(root, sub.clone(), chunk_idx, &chunk_text);
                chunk_idx += 1;
            }
        }
        self.0.truncate_chunks_from(root, sub.as_ref(), chunk_idx);
    }

    pub fn retain_paths(&mut self, mut keep: impl FnMut(&[u64]) -> bool) {
        self.0.retain(|root, sub| match sub {
            Some(path) => keep(path.as_slice()),
            None => keep(&[root]),
        });
    }
}

/// Iced-specific transient presentation cache for a single tab, owning window-hydrated
/// [`ChanBodyPool`] comment buffers, Quick Reply `text_editor::Content`, and [`MeasuredLayoutCache`].
#[derive(Debug, Clone)]
pub struct ChanTabViewCache {
    pub comment_contents: ChanBodyPool,
    pub draft_comment_content: Option<iced::widget::text_editor::Content>,
    pub draft_comment_generation: ContentGeneration,
    pub measured_layout_cache: Arc<RwLock<MeasuredLayoutCache>>,
    pub gallery_layout_cache: Arc<RwLock<MeasuredLayoutCache>>,
    synced_revisions: SessionRevisions,
    body_pool_evicted: bool,
}

impl Default for ChanTabViewCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ChanTabViewCache {
    pub fn new() -> Self {
        Self {
            comment_contents: ChanBodyPool::new(),
            draft_comment_content: None,
            draft_comment_generation: ContentGeneration::next(),
            measured_layout_cache: Arc::new(RwLock::new(MeasuredLayoutCache::default())),
            gallery_layout_cache: Arc::new(RwLock::new(MeasuredLayoutCache::default())),
            synced_revisions: SessionRevisions::default(),
            body_pool_evicted: false,
        }
    }

    /// Evicts heavy `cosmic_text` body buffers on long-inactive background tabs while preserving
    /// lightweight `MeasuredLayoutCache` (`f32` card heights) and `draft_comment_content`.
    pub fn evict_body_pool(&mut self) {
        if !self.comment_contents.pool().is_empty() {
            self.comment_contents = ChanBodyPool::new();
            self.body_pool_evicted = true;
        }
    }

    /// Returns the monotonic generation tag associated with `path`'s hydrated body entry, if tracked.
    pub fn comment_generation(&self, path: &[u64]) -> Option<u64> {
        self.comment_contents.entry(path).map(|e| e.generation.get())
    }

    /// Pull-based $O(1)$ reconciliation of presentation caches (`MeasuredLayoutCache`,
    /// `comment_contents`, and `draft_comment_content`) from `session.revisions()` and
    /// `session.dirty_posts_since(...)`.
    pub fn reconcile(&mut self, session: &TabSession) {
        let rev = session.revisions();
        if rev == self.synced_revisions {
            return;
        }
        let prev = self.synced_revisions;
        let dirty = session.dirty_posts_since(prev.layout_epoch);

        if rev.route_epoch != prev.route_epoch || matches!(dirty, DirtyPosts::All) {
            if let Ok(mut guard) = self.measured_layout_cache.write() {
                guard.clear_items();
            }
        } else if let DirtyPosts::Posts(post_nos) = dirty
            && !post_nos.is_empty()
            && let Ok(mut guard) = self.measured_layout_cache.write()
        {
            let is_container =
                !session.merged_posts().is_empty() && session.thread_data().is_none();
            let stream_opt = session.post_stream_with_board("");
            for &no in post_nos {
                guard.evict_item(no);
                if is_container
                    && let Some(ref stream) = stream_opt
                {
                    for item in stream.iter() {
                        if item.post.no == no || item.post.stream_key() == no {
                            let ck = stream_item_cache_key(
                                true,
                                item.board_code,
                                item.post.stream_key(),
                            );
                            guard.evict_item(ck);
                        }
                    }
                }
            }
        }

        if rev.route_epoch != prev.route_epoch
            || (rev.comments_epoch != prev.comments_epoch && matches!(dirty, DirtyPosts::All))
        {
            self.comment_contents.clear();
            let _ = self.sync_body_pool(session);
        } else if rev.comments_epoch != prev.comments_epoch {
            let embeds_enabled =
                session.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off;
            if let DirtyPosts::Posts(post_nos) = dirty {
                for &no in post_nos {
                    if self.comment_contents.contains_key(&[no]) {
                        let text = session.clean_comment_for_post(None, no);
                        if !text.is_empty() {
                            self.comment_contents
                                .ensure_with_embeds(&[no], &text, embeds_enabled);
                        }
                    }
                }
            }
            let mut active_nested: Vec<NestedReplyPath> =
                Vec::with_capacity(session.nested_quotes().len());
            for (parent_path, target_no) in session.nested_quotes() {
                let mut child_path = parent_path.clone();
                child_path.push(*target_no);
                let text = session.clean_comment_for_post(None, *target_no);
                if !text.is_empty() {
                    self.comment_contents
                        .ensure_with_embeds(&child_path, &text, embeds_enabled);
                }
                active_nested.push(child_path);
            }
            self.comment_contents.retain_paths(|path| {
                path.len() <= 1 || active_nested.iter().any(|ap| ap.as_slice() == path)
            });
            if rev.stream_items_epoch != prev.stream_items_epoch
                || rev.focus_epoch != prev.focus_epoch
            {
                let _ = self.sync_body_pool(session);
            }
        } else if rev.stream_items_epoch != prev.stream_items_epoch
            || rev.focus_epoch != prev.focus_epoch
        {
            if rev.stream_items_epoch != prev.stream_items_epoch
                && let Ok(mut guard) = self.measured_layout_cache.write()
            {
                guard.card_y_offsets.clear();
            }
            let _ = self.sync_body_pool(session);
        }

        if rev.draft_epoch != prev.draft_epoch {
            if !session.draft().is_open && session.draft().comment.is_empty() {
                self.draft_comment_content = None;
            } else if session.draft().is_open && !session.draft().preview_mode {
                self.sync_draft_comment_editor(session);
            }
        }

        self.body_pool_evicted = false;
        self.synced_revisions = rev;
    }

    /// Alias for [`Self::reconcile`].
    pub fn sync_after_mutation(&mut self, session: &TabSession) {
        self.reconcile(session);
    }

    /// Reconciles revisions and ensures the active hydration window of [`Self::comment_contents`]
    /// is populated (e.g. after tab activation or restoration).
    pub fn sync_with_session(&mut self, session: &TabSession) {
        self.reconcile(session);
        self.body_pool_evicted = false;
        let _ = self.sync_body_pool(session);
        if session.draft().is_open && !session.draft().preview_mode {
            self.sync_draft_comment_editor(session);
        }
    }

    /// Synchronizes [`Self::comment_contents`] with `session`'s active [`scry_core::VirtualStreamPlan`]
    /// hydration window (plus any active inline nested reply paths), returning `true` if any new
    /// comment buffer was newly hydrated.
    pub fn sync_body_pool(&mut self, session: &TabSession) -> bool {
        if session.post_stream_with_board("").is_some() {
            return self.sync_post_stream_body_pool(session);
        }
        if let Some(index) = session.board_data() {
            let mut to_ensure = Vec::new();
            for thread in &index.threads {
                let thread_op = thread.op().map(|op| op.no);
                if let Some(op) = thread.op()
                    && let Some(clean) = op.clean_com()
                    && !clean.is_empty()
                {
                    to_ensure.push((op.no, session.annotate_clean_com_for_op(clean, Some(op.no))));
                }
                for reply in thread.replies() {
                    if let Some(clean) = reply.clean_com()
                        && !clean.is_empty()
                    {
                        let op_no = thread_op.unwrap_or_else(|| reply.op_no());
                        to_ensure.push((
                            reply.no,
                            session.annotate_clean_com_for_op(clean, Some(op_no)),
                        ));
                    }
                }
            }
            let embeds_enabled =
                session.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off;
            let mut inserted = false;
            for (no, text) in to_ensure {
                if !self.comment_contents.contains_key(&[no]) {
                    inserted = true;
                }
                self.comment_contents
                    .ensure_with_embeds(&[no], &text, embeds_enabled);
            }
            return inserted;
        }
        if let Some(catalog) = session.catalog_data() {
            let total = catalog.len();
            let (s, e) = if total <= 80 {
                (0, total)
            } else {
                (
                    session.focused_idx().saturating_sub(16),
                    (session.focused_idx() + 32).min(total),
                )
            };
            let items: Vec<(u64, String)> = catalog[s..e]
                .iter()
                .filter_map(|t| {
                    let clean = crate::model::api::clean_html_comment(t.com.as_deref()?);
                    (!clean.is_empty()).then_some((t.no, clean))
                })
                .collect();
            let embeds_enabled =
                session.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off;
            let mut inserted = false;
            for (no, text) in items {
                if !self.comment_contents.contains_key(&[no]) {
                    inserted = true;
                }
                self.comment_contents
                    .ensure_with_embeds(&[no], &text, embeds_enabled);
            }
            return inserted;
        }
        false
    }

    fn sync_post_stream_body_pool(&mut self, session: &TabSession) -> bool {
        let is_container = !session.merged_posts().is_empty() && session.thread_data().is_none();
        let vis = session.cached_or_default_stream_visibility();
        let idx_cache = session.stream_index();

        let focused_vis_idx = vis
            .visible_indices
            .binary_search(&session.focused_idx())
            .ok()
            .or_else(|| {
                (!vis.visible_indices.is_empty()).then(|| {
                    vis.visible_indices
                        .partition_point(|&i| i < session.focused_idx())
                        .min(vis.visible_indices.len() - 1)
                })
            });

        let (total_vis, plan, hydrated_items, nested_entries, focused_root_entry) = {
            let Some(stream) = session.post_stream_with_board("") else {
                return false;
            };
            if stream.is_empty() || vis.visible_indices.is_empty() {
                self.comment_contents.clear();
                return false;
            }
            let vis_len = vis.visible_indices.len();
            let cached_heights: Vec<Option<f32>> = {
                let guard = self.measured_layout_cache.read().ok();
                vis.visible_indices
                    .iter()
                    .map(|&orig_idx| {
                        let item = stream.get(orig_idx)?;
                        let cache_k =
                            stream_item_cache_key(is_container, item.board_code, item.post.no);
                        guard.as_ref().and_then(|g| {
                            g.card_heights
                                .get(&cache_k)
                                .or_else(|| g.estimated_heights.get(&cache_k))
                                .copied()
                        })
                    })
                    .collect()
            };
            let mut heights: Vec<f32> = Vec::with_capacity(vis_len);
            for (slot_i, &orig_idx) in vis.visible_indices.iter().enumerate() {
                let h = if let Some(Some(cached)) = cached_heights.get(slot_i) {
                    *cached
                } else if let Some(item) = stream.get(orig_idx) {
                    if vis_len <= 220 {
                        crate::core::geometry::estimate_stream_post_height_headless(
                            session,
                            &item,
                            is_container,
                            &idx_cache,
                            1.0,
                            PostCardWidthMode::Tight,
                            0.0,
                        )
                    } else {
                        let approx_lines = item
                            .post
                            .com
                            .as_ref()
                            .map_or(1, |c| (c.len() / 72).max(1))
                            as f32;
                        let media_h = if item.post.has_file() { 96.0 } else { 0.0 };
                        56.0 + (approx_lines * 18.2).max(media_h)
                    }
                } else {
                    120.0
                };
                heights.push(h);
            }

            let plan = session.stream().plan(&heights, focused_vis_idx);

            let thread_op_no = session.thread_data().and_then(|t| t.op()).map(|op| op.no);

            let mut hydrated: HashMap<usize, (u64, String)> =
                HashMap::with_capacity(plan.mounted_count());
            for vis_i in plan.hydration_indices() {
                if let Some(&orig_idx) = vis.visible_indices.get(vis_i)
                    && let Some(item) = stream.get(orig_idx)
                {
                    let op_no = Some(session.op_no_for_post(item.post, false));
                    let text = idx_cache
                        .clean_comments
                        .get(&item.post.no)
                        .cloned()
                        .or_else(|| item.post.clean_com())
                        .map(|c| session.annotate_clean_com_for_op(c, op_no))
                        .unwrap_or_default();
                    hydrated.insert(vis_i, (item.post.no, text));
                }
            }

            let mut nested = Vec::with_capacity(session.nested_quotes().len());
            for (parent_path, quoted_no) in session.nested_quotes() {
                let mut child_path = parent_path.clone();
                child_path.push(*quoted_no);
                if crate::model::api::post::is_cross_thread_child_key(*quoted_no) {
                    let annotated = session.clean_comment_for_post(None, *quoted_no);
                    if !annotated.is_empty() {
                        nested.push((child_path, annotated));
                    }
                } else if let Some(clean) = idx_cache
                    .clean_comments
                    .get(quoted_no)
                    .cloned()
                    .or_else(|| stream.find_by_no(*quoted_no).and_then(|i| i.post.clean_com()))
                {
                    let op_no = stream
                        .find_by_no(*quoted_no)
                        .map(|i| session.op_no_for_post(i.post, false))
                        .or(thread_op_no);
                    let annotated = session.annotate_clean_com_for_op(clean, op_no);
                    if !annotated.is_empty() {
                        nested.push((child_path, annotated));
                    }
                }
            }

            let focused_extra = stream.get(session.focused_idx()).and_then(|item| {
                let op_no = Some(session.op_no_for_post(item.post, false));
                let text = idx_cache
                    .clean_comments
                    .get(&item.post.no)
                    .cloned()
                    .or_else(|| item.post.clean_com())
                    .map(|c| session.annotate_clean_com_for_op(c, op_no))?;
                (!text.is_empty()).then_some((item.post.no, text))
            });

            (vis_len, plan, hydrated, nested, focused_extra)
        };

        let embeds_enabled =
            session.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off;
        let mut inserted_new = false;
        let mut extra_retained: Vec<StreamItemKey<NestedReplyPath>> =
            Vec::with_capacity(nested_entries.len() + 1);
        let mut active_roots: HashSet<u64> =
            HashSet::with_capacity(plan.mounted_count().saturating_add(2));

        for (child_path, text) in nested_entries {
            if let Some(&root_no) = child_path.first() {
                if !self.comment_contents.contains_key(&child_path) {
                    inserted_new = true;
                }
                self.comment_contents
                    .ensure_with_embeds(&child_path, &text, embeds_enabled);
                extra_retained.push(StreamItemKey::sub(root_no, child_path));
            }
        }

        if let Some((f_no, f_text)) = focused_root_entry {
            let safe_f = scry_core::clamp_stream_item_key(f_no);
            if !self.comment_contents.contains_key(&[safe_f]) {
                inserted_new = true;
            }
            self.comment_contents
                .ensure_with_embeds(&[safe_f], &f_text, embeds_enabled);
            extra_retained.push(StreamItemKey::root(safe_f));
            active_roots.insert(safe_f);
        }

        for vis_i in plan.hydration_indices() {
            if let Some((post_no, text)) = hydrated_items.get(&vis_i)
                && !text.is_empty()
            {
                let safe_key = scry_core::clamp_stream_item_key(*post_no);
                if !self.comment_contents.contains_key(&[safe_key]) {
                    inserted_new = true;
                }
                self.comment_contents
                    .ensure_with_embeds(&[safe_key], text, embeds_enabled);
                active_roots.insert(safe_key);
            }
        }

        self.comment_contents.0.retain(|root, sub| match sub {
            Some(path) => extra_retained.contains(&StreamItemKey::sub(root, path.clone())),
            None => {
                total_vis <= scry_core::VIRTUAL_STREAM_THRESHOLD || active_roots.contains(&root)
            }
        });

        inserted_new
    }

    /// Computes the `u64` geometry cache key with `Expand` width mode.
    pub fn layout_geometry_key(
        session: &TabSession,
        viewport_width: f32,
        viewport_height: f32,
        is_container: bool,
        font_scale: f32,
    ) -> u64 {
        layout_geometry_key_with_card_width(
            session,
            viewport_width,
            viewport_height,
            is_container,
            font_scale,
            PostCardWidthMode::Expand,
            0.0,
            scry_core::TimestampDisplayMode::SystemTime,
        )
    }

    /// Estimates (or reads from `measured_layout_cache`) the outer height of `item` in `Expand` mode.
    pub fn estimate_stream_post_height(
        &self,
        session: &TabSession,
        item: &StreamPostRef<'_>,
        is_container: bool,
        stream_index: &StreamIndexData,
        font_scale: f32,
    ) -> f32 {
        self.estimate_stream_post_height_with_card_width(
            session,
            item,
            is_container,
            stream_index,
            font_scale,
            PostCardWidthMode::Expand,
            0.0,
        )
    }

    /// Estimates (or reads from `measured_layout_cache` when `geometry_key` matches)
    /// the outer height of `item`, honoring `width_mode` and `max_card_width`.
    #[allow(clippy::too_many_arguments)]
    pub fn estimate_stream_post_height_with_card_width(
        &self,
        session: &TabSession,
        item: &StreamPostRef<'_>,
        is_container: bool,
        stream_index: &StreamIndexData,
        font_scale: f32,
        width_mode: PostCardWidthMode,
        max_card_width: f32,
    ) -> f32 {
        estimate_post_card_height(
            session,
            &self.measured_layout_cache,
            item,
            stream_index,
            crate::gui::components::post_card::StreamPostGeometryParams {
                is_container,
                font_scale,
                viewport_width: session.viewport_width(),
                viewport_height: session.viewport_height(),
                width_mode,
                max_card_width,
                timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
                for_screenshot: false,
            },
        )
    }

    /// Clamps `focused_idx` into the visible scroll viewport using `Expand` card width mode.
    pub fn clamp_focus_to_viewport(
        &mut self,
        session: &mut TabSession,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        font_scale: f32,
    ) -> bool {
        self.clamp_focus_to_viewport_with_card_width(
            session,
            tab_kind,
            filters,
            font_scale,
            PostCardWidthMode::Expand,
            0.0,
        )
    }

    /// Clamps `focused_idx` into the visible scroll viewport using `PostCard` height estimation,
    /// synchronizing window-hydrated comment buffers when `focused_idx` moves.
    pub fn clamp_focus_to_viewport_with_card_width(
        &mut self,
        session: &mut TabSession,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        font_scale: f32,
        width_mode: PostCardWidthMode,
        max_card_width: f32,
    ) -> bool {
        self.sync_viewport_with_layout(
            session,
            tab_kind,
            filters,
            crate::core::geometry::PostCardLayoutParams {
                font_scale,
                width_mode,
                max_card_width,
            },
            true,
        )
    }

    /// Updates `session.stream().viewport_index_band` using `MeasuredLayoutCache` + `PostCard`
    /// height estimation, and optionally clamps `focused_idx` into the visible viewport when
    /// `clamp_focus` is `true`.
    pub fn sync_viewport_with_layout(
        &mut self,
        session: &mut TabSession,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        layout: crate::core::geometry::PostCardLayoutParams,
        clamp_focus: bool,
    ) -> bool {
        let crate::core::geometry::PostCardLayoutParams {
            font_scale,
            width_mode,
            max_card_width,
        } = layout;
        let is_container = matches!(tab_kind, TabKind::Container);
        let vw = if session.viewport_width() > 120.0 {
            session.viewport_width()
        } else {
            900.0
        };
        let vh = if session.viewport_height() > 120.0 {
            session.viewport_height()
        } else {
            700.0
        };
        let expected_key = layout_geometry_key_with_card_width(
            session,
            vw,
            vh,
            is_container,
            font_scale,
            width_mode,
            max_card_width,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let new_est: std::cell::RefCell<Vec<(u64, f32)>> = std::cell::RefCell::new(Vec::new());
        let changed = {
            let cache_guard = self.measured_layout_cache.read().ok();
            session.sync_viewport_with_estimator(
                tab_kind,
                filters,
                |model_session, item, item_is_container, stream_index| {
                    let cache_key =
                        stream_item_cache_key(item_is_container, item.board_code, item.post.no);
                    if let Some(guard) = cache_guard.as_ref()
                        && let Some(h) = guard.get_any_height(expected_key, cache_key)
                    {
                        return h;
                    }
                    let (_, h) = compute_stream_post_card_geometry(
                        model_session,
                        item,
                        stream_index,
                        crate::gui::components::post_card::StreamPostGeometryParams {
                            is_container: item_is_container,
                            font_scale,
                            viewport_width: vw,
                            viewport_height: vh,
                            width_mode,
                            max_card_width,
                            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
                            for_screenshot: false,
                        },
                        false,
                        false,
                    );
                    new_est.borrow_mut().push((cache_key, h));
                    h
                },
                clamp_focus,
            )
        };
        let new_est = new_est.into_inner();
        if !new_est.is_empty()
            && let Ok(mut guard) = self.measured_layout_cache.write()
        {
            guard.ensure_key(expected_key);
            for (k, h) in new_est {
                guard.estimated_heights.insert(k, h);
            }
        }
        if changed {
            let _ = self.sync_body_pool(session);
        }
        changed
    }

    /// Rebuilds the window-hydrated `comment_contents` pool from scratch (clearing stale buffers).
    pub fn rebuild_comment_contents(&mut self, session: &TabSession) {
        self.comment_contents.clear();
        self.synced_revisions = session.revisions();
        let _ = self.sync_body_pool(session);
    }

    /// Hydrates a single nested reply comment buffer if missing.
    pub fn ensure_comment_for_nested_path(
        &mut self,
        session: &TabSession,
        path: &[u64],
        post_no: u64,
    ) {
        if self.comment_contents.contains_key(path) {
            return;
        }
        let embeds_enabled =
            session.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off;
        let text = session.clean_comment_for_post(None, post_no);
        if !text.is_empty() {
            self.comment_contents
                .ensure_with_embeds(path, &text, embeds_enabled);
        }
    }

    /// Ensures the active window of comment buffers is hydrated.
    pub fn ensure_comment_contents(&mut self, session: &TabSession) {
        self.sync_with_session(session);
    }

    /// Hydrates `comment_contents` for the active window around `center_idx`.
    pub fn ensure_comment_content_at(&mut self, session: &TabSession, center_idx: usize) {
        self.sync_with_session(session);
        if let Some(post_no) = session
            .post_stream_with_board("")
            .and_then(|s| s.get(center_idx).map(|r| r.post.no))
        {
            self.ensure_comment_content_for_post_no(session, post_no);
        }
    }

    /// Synchronizes `comment_contents` with the active scroll window and returns `true` if any new buffer was hydrated.
    pub fn ensure_comment_contents_for_scroll(&mut self, session: &TabSession) -> bool {
        self.reconcile(session);
        self.sync_body_pool(session)
    }

    /// Ensures the root comment buffer for `post_no` is populated and matches current cleaned/annotated text,
    /// preserving any existing up-to-date buffer (and minting a fresh `ContentGeneration` if changed).
    pub fn ensure_comment_content_for_post_no(&mut self, session: &TabSession, post_no: u64) {
        let embeds_enabled =
            session.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off;
        let text = session.clean_comment_for_post(None, post_no);
        if !text.is_empty() {
            self.comment_contents
                .ensure_with_embeds(&[post_no], &text, embeds_enabled);
        }
    }

    /// Ensures comment buffers are populated for every root post in `post_nos` plus any expanded nested replies
    /// (used for unvirtualized offscreen `PostScreenshot` rendering and incremental thread appends).
    pub fn ensure_comment_contents_for_posts(&mut self, session: &TabSession, post_nos: &[u64]) {
        let embeds_enabled =
            session.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off;
        for &no in post_nos {
            if !self.comment_contents.contains_key(&[no]) {
                let text = session.clean_comment_for_post(None, no);
                if !text.is_empty() {
                    self.comment_contents
                        .ensure_with_embeds(&[no], &text, embeds_enabled);
                }
            }
        }
        let nested: Vec<(Vec<u64>, u64)> = session
            .nested_quotes()
            .iter()
            .filter(|(p, _)| p.first().is_some_and(|root| post_nos.contains(root)))
            .map(|(p, tgt)| {
                let mut cp = p.clone();
                cp.push(*tgt);
                (cp, *tgt)
            })
            .collect();
        for (path, tgt) in nested {
            self.ensure_comment_for_nested_path(session, &path, tgt);
        }
    }

    /// Hydrates comment buffers around `op` so offscreen/virtualized destinations render immediately.
    pub fn hydrate_scroll_op(
        &mut self,
        session: &TabSession,
        _tab_kind: &TabKind,
        op: &scry_plugin_sdk::ScrollOp,
    ) {
        self.reconcile(session);
        match op {
            scry_plugin_sdk::ScrollOp::SnapTop
            | scry_plugin_sdk::ScrollOp::SnapBottom
            | scry_plugin_sdk::ScrollOp::ScrollToY(_) => {
                let _ = self.sync_body_pool(session);
            }
            scry_plugin_sdk::ScrollOp::AlignItem {
                item_key,
                sub_path,
                ..
            } => {
                let _ = self.sync_body_pool(session);
                self.ensure_comment_content_for_post_no(session, *item_key);
                if let Some(path) = sub_path
                    && let Some(&target_no) = path.last()
                {
                    self.ensure_comment_for_nested_path(session, path, target_no);
                }
            }
            scry_plugin_sdk::ScrollOp::ScrollBy(_) => {}
        }
    }

    // --- scry SelectableBody / HydratedBodyPool interaction helpers ---

    fn map_body_outcome(outcome: BodyInteractionOutcome<QuoteTarget>) -> CommentInteractionOutcome {
        let into_target = |tok: scry_iced::BodyClickedToken<QuoteTarget>| match tok {
            scry_iced::BodyClickedToken::Url(url) => QuoteTarget::Url(url),
            scry_iced::BodyClickedToken::Custom(target) => target,
        };
        match outcome {
            BodyInteractionOutcome::ScrollDelta(dy) => CommentInteractionOutcome::ScrollDelta(dy),
            BodyInteractionOutcome::TokenClicked(token) => {
                CommentInteractionOutcome::QuoteClicked(into_target(token))
            }
            BodyInteractionOutcome::TokenSecondaryClicked(token) => {
                CommentInteractionOutcome::QuoteSecondaryClicked(into_target(token))
            }
            BodyInteractionOutcome::Focused | BodyInteractionOutcome::None => {
                CommentInteractionOutcome::None
            }
        }
    }

    /// Processes a [`SelectableBodyEvent`] from [`scry_iced::build_selectable_body`] via
    /// [`HydratedBodyPool::apply_event`], preserving drag-selections without firing quote/URL clicks
    /// and forwarding mouse-wheel scroll deltas.
    pub fn apply_comment_body_event(
        &mut self,
        session: &mut TabSession,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        event: SelectableBodyEvent,
    ) -> CommentInteractionOutcome {
        self.apply_comment_chunk_body_event(session, tab_kind, path, post_no, 0, event)
    }

    pub fn apply_comment_chunk_body_event(
        &mut self,
        session: &mut TabSession,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        chunk_idx: usize,
        event: SelectableBodyEvent,
    ) -> CommentInteractionOutcome {
        let Some((root_no, sub_opt)) = ChanBodyPool::split_path(&path) else {
            return CommentInteractionOutcome::None;
        };
        if matches!(
            event,
            SelectableBodyEvent::EditorAction(iced::widget::text_editor::Action::Click(..))
        ) {
            session.focus_comment_path(tab_kind, &path, post_no);
            self.ensure_comment_for_nested_path(session, &path, post_no);
        }
        let fallback = (chunk_idx == 0 && !self.comment_contents.contains_key(&path))
            .then(|| session.clean_comment_for_post(tab_kind, post_no))
            .filter(|s| !s.is_empty());
        let hl = chan_body_highlighter();
        let out = self.comment_contents.0.apply_chunk_event(
            root_no,
            sub_opt,
            chunk_idx,
            fallback.as_deref(),
            event,
            hl.as_ref(),
        );
        Self::map_body_outcome(out)
    }

    /// Processes a direct programmatic `text_editor::Action` via [`HydratedBodyPool::apply_direct_action`].
    pub fn apply_comment_action(
        &mut self,
        session: &mut TabSession,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    ) -> CommentInteractionOutcome {
        let Some((root_no, sub_opt)) = ChanBodyPool::split_path(&path) else {
            return CommentInteractionOutcome::None;
        };
        if matches!(action, iced::widget::text_editor::Action::Click(..)) {
            session.focus_comment_path(tab_kind, &path, post_no);
            self.ensure_comment_for_nested_path(session, &path, post_no);
        }
        let fallback = (!self.comment_contents.contains_key(&path))
            .then(|| session.clean_comment_for_post(tab_kind, post_no))
            .filter(|s| !s.is_empty());
        let hl = chan_body_highlighter();
        let out = self.comment_contents.0.apply_direct_action(
            root_no,
            sub_opt,
            fallback.as_deref(),
            action,
            hl.as_ref(),
        );
        Self::map_body_outcome(out)
    }

    /// Hit-tests a secondary-click point inside a comment buffer via [`HydratedBodyPool::apply_event`].
    pub fn apply_comment_right_click(
        &mut self,
        session: &mut TabSession,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        point: iced::Point,
    ) -> Option<QuoteTarget> {
        match self.apply_comment_body_event(
            session,
            tab_kind,
            path,
            post_no,
            SelectableBodyEvent::SecondaryPressed(point),
        ) {
            CommentInteractionOutcome::QuoteSecondaryClicked(target)
            | CommentInteractionOutcome::QuoteClicked(target) => Some(target),
            _ => None,
        }
    }

    /// Synchronizes the Quick Reply `draft_comment_content` (`text_editor::Content`) with `session.draft().comment`
    /// and positions the cursor at `session.draft().resolved_comment_byte_range()` when updated externally (e.g. quoting a post).
    pub fn sync_draft_comment_editor(&mut self, session: &TabSession) {
        let needs_sync = match &self.draft_comment_content {
            Some(content) => content.text() != session.draft().comment,
            None => true,
        };
        if needs_sync {
            let comment = &session.draft().comment;
            let mut content = iced::widget::text_editor::Content::with_text(comment);
            let (start_b, end_b) = session.draft().resolved_comment_byte_range();
            let position = byte_offset_to_iced_position(comment, end_b);
            let selection =
                (start_b != end_b).then(|| byte_offset_to_iced_position(comment, start_b));
            content.move_to(iced::widget::text_editor::Cursor {
                position,
                selection,
            });
            self.draft_comment_content = Some(content);
            self.draft_comment_generation = ContentGeneration::next();
        }
    }

    /// Applies an editable `text_editor::Action` to the Quick Reply comment buffer and keeps `session.draft()`
    /// synchronized without regenerating the active `text_editor::Content`.
    pub fn apply_draft_comment_action(
        &mut self,
        session: &mut TabSession,
        action: iced::widget::text_editor::Action,
    ) {
        self.sync_draft_comment_editor(session);
        let is_edit = action.is_edit();
        if let Some(ref mut content) = self.draft_comment_content {
            scry_iced::perform_text_editor_action(content, action);
            let new_text = is_edit.then(|| content.text());
            let effective_text = new_text
                .as_deref()
                .unwrap_or(session.draft().comment.as_str());
            let (start_b, end_b) = iced_cursor_to_byte_range(effective_text, content.cursor());
            session.sync_draft_from_editor(new_text, start_b, end_b);
            self.synced_revisions.draft_epoch = session.revisions().draft_epoch;
        }
    }
}

fn iced_position_to_byte_offset(text: &str, pos: iced::widget::text::Position) -> usize {
    let mut byte_offset = 0usize;
    for (line_i, line_str) in text.split('\n').enumerate() {
        if line_i == pos.line {
            let col = pos.index.min(line_str.len());
            let mut b = (byte_offset + col).min(text.len());
            while b > byte_offset && !text.is_char_boundary(b) {
                b -= 1;
            }
            return b;
        }
        byte_offset = (byte_offset + line_str.len() + 1).min(text.len());
    }
    text.len()
}

fn iced_cursor_to_byte_range(
    text: &str,
    cursor: iced::widget::text_editor::Cursor,
) -> (usize, usize) {
    let head = iced_position_to_byte_offset(text, cursor.position);
    let anchor = cursor
        .selection
        .map_or(head, |sel| iced_position_to_byte_offset(text, sel));
    (anchor.min(head), anchor.max(head))
}

fn byte_offset_to_iced_position(text: &str, target_byte: usize) -> iced::widget::text::Position {
    let clamped = crate::model::draft::PostDraft::clamp_comment_byte(text, target_byte);
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count();
    let index = match prefix.rfind('\n') {
        Some(nl_pos) => clamped - (nl_pos + 1),
        None => clamped,
    };
    iced::widget::text::Position { line, index }
}

const MAX_HYDRATED_ICED_TABS: usize = 24;

/// `TabId`-keyed Iced presentation cache store owning per-tab [`ChanTabViewCache`] instances via
/// [`scry_core::TabViewCache`] and [`QuickReplyComposerCache`], stashed/pruned on tab close and
/// purged on `PrivateTab` close / `AllPrivateClosed`.
#[derive(Default)]
pub struct ChanViewCaches {
    tabs: scry_core::TabViewCache<ChanTabViewCache>,
    active_lru: std::collections::VecDeque<TabId>,
    pub default_tab: ChanTabViewCache,
    pub quick_reply_cache: QuickReplyComposerCache,
}

impl ChanViewCaches {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains_tab(&self, tab_id: TabId) -> bool {
        self.tabs.has_live(tab_id)
    }

    pub fn tabs_is_empty(&self) -> bool {
        self.tabs.live_len() == 0
    }

    pub fn is_tab_tracked_private(&self, tab_id: TabId) -> bool {
        self.tabs.is_private(tab_id)
    }

    pub fn get(&self, tab_id: TabId) -> Option<&ChanTabViewCache> {
        self.tabs.get(tab_id)
    }

    pub fn get_or_default(&self, tab_id: TabId) -> &ChanTabViewCache {
        self.tabs.get(tab_id).unwrap_or(&self.default_tab)
    }

    pub fn entry_mut(&mut self, tab_id: TabId, is_private: bool) -> &mut ChanTabViewCache {
        self.tabs.get_or_default(tab_id, is_private)
    }

    pub(crate) fn touch_lru_and_evict_excess(&mut self, active_id: TabId) {
        if self.active_lru.back() != Some(&active_id) {
            self.active_lru.retain(|&id| id != active_id);
            self.active_lru.push_back(active_id);
        }
        while self.active_lru.len() > MAX_HYDRATED_ICED_TABS {
            if let Some(evict_id) = self.active_lru.pop_front()
                && evict_id != active_id
                && let Some(cache) = self.tabs.get_mut(evict_id)
            {
                cache.evict_body_pool();
            }
        }
    }

    fn sync_captcha_if_changed(&mut self, prev_draft_epoch: u64, session: &TabSession) {
        let rev = session.revisions();
        if rev.draft_epoch != prev_draft_epoch
            && let Some(ch) = session.draft().captcha_challenge.as_ref()
            && ch.cooldown_msg.is_none()
            && let Ok(mut guard) = self.quick_reply_cache.captcha_handle_cache.lock()
        {
            let needs_decode = guard
                .as_ref()
                .is_none_or(|c| c.challenge_id != ch.challenge);
            if needs_decode {
                *guard = Some(
                    crate::gui::components::quick_reply::CachedCaptchaHandles::from_challenge(ch),
                );
            }
        }
    }

    /// Reconciles the currently active tab (hydrating its visible `comment_contents` window and
    /// enforcing [`MAX_HYDRATED_ICED_TABS`] LRU eviction) plus any already-visited warm tabs whose
    /// revisions changed, without eagerly allocating `cosmic_text` buffers for unvisited background tabs.
    pub fn reconcile_active_and_warm(
        &mut self,
        store: &PluginTabStore<TabSession>,
        active_tab: Option<TabId>,
    ) {
        if let Some(act_id) = active_tab
            && let Some(session) = store.get(act_id)
        {
            let prev_draft_epoch = self
                .tabs
                .get(act_id)
                .map_or(0, |c| c.synced_revisions.draft_epoch);
            let is_priv = store.is_tab_private(act_id);
            let cache = self.entry_mut(act_id, is_priv);
            if cache.body_pool_evicted || cache.synced_revisions == SessionRevisions::default() {
                cache.sync_with_session(session);
            } else {
                cache.reconcile(session);
            }
            self.sync_captcha_if_changed(prev_draft_epoch, session);
            self.touch_lru_and_evict_excess(act_id);
        }

        let warm_ids: Vec<TabId> = self.tabs.iter().map(|(id, _)| id).collect();
        for tid in warm_ids {
            if Some(tid) == active_tab {
                continue;
            }
            let Some(session) = store.get(tid) else {
                continue;
            };
            let Some(cache) = self.tabs.get_mut(tid) else {
                continue;
            };
            if cache.body_pool_evicted {
                // Keep draft composer synced if open on a background tab, otherwise stay evicted
                if session.draft().is_open
                    && session.revisions().draft_epoch != cache.synced_revisions.draft_epoch
                {
                    let prev_d = cache.synced_revisions.draft_epoch;
                    cache.reconcile(session);
                    self.sync_captcha_if_changed(prev_d, session);
                }
                continue;
            }
            let prev_d = cache.synced_revisions.draft_epoch;
            cache.reconcile(session);
            self.sync_captcha_if_changed(prev_d, session);
        }
    }

    pub fn reconcile_live_tabs(&mut self, store: &PluginTabStore<TabSession>) {
        if self.tabs.live_len() == 0 {
            for (tab_id, session) in store.iter_live().take(MAX_HYDRATED_ICED_TABS) {
                if session.revisions() != SessionRevisions::default()
                    || !session.nested_quotes().is_empty()
                    || session.draft().is_open
                {
                    let is_priv = store.is_tab_private(tab_id);
                    self.entry_mut(tab_id, is_priv).sync_with_session(session);
                    self.touch_lru_and_evict_excess(tab_id);
                }
            }
            return;
        }
        self.reconcile_active_and_warm(store, None);
    }

    pub fn sync_live_tabs(&mut self, store: &PluginTabStore<TabSession>) {
        self.reconcile_live_tabs(store);
    }

    fn clear_quick_reply_captcha_cache(&mut self) {
        if let Ok(mut guard) = self.quick_reply_cache.captcha_handle_cache.lock() {
            *guard = None;
        }
        self.quick_reply_cache = QuickReplyComposerCache::default();
    }

    pub fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        let was_priv = self.tabs.is_private(tab_id) || is_private;
        self.tabs.stash(tab_id, was_priv);
        self.active_lru.retain(|&id| id != tab_id);
        if was_priv {
            self.clear_quick_reply_captcha_cache();
        }
    }

    pub fn on_tab_closed(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
        self.active_lru.retain(|&id| id != tab_id);
        self.clear_quick_reply_captcha_cache();
    }

    pub fn on_tab_reset(&mut self, tab_id: TabId) {
        let was_priv = self.tabs.is_private(tab_id);
        self.tabs.reset(tab_id);
        self.active_lru.retain(|&id| id != tab_id);
        if was_priv {
            self.clear_quick_reply_captcha_cache();
        }
    }

    pub fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_ids);
        self.active_lru.retain(|id| self.tabs.has_live(*id));
    }

    pub fn on_all_private_closed(&mut self) {
        let purged = self.tabs.purge_all_private();
        for (id, _) in purged {
            self.active_lru.retain(|&lid| lid != id);
        }
        self.clear_quick_reply_captcha_cache();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::api::Thread;
    use crate::model::api::post::Post;
    use crate::model::tab::ChanTabKindExt;

    fn sample_thread() -> Thread {
        Thread {
            posts: vec![
                Post {
                    no: 100,
                    resto: 0,
                    sub: Some("OP Subject".to_string()),
                    com: Some("OP Comment".to_string()),
                    tim: Some(1001),
                    ext: Some(".jpg".to_string()),
                    tn_w: Some(150),
                    tn_h: Some(150),
                    w: Some(800),
                    h: Some(800),
                    ..Default::default()
                },
                Post {
                    no: 101,
                    resto: 100,
                    com: Some(">>100 Text-only reply".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 102,
                    resto: 100,
                    com: Some(">>101 Image reply".to_string()),
                    tim: Some(1002),
                    ext: Some(".png".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn test_gui_tab_session_comment_hydration_and_unnest_pruning() {
        let mut session = TabSession::default();
        let mut cache = ChanTabViewCache::new();
        let kind = TabKind::thread("g", 100, "", "4chan");
        session.apply_loaded_thread(sample_thread(), true, 0);
        cache.sync_after_mutation(&session);

        assert_eq!(
            cache
                .comment_contents
                .get(&[100])
                .map(|c| c.text())
                .as_deref()
                .map(str::trim_end),
            Some("OP Comment")
        );

        cache.comment_contents.clear();
        let tr = session.navigate_next(&kind, &[]);
        if let Some(ref op) = tr.scroll {
            cache.hydrate_scroll_op(&session, &kind, op);
        }
        assert_eq!(session.focused_idx(), 1);
        assert!(cache.comment_contents.contains_key(&[101]));

        session.focus_item(0);
        cache.comment_contents.clear();
        assert!(session.toggle_root_post_nesting(&kind));
        cache.reconcile(&session);
        assert!(cache.comment_contents.contains_key(&[100, 101]));
        assert!(session.toggle_quote_at_path(vec![100, 101], 102));
        cache.reconcile(&session);
        assert!(cache.comment_contents.contains_key(&[100, 101, 102]));

        assert!(!session.toggle_quote_at_path(vec![100], 101));
        cache.reconcile(&session);
        assert!(!cache.comment_contents.contains_key(&[100, 101]));
        assert!(!cache.comment_contents.contains_key(&[100, 101, 102]));
    }

    #[test]
    fn test_estimate_stream_post_height_invalidates_on_dirty_post_reconcile_o1() {
        let mut session = TabSession::with_thread(sample_thread());
        let mut cache = ChanTabViewCache::new();
        session.set_viewport_size(960.0, 800.0);
        let kind = TabKind::thread("g", 100, "", "4chan");
        cache.reconcile(&session);

        let gen_101_before = cache
            .comment_generation(&[101])
            .expect("101 hydrated in window");
        let key_before = ChanTabViewCache::layout_geometry_key(&session, 960.0, 800.0, false, 1.0);
        {
            let mut guard = cache.measured_layout_cache.write().unwrap();
            guard.geometry_key = key_before;
            guard.card_heights.insert(100, 180.0);
            guard.card_heights.insert(101, 92.0);
            guard.card_heights.insert(9999, 42.0);
        }

        let index = session.stream_index();
        let cached_h = {
            let stream = session.post_stream(&kind).unwrap();
            let item = stream.get(0).unwrap();
            cache.estimate_stream_post_height(&session, &item, false, &index, 1.0)
        };
        assert_eq!(cached_h, 180.0);

        // Single-post media expand evicts ONLY #100 while preserving #101 & offscreen #9999 cached heights + comment generation!
        session.set_media_expanded_at_path(&[100], true);
        cache.reconcile(&session);
        {
            let guard = cache.measured_layout_cache.read().unwrap();
            assert_eq!(guard.card_heights.get(&101), Some(&92.0));
            assert_eq!(guard.card_heights.get(&9999), Some(&42.0));
            assert!(!guard.card_heights.contains_key(&100));
        }
        assert_eq!(cache.comment_generation(&[101]), Some(gen_101_before));

        let invalidated_h = {
            let stream = session.post_stream(&kind).unwrap();
            let item = stream.get(0).unwrap();
            cache.estimate_stream_post_height(&session, &item, false, &index, 1.0)
        };
        assert!(
            invalidated_h > 400.0,
            "Expanding 800x800 image must invalidate stale 180px cached height via dirty_posts_since, got {}",
            invalidated_h
        );

        // Overflowing the bounded dirty-post ring (>64 entries) degrades cleanly to DirtyPosts::All,
        // wiping offscreen #9999 and replacing stale #101 height!
        for i in 0..70u64 {
            session.set_body_expanded(2000 + i, true);
        }
        cache.reconcile(&session);
        {
            let guard = cache.measured_layout_cache.read().unwrap();
            assert!(!guard.card_heights.contains_key(&9999));
            assert_ne!(guard.card_heights.get(&101), Some(&92.0));
        }
    }

    #[test]
    fn test_clamp_focus_to_viewport_symmetrical_edge_clamping() {
        let mut posts = Vec::new();
        for i in 0..20u64 {
            let no = 1000 + i;
            posts.push(Post {
                no,
                resto: if i == 0 { 0 } else { 1000 },
                com: Some("Line 1\nLine 2\nLine 3\nLine 4".to_string()),
                tim: Some(1700000000 + i),
                ext: Some(".jpg".to_string()),
                tn_w: Some(150),
                tn_h: Some(150),
                w: Some(800),
                h: Some(800),
                ..Default::default()
            });
        }
        let kind = TabKind::thread("g", 1000, "Viewport Clamp", "4chan");
        let mut session = TabSession::with_thread(Thread::new(posts));
        session.set_viewport_size(900.0, 600.0);
        session.focus_item(0);
        session.set_focused_nested_path(Some(vec![1000, 1001]));
        let mut cache = ChanTabViewCache::new();

        session.set_scroll_y(60.0);
        assert!(!cache.clamp_focus_to_viewport(&mut session, &kind, &[], 1.0));
        assert_eq!(session.focused_idx(), 0);

        session.set_scroll_y(540.0);
        assert!(cache.clamp_focus_to_viewport(&mut session, &kind, &[], 1.0));
        assert!((2..=4).contains(&session.focused_idx()));
        assert!(session.focused_nested_path().is_none());

        session.set_scroll_y(2200.0);
        cache.clamp_focus_to_viewport(&mut session, &kind, &[], 1.0);
        assert!(session.focused_idx() >= 7);

        session.set_scroll_y(0.0);
        assert!(cache.clamp_focus_to_viewport(&mut session, &kind, &[], 1.0));
        assert!((1..=3).contains(&session.focused_idx()));
    }
}
