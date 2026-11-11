pub use crate::model::session::{
    is_catalog_thread_visible, is_post_visible, is_thread_visible, matches_filter, CatalogSort,
    JumpList, JumpPosition, MediaToggleOutcome, MergedPostItem, NestedReplyPath, ThreadViewMode,
};

/// Preserved viewing state for an individual tab, specialized with Iced text editor content buffers.
pub type TabSession = crate::model::session::TabSession<iced::widget::text_editor::Content>;

impl crate::model::session::TabSession<iced::widget::text_editor::Content> {
    pub fn ensure_comment_contents(&mut self) {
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
                    self.comment_contents
                        .entry(vec![post.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                }
            }
            for (parent_path, quoted_no) in &self.nested_quotes {
                let mut child_path = parent_path.clone();
                child_path.push(*quoted_no);
                if let Some(post) = thread.find_post(*quoted_no)
                    && let Some(clean) = post.clean_com()
                {
                    self.comment_contents
                        .entry(child_path)
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                }
            }
        }
        if let Some(index) = &self.board_data {
            for thread in &index.threads {
                if let Some(op) = thread.op()
                    && let Some(clean) = op.clean_com()
                {
                    self.comment_contents
                        .entry(vec![op.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                }
                for reply in thread.replies() {
                    if let Some(clean) = reply.clean_com() {
                        self.comment_contents
                            .entry(vec![reply.no])
                            .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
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
                    self.comment_contents
                        .entry(vec![item.post.no])
                        .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                }
            }
        }
        for (parent_path, quoted_no) in &self.nested_quotes {
            let mut child_path = parent_path.clone();
            child_path.push(*quoted_no);
            if let Some(item) = self.merged_posts.iter().find(|i| i.post.no == *quoted_no)
                && let Some(clean) = item.post.clean_com()
            {
                self.comment_contents
                    .entry(child_path)
                    .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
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
        if let Some(thread) = &self.thread_data {
            let total = thread.posts.len();
            let s = idx.saturating_sub(10);
            let e = (idx + 25).min(total);
            for post in &thread.posts[s..e] {
                if !self.comment_contents.contains_key(&vec![post.no])
                    && let Some(clean) = post.clean_com()
                {
                    self.comment_contents.insert(
                        vec![post.no],
                        iced::widget::text_editor::Content::with_text(&clean),
                    );
                }
            }
        }
        if !self.merged_posts.is_empty() {
            let total = self.merged_posts.len();
            let s = idx.saturating_sub(10);
            let e = (idx + 25).min(total);
            for item in &self.merged_posts[s..e] {
                if !self.comment_contents.contains_key(&vec![item.post.no])
                    && let Some(clean) = item.post.clean_com()
                {
                    self.comment_contents.insert(
                        vec![item.post.no],
                        iced::widget::text_editor::Content::with_text(&clean),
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
            let s = idx.saturating_sub(10);
            let e = (idx + 25).min(total);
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
    pub fn ensure_comment_contents_for_scroll(&mut self) {
        if self.content_height <= 0.0 {
            return;
        }
        let ratio = (self.scroll_y / self.content_height).clamp(0.0, 1.0);
        if let Some(thread) = &self.thread_data {
            let total = thread.posts.len();
            if total > 150 {
                let center = ((total as f32) * ratio) as usize;
                let s = center.saturating_sub(15);
                let e = (center + 35).min(total);
                for post in &thread.posts[s..e] {
                    if !self.comment_contents.contains_key(&vec![post.no])
                        && let Some(clean) = post.clean_com()
                    {
                        self.comment_contents.insert(
                            vec![post.no],
                            iced::widget::text_editor::Content::with_text(&clean),
                        );
                    }
                }
            }
        }
        if self.merged_posts.len() > 150 {
            let total = self.merged_posts.len();
            let center = ((total as f32) * ratio) as usize;
            let s = center.saturating_sub(15);
            let e = (center + 35).min(total);
            for item in &self.merged_posts[s..e] {
                if !self.comment_contents.contains_key(&vec![item.post.no])
                    && let Some(clean) = item.post.clean_com()
                {
                    self.comment_contents.insert(
                        vec![item.post.no],
                        iced::widget::text_editor::Content::with_text(&clean),
                    );
                }
            }
        }
        if let Some(records) = &self.archive_threads {
            let total = records.len();
            if total > 150 {
                let center = ((total as f32) * ratio) as usize;
                let s = center.saturating_sub(15);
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
                    }
                }
            }
        }
    }

    /// Populates text_editor content on-demand for a specific post number.
    pub fn ensure_comment_content_for_post_no(&mut self, post_no: u64) {
        if !self.comment_contents.contains_key(&vec![post_no]) {
            if let Some(thread) = &self.thread_data
                && let Some(post) = thread.find_post(post_no)
                && let Some(clean) = post.clean_com()
            {
                self.comment_contents.insert(
                    vec![post_no],
                    iced::widget::text_editor::Content::with_text(&clean),
                );
            }
            if let Some(item) = self.merged_posts.iter().find(|i| i.post.no == post_no)
                && let Some(clean) = item.post.clean_com()
            {
                self.comment_contents.insert(
                    vec![post_no],
                    iced::widget::text_editor::Content::with_text(&clean),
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
        }
    }
}
