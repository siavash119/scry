//! Toolkit-free domain and controller messages for [`crate::core::ChanCore`].

use std::path::PathBuf;

use bough_core::MediaKey;
use bough_runtime::{ClipboardPayload, GifAnimation};

use crate::core::screenshot::{ChanScreenshotJob, RenderedScreenshot};
use crate::model::api::catalog::{CatalogResponse, CatalogThread};
use crate::model::api::index::IndexPage;
use crate::model::api::post::QuoteTarget;
use crate::model::api::{CaptchaChallenge, ChanTaskError, PostSubmissionOutcome, Thread};
use crate::model::command::AppCommand;
use crate::model::db::{ArchivedThreadRecord, ScanReport};
use crate::model::session::{CatalogSort, MergedPostItem, PostDestination, ThreadViewMode};
use crate::model::settings::SettingsMessage;
use crate::model::tab::{TabId, TabKind};

#[derive(Debug, Clone)]
pub struct PreparedThreadData {
    pub thread: Thread,
    pub board_you_posts: Option<std::collections::HashMap<u64, String>>,
}

#[derive(Debug, Clone)]
pub struct PreparedThreadError {
    pub error: ChanTaskError,
    pub fallback_cached: Option<Box<PreparedThreadData>>,
}

#[derive(Debug, Clone)]
pub struct PreparedBoardData {
    pub page: IndexPage,
    pub board_you_posts: Option<std::collections::HashMap<u64, String>>,
}

#[derive(Debug, Clone)]
pub struct PreparedCatalogData {
    pub threads: Vec<CatalogThread>,
    pub board_you_posts: Option<std::collections::HashMap<u64, String>>,
}

#[derive(Debug, Clone)]
pub struct PreparedMergedData {
    pub posts: Vec<MergedPostItem>,
    pub public_threads: Vec<(String, u64, std::sync::Arc<Thread>)>,
    pub per_board_you_posts:
        Option<std::collections::HashMap<String, std::collections::HashMap<u64, String>>>,
}

#[derive(Debug, Clone)]
pub struct ScreenshotCompletion {
    pub tab_id: TabId,
    pub seq: Option<u64>,
    pub is_private: bool,
    pub private_epoch_snapshot: u64,
    pub cancelled_by_epoch: bool,
    pub filename: String,
    pub copy_to_clipboard: bool,
    pub result: Result<RenderedScreenshot, String>,
}

#[derive(Debug, Clone)]
pub enum CrossQuoteFetchOutcome {
    Resolved {
        thread_no: u64,
        thread: Thread,
        board_you_posts: std::collections::HashMap<u64, String>,
    },
    CloudflareChallenge {
        thread_no: Option<u64>,
        domain: String,
        url: String,
    },
    NotFound,
}
/// Toolkit-free scroll viewport snapshot reported by a scrollable stream view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamViewport {
    pub scroll_y: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub content_height: f32,
    pub suppress_focus_clamp: bool,
    pub clamped_focused_idx: Option<usize>,
}

