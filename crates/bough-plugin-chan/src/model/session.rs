use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::model::api::catalog::CatalogThread;
use crate::model::api::index::{IndexPage, PageThread};
use crate::model::api::post::{Post, QuoteTarget};
use crate::model::api::posting::{DeletePostRequest, PostSubmissionOutcome};
use crate::model::api::Thread;
use crate::model::db::ArchivedThreadRecord;
pub use crate::model::draft::{
    DeleteConfirmationState, PostDestination, PostDestinationOption, PostDraft,
};
use crate::model::filter::FilterRule;
pub use crate::model::screenshot_filename::{
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE, ScreenshotFilenameConfig, ScreenshotPlan,
    ScreenshotScope, sanitize_filename_slug,
};
pub use crate::model::settings::CommentContent;
use crate::model::tab::{ChanRoute, TabKind};

/// View mode for thread and merged container post streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThreadViewMode {
    #[default]
    All,
    ImagesOnly,
    Gallery,
    SelectedOnly,
}

impl ThreadViewMode {
    pub fn slug(self) -> &'static str {
        match self {
            ThreadViewMode::All => "all",
            ThreadViewMode::ImagesOnly => "images",
            ThreadViewMode::Gallery => "gallery",
            ThreadViewMode::SelectedOnly => "selected",
        }
    }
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

/// Pure domain scroll/focus target returned by `TabSession` navigation methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavTarget {
    None,
    FocusCard {
        item_no: u64,
        nested_path: Option<NestedReplyPath>,
        is_down: bool,
    },
    AlignCard {
        item_no: u64,
        nested_path: Option<NestedReplyPath>,
        align_top: bool,
    },
    AlignPostBody {
        item_no: u64,
        nested_path: Option<NestedReplyPath>,
        align_top: bool,
    },
    SnapStart,
    SnapEnd,
}

/// Deferred post-render layout/bounds check request queued by `TabSession` state mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingFrameRequest {
    ScrollToPost(u64),
    CheckExpandedMedia(NestedReplyPath),
    CheckExpandedCard(NestedReplyPath),
    CheckCollapsedCard(NestedReplyPath),
}

/// Domain outcome of activating (`Enter`/`o`) the currently focused item in a tab.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum SelectionAction {
    None,
    OpenThread {
        board_code: String,
        thread_no: u64,
        subject: String,
    },
    SelectArchiveBoard(Option<String>),
    MediaToggled(MediaToggleOutcome),
}

/// Domain outcome of activating (`O`) the external media viewer or origin thread jump on the focused item.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ExternalAction {
    None,
    OpenMedia {
        post: Post,
        thread_no: u64,
        board_code: String,
    },
    VisitOriginThread {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
}

/// Per-thread read progress computed from a `Container` tab's merged post stream and scroll metrics.
#[derive(Debug, Clone, Default)]
pub struct ContainerUnreadProgress {
    pub is_at_bottom: bool,
    pub remaining_in_container: HashMap<(String, u64), usize>,
    pub max_seen_per_thread: HashMap<(String, u64), u64>,
}

/// Uniform borrowed view of a post and its board/thread origin inside a `PostStream`
/// (`Thread` or `Container`).
#[derive(Debug, Clone, Copy)]
pub struct StreamPostRef<'a> {
    pub index: usize,
    pub post: &'a Post,
    pub board_code: &'a str,
    pub thread_no: u64,
}

/// Unified `PostStream` adapter over a single `Thread` or a chronological `MergedPostItem` slice.
#[derive(Debug, Clone, Copy)]
pub enum PostStream<'a> {
    SingleThread {
        board_code: &'a str,
        thread_no: u64,
        thread: &'a Thread,
    },
    MergedContainer(&'a [MergedPostItem]),
}

impl<'a> PostStream<'a> {
    pub fn len(&self) -> usize {
        match self {
            Self::SingleThread { thread, .. } => thread.posts.len(),
            Self::MergedContainer(items) => items.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<StreamPostRef<'a>> {
        match self {
            Self::SingleThread {
                board_code,
                thread_no,
                thread,
            } => thread.posts.get(index).map(|post| StreamPostRef {
                index,
                post,
                board_code,
                thread_no: *thread_no,
            }),
            Self::MergedContainer(items) => items.get(index).map(|item| StreamPostRef {
                index,
                post: &item.post,
                board_code: &item.board_code,
                thread_no: item.thread_no,
            }),
        }
    }

    pub fn find_by_no(&self, post_no: u64) -> Option<StreamPostRef<'a>> {
        self.iter().find(|item| item.post.no == post_no)
    }

    pub fn position_by_no(&self, post_no: u64) -> Option<usize> {
        self.find_by_no(post_no).map(|item| item.index)
    }

    pub fn iter(self) -> impl DoubleEndedIterator<Item = StreamPostRef<'a>> + 'a {
        let len = self.len();
        (0..len).filter_map(move |idx| self.get(idx))
    }

    /// Collects all direct replies to `target_no` and local posts quoted by `target_no`
    /// that exist in this `PostStream` and are not already in `exclude_path`, sorted ascending.
    pub fn replies_and_quotes_for(&self, target_no: u64, exclude_path: &[u64]) -> Vec<u64> {
        let Some(target_item) = self.find_by_no(target_no) else {
            return Vec::new();
        };
        let mut targets = Vec::new();
        match self {
            Self::SingleThread { thread, .. } => {
                for reply_no in thread.replies_to(target_no) {
                    if !exclude_path.contains(&reply_no)
                        && thread.find_post(reply_no).is_some()
                        && !targets.contains(&reply_no)
                    {
                        targets.push(reply_no);
                    }
                }
                for quote in target_item.post.extract_quote_targets() {
                    if let QuoteTarget::Local(q_no) = quote
                        && !exclude_path.contains(&q_no)
                        && thread.find_post(q_no).is_some()
                        && !targets.contains(&q_no)
                    {
                        targets.push(q_no);
                    }
                }
            }
            Self::MergedContainer(items) => {
                for other in *items {
                    for quote in other.post.extract_quote_targets() {
                        if let QuoteTarget::Local(q_no) = quote
                            && q_no == target_no
                            && !exclude_path.contains(&other.post.no)
                            && !targets.contains(&other.post.no)
                        {
                            targets.push(other.post.no);
                        }
                    }
                }
                for quote in target_item.post.extract_quote_targets() {
                    if let QuoteTarget::Local(q_no) = quote
                        && !exclude_path.contains(&q_no)
                        && !targets.contains(&q_no)
                    {
                        targets.push(q_no);
                    }
                }
            }
        }
        targets.sort_unstable();
        targets
    }
}

/// Recursively collects all active nested post paths under `root_post_no` in visual pre-order depth-first traversal.
pub fn collect_nested_paths_in_order(
    root_post_no: u64,
    nested_quotes: &[(NestedReplyPath, u64)],
) -> Vec<NestedReplyPath> {
    let mut result = Vec::new();

    fn dfs(
        current_path: NestedReplyPath,
        nested_quotes: &[(NestedReplyPath, u64)],
        result: &mut Vec<NestedReplyPath>,
    ) {
        let mut children = Vec::new();
        for (parent_path, quoted_no) in nested_quotes {
            if parent_path == &current_path {
                if current_path.len() > 12 || current_path.last() == Some(quoted_no) {
                    continue;
                }
                if !children.contains(quoted_no) {
                    children.push(*quoted_no);
                }
            }
        }
        children.sort_unstable();

        for child_no in children {
            let mut next_path = current_path.clone();
            next_path.push(child_no);
            result.push(next_path.clone());
            dfs(next_path, nested_quotes, result);
        }
    }

    dfs(vec![root_post_no], nested_quotes, &mut result);
    result
}

/// Precomputed O(1) lookup index and parsed comment metadata for a `TabSession` post stream.
#[derive(Debug, Clone, Default)]
pub struct StreamIndexData {
    pub fingerprint: (usize, u64, u64, usize),
    pub total_images: usize,
    pub replies_map: HashMap<u64, Vec<u64>>,
    pub clean_comments: HashMap<u64, String>,
    pub local_quotes_by_post: HashMap<u64, Vec<u64>>,
    pub post_index_by_no: HashMap<u64, usize>,
}

/// Cached visible post indices and `(You)` reply indices for a `TabSession` stream.
#[derive(Debug, Clone, Default)]
pub struct StreamVisibilityCache {
    pub fingerprint: (usize, u64, u64, usize),
    pub board_code: String,
    pub view_mode: ThreadViewMode,
    pub search_filter: String,
    pub selected_sig: u64,
    pub you_sig: u64,
    pub filters_sig: u64,
    pub visible_indices: Vec<usize>,
    pub visible_you_reply_indices: Vec<usize>,
}

/// Describes up to two contiguous index ranges of visible posts to mount in a virtualized
/// `PostStreamView`, along with exact pixel heights for top, middle, and bottom `Space` spacers.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualStreamPlan {
    pub top_spacer_px: f32,
    pub first_range: std::ops::Range<usize>,
    pub middle_spacer_px: f32,
    pub second_range: Option<std::ops::Range<usize>>,
    pub bottom_spacer_px: f32,
}

/// Computes the virtualized window plan for a `PostStreamView` given per-item heights
/// (`est_heights`), scroll offset (`scroll_y`), viewport height (`viewport_height`), and optional
/// visible index of the focused post (`focused_vis_idx`).
///
/// Streams with `<= 80` visible items are returned unvirtualized (`0..n` with zero spacers).
pub fn compute_virtual_stream_plan(
    est_heights: &[f32],
    scroll_y: f32,
    viewport_height: f32,
    focused_vis_idx: Option<usize>,
) -> VirtualStreamPlan {
    let n = est_heights.len();
    if n <= 80 {
        return VirtualStreamPlan {
            top_spacer_px: 0.0,
            first_range: 0..n,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: 0.0,
        };
    }

    const CARD_SPACING: f32 = 12.0;
    const CHUNK_SIZE: usize = 16;

    let mut cum_y = Vec::with_capacity(n + 1);
    let mut acc = 0.0f32;
    cum_y.push(0.0);
    for &h in est_heights {
        acc += h.max(24.0) + CARD_SPACING;
        cum_y.push(acc);
    }

    let vp_h = viewport_height.max(600.0);
    let total_est_h = *cum_y.last().unwrap_or(&0.0);
    let max_est_scroll = (total_est_h - vp_h).max(0.0);
    let clamped_scroll = scroll_y.clamp(0.0, max_est_scroll);
    let overscan = 900.0;

    let raw_s_start = cum_y
        .partition_point(|&y| y < (clamped_scroll - overscan).max(0.0))
        .saturating_sub(1)
        .min(n - 1);
    let raw_s_end = cum_y
        .partition_point(|&y| y <= clamped_scroll + vp_h + overscan)
        .clamp((raw_s_start + 32).min(n), n);
    let s_start = (raw_s_start / CHUNK_SIZE) * CHUNK_SIZE;
    let s_end = (raw_s_end.div_ceil(CHUNK_SIZE) * CHUNK_SIZE).min(n);

    let scroll_center_idx = cum_y
        .partition_point(|&y| y < clamped_scroll)
        .saturating_sub(1)
        .min(n - 1);
    let f_idx = focused_vis_idx.unwrap_or(scroll_center_idx).min(n - 1);
    let f_chunk = (f_idx / CHUNK_SIZE) * CHUNK_SIZE;
    let f_start = f_chunk.saturating_sub(CHUNK_SIZE);
    let f_end = (f_chunk + CHUNK_SIZE * 3).min(n);

    let spacer_px = |a: usize, b: usize| -> f32 {
        if b > a {
            ((cum_y[b] - cum_y[a]) - CARD_SPACING).max(0.0)
        } else {
            0.0
        }
    };

    if f_start <= s_end + CHUNK_SIZE && s_start <= f_end + CHUNK_SIZE {
        let u_start = s_start.min(f_start);
        let u_end = s_end.max(f_end).min(n);
        VirtualStreamPlan {
            top_spacer_px: spacer_px(0, u_start),
            first_range: u_start..u_end,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: spacer_px(u_end, n),
        }
    } else {
        let (r1, r2) = if s_start < f_start {
            (s_start..s_end, f_start..f_end)
        } else {
            (f_start..f_end, s_start..s_end)
        };
        VirtualStreamPlan {
            top_spacer_px: spacer_px(0, r1.start),
            first_range: r1.clone(),
            middle_spacer_px: spacer_px(r1.end, r2.start),
            second_range: Some(r2.clone()),
            bottom_spacer_px: spacer_px(r2.end, n),
        }
    }
}

/// Route-specific loaded thread data and periodic auto-update state.
#[derive(Debug, Clone)]
pub struct ThreadSession {
    pub thread: Option<Thread>,
    pub is_dead: bool,
    pub auto_update_override: Option<bool>,
    pub last_refresh_at: std::time::Instant,
    pub is_auto_updating: bool,
    pub pending_target_post: Option<u64>,
}

impl Default for ThreadSession {
    fn default() -> Self {
        Self {
            thread: None,
            is_dead: false,
            auto_update_override: None,
            last_refresh_at: std::time::Instant::now(),
            is_auto_updating: false,
            pending_target_post: None,
        }
    }
}

/// Route-specific loaded board index page.
#[derive(Debug, Clone, Default)]
pub struct BoardSession {
    pub page: Option<IndexPage>,
}

/// Route-specific loaded catalog threads and active sort order.
#[derive(Debug, Clone, Default)]
pub struct CatalogSession {
    pub threads: Option<Vec<CatalogThread>>,
    pub sort: CatalogSort,
}

/// Route-specific archive browser records, board filter dropdown, and scan status.
#[derive(Debug, Clone, Default)]
pub struct ArchiveSession {
    pub threads: Option<Vec<ArchivedThreadRecord>>,
    pub boards: Vec<String>,
    pub full_media_only: bool,
    pub board_picker_open: bool,
    pub board_picker_idx: usize,
    pub is_scanning: bool,
    pub scan_status_message: Option<String>,
}

/// Route-specific merged chronological container stream and tracked child thread IDs.
#[derive(Debug, Clone, Default)]
pub struct ContainerMergedSession {
    pub posts: Vec<MergedPostItem>,
    pub thread_ids: Vec<u64>,
}

/// Mutually exclusive route-typed payload owned by a [`TabSession`].
#[derive(Debug, Clone, Default)]
pub enum RouteSession {
    #[default]
    Empty,
    Thread(ThreadSession),
    Board(BoardSession),
    Catalog(CatalogSession),
    Archive(ArchiveSession),
    ContainerMerged(ContainerMergedSession),
}

/// Toolkit-free per-tab domain session owning a route-typed [`RouteSession`], sibling [`PostDraft`],
/// focus & scroll metrics, recursive quote nesting (`nested_quotes`), inline media expansion
/// (`expanded_media`), and [`JumpList`].
#[derive(Debug, Clone)]
pub struct TabSession {
    pub route: RouteSession,
    pub draft: PostDraft,
    pub delete_confirm: Option<DeleteConfirmationState>,
    pub search_filter: String,
    pub view_mode: ThreadViewMode,
    pub expanded_media: Vec<NestedReplyPath>,
    pub zoomed_media: Vec<NestedReplyPath>,
    pub expanded_comments: Vec<u64>,
    pub nested_quotes: Vec<(NestedReplyPath, u64)>,
    pub focused_idx: usize,
    pub focused_nested_path: Option<NestedReplyPath>,
    pub unread_count: usize,
    pub scroll_y: f32,
    pub viewport_y: f32,
    pub viewport_height: f32,
    pub viewport_width: f32,
    pub content_height: f32,
    pub in_page_search_query: String,
    pub in_page_search_highlight: bool,
    pub pending_scroll_target: Option<u64>,
    pub pending_scroll_realign: Option<NavTarget>,
    pub suppress_next_scroll_focus_clamp: bool,
    pub pending_media_check_path: Option<NestedReplyPath>,
    pub pending_expand_check_path: Option<NestedReplyPath>,
    pub pending_collapse_check_path: Option<NestedReplyPath>,
    pub jump_list: JumpList,
    pub you_posts: HashMap<u64, String>,
    pub you_posts_loaded: bool,
    pub unread_you_count: usize,
    pub selected_posts: std::collections::BTreeSet<u64>,
    pub screenshot_status: Option<String>,
    pub screenshot_status_set_at: Option<std::time::Instant>,
    pub stream_index_cache: std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<StreamIndexData>>>>,
    pub visibility_cache: std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<StreamVisibilityCache>>>>,
}

impl Default for TabSession {
    fn default() -> Self {
        Self {
            route: RouteSession::Empty,
            draft: PostDraft::default(),
            delete_confirm: None,
            search_filter: String::new(),
            view_mode: ThreadViewMode::All,
            expanded_media: Vec::new(),
            zoomed_media: Vec::new(),
            expanded_comments: Vec::new(),
            nested_quotes: Vec::new(),
            focused_idx: 0,
            focused_nested_path: None,
            unread_count: 0,
            scroll_y: 0.0,
            viewport_y: 48.0,
            viewport_height: 700.0,
            viewport_width: 900.0,
            content_height: 1000.0,
            in_page_search_query: String::new(),
            in_page_search_highlight: false,
            pending_scroll_target: None,
            pending_scroll_realign: None,
            suppress_next_scroll_focus_clamp: false,
            pending_media_check_path: None,
            pending_expand_check_path: None,
            pending_collapse_check_path: None,
            jump_list: JumpList::default(),
            you_posts: HashMap::new(),
            you_posts_loaded: false,
            unread_you_count: 0,
            selected_posts: std::collections::BTreeSet::new(),
            screenshot_status: None,
            screenshot_status_set_at: None,
            stream_index_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
            visibility_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
        }
    }
}

