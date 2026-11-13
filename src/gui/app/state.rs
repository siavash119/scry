use crate::model::api::post::QuoteTarget;
pub use crate::model::session::{
    is_catalog_thread_visible, is_post_visible, is_thread_visible, matches_filter, CatalogSort,
    ExternalAction, JumpList, JumpPosition, MediaToggleOutcome, MergedPostItem, NestedReplyPath,
    PendingFrameRequest, ScreenshotPlan, ScreenshotScope, SelectionAction, ThreadViewMode,
};
use crate::model::tab::TabKind;

/// Outcome of a read-only `text_editor::Action` performed on a post comment buffer.
#[derive(Debug, Clone, PartialEq)]
pub enum CommentInteractionOutcome {
    None,
    ScrollDelta(f32),
    QuoteClicked(QuoteTarget),
}

/// Preserved viewing state for an individual tab, specialized with Iced text editor content buffers.
pub type TabSession = crate::model::session::TabSession<iced::widget::text_editor::Content>;

impl crate::model::session::TabSession<iced::widget::text_editor::Content> {
    pub fn rebuild_comment_contents(&mut self) {
        self.comment_contents.clear();
        self.ensure_comment_contents();
    }

    pub fn ensure_comment_contents(&mut self) {
        for (path, text) in self.collect_initial_comment_texts() {
            self.comment_contents
                .entry(path)
                .or_insert_with(|| iced::widget::text_editor::Content::with_text(&text));
        }
    }

    /// Populates text_editor content on-demand around a post index when focused or navigated to.
    pub fn ensure_comment_content_at(&mut self, idx: usize) {
        for (path, text) in self.collect_comment_texts_around_index(idx) {
            self.comment_contents
                .insert(path, iced::widget::text_editor::Content::with_text(&text));
        }
    }

    /// Populates text_editor content on-demand around the active scroll viewport offset.
    /// Returns `true` if any new `text_editor::Content` entries were inserted.
    pub fn ensure_comment_contents_for_scroll(&mut self) -> bool {
        let items = self.collect_comment_texts_for_scroll();
        let inserted = !items.is_empty();
        for (path, text) in items {
            self.comment_contents
                .insert(path, iced::widget::text_editor::Content::with_text(&text));
        }
        inserted
    }

    /// Populates text_editor content on-demand for a specific post number.
    pub fn ensure_comment_content_for_post_no(&mut self, post_no: u64) {
        let key = vec![post_no];
        if !self.comment_contents.contains_key(&key) {
            let text = self.clean_comment_for_post(None, post_no);
            if !text.is_empty() {
                self.comment_contents
                    .insert(key, iced::widget::text_editor::Content::with_text(&text));
            }
        }
    }

    /// Populates text_editor content for an arbitrary slice of post numbers and all active nested quotes.
    pub fn ensure_comment_contents_for_posts(&mut self, post_nos: &[u64]) {
        for &no in post_nos {
            self.ensure_comment_content_for_post_no(no);
        }
        let nested: Vec<(NestedReplyPath, u64)> = self.nested_quotes.to_vec();
        for (parent_path, quoted_no) in nested {
            let mut child_path = parent_path;
            child_path.push(quoted_no);
            if !self.comment_contents.contains_key(&child_path) {
                let text = self.clean_comment_for_post(None, quoted_no);
                if !text.is_empty() {
                    self.comment_contents
                        .insert(child_path, iced::widget::text_editor::Content::with_text(&text));
                }
            }
        }
    }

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
                let clean = self.clean_comment_for_post(tab_kind, post_no);
                let content = self
                    .comment_contents
                    .entry(path)
                    .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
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
                let clean = self.clean_comment_for_post(tab_kind, post_no);
                let content = self
                    .comment_contents
                    .entry(path)
                    .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                content.perform(action);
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
        let clean = self.clean_comment_for_post(tab_kind, post_no);
        let content = self
            .comment_contents
            .entry(path)
            .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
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
            Some(content) => content.text() != self.draft.comment,
            None => true,
        };
        if needs_sync {
            let mut content = iced::widget::text_editor::Content::with_text(&self.draft.comment);
            content.perform(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentEnd,
            ));
            self.draft_comment_content = Some(content);
        }
    }

    /// Applies an editable `text_editor::Action` to the Quick Reply comment buffer and keeps `self.draft.comment` synchronized.
    pub fn apply_draft_comment_action(&mut self, action: iced::widget::text_editor::Action) {
        self.sync_draft_comment_editor();
        let is_edit = action.is_edit();
        if let Some(ref mut content) = self.draft_comment_content {
            content.perform(action);
            if is_edit {
                self.draft.comment = content.text();
            }
        }
    }
}
