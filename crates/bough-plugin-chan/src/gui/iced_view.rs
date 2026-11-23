//! Iced `PluginView<ChanCore>` implementation (`ChanIcedView`), `ChanViewMessage`, UI component event
//! mappers, two-phase `scroll_ops` bounds resolution, `ChanViewCaches` hydration, `GifAnimation`
//! visual ticks, and headless `tiny-skia` `PostScreenshot` rasterization.

use std::any::Any;
use std::collections::HashSet;

use bough_core::{PluginTabStore, TabId};
use bough_iced::scroll_ops::{
    ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement,
    compute_expanded_media_scroll_delta, compute_placement_scroll_delta, find_bounds,
    find_expanded_media_bounds,
};
use bough_iced::{
    AppPalette, CorePluginOutcome, CoreUpdateContext, DockablePanelContent, IntoRegisteredPlugin,
    MediaCache, PluginCore, PluginEvent, PluginInputRole, PluginSnapshot, PluginStateRef,
    PluginView, PluginViewContext, PluginViewUpdateResult, RegisteredPluginBundle, ViewEvent,
};
use bough_runtime::{
    CrossUrlMode, CrossUrlRequest, PluginTopology, RenderedScreenshot as RuntimeRenderedScreenshot,
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind,
};
use iced::widget::Id;
use iced::widget::operation::scrollable::{
    AbsoluteOffset, RelativeOffset, scroll_by, scroll_to, snap_to,
};
use iced::{Element, Subscription, Task};

use crate::core::screenshot::ChanScreenshotJob;
use crate::core::{
    ArchiveMessage as CoreArchiveMessage, BoardMessage as CoreBoardMessage, CHAN_PLUGIN_ID,
    CatalogMessage, ChanCore, ChanOutcome, ChanTopology, Message,
    PostStreamMessage as CorePostStreamMessage, QUICK_REPLY_PANEL_KEY,
    QuickReplyMessage as CoreQuickReplyMessage, StreamViewport, TabSession, ViewSyncHint,
};
use crate::gui::app::state::{ChanViewCaches, CommentInteractionOutcome};
use crate::gui::components::PostStreamMessage as UiPostStreamMessage;
use crate::gui::components::archive_view::{
    ARCHIVE_SCROLLABLE_ID, ArchiveMessage as UiArchiveMessage, archive_thread_card_id,
};
use crate::gui::components::board_view::{
    BOARD_SCROLLABLE_ID, BoardMessage as UiBoardMessage, board_op_card_id, thread_card_id,
};
use crate::gui::components::catalog_view::{CATALOG_SCROLLABLE_ID, catalog_thread_card_id};
use crate::gui::components::container_merged_view::{
    CONTAINER_SCROLLABLE_ID, container_gallery_post_card_id, container_post_body_card_id,
    container_post_card_id,
};
use crate::gui::components::content::ContentArea;
use crate::gui::components::quick_reply::{
    CachedCaptchaHandles, DELETE_CONFIRM_PASSWORD_INPUT_ID, QUICK_REPLY_CAPTCHA_INPUT_ID,
    QUICK_REPLY_CAPTCHA_SOLVER_FOCUS_ID, QUICK_REPLY_COMMENT_INPUT_ID,
    QuickReplyMessage as UiQuickReplyMessage, QuickReplyPanel,
};
use crate::gui::components::thread_view::{
    THREAD_SCROLLABLE_ID, ThreadViewMode, gallery_post_card_id, post_body_card_id,
    post_body_path_card_id, post_card_id, post_path_card_id,
};
use crate::gui::screenshot::ScreenshotRenderJob;
use crate::model::api::post::QuoteTarget;
use crate::model::session::{PendingFrameRequest, is_archive_record_visible_with_options};
use crate::model::tab::{ChanRoute, TabKind};

impl From<iced::widget::scrollable::Viewport> for StreamViewport {
    fn from(vp: iced::widget::scrollable::Viewport) -> Self {
        Self {
            scroll_y: vp.absolute_offset().y,
            viewport_y: vp.bounds.y,
            viewport_width: vp.bounds.width,
            viewport_height: vp.bounds.height,
            content_height: vp.content.height,
            suppress_focus_clamp: false,
            clamped_focused_idx: None,
        }
    }
}

impl ChanCore {
    /// Resolves the Iced [`AppPalette`] for this plugin's effective theme.
    pub fn effective_palette(&self) -> AppPalette {
        self.plugin_ctx
            .as_ref()
            .map(|c| bough_iced::CustomColorsExt::to_palette(&c.effective_theme))
            .unwrap_or(bough_iced::DARK_PALETTE)
    }
}

impl IntoRegisteredPlugin for ChanCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, ChanIcedView::new())
    }
}

/// Iced-local presentation and two-phase widget bounds messages handled by [`ChanIcedView`].
#[derive(Debug, Clone)]
pub enum ChanViewMessage {
    Noop,
    AnimationTick,
    ProcessPendingFrameLifecycle,
    ProcessPendingScroll,
    CheckMediaExpandedBounds(Vec<u64>),
    MediaExpandedBoundsResolved(Option<WidgetPlacement>),
    ExpandedMediaPlacementResolved {
        placement: Option<ExpandedMediaPlacement>,
        is_expanded: bool,
        is_selected_post: bool,
        scroller_id: Id,
    },
    PostBoundsResolved {
        placement: Option<WidgetPlacement>,
        is_nav_down: bool,
        scroller_id: Id,
    },
    ExpandBoundsResolved {
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
    },
    CollapseBoundsResolved {
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
    },
    ScrollSelectedToTopResolved {
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
    },
    ScrollSelectedToBottomResolved {
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
    },
    PostStreamScrolled(iced::widget::scrollable::Viewport),
    BoardScrolled(iced::widget::scrollable::Viewport),
    ArchiveScrolled(iced::widget::scrollable::Viewport),
    PostStreamCommentAction {
        path: Vec<u64>,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    },
    PostStreamCommentBodyEvent {
        path: Vec<u64>,
        post_no: u64,
        event: bough_iced::SelectableBodyEvent,
    },
    PostStreamCommentRightClicked {
        path: Vec<u64>,
        post_no: u64,
        point: iced::Point,
    },
    BoardCommentAction {
        path: Vec<u64>,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    },
    BoardCommentBodyEvent {
        path: Vec<u64>,
        post_no: u64,
        event: bough_iced::SelectableBodyEvent,
    },
    ArchiveCommentAction {
        path: Vec<u64>,
        thread_no: u64,
        action: iced::widget::text_editor::Action,
    },
    ArchiveCommentBodyEvent {
        path: Vec<u64>,
        thread_no: u64,
        event: bough_iced::SelectableBodyEvent,
    },
    QuickReplyCommentEditorAction {
        tab_id: Option<TabId>,
        action: iced::widget::text_editor::Action,
    },
}

pub type ChanIcedEvent = ViewEvent<Message, ChanViewMessage>;

/// Maps a [`UiQuickReplyMessage`] into a [`ChanIcedEvent`].
pub fn map_quick_reply_ui_message(
    tab_id: Option<TabId>,
    msg: UiQuickReplyMessage,
) -> ChanIcedEvent {
    let wrap = |core_qr: CoreQuickReplyMessage| match tab_id {
        Some(tid) => ViewEvent::Core(Message::QuickReplyForTab(tid, core_qr)),
        None => ViewEvent::Core(Message::QuickReply(core_qr)),
    };
    match msg {
        UiQuickReplyMessage::Open => wrap(CoreQuickReplyMessage::Open),
        UiQuickReplyMessage::ToggleOpen => wrap(CoreQuickReplyMessage::ToggleOpen),
        UiQuickReplyMessage::Close => wrap(CoreQuickReplyMessage::Close),
        UiQuickReplyMessage::ToggleKeepOpen => wrap(CoreQuickReplyMessage::ToggleKeepOpen),
        UiQuickReplyMessage::DestinationChanged(d) => {
            wrap(CoreQuickReplyMessage::DestinationChanged(d))
        }
        UiQuickReplyMessage::TogglePreviewMode => wrap(CoreQuickReplyMessage::TogglePreviewMode),
        UiQuickReplyMessage::SetPreviewMode(v) => wrap(CoreQuickReplyMessage::SetPreviewMode(v)),
        UiQuickReplyMessage::ToggleShowSubject => wrap(CoreQuickReplyMessage::ToggleShowSubject),
        UiQuickReplyMessage::PointerMoved(_) | UiQuickReplyMessage::PointerReleased => {
            ViewEvent::View(ChanViewMessage::Noop)
        }
        UiQuickReplyMessage::NameChanged(s) => wrap(CoreQuickReplyMessage::NameChanged(s)),
        UiQuickReplyMessage::OptionsChanged(s) => wrap(CoreQuickReplyMessage::OptionsChanged(s)),
        UiQuickReplyMessage::ToggleSage => wrap(CoreQuickReplyMessage::ToggleSage),
        UiQuickReplyMessage::SubjectChanged(s) => wrap(CoreQuickReplyMessage::SubjectChanged(s)),
        UiQuickReplyMessage::CommentChanged(s) => wrap(CoreQuickReplyMessage::CommentChanged(s)),
        UiQuickReplyMessage::CommentEditorAction(action) => {
            ViewEvent::View(ChanViewMessage::QuickReplyCommentEditorAction { tab_id, action })
        }
        UiQuickReplyMessage::AppendCommentNewline => {
            wrap(CoreQuickReplyMessage::AppendCommentNewline)
        }
        UiQuickReplyMessage::QuotePost(no) => wrap(CoreQuickReplyMessage::QuotePost(no)),
        UiQuickReplyMessage::QuotePostWithContext {
            board_code,
            thread_no,
            post_no,
        } => wrap(CoreQuickReplyMessage::QuotePostWithContext {
            board_code,
            thread_no,
            post_no,
        }),
        UiQuickReplyMessage::FilePathChanged(s) => wrap(CoreQuickReplyMessage::FilePathChanged(s)),
        UiQuickReplyMessage::BrowseFile => wrap(CoreQuickReplyMessage::BrowseFile),
        UiQuickReplyMessage::FilePicked(p) => wrap(CoreQuickReplyMessage::FilePicked(p)),
        UiQuickReplyMessage::PasteClipboardImage => {
            wrap(CoreQuickReplyMessage::PasteClipboardImage)
        }
        UiQuickReplyMessage::PasteOrAttachClipboard => {
            wrap(CoreQuickReplyMessage::PasteOrAttachClipboard)
        }
        UiQuickReplyMessage::ClipboardTextCheckedForPaste(opt) => {
            wrap(CoreQuickReplyMessage::ClipboardTextCheckedForPaste(opt))
        }
        UiQuickReplyMessage::ClearAttachment => wrap(CoreQuickReplyMessage::ClearAttachment),
        UiQuickReplyMessage::ToggleSpoiler(v) => wrap(CoreQuickReplyMessage::ToggleSpoiler(v)),
        UiQuickReplyMessage::ToggleRandomizeFilename(v) => {
            wrap(CoreQuickReplyMessage::ToggleRandomizeFilename(v))
        }
        UiQuickReplyMessage::LoadCaptcha => wrap(CoreQuickReplyMessage::LoadCaptcha),
        UiQuickReplyMessage::SetCaptchaFocus(v) => wrap(CoreQuickReplyMessage::SetCaptchaFocus(v)),
        UiQuickReplyMessage::ToggleCaptchaFocus => wrap(CoreQuickReplyMessage::ToggleCaptchaFocus),
        UiQuickReplyMessage::CaptchaPrevTask => wrap(CoreQuickReplyMessage::CaptchaPrevTask),
        UiQuickReplyMessage::CaptchaNextTask => wrap(CoreQuickReplyMessage::CaptchaNextTask),
        UiQuickReplyMessage::CaptchaMoveFocus { dx, dy } => {
            wrap(CoreQuickReplyMessage::CaptchaMoveFocus { dx, dy })
        }
        UiQuickReplyMessage::CaptchaActivateFocused => {
            wrap(CoreQuickReplyMessage::CaptchaActivateFocused)
        }
        UiQuickReplyMessage::CaptchaLoaded { tab_id, result } => {
            wrap(CoreQuickReplyMessage::CaptchaLoaded { tab_id, result })
        }
        UiQuickReplyMessage::CaptchaSliderChanged(v) => {
            wrap(CoreQuickReplyMessage::CaptchaSliderChanged(v))
        }
        UiQuickReplyMessage::CaptchaResponseChanged(s) => {
            wrap(CoreQuickReplyMessage::CaptchaResponseChanged(s))
        }
        UiQuickReplyMessage::CaptchaTaskItemClicked { task_idx, item_idx } => {
            wrap(CoreQuickReplyMessage::CaptchaTaskItemClicked { task_idx, item_idx })
        }
        UiQuickReplyMessage::Submit => wrap(CoreQuickReplyMessage::Submit),
        UiQuickReplyMessage::PostSubmitted {
            tab_id,
            is_new_thread,
            password,
            subject,
            comment,
            result,
        } => wrap(CoreQuickReplyMessage::PostSubmitted {
            tab_id,
            is_new_thread,
            password,
            subject,
            comment,
            result,
        }),
        UiQuickReplyMessage::OpenDeleteConfirm {
            post_no,
            board_code,
            has_file,
        } => wrap(CoreQuickReplyMessage::OpenDeleteConfirm {
            post_no,
            board_code,
            has_file,
        }),
        UiQuickReplyMessage::DeletePasswordChanged(s) => {
            wrap(CoreQuickReplyMessage::DeletePasswordChanged(s))
        }
        UiQuickReplyMessage::ConfirmDelete { image_only } => {
            wrap(CoreQuickReplyMessage::ConfirmDelete { image_only })
        }
        UiQuickReplyMessage::CancelDelete => wrap(CoreQuickReplyMessage::CancelDelete),
        UiQuickReplyMessage::DeleteCompleted {
            tab_id,
            board_code,
            post_no,
            image_only,
            result,
        } => wrap(CoreQuickReplyMessage::DeleteCompleted {
            tab_id,
            board_code,
            post_no,
            image_only,
            result,
        }),
        UiQuickReplyMessage::ToggleYouPost {
            post_no,
            board_code,
            thread_no,
        } => wrap(CoreQuickReplyMessage::ToggleYouPost {
            post_no,
            board_code,
            thread_no,
        }),
        UiQuickReplyMessage::OpenEmailVerificationSignIn => {
            wrap(CoreQuickReplyMessage::OpenEmailVerificationSignIn)
        }
        UiQuickReplyMessage::OpenBlockedFaq => wrap(CoreQuickReplyMessage::OpenBlockedFaq),
        UiQuickReplyMessage::PasteEmailVerificationFromClipboard => {
            wrap(CoreQuickReplyMessage::PasteEmailVerificationFromClipboard)
        }
        UiQuickReplyMessage::ImportEmailVerificationText(s) => {
            wrap(CoreQuickReplyMessage::ImportEmailVerificationText(s))
        }
        UiQuickReplyMessage::OpenAuthSettings => wrap(CoreQuickReplyMessage::OpenAuthSettings),
    }
}

