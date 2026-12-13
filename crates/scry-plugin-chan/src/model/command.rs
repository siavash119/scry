use crate::model::tab::TabId;
pub use scry_core::{
    DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput, KeybindChord,
    extract_candidate_chords, is_editing_chord_blocked_in_input,
};
use scry_core::{
    KeybindScope, STREAM_ACTION_ACTIVATE, STREAM_ACTION_ALIGN_BOTTOM, STREAM_ACTION_ALIGN_TOP,
    STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA, STREAM_ACTION_ATTACH_COMPOSER, STREAM_ACTION_BOTTOM,
    STREAM_ACTION_CLEAR_SELECTION, STREAM_ACTION_CLOSE_NESTED, STREAM_ACTION_COPY_MEDIA,
    STREAM_ACTION_COPY_TEXT, STREAM_ACTION_COPY_URL, STREAM_ACTION_DELETE_POST,
    STREAM_ACTION_FOCUS_FILTER, STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD,
    STREAM_ACTION_JUMP_TO_NESTED_POST, STREAM_ACTION_NEST_CHILD, STREAM_ACTION_NEST_EXPAND_SUBTREE,
    STREAM_ACTION_NEST_PARENT, STREAM_ACTION_NEST_ROOT,
    STREAM_ACTION_NEXT, STREAM_ACTION_NEXT_ATTACHMENT, STREAM_ACTION_NEXT_NESTED,
    STREAM_ACTION_OPEN_BACKGROUND, STREAM_ACTION_OPEN_COMPOSER, STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
    STREAM_ACTION_OPEN_FILE_EXPLORER, STREAM_ACTION_OPEN_IN_BROWSER, STREAM_ACTION_OPEN_LIGHTBOX,
    STREAM_ACTION_OPEN_PRIVATE,
    STREAM_ACTION_OPEN_PRIVATE_BACKGROUND, STREAM_ACTION_PAGE_DOWN, STREAM_ACTION_PAGE_UP,
    STREAM_ACTION_PASTE_COMPOSER, STREAM_ACTION_PREV, STREAM_ACTION_PREV_ATTACHMENT,
    STREAM_ACTION_PREV_NESTED, STREAM_ACTION_REFRESH, STREAM_ACTION_REPLY_POST,
    STREAM_ACTION_SAVE_FOCUSED_MEDIA, STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS,
    STREAM_ACTION_SCREENSHOT_SAVE_AS, STREAM_ACTION_SCREENSHOT_SELECTED,
    STREAM_ACTION_SCREENSHOT_STREAM, STREAM_ACTION_SCROLL_DOWN, STREAM_ACTION_SCROLL_UP,
    STREAM_ACTION_SUBMIT_COMPOSER, STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
    STREAM_ACTION_TOGGLE_ARCHIVE_THREAD, STREAM_ACTION_TOGGLE_AUTO_REFRESH,
    STREAM_ACTION_TOGGLE_INLINE_EXPAND, STREAM_ACTION_TOGGLE_MEDIA_ONLY,
    STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND, STREAM_ACTION_TOGGLE_POST_NESTING,
    STREAM_ACTION_TOGGLE_SELECTED_ONLY, STREAM_ACTION_TOGGLE_SELECTION,
    STREAM_ACTION_TOGGLE_ROOT_NESTING, STREAM_ACTION_TOP, STREAM_ACTION_ZOOM_MEDIA,
    deduplicate_keybind_sequences,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Grouping of `ChanPlugin`-unique [`ChanCommand`] items for UI presentation in the Keybindings settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeybindSection {
    pub title: &'static str,
    pub commands: &'static [ChanCommand],
}

/// Domain commands executed by `ChanPlugin` (spanning both universal `SharedKeybind` actions routed via
/// `PluginEvent::KeybindAction` and imageboard-specific `Tab` / `QuickReply` `PanelKeybind` actions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChanCommand {
    NavigateNext,
    NavigatePrev,
    NavigateTop,
    NavigateBottom,
    ScrollSelectedToTop,
    ScrollSelectedToBottom,
    OpenSelected,
    OpenThreadBackground,
    OpenThreadPrivate,
    OpenThreadPrivateBackground,
    OpenImageExternal,
    OpenInBrowser,
    OpenFileExplorer,
    ToggleImagesOnly,
    ToggleGallery,
    ToggleSelectedOnly,
    ToggleCatalog,
    RefreshView,
    RefreshAllThreads,
    ToggleInlineExpand,
    TogglePostAttachmentsExpand,
    ToggleAllInlineExpand,
    ToggleMediaZoom,
    OpenLightbox,
    NavigateNextAttachment,
    NavigatePrevAttachment,
    ToggleVideoPlayback,
    ToggleVideoMute,
    NextPage,
    PrevPage,
    ToggleAutoUpdate,
    TogglePostNesting,
    NavigateNextNested,
    NavigatePrevNested,
    ToggleRootNesting,
    CloseFocusedNestedPost,
    JumpToFocusedNestedPost,
    NestParent,
    NestChild,
    NestRoot,
    NestExpandSubtree,
    JumpBackward,
    JumpForward,
    ScrollViewUp,
    ScrollViewDown,
    ScrollViewPageUp,
    ScrollViewPageDown,
    FocusFilterInput,
    ScrollPostBodyBottom,
    CycleCatalogSort,
    ToggleCatalogNavigationMode,
    CopyPostText,
    CopyPostMedia,
    CopyPostUrl,
    QuoteSelectedPost,
    OpenQuickReply,
    ToggleQuickReply,
    TogglePostPreview,
    LoadCaptcha,
    ToggleCaptchaFocus,
    SubmitPost,
    PasteComposerClipboard,
    AttachComposerFile,
    QrToggleSage,
    QrToggleSpoiler,
    QrToggleRandomizeFilename,
    QrTogglePin,
    QrToggleDetach,
    DeleteSelectedPost,
    TogglePostYou,
    NavigateNextYouReply,
    NavigatePrevYouReply,
    TogglePosterIdHighlight,
    TogglePosterIdFilter,
    NavigateNextPosterId,
    NavigatePrevPosterId,
    JumpToNewPosts,
    TogglePostSelection,
    ClearPostSelection,
    ScreenshotSelectedPosts,
    ScreenshotThread,
    ScreenshotSaveAs,
    ToggleArchiveThread,
    ArchiveThreadFullMedia,
    SaveFocusedMedia,
    SaveFocusedMediaAs,
}

