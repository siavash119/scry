use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, RwLock};

use bough_core::StreamItemKey;
use bough_iced::{
    BodyInteractionOutcome, ContentGeneration, HydratedBodyEntry, HydratedBodyPool,
    MeasuredLayoutCache, SelectableBodyEvent,
};

use crate::gui::components::post_card::{
    compute_stream_post_card_geometry, estimate_post_card_height,
    layout_geometry_key_with_card_width, stream_item_cache_key,
};
use crate::gui::components::rich_comment::chan_body_highlighter;
use crate::model::api::index::IndexPage;
use crate::model::api::post::QuoteTarget;
use crate::model::api::{PostSubmissionOutcome, Thread};
use crate::model::db::ArchivedThreadRecord;
use crate::model::filter::FilterRule;
pub use crate::model::session::{
    ArchiveSession, BoardSession, CatalogSession, CatalogSort, CommentContent,
    ContainerMergedSession, ExternalAction, JumpList, JumpPosition, MediaToggleOutcome,
    MergedPostItem, NavTarget, NestedReplyPath, PendingFrameRequest, PostStream, RouteSession,
    ScreenshotPlan, ScreenshotScope, SelectionAction, StreamIndexData, StreamPostRef,
    ThreadSession, ThreadViewMode, is_catalog_thread_visible, is_post_visible, is_thread_visible,
    matches_filter,
};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::TabKind;

impl CommentContent for iced::widget::text_editor::Content {
    fn from_plain_text(text: &str) -> Self {
        Self::with_text(text)
    }
}

/// Outcome of a read-only `SelectableBodyEvent` or `text_editor::Action` on a post comment buffer.
#[derive(Debug, Clone, PartialEq)]
pub enum CommentInteractionOutcome {
    None,
    ScrollDelta(f32),
    QuoteClicked(QuoteTarget),
    QuoteSecondaryClicked(QuoteTarget),
}

/// Path-addressed adapter over Bough's window-hydrated [`HydratedBodyPool`] mapping root post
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
        let (root, sub) = Self::split_path(path)?;
        self.0.get(root, sub.as_ref())
    }

    pub fn get(&self, path: &[u64]) -> Option<&iced::widget::text_editor::Content> {
        self.entry(path).map(|e| &e.content)
    }

    pub fn ensure(&mut self, path: &[u64], text: &str) {
        if let Some((root, sub)) = Self::split_path(path) {
            self.0.ensure_entry(root, sub, text);
        }
    }

    pub fn retain_paths(&mut self, mut keep: impl FnMut(&[u64]) -> bool) {
        self.0.retain(|root, sub| match sub {
            Some(path) => keep(path.as_slice()),
            None => keep(&[root]),
        });
    }
}

/// GUI-layer per-tab viewing state wrapping the toolkit-free [`crate::model::session::TabSession`]
/// with Bough's window-hydrated [`HydratedBodyPool`], Quick Reply editor state, and shared
/// [`MeasuredLayoutCache`].
#[derive(Debug, Clone, Default)]
pub struct TabSession {
    pub inner: crate::model::session::TabSession,
    pub comment_contents: ChanBodyPool,
    pub draft_comment_content: Option<iced::widget::text_editor::Content>,
    pub draft_comment_generation: ContentGeneration,
    pub measured_layout_cache: Arc<RwLock<MeasuredLayoutCache>>,
}