/// Maps a [`UiBoardMessage`] into a [`ChanIcedEvent`].
pub fn map_board_ui_message(msg: UiBoardMessage) -> ChanIcedEvent {
    match msg {
        UiBoardMessage::OpenThread {
            board_code,
            thread_no,
            title,
        } => ViewEvent::Core(Message::Board(CoreBoardMessage::OpenThread {
            board_code,
            thread_no,
            title,
        })),
        UiBoardMessage::OpenThreadBackground {
            board_code,
            thread_no,
            title,
        } => ViewEvent::Core(Message::Board(CoreBoardMessage::OpenThreadBackground {
            board_code,
            thread_no,
            title,
        })),
        UiBoardMessage::OpenCatalog(b) => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::OpenCatalog(b)))
        }
        UiBoardMessage::OpenArchive(b) => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::OpenArchive(b)))
        }
        UiBoardMessage::FilterChanged(q) => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::FilterChanged(q)))
        }
        UiBoardMessage::NextPage => ViewEvent::Core(Message::Board(CoreBoardMessage::NextPage)),
        UiBoardMessage::PrevPage => ViewEvent::Core(Message::Board(CoreBoardMessage::PrevPage)),
        UiBoardMessage::Refresh => ViewEvent::Core(Message::Board(CoreBoardMessage::Refresh)),
        UiBoardMessage::ThreadFocused(idx) => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::ThreadFocused(idx)))
        }
        UiBoardMessage::ReplyFocused { thread_idx, path } => ViewEvent::Core(Message::Board(
            CoreBoardMessage::ReplyFocused { thread_idx, path },
        )),
        UiBoardMessage::ToggleExpandMedia(no) => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::ToggleExpandMedia(no)))
        }
        UiBoardMessage::ToggleExpandComment(no) => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::ToggleExpandComment(no)))
        }
        UiBoardMessage::CommentAction {
            path,
            post_no,
            action,
        } => ViewEvent::View(ChanViewMessage::BoardCommentAction {
            path,
            post_no,
            action,
        }),
        UiBoardMessage::CommentBodyEvent {
            path,
            post_no,
            event,
        } => ViewEvent::View(ChanViewMessage::BoardCommentBodyEvent {
            path,
            post_no,
            event,
        }),
        UiBoardMessage::Scrolled(vp) => ViewEvent::View(ChanViewMessage::BoardScrolled(vp)),
        UiBoardMessage::ToggleQuickReply => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::ToggleQuickReply))
        }
        UiBoardMessage::QuotePost { thread_no, post_no } => ViewEvent::Core(Message::Board(
            CoreBoardMessage::QuotePost { thread_no, post_no },
        )),
        UiBoardMessage::TogglePostYou(no) => {
            ViewEvent::Core(Message::Board(CoreBoardMessage::TogglePostYou(no)))
        }
        UiBoardMessage::OpenDeletePost { thread_no, post_no } => ViewEvent::Core(Message::Board(
            CoreBoardMessage::OpenDeletePost { thread_no, post_no },
        )),
        UiBoardMessage::QuickReply(qr) => map_quick_reply_ui_message(None, qr),
    }
}

/// Maps a [`CatalogMessage`] into a [`ChanIcedEvent`].
pub fn map_catalog_ui_message(msg: CatalogMessage) -> ChanIcedEvent {
    ViewEvent::Core(Message::Catalog(msg))
}

/// Maps a [`UiArchiveMessage`] into a [`ChanIcedEvent`].
pub fn map_archive_ui_message(msg: UiArchiveMessage) -> ChanIcedEvent {
    match msg {
        UiArchiveMessage::OpenThread {
            board_code,
            thread_no,
            title,
        } => ViewEvent::Core(Message::Archive(CoreArchiveMessage::OpenThread {
            board_code,
            thread_no,
            title,
        })),
        UiArchiveMessage::OpenThreadBackground {
            board_code,
            thread_no,
            title,
        } => ViewEvent::Core(Message::Archive(CoreArchiveMessage::OpenThreadBackground {
            board_code,
            thread_no,
            title,
        })),
        UiArchiveMessage::DeleteThread {
            board_code,
            thread_no,
        } => ViewEvent::Core(Message::Archive(CoreArchiveMessage::DeleteThread {
            board_code,
            thread_no,
        })),
        UiArchiveMessage::FilterChanged(q) => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::FilterChanged(q)))
        }
        UiArchiveMessage::BoardSelected(b) => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::BoardSelected(b)))
        }
        UiArchiveMessage::ToggleBoardPicker => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::ToggleBoardPicker))
        }
        UiArchiveMessage::CloseBoardPicker => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::CloseBoardPicker))
        }
        UiArchiveMessage::ToggleFullMediaOnly => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::ToggleFullMediaOnly))
        }
        UiArchiveMessage::RescanArchive => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::RescanArchive))
        }
        UiArchiveMessage::RebuildDatabase => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::RebuildDatabase))
        }
        UiArchiveMessage::ThreadFocused(i) => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::ThreadFocused(i)))
        }
        UiArchiveMessage::ToggleExpandMedia(no) => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::ToggleExpandMedia(no)))
        }
        UiArchiveMessage::ToggleZoomMedia(no) => {
            ViewEvent::Core(Message::Archive(CoreArchiveMessage::ToggleZoomMedia(no)))
        }
        UiArchiveMessage::ToggleExpandComment(no) => ViewEvent::Core(Message::Archive(
            CoreArchiveMessage::ToggleExpandComment(no),
        )),
        UiArchiveMessage::CommentAction {
            path,
            thread_no,
            action,
        } => ViewEvent::View(ChanViewMessage::ArchiveCommentAction {
            path,
            thread_no,
            action,
        }),
        UiArchiveMessage::CommentBodyEvent {
            path,
            thread_no,
            event,
        } => ViewEvent::View(ChanViewMessage::ArchiveCommentBodyEvent {
            path,
            thread_no,
            event,
        }),
        UiArchiveMessage::Scrolled(vp) => ViewEvent::View(ChanViewMessage::ArchiveScrolled(vp)),
    }
}

