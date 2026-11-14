use crate::model::tab::TabId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Pure domain representation of named non-character keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DomainNamedKey {
    Tab,
    Escape,
    Enter,
    Space,
    Backspace,
    Delete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    PageUp,
    PageDown,
    Home,
    End,
    F2,
    Other,
}

/// Pure domain representation of a logical keyboard key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DomainKey {
    Character(String),
    Named(DomainNamedKey),
    Unidentified,
}

/// Pure domain representation of a physical keyboard key code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DomainKeyCode {
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSubtract,
    Equal,
    Minus,
    BracketLeft,
    BracketRight,
    Slash,
    Comma,
    Tab,
    Escape,
    Enter,
    Space,
    Backspace,
    Delete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    PageUp,
    PageDown,
    F2,
    Other,
}

/// Pure domain keyboard input snapshot decoupling `src/model/` from GUI toolkit key types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPressInput {
    pub key: DomainKey,
    pub code: DomainKeyCode,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub command: bool,
}

impl KeyPressInput {
    pub fn new(key: DomainKey, code: DomainKeyCode) -> Self {
        Self {
            key,
            code,
            ctrl: false,
            shift: false,
            alt: false,
            command: false,
        }
    }

    pub fn char(ch: impl Into<String>, code: DomainKeyCode) -> Self {
        Self::new(DomainKey::Character(ch.into()), code)
    }

    pub fn named(named: DomainNamedKey, code: DomainKeyCode) -> Self {
        Self::new(DomainKey::Named(named), code)
    }

    pub fn with_ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }

    pub fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }

    pub fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }

    pub fn with_command(mut self) -> Self {
        self.command = true;
        self
    }

    pub fn has_ctrl_or_cmd(&self) -> bool {
        self.ctrl || self.command
    }
}

/// Grouping of [`AppCommand`] items for UI presentation in the Keybinds settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeybindSection {
    pub title: &'static str,
    pub commands: &'static [AppCommand],
}

/// High-level application commands triggered by user keybindings or menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AppCommand {
    // Tab and Sidebar Management
    SelectNextTab,
    SelectPrevTab,
    NewTab,
    NewContainer,
    CloseActiveTab,
    ToggleSidebar,
    MoveTabUp,
    MoveTabDown,
    IncreaseIndent,
    DecreaseIndent,
    CollapseActiveTab,
    ExpandActiveTab,
    RenameActiveTab,

    // View-Specific Actions
    NavigateNext,
    NavigatePrev,
    NavigateTop,
    NavigateBottom,
    ScrollSelectedToTop,
    ScrollSelectedToBottom,
    OpenSelected,
    OpenThreadBackground,
    OpenImageExternal,
    OpenFileExplorer,
    ToggleImagesOnly,
    ToggleGallery,
    ToggleSelectedOnly,
    ToggleCatalog,
    RefreshView,
    RefreshAllThreads,
    ToggleInlineExpand,
    ToggleAllInlineExpand,
    ToggleVideoPlayback,
    ToggleVideoMute,
    NextPage,
    PrevPage,
    OpenSearch,
    FindNext,
    FindPrev,
    ToggleAutoUpdate,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    CloseOverlay,
    TogglePostNesting,
    NavigateNextNested,
    NavigatePrevNested,
    ToggleSubNesting,
    JumpBackward,
    JumpForward,
    ScrollViewUp,
    ScrollViewDown,
    ScrollViewPageUp,
    ScrollViewPageDown,
    FocusUrlInput,
    FocusFilterInput,
    OpenSettings,
    OpenArchive,
    ArchiveCycleBoard,
    ArchiveRescan,
    ArchiveToggleFullMedia,
    CycleCatalogSort,
    SwitchParentTab,
    SwitchChildTab,
    SwitchPrevSiblingTab,
    SwitchNextSiblingTab,
    CopyPostText,
    CopyPostMedia,
    QuoteSelectedPost,
    ToggleQuickReply,
    TogglePostPreview,
    LoadCaptcha,
    ToggleCaptchaFocus,
    SubmitPost,
    DeleteSelectedPost,
    TogglePostYou,
    NavigateNextYouReply,
    NavigatePrevYouReply,
    JumpToNewPosts,
    TogglePostSelection,
    ScreenshotSelectedPosts,
    ScreenshotThread,
    NewWindow,
    NewPrivateTab,
    NewPrivateWindow,
    MoveTabToNewWindow,
    ReopenClosedTab,
    ReopenClosedWindow,
    ClearClosedHistory,
}

