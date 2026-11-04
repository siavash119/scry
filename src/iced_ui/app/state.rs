use std::collections::HashMap;
use crate::iced_ui::components::container_merged_view::MergedPostItem;
use crate::iced_ui::components::thread_view::ThreadViewMode;
use crate::model::api::index::{IndexPage, PageThread};
use crate::model::api::post::Post;
use crate::model::api::Thread;

/// Preserved viewing state for an individual tab.
#[derive(Debug, Clone)]
pub struct TabViewState {
    pub thread_data: Option<Thread>,
    pub board_data: Option<IndexPage>,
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
    pub virtual_window_start: usize,
    pub virtual_window_end: usize,
}

impl Default for TabViewState {
    fn default() -> Self {
        Self {
            thread_data: None,
            board_data: None,
            merged_posts: Vec::new(),
            search_filter: String::new(),
            view_mode: ThreadViewMode::All,
            expanded_media: Vec::new(),
            nested_quotes: Vec::new(),
            comment_contents: HashMap::new(),
            pending_target_post: None,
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
            virtual_window_start: 0,
            virtual_window_end: 100,
        }
    }
}

impl TabViewState {
    /// Updates the virtualized window with hysteresis.
    /// Only shifts the window when target_idx moves outside the comfort zone (20 items from edge),
    /// which prevents top spacer changes and eliminates jitter during j/k navigation.
    pub fn update_virtual_window(&mut self, total_visible: usize, target_idx: usize) -> bool {
        const WINDOW_SIZE: usize = 100;
        const BUFFER: usize = 20;

        if total_visible <= WINDOW_SIZE {
            if self.virtual_window_start != 0 || self.virtual_window_end != total_visible {
                self.virtual_window_start = 0;
                self.virtual_window_end = total_visible;
                return true;
            }
            return false;
        }

        let is_at_top = self.virtual_window_start == 0 && target_idx <= WINDOW_SIZE.saturating_sub(BUFFER);
        let is_at_bottom = self.virtual_window_end >= total_visible && target_idx >= self.virtual_window_start.saturating_add(BUFFER);
        let is_in_middle = target_idx >= self.virtual_window_start.saturating_add(BUFFER)
            && target_idx + BUFFER <= self.virtual_window_end;

        let is_inside_comfort_zone = is_at_top || is_at_bottom || is_in_middle;

        if !is_inside_comfort_zone {
            let half = WINDOW_SIZE / 2;
            let start = target_idx.saturating_sub(half);
            let end = (start + WINDOW_SIZE).min(total_visible);
            let adjusted_start = end.saturating_sub(WINDOW_SIZE);

            if adjusted_start != self.virtual_window_start || end != self.virtual_window_end {
                self.virtual_window_start = adjusted_start;
                self.virtual_window_end = end;
                return true;
            }
        }
        false
    }

    /// Computes the fixed average height per post based strictly on font_scale.
    /// Never depends on measured content_height to prevent recursive layout invalidation feedback loops.
    pub fn average_post_height(&self, font_scale: f32) -> f32 {
        (140.0 * font_scale.clamp(0.5, 3.0)).round()
    }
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
            for post in &thread.posts {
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
        for item in &self.merged_posts {
            if let Some(clean) = item.post.clean_com() {
                self.comment_contents
                    .entry(vec![item.post.no])
                    .or_insert_with(|| iced::widget::text_editor::Content::with_text(&clean));
            }
        }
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
            let q_filter = self.search_filter.trim().to_lowercase();
            (0..self.merged_posts.len())
                .filter(|&i| {
                    let item = &self.merged_posts[i];
                    let p = &item.post;
                    let b = &item.board_code;
                    let matches_filter = if q_filter.is_empty() {
                        true
                    } else {
                        p.clean_sub().unwrap_or_default().to_lowercase().contains(&q_filter)
                            || p.clean_com().unwrap_or_default().to_lowercase().contains(&q_filter)
                            || p.clean_name().to_lowercase().contains(&q_filter)
                            || p.no.to_string().contains(&q_filter)
                    };
                    matches_filter
                        && is_post_visible(p, b, self.view_mode, &self.search_filter, filters)
                        && (re.is_match(&p.clean_com().unwrap_or_default())
                            || re.is_match(&p.clean_sub().unwrap_or_default())
                            || re.is_match(&p.clean_name())
                            || re.is_match(&p.no.to_string()))
                })
                .collect()
        } else {
            Vec::new()
        }
    }
}

pub fn is_post_visible(
    post: &Post,
    board_code: &str,
    view_mode: ThreadViewMode,
    search_filter: &str,
    filters: &[crate::model::filter::FilterRule],
) -> bool {
    if view_mode == ThreadViewMode::ImagesOnly && !post.has_file() {
        return false;
    }

    // 1. Check custom 4chan X filter rules
    for rule in filters {
        if rule.hide && rule.matches(post, board_code) {
            return false;
        }
    }

    let q = search_filter.trim().to_lowercase();
    if !q.is_empty() {
        let sub = post.clean_sub().unwrap_or_default();
        let com = post.clean_com().unwrap_or_default();
        let name = post.clean_name();

        if !sub.to_lowercase().contains(&q)
            && !com.to_lowercase().contains(&q)
            && !name.to_lowercase().contains(&q)
            && !post.no.to_string().contains(&q)
        {
            return false;
        }
    }

    true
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

    let q = search_filter.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }

    if let Some(op) = thread.op() {
        let sub = op.clean_sub().unwrap_or_default();
        let com = op.clean_com().unwrap_or_default();
        let name = op.clean_name();

        if sub.to_lowercase().contains(&q)
            || com.to_lowercase().contains(&q)
            || name.to_lowercase().contains(&q)
            || op.no.to_string().contains(&q)
        {
            return true;
        }
    }

    thread.replies().iter().any(|r| {
        r.clean_com().unwrap_or_default().to_lowercase().contains(&q)
            || r.clean_name().to_lowercase().contains(&q)
            || r.no.to_string().contains(&q)
    })
}
