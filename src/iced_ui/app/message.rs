use std::path::PathBuf;
use iced::widget::Id;

use crate::iced_ui::components::board_view::BoardMessage;
use crate::iced_ui::components::container_merged_view::{ContainerMessage, MergedPostItem};
use crate::iced_ui::components::search_bar::SearchBarMessage;
use crate::iced_ui::components::sidebar::SidebarMessage;
use crate::iced_ui::components::thread_view::ThreadMessage;
use crate::iced_ui::operation::WidgetPlacement;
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
    OpenSettings,
    CloseSettings,
    ThemeSelected(String),
    CustomColorInputChanged { field: String, value: String },
    ResetCustomColors(String),
    SettingsStorageInputChanged(String),
    SaveStorageDirectory,
    ResetStorageDirectoryToDefault,
    OpenStorageDirectoryInFileManager,
    ToggleSettingsAutoArchive,
    ToggleSettingsAutoUpdate,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    ResetKeybindsToDefault,
    UpdateActionKeybinds { action: String, keys_str: String },
    SettingsTabSelected(crate::iced_ui::app::SettingsTab),
    FilterCategorySelected(String),
    FilterAction(iced::widget::text_editor::Action),
    UpdatePostFilter { category: String, filter_text: String },
    SavePostFilters,
    SidebarResizeStarted,
    SidebarResized(f32),
    SidebarResizeEnded,
    SidebarResizeReset,
    GifLoaded {
        path: PathBuf,
        animation: Result<crate::iced_ui::gif::GifAnimation, String>,
    },
    PostBoundsResolved {
        placement: Option<WidgetPlacement>,
        is_nav_down: bool,
        scroller_id: Id,
    },
    CheckPostScrollAfterLayout {
        target_id: Id,
        scroller_id: Id,
        retries: u8,
    },
    RetryCheckPostScroll {
        target_id: Id,
        scroller_id: Id,
        retries: u8,
    },
    CheckMediaExpandedBounds(Vec<u64>),
    MediaExpandedBoundsResolved(Option<WidgetPlacement>),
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
    CommandTriggered(AppCommand),
    Sidebar(SidebarMessage),
    Board(BoardMessage),
    Catalog(crate::iced_ui::components::catalog_view::CatalogMessage),
    Archive(crate::iced_ui::components::archive_view::ArchiveMessage),
    Thread(ThreadMessage),
    Container(ContainerMessage),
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
    CatalogSortChanged(crate::iced_ui::app::state::CatalogSort),
    OpenCatalog {
        board_code: String,
    },
    OriginalMediaDownloaded {
        tab_id: TabId,
        post_no: u64,
        result: Result<PathBuf, String>,
    },
    WindowResized {
        width: f32,
        height: f32,
    },
}
