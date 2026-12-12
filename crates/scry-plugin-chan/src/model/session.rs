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
pub use scry_core::{
    DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE, DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
    DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS, DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
    DEFAULT_SCREENSHOT_THREAD_TEMPLATE, ScreenshotFilenameConfig, ScreenshotStorageMode,
    sanitize_filename_slug,
};
use crate::model::tab::{ChanRoute, TabKind};

/// 2D direction for [`TabSession::navigate_catalog_grid`] in `CatalogNavigationMode::VimGrid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogGridDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Target scope for toggling inline reply/quote nesting in a `Thread` or `Container` stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NestingTarget {
    /// Toggles the currently focused nested reply (`sub_focus`), falling back to the root post (`c`).
    FocusedOrRoot,
    /// Always toggles the root post's inline reply tree (`C` / `Shift+c`).
    Root,
}

/// Capture scope for a `PostScreenshot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenshotScope {
    /// Captures all marked posts in `selected_posts`, or falls back to the single focused post.
    SelectedOrFocused,
    /// Captures all visible posts in the active `Thread` or `Container` stream.
    EntireThread,
}

impl ScreenshotScope {
    pub const fn to_capture_scope(self) -> scry_core::ScreenshotCaptureScope {
        match self {
            Self::SelectedOrFocused => scry_core::ScreenshotCaptureScope::SelectedOrFocused,
            Self::EntireThread => scry_core::ScreenshotCaptureScope::FullStream,
        }
    }
}

/// Resolved plan for rendering and saving a `PostScreenshot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotPlan {
    pub post_nos: Vec<u64>,
    pub single_thread: Option<(String, u64)>,
    pub filename: String,
    pub view_mode: ThreadViewMode,
}

/// Builds a [`scry_core::ScreenshotFilenameContext`] for a Chan thread or container capture.
pub fn build_chan_screenshot_filename_context(
    site_id: &str,
    single_thread: Option<&(String, u64)>,
    tab_title: &str,
    author: &str,
    scope: ScreenshotScope,
    post_nos: &[u64],
    view_mode: ThreadViewMode,
) -> scry_core::ScreenshotFilenameContext {
    let (collection, stream, is_container) = match single_thread {
        Some((b, t)) => (
            crate::model::archive_store::ArchiveStore::clean_board(b),
            t.to_string(),
            false,
        ),
        None => (
            "container".to_string(),
            sanitize_filename_slug(tab_title),
            true,
        ),
    };
    scry_core::ScreenshotFilenameContext {
        plugin: "chan".to_string(),
        site: if site_id.trim().is_empty() {
            "4chan".to_string()
        } else {
            site_id.to_string()
        },
        collection,
        stream,
        author: if author.trim().is_empty() {
            "anonymous".to_string()
        } else {
            author.to_string()
        },
        title: tab_title.to_string(),
        mode: view_mode.slug().to_string(),
        scope: scope.to_capture_scope(),
        item_ids: post_nos.to_vec(),
        is_container,
    }
}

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
/// pairing a `Post` with its origin `site_id`, `board_code`, and `thread_no`.
#[derive(Debug, Clone, Default)]
pub struct MergedPostItem {
    pub site_id: crate::model::api::SiteId,
    pub post: Post,
    pub board_code: String,
    pub thread_no: u64,
}

/// Cross-thread quote target tuple: `(synthetic_child_key, board_code, thread_no, post_key)`.
type CrossQuoteItem = (u64, String, Option<u64>, u64);

/// Resolved direct nesting targets: `(sorted_local_keys, cross_thread_items)`.
type ResolvedNestingTargets = (Vec<u64>, Vec<CrossQuoteItem>);

/// Ordered sequence of post numbers (or synthetic cross-thread child keys) from a root post down through inline-expanded quotes.
pub type NestedReplyPath = Vec<u64>;

/// Builds a domain-neutral [`scry_core::AuthRecoveryState`] classifying `8chan.moe` POWBlock /
/// Terms-of-Service site gates as [`scry_core::AuthRecoveryKind::SiteChallenge`] and standard
/// Cloudflare `403`/`503` challenges as [`scry_core::AuthRecoveryKind::CloudflareChallenge`].
pub fn chan_auth_recovery_for_challenge(
    domain: &str,
    url: &str,
    detail_message: Option<&str>,
) -> scry_core::AuthRecoveryState {
    let is_site_gate = domain.contains("8chan")
        || detail_message.is_some_and(|m| {
            m.contains("POWBlock") || m.contains("Terms of Service") || m.contains("site gate")
        });
    if is_site_gate {
        scry_core::AuthRecoveryState::site_challenge(domain, url)
    } else {
        scry_core::AuthRecoveryState::cloudflare_challenge(domain, url)
    }
}

/// Inline display and resolution state for a cross-thread or cross-board quote child
/// keyed by [`crate::model::api::post::encode_cross_thread_child_key`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrossQuoteState {
    Loading {
        board_code: String,
        thread_no: Option<u64>,
        post_key: u64,
    },
    Resolved {
        board_code: String,
        thread_no: u64,
        post_key: u64,
    },
    CloudflareChallenge {
        board_code: String,
        thread_no: Option<u64>,
        post_key: u64,
        domain: String,
        url: String,
    },
    NotFound {
        board_code: String,
        post_key: u64,
    },
}

impl CrossQuoteState {
    pub fn board_code(&self) -> &str {
        match self {
            Self::Loading { board_code, .. }
            | Self::Resolved { board_code, .. }
            | Self::CloudflareChallenge { board_code, .. }
            | Self::NotFound { board_code, .. } => board_code,
        }
    }

    pub fn post_key(&self) -> u64 {
        match self {
            Self::Loading { post_key, .. }
            | Self::Resolved { post_key, .. }
            | Self::CloudflareChallenge { post_key, .. }
            | Self::NotFound { post_key, .. } => *post_key,
        }
    }

    pub fn resolved_thread_no(&self) -> Option<u64> {
        match self {
            Self::Resolved { thread_no, .. } => Some(*thread_no),
            Self::Loading { thread_no, .. } | Self::CloudflareChallenge { thread_no, .. } => {
                *thread_no
            }
            Self::NotFound { .. } => None,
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

/// Capacity of the per-tab bounded dirty-post ring buffer backing [`TabSession::dirty_posts_since`].
pub const DIRTY_POST_RING_CAPACITY: usize = 64;

/// Six monotonic revision counters tracking independent mutation axes on [`TabSession`]
/// so toolkit `PluginView`s reconcile presentation caches lazily via pull-based diffing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionRevisions {
    pub route_epoch: u64,
    pub stream_items_epoch: u64,
    pub comments_epoch: u64,
    pub layout_epoch: u64,
    pub draft_epoch: u64,
    pub focus_epoch: u64,
}

/// Bounded per-post invalidation delta since a caller's last observed `layout_epoch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirtyPosts<'a> {
    None,
    Posts(&'a [u64]),
    All,
}

/// Domain effects produced by a [`TabSession`] state transition: optional toolkit-free
/// [`scry_runtime::ScrollOp`], updated [`scry_core::TabBadge`], and auto-resolved tab title.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionTransition {
    pub scroll: Option<scry_runtime::ScrollOp>,
    pub badge: Option<scry_core::TabBadge>,
    pub auto_title: Option<String>,
}

/// Summary returned by [`TabSession::record_scrolled_viewport`] after updating stream viewport metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrolledViewportInfo {
    pub within_deadband: bool,
    pub y_unchanged: bool,
    pub suppress_clamp: bool,
}

/// Deferred post-render layout/bounds check request queued by `TabSession` state mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingFrameRequest {
    ScrollToPost(u64),
    CheckExpandedMedia {
        path: NestedReplyPath,
        attachment_idx: usize,
    },
    CheckExpandedCard(NestedReplyPath),
    CheckCollapsedCard(NestedReplyPath),
}

/// Domain outcome of activating (`Enter`/`o`) the currently focused item in a tab.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum SelectionAction {
    None,
    OpenThread {
        site: Option<String>,
        board_code: String,
        thread_no: u64,
        subject: String,
    },
    SelectArchiveSite(Option<String>),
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
        site: Option<String>,
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
}

/// Per-thread read progress computed from a `Container` tab's merged post stream and scroll metrics.
#[derive(Debug, Clone, Default)]
pub struct ContainerUnreadProgress {
    pub is_at_bottom: bool,
    pub remaining_in_container: HashMap<(crate::model::api::SiteId, String, u64), usize>,
    pub max_seen_per_thread: HashMap<(crate::model::api::SiteId, String, u64), u64>,
}

/// Parameters for [`TabSession::ingest_thread`] and [`TabSession::ingest_thread_error`],
/// consolidating `CachedDisk`, `RemoteSynced`, `DirectSeed`, and error/404 transitions.
#[derive(Debug, Clone, Copy)]
pub struct ThreadIngestParams<'a> {
    pub tab_kind: &'a TabKind,
    pub actual_thread_no: Option<u64>,
    pub phase: crate::model::repository::IngestionPhase,
    pub merge_ghosts: bool,
    pub is_active_tab: bool,
    pub is_auto_update: bool,
    pub is_private: bool,
    pub extra_dead: bool,
    pub node_unread: usize,
    pub show_archive_subposts: bool,
    pub auto_scroll_at_bottom: bool,
    pub auto_scroll_background_at_bottom: bool,
    pub filters: &'a [FilterRule],
}

/// Cohesive `(SiteId, BoardCode)`-qualified `(You)` tracker consolidating per-site/per-board
/// SQLite `(You)` maps, explicit session marks/unmarks, and `GhostPost` retention.
#[derive(Debug, Clone)]
pub struct YouPostMap {
    active_site: crate::model::api::SiteId,
    by_site_board:
        HashMap<(crate::model::api::SiteId, String), std::sync::Arc<HashMap<u64, String>>>,
    db_synced: std::collections::HashSet<(crate::model::api::SiteId, String, u64)>,
    explicitly_marked:
        HashMap<(crate::model::api::SiteId, Option<String>, u64), String>,
    explicitly_unmarked:
        std::collections::HashSet<(crate::model::api::SiteId, Option<String>, u64)>,
    flat_you_posts: HashMap<u64, String>,
    empty_map: std::sync::Arc<HashMap<u64, String>>,
}

impl Default for YouPostMap {
    fn default() -> Self {
        Self {
            active_site: crate::model::api::SiteId::four_chan(),
            by_site_board: HashMap::new(),
            db_synced: std::collections::HashSet::new(),
            explicitly_marked: HashMap::new(),
            explicitly_unmarked: std::collections::HashSet::new(),
            flat_you_posts: HashMap::new(),
            empty_map: std::sync::Arc::new(HashMap::new()),
        }
    }
}

impl YouPostMap {
    pub fn by_site_board(
        &self,
    ) -> &HashMap<(crate::model::api::SiteId, String), std::sync::Arc<HashMap<u64, String>>> {
        &self.by_site_board
    }

    pub fn has_boards_for_site(&self, site: &crate::model::api::SiteId) -> bool {
        self.by_site_board.keys().any(|(s, _)| s == site)
    }

    pub fn is_unmarked(
        &self,
        site: &crate::model::api::SiteId,
        board: Option<&str>,
        post_no: u64,
    ) -> bool {
        self.explicitly_unmarked
            .contains(&(site.clone(), None, post_no))
            || board.is_some_and(|b| {
                self.explicitly_unmarked
                    .contains(&(site.clone(), Some(b.to_string()), post_no))
            })
    }
}

/// Uniform borrowed view of a post and its site/board/thread origin inside a `PostStream`
/// (`Thread` or `Container`).
#[derive(Debug, Clone, Copy)]
pub struct StreamPostRef<'a> {
    pub index: usize,
    pub site_id: Option<&'a crate::model::api::SiteId>,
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
                site_id: post.site_id.as_ref(),
                post,
                board_code,
                thread_no: *thread_no,
            }),
            Self::MergedContainer(items) => items.get(index).map(|item| StreamPostRef {
                index,
                site_id: Some(&item.site_id),
                post: &item.post,
                board_code: &item.board_code,
                thread_no: item.thread_no,
            }),
        }
    }

    pub fn find_by_no(&self, post_no: u64) -> Option<StreamPostRef<'a>> {
        match self {
            Self::SingleThread {
                board_code,
                thread_no,
                thread,
            } => thread.find_post_with_index(post_no).map(|(index, post)| StreamPostRef {
                index,
                site_id: post.site_id.as_ref(),
                post,
                board_code,
                thread_no: *thread_no,
            }),
            Self::MergedContainer(_) => self.iter().find(|item| {
                item.post.stream_key() == post_no
                    || (item.post.subnum == 0 && item.post.no == post_no)
            }),
        }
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

/// Precomputed O(1) lookup index and parsed comment metadata for a `TabSession` post stream.
#[derive(Debug, Clone, Default)]
pub struct StreamIndexData {
    pub fingerprint: (usize, u64, u64, usize),
    pub total_images: usize,
    pub replies_map: HashMap<u64, Vec<u64>>,
    pub clean_comments: HashMap<u64, String>,
    pub local_quotes_by_post: HashMap<u64, Vec<u64>>,
    pub post_index_by_no: HashMap<u64, usize>,
    pub poster_id_counts: HashMap<String, usize>,
    pub unique_poster_ids: usize,
}

/// Cached visible post indices and `(You)` reply indices for a `TabSession` stream.
#[derive(Debug, Clone, Default)]
pub struct StreamVisibilityCache {
    pub fingerprint: (usize, u64, u64, usize),
    pub board_code: String,
    pub view_mode: ThreadViewMode,
    pub show_archive_subposts: bool,
    pub search_filter: String,
    pub active_poster_id: Option<String>,
    pub poster_id_filter_only: bool,
    pub selected_sig: u64,
    pub you_sig: u64,
    pub filters_sig: u64,
    pub visible_indices: Vec<usize>,
    pub visible_you_reply_indices: Vec<usize>,
    pub collapsed_stub_reasons: HashMap<u64, String>,
    pub highlighted_post_keys: std::collections::HashSet<u64>,
}

pub use scry_core::{VirtualStreamPlan, compute_virtual_stream_plan};

/// Route-specific loaded thread data and periodic auto-update state.
#[derive(Debug, Clone)]
pub struct ThreadSession {
    pub thread: Option<Thread>,
    pub is_dead: bool,
    pub auto_update_override: Option<bool>,
    pub last_refresh_at: std::time::Instant,
    pub is_auto_updating: bool,
    pub pending_target_post: Option<u64>,
    pub last_auto_title: Option<String>,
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
            last_auto_title: None,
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

/// Route-specific archive browser records, site/board filter dropdowns, and scan status.
#[derive(Debug, Clone, Default)]
pub struct ArchiveSession {
    pub threads: Option<Vec<ArchivedThreadRecord>>,
    pub sites: Vec<String>,
    pub boards: Vec<String>,
    pub full_media_only: bool,
    pub site_picker_open: bool,
    pub site_picker_idx: usize,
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

/// Projected single-attachment tile inside `ThreadViewMode::Gallery` (`1` tile per `PostAttachment`).
#[derive(Debug, Clone, Copy)]
pub struct GalleryTileRef<'a> {
    pub item: StreamPostRef<'a>,
    pub attachment_idx: usize,
    pub attachment_count: usize,
    pub tile_key: u64,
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
/// embedded [`scry_core::VirtualStream`] (including [`scry_core::InlineReplyTree`], per-path
/// `active_attachments`, and [`scry_core::StreamJumpList`]), and monotonic [`SessionRevisions`]
/// for pull-based view reconciliation.
#[derive(Debug, Clone)]
pub struct TabSession {
    route: RouteSession,
    stream: scry_core::VirtualStream<NestedReplyPath>,
    draft: PostDraft,
    delete_confirm: Option<DeleteConfirmationState>,
    search_filter: String,
    active_poster_id: Option<String>,
    poster_id_filter_only: bool,
    view_mode: ThreadViewMode,
    last_interactively_expanded_media: Option<(NestedReplyPath, usize)>,
    unread_count: usize,
    in_page_search_query: String,
    in_page_search_matcher: scry_runtime::CompiledTextMatcher,
    in_page_search_highlight: bool,
    pending_scroll_target: Option<u64>,
    pending_scroll_target_seq: u64,
    followed_bottom_on_refresh: bool,
    pending_snap_bottom_on_activate: bool,
    you_map: YouPostMap,
    you_posts_loaded: bool,
    unread_you_count: usize,
    screenshot_status: Option<String>,
    screenshot_status_set_at: Option<std::time::Instant>,
    latest_screenshot_seq: u64,
    auth_recovery: Option<scry_core::AuthRecoveryState>,
    load_error: Option<String>,
    last_refreshed_unix: Option<i64>,
    manual_refresh: scry_core::RefreshWave,
    background_refresh: scry_core::RefreshWave,
    show_archive_subposts: bool,
    archive_state: scry_core::ThreadArchiveState,
    cross_quote_states: HashMap<u64, CrossQuoteState>,
    cross_threads: HashMap<(String, u64), std::sync::Arc<Thread>>,
    cross_threads_replies: HashMap<(String, u64), std::sync::Arc<ThreadRepliesMap>>,
    negative_cross_posts: std::collections::HashSet<(String, u64)>,
    revisions: SessionRevisions,
    dirty_base_epoch: u64,
    dirty_all_epoch: u64,
    dirty_posts_buf: Vec<u64>,
    stream_index_cache: std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<StreamIndexData>>>>,
    visibility_cache: std::sync::Arc<std::sync::RwLock<Option<std::sync::Arc<StreamVisibilityCache>>>>,
}

/// Precomputed per-post backlink map (`post_key -> [reply_post_keys]`) for a cached thread.
pub type ThreadRepliesMap = HashMap<u64, Vec<u64>>;

impl Default for TabSession {
    fn default() -> Self {
        Self {
            route: RouteSession::Empty,
            stream: scry_core::VirtualStream::new(),
            draft: PostDraft::default(),
            delete_confirm: None,
            search_filter: String::new(),
            active_poster_id: None,
            poster_id_filter_only: false,
            view_mode: ThreadViewMode::All,
            last_interactively_expanded_media: None,
            unread_count: 0,
            in_page_search_query: String::new(),
            in_page_search_matcher: scry_runtime::CompiledTextMatcher::empty(),
            in_page_search_highlight: false,
            pending_scroll_target: None,
            pending_scroll_target_seq: 0,
            followed_bottom_on_refresh: false,
            pending_snap_bottom_on_activate: false,
            you_map: YouPostMap::default(),
            you_posts_loaded: false,
            unread_you_count: 0,
            screenshot_status: None,
            screenshot_status_set_at: None,
            latest_screenshot_seq: 0,
            auth_recovery: None,
            load_error: None,
            last_refreshed_unix: None,
            manual_refresh: scry_core::RefreshWave::default(),
            background_refresh: scry_core::RefreshWave::default(),
            show_archive_subposts: true,
            archive_state: scry_core::ThreadArchiveState::new(),
            cross_quote_states: HashMap::new(),
            cross_threads: HashMap::new(),
            cross_threads_replies: HashMap::new(),
            negative_cross_posts: std::collections::HashSet::new(),
            revisions: SessionRevisions::default(),
            dirty_base_epoch: 0,
            dirty_all_epoch: 0,
            dirty_posts_buf: Vec::new(),
            stream_index_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
            visibility_cache: std::sync::Arc::new(std::sync::RwLock::new(None)),
        }
    }
}

impl TabSession {
    /// Constructs a default `TabSession` seeded with initial viewport dimensions and archive-subpost visibility.
    pub fn with_default_viewport(
        show_archive_subposts: bool,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Self {
        let mut s = Self {
            show_archive_subposts,
            ..Default::default()
        };
        s.stream.viewport_width = viewport_width;
        s.stream.viewport_height = viewport_height;
        s
    }

    pub fn archive_state(&self) -> scry_core::ThreadArchiveState {
        self.archive_state
    }

    pub fn archive_state_mut(&mut self) -> &mut scry_core::ThreadArchiveState {
        &mut self.archive_state
    }

    pub fn is_permanently_archived(&self) -> bool {
        self.archive_state.is_archived
    }

    pub fn set_permanently_archived(&mut self, archived: bool) {
        self.archive_state.is_archived = archived;
        if !archived {
            self.archive_state.is_full_media_archived = false;
            self.archive_state.full_media_downloading = false;
        }
    }

    pub fn is_fully_archived(&self) -> bool {
        self.archive_state.is_full_media_archived
    }

    pub fn set_fully_archived(&mut self, full: bool) {
        self.archive_state.is_full_media_archived = full;
        if full {
            self.archive_state.is_archived = true;
        }
    }

    pub fn full_media_downloading(&self) -> bool {
        self.archive_state.full_media_downloading
    }

    pub fn set_full_media_downloading(&mut self, downloading: bool) {
        self.archive_state.full_media_downloading = downloading;
    }

    pub fn explicitly_unarchived(&self) -> bool {
        self.archive_state.explicitly_unarchived
    }

    pub fn set_explicitly_unarchived(&mut self, opt_out: bool) {
        self.archive_state.explicitly_unarchived = opt_out;
    }

    pub fn reset_archive_flags(&mut self) {
        self.archive_state = scry_core::ThreadArchiveState::new();
    }

    /// Returns the monotonic [`SessionRevisions`] counters for pull-based view cache reconciliation.
    pub fn revisions(&self) -> SessionRevisions {
        self.revisions
    }

    /// Returns the last `layout_epoch` at which all card layouts were invalidated (`DirtyPosts::All`).
    pub fn dirty_all_epoch(&self) -> u64 {
        self.dirty_all_epoch
    }

    /// Read-only view of the underlying [`scry_core::VirtualStream`].
    pub fn stream(&self) -> &scry_core::VirtualStream<NestedReplyPath> {
        &self.stream
    }

    pub fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }

    pub fn scroll_y(&self) -> f32 {
        self.stream.scroll_y
    }

    pub fn viewport_y(&self) -> f32 {
        self.stream.viewport_y
    }

    pub fn viewport_width(&self) -> f32 {
        self.stream.viewport_width
    }

    pub fn viewport_height(&self) -> f32 {
        self.stream.viewport_height
    }

    pub fn content_height(&self) -> f32 {
        self.stream.content_height
    }

    pub fn suppress_next_scroll_focus_clamp(&self) -> bool {
        self.stream.suppress_next_scroll_focus_clamp
    }

    pub fn draft(&self) -> &PostDraft {
        &self.draft
    }

    pub fn delete_confirm(&self) -> Option<&DeleteConfirmationState> {
        self.delete_confirm.as_ref()
    }

    pub fn search_filter(&self) -> &str {
        &self.search_filter
    }

    pub fn view_mode(&self) -> ThreadViewMode {
        self.view_mode
    }

    pub fn nested_quotes(&self) -> &[(NestedReplyPath, u64)] {
        self.stream.reply_tree.edges()
    }

    pub fn unread_count(&self) -> usize {
        self.unread_count
    }

    pub fn unread_you_count(&self) -> usize {
        self.unread_you_count
    }

    pub fn last_refreshed_unix(&self) -> Option<i64> {
        self.last_refreshed_unix
    }

    pub fn manual_refresh_wave(&self) -> scry_core::RefreshWave {
        self.manual_refresh
    }

    pub fn manual_refresh_mut(&mut self) -> &mut scry_core::RefreshWave {
        &mut self.manual_refresh
    }

    pub fn background_refresh_wave(&self) -> scry_core::RefreshWave {
        self.background_refresh
    }

    pub fn background_refresh_mut(&mut self) -> &mut scry_core::RefreshWave {
        &mut self.background_refresh
    }

    pub fn set_last_refreshed_unix(&mut self, ts: Option<i64>) {
        self.last_refreshed_unix = ts;
    }

    pub fn in_page_search_query(&self) -> &str {
        &self.in_page_search_query
    }

    pub fn in_page_search_matcher(&self) -> &scry_runtime::CompiledTextMatcher {
        &self.in_page_search_matcher
    }

    pub fn in_page_search_highlight(&self) -> bool {
        self.in_page_search_highlight
    }

    pub fn active_highlight_matcher(&self) -> Option<(&str, &scry_runtime::CompiledTextMatcher)> {
        let q = self.in_page_search_query.trim();
        (self.in_page_search_highlight && !q.is_empty() && !self.in_page_search_matcher.is_empty())
            .then_some((q, &self.in_page_search_matcher))
    }

    pub fn is_filter_stub_expanded(&self, item_key: u64) -> bool {
        self.stream.is_filter_stub_expanded(item_key)
    }

    pub fn toggle_filter_stub_expanded(&mut self, item_key: u64) -> bool {
        let expanded = self.stream.toggle_filter_stub_expanded(item_key);
        self.invalidate_post_layout(item_key);
        expanded
    }

    pub fn pending_scroll_target(&self) -> Option<u64> {
        self.pending_scroll_target
    }

    pub fn pending_scroll_target_seq(&self) -> u64 {
        self.pending_scroll_target_seq
    }

    pub fn jump_list(&self) -> &scry_core::StreamJumpList<NestedReplyPath> {
        &self.stream.jump_list
    }

    pub fn active_site_id(&self) -> &crate::model::api::SiteId {
        &self.you_map.active_site
    }

    pub fn set_active_site(&mut self, site_id: crate::model::api::SiteId) {
        if self.you_map.active_site != site_id {
            self.you_map.active_site = site_id;
        }
    }

    pub fn you_posts(&self) -> &HashMap<u64, String> {
        &self.you_map.flat_you_posts
    }

    pub fn site_board_you_posts(
        &self,
    ) -> &HashMap<(crate::model::api::SiteId, String), std::sync::Arc<HashMap<u64, String>>> {
        &self.you_map.by_site_board
    }

    pub fn you_map(&self) -> &YouPostMap {
        &self.you_map
    }

    pub fn you_posts_loaded(&self) -> bool {
        self.you_posts_loaded
    }

    pub fn selected_posts(&self) -> &std::collections::BTreeSet<u64> {
        self.stream.selected_keys()
    }

    pub fn screenshot_status(&self) -> Option<&str> {
        self.screenshot_status.as_deref()
    }

    pub fn screenshot_status_set_at(&self) -> Option<std::time::Instant> {
        self.screenshot_status_set_at
    }

    pub fn latest_screenshot_seq(&self) -> u64 {
        self.latest_screenshot_seq
    }

    pub fn auth_recovery(&self) -> Option<&scry_core::AuthRecoveryState> {
        self.auth_recovery.as_ref()
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    pub fn show_archive_subposts(&self) -> bool {
        self.show_archive_subposts
    }

    pub fn cross_quote_states(&self) -> &HashMap<u64, CrossQuoteState> {
        &self.cross_quote_states
    }

    pub fn cross_threads(&self) -> &HashMap<(String, u64), std::sync::Arc<Thread>> {
        &self.cross_threads
    }

    pub fn cross_threads_replies(&self) -> &HashMap<(String, u64), std::sync::Arc<ThreadRepliesMap>> {
        &self.cross_threads_replies
    }

    pub fn negative_cross_posts(&self) -> &std::collections::HashSet<(String, u64)> {
        &self.negative_cross_posts
    }

    /// Returns the dirty post numbers accumulated since `seen_epoch` (`revisions().layout_epoch`),
    /// degrading to [`DirtyPosts::All`] when a full-tab invalidation occurred after `seen_epoch`
    /// or when `seen_epoch` fell behind [`DIRTY_POST_RING_CAPACITY`].
    pub fn dirty_posts_since(&self, seen_epoch: u64) -> DirtyPosts<'_> {
        if seen_epoch >= self.revisions.layout_epoch {
            return DirtyPosts::None;
        }
        if seen_epoch < self.dirty_all_epoch || seen_epoch < self.dirty_base_epoch {
            return DirtyPosts::All;
        }
        let offset = (seen_epoch - self.dirty_base_epoch) as usize;
        if offset >= self.dirty_posts_buf.len() {
            DirtyPosts::None
        } else {
            DirtyPosts::Posts(&self.dirty_posts_buf[offset..])
        }
    }

    /// Marks a single root post `post_no` layout-dirty in $O(1)$, advancing `layout_epoch`.
    pub fn invalidate_post_layout(&mut self, post_no: u64) {
        if self.dirty_posts_buf.last() == Some(&post_no)
            && self.revisions.layout_epoch > self.dirty_all_epoch
        {
            self.revisions.layout_epoch = self.revisions.layout_epoch.saturating_add(1);
            if self.dirty_posts_buf.len() >= DIRTY_POST_RING_CAPACITY {
                self.dirty_posts_buf.remove(0);
                self.dirty_base_epoch = self.dirty_base_epoch.saturating_add(1);
            }
            self.dirty_posts_buf.push(post_no);
            return;
        }
        if self.dirty_posts_buf.len() >= DIRTY_POST_RING_CAPACITY {
            self.dirty_posts_buf.remove(0);
            self.dirty_base_epoch = self.dirty_base_epoch.saturating_add(1);
        }
        self.dirty_posts_buf.push(post_no);
        self.revisions.layout_epoch = self.revisions.layout_epoch.saturating_add(1);
    }

    /// Marks a slice of root posts layout-dirty, automatically upgrading to [`Self::invalidate_all_layouts`]
    /// if `post_nos.len()` exceeds [`DIRTY_POST_RING_CAPACITY`].
    pub fn invalidate_posts_layout(&mut self, post_nos: &[u64]) {
        if post_nos.is_empty() {
            return;
        }
        if post_nos.len() > DIRTY_POST_RING_CAPACITY {
            self.invalidate_all_layouts();
            return;
        }
        for &no in post_nos {
            self.invalidate_post_layout(no);
        }
    }

    /// Invalidates all cached card layouts on this tab (`DirtyPosts::All`), advancing `layout_epoch`.
    pub fn invalidate_all_layouts(&mut self) {
        self.revisions.layout_epoch = self.revisions.layout_epoch.saturating_add(1);
        self.dirty_all_epoch = self.revisions.layout_epoch;
        self.dirty_base_epoch = self.revisions.layout_epoch;
        self.dirty_posts_buf.clear();
    }

    /// Invalidates layouts of all root posts that currently have expanded media on this tab.
    pub fn invalidate_expanded_media_layouts(&mut self) {
        if self.stream.expanded_media.is_empty() {
            return;
        }
        let mut roots: Vec<u64> = self
            .stream
            .expanded_media
            .iter()
            .map(|k| k.item_key)
            .collect();
        roots.sort_unstable();
        roots.dedup();
        self.invalidate_posts_layout(&roots);
    }

    pub(crate) fn bump_route_epoch(&mut self) {
        self.revisions.route_epoch = self.revisions.route_epoch.saturating_add(1);
        self.revisions.stream_items_epoch = self.revisions.stream_items_epoch.saturating_add(1);
        self.revisions.comments_epoch = self.revisions.comments_epoch.saturating_add(1);
        self.invalidate_all_layouts();
    }

    pub(crate) fn bump_stream_items_epoch(&mut self) {
        self.revisions.stream_items_epoch = self.revisions.stream_items_epoch.saturating_add(1);
    }

    pub(crate) fn bump_comments_for_posts(&mut self, post_nos: &[u64]) {
        self.revisions.comments_epoch = self.revisions.comments_epoch.saturating_add(1);
        self.invalidate_posts_layout(post_nos);
    }

    pub(crate) fn bump_all_comments_and_layouts(&mut self) {
        self.revisions.comments_epoch = self.revisions.comments_epoch.saturating_add(1);
        self.invalidate_all_layouts();
    }

    pub(crate) fn bump_draft_epoch(&mut self) {
        self.revisions.draft_epoch = self.revisions.draft_epoch.saturating_add(1);
    }

    pub(crate) fn bump_focus_epoch(&mut self) {
        self.revisions.focus_epoch = self.revisions.focus_epoch.saturating_add(1);
    }

    /// Ensures default viewport dimensions are populated when restoring or activating a tab.
    pub fn ensure_default_viewport(&mut self, default_width: f32, default_height: f32) {
        if self.stream.viewport_width <= 0.0 {
            self.stream.viewport_width = default_width;
        }
        if self.stream.viewport_height <= 0.0 {
            self.stream.viewport_height = default_height;
        }
    }

    /// Updates viewport dimensions, invalidating expanded media layouts when height changes.
    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        let h_changed = (self.stream.viewport_height - height).abs() >= 1.0;
        self.stream.viewport_width = width;
        self.stream.viewport_height = height;
        self.stream.grid_inner_width = None;
        if h_changed && !self.stream.expanded_media.is_empty() {
            self.invalidate_expanded_media_layouts();
        }
    }

    pub fn grid_inner_width(&self) -> Option<f32> {
        self.stream.grid_inner_width
    }

    pub fn set_grid_inner_width(&mut self, width: Option<f32>) {
        self.stream.grid_inner_width = width;
    }

    pub fn set_content_height(&mut self, content_height: f32) {
        self.stream.content_height = content_height;
    }

    pub fn set_scroll_y(&mut self, scroll_y: f32) {
        self.stream.scroll_y = scroll_y.max(0.0);
    }

    pub fn scroll_by_delta(&mut self, delta: f32) {
        self.stream.scroll_y = (self.stream.scroll_y + delta).max(0.0);
    }

    pub fn reset_scroll_and_focus(&mut self) {
        self.stream.scroll_y = 0.0;
        self.stream.focused_idx = 0;
        self.stream.sub_focus = None;
        self.stream.active_attachments.clear();
        self.bump_focus_epoch();
    }

    pub fn focus_item(&mut self, idx: usize) {
        if self.stream.focused_idx != idx || self.stream.sub_focus.is_some() {
            self.stream.focused_idx = idx;
            self.stream.sub_focus = None;
            self.bump_focus_epoch();
        }
    }

    pub fn focus_reply_item(&mut self, idx: usize, nested_path: NestedReplyPath) {
        if self.stream.focused_idx != idx
            || self.stream.sub_focus.as_deref() != Some(nested_path.as_slice())
        {
            self.stream.focused_idx = idx;
            self.stream.sub_focus = Some(nested_path);
            self.bump_focus_epoch();
        }
    }

    pub fn set_suppress_next_scroll_focus_clamp(&mut self, suppress: bool) {
        self.stream.suppress_next_scroll_focus_clamp = suppress;
    }

    pub fn take_suppress_next_scroll_focus_clamp(&mut self) -> bool {
        std::mem::take(&mut self.stream.suppress_next_scroll_focus_clamp)
    }

    /// Updates stream viewport metrics from a scrolled event and returns deadband & clamp flags.
    pub fn record_scrolled_viewport(
        &mut self,
        scroll_y: f32,
        viewport_y: f32,
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
        extra_suppress_clamp: bool,
    ) -> ScrolledViewportInfo {
        let effective_content_h = if content_height > 0.0 {
            content_height
        } else {
            self.stream.content_height
        };
        let y_unchanged = (self.stream.scroll_y - scroll_y).abs() < 0.5;
        let within_deadband = self.stream.is_within_scroll_deadband(
            scroll_y,
            viewport_width,
            viewport_height,
            effective_content_h,
        );
        let suppress_clamp =
            std::mem::take(&mut self.stream.suppress_next_scroll_focus_clamp) || extra_suppress_clamp;
        self.stream.scroll_y = scroll_y;
        self.stream.viewport_y = viewport_y;
        self.stream.viewport_height = viewport_height;
        self.stream.viewport_width = viewport_width;
        self.stream.content_height = effective_content_h;
        ScrolledViewportInfo {
            within_deadband,
            y_unchanged,
            suppress_clamp,
        }
    }

    /// Applies a resolved two-phase widget placement scroll `delta` to `scroll_y`, updating
    /// `content_height`/`viewport_height` and arming `suppress_next_scroll_focus_clamp`.
    pub fn apply_resolved_scroll_delta(
        &mut self,
        delta: f32,
        live_content_height: Option<f32>,
        live_viewport_height: Option<f32>,
        clear_realign: bool,
    ) {
        if let Some(h) = live_content_height.filter(|&h| h > 0.0) {
            self.stream.content_height = h;
        }
        if let Some(vh) = live_viewport_height.filter(|&vh| vh > 0.0) {
            self.stream.viewport_height = vh;
        }
        let max_scroll = (self.stream.content_height - self.stream.viewport_height).max(0.0);
        let base_y = if self.stream.content_height > 0.0
            && self.stream.scroll_y >= self.stream.content_height
        {
            max_scroll
        } else {
            self.stream.scroll_y
        };
        self.stream.scroll_y = if max_scroll > 0.0 && delta > 0.0 {
            (base_y + delta).clamp(0.0, max_scroll)
        } else {
            (base_y + delta).max(0.0)
        };
        if clear_realign {
            self.stream.pending_scroll_realign = None;
        }
        self.stream.suppress_next_scroll_focus_clamp = true;
    }

