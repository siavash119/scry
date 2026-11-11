use std::collections::HashMap;
use crate::gui::components::container_merged_view::MergedPostItem;
use crate::gui::components::thread_view::ThreadViewMode;
use crate::model::api::index::{IndexPage, PageThread};
use crate::model::api::post::Post;
use crate::model::api::Thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CatalogSort {
    #[default]
    BumpOrder,
    Date,
    Replies,
    Images,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpPosition {
    pub post_no: u64,
    pub nested_path: Option<Vec<u64>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JumpList {
    pub history: Vec<JumpPosition>,
    pub index: usize,
}

impl JumpList {
    pub const MAX_ENTRIES: usize = 100;

    pub fn record_jump(&mut self, pos: JumpPosition) {
        if self.index < self.history.len() {
            self.history.truncate(self.index);
        }

        if self.history.last() == Some(&pos) {
            return;
        }

        self.history.push(pos);
        if self.history.len() > Self::MAX_ENTRIES {
            self.history.remove(0);
        }
        self.index = self.history.len();
    }

    pub fn jump_backward(&mut self, current_pos: JumpPosition) -> Option<JumpPosition> {
        if self.history.is_empty() {
            return None;
        }

        if self.index == self.history.len() {
            if self.history.last() != Some(&current_pos) {
                self.history.push(current_pos);
                if self.history.len() > Self::MAX_ENTRIES {
                    self.history.remove(0);
                }
                self.index = self.history.len().saturating_sub(1);
            } else {
                self.index = self.history.len().saturating_sub(1);
            }
        }

        if self.index > 0 {
            self.index -= 1;
            self.history.get(self.index).cloned()
        } else {
            None
        }
    }

    pub fn jump_forward(&mut self) -> Option<JumpPosition> {
        if self.index + 1 < self.history.len() {
            self.index += 1;
            self.history.get(self.index).cloned()
        } else {
            None
        }
    }
}

/// Preserved viewing state for an individual tab.
#[derive(Debug, Clone)]
pub struct TabViewState {
    pub thread_data: Option<Thread>,
    pub board_data: Option<IndexPage>,
    pub catalog_data: Option<Vec<crate::model::api::catalog::CatalogThread>>,
    pub catalog_sort: CatalogSort,
    pub merged_posts: Vec<MergedPostItem>,
    pub search_filter: String,
    pub view_mode: ThreadViewMode,
    pub expanded_media: Vec<Vec<u64>>,
    pub nested_quotes: Vec<(Vec<u64>, u64)>,
    pub comment_contents: HashMap<Vec<u64>, iced::widget::text_editor::Content>,
    pub pending_target_post: Option<u64>,
    pub focused_idx: usize,
    pub unread_count: usize,
    pub scroll_y: f32,
    pub viewport_y: f32,
    pub viewport_height: f32,
    pub viewport_width: f32,
    pub content_height: f32,
    pub in_page_search_query: String,
    pub in_page_search_highlight: bool,
    pub is_dead: bool,
    pub merged_container_thread_ids: Vec<u64>,
    pub archive_threads: Option<Vec<crate::model::db::ArchivedThreadRecord>>,
    pub archive_boards: Vec<String>,
    pub archive_expanded_media: Vec<u64>,
    pub archive_full_media_only: bool,
    pub archive_board_picker_open: bool,
    pub archive_board_picker_idx: usize,
    pub is_scanning: bool,
    pub scan_status_message: Option<String>,
    pub pending_scroll_target: Option<u64>,
    pub pending_media_check_path: Option<Vec<u64>>,
    pub focused_nested_path: Option<Vec<u64>>,
    pub jump_list: JumpList,
}

impl Default for TabViewState {
    fn default() -> Self {
        Self {
            thread_data: None,
            board_data: None,
            catalog_data: None,
            catalog_sort: CatalogSort::BumpOrder,
            merged_posts: Vec::new(),
            search_filter: String::new(),
            view_mode: ThreadViewMode::All,
            expanded_media: Vec::new(),
            nested_quotes: Vec::new(),
            comment_contents: HashMap::new(),
            pending_target_post: None,
            pending_scroll_target: None,
            pending_media_check_path: None,
            focused_nested_path: None,
            jump_list: JumpList::default(),
            archive_full_media_only: false,
            archive_board_picker_open: false,
            archive_board_picker_idx: 0,
            focused_idx: 0,
            unread_count: 0,
            scroll_y: 0.0,
            viewport_y: 48.0,
            viewport_height: 700.0,
            viewport_width: 900.0,
            content_height: 1000.0,
            in_page_search_query: String::new(),
            in_page_search_highlight: false,
            is_dead: false,
            merged_container_thread_ids: Vec::new(),
            archive_threads: None,
            archive_boards: Vec::new(),
            archive_expanded_media: Vec::new(),
            is_scanning: false,
            scan_status_message: None,
        }
    }
}

impl TabViewState {
    /// Returns true if this tab has been marked dead (404 Not Found), archived, or closed.
    pub fn is_dead(&self) -> bool {
        self.is_dead || self.thread_data.as_ref().map(|t| t.is_dead()).unwrap_or(false)
    }
    /// Recalculates remaining unread count based on current scroll position and focused post.
    /// Unread count only decreases when scrolling to or past the new posts.
    pub fn update_unread_count(&mut self) -> usize {
        let total_posts = match &self.thread_data {
            Some(t) => t.posts.len(),
            None => return self.unread_count,
        };

        if total_posts == 0 || self.unread_count == 0 {
            return 0;
        }

        let first_unread_idx = total_posts.saturating_sub(self.unread_count);

        // 1. Bottom of viewport check: only if actually scrolled to the bottom of scrollable content
        let is_at_bottom = self.content_height > self.viewport_height
            && self.scroll_y > 0.0
            && self.scroll_y >= self.content_height - self.viewport_height - 60.0;

        if is_at_bottom {
            self.unread_count = 0;
            return 0;
        }

        // 2. Focused post check and proportional scroll check
        let mut max_reached = self.focused_idx;
        if self.scroll_y > 0.0 && self.content_height > self.viewport_height && self.viewport_height > 0.0 {
            let scroll_bottom = self.scroll_y + self.viewport_height;
            let progress = (scroll_bottom / self.content_height).clamp(0.0, 1.0);
            let passed_posts = ((total_posts as f32) * progress).floor() as usize;
            if passed_posts > 0 {
                let reached_idx = passed_posts - 1;
                max_reached = max_reached.max(reached_idx);
            }
        }

        if max_reached >= first_unread_idx {
            let remaining = total_posts.saturating_sub(max_reached + 1);
            self.unread_count = self.unread_count.min(remaining);
        }

        self.unread_count
    }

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
                    && let Some(clean) = post.clean_com() {
                        self.comment_contents
                            .entry(child_path)
                            .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
                    }
            }
        }
        if let Some(index) = &self.board_data {
            for thread in &index.threads {
                if let Some(op) = thread.op()
                    && let Some(clean) = op.clean_com() {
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
                && let Some(clean) = item.post.clean_com() {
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
                    && let Some(ref com) = thread.com {
                        let clean = crate::model::api::clean_html_comment(com);
                        self.comment_contents.insert(vec![thread.no], iced::widget::text_editor::Content::with_text(&clean));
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
                && let Some(clean) = post.clean_com() {
                    self.comment_contents.insert(vec![post_no], iced::widget::text_editor::Content::with_text(&clean));
                }
            if let Some(item) = self.merged_posts.iter().find(|i| i.post.no == post_no)
                && let Some(clean) = item.post.clean_com() {
                    self.comment_contents.insert(vec![post_no], iced::widget::text_editor::Content::with_text(&clean));
                }
            if let Some(catalog) = &self.catalog_data
                && let Some(thread) = catalog.iter().find(|t| t.no == post_no)
                && let Some(ref com) = thread.com {
                    let clean = crate::model::api::clean_html_comment(com);
                    self.comment_contents.insert(vec![post_no], iced::widget::text_editor::Content::with_text(&clean));
                }
        }
    }

    /// Returns the filtered and sorted catalog threads matching the active catalog_sort and search/rules.
    pub fn visible_catalog_threads<'a>(
        &'a self,
        board_code: &str,
        filters: &[crate::model::filter::FilterRule],
    ) -> Vec<&'a crate::model::api::catalog::CatalogThread> {
        let mut list: Vec<&'a crate::model::api::catalog::CatalogThread> = if let Some(threads) = &self.catalog_data {
            threads
                .iter()
                .filter(|t| is_catalog_thread_visible(t, board_code, &self.search_filter, filters))
                .collect()
        } else {
            Vec::new()
        };

        match self.catalog_sort {
            CatalogSort::BumpOrder => {} // Retain catalog API order
            CatalogSort::Date => {
                list.sort_by_key(|a| std::cmp::Reverse(a.time));
            }
            CatalogSort::Replies => {
                list.sort_by_key(|a| std::cmp::Reverse(a.replies.unwrap_or(0)));
            }
            CatalogSort::Images => {
                list.sort_by_key(|a| std::cmp::Reverse(a.images.unwrap_or(0)));
            }
        }

        list
    }

    pub fn compile_in_page_search(&self) -> Option<regex::Regex> {
        let q = self.in_page_search_query.trim();
        if q.is_empty() {
            return None;
        }
        regex::RegexBuilder::new(q)
            .case_insensitive(true)
            .build()
            .or_else(|_| {
                regex::RegexBuilder::new(&regex::escape(q))
                    .case_insensitive(true)
                    .build()
            })
            .ok()
    }

    pub fn matching_visible_post_indices(
        &self,
        board_code: &str,
        filters: &[crate::model::filter::FilterRule],
    ) -> Vec<usize> {
        let re = match self.compile_in_page_search() {
            Some(r) => r,
            None => return Vec::new(),
        };

        if let Some(thread) = &self.thread_data {
            (0..thread.posts.len())
                .filter(|&i| {
                    let p = &thread.posts[i];
                    is_post_visible(p, board_code, self.view_mode, &self.search_filter, filters)
                        && (re.is_match(&p.clean_com().unwrap_or_default())
                            || re.is_match(&p.clean_sub().unwrap_or_default())
                            || re.is_match(&p.clean_name())
                            || re.is_match(&p.no.to_string()))
                })
                .collect()
        } else if let Some(index) = &self.board_data {
            (0..index.threads.len())
                .filter(|&i| {
                    let thread = &index.threads[i];
                    if !is_thread_visible(thread, board_code, &self.search_filter, filters) {
                        return false;
                    }
                    if let Some(op) = thread.op()
                        && (re.is_match(&op.clean_com().unwrap_or_default())
                            || re.is_match(&op.clean_sub().unwrap_or_default())
                            || re.is_match(&op.clean_name())
                            || re.is_match(&op.no.to_string()))
                        {
                            return true;
                        }
                    thread.replies().iter().any(|r| {
                        re.is_match(&r.clean_com().unwrap_or_default())
                            || re.is_match(&r.clean_sub().unwrap_or_default())
                            || re.is_match(&r.clean_name())
                            || re.is_match(&r.no.to_string())
                    })
                })
                .collect()
        } else if !self.merged_posts.is_empty() {
            (0..self.merged_posts.len())
                .filter(|&i| {
                    let item = &self.merged_posts[i];
                    let p = &item.post;
                    let b = &item.board_code;
                    let sub = p.clean_sub().unwrap_or_default();
                    let com = p.clean_com().unwrap_or_default();
                    let name = p.clean_name();
                    let no_str = p.no.to_string();
                    let matches = matches_filter(&self.search_filter, &[&sub, &com, &name, &no_str]);
                    matches
                        && is_post_visible(p, b, self.view_mode, &self.search_filter, filters)
                        && (re.is_match(&com)
                            || re.is_match(&sub)
                            || re.is_match(&name)
                            || re.is_match(&no_str))
                })
                .collect()
        } else if let Some(archives) = &self.archive_threads {
            (0..archives.len())
                .filter(|&i| {
                    let r = &archives[i];
                    let no_str = r.thread_no.to_string();
                    let matches = matches_filter(&self.search_filter, &[
                        &r.board,
                        &no_str,
                        r.subject.as_deref().unwrap_or_default(),
                        r.comment.as_deref().unwrap_or_default(),
                        r.author.as_deref().unwrap_or_default(),
                    ]);
                    if !matches {
                        return false;
                    }
                    re.is_match(r.comment.as_deref().unwrap_or_default())
                        || re.is_match(r.subject.as_deref().unwrap_or_default())
                        || re.is_match(r.author.as_deref().unwrap_or_default())
                        || re.is_match(&no_str)
                        || re.is_match(&r.board)
                })
                .collect()
        } else if self.catalog_data.is_some() {
            let visible = self.visible_catalog_threads(board_code, filters);
            (0..visible.len())
                .filter(|&i| {
                    let thread = visible[i];
                    let sub = thread.clean_sub();
                    let com = thread.clean_com();
                    let name = &thread.name;
                    let no_str = thread.no.to_string();
                    let fn_str = thread.filename.as_deref().unwrap_or_default();
                    re.is_match(sub)
                        || re.is_match(com)
                        || re.is_match(name)
                        || re.is_match(&no_str)
                        || re.is_match(fn_str)
                })
                .collect()
        } else {
            Vec::new()
        }
    }
}

