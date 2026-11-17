use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, RwLock};

use crate::gui::components::post_card::{
    estimate_post_card_height, layout_geometry_key_with_card_width, MeasuredPostLayoutCache,
};
use crate::model::api::index::IndexPage;
use crate::model::api::post::QuoteTarget;
use crate::model::api::{PostSubmissionOutcome, Thread};
use crate::model::db::ArchivedThreadRecord;
use crate::model::filter::FilterRule;
pub use crate::model::session::{
    is_catalog_thread_visible, is_post_visible, is_thread_visible, matches_filter, ArchiveSession,
    BoardSession, CatalogSession, CatalogSort, CommentContent, ContainerMergedSession,
    ExternalAction, JumpList, JumpPosition, MediaToggleOutcome, MergedPostItem, NavTarget,
    NestedReplyPath, PendingFrameRequest, PostStream, RouteSession, ScreenshotPlan,
    ScreenshotScope, SelectionAction, StreamIndexData, StreamPostRef, ThreadSession,
    ThreadViewMode,
};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::TabKind;

impl CommentContent for iced::widget::text_editor::Content {
    fn from_plain_text(text: &str) -> Self {
        Self::with_text(text)
    }
}

/// Outcome of a read-only `text_editor::Action` performed on a post comment buffer.
#[derive(Debug, Clone, PartialEq)]
pub enum CommentInteractionOutcome {
    None,
    ScrollDelta(f32),
    QuoteClicked(QuoteTarget),
}

static NEXT_COMMENT_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

/// Monotonically increasing generation tag attached to each `text_editor::Content` instance
/// (and refreshed on `Clone`) so `ChanHighlighter` always resets `current_line` to `0` when
/// an unhighlighted `Content` buffer is placed at a reused memory address.
#[derive(Debug)]
pub struct ContentGeneration(u64);