    /// Clamps `focused_idx` against precomputed `(orig_idx, top, bottom)` bounds, clearing
    /// `sub_focus` and advancing `focus_epoch` if focus moved.
    pub fn clamp_focus_to_bounds(
        &mut self,
        raw_bounds: &[(usize, f32, f32)],
        raw_total_height: f32,
    ) -> bool {
        if self
            .stream
            .clamp_focus_to_viewport_bounds(raw_bounds, raw_total_height)
        {
            self.stream.sub_focus = None;
            self.bump_focus_epoch();
            true
        } else {
            false
        }
    }

    /// Mutates the tab's [`PostDraft`] and atomically advances `draft_epoch` whenever editor-visible
    /// or CAPTCHA-visible state changes.
    pub fn update_draft<R>(&mut self, f: impl FnOnce(&mut PostDraft) -> R) -> R {
        let prev_open = self.draft.is_open;
        let prev_collapsed = self.draft.is_collapsed;
        let prev_preview = self.draft.preview_mode;
        let prev_captcha_focused = self.draft.captcha_focused;
        let prev_comment = self.draft.comment.clone();
        let prev_challenge_id = self
            .draft
            .captcha_challenge
            .as_ref()
            .map(|c| c.challenge.clone());
        let out = f(&mut self.draft);
        let next_challenge_id = self
            .draft
            .captcha_challenge
            .as_ref()
            .map(|c| c.challenge.as_str());
        if self.draft.is_open != prev_open
            || self.draft.is_collapsed != prev_collapsed
            || self.draft.preview_mode != prev_preview
            || self.draft.captcha_focused != prev_captcha_focused
            || self.draft.comment != prev_comment
            || prev_challenge_id.as_deref() != next_challenge_id
        {
            self.bump_draft_epoch();
        }
        out
    }

    /// Synchronizes `draft.comment` and `draft.comment_cursor` from an interactive toolkit editor
    /// without forcing a synthetic editor recreation on the originating view.
    pub fn sync_draft_from_editor(
        &mut self,
        new_comment: Option<String>,
        start_byte: usize,
        end_byte: usize,
    ) {
        if let Some(text) = new_comment
            && self.draft.comment != text
        {
            self.draft.comment = text;
            self.bump_draft_epoch();
        }
        self.draft.set_comment_cursor_bytes(start_byte, end_byte);
    }

    /// Seeds unread counts from a persisted/shell [`scry_core::TabBadge`] when `unread_count == 0`.
    pub fn seed_unread_from_badge(&mut self, primary_count: usize, highlight_count: usize) {
        if self.unread_count == 0 && primary_count > 0 {
            self.unread_count = primary_count;
            self.unread_you_count = highlight_count;
        }
    }

    /// Restores unread counts and dead-tab flag from a persisted [`scry_core::TabBadge`].
    pub fn restore_persisted_badge(&mut self, badge: &scry_core::TabBadge) {
        let is_dead = badge.alert_label.is_some();
        if badge.primary_count > 0 || badge.highlight_count > 0 || is_dead {
            self.unread_count = badge.primary_count;
            self.unread_you_count = badge.highlight_count;
            if is_dead {
                self.mark_dead();
            }
        }
    }

    pub fn set_view_mode_raw(&mut self, mode: ThreadViewMode) {
        if self.view_mode != mode {
            self.view_mode = mode;
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn set_search_filter(&mut self, query: String) {
        if self.search_filter != query {
            self.search_filter = query;
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn set_in_page_search_query(&mut self, query: String) {
        if self.in_page_search_query != query {
            self.in_page_search_matcher = scry_runtime::CompiledTextMatcher::compile_search(&query);
            self.in_page_search_query = query;
            if self.in_page_search_highlight {
                self.invalidate_all_layouts();
            }
        }
    }

    pub fn set_in_page_search_highlight(&mut self, enabled: bool) {
        if self.in_page_search_highlight != enabled {
            self.in_page_search_highlight = enabled;
            self.invalidate_all_layouts();
        }
    }

    pub fn set_show_archive_subposts(&mut self, show: bool) {
        if self.show_archive_subposts != show {
            self.show_archive_subposts = show;
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn set_auth_recovery(&mut self, banner: Option<scry_core::AuthRecoveryState>) {
        if self.auth_recovery != banner {
            self.auth_recovery = banner;
            self.invalidate_all_layouts();
        }
    }

    pub fn set_auth_recovery_status_feedback(&mut self, feedback: Option<String>) {
        if let Some(ref mut rec) = self.auth_recovery {
            let prev = rec.status_feedback.clone();
            rec.set_status_feedback(feedback);
            if rec.status_feedback != prev {
                self.invalidate_all_layouts();
            }
        }
    }

    pub fn set_load_error(&mut self, err: Option<String>) {
        if self.load_error != err {
            self.load_error = err;
            self.invalidate_all_layouts();
        }
    }

    pub fn ingest_route_load_error(&mut self, error: &crate::model::api::ChanTaskError) {
        if let crate::model::api::ChanTaskError::CloudflareChallenge {
            domain,
            url,
            message,
        } = error
        {
            self.load_error = None;
            self.set_auth_recovery(Some(chan_auth_recovery_for_challenge(
                domain,
                url,
                Some(message.as_str()),
            )));
        } else {
            self.auth_recovery = None;
            self.set_load_error(Some(error.to_string()));
        }
    }

    pub fn set_latest_screenshot_seq(&mut self, seq: u64) {
        self.latest_screenshot_seq = seq;
    }

    pub fn set_you_posts_loaded(&mut self, loaded: bool) {
        self.you_posts_loaded = loaded;
    }

    pub fn sync_cross_board_you_map(&mut self, board_code: &str, map: HashMap<u64, String>) {
        self.sync_cross_board_you_arc(board_code, std::sync::Arc::new(map));
    }

    pub fn sync_cross_board_you_arc(
        &mut self,
        board_code: &str,
        map: std::sync::Arc<HashMap<u64, String>>,
    ) {
        let site = self.you_map.active_site.clone();
        self.sync_site_board_you_arc(&site, board_code, map);
    }

    pub fn sync_site_board_you_arc(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: &str,
        map: std::sync::Arc<HashMap<u64, String>>,
    ) {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        if clean_b.is_empty() {
            return;
        }
        let prev = self
            .you_map
            .by_site_board
            .insert((site_id.clone(), clean_b), std::sync::Arc::clone(&map));
        let same = prev
            .as_ref()
            .is_some_and(|p| std::sync::Arc::ptr_eq(p, &map) || **p == *map);
        if !same {
            self.bump_all_comments_and_layouts();
        }
    }

    pub fn update_cross_board_you_post(
        &mut self,
        board_code: &str,
        post_no: u64,
        password: Option<String>,
        shared_arc: Option<std::sync::Arc<HashMap<u64, String>>>,
    ) {
        let site = self.you_map.active_site.clone();
        self.update_cross_board_you_post_for_site(&site, board_code, post_no, password, shared_arc);
    }

    pub fn update_cross_board_you_post_for_site(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: &str,
        post_no: u64,
        password: Option<String>,
        shared_arc: Option<std::sync::Arc<HashMap<u64, String>>>,
    ) {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        let key = (site_id.clone(), clean_b.clone());
        if let Some(arc_map) = shared_arc {
            if let std::collections::hash_map::Entry::Occupied(mut entry) =
                self.you_map.by_site_board.entry(key)
            {
                let prev = entry.insert(std::sync::Arc::clone(&arc_map));
                let changed = *prev != *arc_map;
                if changed || self.cross_quote_states.values().any(|cs| cs.board_code() == clean_b) {
                    self.bump_all_comments_and_layouts();
                }
            }
            return;
        }
        if let Some(bm_arc) = self.you_map.by_site_board.get_mut(&key) {
            let bm = std::sync::Arc::make_mut(bm_arc);
            let changed = match password {
                Some(pwd) => bm.insert(post_no, pwd).is_none(),
                None => bm.remove(&post_no).is_some(),
            };
            if changed || self.cross_quote_states.values().any(|cs| cs.board_code() == clean_b) {
                self.bump_all_comments_and_layouts();
            }
        }
    }

    pub fn insert_negative_cross_post(&mut self, board_code: String, raw_no: u64) {
        self.negative_cross_posts.insert((board_code, raw_no));
    }

    pub fn remove_negative_cross_post(&mut self, board_code: &str, raw_no: u64) {
        self.negative_cross_posts
            .remove(&(board_code.to_string(), raw_no));
    }

    fn collapse_unavailable_archive_media_paths(&mut self, post_no: u64) {
        let cross_keys: Vec<u64> = self
            .cross_quote_states
            .iter()
            .filter_map(|(&ck, cs)| {
                let raw_ck_post =
                    crate::model::api::post::decode_archive_subpost_key(cs.post_key())
                        .map(|(n, _)| n)
                        .unwrap_or(cs.post_key());
                (cs.post_key() == post_no || raw_ck_post == post_no).then_some(ck)
            })
            .collect();
        self.retain_media_paths(|p| {
            p.last()
                .is_none_or(|&tip| tip != post_no && !cross_keys.contains(&tip))
        });
        self.bump_all_comments_and_layouts();
    }

    /// Replaces an already-loaded cross-thread `Arc<Thread>` snapshot with an updated shared `Arc`
    /// from `PublicRepoCaches` (avoiding duplicate `Arc::make_mut` deep-clones across public tabs).
    pub fn sync_updated_cross_thread(
        &mut self,
        board_code: &str,
        thread_no: u64,
        updated_thread: std::sync::Arc<Thread>,
        unavailable_post_no: u64,
    ) -> bool {
        let clean = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        if let Some(slot) = self.cross_threads.get_mut(&(clean, thread_no)) {
            *slot = updated_thread;
            self.collapse_unavailable_archive_media_paths(unavailable_post_no);
            true
        } else {
            false
        }
    }

    /// Marks an archive-backed post's original media unavailable on download failure and collapses
    /// any expanded media paths pointing to it.
    pub fn mark_archive_media_unavailable(&mut self, post_no: u64) -> bool {
        self.mark_archive_media_unavailable_scoped(post_no, true)
    }

    /// Scoped variant of [`Self::mark_archive_media_unavailable`]: when `mutate_cross_threads` is
    /// `false` (public tabs backed by `PublicRepoCaches`), only mutates the tab's primary `Thread`
    /// while `sync_updated_cross_thread` swaps shared `Arc<Thread>` handles in `O(1)`.
    pub fn mark_archive_media_unavailable_scoped(
        &mut self,
        post_no: u64,
        mutate_cross_threads: bool,
    ) -> bool {
        let matches_key = |p: &Post| p.stream_key() == post_no || (p.subnum == 0 && p.no == post_no);
        let is_archive_backed = |ext_src: Option<&String>, p: &Post| {
            ext_src.is_some() || p.archive_media_url.is_some() || p.archive_thumb_url.is_some()
        };

        let mut changed_any = false;
        if let Some(td) = self.thread_data_mut() {
            let ext_src = td.external_archive_source.clone();
            for p in &mut td.posts {
                if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                    p.archive_media_unavailable = true;
                    changed_any = true;
                }
            }
        }
        if mutate_cross_threads {
            for th_arc in self.cross_threads.values_mut() {
                if th_arc.posts.iter().any(|p| {
                    matches_key(p) && is_archive_backed(th_arc.external_archive_source.as_ref(), p)
                }) {
                    let th_mut = std::sync::Arc::make_mut(th_arc);
                    let ext_src = th_mut.external_archive_source.clone();
                    for p in &mut th_mut.posts {
                        if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                            p.archive_media_unavailable = true;
                            changed_any = true;
                        }
                    }
                }
            }
        }
        if changed_any {
            self.collapse_unavailable_archive_media_paths(post_no);
        }
        changed_any
    }

    /// Invalidates the appropriate layout cache entries after an original media file finishes downloading.
    pub fn on_original_media_downloaded(&mut self, post_no: u64) {
        if self.archive_threads().is_some()
            || self.stream.expanded_media.iter().any(|k| k.sub_key.is_some())
        {
            self.invalidate_all_layouts();
        } else {
            self.invalidate_post_layout(post_no);
        }
    }

    pub fn clear_expanded_media(&mut self) {
        self.invalidate_expanded_media_layouts();
        self.last_interactively_expanded_media = None;
        self.stream.clear_expanded_media();
    }

    pub fn clear_pending_post_layout_check(&mut self) {
        self.stream.pending_post_layout_check = None;
    }

    pub fn set_body_expanded(&mut self, post_no: u64, expanded: bool) -> bool {
        let changed = self.stream.set_body_expanded(post_no, None, expanded);
        if changed {
            self.bump_comments_for_posts(&[post_no]);
        }
        changed
    }

    /// Computes the current [`scry_core::TabBadge`] for this tab (`unread_count`, `(You)` highlight, and `"404"` alert).
    pub fn tab_badge(&self, external_dead: bool) -> scry_core::TabBadge {
        let effective_dead = external_dead || self.is_dead();
        let effective_you = if self.unread_count > 0 {
            self.unread_you_count
        } else {
            0
        };
        scry_core::TabBadge {
            primary_count: self.unread_count,
            highlight_count: effective_you,
            highlight_label: (effective_you > 0).then(|| "(You)".to_string()),
            alert_label: effective_dead.then(|| "404".to_string()),
        }
    }

    /// Sets `unread_count` and `unread_you_count` directly (e.g. when restoring persisted badge state).
    pub fn set_unread_counts(&mut self, unread_count: usize, unread_you_count: usize) {
        self.unread_count = unread_count;
        self.unread_you_count = if unread_count > 0 {
            unread_you_count
        } else {
            0
        };
    }

    fn affected_posts_for_you_change(&self, post_no: u64) -> Option<Vec<u64>> {
        if self.board_data().is_some() || !self.cross_threads.is_empty() {
            return None;
        }
        let mut affected = vec![post_no];
        if self.post_stream_with_board("").is_some() {
            let idx = self.stream_index();
            if let Some(replies) = idx.replies_map.get(&post_no) {
                for &r in replies {
                    if !affected.contains(&r) {
                        affected.push(r);
                    }
                    if affected.len() > DIRTY_POST_RING_CAPACITY {
                        return None;
                    }
                }
            }
            for (parent_path, q) in self.stream.reply_tree.edges() {
                if (affected.contains(q) || parent_path.iter().any(|p| affected.contains(p)))
                    && let Some(&root) = parent_path.first()
                    && !affected.contains(&root)
                {
                    affected.push(root);
                    if affected.len() > DIRTY_POST_RING_CAPACITY {
                        return None;
                    }
                }
            }
        }
        Some(affected)
    }

    /// Converts a [`scry_core::StreamScrollTarget`] into a toolkit-free [`scry_runtime::ScrollOp`]
    /// honoring this tab's active `view_mode` and `tab_kind`.
    pub fn scroll_target_to_op(
        &self,
        tab_kind: &TabKind,
        target: &scry_core::StreamScrollTarget<NestedReplyPath>,
    ) -> scry_runtime::ScrollOp {
        use scry_core::StreamScrollTarget;
        use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};
        match target {
            StreamScrollTarget::SnapStart => ScrollOp::SnapTop,
            StreamScrollTarget::SnapEnd => ScrollOp::SnapBottom,
            StreamScrollTarget::FocusStep {
                index,
                sub_key,
                is_down,
            } => {
                let slot = if matches!(
                    tab_kind,
                    TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
                ) && self.view_mode != ThreadViewMode::Gallery
                {
                    ScrollSlot::Body
                } else {
                    ScrollSlot::Card
                };
                ScrollOp::AlignItem {
                    item_key: *index as u64,
                    sub_path: sub_key.clone(),
                    slot,
                    mode: ScrollAlignMode::FocusStep { is_down: *is_down },
                }
            }
            StreamScrollTarget::FocusBody {
                index,
                sub_key,
                is_down,
            } => ScrollOp::AlignItem {
                item_key: *index as u64,
                sub_path: sub_key.clone(),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: *is_down },
            },
            StreamScrollTarget::AlignEdge {
                index,
                sub_key,
                align_top,
            } => ScrollOp::AlignItem {
                item_key: *index as u64,
                sub_path: sub_key.clone(),
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge {
                    align_top: *align_top,
                },
            },
            StreamScrollTarget::AlignBody {
                index,
                sub_key,
                align_top,
            } => ScrollOp::AlignItem {
                item_key: *index as u64,
                sub_path: sub_key.clone(),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::AlignEdge {
                    align_top: *align_top,
                },
            },
        }
    }

    pub(crate) fn apply_scroll_target_transition(
        &mut self,
        tab_kind: &TabKind,
        target: scry_core::StreamScrollTarget<NestedReplyPath>,
    ) -> SessionTransition {
        use scry_core::StreamScrollTarget;
        let op = self.scroll_target_to_op(tab_kind, &target);
        self.bump_focus_epoch();
        let mut badge = None;
        match target {
            StreamScrollTarget::SnapStart => {
                self.stream.scroll_y = 0.0;
                self.stream.pending_scroll_realign = None;
                self.stream.suppress_next_scroll_focus_clamp = true;
            }
            StreamScrollTarget::SnapEnd => {
                self.stream.scroll_y = self.stream.content_height.max(1_000_000.0);
                self.stream.pending_scroll_realign = None;
                self.stream.suppress_next_scroll_focus_clamp = true;
                if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                    let _ = self.update_unread_count();
                    badge = Some(self.tab_badge(false));
                }
            }
            StreamScrollTarget::FocusStep { .. }
            | StreamScrollTarget::FocusBody { .. }
            | StreamScrollTarget::AlignEdge { .. }
            | StreamScrollTarget::AlignBody { .. } => {
                self.stream.pending_scroll_realign = Some(target);
                self.stream.suppress_next_scroll_focus_clamp = true;
                if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                    let _ = self.update_unread_count();
                    badge = Some(self.tab_badge(false));
                }
            }
        }
        SessionTransition {
            scroll: Some(op),
            badge,
            auto_title: None,
        }
    }

    /// Returns a reference to any active two-phase scroll realignment target.
    pub fn pending_scroll_realign(
        &self,
    ) -> Option<&scry_core::StreamScrollTarget<NestedReplyPath>> {
        self.stream.pending_scroll_realign.as_ref()
    }

    /// Clears any active two-phase scroll realignment target.
    pub fn clear_pending_scroll_realign(&mut self) {
        self.stream.pending_scroll_realign = None;
    }

    /// Sets an explicit [`scry_core::StreamScrollTarget`] for two-phase scroll realignment.
    pub fn set_pending_scroll_realign_target(
        &mut self,
        target: Option<scry_core::StreamScrollTarget<NestedReplyPath>>,
    ) {
        self.stream.pending_scroll_realign = target;
    }

    /// Consumes a pending two-phase scroll realignment target during a scroll event; when
    /// `should_reemit` is `true`, re-arms realignment and returns the follow-up [`SessionTransition`].
    pub fn resolve_scroll_realign_after_hydration(
        &mut self,
        tab_kind: &TabKind,
        should_reemit: bool,
    ) -> Option<SessionTransition> {
        let target = self.stream.pending_scroll_realign.take()?;
        if should_reemit {
            Some(self.apply_scroll_target_transition(tab_kind, target))
        } else {
            None
        }
    }
    fn stream_key_to_path(key: &scry_core::StreamItemKey<NestedReplyPath>) -> NestedReplyPath {
        match &key.sub_key {
            Some(sub) => sub.clone(),
            None => vec![key.item_key],
        }
    }

    pub fn focused_nested_path(&self) -> Option<&[u64]> {
        self.stream.sub_focus.as_deref()
    }

    pub fn set_focused_nested_path(&mut self, path: Option<NestedReplyPath>) {
        if self.stream.sub_focus != path {
            self.stream.sub_focus = path;
            self.bump_focus_epoch();
        }
    }

    /// Deterministic widget/scroll item key for a `Gallery` attachment tile (`post_key` when
    /// `attachment_idx == 0` for 100% single-file compatibility, hashed `< VIRTUAL_STREAM_SENTINEL_START`
    /// when `attachment_idx >= 1`).
    pub fn gallery_tile_item_key(post_key: u64, attachment_idx: usize) -> u64 {
        if attachment_idx == 0 {
            return post_key;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        "gallery_tile".hash(&mut h);
        post_key.hash(&mut h);
        attachment_idx.hash(&mut h);
        scry_core::clamp_stream_item_key(h.finish())
    }

    /// Returns the active attachment index (`0..attachment_count`) at `path`, defaulting to `0`.
    pub fn active_attachment_at_path(&self, path: &[u64], attachment_count: usize) -> usize {
        self.stream
            .active_attachment_at_path(path, attachment_count)
    }

    /// Sets the active attachment index at `path`, bumping `focus_epoch` and invalidating `root_no` layout.
    pub fn set_active_attachment_at_path(
        &mut self,
        path: NestedReplyPath,
        attachment_idx: usize,
    ) -> bool {
        let root_no = path.first().copied();
        if !self
            .stream
            .set_active_attachment_at_path(path, attachment_idx)
        {
            return false;
        }
        self.bump_focus_epoch();
        if let Some(r_no) = root_no {
            self.invalidate_post_layout(r_no);
        }
        true
    }

    pub fn is_media_expansion_empty(&self) -> bool {
        self.stream.expanded_media.is_empty()
    }

    pub fn set_media_expanded_at_path(&mut self, path: &[u64], expanded: bool) -> bool {
        self.set_attachment_expanded_at_path(path, 0, expanded)
    }

    pub fn set_attachment_expanded_at_path(
        &mut self,
        path: &[u64],
        attachment_idx: usize,
        expanded: bool,
    ) -> bool {
        let Some(&root_no) = path.first() else {
            return false;
        };
        let sub_key = (path.len() > 1).then(|| path.to_vec());
        let changed = self
            .stream
            .set_attachment_expanded(root_no, sub_key, attachment_idx, expanded);
        if changed {
            self.invalidate_post_layout(root_no);
        }
        changed
    }

    pub fn expanded_media_paths(&self) -> Vec<NestedReplyPath> {
        let mut paths: Vec<NestedReplyPath> = self
            .stream
            .expanded_media
            .iter()
            .map(Self::stream_key_to_path)
            .collect();
        paths.sort();
        paths.dedup();
        paths
    }

    /// Returns `true` if any currently expanded media path in this session (across `Thread`,
    /// `Container` merged stream, `Board` index, `Archive`, or resolved inline cross-thread quotes)
    /// points to a `.gif` attachment.
    pub fn has_expanded_gif(&self) -> bool {
        if self.stream.expanded_media.is_empty() {
            return false;
        }
        let is_gif_ext = |ext: Option<&str>| ext.is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
        let post_att_is_gif = |p: &Post, att_idx: usize| -> bool {
            if let Some(att) = p.attachments.get(att_idx) {
                is_gif_ext(Some(att.ext.as_str()))
            } else {
                att_idx == 0 && is_gif_ext(p.ext.as_deref())
            }
        };
        let targets: Vec<(u64, usize)> = self
            .stream
            .expanded_media
            .iter()
            .filter_map(|k| {
                let raw = Self::stream_key_to_path(k).last().copied()?;
                let resolved = self
                    .cross_quote_states
                    .get(&raw)
                    .map_or(raw, |cs| cs.post_key());
                Some((resolved, k.attachment_idx))
            })
            .collect();

        if let Some(thread) = self.thread_data()
            && thread.posts.iter().any(|p| {
                targets.iter().any(|&(t_no, att_idx)| {
                    (p.no == t_no || p.stream_key() == t_no) && post_att_is_gif(p, att_idx)
                })
            })
        {
            return true;
        }
        if self.merged_posts().iter().any(|item| {
            targets.iter().any(|&(t_no, att_idx)| {
                (item.post.no == t_no || item.post.stream_key() == t_no)
                    && post_att_is_gif(&item.post, att_idx)
            })
        }) {
            return true;
        }
        if self.cross_threads.values().any(|ct| {
            ct.posts.iter().any(|p| {
                targets
                    .iter()
                    .any(|&(t_no, att_idx)| p.no == t_no && post_att_is_gif(p, att_idx))
            })
        }) {
            return true;
        }
        if let Some(board) = self.board_data()
            && board.threads.iter().any(|t| {
                t.posts.iter().any(|p| {
                    targets
                        .iter()
                        .any(|&(t_no, att_idx)| p.no == t_no && post_att_is_gif(p, att_idx))
                })
            })
        {
            return true;
        }
        if let Some(records) = self.archive_threads()
            && records.iter().any(|r| {
                targets.iter().any(|&(t_no, att_idx)| {
                    att_idx == 0 && r.thread_no == t_no && is_gif_ext(r.op_media_ext.as_deref())
                })
            })
        {
            return true;
        }
        false
    }

    pub fn retain_media_paths(&mut self, mut pred: impl FnMut(&[u64]) -> bool) {
        self.stream
            .expanded_media
            .retain(|k| pred(&Self::stream_key_to_path(k)));
        self.stream
            .zoomed_media
            .retain(|k| pred(&Self::stream_key_to_path(k)));
        self.stream.retain_active_attachments(&mut pred);
        if self
            .last_interactively_expanded_media
            .as_ref()
            .is_some_and(|(path, _)| !pred(path))
        {
            self.last_interactively_expanded_media = None;
        }
    }

    pub fn last_interactively_expanded_media(&self) -> Option<(&[u64], usize)> {
        self.last_interactively_expanded_media
            .as_ref()
            .map(|(p, idx)| (p.as_slice(), *idx))
    }

    pub fn set_pending_scroll_target(&mut self, post_no: u64) {
        self.pending_scroll_target = Some(post_no);
        self.pending_scroll_target_seq = self.pending_scroll_target_seq.wrapping_add(1);
        self.stream.suppress_next_scroll_focus_clamp = true;
    }

    pub fn set_pending_media_check(&mut self, path: NestedReplyPath) {
        let attachment_idx = self
            .stream
            .active_attachments
            .get(&path)
            .copied()
            .unwrap_or(0);
        self.set_pending_attachment_media_check(path, attachment_idx);
    }

    pub fn set_pending_attachment_media_check(
        &mut self,
        path: NestedReplyPath,
        attachment_idx: usize,
    ) {
        let item_key = path.first().copied().unwrap_or(0);
        let is_expanded = self
            .attachment_expansion_mode_at_path(&path, attachment_idx)
            .is_expanded();
        let sub_key = (path.len() > 1).then_some(path);
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.stream
            .set_post_layout_check(scry_core::StreamPostLayoutCheck::ExpandedMedia {
                index: self.stream.focused_idx,
                item_key,
                sub_key,
                attachment_idx,
                is_expanded,
            });
    }

    pub fn set_pending_expand_check(&mut self, path: NestedReplyPath) {
        let item_key = path.first().copied().unwrap_or(0);
        let sub_key = (path.len() > 1).then_some(path);
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.stream
            .set_post_layout_check(scry_core::StreamPostLayoutCheck::ExpandedCard {
                index: self.stream.focused_idx,
                item_key,
                sub_key,
            });
    }

    pub fn set_pending_collapse_check(&mut self, path: NestedReplyPath) {
        let item_key = path.first().copied().unwrap_or(0);
        let sub_key = (path.len() > 1).then_some(path);
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.stream
            .set_post_layout_check(scry_core::StreamPostLayoutCheck::CollapsedCard {
                index: self.stream.focused_idx,
                item_key,
                sub_key,
            });
    }

    pub fn pending_media_check_path(&self) -> Option<NestedReplyPath> {
        match &self.stream.pending_post_layout_check {
            Some(scry_core::StreamPostLayoutCheck::ExpandedMedia {
                item_key, sub_key, ..
            }) => Some(sub_key.clone().unwrap_or_else(|| vec![*item_key])),
            _ => None,
        }
    }

    pub fn pending_expand_check_path(&self) -> Option<NestedReplyPath> {
        match &self.stream.pending_post_layout_check {
            Some(scry_core::StreamPostLayoutCheck::ExpandedCard {
                item_key, sub_key, ..
            }) => Some(sub_key.clone().unwrap_or_else(|| vec![*item_key])),
            _ => None,
        }
    }

    pub fn pending_collapse_check_path(&self) -> Option<NestedReplyPath> {
        match &self.stream.pending_post_layout_check {
            Some(scry_core::StreamPostLayoutCheck::CollapsedCard {
                item_key, sub_key, ..
            }) => Some(sub_key.clone().unwrap_or_else(|| vec![*item_key])),
            _ => None,
        }
    }

    pub fn set_cross_quote_state(&mut self, child_key: u64, state: CrossQuoteState) {
        self.cross_quote_states.insert(child_key, state);
        let mut roots = Vec::new();
        for (parent_path, q) in self.stream.reply_tree.edges() {
            if (*q == child_key || parent_path.contains(&child_key))
                && let Some(&root) = parent_path.first()
                && !roots.contains(&root)
            {
                roots.push(root);
            }
        }
        if roots.is_empty() {
            self.bump_all_comments_and_layouts();
        } else {
            self.bump_comments_for_posts(&roots);
        }
    }

    pub fn insert_cross_thread(
        &mut self,
        board_code: &str,
        thread_no: u64,
        thread: std::sync::Arc<Thread>,
    ) {
        let clean = board_code.trim().trim_matches('/').to_ascii_lowercase();
        let rmap = thread.replies_map();
        self.cross_threads
            .insert((clean.clone(), thread_no), thread);
        self.cross_threads_replies.insert((clean, thread_no), rmap);
        self.bump_all_comments_and_layouts();
    }

    /// Resolves a cross-thread child key (`CROSS_THREAD_KEY_TAG`) to `(&Post, thread_no, board_code)`
    /// when its target thread is loaded in `self.cross_threads`.
    pub fn cross_post_by_child_key(&self, child_key: u64) -> Option<(&Post, u64, &str)> {
        let CrossQuoteState::Resolved {
            board_code,
            thread_no,
            post_key,
        } = self.cross_quote_states.get(&child_key)?
        else {
            return None;
        };
        let thread = self
            .cross_threads
            .get(&(board_code.clone(), *thread_no))?;
        let post = thread.find_post(*post_key)?;
        Some((post, *thread_no, board_code.as_str()))
    }

    /// Resolves the post, board code, thread number, and owning `Thread` (when single-thread or cross-thread)
    /// at the tip of `path`.
    pub fn post_and_thread_at_path<'a>(
        &'a self,
        tab_kind: &'a TabKind,
        path: &[u64],
    ) -> Option<(&'a Post, String, u64, Option<&'a Thread>)> {
        let &last_key = path.last()?;
        if crate::model::api::post::is_cross_thread_child_key(last_key) {
            let CrossQuoteState::Resolved {
                board_code,
                thread_no,
                post_key,
            } = self.cross_quote_states.get(&last_key)?
            else {
                return None;
            };
            let thread = self
                .cross_threads
                .get(&(board_code.clone(), *thread_no))?;
            let post = thread.find_post(*post_key)?;
            return Some((post, board_code.clone(), *thread_no, Some(thread.as_ref())));
        }
        let stream = self.post_stream(tab_kind)?;
        let item = stream.find_by_no(last_key)?;
        let opt_thread = match stream {
            PostStream::SingleThread { thread, .. } => Some(thread),
            PostStream::MergedContainer(_) => None,
        };
        Some((
            item.post,
            item.board_code.to_string(),
            item.thread_no,
            opt_thread,
        ))
    }