impl AppCommand {
    pub const KEYBIND_SECTIONS: &'static [KeybindSection] = &[
        KeybindSection {
            title: "TAB TREE & SIDEBAR",
            commands: &[
                AppCommand::NewTab,
                AppCommand::NewPrivateTab,
                AppCommand::NewWindow,
                AppCommand::NewPrivateWindow,
                AppCommand::NewContainer,
                AppCommand::CloseActiveTab,
                AppCommand::ReopenClosedTab,
                AppCommand::ReopenClosedWindow,
                AppCommand::ClearClosedHistory,
                AppCommand::MoveTabToNewWindow,
                AppCommand::RenameActiveTab,
                AppCommand::SelectNextTab,
                AppCommand::SelectPrevTab,
                AppCommand::SwitchParentTab,
                AppCommand::SwitchChildTab,
                AppCommand::SwitchNextSiblingTab,
                AppCommand::SwitchPrevSiblingTab,
                AppCommand::CollapseActiveTab,
                AppCommand::ExpandActiveTab,
                AppCommand::IncreaseIndent,
                AppCommand::DecreaseIndent,
                AppCommand::MoveTabUp,
                AppCommand::MoveTabDown,
                AppCommand::ToggleSidebar,
            ],
        },
        KeybindSection {
            title: "POST & THREAD NAVIGATION",
            commands: &[
                AppCommand::NavigateNext,
                AppCommand::NavigatePrev,
                AppCommand::NavigateTop,
                AppCommand::NavigateBottom,
                AppCommand::NavigateNextNested,
                AppCommand::NavigatePrevNested,
                AppCommand::TogglePostNesting,
                AppCommand::ToggleSubNesting,
                AppCommand::JumpToNewPosts,
                AppCommand::JumpBackward,
                AppCommand::JumpForward,
                AppCommand::ScrollSelectedToTop,
                AppCommand::ScrollSelectedToBottom,
                AppCommand::ScrollViewUp,
                AppCommand::ScrollViewDown,
                AppCommand::ScrollViewPageUp,
                AppCommand::ScrollViewPageDown,
                AppCommand::OpenSelected,
                AppCommand::OpenThreadBackground,
                AppCommand::NextPage,
                AppCommand::PrevPage,
            ],
        },
        KeybindSection {
            title: "VIEW MODES, MEDIA & APPEARANCE",
            commands: &[
                AppCommand::ToggleCatalog,
                AppCommand::CycleCatalogSort,
                AppCommand::ToggleImagesOnly,
                AppCommand::ToggleGallery,
                AppCommand::ToggleSelectedOnly,
                AppCommand::ToggleInlineExpand,
                AppCommand::ToggleAllInlineExpand,
                AppCommand::ToggleVideoPlayback,
                AppCommand::ToggleVideoMute,
                AppCommand::OpenImageExternal,
                AppCommand::CopyPostText,
                AppCommand::CopyPostMedia,
                AppCommand::IncreaseFontSize,
                AppCommand::DecreaseFontSize,
                AppCommand::ResetFontSize,
            ],
        },
        KeybindSection {
            title: "POSTING, (YOU) & DELETION",
            commands: &[
                AppCommand::ToggleQuickReply,
                AppCommand::QuoteSelectedPost,
                AppCommand::LoadCaptcha,
                AppCommand::TogglePostPreview,
                AppCommand::ToggleCaptchaFocus,
                AppCommand::SubmitPost,
                AppCommand::DeleteSelectedPost,
                AppCommand::TogglePostYou,
                AppCommand::NavigateNextYouReply,
                AppCommand::NavigatePrevYouReply,
            ],
        },
        KeybindSection {
            title: "SCREENSHOTS",
            commands: &[
                AppCommand::TogglePostSelection,
                AppCommand::ScreenshotSelectedPosts,
                AppCommand::ScreenshotThread,
            ],
        },
        KeybindSection {
            title: "SEARCH, ARCHIVE & APPLICATION",
            commands: &[
                AppCommand::FocusUrlInput,
                AppCommand::FocusFilterInput,
                AppCommand::OpenSearch,
                AppCommand::FindNext,
                AppCommand::FindPrev,
                AppCommand::RefreshView,
                AppCommand::RefreshAllThreads,
                AppCommand::ToggleAutoUpdate,
                AppCommand::OpenArchive,
                AppCommand::ArchiveCycleBoard,
                AppCommand::ArchiveRescan,
                AppCommand::ArchiveToggleFullMedia,
                AppCommand::OpenFileExplorer,
                AppCommand::OpenSettings,
                AppCommand::CloseOverlay,
            ],
        },
    ];

    pub fn all() -> &'static [AppCommand] {
        &[
            AppCommand::SelectNextTab,
            AppCommand::SelectPrevTab,
            AppCommand::NewTab,
            AppCommand::NewContainer,
            AppCommand::CloseActiveTab,
            AppCommand::ToggleSidebar,
            AppCommand::MoveTabUp,
            AppCommand::MoveTabDown,
            AppCommand::IncreaseIndent,
            AppCommand::DecreaseIndent,
            AppCommand::CollapseActiveTab,
            AppCommand::ExpandActiveTab,
            AppCommand::RenameActiveTab,
            AppCommand::NavigateNext,
            AppCommand::NavigatePrev,
            AppCommand::NavigateTop,
            AppCommand::NavigateBottom,
            AppCommand::ScrollSelectedToTop,
            AppCommand::ScrollSelectedToBottom,
            AppCommand::OpenSelected,
            AppCommand::OpenThreadBackground,
            AppCommand::OpenImageExternal,
            AppCommand::OpenFileExplorer,
            AppCommand::ToggleImagesOnly,
            AppCommand::ToggleGallery,
            AppCommand::ToggleSelectedOnly,
            AppCommand::ToggleCatalog,
            AppCommand::RefreshView,
            AppCommand::RefreshAllThreads,
            AppCommand::ToggleInlineExpand,
            AppCommand::ToggleAllInlineExpand,
            AppCommand::ToggleVideoPlayback,
            AppCommand::ToggleVideoMute,
            AppCommand::NextPage,
            AppCommand::PrevPage,
            AppCommand::OpenSearch,
            AppCommand::FindNext,
            AppCommand::FindPrev,
            AppCommand::ToggleAutoUpdate,
            AppCommand::IncreaseFontSize,
            AppCommand::DecreaseFontSize,
            AppCommand::ResetFontSize,
            AppCommand::CloseOverlay,
            AppCommand::TogglePostNesting,
            AppCommand::NavigateNextNested,
            AppCommand::NavigatePrevNested,
            AppCommand::ToggleSubNesting,
            AppCommand::JumpBackward,
            AppCommand::JumpForward,
            AppCommand::ScrollViewUp,
            AppCommand::ScrollViewDown,
            AppCommand::ScrollViewPageUp,
            AppCommand::ScrollViewPageDown,
            AppCommand::FocusUrlInput,
            AppCommand::FocusFilterInput,
            AppCommand::OpenSettings,
            AppCommand::OpenArchive,
            AppCommand::ArchiveCycleBoard,
            AppCommand::ArchiveRescan,
            AppCommand::ArchiveToggleFullMedia,
            AppCommand::CycleCatalogSort,
            AppCommand::SwitchParentTab,
            AppCommand::SwitchChildTab,
            AppCommand::SwitchPrevSiblingTab,
            AppCommand::SwitchNextSiblingTab,
            AppCommand::CopyPostText,
            AppCommand::CopyPostMedia,
            AppCommand::QuoteSelectedPost,
            AppCommand::ToggleQuickReply,
            AppCommand::TogglePostPreview,
            AppCommand::LoadCaptcha,
            AppCommand::ToggleCaptchaFocus,
            AppCommand::SubmitPost,
            AppCommand::DeleteSelectedPost,
            AppCommand::TogglePostYou,
            AppCommand::NavigateNextYouReply,
            AppCommand::NavigatePrevYouReply,
            AppCommand::JumpToNewPosts,
            AppCommand::TogglePostSelection,
            AppCommand::ScreenshotSelectedPosts,
            AppCommand::ScreenshotThread,
            AppCommand::NewWindow,
            AppCommand::NewPrivateTab,
            AppCommand::NewPrivateWindow,
            AppCommand::MoveTabToNewWindow,
            AppCommand::ReopenClosedTab,
            AppCommand::ReopenClosedWindow,
            AppCommand::ClearClosedHistory,
        ]
    }

    pub fn action_name(&self) -> &'static str {
        match self {
            AppCommand::SelectNextTab => "select_next_tab",
            AppCommand::SelectPrevTab => "select_prev_tab",
            AppCommand::NewTab => "new_tab",
            AppCommand::NewContainer => "new_container",
            AppCommand::CloseActiveTab => "close_active_tab",
            AppCommand::ToggleSidebar => "toggle_sidebar",
            AppCommand::MoveTabUp => "move_tab_up",
            AppCommand::MoveTabDown => "move_tab_down",
            AppCommand::IncreaseIndent => "increase_indent",
            AppCommand::DecreaseIndent => "decrease_indent",
            AppCommand::CollapseActiveTab => "collapse_active_tab",
            AppCommand::ExpandActiveTab => "expand_active_tab",
            AppCommand::RenameActiveTab => "rename_active_tab",
            AppCommand::NavigateNext => "navigate_next",
            AppCommand::NavigatePrev => "navigate_prev",
            AppCommand::NavigateTop => "navigate_top",
            AppCommand::NavigateBottom => "navigate_bottom",
            AppCommand::ScrollSelectedToTop => "scroll_selected_to_top",
            AppCommand::ScrollSelectedToBottom => "scroll_selected_to_bottom",
            AppCommand::OpenSelected => "open_selected",
            AppCommand::OpenThreadBackground => "open_thread_background",
            AppCommand::OpenImageExternal => "open_image_external",
            AppCommand::OpenFileExplorer => "open_file_explorer",
            AppCommand::ToggleImagesOnly => "toggle_images_only",
            AppCommand::ToggleGallery => "toggle_gallery",
            AppCommand::ToggleSelectedOnly => "toggle_selected_only",
            AppCommand::ToggleCatalog => "toggle_catalog",
            AppCommand::RefreshView => "refresh_view",
            AppCommand::RefreshAllThreads => "refresh_all_threads",
            AppCommand::ToggleInlineExpand => "toggle_inline_expand",
            AppCommand::ToggleAllInlineExpand => "toggle_all_inline_expand",
            AppCommand::ToggleVideoPlayback => "toggle_video_playback",
            AppCommand::ToggleVideoMute => "toggle_video_mute",
            AppCommand::NextPage => "next_page",
            AppCommand::PrevPage => "prev_page",
            AppCommand::OpenSearch => "open_search",
            AppCommand::FindNext => "find_next",
            AppCommand::FindPrev => "find_prev",
            AppCommand::ToggleAutoUpdate => "toggle_auto_update",
            AppCommand::IncreaseFontSize => "increase_font_size",
            AppCommand::DecreaseFontSize => "decrease_font_size",
            AppCommand::ResetFontSize => "reset_font_size",
            AppCommand::CloseOverlay => "close_overlay",
            AppCommand::TogglePostNesting => "toggle_post_nesting",
            AppCommand::NavigateNextNested => "navigate_next_nested",
            AppCommand::NavigatePrevNested => "navigate_prev_nested",
            AppCommand::ToggleSubNesting => "toggle_sub_nesting",
            AppCommand::JumpBackward => "jump_backward",
            AppCommand::JumpForward => "jump_forward",
            AppCommand::ScrollViewUp => "scroll_view_up",
            AppCommand::ScrollViewDown => "scroll_view_down",
            AppCommand::ScrollViewPageUp => "scroll_view_page_up",
            AppCommand::ScrollViewPageDown => "scroll_view_page_down",
            AppCommand::FocusUrlInput => "focus_url_input",
            AppCommand::FocusFilterInput => "focus_filter_input",
            AppCommand::OpenSettings => "open_settings",
            AppCommand::OpenArchive => "open_archive",
            AppCommand::ArchiveCycleBoard => "archive_cycle_board",
            AppCommand::ArchiveRescan => "archive_rescan",
            AppCommand::ArchiveToggleFullMedia => "archive_toggle_full_media",
            AppCommand::CycleCatalogSort => "cycle_catalog_sort",
            AppCommand::SwitchParentTab => "switch_parent_tab",
            AppCommand::SwitchChildTab => "switch_child_tab",
            AppCommand::SwitchPrevSiblingTab => "switch_prev_sibling_tab",
            AppCommand::SwitchNextSiblingTab => "switch_next_sibling_tab",
            AppCommand::CopyPostText => "copy_post_text",
            AppCommand::CopyPostMedia => "copy_post_media",
            AppCommand::QuoteSelectedPost => "quote_selected_post",
            AppCommand::ToggleQuickReply => "toggle_quick_reply",
            AppCommand::TogglePostPreview => "toggle_post_preview",
            AppCommand::LoadCaptcha => "load_captcha",
            AppCommand::ToggleCaptchaFocus => "toggle_captcha_focus",
            AppCommand::SubmitPost => "submit_post",
            AppCommand::DeleteSelectedPost => "delete_selected_post",
            AppCommand::TogglePostYou => "toggle_post_you",
            AppCommand::NavigateNextYouReply => "navigate_next_you_reply",
            AppCommand::NavigatePrevYouReply => "navigate_prev_you_reply",
            AppCommand::JumpToNewPosts => "jump_to_new_posts",
            AppCommand::TogglePostSelection => "toggle_post_selection",
            AppCommand::ScreenshotSelectedPosts => "screenshot_selected_posts",
            AppCommand::ScreenshotThread => "screenshot_thread",
            AppCommand::NewWindow => "new_window",
            AppCommand::NewPrivateTab => "new_private_tab",
            AppCommand::NewPrivateWindow => "new_private_window",
            AppCommand::MoveTabToNewWindow => "move_tab_to_new_window",
            AppCommand::ReopenClosedTab => "reopen_closed_tab",
            AppCommand::ReopenClosedWindow => "reopen_closed_window",
            AppCommand::ClearClosedHistory => "clear_closed_history",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            AppCommand::SelectNextTab => "Select Next Tab",
            AppCommand::SelectPrevTab => "Select Previous Tab",
            AppCommand::NewTab => "New Tab",
            AppCommand::NewContainer => "New Container Tab",
            AppCommand::CloseActiveTab => "Close Active Tab",
            AppCommand::ToggleSidebar => "Toggle Sidebar",
            AppCommand::MoveTabUp => "Move Tab Up",
            AppCommand::MoveTabDown => "Move Tab Down",
            AppCommand::IncreaseIndent => "Indent Tab (Make Child)",
            AppCommand::DecreaseIndent => "Outdent Tab (Promote)",
            AppCommand::CollapseActiveTab => "Collapse Active Tab",
            AppCommand::ExpandActiveTab => "Expand Active Tab",
            AppCommand::RenameActiveTab => "Rename Tab",
            AppCommand::NavigateNext => "Navigate Next Post",
            AppCommand::NavigatePrev => "Navigate Prev Post",
            AppCommand::NavigateTop => "Navigate First Post (Top)",
            AppCommand::NavigateBottom => "Navigate Last Post (Bottom)",
            AppCommand::ScrollSelectedToTop => "Scroll Selected to Top",
            AppCommand::ScrollSelectedToBottom => "Scroll Selected to Bottom",
            AppCommand::OpenSelected => "Open Selected",
            AppCommand::OpenThreadBackground => "Open Thread in Background",
            AppCommand::OpenImageExternal => "Open Image External",
            AppCommand::OpenFileExplorer => "Open Archive Folder in File Manager",
            AppCommand::ToggleImagesOnly => "Toggle Images Only Mode",
            AppCommand::ToggleGallery => "Toggle Gallery Mode",
            AppCommand::ToggleSelectedOnly => "Toggle Selected Posts Mode",
            AppCommand::ToggleCatalog => "Toggle Board Index / Catalog",
            AppCommand::RefreshView => "Refresh View",
            AppCommand::RefreshAllThreads => "Refresh All Threads",
            AppCommand::ToggleInlineExpand => "Expand Selected Media",
            AppCommand::ToggleAllInlineExpand => "Expand All Media",
            AppCommand::ToggleVideoPlayback => "Play / Pause Video",
            AppCommand::ToggleVideoMute => "Toggle Video Mute",
            AppCommand::NextPage => "Next Board Index Page",
            AppCommand::PrevPage => "Previous Board Index Page",
            AppCommand::OpenSearch => "Open Search",
            AppCommand::FindNext => "Find Next Search Match",
            AppCommand::FindPrev => "Find Previous Search Match",
            AppCommand::ToggleAutoUpdate => "Toggle Auto-Update",
            AppCommand::IncreaseFontSize => "Increase Font Size",
            AppCommand::DecreaseFontSize => "Decrease Font Size",
            AppCommand::ResetFontSize => "Reset Font Size",
            AppCommand::CloseOverlay => "Close Overlay / Modal",
            AppCommand::TogglePostNesting => "Toggle Root Post Nesting / Expand OP Post",
            AppCommand::NavigateNextNested => "Select Next Nested Reply",
            AppCommand::NavigatePrevNested => "Select Prev Nested Reply",
            AppCommand::ToggleSubNesting => "Toggle Sub-Post Nesting / Expand All OP Posts",
            AppCommand::JumpBackward => "Jump Backward in Jump List",
            AppCommand::JumpForward => "Jump Forward in Jump List",
            AppCommand::ScrollViewUp => "Scroll View Up",
            AppCommand::ScrollViewDown => "Scroll View Down",
            AppCommand::ScrollViewPageUp => "Scroll View Page Up",
            AppCommand::ScrollViewPageDown => "Scroll View Page Down",
            AppCommand::FocusUrlInput => "Focus URL Input",
            AppCommand::FocusFilterInput => "Focus Filter Posts Input",
            AppCommand::OpenSettings => "Open Settings",
            AppCommand::OpenArchive => "Open Local Archive",
            AppCommand::ArchiveCycleBoard => "Scroll Post Body to Bottom / Archive: Cycle Board",
            AppCommand::ArchiveRescan => "Archive: Rescan Local Archive",
            AppCommand::ArchiveToggleFullMedia => "Archive: Toggle Full Media Filter",
            AppCommand::CycleCatalogSort => "Cycle Catalog Sort Mode",
            AppCommand::SwitchParentTab => "Select Parent Tab",
            AppCommand::SwitchChildTab => "Select First Child Tab",
            AppCommand::SwitchPrevSiblingTab => "Select Previous Sibling Tab",
            AppCommand::SwitchNextSiblingTab => "Select Next Sibling Tab",
            AppCommand::CopyPostText => "Copy Post Text",
            AppCommand::CopyPostMedia => "Copy Post Media (Original)",
            AppCommand::QuoteSelectedPost => "Quote Selected Post into Reply",
            AppCommand::ToggleQuickReply => "Toggle Quick Reply / New Thread",
            AppCommand::TogglePostPreview => "Toggle Post Edit / Preview",
            AppCommand::LoadCaptcha => "Load / Reload CAPTCHA",
            AppCommand::ToggleCaptchaFocus => "Toggle Editor / CAPTCHA Focus",
            AppCommand::SubmitPost => "Submit Post / Reply",
            AppCommand::DeleteSelectedPost => "Delete Selected Post / Thread",
            AppCommand::TogglePostYou => "Toggle (You) on Selected Post",
            AppCommand::NavigateNextYouReply => "Jump to Next (You) Post / Reply",
            AppCommand::NavigatePrevYouReply => "Jump to Prev (You) Post / Reply",
            AppCommand::JumpToNewPosts => "Jump to First New Post",
            AppCommand::TogglePostSelection => "Mark / Unmark Post for Screenshot",
            AppCommand::ScreenshotSelectedPosts => "Screenshot Focused / Selected Post(s)",
            AppCommand::ScreenshotThread => "Screenshot Entire Thread / Container",
            AppCommand::NewWindow => "New Window",
            AppCommand::NewPrivateTab => "New Private Tab",
            AppCommand::NewPrivateWindow => "New Private Window",
            AppCommand::MoveTabToNewWindow => "Move Active Tab to New Window",
            AppCommand::ReopenClosedTab => "Reopen Closed Tab",
            AppCommand::ReopenClosedWindow => "Reopen Closed Window",
            AppCommand::ClearClosedHistory => "Clear Closed Tab / Window History",
        }
    }

    pub fn from_action_name(name: &str) -> Option<Self> {
        match name {
            "select_next_tab" => Some(AppCommand::SelectNextTab),
            "select_prev_tab" => Some(AppCommand::SelectPrevTab),
            "new_tab" => Some(AppCommand::NewTab),
            "new_container" => Some(AppCommand::NewContainer),
            "close_active_tab" => Some(AppCommand::CloseActiveTab),
            "toggle_sidebar" => Some(AppCommand::ToggleSidebar),
            "move_tab_up" => Some(AppCommand::MoveTabUp),
            "move_tab_down" => Some(AppCommand::MoveTabDown),
            "increase_indent" => Some(AppCommand::IncreaseIndent),
            "decrease_indent" => Some(AppCommand::DecreaseIndent),
            "collapse_active_tab" => Some(AppCommand::CollapseActiveTab),
            "expand_active_tab" => Some(AppCommand::ExpandActiveTab),
            "rename_active_tab" => Some(AppCommand::RenameActiveTab),
            "navigate_next" => Some(AppCommand::NavigateNext),
            "navigate_prev" => Some(AppCommand::NavigatePrev),
            "navigate_top" => Some(AppCommand::NavigateTop),
            "navigate_bottom" => Some(AppCommand::NavigateBottom),
            "scroll_selected_to_top" => Some(AppCommand::ScrollSelectedToTop),
            "scroll_selected_to_bottom" => Some(AppCommand::ScrollSelectedToBottom),
            "open_selected" => Some(AppCommand::OpenSelected),
            "open_thread_background" => Some(AppCommand::OpenThreadBackground),
            "open_image_external" => Some(AppCommand::OpenImageExternal),
            "open_file_explorer" => Some(AppCommand::OpenFileExplorer),
            "toggle_images_only" => Some(AppCommand::ToggleImagesOnly),
            "toggle_gallery" => Some(AppCommand::ToggleGallery),
            "toggle_selected_only" => Some(AppCommand::ToggleSelectedOnly),
            "toggle_catalog" => Some(AppCommand::ToggleCatalog),
            "refresh_view" => Some(AppCommand::RefreshView),
            "refresh_all_threads" => Some(AppCommand::RefreshAllThreads),
            "toggle_inline_expand" | "expand_image" => Some(AppCommand::ToggleInlineExpand),
            "toggle_all_inline_expand" => Some(AppCommand::ToggleAllInlineExpand),
            "toggle_video_playback" => Some(AppCommand::ToggleVideoPlayback),
            "toggle_video_mute" => Some(AppCommand::ToggleVideoMute),
            "next_page" => Some(AppCommand::NextPage),
            "prev_page" => Some(AppCommand::PrevPage),
            "open_search" => Some(AppCommand::OpenSearch),
            "find_next" => Some(AppCommand::FindNext),
            "find_prev" => Some(AppCommand::FindPrev),
            "toggle_auto_update" => Some(AppCommand::ToggleAutoUpdate),
            "increase_font_size" => Some(AppCommand::IncreaseFontSize),
            "decrease_font_size" => Some(AppCommand::DecreaseFontSize),
            "reset_font_size" => Some(AppCommand::ResetFontSize),
            "close_overlay" => Some(AppCommand::CloseOverlay),
            "toggle_post_nesting" => Some(AppCommand::TogglePostNesting),
            "navigate_next_nested" => Some(AppCommand::NavigateNextNested),
            "navigate_prev_nested" => Some(AppCommand::NavigatePrevNested),
            "toggle_sub_nesting" => Some(AppCommand::ToggleSubNesting),
            "jump_backward" => Some(AppCommand::JumpBackward),
            "jump_forward" => Some(AppCommand::JumpForward),
            "scroll_view_up" => Some(AppCommand::ScrollViewUp),
            "scroll_view_down" => Some(AppCommand::ScrollViewDown),
            "scroll_view_page_up" => Some(AppCommand::ScrollViewPageUp),
            "scroll_view_page_down" => Some(AppCommand::ScrollViewPageDown),
            "focus_url_input" => Some(AppCommand::FocusUrlInput),
            "focus_filter_input" => Some(AppCommand::FocusFilterInput),
            "open_settings" => Some(AppCommand::OpenSettings),
            "open_archive" => Some(AppCommand::OpenArchive),
            "archive_cycle_board" => Some(AppCommand::ArchiveCycleBoard),
            "archive_rescan" => Some(AppCommand::ArchiveRescan),
            "archive_toggle_full_media" => Some(AppCommand::ArchiveToggleFullMedia),
            "cycle_catalog_sort" => Some(AppCommand::CycleCatalogSort),
            "switch_parent_tab" => Some(AppCommand::SwitchParentTab),
            "switch_child_tab" => Some(AppCommand::SwitchChildTab),
            "switch_prev_sibling_tab" => Some(AppCommand::SwitchPrevSiblingTab),
            "switch_next_sibling_tab" => Some(AppCommand::SwitchNextSiblingTab),
            "copy_post_text" => Some(AppCommand::CopyPostText),
            "copy_post_media" => Some(AppCommand::CopyPostMedia),
            "quote_selected_post" => Some(AppCommand::QuoteSelectedPost),
            "toggle_quick_reply" => Some(AppCommand::ToggleQuickReply),
            "toggle_post_preview" => Some(AppCommand::TogglePostPreview),
            "load_captcha" => Some(AppCommand::LoadCaptcha),
            "toggle_captcha_focus" => Some(AppCommand::ToggleCaptchaFocus),
            "submit_post" => Some(AppCommand::SubmitPost),
            "delete_selected_post" => Some(AppCommand::DeleteSelectedPost),
            "toggle_post_you" => Some(AppCommand::TogglePostYou),
            "navigate_next_you_reply" => Some(AppCommand::NavigateNextYouReply),
            "navigate_prev_you_reply" => Some(AppCommand::NavigatePrevYouReply),
            "jump_to_new_posts" => Some(AppCommand::JumpToNewPosts),
            "toggle_post_selection" => Some(AppCommand::TogglePostSelection),
            "screenshot_selected_posts" => Some(AppCommand::ScreenshotSelectedPosts),
            "screenshot_thread" => Some(AppCommand::ScreenshotThread),
            "new_window" => Some(AppCommand::NewWindow),
            "new_private_tab" => Some(AppCommand::NewPrivateTab),
            "new_private_window" => Some(AppCommand::NewPrivateWindow),
            "move_tab_to_new_window" => Some(AppCommand::MoveTabToNewWindow),
            "reopen_closed_tab" => Some(AppCommand::ReopenClosedTab),
            "reopen_closed_window" => Some(AppCommand::ReopenClosedWindow),
            "clear_closed_history" => Some(AppCommand::ClearClosedHistory),
            _ => None,
        }
    }
}