pub fn matches_filter(pattern: &str, fields: &[&str]) -> bool {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return true;
    }

    if let Ok(re) = regex::RegexBuilder::new(trimmed).case_insensitive(true).build() {
        fields.iter().any(|f| re.is_match(f))
    } else {
        let q = trimmed.to_lowercase();
        fields.iter().any(|f| f.to_lowercase().contains(&q))
    }
}

pub fn is_post_visible(
    post: &Post,
    board_code: &str,
    view_mode: ThreadViewMode,
    search_filter: &str,
    filters: &[crate::model::filter::FilterRule],
) -> bool {
    if (view_mode == ThreadViewMode::ImagesOnly || view_mode == ThreadViewMode::Gallery) && !post.has_file() {
        return false;
    }

    // 1. Check custom 4chan X filter rules
    for rule in filters {
        if rule.hide && rule.matches(post, board_code) {
            return false;
        }
    }

    let sub = post.clean_sub().unwrap_or_default();
    let com = post.clean_com().unwrap_or_default();
    let name = post.clean_name();
    let no_str = post.no.to_string();

    matches_filter(search_filter, &[&sub, &com, &name, &no_str])
}

pub fn is_thread_visible(
    thread: &PageThread,
    board_code: &str,
    search_filter: &str,
    filters: &[crate::model::filter::FilterRule],
) -> bool {
    if let Some(op) = thread.op() {
        for rule in filters {
            if rule.hide && rule.matches(op, board_code) {
                return false;
            }
        }
    }

    if search_filter.trim().is_empty() {
        return true;
    }

    if let Some(op) = thread.op() {
        let sub = op.clean_sub().unwrap_or_default();
        let com = op.clean_com().unwrap_or_default();
        let name = op.clean_name();
        let no_str = op.no.to_string();

        if matches_filter(search_filter, &[&sub, &com, &name, &no_str]) {
            return true;
        }
    }

    thread.replies().iter().any(|r| {
        let com = r.clean_com().unwrap_or_default();
        let name = r.clean_name();
        let no_str = r.no.to_string();
        matches_filter(search_filter, &[&com, &name, &no_str])
    })
}