impl TabSession {
    pub fn with_thread(thread: Thread) -> Self {
        Self {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(thread),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    pub fn with_board(page: IndexPage) -> Self {
        Self {
            route: RouteSession::Board(BoardSession { page: Some(page) }),
            ..Default::default()
        }
    }

    pub fn with_catalog(threads: Vec<CatalogThread>) -> Self {
        Self {
            route: RouteSession::Catalog(CatalogSession {
                threads: Some(threads),
                sort: CatalogSort::BumpOrder,
            }),
            ..Default::default()
        }
    }

    pub fn with_archive(threads: Vec<ArchivedThreadRecord>) -> Self {
        Self {
            route: RouteSession::Archive(ArchiveSession {
                threads: Some(threads),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    pub fn with_merged(posts: Vec<MergedPostItem>) -> Self {
        Self {
            route: RouteSession::ContainerMerged(ContainerMergedSession {
                posts,
                thread_ids: Vec::new(),
            }),
            ..Default::default()
        }
    }

    pub fn thread_session(&self) -> Option<&ThreadSession> {
        match &self.route {
            RouteSession::Thread(s) => Some(s),
            _ => None,
        }
    }

    pub fn thread_session_mut(&mut self) -> &mut ThreadSession {
        if !matches!(self.route, RouteSession::Thread(_)) {
            self.route = RouteSession::Thread(ThreadSession::default());
        }
        match &mut self.route {
            RouteSession::Thread(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn thread_data(&self) -> Option<&Thread> {
        self.thread_session().and_then(|s| s.thread.as_ref())
    }

    pub fn thread_data_mut(&mut self) -> Option<&mut Thread> {
        match &mut self.route {
            RouteSession::Thread(s) => s.thread.as_mut(),
            _ => None,
        }
    }

    pub fn set_thread_data(&mut self, thread: Option<Thread>) {
        self.thread_session_mut().thread = thread;
    }

    pub fn pending_target_post(&self) -> Option<u64> {
        self.thread_session().and_then(|s| s.pending_target_post)
    }

    pub fn set_pending_target_post(&mut self, post_no: Option<u64>) {
        self.thread_session_mut().pending_target_post = post_no;
    }

    pub fn take_pending_target_post(&mut self) -> Option<u64> {
        match &mut self.route {
            RouteSession::Thread(s) => s.pending_target_post.take(),
            _ => None,
        }
    }

    pub fn auto_update_override(&self) -> Option<bool> {
        self.thread_session().and_then(|s| s.auto_update_override)
    }

    pub fn set_auto_update_override(&mut self, val: Option<bool>) {
        self.thread_session_mut().auto_update_override = val;
    }

    pub fn is_auto_updating(&self) -> bool {
        self.thread_session().is_some_and(|s| s.is_auto_updating)
    }

    pub fn set_is_auto_updating(&mut self, val: bool) {
        self.thread_session_mut().is_auto_updating = val;
    }

    pub fn mark_dead(&mut self) {
        self.thread_session_mut().is_dead = true;
    }

    pub fn board_session(&self) -> Option<&BoardSession> {
        match &self.route {
            RouteSession::Board(s) => Some(s),
            _ => None,
        }
    }

    pub fn board_session_mut(&mut self) -> &mut BoardSession {
        if !matches!(self.route, RouteSession::Board(_)) {
            self.route = RouteSession::Board(BoardSession::default());
        }
        match &mut self.route {
            RouteSession::Board(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn board_data(&self) -> Option<&IndexPage> {
        self.board_session().and_then(|s| s.page.as_ref())
    }

    pub fn set_board_data(&mut self, page: Option<IndexPage>) {
        self.board_session_mut().page = page;
    }

    pub fn catalog_session(&self) -> Option<&CatalogSession> {
        match &self.route {
            RouteSession::Catalog(s) => Some(s),
            _ => None,
        }
    }

    pub fn catalog_session_mut(&mut self) -> &mut CatalogSession {
        if !matches!(self.route, RouteSession::Catalog(_)) {
            self.route = RouteSession::Catalog(CatalogSession::default());
        }
        match &mut self.route {
            RouteSession::Catalog(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn catalog_data(&self) -> Option<&[CatalogThread]> {
        self.catalog_session().and_then(|s| s.threads.as_deref())
    }

    pub fn set_catalog_data(&mut self, threads: Option<Vec<CatalogThread>>) {
        self.catalog_session_mut().threads = threads;
    }

    pub fn catalog_sort(&self) -> CatalogSort {
        self.catalog_session().map(|s| s.sort).unwrap_or_default()
    }

    pub fn set_catalog_sort(&mut self, sort: CatalogSort) {
        self.catalog_session_mut().sort = sort;
    }

    pub fn archive_session(&self) -> Option<&ArchiveSession> {
        match &self.route {
            RouteSession::Archive(s) => Some(s),
            _ => None,
        }
    }

    pub fn archive_session_mut(&mut self) -> &mut ArchiveSession {
        if !matches!(self.route, RouteSession::Archive(_)) {
            self.route = RouteSession::Archive(ArchiveSession::default());
        }
        match &mut self.route {
            RouteSession::Archive(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn archive_threads(&self) -> Option<&[ArchivedThreadRecord]> {
        self.archive_session().and_then(|s| s.threads.as_deref())
    }

    pub fn set_archive_threads(&mut self, threads: Option<Vec<ArchivedThreadRecord>>) {
        self.archive_session_mut().threads = threads;
    }

    pub fn archive_boards(&self) -> &[String] {
        self.archive_session()
            .map(|s| s.boards.as_slice())
            .unwrap_or(&[])
    }

    pub fn archive_full_media_only(&self) -> bool {
        self.archive_session().is_some_and(|s| s.full_media_only)
    }

    pub fn archive_board_picker_open(&self) -> bool {
        self.archive_session().is_some_and(|s| s.board_picker_open)
    }

    pub fn archive_board_picker_idx(&self) -> usize {
        self.archive_session().map(|s| s.board_picker_idx).unwrap_or(0)
    }

    pub fn is_scanning(&self) -> bool {
        self.archive_session().is_some_and(|s| s.is_scanning)
    }

    pub fn scan_status_message(&self) -> Option<&str> {
        self.archive_session()
            .and_then(|s| s.scan_status_message.as_deref())
    }

    pub fn merged_session(&self) -> Option<&ContainerMergedSession> {
        match &self.route {
            RouteSession::ContainerMerged(s) => Some(s),
            _ => None,
        }
    }

    pub fn merged_session_mut(&mut self) -> &mut ContainerMergedSession {
        if !matches!(self.route, RouteSession::ContainerMerged(_)) {
            self.route = RouteSession::ContainerMerged(ContainerMergedSession::default());
        }
        match &mut self.route {
            RouteSession::ContainerMerged(s) => s,
            _ => unreachable!(),
        }
    }

    pub fn merged_posts(&self) -> &[MergedPostItem] {
        self.merged_session()
            .map(|s| s.posts.as_slice())
            .unwrap_or(&[])
    }

    pub fn set_merged_posts(&mut self, posts: Vec<MergedPostItem>) {
        self.merged_session_mut().posts = posts;
    }

    pub fn merged_container_thread_ids(&self) -> &[u64] {
        self.merged_session()
            .map(|s| s.thread_ids.as_slice())
            .unwrap_or(&[])
    }

    pub fn clear_merged_container_thread_ids(&mut self) {
        if let RouteSession::ContainerMerged(s) = &mut self.route {
            s.thread_ids.clear();
        }
    }

    /// Returns a unified `PostStream` view when `tab_kind` is `TabKind::Thread` or `TabKind::Container`.
    pub fn post_stream<'a>(&'a self, tab_kind: &'a TabKind) -> Option<PostStream<'a>> {
        match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => self.thread_data().map(|thread| PostStream::SingleThread {
                board_code,
                thread_no: *thread_no,
                thread,
            }),
            TabKind::Container => {
                let posts = self.merged_posts();
                (!posts.is_empty()).then_some(PostStream::MergedContainer(posts))
            }
            _ => None,
        }
    }

    /// Returns a unified `PostStream` view using `default_board` when `thread_data` is loaded,
    /// or `merged_posts` when a container stream is loaded.
    pub fn post_stream_with_board<'a>(&'a self, default_board: &'a str) -> Option<PostStream<'a>> {
        if let Some(thread) = self.thread_data() {
            let thread_no = thread.op().map(|p| p.no).unwrap_or(0);
            Some(PostStream::SingleThread {
                board_code: default_board,
                thread_no,
                thread,
            })
        } else {
            let posts = self.merged_posts();
            (!posts.is_empty()).then_some(PostStream::MergedContainer(posts))
        }
    }

    /// Sets or clears the transient screenshot status banner and records its timestamp.
    pub fn set_screenshot_status(&mut self, status: Option<String>) {
        self.screenshot_status_set_at = status.as_ref().map(|_| std::time::Instant::now());
        self.screenshot_status = status;
    }

    /// Sets an in-progress screenshot status banner without starting the expiration timer.
    pub fn set_screenshot_in_progress_status(&mut self, status: String) {
        self.screenshot_status_set_at = None;
        self.screenshot_status = Some(status);
    }

    /// Clears `screenshot_status` if it has been visible for at least `max_age`.
    pub fn expire_screenshot_status_if_older_than(
        &mut self,
        now: std::time::Instant,
        max_age: std::time::Duration,
    ) -> bool {
        if self.screenshot_status.is_some()
            && self
                .screenshot_status_set_at
                .map(|t| now.saturating_duration_since(t) >= max_age)
                .unwrap_or(true)
        {
            self.screenshot_status = None;
            self.screenshot_status_set_at = None;
            true
        } else {
            false
        }
    }

    /// Returns true if this tab has been marked dead (404 Not Found), archived, or closed.
    pub fn is_dead(&self) -> bool {
        self.thread_session()
            .is_some_and(|s| s.is_dead || s.thread.as_ref().is_some_and(Thread::is_dead))
    }

    /// Returns `true` if periodic auto-updating is enabled for this thread tab.
    pub fn is_auto_update_enabled(&self, global_default: bool) -> bool {
        !self.is_dead() && self.auto_update_override().unwrap_or(global_default)
    }

    /// Toggles per-thread auto-updating (`u` or toolbar button) and resets the refresh timer when enabling.
    pub fn toggle_auto_update(&mut self, global_default: bool) -> bool {
        let ts = self.thread_session_mut();
        let next = !ts.auto_update_override.unwrap_or(global_default);
        ts.auto_update_override = Some(next);
        if next {
            ts.last_refresh_at = std::time::Instant::now();
        }
        next
    }

    /// Resets this thread's auto-update timer to `Instant::now()`.
    pub fn reset_refresh_timer(&mut self) {
        self.thread_session_mut().last_refresh_at = std::time::Instant::now();
    }

    /// Returns the remaining seconds until the next auto-update for this thread.
    pub fn remaining_auto_update_secs(
        &self,
        interval_secs: u64,
        now: std::time::Instant,
    ) -> u64 {
        let Some(ts) = self.thread_session() else {
            return interval_secs;
        };
        let elapsed = now.saturating_duration_since(ts.last_refresh_at).as_secs();
        interval_secs.saturating_sub(elapsed)
    }

    /// Returns `true` if this thread tab is eligible and due for a periodic auto-update at `now`.
    pub fn is_auto_update_due(
        &self,
        global_default: bool,
        interval_secs: u64,
        now: std::time::Instant,
    ) -> bool {
        let Some(ts) = self.thread_session() else {
            return false;
        };
        self.is_auto_update_enabled(global_default)
            && !ts.is_auto_updating
            && now.saturating_duration_since(ts.last_refresh_at)
                >= std::time::Duration::from_secs(interval_secs)
    }

    /// Recalculates remaining unread count based on current scroll position and focused post.
    pub fn update_unread_count(&mut self) -> usize {
        let total_posts = match self.thread_data() {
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
            self.unread_you_count = 0;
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

        self.recalculate_unread_you_count();
        self.unread_count
    }

    /// Returns a precomputed `StreamIndexData` (backlinks map, cleaned comments, local quotes,
    /// and post number index) for the active `Thread` or `Container` stream, rebuilding only
    /// when the stream's fingerprint changes.
    pub fn stream_index(&self) -> std::sync::Arc<StreamIndexData> {
        let Some(stream) = self.post_stream_with_board("") else {
            return std::sync::Arc::new(StreamIndexData::default());
        };
        let len = stream.len();
        if len == 0 {
            return std::sync::Arc::new(StreamIndexData::default());
        }
        let first_post = stream.get(0).map(|i| i.post);
        let last_post = stream.get(len - 1).map(|i| i.post);
        let first_no = first_post.map(|p| p.no).unwrap_or(0);
        let last_no = last_post.map(|p| p.no).unwrap_or(0);
        let com_sig = first_post
            .and_then(|p| p.com.as_ref().map(|c| c.len()))
            .unwrap_or(0)
            ^ last_post
                .and_then(|p| p.com.as_ref().map(|c| c.len().rotate_left(16)))
                .unwrap_or(0);
        let fp = (len, first_no, last_no, com_sig);

        if let Ok(guard) = self.stream_index_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
        {
            return std::sync::Arc::clone(cached);
        }

        let mut total_images = 0usize;
        let mut replies_map: HashMap<u64, Vec<u64>> = HashMap::with_capacity(len / 2);
        let mut clean_comments: HashMap<u64, String> = HashMap::with_capacity(len);
        let mut local_quotes_by_post: HashMap<u64, Vec<u64>> = HashMap::with_capacity(len / 2);
        let mut post_index_by_no: HashMap<u64, usize> = HashMap::with_capacity(len);

        for item in stream.iter() {
            let post = item.post;
            if post.has_file() {
                total_images += 1;
            }
            post_index_by_no.insert(post.no, item.index);
            for q in post.extract_reply_quotes() {
                replies_map.entry(q).or_default().push(post.no);
            }
            if let Some(clean) = post.clean_com() {
                let mut local_quotes = Vec::new();
                for word in clean.split_whitespace() {
                    if let Some(QuoteTarget::Local(q_no)) =
                        crate::model::api::post::parse_quote_target(word)
                        && !local_quotes.contains(&q_no)
                    {
                        local_quotes.push(q_no);
                    }
                }
                if !local_quotes.is_empty() {
                    local_quotes_by_post.insert(post.no, local_quotes);
                }
                clean_comments.insert(post.no, clean);
            }
        }

        let built = std::sync::Arc::new(StreamIndexData {
            fingerprint: fp,
            total_images,
            replies_map,
            clean_comments,
            local_quotes_by_post,
            post_index_by_no,
        });

        if let Ok(mut guard) = self.stream_index_cache.write() {
            *guard = Some(std::sync::Arc::clone(&built));
        }

        built
    }

    /// Returns the cached cleaned comment for `post` in the active stream (or cleans on demand if outside the stream).
    pub fn cached_clean_comment(&self, post: &Post) -> Option<String> {
        post.com.as_ref()?;
        if let Some(clean) = self.stream_index().clean_comments.get(&post.no) {
            return Some(clean.clone());
        }
        post.clean_com()
    }

    /// Returns a cached `StreamVisibilityCache` for the active `Thread` or `Container` stream,
    /// rebuilding only when the stream fingerprint, view mode, search filter, selected posts,
    /// `(You)` posts, or filter rules change.
    pub fn stream_visibility(
        &self,
        default_board: &str,
        filters: &[FilterRule],
    ) -> std::sync::Arc<StreamVisibilityCache> {
        let Some(stream) = self.post_stream_with_board(default_board) else {
            return std::sync::Arc::new(StreamVisibilityCache::default());
        };
        let idx_data = self.stream_index();
        let fp = idx_data.fingerprint;
        if fp.0 == 0 {
            return std::sync::Arc::new(StreamVisibilityCache::default());
        }

        use std::hash::{Hash, Hasher};
        let selected_sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.selected_posts.len().hash(&mut h);
            for &no in &self.selected_posts {
                no.hash(&mut h);
            }
            h.finish()
        };
        let you_sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.you_posts.len().hash(&mut h);
            let mut xor_keys = 0u64;
            for &no in self.you_posts.keys() {
                xor_keys ^= no.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
            xor_keys.hash(&mut h);
            h.finish()
        };
        let filters_sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            filters.len().hash(&mut h);
            for rule in filters {
                rule.is_string.hash(&mut h);
                rule.string_match.hash(&mut h);
                if let Some(ref re) = rule.regexp {
                    re.as_str().hash(&mut h);
                }
                rule.mask.hash(&mut h);
                rule.hide.hash(&mut h);
                rule.fields.hash(&mut h);
            }
            h.finish()
        };

        if let Ok(guard) = self.visibility_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
            && cached.board_code == default_board
            && cached.view_mode == self.view_mode
            && cached.search_filter == self.search_filter
            && cached.selected_sig == selected_sig
            && cached.you_sig == you_sig
            && cached.filters_sig == filters_sig
        {
            return std::sync::Arc::clone(cached);
        }

        let mut visible_indices = Vec::with_capacity(stream.len());
        let mut visible_you_reply_indices = Vec::new();
        let check_you = !self.you_posts.is_empty();

        for item in stream.iter() {
            if !self.is_post_visible_in_tab(item.post, item.board_code, filters) {
                continue;
            }
            visible_indices.push(item.index);
            if check_you && (self.is_you_post(item.post.no) || self.quotes_you_post(item.post)) {
                visible_you_reply_indices.push(item.index);
            }
        }

        let built = std::sync::Arc::new(StreamVisibilityCache {
            fingerprint: fp,
            board_code: default_board.to_string(),
            view_mode: self.view_mode,
            search_filter: self.search_filter.clone(),
            selected_sig,
            you_sig,
            filters_sig,
            visible_indices,
            visible_you_reply_indices,
        });

        if let Ok(mut guard) = self.visibility_cache.write() {
            *guard = Some(std::sync::Arc::clone(&built));
        }

        built
    }

    /// Keeps `PostFocus` (`self.focused_idx`) clamped inside the active scroll viewport
    /// (`[scroll_y, scroll_y + viewport_height]`) across `Thread`, `Container`, `Board`, and `Archive` views,
    /// delegating stream card height estimation to `estimate_fn`.
    pub fn clamp_focus_to_viewport_with_estimator(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        estimate_fn: impl Fn(&Self, &StreamPostRef<'_>, bool, &StreamIndexData) -> f32,
    ) -> bool {
        let mut raw_bounds: Vec<(usize, f32, f32)> = Vec::new();
        let mut raw_total_h = 0.0f32;

        if let Some(stream) = self.post_stream(tab_kind) {
            let is_container = matches!(tab_kind, TabKind::Container);
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            let vis = self.stream_visibility(default_board, filters);
            if self.view_mode == ThreadViewMode::Gallery {
                let cols =
                    (((self.viewport_width - 32.0).max(200.0) / 202.0).floor() as usize).max(1);
                for (vis_i, &orig_idx) in vis.visible_indices.iter().enumerate() {
                    let row_idx = vis_i / cols;
                    let top = 16.0 + (row_idx as f32) * 232.0;
                    let bottom = top + 220.0;
                    raw_bounds.push((orig_idx, top, bottom));
                }
                let total_rows = vis.visible_indices.len().div_ceil(cols);
                raw_total_h = (32.0 + (total_rows as f32) * 232.0).max(1.0);
            } else {
                let stream_index = self.stream_index();
                let mut cursor = 12.0f32;
                for &orig_idx in &vis.visible_indices {
                    let Some(item) = stream.get(orig_idx) else {
                        continue;
                    };
                    let h = estimate_fn(self, &item, is_container, &stream_index);
                    let top = cursor;
                    let bottom = cursor + h;
                    raw_bounds.push((item.index, top, bottom));
                    cursor = bottom + 12.0;
                }
                raw_total_h = cursor.max(1.0);
            }
        } else {
            match tab_kind {
                TabKind::View(ChanRoute::Board { board_code, .. }) => {
                    if let Some(index) = self.board_data() {
                        let mut cursor = 16.0f32;
                        for (idx, thread) in index.threads.iter().enumerate() {
                            if !is_thread_visible(thread, board_code, &self.search_filter, filters)
                            {
                                continue;
                            }
                            let h = 220.0 + (thread.replies().len() as f32) * 115.0;
                            let top = cursor;
                            let bottom = cursor + h;
                            raw_bounds.push((idx, top, bottom));
                            cursor = bottom + 16.0;
                        }
                        raw_total_h = cursor.max(1.0);
                    }
                }
                TabKind::View(ChanRoute::Archive { .. }) => {
                    if let Some(records) = self.archive_threads() {
                        let mut cursor = 12.0f32;
                        for (idx, record) in records.iter().enumerate() {
                            if !self.is_archive_record_visible_in_view(record) {
                                continue;
                            }
                            let h = if record.comment.as_ref().is_some_and(|c| !c.is_empty()) {
                                220.0
                            } else {
                                150.0
                            };
                            let top = cursor;
                            let bottom = cursor + h;
                            raw_bounds.push((idx, top, bottom));
                            cursor = bottom + 12.0;
                        }
                        raw_total_h = cursor.max(1.0);
                    }
                }
                _ => {}
            }
        }

        if raw_bounds.is_empty() {
            return false;
        }

        if (self.content_height - 1000.0).abs() < 1.0 && raw_total_h > 0.0 {
            self.content_height = raw_total_h;
        }

        let scale = if self.content_height > 0.0 && raw_total_h > 0.0 {
            (self.content_height / raw_total_h).clamp(0.2, 5.0)
        } else {
            1.0
        };

        let scaled_bounds: Vec<(usize, f32, f32)> = raw_bounds
            .into_iter()
            .map(|(idx, top, bottom)| (idx, top * scale, bottom * scale))
            .collect();

        let vp_top = self.scroll_y.max(0.0);
        let vp_h = self.viewport_height.max(200.0);
        let vp_bottom = vp_top + vp_h;
        let vp_center = 0.5 * (vp_top + vp_bottom);

        let is_substantially_visible = |top: f32, bottom: f32| -> bool {
            let card_h = (bottom - top).max(1.0);
            let overlap = (bottom.min(vp_bottom) - top.max(vp_top)).max(0.0);
            let min_overlap = (card_h.min(vp_h * 0.5) * 0.5).max(16.0).min(card_h);
            overlap >= min_overlap
        };

        let current_entry = scaled_bounds
            .iter()
            .copied()
            .find(|&(idx, _, _)| idx == self.focused_idx);

        let scrolled_down = if let Some((_, cur_top, cur_bottom)) = current_entry {
            if is_substantially_visible(cur_top, cur_bottom) {
                return false;
            }
            let cur_center = 0.5 * (cur_top + cur_bottom);
            cur_center < vp_center
        } else {
            true
        };

        let target_idx = if scrolled_down {
            scaled_bounds
                .iter()
                .find(|&&(_, top, bottom)| is_substantially_visible(top, bottom))
                .or_else(|| {
                    scaled_bounds
                        .iter()
                        .filter(|&&(_, top, bottom)| bottom > vp_top && top < vp_bottom)
                        .max_by(|a, b| {
                            let ov_a = (a.2.min(vp_bottom) - a.1.max(vp_top)).max(0.0);
                            let ov_b = (b.2.min(vp_bottom) - b.1.max(vp_top)).max(0.0);
                            ov_a.partial_cmp(&ov_b).unwrap_or(std::cmp::Ordering::Equal)
                        })
                })
                .or_else(|| {
                    if vp_top <= scaled_bounds[0].1 {
                        scaled_bounds.first()
                    } else {
                        scaled_bounds.last()
                    }
                })
                .map(|&(idx, _, _)| idx)
        } else {
            scaled_bounds
                .iter()
                .rfind(|&&(_, top, bottom)| is_substantially_visible(top, bottom))
                .or_else(|| {
                    scaled_bounds
                        .iter()
                        .rev()
                        .filter(|&&(_, top, bottom)| bottom > vp_top && top < vp_bottom)
                        .max_by(|a, b| {
                            let ov_a = (a.2.min(vp_bottom) - a.1.max(vp_top)).max(0.0);
                            let ov_b = (b.2.min(vp_bottom) - b.1.max(vp_top)).max(0.0);
                            ov_a.partial_cmp(&ov_b).unwrap_or(std::cmp::Ordering::Equal)
                        })
                })
                .or_else(|| {
                    if vp_bottom >= scaled_bounds[scaled_bounds.len() - 1].2 {
                        scaled_bounds.last()
                    } else {
                        scaled_bounds.first()
                    }
                })
                .map(|&(idx, _, _)| idx)
        };

        if let Some(new_idx) = target_idx
            && new_idx != self.focused_idx
        {
            self.focused_idx = new_idx;
            self.focused_nested_path = None;
            true
        } else {
            false
        }
    }

    /// Returns `true` if `post_no` is tracked as a `(You)` post in this tab session.
    pub fn is_you_post(&self, post_no: u64) -> bool {
        self.you_posts.contains_key(&post_no)
    }

    /// Returns `true` if `post` contains a local quote (`>>123456`) referencing any `(You)` post.
    pub fn quotes_you_post(&self, post: &Post) -> bool {
        if self.you_posts.is_empty() {
            return false;
        }
        if post.com.is_none() {
            return false;
        }
        let idx = self.stream_index();
        if idx.post_index_by_no.contains_key(&post.no) {
            return idx
                .local_quotes_by_post
                .get(&post.no)
                .is_some_and(|quotes| quotes.iter().any(|q_no| self.you_posts.contains_key(q_no)));
        }
        post.extract_quote_targets()
            .into_iter()
            .any(|target| matches!(target, QuoteTarget::Local(q_no) if self.you_posts.contains_key(&q_no)))
    }

    /// Recomputes `unread_you_count` among the currently unread posts at the tail of `thread_data`.
    pub fn recalculate_unread_you_count(&mut self) -> usize {
        if self.unread_count == 0 || self.you_posts.is_empty() {
            self.unread_you_count = 0;
            return 0;
        }
        let Some(thread) = self.thread_data() else {
            self.unread_you_count = 0;
            return 0;
        };
        let total = thread.posts.len();
        let start_idx = total.saturating_sub(self.unread_count);
        let mut count = 0;
        for post in &thread.posts[start_idx..] {
            if self.quotes_you_post(post) {
                count += 1;
            }
        }
        self.unread_you_count = count;
        count
    }

    /// Opens the Quick Reply / New Thread composer and appends `>>{post_no}` (plus optional quoted selection).
    pub fn quote_post_into_draft(
        &mut self,
        post_no: u64,
        selected_text: Option<&str>,
        default_name: &str,
    ) {
        self.quote_post_with_context_into_draft(post_no, "", 0, selected_text, default_name);
    }

    /// Context-aware post quoting into `self.draft`:
    /// - When the composer is closed OR has empty content (`comment.trim().is_empty()` and no file/clipboard attachment),
    ///   automatically sets `PostDestination::Reply { board_code, thread_no }` (when provided) and inserts `>>{post_no}`.
    /// - When the composer is already open with non-empty content, keeps `PostDestination` locked and inserts
    ///   `>>{post_no}` for same-board targets or `>>>/{post_board}/{post_no}` for cross-board targets.
    pub fn quote_post_with_context_into_draft(
        &mut self,
        post_no: u64,
        post_board: &str,
        post_thread_no: u64,
        selected_text: Option<&str>,
        default_name: &str,
    ) {
        let clean_board = post_board.trim_matches('/').to_string();
        let auto_set_destination = !self.draft.is_open || self.draft.is_content_empty();

        self.draft.is_open = true;
        self.draft.is_collapsed = false;
        self.draft.preview_mode = false;
        self.draft.captcha_focused = false;
        if self.draft.name.is_empty() && !default_name.trim().is_empty() {
            self.draft.name = default_name.to_string();
        }

        if auto_set_destination && !clean_board.is_empty() && post_thread_no > 0 {
            self.draft.set_destination(PostDestination::Reply {
                board_code: clean_board.clone(),
                thread_no: post_thread_no,
            });
        }

        let is_cross_board = !auto_set_destination
            && !clean_board.is_empty()
            && self
                .draft
                .destination
                .as_ref()
                .is_some_and(|dest| !dest.board_code().eq_ignore_ascii_case(&clean_board));

        let quote_line = if is_cross_board {
            format!(">>>/{}/{}", clean_board, post_no)
        } else {
            format!(">>{}", post_no)
        };
        if !self.draft.comment.is_empty() && !self.draft.comment.ends_with('\n') {
            self.draft.comment.push('\n');
        }
        if !self.draft.comment.ends_with(&format!("{}\n", quote_line)) {
            self.draft.comment.push_str(&quote_line);
            self.draft.comment.push('\n');
        }
        if let Some(sel) = selected_text {
            let trimmed = sel.trim();
            if !trimmed.is_empty() {
                for line in trimmed.lines() {
                    self.draft.comment.push_str("> ");
                    self.draft.comment.push_str(line.trim_end());
                    self.draft.comment.push('\n');
                }
            }
        }
    }

    /// Toggles the Quick Reply / New Thread composer open or closed, returning `true` if now open.
    pub fn toggle_quick_reply(&mut self, default_name: &str) -> bool {
        if self.draft.is_open && self.draft.is_collapsed {
            self.draft.is_collapsed = false;
            return true;
        }
        self.draft.is_open = !self.draft.is_open;
        self.draft.is_collapsed = false;
        if self.draft.is_open && self.draft.name.is_empty() && !default_name.trim().is_empty() {
            self.draft.name = default_name.to_string();
        }
        self.draft.is_open
    }

    /// Opens the inline post deletion confirmation bar for `post_no` if it is a `(You)` post.
    pub fn open_delete_confirmation(
        &mut self,
        post_no: u64,
        board_code: &str,
        has_file: bool,
        default_password: &str,
    ) {
        if !self.is_you_post(post_no) {
            return;
        }
        let pwd = self
            .you_posts
            .get(&post_no)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| default_password.to_string());
        self.delete_confirm = Some(DeleteConfirmationState {
            post_no,
            board_code: board_code.trim_matches('/').to_string(),
            has_file,
            password: pwd,
            is_deleting: false,
            error: None,
        });
    }

    /// Validates and transitions `self.delete_confirm` into `is_deleting = true`, returning the `DeletePostRequest`.
    pub fn prepare_delete_request(&mut self, image_only: bool) -> Option<DeletePostRequest> {
        let del = self.delete_confirm.as_mut()?;
        if del.is_deleting {
            return None;
        }
        del.is_deleting = true;
        del.error = None;
        Some(DeletePostRequest {
            board: del.board_code.clone(),
            post_no: del.post_no,
            password: del.password.clone(),
            image_only: image_only && del.has_file,
        })
    }

    /// Applies the result of a `mode=usrdel` post deletion to `delete_confirm`, `thread_data`, and `merged_posts`.
    /// Returns `true` if the deletion succeeded.
    pub fn apply_delete_outcome(
        &mut self,
        post_no: u64,
        image_only: bool,
        result: Result<(), String>,
    ) -> bool {
        match result {
            Ok(()) => {
                self.delete_confirm = None;
                match &mut self.route {
                    RouteSession::Thread(ts) => {
                        if let Some(ref mut thread) = ts.thread
                            && let Some(post) = thread.posts.iter_mut().find(|p| p.no == post_no)
                        {
                            if image_only {
                                post.filedeleted = Some(1);
                            } else {
                                post.deleted = Some(1);
                            }
                        }
                    }
                    RouteSession::ContainerMerged(ms) => {
                        if let Some(item) = ms.posts.iter_mut().find(|i| i.post.no == post_no) {
                            if image_only {
                                item.post.filedeleted = Some(1);
                            } else {
                                item.post.deleted = Some(1);
                            }
                        }
                    }
                    _ => {}
                }
                true
            }
            Err(err) => {
                if let Some(ref mut del) = self.delete_confirm {
                    del.is_deleting = false;
                    del.error = Some(err);
                }
                false
            }
        }
    }

    /// Applies the result of a post/thread submission to `you_posts` and `draft`.
    pub fn apply_submission_outcome(
        &mut self,
        result: Result<&PostSubmissionOutcome, String>,
        password: &str,
        is_pinned: bool,
    ) {
        match result {
            Ok(outcome) => {
                if outcome.post_no > 0 {
                    self.you_posts
                        .insert(outcome.post_no, password.to_string());
                }
                let stay_open = is_pinned || self.draft.keep_open;
                self.draft.clear_after_submit();
                self.draft.is_open = stay_open;
                self.draft.status_info = if outcome.post_no > 0 {
                    Some(format!("✓ Posted #{}!", outcome.post_no))
                } else {
                    Some("✓ Post submitted!".to_string())
                };
            }
            Err(err) => {
                self.draft.is_submitting = false;
                self.draft.status_error = Some(err);
            }
        }
    }

    /// Updates `you_posts`, clears `delete_confirm` if `post_no` was unmarked, and recalculates unread `(You)` counts.
    pub fn apply_you_post_toggle(&mut self, post_no: u64, is_you: bool, password: &str) {
        if is_you {
            self.you_posts.insert(post_no, password.to_string());
        } else {
            self.you_posts.remove(&post_no);
            if self
                .delete_confirm
                .as_ref()
                .map(|d| d.post_no == post_no)
                .unwrap_or(false)
            {
                self.delete_confirm = None;
            }
        }
        self.recalculate_unread_you_count();
    }

    /// Returns `true` if `record` is visible in the current `ArchiveView` (`archive_full_media_only` + `search_filter`).
    pub fn is_archive_record_visible_in_view(&self, record: &ArchivedThreadRecord) -> bool {
        is_archive_record_visible_with_options(
            record,
            &self.search_filter,
            self.archive_full_media_only(),
        )
    }

    fn stream_item_len(&self, tab_kind: &TabKind, filters: &[FilterRule]) -> usize {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream.len();
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { .. }) => self
                .board_data()
                .map(|index| index.threads.len())
                .unwrap_or(0),
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                self.visible_catalog_threads(board_code, filters).len()
            }
            TabKind::View(ChanRoute::Archive { .. }) => self
                .archive_threads()
                .map(|records| records.len())
                .unwrap_or(0),
            _ => 0,
        }
    }

    fn is_stream_item_visible(
        &self,
        idx: usize,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> bool {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream
                .get(idx)
                .is_some_and(|item| self.is_post_visible_in_tab(item.post, item.board_code, filters));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => self
                .board_data()
                .and_then(|index| index.threads.get(idx))
                .is_some_and(|t| is_thread_visible(t, board_code, &self.search_filter, filters)),
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                idx < self.visible_catalog_threads(board_code, filters).len()
            }
            TabKind::View(ChanRoute::Archive { .. }) => self
                .archive_threads()
                .and_then(|records| records.get(idx))
                .is_some_and(|r| self.is_archive_record_visible_in_view(r)),
            _ => false,
        }
    }

    fn stream_item_id_at(
        &self,
        idx: usize,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<u64> {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream.get(idx).map(|item| item.post.no);
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { .. }) => self
                .board_data()
                .and_then(|index| index.threads.get(idx))
                .and_then(|t| t.op())
                .map(|op| op.no),
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => self
                .visible_catalog_threads(board_code, filters)
                .get(idx)
                .map(|t| t.no),
            TabKind::View(ChanRoute::Archive { .. }) => self
                .archive_threads()
                .and_then(|records| records.get(idx))
                .map(|r| r.thread_no),
            _ => None,
        }
    }

    fn first_visible_stream_idx(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<usize> {
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container) {
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            return self
                .stream_visibility(default_board, filters)
                .visible_indices
                .first()
                .copied();
        }
        let len = self.stream_item_len(tab_kind, filters);
        (0..len).find(|&i| self.is_stream_item_visible(i, tab_kind, filters))
    }

    fn last_visible_stream_idx(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<usize> {
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container) {
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            return self
                .stream_visibility(default_board, filters)
                .visible_indices
                .last()
                .copied();
        }
        let len = self.stream_item_len(tab_kind, filters);
        (0..len).rfind(|&i| self.is_stream_item_visible(i, tab_kind, filters))
    }

    /// Looks up a post by its `post_no` together with its `(thread_no, board_code)` context
    /// across `Thread`, `Container`, `Board`, and `Archive` tabs.
    pub fn post_with_context_by_no(
        &self,
        tab_kind: &TabKind,
        post_no: u64,
    ) -> Option<(Post, u64, String)> {
        if let Some(stream) = self.post_stream(tab_kind) {
            let item = stream.find_by_no(post_no)?;
            return Some((item.post.clone(), item.thread_no, item.board_code.to_string()));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let index = self.board_data()?;
                index.threads.iter().find_map(|t| {
                    let op_no = t.op().map(|o| o.no).unwrap_or(post_no);
                    t.posts
                        .iter()
                        .find(|p| p.no == post_no)
                        .map(|p| (p.clone(), op_no, board_code.clone()))
                })
            }
            TabKind::View(ChanRoute::Archive { .. }) => {
                let records = self.archive_threads()?;
                let record = records.iter().find(|r| r.thread_no == post_no)?;
                Some((record.to_op_post(), record.thread_no, record.board.clone()))
            }
            _ => None,
        }
    }

    /// Returns `true` if `post` is visible under the specified `mode`, taking `self.selected_posts`,
    /// `self.search_filter`, and `filters` into account.
    pub fn is_post_visible_with_mode(
        &self,
        post: &Post,
        board_code: &str,
        mode: ThreadViewMode,
        filters: &[FilterRule],
    ) -> bool {
        if mode == ThreadViewMode::SelectedOnly && !self.selected_posts.contains(&post.no) {
            return false;
        }
        is_post_visible(post, board_code, mode, &self.search_filter, filters)
    }

    /// Returns `true` if `post` is visible in this tab's active `view_mode`.
    pub fn is_post_visible_in_tab(
        &self,
        post: &Post,
        board_code: &str,
        filters: &[FilterRule],
    ) -> bool {
        self.is_post_visible_with_mode(post, board_code, self.view_mode, filters)
    }

    /// Resolves the currently focused post (preferring `focused_nested_path` when inside an inline
    /// nested reply, otherwise `focused_idx` with fallback to the first visible post) along with its
    /// `(thread_no, board_code)` context across all 5 `TabKind` views.
    pub fn focused_post_with_context(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Post, u64, String)> {
        if let Some(stream) = self.post_stream(tab_kind) {
            let item = if let Some(ref nested_path) = self.focused_nested_path
                && let Some(&target_no) = nested_path.last()
            {
                stream.find_by_no(target_no)?
            } else {
                stream
                    .get(self.focused_idx)
                    .filter(|i| self.is_post_visible_in_tab(i.post, i.board_code, filters))
                    .or_else(|| {
                        stream
                            .iter()
                            .find(|i| self.is_post_visible_in_tab(i.post, i.board_code, filters))
                    })?
            };
            return Some((item.post.clone(), item.thread_no, item.board_code.to_string()));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let index = self.board_data()?;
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
                let post = if let Some(ref nested_path) = self.focused_nested_path
                    && let Some(&target_no) = nested_path.last()
                {
                    thread.posts.iter().find(|p| p.no == target_no).unwrap_or(op)
                } else {
                    op
                };
                Some((post.clone(), op.no, board_code.clone()))
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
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
            TabKind::View(ChanRoute::Archive { .. }) => {
                let records = self.archive_threads()?;
                let full_only = self.archive_full_media_only();
                let is_vis = |r: &ArchivedThreadRecord| {
                    (!full_only || r.is_fully_archived)
                        && is_archive_record_visible(r, &self.search_filter)
                };
                let record = records
                    .get(self.focused_idx)
                    .filter(|r| is_vis(r))
                    .or_else(|| records.iter().find(|r| is_vis(r)))?;
                Some((record.to_op_post(), record.thread_no, record.board.clone()))
            }
            _ => None,
        }
    }

    /// Returns `true` when `path` refers to the currently focused ("selected") post or
    /// nested/preview reply in `tab_kind`.
    pub fn is_focused_media_path(
        &self,
        tab_kind: &TabKind,
        path: &[u64],
        filters: &[FilterRule],
    ) -> bool {
        if path.is_empty() {
            return false;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            if let Some(ref nested_path) = self.focused_nested_path {
                return path == nested_path.as_slice()
                    || (path.len() == 1 && nested_path.last() == path.first());
            }
            return path.len() == 1
                && self
                    .focused_post_with_context(tab_kind, filters)
                    .is_some_and(|(p, _, _)| p.no == path[0]);
        }
        if let Some(ref nested_path) = self.focused_nested_path {
            return path == nested_path.as_slice();
        }
        path.len() == 1
            && self
                .focused_post_with_context(tab_kind, filters)
                .is_some_and(|(p, _, _)| p.no == path[0])
    }

    /// Returns `true` when `path` is currently in `expanded_media`.
    pub fn is_media_path_expanded(&self, path: &[u64]) -> bool {
        self.expanded_media.iter().any(|p| p.as_slice() == path)
    }

    /// Extracts the cleaned comment text of the currently focused item across all 5 `TabKind` views.
    pub fn focused_text_for_copy(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<String> {
        if let TabKind::View(ChanRoute::Catalog { board_code, .. }) = tab_kind {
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

    /// Returns `true` if this tab session has any pending post-render layout/scroll check queued.
    pub fn has_pending_frame_request(&self) -> bool {
        self.pending_scroll_target.is_some()
            || self.pending_media_check_path.is_some()
            || self.pending_expand_check_path.is_some()
            || self.pending_collapse_check_path.is_some()
    }

    /// Takes the highest-priority pending post-render frame request (`ScrollToPost`, `CheckExpandedMedia`, `CheckExpandedCard`, or `CheckCollapsedCard`).
    pub fn take_pending_frame_request(&mut self) -> Option<PendingFrameRequest> {
        if let Some(target_no) = self.pending_scroll_target.take() {
            Some(PendingFrameRequest::ScrollToPost(target_no))
        } else if let Some(path) = self.pending_media_check_path.take() {
            Some(PendingFrameRequest::CheckExpandedMedia(path))
        } else if let Some(path) = self.pending_expand_check_path.take() {
            Some(PendingFrameRequest::CheckExpandedCard(path))
        } else {
            self.pending_collapse_check_path
                .take()
                .map(PendingFrameRequest::CheckCollapsedCard)
        }
    }

    /// Returns the list of board options in the Archive board picker (`"All"` followed by `archive_boards`).
    pub fn archive_board_picker_options(&self) -> Vec<String> {
        let mut options = vec!["All".to_string()];
        for b in self.archive_boards() {
            options.push(b.clone());
        }
        options
    }

    /// Toggles the Archive board picker dropdown and aligns `archive_board_picker_idx` with `current_board`.
    pub fn toggle_archive_board_picker(&mut self, current_board: Option<&str>) {
        let next_open = !self.archive_board_picker_open();
        let options = self.archive_board_picker_options();
        let s = self.archive_session_mut();
        s.board_picker_open = next_open;
        if next_open {
            s.board_picker_idx = current_board
                .and_then(|b| options.iter().position(|opt| opt == b))
                .unwrap_or(0);
        }
    }

    /// Returns the currently highlighted board in the Archive board picker (`None` for `"All"`).
    pub fn selected_archive_board_choice(&self) -> Option<String> {
        let options = self.archive_board_picker_options();
        let choice = options
            .get(self.archive_board_picker_idx())
            .cloned()
            .unwrap_or_else(|| "All".to_string());
        if choice == "All" {
            None
        } else {
            Some(choice)
        }
    }

    /// Resolves the `(board_code, thread_no, subject)` of the focused thread item in `Board`, `Catalog`, or `Archive` views.
    pub fn resolve_open_thread_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(String, u64, String)> {
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let index = self.board_data()?;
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
                let subject = op
                    .clean_sub()
                    .or_else(|| op.clean_com())
                    .unwrap_or_else(|| format!("Thread #{}", op.no));
                Some((board_code.clone(), op.no, subject))
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                let visible = self.visible_catalog_threads(board_code, filters);
                let ct = visible.get(self.focused_idx).or_else(|| visible.first())?;
                let subject = {
                    let s = ct.clean_sub();
                    if !s.is_empty() {
                        s.to_string()
                    } else {
                        let c = ct.clean_com();
                        if !c.is_empty() {
                            c.to_string()
                        } else {
                            format!("Thread #{}", ct.no)
                        }
                    }
                };
                Some((board_code.clone(), ct.no, subject))
            }
            TabKind::View(ChanRoute::Archive { .. }) => {
                let records = self.archive_threads()?;
                let full_only = self.archive_full_media_only();
                let is_vis = |r: &ArchivedThreadRecord| {
                    (!full_only || r.is_fully_archived)
                        && is_archive_record_visible(r, &self.search_filter)
                };
                let record = records
                    .get(self.focused_idx)
                    .filter(|r| is_vis(r))
                    .or_else(|| records.iter().find(|r| is_vis(r)))?;
                let subject = record
                    .subject
                    .clone()
                    .or_else(|| {
                        record
                            .comment
                            .as_deref()
                            .map(crate::model::api::clean_html_comment)
                    })
                    .unwrap_or_else(|| format!("Thread #{}", record.thread_no));
                Some((record.board.clone(), record.thread_no, subject))
            }
            _ => None,
        }
    }

    /// Activates the currently focused item (`Enter`/`o`) across all 5 `TabKind` views,
    /// including the Archive board picker, thread opening, and root/nested media toggling.
    pub fn activate_selected(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> SelectionAction {
        if matches!(tab_kind, TabKind::View(ChanRoute::Archive { .. }))
            && self.archive_board_picker_open()
        {
            let choice = self.selected_archive_board_choice();
            if let RouteSession::Archive(s) = &mut self.route {
                s.board_picker_open = false;
            }
            return SelectionAction::SelectArchiveBoard(choice);
        }

        match tab_kind {
            TabKind::View(ChanRoute::Board { .. }) | TabKind::View(ChanRoute::Catalog { .. }) | TabKind::View(ChanRoute::Archive { .. }) => {
                if let Some((board_code, thread_no, subject)) =
                    self.resolve_open_thread_target(tab_kind, filters)
                {
                    SelectionAction::OpenThread {
                        board_code,
                        thread_no,
                        subject,
                    }
                } else {
                    SelectionAction::None
                }
            }
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container => {
                let target_path = if let Some(ref path) = self.focused_nested_path {
                    Some(path.clone())
                } else {
                    self.focused_post_with_context(tab_kind, filters)
                        .map(|(p, _, _)| vec![p.no])
                };
                if let Some(path) = target_path {
                    SelectionAction::MediaToggled(
                        self.toggle_media_at_path(tab_kind, path, filters, true),
                    )
                } else {
                    SelectionAction::None
                }
            }
            _ => SelectionAction::None,
        }
    }

    /// Resolves the external media viewer or container origin-thread jump action (`O`) for the focused item.
    pub fn activate_external_or_origin(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> ExternalAction {
        let Some((post, thread_no, board_code)) = self.focused_post_with_context(tab_kind, filters)
        else {
            return ExternalAction::None;
        };
        if post.has_file() {
            ExternalAction::OpenMedia {
                post,
                thread_no,
                board_code,
            }
        } else if matches!(tab_kind, TabKind::Container) {
            ExternalAction::VisitOriginThread {
                board_code,
                thread_no,
                post_no: post.no,
            }
        } else {
            ExternalAction::None
        }
    }

    /// Dismisses high-priority per-tab modal/dropdown overlays (`delete_confirm`, `archive_board_picker_open`).
    /// Returns `true` if a modal/dropdown overlay was dismissed.
    pub fn dismiss_modal_overlay(&mut self) -> bool {
        if self.delete_confirm.is_some() {
            self.delete_confirm = None;
            return true;
        }
        if let RouteSession::Archive(s) = &mut self.route
            && s.board_picker_open
        {
            s.board_picker_open = false;
            return true;
        }
        false
    }

    /// Clears active per-tab view overlays (`in_page_search_highlight`, `screenshot_status`,
    /// `selected_posts`, or `expanded_media`/`expanded_comments`/`view_mode` in priority order) on `Escape`.
    pub fn clear_active_overlays(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        was_search_open: bool,
    ) {
        if let RouteSession::Archive(s) = &mut self.route {
            s.board_picker_open = false;
        }
        self.in_page_search_highlight = false;
        self.screenshot_status = None;
        if was_search_open {
            return;
        }
        if !self.selected_posts.is_empty() {
            self.clear_post_selection();
            return;
        }
        let focus_expanded_comment = if self.expanded_comments.is_empty() {
            None
        } else {
            self.focused_post_with_context(tab_kind, filters)
                .map(|(p, _, _)| p.no)
                .filter(|no| self.expanded_comments.contains(no))
                .or_else(|| self.expanded_comments.last().copied())
        };
        if !self.expanded_media.is_empty()
            && focus_expanded_comment.is_none()
            && let Some((post, _, _)) = self.focused_post_with_context(tab_kind, filters)
        {
            self.pending_media_check_path = Some(vec![post.no]);
        }
        self.expanded_media.clear();
        self.zoomed_media.clear();
        self.expanded_comments.clear();
        if let Some(no) = focus_expanded_comment {
            self.pending_collapse_check_path = Some(vec![no]);
        }
        if self.view_mode != ThreadViewMode::All {
            self.view_mode = ThreadViewMode::All;
        }
    }

    /// Returns `true` if `post_no` is currently marked in `selected_posts` (`PostSelection`).
    pub fn is_post_selected(&self, post_no: u64) -> bool {
        self.selected_posts.contains(&post_no)
    }

    /// Toggles `post_no` in `selected_posts` (`PostSelection`), returning `true` if now selected.
    pub fn toggle_post_selection(&mut self, post_no: u64) -> bool {
        if self.selected_posts.contains(&post_no) {
            self.selected_posts.remove(&post_no);
            false
        } else {
            self.selected_posts.insert(post_no);
            true
        }
    }

    /// Clears all marked posts in `selected_posts` (`PostSelection`).
    pub fn clear_post_selection(&mut self) {
        self.selected_posts.clear();
        if self.view_mode == ThreadViewMode::SelectedOnly {
            self.view_mode = ThreadViewMode::All;
        }
    }

    /// Toggles `PostSelection` for the currently focused root post in `Thread` or `Container` views.
    /// Returns `Some((post_no, is_now_selected))` when a post was toggled.
    pub fn toggle_focused_post_selection(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(u64, bool)> {
        if !matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container) {
            return None;
        }
        let root_no = if let Some(first) = self.focused_nested_path.as_ref().and_then(|p| p.first()) {
            *first
        } else {
            self.focused_post_with_context(tab_kind, filters)?.0.no
        };
        let selected = self.toggle_post_selection(root_no);
        Some((root_no, selected))
    }

    /// Resolves the ordered list of post numbers, target thread metadata, and output filename
    /// for a `PostScreenshot` in `Thread` or `Container` views using `ScreenshotFilenameConfig::default()`.
    pub fn resolve_screenshot_request(
        &self,
        tab_kind: &TabKind,
        tab_title: &str,
        filters: &[FilterRule],
        scope: ScreenshotScope,
    ) -> Option<ScreenshotPlan> {
        self.resolve_screenshot_request_with_config(
            tab_kind,
            tab_title,
            filters,
            scope,
            &ScreenshotFilenameConfig::default(),
        )
    }

    /// Resolves the ordered list of post numbers, target thread metadata, and output filename
    /// for a `PostScreenshot` in `Thread` or `Container` views using the specified `filename_config`.
    pub fn resolve_screenshot_request_with_config(
        &self,
        tab_kind: &TabKind,
        tab_title: &str,
        filters: &[FilterRule],
        scope: ScreenshotScope,
        filename_config: &ScreenshotFilenameConfig,
    ) -> Option<ScreenshotPlan> {
        let stream = self.post_stream(tab_kind)?;
        let visible_items: Vec<(u64, String, u64)> = stream
            .iter()
            .filter(|item| self.is_post_visible_in_tab(item.post, item.board_code, filters))
            .map(|item| (item.post.no, item.board_code.to_string(), item.thread_no))
            .collect();

        if visible_items.is_empty() {
            return None;
        }

        let captured: Vec<(u64, String, u64)> = match scope {
            ScreenshotScope::EntireThread => visible_items,
            ScreenshotScope::SelectedOrFocused => {
                if !self.selected_posts.is_empty() {
                    let selected: Vec<_> = visible_items
                        .iter()
                        .filter(|(no, _, _)| self.selected_posts.contains(no))
                        .cloned()
                        .collect();
                    if !selected.is_empty() {
                        selected
                    } else {
                        return None;
                    }
                } else {
                    let root_no = if let Some(&first) =
                        self.focused_nested_path.as_ref().and_then(|p| p.first())
                    {
                        first
                    } else {
                        self.focused_post_with_context(tab_kind, filters)?.0.no
                    };
                    visible_items
                        .into_iter()
                        .find(|(no, _, _)| *no == root_no)
                        .map(|item| vec![item])?
                }
            }
        };

        let post_nos: Vec<u64> = captured.iter().map(|(no, _, _)| *no).collect();
        let first_thread = (&captured[0].1, captured[0].2);
        let all_same_thread = captured
            .iter()
            .all(|(_, b, t)| b == first_thread.0 && *t == first_thread.1);

        let single_thread = match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((board_code.clone(), *thread_no)),
            TabKind::Container => {
                if all_same_thread {
                    Some((first_thread.0.clone(), first_thread.1))
                } else {
                    None
                }
            }
            _ => None,
        };

        let filename = filename_config.format_filename(
            single_thread.as_ref(),
            tab_title,
            scope,
            &post_nos,
            self.view_mode,
        );

        Some(ScreenshotPlan {
            post_nos,
            single_thread,
            filename,
            view_mode: self.view_mode,
        })
    }

    /// Constructs a `TabSession`, `TabKind::Thread`, and resolved `ScreenshotPlan` from CLI screenshot arguments.
    pub fn from_cli_screenshot_request(
        board: &str,
        thread_no: u64,
        thread: Thread,
        posts: &[u64],
        mode: ThreadViewMode,
        expand_images: bool,
        width: f32,
    ) -> Result<(Self, TabKind, ScreenshotPlan), String> {
        Self::from_cli_screenshot_request_with_config(
            board,
            thread_no,
            thread,
            posts,
            mode,
            expand_images,
            width,
            &ScreenshotFilenameConfig::default(),
        )
    }

    /// Constructs a `TabSession`, `TabKind::Thread`, and resolved `ScreenshotPlan` from CLI screenshot arguments
    /// using the provided `filename_config`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_cli_screenshot_request_with_config(
        board: &str,
        thread_no: u64,
        thread: Thread,
        posts: &[u64],
        mode: ThreadViewMode,
        expand_images: bool,
        width: f32,
        filename_config: &ScreenshotFilenameConfig,
    ) -> Result<(Self, TabKind, ScreenshotPlan), String> {
        let mut session = Self {
            view_mode: mode,
            viewport_width: width,
            viewport_height: 900.0,
            ..Default::default()
        };
        let tab_kind = TabKind::View(ChanRoute::Thread {
            board_code: board.to_string(),
            thread_no,
            title: String::new(),
            site: "4chan".to_string(),
        });

        if expand_images {
            for p in &thread.posts {
                if p.has_file() && !p.is_video() {
                    session.expanded_media.push(vec![p.no]);
                }
            }
        }

        session.set_thread_data(Some(thread));

        let scope = if !posts.is_empty() {
            for &no in posts {
                session.selected_posts.insert(no);
            }
            ScreenshotScope::SelectedOrFocused
        } else {
            ScreenshotScope::EntireThread
        };

        let plan = session
            .resolve_screenshot_request_with_config(&tab_kind, "", &[], scope, filename_config)
            .ok_or_else(|| "No matching posts found in thread for screenshot".to_string())?;

        Ok((session, tab_kind, plan))
    }

    /// Returns the posts included in `plan` (and any nested quoted posts under them) that have media attachments.
    pub fn required_media_posts(&self, tab_kind: &TabKind, plan: &ScreenshotPlan) -> Vec<Post> {
        let Some(stream) = self.post_stream(tab_kind) else {
            return Vec::new();
        };
        stream
            .iter()
            .filter(|item| plan.post_nos.contains(&item.post.no) && item.post.has_file())
            .map(|item| item.post.clone())
            .collect()
    }

    /// Annotates local quotes referencing `(You)` posts in `clean` comment text.
    pub fn annotate_clean_com(&self, clean: String) -> String {
        if self.you_posts.is_empty() {
            clean
        } else {
            crate::model::api::annotate_you_quotes(&clean, &self.you_posts)
        }
    }

    /// Returns the cleaned and `(You)`-annotated comment string for `post_no` across any loaded data in this tab.
    pub fn clean_comment_for_post(&self, tab_kind: Option<&TabKind>, post_no: u64) -> String {
        if let Some(clean) = self.stream_index().clean_comments.get(&post_no) {
            return self.annotate_clean_com(clean.clone());
        }
        if let Some(kind) = tab_kind
            && let Some((p, _, _)) = self.post_with_context_by_no(kind, post_no)
            && let Some(clean) = p.clean_com()
        {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self
            .thread_data()
            .and_then(|t| t.find_post(post_no))
            .and_then(|p| p.clean_com())
        {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self
            .merged_posts()
            .iter()
            .find(|i| i.post.no == post_no)
            .and_then(|i| i.post.clean_com())
        {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self.board_data().and_then(|index| {
            index.threads.iter().find_map(|t| {
                t.posts
                    .iter()
                    .find(|p| p.no == post_no)
                    .and_then(|p| p.clean_com())
            })
        }) {
            return self.annotate_clean_com(clean);
        }
        if let Some(clean) = self.catalog_data().and_then(|catalog| {
            catalog
                .iter()
                .find(|t| t.no == post_no)
                .and_then(|t| t.com.as_deref())
                .map(crate::model::api::clean_html_comment)
        }) {
            return clean;
        }
        if let Some(clean) = self.archive_threads().and_then(|threads| {
            threads
                .iter()
                .find(|t| t.thread_no == post_no)
                .and_then(|t| t.to_op_post().clean_com())
        }) {
            return self.annotate_clean_com(clean);
        }
        String::new()
    }

    /// Collects the initial window of `(path, annotated_comment)` pairs to hydrate when a tab loads or switches.
    pub fn collect_initial_comment_texts(&self) -> Vec<(NestedReplyPath, String)> {
        let mut out = Vec::new();
        if let Some(stream) = self.post_stream_with_board("") {
            let idx_cache = self.stream_index();
            let total = stream.len();
            let (start, end) = if total <= 80 {
                (0, total)
            } else {
                let s = self.focused_idx.saturating_sub(8);
                let e = (self.focused_idx + 20).min(total);
                (s, e)
            };
            for idx in start..end {
                if let Some(item) = stream.get(idx)
                    && let Some(clean) = idx_cache
                        .clean_comments
                        .get(&item.post.no)
                        .cloned()
                        .or_else(|| item.post.clean_com())
                {
                    out.push((vec![item.post.no], self.annotate_clean_com(clean)));
                }
            }
            for (parent_path, quoted_no) in &self.nested_quotes {
                let mut child_path = parent_path.clone();
                child_path.push(*quoted_no);
                if let Some(clean) = idx_cache
                    .clean_comments
                    .get(quoted_no)
                    .cloned()
                    .or_else(|| stream.find_by_no(*quoted_no).and_then(|i| i.post.clean_com()))
                {
                    out.push((child_path, self.annotate_clean_com(clean)));
                }
            }
        }
        if let Some(index) = self.board_data() {
            for thread in &index.threads {
                if let Some(op) = thread.op()
                    && let Some(clean) = op.clean_com()
                {
                    out.push((vec![op.no], self.annotate_clean_com(clean)));
                }
                for reply in thread.replies() {
                    if let Some(clean) = reply.clean_com() {
                        out.push((vec![reply.no], self.annotate_clean_com(clean)));
                    }
                }
            }
        }
        if let Some(catalog) = self.catalog_data() {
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
                    out.push((vec![thread.no], crate::model::api::clean_html_comment(com)));
                }
            }
        }
        if let Some(records) = self.archive_threads() {
            let total = records.len();
            let (start, end) = if total <= 80 {
                (0, total)
            } else {
                let s = self.focused_idx.saturating_sub(12);
                let e = (self.focused_idx + 36).min(total);
                (s, e)
            };
            for record in &records[start..end] {
                if let Some(ref com) = record.comment {
                    out.push((
                        vec![record.thread_no],
                        crate::model::api::clean_html_comment(com),
                    ));
                }
            }
        }
        out
    }

    /// Collects `(path, annotated_comment)` pairs in a window around `idx` where `has_key` returns `false`.
    pub fn collect_comment_texts_around_index(
        &self,
        idx: usize,
        mut has_key: impl FnMut(&NestedReplyPath) -> bool,
    ) -> Vec<(NestedReplyPath, String)> {
        let mut out = Vec::new();
        if let Some(stream) = self.post_stream_with_board("") {
            let idx_cache = self.stream_index();
            let total = stream.len();
            let s = idx.saturating_sub(48);
            let e = (idx + 48).min(total);
            for i in s..e {
                if let Some(item) = stream.get(i) {
                    let key = vec![item.post.no];
                    if !has_key(&key)
                        && let Some(clean) = idx_cache
                            .clean_comments
                            .get(&item.post.no)
                            .cloned()
                            .or_else(|| item.post.clean_com())
                    {
                        out.push((key, self.annotate_clean_com(clean)));
                    }
                }
            }
        }
        if let Some(index) = self.board_data()
            && let Some(thread) = index.threads.get(idx)
        {
            if let Some(op) = thread.op() {
                let key = vec![op.no];
                if !has_key(&key)
                    && let Some(clean) = op.clean_com()
                {
                    out.push((key, self.annotate_clean_com(clean)));
                }
            }
            for reply in thread.replies() {
                let key = vec![reply.no];
                if !has_key(&key)
                    && let Some(clean) = reply.clean_com()
                {
                    out.push((key, self.annotate_clean_com(clean)));
                }
            }
        }
        if let Some(catalog) = self.catalog_data()
            && let Some(thread) = catalog.get(idx)
        {
            let key = vec![thread.no];
            if !has_key(&key)
                && let Some(ref com) = thread.com
            {
                out.push((key, crate::model::api::clean_html_comment(com)));
            }
        }
        if let Some(records) = self.archive_threads() {
            let total = records.len();
            let s = idx.saturating_sub(32);
            let e = (idx + 32).min(total);
            for record in &records[s..e] {
                let key = vec![record.thread_no];
                if !has_key(&key)
                    && let Some(ref com) = record.comment
                {
                    out.push((key, crate::model::api::clean_html_comment(com)));
                }
            }
        }
        out
    }

    /// Collects `(path, annotated_comment)` pairs around the active scroll viewport ratio where `has_key` returns `false`.
    pub fn collect_comment_texts_for_scroll(
        &self,
        mut has_key: impl FnMut(&NestedReplyPath) -> bool,
    ) -> Vec<(NestedReplyPath, String)> {
        if self.content_height <= 0.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let max_scroll = (self.content_height - self.viewport_height).max(1.0);
        let ratio = (self.scroll_y / max_scroll).clamp(0.0, 1.0);
        if let Some(stream) = self.post_stream_with_board("") {
            let total = stream.len();
            if total > 80 {
                let idx_cache = self.stream_index();
                let center = ((total as f32) * ratio) as usize;
                let s = center.saturating_sub(24);
                let e = (center + 28).min(total);
                for i in s..e {
                    if let Some(item) = stream.get(i) {
                        let key = vec![item.post.no];
                        if !has_key(&key)
                            && let Some(clean) = idx_cache
                                .clean_comments
                                .get(&item.post.no)
                                .cloned()
                                .or_else(|| item.post.clean_com())
                        {
                            out.push((key, self.annotate_clean_com(clean)));
                        }
                    }
                }
            }
        }
        if let Some(records) = self.archive_threads() {
            let total = records.len();
            if total > 80 {
                let center = ((total as f32) * ratio) as usize;
                let s = center.saturating_sub(24);
                let e = (center + 28).min(total);
                for record in &records[s..e] {
                    let key = vec![record.thread_no];
                    if !has_key(&key)
                        && let Some(ref com) = record.comment
                    {
                        out.push((key, crate::model::api::clean_html_comment(com)));
                    }
                }
            }
        }
        out
    }

    /// Updates `focused_idx` and `focused_nested_path` when a post comment buffer at `path` is clicked.
    pub fn focus_comment_path(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: &NestedReplyPath,
        post_no: u64,
    ) {
        if let Some(&top_no) = path.first() {
            if let Some(idx) = self
                .post_stream_with_board("")
                .and_then(|stream| stream.position_by_no(top_no))
            {
                self.focused_idx = idx;
            } else if let Some(index) = self.board_data() {
                if let Some((idx, is_reply, op_no)) =
                    index.threads.iter().enumerate().find_map(|(i, t)| {
                        let op_no = t.op()?.no;
                        if op_no == top_no {
                            Some((i, false, op_no))
                        } else if t.replies().iter().any(|r| r.no == top_no) {
                            Some((i, true, op_no))
                        } else {
                            None
                        }
                    })
                {
                    self.focused_idx = idx;
                    if is_reply {
                        self.focused_nested_path = Some(vec![op_no, top_no]);
                    } else {
                        self.focused_nested_path = None;
                    }
                }
            } else if let Some(threads) = self.archive_threads()
                && let Some(idx) = threads
                    .iter()
                    .position(|t| t.thread_no == post_no || t.thread_no == top_no)
            {
                self.focused_idx = idx;
            }
        }
        if self.thread_data().is_some()
            || !self.merged_posts().is_empty()
            || matches!(
                tab_kind,
                Some(TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            )
        {
            if path.len() > 1 {
                self.focused_nested_path = Some(path.clone());
            } else {
                self.focused_nested_path = None;
            }
        }
    }

    /// Returns `true` if the OP post comment for `post_no` has been expanded beyond the default max height.
    pub fn is_comment_expanded(&self, post_no: u64) -> bool {
        self.expanded_comments.contains(&post_no)
    }

    /// Toggles full comment expansion for `post_no` in Board Index or Archive views, returning `true` if now expanded.
    pub fn toggle_comment_expansion(&mut self, post_no: u64) -> bool {
        if self.expanded_comments.contains(&post_no) {
            self.expanded_comments.retain(|&no| no != post_no);
            self.pending_collapse_check_path = Some(vec![post_no]);
            false
        } else {
            self.expanded_comments.push(post_no);
            self.pending_expand_check_path = Some(vec![post_no]);
            true
        }
    }

    /// Toggles full comment expansion on the currently focused OP post in `Board` or `Archive` views.
    /// Returns `Some(post_no)` when an OP post was toggled.
    pub fn toggle_focused_op_comment_expansion(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<u64> {
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Board { .. }) | TabKind::View(ChanRoute::Archive { .. })
        ) {
            return None;
        }
        let (post, _, _) = self.focused_post_with_context(tab_kind, filters)?;
        if post.com.as_ref().is_none_or(|c| c.trim().is_empty()) {
            return None;
        }
        let post_no = post.no;
        self.toggle_comment_expansion(post_no);
        Some(post_no)
    }

    /// Toggles full comment expansion for all visible OP posts with comments in `Board` or `Archive` views.
    /// Returns `true` if comments were expanded, or `false` if collapsed.
    pub fn toggle_all_op_comment_expansion(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> bool {
        let visible_ids: Vec<u64> = match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let Some(index) = self.board_data() else {
                    return false;
                };
                index
                    .threads
                    .iter()
                    .filter(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    .filter_map(|t| t.op())
                    .filter(|op| op.com.as_ref().is_some_and(|c| !c.trim().is_empty()))
                    .map(|op| op.no)
                    .collect()
            }
            TabKind::View(ChanRoute::Archive { .. }) => {
                let Some(records) = self.archive_threads() else {
                    return false;
                };
                let full_only = self.archive_full_media_only();
                records
                    .iter()
                    .filter(|r| {
                        (!full_only || r.is_fully_archived)
                            && is_archive_record_visible(r, &self.search_filter)
                            && r.comment.as_ref().is_some_and(|c| !c.trim().is_empty())
                    })
                    .map(|r| r.thread_no)
                    .collect()
            }
            _ => return false,
        };

        if visible_ids.is_empty() {
            return false;
        }

        let all_expanded = visible_ids
            .iter()
            .all(|no| self.expanded_comments.contains(no));
        let focus_no = self
            .focused_post_with_context(tab_kind, filters)
            .map(|(p, _, _)| p.no)
            .filter(|no| visible_ids.contains(no))
            .or_else(|| visible_ids.first().copied());
        if all_expanded {
            self.expanded_comments.retain(|no| !visible_ids.contains(no));
            if let Some(no) = focus_no {
                self.pending_collapse_check_path = Some(vec![no]);
            }
            false
        } else {
            for no in visible_ids {
                if !self.expanded_comments.contains(&no) {
                    self.expanded_comments.push(no);
                }
            }
            if let Some(no) = focus_no {
                self.pending_expand_check_path = Some(vec![no]);
            }
            true
        }
    }

    /// Toggles a local quote `(path, quoted_no)` in `nested_quotes`.
    /// When unnesting, prunes all descendant `nested_quotes` and `expanded_media`
    /// rooted at `[path.., quoted_no]`. Returns `true` if newly nested, `false` if unnested.
    pub fn toggle_quote_at_path(&mut self, path: NestedReplyPath, quoted_no: u64) -> bool {
        let pair = (path.clone(), quoted_no);
        if self.nested_quotes.contains(&pair) {
            let mut prefix = path.clone();
            prefix.push(quoted_no);
            self.nested_quotes
                .retain(|(p, q)| !p.starts_with(&prefix) && !(p == &pair.0 && q == &pair.1));
            self.expanded_media.retain(|p| !p.starts_with(&prefix));
            self.zoomed_media.retain(|p| !p.starts_with(&prefix));
            if self
                .focused_nested_path
                .as_ref()
                .is_some_and(|fp| fp.starts_with(&prefix))
            {
                self.focused_nested_path = (path.len() > 1).then(|| path.clone());
            }
            self.pending_collapse_check_path = Some(path);
            false
        } else {
            self.nested_quotes.push(pair);
            self.pending_expand_check_path = Some(path);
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
                && self.thread_data().is_none()
                && self.merged_posts().is_empty()
            {
                self.zoomed_media.retain(|no| no != &path);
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
            && matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            && !self.is_post_visible_in_tab(&post, &board_code, filters)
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

        self.zoomed_media.retain(|no| no != &path);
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

    /// Returns the active [`bough_core::MediaExpansionMode`] (`Thumbnail`, `Fit`, or `FullResolution`)
    /// for `path`.
    pub fn media_expansion_mode_at_path(&self, path: &[u64]) -> bough_core::MediaExpansionMode {
        if !self.expanded_media.iter().any(|p| p.as_slice() == path) {
            bough_core::MediaExpansionMode::Thumbnail
        } else if self.zoomed_media.iter().any(|p| p.as_slice() == path) {
            bough_core::MediaExpansionMode::FullResolution
        } else {
            bough_core::MediaExpansionMode::Fit
        }
    }

    /// Toggles `Fit ↔ FullResolution` (`1:1`) zoom for `path` (expanding directly to
    /// `FullResolution` if currently a `Thumbnail`).
    pub fn toggle_media_zoom_at_path(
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
            return MediaToggleOutcome::None;
        };
        if !post.has_file() || post.is_video() {
            return MediaToggleOutcome::None;
        }
        let is_gif = post
            .ext
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
        if is_gif {
            return MediaToggleOutcome::None;
        }
        if require_visible_if_root
            && path.len() == 1
            && matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            && !self.is_post_visible_in_tab(&post, &board_code, filters)
        {
            return MediaToggleOutcome::None;
        }

        if self.expanded_media.contains(&path) {
            if self.zoomed_media.contains(&path) {
                self.zoomed_media.retain(|p| p != &path);
                self.pending_media_check_path = Some(path);
                MediaToggleOutcome::Collapsed
            } else {
                self.zoomed_media.push(path.clone());
                self.pending_media_check_path = Some(path);
                MediaToggleOutcome::ExpandedImage {
                    post,
                    thread_no,
                    board_code,
                }
            }
        } else {
            self.expanded_media.push(path.clone());
            self.zoomed_media.push(path.clone());
            self.pending_media_check_path = Some(path);
            MediaToggleOutcome::ExpandedImage {
                post,
                thread_no,
                board_code,
            }
        }
    }

    /// Projects this tab's Archive Explorer state onto Bough's toolkit-free [`bough_core::VirtualStream`]
    /// so `ArchiveView` shares `VirtualStream`'s window planning, scroll deadbands, viewport clamping,
    /// `Fit ↔ 1:1` media expansion modes, and expansion state hashes.
    pub fn archive_virtual_stream(
        &self,
        viewport_width: f32,
        viewport_height: f32,
    ) -> bough_core::VirtualStream<()> {
        let mut vs = bough_core::VirtualStream::new();
        vs.focused_idx = self.focused_idx;
        vs.scroll_y = self.scroll_y;
        vs.viewport_y = self.viewport_y;
        vs.viewport_width = if viewport_width > 0.0 {
            viewport_width
        } else {
            self.viewport_width
        };
        vs.viewport_height = if viewport_height > 0.0 {
            viewport_height
        } else {
            self.viewport_height
        };
        vs.content_height = self.content_height;
        vs.suppress_next_scroll_focus_clamp = self.suppress_next_scroll_focus_clamp;
        for path in &self.expanded_media {
            if path.len() == 1 {
                vs.set_media_expanded(path[0], None, true);
            }
        }
        for path in &self.zoomed_media {
            if path.len() == 1 && self.expanded_media.contains(path) {
                vs.set_media_expansion_mode(
                    path[0],
                    None,
                    bough_core::MediaExpansionMode::FullResolution,
                );
            }
        }
        for &no in &self.expanded_comments {
            vs.set_body_expanded(no, None, true);
        }
        vs
    }

    /// Toggles inline expansion for all non-video image/GIF posts in the active `Thread`, `Container`, or `Archive`.
    /// Returns the list of `(Post, thread_no, board_code)` that need original downloads.
    pub fn toggle_all_inline_media(&mut self, tab_kind: &TabKind) -> Vec<(Post, u64, String)> {
        if let Some(stream) = self.post_stream(tab_kind) {
            let all_images: Vec<u64> = stream
                .iter()
                .filter(|item| item.post.has_file() && !item.post.is_video())
                .map(|item| item.post.no)
                .collect();
            let all_already_expanded = !all_images.is_empty()
                && all_images
                    .iter()
                    .all(|no| self.expanded_media.contains(&vec![*no]));
            let focused_post_no = stream
                .get(self.focused_idx)
                .or_else(|| stream.get(0))
                .map(|item| item.post.no);
            let downloads: Vec<(Post, u64, String)> = if all_already_expanded {
                Vec::new()
            } else {
                stream
                    .iter()
                    .filter(|item| item.post.has_file())
                    .map(|item| {
                        (
                            item.post.clone(),
                            item.thread_no,
                            item.board_code.to_string(),
                        )
                    })
                    .collect()
            };

            if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
                && let Some(p_no) = focused_post_no
            {
                self.pending_media_check_path = Some(vec![p_no]);
            }

            if all_already_expanded {
                self.expanded_media.clear();
                self.zoomed_media.clear();
            } else {
                self.expanded_media = all_images.into_iter().map(|no| vec![no]).collect();
                self.zoomed_media.clear();
            }
            return downloads;
        }
        match tab_kind {
            TabKind::View(ChanRoute::Archive { .. }) => {
                let Some(threads) = self.archive_threads() else {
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
                    self.zoomed_media.clear();
                    Vec::new()
                } else {
                    self.expanded_media = candidates.iter().map(|(p, _, _)| vec![p.no]).collect();
                    self.zoomed_media.clear();
                    candidates
                }
            }
            _ => Vec::new(),
        }
    }

    /// Updates `view_mode`, advances `focused_idx` to the next visible post if toggling into a filtered
    /// mode while focused on a hidden post, and sets `pending_scroll_target`.
    pub fn apply_view_mode(
        &mut self,
        mode: ThreadViewMode,
        board_code: &str,
        filters: &[FilterRule],
    ) {
        let is_toggling_filtered_mode = mode != ThreadViewMode::All;
        self.view_mode = mode;

        let resolved = self.post_stream_with_board(board_code).and_then(|stream| {
            if stream.is_empty() {
                return None;
            }
            let mut next_idx = self.focused_idx;
            if is_toggling_filtered_mode {
                let cur_vis = stream.get(self.focused_idx).is_some_and(|item| {
                    self.is_post_visible_with_mode(item.post, item.board_code, mode, filters)
                });
                if !cur_vis
                    && let Some(first_vis) = (self.focused_idx..stream.len())
                        .chain(0..self.focused_idx)
                        .find(|&i| {
                            stream.get(i).is_some_and(|item| {
                                self.is_post_visible_with_mode(
                                    item.post,
                                    item.board_code,
                                    mode,
                                    filters,
                                )
                            })
                        })
                {
                    next_idx = first_vis;
                }
            }
            let clamped = next_idx.min(stream.len() - 1);
            let post_no = stream.get(clamped)?.post.no;
            Some((next_idx, post_no))
        });

        if let Some((next_idx, post_no)) = resolved {
            self.focused_idx = next_idx;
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
        let next_vis = self.post_stream_with_board(board_code).and_then(|stream| {
            let cur_vis = stream.get(self.focused_idx).is_some_and(|item| {
                self.is_post_visible_in_tab(item.post, item.board_code, filters)
            });
            if cur_vis {
                None
            } else {
                (self.focused_idx..stream.len())
                    .chain(0..self.focused_idx)
                    .find(|&i| {
                        stream.get(i).is_some_and(|item| {
                            self.is_post_visible_in_tab(item.post, item.board_code, filters)
                        })
                    })
            }
        });
        if let Some(first_vis) = next_vis {
            self.focused_idx = first_vis;
        }
    }

    /// Records the current cursor position into `jump_list` and focuses `target_post_no` if found in the active stream.
    pub fn jump_to_local_post(&mut self, target_post_no: u64) -> Option<usize> {
        let (idx, cur_no) = self.post_stream_with_board("").and_then(|stream| {
            let idx = stream.position_by_no(target_post_no)?;
            let cur_no = stream.get(self.focused_idx).map(|item| item.post.no);
            Some((idx, cur_no))
        })?;
        if let Some(post_no) = cur_no {
            self.jump_list.record_jump(JumpPosition {
                post_no,
                nested_path: self.focused_nested_path.clone(),
            });
        }
        self.focused_idx = idx;
        self.focused_nested_path = None;
        Some(idx)
    }

    /// Returns the filtered and sorted catalog threads matching the active `catalog_sort` and search/rules.
    pub fn visible_catalog_threads<'a>(
        &'a self,
        board_code: &str,
        filters: &[FilterRule],
    ) -> Vec<&'a CatalogThread> {
        let mut list: Vec<&'a CatalogThread> = if let Some(threads) = self.catalog_data() {
            threads
                .iter()
                .filter(|t| is_catalog_thread_visible(t, board_code, &self.search_filter, filters))
                .collect()
        } else {
            Vec::new()
        };

        match self.catalog_sort() {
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

        if let Some(stream) = self.post_stream_with_board(board_code) {
            stream
                .iter()
                .filter(|item| {
                    let p = item.post;
                    self.is_post_visible_in_tab(p, item.board_code, filters)
                        && (re.is_match(&p.clean_com().unwrap_or_default())
                            || re.is_match(&p.clean_sub().unwrap_or_default())
                            || re.is_match(&p.clean_name())
                            || re.is_match(&p.no.to_string()))
                })
                .map(|item| item.index)
                .collect()
        } else if let Some(index) = self.board_data() {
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
        } else if let Some(archives) = self.archive_threads() {
            (0..archives.len())
                .filter(|&i| {
                    let r = &archives[i];
                    if !self.is_archive_record_visible_in_view(r) {
                        return false;
                    }
                    let no_str = r.thread_no.to_string();
                    re.is_match(r.comment.as_deref().unwrap_or_default())
                        || re.is_match(r.subject.as_deref().unwrap_or_default())
                        || re.is_match(r.author.as_deref().unwrap_or_default())
                        || re.is_match(&no_str)
                        || re.is_match(&r.board)
                })
                .collect()
        } else if self.catalog_data().is_some() {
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

    /// Advances focus to the next visible item in the active `PostStream` or `Catalog` (`j`).
    pub fn navigate_next(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        if self.archive_board_picker_open() {
            let total = 1 + self.archive_boards().len();
            let s = self.archive_session_mut();
            s.board_picker_idx = (s.board_picker_idx + 1) % total;
            return NavTarget::None;
        }
        let total_items = self.stream_item_len(tab_kind, filters);
        if total_items == 0 {
            return if matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. }))
                || (matches!(tab_kind, TabKind::View(ChanRoute::Archive { .. }))
                    && self.archive_threads().is_some())
            {
                self.scroll_y = self.content_height.max(1_000_000.0);
                NavTarget::SnapEnd
            } else {
                NavTarget::None
            };
        }
        let cur_i = self.focused_idx.min(total_items - 1);
        let next_idx = if matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            let vis = self.stream_visibility(default_board, filters);
            let cur_vis = vis.visible_indices.binary_search(&cur_i).is_ok();
            let start_idx = if cur_vis {
                self.focused_idx + 1
            } else {
                self.focused_idx
            };
            let pos = vis.visible_indices.partition_point(|&i| i < start_idx);
            vis.visible_indices.get(pos).copied()
        } else {
            let start_idx = if self.is_stream_item_visible(cur_i, tab_kind, filters) {
                self.focused_idx + 1
            } else {
                self.focused_idx
            };
            (start_idx..total_items).find(|&i| self.is_stream_item_visible(i, tab_kind, filters))
        };
        if let Some(idx) = next_idx {
            self.focused_idx = idx;
            if !matches!(
                tab_kind,
                TabKind::View(ChanRoute::Catalog { .. }) | TabKind::View(ChanRoute::Archive { .. })
            ) {
                self.focused_nested_path = None;
            }
            if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                let first_unread = total_items.saturating_sub(self.unread_count);
                if idx >= first_unread {
                    let remaining = total_items.saturating_sub(idx + 1);
                    self.unread_count = self.unread_count.min(remaining);
                    self.recalculate_unread_you_count();
                }
            }
            if let Some(item_no) = self.stream_item_id_at(idx, tab_kind, filters) {
                return NavTarget::FocusCard {
                    item_no,
                    nested_path: None,
                    is_down: true,
                };
            }
            return NavTarget::None;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
            self.unread_count = 0;
            self.unread_you_count = 0;
        }
        self.scroll_y = self.content_height.max(1_000_000.0);
        NavTarget::SnapEnd
    }

    /// Moves focus to the previous visible item in the active `PostStream` or `Catalog` (`k`).
    pub fn navigate_prev(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        if self.archive_board_picker_open() {
            let total = 1 + self.archive_boards().len();
            let s = self.archive_session_mut();
            s.board_picker_idx = s
                .board_picker_idx
                .checked_sub(1)
                .unwrap_or(total.saturating_sub(1));
            return NavTarget::None;
        }
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
                | TabKind::View(ChanRoute::Catalog { .. })
                | TabKind::View(ChanRoute::Archive { .. })
        ) || (matches!(tab_kind, TabKind::View(ChanRoute::Archive { .. }))
            && self.archive_threads().is_none())
        {
            return NavTarget::None;
        }
        let total_items = self.stream_item_len(tab_kind, filters);
        let bound = self.focused_idx.min(total_items);
        let prev_idx = if total_items > 0 && self.focused_idx > 0 {
            if matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            ) {
                let default_board = match tab_kind {
                    TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                    _ => "",
                };
                let vis = self.stream_visibility(default_board, filters);
                let pos = vis.visible_indices.partition_point(|&i| i < bound);
                pos.checked_sub(1)
                    .and_then(|p| vis.visible_indices.get(p).copied())
            } else {
                (0..bound).rfind(|&i| self.is_stream_item_visible(i, tab_kind, filters))
            }
        } else {
            None
        };
        if let Some(idx) = prev_idx {
            self.focused_idx = idx;
            if !matches!(
                tab_kind,
                TabKind::View(ChanRoute::Catalog { .. }) | TabKind::View(ChanRoute::Archive { .. })
            ) {
                self.focused_nested_path = None;
            }
            if let Some(item_no) = self.stream_item_id_at(idx, tab_kind, filters) {
                return NavTarget::FocusCard {
                    item_no,
                    nested_path: None,
                    is_down: false,
                };
            }
            return NavTarget::None;
        }
        self.scroll_y = 0.0;
        NavTarget::SnapStart
    }

    /// Jumps focus to the first visible item and snaps to the top of the view (`g`).
    pub fn navigate_top(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        self.scroll_y = 0.0;
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
                | TabKind::View(ChanRoute::Catalog { .. })
                | TabKind::View(ChanRoute::Archive { .. })
        ) {
            return NavTarget::None;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            self.focused_nested_path = None;
        }
        if let Some(first_idx) = self.first_visible_stream_idx(tab_kind, filters) {
            self.focused_idx = first_idx;
        } else if matches!(
            tab_kind,
            TabKind::Container
                | TabKind::View(ChanRoute::Catalog { .. })
                | TabKind::View(ChanRoute::Archive { .. })
        ) {
            self.focused_idx = 0;
        }
        NavTarget::SnapStart
    }

    /// Jumps focus to the last visible item and snaps to the bottom of the view (`G`).
    pub fn navigate_bottom(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> NavTarget {
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => {
                if self.post_stream(tab_kind).is_none() {
                    return NavTarget::None;
                }
                if let Some(idx) = self.last_visible_stream_idx(tab_kind, filters) {
                    self.focused_idx = idx;
                }
                self.unread_count = 0;
                self.unread_you_count = 0;
                self.scroll_y = self.content_height.max(1_000_000.0);
                NavTarget::SnapEnd
            }
            TabKind::Container => {
                if let Some(idx) = self.last_visible_stream_idx(tab_kind, filters) {
                    self.focused_idx = idx;
                } else if !self.merged_posts().is_empty() {
                    self.focused_idx = self.merged_posts().len() - 1;
                }
                self.scroll_y = self.content_height.max(1_000_000.0);
                NavTarget::SnapEnd
            }
            TabKind::View(ChanRoute::Board { .. }) => {
                self.focused_nested_path = None;
                if self.board_data().is_none() {
                    return NavTarget::None;
                }
                if let Some(idx) = self.last_visible_stream_idx(tab_kind, filters) {
                    self.focused_idx = idx;
                }
                self.scroll_y = self.content_height.max(1_000_000.0);
                NavTarget::SnapEnd
            }
            TabKind::View(ChanRoute::Catalog { .. }) => {
                if let Some(idx) = self.last_visible_stream_idx(tab_kind, filters) {
                    self.focused_idx = idx;
                }
                self.scroll_y = self.content_height.max(1_000_000.0);
                NavTarget::SnapEnd
            }
            TabKind::View(ChanRoute::Archive { .. }) => {
                if let Some(len) = self
                    .archive_threads()
                    .filter(|t| !t.is_empty())
                    .map(|t| t.len())
                {
                    self.focused_idx = self
                        .last_visible_stream_idx(tab_kind, filters)
                        .unwrap_or(len - 1);
                }
                self.scroll_y = self.content_height.max(1_000_000.0);
                NavTarget::SnapEnd
            }
            _ => NavTarget::None,
        }
    }

    /// Resolves the target card to align to the top (`t`) or bottom (`b`) of the viewport.
    pub fn selected_scroll_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> NavTarget {
        let idx_opt = if self.is_stream_item_visible(self.focused_idx, tab_kind, filters) {
            Some(self.focused_idx)
        } else if align_top {
            self.first_visible_stream_idx(tab_kind, filters)
        } else {
            self.last_visible_stream_idx(tab_kind, filters)
        };
        let Some(idx) = idx_opt else {
            return NavTarget::None;
        };
        let Some(item_no) = self.stream_item_id_at(idx, tab_kind, filters) else {
            return NavTarget::None;
        };
        let nested_path = if matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
        ) {
            self.focused_nested_path.clone()
        } else {
            None
        };
        NavTarget::AlignCard {
            item_no,
            nested_path,
            align_top,
        }
    }

    /// Resolves the target post body (excluding preview replies on Board Index and child nested replies
    /// on Thread/Container views) to align to the top or bottom (`B`) of the viewport.
    pub fn selected_post_body_scroll_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> NavTarget {
        match self.selected_scroll_target(tab_kind, filters, align_top) {
            NavTarget::AlignCard {
                item_no,
                nested_path,
                align_top,
            } => NavTarget::AlignPostBody {
                item_no,
                nested_path,
                align_top,
            },
            other => other,
        }
    }

    /// Toggles inline expansion of all direct replies and quoted posts under the currently focused root post (`c`).
    /// Returns `true` if newly nested replies were added, `false` if collapsed or no-op.
    pub fn toggle_root_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let Some((post_no, targets)) = self.post_stream(tab_kind).and_then(|stream| {
            let post_no = stream.get(self.focused_idx)?.post.no;
            let targets = stream.replies_and_quotes_for(post_no, &[post_no]);
            Some((post_no, targets))
        }) else {
            return false;
        };

        let has_nested = self
            .nested_quotes
            .iter()
            .any(|(p, _)| p.first() == Some(&post_no));

        if has_nested {
            self.nested_quotes.retain(|(p, _)| p.first() != Some(&post_no));
            self.expanded_media
                .retain(|p| p == &vec![post_no] || p.first() != Some(&post_no));
            self.focused_nested_path = None;
            self.pending_collapse_check_path = Some(vec![post_no]);
            false
        } else {
            let added = !targets.is_empty();
            for target_no in targets {
                self.nested_quotes.push((vec![post_no], target_no));
            }
            if added {
                self.pending_expand_check_path = Some(vec![post_no]);
            }
            added
        }
    }

    /// Toggles inline expansion of sub-replies and quoted posts under the currently focused `NestedReplyPath` (`C`).
    /// Returns `true` if newly nested replies were added, `false` if collapsed or no-op.
    pub fn toggle_sub_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let Some((target_path, targets)) = self.post_stream(tab_kind).and_then(|stream| {
            let r_no = stream.get(self.focused_idx)?.post.no;
            let target_path = self
                .focused_nested_path
                .clone()
                .unwrap_or_else(|| vec![r_no]);
            let &target_no = target_path.last()?;
            let targets = stream
                .find_by_no(target_no)
                .map(|_| stream.replies_and_quotes_for(target_no, &target_path));
            Some((target_path, targets))
        }) else {
            return false;
        };

        let has_sub = self.nested_quotes.iter().any(|(p, _)| p == &target_path);

        if has_sub {
            self.nested_quotes
                .retain(|(p, _)| !p.starts_with(&target_path));
            self.expanded_media
                .retain(|p| !p.starts_with(&target_path) || p == &target_path);
            if self
                .focused_nested_path
                .as_ref()
                .is_some_and(|fp| fp.starts_with(&target_path) && fp != &target_path)
            {
                self.focused_nested_path = (target_path.len() > 1).then(|| target_path.clone());
            }
            self.pending_collapse_check_path = Some(target_path);
            false
        } else if let Some(targets) = targets {
            let added = !targets.is_empty();
            for target_item in targets {
                self.nested_quotes.push((target_path.clone(), target_item));
            }
            if added {
                self.pending_expand_check_path = Some(target_path);
            }
            added
        } else {
            false
        }
    }

    /// Steps focus forward (`J`) or backward (`K`) through the inline `NestedReplyPath` tree
    /// (in `Thread` and `Container` views) or board preview replies (in `Board` view) under the current root post.
    pub fn navigate_nested(&mut self, tab_kind: &TabKind, is_forward: bool) -> NavTarget {
        let (root_post_no, nested_paths) = if let Some(stream) = self.post_stream(tab_kind) {
            let Some(root_no) = stream.get(self.focused_idx).map(|item| item.post.no) else {
                return NavTarget::None;
            };
            (
                root_no,
                collect_nested_paths_in_order(root_no, &self.nested_quotes),
            )
        } else if let TabKind::View(ChanRoute::Board { .. }) = tab_kind {
            let Some(thread) = self
                .board_data()
                .and_then(|b| b.threads.get(self.focused_idx))
            else {
                return NavTarget::None;
            };
            let Some(root_no) = thread.op().map(|op| op.no) else {
                return NavTarget::None;
            };
            let paths = thread
                .replies()
                .iter()
                .map(|r| vec![root_no, r.no])
                .collect();
            (root_no, paths)
        } else {
            return NavTarget::None;
        };

        if nested_paths.is_empty() {
            return NavTarget::None;
        }

        let target_path = if is_forward {
            match &self.focused_nested_path {
                None => Some(nested_paths[0].clone()),
                Some(cur_path) => {
                    if let Some(pos) = nested_paths.iter().position(|p| p == cur_path) {
                        if pos + 1 < nested_paths.len() {
                            Some(nested_paths[pos + 1].clone())
                        } else {
                            None
                        }
                    } else {
                        Some(nested_paths[0].clone())
                    }
                }
            }
        } else {
            match &self.focused_nested_path {
                None => nested_paths.last().cloned(),
                Some(cur_path) => {
                    if let Some(pos) = nested_paths.iter().position(|p| p == cur_path) {
                        if pos > 0 {
                            Some(nested_paths[pos - 1].clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            }
        };

        self.focused_nested_path = target_path.clone();
        let scroll_nested_path =
            if target_path.is_none() && matches!(tab_kind, TabKind::View(ChanRoute::Board { .. }))
            {
                Some(vec![root_post_no])
            } else {
                target_path
            };
        NavTarget::FocusCard {
            item_no: root_post_no,
            nested_path: scroll_nested_path,
            is_down: is_forward,
        }
    }

    /// Steps focus to the next (`n`) or previous (`N`) in-page search match across all 5 `TabKind` views.
    pub fn step_search_match(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        is_forward: bool,
    ) -> NavTarget {
        let board_code = match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Thread { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let matches = self.matching_visible_post_indices(board_code, filters);
        if matches.is_empty() {
            return NavTarget::None;
        }

        let curr_focused = self.focused_idx;
        let target_idx = if is_forward {
            matches
                .iter()
                .copied()
                .find(|&i| i > curr_focused)
                .unwrap_or(matches[0])
        } else {
            matches
                .iter()
                .copied()
                .rfind(|&i| i < curr_focused)
                .unwrap_or(matches[matches.len() - 1])
        };

        self.focused_idx = target_idx;

        if let Some(item_no) = self.stream_item_id_at(target_idx, tab_kind, filters) {
            return NavTarget::FocusCard {
                item_no,
                nested_path: None,
                is_down: is_forward,
            };
        }
        NavTarget::None
    }

    /// Ensures `focused_idx` points to a visible item rather than one hidden by user filters or view mode.
    pub fn ensure_focused_visible(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) {
        let len = self.stream_item_len(tab_kind, filters);
        if len == 0 {
            return;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. })) {
            if self.focused_idx >= len {
                self.focused_idx = len - 1;
            }
            return;
        }
        if !self.is_stream_item_visible(self.focused_idx, tab_kind, filters) {
            self.focused_idx = self
                .first_visible_stream_idx(tab_kind, filters)
                .unwrap_or(0);
        }
    }

    /// Returns all visible post indices in the active Thread or Container stream that are `(You)` posts or quote a `(You)` post.
    pub fn visible_you_reply_indices(&self, tab_kind: &TabKind, filters: &[FilterRule]) -> Vec<usize> {
        if self.you_posts.is_empty() {
            return Vec::new();
        }
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            return Vec::new();
        }
        let default_board = match tab_kind {
            TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        self.stream_visibility(default_board, filters)
            .visible_you_reply_indices
            .clone()
    }

    /// Jumps to the next (`forward == true`) or previous (`forward == false`) visible `(You)` post or reply quoting `(You)`,
    /// recording the origin position in `self.jump_list` (`Ctrl+o` / `Ctrl+i`) and returning the `NavTarget`.
    pub fn jump_to_you_reply(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> NavTarget {
        let indices = self.visible_you_reply_indices(tab_kind, filters);
        if indices.is_empty() {
            return NavTarget::None;
        }
        let target_idx = if forward {
            indices
                .iter()
                .copied()
                .find(|&idx| idx > self.focused_idx)
                .unwrap_or(indices[0])
        } else {
            indices
                .iter()
                .rev()
                .copied()
                .find(|&idx| idx < self.focused_idx)
                .unwrap_or(indices[indices.len() - 1])
        };

        let (origin_no, target_no) = match self.post_stream(tab_kind) {
            Some(stream) => (
                stream.get(self.focused_idx).map(|i| i.post.no),
                stream.get(target_idx).map(|i| i.post.no),
            ),
            None => (None, None),
        };

        let Some(item_no) = target_no else {
            return NavTarget::None;
        };

        if let Some(orig) = origin_no
            && orig != item_no
        {
            self.jump_list.record_jump(JumpPosition {
                post_no: orig,
                nested_path: self.focused_nested_path.clone(),
            });
        }
        self.focused_idx = target_idx;
        self.focused_nested_path = None;
        NavTarget::AlignCard {
            item_no,
            nested_path: None,
            align_top: true,
        }
    }

    /// Jumps focus to the first unread post in the active thread (`total_posts - unread_count`),
    /// recording the origin position in `self.jump_list` (`Ctrl+o` / `Ctrl+i`), updating
    /// `self.unread_count` for the newly reached position, and returning `NavTarget::AlignCard`.
    pub fn jump_to_new_posts(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> NavTarget {
        if let TabKind::View(ChanRoute::Thread { board_code, .. }) = tab_kind {
            let resolved = self.thread_data().and_then(|thread| {
                let total_posts = thread.posts.len();
                if total_posts == 0 || self.unread_count == 0 {
                    return None;
                }
                let first_unread_idx = total_posts.saturating_sub(self.unread_count);
                let idx = (first_unread_idx..total_posts)
                    .find(|&i| self.is_post_visible_in_tab(&thread.posts[i], board_code, filters))
                    .or_else(|| {
                        (0..total_posts).rfind(|&i| {
                            self.is_post_visible_in_tab(&thread.posts[i], board_code, filters)
                        })
                    })?;
                let item_no = thread.posts[idx].no;
                let orig_no = thread
                    .posts
                    .get(self.focused_idx)
                    .map(|p| p.no)
                    .filter(|&no| no != item_no);
                Some((idx, item_no, orig_no, total_posts, first_unread_idx))
            });
            let Some((idx, item_no, orig_no, total_posts, first_unread_idx)) = resolved else {
                return NavTarget::None;
            };
            if let Some(orig) = orig_no {
                self.jump_list.record_jump(JumpPosition {
                    post_no: orig,
                    nested_path: self.focused_nested_path.clone(),
                });
            }
            self.focused_idx = idx;
            self.focused_nested_path = None;
            if idx >= first_unread_idx {
                let remaining = total_posts.saturating_sub(idx + 1);
                self.unread_count = self.unread_count.min(remaining);
                self.recalculate_unread_you_count();
            }
            return NavTarget::AlignCard {
                item_no,
                nested_path: None,
                align_top: true,
            };
        }
        NavTarget::None
    }

    /// Steps backward in `jump_list` (`Ctrl+o`) and applies the target position to the active stream.
    pub fn jump_backward_in_tab(&mut self, tab_kind: &TabKind) -> NavTarget {
        let cur_pos = self
            .post_stream(tab_kind)
            .and_then(|stream| stream.get(self.focused_idx))
            .map(|item| JumpPosition {
                post_no: item.post.no,
                nested_path: self.focused_nested_path.clone(),
            });

        if let Some(cur) = cur_pos
            && let Some(target) = self.jump_list.jump_backward(cur)
        {
            return self.apply_jump_position(tab_kind, target);
        }
        NavTarget::None
    }

    /// Steps forward in `jump_list` (`Ctrl+i`) and applies the target position to the active stream.
    pub fn jump_forward_in_tab(&mut self, tab_kind: &TabKind) -> NavTarget {
        if let Some(target) = self.jump_list.jump_forward() {
            return self.apply_jump_position(tab_kind, target);
        }
        NavTarget::None
    }

    /// Applies a `JumpPosition` to `focused_idx` and `focused_nested_path`, returning the `NavTarget` to align.
    pub fn apply_jump_position(&mut self, tab_kind: &TabKind, pos: JumpPosition) -> NavTarget {
        if let Some(idx) = self
            .post_stream(tab_kind)
            .and_then(|stream| stream.position_by_no(pos.post_no))
        {
            self.focused_idx = idx;
            self.focused_nested_path = pos.nested_path.clone();
            return NavTarget::AlignCard {
                item_no: pos.post_no,
                nested_path: pos.nested_path,
                align_top: true,
            };
        }
        NavTarget::None
    }

    /// Applies a fetched/updated `Thread` to `TabSession`, updating `is_dead`, `unread_count`,
    /// `focused_idx`, and `thread_data`.
    /// Returns `(is_dead, unread_count, focused_pending_target_post, is_initial_load)`.
    pub fn apply_loaded_thread(
        &mut self,
        remote_thread: Thread,
        is_active_tab: bool,
        node_unread: usize,
    ) -> (bool, usize, Option<u64>, bool) {
        let is_dead = remote_thread.is_dead();
        let (prev_opt, pending_target) = {
            let ts = self.thread_session_mut();
            ts.last_refresh_at = std::time::Instant::now();
            ts.is_auto_updating = false;
            if is_dead {
                ts.is_dead = true;
            }
            (
                ts.thread.as_ref().map(|t| t.posts.len()),
                ts.pending_target_post.take(),
            )
        };
        let new_total = remote_thread.posts.len();

        if let Some(target_post) = pending_target
            && let Some(idx) = remote_thread.posts.iter().position(|p| p.no == target_post)
        {
            self.focused_idx = idx;
            self.set_thread_data(Some(remote_thread));
            return (is_dead, self.unread_count, Some(target_post), false);
        }

        if let Some(prev) = prev_opt {
            let new_posts = new_total.saturating_sub(prev);
            if new_posts > 0 {
                let was_at_bottom = is_active_tab
                    && (self.focused_idx + 1 >= prev
                        || (self.content_height > self.viewport_height
                            && self.scroll_y > 0.0
                            && self.scroll_y >= self.content_height - self.viewport_height - 60.0));

                if was_at_bottom {
                    self.unread_count = 0;
                    self.focused_idx = new_total.saturating_sub(1);
                } else {
                    if self.unread_count == 0 && node_unread > 0 {
                        self.unread_count = node_unread;
                    }
                    self.unread_count += new_posts;
                }
            }
        } else if node_unread > 0 {
            self.unread_count = node_unread;
        }

        let is_initial_load = prev_opt.is_none();
        if is_initial_load {
            self.scroll_y = 0.0;
        }
        self.set_thread_data(Some(remote_thread));
        self.recalculate_unread_you_count();

        (is_dead, self.unread_count, None, is_initial_load)
    }

    /// Chronologically merges and deduplicates posts from child threads into `Vec<MergedPostItem>`.
    pub fn build_merged_posts(
        threads: impl IntoIterator<Item = (String, u64, Thread)>,
    ) -> Vec<MergedPostItem> {
        let mut combined: Vec<MergedPostItem> = Vec::new();
        for (board_code, thread_no, thread) in threads {
            for post in thread.posts {
                combined.push(MergedPostItem {
                    post,
                    board_code: board_code.clone(),
                    thread_no,
                });
            }
        }
        combined.sort_by_key(|i| i.post.time);
        combined.dedup_by_key(|i| (i.board_code.clone(), i.thread_no, i.post.no));
        combined
    }

    /// Computes per-child-thread read progress from the container's `merged_posts` and scroll/focus metrics.
    pub fn compute_container_unread_progress(&self) -> Option<ContainerUnreadProgress> {
        let merged_posts = self.merged_posts();
        let total_posts = merged_posts.len();
        if total_posts == 0 {
            return None;
        }

        let is_at_bottom = self.content_height > self.viewport_height
            && self.scroll_y > 0.0
            && self.scroll_y >= self.content_height - self.viewport_height - 60.0;

        let max_reached = if is_at_bottom {
            total_posts.saturating_sub(1)
        } else {
            let mut reached = self.focused_idx;
            if self.scroll_y > 0.0
                && self.content_height > self.viewport_height
                && self.viewport_height > 0.0
            {
                let scroll_bottom = self.scroll_y + self.viewport_height;
                let progress = (scroll_bottom / self.content_height).clamp(0.0, 1.0);
                let passed_posts = ((total_posts as f32) * progress).floor() as usize;
                if passed_posts > 0 {
                    reached = reached.max(passed_posts - 1);
                }
            }
            reached.min(total_posts.saturating_sub(1))
        };

        let mut remaining_in_container: HashMap<(String, u64), usize> = HashMap::new();
        if max_reached + 1 < total_posts {
            for item in &merged_posts[(max_reached + 1)..] {
                let key = (item.board_code.clone(), item.thread_no);
                *remaining_in_container.entry(key).or_insert(0) += 1;
            }
        }

        let mut max_seen_per_thread: HashMap<(String, u64), u64> = HashMap::new();
        for item in &merged_posts[..=max_reached] {
            let key = (item.board_code.clone(), item.thread_no);
            let entry = max_seen_per_thread.entry(key).or_insert(item.post.no);
            if item.post.no > *entry {
                *entry = item.post.no;
            }
        }

        Some(ContainerUnreadProgress {
            is_at_bottom,
            remaining_in_container,
            max_seen_per_thread,
        })
    }

    /// Reconciles a child thread tab's `unread_count` against the parent container's `ContainerUnreadProgress`.
    pub fn reconcile_child_unread(
        &mut self,
        child_node_unread: usize,
        max_seen_post_no: Option<u64>,
        container_remaining: usize,
        container_at_bottom: bool,
    ) -> usize {
        if let Some(max_post_no) = max_seen_post_no {
            if self.unread_count == 0 && child_node_unread > 0 {
                self.unread_count = child_node_unread;
            }
            if let Some(pos) = self
                .thread_data()
                .and_then(|t| t.posts.iter().position(|p| p.no == max_post_no))
            {
                let total = self.thread_data().map_or(0, |t| t.posts.len());
                let remaining = total.saturating_sub(pos + 1);
                self.unread_count = self.unread_count.min(remaining);
            } else if self.thread_data().is_none() {
                self.unread_count = self.unread_count.min(container_remaining);
            }
        } else if container_at_bottom {
            self.unread_count = 0;
        }
        self.unread_count
    }
}

pub fn is_archive_record_visible(record: &ArchivedThreadRecord, search_filter: &str) -> bool {
    if search_filter.trim().is_empty() {
        return true;
    }
    let no_str = record.thread_no.to_string();
    matches_filter(
        search_filter,
        &[
            &record.board,
            &no_str,
            record.subject.as_deref().unwrap_or_default(),
            record.comment.as_deref().unwrap_or_default(),
            record.author.as_deref().unwrap_or_default(),
        ],
    )
}

pub fn is_archive_record_visible_with_options(
    record: &ArchivedThreadRecord,
    search_filter: &str,
    full_media_only: bool,
) -> bool {
    (!full_media_only || record.is_fully_archived)
        && is_archive_record_visible(record, search_filter)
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

    if search_filter.trim().is_empty() {
        return true;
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
    if !filters.is_empty() {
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
    }

    if search_filter.trim().is_empty() {
        return true;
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
        let mut session = TabSession::default();
        session.expanded_media.push(vec![100, 101, 102]);

        assert!(session.toggle_quote_at_path(vec![100], 101));
        assert!(session.toggle_quote_at_path(vec![100, 101], 102));
        assert_eq!(session.nested_quotes.len(), 2);

        // Unnesting [100] -> 101 must prune descendant nested_quotes and expanded_media
        assert!(!session.toggle_quote_at_path(vec![100], 101));
        assert!(session.nested_quotes.is_empty());
        assert!(session.expanded_media.is_empty());
    }

    #[test]
    fn test_tab_session_media_toggle_and_all_inline_expand() {
        let mut session = TabSession::with_thread(sample_thread());
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        // Image post expands then collapses
        match session.toggle_media_at_path(&kind, vec![100], &[], true) {
            MediaToggleOutcome::ExpandedImage {
                post,
                thread_no,
                board_code,
            } => {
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
        let mut session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(sample_thread()),
                ..Default::default()
            }),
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

    #[test]
    fn test_tab_session_navigation_nesting_and_search_stepping() {
        let mut session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(sample_thread()),
                ..Default::default()
            }),
            unread_count: 3,
            ..Default::default()
        };
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        // NavigateNext advances focus and decrements unread_count
        let nav1 = session.navigate_next(&kind, &[]);
        assert_eq!(
            nav1,
            NavTarget::FocusCard {
                item_no: 101,
                nested_path: None,
                is_down: true
            }
        );
        assert_eq!(session.focused_idx, 1);
        assert_eq!(session.unread_count, 2);

        // NavigateBottom selects last visible post and clears unread_count
        let nav_bot = session.navigate_bottom(&kind, &[]);
        assert_eq!(nav_bot, NavTarget::SnapEnd);
        assert_eq!(session.focused_idx, 3);
        assert_eq!(session.unread_count, 0);

        // NavigateTop selects first visible post (respecting ImagesOnly)
        session.view_mode = ThreadViewMode::ImagesOnly;
        session.search_filter = "102".to_string();
        let nav_top = session.navigate_top(&kind, &[]);
        assert_eq!(nav_top, NavTarget::SnapStart);
        assert_eq!(session.focused_idx, 2);
        session.view_mode = ThreadViewMode::All;
        session.search_filter.clear();

        // Root post nesting ('c') on post 101 (quotes 100, replied to by 102)
        session.focused_idx = 1;
        assert!(session.toggle_root_post_nesting(&kind));
        assert_eq!(
            session.nested_quotes,
            vec![(vec![101], 100), (vec![101], 102)]
        );

        // NavigateNested ('J' / 'K') cycles through nested paths and back to root
        assert_eq!(
            session.navigate_nested(&kind, true),
            NavTarget::FocusCard {
                item_no: 101,
                nested_path: Some(vec![101, 100]),
                is_down: true
            }
        );
        assert_eq!(
            session.navigate_nested(&kind, true),
            NavTarget::FocusCard {
                item_no: 101,
                nested_path: Some(vec![101, 102]),
                is_down: true
            }
        );
        assert_eq!(
            session.navigate_nested(&kind, true),
            NavTarget::FocusCard {
                item_no: 101,
                nested_path: None,
                is_down: true
            }
        );

        // In-page search match stepping ('n' / 'N')
        session.in_page_search_query = "reply".to_string();
        let step1 = session.step_search_match(&kind, &[], true);
        assert_eq!(
            step1,
            NavTarget::FocusCard {
                item_no: 102,
                nested_path: None,
                is_down: true
            }
        );
        assert_eq!(session.focused_idx, 2);
    }

    #[test]
    fn test_container_unread_progress_and_child_reconciliation() {
        let merged = TabSession::build_merged_posts(vec![(
            "g".to_string(),
            100,
            sample_thread(),
        )]);
        assert_eq!(merged.len(), 4);

        let container_session = TabSession {
            route: RouteSession::ContainerMerged(ContainerMergedSession {
                posts: merged,
                thread_ids: Vec::new(),
            }),
            focused_idx: 1, // Reached up to post 101 (index 1), leaving 102 and 103 unread in container
            ..Default::default()
        };
        let progress = container_session
            .compute_container_unread_progress()
            .expect("progress should exist");
        assert!(!progress.is_at_bottom);
        assert_eq!(
            progress.max_seen_per_thread.get(&("g".to_string(), 100)),
            Some(&101)
        );
        assert_eq!(
            progress
                .remaining_in_container
                .get(&("g".to_string(), 100)),
            Some(&2)
        );

        let mut child_session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(sample_thread()),
                ..Default::default()
            }),
            unread_count: 3,
            ..Default::default()
        };
        let new_unread = child_session.reconcile_child_unread(3, Some(101), 2, false);
        assert_eq!(new_unread, 2);
        assert_eq!(child_session.unread_count, 2);
    }

    #[test]
    fn test_activate_selected_and_nested_video_toggle() {
        let mut thread = sample_thread();
        // Make post 102 a .webm video
        thread.posts[2].ext = Some(".webm".to_string());
        let mut session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(thread),
                ..Default::default()
            }),
            focused_idx: 1,
            focused_nested_path: Some(vec![101, 102]),
            ..Default::default()
        };
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        // Activating Enter/o on a nested video post returns OpenVideo without polluting expanded_media
        match session.activate_selected(&kind, &[]) {
            SelectionAction::MediaToggled(MediaToggleOutcome::OpenVideo { post, .. }) => {
                assert_eq!(post.no, 102);
            }
            other => panic!("Expected OpenVideo on nested video post, got {:?}", other),
        }
        assert!(session.expanded_media.is_empty());
    }

    #[test]
    fn test_pending_frame_request_and_comment_hydration_windows() {
        let mut session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(sample_thread()),
                ..Default::default()
            }),
            pending_scroll_target: Some(100),
            pending_media_check_path: Some(vec![102]),
            pending_collapse_check_path: Some(vec![101]),
            ..Default::default()
        };
        assert!(session.has_pending_frame_request());
        assert_eq!(
            session.take_pending_frame_request(),
            Some(PendingFrameRequest::ScrollToPost(100))
        );
        assert_eq!(
            session.take_pending_frame_request(),
            Some(PendingFrameRequest::CheckExpandedMedia(vec![102]))
        );
        assert_eq!(
            session.take_pending_frame_request(),
            Some(PendingFrameRequest::CheckCollapsedCard(vec![101]))
        );
        assert!(!session.has_pending_frame_request());