    pub fn with_thread(thread: Thread) -> Self {
        let mut s = Self {
            route: RouteSession::Thread(ThreadSession {
                thread: Some(thread),
                ..Default::default()
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_board(page: IndexPage) -> Self {
        let mut s = Self {
            route: RouteSession::Board(BoardSession { page: Some(page) }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_catalog(threads: Vec<CatalogThread>) -> Self {
        let mut s = Self {
            route: RouteSession::Catalog(CatalogSession {
                threads: Some(threads),
                sort: CatalogSort::BumpOrder,
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_archive(threads: Vec<ArchivedThreadRecord>) -> Self {
        let mut s = Self {
            route: RouteSession::Archive(ArchiveSession {
                threads: Some(threads),
                ..Default::default()
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn with_merged(posts: Vec<MergedPostItem>) -> Self {
        let mut s = Self {
            route: RouteSession::ContainerMerged(ContainerMergedSession {
                posts,
                thread_ids: Vec::new(),
            }),
            ..Default::default()
        };
        s.bump_route_epoch();
        s
    }

    pub fn thread_session(&self) -> Option<&ThreadSession> {
        match &self.route {
            RouteSession::Thread(s) => Some(s),
            _ => None,
        }
    }

    fn thread_session_mut(&mut self) -> &mut ThreadSession {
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

    fn thread_data_mut(&mut self) -> Option<&mut Thread> {
        match &mut self.route {
            RouteSession::Thread(s) => s.thread.as_mut(),
            _ => None,
        }
    }

    pub fn set_thread_data(&mut self, thread: Option<Thread>) {
        if thread.is_some() {
            self.auth_recovery = None;
            self.load_error = None;
        }
        self.thread_session_mut().thread = thread;
        self.bump_route_epoch();
    }

    pub fn pending_target_post(&self) -> Option<u64> {
        self.thread_session().and_then(|s| s.pending_target_post)
    }

    pub fn set_pending_target_post(&mut self, post_no: Option<u64>) {
        self.thread_session_mut().pending_target_post = post_no;
    }

    pub fn last_auto_thread_title(&self) -> Option<&str> {
        self.thread_session()
            .and_then(|s| s.last_auto_title.as_deref())
    }

    pub fn set_last_auto_thread_title(&mut self, title: Option<String>) {
        self.thread_session_mut().last_auto_title = title;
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

    pub fn set_last_refresh_at(&mut self, at: std::time::Instant) {
        self.thread_session_mut().last_refresh_at = at;
    }

    pub fn mark_dead(&mut self) {
        self.thread_session_mut().is_dead = true;
    }

    /// Initializes an empty [`RouteSession::Thread`] when restoring an inactive thread tab so
    /// periodic `AutoUpdateTick` polling recognizes it without waiting for tab activation.
    pub fn ensure_thread_route(&mut self) {
        let _ = self.thread_session_mut();
    }

    pub fn board_session(&self) -> Option<&BoardSession> {
        match &self.route {
            RouteSession::Board(s) => Some(s),
            _ => None,
        }
    }

    fn board_session_mut(&mut self) -> &mut BoardSession {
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
        if page.is_some() {
            self.auth_recovery = None;
            self.load_error = None;
        }
        self.board_session_mut().page = page;
        self.bump_route_epoch();
    }

    pub fn catalog_session(&self) -> Option<&CatalogSession> {
        match &self.route {
            RouteSession::Catalog(s) => Some(s),
            _ => None,
        }
    }

    fn catalog_session_mut(&mut self) -> &mut CatalogSession {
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
        if threads.is_some() {
            self.auth_recovery = None;
            self.load_error = None;
        }
        self.catalog_session_mut().threads = threads;
        self.bump_route_epoch();
    }

    pub fn catalog_sort(&self) -> CatalogSort {
        self.catalog_session().map(|s| s.sort).unwrap_or_default()
    }

    pub fn set_catalog_sort(&mut self, sort: CatalogSort) {
        self.catalog_session_mut().sort = sort;
        self.bump_stream_items_epoch();
        self.invalidate_all_layouts();
    }

    pub fn archive_session(&self) -> Option<&ArchiveSession> {
        match &self.route {
            RouteSession::Archive(s) => Some(s),
            _ => None,
        }
    }

    fn archive_session_mut(&mut self) -> &mut ArchiveSession {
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
        self.bump_route_epoch();
    }

    pub fn set_archive_loaded(
        &mut self,
        threads: Vec<ArchivedThreadRecord>,
        boards: Vec<String>,
    ) {
        let mut sites: Vec<String> = threads
            .iter()
            .map(|r| r.effective_site().to_string())
            .collect();
        sites.sort();
        sites.dedup();
        self.set_archive_loaded_with_sites(threads, sites, boards);
    }

    pub fn set_archive_loaded_with_sites(
        &mut self,
        threads: Vec<ArchivedThreadRecord>,
        sites: Vec<String>,
        boards: Vec<String>,
    ) {
        let arch = self.archive_session_mut();
        arch.threads = Some(threads);
        arch.sites = sites;
        arch.boards = boards;
        self.bump_route_epoch();
    }

    pub fn begin_archive_scan(&mut self, status_message: String) {
        let arch = self.archive_session_mut();
        arch.is_scanning = true;
        arch.scan_status_message = Some(status_message);
    }

    pub fn complete_archive_scan(
        &mut self,
        result: Result<(Vec<ArchivedThreadRecord>, Vec<String>, String), String>,
    ) {
        let mapped = result.map(|(threads, boards, status)| {
            let mut sites: Vec<String> = threads
                .iter()
                .map(|r| r.effective_site().to_string())
                .collect();
            sites.sort();
            sites.dedup();
            (threads, sites, boards, status)
        });
        self.complete_archive_scan_with_sites(mapped);
    }

    #[allow(clippy::type_complexity)]
    pub fn complete_archive_scan_with_sites(
        &mut self,
        result: Result<(Vec<ArchivedThreadRecord>, Vec<String>, Vec<String>, String), String>,
    ) {
        let arch = self.archive_session_mut();
        arch.is_scanning = false;
        match result {
            Ok((threads, sites, boards, status)) => {
                arch.threads = Some(threads);
                arch.sites = sites;
                arch.boards = boards;
                arch.scan_status_message = Some(status);
                self.bump_route_epoch();
            }
            Err(err_status) => {
                arch.scan_status_message = Some(err_status);
            }
        }
    }

    pub fn remove_archived_thread_record(
        &mut self,
        board_code: &str,
        thread_no: u64,
        status_message: String,
    ) {
        self.remove_archived_thread_record_for_site(None, board_code, thread_no, status_message);
    }

    pub fn remove_archived_thread_record_for_site(
        &mut self,
        site: Option<&str>,
        board_code: &str,
        thread_no: u64,
        status_message: String,
    ) {
        let arch = self.archive_session_mut();
        if let Some(ref mut threads) = arch.threads {
            threads.retain(|t| {
                let site_matches = site.is_none_or(|s| t.effective_site().eq_ignore_ascii_case(s));
                !(site_matches && t.board == board_code && t.thread_no == thread_no)
            });
        }
        arch.scan_status_message = Some(status_message);
        self.bump_stream_items_epoch();
        self.invalidate_all_layouts();
    }

    pub fn set_archive_full_media_only(&mut self, full_media_only: bool) {
        if self.archive_full_media_only() != full_media_only {
            self.archive_session_mut().full_media_only = full_media_only;
            self.stream.focused_idx = 0;
            self.bump_stream_items_epoch();
            self.bump_focus_epoch();
            self.invalidate_all_layouts();
        }
    }

    pub fn toggle_archive_full_media_only(&mut self) -> bool {
        let next = !self.archive_full_media_only();
        self.set_archive_full_media_only(next);
        next
    }

    pub fn close_archive_site_picker(&mut self) {
        if let RouteSession::Archive(ref mut s) = self.route {
            s.site_picker_open = false;
        }
    }

    pub fn close_archive_board_picker(&mut self) {
        if let RouteSession::Archive(ref mut s) = self.route {
            s.board_picker_open = false;
        }
    }

    pub fn archive_sites(&self) -> &[String] {
        self.archive_session()
            .map(|s| s.sites.as_slice())
            .unwrap_or(&[])
    }

    pub fn archive_boards(&self) -> &[String] {
        self.archive_session()
            .map(|s| s.boards.as_slice())
            .unwrap_or(&[])
    }

    pub fn archive_full_media_only(&self) -> bool {
        self.archive_session().is_some_and(|s| s.full_media_only)
    }

    pub fn archive_site_picker_open(&self) -> bool {
        self.archive_session().is_some_and(|s| s.site_picker_open)
    }

    pub fn archive_site_picker_idx(&self) -> usize {
        self.archive_session().map(|s| s.site_picker_idx).unwrap_or(0)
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

    fn merged_session_mut(&mut self) -> &mut ContainerMergedSession {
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
        let (was_empty, prev_focused_key, same_keys, dirty_opt) = {
            let prev = self.merged_posts();
            if prev.is_empty() || posts.is_empty() {
                (true, None, false, None)
            } else {
                let focused_identity = prev.get(self.stream.focused_idx).map(|it| {
                    (
                        it.site_id.clone(),
                        it.board_code.clone(),
                        it.thread_no,
                        it.post.stream_key(),
                    )
                });
                let exact_same_keys = prev.len() == posts.len()
                    && prev.iter().zip(&posts).all(|(a, b)| {
                        a.site_id == b.site_id
                            && a.board_code == b.board_code
                            && a.thread_no == b.thread_no
                            && a.post.stream_key() == b.post.stream_key()
                    });
                if exact_same_keys {
                    let mut dirty = Vec::new();
                    let mut overflow = false;
                    for (old_it, new_it) in prev.iter().zip(&posts) {
                        let old_p = &old_it.post;
                        let new_p = &new_it.post;
                        if old_p.deleted != new_p.deleted
                            || old_p.filedeleted != new_p.filedeleted
                            || old_p.closed != new_p.closed
                            || old_p.archived != new_p.archived
                            || old_p.sticky != new_p.sticky
                            || old_p.com != new_p.com
                        {
                            let k = new_p.stream_key();
                            if !dirty.contains(&k) {
                                dirty.push(k);
                            }
                            if dirty.len() > DIRTY_POST_RING_CAPACITY {
                                overflow = true;
                                break;
                            }
                        }
                    }
                    (
                        false,
                        focused_identity,
                        true,
                        if overflow { None } else { Some(dirty) },
                    )
                } else {
                    let prev_map: std::collections::HashMap<(&str, &str, u64, u64), &Post> = prev
                        .iter()
                        .map(|it| {
                            (
                                (
                                    it.site_id.as_str(),
                                    it.board_code.as_str(),
                                    it.thread_no,
                                    it.post.stream_key(),
                                ),
                                &it.post,
                            )
                        })
                        .collect();
                    let mut dirty = Vec::new();
                    let mut overflow = false;
                    for new_it in &posts {
                        let key_tuple = (
                            new_it.site_id.as_str(),
                            new_it.board_code.as_str(),
                            new_it.thread_no,
                            new_it.post.stream_key(),
                        );
                        let new_p = &new_it.post;
                        match prev_map.get(&key_tuple) {
                            Some(old_p) => {
                                if old_p.deleted != new_p.deleted
                                    || old_p.filedeleted != new_p.filedeleted
                                    || old_p.closed != new_p.closed
                                    || old_p.archived != new_p.archived
                                    || old_p.sticky != new_p.sticky
                                    || old_p.com != new_p.com
                                {
                                    let k = new_p.stream_key();
                                    if !dirty.contains(&k) {
                                        dirty.push(k);
                                    }
                                }
                            }
                            None => {
                                let k = new_p.stream_key();
                                if !dirty.contains(&k) {
                                    dirty.push(k);
                                }
                                for q in new_p.extract_reply_quotes() {
                                    if !dirty.contains(&q) {
                                        dirty.push(q);
                                    }
                                }
                            }
                        }
                        if dirty.len() > DIRTY_POST_RING_CAPACITY {
                            overflow = true;
                            break;
                        }
                    }
                    (
                        false,
                        focused_identity,
                        false,
                        if overflow { None } else { Some(dirty) },
                    )
                }
            }
        };

        let new_len = posts.len();
        self.merged_session_mut().posts = posts;

        if was_empty {
            self.bump_route_epoch();
            return;
        }

        if let Some((ref fs, ref fb, ft, fk)) = prev_focused_key {
            if let Some(new_idx) = self.merged_posts().iter().position(|it| {
                it.site_id == *fs
                    && it.board_code == *fb
                    && it.thread_no == ft
                    && it.post.stream_key() == fk
            }) {
                if new_idx != self.stream.focused_idx {
                    self.stream.focused_idx = new_idx;
                    self.bump_focus_epoch();
                }
            } else if self.stream.focused_idx >= new_len {
                self.stream.focused_idx = new_len.saturating_sub(1);
                self.bump_focus_epoch();
            }
        } else if self.stream.focused_idx >= new_len {
            self.stream.focused_idx = new_len.saturating_sub(1);
            self.bump_focus_epoch();
        }

        if same_keys {
            match dirty_opt {
                Some(dirty_nos) if dirty_nos.is_empty() => {}
                Some(dirty_nos) => self.bump_comments_for_posts(&dirty_nos),
                None => self.bump_all_comments_and_layouts(),
            }
        } else {
            self.bump_stream_items_epoch();
            match dirty_opt {
                Some(dirty_nos) if dirty_nos.is_empty() => {}
                Some(dirty_nos) => self.bump_comments_for_posts(&dirty_nos),
                None => self.bump_all_comments_and_layouts(),
            }
        }
    }

    pub fn set_merged_container_thread_ids(&mut self, thread_ids: Vec<u64>) {
        self.merged_session_mut().thread_ids = thread_ids;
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

        let is_at_bottom = self.stream.content_height > self.stream.viewport_height
            && self.stream.scroll_y > 0.0
            && self.stream.scroll_y >= self.stream.content_height - self.stream.viewport_height - 60.0;

        if is_at_bottom {
            self.unread_count = 0;
            self.unread_you_count = 0;
            return 0;
        }

        let mut max_reached = self.stream.focused_idx;
        if self.stream.scroll_y > 0.0
            && self.stream.content_height > self.stream.viewport_height
            && self.stream.viewport_height > 0.0
        {
            let scroll_bottom = self.stream.scroll_y + self.stream.viewport_height;
            let progress = (scroll_bottom / self.stream.content_height).clamp(0.0, 1.0);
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
    /// Computes an $O(1)$ stream content fingerprint `(len, first_no, last_no, com_sig)` for cache invalidation.
    pub fn stream_fingerprint(&self) -> (usize, u64, u64, usize) {
        let Some(stream) = self.post_stream_with_board("") else {
            return (0, 0, 0, 0);
        };
        let len = stream.len();
        if len == 0 {
            return (0, 0, 0, 0);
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
        (len, first_no, last_no, com_sig)
    }

    /// Returns the cached `StreamIndexData` for the active single-thread or merged container stream,
    /// rebuilding it only when the stream's fingerprint changes.
    pub fn stream_index(&self) -> std::sync::Arc<StreamIndexData> {
        let Some(stream) = self.post_stream_with_board("") else {
            return std::sync::Arc::new(StreamIndexData::default());
        };
        let len = stream.len();
        if len == 0 {
            return std::sync::Arc::new(StreamIndexData::default());
        }
        let fp = self.stream_fingerprint();

        if let Ok(guard) = self.stream_index_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
        {
            return std::sync::Arc::clone(cached);
        }

        let single_thread_replies = match stream {
            PostStream::SingleThread { thread, .. } => Some(thread.replies_map()),
            PostStream::MergedContainer(_) => None,
        };
        let mut total_images = 0usize;
        let mut replies_map: HashMap<u64, Vec<u64>> = match &single_thread_replies {
            Some(precomputed) => (**precomputed).clone(),
            None => HashMap::with_capacity(len / 2),
        };
        let mut clean_comments: HashMap<u64, String> = HashMap::with_capacity(len);
        let mut local_quotes_by_post: HashMap<u64, Vec<u64>> = HashMap::with_capacity(len / 2);
        let mut post_index_by_no: HashMap<u64, usize> = HashMap::with_capacity(len);
        let mut poster_id_counts: HashMap<String, usize> = HashMap::new();

        for item in stream.iter() {
            let post = item.post;
            let p_key = post.stream_key();
            if post.has_file() {
                total_images += post.attachment_count().max(1);
            }
            if let Some(pid) = post.normalized_poster_id() {
                *poster_id_counts.entry(pid.to_string()).or_insert(0) += 1;
            }
            post_index_by_no.insert(p_key, item.index);
            if single_thread_replies.is_none() {
                for q in post.extract_reply_quotes() {
                    if q != p_key {
                        let list = replies_map.entry(q).or_default();
                        if !list.contains(&p_key) {
                            list.push(p_key);
                        }
                    }
                }
            }
            if let Some(clean) = post.clean_com() {
                if clean.contains(">>") {
                    let mut local_quotes = Vec::new();
                    for word in clean.split_whitespace() {
                        if word.contains(">>")
                            && let Some(QuoteTarget::Local(q_no)) =
                                crate::model::api::post::parse_quote_target(word)
                            && !local_quotes.contains(&q_no)
                        {
                            local_quotes.push(q_no);
                        }
                    }
                    if !local_quotes.is_empty() {
                        local_quotes_by_post.insert(p_key, local_quotes);
                    }
                }
                clean_comments.insert(p_key, clean);
            }
        }

        let unique_poster_ids = poster_id_counts.len();
        let built = std::sync::Arc::new(StreamIndexData {
            fingerprint: fp,
            total_images,
            replies_map,
            clean_comments,
            local_quotes_by_post,
            post_index_by_no,
            poster_id_counts,
            unique_poster_ids,
        });

        if let Ok(mut guard) = self.stream_index_cache.write() {
            *guard = Some(std::sync::Arc::clone(&built));
        }

        built
    }

    /// Returns the cached cleaned comment for `post` in the active stream (or cleans on demand if outside the stream).
    pub fn cached_clean_comment(&self, post: &Post) -> Option<String> {
        post.com.as_ref()?;
        if let Some(clean) = self.stream_index().clean_comments.get(&post.stream_key()) {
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
        let selected_sig = self.stream.selection.state_hash();
        let you_sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.you_map.flat_you_posts.len().hash(&mut h);
            self.you_map.by_site_board.len().hash(&mut h);
            let mut xor_keys = 0u64;
            for &no in self.you_map.flat_you_posts.keys() {
                xor_keys ^= no.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
            for ((s, b), map) in &self.you_map.by_site_board {
                let mut kh = std::collections::hash_map::DefaultHasher::new();
                s.hash(&mut kh);
                b.hash(&mut kh);
                map.len().hash(&mut kh);
                for &no in map.keys() {
                    kh.write_u64(no);
                }
                xor_keys ^= kh.finish();
            }
            xor_keys.hash(&mut h);
            h.finish()
        };
        let filters_sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            filters.len().hash(&mut h);
            for rule in filters {
                rule.signature_hash().hash(&mut h);
            }
            h.finish()
        };

        if let Ok(guard) = self.visibility_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
            && cached.board_code == default_board
            && cached.view_mode == self.view_mode
            && cached.show_archive_subposts == self.show_archive_subposts
            && cached.search_filter == self.search_filter
            && cached.active_poster_id == self.active_poster_id
            && cached.poster_id_filter_only == self.poster_id_filter_only
            && cached.selected_sig == selected_sig
            && cached.you_sig == you_sig
            && cached.filters_sig == filters_sig
        {
            return std::sync::Arc::clone(cached);
        }

        let mut visible_indices = Vec::with_capacity(stream.len());
        let mut visible_you_reply_indices = Vec::new();
        let mut collapsed_stub_reasons = HashMap::new();
        let mut highlighted_post_keys = std::collections::HashSet::new();
        let check_you =
            !self.you_map.flat_you_posts.is_empty() || !self.you_map.by_site_board.is_empty();
        let compiled_search = CompiledSearchFilter::new(&self.search_filter);

        for item in stream.iter() {
            let precleaned_com = idx_data.clean_comments.get(&item.post.no).map(String::as_str);
            if !self.is_post_visible_with_compiled(
                item.post,
                item.board_code,
                self.view_mode,
                &compiled_search,
                precleaned_com,
                filters,
            ) {
                continue;
            }
            if !filters.is_empty() {
                match crate::model::filter::evaluate_post_filter_rules(
                    item.post,
                    item.board_code,
                    filters,
                ) {
                    Some((crate::model::filter::FilterAction::CollapseStub, reason)) => {
                        collapsed_stub_reasons.insert(item.post.stream_key(), reason);
                    }
                    Some((crate::model::filter::FilterAction::Highlight, _)) => {
                        highlighted_post_keys.insert(item.post.stream_key());
                    }
                    _ => {}
                }
            }
            if let Some(ref target_id) = self.active_poster_id
                && item.post.normalized_poster_id() == Some(target_id.as_str())
            {
                highlighted_post_keys.insert(item.post.stream_key());
            }
            visible_indices.push(item.index);
            if check_you
                && (self.is_post_you(item.board_code, item.post)
                    || self.post_quotes_you(item.board_code, item.post))
            {
                visible_you_reply_indices.push(item.index);
            }
        }

        let built = std::sync::Arc::new(StreamVisibilityCache {
            fingerprint: fp,
            board_code: default_board.to_string(),
            view_mode: self.view_mode,
            show_archive_subposts: self.show_archive_subposts,
            search_filter: self.search_filter.clone(),
            active_poster_id: self.active_poster_id.clone(),
            poster_id_filter_only: self.poster_id_filter_only,
            selected_sig,
            you_sig,
            filters_sig,
            visible_indices,
            visible_you_reply_indices,
            collapsed_stub_reasons,
            highlighted_post_keys,
        });

        if let Ok(mut guard) = self.visibility_cache.write() {
            *guard = Some(std::sync::Arc::clone(&built));
        }

        built
    }

    /// Returns the currently cached `StreamVisibilityCache` if its stream fingerprint, view mode,
    /// archive-subpost flag, and search filter match this session (avoiding `board_code`/`filters`
    /// cache thrashing from view-layer body pool syncs), falling back to `stream_visibility("", &[])`.
    pub fn cached_or_default_stream_visibility(&self) -> std::sync::Arc<StreamVisibilityCache> {
        let fp = self.stream_index().fingerprint;
        if fp.0 != 0
            && let Ok(guard) = self.visibility_cache.read()
            && let Some(ref cached) = *guard
            && cached.fingerprint == fp
            && cached.view_mode == self.view_mode
            && cached.show_archive_subposts == self.show_archive_subposts
            && cached.search_filter == self.search_filter
            && cached.active_poster_id == self.active_poster_id
            && cached.poster_id_filter_only == self.poster_id_filter_only
        {
            return std::sync::Arc::clone(cached);
        }
        self.stream_visibility("", &[])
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
                use crate::core::geometry::{
                    GALLERY_CARD_OUTER_WIDTH, GRID_CARD_GAP, GRID_VIEWPORT_PADDING,
                };
                let avail_w = self
                    .stream
                    .effective_grid_inner_width(GRID_VIEWPORT_PADDING, GALLERY_CARD_OUTER_WIDTH);
                let cols = scry_core::compute_uniform_grid_columns(
                    avail_w,
                    GALLERY_CARD_OUTER_WIDTH,
                    GRID_CARD_GAP,
                )
                .max(1);
                let tiles = self.visible_gallery_tiles(&stream, default_board, filters);
                for (tile_i, tile) in tiles.iter().enumerate() {
                    let row_idx = tile_i / cols;
                    let top = 16.0 + (row_idx as f32) * 232.0;
                    let bottom = top + 220.0;
                    raw_bounds.push((tile.item.index, top, bottom));
                }
                let total_rows = tiles.len().div_ceil(cols);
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

        self.clamp_focus_to_bounds(&raw_bounds, raw_total_h)
    }

    /// Returns `true` if `post_no` is tracked as a `(You)` post on the active site in this tab session.
    pub fn is_you_post(&self, post_no: u64) -> bool {
        self.you_map.flat_you_posts.contains_key(&post_no)
    }

    /// Returns the `(SiteId, BoardCode)`-qualified `(You)` map when present.
    pub fn you_posts_for_site_board<'a>(
        &'a self,
        site_id: &crate::model::api::SiteId,
        board_code: &str,
    ) -> Option<&'a HashMap<u64, String>> {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        self.you_map
            .by_site_board
            .get(&(site_id.clone(), clean_b))
            .map(std::sync::Arc::as_ref)
    }

    /// Returns the `(SiteId, BoardCode)`-qualified `(You)` map for `post`, preventing cross-site
    /// and cross-board post number collisions (e.g. `4chan:/v/#500` vs `8chan.moe:/v/#500`).
    pub fn you_posts_for_post<'a>(
        &'a self,
        fallback_board: &str,
        post: &Post,
    ) -> &'a HashMap<u64, String> {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(
            post.effective_board(fallback_board),
        );
        if let Some(ref post_site) = post.site_id {
            if !clean_b.is_empty()
                && let Some(m) = self
                    .you_map
                    .by_site_board
                    .get(&(post_site.clone(), clean_b))
            {
                return m.as_ref();
            }
            if post_site == &self.you_map.active_site && self.you_map.by_site_board.is_empty() {
                return &self.you_map.flat_you_posts;
            }
            return self.you_map.empty_map.as_ref();
        }
        self.you_posts_for_board("", &clean_b)
            .unwrap_or(&self.you_map.flat_you_posts)
    }

    /// `(SiteId, BoardCode)`-qualified `(You)` check for `post`.
    pub fn is_post_you(&self, fallback_board: &str, post: &Post) -> bool {
        self.you_posts_for_post(fallback_board, post)
            .contains_key(&post.no)
    }

    /// `(SiteId, BoardCode)`-qualified `↩ (You)` quote check for `post`.
    pub fn post_quotes_you(&self, fallback_board: &str, post: &Post) -> bool {
        if post.com.is_none() {
            return false;
        }
        let local_you = self.you_posts_for_post(fallback_board, post);
        let eff_site = post.site_id.as_ref().unwrap_or(&self.you_map.active_site);
        for target in post.extract_quote_targets() {
            match target {
                QuoteTarget::Local(q_no) => {
                    let raw_q = crate::model::api::post::decode_archive_subpost_key(q_no)
                        .map(|(n, _)| n)
                        .unwrap_or(q_no);
                    if local_you.contains_key(&q_no) || local_you.contains_key(&raw_q) {
                        return true;
                    }
                }
                QuoteTarget::CrossThread {
                    board_code: ref qb,
                    thread_no: qt,
                    post_no: qp_opt,
                } => {
                    let q_target = qp_opt.unwrap_or(qt);
                    if post.site_id.is_some() {
                        if self
                            .you_posts_for_site_board(eff_site, qb)
                            .is_some_and(|m| m.contains_key(&q_target))
                        {
                            return true;
                        }
                    } else if self.is_you_post_on_board(fallback_board, qb, q_target) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Returns the `(You)` map for `target_board` when known (`Some(&self.you_posts)` when `target_board`
    /// matches `host_board` or when `host_board` is empty and `cross_board_you_posts` has no override;
    /// otherwise `self.cross_board_you_posts.get(&clean_target)`).
    pub fn you_posts_for_board<'a>(
        &'a self,
        host_board: &str,
        target_board: &str,
    ) -> Option<&'a HashMap<u64, String>> {
        let clean_host = crate::model::archive_store::ArchiveStore::clean_board(host_board);
        let clean_target = crate::model::archive_store::ArchiveStore::clean_board(target_board);
        if clean_target.is_empty() {
            return Some(&self.you_map.flat_you_posts);
        }
        let active_key = (self.you_map.active_site.clone(), clean_target);
        if !clean_host.is_empty() {
            if clean_host == active_key.1 {
                Some(&self.you_map.flat_you_posts)
            } else {
                self.you_map
                    .by_site_board
                    .get(&active_key)
                    .map(std::sync::Arc::as_ref)
            }
        } else if let Some(board_map) = self.you_map.by_site_board.get(&active_key) {
            Some(board_map.as_ref())
        } else if !self.you_map.has_boards_for_site(&self.you_map.active_site) {
            Some(&self.you_map.flat_you_posts)
        } else {
            None
        }
    }

    /// Board-qualified `(You)` check preventing cross-board post number collisions.
    pub fn is_you_post_on_board(&self, host_board: &str, post_board: &str, post_no: u64) -> bool {
        self.you_posts_for_board(host_board, post_board)
            .is_some_and(|m| m.contains_key(&post_no))
    }

    /// Board-qualified `↩ (You)` quote check for inline cross-board and container cards.
    pub fn quotes_you_post_on_board(
        &self,
        host_board: &str,
        post_board: &str,
        post: &Post,
    ) -> bool {
        if post.site_id.is_some() {
            return self.post_quotes_you(post_board, post);
        }
        let clean_host = crate::model::archive_store::ArchiveStore::clean_board(host_board);
        let clean_post_board = crate::model::archive_store::ArchiveStore::clean_board(post_board);
        if clean_post_board.is_empty()
            || (!clean_host.is_empty() && clean_host == clean_post_board)
        {
            return self.quotes_you_post(post);
        }
        if post.com.is_none() {
            return false;
        }
        let board_you = self.you_posts_for_board(host_board, &clean_post_board);
        for target in post.extract_quote_targets() {
            match target {
                QuoteTarget::Local(q_no) => {
                    let raw_q = crate::model::api::post::decode_archive_subpost_key(q_no)
                        .map(|(n, _)| n)
                        .unwrap_or(q_no);
                    if board_you.is_some_and(|m| m.contains_key(&q_no) || m.contains_key(&raw_q)) {
                        return true;
                    }
                }
                QuoteTarget::CrossThread {
                    board_code: ref qb,
                    thread_no: qt,
                    post_no: qp_opt,
                } => {
                    let q_target = qp_opt.unwrap_or(qt);
                    if self.is_you_post_on_board(host_board, qb, q_target) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Returns `true` if `post` contains a local quote (`>>123456`) referencing any `(You)` post.
    pub fn quotes_you_post(&self, post: &Post) -> bool {
        if post.site_id.is_some() && !self.you_map.by_site_board.is_empty() {
            return self.post_quotes_you("", post);
        }
        if self.you_map.flat_you_posts.is_empty() {
            return false;
        }
        if post.com.is_none() {
            return false;
        }
        let idx = self.stream_index();
        if idx.post_index_by_no.contains_key(&post.no) {
            return idx.local_quotes_by_post.get(&post.no).is_some_and(|quotes| {
                quotes
                    .iter()
                    .any(|q_no| self.you_map.flat_you_posts.contains_key(q_no))
            });
        }
        post.extract_quote_targets()
            .into_iter()
            .any(|target| matches!(target, QuoteTarget::Local(q_no) if self.you_map.flat_you_posts.contains_key(&q_no)))
    }

    /// Recomputes `unread_you_count` among the currently unread posts at the tail of `thread_data`.
    pub fn recalculate_unread_you_count(&mut self) -> usize {
        if self.unread_count == 0
            || (self.you_map.flat_you_posts.is_empty() && self.you_map.by_site_board.is_empty())
        {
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
            if self.post_quotes_you("", post) {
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

        let is_cross_board = !clean_board.is_empty()
            && self
                .draft
                .destination
                .as_ref()
                .is_some_and(|dest| !dest.board_code().eq_ignore_ascii_case(&clean_board));

        let display_no = crate::model::api::post::format_post_key_display(post_no);
        let quote_line = if is_cross_board {
            format!(">>>/{}/{}", clean_board, display_no)
        } else {
            format!(">>{}", display_no)
        };
        if self.draft.comment.is_empty() {
            self.draft.comment_cursor = None;
        }
        let (start_b, end_b) = self.draft.resolved_comment_byte_range();
        let before = &self.draft.comment[..start_b];
        let mut insert_buf = String::new();
        if !before.is_empty() && !before.ends_with('\n') {
            insert_buf.push('\n');
        }
        let dup_at_cursor = before == format!("{quote_line}\n")
            || before.ends_with(&format!("\n{quote_line}\n"));
        if !dup_at_cursor {
            insert_buf.push_str(&quote_line);
            insert_buf.push('\n');
        }
        if let Some(sel) = selected_text {
            let trimmed = sel.trim();
            if !trimmed.is_empty() {
                for line in trimmed.lines() {
                    insert_buf.push_str("> ");
                    insert_buf.push_str(line.trim_end());
                    insert_buf.push('\n');
                }
            }
        }
        self.draft.comment.replace_range(start_b..end_b, &insert_buf);
        let next_b = start_b + insert_buf.len();
        self.draft.comment_cursor = Some((next_b, next_b));
        self.bump_draft_epoch();
    }

    /// Toggles the Quick Reply / New Thread composer open or closed, returning `true` if now open.
    pub fn toggle_quick_reply(&mut self, default_name: &str) -> bool {
        if self.draft.is_open && self.draft.is_collapsed {
            self.draft.is_collapsed = false;
            self.bump_draft_epoch();
            return true;
        }
        self.draft.is_open = !self.draft.is_open;
        self.draft.is_collapsed = false;
        if self.draft.is_open && self.draft.name.is_empty() && !default_name.trim().is_empty() {
            self.draft.name = default_name.to_string();
        }
        self.bump_draft_epoch();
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
        self.open_delete_confirmation_with_context(
            None,
            None,
            post_no,
            board_code,
            has_file,
            default_password,
        );
    }

    /// Opens the inline post deletion confirmation bar with explicit `(site_id, thread_no)` context
    /// so `8chan.moe` replies in `PrivateTab`s or mixed-site `Container`s retain their parent `thread_no`
    /// and `(SiteId, BoardCode)`-qualified `(You)` password.
    pub fn open_delete_confirmation_with_context(
        &mut self,
        site_id: Option<crate::model::api::SiteId>,
        thread_no: Option<u64>,
        post_no: u64,
        board_code: &str,
        has_file: bool,
        default_password: &str,
    ) {
        let clean_b = crate::model::archive_store::ArchiveStore::clean_board(board_code);
        let eff_site = site_id
            .clone()
            .unwrap_or_else(|| self.you_map.active_site.clone());
        let site_board_pwd = (!clean_b.is_empty())
            .then(|| {
                self.you_map
                    .by_site_board
                    .get(&(eff_site.clone(), clean_b.clone()))
                    .and_then(|m| m.get(&post_no).cloned())
            })
            .flatten();
        let is_you = site_board_pwd.is_some()
            || (eff_site == self.you_map.active_site && self.is_you_post(post_no));
        if !is_you {
            return;
        }
        if let Some(prev) = self.delete_confirm.as_ref().map(|d| d.post_no)
            && prev != post_no
        {
            self.invalidate_post_layout(prev);
        }
        let pwd = site_board_pwd
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                (eff_site == self.you_map.active_site)
                    .then(|| {
                        self.you_map
                            .flat_you_posts
                            .get(&post_no)
                            .filter(|s| !s.trim().is_empty())
                            .cloned()
                    })
                    .flatten()
            })
            .unwrap_or_else(|| default_password.to_string());
        let resolved_thread = thread_no.or_else(|| self.lookup_loaded_thread_no_for_post(post_no));
        self.delete_confirm = Some(DeleteConfirmationState {
            site_id,
            thread_no: resolved_thread,
            post_no,
            board_code: board_code.trim_matches('/').to_string(),
            has_file,
            password: pwd,
            is_deleting: false,
            error: None,
        });
        self.invalidate_post_layout(post_no);
    }

    fn lookup_loaded_thread_no_for_post(&self, post_no: u64) -> Option<u64> {
        match &self.route {
            RouteSession::Thread(ts) => ts.thread.as_ref().and_then(|t| {
                t.find_post(post_no)
                    .map(|p| if p.resto > 0 { p.resto } else { p.no })
                    .or_else(|| t.op().map(|op| op.no))
            }),
            RouteSession::ContainerMerged(ms) => ms
                .posts
                .iter()
                .find(|i| i.post.no == post_no || i.post.stream_key() == post_no)
                .map(|i| i.thread_no),
            RouteSession::Board(bs) => bs.page.as_ref().and_then(|idx| {
                idx.threads.iter().find_map(|pt| {
                    pt.find_post(post_no)
                        .and_then(|_| pt.op().map(|op| op.no))
                })
            }),
            _ => None,
        }
    }

    pub fn cancel_delete_confirmation(&mut self) {
        if let Some(prev) = self.delete_confirm.take() {
            self.invalidate_post_layout(prev.post_no);
        }
    }

    pub fn set_delete_password(&mut self, pwd: String) {
        if let Some(ref mut del) = self.delete_confirm {
            del.password = pwd;
        }
    }

    /// Validates and transitions `self.delete_confirm` into `is_deleting = true`, returning the `DeletePostRequest`.
    pub fn prepare_delete_request(&mut self, image_only: bool) -> Option<DeletePostRequest> {
        let post_no = self.delete_confirm.as_ref()?.post_no;
        if self.delete_confirm.as_ref().is_some_and(|d| d.is_deleting) {
            return None;
        }
        let fallback_thread_no = self.lookup_loaded_thread_no_for_post(post_no);
        let req = {
            let del = self.delete_confirm.as_mut()?;
            del.is_deleting = true;
            del.error = None;
            let eff_thread = del.thread_no.or(fallback_thread_no);
            del.thread_no = eff_thread;
            DeletePostRequest {
                board: del.board_code.clone(),
                thread_no: eff_thread,
                post_no: del.post_no,
                password: del.password.clone(),
                image_only: image_only && del.has_file,
            }
        };
        self.invalidate_post_layout(post_no);
        Some(req)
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
                self.bump_stream_items_epoch();
                self.bump_comments_for_posts(&[post_no]);
                true
            }
            Err(err) => {
                if let Some(ref mut del) = self.delete_confirm {
                    del.is_deleting = false;
                    del.error = Some(err);
                }
                self.invalidate_post_layout(post_no);
                false
            }
        }
    }

    /// Records a live in-session `(You)` post so background SQLite merges never overwrite it.
    pub fn record_live_you_post(
        &mut self,
        board_code: Option<&str>,
        post_no: u64,
        password: &str,
    ) {
        let site = self.you_map.active_site.clone();
        self.record_live_you_post_for_site(&site, board_code, post_no, password);
    }

    pub fn record_live_you_post_for_site(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: Option<&str>,
        post_no: u64,
        password: &str,
    ) {
        let clean_b = board_code
            .map(crate::model::archive_store::ArchiveStore::clean_board)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.thread_data()
                    .and_then(|t| t.find_post(post_no).or_else(|| t.op()))
                    .and_then(|p| {
                        (p.site_id.as_ref().is_none_or(|s| s == site_id))
                            .then_some(p.origin_board.as_deref())
                            .flatten()
                    })
                    .map(crate::model::archive_store::ArchiveStore::clean_board)
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                let mut iter = self
                    .you_map
                    .by_site_board
                    .keys()
                    .filter(|(s, _)| s == site_id)
                    .map(|(_, b)| b.clone());
                let first = iter.next()?;
                iter.next().is_none().then_some(first)
            });
        self.you_map
            .explicitly_unmarked
            .remove(&(site_id.clone(), None, post_no));
        if let Some(ref cb) = clean_b {
            self.you_map
                .explicitly_unmarked
                .remove(&(site_id.clone(), Some(cb.clone()), post_no));
        }
        self.you_map.explicitly_marked.insert(
            (site_id.clone(), clean_b.clone(), post_no),
            password.to_string(),
        );
        if site_id == &self.you_map.active_site {
            self.you_map
                .flat_you_posts
                .insert(post_no, password.to_string());
        }
        if let Some(ref cb) = clean_b {
            let key = (site_id.clone(), cb.clone());
            let bm_arc = self
                .you_map
                .by_site_board
                .entry(key)
                .or_insert_with(|| std::sync::Arc::new(HashMap::new()));
            std::sync::Arc::make_mut(bm_arc).insert(post_no, password.to_string());
        }
        if let Some(affected) = self.affected_posts_for_you_change(post_no) {
            self.bump_comments_for_posts(&affected);
        } else {
            self.bump_all_comments_and_layouts();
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
                    self.record_live_you_post(Some(&outcome.board), outcome.post_no, password);
                }
                let stay_open = is_pinned || self.draft.keep_open;
                self.draft.clear_after_submit();
                self.draft.is_open = stay_open;
                self.draft.status_info = if outcome.post_no > 0 {
                    Some(format!("✓ Posted #{}!", outcome.post_no))
                } else {
                    Some("✓ Post submitted!".to_string())
                };
                self.bump_draft_epoch();
            }
            Err(err) => {
                self.draft.is_submitting = false;
                self.draft.status_error = Some(err);
                self.bump_draft_epoch();
            }
        }
    }

    /// Updates `you_posts`, clears `delete_confirm` if `post_no` was unmarked, and recalculates unread `(You)` counts.
    pub fn apply_you_post_toggle(&mut self, post_no: u64, is_you: bool, password: &str) {
        self.apply_you_post_toggle_on_board(None, post_no, is_you, password);
    }

    /// Board-aware `(You)` toggle recording explicit session marks/unmarks so in-flight background SQLite fetches preserve them.
    pub fn apply_you_post_toggle_on_board(
        &mut self,
        board_code: Option<&str>,
        post_no: u64,
        is_you: bool,
        password: &str,
    ) {
        let site = self.you_map.active_site.clone();
        self.apply_you_post_toggle_for_site(&site, board_code, post_no, is_you, password);
    }

    pub fn apply_you_post_toggle_for_site(
        &mut self,
        site_id: &crate::model::api::SiteId,
        board_code: Option<&str>,
        post_no: u64,
        is_you: bool,
        password: &str,
    ) {
        if is_you {
            self.record_live_you_post_for_site(site_id, board_code, post_no, password);
        } else {
            let clean_b = board_code
                .map(crate::model::archive_store::ArchiveStore::clean_board)
                .filter(|s| !s.is_empty());
            if site_id == &self.you_map.active_site {
                self.you_map.flat_you_posts.remove(&post_no);
            }
            self.you_map
                .explicitly_marked
                .remove(&(site_id.clone(), None, post_no));
            if let Some(ref cb) = clean_b {
                self.you_map
                    .explicitly_marked
                    .remove(&(site_id.clone(), Some(cb.clone()), post_no));
            } else {
                self.you_map
                    .explicitly_marked
                    .retain(|(s, _, no), _| !(s == site_id && *no == post_no));
            }
            self.you_map
                .explicitly_unmarked
                .insert((site_id.clone(), clean_b.clone(), post_no));

            if let Some(cb) = clean_b {
                let key = (site_id.clone(), cb);
                if let Some(bm_arc) = self.you_map.by_site_board.get_mut(&key) {
                    std::sync::Arc::make_mut(bm_arc).remove(&post_no);
                }
            } else {
                for ((s, _cb), bm_arc) in &mut self.you_map.by_site_board {
                    if s == site_id && bm_arc.contains_key(&post_no) {
                        std::sync::Arc::make_mut(bm_arc).remove(&post_no);
                    }
                }
            }
            if self
                .delete_confirm
                .as_ref()
                .map(|d| d.post_no == post_no)
                .unwrap_or(false)
            {
                self.delete_confirm = None;
            }
            if let Some(affected) = self.affected_posts_for_you_change(post_no) {
                self.bump_comments_for_posts(&affected);
            } else {
                self.bump_all_comments_and_layouts();
            }
        }
        self.recalculate_unread_you_count();
    }

    /// Merges a single board's background SQLite `(You)` map with live `TabSession` `(You)` marks/unmarks and `GhostPost`s.
    pub fn merge_single_board_you_posts(
        &mut self,
        board_code: &str,
        db_you: HashMap<u64, String>,
    ) -> bool {
        let mut per_board = HashMap::with_capacity(1);
        per_board.insert(
            crate::model::archive_store::ArchiveStore::clean_board(board_code),
            db_you,
        );
        self.merge_background_you_posts(per_board)
    }

    /// Merges per-board background SQLite `(You)` maps for `active_site` into `self.you_map`.
    pub fn merge_background_you_posts(
        &mut self,
        per_board_db_you: HashMap<String, HashMap<u64, String>>,
    ) -> bool {
        let active_site = self.you_map.active_site.clone();
        let mapped: HashMap<(crate::model::api::SiteId, String), HashMap<u64, String>> =
            per_board_db_you
                .into_iter()
                .map(|(b, m)| ((active_site.clone(), b), m))
                .collect();
        self.merge_site_board_you_posts(mapped)
    }

    /// Merges `(SiteId, BoardCode)`-qualified SQLite `(You)` maps into [`YouPostMap`] while
    /// preserving live `ToggleYou` additions/removals, in-flight post submissions, and `GhostPost`s.
    pub fn merge_site_board_you_posts(
        &mut self,
        per_site_board_db_you: HashMap<
            (crate::model::api::SiteId, String),
            HashMap<u64, String>,
        >,
    ) -> bool {
        let active_site = self.you_map.active_site.clone();
        let mut ghost_ids: std::collections::HashSet<(crate::model::api::SiteId, u64)> =
            std::collections::HashSet::new();
        if let Some(td) = self.thread_data() {
            for p in &td.posts {
                if p.is_deleted() {
                    let s = p.site_id.clone().unwrap_or_else(|| active_site.clone());
                    ghost_ids.insert((s, p.no));
                }
            }
        }
        for item in self.merged_posts() {
            if item.post.is_deleted() {
                ghost_ids.insert((item.site_id.clone(), item.post.no));
            }
        }

        let mut next_flat = HashMap::new();
        for (&no, pwd) in &self.you_map.flat_you_posts {
            let was_db = self
                .you_map
                .db_synced
                .iter()
                .any(|(s, _, dno)| s == &active_site && *dno == no);
            if (!was_db || ghost_ids.contains(&(active_site.clone(), no)))
                && !self.you_map.is_unmarked(&active_site, None, no)
            {
                next_flat.insert(no, pwd.clone());
            }
        }

        let mut new_db_synced = std::collections::HashSet::new();
        let mut cross_changed = false;

        for ((site, board), db_map) in per_site_board_db_you {
            let clean_b = crate::model::archive_store::ArchiveStore::clean_board(&board);
            if clean_b.is_empty() {
                continue;
            }
            for &no in db_map.keys() {
                new_db_synced.insert((site.clone(), clean_b.clone(), no));
            }
            let mut effective_board_map = HashMap::with_capacity(db_map.len());
            if let Some(prev_bm) = self.you_map.by_site_board.get(&(site.clone(), clean_b.clone()))
            {
                for (&no, pwd) in prev_bm.as_ref() {
                    if ghost_ids.contains(&(site.clone(), no))
                        && !self.you_map.is_unmarked(&site, Some(&clean_b), no)
                    {
                        effective_board_map.insert(no, pwd.clone());
                    }
                }
            }
            for (no, pwd) in db_map {
                if !self.you_map.is_unmarked(&site, Some(&clean_b), no) {
                    effective_board_map
                        .entry(no)
                        .and_modify(|existing| {
                            if existing.is_empty() && !pwd.is_empty() {
                                *existing = pwd.clone();
                            }
                        })
                        .or_insert(pwd);
                }
            }
            for ((msite, opt_b, mno), pwd) in &self.you_map.explicitly_marked {
                if msite == &site && opt_b.as_deref().is_none_or(|eb| eb == clean_b) {
                    effective_board_map.insert(*mno, pwd.clone());
                }
            }
            if site == active_site {
                for (&no, pwd) in &effective_board_map {
                    if !self.you_map.is_unmarked(&site, Some(&clean_b), no) {
                        next_flat
                            .entry(no)
                            .and_modify(|existing| {
                                if existing.is_empty() && !pwd.is_empty() {
                                    *existing = pwd.clone();
                                }
                            })
                            .or_insert_with(|| pwd.clone());
                    }
                }
            }
            let effective_arc = std::sync::Arc::new(effective_board_map);
            let prev = self
                .you_map
                .by_site_board
                .insert((site.clone(), clean_b), std::sync::Arc::clone(&effective_arc));
            if prev.as_ref().is_none_or(|p| **p != *effective_arc) {
                cross_changed = true;
            }
        }

        for ((msite, _opt_b, mno), pwd) in &self.you_map.explicitly_marked {
            if msite == &active_site {
                next_flat.insert(*mno, pwd.clone());
            }
        }
        for (usite, _opt_b, uno) in &self.you_map.explicitly_unmarked {
            if usite == &active_site {
                next_flat.remove(uno);
            }
        }

        self.you_map.db_synced = new_db_synced;
        let you_changed = self.you_map.flat_you_posts != next_flat;
        self.you_map.flat_you_posts = next_flat;
        self.you_posts_loaded = true;
        self.recalculate_unread_you_count();
        if you_changed || cross_changed {
            self.bump_all_comments_and_layouts();
        }
        you_changed || cross_changed
    }

    /// Preserves any in-memory `GhostPost`s (`deleted` / `filedeleted`) or posts present in `self.thread_data()`
    /// for the same OP thread that were absent from an in-flight background `incoming` fetch.
    pub fn merge_in_flight_ghost_posts(&self, incoming: Thread) -> Thread {
        let Some(existing) = self.thread_data() else {
            return incoming;
        };
        let existing_op = existing.op().map(|p| p.no).unwrap_or(0);
        let incoming_op = incoming.op().map(|p| p.no).unwrap_or(0);
        if existing_op == 0 || existing_op != incoming_op {
            return incoming;
        }

        let needs_merge = existing.posts.iter().any(|ep| {
            let found = incoming.find_post(ep.stream_key());
            match found {
                None => ep.subnum == 0,
                Some(ip) => {
                    (ep.is_deleted() && !ip.is_deleted())
                        || (ep.filedeleted == Some(1) && ip.filedeleted != Some(1))
                }
            }
        });

        if !needs_merge {
            return incoming;
        }

        let merged = existing.merge_with_remote(&incoming);
        merged.warm_index();
        merged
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
            return stream.get(idx).map(|item| item.post.stream_key());
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => self
                .board_data()
                .and_then(|index| index.threads.get(idx))
                .and_then(|t| t.op())
                .map(|op| {
                    crate::core::geometry::stream_item_cache_key(
                        crate::model::api::BoardSpec::is_multiboard_code(board_code),
                        op.effective_board(board_code),
                        op.no,
                    )
                }),
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => self
                .visible_catalog_threads(board_code, filters)
                .get(idx)
                .map(|t| t.stream_item_key(board_code)),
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

    /// Looks up a post by its `post_no` (or synthetic cross-thread child key) together with its
    /// `(thread_no, board_code)` context across `Thread`, `Container`, `Board`, and `Archive` tabs.
    pub fn post_with_context_by_no(
        &self,
        tab_kind: &TabKind,
        post_no: u64,
    ) -> Option<(Post, u64, String)> {
        if crate::model::api::post::is_cross_thread_child_key(post_no) {
            return self
                .cross_post_by_child_key(post_no)
                .map(|(p, t_no, b)| (p.clone(), t_no, b.to_string()));
        }
        if let Some(stream) = self.post_stream(tab_kind) {
            let item = stream.find_by_no(post_no)?;
            return Some((item.post.clone(), item.thread_no, item.board_code.to_string()));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                let index = self.board_data()?;
                index.threads.iter().find_map(|t| {
                    let op_no = t.op().map(|o| o.no).unwrap_or(post_no);
                    t.find_post(post_no).map(|p| {
                        let eff_b = p.effective_board(board_code).to_string();
                        (p.clone(), op_no, eff_b)
                    })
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
        if !self.show_archive_subposts && post.is_archive_subpost() {
            return false;
        }
        if self.poster_id_filter_only
            && let Some(ref target_id) = self.active_poster_id
            && post.normalized_poster_id() != Some(target_id.as_str())
        {
            return false;
        }
        if mode == ThreadViewMode::SelectedOnly
            && !self.stream.is_card_selected(post.stream_key())
            && !self.stream.is_card_selected(post.no)
        {
            return false;
        }
        is_post_visible(post, board_code, mode, &self.search_filter, filters)
    }

    /// Fast variant of [`Self::is_post_visible_with_mode`] accepting a pre-compiled
    /// [`CompiledSearchFilter`] and optional pre-cleaned comment from [`StreamIndexData`].
    pub(crate) fn is_post_visible_with_compiled(
        &self,
        post: &Post,
        board_code: &str,
        mode: ThreadViewMode,
        compiled_search: &CompiledSearchFilter,
        precleaned_com: Option<&str>,
        filters: &[FilterRule],
    ) -> bool {
        if !self.show_archive_subposts && post.is_archive_subpost() {
            return false;
        }
        if self.poster_id_filter_only
            && let Some(ref target_id) = self.active_poster_id
            && post.normalized_poster_id() != Some(target_id.as_str())
        {
            return false;
        }
        if mode == ThreadViewMode::SelectedOnly
            && !self.stream.is_card_selected(post.stream_key())
            && !self.stream.is_card_selected(post.no)
        {
            return false;
        }
        is_post_visible_compiled(
            post,
            board_code,
            mode,
            compiled_search,
            precleaned_com,
            filters,
        )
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

    /// Resolves the currently focused post (preferring `stream.sub_focus` when inside an inline
    /// nested reply, otherwise `focused_idx` with fallback to the first visible post) along with its
    /// `(thread_no, board_code)` context across all 5 `TabKind` views.
    pub fn focused_post_with_context(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Post, u64, String)> {
        if let Some(stream) = self.post_stream(tab_kind) {
            let item = if let Some(nested_path) = self.focused_nested_path()
                && let Some(&target_no) = nested_path.last()
            {
                if crate::model::api::post::is_cross_thread_child_key(target_no) {
                    return self
                        .cross_post_by_child_key(target_no)
                        .map(|(p, t_no, b)| (p.clone(), t_no, b.to_string()));
                }
                stream.find_by_no(target_no)?
            } else {
                stream
                    .get(self.stream.focused_idx)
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
                    .get(self.stream.focused_idx)
                    .filter(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    .or_else(|| {
                        index
                            .threads
                            .iter()
                            .find(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    })?;
                let op = thread.op()?;
                let post = if let Some(nested_path) = self.focused_nested_path()
                    && let Some(&target_no) = nested_path.last()
                {
                    thread.find_post(target_no).unwrap_or(op)
                } else {
                    op
                };
                let eff_b = post.effective_board(op.effective_board(board_code)).to_string();
                Some((post.clone(), op.no, eff_b))
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                let visible = self.visible_catalog_threads(board_code, filters);
                let ct = visible
                    .get(self.stream.focused_idx)
                    .or_else(|| visible.first())?;
                let eff_b = ct.effective_board(board_code).to_string();
                let post = Post {
                    no: ct.no,
                    tim: ct.tim,
                    ext: ct.ext.clone(),
                    time: ct.time,
                    com: ct.com.clone(),
                    sub: ct.sub.clone(),
                    site_id: ct.site_id.clone(),
                    origin_board: Some(eff_b.clone()),
                    ..Default::default()
                };
                Some((post, ct.no, eff_b))
            }
            TabKind::View(ChanRoute::Archive { .. }) => {
                let records = self.archive_threads()?;
                let full_only = self.archive_full_media_only();
                let is_vis = |r: &ArchivedThreadRecord| {
                    (!full_only || r.is_fully_archived)
                        && is_archive_record_visible(r, &self.search_filter)
                };
                let record = records
                    .get(self.stream.focused_idx)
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
            if let Some(nested_path) = self.focused_nested_path() {
                return path == nested_path
                    || (path.len() == 1 && nested_path.last() == path.first());
            }
            return path.len() == 1
                && self
                    .focused_post_with_context(tab_kind, filters)
                    .is_some_and(|(p, _, _)| p.no == path[0]);
        }
        if let Some(nested_path) = self.focused_nested_path() {
            return path == nested_path;
        }
        path.len() == 1
            && self
                .focused_post_with_context(tab_kind, filters)
                .is_some_and(|(p, _, _)| p.stream_key() == path[0])
    }

    /// Returns `true` when `path` is currently expanded in `self.stream.expanded_media`.
    pub fn is_media_path_expanded(&self, path: &[u64]) -> bool {
        let Some(&root_no) = path.first() else {
            return false;
        };
        let sub_key = (path.len() > 1).then(|| path.to_vec());
        let active_idx = self
            .stream
            .active_attachments
            .get(path)
            .copied()
            .unwrap_or(0);
        self.stream
            .is_attachment_expanded(root_no, sub_key.as_ref(), active_idx)
    }

    /// Returns `true` when `attachment_idx` at `path` is currently expanded in `self.stream.expanded_media`.
    pub fn is_attachment_path_expanded(&self, path: &[u64], attachment_idx: usize) -> bool {
        let Some(&root_no) = path.first() else {
            return false;
        };
        let sub_key = (path.len() > 1).then(|| path.to_vec());
        self.stream
            .is_attachment_expanded(root_no, sub_key.as_ref(), attachment_idx)
    }

    /// Extracts the cleaned comment text of the currently focused item across all 5 `TabKind` views.
    pub fn focused_text_for_copy(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<String> {
        if let TabKind::View(ChanRoute::Catalog { board_code, .. }) = tab_kind {
            let visible = self.visible_catalog_threads(board_code, filters);
            let cat_thread = visible
                .get(self.stream.focused_idx)
                .or_else(|| visible.first())?;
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
        self.pending_scroll_target.is_some() || self.stream.pending_post_layout_check.is_some()
    }

    /// Takes the highest-priority pending post-render frame request (`ScrollToPost`, `CheckExpandedMedia`, `CheckExpandedCard`, or `CheckCollapsedCard`).
    pub fn take_pending_frame_request(&mut self) -> Option<PendingFrameRequest> {
        if let Some(target_no) = self.pending_scroll_target.take() {
            return Some(PendingFrameRequest::ScrollToPost(target_no));
        }
        match self.stream.pending_post_layout_check.take()? {
            scry_core::StreamPostLayoutCheck::ExpandedMedia {
                item_key,
                sub_key,
                attachment_idx,
                ..
            } => Some(PendingFrameRequest::CheckExpandedMedia {
                path: sub_key.unwrap_or_else(|| vec![item_key]),
                attachment_idx,
            }),
            scry_core::StreamPostLayoutCheck::ExpandedCard {
                item_key, sub_key, ..
            } => Some(PendingFrameRequest::CheckExpandedCard(
                sub_key.unwrap_or_else(|| vec![item_key]),
            )),
            scry_core::StreamPostLayoutCheck::CollapsedCard {
                item_key, sub_key, ..
            } => Some(PendingFrameRequest::CheckCollapsedCard(
                sub_key.unwrap_or_else(|| vec![item_key]),
            )),
        }
    }

    /// Returns the list of site options in the Archive site picker (`"All Sites"` followed by `archive_sites`).
    pub fn archive_site_picker_options(&self) -> Vec<String> {
        let mut options = vec!["All Sites".to_string()];
        for s in self.archive_sites() {
            options.push(s.clone());
        }
        options
    }

    /// Toggles the Archive site picker dropdown and aligns `archive_site_picker_idx` with `current_site`.
    pub fn toggle_archive_site_picker(&mut self, current_site: Option<&str>) {
        let next_open = !self.archive_site_picker_open();
        let options = self.archive_site_picker_options();
        let s = self.archive_session_mut();
        s.site_picker_open = next_open;
        if next_open {
            s.board_picker_open = false;
            s.site_picker_idx = current_site
                .and_then(|site| options.iter().position(|opt| opt == site))
                .unwrap_or(0);
        }
    }

    /// Returns the currently highlighted site in the Archive site picker (`None` for `"All Sites"`).
    pub fn selected_archive_site_choice(&self) -> Option<String> {
        let options = self.archive_site_picker_options();
        let choice = options
            .get(self.archive_site_picker_idx())
            .cloned()
            .unwrap_or_else(|| "All Sites".to_string());
        if choice == "All Sites" || choice == "All" {
            None
        } else {
            Some(choice)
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
            s.site_picker_open = false;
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
        self.resolve_open_thread_target_with_site(tab_kind, filters)
            .map(|(_, b, t, s)| (b, t, s))
    }

    /// Resolves `(site, board_code, thread_no, subject)` for the focused thread item across `Board`, `Catalog`, `Archive`, or `Container`.
    pub fn resolve_open_thread_target_with_site(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Option<String>, String, u64, String)> {
        self.resolve_open_thread_target_for_mode(tab_kind, filters, false)
    }

    /// Resolves `(site, board_code, thread_no, subject)` for the focused thread item across `Board`,
    /// `Catalog`, `Archive`, `Container` (focused post's thread), and optionally `Thread` itself
    /// (`allow_self_thread == true`, e.g. when opening the active public thread in a private tab).
    pub fn resolve_open_thread_target_for_mode(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        allow_self_thread: bool,
    ) -> Option<(Option<String>, String, u64, String)> {
        match tab_kind {
            TabKind::View(ChanRoute::Board {
                board_code, site, ..
            }) => {
                let index = self.board_data()?;
                let thread = index
                    .threads
                    .get(self.stream.focused_idx)
                    .filter(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    .or_else(|| {
                        index
                            .threads
                            .iter()
                            .find(|t| is_thread_visible(t, board_code, &self.search_filter, filters))
                    })?;
                let op = thread.op()?;
                let eff_b = op.effective_board(board_code).to_string();
                let eff_site = op
                    .site_id
                    .as_ref()
                    .map(|s| s.as_str().to_string())
                    .or_else(|| (!site.trim().is_empty()).then(|| site.clone()));
                Some((eff_site, eff_b, op.no, op.tab_title()))
            }
            TabKind::View(ChanRoute::Catalog {
                board_code, site, ..
            }) => {
                let visible = self.visible_catalog_threads(board_code, filters);
                let ct = visible
                    .get(self.stream.focused_idx)
                    .or_else(|| visible.first())?;
                let eff_b = ct.effective_board(board_code).to_string();
                let eff_site = ct
                    .site_id
                    .as_ref()
                    .map(|s| s.as_str().to_string())
                    .or_else(|| (!site.trim().is_empty()).then(|| site.clone()));
                Some((eff_site, eff_b, ct.no, ct.display_title().to_string()))
            }
            TabKind::View(ChanRoute::Archive { .. }) => {
                let records = self.archive_threads()?;
                let full_only = self.archive_full_media_only();
                let is_vis = |r: &ArchivedThreadRecord| {
                    (!full_only || r.is_fully_archived)
                        && is_archive_record_visible(r, &self.search_filter)
                };
                let record = records
                    .get(self.stream.focused_idx)
                    .filter(|r| is_vis(r))
                    .or_else(|| records.iter().find(|r| is_vis(r)))?;
                let subject = if let Some(sub) = record.subject.as_deref() {
                    let clean = crate::model::api::post::decode_html_entities(sub)
                        .replace("\r\n", " ")
                        .replace(['\n', '\r'], " ");
                    let collapsed = clean.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !collapsed.is_empty() {
                        Some(collapsed)
                    } else {
                        None
                    }
                } else {
                    None
                }
                .or_else(|| {
                    let com = record.comment.as_deref()?;
                    let clean = crate::model::api::clean_html_comment(com)
                        .replace("\r\n", " ")
                        .replace(['\n', '\r'], " ");
                    let collapsed = clean.split_whitespace().collect::<Vec<_>>().join(" ");
                    if collapsed.is_empty() {
                        None
                    } else {
                        Some(collapsed)
                    }
                })
                .unwrap_or_else(|| format!("#{}", record.thread_no));
                Some((
                    Some(record.effective_site().to_string()),
                    record.board.clone(),
                    record.thread_no,
                    subject,
                ))
            }
            TabKind::Container => {
                let stream = self.post_stream(tab_kind)?;
                let item = stream
                    .get(self.focused_idx())
                    .or_else(|| stream.get(0))?;
                let eff_site = item.site_id.map(|s| s.as_str().to_string());
                let subj = item.post.tab_title();
                Some((
                    eff_site,
                    item.board_code.to_string(),
                    item.thread_no,
                    subj,
                ))
            }
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                title,
                site,
            }) if allow_self_thread => {
                let subj = if let Some(td) = self.thread_data()
                    && let Some(op) = td.op()
                {
                    op.tab_title()
                } else if !title.trim().is_empty() {
                    title.clone()
                } else {
                    format!("#{thread_no}")
                };
                let eff_site = (!site.trim().is_empty()).then(|| site.clone());
                Some((eff_site, board_code.clone(), *thread_no, subj))
            }
            _ => None,
        }
    }

    /// Activates the currently focused item (`Enter`/`o`) across all 5 `TabKind` views,
    /// including the Archive site/board pickers, thread opening, and root/nested media toggling.
    pub fn activate_selected(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> SelectionAction {
        if matches!(tab_kind, TabKind::View(ChanRoute::Archive { .. })) {
            if self.archive_site_picker_open() {
                let choice = self.selected_archive_site_choice();
                if let RouteSession::Archive(s) = &mut self.route {
                    s.site_picker_open = false;
                }
                return SelectionAction::SelectArchiveSite(choice);
            }
            if self.archive_board_picker_open() {
                let choice = self.selected_archive_board_choice();
                if let RouteSession::Archive(s) = &mut self.route {
                    s.board_picker_open = false;
                }
                return SelectionAction::SelectArchiveBoard(choice);
            }
        }

        match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. }) => {
                if self.focused_nested_path().is_none()
                    && let Some(index) = self.board_data()
                    && let Some(thread) = index.threads.get(self.focused_idx())
                    && let Some(op) = thread.op()
                    && matches!(
                        crate::model::filter::evaluate_post_filter_rules(op, board_code, filters),
                        Some((crate::model::filter::FilterAction::CollapseStub, _))
                    )
                    && !self.is_filter_stub_expanded(op.no)
                {
                    self.toggle_filter_stub_expanded(op.no);
                    return SelectionAction::None;
                }
                if let Some((site, board_code, thread_no, subject)) =
                    self.resolve_open_thread_target_with_site(tab_kind, filters)
                {
                    SelectionAction::OpenThread {
                        site,
                        board_code,
                        thread_no,
                        subject,
                    }
                } else {
                    SelectionAction::None
                }
            }
            TabKind::View(ChanRoute::Catalog { .. })
            | TabKind::View(ChanRoute::Archive { .. }) => {
                if let Some((site, board_code, thread_no, subject)) =
                    self.resolve_open_thread_target_with_site(tab_kind, filters)
                {
                    SelectionAction::OpenThread {
                        site,
                        board_code,
                        thread_no,
                        subject,
                    }
                } else {
                    SelectionAction::None
                }
            }
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container => {
                if self.focused_nested_path().is_none()
                    && let Some((p, _, b_code)) = self.focused_post_with_context(tab_kind, filters)
                {
                    let post_key = p.stream_key();
                    let is_stub = matches!(
                        crate::model::filter::evaluate_post_filter_rules(&p, &b_code, filters),
                        Some((crate::model::filter::FilterAction::CollapseStub, _))
                    );
                    if is_stub && (!self.is_filter_stub_expanded(post_key) || !p.has_file()) {
                        self.toggle_filter_stub_expanded(post_key);
                        return SelectionAction::None;
                    }
                }
                let target_path = if let Some(path) = self.focused_nested_path() {
                    Some(path.to_vec())
                } else {
                    self.focused_post_with_context(tab_kind, filters)
                        .map(|(p, _, _)| vec![p.stream_key()])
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

    /// Resolves the currently focused post narrowed to its active [`PostAttachment`] (`0..N`)
    /// along with `(attachment_idx, thread_no, board_code)`.
    pub fn focused_active_attachment_post(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<(Post, usize, u64, String)> {
        let (post, thread_no, board_code) = self.focused_post_with_context(tab_kind, filters)?;
        let count = post.attachment_count();
        if count == 0 {
            return None;
        }
        let path: NestedReplyPath = if let Some(nested) = self.focused_nested_path() {
            nested.to_vec()
        } else if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            vec![post.no]
        } else {
            vec![post.stream_key()]
        };
        let att_idx = self.active_attachment_at_path(&path, count);
        let narrowed = post.single_attachment_post(att_idx)?;
        Some((narrowed, att_idx, thread_no, board_code))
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
            let target_post = self
                .focused_active_attachment_post(tab_kind, filters)
                .map(|(ap, _, _, _)| ap)
                .unwrap_or(post);
            ExternalAction::OpenMedia {
                post: target_post,
                thread_no,
                board_code,
            }
        } else if matches!(tab_kind, TabKind::Container) {
            let site = post.site_id.as_ref().map(|s| s.as_str().to_string()).or_else(|| {
                self.merged_posts()
                    .get(self.stream.focused_idx)
                    .map(|it| it.site_id.as_str().to_string())
            });
            ExternalAction::VisitOriginThread {
                site,
                board_code,
                thread_no,
                post_no: post.no,
            }
        } else {
            ExternalAction::None
        }
    }

    /// Dismisses high-priority per-tab modal/dropdown overlays (`delete_confirm`, `archive_site_picker_open`, `archive_board_picker_open`).
    /// Returns `true` if a modal/dropdown overlay was dismissed.
    pub fn dismiss_modal_overlay(&mut self) -> bool {
        if let Some(prev) = self.delete_confirm.take() {
            self.invalidate_post_layout(prev.post_no);
            return true;
        }
        if let RouteSession::Archive(s) = &mut self.route {
            if s.site_picker_open {
                s.site_picker_open = false;
                return true;
            }
            if s.board_picker_open {
                s.board_picker_open = false;
                return true;
            }
        }
        false
    }

    /// Returns `true` if any active per-tab overlay (`archive_site_picker_open`, `archive_board_picker_open`, `in_page_search_highlight`,
    /// `screenshot_status`, `selected_posts`, `expanded_media`, `expanded_bodies`, or filtered `view_mode`) is open.
    pub fn has_active_overlay(&self) -> bool {
        self.archive_site_picker_open()
            || self.archive_board_picker_open()
            || self.in_page_search_highlight
            || self.screenshot_status.is_some()
            || self.active_poster_id.is_some()
            || self.stream.selected_count() > 0
            || !self.stream.expanded_media.is_empty()
            || !self.stream.expanded_bodies.is_empty()
            || self.view_mode != ThreadViewMode::All
    }

    /// Clears active per-tab view overlays (`in_page_search_highlight`, `screenshot_status`,
    /// `selected_posts`, or `stream.expanded_media`/`stream.expanded_bodies`/`view_mode` in priority order) on `Escape`.
    pub fn clear_active_overlays(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        was_search_open: bool,
    ) {
        if let RouteSession::Archive(s) = &mut self.route {
            s.site_picker_open = false;
            s.board_picker_open = false;
        }
        let had_highlight = self.in_page_search_highlight;
        self.in_page_search_highlight = false;
        self.screenshot_status = None;
        if was_search_open {
            if had_highlight {
                self.invalidate_all_layouts();
            }
            return;
        }
        if self.clear_poster_id() {
            self.ensure_focused_visible(tab_kind, filters);
            return;
        }
        if self.stream.selected_count() > 0 {
            self.clear_post_selection();
            return;
        }
        let focus_expanded_comment = if self.stream.expanded_bodies.is_empty() {
            None
        } else {
            self.focused_post_with_context(tab_kind, filters)
                .map(|(p, _, _)| p.no)
                .filter(|&no| self.is_comment_expanded(no))
                .or_else(|| {
                    self.stream
                        .expanded_bodies
                        .iter()
                        .map(|k| k.item_key)
                        .max()
                })
        };
        let had_expanded_media = !self.stream.expanded_media.is_empty();
        let had_expanded_bodies = !self.stream.expanded_bodies.is_empty();
        self.stream.clear_expanded_media();
        self.stream.clear_expanded_bodies();
        if let Some(no) = focus_expanded_comment {
            self.set_pending_collapse_check(vec![no]);
        } else if had_expanded_media
            && let Some((post, _, _)) = self.focused_post_with_context(tab_kind, filters)
        {
            self.set_pending_media_check(vec![post.stream_key()]);
        }
        let mode_changed = self.view_mode != ThreadViewMode::All;
        if mode_changed {
            self.view_mode = ThreadViewMode::All;
            self.bump_stream_items_epoch();
        }
        if had_highlight || had_expanded_media || had_expanded_bodies || mode_changed {
            if had_expanded_bodies {
                self.bump_all_comments_and_layouts();
            } else {
                self.invalidate_all_layouts();
            }
        }
    }

    /// Returns `true` if `post_no` is currently marked in `StreamSelection`.
    pub fn is_post_selected(&self, post_no: u64) -> bool {
        self.stream.is_card_selected(post_no)
    }

    /// Toggles `post_no` in `StreamSelection`, returning `true` if now selected.
    pub fn toggle_post_selection(&mut self, post_no: u64) -> bool {
        let now_selected = self.stream.toggle_card_selected(post_no);
        if self.stream.selected_count() == 0 && self.view_mode == ThreadViewMode::SelectedOnly {
            self.view_mode = ThreadViewMode::All;
        }
        self.bump_stream_items_epoch();
        self.invalidate_post_layout(post_no);
        now_selected
    }

    /// Clears all marked posts in `StreamSelection`.
    pub fn clear_post_selection(&mut self) {
        let was_selected_only = self.view_mode == ThreadViewMode::SelectedOnly;
        self.stream.set_selected_only(was_selected_only);
        let res = self
            .stream
            .execute_command(scry_core::StreamCommand::ClearSelection, &[], 80.0);
        if res.selection_changed || was_selected_only {
            if was_selected_only {
                self.view_mode = ThreadViewMode::All;
            }
            self.bump_stream_items_epoch();
            self.invalidate_all_layouts();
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
        let root_no = if let Some(&first) = self.focused_nested_path().and_then(|p| p.first()) {
            first
        } else {
            self.focused_post_with_context(tab_kind, filters)?.0.no
        };
        let saved_idx = self.stream.focused_idx;
        let saved_sub = self.stream.sub_focus.clone();
        self.stream.focused_idx = 0;
        let _ = self.stream.execute_command(
            scry_core::StreamCommand::ToggleSelection,
            &[root_no],
            80.0,
        );
        self.stream.focused_idx = saved_idx;
        self.stream.sub_focus = saved_sub;
        let selected = self.stream.is_card_selected(root_no);
        if self.stream.selected_count() == 0 && self.view_mode == ThreadViewMode::SelectedOnly {
            self.view_mode = ThreadViewMode::All;
        }
        self.bump_stream_items_epoch();
        self.invalidate_post_layout(root_no);
        Some((root_no, selected))
    }

    /// Toggles `SelectedOnly` filter mode via [`scry_core::VirtualStream::execute_command`],
    /// returning the new [`ThreadViewMode`] when the mode changed.
    pub fn toggle_selected_only_command(&mut self) -> Option<ThreadViewMode> {
        self.stream
            .set_selected_only(self.view_mode == ThreadViewMode::SelectedOnly);
        let res = self.stream.execute_command(
            scry_core::StreamCommand::ToggleSelectedOnly,
            &[],
            80.0,
        );
        if res.selection_changed {
            Some(if self.stream.is_selected_only() {
                ThreadViewMode::SelectedOnly
            } else {
                ThreadViewMode::All
            })
        } else {
            None
        }
    }

    /// Executes a canonical scroll/page [`scry_core::StreamCommand`] (`ScrollUp`, `ScrollDown`,
    /// `PageUp`, `PageDown`) via `self.stream.execute_command`, returning the signed pixel delta.
    pub fn execute_scroll_command(&mut self, cmd: scry_core::StreamCommand) -> Option<f32> {
        self.stream.execute_command(cmd, &[], 80.0).scroll_delta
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
                if self.stream.selected_count() > 0 {
                    let selected: Vec<_> = visible_items
                        .iter()
                        .filter(|(no, _, _)| self.stream.is_card_selected(*no))
                        .cloned()
                        .collect();
                    if !selected.is_empty() {
                        selected
                    } else {
                        return None;
                    }
                } else {
                    let root_no = if let Some(&first) =
                        self.focused_nested_path().and_then(|p| p.first())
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

        let author = self
            .thread_data()
            .and_then(|t| t.op().map(|p| p.clean_name()))
            .unwrap_or_default();
        let fn_ctx = build_chan_screenshot_filename_context(
            self.active_site_id().as_str(),
            single_thread.as_ref(),
            tab_title,
            &author,
            scope,
            &post_nos,
            self.view_mode,
        );
        let filename = filename_config.format_filename_now(&fn_ctx);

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
        let inferred_site = thread
            .posts
            .first()
            .and_then(|p| p.site_id.clone())
            .unwrap_or_else(crate::model::api::SiteId::four_chan);
        Self::from_cli_screenshot_request_for_site(
            &inferred_site,
            board,
            thread_no,
            thread,
            posts,
            mode,
            expand_images,
            width,
            filename_config,
        )
    }

    /// Constructs a site-qualified `TabSession`, `TabKind::Thread`, and resolved `ScreenshotPlan`
    /// from CLI screenshot arguments.
    #[allow(clippy::too_many_arguments)]
    pub fn from_cli_screenshot_request_for_site(
        site_id: &crate::model::api::SiteId,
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
            ..Default::default()
        };
        session.set_active_site(site_id.clone());
        session.stream.viewport_width = width;
        session.stream.viewport_height = 900.0;
        let tab_kind = TabKind::View(ChanRoute::Thread {
            board_code: board.to_string(),
            thread_no,
            title: String::new(),
            site: site_id.as_str().to_string(),
        });

        if expand_images {
            for p in &thread.posts {
                let count = p.attachment_count();
                for att_idx in 0..count {
                    if p.attachment_at(att_idx).is_some_and(|a| !a.is_video()) {
                        session
                            .stream
                            .set_attachment_expanded(p.no, None, att_idx, true);
                    }
                }
            }
        }

        session.set_thread_data(Some(thread));

        let scope = if !posts.is_empty() {
            for &no in posts {
                let _ = session.stream.toggle_card_selected(no);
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

    /// Returns the per-attachment narrowed [`Post`]s included in `plan` that have media attachments.
    pub fn required_media_posts(&self, tab_kind: &TabKind, plan: &ScreenshotPlan) -> Vec<Post> {
        let Some(stream) = self.post_stream(tab_kind) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in stream.iter() {
            if plan.post_nos.contains(&item.post.no) && item.post.has_file() {
                let count = item.post.attachment_count();
                if count <= 1 {
                    out.push(item.post.clone());
                } else {
                    for att_idx in 0..count {
                        if let Some(ap) = item.post.single_attachment_post(att_idx) {
                            out.push(ap);
                        }
                    }
                }
            }
        }
        out
    }

    /// Annotates local quotes referencing `(You)` posts in `clean` comment text.
    pub fn annotate_clean_com(&self, clean: String) -> String {
        if self.you_map.flat_you_posts.is_empty() {
            clean
        } else {
            crate::model::api::annotate_you_quotes(&clean, &self.you_map.flat_you_posts)
        }
    }

    /// Returns the cleaned and `(You)`-annotated comment string for `post_no` across any loaded data in this tab.
    pub fn clean_comment_for_post(&self, tab_kind: Option<&TabKind>, post_no: u64) -> String {
        if crate::model::api::post::is_cross_thread_child_key(post_no) {
            let host_board = match tab_kind {
                Some(TabKind::View(ChanRoute::Thread { board_code, .. })) => board_code.as_str(),
                _ => "",
            };
            return self
                .cross_post_by_child_key(post_no)
                .and_then(|(p, _, b_code)| {
                    let clean = p.clean_com()?;
                    if let Some(you_map) = self.you_posts_for_board(host_board, b_code)
                        && !you_map.is_empty()
                    {
                        Some(crate::model::api::annotate_you_quotes(&clean, you_map))
                    } else {
                        Some(clean)
                    }
                })
                .unwrap_or_default();
        }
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

    /// Updates `focused_idx` and `stream.sub_focus` when a post comment buffer at `path` is clicked.
    pub fn focus_comment_path(
        &mut self,
        tab_kind: Option<&TabKind>,
        path: &NestedReplyPath,
        post_no: u64,
    ) {
        let prev_idx = self.stream.focused_idx;
        if let Some(&top_no) = path.first() {
            if let Some(idx) = self
                .post_stream_with_board("")
                .and_then(|stream| stream.position_by_no(top_no))
            {
                self.stream.focused_idx = idx;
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
                    self.stream.focused_idx = idx;
                    if is_reply {
                        self.set_focused_nested_path(Some(vec![op_no, top_no]));
                    } else {
                        self.set_focused_nested_path(None);
                    }
                }
            } else if let Some(threads) = self.archive_threads()
                && let Some(idx) = threads
                    .iter()
                    .position(|t| t.thread_no == post_no || t.thread_no == top_no)
            {
                self.stream.focused_idx = idx;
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
                self.set_focused_nested_path(Some(path.clone()));
            } else {
                self.set_focused_nested_path(None);
            }
        }
        if self.stream.focused_idx != prev_idx {
            self.bump_focus_epoch();
        }
    }

    /// Returns `true` if the OP post comment for `post_no` has been expanded beyond the default max height.
    pub fn is_comment_expanded(&self, post_no: u64) -> bool {
        self.stream.is_root_body_expanded(post_no)
    }

    /// Toggles full comment expansion for `post_no` in Board Index or Archive views, returning `true` if now expanded.
    pub fn toggle_comment_expansion(&mut self, post_no: u64) -> bool {
        let now_expanded = if self.stream.toggle_body_expanded(post_no, None) {
            self.set_pending_expand_check(vec![post_no]);
            true
        } else {
            self.set_pending_collapse_check(vec![post_no]);
            false
        };
        self.bump_comments_for_posts(&[post_no]);
        now_expanded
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
            .all(|&no| self.is_comment_expanded(no));
        let focus_no = self
            .focused_post_with_context(tab_kind, filters)
            .map(|(p, _, _)| p.no)
            .filter(|no| visible_ids.contains(no))
            .or_else(|| visible_ids.first().copied());
        if all_expanded {
            self.stream.set_all_bodies_expanded(visible_ids, false);
            if let Some(no) = focus_no {
                self.set_pending_collapse_check(vec![no]);
            }
            self.bump_all_comments_and_layouts();
            false
        } else {
            self.stream.set_all_bodies_expanded(visible_ids, true);
            if let Some(no) = focus_no {
                self.set_pending_expand_check(vec![no]);
            }
            self.bump_all_comments_and_layouts();
            true
        }
    }

    /// Toggles a local quote `(path, quoted_no)` in `stream.reply_tree`.
    /// When unnesting, prunes all descendant edges and `stream.expanded_media`
    /// rooted at `[path.., quoted_no]`. Returns `true` if newly nested, `false` if unnested.
    pub fn toggle_quote_at_path(&mut self, path: NestedReplyPath, quoted_no: u64) -> bool {
        let root_no_opt = path.first().copied();
        let added = match self.stream.reply_tree.toggle_single(path.clone(), quoted_no) {
            scry_core::InlineToggleOutcome::Collapsed { pruned_prefix } => {
                self.retain_media_paths(|p| !p.starts_with(&pruned_prefix));
                if self
                    .focused_nested_path()
                    .is_some_and(|fp| fp.starts_with(&pruned_prefix))
                {
                    self.set_focused_nested_path((path.len() > 1).then(|| path.clone()));
                }
                self.set_pending_collapse_check(path);
                false
            }
            scry_core::InlineToggleOutcome::Expanded(_) => {
                self.set_pending_expand_check(path);
                true
            }
            scry_core::InlineToggleOutcome::Rejected => return false,
        };
        if let Some(root_no) = root_no_opt {
            self.bump_comments_for_posts(&[root_no]);
        } else {
            self.bump_all_comments_and_layouts();
        }
        added
    }

    /// Closes (unnests) the currently `J`/`K`-focused inline nested post (`stream.sub_focus`)
    /// along with any deeper nested descendants underneath it, stepping `sub_focus` to the next
    /// sorted sibling nested post, else the previous sibling, else the parent nested post, else
    /// back to the root post (`None`). Returns `None` if no removable nested post is focused.
    pub fn close_focused_nested_post(&mut self, tab_kind: &TabKind) -> Option<SessionTransition> {
        let focused_path = self.focused_nested_path()?.to_vec();
        if focused_path.len() < 2 {
            return None;
        }
        let root_no = *focused_path.first()?;
        let quoted_no = *focused_path.last()?;
        let parent_path = focused_path[..focused_path.len() - 1].to_vec();

        let next_focus = self.stream.reply_tree.dismiss_at_path(&focused_path)?;
        self.retain_media_paths(|p| !p.starts_with(&focused_path));
        self.set_pending_collapse_check(parent_path);
        self.bump_comments_for_posts(&[root_no]);

        let is_down = next_focus
            .as_ref()
            .and_then(|nf| nf.last())
            .is_some_and(|&k| k > quoted_no);
        self.set_focused_nested_path(next_focus.clone());

        Some(self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusBody {
                index: root_no as usize,
                sub_key: next_focus,
                is_down,
            },
        ))
    }

    /// Toggles media expansion for the active attachment at `path` across `Thread`, `Container`, `Board`, and `Archive` views.
    /// Videos always return `MediaToggleOutcome::OpenVideo` without entering `stream.expanded_media`.
    pub fn toggle_media_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        let att_idx = path
            .last()
            .and_then(|&post_no| self.post_with_context_by_no(tab_kind, post_no))
            .map(|(p, _, _)| self.active_attachment_at_path(&path, p.attachment_count()))
            .unwrap_or(0);
        self.toggle_attachment_at_path(
            tab_kind,
            path,
            att_idx,
            filters,
            require_visible_if_root,
        )
    }

    /// Toggles media expansion for `attachment_idx` at `path`, selecting `attachment_idx` as active when `>= 2` files exist.
    pub fn toggle_attachment_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        attachment_idx: usize,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        let Some(&post_no) = path.last() else {
            return MediaToggleOutcome::None;
        };
        let Some(&root_no) = path.first() else {
            return MediaToggleOutcome::None;
        };
        let sub_key = (path.len() > 1).then(|| path.clone());
        let Some((post, thread_no, board_code)) = self.post_with_context_by_no(tab_kind, post_no)
        else {
            if !require_visible_if_root
                && self.thread_data().is_none()
                && self.merged_posts().is_empty()
            {
                self.stream
                    .toggle_attachment_expanded(root_no, sub_key, attachment_idx);
                self.invalidate_post_layout(root_no);
                return MediaToggleOutcome::Collapsed;
            }
            return MediaToggleOutcome::None;
        };

        let att_count = post.attachment_count();
        if att_count == 0 {
            return MediaToggleOutcome::None;
        }

        if require_visible_if_root
            && path.len() == 1
            && matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            && !self.is_post_visible_in_tab(&post, &board_code, filters)
        {
            return MediaToggleOutcome::None;
        }

        let clamped_idx = attachment_idx.min(att_count - 1);
        if att_count >= 2 {
            self.set_active_attachment_at_path(path.clone(), clamped_idx);
        }
        let Some(att_post) = post.single_attachment_post(clamped_idx) else {
            return MediaToggleOutcome::None;
        };

        if att_post.is_video() {
            return MediaToggleOutcome::OpenVideo {
                post: att_post,
                thread_no,
                board_code,
            };
        }

        let is_now_expanded = self
            .stream
            .toggle_attachment_expanded(root_no, sub_key, clamped_idx);
        if is_now_expanded {
            self.last_interactively_expanded_media = Some((path.clone(), clamped_idx));
        } else if self
            .last_interactively_expanded_media
            .as_ref()
            .is_some_and(|(p, idx)| p == &path && *idx == clamped_idx)
        {
            self.last_interactively_expanded_media = None;
        }
        self.invalidate_post_layout(root_no);
        self.set_pending_attachment_media_check(path, clamped_idx);
        if is_now_expanded {
            MediaToggleOutcome::ExpandedImage {
                post: att_post,
                thread_no,
                board_code,
            }
        } else {
            MediaToggleOutcome::Collapsed
        }
    }

    /// Returns the [`scry_core::MediaExpansionMode`] (`Thumbnail`, `Fit`, or `FullResolution`)
    /// for attachment `0` at `path`.
    pub fn media_expansion_mode_at_path(&self, path: &[u64]) -> scry_core::MediaExpansionMode {
        self.attachment_expansion_mode_at_path(path, 0)
    }

    /// Returns the [`scry_core::MediaExpansionMode`] (`Thumbnail`, `Fit`, or `FullResolution`)
    /// for `attachment_idx` at `path`.
    pub fn attachment_expansion_mode_at_path(
        &self,
        path: &[u64],
        attachment_idx: usize,
    ) -> scry_core::MediaExpansionMode {
        let Some(&root_no) = path.first() else {
            return scry_core::MediaExpansionMode::Thumbnail;
        };
        if path.len() == 1 {
            self.stream
                .attachment_expansion_mode(root_no, None, attachment_idx)
        } else {
            self.stream
                .attachment_expansion_mode(root_no, Some(&path.to_vec()), attachment_idx)
        }
    }

    /// Toggles `Fit ↔ FullResolution` (`1:1`) zoom for the active attachment at `path` (expanding
    /// directly to `FullResolution` if currently a `Thumbnail`) on `Thread`, `Container`, and `Archive` tabs.
    pub fn toggle_media_zoom_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        let att_idx = path
            .last()
            .and_then(|&post_no| self.post_with_context_by_no(tab_kind, post_no))
            .map(|(p, _, _)| self.active_attachment_at_path(&path, p.attachment_count()))
            .unwrap_or(0);
        self.toggle_attachment_zoom_at_path(
            tab_kind,
            path,
            att_idx,
            filters,
            require_visible_if_root,
        )
    }

    /// Toggles `Fit ↔ FullResolution` (`1:1`) zoom for `attachment_idx` at `path`.
    pub fn toggle_attachment_zoom_at_path(
        &mut self,
        tab_kind: &TabKind,
        path: NestedReplyPath,
        attachment_idx: usize,
        filters: &[FilterRule],
        require_visible_if_root: bool,
    ) -> MediaToggleOutcome {
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Archive { .. })
        ) {
            return MediaToggleOutcome::None;
        }
        let Some(&post_no) = path.last() else {
            return MediaToggleOutcome::None;
        };
        let Some(&root_no) = path.first() else {
            return MediaToggleOutcome::None;
        };
        let Some((post, thread_no, board_code)) = self.post_with_context_by_no(tab_kind, post_no)
        else {
            return MediaToggleOutcome::None;
        };
        let att_count = post.attachment_count();
        if att_count == 0 {
            return MediaToggleOutcome::None;
        }
        if require_visible_if_root
            && path.len() == 1
            && matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
            && !self.is_post_visible_in_tab(&post, &board_code, filters)
        {
            return MediaToggleOutcome::None;
        }

        let clamped_idx = attachment_idx.min(att_count - 1);
        if att_count >= 2 {
            self.set_active_attachment_at_path(path.clone(), clamped_idx);
        }
        let Some(att_post) = post.single_attachment_post(clamped_idx) else {
            return MediaToggleOutcome::None;
        };
        if att_post.is_video() {
            return MediaToggleOutcome::None;
        }
        let is_gif = att_post
            .ext
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
        if is_gif {
            return MediaToggleOutcome::None;
        }

        let sub_key = (path.len() > 1).then(|| path.clone());
        let mode = self
            .stream
            .toggle_attachment_zoom(root_no, sub_key, clamped_idx);
        if mode.is_expanded() {
            self.last_interactively_expanded_media = Some((path.clone(), clamped_idx));
        }
        self.invalidate_post_layout(root_no);
        self.set_pending_attachment_media_check(path, clamped_idx);
        match mode {
            scry_core::MediaExpansionMode::FullResolution => MediaToggleOutcome::ExpandedImage {
                post: att_post,
                thread_no,
                board_code,
            },
            _ => MediaToggleOutcome::Collapsed,
        }
    }

    /// Cycles the active [`PostAttachment`] (`0..N`) on the focused post or inline nested reply
    /// (`}` / `{` / `Shift+]` / `Shift+[` / `Shift+Right` / `Shift+Left`), or steps to the next/prev
    /// `Gallery` attachment tile when in `Gallery` mode.
    pub fn cycle_active_attachment(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> SessionTransition {
        if self.view_mode == ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
        {
            return if forward {
                self.navigate_next(tab_kind, filters)
            } else {
                self.navigate_prev(tab_kind, filters)
            };
        }

        let Some((post, _, _)) = self.focused_post_with_context(tab_kind, filters) else {
            return SessionTransition::default();
        };
        let count = post.attachment_count();
        if count < 2 {
            return SessionTransition::default();
        }
        let path: NestedReplyPath = if let Some(nested) = self.focused_nested_path() {
            nested.to_vec()
        } else if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            vec![post.no]
        } else {
            vec![post.stream_key()]
        };
        let cur = self.active_attachment_at_path(&path, count);
        let next = if forward {
            (cur + 1) % count
        } else {
            cur.checked_sub(1).unwrap_or(count - 1)
        };
        self.set_active_attachment_at_path(path, next);
        SessionTransition::default()
    }

    /// Expands or collapses all non-video image/GIF attachments (`0..N`) on the currently focused
    /// post or inline nested reply (`Alt+e`), returning narrowed `(Post, thread_no, board_code)`
    /// entries for newly expanded attachments that require original downloads.
    pub fn toggle_focused_post_all_attachments(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Vec<(Post, u64, String)> {
        let Some((post, thread_no, board_code)) = self.focused_post_with_context(tab_kind, filters)
        else {
            return Vec::new();
        };
        let count = post.attachment_count();
        if count == 0 {
            return Vec::new();
        }
        let path: NestedReplyPath = if let Some(nested) = self.focused_nested_path() {
            nested.to_vec()
        } else if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            vec![post.no]
        } else {
            vec![post.stream_key()]
        };
        let Some(&root_no) = path.first() else {
            return Vec::new();
        };
        let sub_key = (path.len() > 1).then(|| path.clone());
        let non_video_indices: Vec<usize> = (0..count)
            .filter(|&idx| post.attachment_at(idx).is_some_and(|a| !a.is_video()))
            .collect();
        if non_video_indices.is_empty() {
            return Vec::new();
        }
        let all_expanded = non_video_indices
            .iter()
            .all(|&idx| self.stream.is_attachment_expanded(root_no, sub_key.as_ref(), idx));

        let mut downloads = Vec::new();
        if all_expanded {
            for idx in non_video_indices {
                self.stream
                    .set_attachment_expanded(root_no, sub_key.clone(), idx, false);
            }
        } else {
            for idx in non_video_indices {
                self.stream
                    .set_attachment_expanded(root_no, sub_key.clone(), idx, true);
                if let Some(ap) = post.single_attachment_post(idx) {
                    downloads.push((ap, thread_no, board_code.clone()));
                }
            }
        }
        let target_att_idx = self.active_attachment_at_path(&path, count);
        if all_expanded {
            if self
                .last_interactively_expanded_media
                .as_ref()
                .is_some_and(|(p, _)| p == &path)
            {
                self.last_interactively_expanded_media = None;
            }
        } else {
            self.last_interactively_expanded_media = Some((path.clone(), target_att_idx));
        }
        self.invalidate_post_layout(root_no);
        self.set_pending_attachment_media_check(path, target_att_idx);
        downloads
    }

    /// Toggles inline expansion for all non-video image/GIF attachments across the active `Thread`, `Container`, or `Archive`.
    /// Returns the list of `(Post, thread_no, board_code)` that need original downloads.
    pub fn toggle_all_inline_media(&mut self, tab_kind: &TabKind) -> Vec<(Post, u64, String)> {
        if let Some(stream) = self.post_stream(tab_kind) {
            let mut expandable_slots: Vec<(u64, usize)> = Vec::new();
            let mut all_download_slots: Vec<(Post, u64, String)> = Vec::new();
            for item in stream.iter() {
                let count = item.post.attachment_count();
                if count == 0 {
                    continue;
                }
                let pk = item.post.stream_key();
                for att_idx in 0..count {
                    if item
                        .post
                        .attachment_at(att_idx)
                        .is_some_and(|a| !a.is_video())
                    {
                        expandable_slots.push((pk, att_idx));
                    }
                    if let Some(ap) = item.post.single_attachment_post(att_idx) {
                        all_download_slots.push((ap, item.thread_no, item.board_code.to_string()));
                    }
                }
            }
            let all_already_expanded = !expandable_slots.is_empty()
                && expandable_slots
                    .iter()
                    .all(|&(no, att_idx)| self.stream.is_attachment_expanded(no, None, att_idx));
            let focused_post_no = self
                .focused_nested_path()
                .and_then(|p| p.first().copied())
                .or_else(|| {
                    stream
                        .get(self.stream.focused_idx)
                        .map(|item| item.post.stream_key())
                })
                .or_else(|| stream.get(0).map(|item| item.post.stream_key()));

            let downloads: Vec<(Post, u64, String)> = if all_already_expanded {
                self.stream.clear_expanded_media();
                Vec::new()
            } else {
                for (no, att_idx) in expandable_slots {
                    self.stream.set_attachment_expanded(no, None, att_idx, true);
                }
                all_download_slots
            };
            self.invalidate_all_layouts();

            if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container)
                && let Some(p_no) = focused_post_no
            {
                self.stream.pending_post_layout_check = None;
                self.set_pending_scroll_target(p_no);
            }

            return downloads;
        }
        match tab_kind {
            TabKind::View(ChanRoute::Archive { .. }) => {
                let Some(threads) = self.archive_threads() else {
                    return Vec::new();
                };
                let focused_thread_no = threads
                    .get(self.stream.focused_idx)
                    .or_else(|| threads.first())
                    .map(|r| r.thread_no);
                let candidates: Vec<(Post, u64, String)> = threads
                    .iter()
                    .map(|r| (r.to_op_post(), r.thread_no, r.board.clone()))
                    .filter(|(p, _, _)| p.has_file() && !p.is_video())
                    .collect();
                let all_already_expanded = !candidates.is_empty()
                    && candidates
                        .iter()
                        .all(|(p, _, _)| self.stream.is_root_media_expanded(p.no));

                let downloads = if all_already_expanded {
                    self.stream.clear_expanded_media();
                    Vec::new()
                } else {
                    for (p, _, _) in &candidates {
                        self.stream.set_media_expanded(p.no, None, true);
                    }
                    candidates
                };
                self.invalidate_all_layouts();
                if let Some(t_no) = focused_thread_no {
                    self.stream.pending_post_layout_check = None;
                    self.set_pending_scroll_target(t_no);
                }
                downloads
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
        self.stream
            .set_selected_only(mode == ThreadViewMode::SelectedOnly);
        let nested_focus_no = self.focused_nested_path().and_then(|p| p.last().copied());
        let vis = self.stream_visibility(board_code, filters);

        let resolved = self.post_stream_with_board(board_code).and_then(|stream| {
            if stream.is_empty() {
                return None;
            }
            let mut next_idx = nested_focus_no
                .and_then(|no| {
                    stream
                        .iter()
                        .find(|it| it.post.stream_key() == no || it.post.no == no)
                        .map(|it| it.index)
                })
                .unwrap_or(self.stream.focused_idx)
                .min(stream.len() - 1);
            if is_toggling_filtered_mode
                && vis.visible_indices.binary_search(&next_idx).is_err()
                && !vis.visible_indices.is_empty()
            {
                let pos = vis.visible_indices.partition_point(|&i| i < next_idx);
                next_idx = if pos < vis.visible_indices.len() {
                    vis.visible_indices[pos]
                } else {
                    vis.visible_indices[0]
                };
            }
            let clamped = next_idx.min(stream.len() - 1);
            let post_no = stream.get(clamped)?.post.stream_key();
            Some((clamped, post_no))
        });

        self.set_focused_nested_path(None);
        if let Some((next_idx, post_no)) = resolved {
            self.stream.focused_idx = next_idx;
            self.set_pending_scroll_target(post_no);
        }
        self.bump_stream_items_epoch();
        self.bump_focus_epoch();
    }

    /// Updates `search_filter` and advances `focused_idx` to the next visible post if the current post is hidden.
    pub fn apply_search_filter(
        &mut self,
        query: String,
        board_code: &str,
        filters: &[FilterRule],
    ) {
        self.search_filter = query;
        let next_vis = if self.post_stream_with_board(board_code).is_some() {
            let vis = self.stream_visibility(board_code, filters);
            if vis.visible_indices.binary_search(&self.stream.focused_idx).is_ok()
                || vis.visible_indices.is_empty()
            {
                None
            } else {
                let pos = vis
                    .visible_indices
                    .partition_point(|&i| i < self.stream.focused_idx);
                Some(if pos < vis.visible_indices.len() {
                    vis.visible_indices[pos]
                } else {
                    vis.visible_indices[0]
                })
            }
        } else {
            None
        };
        if let Some(first_vis) = next_vis {
            self.stream.focused_idx = first_vis;
            self.bump_focus_epoch();
        }
        self.bump_stream_items_epoch();
    }

    /// Records the current cursor position and `scroll_y` into `stream.jump_list` and focuses
    /// `target_post_no` if found in the active stream.
    pub fn jump_to_local_post(&mut self, target_post_no: u64) -> Option<usize> {
        let (idx, cur_no) = self.post_stream_with_board("").and_then(|stream| {
            let idx = stream.position_by_no(target_post_no)?;
            let cur_no = stream
                .get(self.stream.focused_idx)
                .map(|item| item.post.stream_key());
            Some((idx, cur_no))
        })?;
        if let Some(post_no) = cur_no {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    post_no,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }
        self.stream.focused_idx = idx;
        self.set_focused_nested_path(None);
        self.bump_focus_epoch();
        Some(idx)
    }

    /// Focuses and aligns the body of `item_no` (or `nested_path`), arming two-phase realignment.
    pub fn focus_and_align_post_body(
        &mut self,
        tab_kind: &TabKind,
        item_no: u64,
        nested_path: Option<NestedReplyPath>,
        is_down: bool,
    ) -> SessionTransition {
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusBody {
                index: item_no as usize,
                sub_key: nested_path,
                is_down,
            },
        )
    }

    /// Jumps to `target_post_no` in the local stream and returns a card-edge alignment transition.
    pub fn jump_to_local_post_and_align_card(
        &mut self,
        tab_kind: &TabKind,
        target_post_no: u64,
        align_top: bool,
    ) -> Option<SessionTransition> {
        self.jump_to_local_post(target_post_no)?;
        Some(self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: target_post_no as usize,
                sub_key: None,
                align_top,
            },
        ))
    }

    /// Jumps to `target_post_no` in the local stream and returns a card focus-step transition.
    pub fn jump_to_local_post_and_focus_card(
        &mut self,
        tab_kind: &TabKind,
        target_post_no: u64,
        is_down: bool,
    ) -> Option<SessionTransition> {
        self.jump_to_local_post(target_post_no)?;
        Some(self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusStep {
                index: target_post_no as usize,
                sub_key: None,
                is_down,
            },
        ))
    }

    /// Returns the filtered and sorted catalog threads matching the active `catalog_sort` and search/rules.
    pub fn visible_catalog_threads<'a>(
        &'a self,
        board_code: &str,
        filters: &[FilterRule],
    ) -> Vec<&'a CatalogThread> {
        let mut list: Vec<&'a CatalogThread> = if let Some(threads) = self.catalog_data() {
            let compiled = CompiledSearchFilter::new(&self.search_filter);
            threads
                .iter()
                .filter(|t| is_catalog_thread_visible_compiled(t, board_code, &compiled, filters))
                .collect()
        } else {
            Vec::new()
        };

        match self.catalog_sort() {
            CatalogSort::BumpOrder => {}
            CatalogSort::Date => {
                list.sort_by_key(|a| {
                    std::cmp::Reverse((
                        if a.time_is_bump_fallback { 0 } else { a.time },
                        a.no,
                    ))
                });
            }
            CatalogSort::Replies => {
                list.sort_by_key(|a| std::cmp::Reverse((a.replies.unwrap_or(0), a.no)));
            }
            CatalogSort::Images => {
                list.sort_by_key(|a| std::cmp::Reverse((a.images.unwrap_or(0), a.no)));
            }
        }

        list
    }

    pub fn compile_in_page_search(&self) -> Option<&scry_runtime::CompiledTextMatcher> {
        (!self.in_page_search_matcher.is_empty()).then_some(&self.in_page_search_matcher)
    }

    pub fn matching_visible_post_indices(
        &self,
        board_code: &str,
        filters: &[FilterRule],
    ) -> Vec<usize> {
        let Some(re) = self.compile_in_page_search() else {
            return Vec::new();
        };

        if let Some(stream) = self.post_stream_with_board(board_code) {
            let vis = self.stream_visibility(board_code, filters);
            let idx_data = self.stream_index();
            vis.visible_indices
                .iter()
                .copied()
                .filter(|&idx| {
                    let Some(item) = stream.get(idx) else {
                        return false;
                    };
                    let p = item.post;
                    let mut no_buf = [0u8; 20];
                    let no_str = format_u64_stack(p.no, &mut no_buf);
                    if re.is_match(no_str) {
                        return true;
                    }
                    if let Some(clean) = idx_data.clean_comments.get(&p.no) {
                        if re.is_match(clean) {
                            return true;
                        }
                    } else if p.clean_com().is_some_and(|c| re.is_match(&c)) {
                        return true;
                    }
                    p.clean_sub().is_some_and(|s| re.is_match(&s))
                        || re.is_match(&p.clean_name())
                })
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

    /// Projects visible `Gallery` tiles (`1` tile per [`crate::model::api::post::PostAttachment`])
    /// across `stream`.
    pub fn visible_gallery_tiles<'a>(
        &self,
        stream: &'a PostStream<'a>,
        default_board: &str,
        filters: &[FilterRule],
    ) -> Vec<GalleryTileRef<'a>> {
        let vis = self.stream_visibility(default_board, filters);
        let mut tiles = Vec::with_capacity(vis.visible_indices.len());
        for &idx in &vis.visible_indices {
            let Some(item) = stream.get(idx) else {
                continue;
            };
            let count = item.post.attachment_count();
            if count == 0 {
                continue;
            }
            let pk = item.post.stream_key();
            for att_idx in 0..count {
                tiles.push(GalleryTileRef {
                    item,
                    attachment_idx: att_idx,
                    attachment_count: count,
                    tile_key: Self::gallery_tile_item_key(pk, att_idx),
                });
            }
        }
        tiles
    }

    fn visible_stream_indices_and_keys(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> (Vec<usize>, Vec<u64>) {
        if matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            let default_board = match tab_kind {
                TabKind::View(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
                _ => "",
            };
            let vis = self.stream_visibility(default_board, filters);
            let indices = vis.visible_indices.clone();
            let keys = indices
                .iter()
                .map(|&i| self.stream_item_id_at(i, tab_kind, filters).unwrap_or(i as u64))
                .collect();
            (indices, keys)
        } else {
            let total_items = self.stream_item_len(tab_kind, filters);
            let mut indices = Vec::new();
            let mut keys = Vec::new();
            for i in 0..total_items {
                if self.is_stream_item_visible(i, tab_kind, filters) {
                    indices.push(i);
                    keys.push(self.stream_item_id_at(i, tab_kind, filters).unwrap_or(i as u64));
                }
            }
            (indices, keys)
        }
    }

    /// Computes the active catalog grid column count from the current viewport width using the
    /// exact card width, gap, and padding constants shared by Iced and egui catalog renderers.
    pub fn catalog_grid_columns(&self) -> usize {
        use crate::core::geometry::{
            CATALOG_CARD_OUTER_WIDTH, GRID_CARD_GAP, GRID_VIEWPORT_PADDING,
        };
        let avail_w = self
            .stream
            .effective_grid_inner_width(GRID_VIEWPORT_PADDING, CATALOG_CARD_OUTER_WIDTH);
        scry_core::compute_uniform_grid_columns(avail_w, CATALOG_CARD_OUTER_WIDTH, GRID_CARD_GAP)
            .max(1)
    }

    /// 2D Vim grid navigation (`Left`, `Right`, `Up`, `Down`) for `Catalog` views.
    ///
    /// - `Left` / `Right` move within the current row, clamping at row edges.
    /// - `Down` / `Up` move one full row down/up, clamping to the last item when stepping onto a
    ///   shorter final row, and snapping to start/end at vertical boundaries.
    pub fn navigate_catalog_grid(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        direction: CatalogGridDirection,
    ) -> SessionTransition {
        let total_items = self.stream_item_len(tab_kind, filters);
        if total_items == 0 {
            return match direction {
                CatalogGridDirection::Down => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapEnd,
                ),
                CatalogGridDirection::Up => self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapStart,
                ),
                CatalogGridDirection::Left | CatalogGridDirection::Right => {
                    SessionTransition::default()
                }
            };
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if vis_indices.is_empty() {
            return SessionTransition::default();
        }
        let cur_i = self.stream.focused_idx.min(total_items - 1);
        let vis_pos = match vis_indices.binary_search(&cur_i) {
            Ok(pos) => pos,
            Err(insert_pos) => insert_pos.min(vis_indices.len() - 1),
        };
        let cols = self.catalog_grid_columns();
        let len = vis_indices.len();
        let row = vis_pos / cols;
        let col = vis_pos % cols;
        let last_row = len.saturating_sub(1) / cols;

        let target_vis_pos = match direction {
            CatalogGridDirection::Left => {
                if col == 0 {
                    return SessionTransition::default();
                }
                vis_pos.saturating_sub(1)
            }
            CatalogGridDirection::Right => {
                let row_end = row
                    .saturating_mul(cols)
                    .saturating_add(cols)
                    .saturating_sub(1)
                    .min(len.saturating_sub(1));
                if vis_pos >= row_end {
                    return SessionTransition::default();
                }
                vis_pos.saturating_add(1)
            }
            CatalogGridDirection::Down => {
                if row >= last_row {
                    return self.apply_scroll_target_transition(
                        tab_kind,
                        scry_core::StreamScrollTarget::SnapEnd,
                    );
                }
                vis_pos.saturating_add(cols).min(len.saturating_sub(1))
            }
            CatalogGridDirection::Up => {
                if row == 0 {
                    return self.apply_scroll_target_transition(
                        tab_kind,
                        scry_core::StreamScrollTarget::SnapStart,
                    );
                }
                vis_pos.saturating_sub(cols)
            }
        };

        let next_idx = vis_indices[target_vis_pos];
        let target_item_key = vis_keys
            .get(target_vis_pos)
            .copied()
            .unwrap_or(next_idx as u64);
        self.stream.focused_idx = next_idx;
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::FocusStep {
                index: target_item_key as usize,
                sub_key: None,
                is_down: target_vis_pos >= vis_pos,
            },
        )
    }

    /// Advances focus to the next visible item in the active `PostStream` or `Catalog` (`j`).
    pub fn navigate_next(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> SessionTransition {
        if self.archive_site_picker_open() {
            let total = 1 + self.archive_sites().len();
            let s = self.archive_session_mut();
            s.site_picker_idx = (s.site_picker_idx + 1) % total;
            return SessionTransition::default();
        }
        if self.archive_board_picker_open() {
            let total = 1 + self.archive_boards().len();
            let s = self.archive_session_mut();
            s.board_picker_idx = (s.board_picker_idx + 1) % total;
            return SessionTransition::default();
        }
        let total_items = self.stream_item_len(tab_kind, filters);
        if total_items == 0 {
            return if matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. }))
                || (matches!(tab_kind, TabKind::View(ChanRoute::Archive { .. }))
                    && self.archive_threads().is_some())
            {
                self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::SnapEnd,
                )
            } else {
                SessionTransition::default()
            };
        }
        let cur_i = self.stream.focused_idx.min(total_items - 1);
        if self.view_mode != ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
            && self.stream.sub_focus.as_deref().is_some_and(|p| p.len() >= 2)
        {
            return self.step_nested_sibling(tab_kind, true);
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if self.view_mode == ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
            && vis_indices.binary_search(&cur_i).is_ok()
            && let Some((pk, count)) = self
                .post_stream(tab_kind)
                .and_then(|s| s.get(cur_i))
                .map(|it| (it.post.stream_key(), it.post.attachment_count()))
        {
            let cur_att = self.active_attachment_at_path(&[pk], count);
            if cur_att + 1 < count {
                let next_att = cur_att + 1;
                self.set_active_attachment_at_path(vec![pk], next_att);
                let tile_key = Self::gallery_tile_item_key(pk, next_att);
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::FocusStep {
                        index: tile_key as usize,
                        sub_key: None,
                        is_down: true,
                    },
                );
            }
        }

        let preserve_sub = matches!(
            tab_kind,
            TabKind::View(ChanRoute::Catalog { .. }) | TabKind::View(ChanRoute::Archive { .. })
        );
        let next_idx = match vis_indices.binary_search(&cur_i) {
            Ok(vis_pos) => {
                let saved_sub = self.stream.sub_focus.clone();
                self.stream.focused_idx = vis_pos;
                let res = self
                    .stream
                    .execute_command(scry_core::StreamCommand::Next, &vis_keys, 80.0);
                let resolved_raw = vis_indices.get(self.stream.focused_idx).copied().unwrap_or(cur_i);
                self.stream.focused_idx = resolved_raw;
                if preserve_sub {
                    self.stream.sub_focus = saved_sub;
                }
                if matches!(res.scroll_target, Some(scry_core::StreamScrollTarget::SnapEnd)) {
                    None
                } else {
                    Some(resolved_raw)
                }
            }
            Err(insert_pos) => vis_indices.get(insert_pos).copied(),
        };

        if let Some(idx) = next_idx {
            self.stream.focused_idx = idx;
            if self.view_mode == ThreadViewMode::Gallery
                && let Some(pk) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(idx))
                    .map(|it| it.post.stream_key())
            {
                self.set_active_attachment_at_path(vec![pk], 0);
            }
            if !preserve_sub {
                self.set_focused_nested_path(None);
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
                let target_no = if self.view_mode == ThreadViewMode::Gallery {
                    Self::gallery_tile_item_key(item_no, 0)
                } else {
                    item_no
                };
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::FocusStep {
                        index: target_no as usize,
                        sub_key: None,
                        is_down: true,
                    },
                );
            }
            self.bump_focus_epoch();
            return SessionTransition {
                scroll: None,
                badge: matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }))
                    .then(|| self.tab_badge(false)),
                auto_title: None,
            };
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
            self.unread_count = 0;
            self.unread_you_count = 0;
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapEnd)
    }

    /// Moves focus to the previous visible item in the active `PostStream` or `Catalog` (`k`).
    pub fn navigate_prev(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> SessionTransition {
        if self.archive_site_picker_open() {
            let total = 1 + self.archive_sites().len();
            let s = self.archive_session_mut();
            s.site_picker_idx = s
                .site_picker_idx
                .checked_sub(1)
                .unwrap_or(total.saturating_sub(1));
            return SessionTransition::default();
        }
        if self.archive_board_picker_open() {
            let total = 1 + self.archive_boards().len();
            let s = self.archive_session_mut();
            s.board_picker_idx = s
                .board_picker_idx
                .checked_sub(1)
                .unwrap_or(total.saturating_sub(1));
            return SessionTransition::default();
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
            return SessionTransition::default();
        }
        let total_items = self.stream_item_len(tab_kind, filters);
        if total_items > 0
            && self.view_mode != ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
            && self.stream.sub_focus.as_deref().is_some_and(|p| p.len() >= 2)
        {
            return self.step_nested_sibling(tab_kind, false);
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if total_items > 0
            && self.view_mode == ThreadViewMode::Gallery
            && matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            )
        {
            let cur_i = self.stream.focused_idx.min(total_items - 1);
            if vis_indices.binary_search(&cur_i).is_ok()
                && let Some((pk, count)) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(cur_i))
                    .map(|it| (it.post.stream_key(), it.post.attachment_count()))
            {
                let cur_att = self.active_attachment_at_path(&[pk], count);
                if cur_att > 0 {
                    let prev_att = cur_att - 1;
                    self.set_active_attachment_at_path(vec![pk], prev_att);
                    let tile_key = Self::gallery_tile_item_key(pk, prev_att);
                    return self.apply_scroll_target_transition(
                        tab_kind,
                        scry_core::StreamScrollTarget::FocusStep {
                            index: tile_key as usize,
                            sub_key: None,
                            is_down: false,
                        },
                    );
                }
            }
        }

        let preserve_sub = matches!(
            tab_kind,
            TabKind::View(ChanRoute::Catalog { .. }) | TabKind::View(ChanRoute::Archive { .. })
        );
        let bound = self.stream.focused_idx.min(total_items);
        let prev_idx = if total_items > 0 && self.stream.focused_idx > 0 {
            match vis_indices.binary_search(&bound) {
                Ok(vis_pos) => {
                    let saved_sub = self.stream.sub_focus.clone();
                    self.stream.focused_idx = vis_pos;
                    let res = self
                        .stream
                        .execute_command(scry_core::StreamCommand::Prev, &vis_keys, 80.0);
                    let resolved_raw =
                        vis_indices.get(self.stream.focused_idx).copied().unwrap_or(bound);
                    self.stream.focused_idx = resolved_raw;
                    if preserve_sub {
                        self.stream.sub_focus = saved_sub;
                    }
                    if matches!(res.scroll_target, Some(scry_core::StreamScrollTarget::SnapStart)) {
                        None
                    } else {
                        Some(resolved_raw)
                    }
                }
                Err(insert_pos) => insert_pos
                    .checked_sub(1)
                    .and_then(|p| vis_indices.get(p).copied()),
            }
        } else {
            None
        };
        if let Some(idx) = prev_idx {
            self.stream.focused_idx = idx;
            let mut gallery_last_att = 0usize;
            if self.view_mode == ThreadViewMode::Gallery
                && let Some((pk, count)) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(idx))
                    .map(|it| (it.post.stream_key(), it.post.attachment_count()))
            {
                gallery_last_att = count.saturating_sub(1);
                self.set_active_attachment_at_path(vec![pk], gallery_last_att);
            }
            if !preserve_sub {
                self.set_focused_nested_path(None);
            }
            if let Some(item_no) = self.stream_item_id_at(idx, tab_kind, filters) {
                let target_no = if self.view_mode == ThreadViewMode::Gallery {
                    Self::gallery_tile_item_key(item_no, gallery_last_att)
                } else {
                    item_no
                };
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::FocusStep {
                        index: target_no as usize,
                        sub_key: None,
                        is_down: false,
                    },
                );
            }
            self.bump_focus_epoch();
            return SessionTransition::default();
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapStart)
    }

    /// Jumps focus to the first visible item and snaps to the top of the view (`g`), recording
    /// the prior focus and `scroll_y` in `stream.jump_list`.
    pub fn navigate_top(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) -> SessionTransition {
        let prev_idx = self.stream.focused_idx;
        let prev_scroll_y = self.stream.scroll_y;
        let prev_sub = self.stream.sub_focus.clone();
        let prev_item_id = self.stream_item_id_at(prev_idx, tab_kind, filters);
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
                | TabKind::View(ChanRoute::Catalog { .. })
                | TabKind::View(ChanRoute::Archive { .. })
        ) {
            self.stream.scroll_y = 0.0;
            return SessionTransition::default();
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            self.set_focused_nested_path(None);
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if let Some(&first_idx) = vis_indices.first() {
            if let Ok(vis_pos) = vis_indices.binary_search(&prev_idx) {
                self.stream.focused_idx = vis_pos;
                let _ = self
                    .stream
                    .execute_command(scry_core::StreamCommand::Top, &vis_keys, 80.0);
                self.stream.focused_idx = first_idx;
            } else {
                if (prev_idx != first_idx || prev_sub.is_some())
                    && let Some(orig_id) = prev_item_id
                {
                    self.stream
                        .jump_list
                        .record_jump(scry_core::StreamJumpEntry::new(
                            orig_id,
                            prev_sub,
                            prev_scroll_y,
                        ));
                }
                self.stream.focused_idx = first_idx;
                self.stream.sub_focus = None;
                self.stream.scroll_y = 0.0;
            }
            if self.view_mode == ThreadViewMode::Gallery
                && let Some(pk) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(first_idx))
                    .map(|it| it.post.stream_key())
            {
                self.set_active_attachment_at_path(vec![pk], 0);
            }
        } else {
            self.stream.scroll_y = 0.0;
            if matches!(
                tab_kind,
                TabKind::Container
                    | TabKind::View(ChanRoute::Catalog { .. })
                    | TabKind::View(ChanRoute::Archive { .. })
            ) {
                self.stream.focused_idx = 0;
            }
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapStart)
    }

    /// Jumps focus to a 1-based visible item index (`[count]g` / `[count]G`), clamped to
    /// `1..=vis_len`, recording the departure in `stream.jump_list`.
    pub fn navigate_to_1based_index(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        one_based_index: u32,
    ) -> SessionTransition {
        let prev_idx = self.stream.focused_idx;
        let prev_scroll_y = self.stream.scroll_y;
        let prev_sub = self.stream.sub_focus.clone();
        let prev_item_id = self.stream_item_id_at(prev_idx, tab_kind, filters);
        let (vis_indices, _) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if vis_indices.is_empty() {
            return SessionTransition::default();
        }
        let target_vis_pos = (one_based_index as usize)
            .saturating_sub(1)
            .min(vis_indices.len().saturating_sub(1));
        let target_idx = vis_indices[target_vis_pos];
        if (prev_idx != target_idx || prev_sub.is_some())
            && let Some(orig_id) = prev_item_id
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig_id,
                    prev_sub,
                    prev_scroll_y,
                ));
        }
        self.stream.focused_idx = target_idx;
        self.stream.sub_focus = None;
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: target_idx,
                sub_key: None,
                align_top: true,
            },
        )
    }

    /// Jumps focus to the last visible item and snaps to the bottom of the view (`G`), recording
    /// the prior focus and `scroll_y` in `stream.jump_list`.
    pub fn navigate_bottom(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> SessionTransition {
        let prev_idx = self.stream.focused_idx;
        let prev_scroll_y = self.stream.scroll_y;
        let prev_sub = self.stream.sub_focus.clone();
        let prev_item_id = self.stream_item_id_at(prev_idx, tab_kind, filters);
        let record_if_moved = |this: &mut Self, target_idx: usize| {
            if (prev_idx != target_idx || prev_sub.is_some())
                && let Some(orig_id) = prev_item_id
            {
                this.stream
                    .jump_list
                    .record_jump(scry_core::StreamJumpEntry::new(
                        orig_id,
                        prev_sub.clone(),
                        prev_scroll_y,
                    ));
            }
        };
        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
            self.set_focused_nested_path(None);
            if self.board_data().is_none() {
                return SessionTransition::default();
            }
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. }))
            && self.post_stream(tab_kind).is_none()
        {
            return SessionTransition::default();
        }
        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
                | TabKind::View(ChanRoute::Catalog { .. })
                | TabKind::View(ChanRoute::Archive { .. })
        ) {
            return SessionTransition::default();
        }
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if let Some(&last_idx) = vis_indices.last() {
            if let Ok(vis_pos) = vis_indices.binary_search(&prev_idx) {
                self.stream.focused_idx = vis_pos;
                let _ = self
                    .stream
                    .execute_command(scry_core::StreamCommand::Bottom, &vis_keys, 80.0);
                self.stream.focused_idx = last_idx;
            } else {
                record_if_moved(self, last_idx);
                self.stream.focused_idx = last_idx;
                self.stream.sub_focus = None;
            }
            if matches!(
                tab_kind,
                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
            ) && self.view_mode == ThreadViewMode::Gallery
                && let Some((pk, count)) = self
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(last_idx))
                    .map(|it| (it.post.stream_key(), it.post.attachment_count()))
            {
                self.set_active_attachment_at_path(vec![pk], count.saturating_sub(1));
            }
        } else if matches!(tab_kind, TabKind::Container) && !self.merged_posts().is_empty() {
            let idx = self.merged_posts().len() - 1;
            record_if_moved(self, idx);
            self.stream.focused_idx = idx;
        } else if matches!(tab_kind, TabKind::View(ChanRoute::Archive { .. }))
            && let Some(len) = self
                .archive_threads()
                .filter(|t| !t.is_empty())
                .map(|t| t.len())
        {
            let idx = len - 1;
            record_if_moved(self, idx);
            self.stream.focused_idx = idx;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
            self.unread_count = 0;
            self.unread_you_count = 0;
        }
        self.apply_scroll_target_transition(tab_kind, scry_core::StreamScrollTarget::SnapEnd)
    }

