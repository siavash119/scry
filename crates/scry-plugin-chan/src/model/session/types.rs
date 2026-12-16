use super::*;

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
pub(super) type CrossQuoteItem = (u64, String, Option<u64>, u64);

/// Resolved direct nesting targets: `(sorted_local_keys, cross_thread_items)`.
pub(super) type ResolvedNestingTargets = (Vec<u64>, Vec<CrossQuoteItem>);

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
/// [`scry_plugin_sdk::ScrollOp`], updated [`scry_core::TabBadge`], and auto-resolved tab title.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionTransition {
    pub scroll: Option<scry_plugin_sdk::ScrollOp>,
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
    pub(super) active_site: crate::model::api::SiteId,
    pub(super) by_site_board:
        HashMap<(crate::model::api::SiteId, String), std::sync::Arc<HashMap<u64, String>>>,
    pub(super) db_synced: std::collections::HashSet<(crate::model::api::SiteId, String, u64)>,
    pub(super) explicitly_marked:
        HashMap<(crate::model::api::SiteId, Option<String>, u64), String>,
    pub(super) explicitly_unmarked:
        std::collections::HashSet<(crate::model::api::SiteId, Option<String>, u64)>,
    pub(super) flat_you_posts: HashMap<u64, String>,
    pub(super) empty_map: std::sync::Arc<HashMap<u64, String>>,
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

