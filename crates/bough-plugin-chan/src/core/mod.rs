//! Toolkit-independent `ChanCore` (`PluginCore`) owning URL claiming, `TabSession` state
//! orchestration, async Tokio tasks (`PluginTask`), `TabBadge` rollups, `Container` merged streams,
//! `PostDraft` / CAPTCHA / deletion workflows, declarative `ChanSettingsSection`s, `ScrollIntent`s,
//! `ClipboardPayload`/`ClipboardRead`, `FileDialog`s, `ChanScreenshotJob` resolution, and CLI dispatch.

pub mod geometry;
pub mod message;
pub mod plugin;
pub mod screenshot;
pub mod tasks;
pub mod update;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use bough_core::{CustomColors, KeyModifiers, PluginTabStore};
use bough_runtime::{
    ClipboardPayload, ExternalMediaPlayer, PluginContext, PluginOutcome, PluginTopology,
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind,
};

use crate::model::api::ChanClient;
use crate::model::archive_store::ArchiveStore;
use crate::model::cookie_store::CookieStore;
use crate::model::filter::FilterRule;
use crate::model::session::{NavTarget, NestedReplyPath, PendingFrameRequest};
use crate::model::settings::AppSettings;
use crate::model::tab::{ChanRoute, ChildThreadInfo, TabId, TabKind};

pub use message::{
    ArchiveMessage, BoardMessage, CatalogMessage, Message, PostStreamMessage, QuickReplyMessage,
    StreamViewport,
};
pub use crate::model::session::{TabSession, is_post_visible, is_thread_visible};
pub use crate::model::settings::{ChanSettingsState as GenericChanSettingsState, SettingsMessage};
pub use screenshot::{ChanScreenshotJob, RenderedScreenshot, resolve_screenshot_output_path};
pub use tasks::{
    download_and_load_clipboard_media_payload, download_and_open_video,
    download_thread_post_original, load_media_clipboard_payload,
};
pub use update::quick_reply::QUICK_REPLY_PANEL_KEY;

pub const CHAN_PLUGIN_ID: &str = "chan";

pub type ChanSettingsState = crate::model::settings::ChanSettingsState<String>;
pub type ChanTopology<'a> = PluginTopology<'a, ChanRoute>;
pub type ChanOutcome = PluginOutcome<ChanRoute, Message>;

/// Presentation-cache synchronization hints emitted by [`ChanCore`] during domain updates and
/// drained by toolkit `PluginView` adapters (such as `ChanIcedView`).
#[derive(Debug, Clone)]
pub enum ViewSyncHint {
    EnsureTab {
        tab_id: TabId,
        is_private: bool,
    },
    EnsurePostAt {
        tab_id: TabId,
        is_private: bool,
        idx: usize,
    },
    EnsurePostNo {
        tab_id: TabId,
        is_private: bool,
        post_no: u64,
    },
    EnsureNestedPath {
        tab_id: TabId,
        is_private: bool,
        path: NestedReplyPath,
        post_no: u64,
    },
    HydrateNavTarget {
        tab_id: TabId,
        is_private: bool,
        tab_kind: TabKind,
        nav: NavTarget,
    },
    SyncDraftEditor {
        tab_id: TabId,
        is_private: bool,
    },
    RebuildComments {
        tab_id: TabId,
        is_private: bool,
    },
    InvalidateAllExpandedMediaLayouts,
    InvalidateTabAllLayouts(TabId),
    InvalidateTabPostLayout {
        tab_id: TabId,
        post_no: u64,
    },
    WarmCaptchaChallenge {
        tab_id: TabId,
    },
    SyncGif(bough_core::MediaKey),
}