impl ContentGeneration {
    pub fn next() -> Self {
        Self(NEXT_COMMENT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }

    pub fn get(&self) -> u64 {
        self.0
    }
}

impl Default for ContentGeneration {
    fn default() -> Self {
        Self::next()
    }
}

impl Clone for ContentGeneration {
    fn clone(&self) -> Self {
        Self::next()
    }
}

/// GUI-layer per-tab viewing state wrapping the toolkit-free [`crate::model::session::TabSession`]
/// with Iced `text_editor::Content` comment buffers, Quick Reply editor state, and layout-measured
/// `PostCard` height caches.
#[derive(Debug, Clone, Default)]
pub struct TabSession {
    pub inner: crate::model::session::TabSession,
    pub comment_contents: HashMap<NestedReplyPath, iced::widget::text_editor::Content>,
    pub comment_generations: HashMap<NestedReplyPath, ContentGeneration>,
    pub draft_comment_content: Option<iced::widget::text_editor::Content>,
    pub draft_comment_generation: ContentGeneration,
    pub measured_layout_cache: Arc<RwLock<MeasuredPostLayoutCache>>,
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
            comment_contents: HashMap::new(),
            comment_generations: HashMap::new(),
            draft_comment_content: None,
            draft_comment_generation: ContentGeneration::next(),
            measured_layout_cache: Arc::new(RwLock::new(MeasuredPostLayoutCache::default())),
        }
    }

    /// Returns the monotonic generation tag associated with `path`'s `comment_contents` entry, if tracked.
    pub fn comment_generation(&self, path: &[u64]) -> Option<u64> {
        self.comment_generations.get(path).map(ContentGeneration::get)
    }

    fn insert_comment_content(&mut self, path: NestedReplyPath, text: &str) {
        self.comment_generations
            .insert(path.clone(), ContentGeneration::next());
        self.comment_contents
            .insert(path, iced::widget::text_editor::Content::with_text(text));
    }

    /// Computes `(viewport_width_px, font_scale_pct, is_container, state_hash)` with `Expand` width mode.
    pub fn layout_geometry_key(
        &self,
        viewport_width: f32,
        viewport_height: f32,
        is_container: bool,
        font_scale: f32,
    ) -> (u32, u32, bool, u64) {
        self.layout_geometry_key_with_card_width(
            viewport_width,
            viewport_height,
            is_container,
            font_scale,
            PostCardWidthMode::Expand,
            0.0,
        )
    }

    /// Computes `(viewport_width_px, font_scale_pct, is_container, state_hash)` including `PostCardWidthMode` and `max_card_width`.
    pub fn layout_geometry_key_with_card_width(
        &self,
        viewport_width: f32,
        viewport_height: f32,
        is_container: bool,
        font_scale: f32,
        width_mode: PostCardWidthMode,
        max_card_width: f32,
    ) -> (u32, u32, bool, u64) {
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

    /// Estimates (or reads from `measured_layout_cache` when the full 4-tuple `geometry_key` matches)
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
            is_container,
            stream_index,
            font_scale,
            self.inner.viewport_width,
            self.inner.viewport_height,
            width_mode,
            max_card_width,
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
    /// hydrating comment buffers around the newly clamped post when `focused_idx` moves.
    pub fn clamp_focus_to_viewport_with_card_width(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        font_scale: f32,
        width_mode: PostCardWidthMode,
        max_card_width: f32,
    ) -> bool {
        let cache = Arc::clone(&self.measured_layout_cache);
        let changed = self.inner.clamp_focus_to_viewport_with_estimator(
            tab_kind,
            filters,
            |model_session, item, is_container, stream_index| {
                estimate_post_card_height(
                    model_session,
                    &cache,
                    item,
                    is_container,
                    stream_index,
                    font_scale,
                    model_session.viewport_width,
                    model_session.viewport_height,
                    width_mode,
                    max_card_width,
                )
            },
        );
        if changed {
            self.ensure_comment_content_at(self.inner.focused_idx);
        }
        changed
    }

    /// Rebuilds the initial `comment_contents` window from scratch (clearing stale buffers).
    pub fn rebuild_comment_contents(&mut self) {
        self.comment_contents.clear();
        self.comment_generations.clear();
        for (path, text) in self.inner.collect_initial_comment_texts() {
            self.insert_comment_content(path, &text);
        }
    }

    /// Hydrates a single nested reply comment buffer if missing.
    pub fn ensure_comment_for_nested_path(&mut self, path: &[u64], post_no: u64) {
        let key = path.to_vec();
        if self.comment_contents.contains_key(&key) {
            return;
        }
        let text = self.inner.clean_comment_for_post(None, post_no);
        if !text.is_empty() {
            self.insert_comment_content(key, &text);
        }
    }

    /// Ensures the initial comment window is hydrated without clearing existing buffers.
    pub fn ensure_comment_contents(&mut self) {
        for (path, text) in self.inner.collect_initial_comment_texts() {
            if !self.comment_contents.contains_key(&path) {
                self.insert_comment_content(path, &text);
            }
        }
    }

    /// Hydrates `comment_contents` within a window around `center_idx`.
    pub fn ensure_comment_content_at(&mut self, center_idx: usize) {
        let existing = &self.comment_contents;
        let to_insert = self
            .inner
            .collect_comment_texts_around_index(center_idx, |k| existing.contains_key(k));
        for (key, text) in to_insert {
            self.insert_comment_content(key, &text);
        }
    }

    /// Hydrates `comment_contents` around the current scroll ratio and returns `true` if any new buffer was inserted.
    pub fn ensure_comment_contents_for_scroll(&mut self) -> bool {
        let existing = &self.comment_contents;
        let to_insert = self
            .inner
            .collect_comment_texts_for_scroll(|k| existing.contains_key(k));
        let inserted = !to_insert.is_empty();
        for (key, text) in to_insert {
            self.insert_comment_content(key, &text);
        }
        inserted
    }

    /// Ensures the root comment buffer for `post_no` is populated and matches current cleaned/annotated text,
    /// without destroying an already up-to-date `Content` buffer (preserving highlighting and selection).
    pub fn ensure_comment_content_for_post_no(&mut self, post_no: u64) {
        let text = self.inner.clean_comment_for_post(None, post_no);
        if !text.is_empty() {
            let key = vec![post_no];
            let up_to_date = self
                .comment_contents
                .get(&key)
                .is_some_and(|existing| existing.text() == text);
            if !up_to_date {
                self.insert_comment_content(key, &text);
            }
        }
    }

    /// Ensures comment buffers are populated for every root post in `post_nos` plus any expanded nested replies.
    pub fn ensure_comment_contents_for_posts(&mut self, post_nos: &[u64]) {
        for &no in post_nos {
            let key = vec![no];
            if !self.comment_contents.contains_key(&key) {
                let text = self.inner.clean_comment_for_post(None, no);
                if !text.is_empty() {
                    self.insert_comment_content(key, &text);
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
    pub fn hydrate_nav_target(&mut self, tab_kind: &TabKind, target: &NavTarget) {
        match target {
            NavTarget::None => {}
            NavTarget::SnapStart => {
                self.ensure_comment_content_at(0);
                self.ensure_comment_content_at(self.inner.focused_idx);
            }
            NavTarget::SnapEnd => {
                let total = self.inner.post_stream(tab_kind).map_or(0, |s| s.len());
                if total > 0 {
                    self.ensure_comment_content_at(total - 1);
                }
                self.ensure_comment_content_at(self.inner.focused_idx);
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
                self.ensure_comment_content_at(self.inner.focused_idx);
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
                .retain(|path, _| !path.starts_with(&child_prefix));
            self.comment_generations
                .retain(|path, _| !path.starts_with(&child_prefix));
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
                    .retain(|path, _| !(path.len() > 1 && path[0] == root));
                self.comment_generations
                    .retain(|path, _| !(path.len() > 1 && path[0] == root));
            }
        }
        expanded
    }

    pub fn toggle_sub_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let focused_parent = self.inner.focused_nested_path.clone();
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
                self.comment_contents.retain(|path, _| {
                    !(path.len() > parent_path.len() && path.starts_with(&parent_path))
                });
                self.comment_generations.retain(|path, _| {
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
            if let Some(new_nos) = self.inner.thread_data().and_then(|t| {
                (t.posts.len() > prev_len)
                    .then(|| t.posts[prev_len..].iter().map(|p| p.no).collect::<Vec<_>>())
            }) {
                self.ensure_comment_contents_for_posts(&new_nos);
            }
            self.ensure_comment_content_at(self.inner.focused_idx);
        }
        res
    }

    // --- Iced text_editor::Content interaction helpers ---

    /// Processes a read-only `text_editor::Action` on a comment buffer, updating focus,
    /// ignoring mutating edits, forwarding mouse-wheel scroll deltas, and hit-testing
    /// single-click quote/URL activations.
    pub fn apply_comment_action(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    ) -> CommentInteractionOutcome {
        match action {
            iced::widget::text_editor::Action::Click(_, kind) => {
                self.focus_comment_path(tab_kind, &path, post_no);
                let clean = self.inner.clean_comment_for_post(tab_kind, post_no);
                if !self.comment_contents.contains_key(&path) {
                    self.insert_comment_content(path.clone(), &clean);
                }
                let Some(content) = self.comment_contents.get_mut(&path) else {
                    return CommentInteractionOutcome::None;
                };
                content.perform(action);
                if kind == iced::advanced::mouse::click::Kind::Single {
                    let cursor = content.cursor();
                    if let Some(line) = content.line(cursor.position.line)
                        && let Some(target) =
                            crate::model::api::quote_target_at_col(&line.text, cursor.position.index)
                    {
                        return CommentInteractionOutcome::QuoteClicked(target);
                    }
                }
                CommentInteractionOutcome::None
            }
            iced::widget::text_editor::Action::Scroll { lines } => {
                CommentInteractionOutcome::ScrollDelta((lines as f32) * 24.0)
            }
            iced::widget::text_editor::Action::Edit(_) => CommentInteractionOutcome::None,
            action => {
                let clean = self.inner.clean_comment_for_post(tab_kind, post_no);
                if !self.comment_contents.contains_key(&path) {
                    self.insert_comment_content(path.clone(), &clean);
                }
                if let Some(content) = self.comment_contents.get_mut(&path) {
                    content.perform(action);
                }
                CommentInteractionOutcome::None
            }
        }
    }

    /// Hit-tests a right-click point inside a comment buffer and returns the `QuoteTarget` at the cursor.
    pub fn apply_comment_right_click(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: NestedReplyPath,
        post_no: u64,
        point: iced::Point,
    ) -> Option<QuoteTarget> {
        let clean = self.inner.clean_comment_for_post(tab_kind, post_no);
        if !self.comment_contents.contains_key(&path) {
            self.insert_comment_content(path.clone(), &clean);
        }
        let content = self.comment_contents.get_mut(&path)?;
        content.perform(iced::widget::text_editor::Action::Click(
            point,
            iced::advanced::mouse::click::Kind::Single,
        ));
        let cursor = content.cursor();
        content
            .line(cursor.position.line)
            .and_then(|line| crate::model::api::quote_target_at_col(&line.text, cursor.position.index))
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
                .get(&vec![100])
                .map(|c| c.text())
                .as_deref()
                .map(str::trim_end),
            Some("OP Comment")
        );

        session.comment_contents.clear();
        session.navigate_next(&kind, &[]);
        assert_eq!(session.focused_idx, 1);
        assert!(session.comment_contents.contains_key(&vec![101]));

        session.focused_idx = 0;
        session.comment_contents.clear();
        assert!(session.toggle_root_post_nesting(&kind));
        assert!(session.comment_contents.contains_key(&vec![100, 101]));
        assert!(session.toggle_quote_at_path(vec![100, 101], 102));
        assert!(session.comment_contents.contains_key(&vec![100, 101, 102]));

        assert!(!session.toggle_quote_at_path(vec![100], 101));
        assert!(!session.comment_contents.contains_key(&vec![100, 101]));
        assert!(!session.comment_contents.contains_key(&vec![100, 101, 102]));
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

        // Expanding inline media changes state_hash while viewport_width & font_scale stay identical:
        session.expanded_media.push(vec![100]);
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
        let mut session = TabSession::from_model(crate::model::session::TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(Thread { posts }),
                ..Default::default()
            }),
            viewport_width: 900.0,
            viewport_height: 600.0,
            focused_idx: 0,
            focused_nested_path: Some(vec![1000, 1001]),
            ..Default::default()
        });

        session.scroll_y = 60.0;
        assert!(!session.clamp_focus_to_viewport(&kind, &[], 1.0));
        assert_eq!(session.focused_idx, 0);

        session.scroll_y = 540.0;
        assert!(session.clamp_focus_to_viewport(&kind, &[], 1.0));
        assert!((2..=4).contains(&session.focused_idx));
        assert!(session.focused_nested_path.is_none());

        session.scroll_y = 2200.0;
        session.clamp_focus_to_viewport(&kind, &[], 1.0);
        assert!(session.focused_idx >= 7);

        session.scroll_y = 0.0;
        assert!(session.clamp_focus_to_viewport(&kind, &[], 1.0));
        assert!((1..=3).contains(&session.focused_idx));
    }
}