impl Deref for TabSession {
    type Target = crate::model::session::TabSession;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for TabSession {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl TabSession {
    /// Wraps an existing toolkit-free [`crate::model::session::TabSession`] with fresh Iced UI buffers.
    pub fn from_model(inner: crate::model::session::TabSession) -> Self {
        Self {
            inner,
            comment_contents: ChanBodyPool::new(),
            draft_comment_content: None,
            draft_comment_generation: ContentGeneration::next(),
            measured_layout_cache: Arc::new(RwLock::new(MeasuredLayoutCache::default())),
        }
    }

    /// Returns the monotonic generation tag associated with `path`'s hydrated body entry, if tracked.
    pub fn comment_generation(&self, path: &[u64]) -> Option<u64> {
        self.comment_contents.entry(path).map(|e| e.generation.get())
    }

    /// Synchronizes [`Self::comment_contents`] with the active [`bough_core::VirtualStreamPlan`]
    /// hydration window (plus any active inline nested reply paths), returning `true` if any new
    /// comment buffer was newly hydrated.
    pub fn sync_body_pool(&mut self) -> bool {
        if self.inner.post_stream_with_board("").is_some() {
            return self.sync_post_stream_body_pool();
        }
        if self.inner.archive_threads().is_some() {
            return self.sync_archive_body_pool();
        }
        if let Some(index) = self.inner.board_data() {
            let mut to_ensure = Vec::new();
            for thread in &index.threads {
                if let Some(op) = thread.op()
                    && let Some(clean) = op.clean_com()
                    && !clean.is_empty()
                {
                    to_ensure.push((op.no, self.inner.annotate_clean_com(clean)));
                }
                for reply in thread.replies() {
                    if let Some(clean) = reply.clean_com()
                        && !clean.is_empty()
                    {
                        to_ensure.push((reply.no, self.inner.annotate_clean_com(clean)));
                    }
                }
            }
            let mut inserted = false;
            for (no, text) in to_ensure {
                if !self.comment_contents.contains_key(&[no]) {
                    inserted = true;
                }
                self.comment_contents.ensure(&[no], &text);
            }
            return inserted;
        }
        if let Some(catalog) = self.inner.catalog_data() {
            let total = catalog.len();
            let (s, e) = if total <= 80 {
                (0, total)
            } else {
                (
                    self.inner.focused_idx.saturating_sub(16),
                    (self.inner.focused_idx + 32).min(total),
                )
            };
            let items: Vec<(u64, String)> = catalog[s..e]
                .iter()
                .filter_map(|t| {
                    let clean = crate::model::api::clean_html_comment(t.com.as_deref()?);
                    (!clean.is_empty()).then_some((t.no, clean))
                })
                .collect();
            let mut inserted = false;
            for (no, text) in items {
                if !self.comment_contents.contains_key(&[no]) {
                    inserted = true;
                }
                self.comment_contents.ensure(&[no], &text);
            }
            return inserted;
        }
        false
    }

    fn sync_post_stream_body_pool(&mut self) -> bool {
        let is_container = !self.inner.merged_posts().is_empty() && self.inner.thread_data().is_none();
        let vis = self.inner.stream_visibility("", &[]);
        let idx_cache = self.inner.stream_index();

        let focused_vis_idx = vis
            .visible_indices
            .binary_search(&self.inner.focused_idx)
            .ok()
            .or_else(|| {
                (!vis.visible_indices.is_empty()).then(|| {
                    vis.visible_indices
                        .partition_point(|&i| i < self.inner.focused_idx)
                        .min(vis.visible_indices.len() - 1)
                })
            });

        let (total_vis, plan, hydrated_items, nested_entries, focused_root_entry) = {
            let Some(stream) = self.inner.post_stream_with_board("") else {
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
                        self.estimate_stream_post_height(&item, is_container, &idx_cache, 1.0)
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

            let plan = self.inner.stream.plan(&heights, focused_vis_idx);

            let mut hydrated: HashMap<usize, (u64, String)> =
                HashMap::with_capacity(plan.mounted_count());
            for vis_i in plan.hydration_indices() {
                if let Some(&orig_idx) = vis.visible_indices.get(vis_i)
                    && let Some(item) = stream.get(orig_idx)
                {
                    let text = idx_cache
                        .clean_comments
                        .get(&item.post.no)
                        .cloned()
                        .or_else(|| item.post.clean_com())
                        .map(|c| self.inner.annotate_clean_com(c))
                        .unwrap_or_default();
                    hydrated.insert(vis_i, (item.post.no, text));
                }
            }

            let mut nested = Vec::with_capacity(self.inner.nested_quotes.len());
            for (parent_path, quoted_no) in &self.inner.nested_quotes {
                let mut child_path = parent_path.clone();
                child_path.push(*quoted_no);
                if let Some(clean) = idx_cache
                    .clean_comments
                    .get(quoted_no)
                    .cloned()
                    .or_else(|| stream.find_by_no(*quoted_no).and_then(|i| i.post.clean_com()))
                {
                    let annotated = self.inner.annotate_clean_com(clean);
                    if !annotated.is_empty() {
                        nested.push((child_path, annotated));
                    }
                }
            }

            let focused_extra = stream.get(self.inner.focused_idx).and_then(|item| {
                let text = idx_cache
                    .clean_comments
                    .get(&item.post.no)
                    .cloned()
                    .or_else(|| item.post.clean_com())
                    .map(|c| self.inner.annotate_clean_com(c))?;
                (!text.is_empty()).then_some((item.post.no, text))
            });

            (vis_len, plan, hydrated, nested, focused_extra)
        };

        let mut inserted_new = false;
        let mut extra_retained: Vec<StreamItemKey<NestedReplyPath>> =
            Vec::with_capacity(nested_entries.len() + 1);

        for (child_path, text) in nested_entries {
            if let Some(&root_no) = child_path.first() {
                if !self.comment_contents.contains_key(&child_path) {
                    inserted_new = true;
                }
                self.comment_contents.ensure(&child_path, &text);
                extra_retained.push(StreamItemKey::sub(root_no, child_path));
            }
        }

        if let Some((f_no, f_text)) = focused_root_entry {
            if !self.comment_contents.contains_key(&[f_no]) {
                inserted_new = true;
            }
            self.comment_contents.ensure(&[f_no], &f_text);
            extra_retained.push(StreamItemKey::root(f_no));
        }

        for vis_i in plan.hydration_indices() {
            if let Some((post_no, text)) = hydrated_items.get(&vis_i)
                && !text.is_empty()
                && !self.comment_contents.contains_key(&[*post_no])
            {
                inserted_new = true;
            }
        }

        self.comment_contents
            .0
            .sync_with_plan(total_vis, &plan, &extra_retained, |vis_i| {
                let (post_no, text) = hydrated_items.get(&vis_i)?;
                Some((*post_no, Cow::Borrowed(text.as_str())))
            });

        inserted_new
    }

    fn sync_archive_body_pool(&mut self) -> bool {
        let vis_records: Vec<(u64, u64, String)> = {
            let Some(records) = self.inner.archive_threads() else {
                return false;
            };
            records
                .iter()
                .filter(|r| self.inner.is_archive_record_visible_in_view(r))
                .map(|r| {
                    let cache_k =
                        crate::gui::components::archive_view::archive_card_cache_key(&r.board, r.thread_no);
                    let clean = r
                        .comment
                        .as_deref()
                        .map(crate::model::api::clean_html_comment)
                        .unwrap_or_default();
                    (r.thread_no, cache_k, clean)
                })
                .collect()
        };

        if vis_records.is_empty() {
            self.comment_contents.clear();
            return false;
        }

        let est_heights: Vec<f32> = {
            let guard = self.measured_layout_cache.read().ok();
            vis_records
                .iter()
                .map(|&(_, cache_k, _)| {
                    guard
                        .as_ref()
                        .and_then(|g| {
                            g.card_heights
                                .get(&cache_k)
                                .or_else(|| g.estimated_heights.get(&cache_k))
                                .copied()
                        })
                        .unwrap_or(180.0)
                })
                .collect()
        };

        let total_vis = vis_records.len();
        let focused_vis = Some(self.inner.stream.focused_idx.min(total_vis - 1));
        let plan = self.inner.stream.plan(&est_heights, focused_vis);

        let mut inserted_new = false;
        for vis_i in plan.hydration_indices() {
            if let Some((t_no, _, text)) = vis_records.get(vis_i)
                && !text.is_empty()
                && !self.comment_contents.contains_key(&[*t_no])
            {
                inserted_new = true;
            }
        }

        self.comment_contents
            .0
            .sync_with_plan(total_vis, &plan, &[], |vis_i| {
                let (t_no, _, text) = vis_records.get(vis_i)?;
                Some((*t_no, Cow::Borrowed(text.as_str())))
            });

        inserted_new
    }

    /// Computes the `u64` geometry cache key with `Expand` width mode.
    pub fn layout_geometry_key(
        &self,
        viewport_width: f32,
        viewport_height: f32,
        is_container: bool,
        font_scale: f32,
    ) -> u64 {
        self.layout_geometry_key_with_card_width(
            viewport_width,
            viewport_height,
            is_container,
            font_scale,
            PostCardWidthMode::Expand,
            0.0,
        )
    }

    /// Computes the `u64` geometry cache key including `PostCardWidthMode` and `max_card_width`.
    pub fn layout_geometry_key_with_card_width(
        &self,
        viewport_width: f32,
        viewport_height: f32,
        is_container: bool,
        font_scale: f32,
        width_mode: PostCardWidthMode,
        max_card_width: f32,
    ) -> u64 {
        layout_geometry_key_with_card_width(
            &self.inner,
            viewport_width,
            viewport_height,
            is_container,
            font_scale,
            width_mode,
            max_card_width,
        )
    }

    /// Estimates (or reads from `measured_layout_cache`) the outer height of `item` in `Expand` mode.
    pub fn estimate_stream_post_height(
        &self,
        item: &StreamPostRef<'_>,
        is_container: bool,
        stream_index: &StreamIndexData,
        font_scale: f32,
    ) -> f32 {
        self.estimate_stream_post_height_with_card_width(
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
    pub fn estimate_stream_post_height_with_card_width(
        &self,
        item: &StreamPostRef<'_>,
        is_container: bool,
        stream_index: &StreamIndexData,
        font_scale: f32,
        width_mode: PostCardWidthMode,
        max_card_width: f32,
    ) -> f32 {
        estimate_post_card_height(
            &self.inner,
            &self.measured_layout_cache,
            item,
            stream_index,
            crate::gui::components::post_card::StreamPostGeometryParams {
                is_container,
                font_scale,
                viewport_width: self.inner.viewport_width,
                viewport_height: self.inner.viewport_height,
                width_mode,
                max_card_width,
            },
        )
    }

    /// Clamps `focused_idx` into the visible scroll viewport using `Expand` card width mode.
    pub fn clamp_focus_to_viewport(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        font_scale: f32,
    ) -> bool {
        self.clamp_focus_to_viewport_with_card_width(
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
        tab_kind: &TabKind,
        filters: &[FilterRule],
        font_scale: f32,
        width_mode: PostCardWidthMode,
        max_card_width: f32,
    ) -> bool {
        let is_container = matches!(tab_kind, TabKind::Container);
        let vw = if self.inner.viewport_width > 120.0 {
            self.inner.viewport_width
        } else {
            900.0
        };
        let vh = if self.inner.viewport_height > 120.0 {
            self.inner.viewport_height
        } else {
            700.0
        };
        let expected_key = layout_geometry_key_with_card_width(
            &self.inner,
            vw,
            vh,
            is_container,
            font_scale,
            width_mode,
            max_card_width,
        );
        let cache = Arc::clone(&self.measured_layout_cache);
        let new_est: std::cell::RefCell<Vec<(u64, f32)>> = std::cell::RefCell::new(Vec::new());
        let changed = self.inner.clamp_focus_to_viewport_with_estimator(
            tab_kind,
            filters,
            |model_session, item, item_is_container, stream_index| {
                let cache_key =
                    stream_item_cache_key(item_is_container, item.board_code, item.post.no);
                if let Ok(guard) = cache.read()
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
                    },
                    false,
                    false,
                );
                new_est.borrow_mut().push((cache_key, h));
                h
            },
        );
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
            let _ = self.sync_body_pool();
        }
        changed
    }

    /// Rebuilds the window-hydrated `comment_contents` pool from scratch (clearing stale buffers).
    pub fn rebuild_comment_contents(&mut self) {
        self.comment_contents.clear();
        let _ = self.sync_body_pool();
    }

    /// Hydrates a single nested reply comment buffer if missing.
    pub fn ensure_comment_for_nested_path(&mut self, path: &[u64], post_no: u64) {
        if self.comment_contents.contains_key(path) {
            return;
        }
        let text = self.inner.clean_comment_for_post(None, post_no);
        if !text.is_empty() {
            self.comment_contents.ensure(path, &text);
        }
    }

    /// Ensures the active window of comment buffers is hydrated without clearing existing buffers.
    pub fn ensure_comment_contents(&mut self) {
        let _ = self.sync_body_pool();
    }

    /// Hydrates `comment_contents` for the active window around `center_idx`.
    pub fn ensure_comment_content_at(&mut self, center_idx: usize) {
        let _ = self.sync_body_pool();
        if let Some(post_no) = self
            .inner
            .post_stream_with_board("")
            .and_then(|s| s.get(center_idx).map(|r| r.post.no))
        {
            self.ensure_comment_content_for_post_no(post_no);
        }
    }

    /// Synchronizes `comment_contents` with the active scroll window and returns `true` if any new buffer was hydrated.
    pub fn ensure_comment_contents_for_scroll(&mut self) -> bool {
        self.sync_body_pool()
    }

    /// Ensures the root comment buffer for `post_no` is populated and matches current cleaned/annotated text,
    /// preserving any existing up-to-date buffer (and minting a fresh `ContentGeneration` if changed).
    pub fn ensure_comment_content_for_post_no(&mut self, post_no: u64) {
        let text = self.inner.clean_comment_for_post(None, post_no);
        if !text.is_empty() {
            self.comment_contents.ensure(&[post_no], &text);
        }
    }

    /// Ensures comment buffers are populated for every root post in `post_nos` plus any expanded nested replies
    /// (used for unvirtualized offscreen `PostScreenshot` rendering and incremental thread appends).
    pub fn ensure_comment_contents_for_posts(&mut self, post_nos: &[u64]) {
        for &no in post_nos {
            if !self.comment_contents.contains_key(&[no]) {
                let text = self.inner.clean_comment_for_post(None, no);
                if !text.is_empty() {
                    self.comment_contents.ensure(&[no], &text);
                }
            }
        }
        let nested: Vec<(Vec<u64>, u64)> = self
            .inner
            .nested_quotes
            .iter()
            .filter(|(p, _)| p.first().is_some_and(|root| post_nos.contains(root)))
            .map(|(p, tgt)| {
                let mut cp = p.clone();
                cp.push(*tgt);
                (cp, *tgt)
            })
            .collect();
        for (path, tgt) in nested {
            self.ensure_comment_for_nested_path(&path, tgt);
        }
    }

    /// Hydrates comment buffers around `target` so offscreen/virtualized destinations render immediately.
    pub fn hydrate_nav_target(&mut self, _tab_kind: &TabKind, target: &NavTarget) {
        match target {
            NavTarget::None => {}
            NavTarget::SnapStart | NavTarget::SnapEnd => {
                let _ = self.sync_body_pool();
            }
            NavTarget::FocusCard {
                item_no,
                nested_path,
                ..
            }
            | NavTarget::AlignCard {
                item_no,
                nested_path,
                ..
            }
            | NavTarget::AlignPostBody {
                item_no,
                nested_path,
                ..
            } => {
                let _ = self.sync_body_pool();
                self.ensure_comment_content_for_post_no(*item_no);
                if let Some(path) = nested_path
                    && let Some(&target_no) = path.last()
                {
                    self.ensure_comment_for_nested_path(path, target_no);
                }
            }
        }
    }

    // --- Shadowed mutators keeping UI comment/draft buffers synchronized ---

    pub fn set_thread_data(&mut self, thread: Option<Thread>) {
        self.inner.set_thread_data(thread);
        self.rebuild_comment_contents();
    }

    pub fn set_board_data(&mut self, page: Option<IndexPage>) {
        self.inner.set_board_data(page);
        self.rebuild_comment_contents();
    }

    pub fn set_archive_threads(&mut self, threads: Option<Vec<ArchivedThreadRecord>>) {
        self.inner.set_archive_threads(threads);
        self.rebuild_comment_contents();
    }

    pub fn set_merged_posts(&mut self, posts: Vec<MergedPostItem>) {
        self.inner.set_merged_posts(posts);
        self.rebuild_comment_contents();
    }

    pub fn apply_submission_outcome(
        &mut self,
        result: Result<&PostSubmissionOutcome, String>,
        password: &str,
        is_pinned: bool,
    ) {
        let posted_no = result.as_ref().ok().map(|o| o.post_no);
        self.inner
            .apply_submission_outcome(result, password, is_pinned);
        if let Some(no) = posted_no {
            self.draft_comment_content = None;
            if no > 0 {
                self.rebuild_comment_contents();
                self.ensure_comment_content_for_post_no(no);
            }
        }
    }

    pub fn apply_you_post_toggle(&mut self, post_no: u64, is_you: bool, password: &str) {
        self.inner.apply_you_post_toggle(post_no, is_you, password);
        self.rebuild_comment_contents();
        self.ensure_comment_content_for_post_no(post_no);
    }

    pub fn focus_comment_path(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: &NestedReplyPath,
        post_no: u64,
    ) {
        self.inner.focus_comment_path(tab_kind, path, post_no);
        self.ensure_comment_for_nested_path(path, post_no);
    }

    pub fn toggle_comment_expansion(&mut self, post_no: u64) -> bool {
        let expanded = self.inner.toggle_comment_expansion(post_no);
        self.ensure_comment_content_for_post_no(post_no);
        expanded
    }

    pub fn toggle_focused_op_comment_expansion(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<u64> {
        let toggled = self
            .inner
            .toggle_focused_op_comment_expansion(tab_kind, filters);
        if let Some(no) = toggled {
            self.ensure_comment_content_for_post_no(no);
        }
        toggled
    }

    pub fn toggle_all_op_comment_expansion(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> bool {
        let expanded = self
            .inner
            .toggle_all_op_comment_expansion(tab_kind, filters);
        self.rebuild_comment_contents();
        expanded
    }

    pub fn toggle_quote_at_path(&mut self, parent_path: NestedReplyPath, target_no: u64) -> bool {
        let expanded = self
            .inner
            .toggle_quote_at_path(parent_path.clone(), target_no);
        let mut child_prefix = parent_path;
        child_prefix.push(target_no);
        if expanded {
            self.ensure_comment_for_nested_path(&child_prefix, target_no);
        } else {
            self.comment_contents
                .retain_paths(|path| !path.starts_with(&child_prefix));
        }
        expanded
    }

    pub fn toggle_root_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let root_no = self
            .inner
            .post_stream(tab_kind)
            .and_then(|s| s.get(self.inner.focused_idx).map(|r| r.post.no));
        let expanded = self.inner.toggle_root_post_nesting(tab_kind);
        if let Some(root) = root_no {
            if expanded {
                let to_hydrate: Vec<(Vec<u64>, u64)> = self
                    .inner
                    .nested_quotes
                    .iter()
                    .filter(|(p, _)| p.as_slice() == [root])
                    .map(|(p, tgt)| {
                        let mut cp = p.clone();
                        cp.push(*tgt);
                        (cp, *tgt)
                    })
                    .collect();
                for (cp, tgt) in to_hydrate {
                    self.ensure_comment_for_nested_path(&cp, tgt);
                }
            } else {
                self.comment_contents
                    .retain_paths(|path| !(path.len() > 1 && path[0] == root));
            }
        }
        expanded
    }

    pub fn toggle_sub_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let focused_parent = self.inner.stream.sub_focus.clone();
        let expanded = self.inner.toggle_sub_post_nesting(tab_kind);
        if let Some(parent_path) = focused_parent {
            if expanded {
                let to_hydrate: Vec<(Vec<u64>, u64)> = self
                    .inner
                    .nested_quotes
                    .iter()
                    .filter(|(p, _)| p == &parent_path)
                    .map(|(p, tgt)| {
                        let mut cp = p.clone();
                        cp.push(*tgt);
                        (cp, *tgt)
                    })
                    .collect();
                for (cp, tgt) in to_hydrate {
                    self.ensure_comment_for_nested_path(&cp, tgt);
                }
            } else {
                self.comment_contents.retain_paths(|path| {
                    !(path.len() > parent_path.len() && path.starts_with(&parent_path))
                });
            }
        }
        expanded
    }

    pub fn jump_to_local_post(&mut self, target_no: u64) -> Option<usize> {
        let res = self.inner.jump_to_local_post(target_no);
        if let Some(idx) = res {
            self.ensure_comment_content_at(idx);
        }
        res
    }

    pub fn navigate_next(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        let nav = self.inner.navigate_next(tab_kind, filters);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn navigate_prev(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        let nav = self.inner.navigate_prev(tab_kind, filters);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn navigate_top(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        let nav = self.inner.navigate_top(tab_kind, filters);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn navigate_bottom(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        let nav = self.inner.navigate_bottom(tab_kind, filters);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn navigate_nested(&mut self, tab_kind: &TabKind, forward: bool) -> NavTarget {
        let nav = self.inner.navigate_nested(tab_kind, forward);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn step_search_match(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> NavTarget {
        let nav = self.inner.step_search_match(tab_kind, filters, forward);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn jump_to_you_reply(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> NavTarget {
        let nav = self.inner.jump_to_you_reply(tab_kind, filters, forward);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn jump_to_new_posts(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        let nav = self.inner.jump_to_new_posts(tab_kind, filters);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn jump_backward_in_tab(&mut self, tab_kind: &TabKind) -> NavTarget {
        let nav = self.inner.jump_backward_in_tab(tab_kind);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn jump_forward_in_tab(&mut self, tab_kind: &TabKind) -> NavTarget {
        let nav = self.inner.jump_forward_in_tab(tab_kind);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn apply_jump_position(&mut self, tab_kind: &TabKind, pos: JumpPosition) -> NavTarget {
        let nav = self.inner.apply_jump_position(tab_kind, pos);
        self.hydrate_nav_target(tab_kind, &nav);
        nav
    }

    pub fn apply_loaded_thread(
        &mut self,
        remote_thread: Thread,
        is_active_tab: bool,
        node_unread: usize,
    ) -> (bool, usize, Option<u64>, bool) {
        let prev_len = self.inner.thread_data().map_or(0, |t| t.posts.len());
        let res = self
            .inner
            .apply_loaded_thread(remote_thread, is_active_tab, node_unread);
        if res.3 || prev_len == 0 {
            self.rebuild_comment_contents();
        } else {
            let _ = self.sync_body_pool();
        }
        res
    }

    // --- Bough SelectableBody / HydratedBodyPool interaction helpers ---

    fn map_body_outcome(outcome: BodyInteractionOutcome<QuoteTarget>) -> CommentInteractionOutcome {
        let into_target = |tok: bough_iced::BodyClickedToken<QuoteTarget>| match tok {
            bough_iced::BodyClickedToken::Url(url) => QuoteTarget::Url(url),
            bough_iced::BodyClickedToken::Custom(target) => target,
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

    /// Processes a [`SelectableBodyEvent`] from [`bough_iced::build_selectable_body`] via
    /// [`HydratedBodyPool::apply_event`], preserving drag-selections without firing quote/URL clicks
    /// and forwarding mouse-wheel scroll deltas.
    pub fn apply_comment_body_event(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        event: SelectableBodyEvent,
    ) -> CommentInteractionOutcome {
        let Some((root_no, sub_opt)) = ChanBodyPool::split_path(&path) else {
            return CommentInteractionOutcome::None;
        };
        if matches!(
            event,
            SelectableBodyEvent::EditorAction(iced::widget::text_editor::Action::Click(..))
        ) {
            self.focus_comment_path(tab_kind, &path, post_no);
        }
        let fallback = (!self.comment_contents.contains_key(&path))
            .then(|| self.inner.clean_comment_for_post(tab_kind, post_no))
            .filter(|s| !s.is_empty());
        let hl = chan_body_highlighter();
        let out = self.comment_contents.0.apply_event(
            root_no,
            sub_opt,
            fallback.as_deref(),
            event,
            hl.as_ref(),
        );
        Self::map_body_outcome(out)
    }

    /// Processes a direct programmatic `text_editor::Action` via [`HydratedBodyPool::apply_direct_action`].
    pub fn apply_comment_action(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    ) -> CommentInteractionOutcome {
        let Some((root_no, sub_opt)) = ChanBodyPool::split_path(&path) else {
            return CommentInteractionOutcome::None;
        };
        if matches!(action, iced::widget::text_editor::Action::Click(..)) {
            self.focus_comment_path(tab_kind, &path, post_no);
        }
        let fallback = (!self.comment_contents.contains_key(&path))
            .then(|| self.inner.clean_comment_for_post(tab_kind, post_no))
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
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        point: iced::Point,
    ) -> Option<QuoteTarget> {
        match self.apply_comment_body_event(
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

    /// Synchronizes the Quick Reply `draft_comment_content` (`text_editor::Content`) with `self.draft.comment`
    /// and positions the cursor at the end of the buffer when updated externally (e.g. quoting a post).
    pub fn sync_draft_comment_editor(&mut self) {
        let needs_sync = match &self.draft_comment_content {
            Some(content) => content.text() != self.inner.draft.comment,
            None => true,
        };
        if needs_sync {
            let mut content =
                iced::widget::text_editor::Content::with_text(&self.inner.draft.comment);
            content.perform(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentEnd,
            ));
            self.draft_comment_content = Some(content);
            self.draft_comment_generation = ContentGeneration::next();
        }
    }

    /// Applies an editable `text_editor::Action` to the Quick Reply comment buffer and keeps `self.draft.comment` synchronized.
    pub fn apply_draft_comment_action(&mut self, action: iced::widget::text_editor::Action) {
        self.sync_draft_comment_editor();
        let is_edit = action.is_edit();
        if let Some(ref mut content) = self.draft_comment_content {
            content.perform(action);
            if is_edit {
                self.inner.draft.comment = content.text();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        }
    }

    #[test]
    fn test_gui_tab_session_comment_hydration_and_unnest_pruning() {
        let mut session = TabSession::default();
        let kind = TabKind::thread("g", 100, "", "4chan");
        session.apply_loaded_thread(sample_thread(), true, 0);

        assert_eq!(
            session
                .comment_contents
                .get(&[100])
                .map(|c| c.text())
                .as_deref()
                .map(str::trim_end),
            Some("OP Comment")
        );

        session.comment_contents.clear();
        session.navigate_next(&kind, &[]);
        assert_eq!(session.focused_idx, 1);
        assert!(session.comment_contents.contains_key(&[101]));

        session.focused_idx = 0;
        session.comment_contents.clear();
        assert!(session.toggle_root_post_nesting(&kind));
        assert!(session.comment_contents.contains_key(&[100, 101]));
        assert!(session.toggle_quote_at_path(vec![100, 101], 102));
        assert!(session.comment_contents.contains_key(&[100, 101, 102]));

        assert!(!session.toggle_quote_at_path(vec![100], 101));
        assert!(!session.comment_contents.contains_key(&[100, 101]));
        assert!(!session.comment_contents.contains_key(&[100, 101, 102]));
    }

    #[test]
    fn test_estimate_stream_post_height_invalidates_on_state_hash_change() {
        let mut session = TabSession::from_model(crate::model::session::TabSession::with_thread(
            sample_thread(),
        ));
        session.viewport_width = 960.0;
        session.viewport_height = 800.0;
        let kind = TabKind::thread("g", 100, "", "4chan");

        let key_before = session.layout_geometry_key(960.0, 800.0, false, 1.0);
        {
            let mut guard = session.measured_layout_cache.write().unwrap();
            guard.geometry_key = key_before;
            guard.card_heights.insert(100, 180.0);
        }

        let index = session.stream_index();
        let cached_h = {
            let stream = session.post_stream(&kind).unwrap();
            let item = stream.get(0).unwrap();
            session.estimate_stream_post_height(&item, false, &index, 1.0)
        };
        assert_eq!(cached_h, 180.0);

        session.set_media_expanded_at_path(&[100], true);
        let invalidated_h = {
            let stream = session.post_stream(&kind).unwrap();
            let item = stream.get(0).unwrap();
            session.estimate_stream_post_height(&item, false, &index, 1.0)
        };
        assert!(
            invalidated_h > 400.0,
            "Expanding 800x800 image must invalidate stale 180px cached height via state_hash, got {}",
            invalidated_h
        );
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
        let mut model_session = crate::model::session::TabSession::with_thread(Thread { posts });
        model_session.viewport_width = 900.0;
        model_session.viewport_height = 600.0;
        model_session.focused_idx = 0;
        model_session.set_focused_nested_path(Some(vec![1000, 1001]));
        let mut session = TabSession::from_model(model_session);

        session.scroll_y = 60.0;
        assert!(!session.clamp_focus_to_viewport(&kind, &[], 1.0));
        assert_eq!(session.focused_idx, 0);

        session.scroll_y = 540.0;
        assert!(session.clamp_focus_to_viewport(&kind, &[], 1.0));
        assert!((2..=4).contains(&session.focused_idx));
        assert!(session.focused_nested_path().is_none());

        session.scroll_y = 2200.0;
        session.clamp_focus_to_viewport(&kind, &[], 1.0);
        assert!(session.focused_idx >= 7);

        session.scroll_y = 0.0;
        assert!(session.clamp_focus_to_viewport(&kind, &[], 1.0));
        assert!((1..=3).contains(&session.focused_idx));
    }
}
