use crate::model::tab::TabId;
pub use bough_core::{
    DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput, KeybindAction, KeybindChord,
    compile_action_map, extract_candidate_chords, is_editing_chord_blocked_in_input,
    parse_action_with_compiled,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Grouping of [`AppCommand`] items for UI presentation in the Keybinds settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeybindSection {
    pub title: &'static str,
    pub commands: &'static [AppCommand],
}

/// Imageboard-specific commands owned by `ChanPlugin` (free of `BrowserShell` tab/window/search commands).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AppCommand {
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
    ToggleMediaZoom,
    ToggleVideoPlayback,
    ToggleVideoMute,
    NextPage,
    PrevPage,
    ToggleAutoUpdate,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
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
    FocusFilterInput,
    OpenArchive,
    ArchiveCycleBoard,
    ArchiveRescan,
    ArchiveToggleFullMedia,
    CycleCatalogSort,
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
}

impl AppCommand {
    pub const KEYBIND_SECTIONS: &'static [KeybindSection] = &[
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
                AppCommand::ToggleMediaZoom,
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
            title: "FILTER, ARCHIVE & REFRESH",
            commands: &[
                AppCommand::FocusFilterInput,
                AppCommand::RefreshView,
                AppCommand::RefreshAllThreads,
                AppCommand::ToggleAutoUpdate,
                AppCommand::OpenArchive,
                AppCommand::ArchiveCycleBoard,
                AppCommand::ArchiveRescan,
                AppCommand::ArchiveToggleFullMedia,
                AppCommand::OpenFileExplorer,
            ],
        },
    ];

    pub fn all() -> &'static [AppCommand] {
        &[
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
            AppCommand::ToggleMediaZoom,
            AppCommand::ToggleVideoPlayback,
            AppCommand::ToggleVideoMute,
            AppCommand::NextPage,
            AppCommand::PrevPage,
            AppCommand::ToggleAutoUpdate,
            AppCommand::IncreaseFontSize,
            AppCommand::DecreaseFontSize,
            AppCommand::ResetFontSize,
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
            AppCommand::FocusFilterInput,
            AppCommand::OpenArchive,
            AppCommand::ArchiveCycleBoard,
            AppCommand::ArchiveRescan,
            AppCommand::ArchiveToggleFullMedia,
            AppCommand::CycleCatalogSort,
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
        ]
    }

    pub fn action_name(&self) -> &'static str {
        match self {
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
            AppCommand::ToggleMediaZoom => "toggle_media_zoom",
            AppCommand::ToggleVideoPlayback => "toggle_video_playback",
            AppCommand::ToggleVideoMute => "toggle_video_mute",
            AppCommand::NextPage => "next_page",
            AppCommand::PrevPage => "prev_page",
            AppCommand::ToggleAutoUpdate => "toggle_auto_update",
            AppCommand::IncreaseFontSize => "increase_font_size",
            AppCommand::DecreaseFontSize => "decrease_font_size",
            AppCommand::ResetFontSize => "reset_font_size",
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
            AppCommand::FocusFilterInput => "focus_filter_input",
            AppCommand::OpenArchive => "open_archive",
            AppCommand::ArchiveCycleBoard => "archive_cycle_board",
            AppCommand::ArchiveRescan => "archive_rescan",
            AppCommand::ArchiveToggleFullMedia => "archive_toggle_full_media",
            AppCommand::CycleCatalogSort => "cycle_catalog_sort",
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
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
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
            AppCommand::ToggleMediaZoom => "Toggle Full-Resolution Media Zoom",
            AppCommand::ToggleVideoPlayback => "Play / Pause Video",
            AppCommand::ToggleVideoMute => "Toggle Video Mute",
            AppCommand::NextPage => "Next Board Index Page",
            AppCommand::PrevPage => "Previous Board Index Page",
            AppCommand::ToggleAutoUpdate => "Toggle Auto-Update",
            AppCommand::IncreaseFontSize => "Increase Font Size",
            AppCommand::DecreaseFontSize => "Decrease Font Size",
            AppCommand::ResetFontSize => "Reset Font Size",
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
            AppCommand::FocusFilterInput => "Focus Filter Posts Input",
            AppCommand::OpenArchive => "Open Local Archive",
            AppCommand::ArchiveCycleBoard => "Scroll Post Body to Bottom / Archive: Cycle Board",
            AppCommand::ArchiveRescan => "Archive: Rescan Local Archive",
            AppCommand::ArchiveToggleFullMedia => "Archive: Toggle Full Media Filter",
            AppCommand::CycleCatalogSort => "Cycle Catalog Sort Mode",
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
        }
    }

    pub fn from_action_name(name: &str) -> Option<Self> {
        match name {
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
            "toggle_media_zoom" | "stream_zoom_media" => Some(AppCommand::ToggleMediaZoom),
            "toggle_video_playback" => Some(AppCommand::ToggleVideoPlayback),
            "toggle_video_mute" => Some(AppCommand::ToggleVideoMute),
            "next_page" => Some(AppCommand::NextPage),
            "prev_page" => Some(AppCommand::PrevPage),
            "toggle_auto_update" => Some(AppCommand::ToggleAutoUpdate),
            "increase_font_size" => Some(AppCommand::IncreaseFontSize),
            "decrease_font_size" => Some(AppCommand::DecreaseFontSize),
            "reset_font_size" => Some(AppCommand::ResetFontSize),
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
            "focus_filter_input" => Some(AppCommand::FocusFilterInput),
            "open_archive" => Some(AppCommand::OpenArchive),
            "archive_cycle_board" => Some(AppCommand::ArchiveCycleBoard),
            "archive_rescan" => Some(AppCommand::ArchiveRescan),
            "archive_toggle_full_media" => Some(AppCommand::ArchiveToggleFullMedia),
            "cycle_catalog_sort" => Some(AppCommand::CycleCatalogSort),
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
            _ => None,
        }
    }

    /// Returns `true` when non-editing modifier chords bound to this command may fire while a text
    /// input or comment editor has focus (printable keys and standard text-editing navigation chords
    /// are still suppressed by [`is_editing_chord_blocked_in_input`]).
    pub fn is_allowed_while_input_focused(self) -> bool {
        matches!(
            self,
            AppCommand::SubmitPost
                | AppCommand::LoadCaptcha
                | AppCommand::ToggleCaptchaFocus
                | AppCommand::TogglePostPreview
                | AppCommand::FocusFilterInput
                | AppCommand::OpenArchive
                | AppCommand::IncreaseFontSize
                | AppCommand::DecreaseFontSize
                | AppCommand::ResetFontSize
                | AppCommand::ScreenshotThread
                | AppCommand::TogglePostSelection
                | AppCommand::ToggleSelectedOnly
                | AppCommand::ToggleQuickReply
        )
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
        Self {
            id,
            target_tab_id,
            command,
        }
    }
}

