//! Toolkit-free domain and controller messages for [`crate::core::ChanCore`].

use std::path::PathBuf;

use scry_core::MediaKey;
use scry_plugin_sdk::{ClipboardPayload, GifAnimation};

use crate::core::screenshot::{ChanScreenshotJob, RenderedScreenshot};
use crate::model::api::catalog::CatalogResponse;
use crate::model::api::index::IndexPage;
use crate::model::api::post::QuoteTarget;
use crate::model::api::{
    BypassRenewOutcome, CaptchaChallenge, ChanTaskError, ImageTextCaptcha, PostSubmissionOutcome,
    PostWriteError, SiteId, Thread,
};
use crate::model::command::ChanCommand;
use crate::model::repository::ChanRepository;
pub use crate::model::repository::{
    CrossQuoteFetchOutcome, FullMediaArchiveOutcome, IngestionPhase, PreparedBoardData,
    PreparedCatalogData, PreparedMergedData, PreparedThreadData, PreparedThreadError,
};
use crate::model::session::{CatalogSort, MergedPostItem, PostDestination, ThreadViewMode};
use crate::model::settings::SettingsMessage;
use crate::model::tab::{ChildThreadInfo, TabId, TabKind};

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

/// Toolkit-free scroll viewport snapshot reported by a scrollable stream view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamViewport {
    pub scroll_y: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub grid_inner_width: Option<f32>,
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
    ToggleExpandAttachment {
        post_no: u64,
        attachment_idx: usize,
    },
    SelectAttachment {
        post_no: u64,
        attachment_idx: usize,
    },
    ToggleExpandComment(u64),
    ToggleFilterStub(u64),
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
    Scrolled {
        tab_id: TabId,
        scroll_y: f32,
        cols: usize,
        viewport_width: f32,
        viewport_height: f32,
    },
    Refresh,
    BackToBoard,
    ToggleQuickReply,
}