/// A dispatched command tagged with a monotonic event ID and optional target_tab_id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEvent {
    pub id: u64,
    pub target_tab_id: Option<TabId>,
    pub command: AppCommand,
}

impl CommandEvent {
    pub fn new(id: u64, target_tab_id: Option<TabId>, command: AppCommand) -> Self {
        Self { id, target_tab_id, command }
    }
}

/// A parsed representation of a key chord combination.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeybindChord {
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeybindChord {
    pub fn parse(s: &str) -> Option<Self> {
        let s_trimmed = s.trim();
        if s_trimmed.is_empty() {
            return None;
        }

        let (mods_part, key_part) = if s_trimmed.ends_with("++") {
            (&s_trimmed[..s_trimmed.len() - 1], "+")
        } else if s_trimmed == "+" {
            ("", "+")
        } else if let Some(last_plus) = s_trimmed.rfind('+') {
            (&s_trimmed[..last_plus], &s_trimmed[last_plus + 1..])
        } else {
            ("", s_trimmed)
        };

        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;

        if !mods_part.is_empty() {
            for m in mods_part.split('+') {
                match m.trim().to_lowercase().as_str() {
                    "ctrl" | "control" => ctrl = true,
                    "shift" => shift = true,
                    "alt" => alt = true,
                    _ => {}
                }
            }
        }

        let key_trim = key_part.trim();
        if key_trim.len() == 1 {
            let ch = key_trim.chars().next().unwrap();
            if (ch.is_ascii_uppercase() || ch == '}' || ch == '{') && !shift {
                shift = true;
            }
        }

        let key_lower = key_trim.to_lowercase();
        let norm_key = match key_lower.as_str() {
            "esc" | "escape" => "escape",
            "up" | "arrowup" => "arrowup",
            "down" | "arrowdown" => "arrowdown",
            "left" | "arrowleft" => "arrowleft",
            "right" | "arrowright" => "arrowright",
            "pageup" | "pgup" => "pageup",
            "pagedown" | "pgdn" => "pagedown",
            "space" => "space",
            "enter" | "return" => "enter",
            "del" | "delete" => "delete",
            "tab" => "tab",
            "slash" => "/",
            "]" | "}" | "bracketright" => "]",
            "[" | "{" | "bracketleft" => "[",
            other => other,
        };

        Some(Self {
            key: norm_key.to_string(),
            ctrl,
            shift,
            alt,
        })
    }
}