    fn resolve_selected_align_stream_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
        body_only: bool,
    ) -> Option<scry_core::StreamScrollTarget<NestedReplyPath>> {
        let idx_opt = if self.is_stream_item_visible(self.stream.focused_idx, tab_kind, filters) {
            Some(self.stream.focused_idx)
        } else if align_top {
            self.first_visible_stream_idx(tab_kind, filters)
        } else {
            self.last_visible_stream_idx(tab_kind, filters)
        };
        let idx = idx_opt?;
        let item_no = self.stream_item_id_at(idx, tab_kind, filters)?;
        let nested_path = if matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. })
                | TabKind::Container
                | TabKind::View(ChanRoute::Board { .. })
        ) {
            self.stream.sub_focus.clone()
        } else {
            None
        };
        Some(if body_only {
            scry_core::StreamScrollTarget::AlignBody {
                index: item_no as usize,
                sub_key: nested_path,
                align_top,
            }
        } else {
            scry_core::StreamScrollTarget::AlignEdge {
                index: item_no as usize,
                sub_key: nested_path,
                align_top,
            }
        })
    }

    /// Resolves the target card to align to the top (`t`) or bottom (`b`) of the viewport.
    pub fn selected_scroll_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> Option<scry_runtime::ScrollOp> {
        let target =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, false)?;
        Some(self.scroll_target_to_op(tab_kind, &target))
    }

    /// Resolves the target post body (excluding preview replies on Board Index and child nested replies
    /// on Thread/Container views) to align to the top or bottom (`B`) of the viewport.
    pub fn selected_post_body_scroll_target(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> Option<scry_runtime::ScrollOp> {
        let target =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, true)?;
        Some(self.scroll_target_to_op(tab_kind, &target))
    }

    /// Aligns the currently selected card to the top (`t`) or bottom (`b`) of the viewport.
    pub fn align_selected_card(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> SessionTransition {
        let cmd = if align_top {
            scry_core::StreamCommand::AlignTop
        } else {
            scry_core::StreamCommand::AlignBottom
        };
        let (vis_indices, vis_keys) = self.visible_stream_indices_and_keys(tab_kind, filters);
        if let Ok(vis_pos) = vis_indices.binary_search(&self.stream.focused_idx) {
            let saved_idx = self.stream.focused_idx;
            self.stream.focused_idx = vis_pos;
            let res = self.stream.execute_command(cmd, &vis_keys, 80.0);
            self.stream.focused_idx = saved_idx;
            if let Some(scry_core::StreamScrollTarget::AlignEdge {
                index,
                sub_key,
                align_top,
            }) = res.scroll_target
                && let Some(&item_no) = vis_keys.get(index)
            {
                let nested_path = if matches!(
                    tab_kind,
                    TabKind::View(ChanRoute::Thread { .. })
                        | TabKind::Container
                        | TabKind::View(ChanRoute::Board { .. })
                ) {
                    sub_key
                } else {
                    None
                };
                return self.apply_scroll_target_transition(
                    tab_kind,
                    scry_core::StreamScrollTarget::AlignEdge {
                        index: item_no as usize,
                        sub_key: nested_path,
                        align_top,
                    },
                );
            }
        }
        let Some(target) =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, false)
        else {
            return SessionTransition::default();
        };
        self.apply_scroll_target_transition(tab_kind, target)
    }

    /// Aligns the currently selected post body to the top or bottom (`B`) of the viewport.
    pub fn align_selected_post_body(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        align_top: bool,
    ) -> SessionTransition {
        let Some(target) =
            self.resolve_selected_align_stream_target(tab_kind, filters, align_top, true)
        else {
            return SessionTransition::default();
        };
        self.apply_scroll_target_transition(tab_kind, target)
    }

    /// Toggles inline expansion of all direct replies and quoted posts under the currently focused root post (`c`).
    /// Returns `true` if newly nested replies were added, `false` if collapsed or no-op.
    pub fn toggle_root_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let Some((post_no, targets)) = self.post_stream(tab_kind).and_then(|stream| {
            let post_no = stream.get(self.stream.focused_idx)?.post.stream_key();
            let targets = stream.replies_and_quotes_for(post_no, &[post_no]);
            Some((post_no, targets))
        }) else {
            return false;
        };

        let batch = self.stream.reply_tree.toggle_root_targets(post_no, targets);
        if batch.collapsed {
            self.retain_media_paths(|p| p == [post_no] || p.first() != Some(&post_no));
            self.set_focused_nested_path(None);
            self.set_pending_collapse_check(vec![post_no]);
            self.bump_comments_for_posts(&[post_no]);
            false
        } else {
            if batch.expanded {
                self.set_pending_expand_check(vec![post_no]);
                self.bump_comments_for_posts(&[post_no]);
            }
            batch.expanded
        }
    }

    /// Toggles inline expansion of sub-replies and quoted posts under the currently focused `NestedReplyPath` (`c`).
    /// Returns `true` if newly nested replies were added, `false` if collapsed or no-op.
    pub fn toggle_sub_post_nesting(&mut self, tab_kind: &TabKind) -> bool {
        let Some((target_path, targets)) = self.post_stream(tab_kind).and_then(|stream| {
            let r_no = stream.get(self.stream.focused_idx)?.post.stream_key();
            let target_path = self
                .stream
                .sub_focus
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

        let root_no_opt = target_path.first().copied();
        if self.stream.reply_tree.collapse_subtree(&target_path) {
            self.retain_media_paths(|p| !p.starts_with(&target_path) || p == target_path.as_slice());
            if self
                .focused_nested_path()
                .is_some_and(|fp| fp.starts_with(&target_path) && fp != target_path.as_slice())
            {
                self.set_focused_nested_path((target_path.len() > 1).then(|| target_path.clone()));
            }
            self.set_pending_collapse_check(target_path);
            if let Some(root_no) = root_no_opt {
                self.bump_comments_for_posts(&[root_no]);
            }
            false
        } else if let Some(targets) = targets {
            let added = self
                .stream
                .reply_tree
                .expand_targets(target_path.clone(), targets);
            if added {
                self.set_pending_expand_check(target_path);
                if let Some(root_no) = root_no_opt {
                    self.bump_comments_for_posts(&[root_no]);
                }
            }
            added
        } else {
            false
        }
    }

    /// Resolves sorted local direct reply/quote targets and cross-thread quote targets for
    /// `target_path`, excluding any keys already present in `target_path` (cycle-free).
    fn resolve_direct_nesting_targets(
        &self,
        tab_kind: &TabKind,
        target_path: &[u64],
    ) -> Option<ResolvedNestingTargets> {
        use crate::model::api::post::{
            ResolvedQuote, encode_cross_thread_child_key, is_cross_thread_child_key,
        };
        use crate::model::archive_store::ArchiveStore;

        let root_single_thread = match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((ArchiveStore::clean_board(board_code), *thread_no)),
            _ => None,
        };

        let (post, post_board, post_thread_no, opt_thread) =
            self.post_and_thread_at_path(tab_kind, target_path)?;
        let clean_pb = ArchiveStore::clean_board(&post_board);
        let is_cross_parent = target_path
            .last()
            .is_some_and(|&k| is_cross_thread_child_key(k))
            && root_single_thread.as_ref() != Some(&(clean_pb.clone(), post_thread_no));
        let p_key = post.stream_key();
        let mut local_targets = Vec::new();
        let mut cross_items: Vec<(u64, String, Option<u64>, u64)> = Vec::new();

        if let Some(t) = opt_thread {
            let replies: Vec<u64> = if is_cross_parent {
                self.cross_threads_replies
                    .get(&(clean_pb.clone(), post_thread_no))
                    .and_then(|m| m.get(&p_key))
                    .cloned()
                    .unwrap_or_else(|| t.replies_to(p_key))
            } else {
                t.replies_to(p_key)
            };
            for reply_key in replies {
                if t.find_post(reply_key).is_none() {
                    continue;
                }
                if is_cross_parent {
                    let ck = encode_cross_thread_child_key(&clean_pb, reply_key);
                    if !target_path.contains(&ck)
                        && !cross_items.iter().any(|(e, ..)| *e == ck)
                    {
                        cross_items.push((
                            ck,
                            clean_pb.clone(),
                            Some(post_thread_no),
                            reply_key,
                        ));
                    }
                } else if !target_path.contains(&reply_key)
                    && !local_targets.contains(&reply_key)
                {
                    local_targets.push(reply_key);
                }
            }
        } else if let Some(PostStream::MergedContainer(items)) = self.post_stream(tab_kind) {
            for other in items {
                let other_key = other.post.stream_key();
                for quote in other.post.extract_quote_targets() {
                    if let QuoteTarget::Local(q_no) = quote
                        && q_no == p_key
                        && !target_path.contains(&other_key)
                        && !local_targets.contains(&other_key)
                    {
                        local_targets.push(other_key);
                    }
                }
            }
        }

        for rq in post.extract_resolved_quotes(&clean_pb, post_thread_no, |k| {
            if let Some(t) = opt_thread {
                t.find_post(k).is_some()
            } else {
                self.post_stream(tab_kind)
                    .is_some_and(|s| s.find_by_no(k).is_some())
            }
        }) {
            match rq {
                ResolvedQuote::Local(q_key) => {
                    if is_cross_parent {
                        let ck = encode_cross_thread_child_key(&clean_pb, q_key);
                        if !target_path.contains(&ck)
                            && !cross_items.iter().any(|(e, ..)| *e == ck)
                        {
                            cross_items.push((
                                ck,
                                clean_pb.clone(),
                                Some(post_thread_no),
                                q_key,
                            ));
                        }
                    } else if !target_path.contains(&q_key) && !local_targets.contains(&q_key) {
                        local_targets.push(q_key);
                    }
                }
                ResolvedQuote::CrossThread {
                    board_code,
                    thread_no,
                    post_key,
                } => {
                    let ck = encode_cross_thread_child_key(&board_code, post_key);
                    if !target_path.contains(&ck) && !cross_items.iter().any(|(e, ..)| *e == ck) {
                        cross_items.push((ck, board_code, thread_no, post_key));
                    }
                }
                ResolvedQuote::CrossBoard(_) | ResolvedQuote::Url(_) => {}
            }
        }

        local_targets.sort_unstable();
        Some((local_targets, cross_items))
    }

    /// Toggles root (`NestingTarget::Root`) or focused-post (`NestingTarget::FocusedOrRoot`)
    /// reply/quote nesting including cross-thread/cross-board quotes, returning
    /// `(board_code, thread_no, post_key)` tuples that require background cross-quote resolution.
    pub fn toggle_post_nesting_resolved(
        &mut self,
        tab_kind: &TabKind,
        target: NestingTarget,
    ) -> Vec<(String, Option<u64>, u64)> {
        use crate::model::api::post::{ResolvedQuote, encode_cross_thread_child_key};

        if target == NestingTarget::Root {
            let Some((root_key, mut local_targets, cross_items)) =
                self.post_stream(tab_kind).and_then(|stream| {
                    let item = stream.get(self.stream.focused_idx)?;
                    let root_key = item.post.stream_key();
                    let mut local_targets = Vec::new();
                    match stream {
                        PostStream::SingleThread { thread, .. } => {
                            for reply_no in thread.replies_to(root_key) {
                                if reply_no != root_key
                                    && thread.find_post(reply_no).is_some()
                                    && !local_targets.contains(&reply_no)
                                {
                                    local_targets.push(reply_no);
                                }
                            }
                        }
                        PostStream::MergedContainer(items) => {
                            for other in items {
                                let other_key = other.post.stream_key();
                                for quote in other.post.extract_quote_targets() {
                                    if let QuoteTarget::Local(q_no) = quote
                                        && q_no == root_key
                                        && other_key != root_key
                                        && !local_targets.contains(&other_key)
                                    {
                                        local_targets.push(other_key);
                                    }
                                }
                            }
                        }
                    }
                    let mut cross_items: Vec<(u64, String, Option<u64>, u64)> = Vec::new();
                    for rq in item.post.extract_resolved_quotes(
                        item.board_code,
                        item.thread_no,
                        |k| stream.find_by_no(k).is_some(),
                    ) {
                        match rq {
                            ResolvedQuote::Local(q_no) => {
                                if q_no != root_key
                                    && stream.find_by_no(q_no).is_some()
                                    && !local_targets.contains(&q_no)
                                {
                                    local_targets.push(q_no);
                                }
                            }
                            ResolvedQuote::CrossThread {
                                board_code,
                                thread_no,
                                post_key,
                            } => {
                                let ck = encode_cross_thread_child_key(&board_code, post_key);
                                if !cross_items.iter().any(|(existing, ..)| *existing == ck) {
                                    cross_items.push((ck, board_code, thread_no, post_key));
                                }
                            }
                            ResolvedQuote::CrossBoard(_) | ResolvedQuote::Url(_) => {}
                        }
                    }
                    Some((root_key, local_targets, cross_items))
                })
            else {
                return Vec::new();
            };

            if self.stream.reply_tree.collapse_root(root_key) {
                self.retain_media_paths(|p| p == [root_key] || p.first() != Some(&root_key));
                self.set_focused_nested_path(None);
                self.set_pending_collapse_check(vec![root_key]);
                self.bump_comments_for_posts(&[root_key]);
                return Vec::new();
            }

            local_targets.sort_unstable();
            let all_targets = local_targets
                .into_iter()
                .chain(cross_items.iter().map(|(ck, ..)| *ck));
            let added = self
                .stream
                .reply_tree
                .expand_targets(vec![root_key], all_targets);
            let reqs: Vec<(String, Option<u64>, u64)> = cross_items
                .into_iter()
                .filter(|(ck, ..)| self.stream.reply_tree.contains_edge(&[root_key], *ck))
                .map(|(_, b, t_opt, pk)| (b, t_opt, pk))
                .collect();
            if added {
                self.set_pending_expand_check(vec![root_key]);
                self.bump_comments_for_posts(&[root_key]);
            }
            reqs
        } else {
            let Some(root_key) = self
                .post_stream(tab_kind)
                .and_then(|s| s.get(self.stream.focused_idx))
                .map(|item| item.post.stream_key())
            else {
                return Vec::new();
            };
            let target_path = self
                .stream
                .sub_focus
                .clone()
                .unwrap_or_else(|| vec![root_key]);

            if self.stream.reply_tree.collapse_subtree(&target_path) {
                self.retain_media_paths(|p| {
                    !p.starts_with(&target_path) || p == target_path.as_slice()
                });
                if self
                    .focused_nested_path()
                    .is_some_and(|fp| fp.starts_with(&target_path) && fp != target_path.as_slice())
                {
                    self.set_focused_nested_path(
                        (target_path.len() > 1).then(|| target_path.clone()),
                    );
                }
                self.set_pending_collapse_check(target_path);
                self.bump_comments_for_posts(&[root_key]);
                return Vec::new();
            }

            let Some((local_targets, cross_items)) =
                self.resolve_direct_nesting_targets(tab_kind, &target_path)
            else {
                return Vec::new();
            };
            let all_targets = local_targets
                .into_iter()
                .chain(cross_items.iter().map(|(ck, ..)| *ck));
            let added = self
                .stream
                .reply_tree
                .expand_targets(target_path.clone(), all_targets);
            let reqs: Vec<(String, Option<u64>, u64)> = cross_items
                .into_iter()
                .filter(|(ck, ..)| self.stream.reply_tree.contains_edge(&target_path, *ck))
                .map(|(_, b, t_opt, pk)| (b, t_opt, pk))
                .collect();
            if added {
                self.set_pending_expand_check(target_path);
                self.bump_comments_for_posts(&[root_key]);
            }
            reqs
        }
    }

    fn execute_post_stream_nested_command(
        &mut self,
        tab_kind: &TabKind,
        cmd: scry_core::NestedStreamCommand,
        lazy_targets: Vec<u64>,
    ) -> (SessionTransition, bool) {
        let Some(root_no) = self
            .post_stream(tab_kind)
            .and_then(|s| s.get(self.stream.focused_idx))
            .map(|item| item.post.stream_key())
        else {
            return (SessionTransition::default(), false);
        };
        let saved_idx = self.stream.focused_idx;
        self.stream.focused_idx = 0;
        let adapter =
            scry_core::InlineNestedPathAdapter::with_lazy_targets(|_, _| lazy_targets.clone());
        let res = self
            .stream
            .execute_inline_nested_command(cmd, &[root_no], &adapter, 80.0);
        self.stream.focused_idx = saved_idx;
        if !res.changed {
            return (SessionTransition::default(), false);
        }
        self.bump_focus_epoch();
        let tr = match res.scroll_target {
            Some(scry_core::StreamScrollTarget::FocusBody {
                sub_key, is_down, ..
            }) => self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::FocusBody {
                    index: root_no as usize,
                    sub_key,
                    is_down,
                },
            ),
            _ => SessionTransition::default(),
        };
        (tr, res.expanded_children)
    }

    fn step_nested_sibling(&mut self, tab_kind: &TabKind, forward: bool) -> SessionTransition {
        let cmd = scry_core::NestedStreamCommand::Stream(if forward {
            scry_core::StreamCommand::Next
        } else {
            scry_core::StreamCommand::Prev
        });
        self.execute_post_stream_nested_command(tab_kind, cmd, Vec::new())
            .0
    }

    /// Steps one nesting level up (`h` / `stream_nest_parent`) in `Thread` and `Container` streams
    /// without collapsing any open inline replies; safe no-op at root or on non-post-stream tabs.
    pub fn navigate_nest_parent(&mut self, tab_kind: &TabKind) -> SessionTransition {
        if self.view_mode == ThreadViewMode::Gallery {
            return SessionTransition::default();
        }
        self.execute_post_stream_nested_command(
            tab_kind,
            scry_core::NestedStreamCommand::NestParent,
            Vec::new(),
        )
        .0
    }

    /// Steps one nesting level deeper into the first direct inline child (`l` / `stream_nest_child`)
    /// in `Thread` and `Container` streams, lazily auto-expanding direct replies/quotes if needed.
    /// Safe no-op on `Board`, `Catalog`, `Archive`, and `Gallery` views.
    pub fn navigate_nest_child(
        &mut self,
        tab_kind: &TabKind,
    ) -> (SessionTransition, Vec<(String, Option<u64>, u64)>) {
        if self.view_mode == ThreadViewMode::Gallery {
            return (SessionTransition::default(), Vec::new());
        }
        let Some(root_no) = self
            .post_stream(tab_kind)
            .and_then(|s| s.get(self.stream.focused_idx))
            .map(|item| item.post.stream_key())
        else {
            return (SessionTransition::default(), Vec::new());
        };
        let parent_path: NestedReplyPath = match self.stream.sub_focus.as_deref() {
            Some(p) if !p.is_empty() => p.to_vec(),
            _ => vec![root_no],
        };
        let precomputed = if self.stream.reply_tree.children_at(&parent_path).is_empty() {
            self.resolve_direct_nesting_targets(tab_kind, &parent_path)
        } else {
            None
        };
        let mut cross_items = Vec::new();
        let targets: Vec<u64> = if let Some((local_targets, ci)) = precomputed {
            cross_items = ci;
            local_targets
                .into_iter()
                .chain(cross_items.iter().map(|(ck, ..)| *ck))
                .collect()
        } else {
            Vec::new()
        };
        let (tr, did_expand) = self.execute_post_stream_nested_command(
            tab_kind,
            scry_core::NestedStreamCommand::NestChild,
            targets,
        );
        let cross_reqs = if did_expand {
            let reqs: Vec<(String, Option<u64>, u64)> = cross_items
                .into_iter()
                .filter(|(ck, ..)| self.stream.reply_tree.contains_edge(&parent_path, *ck))
                .map(|(_, b, t_opt, pk)| (b, t_opt, pk))
                .collect();
            self.set_pending_expand_check(parent_path);
            self.bump_comments_for_posts(&[root_no]);
            reqs
        } else {
            Vec::new()
        };
        (tr, cross_reqs)
    }

    /// Steps focus forward (`J`) or backward (`K`) through the inline `NestedReplyPath` tree
    /// (in `Thread` and `Container` views) or board preview replies (in `Board` view) under the current root post.
    pub fn navigate_nested(&mut self, tab_kind: &TabKind, is_forward: bool) -> SessionTransition {
        if self.post_stream(tab_kind).is_some() {
            let cmd = if is_forward {
                scry_core::NestedStreamCommand::NextNested
            } else {
                scry_core::NestedStreamCommand::PrevNested
            };
            return self
                .execute_post_stream_nested_command(tab_kind, cmd, Vec::new())
                .0;
        }
        if let TabKind::View(ChanRoute::Board { .. }) = tab_kind {
            let Some(thread) = self
                .board_data()
                .and_then(|b| b.threads.get(self.stream.focused_idx))
            else {
                return SessionTransition::default();
            };
            let Some(root_no) = thread.op().map(|op| op.no) else {
                return SessionTransition::default();
            };
            let paths: Vec<NestedReplyPath> = thread
                .replies()
                .iter()
                .map(|r| vec![root_no, r.no])
                .collect();
            if self
                .stream
                .navigate_sub_focus(&paths, is_forward)
                .is_none()
            {
                return SessionTransition::default();
            }
            self.bump_focus_epoch();
            let target_path = self.stream.sub_focus.clone();
            return self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::FocusBody {
                    index: root_no as usize,
                    sub_key: target_path,
                    is_down: is_forward,
                },
            );
        }
        SessionTransition::default()
    }

    /// Steps focus to the next (`n`) or previous (`N`) in-page search match across all 5 `TabKind` views.
    pub fn step_search_match(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        is_forward: bool,
    ) -> SessionTransition {
        let board_code = match tab_kind {
            TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Thread { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let matches = self.matching_visible_post_indices(board_code, filters);
        if matches.is_empty() {
            return SessionTransition::default();
        }

        let curr_focused = self.stream.focused_idx;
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

        if (curr_focused != target_idx || self.stream.sub_focus.is_some())
            && let Some(orig_id) = self.stream_item_id_at(curr_focused, tab_kind, filters)
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig_id,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }

        self.stream.focused_idx = target_idx;
        self.stream.sub_focus = None;

        if let Some(item_no) = self.stream_item_id_at(target_idx, tab_kind, filters) {
            return self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::FocusStep {
                    index: item_no as usize,
                    sub_key: None,
                    is_down: is_forward,
                },
            );
        }
        self.bump_focus_epoch();
        SessionTransition::default()
    }

    /// Ensures `focused_idx` points to a visible item rather than one hidden by user filters or view mode.
    pub fn ensure_focused_visible(&mut self, tab_kind: &TabKind, filters: &[FilterRule]) {
        let len = self.stream_item_len(tab_kind, filters);
        if len == 0 {
            return;
        }
        if matches!(tab_kind, TabKind::View(ChanRoute::Catalog { .. })) {
            if self.stream.focused_idx >= len {
                self.stream.focused_idx = len - 1;
                self.bump_focus_epoch();
            }
            return;
        }
        if !self.is_stream_item_visible(self.stream.focused_idx, tab_kind, filters) {
            self.stream.focused_idx = self
                .first_visible_stream_idx(tab_kind, filters)
                .unwrap_or(0);
            self.bump_focus_epoch();
        }
    }

    /// Returns all visible post indices in the active Thread or Container stream that are `(You)` posts or quote a `(You)` post.
    pub fn visible_you_reply_indices(&self, tab_kind: &TabKind, filters: &[FilterRule]) -> Vec<usize> {
        if self.you_map.flat_you_posts.is_empty() && self.you_map.by_site_board.is_empty() {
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
    /// recording the origin position and `scroll_y` in `stream.jump_list` (`Ctrl+o` / `Ctrl+i`) and returning the `SessionTransition`.
    pub fn jump_to_you_reply(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> SessionTransition {
        let indices = self.visible_you_reply_indices(tab_kind, filters);
        if indices.is_empty() {
            return SessionTransition::default();
        }
        let target_idx = if forward {
            indices
                .iter()
                .copied()
                .find(|&idx| idx > self.stream.focused_idx)
                .unwrap_or(indices[0])
        } else {
            indices
                .iter()
                .rev()
                .copied()
                .find(|&idx| idx < self.stream.focused_idx)
                .unwrap_or(indices[indices.len() - 1])
        };

        let (origin_no, target_no) = match self.post_stream(tab_kind) {
            Some(stream) => (
                stream
                    .get(self.stream.focused_idx)
                    .map(|i| i.post.stream_key()),
                stream.get(target_idx).map(|i| i.post.stream_key()),
            ),
            None => (None, None),
        };

        let Some(item_no) = target_no else {
            return SessionTransition::default();
        };

        if let Some(orig) = origin_no
            && orig != item_no
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }
        self.stream.focused_idx = target_idx;
        self.set_focused_nested_path(None);
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: item_no as usize,
                sub_key: None,
                align_top: true,
            },
        )
    }

    /// Currently highlighted (and optionally filtered) `PosterId` in this thread tab.
    pub fn active_poster_id(&self) -> Option<&str> {
        self.active_poster_id.as_deref()
    }

    /// Whether the active `PosterId` is currently narrowing the visible post stream (`[Only]`).
    pub fn poster_id_filter_only(&self) -> bool {
        self.poster_id_filter_only && self.active_poster_id.is_some()
    }

    /// Number of posts in the active stream authored by `poster_id`.
    pub fn poster_id_count(&self, poster_id: &str) -> usize {
        self.stream_index()
            .poster_id_counts
            .get(poster_id.trim())
            .copied()
            .unwrap_or(0)
    }

    /// Formats the thread toolbar unique-posters pill (single-thread views only):
    /// - `"{n} IPs"` when OP carries `unique_ips` (4chan / 8chan.moe),
    /// - `"{n} IDs"` when `unique_ips` is absent but posts carry board-assigned `PosterId`s,
    /// - `None` when not on a single-thread view or when neither is present.
    pub fn thread_unique_posters_pill(&self) -> Option<String> {
        let thread = self.thread_data()?;
        if let Some(op_ips) = thread
            .posts
            .first()
            .and_then(|op| op.unique_ips)
            .filter(|&n| n > 0)
        {
            return Some(format!("{op_ips} IPs"));
        }
        let unique_ids = self.stream_index().unique_poster_ids;
        if unique_ids > 0 {
            Some(format!("{unique_ids} IDs"))
        } else {
            None
        }
    }

    /// Returns the normalized `PosterId` of the currently focused post, if any.
    pub fn focused_poster_id(
        &self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> Option<String> {
        self.focused_post_with_context(tab_kind, filters)
            .and_then(|(post, _, _)| post.normalized_poster_id().map(str::to_string))
    }

    /// Toggles highlight on `poster_id` (clearing highlight + filter if already active for the same ID).
    pub fn toggle_poster_id_highlight(&mut self, poster_id: &str) {
        let trimmed = poster_id.trim();
        if trimmed.is_empty() {
            return;
        }
        let was_filtered = self.poster_id_filter_only;
        if self.active_poster_id.as_deref() == Some(trimmed) {
            self.active_poster_id = None;
            self.poster_id_filter_only = false;
        } else {
            self.active_poster_id = Some(trimmed.to_string());
            self.poster_id_filter_only = false;
        }
        if was_filtered {
            self.invalidate_all_layouts();
        }
    }

    /// Toggles `[Only]` filtering for the active `PosterId`, or activates and filters on
    /// `fallback_poster_id` when no `PosterId` is currently active.
    pub fn toggle_poster_id_filter_only(&mut self, fallback_poster_id: Option<&str>) {
        if self.active_poster_id.is_some() {
            self.poster_id_filter_only = !self.poster_id_filter_only;
            self.invalidate_all_layouts();
        } else if let Some(pid) = fallback_poster_id.map(str::trim).filter(|s| !s.is_empty()) {
            self.active_poster_id = Some(pid.to_string());
            self.poster_id_filter_only = true;
            self.invalidate_all_layouts();
        }
    }

    /// Clears any active `PosterId` highlight and filter, returning `true` if state changed.
    pub fn clear_poster_id(&mut self) -> bool {
        if self.active_poster_id.is_none() && !self.poster_id_filter_only {
            return false;
        }
        let was_filtered = self.poster_id_filter_only;
        self.active_poster_id = None;
        self.poster_id_filter_only = false;
        if was_filtered {
            self.invalidate_all_layouts();
        }
        true
    }

    /// Steps `PostFocus` forward or backward (wrapping) across visible posts matching the active
    /// `PosterId`. If no `PosterId` is active yet, targets the currently focused post's `PosterId`.
    pub fn jump_to_poster_id(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
        forward: bool,
    ) -> SessionTransition {
        if self.active_poster_id.is_none() {
            let Some(pid) = self.focused_poster_id(tab_kind, filters) else {
                return SessionTransition::default();
            };
            self.active_poster_id = Some(pid);
            self.poster_id_filter_only = false;
        }
        let Some(target_id) = self.active_poster_id.clone() else {
            return SessionTransition::default();
        };

        let board_code = match tab_kind {
            TabKind::View(ChanRoute::Thread { board_code, .. })
            | TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let vis = self.stream_visibility(board_code, filters);
        let Some(stream) = self.post_stream(tab_kind) else {
            return SessionTransition::default();
        };
        let matching_indices: Vec<usize> = vis
            .visible_indices
            .iter()
            .copied()
            .filter(|&idx| {
                stream
                    .get(idx)
                    .and_then(|item| item.post.normalized_poster_id())
                    == Some(target_id.as_str())
            })
            .collect();
        if matching_indices.is_empty() {
            return SessionTransition::default();
        }
        let target_idx = if forward {
            matching_indices
                .iter()
                .copied()
                .find(|&idx| idx > self.stream.focused_idx)
                .unwrap_or(matching_indices[0])
        } else {
            matching_indices
                .iter()
                .rev()
                .copied()
                .find(|&idx| idx < self.stream.focused_idx)
                .unwrap_or(matching_indices[matching_indices.len() - 1])
        };

        let origin_no = stream
            .get(self.stream.focused_idx)
            .map(|i| i.post.stream_key());
        let Some(item_no) = stream.get(target_idx).map(|i| i.post.stream_key()) else {
            return SessionTransition::default();
        };

        if let Some(orig) = origin_no
            && orig != item_no
        {
            self.stream
                .jump_list
                .record_jump(scry_core::StreamJumpEntry::new(
                    orig,
                    self.stream.sub_focus.clone(),
                    self.stream.scroll_y,
                ));
        }
        self.stream.focused_idx = target_idx;
        self.set_focused_nested_path(None);
        self.apply_scroll_target_transition(
            tab_kind,
            scry_core::StreamScrollTarget::AlignEdge {
                index: item_no as usize,
                sub_key: None,
                align_top: true,
            },
        )
    }

    /// Jumps focus to the first unread post in the active thread (`total_posts - unread_count`),
    /// recording the origin position and `scroll_y` in `stream.jump_list` (`Ctrl+o` / `Ctrl+i`),
    /// updating `self.unread_count` for the newly reached position, and returning the `SessionTransition`.
    pub fn jump_to_new_posts(
        &mut self,
        tab_kind: &TabKind,
        filters: &[FilterRule],
    ) -> SessionTransition {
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
                let item_no = thread.posts[idx].stream_key();
                let orig_no = thread
                    .posts
                    .get(self.stream.focused_idx)
                    .map(|p| p.stream_key())
                    .filter(|&no| no != item_no);
                Some((idx, item_no, orig_no, total_posts, first_unread_idx))
            });
            let Some((idx, item_no, orig_no, total_posts, first_unread_idx)) = resolved else {
                return SessionTransition::default();
            };
            if let Some(orig) = orig_no {
                self.stream
                    .jump_list
                    .record_jump(scry_core::StreamJumpEntry::new(
                        orig,
                        self.stream.sub_focus.clone(),
                        self.stream.scroll_y,
                    ));
            }
            self.stream.focused_idx = idx;
            self.set_focused_nested_path(None);
            if idx >= first_unread_idx {
                let remaining = total_posts.saturating_sub(idx + 1);
                self.unread_count = self.unread_count.min(remaining);
                self.recalculate_unread_you_count();
            }
            return self.apply_scroll_target_transition(
                tab_kind,
                scry_core::StreamScrollTarget::AlignEdge {
                    index: item_no as usize,
                    sub_key: None,
                    align_top: true,
                },
            );
        }
        SessionTransition::default()
    }

    fn position_by_stream_item_id(&self, tab_kind: &TabKind, item_key: u64) -> Option<usize> {
        if let Some(stream) = self.post_stream(tab_kind) {
            return stream.position_by_no(item_key);
        }
        let len = self.stream_item_len(tab_kind, &[]);
        (0..len).find(|&i| self.stream_item_id_at(i, tab_kind, &[]) == Some(item_key))
    }

    /// Steps backward in `stream.jump_list` (`Ctrl+o` or Mouse Back) and restores both the prior
    /// focused post/nested-reply path and exact vertical `scroll_y` offset.
    pub fn jump_backward_in_tab(&mut self, tab_kind: &TabKind) -> SessionTransition {
        self.execute_jump_command(tab_kind, scry_core::StreamCommand::JumpBack)
    }

    /// Steps forward in `stream.jump_list` (`Ctrl+i` or Mouse Forward) and restores both the target
    /// focused post/nested-reply path and exact vertical `scroll_y` offset.
    pub fn jump_forward_in_tab(&mut self, tab_kind: &TabKind) -> SessionTransition {
        self.execute_jump_command(tab_kind, scry_core::StreamCommand::JumpForward)
    }

    fn execute_jump_command(
        &mut self,
        tab_kind: &TabKind,
        cmd: scry_core::StreamCommand,
    ) -> SessionTransition {
        let len = self.stream_item_len(tab_kind, &[]);
        if len == 0
            || self
                .stream_item_id_at(self.stream.focused_idx, tab_kind, &[])
                .is_none()
        {
            return SessionTransition::default();
        }
        let item_keys: Vec<u64> = (0..len)
            .map(|i| self.stream_item_id_at(i, tab_kind, &[]).unwrap_or(u64::MAX))
            .collect();
        let res = self.stream.execute_command(cmd, &item_keys, 80.0);
        if res.jump_restored {
            self.bump_focus_epoch();
            return SessionTransition {
                scroll: res.scroll_to_y.map(scry_runtime::ScrollOp::ScrollToY),
                ..Default::default()
            };
        }
        SessionTransition::default()
    }

    /// Applies a [`scry_core::StreamJumpEntry`] to `focused_idx`, `stream.sub_focus`, and
    /// `stream.scroll_y`, returning a `ScrollOp::ScrollToY` transition.
    pub fn apply_jump_entry(
        &mut self,
        tab_kind: &TabKind,
        entry: scry_core::StreamJumpEntry<NestedReplyPath>,
    ) -> Option<SessionTransition> {
        let idx = self.position_by_stream_item_id(tab_kind, entry.item_key)?;
        self.stream.focused_idx = idx;
        self.set_focused_nested_path(entry.sub_key);
        self.stream.scroll_y = entry.scroll_y;
        self.stream.pending_scroll_realign = None;
        self.stream.suppress_next_scroll_focus_clamp = true;
        self.bump_focus_epoch();
        Some(SessionTransition {
            scroll: Some(scry_runtime::ScrollOp::ScrollToY(entry.scroll_y)),
            ..Default::default()
        })
    }

    /// Applies a fetched/updated `Thread` to `TabSession` using default scroll-follow preferences
    /// (`auto_scroll_at_bottom = true`, `auto_scroll_background_at_bottom = false`).
    pub fn apply_loaded_thread(
        &mut self,
        remote_thread: Thread,
        is_active_tab: bool,
        node_unread: usize,
    ) -> (bool, usize, Option<u64>, bool) {
        self.apply_loaded_thread_with_scroll_prefs(
            remote_thread,
            is_active_tab,
            node_unread,
            true,
            false,
        )
    }

    /// Applies a fetched/updated `Thread` to `TabSession`, honoring `auto_scroll_at_bottom` and
    /// `auto_scroll_background_at_bottom` (which only applies when `auto_scroll_at_bottom` is also `true`
    /// and the tab was already at the bottom).
    pub fn apply_loaded_thread_with_scroll_prefs(
        &mut self,
        remote_thread: Thread,
        is_active_tab: bool,
        node_unread: usize,
        auto_scroll_at_bottom: bool,
        auto_scroll_background_at_bottom: bool,
    ) -> (bool, usize, Option<u64>, bool) {
        let is_dead = remote_thread.is_dead();
        let (prev_opt, pending_target, incremental_dirty) = {
            let ts = self.thread_session_mut();
            ts.last_refresh_at = std::time::Instant::now();
            ts.is_auto_updating = false;
            if is_dead {
                ts.is_dead = true;
            }
            let prev_len = ts.thread.as_ref().map(|t| t.posts.len());
            let pending = ts.pending_target_post.take();
            let dirty: Option<Option<Vec<u64>>> = ts.thread.as_ref().and_then(|prev_t| {
                if prev_t.posts.is_empty() {
                    return None;
                }
                if remote_thread.posts.len() < prev_t.posts.len() {
                    return Some(None);
                }
                let mut d = Vec::new();
                if let Some(op) = remote_thread.posts.first() {
                    d.push(op.stream_key());
                }
                for (old_p, new_p) in prev_t.posts.iter().zip(remote_thread.posts.iter()) {
                    if old_p.stream_key() != new_p.stream_key() {
                        return Some(None);
                    }
                    if old_p.deleted != new_p.deleted
                        || old_p.filedeleted != new_p.filedeleted
                        || old_p.closed != new_p.closed
                        || old_p.archived != new_p.archived
                        || old_p.sticky != new_p.sticky
                        || old_p.com != new_p.com
                    {
                        let k = new_p.stream_key();
                        if !d.contains(&k) {
                            d.push(k);
                        }
                    }
                }
                for new_p in &remote_thread.posts[prev_t.posts.len()..] {
                    let k = new_p.stream_key();
                    if !d.contains(&k) {
                        d.push(k);
                    }
                    for q in new_p.extract_reply_quotes() {
                        if !d.contains(&q) {
                            d.push(q);
                        }
                    }
                    if d.len() > DIRTY_POST_RING_CAPACITY {
                        return Some(None);
                    }
                }
                Some(Some(d))
            });
            (prev_len, pending, dirty)
        };
        let new_total = remote_thread.posts.len();

        let record_thread_load_epochs =
            |this: &mut Self, is_init: bool, prev_empty: bool, inc: Option<Option<Vec<u64>>>| {
                if is_init || prev_empty {
                    this.bump_route_epoch();
                } else {
                    this.bump_stream_items_epoch();
                    match inc {
                        Some(Some(dirty_nos)) => {
                            if !dirty_nos.is_empty() {
                                this.bump_comments_for_posts(&dirty_nos);
                            }
                        }
                        _ => this.bump_all_comments_and_layouts(),
                    }
                }
            };

        if let Some(target_post) = pending_target
            && let Some(idx) = remote_thread.posts.iter().position(|p| {
                p.stream_key() == target_post || (p.subnum == 0 && p.no == target_post)
            })
        {
            self.stream.focused_idx = idx;
            self.bump_focus_epoch();
            let prev_empty = prev_opt.unwrap_or(0) == 0;
            self.thread_session_mut().thread = Some(remote_thread);
            record_thread_load_epochs(self, prev_opt.is_none(), prev_empty, incremental_dirty);
            return (is_dead, self.unread_count, Some(target_post), false);
        }

        self.followed_bottom_on_refresh = false;
        if let Some(prev) = prev_opt {
            let new_posts = new_total.saturating_sub(prev);
            if new_posts > 0 {
                let scrolled_above_bottom = self.stream.content_height
                    > self.stream.viewport_height + 60.0
                    && self.stream.scroll_y
                        < self.stream.content_height - self.stream.viewport_height - 60.0;
                let allow_bottom_follow = auto_scroll_at_bottom
                    && (is_active_tab || auto_scroll_background_at_bottom);
                let was_at_bottom = allow_bottom_follow
                    && ((self.stream.focused_idx + 1 >= prev
                        && !(prev <= 1 && scrolled_above_bottom))
                        || (self.stream.content_height > self.stream.viewport_height
                            && self.stream.scroll_y > 0.0
                            && self.stream.scroll_y
                                >= self.stream.content_height - self.stream.viewport_height - 60.0));

                if was_at_bottom {
                    self.unread_count = 0;
                    self.stream.focused_idx = new_total.saturating_sub(1);
                    self.followed_bottom_on_refresh = true;
                    if !is_active_tab {
                        self.pending_snap_bottom_on_activate = true;
                    }
                    self.bump_focus_epoch();
                } else {
                    self.pending_snap_bottom_on_activate = false;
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
        let prev_empty = prev_opt.unwrap_or(0) == 0;
        if is_initial_load {
            self.stream.scroll_y = 0.0;
        }
        self.thread_session_mut().thread = Some(remote_thread);
        record_thread_load_epochs(self, is_initial_load, prev_empty, incremental_dirty);
        self.recalculate_unread_you_count();

        (is_dead, self.unread_count, None, is_initial_load)
    }

    /// Unified thread ingestion domain transition consolidating `CachedDisk`, `RemoteSynced`, and
    /// `DirectSeed` phases into a single cohesive [`TabSession`] method returning [`SessionTransition`].
    pub fn ingest_thread(
        &mut self,
        incoming: Thread,
        params: ThreadIngestParams<'_>,
    ) -> SessionTransition {
        use scry_runtime::ScrollOp;
        use crate::model::repository::IngestionPhase;

        let thread = if params.merge_ghosts {
            self.merge_in_flight_ghost_posts(incoming)
        } else {
            incoming
        };

        self.set_auth_recovery(None);
        self.set_show_archive_subposts(params.show_archive_subposts);

        let route_board_tno = match params.tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((board_code.as_str(), params.actual_thread_no.unwrap_or(*thread_no))),
            _ => None,
        };
        let auto_title = route_board_tno.map(|(b, tno)| thread.default_tab_title(b, tno));

        match params.phase {
            IngestionPhase::CachedDisk {
                needs_remote_catchup,
            } => {
                if thread.is_dead() {
                    self.mark_dead();
                }
                self.set_thread_data(Some(thread));
                let pending_target_post = self.pending_target_post();
                let target_idx = pending_target_post.and_then(|target_post| {
                    self.thread_data()
                        .and_then(|t| t.find_post_with_index(target_post))
                        .map(|(idx, _)| (target_post, idx))
                });
                let scroll = if let Some((target_post, idx)) = target_idx {
                    let _ = self.take_pending_target_post();
                    self.focus_item(idx);
                    let tr =
                        self.focus_and_align_post_body(params.tab_kind, target_post, None, false);
                    self.ensure_focused_visible(params.tab_kind, params.filters);
                    tr.scroll
                } else {
                    if !needs_remote_catchup {
                        let _ = self.take_pending_target_post();
                    }
                    self.ensure_focused_visible(params.tab_kind, params.filters);
                    params
                        .is_active_tab
                        .then(|| ScrollOp::ScrollToY(self.scroll_y()))
                };
                SessionTransition {
                    scroll,
                    badge: Some(self.tab_badge(params.extra_dead)),
                    auto_title,
                }
            }
            IngestionPhase::RemoteSynced | IngestionPhase::DirectSeed => {
                let (_is_dead, _unread, target_post, is_initial_load) = self
                    .apply_loaded_thread_with_scroll_prefs(
                        thread,
                        params.is_active_tab,
                        params.node_unread,
                        params.auto_scroll_at_bottom,
                        params.auto_scroll_background_at_bottom,
                    );
                let followed_bottom = std::mem::take(&mut self.followed_bottom_on_refresh);
                let badge = Some(self.tab_badge(params.extra_dead));
                if !params.is_auto_update
                    && let Some(item_no) = target_post
                {
                    let scroll = self
                        .focus_and_align_post_body(params.tab_kind, item_no, None, false)
                        .scroll;
                    return SessionTransition {
                        scroll,
                        badge,
                        auto_title,
                    };
                }
                self.ensure_focused_visible(params.tab_kind, params.filters);
                let scroll = if followed_bottom {
                    Some(ScrollOp::SnapBottom)
                } else if !params.is_auto_update && is_initial_load {
                    Some(ScrollOp::ScrollToY(0.0))
                } else {
                    None
                };
                SessionTransition {
                    scroll,
                    badge,
                    auto_title,
                }
            }
        }
    }

    /// Unified thread fetch error transition handling `CloudflareChallenge` banners, `404` dead marking,
    /// and local cache fallback when no thread is loaded yet.
    pub fn ingest_thread_error(
        &mut self,
        error: &crate::model::api::ChanTaskError,
        fallback_cached: Option<Thread>,
        params: ThreadIngestParams<'_>,
    ) -> SessionTransition {
        self.set_is_auto_updating(false);
        self.reset_refresh_timer();

        if let crate::model::api::ChanTaskError::CloudflareChallenge {
            domain,
            url,
            message,
        } = error
        {
            self.set_auth_recovery(Some(chan_auth_recovery_for_challenge(
                domain,
                url,
                Some(message.as_str()),
            )));
            return SessionTransition::default();
        }

        let is_404 = error.is_not_found();
        if is_404 {
            self.mark_dead();
        }

        let mut auto_title = None;
        if !params.is_private
            && self.thread_data().is_none()
            && let Some(cached) = fallback_cached
        {
            if let TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) = params.tab_kind
            {
                let actual_tno = params.actual_thread_no.unwrap_or(*thread_no);
                auto_title = Some(cached.default_tab_title(board_code, actual_tno));
            }
            self.set_thread_data(Some(cached));
        }

        SessionTransition {
            scroll: None,
            badge: is_404.then(|| self.tab_badge(params.extra_dead)),
            auto_title,
        }
    }

    /// Consumes the deferred snap-to-bottom flag set when a background tab followed new posts at
    /// the bottom (`auto_scroll_at_bottom && auto_scroll_background_at_bottom`) so activating that
    /// tab snaps directly to the updated bottom instead of restoring the stale pre-refresh `scroll_y`.
    pub fn take_pending_snap_bottom_on_activate(&mut self) -> bool {
        std::mem::take(&mut self.pending_snap_bottom_on_activate)
    }

    /// Chronologically merges and deduplicates posts from child threads into `Vec<MergedPostItem>`.
    pub fn build_merged_posts(
        threads: impl IntoIterator<Item = (String, u64, Thread)>,
    ) -> Vec<MergedPostItem> {
        Self::build_merged_posts_with_sites(threads.into_iter().map(|(board_code, thread_no, t)| {
            let site_id = t
                .posts
                .first()
                .and_then(|p| p.site_id.clone())
                .unwrap_or_else(crate::model::api::SiteId::four_chan);
            (site_id, board_code, thread_no, t)
        }))
    }

    /// Chronologically merges and deduplicates posts from mixed-site child threads into `Vec<MergedPostItem>`.
    pub fn build_merged_posts_with_sites(
        threads: impl IntoIterator<Item = (crate::model::api::SiteId, String, u64, Thread)>,
    ) -> Vec<MergedPostItem> {
        let mut combined: Vec<MergedPostItem> = Vec::new();
        for (site_id, board_code, thread_no, thread) in threads {
            for mut post in thread.posts {
                let eff_site = post.site_id.clone().unwrap_or_else(|| site_id.clone());
                if post.site_id.is_none() {
                    post.site_id = Some(eff_site.clone());
                }
                combined.push(MergedPostItem {
                    site_id: eff_site,
                    post,
                    board_code: board_code.clone(),
                    thread_no,
                });
            }
        }
        combined.sort_by_key(|i| (i.post.time, i.post.no, i.post.subnum));
        combined.dedup_by_key(|i| {
            (
                i.site_id.clone(),
                i.board_code.clone(),
                i.thread_no,
                i.post.stream_key(),
            )
        });
        combined
    }

    /// Computes per-child-thread read progress from the container's `merged_posts` and scroll/focus metrics.
    pub fn compute_container_unread_progress(&self) -> Option<ContainerUnreadProgress> {
        let merged_posts = self.merged_posts();
        let total_posts = merged_posts.len();
        if total_posts == 0 {
            return None;
        }

        let is_at_bottom = self.stream.content_height > self.stream.viewport_height
            && self.stream.scroll_y > 0.0
            && self.stream.scroll_y
                >= self.stream.content_height - self.stream.viewport_height - 60.0;

        let max_reached = if is_at_bottom {
            total_posts.saturating_sub(1)
        } else {
            let mut reached = self.stream.focused_idx;
            if self.stream.scroll_y > 0.0
                && self.stream.content_height > self.stream.viewport_height
                && self.stream.viewport_height > 0.0
            {
                let scroll_bottom = self.stream.scroll_y + self.stream.viewport_height;
                let progress = (scroll_bottom / self.stream.content_height).clamp(0.0, 1.0);
                let passed_posts = ((total_posts as f32) * progress).floor() as usize;
                if passed_posts > 0 {
                    reached = reached.max(passed_posts - 1);
                }
            }
            reached.min(total_posts.saturating_sub(1))
        };

        let mut remaining_in_container: HashMap<(crate::model::api::SiteId, String, u64), usize> =
            HashMap::new();
        if max_reached + 1 < total_posts {
            for item in &merged_posts[(max_reached + 1)..] {
                let key = (item.site_id.clone(), item.board_code.clone(), item.thread_no);
                *remaining_in_container.entry(key).or_insert(0) += 1;
            }
        }

        let mut max_seen_per_thread: HashMap<(crate::model::api::SiteId, String, u64), u64> =
            HashMap::new();
        for item in &merged_posts[..=max_reached] {
            let key = (item.site_id.clone(), item.board_code.clone(), item.thread_no);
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

#[inline]
fn format_u64_stack(mut n: u64, buf: &mut [u8; 20]) -> &str {
    if n == 0 {
        buf[19] = b'0';
        return std::str::from_utf8(&buf[19..]).unwrap_or("0");
    }
    let mut pos = 20;
    while n > 0 {
        pos -= 1;
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    std::str::from_utf8(&buf[pos..]).unwrap_or("")
}

/// Pre-compiled search filter backed by [`scry_runtime::CompiledTextMatcher`] avoiding per-post
/// regex compilation and heap allocations across 10,000+ post streams.
pub(crate) struct CompiledSearchFilter {
    matcher: scry_runtime::CompiledTextMatcher,
}

impl CompiledSearchFilter {
    pub fn new(pattern: &str) -> Self {
        Self {
            matcher: scry_runtime::CompiledTextMatcher::compile_search(pattern),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.matcher.is_empty()
    }

    #[inline]
    pub fn matches_str(&self, field: &str) -> bool {
        self.matcher.is_empty() || self.matcher.is_match(field)
    }

    #[inline]
    pub fn matches_any(&self, fields: &[&str]) -> bool {
        self.matcher.is_empty() || self.matcher.matches_any(fields)
    }
}

pub fn matches_filter(pattern: &str, fields: &[&str]) -> bool {
    CompiledSearchFilter::new(pattern).matches_any(fields)
}

pub(crate) fn is_post_visible_compiled(
    post: &Post,
    board_code: &str,
    view_mode: ThreadViewMode,
    compiled_search: &CompiledSearchFilter,
    precleaned_com: Option<&str>,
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

    if compiled_search.is_empty() {
        return true;
    }

    let mut no_buf = [0u8; 20];
    let no_str = format_u64_stack(post.no, &mut no_buf);
    if compiled_search.matches_str(no_str) {
        return true;
    }

    if let Some(com) = precleaned_com {
        if compiled_search.matches_str(com) {
            return true;
        }
    } else if let Some(com) = post.clean_com()
        && compiled_search.matches_str(&com)
    {
        return true;
    }

    if let Some(ref raw_sub) = post.sub
        && !raw_sub.is_empty()
        && let Some(sub) = post.clean_sub()
        && compiled_search.matches_str(&sub)
    {
        return true;
    }

    if !post.name.contains('&') {
        compiled_search.matches_str(post.name.trim())
    } else {
        compiled_search.matches_str(&post.clean_name())
    }
}

pub fn is_post_visible(
    post: &Post,
    board_code: &str,
    view_mode: ThreadViewMode,
    search_filter: &str,
    filters: &[FilterRule],
) -> bool {
    let compiled = CompiledSearchFilter::new(search_filter);
    is_post_visible_compiled(post, board_code, view_mode, &compiled, None, filters)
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

pub(crate) fn is_catalog_thread_visible_compiled(
    thread: &CatalogThread,
    board_code: &str,
    compiled_search: &CompiledSearchFilter,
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
            site_id: thread.site_id.clone(),
            origin_board: thread.origin_board.clone(),
            ..Default::default()
        };

        for rule in filters {
            if rule.hide && rule.matches(&dummy_op, thread.effective_board(board_code)) {
                return false;
            }
        }
    }

    if compiled_search.is_empty() {
        return true;
    }

    let mut no_buf = [0u8; 20];
    let no_str = format_u64_stack(thread.no, &mut no_buf);
    let sub = thread.clean_sub();
    let com = thread.clean_com();
    let name = &thread.name;
    let fn_str = thread.filename.as_deref().unwrap_or_default();
    let tag_str = thread.tag.as_deref().unwrap_or_default();

    compiled_search.matches_any(&[sub, com, name, no_str, fn_str, tag_str])
}

pub fn is_catalog_thread_visible(
    thread: &CatalogThread,
    board_code: &str,
    search_filter: &str,
    filters: &[FilterRule],
) -> bool {
    let compiled = CompiledSearchFilter::new(search_filter);
    is_catalog_thread_visible_compiled(thread, board_code, &compiled, filters)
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
            ..Default::default()
        }
    }

    #[test]
    fn test_tab_session_quote_nesting_and_pruning() {
        let mut session = TabSession::default();
        session.set_media_expanded_at_path(&[100, 101, 102], true);

        assert!(session.toggle_quote_at_path(vec![100], 101));
        assert!(session.toggle_quote_at_path(vec![100, 101], 102));
        assert_eq!(session.nested_quotes().len(), 2);

        // Unnesting [100] -> 101 must prune descendant nested_quotes and expanded_media
        assert!(!session.toggle_quote_at_path(vec![100], 101));
        assert!(session.nested_quotes().is_empty());
        assert!(session.is_media_expansion_empty());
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
        assert!(session.is_media_path_expanded(&[100]));

        assert!(matches!(
            session.toggle_media_at_path(&kind, vec![100], &[], true),
            MediaToggleOutcome::Collapsed
        ));
        assert!(!session.is_media_path_expanded(&[100]));

        // Video post returns OpenVideo without entering expanded_media
        match session.toggle_media_at_path(&kind, vec![103], &[], true) {
            MediaToggleOutcome::OpenVideo { post, .. } => assert_eq!(post.no, 103),
            other => panic!("Expected OpenVideo, got {:?}", other),
        }
        assert!(!session.is_media_path_expanded(&[103]));

        // Toggle all inline media expands non-video images (100, 102)
        let downloads = session.toggle_all_inline_media(&kind);
        assert_eq!(downloads.len(), 3);
        assert_eq!(session.expanded_media_paths(), vec![vec![100], vec![102]]);

        // Toggling again collapses all
        let downloads_after = session.toggle_all_inline_media(&kind);
        assert!(downloads_after.is_empty());
        assert!(session.is_media_expansion_empty());
    }

    #[test]
    fn test_toggle_media_zoom_scoped_to_thread_container_and_archive() {
        let board_kind = TabKind::board("g", "4chan");
        let mut board_session = TabSession::with_board(IndexPage {
            threads: vec![PageThread {
                posts: sample_thread().posts,
                ..Default::default()
            }],
        });
        assert!(matches!(
            board_session.toggle_media_zoom_at_path(&board_kind, vec![100], &[], false),
            MediaToggleOutcome::None
        ));
        assert!(board_session.is_media_expansion_empty());

        let thread_kind = TabKind::thread("g", 100, "OP", "4chan");
        let mut thread_session = TabSession::with_thread(sample_thread());
        assert!(matches!(
            thread_session.toggle_media_zoom_at_path(&thread_kind, vec![100], &[], true),
            MediaToggleOutcome::ExpandedImage { .. }
        ));
        assert_eq!(
            thread_session.media_expansion_mode_at_path(&[100]),
            scry_core::MediaExpansionMode::FullResolution
        );
    }

    #[test]
    fn test_tab_session_view_mode_jump_and_copy_resolution() {
        let mut session = TabSession::with_thread(sample_thread());
        session.focus_item(1); // Text-only post 101
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        assert_eq!(
            session.focused_text_for_copy(&kind, &[]).as_deref(),
            Some(">>100 Text-only reply")
        );

        // Switching to ImagesOnly advances focus from text-only post 101 (idx 1) to image post 102 (idx 2)
        session.apply_view_mode(ThreadViewMode::ImagesOnly, "g", &[]);
        assert_eq!(session.focused_idx(), 2);
        assert_eq!(session.pending_scroll_target(), Some(102));

        // Jump to OP post 100 records jump history from post 102
        session.set_scroll_y(285.0);
        assert_eq!(session.jump_to_local_post(100), Some(0));
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.jump_list().len(), 1);
        assert_eq!(session.jump_list().entries()[0].item_key, 102);
        assert_eq!(session.jump_list().entries()[0].scroll_y, 285.0);
    }

    #[test]
    fn test_tab_session_navigation_nesting_and_search_stepping() {
        use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};

        let mut session = TabSession::with_thread(sample_thread());
        session.set_unread_counts(3, 0);
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        // NavigateNext advances focus and decrements unread_count
        let nav1 = session.navigate_next(&kind, &[]);
        assert_eq!(
            nav1.scroll,
            Some(ScrollOp::AlignItem {
                item_key: 101,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            })
        );
        assert_eq!(session.focused_idx(), 1);
        assert_eq!(session.unread_count(), 2);

        // NavigateBottom selects last visible post and clears unread_count
        let nav_bot = session.navigate_bottom(&kind, &[]);
        assert_eq!(nav_bot.scroll, Some(ScrollOp::SnapBottom));
        assert_eq!(session.focused_idx(), 3);
        assert_eq!(session.unread_count(), 0);

        // NavigateTop selects first visible post (respecting ImagesOnly)
        session.set_view_mode_raw(ThreadViewMode::ImagesOnly);
        session.set_search_filter("102".to_string());
        let nav_top = session.navigate_top(&kind, &[]);
        assert_eq!(nav_top.scroll, Some(ScrollOp::SnapTop));
        assert_eq!(session.focused_idx(), 2);
        session.set_view_mode_raw(ThreadViewMode::All);
        session.set_search_filter(String::new());

        // Root post nesting ('c') on post 101 (quotes 100, replied to by 102)
        session.focus_item(1);
        assert!(session.toggle_root_post_nesting(&kind));
        assert_eq!(
            session.nested_quotes(),
            &[(vec![101], 100), (vec![101], 102)]
        );

        // NavigateNested ('J' / 'K') cycles through nested paths and back to root
        assert_eq!(
            session.navigate_nested(&kind, true).scroll,
            Some(ScrollOp::AlignItem {
                item_key: 101,
                sub_path: Some(vec![101, 100]),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            })
        );
        assert_eq!(
            session.navigate_nested(&kind, true).scroll,
            Some(ScrollOp::AlignItem {
                item_key: 101,
                sub_path: Some(vec![101, 102]),
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            })
        );
        assert_eq!(
            session.navigate_nested(&kind, true).scroll,
            Some(ScrollOp::AlignItem {
                item_key: 101,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            })
        );

        // In-page search match stepping ('n' / 'N')
        session.set_in_page_search_query("reply".to_string());
        let step1 = session.step_search_match(&kind, &[], true);
        assert_eq!(
            step1.scroll,
            Some(ScrollOp::AlignItem {
                item_key: 102,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            })
        );
        assert_eq!(session.focused_idx(), 2);
    }

    #[test]
    fn test_container_unread_progress_and_child_reconciliation() {
        let merged = TabSession::build_merged_posts(vec![(
            "g".to_string(),
            100,
            sample_thread(),
        )]);
        assert_eq!(merged.len(), 4);

        let mut container_session = TabSession::with_merged(merged);
        container_session.focus_item(1); // Reached up to post 101 (index 1), leaving 102 and 103 unread in container
        let progress = container_session
            .compute_container_unread_progress()
            .expect("progress should exist");
        assert!(!progress.is_at_bottom);
        assert_eq!(
            progress.max_seen_per_thread.get(&(
                crate::model::api::SiteId::four_chan(),
                "g".to_string(),
                100,
            )),
            Some(&101)
        );
        assert_eq!(
            progress
                .remaining_in_container
                .get(&(crate::model::api::SiteId::four_chan(), "g".to_string(), 100)),
            Some(&2)
        );

        let mut child_session = TabSession::with_thread(sample_thread());
        child_session.set_unread_counts(3, 0);
        let new_unread = child_session.reconcile_child_unread(3, Some(101), 2, false);
        assert_eq!(new_unread, 2);
        assert_eq!(child_session.unread_count(), 2);
    }

    #[test]
    fn test_activate_selected_and_nested_video_toggle() {
        let mut thread = sample_thread();
        // Make post 102 a .webm video
        thread.posts[2].ext = Some(".webm".to_string());
        let mut session = TabSession::with_thread(thread);
        session.focus_reply_item(1, vec![101, 102]);
        let kind = TabKind::thread("g".to_string(), 100, "OP".to_string(), "4chan".to_string());

        // Activating Enter/o on a nested video post returns OpenVideo without polluting expanded_media
        match session.activate_selected(&kind, &[]) {
            SelectionAction::MediaToggled(MediaToggleOutcome::OpenVideo { post, .. }) => {
                assert_eq!(post.no, 102);
            }
            other => panic!("Expected OpenVideo on nested video post, got {:?}", other),
        }
        assert!(session.is_media_expansion_empty());
    }

    #[test]
    fn test_pending_frame_request_and_comment_hydration_windows() {
        let mut session = TabSession::with_thread(sample_thread());
        session.set_pending_scroll_target(100);
        session.set_pending_media_check(vec![102]);
        assert!(session.has_pending_frame_request());
        assert_eq!(
            session.take_pending_frame_request(),
            Some(PendingFrameRequest::ScrollToPost(100))
        );
        assert_eq!(
            session.take_pending_frame_request(),
            Some(PendingFrameRequest::CheckExpandedMedia {
                path: vec![102],
                attachment_idx: 0,
            })
        );
        session.set_pending_collapse_check(vec![101]);
        assert_eq!(
            session.take_pending_frame_request(),
            Some(PendingFrameRequest::CheckCollapsedCard(vec![101]))
        );
        assert!(!session.has_pending_frame_request());
    }

    #[test]
    fn test_post_selection_and_screenshot_request_resolution() {
        let mut session = TabSession::with_thread(sample_thread());
        session.focus_item(1); // Post #101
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
        assert_eq!(session.selected_posts().len(), 2);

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

        session.set_view_mode_raw(ThreadViewMode::ImagesOnly);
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
        let mut container_session = TabSession::with_merged(merged);
        container_session.set_view_mode_raw(ThreadViewMode::Gallery);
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
        session.set_view_mode_raw(ThreadViewMode::All);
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
        let fn_ctx = build_chan_screenshot_filename_context(
            "4chan",
            Some(&("g".to_string(), 100)),
            "/g/ - OP",
            "",
            ScreenshotScope::SelectedOrFocused,
            &[101],
            ThreadViewMode::All,
        );
        assert_eq!(
            ScreenshotFilenameConfig::default().format_filename_utc(&fn_ctx, 1_700_000_000),
            "20231114221320-g-100-p101.png"
        );

        // 5. Escape (clear_active_overlays) clears selected_posts before expanded_media
        session.set_media_expanded_at_path(&[100], true);
        session.clear_active_overlays(&thread_kind, &[], false);
        assert!(session.selected_posts().is_empty());
        assert_eq!(session.stream().expanded_media.len(), 1);

        // 6. Screenshot status pill auto-expires only after max_age
        session.set_screenshot_status(Some("📸 Saved screenshot_100_all.png".to_string()));
        let set_at = session
            .screenshot_status_set_at()
            .expect("timestamp recorded");
        assert!(!session.expire_screenshot_status_if_older_than(
            set_at + std::time::Duration::from_secs(1),
            std::time::Duration::from_millis(2800),
        ));
        assert!(session.screenshot_status().is_some());
        assert!(session.expire_screenshot_status_if_older_than(
            set_at + std::time::Duration::from_secs(3),
            std::time::Duration::from_millis(2800),
        ));
        assert!(session.screenshot_status().is_none());
        assert!(session.screenshot_status_set_at().is_none());
    }

    #[test]
    fn test_selected_only_view_mode_visibility_and_navigation() {
        let mut session = TabSession::with_thread(Thread {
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
            ..Default::default()
        });
        session.focus_item(1); // #101 is not selected
        session.toggle_post_selection(100);
        session.toggle_post_selection(102);

        session.apply_view_mode(ThreadViewMode::SelectedOnly, "g", &[]);
        assert_eq!(session.view_mode(), ThreadViewMode::SelectedOnly);
        assert_eq!(session.focused_idx(), 2); // advanced from #101 to #102

        let tab_kind = TabKind::thread("g", 100, "", "4chan");
        session.navigate_prev(&tab_kind, &[]);
        assert_eq!(session.focused_idx(), 0); // skipped #101 to #100
        session.navigate_next(&tab_kind, &[]);
        assert_eq!(session.focused_idx(), 2); // skipped #101 to #102

        session.clear_post_selection();
        assert_eq!(
            session.view_mode(),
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
        use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};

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
        let mut session = TabSession::with_archive(records);
        session.set_archive_loaded(session.archive_threads().unwrap_or(&[]).to_vec(), vec!["g".to_string()]);
        session.set_archive_full_media_only(true);
        session.set_in_page_search_query("match token".to_string());
        session.focus_item(0); // #500 is hidden when archive_full_media_only == true
        let kind = TabKind::View(ChanRoute::Archive {
            board_code: None,
            site: None,
        });

        session.ensure_focused_visible(&kind, &[]);
        assert_eq!(session.focused_idx(), 1);

        assert_eq!(session.matching_visible_post_indices("", &[]), vec![1, 3]);

        assert_eq!(
            session.navigate_next(&kind, &[]).scroll,
            Some(ScrollOp::AlignItem {
                item_key: 503,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            })
        );
        assert_eq!(session.focused_idx(), 3);

        assert_eq!(
            session.navigate_prev(&kind, &[]).scroll,
            Some(ScrollOp::AlignItem {
                item_key: 501,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::FocusStep { is_down: false },
            })
        );
        assert_eq!(session.focused_idx(), 1);

        session.navigate_bottom(&kind, &[]);
        assert_eq!(session.focused_idx(), 3);
        session.navigate_top(&kind, &[]);
        assert_eq!(session.focused_idx(), 1);
    }

    #[test]
    fn test_post_draft_and_deletion_domain_workflows() {
        let mut session = TabSession::with_thread(sample_thread());

        // 1. Draft submission validation & preparation
        assert!(
            session
                .update_draft(|d| d.prepare_submission("g", None, "pwd123"))
                .is_none()
        );
        assert_eq!(
            session.draft().status_error.as_deref(),
            Some("Please enter a comment or attach a file.")
        );

        session.update_draft(|d| d.comment = "Hello thread".to_string());
        assert!(
            session
                .update_draft(|d| d.prepare_submission("g", None, "pwd123"))
                .is_none()
        );
        assert_eq!(
            session.draft().status_error.as_deref(),
            Some("New threads require a file attachment.")
        );

        let (req, sub, com) = session
            .update_draft(|d| d.prepare_submission("/g/", Some(100), "pwd123"))
            .expect("reply submission should prepare");
        assert_eq!(req.board, "g");
        assert_eq!(req.resto, 100);
        assert_eq!(sub, "");
        assert_eq!(com, "Hello thread");
        assert!(session.draft().is_submitting);

        // 2. Submission outcome records (You) post and clears draft
        let outcome = PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 100,
            post_no: 100,
            set_cookies: Vec::new(),
        };
        session.apply_submission_outcome(Ok(&outcome), "pwd123", false);
        assert!(session.is_you_post(100));
        assert!(!session.draft().is_submitting);
        assert_eq!(
            session.draft().status_info.as_deref(),
            Some("✓ Posted #100!")
        );

        // 3. Delete request preparation & completion marks post deleted
        session.open_delete_confirmation(100, "g", true, "fallback");
        let del_req = session
            .prepare_delete_request(true)
            .expect("delete request should prepare");
        assert_eq!(del_req.post_no, 100);
        assert!(del_req.image_only);
        assert!(session.apply_delete_outcome(100, true, Ok(())));
        assert!(session.delete_confirm().is_none());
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
        let mut session = TabSession::with_thread(Thread::new(posts));
        session.set_viewport_size(900.0, 600.0);
        session.focus_reply_item(0, vec![1000, 1001]);
        let fixed_estimator =
            |_s: &TabSession, _item: &StreamPostRef<'_>, _is_cont: bool, _idx: &StreamIndexData| {
                200.0_f32
            };

        session.set_scroll_y(60.0);
        assert!(
            !session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator),
            "focused_idx must remain unchanged while post 0 is still substantially visible"
        );
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.focused_nested_path(), Some(&[1000, 1001][..]));

        session.set_scroll_y(540.0);
        assert!(session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator));
        assert!(
            (2..=4).contains(&session.focused_idx()),
            "Expected topmost visible post around index 2..=4 at scroll_y=540, got {}",
            session.focused_idx()
        );
        assert!(session.focused_nested_path().is_none());

        session.set_scroll_y(2200.0);
        session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator);
        assert!(session.focused_idx() >= 7);

        session.set_scroll_y(0.0);
        assert!(session.clamp_focus_to_viewport_with_estimator(&kind, &[], fixed_estimator));
        assert!(
            (1..=3).contains(&session.focused_idx()),
            "Scrolling up to [0, 600] must clamp to the bottommost substantially visible post in [0, 600], got {}",
            session.focused_idx()
        );
    }

    #[test]
    fn test_quote_post_with_context_auto_sets_or_locks_destination_and_cross_board_syntax() {
        let mut session = TabSession::default();

        // 1. Closed draft -> auto-sets Reply destination and inserts >>post_no
        session.quote_post_with_context_into_draft(1005, "g", 1000, None, "Anon");
        assert!(session.draft().is_open);
        assert_eq!(session.draft().name, "Anon");
        assert_eq!(
            session.draft().destination,
            Some(PostDestination::Reply {
                board_code: "g".to_string(),
                thread_no: 1000,
            })
        );
        assert_eq!(session.draft().comment, ">>1005\n");

        // 2. Open with empty content -> still auto-retargets Reply destination
        session.update_draft(|d| d.comment.clear());
        session.quote_post_with_context_into_draft(2009, "a", 2000, None, "Anon");
        assert_eq!(
            session.draft().destination,
            Some(PostDestination::Reply {
                board_code: "a".to_string(),
                thread_no: 2000,
            })
        );
        assert_eq!(session.draft().comment, ">>2009\n");

        // 3. Open with non-empty content -> locks PostDestination!
        // Same-board quote uses >>no; cross-board quote uses >>>/board/no
        session.quote_post_with_context_into_draft(2015, "A", 2099, None, "Anon");
        assert_eq!(
            session.draft().destination,
            Some(PostDestination::Reply {
                board_code: "a".to_string(),
                thread_no: 2000,
            }),
            "Non-empty draft must keep destination locked to #2000"
        );
        assert_eq!(session.draft().comment, ">>2009\n>>2015\n");

        session.quote_post_with_context_into_draft(3050, "g", 3000, Some("cross quote"), "Anon");
        assert_eq!(
            session.draft().destination,
            Some(PostDestination::Reply {
                board_code: "a".to_string(),
                thread_no: 2000,
            }),
            "Non-empty draft must keep destination locked across boards"
        );
        assert_eq!(
            session.draft().comment,
            ">>2009\n>>2015\n>>>/g/3050\n> cross quote\n"
        );

        // 4. Cursor-positioned quoting: moving cursor to start (0) or middle inserts at cursor, not end!
        session.update_draft(|d| d.set_comment_cursor_bytes(0, 0));
        session.quote_post_with_context_into_draft(2001, "a", 2000, None, "Anon");
        assert_eq!(
            session.draft().comment,
            ">>2001\n>>2009\n>>2015\n>>>/g/3050\n> cross quote\n"
        );
        assert_eq!(
            session.draft().comment_cursor,
            Some((7, 7)),
            "Cursor must advance immediately after inserted quote at index 7"
        );

        // Consecutive quote without moving cursor inserts right after `>>2001\n` (still before `>>2009`)!
        session.quote_post_with_context_into_draft(2002, "a", 2000, None, "Anon");
        assert_eq!(
            session.draft().comment,
            ">>2001\n>>2002\n>>2009\n>>2015\n>>>/g/3050\n> cross quote\n"
        );
        assert_eq!(session.draft().comment_cursor, Some((14, 14)));
    }

    #[test]
    fn test_merge_background_you_posts_preserves_live_toggle_marks_unmarks_submissions_and_ghost_posts() {
        let mut initial_thread = sample_thread();
        initial_thread.posts.push(Post {
            no: 104,
            resto: 100,
            deleted: Some(1),
            com: Some("Local GhostPost".to_string()),
            ..Default::default()
        });
        let mut session = TabSession::with_thread(initial_thread);

        // 1. Initial background SQLite load brings {100, 101}
        let mut initial_db = HashMap::new();
        initial_db.insert(100, "pw_db".to_string());
        initial_db.insert(101, "pw_db".to_string());
        assert!(session.merge_single_board_you_posts("g", initial_db.clone()));
        assert!(session.you_posts_loaded());
        assert!(session.is_you_post(100));
        assert!(session.is_you_post(101));

        // 2. While a background auto-update is in flight (carrying stale `initial_db = {100, 101}`):
        //    - User unmarks #101 via ToggleYou
        //    - User marks #102 via ToggleYou
        //    - User submits new post #105 via QuickReply
        //    - GhostPost #104 has in-memory (You)
        session.apply_you_post_toggle(101, false, "");
        session.apply_you_post_toggle(102, true, "pw_manual");
        let sub_outcome = PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 100,
            post_no: 105,
            set_cookies: Vec::new(),
        };
        session.apply_submission_outcome(Ok(&sub_outcome), "pw_sub", false);
        session.record_live_you_post_for_site(
            &crate::model::api::SiteId::four_chan(),
            Some("g"),
            104,
            "pw_ghost",
        );

        // Remote update arrives without GhostPost #104 and with new reply #106 quoting >>102 (manual You)
        let mut remote_update = sample_thread();
        remote_update.posts.push(Post {
            no: 106,
            resto: 100,
            com: Some(">>102 replying to manual (You)".to_string()),
            ..Default::default()
        });
        remote_update.warm_index();

        let reconciled_thread = session.merge_in_flight_ghost_posts(remote_update);
        session.merge_single_board_you_posts("g", initial_db.clone());
        let (_dead, unread, _target, _init) = session.apply_loaded_thread(reconciled_thread, false, 0);
        assert_eq!(unread, 1);

        assert!(session.is_you_post(100), "DB (You) #100 must remain");
        assert!(
            !session.is_you_post(101),
            "Manually unmarked #101 must NOT be resurrected by stale background SQLite map"
        );
        assert_eq!(
            session.you_posts().get(&102).map(String::as_str),
            Some("pw_manual"),
            "Manually marked #102 must survive background SQLite merge"
        );
        assert_eq!(
            session.you_posts().get(&105).map(String::as_str),
            Some("pw_sub"),
            "In-flight submitted post #105 must survive background SQLite merge"
        );
        assert_eq!(
            session.you_posts().get(&104).map(String::as_str),
            Some("pw_ghost"),
            "In-memory GhostPost #104 (You) must survive background SQLite merge"
        );
        assert!(
            session
                .thread_data()
                .and_then(|t| t.find_post(104))
                .is_some_and(|p| p.is_deleted()),
            "In-memory GhostPost #104 must survive incoming thread update"
        );
        assert_eq!(
            session.unread_you_count(), 1,
            "New post #106 quoting manual (You) #102 must count toward unread_you_count"
        );

        // 3. Re-marking #101 clears tombstone and persists across subsequent merges
        session.apply_you_post_toggle(101, true, "pw_remark");
        session.merge_single_board_you_posts("g", HashMap::new());
        assert_eq!(
            session.you_posts().get(&101).map(String::as_str),
            Some("pw_remark")
        );
    }

    #[test]
    fn test_session_revisions_dirty_posts_ring_buffer_and_session_transitions() {
        use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};

        let mut session = TabSession::default();
        assert_eq!(session.revisions(), SessionRevisions::default());
        assert_eq!(session.dirty_posts_since(0), DirtyPosts::None);

        // 1. Loading a thread bumps route_epoch, stream_items_epoch, comments_epoch, layout_epoch -> DirtyPosts::All
        session.set_thread_data(Some(sample_thread()));
        let r1 = session.revisions();
        assert!(r1.route_epoch >= 1);
        assert!(r1.stream_items_epoch >= 1);
        assert!(r1.comments_epoch >= 1);
        assert!(r1.layout_epoch >= 1);
        assert_eq!(session.dirty_posts_since(0), DirtyPosts::All);
        assert_eq!(session.dirty_posts_since(r1.layout_epoch), DirtyPosts::None);

        // 2. Toggling (You) on OP #100 (quoted by #101) bumps comments_epoch + layout_epoch
        //    and records ONLY [100, 101] in DirtyPosts::Posts!
        session.apply_you_post_toggle(100, true, "pw");
        let r2 = session.revisions();
        assert!(r2.comments_epoch > r1.comments_epoch);
        assert!(r2.layout_epoch > r1.layout_epoch);
        match session.dirty_posts_since(r1.layout_epoch) {
            DirtyPosts::Posts(posts) => {
                assert!(posts.contains(&100));
                assert!(posts.contains(&101));
                assert!(!posts.contains(&102));
                assert!(!posts.contains(&103));
            }
            other => panic!("Expected DirtyPosts::Posts([100, 101]), got {:?}", other),
        }
        assert_eq!(session.dirty_posts_since(r2.layout_epoch), DirtyPosts::None);

        // 3. Toggling media on #102 bumps layout_epoch (without bumping comments_epoch) and records [102]
        let kind = TabKind::thread("g", 100, "OP", "4chan");
        let _ = session.toggle_media_at_path(&kind, vec![102], &[], true);
        let r3 = session.revisions();
        assert_eq!(r3.comments_epoch, r2.comments_epoch);
        assert!(r3.layout_epoch > r2.layout_epoch);
        assert_eq!(
            session.dirty_posts_since(r2.layout_epoch),
            DirtyPosts::Posts(&[102])
        );

        // 4. Draft mutation bumps draft_epoch
        session.quote_post_into_draft(101, None, "Anon");
        let r4 = session.revisions();
        assert!(r4.draft_epoch > r3.draft_epoch);

        // 5. Navigation returns SessionTransition with direct ScrollOp + TabBadge and bumps focus_epoch
        session.set_unread_counts(3, 1);
        let tr = session.navigate_next(&kind, &[]);
        let r5 = session.revisions();
        assert!(r5.focus_epoch > r4.focus_epoch);
        assert_eq!(
            tr.scroll,
            Some(ScrollOp::AlignItem {
                item_key: 101,
                sub_path: None,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down: true },
            })
        );
        assert_eq!(tr.badge.as_ref().map(|b| b.primary_count), Some(2));

        // 6. Ring buffer overflow (> DIRTY_POST_RING_CAPACITY = 64) degrades old seen_epoch to DirtyPosts::All
        //    while recent seen_epoch still receives exact DirtyPosts::Posts slice!
        let before_burst = session.revisions().layout_epoch;
        let mut mid_epoch = 0;
        for i in 0..70u64 {
            session.invalidate_post_layout(5000 + i);
            if i == 64 {
                mid_epoch = session.revisions().layout_epoch;
            }
        }
        assert_eq!(
            session.dirty_posts_since(before_burst),
            DirtyPosts::All,
            "seen_epoch behind 64-entry ring capacity must degrade to DirtyPosts::All"
        );
        assert_eq!(
            session.dirty_posts_since(mid_epoch),
            DirtyPosts::Posts(&[5065, 5066, 5067, 5068, 5069]),
            "recent seen_epoch within ring capacity must return exact dirty post slice"
        );
    }

    #[test]
    fn test_format_last_refreshed_pill_at_same_day_same_year_and_prior_year() {
        use chrono::TimeZone as _;

        let now_local = chrono::Local
            .with_ymd_and_hms(2026, 6, 15, 14, 30, 0)
            .single()
            .unwrap();

        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(None, scry_core::TimestampDisplayMode::SystemTime, now_local),
            None
        );

        // Same local date -> "Refreshed HH:MM" in SystemTime, relative in Relative / RelativeRecent
        let same_day = chrono::Local
            .with_ymd_and_hms(2026, 6, 15, 9, 5, 0)
            .single()
            .unwrap();
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 09:05")
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::Relative,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 5h ago")
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(same_day.timestamp()),
                scry_core::TimestampDisplayMode::RelativeRecent,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 5h ago")
        );

        // Same local year, different date -> "Refreshed %b %d %H:%M" in SystemTime & RelativeRecent
        let same_year = chrono::Local
            .with_ymd_and_hms(2026, 3, 4, 18, 42, 0)
            .single()
            .unwrap();
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(same_year.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            )
            .as_deref(),
            Some("Refreshed Mar 04 18:42")
        );
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(same_year.timestamp()),
                scry_core::TimestampDisplayMode::RelativeRecent,
                now_local,
            )
            .as_deref(),
            Some("Refreshed Mar 04 18:42")
        );

        // Earlier year -> "Refreshed %Y-%m-%d %H:%M"
        let earlier_year = chrono::Local
            .with_ymd_and_hms(2025, 12, 31, 23, 59, 0)
            .single()
            .unwrap();
        assert_eq!(
            scry_runtime::format_last_refreshed_pill_at(
                Some(earlier_year.timestamp()),
                scry_core::TimestampDisplayMode::SystemTime,
                now_local,
            )
            .as_deref(),
            Some("Refreshed 2025-12-31 23:59")
        );
    }

    #[test]
    fn test_nest_child_parent_and_sibling_level_navigation() {
        let thread = Thread::new(vec![
            Post {
                no: 100,
                resto: 0,
                time: 1000,
                com: Some("OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                time: 1001,
                com: Some("&gt;&gt;100 first child".to_string()),
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                time: 1002,
                com: Some("&gt;&gt;100 second child".to_string()),
                ..Default::default()
            },
            Post {
                no: 103,
                resto: 100,
                time: 1003,
                com: Some("&gt;&gt;101 first grandchild".to_string()),
                ..Default::default()
            },
            Post {
                no: 104,
                resto: 100,
                time: 1004,
                com: Some("&gt;&gt;101 second grandchild".to_string()),
                ..Default::default()
            },
            Post {
                no: 105,
                resto: 100,
                time: 1005,
                com: Some("standalone root reply".to_string()),
                ..Default::default()
            },
        ]);

        let thread_kind = TabKind::thread("g", 100, "Test", "4chan");
        let mut session = TabSession::with_thread(thread);
        let rev0 = session.revisions();

        // 1. `l` on root #100 auto-expands direct replies [101, 102] and focuses first child [100, 101]
        let (tr, cross) = session.navigate_nest_child(&thread_kind);
        assert!(cross.is_empty());
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.focused_nested_path(), Some(&[100, 101][..]));
        assert!(tr.scroll.is_some(), "l must emit ScrollIntent");
        let rev1 = session.revisions();
        assert!(rev1.comments_epoch > rev0.comments_epoch);
        assert!(rev1.layout_epoch > rev0.layout_epoch);

        // 2. Repeated `l` on [100, 101] auto-expands direct replies [103, 104] and enters grandchild [100, 101, 103]
        let (tr, cross) = session.navigate_nest_child(&thread_kind);
        assert!(cross.is_empty());
        assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
        assert!(tr.scroll.is_some());

        // 3. `l` on leaf grandchild [100, 101, 103] (which has no children) is a safe no-op
        let (tr_leaf, _) = session.navigate_nest_child(&thread_kind);
        assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
        assert!(tr_leaf.scroll.is_none());

        // 4. `j`/`k` at depth 2 moves between siblings and clamps at first/last sibling without jumping to root
        let tr = session.navigate_next(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.focused_nested_path(), Some(&[100, 101, 104][..]));
        assert!(tr.scroll.is_some());

        let tr_clamp_end = session.navigate_next(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 0, "j at last sibling must clamp and not jump root");
        assert_eq!(session.focused_nested_path(), Some(&[100, 101, 104][..]));
        assert!(tr_clamp_end.scroll.is_none());

        let tr = session.navigate_prev(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
        assert!(tr.scroll.is_some());

        let tr_clamp_start = session.navigate_prev(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 0, "k at first sibling must clamp and not jump root");
        assert_eq!(session.focused_nested_path(), Some(&[100, 101, 103][..]));
        assert!(tr_clamp_start.scroll.is_none());

        // 5. `h` steps up depth 2 -> depth 1, and `j` at depth 1 moves to sibling [100, 102] and clamps
        let tr = session.navigate_nest_parent(&thread_kind);
        assert_eq!(session.focused_nested_path(), Some(&[100, 101][..]));
        assert!(tr.scroll.is_some());

        let tr = session.navigate_next(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.focused_nested_path(), Some(&[100, 102][..]));
        assert!(tr.scroll.is_some());

        let tr_clamp_d1 = session.navigate_next(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.focused_nested_path(), Some(&[100, 102][..]));
        assert!(tr_clamp_d1.scroll.is_none());

        // 6. `h` steps up depth 1 -> root -> no-op at root without collapsing open replies
        let open_edges_before = session.nested_quotes().to_vec();
        assert!(!open_edges_before.is_empty());

        let tr = session.navigate_nest_parent(&thread_kind);
        assert_eq!(session.focused_nested_path(), None);
        assert!(tr.scroll.is_some());
        assert_eq!(
            session.nested_quotes(),
            open_edges_before.as_slice(),
            "h returning to root must NOT collapse open replies"
        );

        let tr_root_noop = session.navigate_nest_parent(&thread_kind);
        assert_eq!(session.focused_nested_path(), None);
        assert!(tr_root_noop.scroll.is_none());
        assert_eq!(
            session.nested_quotes(),
            open_edges_before.as_slice(),
            "h at root must be a safe no-op and keep open replies intact"
        );

        // 7. Root-level `j`/`k` when sub_focus == None preserves normal root stepping
        let tr = session.navigate_next(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 1);
        assert_eq!(session.focused_nested_path(), None);
        assert!(tr.scroll.is_some());

        let tr = session.navigate_prev(&thread_kind, &[]);
        assert_eq!(session.focused_idx(), 0);
        assert_eq!(session.focused_nested_path(), None);
        assert!(tr.scroll.is_some());

        // 8. Board tab: `h` and `l` are safe no-ops and never toggle OP comment expansion
        let board_kind = TabKind::board("g", "4chan");
        let mut board_session = TabSession::default();
        board_session.set_board_data(Some(IndexPage {
            threads: vec![PageThread {
                posts: vec![
                    Post {
                        no: 500,
                        resto: 0,
                        time: 2000,
                        com: Some("Board OP text".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 501,
                        resto: 500,
                        time: 2001,
                        com: Some("&gt;&gt;500 preview reply".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
        }));
        assert!(!board_session.is_comment_expanded(500));
        let (tr_l, cross_l) = board_session.navigate_nest_child(&board_kind);
        assert!(tr_l.scroll.is_none());
        assert!(cross_l.is_empty());
        assert_eq!(board_session.focused_nested_path(), None);
        assert!(board_session.nested_quotes().is_empty());
        assert!(!board_session.is_comment_expanded(500));

        let tr_h = board_session.navigate_nest_parent(&board_kind);
        assert!(tr_h.scroll.is_none());
        assert_eq!(board_session.focused_nested_path(), None);
        assert!(!board_session.is_comment_expanded(500));
    }

    #[test]
    fn poster_id_counts_unique_ips_highlight_filter_jump_and_escape_clearing() {
        use crate::model::api::post::{
            capcode_badge_rgb, format_capcode_label, is_special_poster_id, poster_id_badge_rgb,
        };

        // 1. Pure color & capcode helpers
        assert_eq!(poster_id_badge_rgb("a1b2c3"), [0xa1, 0xb2, 0xc3]); // 8chan.moe 6-hex direct RGB
        assert_eq!(poster_id_badge_rgb("AbCd1234"), poster_id_badge_rgb("AbCd1234"));
        assert!(is_special_poster_id("Heaven"));
        assert!(is_special_poster_id("Mod"));
        assert!(!is_special_poster_id("AbCd1234"));
        assert_eq!(format_capcode_label("mod"), "## Mod");
        assert_eq!(format_capcode_label("admin_highlight"), "## Admin");
        assert_ne!(capcode_badge_rgb("mod"), capcode_badge_rgb("admin"));

        // 2. Thread with OP unique_ips + multiple posts per PosterId
        let kind = TabKind::View(ChanRoute::Thread {
            site: "4chan".to_string(),
            board_code: "pol".to_string(),
            thread_no: 100,
            title: String::new(),
        });
        let mut session = TabSession::default();
        session.set_thread_data(Some(Thread::new(vec![
            Post {
                no: 100,
                resto: 0,
                time: 1000,
                id: Some("AbCd1234".to_string()),
                unique_ips: Some(42),
                com: Some("OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                time: 1001,
                id: Some("XyZ98765".to_string()),
                capcode: Some("mod".to_string()),
                com: Some("Reply 1".to_string()),
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                time: 1002,
                id: Some("AbCd1234".to_string()),
                com: Some("OP follow-up".to_string()),
                ..Default::default()
            },
        ])));

        assert_eq!(session.poster_id_count("AbCd1234"), 2);
        assert_eq!(session.poster_id_count("XyZ98765"), 1);
        assert_eq!(session.stream_index().unique_poster_ids, 2);
        assert_eq!(
            session.thread_unique_posters_pill().as_deref(),
            Some("42 IPs")
        );

        // Fallback to "{N} IDs" when unique_ips is None (e.g. FoolFuuka archive)
        let mut archive_session = session.clone();
        if let Some(t) = archive_session.thread_data_mut() {
            t.posts[0].unique_ips = None;
        }
        assert_eq!(
            archive_session.thread_unique_posters_pill().as_deref(),
            Some("2 IDs")
        );

        // 3. Highlight in place populates highlighted_post_keys without hiding other posts
        //    and MUST NOT invalidate_all_layouts() (zero virtual-list reset / zero scroll shift).
        let layout_epoch_before = session.dirty_all_epoch();
        session.toggle_poster_id_highlight("AbCd1234");
        assert_eq!(
            session.dirty_all_epoch(),
            layout_epoch_before,
            "highlight-only PosterId toggle must not wipe cached card layouts"
        );
        assert_eq!(session.active_poster_id(), Some("AbCd1234"));
        assert!(!session.poster_id_filter_only());
        assert!(session.has_active_overlay());
        let vis = session.stream_visibility("pol", &[]);
        assert_eq!(vis.visible_indices, vec![0, 1, 2]);
        assert!(vis.highlighted_post_keys.contains(&100));
        assert!(!vis.highlighted_post_keys.contains(&101));
        assert!(vis.highlighted_post_keys.contains(&102));

        // 4. Next / prev jump wraps across matching posts only
        session.stream.focused_idx = 0;
        let _ = session.jump_to_poster_id(&kind, &[], true);
        assert_eq!(session.focused_idx(), 2);
        let _ = session.jump_to_poster_id(&kind, &[], true);
        assert_eq!(session.focused_idx(), 0);
        let _ = session.jump_to_poster_id(&kind, &[], false);
        assert_eq!(session.focused_idx(), 2);

        // 5. Filter-only narrows visible_indices strictly to matching PosterId
        session.toggle_poster_id_filter_only(None);
        assert!(session.poster_id_filter_only());
        let vis_only = session.stream_visibility("pol", &[]);
        assert_eq!(vis_only.visible_indices, vec![0, 2]);

        // 6. Escape (clear_active_overlays) clears highlight & filter
        session.clear_active_overlays(&kind, &[], false);
        assert_eq!(session.active_poster_id(), None);
        assert!(!session.poster_id_filter_only());
        assert_eq!(
            session.stream_visibility("pol", &[]).visible_indices,
            vec![0, 1, 2]
        );
    }

    #[test]
    fn test_catalog_vim_grid_navigation_hjkl_and_ragged_last_row() {
        use crate::model::api::catalog::CatalogThread;
        let kind = TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        });
        let mut session = TabSession::default();
        // Width 640px -> avail_w = 608px -> 3 columns of 186px + 12px gap (3*186 + 2*12 = 582 <= 608 < 780)
        session.stream.viewport_width = 640.0;
        assert_eq!(session.catalog_grid_columns(), 3);

        // 7 threads -> rows: [0, 1, 2], [3, 4, 5], [6]
        let threads: Vec<CatalogThread> = (1..=7)
            .map(|i| CatalogThread {
                no: i * 100,
                sub: Some(format!("Thread {i}")),
                ..Default::default()
            })
            .collect();
        session.set_catalog_data(Some(threads));
        session.stream.focused_idx = 0;

        // `l` moves right within row 0 and emits thread stream_item_key (200, 300), NOT 0-based index
        let tr_r1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
        assert_eq!(session.focused_idx(), 1);
        assert!(matches!(
            tr_r1.scroll,
            Some(scry_runtime::ScrollOp::AlignItem {
                item_key: 200,
                mode: scry_runtime::ScrollAlignMode::FocusStep { is_down: true },
                ..
            })
        ));
        let tr_r2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
        assert_eq!(session.focused_idx(), 2);
        assert!(matches!(
            tr_r2.scroll,
            Some(scry_runtime::ScrollOp::AlignItem { item_key: 300, .. })
        ));
        let tr_r3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Right);
        assert_eq!(session.focused_idx(), 2);
        assert!(tr_r3.scroll.is_none());

        // `j` moves down one row (2 -> 5, item_key=600), then onto ragged last row (5 -> 6, item_key=700), then SnapEnd
        let tr_d1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
        assert_eq!(session.focused_idx(), 5);
        assert!(matches!(
            tr_d1.scroll,
            Some(scry_runtime::ScrollOp::AlignItem {
                item_key: 600,
                mode: scry_runtime::ScrollAlignMode::FocusStep { is_down: true },
                ..
            })
        ));
        let tr_d2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
        assert_eq!(session.focused_idx(), 6);
        assert!(matches!(
            tr_d2.scroll,
            Some(scry_runtime::ScrollOp::AlignItem {
                item_key: 700,
                mode: scry_runtime::ScrollAlignMode::FocusStep { is_down: true },
                ..
            })
        ));
        let tr_d3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Down);
        assert_eq!(session.focused_idx(), 6);
        assert!(matches!(
            tr_d3.scroll,
            Some(scry_runtime::ScrollOp::SnapBottom)
        ));

        // `k` moves up one row (6 -> 3, item_key=400 -> 0, item_key=100) and SnapStart at row 0
        let tr_u1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Up);
        assert_eq!(session.focused_idx(), 3);
        assert!(matches!(
            tr_u1.scroll,
            Some(scry_runtime::ScrollOp::AlignItem {
                item_key: 400,
                mode: scry_runtime::ScrollAlignMode::FocusStep { is_down: false },
                ..
            })
        ));
        let tr_u2 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Up);
        assert_eq!(session.focused_idx(), 0);
        assert!(matches!(
            tr_u2.scroll,
            Some(scry_runtime::ScrollOp::AlignItem {
                item_key: 100,
                mode: scry_runtime::ScrollAlignMode::FocusStep { is_down: false },
                ..
            })
        ));
        let tr_u3 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Up);
        assert_eq!(session.focused_idx(), 0);
        assert!(matches!(
            tr_u3.scroll,
            Some(scry_runtime::ScrollOp::SnapTop)
        ));

        // `h` at col 0 stays at col 0; from col 1 (idx 4, key 500) moves left to col 0 (idx 3, key 400)
        let tr_l0 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Left);
        assert_eq!(session.focused_idx(), 0);
        assert!(tr_l0.scroll.is_none());
        session.stream.focused_idx = 4;
        let tr_l1 = session.navigate_catalog_grid(&kind, &[], CatalogGridDirection::Left);
        assert_eq!(session.focused_idx(), 3);
        assert!(matches!(
            tr_l1.scroll,
            Some(scry_runtime::ScrollOp::AlignItem {
                item_key: 400,
                mode: scry_runtime::ScrollAlignMode::FocusStep { is_down: false },
                ..
            })
        ));
    }
}