impl ChanCommand {
    pub const KEYBIND_SECTIONS: &'static [KeybindSection] = &[
        KeybindSection {
            title: "Post & Thread Navigation",
            commands: &[
                ChanCommand::JumpToNewPosts,
                ChanCommand::NextPage,
                ChanCommand::PrevPage,
                ChanCommand::NavigateNextYouReply,
                ChanCommand::NavigatePrevYouReply,
                ChanCommand::TogglePosterIdHighlight,
                ChanCommand::TogglePosterIdFilter,
                ChanCommand::NavigateNextPosterId,
                ChanCommand::NavigatePrevPosterId,
            ],
        },
        KeybindSection {
            title: "View Modes, Media & Appearance",
            commands: &[
                ChanCommand::ToggleCatalog,
                ChanCommand::CycleCatalogSort,
                ChanCommand::ToggleCatalogNavigationMode,
                ChanCommand::ToggleGallery,
                ChanCommand::ToggleVideoPlayback,
                ChanCommand::ToggleVideoMute,
            ],
        },
        KeybindSection {
            title: "Posting & (You)",
            commands: &[ChanCommand::ToggleQuickReply, ChanCommand::TogglePostYou],
        },
        KeybindSection {
            title: "Quick Reply Panel",
            commands: &[
                ChanCommand::TogglePostPreview,
                ChanCommand::LoadCaptcha,
                ChanCommand::ToggleCaptchaFocus,
                ChanCommand::QrToggleSage,
                ChanCommand::QrToggleSpoiler,
                ChanCommand::QrToggleRandomizeFilename,
                ChanCommand::QrTogglePin,
                ChanCommand::QrToggleDetach,
            ],
        },
        KeybindSection {
            title: "Filter & Refresh",
            commands: &[
                ChanCommand::RefreshAllThreads,
                ChanCommand::ScrollPostBodyBottom,
            ],
        },
    ];

    pub fn all() -> &'static [ChanCommand] {
        &[
            ChanCommand::NavigateNext,
            ChanCommand::NavigatePrev,
            ChanCommand::NavigateTop,
            ChanCommand::NavigateBottom,
            ChanCommand::ScrollSelectedToTop,
            ChanCommand::ScrollSelectedToBottom,
            ChanCommand::OpenSelected,
            ChanCommand::OpenThreadBackground,
            ChanCommand::OpenThreadPrivate,
            ChanCommand::OpenThreadPrivateBackground,
            ChanCommand::OpenImageExternal,
            ChanCommand::OpenInBrowser,
            ChanCommand::OpenFileExplorer,
            ChanCommand::ToggleImagesOnly,
            ChanCommand::ToggleGallery,
            ChanCommand::ToggleSelectedOnly,
            ChanCommand::ToggleCatalog,
            ChanCommand::RefreshView,
            ChanCommand::RefreshAllThreads,
            ChanCommand::ToggleInlineExpand,
            ChanCommand::TogglePostAttachmentsExpand,
            ChanCommand::ToggleAllInlineExpand,
            ChanCommand::ToggleMediaZoom,
            ChanCommand::OpenLightbox,
            ChanCommand::NavigateNextAttachment,
            ChanCommand::NavigatePrevAttachment,
            ChanCommand::ToggleVideoPlayback,
            ChanCommand::ToggleVideoMute,
            ChanCommand::NextPage,
            ChanCommand::PrevPage,
            ChanCommand::ToggleAutoUpdate,
            ChanCommand::TogglePostNesting,
            ChanCommand::NavigateNextNested,
            ChanCommand::NavigatePrevNested,
            ChanCommand::ToggleRootNesting,
            ChanCommand::CloseFocusedNestedPost,
            ChanCommand::JumpToFocusedNestedPost,
            ChanCommand::NestParent,
            ChanCommand::NestChild,
            ChanCommand::NestRoot,
            ChanCommand::NestExpandSubtree,
            ChanCommand::JumpBackward,
            ChanCommand::JumpForward,
            ChanCommand::ScrollViewUp,
            ChanCommand::ScrollViewDown,
            ChanCommand::ScrollViewPageUp,
            ChanCommand::ScrollViewPageDown,
            ChanCommand::FocusFilterInput,
            ChanCommand::ScrollPostBodyBottom,
            ChanCommand::CycleCatalogSort,
            ChanCommand::ToggleCatalogNavigationMode,
            ChanCommand::CopyPostText,
            ChanCommand::CopyPostMedia,
            ChanCommand::CopyPostUrl,
            ChanCommand::QuoteSelectedPost,
            ChanCommand::OpenQuickReply,
            ChanCommand::ToggleQuickReply,
            ChanCommand::TogglePostPreview,
            ChanCommand::LoadCaptcha,
            ChanCommand::ToggleCaptchaFocus,
            ChanCommand::SubmitPost,
            ChanCommand::PasteComposerClipboard,
            ChanCommand::AttachComposerFile,
            ChanCommand::QrToggleSage,
            ChanCommand::QrToggleSpoiler,
            ChanCommand::QrToggleRandomizeFilename,
            ChanCommand::QrTogglePin,
            ChanCommand::QrToggleDetach,
            ChanCommand::DeleteSelectedPost,
            ChanCommand::TogglePostYou,
            ChanCommand::NavigateNextYouReply,
            ChanCommand::NavigatePrevYouReply,
            ChanCommand::TogglePosterIdHighlight,
            ChanCommand::TogglePosterIdFilter,
            ChanCommand::NavigateNextPosterId,
            ChanCommand::NavigatePrevPosterId,
            ChanCommand::JumpToNewPosts,
            ChanCommand::TogglePostSelection,
            ChanCommand::ClearPostSelection,
            ChanCommand::ScreenshotSelectedPosts,
            ChanCommand::ScreenshotThread,
            ChanCommand::ScreenshotSaveAs,
            ChanCommand::ToggleArchiveThread,
            ChanCommand::ArchiveThreadFullMedia,
            ChanCommand::SaveFocusedMedia,
            ChanCommand::SaveFocusedMediaAs,
        ]
    }

    /// Returns `true` when this command is owned by `ShellSettings::stream_keybinds` (`SharedKeybind`)
    /// rather than `ChanPlugin`'s own per-plugin keybind table.
    pub fn is_shared_stream_command(self) -> bool {
        matches!(
            self,
            ChanCommand::NavigateNext
                | ChanCommand::NavigatePrev
                | ChanCommand::NavigateTop
                | ChanCommand::NavigateBottom
                | ChanCommand::ScrollSelectedToTop
                | ChanCommand::ScrollSelectedToBottom
                | ChanCommand::ScrollViewUp
                | ChanCommand::ScrollViewDown
                | ChanCommand::ScrollViewPageUp
                | ChanCommand::ScrollViewPageDown
                | ChanCommand::JumpBackward
                | ChanCommand::JumpForward
                | ChanCommand::TogglePostNesting
                | ChanCommand::ToggleRootNesting
                | ChanCommand::NavigateNextNested
                | ChanCommand::NavigatePrevNested
                | ChanCommand::CloseFocusedNestedPost
                | ChanCommand::JumpToFocusedNestedPost
                | ChanCommand::NestParent
                | ChanCommand::NestChild
                | ChanCommand::NestRoot
                | ChanCommand::NestExpandSubtree
                | ChanCommand::OpenSelected
                | ChanCommand::OpenThreadBackground
                | ChanCommand::OpenThreadPrivate
                | ChanCommand::OpenThreadPrivateBackground
                | ChanCommand::ToggleInlineExpand
                | ChanCommand::TogglePostAttachmentsExpand
                | ChanCommand::ToggleAllInlineExpand
                | ChanCommand::ToggleMediaZoom
                | ChanCommand::OpenLightbox
                | ChanCommand::NavigatePrevAttachment
                | ChanCommand::NavigateNextAttachment
                | ChanCommand::OpenImageExternal
                | ChanCommand::OpenInBrowser
                | ChanCommand::OpenFileExplorer
                | ChanCommand::RefreshView
                | ChanCommand::ToggleAutoUpdate
                | ChanCommand::ToggleImagesOnly
                | ChanCommand::CopyPostText
                | ChanCommand::CopyPostMedia
                | ChanCommand::CopyPostUrl
                | ChanCommand::FocusFilterInput
                | ChanCommand::DeleteSelectedPost
                | ChanCommand::TogglePostSelection
                | ChanCommand::ClearPostSelection
                | ChanCommand::ToggleSelectedOnly
                | ChanCommand::ScreenshotSelectedPosts
                | ChanCommand::ScreenshotThread
                | ChanCommand::ScreenshotSaveAs
                | ChanCommand::ToggleArchiveThread
                | ChanCommand::ArchiveThreadFullMedia
                | ChanCommand::SaveFocusedMedia
                | ChanCommand::SaveFocusedMediaAs
                | ChanCommand::OpenQuickReply
                | ChanCommand::QuoteSelectedPost
                | ChanCommand::SubmitPost
                | ChanCommand::PasteComposerClipboard
                | ChanCommand::AttachComposerFile
        )
    }

    pub fn keybind_scope(self, quick_reply_panel_key: &str) -> KeybindScope {
        match self {
            ChanCommand::TogglePostPreview
            | ChanCommand::LoadCaptcha
            | ChanCommand::ToggleCaptchaFocus
            | ChanCommand::QrToggleSage
            | ChanCommand::QrToggleSpoiler
            | ChanCommand::QrToggleRandomizeFilename
            | ChanCommand::QrTogglePin
            | ChanCommand::QrToggleDetach => KeybindScope::Panel(quick_reply_panel_key.to_string()),
            ChanCommand::SubmitPost
            | ChanCommand::PasteComposerClipboard
            | ChanCommand::AttachComposerFile => KeybindScope::AnyOpenPanel,
            _ => KeybindScope::Tab,
        }
    }

    /// Maps canonical domain-neutral stream commands onto [`scry_core::StreamCommand`].
    pub const fn as_stream_command(self) -> Option<scry_core::StreamCommand> {
        match self {
            ChanCommand::NavigateNext => Some(scry_core::StreamCommand::Next),
            ChanCommand::NavigatePrev => Some(scry_core::StreamCommand::Prev),
            ChanCommand::NavigateTop => Some(scry_core::StreamCommand::Top),
            ChanCommand::NavigateBottom => Some(scry_core::StreamCommand::Bottom),
            ChanCommand::ScrollSelectedToTop => Some(scry_core::StreamCommand::AlignTop),
            ChanCommand::ScrollSelectedToBottom => Some(scry_core::StreamCommand::AlignBottom),
            ChanCommand::ScrollViewUp => Some(scry_core::StreamCommand::ScrollUp),
            ChanCommand::ScrollViewDown => Some(scry_core::StreamCommand::ScrollDown),
            ChanCommand::ScrollViewPageUp => Some(scry_core::StreamCommand::PageUp),
            ChanCommand::ScrollViewPageDown => Some(scry_core::StreamCommand::PageDown),
            ChanCommand::JumpBackward => Some(scry_core::StreamCommand::JumpBack),
            ChanCommand::JumpForward => Some(scry_core::StreamCommand::JumpForward),
            ChanCommand::TogglePostSelection => Some(scry_core::StreamCommand::ToggleSelection),
            ChanCommand::ClearPostSelection => Some(scry_core::StreamCommand::ClearSelection),
            ChanCommand::ToggleSelectedOnly => Some(scry_core::StreamCommand::ToggleSelectedOnly),
            _ => None,
        }
    }

    pub fn action_name(&self) -> &'static str {
        match self {
            ChanCommand::NavigateNext => STREAM_ACTION_NEXT,
            ChanCommand::NavigatePrev => STREAM_ACTION_PREV,
            ChanCommand::NavigateTop => STREAM_ACTION_TOP,
            ChanCommand::NavigateBottom => STREAM_ACTION_BOTTOM,
            ChanCommand::ScrollSelectedToTop => STREAM_ACTION_ALIGN_TOP,
            ChanCommand::ScrollSelectedToBottom => STREAM_ACTION_ALIGN_BOTTOM,
            ChanCommand::OpenSelected => STREAM_ACTION_ACTIVATE,
            ChanCommand::OpenThreadBackground => STREAM_ACTION_OPEN_BACKGROUND,
            ChanCommand::OpenThreadPrivate => STREAM_ACTION_OPEN_PRIVATE,
            ChanCommand::OpenThreadPrivateBackground => STREAM_ACTION_OPEN_PRIVATE_BACKGROUND,
            ChanCommand::OpenImageExternal => STREAM_ACTION_OPEN_EXTERNAL_MEDIA,
            ChanCommand::OpenInBrowser => STREAM_ACTION_OPEN_IN_BROWSER,
            ChanCommand::OpenFileExplorer => STREAM_ACTION_OPEN_FILE_EXPLORER,
            ChanCommand::ToggleImagesOnly => STREAM_ACTION_TOGGLE_MEDIA_ONLY,
            ChanCommand::ToggleGallery => "toggle_gallery",
            ChanCommand::ToggleSelectedOnly => STREAM_ACTION_TOGGLE_SELECTED_ONLY,
            ChanCommand::ToggleCatalog => "toggle_catalog",
            ChanCommand::RefreshView => STREAM_ACTION_REFRESH,
            ChanCommand::RefreshAllThreads => "refresh_all_threads",
            ChanCommand::ToggleInlineExpand => STREAM_ACTION_TOGGLE_INLINE_EXPAND,
            ChanCommand::TogglePostAttachmentsExpand => STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
            ChanCommand::ToggleAllInlineExpand => STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
            ChanCommand::ToggleMediaZoom => STREAM_ACTION_ZOOM_MEDIA,
            ChanCommand::OpenLightbox => STREAM_ACTION_OPEN_LIGHTBOX,
            ChanCommand::NavigateNextAttachment => STREAM_ACTION_NEXT_ATTACHMENT,
            ChanCommand::NavigatePrevAttachment => STREAM_ACTION_PREV_ATTACHMENT,
            ChanCommand::ToggleVideoPlayback => "toggle_video_playback",
            ChanCommand::ToggleVideoMute => "toggle_video_mute",
            ChanCommand::NextPage => "next_page",
            ChanCommand::PrevPage => "prev_page",
            ChanCommand::ToggleAutoUpdate => STREAM_ACTION_TOGGLE_AUTO_REFRESH,
            ChanCommand::TogglePostNesting => STREAM_ACTION_TOGGLE_POST_NESTING,
            ChanCommand::NavigateNextNested => STREAM_ACTION_NEXT_NESTED,
            ChanCommand::NavigatePrevNested => STREAM_ACTION_PREV_NESTED,
            ChanCommand::ToggleRootNesting => STREAM_ACTION_TOGGLE_ROOT_NESTING,
            ChanCommand::CloseFocusedNestedPost => STREAM_ACTION_CLOSE_NESTED,
            ChanCommand::JumpToFocusedNestedPost => STREAM_ACTION_JUMP_TO_NESTED_POST,
            ChanCommand::NestParent => STREAM_ACTION_NEST_PARENT,
            ChanCommand::NestChild => STREAM_ACTION_NEST_CHILD,
            ChanCommand::NestRoot => STREAM_ACTION_NEST_ROOT,
            ChanCommand::NestExpandSubtree => STREAM_ACTION_NEST_EXPAND_SUBTREE,
            ChanCommand::JumpBackward => STREAM_ACTION_JUMP_BACK,
            ChanCommand::JumpForward => STREAM_ACTION_JUMP_FORWARD,
            ChanCommand::ScrollViewUp => STREAM_ACTION_SCROLL_UP,
            ChanCommand::ScrollViewDown => STREAM_ACTION_SCROLL_DOWN,
            ChanCommand::ScrollViewPageUp => STREAM_ACTION_PAGE_UP,
            ChanCommand::ScrollViewPageDown => STREAM_ACTION_PAGE_DOWN,
            ChanCommand::FocusFilterInput => STREAM_ACTION_FOCUS_FILTER,
            ChanCommand::ScrollPostBodyBottom => "scroll_post_body_bottom",
            ChanCommand::CycleCatalogSort => "cycle_catalog_sort",
            ChanCommand::ToggleCatalogNavigationMode => "toggle_catalog_navigation_mode",
            ChanCommand::CopyPostText => STREAM_ACTION_COPY_TEXT,
            ChanCommand::CopyPostMedia => STREAM_ACTION_COPY_MEDIA,
            ChanCommand::CopyPostUrl => STREAM_ACTION_COPY_URL,
            ChanCommand::QuoteSelectedPost => STREAM_ACTION_REPLY_POST,
            ChanCommand::OpenQuickReply => STREAM_ACTION_OPEN_COMPOSER,
            ChanCommand::ToggleQuickReply => "toggle_quick_reply",
            ChanCommand::TogglePostPreview => "toggle_post_preview",
            ChanCommand::LoadCaptcha => "load_captcha",
            ChanCommand::ToggleCaptchaFocus => "toggle_captcha_focus",
            ChanCommand::SubmitPost => STREAM_ACTION_SUBMIT_COMPOSER,
            ChanCommand::PasteComposerClipboard => STREAM_ACTION_PASTE_COMPOSER,
            ChanCommand::AttachComposerFile => STREAM_ACTION_ATTACH_COMPOSER,
            ChanCommand::QrToggleSage => "qr_toggle_sage",
            ChanCommand::QrToggleSpoiler => "qr_toggle_spoiler",
            ChanCommand::QrToggleRandomizeFilename => "qr_toggle_randomize_filename",
            ChanCommand::QrTogglePin => "qr_toggle_pin",
            ChanCommand::QrToggleDetach => "qr_toggle_detach",
            ChanCommand::DeleteSelectedPost => STREAM_ACTION_DELETE_POST,
            ChanCommand::TogglePostYou => "toggle_post_you",
            ChanCommand::NavigateNextYouReply => "navigate_next_you_reply",
            ChanCommand::NavigatePrevYouReply => "navigate_prev_you_reply",
            ChanCommand::TogglePosterIdHighlight => "toggle_poster_id_highlight",
            ChanCommand::TogglePosterIdFilter => "toggle_poster_id_filter",
            ChanCommand::NavigateNextPosterId => "navigate_next_poster_id",
            ChanCommand::NavigatePrevPosterId => "navigate_prev_poster_id",
            ChanCommand::JumpToNewPosts => "jump_to_new_posts",
            ChanCommand::TogglePostSelection => STREAM_ACTION_TOGGLE_SELECTION,
            ChanCommand::ClearPostSelection => STREAM_ACTION_CLEAR_SELECTION,
            ChanCommand::ScreenshotSelectedPosts => STREAM_ACTION_SCREENSHOT_SELECTED,
            ChanCommand::ScreenshotThread => STREAM_ACTION_SCREENSHOT_STREAM,
            ChanCommand::ScreenshotSaveAs => STREAM_ACTION_SCREENSHOT_SAVE_AS,
            ChanCommand::ToggleArchiveThread => STREAM_ACTION_TOGGLE_ARCHIVE_THREAD,
            ChanCommand::ArchiveThreadFullMedia => STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA,
            ChanCommand::SaveFocusedMedia => STREAM_ACTION_SAVE_FOCUSED_MEDIA,
            ChanCommand::SaveFocusedMediaAs => STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ChanCommand::NavigateNext => "Next Item",
            ChanCommand::NavigatePrev => "Previous Item",
            ChanCommand::NavigateTop => "Jump to Top",
            ChanCommand::NavigateBottom => "Jump to Bottom",
            ChanCommand::ScrollSelectedToTop => "Align Focused Item to Top",
            ChanCommand::ScrollSelectedToBottom => "Align Focused Item to Bottom",
            ChanCommand::OpenSelected => "Open Focused Item",
            ChanCommand::OpenThreadBackground => "Open Focused Item in Background",
            ChanCommand::OpenThreadPrivate => "Open Focused Item in Private Tab",
            ChanCommand::OpenThreadPrivateBackground => {
                "Open Focused Item in Private Tab (Background)"
            }
            ChanCommand::OpenImageExternal => "Open Media in External Player / Viewer",
            ChanCommand::OpenInBrowser => "Open in External Web Browser",
            ChanCommand::OpenFileExplorer => "Open Archive Folder in File Manager",
            ChanCommand::ToggleImagesOnly => "Toggle Media-Only Filter",
            ChanCommand::ToggleGallery => "Toggle Gallery Mode",
            ChanCommand::ToggleSelectedOnly => "Toggle Selected Cards Filter",
            ChanCommand::ToggleCatalog => "Toggle Board Index / Catalog",
            ChanCommand::RefreshView => "Refresh Stream",
            ChanCommand::RefreshAllThreads => "Refresh All Threads",
            ChanCommand::ToggleInlineExpand => "Expand Focused Media",
            ChanCommand::TogglePostAttachmentsExpand => "Expand All Post Media",
            ChanCommand::ToggleAllInlineExpand => "Expand All Stream Media",
            ChanCommand::ToggleMediaZoom => "Toggle 1:1 Media Zoom",
            ChanCommand::OpenLightbox => "Open Media Lightbox",
            ChanCommand::NavigateNextAttachment => "Next Media Attachment",
            ChanCommand::NavigatePrevAttachment => "Previous Media Attachment",
            ChanCommand::ToggleVideoPlayback => "Play / Pause Video",
            ChanCommand::ToggleVideoMute => "Toggle Video Mute",
            ChanCommand::NextPage => "Next Board Index Page",
            ChanCommand::PrevPage => "Previous Board Index Page",
            ChanCommand::ToggleAutoUpdate => "Toggle Auto-Refresh",
            ChanCommand::TogglePostNesting => "Toggle Inline Replies",
            ChanCommand::NavigateNextNested => "Next Inline Nested Reply",
            ChanCommand::NavigatePrevNested => "Previous Inline Nested Reply",
            ChanCommand::ToggleRootNesting => "Toggle Root Inline Replies",
            ChanCommand::CloseFocusedNestedPost => "Close Focused Nested Reply",
            ChanCommand::JumpToFocusedNestedPost => "Jump to Focused Nested Post",
            ChanCommand::NestParent => "Go to Parent Comment Level",
            ChanCommand::NestChild => "Go Deeper into Child Replies",
            ChanCommand::NestRoot => "Return to Root Comment",
            ChanCommand::NestExpandSubtree => "Expand Full Nested Reply Tree",
            ChanCommand::JumpBackward => "Jump Backward in Stream",
            ChanCommand::JumpForward => "Jump Forward in Stream",
            ChanCommand::ScrollViewUp => "Scroll View Up",
            ChanCommand::ScrollViewDown => "Scroll View Down",
            ChanCommand::ScrollViewPageUp => "Scroll Page Up",
            ChanCommand::ScrollViewPageDown => "Scroll Page Down",
            ChanCommand::FocusFilterInput => "Focus Filter Posts Input",
            ChanCommand::ScrollPostBodyBottom => "Scroll Post Body to Bottom",
            ChanCommand::CycleCatalogSort => "Cycle Catalog Sort Mode",
            ChanCommand::ToggleCatalogNavigationMode => "Toggle Catalog Grid Navigation",
            ChanCommand::CopyPostText => "Copy Focused Post Text",
            ChanCommand::CopyPostMedia => "Copy Post Media (Original)",
            ChanCommand::CopyPostUrl => "Copy Focused Post URL",
            ChanCommand::QuoteSelectedPost => "Reply / Quote Focused Post",
            ChanCommand::OpenQuickReply => "Open Composer / New Post",
            ChanCommand::ToggleQuickReply => "Toggle Quick Reply / New Thread",
            ChanCommand::TogglePostPreview => "Toggle Post Edit / Preview",
            ChanCommand::LoadCaptcha => "Load / Reload CAPTCHA",
            ChanCommand::ToggleCaptchaFocus => "Toggle Editor / CAPTCHA Focus",
            ChanCommand::SubmitPost => "Submit Composer Draft",
            ChanCommand::PasteComposerClipboard => "Paste Clipboard into Composer",
            ChanCommand::AttachComposerFile => "Attach File to Composer",
            ChanCommand::QrToggleSage => "Toggle Sage",
            ChanCommand::QrToggleSpoiler => "Toggle Spoiler Attachment",
            ChanCommand::QrToggleRandomizeFilename => "Toggle Randomize Filename",
            ChanCommand::QrTogglePin => "Toggle Keep Quick Reply Open (Pin)",
            ChanCommand::QrToggleDetach => "Detach / Dock Quick Reply Window",
            ChanCommand::DeleteSelectedPost => "Delete Focused Post",
            ChanCommand::TogglePostYou => "Toggle (You) on Selected Post",
            ChanCommand::NavigateNextYouReply => "Jump to Next (You) Post / Reply",
            ChanCommand::NavigatePrevYouReply => "Jump to Prev (You) Post / Reply",
            ChanCommand::TogglePosterIdHighlight => "Highlight Focused Poster ID",
            ChanCommand::TogglePosterIdFilter => "Filter Only Focused / Active Poster ID",
            ChanCommand::NavigateNextPosterId => "Jump to Next Post by Poster ID",
            ChanCommand::NavigatePrevPosterId => "Jump to Prev Post by Poster ID",
            ChanCommand::JumpToNewPosts => "Jump to First New Post",
            ChanCommand::TogglePostSelection => "Mark / Unmark Focused Card",
            ChanCommand::ClearPostSelection => "Clear Marked Cards",
            ChanCommand::ScreenshotSelectedPosts => "Screenshot Focused / Selected Card(s)",
            ChanCommand::ScreenshotThread => "Screenshot Entire Stream",
            ChanCommand::ScreenshotSaveAs => "Save Screenshot As…",
            ChanCommand::ToggleArchiveThread => "Archive / Unarchive Current Thread",
            ChanCommand::ArchiveThreadFullMedia => "Archive Full Media for Current Thread",
            ChanCommand::SaveFocusedMedia => "Quick-Save Focused Media",
            ChanCommand::SaveFocusedMediaAs => "Save Focused Media As…",
        }
    }

    pub fn from_action_name(name: &str) -> Option<Self> {
        match name {
            STREAM_ACTION_NEXT | "navigate_next" => Some(ChanCommand::NavigateNext),
            STREAM_ACTION_PREV | "navigate_prev" => Some(ChanCommand::NavigatePrev),
            STREAM_ACTION_TOP | "navigate_top" => Some(ChanCommand::NavigateTop),
            STREAM_ACTION_BOTTOM | "navigate_bottom" => Some(ChanCommand::NavigateBottom),
            STREAM_ACTION_ALIGN_TOP | "scroll_selected_to_top" => {
                Some(ChanCommand::ScrollSelectedToTop)
            }
            STREAM_ACTION_ALIGN_BOTTOM | "scroll_selected_to_bottom" => {
                Some(ChanCommand::ScrollSelectedToBottom)
            }
            STREAM_ACTION_ACTIVATE | "open_selected" => Some(ChanCommand::OpenSelected),
            STREAM_ACTION_OPEN_BACKGROUND | "open_thread_background" => {
                Some(ChanCommand::OpenThreadBackground)
            }
            STREAM_ACTION_OPEN_PRIVATE | "open_thread_private" => {
                Some(ChanCommand::OpenThreadPrivate)
            }
            STREAM_ACTION_OPEN_PRIVATE_BACKGROUND | "open_thread_private_background" => {
                Some(ChanCommand::OpenThreadPrivateBackground)
            }
            STREAM_ACTION_OPEN_EXTERNAL_MEDIA | "open_image_external" => {
                Some(ChanCommand::OpenImageExternal)
            }
            STREAM_ACTION_OPEN_IN_BROWSER => Some(ChanCommand::OpenInBrowser),
            STREAM_ACTION_OPEN_FILE_EXPLORER => Some(ChanCommand::OpenFileExplorer),
            STREAM_ACTION_TOGGLE_MEDIA_ONLY | "toggle_images_only" => {
                Some(ChanCommand::ToggleImagesOnly)
            }
            "toggle_gallery" => Some(ChanCommand::ToggleGallery),
            STREAM_ACTION_TOGGLE_SELECTED_ONLY => Some(ChanCommand::ToggleSelectedOnly),
            "toggle_catalog" => Some(ChanCommand::ToggleCatalog),
            STREAM_ACTION_REFRESH | "refresh_view" => Some(ChanCommand::RefreshView),
            "refresh_all_threads" => Some(ChanCommand::RefreshAllThreads),
            STREAM_ACTION_TOGGLE_INLINE_EXPAND | "expand_image" => {
                Some(ChanCommand::ToggleInlineExpand)
            }
            STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND => {
                Some(ChanCommand::TogglePostAttachmentsExpand)
            }
            STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND => Some(ChanCommand::ToggleAllInlineExpand),
            STREAM_ACTION_ZOOM_MEDIA | "toggle_media_zoom" => Some(ChanCommand::ToggleMediaZoom),
            STREAM_ACTION_OPEN_LIGHTBOX => Some(ChanCommand::OpenLightbox),
            STREAM_ACTION_NEXT_ATTACHMENT => Some(ChanCommand::NavigateNextAttachment),
            STREAM_ACTION_PREV_ATTACHMENT => Some(ChanCommand::NavigatePrevAttachment),
            "toggle_video_playback" => Some(ChanCommand::ToggleVideoPlayback),
            "toggle_video_mute" => Some(ChanCommand::ToggleVideoMute),
            "next_page" => Some(ChanCommand::NextPage),
            "prev_page" => Some(ChanCommand::PrevPage),
            STREAM_ACTION_TOGGLE_AUTO_REFRESH | "toggle_auto_update" => {
                Some(ChanCommand::ToggleAutoUpdate)
            }
            STREAM_ACTION_TOGGLE_POST_NESTING => Some(ChanCommand::TogglePostNesting),
            STREAM_ACTION_NEXT_NESTED => Some(ChanCommand::NavigateNextNested),
            STREAM_ACTION_PREV_NESTED => Some(ChanCommand::NavigatePrevNested),
            STREAM_ACTION_TOGGLE_ROOT_NESTING => Some(ChanCommand::ToggleRootNesting),
            STREAM_ACTION_CLOSE_NESTED => Some(ChanCommand::CloseFocusedNestedPost),
            STREAM_ACTION_JUMP_TO_NESTED_POST => Some(ChanCommand::JumpToFocusedNestedPost),
            STREAM_ACTION_NEST_PARENT => Some(ChanCommand::NestParent),
            STREAM_ACTION_NEST_CHILD => Some(ChanCommand::NestChild),
            STREAM_ACTION_NEST_ROOT => Some(ChanCommand::NestRoot),
            STREAM_ACTION_NEST_EXPAND_SUBTREE => Some(ChanCommand::NestExpandSubtree),
            STREAM_ACTION_JUMP_BACK | "jump_backward" => Some(ChanCommand::JumpBackward),
            STREAM_ACTION_JUMP_FORWARD | "jump_forward" => Some(ChanCommand::JumpForward),
            STREAM_ACTION_SCROLL_UP | "scroll_view_up" => Some(ChanCommand::ScrollViewUp),
            STREAM_ACTION_SCROLL_DOWN | "scroll_view_down" => Some(ChanCommand::ScrollViewDown),
            STREAM_ACTION_PAGE_UP | "scroll_view_page_up" => Some(ChanCommand::ScrollViewPageUp),
            STREAM_ACTION_PAGE_DOWN | "scroll_view_page_down" => {
                Some(ChanCommand::ScrollViewPageDown)
            }
            STREAM_ACTION_FOCUS_FILTER => Some(ChanCommand::FocusFilterInput),
            "scroll_post_body_bottom" | "archive_cycle_board" => {
                Some(ChanCommand::ScrollPostBodyBottom)
            }
            "cycle_catalog_sort" => Some(ChanCommand::CycleCatalogSort),
            "toggle_catalog_navigation_mode" => Some(ChanCommand::ToggleCatalogNavigationMode),
            STREAM_ACTION_COPY_TEXT => Some(ChanCommand::CopyPostText),
            STREAM_ACTION_COPY_MEDIA => Some(ChanCommand::CopyPostMedia),
            STREAM_ACTION_COPY_URL => Some(ChanCommand::CopyPostUrl),
            STREAM_ACTION_REPLY_POST | "quote_selected_post" => Some(ChanCommand::QuoteSelectedPost),
            STREAM_ACTION_OPEN_COMPOSER => Some(ChanCommand::OpenQuickReply),
            "toggle_quick_reply" => Some(ChanCommand::ToggleQuickReply),
            "toggle_post_preview" => Some(ChanCommand::TogglePostPreview),
            "load_captcha" => Some(ChanCommand::LoadCaptcha),
            "toggle_captcha_focus" => Some(ChanCommand::ToggleCaptchaFocus),
            STREAM_ACTION_SUBMIT_COMPOSER | "submit_post" => Some(ChanCommand::SubmitPost),
            STREAM_ACTION_PASTE_COMPOSER => Some(ChanCommand::PasteComposerClipboard),
            STREAM_ACTION_ATTACH_COMPOSER => Some(ChanCommand::AttachComposerFile),
            "qr_toggle_sage" => Some(ChanCommand::QrToggleSage),
            "qr_toggle_spoiler" => Some(ChanCommand::QrToggleSpoiler),
            "qr_toggle_randomize_filename" => Some(ChanCommand::QrToggleRandomizeFilename),
            "qr_toggle_pin" => Some(ChanCommand::QrTogglePin),
            "qr_toggle_detach" => Some(ChanCommand::QrToggleDetach),
            STREAM_ACTION_DELETE_POST | "delete_selected_post" => {
                Some(ChanCommand::DeleteSelectedPost)
            }
            "toggle_post_you" => Some(ChanCommand::TogglePostYou),
            "navigate_next_you_reply" => Some(ChanCommand::NavigateNextYouReply),
            "navigate_prev_you_reply" => Some(ChanCommand::NavigatePrevYouReply),
            "toggle_poster_id_highlight" => Some(ChanCommand::TogglePosterIdHighlight),
            "toggle_poster_id_filter" => Some(ChanCommand::TogglePosterIdFilter),
            "navigate_next_poster_id" => Some(ChanCommand::NavigateNextPosterId),
            "navigate_prev_poster_id" => Some(ChanCommand::NavigatePrevPosterId),
            "jump_to_new_posts" => Some(ChanCommand::JumpToNewPosts),
            STREAM_ACTION_TOGGLE_SELECTION | "toggle_post_selection" => {
                Some(ChanCommand::TogglePostSelection)
            }
            STREAM_ACTION_CLEAR_SELECTION | "clear_post_selection" => {
                Some(ChanCommand::ClearPostSelection)
            }
            STREAM_ACTION_SCREENSHOT_SELECTED | "screenshot_selected_posts" => {
                Some(ChanCommand::ScreenshotSelectedPosts)
            }
            STREAM_ACTION_SCREENSHOT_STREAM | "screenshot_thread" => {
                Some(ChanCommand::ScreenshotThread)
            }
            STREAM_ACTION_SCREENSHOT_SAVE_AS | "save_screenshot_as" => {
                Some(ChanCommand::ScreenshotSaveAs)
            }
            STREAM_ACTION_TOGGLE_ARCHIVE_THREAD => Some(ChanCommand::ToggleArchiveThread),
            STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA => Some(ChanCommand::ArchiveThreadFullMedia),
            STREAM_ACTION_SAVE_FOCUSED_MEDIA => Some(ChanCommand::SaveFocusedMedia),
            STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS => Some(ChanCommand::SaveFocusedMediaAs),
            _ => None,
        }
    }

    /// Returns `true` when non-editing modifier chords bound to this command may fire while a text
    /// input or comment editor has focus (printable keys and standard text-editing navigation chords
    /// are still suppressed by [`is_editing_chord_blocked_in_input`]).
    pub fn is_allowed_while_input_focused(self) -> bool {
        matches!(
            self,
            ChanCommand::SubmitPost
                | ChanCommand::PasteComposerClipboard
                | ChanCommand::AttachComposerFile
                | ChanCommand::LoadCaptcha
                | ChanCommand::ToggleCaptchaFocus
                | ChanCommand::TogglePostPreview
                | ChanCommand::QrToggleSage
                | ChanCommand::QrToggleSpoiler
                | ChanCommand::QrToggleRandomizeFilename
                | ChanCommand::QrTogglePin
                | ChanCommand::QrToggleDetach
                | ChanCommand::FocusFilterInput
                | ChanCommand::ScreenshotThread
                | ChanCommand::ScreenshotSaveAs
                | ChanCommand::ToggleArchiveThread
                | ChanCommand::ArchiveThreadFullMedia
                | ChanCommand::TogglePostSelection
                | ChanCommand::ClearPostSelection
                | ChanCommand::ToggleSelectedOnly
                | ChanCommand::ToggleQuickReply
        )
    }
}