#[derive(Debug, Clone)]
pub enum PostStreamMessage {
    ViewModeChanged(ThreadViewMode),
    FilterChanged(String),
    Refresh,
    ToggleAutoUpdate,
    BackToBoard,
    ToggleExpandMedia(Vec<u64>),
    ToggleExpandAttachment {
        path: Vec<u64>,
        attachment_idx: usize,
    },
    ToggleZoomMedia(Vec<u64>),
    ToggleZoomAttachment {
        path: Vec<u64>,
        attachment_idx: usize,
    },
    SelectAttachment {
        path: Vec<u64>,
        attachment_idx: usize,
    },
    FocusGalleryAttachment {
        post_idx: usize,
        post_key: u64,
        attachment_idx: usize,
    },
    PlayVideo(String),
    StopVideo,
    CloseOverlay,
    BacklinkClicked(u64),
    PostFocused(usize),
    NestedPostFocused(Vec<u64>),
    Scrolled(StreamViewport),
    JumpToNewPosts,
    JumpToNextYouReply,
    TogglePosterIdHighlight(String),
    TogglePosterIdFilterOnly,
    ClearPosterId,
    NavigatePosterId(bool),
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
    QuoteHoverChanged {
        tab_id: TabId,
        key: Option<String>,
    },
    QuoteHoverDebounceFired {
        tab_id: TabId,
        generation: u64,
        board: String,
        known_thread_no: Option<u64>,
        post_no: u64,
    },
    OpenMediaExternal(u64),
    OpenAttachmentExternal {
        post_no: u64,
        attachment_idx: usize,
    },
    /// Plays an image or video attachment paired with its `[sound=...]` Soundpost companion audio
    /// via `ExternalMediaPlayer` (`mpv --audio-file`).
    PlayAttachmentSoundpost {
        post_no: u64,
        attachment_idx: usize,
    },
    SaveAttachmentMedia {
        path: Vec<u64>,
        attachment_idx: usize,
        save_as: bool,
    },
    SelectPostAndSwitchView {
        post_no: u64,
        mode: ThreadViewMode,
    },
    OpenThread {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
    OpenThreadOnSite {
        site: Option<String>,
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
    ToggleFilterStub(u64),
    ClearSelectedPosts,
    ScreenshotSelectedPosts,
    ScreenshotThread,
    ToggleArchiveThread,
    ArchiveThreadFullMedia,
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
    AuthRecovery {
        cross_child_key: Option<u64>,
        domain: String,
        browser_url: String,
        action: scry_core::AuthRecoveryAction,
    },
    LoadLinkEmbed {
        key: scry_core::LinkEmbedKey,
        post_no: u64,
    },
    LinkEmbedResolved {
        tab_id: TabId,
        key: scry_core::LinkEmbedKey,
        is_private: bool,
        post_no: u64,
        result: Result<scry_core::LinkEmbedData, String>,
    },
    OpenLinkEmbedPrimary {
        key: scry_core::LinkEmbedKey,
        raw_url: String,
    },
    OpenLinkEmbedBrowser {
        url: String,
    },
    QuickReply(QuickReplyMessage),
}

/// Stable widget scope identifier for `ChanPlugin`'s `AuthRecoveryBanner` instances.
pub fn chan_auth_recovery_scope(tab_id: TabId, cross_child_key: Option<u64>) -> String {
    match cross_child_key {
        Some(ck) => format!("chan_tab_{tab_id}_cross_{ck}"),
        None => format!("chan_tab_{tab_id}"),
    }
}

#[derive(Debug, Clone)]
pub enum QuickReplyMessage {
    Open,
    ToggleOpen,
    Close,
    ToggleKeepOpen,
    DestinationChanged(PostDestination),
    DestinationOptionSelected {
        site: SiteId,
        destination: PostDestination,
    },
    TogglePreviewMode,
    SetPreviewMode(bool),
    ToggleShowSubject,
    NameChanged(String),
    OptionsChanged(String),
    ToggleSage,
    BoardFlagChanged(String),
    ToggleSendExtraFlag,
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
    AddAttachmentPath(String),
    BrowseFile,
    FilePicked(Option<PathBuf>),
    PasteClipboardImage,
    PasteClipboardFilesFallback,
    PasteOrAttachClipboard,
    PasteComposerClipboard,
    ClipboardFilesCheckedForPaste {
        files: Vec<PathBuf>,
        insert_text_on_miss: bool,
        image_already_checked: bool,
    },
    ClipboardTextCheckedForPaste(Option<String>),
    ClipboardTextCheckedForComposerPaste(Option<String>),
    ClipboardTextCheckedForFileFallback(Option<String>),
    ClipboardPngPicked(Vec<u8>),
    RemoveAttachment(usize),
    MoveAttachment {
        from: usize,
        to: usize,
    },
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
    ImageCaptchaLoaded {
        tab_id: TabId,
        result: Result<ImageTextCaptcha, PostWriteError>,
    },
    SolveImageCaptcha,
    ImageCaptchaSolved {
        tab_id: TabId,
        result: Result<Vec<String>, PostWriteError>,
    },
    RenewBypass,
    BypassRenewed {
        tab_id: TabId,
        result: Result<BypassRenewOutcome, PostWriteError>,
    },
    BypassOpenInBrowser {
        url: String,
    },
    BypassImportFromBrowser {
        domain: String,
    },
    BypassPasteFromClipboard {
        domain: String,
    },
    BypassClipboardRead {
        tab_id: TabId,
        domain: String,
        text: Option<String>,
    },
    BypassBrowserCookiesImported {
        tab_id: TabId,
        domain: String,
        report: scry_plugin_sdk::BrowserCookieImportReport,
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
    SitePostSubmitted {
        tab_id: TabId,
        site_id: SiteId,
        is_new_thread: bool,
        password: String,
        subject: String,
        comment: String,
        result: Result<PostSubmissionOutcome, PostWriteError>,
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
    DismissStatusInfo,
    DismissStatusError,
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
    ExecuteScreenshotCapture(Box<ChanScreenshotJob>),
    ScreenshotCompleted {
        tab_id: TabId,
        filename: String,
        copy_to_clipboard: bool,
        result: Result<RenderedScreenshot, String>,
    },
    SequenceScreenshotCompleted(ScreenshotCompletion),
    ExpireScreenshotStatus(TabId),
    CommandTriggered(ChanCommand),
    Board(BoardMessage),
    Catalog(CatalogMessage),
    PostStream(PostStreamMessage),
    QuickReply(QuickReplyMessage),
    QuickReplyForTab(TabId, QuickReplyMessage),
    PreparedBoardLoaded {
        tab_id: TabId,
        board_code: String,
        page: u32,
        phase: IngestionPhase,
        result: Result<PreparedBoardData, String>,
    },
    PreparedThreadLoaded {
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        is_auto_update: bool,
        phase: IngestionPhase,
        result: Result<PreparedThreadData, PreparedThreadError>,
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
        site_id: SiteId,
        child_key: u64,
        board_code: String,
        post_key: u64,
        outcome: CrossQuoteFetchOutcome,
    },
    CrossThreadRightClickResolved {
        source_tab_id: TabId,
        site_id: SiteId,
        board_code: String,
        post_key: u64,
        resolved_thread_no: Option<u64>,
    },
    PreparedMergedLoaded {
        tab_id: TabId,
        expected_child_ids: Vec<TabId>,
        phase: IngestionPhase,
        result: Result<PreparedMergedData, String>,
    },
    PreparedCatalogLoaded {
        tab_id: TabId,
        board_code: String,
        phase: IngestionPhase,
        result: Result<PreparedCatalogData, String>,
    },
    PreparedYouPostsLoaded {
        tab_id: TabId,
        expected_kind: TabKind,
        expected_container_child_ids: Vec<TabId>,
        per_site_board_you_posts: std::collections::HashMap<
            (SiteId, String),
            std::collections::HashMap<u64, String>,
        >,
    },
    ToggleArchiveThread(TabId),
    ArchiveThreadFullMedia(TabId),
    ThreadArchiveToggled {
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        is_archived: bool,
        is_fully_archived: bool,
        trigger_full_media: bool,
        result: Result<(), String>,
    },
    ThreadFullMediaArchived {
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        result: Result<FullMediaArchiveOutcome, String>,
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
    SoundpostPlaybackResult {
        tab_id: TabId,
        post_no: u64,
        media_key: Option<MediaKey>,
        result: Result<(), String>,
    },
    ExtraFlagsLoaded {
        site_id: String,
        board_code: String,
        entries: Vec<(u64, Vec<String>)>,
        queried_post_nos: Vec<u64>,
        ok: bool,
    },
    ExtraFlagPngDownloaded {
        key: MediaKey,
        ok: bool,
        not_found: bool,
    },
    ExtraFlagListLoaded {
        depth: usize,
        options: Vec<String>,
    },
    ExtraFlagSubmitResult {
        tab_id: TabId,
        result: Result<(), String>,
    },
    FourChanBoardFlagsLoaded(std::collections::HashMap<String, Vec<(String, String)>>),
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
        report: scry_plugin_sdk::BrowserCookieImportReport,
    },
    SettingsDomainClipboardRead {
        domain: String,
        text: Option<String>,
    },
    SettingsBrowserCookiesImported {
        domain: String,
        report: scry_plugin_sdk::BrowserCookieImportReport,
    },
    UserPostToggleReconciled {
        site_id: SiteId,
        board_code: String,
        post_no: u64,
        is_now_you: bool,
        password: String,
    },
}

impl Message {
    pub fn prepared_thread(
        repo: &ChanRepository,
        is_private: bool,
        tab_id: TabId,
        board_code: impl Into<String>,
        thread_no: u64,
        is_auto_update: bool,
        result: Result<Thread, ChanTaskError>,
    ) -> Self {
        let board_code = ChanRepository::clean_board(&board_code.into());
        let prepared = repo
            .scoped(is_private)
            .prepare_thread_result_blocking(&board_code, thread_no, result);
        Self::PreparedThreadLoaded {
            tab_id,
            board_code,
            thread_no,
            is_auto_update,
            phase: if is_auto_update {
                IngestionPhase::RemoteSynced
            } else {
                IngestionPhase::DirectSeed
            },
            result: prepared,
        }
    }

    pub fn prepared_board(
        repo: &ChanRepository,
        is_private: bool,
        tab_id: TabId,
        board_code: impl Into<String>,
        page: u32,
        result: Result<IndexPage, String>,
    ) -> Self {
        let board_code = ChanRepository::clean_board(&board_code.into());
        let scoped = repo.scoped(is_private);
        let prepared = result.map(|index| scoped.prepare_board_data_blocking(&board_code, index));
        Self::PreparedBoardLoaded {
            tab_id,
            board_code,
            page,
            phase: IngestionPhase::RemoteSynced,
            result: prepared,
        }
    }

    pub fn prepared_catalog(
        repo: &ChanRepository,
        is_private: bool,
        tab_id: TabId,
        board_code: impl Into<String>,
        result: Result<CatalogResponse, String>,
    ) -> Self {
        let board_code = ChanRepository::clean_board(&board_code.into());
        let scoped = repo.scoped(is_private);
        let prepared = result.map(|cat| scoped.prepare_catalog_data_blocking(&board_code, cat));
        Self::PreparedCatalogLoaded {
            tab_id,
            board_code,
            phase: IngestionPhase::RemoteSynced,
            result: prepared,
        }
    }

    pub fn prepared_merged(
        repo: &ChanRepository,
        is_private: bool,
        tab_id: TabId,
        children: &[ChildThreadInfo],
        result: Result<Vec<MergedPostItem>, String>,
    ) -> Self {
        let expected_child_ids = children.iter().map(|c| c.tab_id).collect();
        let scoped = repo.scoped(is_private);
        let prepared = result.map(|posts| scoped.prepare_merged_posts_blocking(posts, children));
        Self::PreparedMergedLoaded {
            tab_id,
            expected_child_ids,
            phase: IngestionPhase::RemoteSynced,
            result: prepared,
        }
    }
}