pub fn is_catalog_thread_visible(
    thread: &crate::model::api::catalog::CatalogThread,
    board_code: &str,
    search_filter: &str,
    filters: &[crate::model::filter::FilterRule],
) -> bool {
    let dummy_op = Post {
        no: thread.no,
        resto: 0,
        sticky: thread.sticky,
        closed: thread.closed,
        now: thread.now.clone(),
        time: thread.time,
        name: thread.name.clone(),
        trip: thread.trip.clone(),
        id: thread.id.clone(),
        capcode: thread.capcode.clone(),
        country: thread.country.clone(),
        country_name: thread.country_name.clone(),
        sub: thread.sub.clone(),
        com: thread.com.clone(),
        tim: thread.tim,
        filename: thread.filename.clone(),
        ext: thread.ext.clone(),
        fsize: thread.fsize,
        md5: thread.md5.clone(),
        w: thread.w,
        h: thread.h,
        tn_w: thread.tn_w,
        tn_h: thread.tn_h,
        filedeleted: thread.filedeleted,
        spoiler: thread.spoiler,
        custom_spoiler: thread.custom_spoiler,
        omitted_posts: thread.omitted_posts,
        omitted_images: thread.omitted_images,
        replies: thread.replies,
        images: thread.images,
        bumplimit: thread.bumplimit,
        imagelimit: thread.imagelimit,
        tag: thread.tag.clone(),
        semantic_url: thread.semantic_url.clone(),
        since4pass: None,
        unique_ips: None,
        deleted: None,
        archived: None,
        archived_on: None,
    };

    for rule in filters {
        if rule.hide && rule.matches(&dummy_op, board_code) {
            return false;
        }
    }

    let sub = thread.clean_sub();
    let com = thread.clean_com();
    let name = &thread.name;
    let no_str = thread.no.to_string();
    let fn_str = thread.filename.as_deref().unwrap_or_default();
    let tag_str = thread.tag.as_deref().unwrap_or_default();

    matches_filter(search_filter, &[sub, com, name, &no_str, fn_str, tag_str])
}
