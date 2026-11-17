use bough_core::MediaKey;
use iced::widget::Id;

use crate::gui::components::archive_view::ArchiveMessage;
use crate::gui::components::board_view::BoardMessage;
use crate::gui::components::catalog_view::CatalogMessage;
use crate::gui::components::container_merged_view::MergedPostItem;
use crate::gui::components::quick_reply::QuickReplyMessage;
use crate::gui::components::chan_settings::SettingsMessage;
use crate::gui::components::PostStreamMessage;
use bough_iced::{ExpandedMediaPlacement, GifAnimation, WidgetPlacement};
use crate::model::api::index::IndexPage;
use crate::model::api::Thread;
use crate::model::command::AppCommand;
use crate::model::tab::TabId;

#[derive(Debug, Clone)]
pub enum Message {
    RefreshCurrentTab,
    AutoUpdateTick,
    AnimationTick,
    MediaDownloadTick,
    Noop,
    Settings(SettingsMessage),
    GifLoaded {
        key: MediaKey,
        animation: Result<GifAnimation, String>,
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
    ScreenshotCompleted {
        tab_id: TabId,
        filename: String,
        copy_to_clipboard: bool,
        result: Result<crate::gui::screenshot::RenderedScreenshot, String>,
    },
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
        result: Result<
            (
                crate::model::db::ScanReport,
                Vec<crate::model::db::ArchivedThreadRecord>,
                Vec<String>,
            ),
            String,
        >,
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
        result: Result<MediaKey, String>,
    },
    CopyMediaReady {
        tab_id: TabId,
        post_no: u64,
        result: Result<MediaKey, String>,
        clipboard_content: Option<iced::clipboard::Content>,
    },
}