/// Pre-compiled lookup table mapping normalized [`KeybindChord`]s to [`AppCommand`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledKeybinds {
    map: HashMap<KeybindChord, AppCommand>,
}

impl Default for CompiledKeybinds {
    fn default() -> Self {
        Self::compile(&default_keybinds())
    }
}

impl CompiledKeybinds {
    /// Compiles user-configured keybindings merged with [`default_keybinds()`],
    /// stripping any user-overridden chords from conflicting default actions.
    pub fn compile(user_overrides: &HashMap<String, Vec<String>>) -> Self {
        let mut effective_config = default_keybinds();

        let user_chords: Vec<KeybindChord> = user_overrides
            .values()
            .flat_map(|chords| chords.iter().filter_map(|c| KeybindChord::parse(c)))
            .collect();

        for (action, chords) in effective_config.iter_mut() {
            if !user_overrides.contains_key(action) {
                chords.retain(|c| {
                    if let Some(chord) = KeybindChord::parse(c) {
                        !user_chords.contains(&chord)
                    } else {
                        true
                    }
                });
            }
        }

        for (action, chords) in user_overrides {
            effective_config.insert(action.clone(), chords.clone());
        }

        Self {
            map: compile_keybinds(&effective_config),
        }
    }

    pub fn get(&self, chord: &KeybindChord) -> Option<AppCommand> {
        self.map.get(chord).copied()
    }

    pub fn as_map(&self) -> &HashMap<KeybindChord, AppCommand> {
        &self.map
    }
}

/// Returns the complete default keybindings map.
pub fn default_keybinds() -> HashMap<String, Vec<String>> {
    let mut m = HashMap::new();
    m.insert(
        "select_next_tab".to_string(),
        vec!["Ctrl+Tab".to_string(), "Ctrl+PageDown".to_string()],
    );
    m.insert(
        "select_prev_tab".to_string(),
        vec!["Ctrl+Shift+Tab".to_string(), "Ctrl+PageUp".to_string()],
    );
    m.insert("new_tab".to_string(), vec!["Ctrl+t".to_string()]);
    m.insert("new_private_tab".to_string(), vec!["Ctrl+Alt+t".to_string()]);
    m.insert("new_window".to_string(), vec!["Ctrl+n".to_string()]);
    m.insert("new_private_window".to_string(), vec!["Ctrl+Alt+n".to_string()]);
    m.insert(
        "new_container".to_string(),
        vec!["Alt+t".to_string(), "Ctrl+Shift+g".to_string()],
    );
    m.insert(
        "close_active_tab".to_string(),
        vec!["Ctrl+w".to_string(), "x".to_string()],
    );
    m.insert(
        "reopen_closed_tab".to_string(),
        vec!["Ctrl+Shift+t".to_string()],
    );
    m.insert(
        "reopen_closed_window".to_string(),
        vec!["Ctrl+Shift+n".to_string()],
    );
    m.insert(
        "move_tab_to_new_window".to_string(),
        vec!["Ctrl+Shift+w".to_string(), "Alt+w".to_string()],
    );
    m.insert("clear_closed_history".to_string(), Vec::new());
    m.insert("toggle_sidebar".to_string(), vec!["Ctrl+b".to_string()]);
    m.insert(
        "move_tab_up".to_string(),
        vec![
            "Alt+K".to_string(),
            "Alt+Shift+k".to_string(),
            "Ctrl+Shift+ArrowUp".to_string(),
            "Ctrl+Shift+Up".to_string(),
            "Alt+ArrowUp".to_string(),
            "Alt+Up".to_string(),
        ],
    );
    m.insert(
        "move_tab_down".to_string(),
        vec![
            "Alt+J".to_string(),
            "Alt+Shift+j".to_string(),
            "Ctrl+Shift+ArrowDown".to_string(),
            "Ctrl+Shift+Down".to_string(),
            "Alt+ArrowDown".to_string(),
            "Alt+Down".to_string(),
        ],
    );
    m.insert(
        "increase_indent".to_string(),
        vec![
            "Alt+L".to_string(),
            "Alt+Shift+l".to_string(),
            "Ctrl+]".to_string(),
            "Ctrl+ArrowRight".to_string(),
            "Ctrl+Right".to_string(),
            "Alt+ArrowRight".to_string(),
            "Alt+Right".to_string(),
        ],
    );
    m.insert(
        "decrease_indent".to_string(),
        vec![
            "Alt+H".to_string(),
            "Alt+Shift+h".to_string(),
            "Ctrl+[".to_string(),
            "Ctrl+ArrowLeft".to_string(),
            "Ctrl+Left".to_string(),
            "Alt+ArrowLeft".to_string(),
            "Alt+Left".to_string(),
        ],
    );
    m.insert(
        "collapse_active_tab".to_string(),
        vec!["h".to_string(), "ArrowLeft".to_string(), "Left".to_string()],
    );
    m.insert(
        "expand_active_tab".to_string(),
        vec!["l".to_string(), "ArrowRight".to_string(), "Right".to_string()],
    );
    m.insert("rename_active_tab".to_string(), vec!["F2".to_string()]);
    m.insert("navigate_next".to_string(), vec!["j".to_string()]);
    m.insert("navigate_prev".to_string(), vec!["k".to_string()]);
    m.insert("navigate_top".to_string(), vec!["g".to_string()]);
    m.insert("navigate_bottom".to_string(), vec!["G".to_string(), "Shift+g".to_string()]);
    m.insert("scroll_selected_to_top".to_string(), vec!["t".to_string()]);
    m.insert("scroll_selected_to_bottom".to_string(), vec!["b".to_string()]);
    m.insert("open_selected".to_string(), vec!["o".to_string(), "Enter".to_string()]);
    m.insert("open_thread_background".to_string(), vec!["Alt+o".to_string()]);
    m.insert("open_image_external".to_string(), vec!["O".to_string(), "Shift+o".to_string()]);
    m.insert("open_file_explorer".to_string(), vec!["Ctrl+e".to_string()]);
    m.insert("toggle_images_only".to_string(), vec!["i".to_string()]);
    m.insert("toggle_gallery".to_string(), vec!["v".to_string()]);
    m.insert("toggle_selected_only".to_string(), vec!["Alt+v".to_string()]);
    m.insert(
        "toggle_catalog".to_string(),
        vec!["V".to_string(), "Shift+v".to_string()],
    );
    m.insert("refresh_view".to_string(), vec!["r".to_string()]);
    m.insert(
        "refresh_all_threads".to_string(),
        vec!["R".to_string(), "Shift+r".to_string()],
    );
    m.insert("toggle_inline_expand".to_string(), vec!["e".to_string()]);
    m.insert("toggle_all_inline_expand".to_string(), vec!["E".to_string(), "Shift+e".to_string()]);
    m.insert("toggle_video_playback".to_string(), vec!["Space".to_string()]);
    m.insert("toggle_video_mute".to_string(), vec!["m".to_string()]);
    m.insert(
        "next_page".to_string(),
        vec!["L".to_string(), "Shift+l".to_string()],
    );
    m.insert(
        "prev_page".to_string(),
        vec!["H".to_string(), "Shift+h".to_string()],
    );
    m.insert("copy_post_text".to_string(), vec!["y".to_string()]);
    m.insert("copy_post_media".to_string(), vec!["p".to_string()]);
    m.insert("open_search".to_string(), vec!["/".to_string()]);
    m.insert(
        "focus_filter_input".to_string(),
        vec!["f".to_string(), "Ctrl+f".to_string()],
    );
    m.insert("find_next".to_string(), vec!["n".to_string()]);
    m.insert("find_prev".to_string(), vec!["N".to_string(), "Shift+n".to_string()]);
    m.insert("toggle_auto_update".to_string(), vec!["u".to_string()]);
    m.insert("increase_font_size".to_string(), vec!["Ctrl+=".to_string(), "Ctrl++".to_string()]);
    m.insert("decrease_font_size".to_string(), vec!["Ctrl+-".to_string(), "Ctrl+_".to_string()]);
    m.insert("reset_font_size".to_string(), vec!["Ctrl+0".to_string()]);
    m.insert("close_overlay".to_string(), vec!["Escape".to_string()]);
    m.insert("toggle_post_nesting".to_string(), vec!["c".to_string()]);
    m.insert("navigate_next_nested".to_string(), vec!["J".to_string(), "Shift+j".to_string(), "Shift+Down".to_string()]);
    m.insert("navigate_prev_nested".to_string(), vec!["K".to_string(), "Shift+k".to_string(), "Shift+Up".to_string()]);
    m.insert("toggle_sub_nesting".to_string(), vec!["C".to_string(), "Shift+c".to_string()]);
    m.insert("jump_backward".to_string(), vec!["Ctrl+o".to_string()]);
    m.insert("jump_forward".to_string(), vec!["Ctrl+i".to_string()]);
    m.insert("scroll_view_up".to_string(), vec!["ArrowUp".to_string()]);
    m.insert("scroll_view_down".to_string(), vec!["ArrowDown".to_string()]);
    m.insert("scroll_view_page_up".to_string(), vec!["Ctrl+u".to_string(), "PageUp".to_string()]);
    m.insert("scroll_view_page_down".to_string(), vec!["Ctrl+d".to_string(), "PageDown".to_string()]);
    m.insert("focus_url_input".to_string(), vec!["Ctrl+l".to_string()]);
    m.insert("open_settings".to_string(), vec!["Ctrl+,".to_string()]);
    m.insert("open_archive".to_string(), vec!["Ctrl+Shift+a".to_string()]);
    m.insert("archive_cycle_board".to_string(), vec!["B".to_string(), "Shift+b".to_string()]);
    m.insert("archive_rescan".to_string(), vec!["Alt+r".to_string()]);
    m.insert("archive_toggle_full_media".to_string(), vec!["F".to_string(), "Shift+f".to_string()]);
    m.insert("cycle_catalog_sort".to_string(), vec!["s".to_string()]);
    m.insert("switch_parent_tab".to_string(), vec!["Alt+p".to_string(), "Alt+h".to_string(), "Ctrl+1".to_string()]);
    m.insert("switch_child_tab".to_string(), vec!["Alt+c".to_string(), "Alt+l".to_string(), "Ctrl+4".to_string()]);
    m.insert("switch_prev_sibling_tab".to_string(), vec!["Alt+k".to_string(), "Ctrl+2".to_string()]);
    m.insert("switch_next_sibling_tab".to_string(), vec!["Alt+j".to_string(), "Ctrl+3".to_string()]);
    m.insert("quote_selected_post".to_string(), vec!["q".to_string()]);
    m.insert(
        "toggle_quick_reply".to_string(),
        vec!["Q".to_string(), "Shift+q".to_string(), "a".to_string()],
    );
    m.insert("toggle_post_preview".to_string(), vec!["Ctrl+p".to_string()]);
    m.insert("load_captcha".to_string(), vec!["Ctrl+r".to_string()]);
    m.insert("toggle_captcha_focus".to_string(), vec!["Ctrl+k".to_string()]);
    m.insert(
        "submit_post".to_string(),
        vec!["Ctrl+Enter".to_string(), "Ctrl+s".to_string()],
    );
    m.insert(
        "delete_selected_post".to_string(),
        vec!["D".to_string(), "Shift+d".to_string(), "Delete".to_string()],
    );
    m.insert(
        "toggle_post_you".to_string(),
        vec!["Y".to_string(), "Shift+y".to_string()],
    );
    m.insert(
        "navigate_next_you_reply".to_string(),
        vec!["]".to_string()],
    );
    m.insert(
        "navigate_prev_you_reply".to_string(),
        vec!["[".to_string()],
    );
    m.insert(
        "jump_to_new_posts".to_string(),
        vec!["}".to_string(), "Shift+]".to_string(), "Alt+n".to_string()],
    );
    m.insert(
        "toggle_post_selection".to_string(),
        vec!["Alt+s".to_string()],
    );
    m.insert(
        "screenshot_selected_posts".to_string(),
        vec!["S".to_string(), "Shift+s".to_string()],
    );
    m.insert(
        "screenshot_thread".to_string(),
        vec!["Ctrl+Shift+s".to_string()],
    );
    m
}

