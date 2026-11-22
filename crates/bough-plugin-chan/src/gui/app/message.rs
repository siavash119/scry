use bough_core::MediaKey;
use bough_iced::{ExpandedMediaPlacement, ViewEvent, WidgetPlacement};
use bough_runtime::{ClipboardPayload, GifAnimation};
use iced::widget::Id;

use crate::core::Message as CoreMessage;
use crate::gui::components::PostStreamMessage;
use crate::gui::components::archive_view::ArchiveMessage;
use crate::gui::components::board_view::BoardMessage;
use crate::gui::components::catalog_view::CatalogMessage;
use crate::gui::components::chan_settings::SettingsMessage;
use crate::gui::components::container_merged_view::MergedPostItem;
use crate::gui::components::quick_reply::QuickReplyMessage;
use crate::gui::iced_view::{
    ChanIcedEvent, ChanViewMessage, map_archive_ui_message, map_board_ui_message,
    map_catalog_ui_message, map_post_stream_ui_message, map_quick_reply_ui_message,
};
use crate::model::api::Thread;
use crate::model::api::index::IndexPage;
use crate::model::command::AppCommand;
use crate::model::tab::TabId;

/// Iced UI & test dispatch convenience enum wrapping both [`CoreMessage`] domain events and
/// [`ChanViewMessage`] presentation/bounds callbacks, converting into [`ChanIcedEvent`].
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
        result: Result<Thread, crate::model::api::ChanTaskError>,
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
        result: Result<Thread, crate::model::api::ChanTaskError>,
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
        clipboard_payload: Option<ClipboardPayload>,
    },
}

impl From<Message> for ChanIcedEvent {
    fn from(msg: Message) -> Self {
        match msg {
            Message::RefreshCurrentTab => ViewEvent::Core(CoreMessage::RefreshCurrentTab),
            Message::AutoUpdateTick => ViewEvent::Core(CoreMessage::AutoUpdateTick),
            Message::AnimationTick => ViewEvent::View(ChanViewMessage::AnimationTick),
            Message::MediaDownloadTick => ViewEvent::Core(CoreMessage::MediaDownloadTick),
            Message::Noop => ViewEvent::Core(CoreMessage::Noop),
            Message::Settings(s) => ViewEvent::Core(CoreMessage::Settings(s)),
            Message::GifLoaded { key, animation } => {
                ViewEvent::Core(CoreMessage::GifLoaded { key, animation })
            }
            Message::PostBoundsResolved {
                placement,
                is_nav_down,
                scroller_id,
            } => ViewEvent::View(ChanViewMessage::PostBoundsResolved {
                placement,
                is_nav_down,
                scroller_id,
            }),
            Message::ProcessPendingScroll => ViewEvent::View(ChanViewMessage::ProcessPendingScroll),
            Message::ProcessPendingFrameLifecycle => {
                ViewEvent::View(ChanViewMessage::ProcessPendingFrameLifecycle)
            }
            Message::CheckMediaExpandedBounds(p) => {
                ViewEvent::View(ChanViewMessage::CheckMediaExpandedBounds(p))
            }
            Message::MediaExpandedBoundsResolved(p) => {
                ViewEvent::View(ChanViewMessage::MediaExpandedBoundsResolved(p))
            }
            Message::ExpandedMediaPlacementResolved {
                placement,
                is_expanded,
                is_selected_post,
                scroller_id,
            } => ViewEvent::View(ChanViewMessage::ExpandedMediaPlacementResolved {
                placement,
                is_expanded,
                is_selected_post,
                scroller_id,
            }),
            Message::ExpandBoundsResolved {
                placement,
                scroller_id,
            } => ViewEvent::View(ChanViewMessage::ExpandBoundsResolved {
                placement,
                scroller_id,
            }),
            Message::CollapseBoundsResolved {
                placement,
                scroller_id,
            } => ViewEvent::View(ChanViewMessage::CollapseBoundsResolved {
                placement,
                scroller_id,
            }),
            Message::ScrollSelectedToTopResolved {
                placement,
                scroller_id,
            } => ViewEvent::View(ChanViewMessage::ScrollSelectedToTopResolved {
                placement,
                scroller_id,
            }),
            Message::ScrollSelectedToBottomResolved {
                placement,
                scroller_id,
            } => ViewEvent::View(ChanViewMessage::ScrollSelectedToBottomResolved {
                placement,
                scroller_id,
            }),
            Message::ThreadAutoUpdated {
                tab_id,
                board_code,
                thread_no,
                result,
            } => ViewEvent::Core(CoreMessage::ThreadAutoUpdated {
                tab_id,
                board_code,
                thread_no,
                result,
            }),
            Message::ScreenshotCompleted {
                tab_id,
                filename,
                copy_to_clipboard,
                result,
            } => ViewEvent::Core(CoreMessage::ScreenshotCompleted {
                tab_id,
                filename,
                copy_to_clipboard,
                result,
            }),
            Message::ExpireScreenshotStatus(tid) => {
                ViewEvent::Core(CoreMessage::ExpireScreenshotStatus(tid))
            }
            Message::CommandTriggered(cmd) => ViewEvent::Core(CoreMessage::CommandTriggered(cmd)),
            Message::Board(b) => map_board_ui_message(b),
            Message::Catalog(c) => map_catalog_ui_message(c),
            Message::Archive(a) => map_archive_ui_message(a),
            Message::PostStream(ps) => map_post_stream_ui_message(ps),
            Message::QuickReply(qr) => map_quick_reply_ui_message(None, qr),
            Message::QuickReplyForTab(tid, qr) => map_quick_reply_ui_message(Some(tid), qr),
            Message::BoardLoaded { tab_id, result } => {
                ViewEvent::Core(CoreMessage::BoardLoaded { tab_id, result })
            }
            Message::ThreadLoaded { tab_id, result } => {
                ViewEvent::Core(CoreMessage::ThreadLoaded { tab_id, result })
            }
            Message::MergedLoaded { tab_id, result } => {
                ViewEvent::Core(CoreMessage::MergedLoaded { tab_id, result })
            }
            Message::CatalogLoaded { tab_id, result } => {
                ViewEvent::Core(CoreMessage::CatalogLoaded { tab_id, result })
            }
            Message::ArchiveThreadsLoaded { tab_id, result } => {
                ViewEvent::Core(CoreMessage::ArchiveThreadsLoaded { tab_id, result })
            }
            Message::ArchiveRescanComplete { tab_id, result } => {
                ViewEvent::Core(CoreMessage::ArchiveRescanComplete { tab_id, result })
            }
            Message::OpenArchive { board_code } => {
                ViewEvent::Core(CoreMessage::OpenArchive { board_code })
            }
            Message::CatalogSortChanged(s) => ViewEvent::Core(CoreMessage::CatalogSortChanged(s)),
            Message::OpenCatalog { board_code } => {
                ViewEvent::Core(CoreMessage::OpenCatalog { board_code })
            }
            Message::OriginalMediaDownloaded {
                tab_id,
                post_no,
                result,
            } => ViewEvent::Core(CoreMessage::OriginalMediaDownloaded {
                tab_id,
                post_no,
                result,
            }),
            Message::CopyMediaReady {
                tab_id,
                post_no,
                result,
                clipboard_payload,
            } => ViewEvent::Core(CoreMessage::CopyMediaReady {
                tab_id,
                post_no,
                result,
                clipboard_payload,
            }),
        }
    }
}
