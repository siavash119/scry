use std::path::PathBuf;
use iced::widget::Id;

use crate::gui::components::board_view::BoardMessage;
use crate::gui::components::container_merged_view::MergedPostItem;
use crate::gui::components::search_bar::SearchBarMessage;
use crate::gui::components::settings_modal::SettingsMessage;
use crate::gui::components::sidebar::SidebarMessage;
use crate::gui::components::PostStreamMessage;
use crate::gui::operation::{ExpandedMediaPlacement, WidgetPlacement};
use crate::model::api::index::IndexPage;
use crate::model::api::Thread;
use crate::model::command::AppCommand;
use crate::model::tab::TabId;

#[derive(Debug, Clone)]
pub enum Message {
    TabSelected(TabId),
    NavigateBack,
    NavigateForward,
    RefreshCurrentTab,
    AutoUpdateTick,
    AnimationTick,
    MediaDownloadTick,
    Settings(SettingsMessage),
    SidebarResizeStarted,
    SidebarResized(f32),
    SidebarResizeEnded,
    SidebarResizeReset,
    GifLoaded {
        path: PathBuf,
        animation: Result<crate::gui::gif::GifAnimation, String>,
    },
    PostBoundsResolved {
        placement: Option<WidgetPlacement>,
        is_nav_down: bool,
        scroller_id: Id,
    },
    ProcessPendingScroll,
    ProcessPendingFrameLifecycle,
    CheckMediaExpandedBounds(Vec<u64>),
    MediaExpandedBoundsResolved(Option<WidgetPlacement>),
    ExpandedMediaPlacementResolved {
        placement: Option<ExpandedMediaPlacement>,
        is_expanded: bool,
        is_selected_post: bool,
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
    ThreadAutoUpdated {
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        result: Result<Thread, String>,
    },
    KeyPressed {
        key: iced::keyboard::Key,
        code: iced::keyboard::key::Code,
        modifiers: iced::keyboard::Modifiers,
        is_input_focused: bool,
    },
    ModifiersChanged(iced::keyboard::Modifiers),
    TabBlinkTick,
    ScreenshotCompleted {
        tab_id: TabId,
        filename: String,
        copy_to_clipboard: bool,
        result: Result<crate::gui::screenshot::RenderedScreenshot, String>,
    },
    ExpireScreenshotStatus(TabId),
    CommandTriggered(AppCommand),
    Sidebar(SidebarMessage),
    Board(BoardMessage),
    Catalog(crate::gui::components::catalog_view::CatalogMessage),
    Archive(crate::gui::components::archive_view::ArchiveMessage),
    PostStream(PostStreamMessage),
    SearchBar(SearchBarMessage),
    BoardLoaded {
        tab_id: TabId,
        result: Result<IndexPage, String>,
    },
    ThreadLoaded {
        tab_id: TabId,
        result: Result<Thread, String>,
    },
    MergedLoaded {
        tab_id: TabId,
        result: Result<Vec<MergedPostItem>, String>,
    },
    CatalogLoaded {
        tab_id: TabId,
        result: Result<crate::model::api::catalog::CatalogResponse, String>,
    },
    ArchiveThreadsLoaded {
        tab_id: TabId,
        result: Result<(Vec<crate::model::db::ArchivedThreadRecord>, Vec<String>), String>,
    },
    ArchiveRescanComplete {
        tab_id: TabId,
        result: Result<(crate::model::db::ScanReport, Vec<crate::model::db::ArchivedThreadRecord>, Vec<String>), String>,
    },
    OpenArchive {
        board_code: Option<String>,
    },
    CatalogSortChanged(crate::gui::app::state::CatalogSort),
    OpenCatalog {
        board_code: String,
    },
    OriginalMediaDownloaded {
        tab_id: TabId,
        post_no: u64,
        result: Result<PathBuf, String>,
    },
    CopyMediaReady {
        tab_id: TabId,
        post_no: u64,
        result: Result<PathBuf, String>,
        clipboard_content: Option<iced::clipboard::Content>,
    },
    WindowResized {
        window_id: Option<iced::window::Id>,
        width: f32,
        height: f32,
    },
    WindowPositionUpdated {
        window_id: iced::window::Id,
        position: Option<iced::Point>,
    },
    QuickReply(crate::gui::components::quick_reply::QuickReplyMessage),
    MainWindowOpened(iced::window::Id),
    AppWindowOpened(iced::window::Id),
    QuickReplyWindowOpened(iced::window::Id),
    SettingsWindowOpened(iced::window::Id),
    WindowFocused(iced::window::Id),
    WindowScoped(iced::window::Id, Box<Message>),
    DragCursorMoved {
        window_id: iced::window::Id,
        position: iced::Point,
    },
    DragCursorLeftWindow(iced::window::Id),
    WindowClosed(iced::window::Id),
    FileDropped(PathBuf),
}