/// Compiles a user-configured keybindings map into a lookup table.
pub fn compile_keybinds(config: &HashMap<String, Vec<String>>) -> HashMap<KeybindChord, AppCommand> {
    let mut map = HashMap::new();
    for (action_name, chords) in config {
        if let Some(cmd) = AppCommand::from_action_name(action_name) {
            for chord_str in chords {
                if let Some(chord) = KeybindChord::parse(chord_str) {
                    map.insert(chord, cmd);
                }
            }
        }
    }
    map
}

/// Extracts candidate chords from incoming domain key, code, and modifier states.
pub fn extract_candidate_chords(input: &KeyPressInput) -> Vec<KeybindChord> {
    let ctrl = input.ctrl;
    let shift = input.shift;
    let alt = input.alt;
    let key = &input.key;
    let code = &input.code;
    let mut candidates = Vec::new();

    let is_tab = *code == DomainKeyCode::Tab
        || matches!(key, DomainKey::Named(DomainNamedKey::Tab))
        || matches!(key, DomainKey::Character(s) if s.eq_ignore_ascii_case("tab") || s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab");

    if is_tab {
        candidates.push(KeybindChord {
            key: "tab".to_string(),
            ctrl,
            shift,
            alt,
        });
        if matches!(key, DomainKey::Character(s) if s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab") {
            candidates.push(KeybindChord {
                key: "tab".to_string(),
                ctrl,
                shift: true,
                alt,
            });
        }
    }

    match key {
        DomainKey::Character(c) => {
            let ch = c.chars().next().unwrap_or(' ');
            if ch.is_ascii_uppercase() {
                candidates.push(KeybindChord {
                    key: c.to_lowercase(),
                    ctrl,
                    shift: true,
                    alt,
                });
            } else {
                candidates.push(KeybindChord {
                    key: c.to_lowercase(),
                    ctrl,
                    shift,
                    alt,
                });
            }

            if c == "+" || c == "=" {
                candidates.push(KeybindChord { key: "+".to_string(), ctrl, shift, alt });
                candidates.push(KeybindChord { key: "=".to_string(), ctrl, shift, alt });
            }
            if c == "-" || c == "_" {
                candidates.push(KeybindChord { key: "-".to_string(), ctrl, shift, alt });
                candidates.push(KeybindChord { key: "_".to_string(), ctrl, shift, alt });
            }
            if c == "]" || c == "\u{1d}" {
                candidates.push(KeybindChord { key: "]".to_string(), ctrl, shift, alt });
            }
            if c == "}" {
                candidates.push(KeybindChord { key: "]".to_string(), ctrl, shift: true, alt });
            }
            if c == "[" || c == "\u{1b}" {
                candidates.push(KeybindChord { key: "[".to_string(), ctrl, shift, alt });
            }
            if c == "{" {
                candidates.push(KeybindChord { key: "[".to_string(), ctrl, shift: true, alt });
            }
        }
        DomainKey::Named(DomainNamedKey::Escape) => {
            candidates.push(KeybindChord { key: "escape".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::Enter) => {
            candidates.push(KeybindChord { key: "enter".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::Space) => {
            candidates.push(KeybindChord { key: "space".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::ArrowUp) => {
            candidates.push(KeybindChord { key: "arrowup".to_string(), ctrl, shift, alt });
            candidates.push(KeybindChord { key: "up".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::ArrowDown) => {
            candidates.push(KeybindChord { key: "arrowdown".to_string(), ctrl, shift, alt });
            candidates.push(KeybindChord { key: "down".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::ArrowLeft) => {
            candidates.push(KeybindChord { key: "arrowleft".to_string(), ctrl, shift, alt });
            candidates.push(KeybindChord { key: "left".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::ArrowRight) => {
            candidates.push(KeybindChord { key: "arrowright".to_string(), ctrl, shift, alt });
            candidates.push(KeybindChord { key: "right".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::PageUp) => {
            candidates.push(KeybindChord { key: "pageup".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::PageDown) => {
            candidates.push(KeybindChord { key: "pagedown".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::F2) => {
            candidates.push(KeybindChord { key: "f2".to_string(), ctrl, shift, alt });
        }
        DomainKey::Named(DomainNamedKey::Delete) => {
            candidates.push(KeybindChord { key: "delete".to_string(), ctrl, shift, alt });
        }
        _ => {}
    }

    let code_key = match code {
        DomainKeyCode::KeyA => Some("a"),
        DomainKeyCode::KeyB => Some("b"),
        DomainKeyCode::KeyC => Some("c"),
        DomainKeyCode::KeyD => Some("d"),
        DomainKeyCode::KeyE => Some("e"),
        DomainKeyCode::KeyF => Some("f"),
        DomainKeyCode::KeyG => Some("g"),
        DomainKeyCode::KeyH => Some("h"),
        DomainKeyCode::KeyI => Some("i"),
        DomainKeyCode::KeyJ => Some("j"),
        DomainKeyCode::KeyK => Some("k"),
        DomainKeyCode::KeyL => Some("l"),
        DomainKeyCode::KeyM => Some("m"),
        DomainKeyCode::KeyN => Some("n"),
        DomainKeyCode::KeyO => Some("o"),
        DomainKeyCode::KeyP => Some("p"),
        DomainKeyCode::KeyQ => Some("q"),
        DomainKeyCode::KeyR => Some("r"),
        DomainKeyCode::KeyS => Some("s"),
        DomainKeyCode::KeyT => Some("t"),
        DomainKeyCode::KeyU => Some("u"),
        DomainKeyCode::KeyV => Some("v"),
        DomainKeyCode::KeyW => Some("w"),
        DomainKeyCode::KeyX => Some("x"),
        DomainKeyCode::KeyY => Some("y"),
        DomainKeyCode::KeyZ => Some("z"),
        DomainKeyCode::Digit0 | DomainKeyCode::Numpad0 => Some("0"),
        DomainKeyCode::Digit1 | DomainKeyCode::Numpad1 => Some("1"),
        DomainKeyCode::Digit2 | DomainKeyCode::Numpad2 => Some("2"),
        DomainKeyCode::Digit3 | DomainKeyCode::Numpad3 => Some("3"),
        DomainKeyCode::Digit4 | DomainKeyCode::Numpad4 => Some("4"),
        DomainKeyCode::Digit5 | DomainKeyCode::Numpad5 => Some("5"),
        DomainKeyCode::Digit6 | DomainKeyCode::Numpad6 => Some("6"),
        DomainKeyCode::Digit7 | DomainKeyCode::Numpad7 => Some("7"),
        DomainKeyCode::Digit8 | DomainKeyCode::Numpad8 => Some("8"),
        DomainKeyCode::Digit9 | DomainKeyCode::Numpad9 => Some("9"),
        DomainKeyCode::BracketRight => Some("]"),
        DomainKeyCode::BracketLeft => Some("["),
        DomainKeyCode::Slash => Some("/"),
        DomainKeyCode::Comma => Some(","),
        DomainKeyCode::Tab => Some("tab"),
        DomainKeyCode::Escape => Some("escape"),
        DomainKeyCode::Enter => Some("enter"),
        DomainKeyCode::Space => Some("space"),
        DomainKeyCode::ArrowUp => Some("arrowup"),
        DomainKeyCode::ArrowDown => Some("arrowdown"),
        DomainKeyCode::ArrowLeft => Some("arrowleft"),
        DomainKeyCode::ArrowRight => Some("arrowright"),
        DomainKeyCode::PageUp => Some("pageup"),
        DomainKeyCode::PageDown => Some("pagedown"),
        DomainKeyCode::F2 => Some("f2"),
        DomainKeyCode::Delete => Some("delete"),
        _ => None,
    };

    if let Some(ck) = code_key {
        let code_chord = KeybindChord {
            key: ck.to_string(),
            ctrl,
            shift,
            alt,
        };
        if !candidates.contains(&code_chord) {
            candidates.push(code_chord);
        }
    }

    if *code == DomainKeyCode::Equal || *code == DomainKeyCode::NumpadAdd {
        candidates.push(KeybindChord { key: "=".to_string(), ctrl, shift, alt });
        candidates.push(KeybindChord { key: "+".to_string(), ctrl, shift, alt });
    }
    if *code == DomainKeyCode::Minus || *code == DomainKeyCode::NumpadSubtract {
        candidates.push(KeybindChord { key: "-".to_string(), ctrl, shift, alt });
        candidates.push(KeybindChord { key: "_".to_string(), ctrl, shift, alt });
    }
    if *code == DomainKeyCode::BracketRight {
        candidates.push(KeybindChord { key: "]".to_string(), ctrl, shift, alt });
    }
    if *code == DomainKeyCode::BracketLeft {
        candidates.push(KeybindChord { key: "[".to_string(), ctrl, shift, alt });
    }
    if *code == DomainKeyCode::ArrowRight {
        candidates.push(KeybindChord { key: "arrowright".to_string(), ctrl, shift, alt });
        candidates.push(KeybindChord { key: "right".to_string(), ctrl, shift, alt });
    }
    if *code == DomainKeyCode::ArrowLeft {
        candidates.push(KeybindChord { key: "arrowleft".to_string(), ctrl, shift, alt });
        candidates.push(KeybindChord { key: "left".to_string(), ctrl, shift, alt });
    }
    if *code == DomainKeyCode::ArrowUp {
        candidates.push(KeybindChord { key: "arrowup".to_string(), ctrl, shift, alt });
        candidates.push(KeybindChord { key: "up".to_string(), ctrl, shift, alt });
    }
    if *code == DomainKeyCode::ArrowDown {
        candidates.push(KeybindChord { key: "arrowdown".to_string(), ctrl, shift, alt });
        candidates.push(KeybindChord { key: "down".to_string(), ctrl, shift, alt });
    }

    candidates
}

/// Translates a domain keyboard event into a high-level application command using pre-compiled keybindings.
pub fn parse_key_command_with_compiled(
    input: &KeyPressInput,
    is_input_focused: bool,
    compiled: &CompiledKeybinds,
) -> Option<AppCommand> {
    // Escape always closes overlays/modals regardless of focus
    if matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
        || input.code == DomainKeyCode::Escape
    {
        return Some(AppCommand::CloseOverlay);
    }

    let candidates = extract_candidate_chords(input);

    for candidate in &candidates {
        if let Some(cmd) = compiled.get(candidate) {
            if is_input_focused && is_blocked_while_input_focused(candidate, cmd) {
                continue;
            }
            return Some(cmd);
        }
    }

    None
}

/// Translates a domain keyboard event into a high-level application command
/// using the supplied keybindings configuration map.
pub fn parse_key_command_with_config(
    input: &KeyPressInput,
    is_input_focused: bool,
    config: &HashMap<String, Vec<String>>,
) -> Option<AppCommand> {
    let compiled = CompiledKeybinds::compile(config);
    parse_key_command_with_compiled(input, is_input_focused, &compiled)
}

/// Returns `true` if `candidate` / `cmd` should be suppressed while a text input or multi-line
/// comment editor has keyboard focus so typing, cursor movement, word selection, and clipboard
/// shortcuts never leak into background thread/sidebar actions.
fn is_blocked_while_input_focused(candidate: &KeybindChord, cmd: AppCommand) -> bool {
    // Any chord without Ctrl or Alt (single keys, Shift+keys, Enter, Arrows, Tab, Delete, PageUp/Down)
    // is reserved for the focused text editor/input.
    if !candidate.ctrl && !candidate.alt {
        return true;
    }

    // Cursor movement, selection, and editing keys must never trigger app commands even with Ctrl/Alt
    // (e.g. Ctrl+ArrowLeft/Right word navigation, Ctrl+Backspace/Delete word deletion, Ctrl+Home/End).
    let k = candidate.key.as_str();
    if matches!(
        k,
        "arrowup"
            | "up"
            | "arrowdown"
            | "down"
            | "arrowleft"
            | "left"
            | "arrowright"
            | "right"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "backspace"
            | "delete"
            | "space"
    ) {
        return true;
    }

    // Standard clipboard / selection / undo shortcuts inside text editors
    if candidate.ctrl && !candidate.alt && !candidate.shift && matches!(k, "a" | "c" | "x" | "v" | "z" | "y") {
        return true;
    }

    // Background thread/post/scroll/tree commands that should not fire while editing text
    matches!(
        cmd,
        AppCommand::NavigateNext
            | AppCommand::NavigatePrev
            | AppCommand::NavigateNextNested
            | AppCommand::NavigatePrevNested
            | AppCommand::NavigateTop
            | AppCommand::NavigateBottom
            | AppCommand::ScrollSelectedToTop
            | AppCommand::ScrollSelectedToBottom
            | AppCommand::ScrollViewUp
            | AppCommand::ScrollViewDown
            | AppCommand::ScrollViewPageUp
            | AppCommand::ScrollViewPageDown
            | AppCommand::CollapseActiveTab
            | AppCommand::ExpandActiveTab
            | AppCommand::IncreaseIndent
            | AppCommand::DecreaseIndent
            | AppCommand::MoveTabUp
            | AppCommand::MoveTabDown
            | AppCommand::OpenSelected
            | AppCommand::OpenImageExternal
            | AppCommand::OpenFileExplorer
            | AppCommand::OpenThreadBackground
            | AppCommand::JumpBackward
            | AppCommand::JumpForward
            | AppCommand::DeleteSelectedPost
            | AppCommand::TogglePostYou
            | AppCommand::NavigateNextYouReply
            | AppCommand::NavigatePrevYouReply
            | AppCommand::QuoteSelectedPost
            | AppCommand::CopyPostText
            | AppCommand::CopyPostMedia
            | AppCommand::TogglePostNesting
            | AppCommand::ToggleSubNesting
            | AppCommand::ToggleInlineExpand
            | AppCommand::ToggleAllInlineExpand
            | AppCommand::ToggleImagesOnly
            | AppCommand::ToggleGallery
            | AppCommand::ToggleCatalog
            | AppCommand::NextPage
            | AppCommand::PrevPage
            | AppCommand::CycleCatalogSort
            | AppCommand::RefreshView
            | AppCommand::RefreshAllThreads
            | AppCommand::ToggleAutoUpdate
            | AppCommand::ArchiveRescan
    )
}

/// Translates a domain keyboard event using default keybindings.
pub fn parse_key_command(
    input: &KeyPressInput,
    is_input_focused: bool,
) -> Option<AppCommand> {
    let compiled = CompiledKeybinds::default();
    parse_key_command_with_compiled(input, is_input_focused, &compiled)
}

/// Snapshot of modal and overlay state needed to arbitrate a key press before global keybind matching.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyPressContext {
    pub settings_open: bool,
    pub delete_confirm_has_file: Option<bool>,
    pub qr_open: bool,
    pub qr_captcha_focused: bool,
    pub qr_captcha_complete: bool,
    pub is_input_focused: bool,
}

/// Pure domain outcome of arbitrating a key press across active modals, overlays, and global keybindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPressAction {
    None,
    Command(AppCommand),
    FocusWidget { reverse: bool },
    SettingsCycleTab { next: bool },
    SettingsSelectTabIndex(usize),
    ConfirmDelete { image_only: bool },
    QrPasteOrAttachClipboard,
    QrToggleSage,
    QrToggleSpoiler,
    QrToggleRandomizeFilename,
    QrTogglePin,
    QrToggleDetach,
    CaptchaUnfocus,
    CaptchaSelectDigit(usize),
    CaptchaMoveFocus { dx: i32, dy: i32 },
    CaptchaPrevTask,
    CaptchaActivateFocused,
    CaptchaSubmit,
}

/// Arbitrates a key press across active modal layers (`SettingsModal`, inline delete confirmation,
/// `QuickReply` composer, mouseless CAPTCHA wizard, and global `AppCommand` keybindings).
pub fn resolve_key_press(
    input: &KeyPressInput,
    ctx: KeyPressContext,
    compiled: &CompiledKeybinds,
) -> KeyPressAction {
    let key = &input.key;
    let code = &input.code;
    let ctrl = input.has_ctrl_or_cmd();
    let is_escape =
        matches!(key, DomainKey::Named(DomainNamedKey::Escape)) || *code == DomainKeyCode::Escape;
    let is_tab_key = *code == DomainKeyCode::Tab
        || matches!(key, DomainKey::Named(DomainNamedKey::Tab))
        || matches!(
            key,
            DomainKey::Character(s)
                if s.eq_ignore_ascii_case("tab")
                    || s.eq_ignore_ascii_case("backtab")
                    || s == "ISO_Left_Tab"
        );
    let is_backtab = input.shift
        || matches!(
            key,
            DomainKey::Character(s) if s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab"
        );

    // 1. Settings Modal keyboard navigation & background isolation
    if ctx.settings_open {
        if is_escape {
            return KeyPressAction::Command(AppCommand::CloseOverlay);
        }
        if ctrl && !input.alt {
            if is_tab_key {
                return KeyPressAction::SettingsCycleTab { next: !is_backtab };
            }
            if matches!(key, DomainKey::Named(DomainNamedKey::PageDown))
                || *code == DomainKeyCode::PageDown
            {
                return KeyPressAction::SettingsCycleTab { next: true };
            }
            if matches!(key, DomainKey::Named(DomainNamedKey::PageUp))
                || *code == DomainKeyCode::PageUp
            {
                return KeyPressAction::SettingsCycleTab { next: false };
            }
        }
        if input.alt && !ctrl && !input.shift {
            let digit_idx = match code {
                DomainKeyCode::Digit1 | DomainKeyCode::Numpad1 => Some(0),
                DomainKeyCode::Digit2 | DomainKeyCode::Numpad2 => Some(1),
                DomainKeyCode::Digit3 | DomainKeyCode::Numpad3 => Some(2),
                DomainKeyCode::Digit4 | DomainKeyCode::Numpad4 => Some(3),
                DomainKeyCode::Digit5 | DomainKeyCode::Numpad5 => Some(4),
                DomainKeyCode::Digit6 | DomainKeyCode::Numpad6 => Some(5),
                _ => match key {
                    DomainKey::Character(c) if c.len() == 1 => {
                        let ch = c.chars().next().unwrap_or('\0');
                        ('1'..='6').contains(&ch).then(|| (ch as u8 - b'1') as usize)
                    }
                    _ => None,
                },
            };
            if let Some(idx) = digit_idx {
                return KeyPressAction::SettingsSelectTabIndex(idx);
            }
        }
        if !ctrl && !input.alt && is_tab_key {
            return KeyPressAction::FocusWidget {
                reverse: is_backtab,
            };
        }
        return KeyPressAction::None;
    }

    // 2. Inline Post Delete Confirmation Bar keyboard handling
    if let Some(has_file) = ctx.delete_confirm_has_file {
        if is_escape {
            return KeyPressAction::Command(AppCommand::CloseOverlay);
        }
        if matches!(key, DomainKey::Named(DomainNamedKey::Enter)) || *code == DomainKeyCode::Enter {
            return KeyPressAction::ConfirmDelete {
                image_only: input.alt && has_file,
            };
        }
    }

    // 3. Quick Reply composer shortcuts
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
        if input.alt && !ctrl && !input.shift {
            let alt_ch = match code {
                DomainKeyCode::KeyS => Some('s'),
                DomainKeyCode::KeyP => Some('p'),
                DomainKeyCode::KeyF => Some('f'),
                DomainKeyCode::KeyI => Some('i'),
                DomainKeyCode::KeyD => Some('d'),
                _ => match key {
                    DomainKey::Character(s) if s.len() == 1 => {
                        s.chars().next().map(|c| c.to_ascii_lowercase())
                    }
                    _ => None,
                },
            };
            match alt_ch {
                Some('s') => return KeyPressAction::QrToggleSage,
                Some('p') => return KeyPressAction::QrToggleSpoiler,
                Some('f') => return KeyPressAction::QrToggleRandomizeFilename,
                Some('i') => return KeyPressAction::QrTogglePin,
                Some('d') => return KeyPressAction::QrToggleDetach,
                _ => {}
            }
        }
    }

    // 4. Mouseless CAPTCHA solver controls when CAPTCHA challenge is focused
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

    // 5. Global AppCommand lookup
    if let Some(cmd) = parse_key_command_with_compiled(input, ctx.is_input_focused, compiled) {
        KeyPressAction::Command(cmd)
    } else {
        KeyPressAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ctrl_tab_and_shift_tab() {
        let ctrl_tab = KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_ctrl();
        assert_eq!(
            parse_key_command(&ctrl_tab, false),
            Some(AppCommand::SelectNextTab)
        );

        let ctrl_shift_tab = ctrl_tab.clone().with_shift();
        assert_eq!(
            parse_key_command(&ctrl_shift_tab, false),
            Some(AppCommand::SelectPrevTab)
        );

        // Also works with Backtab keysym
        let backtab_key = KeyPressInput::char("Backtab", DomainKeyCode::Tab)
            .with_ctrl()
            .with_shift();
        assert_eq!(
            parse_key_command(&backtab_key, false),
            Some(AppCommand::SelectPrevTab)
        );
    }

    #[test]
    fn test_parse_vim_keys_ignore_in_input() {
        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);

        // Outside input: triggers NavigateNext
        assert_eq!(
            parse_key_command(&j_key, false),
            Some(AppCommand::NavigateNext)
        );

        // Inside input: ignored so user can type 'j'
        assert_eq!(parse_key_command(&j_key, true), None);
    }

    #[test]
    fn test_parse_ctrl_equals_minus_font_size() {
        // Ctrl+= / Ctrl++ -> IncreaseFontSize
        let eq_key = KeyPressInput::char("=", DomainKeyCode::Equal).with_ctrl();
        assert_eq!(
            parse_key_command(&eq_key, false),
            Some(AppCommand::IncreaseFontSize)
        );
        let plus_key = KeyPressInput::char("+", DomainKeyCode::Equal).with_ctrl();
        assert_eq!(
            parse_key_command(&plus_key, false),
            Some(AppCommand::IncreaseFontSize)
        );
        let numpad_add = KeyPressInput::char("+", DomainKeyCode::NumpadAdd).with_ctrl();
        assert_eq!(
            parse_key_command(&numpad_add, false),
            Some(AppCommand::IncreaseFontSize)
        );

        // Ctrl+- / Ctrl+_ -> DecreaseFontSize
        let minus_key = KeyPressInput::char("-", DomainKeyCode::Minus).with_ctrl();
        assert_eq!(
            parse_key_command(&minus_key, false),
            Some(AppCommand::DecreaseFontSize)
        );
        let underscore_key = KeyPressInput::char("_", DomainKeyCode::Minus).with_ctrl();
        assert_eq!(
            parse_key_command(&underscore_key, false),
            Some(AppCommand::DecreaseFontSize)
        );
        let numpad_sub = KeyPressInput::char("-", DomainKeyCode::NumpadSubtract).with_ctrl();
        assert_eq!(
            parse_key_command(&numpad_sub, false),
            Some(AppCommand::DecreaseFontSize)
        );

        // Ctrl+0 -> ResetFontSize
        let zero_key = KeyPressInput::char("0", DomainKeyCode::Digit0).with_ctrl();
        assert_eq!(
            parse_key_command(&zero_key, false),
            Some(AppCommand::ResetFontSize)
        );
    }

    #[test]
    fn test_escape_always_closes_overlay() {
        let esc = KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape);

        assert_eq!(
            parse_key_command(&esc, false),
            Some(AppCommand::CloseOverlay)
        );
        assert_eq!(
            parse_key_command(&esc, true),
            Some(AppCommand::CloseOverlay)
        );
    }

    #[test]
    fn test_parse_open_selected_key_o_and_enter() {
        let o_key = KeyPressInput::char("o", DomainKeyCode::KeyO);

        assert_eq!(
            parse_key_command(&o_key, false),
            Some(AppCommand::OpenSelected)
        );

        let enter_key = KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter);
        assert_eq!(
            parse_key_command(&enter_key, false),
            Some(AppCommand::OpenSelected)
        );

        // Inside text input: 'o' is ignored for typing
        assert_eq!(parse_key_command(&o_key, true), None);

        // Shift+O ('O') opens image externally
        let cap_o_key = KeyPressInput::char("O", DomainKeyCode::KeyO);
        assert_eq!(
            parse_key_command(&cap_o_key, false),
            Some(AppCommand::OpenImageExternal)
        );

        let shift_o = o_key.with_shift();
        assert_eq!(
            parse_key_command(&shift_o, false),
            Some(AppCommand::OpenImageExternal)
        );
    }

    #[test]
    fn test_parse_ctrl_e_open_file_explorer() {
        let ctrl_e = KeyPressInput::char("e", DomainKeyCode::KeyE).with_ctrl();

        assert_eq!(
            parse_key_command(&ctrl_e, false),
            Some(AppCommand::OpenFileExplorer)
        );
    }

    #[test]
    fn test_parse_ctrl_d_and_ctrl_u_page_scroll() {
        // Ctrl+d -> ScrollViewPageDown
        let ctrl_d = KeyPressInput::char("d", DomainKeyCode::KeyD).with_ctrl();
        assert_eq!(
            parse_key_command(&ctrl_d, false),
            Some(AppCommand::ScrollViewPageDown)
        );

        // PageDown -> ScrollViewPageDown
        let pagedown_key = KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown);
        assert_eq!(
            parse_key_command(&pagedown_key, false),
            Some(AppCommand::ScrollViewPageDown)
        );

        // Ctrl+u -> ScrollViewPageUp
        let u_key = KeyPressInput::char("u", DomainKeyCode::KeyU);
        assert_eq!(
            parse_key_command(&u_key.clone().with_ctrl(), false),
            Some(AppCommand::ScrollViewPageUp)
        );

        // PageUp -> ScrollViewPageUp
        let pageup_key = KeyPressInput::named(DomainNamedKey::PageUp, DomainKeyCode::PageUp);
        assert_eq!(
            parse_key_command(&pageup_key, false),
            Some(AppCommand::ScrollViewPageUp)
        );

        // Plain 'u' without Ctrl triggers ToggleAutoUpdate, not ScrollViewPageUp
        assert_eq!(
            parse_key_command(&u_key, false),
            Some(AppCommand::ToggleAutoUpdate)
        );
    }

    #[test]
    fn test_parse_t_and_b_scroll_selected() {
        let t_key = KeyPressInput::char("t", DomainKeyCode::KeyT);
        assert_eq!(
            parse_key_command(&t_key, false),
            Some(AppCommand::ScrollSelectedToTop)
        );

        let b_key = KeyPressInput::char("b", DomainKeyCode::KeyB);
        assert_eq!(
            parse_key_command(&b_key, false),
            Some(AppCommand::ScrollSelectedToBottom)
        );

        // Inside text inputs, 't' and 'b' must not trigger commands
        assert_eq!(parse_key_command(&t_key, true), None);
        assert_eq!(parse_key_command(&b_key, true), None);
    }

    #[test]
    fn test_parse_toggle_auto_update_key_u() {
        let u_key = KeyPressInput::char("u", DomainKeyCode::KeyU);
        assert_eq!(
            parse_key_command(&u_key, false),
            Some(AppCommand::ToggleAutoUpdate)
        );

        let cap_u_key = KeyPressInput::char("U", DomainKeyCode::KeyU);
        assert_eq!(
            parse_key_command(&cap_u_key, false),
            Some(AppCommand::ToggleAutoUpdate)
        );

        // Inside text input: 'u' is ignored for typing
        assert_eq!(parse_key_command(&u_key, true), None);
    }

    #[test]
    fn test_parse_toggle_inline_expand_key_e() {
        let e_key = KeyPressInput::char("e", DomainKeyCode::KeyE);
        assert_eq!(
            parse_key_command(&e_key, false),
            Some(AppCommand::ToggleInlineExpand)
        );

        let cap_e_key = KeyPressInput::char("E", DomainKeyCode::KeyE);
        assert_eq!(
            parse_key_command(&cap_e_key, false),
            Some(AppCommand::ToggleAllInlineExpand)
        );

        assert_eq!(
            parse_key_command(&e_key.with_shift(), false),
            Some(AppCommand::ToggleAllInlineExpand)
        );

        let x_key = KeyPressInput::char("x", DomainKeyCode::KeyX);
        assert_eq!(
            parse_key_command(&x_key, false),
            Some(AppCommand::CloseActiveTab)
        );
    }

    #[test]
    fn test_parse_video_controls() {
        let space_key = KeyPressInput::char(" ", DomainKeyCode::Space);
        assert_eq!(
            parse_key_command(&space_key, false),
            Some(AppCommand::ToggleVideoPlayback)
        );

        let m_key = KeyPressInput::char("m", DomainKeyCode::KeyM);
        assert_eq!(
            parse_key_command(&m_key, false),
            Some(AppCommand::ToggleVideoMute)
        );

        // Inside text inputs, space and 'm' must not trigger commands
        assert_eq!(parse_key_command(&space_key, true), None);
        assert_eq!(parse_key_command(&m_key, true), None);
    }

    #[test]
    fn test_parse_search_keybinds_slash_ctrl_f_n_and_capital_n() {
        // 1. Slash '/' opens search
        let slash_key = KeyPressInput::char("/", DomainKeyCode::Slash);
        assert_eq!(
            parse_key_command(&slash_key, false),
            Some(AppCommand::OpenSearch)
        );

        // Slash ignored inside text input so user can type '/'
        assert_eq!(parse_key_command(&slash_key, true), None);

        // 2. Ctrl+f focuses filter posts input even if an input was focused
        let ctrl_f = KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl();
        assert_eq!(
            parse_key_command(&ctrl_f, false),
            Some(AppCommand::FocusFilterInput)
        );
        assert_eq!(
            parse_key_command(&ctrl_f, true),
            Some(AppCommand::FocusFilterInput)
        );

        // 3. 'n' goes to next search result
        let n_key = KeyPressInput::char("n", DomainKeyCode::KeyN);
        assert_eq!(
            parse_key_command(&n_key, false),
            Some(AppCommand::FindNext)
        );

        // 4. 'N' (or Shift+n) goes to prev search result
        let cap_n_key = KeyPressInput::char("N", DomainKeyCode::KeyN);
        assert_eq!(
            parse_key_command(&cap_n_key, false),
            Some(AppCommand::FindPrev)
        );
        assert_eq!(
            parse_key_command(&n_key.with_shift(), false),
            Some(AppCommand::FindPrev)
        );
    }

    #[test]
    fn test_keybind_chord_parsing() {
        assert_eq!(
            KeybindChord::parse("Ctrl+Tab"),
            Some(KeybindChord { key: "tab".to_string(), ctrl: true, shift: false, alt: false })
        );
        assert_eq!(
            KeybindChord::parse("Ctrl+Shift+Tab"),
            Some(KeybindChord { key: "tab".to_string(), ctrl: true, shift: true, alt: false })
        );
        assert_eq!(
            KeybindChord::parse("j"),
            Some(KeybindChord { key: "j".to_string(), ctrl: false, shift: false, alt: false })
        );
        assert_eq!(
            KeybindChord::parse("G"),
            Some(KeybindChord { key: "g".to_string(), ctrl: false, shift: true, alt: false })
        );
        assert_eq!(
            KeybindChord::parse("Shift+g"),
            Some(KeybindChord { key: "g".to_string(), ctrl: false, shift: true, alt: false })
        );
        assert_eq!(
            KeybindChord::parse("Ctrl++"),
            Some(KeybindChord { key: "+".to_string(), ctrl: true, shift: false, alt: false })
        );
        assert_eq!(
            KeybindChord::parse("Down"),
            Some(KeybindChord { key: "arrowdown".to_string(), ctrl: false, shift: false, alt: false })
        );
    }

    #[test]
    fn test_user_configurable_keybinds_and_multi_keybind_per_action() {
        let mut custom_config = HashMap::new();
        // Multiple keybinds for the same action: "j", "Down", and "PageDown" all navigate next
        custom_config.insert("navigate_next".to_string(), vec!["j".to_string(), "Down".to_string(), "PageDown".to_string()]);
        // Multiple keybinds for CloseActiveTab: "Ctrl+w" and "Ctrl+q"
        custom_config.insert("close_active_tab".to_string(), vec!["Ctrl+w".to_string(), "Ctrl+q".to_string()]);

        // 1. "j" triggers NavigateNext
        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);
        assert_eq!(
            parse_key_command_with_config(&j_key, false, &custom_config),
            Some(AppCommand::NavigateNext)
        );

        // 2. "Down" (ArrowDown) ALSO triggers NavigateNext
        let down_key = KeyPressInput::named(DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown);
        assert_eq!(
            parse_key_command_with_config(&down_key, false, &custom_config),
            Some(AppCommand::NavigateNext)
        );

        // 3. "PageDown" ALSO triggers NavigateNext
        let pgdn_key = KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown);
        assert_eq!(
            parse_key_command_with_config(&pgdn_key, false, &custom_config),
            Some(AppCommand::NavigateNext)
        );

        // 4. "Ctrl+q" triggers CloseActiveTab
        let ctrl_q = KeyPressInput::char("q", DomainKeyCode::KeyQ).with_ctrl();
        assert_eq!(
            parse_key_command_with_config(&ctrl_q, false, &custom_config),
            Some(AppCommand::CloseActiveTab)
        );

        // 5. Changing an action's keybinding completely disables the old default key:
        // Rebinding navigate_next to ONLY "Ctrl+j" must mean 'j' no longer navigates next
        let mut rebind_config = HashMap::new();
        rebind_config.insert("navigate_next".to_string(), vec!["Ctrl+j".to_string()]);
        assert_eq!(
            parse_key_command_with_config(&j_key, false, &rebind_config),
            None,
            "Old default key 'j' must NOT trigger navigate_next when rebound"
        );
        assert_eq!(
            parse_key_command_with_config(&j_key.with_ctrl(), false, &rebind_config),
            Some(AppCommand::NavigateNext),
            "New keybinding 'Ctrl+j' must trigger navigate_next"
        );
    }

    #[test]
    fn test_parse_indent_and_outdent_keybinds() {
        // 1. Ctrl+] and Ctrl+[
        let bracket_right = KeyPressInput::char("]", DomainKeyCode::BracketRight).with_ctrl();
        let bracket_left = KeyPressInput::char("[", DomainKeyCode::BracketLeft).with_ctrl();
        assert_eq!(
            parse_key_command(&bracket_right, false),
            Some(AppCommand::IncreaseIndent)
        );
        assert_eq!(
            parse_key_command(&bracket_left, false),
            Some(AppCommand::DecreaseIndent)
        );

        // 2. Ctrl+Right and Ctrl+Left
        let arrow_right = KeyPressInput::named(DomainNamedKey::ArrowRight, DomainKeyCode::ArrowRight);
        let arrow_left = KeyPressInput::named(DomainNamedKey::ArrowLeft, DomainKeyCode::ArrowLeft);
        assert_eq!(
            parse_key_command(&arrow_right.clone().with_ctrl(), false),
            Some(AppCommand::IncreaseIndent)
        );
        assert_eq!(
            parse_key_command(&arrow_left.clone().with_ctrl(), false),
            Some(AppCommand::DecreaseIndent)
        );

        // 3. Alt+Right and Alt+Left
        assert_eq!(
            parse_key_command(&arrow_right.with_alt(), false),
            Some(AppCommand::IncreaseIndent)
        );
        assert_eq!(
            parse_key_command(&arrow_left.with_alt(), false),
            Some(AppCommand::DecreaseIndent)
        );
    }

    #[test]
    fn test_parse_copy_post_text_and_media_keybinds() {
        let y_key = KeyPressInput::char("y", DomainKeyCode::KeyY);
        let p_key = KeyPressInput::char("p", DomainKeyCode::KeyP);

        // Default 'y' -> CopyPostText
        assert_eq!(
            parse_key_command(&y_key, false),
            Some(AppCommand::CopyPostText)
        );
        // Ignored inside text input
        assert_eq!(parse_key_command(&y_key, true), None);

        // Default 'p' -> CopyPostMedia
        assert_eq!(
            parse_key_command(&p_key, false),
            Some(AppCommand::CopyPostMedia)
        );
        // Ignored inside text input
        assert_eq!(parse_key_command(&p_key, true), None);

        // User-configured override for copy_post_text and copy_post_media
        let mut custom = HashMap::new();
        custom.insert("copy_post_text".to_string(), vec!["Ctrl+y".to_string()]);
        custom.insert("copy_post_media".to_string(), vec!["Ctrl+p".to_string()]);

        assert_eq!(parse_key_command_with_config(&y_key, false, &custom), None);
        assert_eq!(
            parse_key_command_with_config(&y_key.with_ctrl(), false, &custom),
            Some(AppCommand::CopyPostText)
        );
        assert_eq!(parse_key_command_with_config(&p_key, false, &custom), None);
        assert_eq!(
            parse_key_command_with_config(&p_key.with_ctrl(), false, &custom),
            Some(AppCommand::CopyPostMedia)
        );
    }

    #[test]
    fn test_editor_navigation_and_editing_keys_do_not_leak_when_input_focused() {
        let enter = KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter);
        // Enter (without Ctrl) must not leak OpenSelected when focused in editor
        assert_eq!(parse_key_command(&enter, true), None);
        // Ctrl+Enter still submits post when focused in editor
        assert_eq!(
            parse_key_command(&enter.with_ctrl(), true),
            Some(AppCommand::SubmitPost)
        );

        // Arrow keys (plain, Ctrl+Arrows for word jump, Alt+Arrows) must not leak
        for (named, code) in [
            (DomainNamedKey::ArrowUp, DomainKeyCode::ArrowUp),
            (DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown),
            (DomainNamedKey::ArrowLeft, DomainKeyCode::ArrowLeft),
            (DomainNamedKey::ArrowRight, DomainKeyCode::ArrowRight),
        ] {
            let input = KeyPressInput::named(named, code);
            assert_eq!(parse_key_command(&input, true), None);
            assert_eq!(parse_key_command(&input.clone().with_ctrl(), true), None);
            assert_eq!(parse_key_command(&input.with_alt(), true), None);
        }

        // Tab & Shift+Tab must not leak when focused, while Ctrl+Tab still switches tabs
        let tab = KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab);
        assert_eq!(parse_key_command(&tab, true), None);
        assert_eq!(parse_key_command(&tab.clone().with_shift(), true), None);
        assert_eq!(
            parse_key_command(&tab.with_ctrl(), true),
            Some(AppCommand::SelectNextTab)
        );

        // Delete, Backspace, PageUp, PageDown, Home, End, Ctrl+d, Ctrl+u must not leak
        assert_eq!(
            parse_key_command(
                &KeyPressInput::named(DomainNamedKey::Delete, DomainKeyCode::Delete),
                true
            ),
            None
        );
        assert_eq!(
            parse_key_command(
                &KeyPressInput::named(DomainNamedKey::PageUp, DomainKeyCode::PageUp),
                true
            ),
            None
        );
        assert_eq!(
            parse_key_command(
                &KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown),
                true
            ),
            None
        );
        assert_eq!(
            parse_key_command(
                &KeyPressInput::char("d", DomainKeyCode::KeyD).with_ctrl(),
                true
            ),
            None
        );
        assert_eq!(
            parse_key_command(
                &KeyPressInput::char("u", DomainKeyCode::KeyU).with_ctrl(),
                true
            ),
            None
        );
        let alt_o = KeyPressInput::char("o", DomainKeyCode::KeyO).with_alt();
        assert_eq!(
            parse_key_command(&alt_o, false),
            Some(AppCommand::OpenThreadBackground)
        );
        assert_eq!(parse_key_command(&alt_o, true), None);
    }

    #[test]
    fn test_resolve_key_press_modal_arbitration() {
        let compiled = CompiledKeybinds::default();

        // 1. Settings modal captures keys, cycles tabs on Ctrl+Tab, selects tab on Alt+2, closes on Escape
        let settings_ctx = KeyPressContext {
            settings_open: true,
            ..Default::default()
        };
        assert_eq!(
            resolve_key_press(
                &KeyPressInput::char("j", DomainKeyCode::KeyJ),
                settings_ctx,
                &compiled
            ),
            KeyPressAction::None
        );
        assert_eq!(
            resolve_key_press(
                &KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_ctrl(),
                settings_ctx,
                &compiled
            ),
            KeyPressAction::SettingsCycleTab { next: true }
        );
        assert_eq!(
            resolve_key_press(
                &KeyPressInput::char("2", DomainKeyCode::Digit2).with_alt(),
                settings_ctx,
                &compiled
            ),
            KeyPressAction::SettingsSelectTabIndex(1)
        );
        assert_eq!(
            resolve_key_press(
                &KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
                settings_ctx,
                &compiled
            ),
            KeyPressAction::Command(AppCommand::CloseOverlay)
        );

        // 2. Delete confirmation bar handles Enter and Alt+Enter (when has_file = true)
        let del_ctx = KeyPressContext {
            delete_confirm_has_file: Some(true),
            ..Default::default()
        };
        let enter = KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter);
        assert_eq!(
            resolve_key_press(&enter, del_ctx, &compiled),
            KeyPressAction::ConfirmDelete { image_only: false }
        );
        assert_eq!(
            resolve_key_press(&enter.clone().with_alt(), del_ctx, &compiled),
            KeyPressAction::ConfirmDelete { image_only: true }
        );

        // 3. Mouseless CAPTCHA solver handles digits 1..9, h/j/k/l, Backspace, Enter
        let cap_ctx = KeyPressContext {
            qr_open: true,
            qr_captcha_focused: true,
            qr_captcha_complete: false,
            is_input_focused: false,
            ..Default::default()
        };
        assert_eq!(
            resolve_key_press(
                &KeyPressInput::char("3", DomainKeyCode::Digit3),
                cap_ctx,
                &compiled
            ),
            KeyPressAction::CaptchaSelectDigit(3)
        );
        assert_eq!(
            resolve_key_press(
                &KeyPressInput::char("l", DomainKeyCode::KeyL),
                cap_ctx,
                &compiled
            ),
            KeyPressAction::CaptchaMoveFocus { dx: 1, dy: 0 }
        );
        assert_eq!(
            resolve_key_press(&enter, cap_ctx, &compiled),
            KeyPressAction::CaptchaActivateFocused
        );
        let cap_done_ctx = KeyPressContext {
            qr_captcha_complete: true,
            ..cap_ctx
        };
        assert_eq!(
            resolve_key_press(&enter, cap_done_ctx, &compiled),
            KeyPressAction::CaptchaSubmit
        );
    }

    #[test]
    fn test_screenshot_commands_and_default_chords() {
        let cfg = default_keybinds();

        assert_eq!(
            parse_key_command_with_config(
                &KeyPressInput::char("s", DomainKeyCode::KeyS).with_alt(),
                false,
                &cfg
            ),
            Some(AppCommand::TogglePostSelection)
        );
        assert_eq!(
            parse_key_command_with_config(
                &KeyPressInput::char("S", DomainKeyCode::KeyS).with_shift(),
                false,
                &cfg
            ),
            Some(AppCommand::ScreenshotSelectedPosts)
        );
        assert_eq!(
            parse_key_command_with_config(
                &KeyPressInput::char("S", DomainKeyCode::KeyS)
                    .with_ctrl()
                    .with_shift(),
                false,
                &cfg
            ),
            Some(AppCommand::ScreenshotThread)
        );

        let settings = crate::model::settings::AppSettings::default();
        assert!(settings.screenshot_save_to_archive);
        assert!(settings.screenshot_copy_to_clipboard);
    }

    #[test]
    fn test_keybind_sections_partition_all_app_commands_exactly() {
        let mut seen = Vec::new();
        for section in AppCommand::KEYBIND_SECTIONS {
            for &cmd in section.commands {
                assert!(
                    !seen.contains(&cmd),
                    "Duplicate command {:?} in AppCommand::KEYBIND_SECTIONS",
                    cmd
                );
                assert!(!cmd.label().is_empty());
                seen.push(cmd);
            }
        }
        for &cmd in AppCommand::all() {
            assert!(
                seen.contains(&cmd),
                "AppCommand::{:?} ({}) is missing from AppCommand::KEYBIND_SECTIONS",
                cmd,
                cmd.action_name()
            );
        }
        assert_eq!(seen.len(), AppCommand::all().len());
    }
}