/// Maps a [`UiPostStreamMessage`] into a [`ChanIcedEvent`].
pub fn map_post_stream_ui_message(msg: UiPostStreamMessage) -> ChanIcedEvent {
    match msg {
        UiPostStreamMessage::ViewModeChanged(m) => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::ViewModeChanged(m)))
        }
        UiPostStreamMessage::FilterChanged(q) => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::FilterChanged(q)))
        }
        UiPostStreamMessage::Refresh => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::Refresh))
        }
        UiPostStreamMessage::ToggleAutoUpdate => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::ToggleAutoUpdate))
        }
        UiPostStreamMessage::BackToBoard => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::BackToBoard))
        }
        UiPostStreamMessage::ToggleExpandMedia(p) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::ToggleExpandMedia(p),
        )),
        UiPostStreamMessage::ToggleZoomMedia(p) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::ToggleZoomMedia(p),
        )),
        UiPostStreamMessage::PlayVideo(u) => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::PlayVideo(u)))
        }
        UiPostStreamMessage::StopVideo => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::StopVideo))
        }
        UiPostStreamMessage::CloseOverlay => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::CloseOverlay))
        }
        UiPostStreamMessage::BacklinkClicked(no) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::BacklinkClicked(no),
        )),
        UiPostStreamMessage::PostFocused(i) => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::PostFocused(i)))
        }
        UiPostStreamMessage::NestedPostFocused(p) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::NestedPostFocused(p),
        )),
        UiPostStreamMessage::Scrolled(vp) => {
            ViewEvent::View(ChanViewMessage::PostStreamScrolled(vp))
        }
        UiPostStreamMessage::JumpToNewPosts => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::JumpToNewPosts))
        }
        UiPostStreamMessage::JumpToNextYouReply => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::JumpToNextYouReply,
        )),
        UiPostStreamMessage::RequestLoadGif(k) => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::RequestLoadGif(k)))
        }
        UiPostStreamMessage::QuoteLeftClicked { path, target } => ViewEvent::Core(
            Message::PostStream(CorePostStreamMessage::QuoteLeftClicked { path, target }),
        ),
        UiPostStreamMessage::QuoteRightClicked { target } => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::QuoteRightClicked { target },
        )),
        UiPostStreamMessage::QuoteRightClickedAt { path, target } => ViewEvent::Core(
            Message::PostStream(CorePostStreamMessage::QuoteRightClickedAt { path, target }),
        ),
        UiPostStreamMessage::CommentAction {
            path,
            post_no,
            action,
        } => ViewEvent::View(ChanViewMessage::PostStreamCommentAction {
            path,
            post_no,
            action,
        }),
        UiPostStreamMessage::CommentBodyEvent {
            path,
            post_no,
            event,
        } => ViewEvent::View(ChanViewMessage::PostStreamCommentBodyEvent {
            path,
            post_no,
            event,
        }),
        UiPostStreamMessage::CommentRightClicked {
            path,
            post_no,
            point,
        } => ViewEvent::View(ChanViewMessage::PostStreamCommentRightClicked {
            path,
            post_no,
            point,
        }),
        UiPostStreamMessage::OpenMediaExternal(no) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::OpenMediaExternal(no),
        )),
        UiPostStreamMessage::SelectPostAndSwitchView { post_no, mode } => ViewEvent::Core(
            Message::PostStream(CorePostStreamMessage::SelectPostAndSwitchView { post_no, mode }),
        ),
        UiPostStreamMessage::OpenThread {
            board_code,
            thread_no,
            post_no,
        } => ViewEvent::Core(Message::PostStream(CorePostStreamMessage::OpenThread {
            board_code,
            thread_no,
            post_no,
        })),
        UiPostStreamMessage::ToggleQuickReply => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::ToggleQuickReply))
        }
        UiPostStreamMessage::QuotePost(no) => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::QuotePost(no)))
        }
        UiPostStreamMessage::QuotePostInThread {
            board_code,
            thread_no,
            post_no,
        } => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::QuotePostInThread {
                board_code,
                thread_no,
                post_no,
            },
        )),
        UiPostStreamMessage::TogglePostYou(no) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::TogglePostYou(no),
        )),
        UiPostStreamMessage::OpenDeletePost(no) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::OpenDeletePost(no),
        )),
        UiPostStreamMessage::ToggleSelectPost(no) => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::ToggleSelectPost(no),
        )),
        UiPostStreamMessage::ClearSelectedPosts => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::ClearSelectedPosts,
        )),
        UiPostStreamMessage::ScreenshotSelectedPosts => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::ScreenshotSelectedPosts,
        )),
        UiPostStreamMessage::ScreenshotThread => {
            ViewEvent::Core(Message::PostStream(CorePostStreamMessage::ScreenshotThread))
        }
        UiPostStreamMessage::CfOpenInBrowser { url } => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::CfOpenInBrowser { url },
        )),
        UiPostStreamMessage::CfImportFromBrowser { cross_child_key } => ViewEvent::Core(
            Message::PostStream(CorePostStreamMessage::CfImportFromBrowser { cross_child_key }),
        ),
        UiPostStreamMessage::CfPasteFromClipboard { cross_child_key } => ViewEvent::Core(
            Message::PostStream(CorePostStreamMessage::CfPasteFromClipboard { cross_child_key }),
        ),
        UiPostStreamMessage::CfRetry { cross_child_key } => ViewEvent::Core(Message::PostStream(
            CorePostStreamMessage::CfRetry { cross_child_key },
        )),
        UiPostStreamMessage::QuickReply(qr) => map_quick_reply_ui_message(None, qr),
    }
}

/// Iced presentation surface for [`ChanCore`], owning [`ChanViewCaches`], two-phase scroll bounds
/// operations, `GifAnimation` visual ticks, and offscreen `tiny-skia` screenshot rasterization.
#[derive(Default)]
pub struct ChanIcedView {
    pub view_caches: ChanViewCaches,
    has_deferred_hints: bool,
    smooth_wheel_scrolling: bool,
    smooth_keyboard_scrolling: bool,
}

impl ChanIcedView {
    pub fn new() -> Self {
        Self {
            view_caches: ChanViewCaches::new(),
            has_deferred_hints: false,
            smooth_wheel_scrolling: false,
            smooth_keyboard_scrolling: false,
        }
    }