/// Pre-compiled lookup table mapping normalized [`KeybindChord`]s to [`AppCommand`]s.
pub type CompiledKeybinds = bough_core::CompiledKeybinds<AppCommand>;

impl KeybindAction for AppCommand {
    fn from_action_name(name: &str) -> Option<Self> {
        AppCommand::from_action_name(name)
    }

    fn default_keybinds() -> HashMap<String, Vec<String>> {
        default_keybinds()
    }

    fn is_blocked_while_input_focused(&self, candidate: &KeybindChord) -> bool {
        is_blocked_while_input_focused(candidate, *self)
    }

    fn close_overlay_action() -> Option<Self> {
        None
    }
}

/// Returns the default `ChanPlugin` keybindings map.
pub fn default_keybinds() -> HashMap<String, Vec<String>> {
    let mut m = HashMap::new();
    m.insert("navigate_next".to_string(), vec!["j".to_string()]);
    m.insert("navigate_prev".to_string(), vec!["k".to_string()]);
    m.insert("navigate_top".to_string(), vec!["g".to_string()]);
    m.insert(
        "navigate_bottom".to_string(),
        vec!["G".to_string(), "Shift+g".to_string()],
    );
    m.insert("scroll_selected_to_top".to_string(), vec!["t".to_string()]);
    m.insert(
        "scroll_selected_to_bottom".to_string(),
        vec!["b".to_string()],
    );
    m.insert(
        "open_selected".to_string(),
        vec!["o".to_string(), "Enter".to_string()],
    );
    m.insert(
        "open_thread_background".to_string(),
        vec!["Alt+o".to_string()],
    );
    m.insert(
        "open_image_external".to_string(),
        vec!["O".to_string(), "Shift+o".to_string()],
    );
    m.insert(
        "open_file_explorer".to_string(),
        vec!["Ctrl+e".to_string()],
    );
    m.insert("toggle_images_only".to_string(), vec!["i".to_string()]);
    m.insert("toggle_gallery".to_string(), vec!["v".to_string()]);
    m.insert(
        "toggle_selected_only".to_string(),
        vec!["Alt+v".to_string()],
    );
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
    m.insert(
        "toggle_all_inline_expand".to_string(),
        vec!["E".to_string(), "Shift+e".to_string()],
    );
    m.insert("toggle_media_zoom".to_string(), vec!["z".to_string()]);
    m.insert(
        "toggle_video_playback".to_string(),
        vec!["Space".to_string()],
    );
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
    m.insert(
        "focus_filter_input".to_string(),
        vec!["f".to_string(), "Ctrl+f".to_string()],
    );
    m.insert("toggle_auto_update".to_string(), vec!["u".to_string()]);
    m.insert(
        "increase_font_size".to_string(),
        vec!["Ctrl+=".to_string(), "Ctrl++".to_string()],
    );
    m.insert(
        "decrease_font_size".to_string(),
        vec!["Ctrl+-".to_string(), "Ctrl+_".to_string()],
    );
    m.insert("reset_font_size".to_string(), vec!["Ctrl+0".to_string()]);
    m.insert("toggle_post_nesting".to_string(), vec!["c".to_string()]);
    m.insert(
        "navigate_next_nested".to_string(),
        vec![
            "J".to_string(),
            "Shift+j".to_string(),
            "Shift+Down".to_string(),
        ],
    );
    m.insert(
        "navigate_prev_nested".to_string(),
        vec![
            "K".to_string(),
            "Shift+k".to_string(),
            "Shift+Up".to_string(),
        ],
    );
    m.insert(
        "toggle_sub_nesting".to_string(),
        vec!["C".to_string(), "Shift+c".to_string()],
    );
    m.insert("jump_backward".to_string(), vec!["Ctrl+o".to_string()]);
    m.insert("jump_forward".to_string(), vec!["Ctrl+i".to_string()]);
    m.insert("scroll_view_up".to_string(), vec!["ArrowUp".to_string()]);
    m.insert(
        "scroll_view_down".to_string(),
        vec!["ArrowDown".to_string()],
    );
    m.insert(
        "scroll_view_page_up".to_string(),
        vec!["Ctrl+u".to_string(), "PageUp".to_string()],
    );
    m.insert(
        "scroll_view_page_down".to_string(),
        vec!["Ctrl+d".to_string(), "PageDown".to_string()],
    );
    m.insert(
        "open_archive".to_string(),
        vec!["Ctrl+Shift+a".to_string()],
    );
    m.insert(
        "archive_cycle_board".to_string(),
        vec!["B".to_string(), "Shift+b".to_string()],
    );
    m.insert("archive_rescan".to_string(), vec!["Alt+r".to_string()]);
    m.insert(
        "archive_toggle_full_media".to_string(),
        vec!["F".to_string(), "Shift+f".to_string()],
    );
    m.insert("cycle_catalog_sort".to_string(), vec!["s".to_string()]);
    m.insert("quote_selected_post".to_string(), vec!["q".to_string()]);
    m.insert(
        "toggle_quick_reply".to_string(),
        vec!["Q".to_string(), "Shift+q".to_string(), "a".to_string()],
    );
    m.insert(
        "toggle_post_preview".to_string(),
        vec!["Ctrl+p".to_string()],
    );
    m.insert("load_captcha".to_string(), vec!["Ctrl+r".to_string()]);
    m.insert(
        "toggle_captcha_focus".to_string(),
        vec!["Ctrl+k".to_string()],
    );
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
pub fn compile_keybinds(
    config: &HashMap<String, Vec<String>>,
) -> HashMap<KeybindChord, AppCommand> {
    compile_action_map(config)
}

/// Translates a domain keyboard event into an [`AppCommand`] using pre-compiled keybindings.
pub fn parse_key_command_with_compiled(
    input: &KeyPressInput,
    is_input_focused: bool,
    compiled: &CompiledKeybinds,
) -> Option<AppCommand> {
    parse_action_with_compiled(input, is_input_focused, compiled)
}

/// Translates a domain keyboard event into an [`AppCommand`] using `config`.
pub fn parse_key_command_with_config(
    input: &KeyPressInput,
    is_input_focused: bool,
    config: &HashMap<String, Vec<String>>,
) -> Option<AppCommand> {
    let compiled = CompiledKeybinds::compile(config);
    parse_key_command_with_compiled(input, is_input_focused, &compiled)
}

fn is_blocked_while_input_focused(candidate: &KeybindChord, cmd: AppCommand) -> bool {
    if is_editing_chord_blocked_in_input(candidate) {
        return true;
    }
    !cmd.is_allowed_while_input_focused()
}

/// Translates a domain keyboard event using default `ChanPlugin` keybindings.
pub fn parse_key_command(input: &KeyPressInput, is_input_focused: bool) -> Option<AppCommand> {
    let compiled = CompiledKeybinds::default();
    parse_key_command_with_compiled(input, is_input_focused, &compiled)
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
/// `QuickReply` composer controls, and mouseless CAPTCHA wizard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPressAction {
    None,
    FocusWidget { reverse: bool },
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

/// Arbitrates a key press across active `ChanPlugin` modal layers (inline delete confirmation,
/// `QuickReply` composer controls, and mouseless CAPTCHA wizard), returning [`KeyPressAction::None`]
/// for all non-modal keys so `BrowserShell` and `ViewRouter` handle `ShellCommand` and `AppCommand` sequences.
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

    // 2. Quick Reply composer shortcuts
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

    #[test]
    fn test_parse_vim_keys_ignore_in_input() {
        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);
        assert_eq!(
            parse_key_command(&j_key, false),
            Some(AppCommand::NavigateNext)
        );
        assert_eq!(parse_key_command(&j_key, true), None);
    }

    #[test]
    fn test_parse_ctrl_equals_minus_font_size() {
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

        let zero_key = KeyPressInput::char("0", DomainKeyCode::Digit0).with_ctrl();
        assert_eq!(
            parse_key_command(&zero_key, false),
            Some(AppCommand::ResetFontSize)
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
        assert_eq!(parse_key_command(&o_key, true), None);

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
        let ctrl_d = KeyPressInput::char("d", DomainKeyCode::KeyD).with_ctrl();
        assert_eq!(
            parse_key_command(&ctrl_d, false),
            Some(AppCommand::ScrollViewPageDown)
        );

        let pagedown_key = KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown);
        assert_eq!(
            parse_key_command(&pagedown_key, false),
            Some(AppCommand::ScrollViewPageDown)
        );

        let u_key = KeyPressInput::char("u", DomainKeyCode::KeyU);
        assert_eq!(
            parse_key_command(&u_key.clone().with_ctrl(), false),
            Some(AppCommand::ScrollViewPageUp)
        );

        let pageup_key = KeyPressInput::named(DomainNamedKey::PageUp, DomainKeyCode::PageUp);
        assert_eq!(
            parse_key_command(&pageup_key, false),
            Some(AppCommand::ScrollViewPageUp)
        );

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

        assert_eq!(parse_key_command(&space_key, true), None);
        assert_eq!(parse_key_command(&m_key, true), None);
    }

    #[test]
    fn test_parse_filter_input_keybinds() {
        let ctrl_f = KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl();
        assert_eq!(
            parse_key_command(&ctrl_f, false),
            Some(AppCommand::FocusFilterInput)
        );
        assert_eq!(
            parse_key_command(&ctrl_f, true),
            Some(AppCommand::FocusFilterInput)
        );
    }

    #[test]
    fn test_user_configurable_keybinds_and_multi_keybind_per_action() {
        let mut custom_config = HashMap::new();
        custom_config.insert(
            "navigate_next".to_string(),
            vec!["j".to_string(), "Down".to_string(), "PageDown".to_string()],
        );

        let j_key = KeyPressInput::char("j", DomainKeyCode::KeyJ);
        assert_eq!(
            parse_key_command_with_config(&j_key, false, &custom_config),
            Some(AppCommand::NavigateNext)
        );

        let down_key = KeyPressInput::named(DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown);
        assert_eq!(
            parse_key_command_with_config(&down_key, false, &custom_config),
            Some(AppCommand::NavigateNext)
        );

        let pgdn_key = KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown);
        assert_eq!(
            parse_key_command_with_config(&pgdn_key, false, &custom_config),
            Some(AppCommand::NavigateNext)
        );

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
    fn test_parse_copy_post_text_and_media_keybinds() {
        let y_key = KeyPressInput::char("y", DomainKeyCode::KeyY);
        let p_key = KeyPressInput::char("p", DomainKeyCode::KeyP);

        assert_eq!(
            parse_key_command(&y_key, false),
            Some(AppCommand::CopyPostText)
        );
        assert_eq!(parse_key_command(&y_key, true), None);

        assert_eq!(
            parse_key_command(&p_key, false),
            Some(AppCommand::CopyPostMedia)
        );
        assert_eq!(parse_key_command(&p_key, true), None);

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
        assert_eq!(parse_key_command(&enter, true), None);
        assert_eq!(
            parse_key_command(&enter.with_ctrl(), true),
            Some(AppCommand::SubmitPost)
        );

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

        let tab = KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab);
        assert_eq!(parse_key_command(&tab, true), None);
        assert_eq!(parse_key_command(&tab.with_shift(), true), None);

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