/// A dispatched command tagged with a monotonic event ID and optional target_tab_id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEvent {
    pub id: u64,
    pub target_tab_id: Option<TabId>,
    pub command: ChanCommand,
}

impl CommandEvent {
    pub fn new(id: u64, target_tab_id: Option<TabId>, command: ChanCommand) -> Self {
        Self {
            id,
            target_tab_id,
            command,
        }
    }
}

/// Returns the factory default `ChanPlugin`-unique keybindings map (with deduplicated chord strings).
pub fn default_keybinds() -> HashMap<String, Vec<String>> {
    let mut m = HashMap::new();
    m.insert("toggle_gallery".to_string(), vec!["v".to_string()]);
    m.insert("toggle_catalog".to_string(), vec!["V".to_string()]);
    m.insert("refresh_all_threads".to_string(), vec!["R".to_string()]);
    m.insert(
        "toggle_video_playback".to_string(),
        vec!["Space".to_string()],
    );
    m.insert("toggle_video_mute".to_string(), vec!["m".to_string()]);
    m.insert("next_page".to_string(), vec!["Alt+PageDown".to_string()]);
    m.insert("prev_page".to_string(), vec!["Alt+PageUp".to_string()]);
    m.insert("scroll_post_body_bottom".to_string(), vec!["B".to_string()]);
    m.insert("cycle_catalog_sort".to_string(), vec!["s".to_string()]);
    m.insert(
        "toggle_catalog_navigation_mode".to_string(),
        vec!["Alt+Shift+g".to_string()],
    );
    m.insert("toggle_quick_reply".to_string(), vec!["Q".to_string()]);
    m.insert(
        "toggle_post_preview".to_string(),
        vec!["Ctrl+p".to_string()],
    );
    m.insert("load_captcha".to_string(), vec!["Ctrl+r".to_string()]);
    m.insert(
        "toggle_captcha_focus".to_string(),
        vec!["Ctrl+k".to_string()],
    );
    m.insert("qr_toggle_sage".to_string(), vec!["Alt+g".to_string()]);
    m.insert("qr_toggle_spoiler".to_string(), vec!["Alt+u".to_string()]);
    m.insert(
        "qr_toggle_randomize_filename".to_string(),
        vec!["Alt+f".to_string()],
    );
    m.insert("qr_toggle_pin".to_string(), vec!["Alt+i".to_string()]);
    m.insert("qr_toggle_detach".to_string(), vec!["Alt+d".to_string()]);
    m.insert("toggle_post_you".to_string(), vec!["Alt+Shift+y".to_string()]);
    m.insert(
        "navigate_next_you_reply".to_string(),
        vec!["]".to_string()],
    );
    m.insert(
        "navigate_prev_you_reply".to_string(),
        vec!["[".to_string()],
    );
    m.insert(
        "toggle_poster_id_highlight".to_string(),
        vec!["I".to_string()],
    );
    m.insert(
        "toggle_poster_id_filter".to_string(),
        vec!["Alt+Shift+i".to_string()],
    );
    m.insert(
        "navigate_next_poster_id".to_string(),
        vec![">".to_string()],
    );
    m.insert(
        "navigate_prev_poster_id".to_string(),
        vec!["<".to_string()],
    );
    m.insert("jump_to_new_posts".to_string(), vec!["Alt+n".to_string()]);
    for seqs in m.values_mut() {
        *seqs = deduplicate_keybind_sequences(seqs);
    }
    m
}

