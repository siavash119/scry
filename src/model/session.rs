use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::model::api::catalog::CatalogThread;
use crate::model::api::index::{IndexPage, PageThread};
use crate::model::api::post::Post;
use crate::model::api::Thread;
use crate::model::db::ArchivedThreadRecord;
use crate::model::filter::FilterRule;
use crate::model::tab::TabKind;

/// View mode for thread and merged container post streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThreadViewMode {
    #[default]
    All,
    ImagesOnly,
    Gallery,
}

/// Sort order for the catalog grid view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CatalogSort {
    #[default]
    BumpOrder,
    Date,
    Replies,
    Images,
}

/// A post item in a chronological multi-thread container merged stream,
/// pairing a `Post` with its origin `board_code` and `thread_no`.
#[derive(Debug, Clone)]
pub struct MergedPostItem {
    pub post: Post,
    pub board_code: String,
    pub thread_no: u64,
}

/// Ordered sequence of post numbers from a root post down through inline-expanded quotes.
pub type NestedReplyPath = Vec<u64>;

/// A saved cursor position in a tab's `JumpList`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpPosition {
    pub post_no: u64,
    pub nested_path: Option<NestedReplyPath>,
}

/// Bounded per-tab cursor history supporting `Ctrl+o` (`jump_backward`) and `Ctrl+i` (`jump_forward`).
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

/// Outcome of toggling media expansion on a root or nested post.
#[derive(Debug, Clone)]
pub enum MediaToggleOutcome {
    None,
    Collapsed,
    ExpandedImage {
        post: Post,
        thread_no: u64,
        board_code: String,
    },
    OpenVideo {
        post: Post,
        thread_no: u64,
        board_code: String,
    },
}

/// Per-tab session state owning loaded data (`Thread`, `IndexPage`, `CatalogThread`s,
/// `MergedPostItem`s, `ArchivedThreadRecord`s), focus & scroll state, recursive quote
/// nesting (`nested_quotes`), inline media expansion (`expanded_media`), and `JumpList`.
///
/// Parameterized over `C` (the GUI comment editor buffer type, defaulting to `()` in pure domain tests).
#[derive(Debug, Clone)]
pub struct TabSession<C = ()> {
    pub thread_data: Option<Thread>,
    pub board_data: Option<IndexPage>,
    pub catalog_data: Option<Vec<CatalogThread>>,
    pub catalog_sort: CatalogSort,
    pub merged_posts: Vec<MergedPostItem>,
    pub search_filter: String,
    pub view_mode: ThreadViewMode,
    pub expanded_media: Vec<NestedReplyPath>,
    pub nested_quotes: Vec<(NestedReplyPath, u64)>,
    pub comment_contents: HashMap<NestedReplyPath, C>,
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
    pub archive_threads: Option<Vec<ArchivedThreadRecord>>,
    pub archive_boards: Vec<String>,
    pub archive_expanded_media: Vec<u64>,
    pub archive_full_media_only: bool,
    pub archive_board_picker_open: bool,
    pub archive_board_picker_idx: usize,
    pub is_scanning: bool,
    pub scan_status_message: Option<String>,
    pub pending_scroll_target: Option<u64>,
    pub pending_media_check_path: Option<NestedReplyPath>,
    pub focused_nested_path: Option<NestedReplyPath>,
    pub jump_list: JumpList,
}

impl<C> Default for TabSession<C> {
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

impl<C> TabSession<C> {
    /// Returns true if this tab has been marked dead (404 Not Found), archived, or closed.
    pub fn is_dead(&self) -> bool {
        self.is_dead || self.thread_data.as_ref().map(|t| t.is_dead()).unwrap_or(false)
    }

