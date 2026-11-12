use crate::model::api::post::QuoteTarget;
pub use crate::model::session::{
    is_catalog_thread_visible, is_post_visible, is_thread_visible, matches_filter, CatalogSort,
    JumpList, JumpPosition, MediaToggleOutcome, MergedPostItem, NestedReplyPath, ThreadViewMode,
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
    pub fn annotate_clean_com(&self, clean: String) -> String {
        if self.you_posts.is_empty() {
            clean
        } else {
            crate::model::api::annotate_you_quotes(&clean, &self.you_posts)
        }
    }

    pub fn rebuild_comment_contents(&mut self) {
        self.comment_contents.clear();
        self.ensure_comment_contents();
    }

    pub fn ensure_comment_contents(&mut self) {
        let you_posts = self.you_posts.clone();
        let annotate = |c: String| {
            if you_posts.is_empty() {
                c
            } else {
                crate::model::api::annotate_you_quotes(&c, &you_posts)
            }
        };
        if let Some(thread) = &self.thread_data {
            let total = thread.posts.len();
            // For large threads (> 150 posts), populate the active 45-post window around focused_idx
            // so initial tab switch is instantaneous (< 15ms) without freezing the GUI thread.
            let (start, end) = if total <= 150 {
                (0, total)
            } else {
                let s = self.focused_idx.saturating_sub(10);
                let e = (self.focused_idx + 35).min(total);
                (s, e)
            };

            for post in &thread.posts[start..end] {
                if let Some(clean) = post.clean_com() {
                    let annotated = annotate(clean);
                    self.comment_contents
                        .entry(vec![post.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&annotated));
                }
            }
            for (parent_path, quoted_no) in &self.nested_quotes {
                let mut child_path = parent_path.clone();
                child_path.push(*quoted_no);
                if let Some(post) = thread.find_post(*quoted_no)
                    && let Some(clean) = post.clean_com()
                {
                    let annotated = annotate(clean);
                    self.comment_contents
                        .entry(child_path)
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&annotated));
                }
            }
        }
        if let Some(index) = &self.board_data {
            for thread in &index.threads {
                if let Some(op) = thread.op()
                    && let Some(clean) = op.clean_com()
                {
                    let annotated = annotate(clean);
                    self.comment_contents
                        .entry(vec![op.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&annotated));
                }
                for reply in thread.replies() {
                    if let Some(clean) = reply.clean_com() {
                        let annotated = annotate(clean);
                        self.comment_contents
                            .entry(vec![reply.no])
                            .or_insert_with(|| iced::widget::text_editor::Content::with_text(&annotated));
                    }
                }
            }
        }
        if !self.merged_posts.is_empty() {
            let total = self.merged_posts.len();
            let (start, end) = if total <= 150 {
                (0, total)
            } else {
                let s = self.focused_idx.saturating_sub(10);
                let e = (self.focused_idx + 35).min(total);
                (s, e)
            };
            for item in &self.merged_posts[start..end] {
                if let Some(clean) = item.post.clean_com() {
                    let annotated = annotate(clean);
                    self.comment_contents
                        .entry(vec![item.post.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&annotated));
                }
            }
        }
        for (parent_path, quoted_no) in &self.nested_quotes {
            let mut child_path = parent_path.clone();
            child_path.push(*quoted_no);
            if let Some(item) = self.merged_posts.iter().find(|i| i.post.no == *quoted_no)
                && let Some(clean) = item.post.clean_com()
            {
                let annotated = annotate(clean);
                self.comment_contents
                    .entry(child_path)
                    .or_insert_with(|| iced::widget::text_editor::Content::with_text(&annotated));
            }
        }
        if let Some(catalog) = &self.catalog_data {
            let total = catalog.len();
            let (start, end) = if total <= 80 {
                (0, total)
            } else {
                let s = self.focused_idx.saturating_sub(10);
                let e = (self.focused_idx + 35).min(total);
                (s, e)
            };
            for thread in &catalog[start..end] {
                if let Some(ref com) = thread.com {
                    let clean = crate::model::api::clean_html_comment(com);
                    self.comment_contents
                        .entry(vec![thread.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                }
            }
        }
        if let Some(records) = &self.archive_threads {
            let total = records.len();
            let (start, end) = if total <= 150 {
                (0, total)
            } else {
                let s = self.focused_idx.saturating_sub(10);
                let e = (self.focused_idx + 35).min(total);
                (s, e)
            };
            for record in &records[start..end] {
                if let Some(ref com) = record.comment {
                    let clean = crate::model::api::clean_html_comment(com);
                    self.comment_contents
                        .entry(vec![record.thread_no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                }
            }
        }
    }

    /// Populates text_editor content on-demand around a post index when focused or navigated to.
    pub fn ensure_comment_content_at(&mut self, idx: usize) {
        let you_posts = self.you_posts.clone();
        let annotate = |c: String| {
            if you_posts.is_empty() {
                c
            } else {
                crate::model::api::annotate_you_quotes(&c, &you_posts)
            }
        };
        if let Some(thread) = &self.thread_data {
            let total = thread.posts.len();
            let s = idx.saturating_sub(25);
            let e = (idx + 35).min(total);
            for post in &thread.posts[s..e] {
                if !self.comment_contents.contains_key(&vec![post.no])
                    && let Some(clean) = post.clean_com()
                {
                    let annotated = annotate(clean);
                    self.comment_contents.insert(
                        vec![post.no],
                        iced::widget::text_editor::Content::with_text(&annotated),
                    );
                }
            }
        }
        if !self.merged_posts.is_empty() {
            let total = self.merged_posts.len();
            let s = idx.saturating_sub(25);
            let e = (idx + 35).min(total);
            for item in &self.merged_posts[s..e] {
                if !self.comment_contents.contains_key(&vec![item.post.no])
                    && let Some(clean) = item.post.clean_com()
                {
                    let annotated = annotate(clean);
                    self.comment_contents.insert(
                        vec![item.post.no],
                        iced::widget::text_editor::Content::with_text(&annotated),
                    );
                }
            }
        }
        if let Some(catalog) = &self.catalog_data
            && let Some(thread) = catalog.get(idx)
            && !self.comment_contents.contains_key(&vec![thread.no])
            && let Some(ref com) = thread.com
        {
            let clean = crate::model::api::clean_html_comment(com);
            self.comment_contents.insert(
                vec![thread.no],
                iced::widget::text_editor::Content::with_text(&clean),
            );
        }
        if let Some(records) = &self.archive_threads {
            let total = records.len();
            let s = idx.saturating_sub(25);
            let e = (idx + 35).min(total);
            for record in &records[s..e] {
                if !self.comment_contents.contains_key(&vec![record.thread_no])
                    && let Some(ref com) = record.comment
                {
                    let clean = crate::model::api::clean_html_comment(com);
                    self.comment_contents.insert(
                        vec![record.thread_no],
                        iced::widget::text_editor::Content::with_text(&clean),
                    );
                }
            }
        }
    }

    /// Populates text_editor content on-demand around the active scroll viewport offset.
    /// Returns `true` if any new `text_editor::Content` entries were inserted.
    pub fn ensure_comment_contents_for_scroll(&mut self) -> bool {
        if self.content_height <= 0.0 {
            return false;
        }
        let mut inserted = false;
        let you_posts = self.you_posts.clone();
        let annotate = |c: String| {
            if you_posts.is_empty() {
                c
            } else {
                crate::model::api::annotate_you_quotes(&c, &you_posts)
            }
        };
        let ratio = (self.scroll_y / self.content_height).clamp(0.0, 1.0);
        if let Some(thread) = &self.thread_data {
            let total = thread.posts.len();
            if total > 150 {
                let center = ((total as f32) * ratio) as usize;
                let s = center.saturating_sub(20);
                let e = (center + 35).min(total);
                for post in &thread.posts[s..e] {
                    if !self.comment_contents.contains_key(&vec![post.no])
                        && let Some(clean) = post.clean_com()
                    {
                        let annotated = annotate(clean);
                        self.comment_contents.insert(
                            vec![post.no],
                            iced::widget::text_editor::Content::with_text(&annotated),
                        );
                        inserted = true;
                    }
                }
            }
        }
        if self.merged_posts.len() > 150 {
            let total = self.merged_posts.len();
            let center = ((total as f32) * ratio) as usize;
            let s = center.saturating_sub(20);
            let e = (center + 35).min(total);
            for item in &self.merged_posts[s..e] {
                if !self.comment_contents.contains_key(&vec![item.post.no])
                    && let Some(clean) = item.post.clean_com()
                {
                    let annotated = annotate(clean);
                    self.comment_contents.insert(
                        vec![item.post.no],
                        iced::widget::text_editor::Content::with_text(&annotated),
                    );
                    inserted = true;
                }
            }
        }
        if let Some(records) = &self.archive_threads {
            let total = records.len();
            if total > 150 {
                let center = ((total as f32) * ratio) as usize;
                let s = center.saturating_sub(20);
                let e = (center + 35).min(total);
                for record in &records[s..e] {
                    if !self.comment_contents.contains_key(&vec![record.thread_no])
                        && let Some(ref com) = record.comment
                    {
                        let clean = crate::model::api::clean_html_comment(com);
                        self.comment_contents.insert(
                            vec![record.thread_no],
                            iced::widget::text_editor::Content::with_text(&clean),
                        );
                        inserted = true;
                    }
                }
            }
        }
        inserted
    }

    /// Populates text_editor content on-demand for a specific post number.
    pub fn ensure_comment_content_for_post_no(&mut self, post_no: u64) {
        let you_posts = self.you_posts.clone();
        let annotate = |c: String| {
            if you_posts.is_empty() {
                c
            } else {
                crate::model::api::annotate_you_quotes(&c, &you_posts)
            }
        };
        if !self.comment_contents.contains_key(&vec![post_no]) {
            if let Some(thread) = &self.thread_data
                && let Some(post) = thread.find_post(post_no)
                && let Some(clean) = post.clean_com()
            {
                let annotated = annotate(clean);
                self.comment_contents.insert(
                    vec![post_no],
                    iced::widget::text_editor::Content::with_text(&annotated),
                );
            }
            if let Some(item) = self.merged_posts.iter().find(|i| i.post.no == post_no)
                && let Some(clean) = item.post.clean_com()
            {
                let annotated = annotate(clean);
                self.comment_contents.insert(
                    vec![post_no],
                    iced::widget::text_editor::Content::with_text(&annotated),
                );
            }
            if let Some(catalog) = &self.catalog_data
                && let Some(thread) = catalog.iter().find(|t| t.no == post_no)
                && let Some(ref com) = thread.com
            {
                let clean = crate::model::api::clean_html_comment(com);
                self.comment_contents.insert(
                    vec![post_no],
                    iced::widget::text_editor::Content::with_text(&clean),
                );
            }
            if let Some(index) = &self.board_data
                && let Some(clean) = index.threads.iter().find_map(|t| {
                    t.posts
                        .iter()
                        .find(|p| p.no == post_no)
                        .and_then(|p| p.clean_com())
                })
            {
                let annotated = annotate(clean);
                self.comment_contents.insert(
                    vec![post_no],
                    iced::widget::text_editor::Content::with_text(&annotated),
                );
            }
            if let Some(records) = &self.archive_threads
                && let Some(record) = records.iter().find(|r| r.thread_no == post_no)
                && let Some(ref com) = record.comment
            {
                let clean = crate::model::api::clean_html_comment(com);
                self.comment_contents.insert(
                    vec![post_no],
                    iced::widget::text_editor::Content::with_text(&clean),
                );
            }
        }
    }

    pub fn clean_comment_for_post(&self, tab_kind: Option<&TabKind>, post_no: u64) -> String {
        if let Some(kind) = tab_kind
            && let Some((p, _, _)) = self.post_with_context_by_no(kind, post_no)
            && let Some(clean) = p.clean_com()
        {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self
            .thread_data
            .as_ref()
            .and_then(|t| t.find_post(post_no))
            .and_then(|p| p.clean_com())
        {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self
            .merged_posts
            .iter()
            .find(|i| i.post.no == post_no)
            .and_then(|i| i.post.clean_com())
        {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self.board_data.as_ref().and_then(|index| {
            index.threads.iter().find_map(|t| {
                t.posts
                    .iter()
                    .find(|p| p.no == post_no)
                    .and_then(|p| p.clean_com())
            })
        }) {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self.archive_threads.as_ref().and_then(|threads| {
            threads
                .iter()
                .find(|t| t.thread_no == post_no)
                .and_then(|t| t.to_op_post().clean_com())
        }) {
            return self.annotate_clean_com(clean);
        }
        String::new()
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
                if let Some(&top_no) = path.first() {
                    if let Some(thread) = &self.thread_data
                        && let Some(idx) = thread.posts.iter().position(|p| p.no == top_no)
                    {
                        self.focused_idx = idx;
                    } else if let Some(idx) =
                        self.merged_posts.iter().position(|i| i.post.no == top_no)
                    {
                        self.focused_idx = idx;
                    } else if let Some(index) = &self.board_data
                        && let Some(idx) = index
                            .threads
                            .iter()
                            .position(|t| t.op().map(|op| op.no == top_no).unwrap_or(false))
                    {
                        self.focused_idx = idx;
                    } else if let Some(threads) = &self.archive_threads
                        && let Some(idx) = threads
                            .iter()
                            .position(|t| t.thread_no == post_no || t.thread_no == top_no)
                    {
                        self.focused_idx = idx;
                    }
                }
                if self.thread_data.is_some()
                    || !self.merged_posts.is_empty()
                    || matches!(tab_kind, Some(TabKind::Thread { .. } | TabKind::Container))
                {
                    if path.len() > 1 {
                        self.focused_nested_path = Some(path.clone());
                    } else {
                        self.focused_nested_path = None;
                    }
                }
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