#[derive(Debug, Clone)]
pub enum BoardMessage {
    OpenThread {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    OpenThreadBackground {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    OpenCatalog(String),
    OpenArchive(String),
    FilterChanged(String),
    NextPage,
    PrevPage,
    Refresh,
    ThreadFocused(usize),
    ReplyFocused {
        thread_idx: usize,
        path: Vec<u64>,
    },
    ToggleExpandMedia(u64),
    ToggleExpandComment(u64),
    Scrolled(StreamViewport),
    ToggleQuickReply,
    QuotePost {
        thread_no: u64,
        post_no: u64,
    },
    TogglePostYou(u64),
    OpenDeletePost {
        thread_no: u64,
        post_no: u64,
    },
    QuickReply(QuickReplyMessage),
}

#[derive(Debug, Clone)]
pub enum CatalogMessage {
    OpenThread {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    OpenThreadBackground {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    SortChanged(CatalogSort),
    FilterChanged(String),
    ThreadFocused(usize),
    Refresh,
    BackToBoard,
    ToggleQuickReply,
}

#[derive(Debug, Clone)]
pub enum ArchiveMessage {
    OpenThread {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    OpenThreadBackground {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    DeleteThread {
        board_code: String,
        thread_no: u64,
    },
    FilterChanged(String),
    BoardSelected(String),
    ToggleBoardPicker,
    CloseBoardPicker,
    ToggleFullMediaOnly,
    RescanArchive,
    RebuildDatabase,
    ThreadFocused(usize),
    ToggleExpandMedia(u64),
    ToggleZoomMedia(u64),
    ToggleExpandComment(u64),
    Scrolled(StreamViewport),
}

#[derive(Debug, Clone)]
pub enum PostStreamMessage {
    ViewModeChanged(ThreadViewMode),
    FilterChanged(String),
    Refresh,
    ToggleAutoUpdate,
    BackToBoard,
    ToggleExpandMedia(Vec<u64>),
    ToggleZoomMedia(Vec<u64>),
    PlayVideo(String),
    StopVideo,
    CloseOverlay,
    BacklinkClicked(u64),
    PostFocused(usize),
    NestedPostFocused(Vec<u64>),
    Scrolled(StreamViewport),
    JumpToNewPosts,
    JumpToNextYouReply,
    RequestLoadGif(MediaKey),
    QuoteLeftClicked {
        path: Vec<u64>,
        target: QuoteTarget,
    },
    QuoteRightClicked {
        target: QuoteTarget,
    },
    QuoteRightClickedAt {
        path: Vec<u64>,
        target: QuoteTarget,
    },
    OpenMediaExternal(u64),
    SelectPostAndSwitchView {
        post_no: u64,
        mode: ThreadViewMode,
    },
    OpenThread {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
    ToggleQuickReply,
    QuotePost(u64),
    QuotePostInThread {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
    TogglePostYou(u64),
    OpenDeletePost(u64),
    ToggleSelectPost(u64),
    ClearSelectedPosts,
    ScreenshotSelectedPosts,
    ScreenshotThread,
    CfOpenInBrowser {
        url: String,
    },
    CfImportFromBrowser {
        cross_child_key: Option<u64>,
    },
    CfPasteFromClipboard {
        cross_child_key: Option<u64>,
    },
    CfRetry {
        cross_child_key: Option<u64>,
    },
    QuickReply(QuickReplyMessage),
}

#[derive(Debug, Clone)]
pub enum QuickReplyMessage {
    Open,
    ToggleOpen,
    Close,
    ToggleKeepOpen,
    DestinationChanged(PostDestination),
    TogglePreviewMode,
    SetPreviewMode(bool),
    ToggleShowSubject,
    NameChanged(String),
    OptionsChanged(String),
    ToggleSage,
    SubjectChanged(String),
    CommentChanged(String),
    CommentCursorChanged {
        start_byte: usize,
        end_byte: usize,
    },
    AppendCommentNewline,
    QuotePost(u64),
    QuotePostWithContext {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
    FilePathChanged(String),
    BrowseFile,
    FilePicked(Option<PathBuf>),
    PasteClipboardImage,
    PasteOrAttachClipboard,
    ClipboardTextCheckedForPaste(Option<String>),
    ClipboardPngPicked(Vec<u8>),
    ClearAttachment,
    ToggleSpoiler(bool),
    ToggleRandomizeFilename(bool),
    LoadCaptcha,
    SetCaptchaFocus(bool),
    ToggleCaptchaFocus,
    CaptchaPrevTask,
    CaptchaNextTask,
    CaptchaMoveFocus {
        dx: i32,
        dy: i32,
    },
    CaptchaActivateFocused,
    CaptchaLoaded {
        tab_id: TabId,
        result: Result<CaptchaChallenge, String>,
    },
    CaptchaSliderChanged(f32),
    CaptchaResponseChanged(String),
    CaptchaTaskItemClicked {
        task_idx: usize,
        item_idx: usize,
    },
    Submit,
    PostSubmitted {
        tab_id: TabId,
        is_new_thread: bool,
        password: String,
        subject: String,
        comment: String,
        result: Result<PostSubmissionOutcome, String>,
    },
    OpenDeleteConfirm {
        post_no: u64,
        board_code: String,
        has_file: bool,
    },
    DeletePasswordChanged(String),
    ConfirmDelete {
        image_only: bool,
    },
    CancelDelete,
    DeleteCompleted {
        tab_id: TabId,
        board_code: String,
        post_no: u64,
        image_only: bool,
        result: Result<(), String>,
    },
    ToggleYouPost {
        post_no: u64,
        board_code: String,
        thread_no: u64,
    },
    OpenEmailVerificationSignIn,
    OpenBlockedFaq,
    PasteEmailVerificationFromClipboard,
    ImportEmailVerificationText(String),
    OpenAuthSettings,
}

#[derive(Debug, Clone)]
pub enum Message {
    RefreshCurrentTab,
    AutoUpdateTick,
    MediaDownloadTick,
    Noop,
    Settings(SettingsMessage),
    GifLoaded {
        key: MediaKey,
        animation: Result<GifAnimation, String>,
    },
    ThreadAutoUpdated {
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        result: Result<Thread, ChanTaskError>,
    },
    ExecuteScreenshotCapture(Box<ChanScreenshotJob>),
    ScreenshotCompleted {
        tab_id: TabId,
        filename: String,
        copy_to_clipboard: bool,
        result: Result<RenderedScreenshot, String>,
    },
    SequenceScreenshotCompleted(ScreenshotCompletion),
    ExpireScreenshotStatus(TabId),
    CommandTriggered(AppCommand),
    Board(BoardMessage),
    Catalog(CatalogMessage),
    Archive(ArchiveMessage),
    PostStream(PostStreamMessage),
    QuickReply(QuickReplyMessage),
    QuickReplyForTab(TabId, QuickReplyMessage),
    BoardLoaded {
        tab_id: TabId,
        result: Result<IndexPage, String>,
    },
    PreparedBoardLoaded {
        tab_id: TabId,
        board_code: String,
        page: u32,
        result: Result<PreparedBoardData, String>,
    },
    ThreadLoaded {
        tab_id: TabId,
        result: Result<Thread, ChanTaskError>,
    },
    PreparedThreadLoaded {
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        is_auto_update: bool,
        result: Result<PreparedThreadData, PreparedThreadError>,
    },
    ArchivePostThreadResolved {
        tab_id: TabId,
        board_code: String,
        post_no: u64,
        resolved_thread_no: u64,
        result: Result<Thread, ChanTaskError>,
    },
    PreparedArchivePostThreadResolved {
        tab_id: TabId,
        board_code: String,
        post_no: u64,
        resolved_thread_no: u64,
        result: Result<PreparedThreadData, PreparedThreadError>,
    },
    CrossQuoteResolved {
        tab_id: TabId,
        child_key: u64,
        board_code: String,
        post_key: u64,
        outcome: CrossQuoteFetchOutcome,
    },
    CrossThreadRightClickResolved {
        source_tab_id: TabId,
        board_code: String,
        post_key: u64,
        resolved_thread_no: Option<u64>,
    },
    MergedLoaded {
        tab_id: TabId,
        result: Result<Vec<MergedPostItem>, String>,
    },
    PreparedMergedLoaded {
        tab_id: TabId,
        expected_child_ids: Vec<TabId>,
        result: Result<PreparedMergedData, String>,
    },
    CatalogLoaded {
        tab_id: TabId,
        result: Result<CatalogResponse, String>,
    },
    PreparedCatalogLoaded {
        tab_id: TabId,
        board_code: String,
        result: Result<PreparedCatalogData, String>,
    },
    PreparedYouPostsLoaded {
        tab_id: TabId,
        expected_kind: TabKind,
        expected_container_child_ids: Vec<TabId>,
        per_board_you_posts:
            std::collections::HashMap<String, std::collections::HashMap<u64, String>>,
    },
    ArchiveThreadsLoaded {
        tab_id: TabId,
        result: Result<(Vec<ArchivedThreadRecord>, Vec<String>), String>,
    },
    ArchiveRescanComplete {
        tab_id: TabId,
        result: Result<(ScanReport, Vec<ArchivedThreadRecord>, Vec<String>), String>,
    },
    OpenArchive {
        board_code: Option<String>,
    },
    CatalogSortChanged(CatalogSort),
    OpenCatalog {
        board_code: String,
    },
    OriginalMediaDownloaded {
        tab_id: TabId,
        post_no: u64,
        result: Result<MediaKey, String>,
    },
    CopyMediaReady {
        tab_id: TabId,
        post_no: u64,
        result: Result<MediaKey, String>,
        clipboard_payload: Option<ClipboardPayload>,
    },
    CfClipboardRead {
        tab_id: TabId,
        cross_child_key: Option<u64>,
        domain: String,
        text: Option<String>,
    },
    CfBrowserCookiesImported {
        tab_id: TabId,
        cross_child_key: Option<u64>,
        report: bough_runtime::BrowserCookieImportReport,
    },
    SettingsDomainClipboardRead {
        domain: String,
        text: Option<String>,
    },
    SettingsBrowserCookiesImported {
        domain: String,
        report: bough_runtime::BrowserCookieImportReport,
    },
}