    /// Recalculates remaining unread count based on current scroll position and focused post.
    pub fn update_unread_count(&mut self) -> usize {
        let total_posts = match &self.thread_data {
            Some(t) => t.posts.len(),
            None => return self.unread_count,
        };

        if total_posts == 0 || self.unread_count == 0 {
            return 0;
        }

        let first_unread_idx = total_posts.saturating_sub(self.unread_count);

        let is_at_bottom = self.content_height > self.viewport_height
            && self.scroll_y > 0.0
            && self.scroll_y >= self.content_height - self.viewport_height - 60.0;

        if is_at_bottom {
            self.unread_count = 0;
            return 0;
        }

        let mut max_reached = self.focused_idx;
        if self.scroll_y > 0.0
            && self.content_height > self.viewport_height
            && self.viewport_height > 0.0
        {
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

    /// Looks up a post by its `post_no` together with its `(thread_no, board_code)` context
    /// across `Thread`, `Container`, `Board`, and `Archive` tabs.
    pub fn post_with_context_by_no(
        &self,
        tab_kind: &TabKind,
        post_no: u64,
    ) -> Option<(Post, u64, String)> {
        match tab_kind {
            TabKind::Thread {
                board_code,
                thread_no,
                ..
            } => {
                let thread = self.thread_data.as_ref()?;
                let post = thread.find_post(post_no)?.clone();
                Some((post, *thread_no, board_code.clone()))
            }
            TabKind::Container => {
                let item = self.merged_posts.iter().find(|i| i.post.no == post_no)?;
                Some((item.post.clone(), item.thread_no, item.board_code.clone()))
            }
            TabKind::Board { board_code, .. } => {
                let index = self.board_data.as_ref()?;
                index.threads.iter().find_map(|t| {
                    let op_no = t.op().map(|o| o.no).unwrap_or(post_no);
                    t.posts
                        .iter()
                        .find(|p| p.no == post_no)
                        .map(|p| (p.clone(), op_no, board_code.clone()))
                })
            }
            TabKind::Archive { .. } => {
                let records = self.archive_threads.as_ref()?;
                let record = records.iter().find(|r| r.thread_no == post_no)?;
                Some((record.to_op_post(), record.thread_no, record.board.clone()))
            }
            _ => None,
        }
    }

    /// Resolves the currently focused post (preferring `focused_nested_path` when inside an inline
    /// nested reply, otherwise `focused_idx` with fallback to the first visible post) along with its
    /// `(thread_no, board_code)` context across all 5 `TabKind` views.
    pub fn focused_post_with_context(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Post, u64, String)> {
        match tab_kind {
            TabKind::Thread {
                board_code,
                thread_no,
                ..
            } => {
                let thread = self.thread_data.as_ref()?;
                let post = if let Some(ref nested_path) = self.focused_nested_path
                    && let Some(&target_no) = nested_path.last()
                {
                    thread.find_post(target_no)?
                } else {
                    thread
                        .posts
                        .get(self.focused_idx)
                        .filter(|p| {
                            is_post_visible(
                                p,
                                board_code,
                                self.view_mode,
                                &self.search_filter,
                                filters,
                            )
                        })
                        .or_else(|| {
                            thread.posts.iter().find(|p| {
                                is_post_visible(
                                    p,
                                    board_code,
                                    self.view_mode,
                                    &self.search_filter,
                                    filters,
                                )
                            })
                        })?
                };
                Some((post.clone(), *thread_no, board_code.clone()))
            }
            TabKind::Container => {
                let item = if let Some(ref nested_path) = self.focused_nested_path
                    && let Some(&target_no) = nested_path.last()
                {
                    self.merged_posts.iter().find(|i| i.post.no == target_no)?
                } else {
                    self.merged_posts
                        .get(self.focused_idx)
                        .filter(|i| {
                            is_post_visible(
                                &i.post,
                                &i.board_code,
                                self.view_mode,
                                &self.search_filter,
                                filters,
                            )
                        })
                        .or_else(|| {
                            self.merged_posts.iter().find(|i| {
                                is_post_visible(
                                    &i.post,
                                    &i.board_code,
                                    self.view_mode,
                                    &self.search_filter,
                                    filters,
                                )
                            })
                        })?
                };
                Some((item.post.clone(), item.thread_no, item.board_code.clone()))
            }
            TabKind::Board { board_code, .. } => {
                let index = self.board_data.as_ref()?;
                let thread = index
                    .threads
                    .get(self.focused_idx)
                    .filter(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    .or_else(|| {
                        index
                            .threads
                            .iter()
                            .find(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    })?;
                let op = thread.op()?;
                Some((op.clone(), op.no, board_code.clone()))
            }
            TabKind::Catalog { board_code, .. } => {
                let visible = self.visible_catalog_threads(board_code, filters);
                let ct = visible.get(self.focused_idx).or_else(|| visible.first())?;
                let post = Post {
                    no: ct.no,
                    tim: ct.tim,
                    ext: ct.ext.clone(),
                    time: ct.time,
                    com: ct.com.clone(),
                    sub: ct.sub.clone(),
                    ..Default::default()
                };
                Some((post, ct.no, board_code.clone()))
            }
            TabKind::Archive { .. } => {
                let records = self.archive_threads.as_ref()?;
                let record = records.get(self.focused_idx)?;
                Some((record.to_op_post(), record.thread_no, record.board.clone()))
            }
            _ => None,
        }
    }

    /// Extracts the cleaned comment text of the currently focused item across all 5 `TabKind` views.
    pub fn focused_text_for_copy(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<String> {
        if let TabKind::Catalog { board_code, .. } = tab_kind {
            let visible = self.visible_catalog_threads(board_code, filters);
            let cat_thread = visible.get(self.focused_idx).or_else(|| visible.first())?;
            let com = cat_thread.clean_com();
            if !com.is_empty() {
                return Some(com.to_string());
            }
            let sub = cat_thread.clean_sub();
            return (!sub.is_empty()).then(|| sub.to_string());
        }

        let (post, _, _) = self.focused_post_with_context(tab_kind, filters)?;
        post.clean_com()
            .filter(|s| !s.is_empty())
            .or_else(|| post.clean_sub())
            .filter(|s| !s.is_empty())
    }

    /// Toggles a local quote `(path, quoted_no)` in `nested_quotes`.
    /// When unnesting, prunes all descendant `nested_quotes`, `expanded_media`, and `comment_contents`
    /// rooted at `[path.., quoted_no]`. Returns `true` if newly nested, `false` if unnested.
    pub fn toggle_quote_at_path(&mut self, path: NestedReplyPath, quoted_no: u64) -> bool {
        let pair = (path.clone(), quoted_no);
        if self.nested_quotes.contains(&pair) {
            let mut prefix = path;
            prefix.push(quoted_no);
            self.nested_quotes
                .retain(|(p, q)| !p.starts_with(&prefix) && !(p == &pair.0 && q == &pair.1));
            self.expanded_media.retain(|p| !p.starts_with(&prefix));
            self.comment_contents.retain(|p, _| !p.starts_with(&prefix));
            false
        } else {
            self.nested_quotes.push(pair);
            true
        }
    }

    /// Toggles media expansion at `path` across `Thread`, `Container`, `Board`, and `Archive` views.
    /// Videos always return `MediaToggleOutcome::OpenVideo` without entering `expanded_media`.
    pub fn toggle_media_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        let Some(&post_no) = path.last() else {
            return MediaToggleOutcome::None;
        };
        let Some((post, thread_no, board_code)) = self.post_with_context_by_no(tab_kind, post_no)
        else {
            if !require_visible_if_root
                && self.thread_data.is_none()
                && self.merged_posts.is_empty()
            {
                if self.expanded_media.contains(&path) {
                    self.expanded_media.retain(|no| no != &path);
                } else {
                    self.expanded_media.push(path);
                }
                return MediaToggleOutcome::Collapsed;
            }
            return MediaToggleOutcome::None;
        };

        if !post.has_file() {
            return MediaToggleOutcome::None;
        }

        if require_visible_if_root
            && path.len() == 1
            && matches!(tab_kind, TabKind::Thread { .. } | TabKind::Container)
            && !is_post_visible(
                &post,
                &board_code,
                self.view_mode,
                &self.search_filter,
                filters,
            )
        {
            return MediaToggleOutcome::None;
        }

        if post.is_video() {
            return MediaToggleOutcome::OpenVideo {
                post,
                thread_no,
                board_code,
            };
        }

        if self.expanded_media.contains(&path) {
            self.expanded_media.retain(|no| no != &path);
            self.pending_media_check_path = Some(path);
            MediaToggleOutcome::Collapsed
        } else {
            self.expanded_media.push(path.clone());
            self.pending_media_check_path = Some(path);
            MediaToggleOutcome::ExpandedImage {
                post,
                thread_no,
                board_code,
            }
        }
    }

    /// Toggles inline expansion for all non-video image/GIF posts in the active `Thread`, `Container`, or `Archive`.
    /// Returns the list of `(Post, thread_no, board_code)` that need original downloads.
    pub fn toggle_all_inline_media(&mut self, tab_kind: &TabKind) -> Vec<(Post, u64, String)> {
        match tab_kind {
            TabKind::Thread {
                board_code,
                thread_no,
                ..
            } => {
                let Some(ref thread) = self.thread_data else {
                    return Vec::new();
                };
                let all_images: Vec<u64> = thread
                    .posts
                    .iter()
                    .filter(|p| p.has_file() && !p.is_video())
                    .map(|p| p.no)
                    .collect();
                let all_already_expanded = !all_images.is_empty()
                    && all_images
                        .iter()
                        .all(|no| self.expanded_media.contains(&vec![*no]));
                let focused_post_no = thread
                    .posts
                    .get(self.focused_idx)
                    .or_else(|| thread.posts.first())
                    .map(|p| p.no);

                if let Some(p_no) = focused_post_no {
                    self.pending_media_check_path = Some(vec![p_no]);
                }

                if all_already_expanded {
                    self.expanded_media.clear();
                    Vec::new()
                } else {
                    self.expanded_media = all_images.into_iter().map(|no| vec![no]).collect();
                    thread
                        .posts
                        .iter()
                        .filter(|p| p.has_file())
                        .map(|p| (p.clone(), *thread_no, board_code.clone()))
                        .collect()
                }
            }
            TabKind::Container => {
                let all_images: Vec<u64> = self
                    .merged_posts
                    .iter()
                    .filter(|i| i.post.has_file() && !i.post.is_video())
                    .map(|i| i.post.no)
                    .collect();
                let all_already_expanded = !all_images.is_empty()
                    && all_images
                        .iter()
                        .all(|no| self.expanded_media.contains(&vec![*no]));

                if all_already_expanded {
                    self.expanded_media.clear();
                    Vec::new()
                } else {
                    self.expanded_media = all_images.into_iter().map(|no| vec![no]).collect();
                    self.merged_posts
                        .iter()
                        .filter(|i| i.post.has_file() && !i.post.is_video())
                        .map(|i| (i.post.clone(), i.thread_no, i.board_code.clone()))
                        .collect()
                }
            }
            TabKind::Archive { .. } => {
                let Some(ref threads) = self.archive_threads else {
                    return Vec::new();
                };
                let candidates: Vec<(Post, u64, String)> = threads
                    .iter()
                    .map(|r| (r.to_op_post(), r.thread_no, r.board.clone()))
                    .filter(|(p, _, _)| p.has_file() && !p.is_video())
                    .collect();
                let all_already_expanded = !candidates.is_empty()
                    && candidates
                        .iter()
                        .all(|(p, _, _)| self.expanded_media.contains(&vec![p.no]));

                if all_already_expanded {
                    self.expanded_media.clear();
                    Vec::new()
                } else {
                    self.expanded_media = candidates.iter().map(|(p, _, _)| vec![p.no]).collect();
                    candidates
                }
            }
            _ => Vec::new(),
        }
    }

    /// Updates `view_mode`, advances `focused_idx` to the next visible post if toggling into a media-only
    /// mode while focused on a hidden post, and sets `pending_scroll_target`.
    pub fn apply_view_mode(
        &mut self,
        mode: ThreadViewMode,
        board_code: &str,
        filters: &[FilterRule],
    ) {
        let is_toggling_media_mode =
            mode == ThreadViewMode::ImagesOnly || mode == ThreadViewMode::Gallery;
        self.view_mode = mode;

        if let Some(ref thread) = self.thread_data
            && !thread.posts.is_empty()
        {
            if is_toggling_media_mode
                && !is_post_visible(
                    &thread.posts.get(self.focused_idx).cloned().unwrap_or_default(),
                    board_code,
                    mode,
                    &self.search_filter,
                    filters,
                )
                && let Some(first_vis) = (self.focused_idx..thread.posts.len())
                    .chain(0..self.focused_idx)
                    .find(|&i| {
                        is_post_visible(
                            &thread.posts[i],
                            board_code,
                            mode,
                            &self.search_filter,
                            filters,
                        )
                    })
            {
                self.focused_idx = first_vis;
            }
            let post_no = thread.posts[self.focused_idx.min(thread.posts.len() - 1)].no;
            self.pending_scroll_target = Some(post_no);
        } else if !self.merged_posts.is_empty() {
            if is_toggling_media_mode
                && !is_post_visible(
                    &self
                        .merged_posts
                        .get(self.focused_idx)
                        .map(|i| &i.post)
                        .cloned()
                        .unwrap_or_default(),
                    self.merged_posts
                        .get(self.focused_idx)
                        .map(|i| i.board_code.as_str())
                        .unwrap_or(""),
                    mode,
                    &self.search_filter,
                    filters,
                )
                && let Some(first_vis) = (self.focused_idx..self.merged_posts.len())
                    .chain(0..self.focused_idx)
                    .find(|&i| {
                        is_post_visible(
                            &self.merged_posts[i].post,
                            &self.merged_posts[i].board_code,
                            mode,
                            &self.search_filter,
                            filters,
                        )
                    })
            {
                self.focused_idx = first_vis;
            }
            let post_no =
                self.merged_posts[self.focused_idx.min(self.merged_posts.len() - 1)].post.no;
            self.pending_scroll_target = Some(post_no);
        }
    }

    /// Updates `search_filter` and advances `focused_idx` to the next visible post if the current post is hidden.
    pub fn apply_search_filter(
        &mut self,
        query: String,
        board_code: &str,
        filters: &[FilterRule],
    ) {
        self.search_filter = query;
        if let Some(ref thread) = self.thread_data
            && !is_post_visible(
                &thread.posts.get(self.focused_idx).cloned().unwrap_or_default(),
                board_code,
                self.view_mode,
                &self.search_filter,
                filters,
            )
            && let Some(first_vis) = (self.focused_idx..thread.posts.len())
                .chain(0..self.focused_idx)
                .find(|&i| {
                    is_post_visible(
                        &thread.posts[i],
                        board_code,
                        self.view_mode,
                        &self.search_filter,
                        filters,
                    )
                })
        {
            self.focused_idx = first_vis;
        }
    }

    /// Records the current cursor position into `jump_list` and focuses `target_post_no` if found in the active stream.
    pub fn jump_to_local_post(&mut self, target_post_no: u64) -> Option<usize> {
        if let Some(ref thread) = self.thread_data {
            let idx = thread.posts.iter().position(|p| p.no == target_post_no)?;
            if let Some(cur_p) = thread.posts.get(self.focused_idx) {
                self.jump_list.record_jump(JumpPosition {
                    post_no: cur_p.no,
                    nested_path: self.focused_nested_path.clone(),
                });
            }
            self.focused_idx = idx;
            self.focused_nested_path = None;
            return Some(idx);
        }
        if !self.merged_posts.is_empty() {
            let idx = self
                .merged_posts
                .iter()
                .position(|i| i.post.no == target_post_no)?;
            if let Some(cur_item) = self.merged_posts.get(self.focused_idx) {
                self.jump_list.record_jump(JumpPosition {
                    post_no: cur_item.post.no,
                    nested_path: self.focused_nested_path.clone(),
                });
            }
            self.focused_idx = idx;
            self.focused_nested_path = None;
            return Some(idx);
        }
        None
    }

    /// Returns the filtered and sorted catalog threads matching the active `catalog_sort` and search/rules.
    pub fn visible_catalog_threads<'a>(
        &'a self,
        board_code: &str,
        filters: &[FilterRule],
    ) -> Vec<&'a CatalogThread> {
        let mut list: Vec<&'a CatalogThread> = if let Some(threads) = &self.catalog_data {
            threads
                .iter()
                .filter(|t| is_catalog_thread_visible(t, board_code, &self.search_filter, filters))
                .collect()
        } else {
            Vec::new()
        };

        match self.catalog_sort {
            CatalogSort::BumpOrder => {}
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
        filters: &[FilterRule],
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
                    let matches =
                        matches_filter(&self.search_filter, &[&sub, &com, &name, &no_str]);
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
                    let matches = matches_filter(
                        &self.search_filter,
                        &[
                            &r.board,
                            &no_str,
                            r.subject.as_deref().unwrap_or_default(),
                            r.comment.as_deref().unwrap_or_default(),
                            r.author.as_deref().unwrap_or_default(),
                        ],
                    );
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
    filters: &[FilterRule],
) -> bool {
    if (view_mode == ThreadViewMode::ImagesOnly || view_mode == ThreadViewMode::Gallery)
        && !post.has_file()
    {
        return false;
    }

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
    filters: &[FilterRule],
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
    thread: &CatalogThread,
    board_code: &str,
    search_filter: &str,
    filters: &[FilterRule],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::api::Thread;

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
                Post {
                    no: 103,
                    resto: 100,
                    com: Some("Video reply".to_string()),
                    tim: Some(1003),
                    ext: Some(".webm".to_string()),
                    ..Default::default()
                },
            ],
        }
    }

