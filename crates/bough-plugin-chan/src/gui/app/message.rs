use bough_core::MediaKey;
use bough_iced::{ExpandedMediaPlacement, ViewEvent, WidgetPlacement};
use bough_runtime::{ClipboardPayload, GifAnimation};
use iced::widget::Id;

use crate::core::{
    IngestionPhase, Message as CoreMessage, PreparedBoardData, PreparedCatalogData,
    PreparedMergedData, PreparedThreadData, PreparedThreadError,
};
use crate::gui::components::PostStreamMessage;
use crate::gui::components::archive_view::ArchiveMessage;
use crate::gui::components::board_view::BoardMessage;
use crate::gui::components::catalog_view::CatalogMessage;
use crate::gui::components::chan_settings::SettingsMessage;
use crate::gui::components::container_merged_view::MergedPostItem;
use crate::gui::components::quick_reply::QuickReplyMessage;
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage};
use crate::model::api::index::IndexPage;
use crate::model::api::{ChanTaskError, Thread};
use crate::model::command::AppCommand;
use crate::model::repository::ChanRepository;
use crate::model::tab::{ChildThreadInfo, TabId};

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
            Message::Board(b) => ViewEvent::Core(CoreMessage::Board(b)),
            Message::Catalog(c) => ViewEvent::Core(CoreMessage::Catalog(c)),
            Message::Archive(a) => ViewEvent::Core(CoreMessage::Archive(a)),
            Message::PostStream(ps) => ViewEvent::Core(CoreMessage::PostStream(ps)),
            Message::QuickReply(qr) => ViewEvent::Core(CoreMessage::QuickReply(qr)),
            Message::QuickReplyForTab(tid, qr) => {
                ViewEvent::Core(CoreMessage::QuickReplyForTab(tid, qr))
            }
            Message::PreparedBoardLoaded {
                tab_id,
                board_code,
                page,
                phase,
                result,
            } => ViewEvent::Core(CoreMessage::PreparedBoardLoaded {
                tab_id,
                board_code,
                page,
                phase,
                result,
            }),
            Message::PreparedThreadLoaded {
                tab_id,
                board_code,
                thread_no,
                is_auto_update,
                phase,
                result,
            } => ViewEvent::Core(CoreMessage::PreparedThreadLoaded {
                tab_id,
                board_code,
                thread_no,
                is_auto_update,
                phase,
                result,
            }),
            Message::PreparedMergedLoaded {
                tab_id,
                expected_child_ids,
                phase,
                result,
            } => ViewEvent::Core(CoreMessage::PreparedMergedLoaded {
                tab_id,
                expected_child_ids,
                phase,
                result,
            }),
            Message::PreparedCatalogLoaded {
                tab_id,
                board_code,
                phase,
                result,
            } => ViewEvent::Core(CoreMessage::PreparedCatalogLoaded {
                tab_id,
                board_code,
                phase,
                result,
            }),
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
        result: Result<crate::model::api::catalog::CatalogResponse, String>,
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