    pub fn scroller_id_for_kind(tab_kind: &TabKind) -> Option<Id> {
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(Id::new(THREAD_SCROLLABLE_ID)),
            TabKind::View(ChanRoute::Board { .. }) => Some(Id::new(BOARD_SCROLLABLE_ID)),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(Id::new(CATALOG_SCROLLABLE_ID)),
            TabKind::Container => Some(Id::new(CONTAINER_SCROLLABLE_ID)),
            TabKind::View(ChanRoute::Archive { .. }) => Some(Id::new(ARCHIVE_SCROLLABLE_ID)),
            _ => None,
        }
    }

    pub fn scroller_id_for_scroller_kind(scroller: &StreamScrollerKind) -> Id {
        match scroller {
            StreamScrollerKind::Thread | StreamScrollerKind::Primary => {
                Id::new(THREAD_SCROLLABLE_ID)
            }
            StreamScrollerKind::Board => Id::new(BOARD_SCROLLABLE_ID),
            StreamScrollerKind::Catalog => Id::new(CATALOG_SCROLLABLE_ID),
            StreamScrollerKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
            StreamScrollerKind::Archive => Id::new(ARCHIVE_SCROLLABLE_ID),
            StreamScrollerKind::Custom(id) => Id::from(id.clone()),
        }
    }

    pub fn card_id_for_kind(
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        item_no: u64,
        nested_path: Option<&[u64]>,
    ) -> Option<Id> {
        if let Some(path) = nested_path
            && path.len() > 1
        {
            return Some(post_path_card_id(path));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(if view_mode == ThreadViewMode::Gallery {
                gallery_post_card_id(item_no)
            } else {
                post_card_id(item_no)
            }),
            TabKind::Container => Some(if view_mode == ThreadViewMode::Gallery {
                container_gallery_post_card_id(item_no)
            } else {
                container_post_card_id(item_no)
            }),
            TabKind::View(ChanRoute::Board { .. }) => Some(if nested_path.is_some() {
                board_op_card_id(item_no)
            } else {
                thread_card_id(item_no)
            }),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(catalog_thread_card_id(item_no)),
            TabKind::View(ChanRoute::Archive { .. }) => Some(archive_thread_card_id(item_no)),
            _ => None,
        }
    }

    pub fn card_body_id_for_kind(
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        item_no: u64,
        nested_path: Option<&[u64]>,
    ) -> Option<Id> {
        if let Some(path) = nested_path
            && path.len() > 1
        {
            return Some(
                if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                    post_path_card_id(path)
                } else {
                    post_body_path_card_id(path)
                },
            );
        }
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(if view_mode == ThreadViewMode::Gallery {
                gallery_post_card_id(item_no)
            } else {
                post_body_card_id(item_no)
            }),
            TabKind::Container => Some(if view_mode == ThreadViewMode::Gallery {
                container_gallery_post_card_id(item_no)
            } else {
                container_post_body_card_id(item_no)
            }),
            TabKind::View(ChanRoute::Board { .. }) => Some(board_op_card_id(item_no)),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(catalog_thread_card_id(item_no)),
            TabKind::View(ChanRoute::Archive { .. }) => Some(archive_thread_card_id(item_no)),
            _ => None,
        }
    }

    pub(crate) fn drain_view_hints(
        &mut self,
        core: &ChanCore,
        tabs: &PluginTabStore<TabSession>,
        mut media: Option<&mut MediaCache>,
    ) {
        let mut deferred_gif_hints = Vec::new();
        for hint in core.take_view_hints() {
            match hint {
                ViewSyncHint::EnsureTab { tab_id, is_private } => {
                    if let Some(state) = tabs.get(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_contents(state);
                    }
                }
                ViewSyncHint::EnsurePostAt {
                    tab_id,
                    is_private,
                    idx,
                } => {
                    if let Some(state) = tabs.get(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_content_at(state, idx);
                    }
                }
                ViewSyncHint::EnsurePostNo {
                    tab_id,
                    is_private,
                    post_no,
                } => {
                    if let Some(state) = tabs.get(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_content_for_post_no(state, post_no);
                    }
                }
                ViewSyncHint::EnsureNestedPath {
                    tab_id,
                    is_private,
                    path,
                    post_no,
                } => {
                    if let Some(state) = tabs.get(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_for_nested_path(state, &path, post_no);
                    }
                }
                ViewSyncHint::HydrateNavTarget {
                    tab_id,
                    is_private,
                    tab_kind,
                    nav,
                } => {
                    if let Some(state) = tabs.get(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .hydrate_nav_target(state, &tab_kind, &nav);
                    }
                }
                ViewSyncHint::SyncDraftEditor { tab_id, is_private } => {
                    if let Some(state) = tabs.get(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .sync_draft_comment_editor(state);
                    }
                }
                ViewSyncHint::RebuildComments { tab_id, is_private } => {
                    if let Some(state) = tabs.get(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .rebuild_comment_contents(state);
                    }
                }
                ViewSyncHint::InvalidateAllExpandedMediaLayouts => {
                    for (id, state) in tabs.iter_live() {
                        if !state.is_media_expansion_empty()
                            && let Some(vc) = self.view_caches.get(id)
                            && let Ok(mut guard) = vc.measured_layout_cache.write()
                        {
                            guard.card_heights.clear();
                            guard.card_widths.clear();
                        }
                    }
                }
                ViewSyncHint::InvalidateTabAllLayouts(tab_id) => {
                    if let Some(vc) = self.view_caches.get(tab_id)
                        && let Ok(mut guard) = vc.measured_layout_cache.write()
                    {
                        guard.card_heights.clear();
                        guard.card_widths.clear();
                    }
                }
                ViewSyncHint::InvalidateTabPostLayout { tab_id, post_no } => {
                    if let Some(vc) = self.view_caches.get(tab_id)
                        && let Ok(mut guard) = vc.measured_layout_cache.write()
                    {
                        guard.card_heights.remove(&post_no);
                        guard.card_widths.remove(&post_no);
                    }
                }
                ViewSyncHint::WarmCaptchaChallenge { tab_id } => {
                    if tabs.is_tab_private(tab_id) {
                        let _ = self.view_caches.entry_mut(tab_id, true);
                    }
                    if let Some(ch) = tabs
                        .get(tab_id)
                        .and_then(|s| s.draft.captcha_challenge.as_ref())
                        && let Ok(mut guard) =
                            self.view_caches.quick_reply_cache.captcha_handle_cache.lock()
                    {
                        let needs_decode = guard
                            .as_ref()
                            .is_none_or(|c| c.challenge_id != ch.challenge);
                        if needs_decode {
                            *guard = Some(CachedCaptchaHandles::from_challenge(ch));
                        }
                    }
                }
                ViewSyncHint::SyncGif(key) => {
                    if let Some(m) = media.as_deref_mut() {
                        let _ = m.ensure_gif(key);
                    } else {
                        deferred_gif_hints.push(ViewSyncHint::SyncGif(key));
                    }
                }
            }
        }
        self.has_deferred_hints = !deferred_gif_hints.is_empty();
        for hint in deferred_gif_hints {
            core.push_view_hint(hint);
        }
    }

    pub(crate) fn translate_scroll_intents(
        &mut self,
        core: &ChanCore,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ChanIcedEvent> {
        let mut tasks = Vec::new();
        for intent in scroll_intents {
            let tab_id = intent.tab_id;
            let scroller_id = Self::scroller_id_for_scroller_kind(&intent.scroller);
            let tab_kind = ChanCore::tab_kind(topo, tab_id).unwrap_or_else(|| match &intent.scroller
            {
                StreamScrollerKind::Board => TabKind::View(ChanRoute::Board {
                    board_code: String::new(),
                    page: 1,
                    site: String::new(),
                }),
                StreamScrollerKind::Catalog => TabKind::View(ChanRoute::Catalog {
                    board_code: String::new(),
                    site: String::new(),
                }),
                StreamScrollerKind::Container => TabKind::Container,
                StreamScrollerKind::Archive => TabKind::View(ChanRoute::Archive {
                    board_code: None,
                }),
                _ => TabKind::View(ChanRoute::Thread {
                    board_code: String::new(),
                    thread_no: 0,
                    title: String::new(),
                    site: String::new(),
                }),
            });
            let view_mode = tabs
                .get(tab_id)
                .map(|s| s.view_mode)
                .unwrap_or(ThreadViewMode::All);

            let anim = bough_iced::scroll_animation(self.smooth_keyboard_scrolling);
            match &intent.op {
                ScrollOp::SnapTop => {
                    tasks.push(scroll_to(
                        scroller_id,
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        anim,
                    ));
                }
                ScrollOp::SnapBottom => {
                    tasks.push(snap_to(
                        scroller_id,
                        RelativeOffset::END,
                        anim,
                    ));
                }
                ScrollOp::ScrollToY(y) => {
                    tasks.push(scroll_to(
                        scroller_id,
                        AbsoluteOffset {
                            x: 0.0,
                            y: (*y).max(0.0),
                        },
                        anim,
                    ));
                }
                ScrollOp::ScrollBy(delta) => {
                    let is_priv = core.is_tab_private(tabs, topo, tab_id);
                    if let Some(state) = tabs.get_mut(tab_id) {
                        self.view_caches
                            .entry_mut(tab_id, is_priv)
                            .clamp_focus_to_viewport_with_card_width(
                                state,
                                &tab_kind,
                                &core.compiled_filters,
                                core.settings.effective_post_font_scale(),
                                core.settings.post_card_width_mode,
                                core.settings.effective_post_card_max_width(),
                            );
                    }
                    tasks.push(scroll_by(
                        scroller_id,
                        AbsoluteOffset { x: 0.0, y: *delta },
                        anim,
                    ));
                }
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot,
                    mode,
                } => match mode {
                    ScrollAlignMode::ExpandedMedia { .. } => {
                        let path = sub_path
                            .clone()
                            .unwrap_or_else(|| vec![*item_key]);
                        tasks.push(self.check_expanded_media_bounds_task(
                            core, tabs, tab_id, &tab_kind, path,
                        ));
                    }
                    ScrollAlignMode::FocusStep { is_down } => {
                        let target_opt = match slot {
                            ScrollSlot::Body => Self::card_body_id_for_kind(
                                &tab_kind,
                                view_mode,
                                *item_key,
                                sub_path.as_deref(),
                            ),
                            _ => Self::card_id_for_kind(
                                &tab_kind,
                                view_mode,
                                *item_key,
                                sub_path.as_deref(),
                            ),
                        };
                        if let Some(target_id) = target_opt {
                            let down = *is_down;
                            let sid = scroller_id.clone();
                            tasks.push(iced::advanced::widget::operate(find_bounds(target_id)).map(
                                move |placement| {
                                    ViewEvent::View(ChanViewMessage::PostBoundsResolved {
                                        placement,
                                        is_nav_down: down,
                                        scroller_id: sid.clone(),
                                    })
                                },
                            ));
                        }
                    }
                    ScrollAlignMode::AlignEdge { align_top } => {
                        let target_opt = match slot {
                            ScrollSlot::Body => Self::card_body_id_for_kind(
                                &tab_kind,
                                view_mode,
                                *item_key,
                                sub_path.as_deref(),
                            ),
                            _ => Self::card_id_for_kind(
                                &tab_kind,
                                view_mode,
                                *item_key,
                                sub_path.as_deref(),
                            ),
                        };
                        if let Some(target_id) = target_opt {
                            let top = *align_top;
                            let sid = scroller_id.clone();
                            tasks.push(iced::advanced::widget::operate(find_bounds(target_id)).map(
                                move |placement| {
                                    if top {
                                        ViewEvent::View(
                                            ChanViewMessage::ScrollSelectedToTopResolved {
                                                placement,
                                                scroller_id: sid.clone(),
                                            },
                                        )
                                    } else {
                                        ViewEvent::View(
                                            ChanViewMessage::ScrollSelectedToBottomResolved {
                                                placement,
                                                scroller_id: sid.clone(),
                                            },
                                        )
                                    }
                                },
                            ));
                        }
                    }
                    ScrollAlignMode::ExpandedCard => {
                        if let Some(target_id) = Self::card_id_for_kind(
                            &tab_kind,
                            view_mode,
                            *item_key,
                            sub_path.as_deref(),
                        ) {
                            let sid = scroller_id.clone();
                            tasks.push(iced::advanced::widget::operate(find_bounds(target_id)).map(
                                move |placement| {
                                    ViewEvent::View(ChanViewMessage::ExpandBoundsResolved {
                                        placement,
                                        scroller_id: sid.clone(),
                                    })
                                },
                            ));
                        }
                    }
                    ScrollAlignMode::CollapsedCard => {
                        if let Some(target_id) = Self::card_id_for_kind(
                            &tab_kind,
                            view_mode,
                            *item_key,
                            sub_path.as_deref(),
                        ) {
                            let sid = scroller_id.clone();
                            tasks.push(iced::advanced::widget::operate(find_bounds(target_id)).map(
                                move |placement| {
                                    ViewEvent::View(ChanViewMessage::CollapseBoundsResolved {
                                        placement,
                                        scroller_id: sid.clone(),
                                    })
                                },
                            ));
                        }
                    }
                },
            }
        }
        Task::batch(tasks)
    }

    pub(crate) fn check_expanded_media_bounds_task(
        &self,
        core: &ChanCore,
        tabs: &PluginTabStore<TabSession>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
    ) -> Task<ChanIcedEvent> {
        let scroller_id =
            Self::scroller_id_for_kind(tab_kind).unwrap_or_else(|| Id::new(THREAD_SCROLLABLE_ID));
        let (is_expanded, is_selected_post, post_target) = if let Some(state) = tabs.get(tab_id) {
            let vm = state.view_mode;
            let expanded = state.is_media_path_expanded(&path);
            let selected = state.is_focused_media_path(tab_kind, &path, &core.compiled_filters);
            let p_target = if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                if let Some(nested) = state.focused_nested_path()
                    && nested.len() > 1
                    && (path == nested || (path.len() == 1 && nested.last() == path.first()))
                {
                    Some(post_path_card_id(nested))
                } else {
                    path.first()
                        .and_then(|&no| Self::card_body_id_for_kind(tab_kind, vm, no, None))
                }
            } else {
                path.first()
                    .and_then(|&no| Self::card_body_id_for_kind(tab_kind, vm, no, Some(&path)))
            };
            (expanded, selected, p_target)
        } else {
            let p_target = path.first().and_then(|&no| {
                Self::card_body_id_for_kind(tab_kind, ThreadViewMode::All, no, Some(&path))
            });
            (false, false, p_target)
        };
        let media_target = crate::gui::components::post_card::post_media_id(&path);
        iced::advanced::widget::operate(find_expanded_media_bounds(media_target, post_target)).map(
            move |placement| {
                ViewEvent::View(ChanViewMessage::ExpandedMediaPlacementResolved {
                    placement,
                    is_expanded,
                    is_selected_post,
                    scroller_id: scroller_id.clone(),
                })
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_resolved_scroll_bounds(
        &mut self,
        core: &ChanCore,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
        mode: ScrollAlignmentMode,
        clear_realign: bool,
    ) -> Task<ChanIcedEvent> {
        if let Some(placement) = placement
            && let Some(delta) = compute_placement_scroll_delta(&placement, mode)
        {
            if let Some(id) = topo.active_tab {
                let is_private = core.is_tab_private(tabs, topo, id);
                let state = tabs.entry_or_default(id, is_private);
                let cached_h = self
                    .view_caches
                    .get(id)
                    .and_then(|vc| vc.measured_layout_cache.read().ok())
                    .map(|g| g.total_content_height)
                    .filter(|&h| h > 0.0);
                if let Some(h) = cached_h {
                    state.content_height = h;
                }
                let max_scroll = (state.content_height - state.viewport_height).max(0.0);
                let base_y =
                    if state.content_height > 0.0 && state.scroll_y >= state.content_height {
                        max_scroll
                    } else {
                        state.scroll_y
                    };
                state.scroll_y = if max_scroll > 0.0 && delta > 0.0 {
                    (base_y + delta).clamp(0.0, max_scroll)
                } else {
                    (base_y + delta).max(0.0)
                };
                if clear_realign {
                    state.set_pending_scroll_realign_nav(None);
                }
                state.suppress_next_scroll_focus_clamp = true;
            }
            let has_pending_realign = topo
                .active_tab
                .and_then(|id| tabs.get(id))
                .is_some_and(|s| s.stream.pending_scroll_realign.is_some());
            let anim = bough_iced::scroll_animation(
                self.smooth_keyboard_scrolling && !has_pending_realign,
            );
            return scroll_by(
                scroller_id,
                AbsoluteOffset { x: 0.0, y: delta },
                anim,
            );
        }
        if clear_realign
            && let Some(id) = topo.active_tab
            && let Some(state) = tabs.get_mut(id)
        {
            state.set_pending_scroll_realign_nav(None);
            state.suppress_next_scroll_focus_clamp = false;
        }
        Task::none()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_resolved_expanded_media_bounds(
        &mut self,
        core: &ChanCore,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        placement: Option<ExpandedMediaPlacement>,
        is_expanded: bool,
        is_selected_post: bool,
        scroller_id: Id,
    ) -> Task<ChanIcedEvent> {
        if let Some(placement) = placement
            && let Some(delta) =
                compute_expanded_media_scroll_delta(&placement, is_expanded, is_selected_post)
        {
            if let Some(id) = topo.active_tab {
                let is_private = core.is_tab_private(tabs, topo, id);
                let state = tabs.entry_or_default(id, is_private);
                if let Some(live_content_h) = placement.content_height.filter(|&h| h > 0.0) {
                    state.content_height = live_content_h;
                } else {
                    let cached_h = self
                        .view_caches
                        .get(id)
                        .and_then(|vc| vc.measured_layout_cache.read().ok())
                        .map(|g| g.total_content_height)
                        .filter(|&h| h > 0.0);
                    if let Some(h) = cached_h {
                        state.content_height = h;
                    }
                }
                if placement.viewport_screen_bounds.height > 0.0 {
                    state.viewport_height = placement.viewport_screen_bounds.height;
                }
                let max_scroll = (state.content_height - state.viewport_height).max(0.0);
                let base_y =
                    if state.content_height > 0.0 && state.scroll_y >= state.content_height {
                        max_scroll
                    } else {
                        state.scroll_y
                    };
                state.scroll_y = if max_scroll > 0.0 && delta > 0.0 {
                    (base_y + delta).clamp(0.0, max_scroll)
                } else {
                    (base_y + delta).max(0.0)
                };
                state.suppress_next_scroll_focus_clamp = true;
            }
            return scroll_by(
                scroller_id,
                AbsoluteOffset { x: 0.0, y: delta },
                bough_iced::scroll_animation(self.smooth_keyboard_scrolling),
            );
        }
        Task::none()
    }

    pub(crate) fn process_pending_frame_request(
        &mut self,
        core: &ChanCore,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> Task<ChanIcedEvent> {
        let Some((id, tab_kind)) = ChanCore::active_tab_kind(topo) else {
            return Task::none();
        };
        let (request, view_mode) = {
            let Some(state) = tabs.get_mut(id) else {
                return Task::none();
            };
            (state.take_pending_frame_request(), state.view_mode)
        };
        let Some(request) = request else {
            return Task::none();
        };
        match request {
            PendingFrameRequest::ScrollToPost(post_no) => {
                if let (Some(target_id), Some(scroller_id)) = (
                    Self::card_id_for_kind(&tab_kind, view_mode, post_no, None),
                    Self::scroller_id_for_kind(&tab_kind),
                ) {
                    return iced::advanced::widget::operate(find_bounds(target_id)).map(
                        move |placement| {
                            ViewEvent::View(ChanViewMessage::ScrollSelectedToTopResolved {
                                placement,
                                scroller_id: scroller_id.clone(),
                            })
                        },
                    );
                }
            }
            PendingFrameRequest::CheckExpandedMedia(path) => {
                return self.check_expanded_media_bounds_task(core, tabs, id, &tab_kind, path);
            }
            PendingFrameRequest::CheckExpandedCard(path) => {
                if let Some(&item_no) = path.first()
                    && let (Some(target_id), Some(scroller_id)) = (
                        Self::card_id_for_kind(&tab_kind, view_mode, item_no, Some(&path)),
                        Self::scroller_id_for_kind(&tab_kind),
                    )
                {
                    return iced::advanced::widget::operate(find_bounds(target_id)).map(
                        move |placement| {
                            ViewEvent::View(ChanViewMessage::ExpandBoundsResolved {
                                placement,
                                scroller_id: scroller_id.clone(),
                            })
                        },
                    );
                }
            }
            PendingFrameRequest::CheckCollapsedCard(path) => {
                if let Some(&item_no) = path.first()
                    && let (Some(target_id), Some(scroller_id)) = (
                        Self::card_id_for_kind(&tab_kind, view_mode, item_no, Some(&path)),
                        Self::scroller_id_for_kind(&tab_kind),
                    )
                {
                    return iced::advanced::widget::operate(find_bounds(target_id)).map(
                        move |placement| {
                            ViewEvent::View(ChanViewMessage::CollapseBoundsResolved {
                                placement,
                                scroller_id: scroller_id.clone(),
                            })
                        },
                    );
                }
            }
        }
        Task::none()
    }

    fn dispatch_core_followup(
        &mut self,
        core: &mut ChanCore,
        ctx: CoreUpdateContext,
        state: PluginStateRef<'_, ChanRoute, TabSession>,
        msg: Message,
    ) -> PluginViewUpdateResult<ChanCore, ChanViewMessage> {
        let topology = state.topology;
        let out = {
            let core_state = bough_runtime::PluginStateRef {
                tabs: state.tabs,
                topology,
                media: state.media.store_mut(),
            };
            core.update(ctx, core_state, msg)
        };
        // Note: PairedPluginWrapper::update_erased also invokes on_core_outcome for `Some(out)`,
        // so returning (Some(out), Task::none()) delegates hint draining + scroll intents once.
        (Some(out), Task::none())
    }

    fn handle_post_stream_comment_interaction(
        &mut self,
        core: &mut ChanCore,
        ctx: CoreUpdateContext,
        state: PluginStateRef<'_, ChanRoute, TabSession>,
        topo: ChanTopology<'_>,
        path: Vec<u64>,
        interact: impl FnOnce(
            &mut crate::gui::app::state::ChanTabViewCache,
            &mut TabSession,
            Option<&TabKind>,
            Vec<u64>,
        ) -> CommentInteractionOutcome,
    ) -> PluginViewUpdateResult<ChanCore, ChanViewMessage> {
        let Some(id) = topo.active_tab else {
            return (None, Task::none());
        };
        let active_kind = ChanCore::tab_kind(topo, id);
        let is_container = matches!(active_kind, Some(TabKind::Container));
        let is_private = core.is_tab_private(state.tabs, topo, id);
        let outcome = {
            let s = state.tabs.entry_or_default(id, is_private);
            interact(
                self.view_caches.entry_mut(id, is_private),
                s,
                active_kind.as_ref(),
                path.clone(),
            )
        };
        match outcome {
            CommentInteractionOutcome::QuoteClicked(target) => self.dispatch_core_followup(
                core,
                ctx,
                state,
                Message::PostStream(CorePostStreamMessage::QuoteLeftClicked { path, target }),
            ),
            CommentInteractionOutcome::QuoteSecondaryClicked(target) => self.dispatch_core_followup(
                core,
                ctx,
                state,
                Message::PostStream(CorePostStreamMessage::QuoteRightClickedAt { path, target }),
            ),
            CommentInteractionOutcome::ScrollDelta(delta) => {
                let scroller_id = if is_container {
                    Id::new(CONTAINER_SCROLLABLE_ID)
                } else {
                    Id::new(THREAD_SCROLLABLE_ID)
                };
                (
                    None,
                    scroll_by(
                        scroller_id,
                        AbsoluteOffset { x: 0.0, y: delta },
                        iced::widget::operation::Animation::Instant,
                    ),
                )
            }
            CommentInteractionOutcome::None => (None, Task::none()),
        }
    }

    fn handle_index_comment_interaction(
        &mut self,
        core: &ChanCore,
        state: PluginStateRef<'_, ChanRoute, TabSession>,
        topo: ChanTopology<'_>,
        scroller_id_str: &'static str,
        interact: impl FnOnce(
            &mut crate::gui::app::state::ChanTabViewCache,
            &mut TabSession,
            Option<&TabKind>,
        ) -> CommentInteractionOutcome,
    ) -> PluginViewUpdateResult<ChanCore, ChanViewMessage> {
        let Some(id) = topo.active_tab else {
            return (None, Task::none());
        };
        let active_kind = ChanCore::tab_kind(topo, id);
        let is_private = core.is_tab_private(state.tabs, topo, id);
        let outcome = {
            let s = state.tabs.entry_or_default(id, is_private);
            interact(
                self.view_caches.entry_mut(id, is_private),
                s,
                active_kind.as_ref(),
            )
        };
        match outcome {
            CommentInteractionOutcome::QuoteClicked(QuoteTarget::Url(url)) => {
                let mut out = ChanOutcome::none();
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: Some(id),
                    url,
                    mode: CrossUrlMode::OpenChild,
                });
                (Some(out), Task::none())
            }
            CommentInteractionOutcome::ScrollDelta(delta) => (
                None,
                scroll_by(
                    Id::new(scroller_id_str),
                    AbsoluteOffset { x: 0.0, y: delta },
                    iced::widget::operation::Animation::Instant,
                ),
            ),
            _ => (None, Task::none()),
        }
    }
}

impl PluginView<ChanCore> for ChanIcedView {
    type ViewMessage = ChanViewMessage;

    fn view<'a>(
        &'a self,
        core: &'a ChanCore,
        tab_id: TabId,
        route: &ChanRoute,
        snap: PluginSnapshot<'a, ChanRoute, TabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ChanIcedEvent> {
        ContentArea::view_plugin_route(core, self, tab_id, route, snap, ctx)
    }

    fn supports_custom_container_view(&self, core: &ChanCore) -> bool {
        core.supports_custom_container()
    }

    fn view_container<'a>(
        &'a self,
        core: &'a ChanCore,
        container_id: TabId,
        descendants: &[(TabId, ChanRoute)],
        snap: PluginSnapshot<'a, ChanRoute, TabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, ChanIcedEvent>> {
        let child_thread_count = descendants
            .iter()
            .filter(|(_, r)| matches!(r, ChanRoute::Thread { .. }))
            .count();
        let container_title = snap.tab_title(container_id).unwrap_or("Container");
        Some(ContentArea::view_plugin_container(
            core,
            self,
            container_id,
            container_title,
            child_thread_count,
            snap,
            ctx,
        ))
    }

    fn view_panel<'a>(
        &'a self,
        core: &'a ChanCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'a, ChanRoute, TabSession>,
        _window_size: iced::Size,
        _is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, ChanIcedEvent>> {
        let core_snap = snap.map_media(snap.media.store());
        if !core.is_panel_active(panel_key, target_tab, core_snap) {
            return None;
        }
        let tid = target_tab?;
        let ts = snap.tab(tid)?;
        let tab_kind = ChanCore::tab_kind(snap.topology(), tid)?;
        let (dest_options, selected_dest) =
            core.view_post_destinations(snap.tabs, snap.topology(), tid);
        let draft_editor = self
            .view_caches
            .get(tid)
            .and_then(|c| c.draft_comment_content.as_ref());

        Some(
            QuickReplyPanel::view_dockable(
                &ts.draft,
                dest_options,
                selected_dest,
                draft_editor,
                &ts.you_posts,
                &tab_kind,
                &self.view_caches.quick_reply_cache,
                snap.media,
                core.cookie_store.has_active_pass(),
                self.smooth_wheel_scrolling,
                &palette,
            )
            .map(move |m| map_quick_reply_ui_message(Some(tid), m)),
        )
    }

    fn on_init(&mut self, core: &ChanCore, tabs: &PluginTabStore<TabSession>) {
        self.drain_view_hints(core, tabs, None);
    }

    fn on_settings_changed(&mut self, core: &ChanCore, tabs: &PluginTabStore<TabSession>) {
        self.drain_view_hints(core, tabs, None);
    }

    fn on_shell_settings_changed(&mut self, settings: &bough_core::ShellSettings) {
        self.smooth_wheel_scrolling = settings.smooth_wheel_scrolling;
        self.smooth_keyboard_scrolling = settings.smooth_keyboard_scrolling;
    }

    fn sync_before_view(
        &mut self,
        core: &ChanCore,
        tabs: &PluginTabStore<TabSession>,
        media: &mut MediaCache,
    ) {
        if self.has_deferred_hints {
            self.drain_view_hints(core, tabs, Some(media));
        }
    }

    fn on_core_outcome(
        &mut self,
        core: &ChanCore,
        _ctx: CoreUpdateContext,
        state: PluginStateRef<'_, ChanRoute, TabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ChanIcedEvent> {
        self.drain_view_hints(core, state.tabs, Some(state.media));
        self.translate_scroll_intents(core, state.tabs, state.topology, scroll_intents)
    }

    fn on_core_event(
        &mut self,
        core: &ChanCore,
        _ctx: CoreUpdateContext,
        state: PluginStateRef<'_, ChanRoute, TabSession>,
        event: &PluginEvent<ChanRoute>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ChanIcedEvent> {
        if let PluginEvent::TabRestored {
            tab_id, is_private, ..
        } = event
            && let Some(session) = state.tabs.get(*tab_id)
        {
            self.view_caches
                .entry_mut(*tab_id, *is_private)
                .sync_with_session(session);
        }
        self.drain_view_hints(core, state.tabs, Some(state.media));
        self.translate_scroll_intents(core, state.tabs, state.topology, scroll_intents)
    }

    fn resolve_input_widget_id(&self, role: &PluginInputRole) -> Option<Id> {
        match role {
            PluginInputRole::ComposerBody => Some(Id::new(QUICK_REPLY_COMMENT_INPUT_ID)),
            PluginInputRole::CaptchaAnswer => Some(Id::new(QUICK_REPLY_CAPTCHA_INPUT_ID)),
            PluginInputRole::CaptchaChallenge => Some(Id::new(QUICK_REPLY_CAPTCHA_SOLVER_FOCUS_ID)),
            PluginInputRole::ConfirmationSecret => Some(Id::new(DELETE_CONFIRM_PASSWORD_INPUT_ID)),
            PluginInputRole::Custom(_) => None,
        }
    }

    fn handle_view_message(
        &mut self,
        core: &mut ChanCore,
        ctx: CoreUpdateContext,
        state: PluginStateRef<'_, ChanRoute, TabSession>,
        msg: Self::ViewMessage,
    ) -> PluginViewUpdateResult<ChanCore, Self::ViewMessage> {
        let topo: ChanTopology<'_> = PluginTopology::new(
            state.topology.workspace,
            CHAN_PLUGIN_ID,
            ctx.active_tab,
            state.topology.open_panels,
        );
        core.current_modifiers = ctx.modifiers;

        match msg {
            ChanViewMessage::Noop | ChanViewMessage::AnimationTick => (None, Task::none()),
            ChanViewMessage::ProcessPendingFrameLifecycle
            | ChanViewMessage::ProcessPendingScroll => {
                let task = self.process_pending_frame_request(core, state.tabs, topo);
                (None, task)
            }
            ChanViewMessage::CheckMediaExpandedBounds(path) => {
                if let Some((id, tab_kind)) = ChanCore::active_tab_kind(topo) {
                    let task =
                        self.check_expanded_media_bounds_task(core, state.tabs, id, &tab_kind, path);
                    return (None, task);
                }
                let target_id = crate::gui::components::post_card::post_media_id(&path);
                let task = iced::advanced::widget::operate(find_bounds(target_id)).map(
                    |placement| {
                        ViewEvent::View(ChanViewMessage::MediaExpandedBoundsResolved(placement))
                    },
                );
                (None, task)
            }
            ChanViewMessage::MediaExpandedBoundsResolved(placement) => {
                let scroller_id = ChanCore::active_tab_kind(topo)
                    .and_then(|(_, kind)| Self::scroller_id_for_kind(&kind))
                    .unwrap_or_else(|| Id::new(THREAD_SCROLLABLE_ID));
                let task = self.apply_resolved_scroll_bounds(
                    core,
                    state.tabs,
                    topo,
                    placement,
                    scroller_id,
                    ScrollAlignmentMode::ExpandedMedia,
                    false,
                );
                (None, task)
            }
            ChanViewMessage::ExpandedMediaPlacementResolved {
                placement,
                is_expanded,
                is_selected_post,
                scroller_id,
            } => {
                let task = self.apply_resolved_expanded_media_bounds(
                    core,
                    state.tabs,
                    topo,
                    placement,
                    is_expanded,
                    is_selected_post,
                    scroller_id,
                );
                (None, task)
            }
            ChanViewMessage::PostBoundsResolved {
                placement,
                is_nav_down,
                scroller_id,
            } => {
                let task = self.apply_resolved_scroll_bounds(
                    core,
                    state.tabs,
                    topo,
                    placement,
                    scroller_id,
                    ScrollAlignmentMode::FocusStep {
                        is_down: is_nav_down,
                    },
                    true,
                );
                (None, task)
            }
            ChanViewMessage::ExpandBoundsResolved {
                placement,
                scroller_id,
            } => {
                let task = self.apply_resolved_scroll_bounds(
                    core,
                    state.tabs,
                    topo,
                    placement,
                    scroller_id,
                    ScrollAlignmentMode::ExpandedCard,
                    false,
                );
                (None, task)
            }
            ChanViewMessage::CollapseBoundsResolved {
                placement,
                scroller_id,
            } => {
                let task = self.apply_resolved_scroll_bounds(
                    core,
                    state.tabs,
                    topo,
                    placement,
                    scroller_id,
                    ScrollAlignmentMode::CollapsedCard,
                    false,
                );
                (None, task)
            }
            ChanViewMessage::ScrollSelectedToTopResolved {
                placement,
                scroller_id,
            } => {
                let task = self.apply_resolved_scroll_bounds(
                    core,
                    state.tabs,
                    topo,
                    placement,
                    scroller_id,
                    ScrollAlignmentMode::AlignEdge { align_top: true },
                    true,
                );
                (None, task)
            }
            ChanViewMessage::ScrollSelectedToBottomResolved {
                placement,
                scroller_id,
            } => {
                let task = self.apply_resolved_scroll_bounds(
                    core,
                    state.tabs,
                    topo,
                    placement,
                    scroller_id,
                    ScrollAlignmentMode::AlignEdge { align_top: false },
                    true,
                );
                (None, task)
            }
            ChanViewMessage::PostStreamScrolled(viewport) => {
                let active_id = topo.active_tab;
                let active_kind = active_id.and_then(|id| ChanCore::tab_kind(topo, id));
                let is_container = matches!(active_kind, Some(TabKind::Container));
                if let Some(id) = active_id {
                    let font_scale = core.settings.effective_post_font_scale();
                    let is_private = core.is_tab_private(state.tabs, topo, id);
                    let (realign_nav, view_mode, changed) = {
                        let s = state.tabs.entry_or_default(id, is_private);
                        let vcache = self.view_caches.entry_mut(id, is_private);
                        let new_y = viewport.absolute_offset().y;
                        let new_content_h = if viewport.content.height > 0.0 {
                            viewport.content.height
                        } else {
                            vcache
                                .measured_layout_cache
                                .read()
                                .ok()
                                .map(|g| g.total_content_height)
                                .filter(|&h| h > 0.0)
                                .unwrap_or(s.content_height)
                        };
                        let y_unchanged = (s.scroll_y - new_y).abs() < 0.5;
                        let within_deadband = s.stream.is_within_scroll_deadband(
                            new_y,
                            viewport.bounds.width,
                            viewport.bounds.height,
                            new_content_h,
                        );
                        let suppress_clamp =
                            std::mem::take(&mut s.suppress_next_scroll_focus_clamp);
                        s.scroll_y = new_y;
                        s.viewport_y = viewport.bounds.y;
                        s.viewport_height = viewport.bounds.height;
                        s.viewport_width = viewport.bounds.width;
                        s.content_height = new_content_h;
                        if within_deadband && s.pending_scroll_realign.is_none() {
                            (None, s.view_mode, false)
                        } else {
                            let inserted = vcache.ensure_comment_contents_for_scroll(s);
                            let nav = s
                                .take_pending_scroll_realign_nav()
                                .filter(|_| inserted && !suppress_clamp);
                            if !suppress_clamp
                                && !y_unchanged
                                && nav.is_none()
                                && s.pending_scroll_realign.is_none()
                                && let Some(ref kind) = active_kind
                            {
                                vcache.clamp_focus_to_viewport_with_card_width(
                                    s,
                                    kind,
                                    &core.compiled_filters,
                                    font_scale,
                                    core.settings.post_card_width_mode,
                                    core.settings.effective_post_card_max_width(),
                                );
                            }
                            (nav, s.view_mode, true)
                        }
                    };
                    if !changed {
                        return (None, Task::none());
                    }
                    let mut out: CorePluginOutcome<ChanRoute, Message> = ChanOutcome::none();
                    if is_container {
                        core.update_container_unread_counts(state.tabs, topo, &mut out, id);
                    } else {
                        core.update_thread_unread_count(state.tabs, topo, &mut out, id);
                    }
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        let task = core.scroll_to_nav_target(
                            state.tabs,
                            topo,
                            &mut out,
                            &kind,
                            view_mode,
                            nav,
                        );
                        out.push_task(task);
                    }
                    return (Some(out), Task::none());
                }
                (None, Task::none())
            }
            ChanViewMessage::BoardScrolled(viewport) => {
                if let Some(id) = topo.active_tab {
                    let active_kind = ChanCore::tab_kind(topo, id);
                    let font_scale = core.settings.effective_post_font_scale();
                    let is_private = core.is_tab_private(state.tabs, topo, id);
                    let (realign_nav, view_mode) = {
                        let s = state.tabs.entry_or_default(id, is_private);
                        let vcache = self.view_caches.entry_mut(id, is_private);
                        let new_y = viewport.absolute_offset().y;
                        let y_unchanged = (s.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut s.suppress_next_scroll_focus_clamp);
                        s.scroll_y = new_y;
                        s.viewport_y = viewport.bounds.y;
                        s.viewport_height = viewport.bounds.height;
                        s.viewport_width = viewport.bounds.width;
                        s.content_height = viewport.content.height;
                        let inserted = vcache.ensure_comment_contents_for_scroll(s);
                        let nav = s.take_pending_scroll_realign_nav().filter(|_| inserted);
                        if !suppress_clamp
                            && !y_unchanged
                            && nav.is_none()
                            && s.pending_scroll_realign.is_none()
                            && let Some(ref kind) = active_kind
                        {
                            vcache.clamp_focus_to_viewport_with_card_width(
                                s,
                                kind,
                                &core.compiled_filters,
                                font_scale,
                                core.settings.post_card_width_mode,
                                core.settings.effective_post_card_max_width(),
                            );
                        }
                        (nav, s.view_mode)
                    };
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        let mut out = ChanOutcome::none();
                        let task = core.scroll_to_nav_target(
                            state.tabs,
                            topo,
                            &mut out,
                            &kind,
                            view_mode,
                            nav,
                        );
                        out.push_task(task);
                        return (Some(out), Task::none());
                    }
                }
                (None, Task::none())
            }
            ChanViewMessage::ArchiveScrolled(viewport) => {
                if let Some(id) = topo.active_tab {
                    let active_kind = ChanCore::tab_kind(topo, id);
                    let font_scale = core.settings.effective_post_font_scale();
                    let is_private = core.is_tab_private(state.tabs, topo, id);
                    let (realign_nav, view_mode) = {
                        let s = state.tabs.entry_or_default(id, is_private);
                        let vcache = self.view_caches.entry_mut(id, is_private);
                        let new_y = viewport.absolute_offset().y;
                        let new_content_h = if viewport.content.height > 0.0 {
                            viewport.content.height
                        } else {
                            vcache
                                .measured_layout_cache
                                .read()
                                .ok()
                                .map(|g| g.total_content_height)
                                .filter(|&h| h > 0.0)
                                .unwrap_or(s.content_height)
                        };
                        if s.pending_scroll_realign.is_none()
                            && s.stream.is_within_scroll_deadband(
                                new_y,
                                viewport.bounds.width,
                                viewport.bounds.height,
                                new_content_h,
                            )
                        {
                            return (None, Task::none());
                        }
                        let y_unchanged = (s.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut s.suppress_next_scroll_focus_clamp);
                        s.scroll_y = new_y;
                        s.viewport_y = viewport.bounds.y;
                        s.viewport_height = viewport.bounds.height;
                        s.viewport_width = viewport.bounds.width;
                        s.content_height = new_content_h;
                        let inserted = vcache.ensure_comment_contents_for_scroll(s);
                        let nav = s
                            .take_pending_scroll_realign_nav()
                            .filter(|_| inserted && !suppress_clamp);
                        if !suppress_clamp
                            && !y_unchanged
                            && nav.is_none()
                            && s.pending_scroll_realign.is_none()
                        {
                            let clamped_orig_idx = if let Some(records) = s.archive_threads() {
                                let q = s.search_filter.trim().to_string();
                                let full_only = s.archive_full_media_only();
                                let filtered: Vec<(usize, _)> = records
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, r)| {
                                        is_archive_record_visible_with_options(r, &q, full_only)
                                    })
                                    .map(|(i, r)| (i, r.clone()))
                                    .collect();
                                if filtered.is_empty() {
                                    None
                                } else {
                                    let vis_heights: Vec<f32> = {
                                        let guard = vcache.measured_layout_cache.read().ok();
                                        filtered
                                            .iter()
                                            .map(|(_, r)| {
                                                let k = crate::gui::components::archive_view::archive_card_cache_key(
                                                    &r.board,
                                                    r.thread_no,
                                                );
                                                guard
                                                    .as_ref()
                                                    .and_then(|g| {
                                                        g.card_heights
                                                            .get(&k)
                                                            .or_else(|| g.estimated_heights.get(&k))
                                                            .copied()
                                                    })
                                                    .unwrap_or_else(|| {
                                                        crate::gui::components::archive_view::ArchiveView::fast_archive_card_height_estimate(
                                                            r,
                                                            font_scale,
                                                        )
                                                    })
                                            })
                                            .collect()
                                    };
                                    let mut raw_bounds = Vec::with_capacity(filtered.len());
                                    let mut cursor = 12.0f32;
                                    for (vis_i, &(orig_i, _)) in filtered.iter().enumerate() {
                                        let h = vis_heights[vis_i];
                                        let top = cursor;
                                        let bottom = cursor + h;
                                        raw_bounds.push((orig_i, top, bottom));
                                        cursor = bottom + 12.0;
                                    }
                                    let raw_total_h = cursor.max(1.0);
                                    if s.stream
                                        .clamp_focus_to_viewport_bounds(&raw_bounds, raw_total_h)
                                    {
                                        Some(s.focused_idx)
                                    } else {
                                        None
                                    }
                                }
                            } else {
                                None
                            };
                            if let Some(new_orig_idx) = clamped_orig_idx {
                                s.set_focused_nested_path(None);
                                vcache.ensure_comment_content_at(s, new_orig_idx);
                            }
                        }
                        (nav, s.view_mode)
                    };
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        let mut out = ChanOutcome::none();
                        let task = core.scroll_to_nav_target(
                            state.tabs,
                            topo,
                            &mut out,
                            &kind,
                            view_mode,
                            nav,
                        );
                        out.push_task(task);
                        return (Some(out), Task::none());
                    }
                }
                (None, Task::none())
            }
            ChanViewMessage::PostStreamCommentAction {
                path,
                post_no,
                action,
            } => self.handle_post_stream_comment_interaction(
                core,
                ctx,
                state,
                topo,
                path,
                |vc, s, kind, p| vc.apply_comment_action(s, kind, p, post_no, action),
            ),
            ChanViewMessage::PostStreamCommentBodyEvent {
                path,
                post_no,
                event,
            } => self.handle_post_stream_comment_interaction(
                core,
                ctx,
                state,
                topo,
                path,
                |vc, s, kind, p| vc.apply_comment_body_event(s, kind, p, post_no, event),
            ),
            ChanViewMessage::PostStreamCommentRightClicked {
                path,
                post_no,
                point,
            } => {
                let active_id = topo.active_tab;
                let active_kind = active_id.and_then(|id| ChanCore::tab_kind(topo, id));
                if let Some(id) = active_id {
                    let is_private = core.is_tab_private(state.tabs, topo, id);
                    let path_for_core = path.clone();
                    let target_opt = {
                        let s = state.tabs.entry_or_default(id, is_private);
                        self.view_caches
                            .entry_mut(id, is_private)
                            .apply_comment_right_click(s, active_kind.as_ref(), path, post_no, point)
                    };
                    if let Some(target) = target_opt {
                        return self.dispatch_core_followup(
                            core,
                            ctx,
                            state,
                            Message::PostStream(CorePostStreamMessage::QuoteRightClickedAt {
                                path: path_for_core,
                                target,
                            }),
                        );
                    }
                }
                (None, Task::none())
            }
            ChanViewMessage::BoardCommentAction {
                path,
                post_no,
                action,
            } => self.handle_index_comment_interaction(
                core,
                state,
                topo,
                BOARD_SCROLLABLE_ID,
                |vc, s, kind| vc.apply_comment_action(s, kind, path, post_no, action),
            ),
            ChanViewMessage::BoardCommentBodyEvent {
                path,
                post_no,
                event,
            } => self.handle_index_comment_interaction(
                core,
                state,
                topo,
                BOARD_SCROLLABLE_ID,
                |vc, s, kind| vc.apply_comment_body_event(s, kind, path, post_no, event),
            ),
            ChanViewMessage::ArchiveCommentAction {
                path,
                thread_no,
                action,
            } => self.handle_index_comment_interaction(
                core,
                state,
                topo,
                ARCHIVE_SCROLLABLE_ID,
                |vc, s, kind| vc.apply_comment_action(s, kind, path, thread_no, action),
            ),
            ChanViewMessage::ArchiveCommentBodyEvent {
                path,
                thread_no,
                event,
            } => self.handle_index_comment_interaction(
                core,
                state,
                topo,
                ARCHIVE_SCROLLABLE_ID,
                |vc, s, kind| vc.apply_comment_body_event(s, kind, path, thread_no, event),
            ),
            ChanViewMessage::QuickReplyCommentEditorAction { tab_id, action } => {
                let Some(target_id) =
                    tab_id.or_else(|| ChanCore::quick_reply_target_tab_id(topo))
                else {
                    return (None, Task::none());
                };
                let is_priv = core.is_tab_private(state.tabs, topo, target_id);
                let s = state.tabs.entry_or_default(target_id, is_priv);
                self.view_caches
                    .entry_mut(target_id, is_priv)
                    .apply_draft_comment_action(s, action);
                (None, Task::none())
            }
        }
    }

    fn render_screenshot(
        &mut self,
        _core: &ChanCore,
        _tab_id: Option<TabId>,
        payload: &(dyn Any + Send + Sync),
        _snap: PluginSnapshot<'_, ChanRoute, TabSession>,
        palette: AppPalette,
    ) -> Result<RuntimeRenderedScreenshot, String> {
        let Some(core_job) = payload.downcast_ref::<ChanScreenshotJob>() else {
            return Err("Invalid screenshot payload for ChanIcedView".to_string());
        };
        let mut render_job = ScreenshotRenderJob::from_core_job(core_job);
        render_job.palette = palette;
        // Let ChanCore persist the rendered bytes in its `on_complete` callback so disk saving
        // occurs once in `ChanScreenshotJob::persist_rendered`.
        render_job.save_dest = None;
        let out = render_job.execute()?;
        Ok(RuntimeRenderedScreenshot {
            width: out.width,
            height: out.height,
            rgba: std::sync::Arc::new(out.rgba),
            png_bytes: out.png_bytes,
        })
    }

    fn offscreen_screenshot_renderer(&self) -> Option<bough_iced::OffscreenScreenshotRenderer> {
        Some(std::sync::Arc::new(|payload, private_bytes, palette| {
            let Some(core_job) = payload.downcast_ref::<ChanScreenshotJob>() else {
                return Err("Invalid screenshot payload for ChanIcedView".to_string());
            };
            let mut render_job = ScreenshotRenderJob::from_core_job(core_job);
            let job_empty = render_job
                .client
                .private_bytes()
                .read()
                .map_or(true, |g| g.is_empty());
            let fb_nonempty = private_bytes.read().is_ok_and(|g| !g.is_empty());
            if job_empty && fb_nonempty {
                render_job.client.bind_private_bytes(private_bytes.clone());
            }
            render_job.palette = palette;
            render_job.save_dest = None;
            let out = render_job.execute()?;
            Ok(RuntimeRenderedScreenshot {
                width: out.width,
                height: out.height,
                rgba: std::sync::Arc::new(out.rgba),
                png_bytes: out.png_bytes,
            })
        }))
    }

    fn visual_subscription(
        &self,
        _core: &ChanCore,
        snap: PluginSnapshot<'_, ChanRoute, TabSession>,
    ) -> Subscription<ChanIcedEvent> {
        let mut subs = Vec::new();

        let has_expanded_gifs = snap.tabs.iter_live().any(|(_, state)| {
            let expanded_paths = state.expanded_media_paths();
            if expanded_paths.is_empty() {
                return false;
            }
            let has_thread_gif = if let Some(thread) = state.thread_data() {
                thread.posts.iter().any(|p| {
                    expanded_paths.iter().any(|path| path.last() == Some(&p.no))
                        && p.ext
                            .as_deref()
                            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"))
                })
            } else {
                false
            };
            let has_merged_gif = state.merged_posts().iter().any(|item| {
                expanded_paths
                    .iter()
                    .any(|path| path.last() == Some(&item.post.no))
                    && item
                        .post
                        .ext
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case(".gif"))
            });
            has_thread_gif || has_merged_gif
        });
        if has_expanded_gifs {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(40))
                    .map(|_| ViewEvent::View(ChanViewMessage::AnimationTick)),
            );
        }

        if snap
            .tabs
            .iter_live()
            .any(|(_, s)| s.has_pending_frame_request())
        {
            subs.push(
                iced::window::frames()
                    .map(|_| ViewEvent::View(ChanViewMessage::ProcessPendingFrameLifecycle)),
            );
        }

        let has_active_captcha_timer = snap.open_panels.iter().any(|p| {
            p.panel_key == QUICK_REPLY_PANEL_KEY
                && p.tab_id
                    .and_then(|id| snap.tab(id))
                    .is_some_and(|s| s.draft.is_open && s.draft.captcha_challenge.is_some())
        });
        if has_active_captcha_timer {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| ViewEvent::View(ChanViewMessage::AnimationTick)),
            );
        }

        Subscription::batch(subs)
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.view_caches.on_tab_stashed(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.view_caches.on_tab_closed(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.view_caches.on_tab_reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.view_caches.on_prune_closed(retained_live_or_closed_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.view_caches.on_all_private_closed();
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use bough_core::{RouteMeta, ShellTabKind, TabModifyOp, TestSandbox};
    use bough_iced::{
        BrowserShell, PluginRoute, ShellProfile, ViewRouter, unimplemented_route_placeholder,
    };
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;
    use iced::advanced::Widget as _;
    use iced::widget::text;
    use iced::{Size, Widget as _};

    #[derive(Default)]
    struct MinimalThreadOnlyChanView;

    impl PluginView<ChanCore> for MinimalThreadOnlyChanView {
        type ViewMessage = ();

        fn view<'a>(
            &'a self,
            core: &'a ChanCore,
            tab_id: TabId,
            route: &ChanRoute,
            snap: PluginSnapshot<'a, ChanRoute, TabSession>,
            ctx: PluginViewContext<'a>,
        ) -> Element<'a, ViewEvent<Message, ()>> {
            match route {
                ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                } => {
                    let count = snap
                        .tab(tab_id)
                        .and_then(|s| s.thread_data())
                        .map_or(0, |t| t.posts.len());
                    text(format!("Minimal /{board_code}/{thread_no} ({count} posts)"))
                        .color(ctx.palette.text_primary)
                        .boxed()
                }
                other => {
                    let meta = core.route_meta(other);
                    unimplemented_route_placeholder(&meta, &ctx.palette)
                }
            }
        }
    }

    #[tokio::test]
    async fn test_minimal_plugin_view_for_chan_core_incremental_porting_and_fallbacks() {
        use bough_core::ContainerViewMode;
        use crate::core::QuickReplyMessage;
        use crate::model::api::Thread;
        use crate::model::api::post::Post;

        let sandbox = TestSandbox::new("minimal_chan_view_porting");
        let profile = ShellProfile::sandboxed("chan-min", "Chan Min", false, &sandbox);
        let thread_route = ChanRoute::Thread {
            board_code: "g".to_string(),
            thread_no: 110203754,
            title: "Minimal Thread".to_string(),
            site: "4chan".to_string(),
        };
        let router = ViewRouter::new()
            .with_core_and_view(ChanCore::new_plugin(), MinimalThreadOnlyChanView)
            .with_initial_typed_tab::<ChanCore>(CHAN_PLUGIN_ID, None, &thread_route);
        let (mut shell, _) = BrowserShell::new(profile, router);
        let thread_tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("initial thread tab");

        let _ = shell.send_plugin_message::<ChanCore>(
            CHAN_PLUGIN_ID,
            Message::ThreadLoaded {
                tab_id: thread_tid,
                result: Ok(Thread {
                    posts: vec![
                        Post {
                            no: 110203754,
                            resto: 0,
                            sub: Some("Minimal Subject".to_string()),
                            com: Some("OP body for minimal view".to_string()),
                            time: 1_700_000_000,
                            name: "Anonymous".to_string(),
                            ..Default::default()
                        },
                        Post {
                            no: 110203755,
                            resto: 110203754,
                            com: Some("Reply body for unified feed fallback".to_string()),
                            time: 1_700_000_010,
                            name: "Anonymous".to_string(),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                }),
            },
        );

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("tiny-skia");
        let limits = Limits::new(Size::ZERO, Size::new(1024.0, 768.0));

        // 1. Ported Thread route renders cleanly
        {
            let mut el = shell.view();
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
        }

        // 2. view_panel fallback (`None`) when QuickReply opens on Thread tab
        let _ = shell.send_plugin_message::<ChanCore>(
            CHAN_PLUGIN_ID,
            Message::QuickReply(QuickReplyMessage::Open),
        );
        assert!(shell.is_tab_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, thread_tid));
        {
            let mut el = shell.view();
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
        }

        // 3. render_screenshot fallback (`Err`) handled cleanly by ChanCore
        let job = {
            let (core, tabs, ws) = shell
                .plugin_with_tabs_and_workspace_mut::<ChanCore>(CHAN_PLUGIN_ID)
                .expect("chan core+tabs");
            let topo = bough_runtime::PluginTopology::new(
                ws,
                CHAN_PLUGIN_ID,
                Some(thread_tid),
                &[],
            );
            crate::core::ChanScreenshotJob::from_tab_session(
                core,
                tabs,
                topo,
                thread_tid,
                crate::model::session::ScreenshotScope::EntireThread,
            )
            .expect("build screenshot job")
        };
        let _ = shell.send_plugin_message::<ChanCore>(
            CHAN_PLUGIN_ID,
            Message::ExecuteScreenshotCapture(Box::new(job)),
        );
        let shot_status = shell
            .plugin_tabs::<ChanCore>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread_tid))
            .and_then(|s| s.screenshot_status.clone())
            .unwrap_or_default();
        assert!(
            shot_status.contains("Screenshot rasterizer not implemented"),
            "Expected clean capability diagnostic in screenshot_status, got: {shot_status}"
        );

        // 4. Unported Board, Catalog, and Archive routes render unimplemented_route_placeholder without panicking
        for unported in [
            ChanRoute::Board {
                board_code: "g".to_string(),
                page: 1,
                site: "4chan".to_string(),
            },
            ChanRoute::Catalog {
                board_code: "g".to_string(),
                site: "4chan".to_string(),
            },
            ChanRoute::Archive {
                board_code: Some("g".to_string()),
            },
        ] {
            let meta = bough_iced::PluginRouteMeta {
                canonical_uri: unported.canonical_uri(),
                default_title: unported.default_title(),
                icon: unported.default_icon().to_string(),
                display_type: unported.display_type().to_string(),
            };
            let encoded =
                PluginRoute::from_typed(CHAN_PLUGIN_ID, meta, &unported).expect("encode");
            let _ = shell.modify_focused_tab(TabModifyOp::AddTab {
                parent_id: None,
                title: unported.default_title(),
                kind: ShellTabKind::View(encoded),
                force_private: false,
                select: true,
            });
            let mut el = shell.view();
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
        }

        // 5. Non-empty homogeneous ChanCore Container under MinimalThreadOnlyChanView (omitting `view_container`)
        //    must NOT advertise `PluginMerged`, and must resolve to `UnifiedFeed` in `Auto` mode!
        let (Some(cont_tid), _) = shell.modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "Homogeneous Chan Folder".to_string(),
            select: false,
        }) else {
            panic!("expected container tab");
        };
        let child_meta = bough_iced::PluginRouteMeta {
            canonical_uri: thread_route.canonical_uri(),
            default_title: thread_route.default_title(),
            icon: thread_route.default_icon().to_string(),
            display_type: thread_route.display_type().to_string(),
        };
        let encoded_thread =
            PluginRoute::from_typed(CHAN_PLUGIN_ID, child_meta, &thread_route).expect("encode");
        let (Some(child_tid), _) = shell.modify_focused_tab(TabModifyOp::AddTab {
            parent_id: Some(cont_tid),
            title: "/g/ - #110203754".to_string(),
            kind: ShellTabKind::View(encoded_thread),
            force_private: false,
            select: true,
        }) else {
            panic!("expected child thread tab");
        };
        let _ = shell.send_plugin_message::<ChanCore>(
            CHAN_PLUGIN_ID,
            Message::ThreadLoaded {
                tab_id: child_tid,
                result: Ok(Thread {
                    posts: vec![Post {
                        no: 110203754,
                        resto: 0,
                        sub: Some("Child Thread".to_string()),
                        com: Some("Child OP projected into UnifiedFeed".to_string()),
                        time: 1_700_000_000,
                        name: "Anonymous".to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            },
        );
        let _ = shell.modify_focused_tab(TabModifyOp::Select(cont_tid));

        assert!(
            shell
                .router()
                .homogeneous_container_plugin(
                    shell.focused_tree().expect("tree"),
                    cont_tid,
                    shell.settings(),
                    false,
                )
                .is_none(),
            "MinimalThreadOnlyChanView omits view_container so homogeneous_container_plugin must be None"
        );
        assert_eq!(
            shell.effective_container_view_mode(cont_tid),
            Some(ContainerViewMode::UnifiedFeed),
            "Homogeneous ChanCore container under MinimalThreadOnlyChanView must fall back to UnifiedFeed in Auto mode"
        );
        {
            let mut el = shell.view();
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
        }
    }

    #[test]
    fn test_drain_view_hints_defers_sync_gif_until_sync_before_view_provides_real_media_cache() {
        let core = ChanCore::new_plugin();
        let tabs = PluginTabStore::new();
        let mut view = ChanIcedView::new();
        let gif_key = bough_core::MediaKey::Ephemeral("https://example.invalid/anim.gif".into());
        core.push_view_hint(ViewSyncHint::SyncGif(gif_key));

        // `on_init` / `on_settings_changed` pass `None` and must retain `SyncGif` instead of dropping it into a dummy MediaCache
        view.on_init(&core, &tabs);
        assert_eq!(core.view_hints_len(), 1);

        // `sync_before_view` drains `SyncGif` into the real `MediaCache`
        let mut real_media = MediaCache::new();
        view.sync_before_view(&core, &tabs, &mut real_media);
        assert_eq!(core.view_hints_len(), 0);
    }
}