    #[test]
    fn test_tab_session_quote_nesting_and_pruning() {
        let mut session: TabSession<()> = TabSession::default();
        session.comment_contents.insert(vec![100], ());
        session.comment_contents.insert(vec![100, 101], ());
        session.comment_contents.insert(vec![100, 101, 102], ());
        session.expanded_media.push(vec![100, 101, 102]);

        assert!(session.toggle_quote_at_path(vec![100], 101));
        assert!(session.toggle_quote_at_path(vec![100, 101], 102));
        assert_eq!(session.nested_quotes.len(), 2);

        // Unnesting [100] -> 101 must prune descendant nested_quotes, expanded_media, and comment_contents
        assert!(!session.toggle_quote_at_path(vec![100], 101));
        assert!(session.nested_quotes.is_empty());
        assert!(session.expanded_media.is_empty());
        assert!(session.comment_contents.contains_key(&vec![100]));
        assert!(!session.comment_contents.contains_key(&vec![100, 101]));
        assert!(!session.comment_contents.contains_key(&vec![100, 101, 102]));
    }

    #[test]
    fn test_tab_session_media_toggle_and_all_inline_expand() {
        let mut session: TabSession<()> = TabSession {
            thread_data: Some(sample_thread()),
            ..Default::default()
        };
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        // Image post expands then collapses
        match session.toggle_media_at_path(&kind, vec![100], &[], true) {
            MediaToggleOutcome::ExpandedImage { post, thread_no, board_code } => {
                assert_eq!(post.no, 100);
                assert_eq!(thread_no, 100);
                assert_eq!(board_code, "g");
            }
            other => panic!("Expected ExpandedImage, got {:?}", other),
        }
        assert!(session.expanded_media.contains(&vec![100]));

        assert!(matches!(
            session.toggle_media_at_path(&kind, vec![100], &[], true),
            MediaToggleOutcome::Collapsed
        ));
        assert!(!session.expanded_media.contains(&vec![100]));

        // Video post returns OpenVideo without entering expanded_media
        match session.toggle_media_at_path(&kind, vec![103], &[], true) {
            MediaToggleOutcome::OpenVideo { post, .. } => assert_eq!(post.no, 103),
            other => panic!("Expected OpenVideo, got {:?}", other),
        }
        assert!(!session.expanded_media.contains(&vec![103]));

        // Toggle all inline media expands non-video images (100, 102)
        let downloads = session.toggle_all_inline_media(&kind);
        assert_eq!(downloads.len(), 3);
        assert_eq!(session.expanded_media, vec![vec![100], vec![102]]);

        // Toggling again collapses all
        let downloads_after = session.toggle_all_inline_media(&kind);
        assert!(downloads_after.is_empty());
        assert!(session.expanded_media.is_empty());
    }

    #[test]
    fn test_tab_session_view_mode_jump_and_copy_resolution() {
        let mut session: TabSession<()> = TabSession {
            thread_data: Some(sample_thread()),
            focused_idx: 1, // Text-only post 101
            ..Default::default()
        };
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        assert_eq!(
            session.focused_text_for_copy(&kind, &[]).as_deref(),
            Some(">>100 Text-only reply")
        );

        // Switching to ImagesOnly advances focus from text-only post 101 (idx 1) to image post 102 (idx 2)
        session.apply_view_mode(ThreadViewMode::ImagesOnly, "g", &[]);
        assert_eq!(session.focused_idx, 2);
        assert_eq!(session.pending_scroll_target, Some(102));

        // Jump to OP post 100 records jump history from post 102
        assert_eq!(session.jump_to_local_post(100), Some(0));
        assert_eq!(session.focused_idx, 0);
        assert_eq!(session.jump_list.history.len(), 1);
        assert_eq!(session.jump_list.history[0].post_no, 102);
    }
}