/// Toolkit-independent imageboard and local SQLite archiver core plugin (`PluginCore`).
pub struct ChanCore {
    pub default_state: TabSession,
    pub settings: AppSettings,
    pub settings_state: ChanSettingsState,
    pub client: ChanClient,
    pub archive: ArchiveStore,
    pub is_refreshing: bool,
    pub current_modifiers: KeyModifiers,
    pub window_width: f32,
    pub window_height: f32,
    pub compiled_filters: Vec<FilterRule>,
    pub media_player: ExternalMediaPlayer,
    pub cookie_store: CookieStore,
    pub last_clipboard_payload: Option<ClipboardPayload>,
    pub plugin_ctx: Option<PluginContext>,
    pub pending_route_target_posts: HashMap<(String, u64), u64>,
    pub pending_post_url_lookups: std::collections::HashSet<(String, u64)>,
    view_hints: Mutex<Vec<ViewSyncHint>>,
}

impl Default for ChanCore {
    fn default() -> Self {
        Self::new_plugin()
    }
}

impl ChanCore {
    pub fn new() -> Self {
        Self::new_plugin()
    }

    pub fn new_plugin() -> Self {
        Self::with_settings(AppSettings::default())
    }

    pub fn with_settings(settings: AppSettings) -> Self {
        let settings_state = ChanSettingsState::new(&settings);
        let compiled_filters = settings.compile_filters();
        let client = ChanClient::with_fixtures(settings.site.clone());
        settings.apply_to_client(&client);
        let archive = ArchiveStore::new(&settings.storage_directory);
        let default_state = TabSession {
            show_archive_subposts: settings.show_archive_subposts,
            stream: bough_core::VirtualStream {
                viewport_width: (1280.0_f32 - 250.0).max(400.0),
                viewport_height: (840.0_f32 - 80.0).max(300.0),
                ..Default::default()
            },
            ..Default::default()
        };
        Self {
            default_state,
            settings,
            settings_state,
            client,
            archive,
            is_refreshing: false,
            current_modifiers: KeyModifiers::EMPTY,
            window_width: 1030.0,
            window_height: 840.0,
            compiled_filters,
            media_player: ExternalMediaPlayer::new(),
            cookie_store: CookieStore::default(),
            last_clipboard_payload: None,
            plugin_ctx: None,
            pending_route_target_posts: HashMap::new(),
            pending_post_url_lookups: std::collections::HashSet::new(),
            view_hints: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn push_view_hint(&self, hint: ViewSyncHint) {
        if let Ok(mut guard) = self.view_hints.lock() {
            guard.push(hint);
        }
    }

    pub fn take_view_hints(&self) -> Vec<ViewSyncHint> {
        if let Ok(mut guard) = self.view_hints.lock() {
            std::mem::take(&mut *guard)
        } else {
            Vec::new()
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn view_hints_len(&self) -> usize {
        self.view_hints.lock().map_or(0, |g| g.len())
    }

    pub fn is_sandboxed(&self) -> bool {
        self.plugin_ctx.as_ref().is_none_or(|c| c.is_sandboxed)
    }

    pub fn should_use_fixture_transport(&self) -> bool {
        self.is_sandboxed() && !self.settings.site.is_loopback()
    }

    pub(crate) fn effective_client_external_archives(
        &self,
    ) -> Vec<crate::model::api::ExternalArchiveProvider> {
        if self.is_sandboxed() {
            self.settings
                .external_archives
                .iter()
                .filter(|p| p.is_loopback())
                .cloned()
                .collect()
        } else {
            self.settings.external_archives.clone()
        }
    }

    pub fn rebuild_client(&mut self) {
        let prev_private = self.client.private_bytes().clone();
        let mut next = if self.should_use_fixture_transport() {
            ChanClient::with_fixtures(self.settings.site.clone())
        } else {
            ChanClient::new_with_rate_limits(
                self.settings.site.clone(),
                self.settings.rate_limit_config(),
            )
        };
        next.share_rate_limiter_from(&self.client);
        self.settings.apply_to_client(&next);
        next.set_external_archives(self.effective_client_external_archives());
        next.bind_private_bytes(prev_private);
        self.client = next;
    }

    pub fn rebuild_archive(&mut self) {
        self.archive = ArchiveStore::new(&self.settings.storage_directory);
    }

    pub fn default_storage_directory(&self) -> PathBuf {
        self.plugin_ctx
            .as_ref()
            .map(|c| c.default_data_subdir("storage"))
            .unwrap_or_else(AppSettings::default_storage_dir)
    }

    pub fn default_screenshots_directory(&self) -> PathBuf {
        self.plugin_ctx
            .as_ref()
            .map(|c| c.default_data_subdir("screenshots"))
            .unwrap_or_else(AppSettings::default_screenshots_dir)
    }

    pub fn effective_theme_colors(&self) -> CustomColors {
        self.plugin_ctx
            .as_ref()
            .map(|c| c.effective_theme.clone())
            .unwrap_or_default()
    }

    pub fn scroller_kind_for_tab_kind(tab_kind: &TabKind) -> Option<StreamScrollerKind> {
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(StreamScrollerKind::Thread),
            TabKind::View(ChanRoute::Board { .. }) => Some(StreamScrollerKind::Board),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(StreamScrollerKind::Catalog),
            TabKind::Container => Some(StreamScrollerKind::Container),
            TabKind::View(ChanRoute::Archive { .. }) => Some(StreamScrollerKind::Archive),
            _ => None,
        }
    }

    /// Consumes a queued [`PendingFrameRequest`] on `tab_id` and translates it into a toolkit-free [`ScrollIntent`].
    pub fn take_pending_frame_scroll_intent(
        &self,
        tabs: &mut PluginTabStore<TabSession>,
        tab_id: TabId,
        tab_kind: &TabKind,
    ) -> Option<ScrollIntent> {
        let scroller = Self::scroller_kind_for_tab_kind(tab_kind)?;
        let request = tabs.get_mut(tab_id)?.take_pending_frame_request()?;
        let op = match request {
            PendingFrameRequest::ScrollToPost(post_no) => ScrollOp::AlignItem {
                item_key: post_no,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top: true },
            },
            PendingFrameRequest::CheckExpandedMedia(path) => {
                let item_key = *path.first()?;
                let (is_expanded, is_selected) = tabs
                    .get(tab_id)
                    .map(|s| {
                        (
                            s.is_media_path_expanded(&path),
                            s.is_focused_media_path(tab_kind, &path, &self.compiled_filters),
                        )
                    })
                    .unwrap_or((false, false));
                let sub_path = (path.len() > 1).then_some(path);
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Media,
                    mode: ScrollAlignMode::ExpandedMedia {
                        is_expanded,
                        is_selected,
                    },
                }
            }
            PendingFrameRequest::CheckExpandedCard(path) => {
                let item_key = *path.first()?;
                let sub_path = (path.len() > 1).then_some(path);
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::ExpandedCard,
                }
            }
            PendingFrameRequest::CheckCollapsedCard(path) => {
                let item_key = *path.first()?;
                let sub_path = (path.len() > 1).then_some(path);
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::CollapsedCard,
                }
            }
        };
        Some(ScrollIntent {
            tab_id,
            scroller,
            op,
        })
    }

    pub fn tab_kind(topo: ChanTopology<'_>, tab_id: TabId) -> Option<TabKind> {
        if topo.is_container(tab_id) {
            Some(TabKind::Container)
        } else if let Some(route) = topo.route(tab_id) {
            Some(TabKind::View(route.clone()))
        } else if topo
            .workspace
            .get_tab(tab_id)
            .is_some_and(|n| matches!(n.kind, bough_core::ShellTabKind::Blank))
        {
            Some(TabKind::Blank)
        } else {
            None
        }
    }

    pub fn active_tab_kind(topo: ChanTopology<'_>) -> Option<(TabId, TabKind)> {
        let id = topo.active_tab?;
        Some((id, Self::tab_kind(topo, id)?))
    }

    pub fn is_replaceable_blank(topo: ChanTopology<'_>, tab_id: TabId) -> bool {
        topo.workspace
            .get_tab(tab_id)
            .is_some_and(|n| {
                matches!(n.kind, bough_core::ShellTabKind::Blank) && n.children.is_empty()
            })
    }

    pub fn tab_unread_count(topo: ChanTopology<'_>, tab_id: TabId) -> usize {
        topo.tab_badge(tab_id).map_or(0, |b| b.primary_count)
    }

    pub fn tab_unread_you_count(topo: ChanTopology<'_>, tab_id: TabId) -> usize {
        topo.tab_badge(tab_id).map_or(0, |b| b.highlight_count)
    }

    pub fn is_tab_dead(topo: ChanTopology<'_>, tab_id: TabId) -> bool {
        topo.tab_badge(tab_id)
            .is_some_and(|b| b.alert_label.as_deref() == Some("404"))
    }

    pub fn collect_child_threads(
        topo: ChanTopology<'_>,
        container_id: TabId,
    ) -> Vec<ChildThreadInfo> {
        let container_is_private = topo.is_tab_private(container_id);
        topo.container_children(container_id)
            .into_iter()
            .filter_map(|(cid, route)| {
                if let ChanRoute::Thread {
                    board_code,
                    thread_no,
                    title,
                    site,
                } = route
                {
                    Some(ChildThreadInfo {
                        tab_id: cid,
                        board_code: board_code.clone(),
                        thread_no: *thread_no,
                        title: title.clone(),
                        site: site.clone(),
                        is_private: container_is_private || topo.is_tab_private(cid),
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn is_tab_private(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> bool {
        tabs.is_tab_private(tab_id) || topo.is_tab_private(tab_id)
    }

    pub fn is_active_context_private(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> bool {
        topo.workspace
            .focused_window()
            .is_some_and(|w| w.is_private_window())
            || topo
                .active_tab
                .is_some_and(|id| self.is_tab_private(tabs, topo, id))
    }

    /// Returns `Some(&self.archive)` for public tabs and `None` for private tabs so private tabs
    /// never read or write local archive files or SQLite state.
    pub fn archive_for_tab(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Option<&ArchiveStore> {
        (!self.is_tab_private(tabs, topo, tab_id)).then_some(&self.archive)
    }

    /// Resolves the archive target directory corresponding to the active view.
    pub fn active_target_archive_dir(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> PathBuf {
        let storage_dir = self.settings.storage_directory.clone();
        let store = if self.archive.storage_dir() == storage_dir {
            self.archive.clone()
        } else {
            ArchiveStore::new(&storage_dir)
        };
        if let Some((active_id, kind)) = Self::active_tab_kind(topo) {
            match kind {
                TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                }) => {
                    let op_time = tabs
                        .get(active_id)
                        .and_then(|s| s.thread_data())
                        .and_then(|t| t.op().map(|op| op.time))
                        .unwrap_or(1729324800);
                    store.resolve_thread_dir(&board_code, op_time, thread_no)
                }
                TabKind::View(ChanRoute::Board { board_code, .. }) => {
                    storage_dir.join(ArchiveStore::clean_board(&board_code))
                }
                TabKind::Container => {
                    if let Some(state) = tabs.get(active_id)
                        && let Some(item) = state.merged_posts().get(state.focused_idx)
                    {
                        store.resolve_thread_dir(&item.board_code, item.post.time, item.thread_no)
                    } else {
                        storage_dir
                    }
                }
                TabKind::View(ChanRoute::Archive { board_code }) => {
                    if let Some(b) = board_code {
                        storage_dir.join(ArchiveStore::clean_board(&b))
                    } else {
                        storage_dir
                    }
                }
                _ => storage_dir,
            }
        } else {
            storage_dir
        }
    }
}