/// Snapshot of modal and composer state needed to arbitrate a raw key press before shell/plugin keybind matching.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyPressContext {
    pub delete_confirm_has_file: Option<bool>,
    pub qr_open: bool,
    pub qr_captcha_focused: bool,
    pub qr_captcha_complete: bool,
    pub is_input_focused: bool,
}

/// Pure domain outcome of arbitrating a key press across active `ChanPlugin` modals (`DeleteConfirmationState`,
/// `QuickReply` focus cycling, and mouseless CAPTCHA wizard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPressAction {
    None,
    FocusWidget { reverse: bool },
    ConfirmDelete { image_only: bool },
    QrPasteOrAttachClipboard,
    CaptchaUnfocus,
    CaptchaSelectDigit(usize),
    CaptchaMoveFocus { dx: i32, dy: i32 },
    CaptchaPrevTask,
    CaptchaActivateFocused,
    CaptchaSubmit,
}

/// Arbitrates a key press across active `ChanPlugin` modal layers (inline delete confirmation,
/// `QuickReply` composer focus cycling, and mouseless CAPTCHA wizard), returning [`KeyPressAction::None`]
/// for all non-modal keys so `BrowserShell` and `ViewRouter` handle `ShellCommand` and `ChanCommand` sequences.
pub fn resolve_key_press(input: &KeyPressInput, ctx: KeyPressContext) -> KeyPressAction {
    let key = &input.key;
    let code = &input.code;
    let ctrl = input.has_ctrl_or_cmd();
    let is_escape =
        matches!(key, DomainKey::Named(DomainNamedKey::Escape)) || *code == DomainKeyCode::Escape;

    // 1. Inline Post Delete Confirmation Bar keyboard handling (`Escape` falls through to `CloseOverlay`)
    if let Some(has_file) = ctx.delete_confirm_has_file {
        if is_escape {
            return KeyPressAction::None;
        }
        if matches!(key, DomainKey::Named(DomainNamedKey::Enter)) || *code == DomainKeyCode::Enter {
            return KeyPressAction::ConfirmDelete {
                image_only: input.alt && has_file,
            };
        }
    }

    // 2. Quick Reply widget focus cycling (Tab / Shift+Tab) and unfocused Ctrl+v clipboard attach
    if ctx.qr_open {
        if !ctrl && !input.alt && matches!(key, DomainKey::Named(DomainNamedKey::Tab)) {
            return KeyPressAction::FocusWidget {
                reverse: input.shift,
            };
        }
        if ctrl
            && !input.alt
            && !input.shift
            && !ctx.is_input_focused
            && matches!(code, DomainKeyCode::KeyV)
        {
            return KeyPressAction::QrPasteOrAttachClipboard;
        }
    }

    // 3. Mouseless CAPTCHA solver controls when CAPTCHA challenge is focused
    if ctx.qr_captcha_focused && !ctx.is_input_focused && !ctrl && !input.alt {
        match key {
            DomainKey::Character(c) if c == "i" && !input.shift => {
                return KeyPressAction::CaptchaUnfocus;
            }
            DomainKey::Character(c) if c.len() == 1 => {
                let ch = c.chars().next().unwrap_or('\0');
                if ('1'..='9').contains(&ch) {
                    return KeyPressAction::CaptchaSelectDigit((ch as u8 - b'0') as usize);
                }
                match ch {
                    'h' => return KeyPressAction::CaptchaMoveFocus { dx: -1, dy: 0 },
                    'l' => return KeyPressAction::CaptchaMoveFocus { dx: 1, dy: 0 },
                    'k' => return KeyPressAction::CaptchaMoveFocus { dx: 0, dy: -1 },
                    'j' => return KeyPressAction::CaptchaMoveFocus { dx: 0, dy: 1 },
                    _ => {}
                }
            }
            DomainKey::Named(DomainNamedKey::ArrowLeft) => {
                return KeyPressAction::CaptchaMoveFocus { dx: -1, dy: 0 };
            }
            DomainKey::Named(DomainNamedKey::ArrowRight) => {
                return KeyPressAction::CaptchaMoveFocus { dx: 1, dy: 0 };
            }
            DomainKey::Named(DomainNamedKey::ArrowUp) => {
                return KeyPressAction::CaptchaMoveFocus { dx: 0, dy: -1 };
            }
            DomainKey::Named(DomainNamedKey::ArrowDown) => {
                return KeyPressAction::CaptchaMoveFocus { dx: 0, dy: 1 };
            }
            DomainKey::Named(DomainNamedKey::Backspace) => {
                return KeyPressAction::CaptchaPrevTask;
            }
            DomainKey::Named(DomainNamedKey::Space) => {
                return KeyPressAction::CaptchaActivateFocused;
            }
            DomainKey::Named(DomainNamedKey::Enter) => {
                return if ctx.qr_captcha_complete {
                    KeyPressAction::CaptchaSubmit
                } else {
                    KeyPressAction::CaptchaActivateFocused
                };
            }
            _ => {}
        }
    }

    KeyPressAction::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{
        CompiledPluginKeybinds, KeySequenceState, PluginKeybindSpec, SequenceMatchOutcome,
        default_stream_keybind_specs,
    };

    fn build_chan_unique_specs() -> Vec<PluginKeybindSpec> {
        let defaults = default_keybinds();
        let mut out = Vec::new();
        for section in ChanCommand::KEYBIND_SECTIONS {
            for &cmd in section.commands {
                let name = cmd.action_name();
                let seqs = defaults.get(name).cloned().unwrap_or_default();
                out.push(PluginKeybindSpec {
                    action_id: name.to_string(),
                    label: cmd.label().to_string(),
                    default_sequences: deduplicate_keybind_sequences(&seqs),
                    allow_while_input_focused: cmd.is_allowed_while_input_focused(),
                    category: Some(section.title.to_string()),
                    scope: cmd.keybind_scope("quick_reply"),
                });
            }
        }
        out
    }

    fn match_chan_or_shared(
        input: &KeyPressInput,
        is_input_focused: bool,
        chan_overrides: &HashMap<String, Vec<String>>,
        shared_overrides: &HashMap<String, Vec<String>>,
    ) -> Option<ChanCommand> {
        let chan_specs = build_chan_unique_specs();
        let shared_specs = default_stream_keybind_specs();
        let chan_compiled = CompiledPluginKeybinds::compile(&chan_specs, chan_overrides);
        let shared_compiled = CompiledPluginKeybinds::compile(&shared_specs, shared_overrides);
        let mut seq = KeySequenceState::default();
        if let SequenceMatchOutcome::Matched(act) =
            chan_compiled.match_input("chan", input, is_input_focused, &mut seq)
        {
            return ChanCommand::from_action_name(&act);
        }
        let mut s_seq = KeySequenceState::default();
        if let SequenceMatchOutcome::Matched(act) =
            shared_compiled.match_input("shared", input, is_input_focused, &mut s_seq)
        {
            return ChanCommand::from_action_name(&act);
        }
        None
    }

    #[test]
    fn test_all_59_shared_stream_actions_map_cleanly_in_app_command() {
        let shared = default_stream_keybind_specs();
        assert_eq!(shared.len(), 59);
        for spec in &shared {
            let cmd = ChanCommand::from_action_name(&spec.action_id).unwrap_or_else(|| {
                panic!(
                    "Shared stream action '{}' must map to an ChanCommand",
                    spec.action_id
                )
            });
            assert!(
                cmd.is_shared_stream_command(),
                "ChanCommand::{cmd:?} for '{}' must report is_shared_stream_command() == true",
                spec.action_id
            );
            assert_eq!(cmd.action_name(), spec.action_id);
        }
    }

    #[test]
    fn test_vim_and_shared_stream_keys_ignore_in_input() {
        let empty = HashMap::new();
        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);
        assert_eq!(
            match_chan_or_shared(&j_key, false, &empty, &empty),
            Some(ChanCommand::NavigateNext)
        );
        assert_eq!(match_chan_or_shared(&j_key, true, &empty, &empty), None);

        let o_key = KeyPressInput::char("o", DomainKeyCode::KeyO);
        let enter_key = KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter);
        assert_eq!(
            match_chan_or_shared(&o_key, false, &empty, &empty),
            Some(ChanCommand::OpenSelected)
        );
        assert_eq!(
            match_chan_or_shared(&enter_key, false, &empty, &empty),
            Some(ChanCommand::OpenSelected)
        );
        assert_eq!(match_chan_or_shared(&o_key, true, &empty, &empty), None);

        let cap_o_key = KeyPressInput::char("O", DomainKeyCode::KeyO);
        assert_eq!(
            match_chan_or_shared(&cap_o_key, false, &empty, &empty),
            Some(ChanCommand::OpenImageExternal)
        );

        let w_key = KeyPressInput::char("w", DomainKeyCode::KeyW);
        assert_eq!(
            match_chan_or_shared(&w_key, false, &empty, &empty),
            Some(ChanCommand::OpenInBrowser)
        );
    }

    #[test]
    fn test_ctrl_equals_minus_reserved_for_shell_ui_scale() {
        let empty = HashMap::new();
        for (ch, code) in [
            ("=", DomainKeyCode::Equal),
            ("-", DomainKeyCode::Minus),
            ("0", DomainKeyCode::Digit0),
        ] {
            let k = KeyPressInput::char(ch, code).with_ctrl();
            assert_eq!(match_chan_or_shared(&k, false, &empty, &empty), None);
        }
    }

    #[test]
    fn test_chan_unique_and_shared_controls_and_custom_rebinds() {
        let empty = HashMap::new();
        assert_eq!(
            match_chan_or_shared(
                &KeyPressInput::char("e", DomainKeyCode::KeyE).with_ctrl(),
                false,
                &empty,
                &empty
            ),
            Some(ChanCommand::OpenFileExplorer)
        );
        assert_eq!(
            match_chan_or_shared(
                &KeyPressInput::char(" ", DomainKeyCode::Space),
                false,
                &empty,
                &empty
            ),
            Some(ChanCommand::ToggleVideoPlayback)
        );
        assert_eq!(
            match_chan_or_shared(
                &KeyPressInput::char("m", DomainKeyCode::KeyM),
                false,
                &empty,
                &empty
            ),
            Some(ChanCommand::ToggleVideoMute)
        );
        assert_eq!(
            match_chan_or_shared(
                &KeyPressInput::char("Y", DomainKeyCode::KeyY).with_shift(),
                false,
                &empty,
                &empty
            ),
            Some(ChanCommand::CopyPostMedia)
        );
        let ctrl_f = KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl();
        assert_eq!(
            match_chan_or_shared(&ctrl_f, true, &empty, &empty),
            Some(ChanCommand::FocusFilterInput)
        );

        let mut shared_custom = HashMap::new();
        shared_custom.insert(STREAM_ACTION_NEXT.to_string(), vec!["Ctrl+j".to_string()]);
        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);
        assert_eq!(
            match_chan_or_shared(&j_key, false, &empty, &shared_custom),
            None
        );
        assert_eq!(
            match_chan_or_shared(&j_key.with_ctrl(), false, &empty, &shared_custom),
            Some(ChanCommand::NavigateNext)
        );
    }

    #[test]
    fn test_archive_thread_keybinds_a_and_alt_shift_a() {
        let empty = HashMap::new();
        let shift_a = KeyPressInput::char("A", DomainKeyCode::KeyA).with_shift();
        assert_eq!(
            match_chan_or_shared(&shift_a, false, &empty, &empty),
            Some(ChanCommand::ToggleArchiveThread)
        );
        assert_eq!(
            ChanCommand::ToggleArchiveThread.action_name(),
            STREAM_ACTION_TOGGLE_ARCHIVE_THREAD
        );

        let alt_shift_a = KeyPressInput::char("A", DomainKeyCode::KeyA)
            .with_alt()
            .with_shift();
        assert_eq!(
            match_chan_or_shared(&alt_shift_a, false, &empty, &empty),
            Some(ChanCommand::ArchiveThreadFullMedia)
        );
        assert_eq!(
            ChanCommand::ArchiveThreadFullMedia.action_name(),
            STREAM_ACTION_ARCHIVE_THREAD_FULL_MEDIA
        );
    }

    #[test]
    fn test_editor_navigation_and_editing_keys_do_not_leak_when_input_focused() {
        let empty = HashMap::new();
        let enter = KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter);
        assert_eq!(match_chan_or_shared(&enter, true, &empty, &empty), None);
        assert_eq!(
            match_chan_or_shared(&enter.with_ctrl(), true, &empty, &empty),
            Some(ChanCommand::SubmitPost)
        );
        let alt_o = KeyPressInput::char("o", DomainKeyCode::KeyO).with_alt();
        assert_eq!(
            match_chan_or_shared(&alt_o, false, &empty, &empty),
            Some(ChanCommand::OpenThreadBackground)
        );
        assert_eq!(match_chan_or_shared(&alt_o, true, &empty, &empty), None);
    }

    #[test]
    fn test_resolve_key_press_modal_arbitration() {
        let del_ctx = KeyPressContext {
            delete_confirm_has_file: Some(true),
            ..Default::default()
        };
        let enter = KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter);
        assert_eq!(
            resolve_key_press(&enter, del_ctx),
            KeyPressAction::ConfirmDelete { image_only: false }
        );
        assert_eq!(
            resolve_key_press(&enter.clone().with_alt(), del_ctx),
            KeyPressAction::ConfirmDelete { image_only: true }
        );

        let cap_ctx = KeyPressContext {
            qr_open: true,
            qr_captcha_focused: true,
            qr_captcha_complete: false,
            is_input_focused: false,
            ..Default::default()
        };
        assert_eq!(
            resolve_key_press(&KeyPressInput::char("3", DomainKeyCode::Digit3), cap_ctx),
            KeyPressAction::CaptchaSelectDigit(3)
        );
        assert_eq!(
            resolve_key_press(&KeyPressInput::char("l", DomainKeyCode::KeyL), cap_ctx),
            KeyPressAction::CaptchaMoveFocus { dx: 1, dy: 0 }
        );
        assert_eq!(
            resolve_key_press(&enter, cap_ctx),
            KeyPressAction::CaptchaActivateFocused
        );
        let cap_done_ctx = KeyPressContext {
            qr_captcha_complete: true,
            ..cap_ctx
        };
        assert_eq!(
            resolve_key_press(&enter, cap_done_ctx),
            KeyPressAction::CaptchaSubmit
        );
    }

    #[test]
    fn test_screenshot_commands_and_default_chords() {
        let empty = HashMap::new();
        assert_eq!(
            match_chan_or_shared(
                &KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
                false,
                &empty,
                &empty
            ),
            Some(ChanCommand::TogglePostSelection)
        );
        assert_eq!(
            match_chan_or_shared(
                &KeyPressInput::char("P", DomainKeyCode::KeyP).with_shift(),
                false,
                &empty,
                &empty
            ),
            Some(ChanCommand::ScreenshotSelectedPosts)
        );
        assert_eq!(
            match_chan_or_shared(
                &KeyPressInput::char("P", DomainKeyCode::KeyP)
                    .with_ctrl()
                    .with_shift(),
                false,
                &empty,
                &empty
            ),
            Some(ChanCommand::ScreenshotThread)
        );
    }

    #[test]
    fn test_keybind_sections_partition_all_chan_unique_commands_exactly() {
        let defaults = default_keybinds();
        let mut seen = Vec::new();
        for section in ChanCommand::KEYBIND_SECTIONS {
            assert_ne!(
                section.title,
                section.title.to_ascii_uppercase(),
                "Section title '{}' must be Title Case",
                section.title
            );
            for &cmd in section.commands {
                assert!(
                    !cmd.is_shared_stream_command(),
                    "Shared command {:?} must not appear in ChanPlugin KEYBIND_SECTIONS",
                    cmd
                );
                assert!(
                    !seen.contains(&cmd),
                    "Duplicate command {:?} in ChanCommand::KEYBIND_SECTIONS",
                    cmd
                );
                assert!(!cmd.label().is_empty());
                assert!(
                    defaults.contains_key(cmd.action_name()),
                    "Missing default_keybinds() entry for {:?}",
                    cmd
                );
                seen.push(cmd);
            }
        }
        let expected_unique: Vec<ChanCommand> = ChanCommand::all()
            .iter()
            .copied()
            .filter(|c| !c.is_shared_stream_command())
            .collect();
        for &cmd in &expected_unique {
            assert!(
                seen.contains(&cmd),
                "Unique ChanCommand::{:?} ({}) is missing from ChanCommand::KEYBIND_SECTIONS",
                cmd,
                cmd.action_name()
            );
        }
        assert_eq!(seen.len(), expected_unique.len());
    }

    #[test]
    fn test_legacy_archive_cycle_board_alias_maps_to_scroll_post_body_bottom() {
        assert_eq!(
            ChanCommand::from_action_name("archive_cycle_board"),
            Some(ChanCommand::ScrollPostBodyBottom)
        );
        assert_eq!(
            ChanCommand::from_action_name("scroll_post_body_bottom"),
            Some(ChanCommand::ScrollPostBodyBottom)
        );
    }
}