        let initial = session.collect_initial_comment_texts();
        assert_eq!(initial.len(), 4);
    }

    #[test]
    fn test_post_selection_and_screenshot_request_resolution() {
        let mut session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(sample_thread()),
                ..Default::default()
            }),
            focused_idx: 1, // Post #101
            ..Default::default()
        };
        let thread_kind =
            TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        // 1. Focused post fallback when selected_posts is empty
        let plan_focused = session
            .resolve_screenshot_request(
                &thread_kind,
                "/g/ - OP",
                &[],
                ScreenshotScope::SelectedOrFocused,
            )
            .expect("should resolve focused post screenshot plan");
        assert_eq!(plan_focused.post_nos, vec![101]);
        assert_eq!(plan_focused.single_thread, Some(("g".to_string(), 100)));
        assert!(
            plan_focused.filename.ends_with("-g-100-p101.png"),
            "Expected default single-post filename to end with '-g-100-p101.png', got '{}'",
            plan_focused.filename
        );
        assert_eq!(plan_focused.filename.len(), 14 + "-g-100-p101.png".len());
        assert!(plan_focused.filename[..14].chars().all(|c| c.is_ascii_digit()));

        // 2. Multi-post selection preserves visible stream order even if marked out-of-order
        assert!(session.toggle_post_selection(103));
        assert_eq!(
            session.toggle_focused_post_selection(&thread_kind, &[]),
            Some((101, true))
        );
        assert!(session.is_post_selected(101));
        assert!(session.is_post_selected(103));

        let plan_selected = session
            .resolve_screenshot_request(
                &thread_kind,
                "/g/ - OP",
                &[],
                ScreenshotScope::SelectedOrFocused,
            )
            .expect("should resolve multi-post screenshot plan");
        assert_eq!(plan_selected.post_nos, vec![101, 103]);
        assert_eq!(plan_selected.single_thread, Some(("g".to_string(), 100)));
        assert!(
            plan_selected.filename.ends_with("-g-100-selected-101-103.png"),
            "Got '{}'",
            plan_selected.filename
        );
        // Selection remains intact after resolving screenshot
        assert_eq!(session.selected_posts.len(), 2);

        // 3. Entire thread in All mode and ImagesOnly mode
        let plan_all_thread = session
            .resolve_screenshot_request(
                &thread_kind,
                "/g/ - OP",
                &[],
                ScreenshotScope::EntireThread,
            )
            .expect("should resolve entire thread screenshot plan in All mode");
        assert!(plan_all_thread.filename.ends_with("-g-100-all.png"));

        session.view_mode = ThreadViewMode::ImagesOnly;
        let plan_images_thread = session
            .resolve_screenshot_request(
                &thread_kind,
                "/g/ - OP",
                &[],
                ScreenshotScope::EntireThread,
            )
            .expect("should resolve entire thread screenshot plan");
        assert_eq!(plan_images_thread.post_nos, vec![100, 102, 103]);
        assert!(plan_images_thread.filename.ends_with("-g-100-images.png"));

        // 4. Multi-thread Container resolves single_thread = None when posts span multiple threads
        let mut t2 = sample_thread();
        for p in &mut t2.posts {
            p.no += 1000;
            if p.resto != 0 {
                p.resto = 1100;
            }
        }
        let merged = TabSession::build_merged_posts(vec![
            ("g".to_string(), 100, sample_thread()),
            ("v".to_string(), 1100, t2),
        ]);
        let container_session = TabSession {
            route: RouteSession::ContainerMerged(ContainerMergedSession {
                posts: merged,
                thread_ids: Vec::new(),
            }),
            view_mode: ThreadViewMode::Gallery,
            ..Default::default()
        };
        let container_plan = container_session
            .resolve_screenshot_request(
                &TabKind::Container,
                "Tech & Vidya",
                &[],
                ScreenshotScope::EntireThread,
            )
            .expect("should resolve container screenshot plan");
        assert_eq!(container_plan.single_thread, None);
        assert!(
            container_plan
                .filename
                .ends_with("-container-tech-vidya-gallery.png"),
            "Got '{}'",
            container_plan.filename
        );

        // 4b. Custom ScreenshotFilenameConfig templates and deterministic timestamp formatting
        let custom_cfg = ScreenshotFilenameConfig {
            thread_template: "{board}-{thread}-{target}-{%Y-%m-%d}".to_string(),
            container_template: "group-{title}-{target}".to_string(),
            target_single_post: "post-{post}".to_string(),
            target_selected_posts: "range-{first}-to-{last}-({count})".to_string(),
            target_full_stream: "full-{mode}".to_string(),
        };
        let custom_single_plan = session
            .resolve_screenshot_request_with_config(
                &thread_kind,
                "/g/ - OP",
                &[],
                ScreenshotScope::SelectedOrFocused,
                &custom_cfg,
            )
            .unwrap();
        assert!(
            custom_single_plan.filename.starts_with("g-100-post-103-"),
            "Got '{}'",
            custom_single_plan.filename
        );
        session.view_mode = ThreadViewMode::All;
        let custom_sel_plan = session
            .resolve_screenshot_request_with_config(
                &thread_kind,
                "/g/ - OP",
                &[],
                ScreenshotScope::SelectedOrFocused,
                &custom_cfg,
            )
            .unwrap();
        assert!(
            custom_sel_plan
                .filename
                .starts_with("g-100-range-101-to-103-(2)-"),
            "Got '{}'",
            custom_sel_plan.filename
        );
        let custom_cont_plan = container_session
            .resolve_screenshot_request_with_config(
                &TabKind::Container,
                "Tech & Vidya",
                &[],
                ScreenshotScope::EntireThread,
                &custom_cfg,
            )
            .unwrap();
        assert_eq!(
            custom_cont_plan.filename,
            "group-tech-vidya-full-gallery.png"
        );
        let fixed_dt = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        assert_eq!(
            ScreenshotFilenameConfig::default().format_filename_with_timestamp(
                Some(&("g".to_string(), 100)),
                "/g/ - OP",
                ScreenshotScope::SelectedOrFocused,
                &[101],
                ThreadViewMode::All,
                &fixed_dt,
            ),
            "20231114221320-g-100-p101.png"
        );

        // 5. Escape (clear_active_overlays) clears selected_posts before expanded_media
        session.expanded_media.push(vec![100]);
        session.clear_active_overlays(&thread_kind, &[], false);
        assert!(session.selected_posts.is_empty());
        assert_eq!(session.expanded_media.len(), 1);

        // 6. Screenshot status pill auto-expires only after max_age
        session.set_screenshot_status(Some("📸 Saved screenshot_100_all.png".to_string()));
        let set_at = session
            .screenshot_status_set_at
            .expect("timestamp recorded");
        assert!(!session.expire_screenshot_status_if_older_than(
            set_at + std::time::Duration::from_secs(1),
            std::time::Duration::from_millis(2800),
        ));
        assert!(session.screenshot_status.is_some());
        assert!(session.expire_screenshot_status_if_older_than(
            set_at + std::time::Duration::from_secs(3),
            std::time::Duration::from_millis(2800),
        ));
        assert!(session.screenshot_status.is_none());
        assert!(session.screenshot_status_set_at.is_none());
    }

    #[test]
    fn test_selected_only_view_mode_visibility_and_navigation() {
        let mut session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(Thread {
                    posts: vec![
                        Post {
                            no: 100,
                            com: Some("First".into()),
                            ..Default::default()
                        },
                        Post {
                            no: 101,
                            com: Some("Second".into()),
                            ..Default::default()
                        },
                        Post {
                            no: 102,
                            com: Some("Third".into()),
                            ..Default::default()
                        },
                    ],
                }),
                ..Default::default()
            }),
            focused_idx: 1, // #101 is not selected
            ..Default::default()
        };
        session.toggle_post_selection(100);
        session.toggle_post_selection(102);

        session.apply_view_mode(ThreadViewMode::SelectedOnly, "g", &[]);
        assert_eq!(session.view_mode, ThreadViewMode::SelectedOnly);
        assert_eq!(session.focused_idx, 2); // advanced from #101 to #102

        let tab_kind = TabKind::thread("g", 100, "", "4chan");
        session.navigate_prev(&tab_kind, &[]);
        assert_eq!(session.focused_idx, 0); // skipped #101 to #100
        session.navigate_next(&tab_kind, &[]);
        assert_eq!(session.focused_idx, 2); // skipped #101 to #102

        session.clear_post_selection();
        assert_eq!(
            session.view_mode,
            ThreadViewMode::All,
            "Clearing post selection while in SelectedOnly mode should return to All mode"
        );
    }

    #[test]
    fn test_cli_screenshot_request_and_required_media_posts() {
        let (cli_session, cli_kind, plan) = TabSession::from_cli_screenshot_request(
            "g",
            100,
            sample_thread(),
            &[100, 101],
            ThreadViewMode::All,
            true,
            800.0,
        )
        .expect("CLI screenshot request should resolve");
        assert_eq!(plan.post_nos, vec![100, 101]);
        let media_posts = cli_session.required_media_posts(&cli_kind, &plan);
        assert_eq!(media_posts.len(), 1);
        assert_eq!(media_posts[0].no, 100);
    }

    #[test]
    fn test_archive_full_media_only_cursor_and_search_visibility() {
        let records = vec![
            ArchivedThreadRecord {
                board: "g".to_string(),
                thread_no: 500,
                subject: Some("Partial One".to_string()),
                comment: Some("match token".to_string()),
                is_fully_archived: false,
                ..Default::default()
            },
            ArchivedThreadRecord {
                board: "g".to_string(),
                thread_no: 501,
                subject: Some("Full One".to_string()),
                comment: Some("match token".to_string()),
                is_fully_archived: true,
                ..Default::default()
            },
            ArchivedThreadRecord {
                board: "g".to_string(),
                thread_no: 502,
                subject: Some("Partial Two".to_string()),
                comment: Some("match token".to_string()),
                is_fully_archived: false,
                ..Default::default()
            },
            ArchivedThreadRecord {
                board: "g".to_string(),
                thread_no: 503,
                subject: Some("Full Two".to_string()),
                comment: Some("match token".to_string()),
                is_fully_archived: true,
                ..Default::default()
            },
        ];
        let mut session = TabSession {
            route: RouteSession::Archive(ArchiveSession {
                threads: Some(records),
                full_media_only: true,
                ..Default::default()
            }),
            focused_idx: 0, // #500 is hidden when archive_full_media_only == true
            in_page_search_query: "match token".to_string(),
            ..Default::default()
        };
        let kind = TabKind::View(ChanRoute::Archive { board_code: None });

        session.ensure_focused_visible(&kind, &[]);
        assert_eq!(session.focused_idx, 1);

        assert_eq!(session.matching_visible_post_indices("", &[]), vec![1, 3]);

        assert_eq!(
            session.navigate_next(&kind, &[]),
            NavTarget::FocusCard {
                item_no: 503,
                nested_path: None,
                is_down: true,
            }
        );
        assert_eq!(session.focused_idx, 3);

        assert_eq!(
            session.navigate_prev(&kind, &[]),
            NavTarget::FocusCard {
                item_no: 501,
                nested_path: None,
                is_down: false,
            }
        );
        assert_eq!(session.focused_idx, 1);

        session.navigate_bottom(&kind, &[]);
        assert_eq!(session.focused_idx, 3);
        session.navigate_top(&kind, &[]);
        assert_eq!(session.focused_idx, 1);
    }

    #[test]
    fn test_post_draft_and_deletion_domain_workflows() {
        let mut session = TabSession::with_thread(sample_thread());

        // 1. Draft submission validation & preparation
        assert!(session.draft.prepare_submission("g", None, "pwd123").is_none());
        assert_eq!(
            session.draft.status_error.as_deref(),
            Some("Please enter a comment or attach a file.")
        );

        session.draft.comment = "Hello thread".to_string();
        assert!(session.draft.prepare_submission("g", None, "pwd123").is_none());
        assert_eq!(
            session.draft.status_error.as_deref(),
            Some("New threads require a file attachment.")
        );

        let (req, sub, com) = session
            .draft
            .prepare_submission("/g/", Some(100), "pwd123")
            .expect("reply submission should prepare");
        assert_eq!(req.board, "g");
        assert_eq!(req.resto, 100);
        assert_eq!(sub, "");
        assert_eq!(com, "Hello thread");
        assert!(session.draft.is_submitting);

        // 2. Submission outcome records (You) post and clears draft
        let outcome = PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 100,
            post_no: 100,
            set_cookies: Vec::new(),
        };
        session.apply_submission_outcome(Ok(&outcome), "pwd123", false);
        assert!(session.is_you_post(100));
        assert!(!session.draft.is_submitting);
        assert_eq!(session.draft.status_info.as_deref(), Some("✓ Posted #100!"));

        // 3. Delete request preparation & completion marks post deleted
        session.open_delete_confirmation(100, "g", true, "fallback");
        let del_req = session
            .prepare_delete_request(true)
            .expect("delete request should prepare");
        assert_eq!(del_req.post_no, 100);
        assert!(del_req.image_only);
        assert!(session.apply_delete_outcome(100, true, Ok(())));
        assert!(session.delete_confirm.is_none());
        assert_eq!(
            session.thread_data().unwrap().posts[0].filedeleted,
            Some(1)
        );
    }

    #[test]
    fn test_clamp_focus_to_viewport_with_estimator_symmetrical_edge_clamping() {
        let mut posts = Vec::new();
        for i in 0..20u64 {
            let no = 1000 + i;
            posts.push(Post {
                no,
                resto: if i == 0 { 0 } else { 1000 },
                com: Some("Line 1\nLine 2\nLine 3\nLine 4".to_string()),
                ..Default::default()
            });
        }
        let kind = TabKind::thread("g", 1000, "Viewport Clamp", "4chan");
        let mut session = TabSession {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(Thread { posts }),
                ..Default::default()
            }),
            viewport_width: 900.0,
            viewport_height: 600.0,
            focused_idx: 0,
            focused_nested_path: Some(vec![1000, 1001]),
            ..Default::default()
        };
        let fixed_estimator =
            |_s: &TabSession, _item: &StreamPostRef<'_>, _is_cont: bool, _idx: &StreamIndexData| {
                200.0_f32
            };

        session.scroll_y = 60.0;
        assert!(
            !session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator),
            "focused_idx must remain unchanged while post 0 is still substantially visible"
        );
        assert_eq!(session.focused_idx, 0);
        assert_eq!(session.focused_nested_path, Some(vec![1000, 1001]));

        session.scroll_y = 540.0;
        assert!(session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator));
        assert!(
            (2..=4).contains(&session.focused_idx),
            "Expected topmost visible post around index 2..=4 at scroll_y=540, got {}",
            session.focused_idx
        );
        assert!(session.focused_nested_path.is_none());

        session.scroll_y = 2200.0;
        session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator);
        assert!(session.focused_idx >= 7);

        session.scroll_y = 0.0;
        assert!(session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator));
        assert!(
            (1..=3).contains(&session.focused_idx),
            "Scrolling up to [0, 600] must clamp to the bottommost substantially visible post in [0, 600], got {}",
            session.focused_idx
        );
    }

    #[test]
    fn test_quote_post_with_context_auto_sets_or_locks_destination_and_cross_board_syntax() {
        let mut session = TabSession::default();

        // 1. Closed draft -> auto-sets Reply destination and inserts >>post_no
        session.quote_post_with_context_into_draft(1005, "g", 1000, None, "Anon");
        assert!(session.draft.is_open);
        assert_eq!(session.draft.name, "Anon");
        assert_eq!(
            session.draft.destination,
            Some(PostDestination::Reply {
                board_code: "g".to_string(),
                thread_no: 1000,
            })
        );
        assert_eq!(session.draft.comment, ">>1005\n");

        // 2. Open with empty content -> still auto-retargets Reply destination
        session.draft.comment.clear();
        session.quote_post_with_context_into_draft(2009, "a", 2000, None, "Anon");
        assert_eq!(
            session.draft.destination,
            Some(PostDestination::Reply {
                board_code: "a".to_string(),
                thread_no: 2000,
            })
        );
        assert_eq!(session.draft.comment, ">>2009\n");

        // 3. Open with non-empty content -> locks PostDestination!
        // Same-board quote uses >>no; cross-board quote uses >>>/board/no
        session.quote_post_with_context_into_draft(2015, "A", 2099, None, "Anon");
        assert_eq!(
            session.draft.destination,
            Some(PostDestination::Reply {
                board_code: "a".to_string(),
                thread_no: 2000,
            }),
            "Non-empty draft must keep destination locked to #2000"
        );
        assert_eq!(session.draft.comment, ">>2009\n>>2015\n");

        session.quote_post_with_context_into_draft(3050, "g", 3000, Some("cross quote"), "Anon");
        assert_eq!(
            session.draft.destination,
            Some(PostDestination::Reply {
                board_code: "a".to_string(),
                thread_no: 2000,
            }),
            "Non-empty draft must keep destination locked across boards"
        );
        assert_eq!(
            session.draft.comment,
            ">>2009\n>>2015\n>>>/g/3050\n> cross quote\n"
        );
    }
}
