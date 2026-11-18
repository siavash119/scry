pub mod message;
pub mod plugin;
pub mod state;
pub mod tasks;
pub mod update;

pub const CHAN_PLUGIN_ID: &str = "chan";

pub use crate::gui::components::chan_settings::{
    ChanSettingsState, ChanSettingsView, SettingsMessage,
};
pub use message::Message;
pub use state::{TabSession, is_post_visible, is_thread_visible};
pub use tasks::{
    download_and_load_clipboard_media, download_and_open_video, download_thread_post_original,
    load_media_clipboard_content,
};
pub use update::quick_reply::QUICK_REPLY_PANEL_KEY;

use std::collections::HashMap;
use std::path::PathBuf;

use bough_core::PluginTabStore;
use bough_iced::AppPalette;

use crate::model::api::ChanClient;
use crate::model::archive_store::ArchiveStore;
use crate::model::cookie_store::CookieStore;
use crate::model::filter::FilterRule;
use crate::model::settings::AppSettings;
use crate::model::tab::{ChanRoute, ChildThreadInfo, TabId, TabKind};

/// Zero-sync `Copy` topology view over [`bough_iced::ShellWorkspace`] scoped to [`ChanPlugin`].
pub type ChanTopology<'a> = bough_iced::PluginTopology<'a, ChanRoute>;

/// Declarative side-effect bundle returned by [`ChanPlugin`] update and lifecycle handlers.
pub type ChanOutcome = bough_iced::PluginOutcome<ChanRoute, Message>;

pub struct ChanPlugin {
    pub default_state: TabSession,
    pub settings: AppSettings,
    pub settings_state: ChanSettingsState,
    pub client: ChanClient,
    pub archive: ArchiveStore,
    pub is_refreshing: bool,
    pub current_modifiers: iced::keyboard::Modifiers,
    pub window_width: f32,
    pub window_height: f32,
    pub compiled_filters: Vec<FilterRule>,
    pub media_player: bough_iced::ExternalMediaPlayer,
    pub cookie_store: CookieStore,
    pub quick_reply_cache: crate::gui::components::quick_reply::QuickReplyComposerCache,
    pub last_clipboard_content: Option<iced::clipboard::Content>,
    pub plugin_ctx: Option<bough_iced::PluginContext>,
    pub pending_route_target_posts: HashMap<(String, u64), u64>,
}

impl Default for ChanPlugin {
    fn default() -> Self {
        Self::new_plugin()
    }
}

impl ChanPlugin {
    pub fn new_plugin() -> Self {
        Self::with_settings(AppSettings::default())
    }

    pub fn with_settings(settings: AppSettings) -> Self {
        let settings_state = ChanSettingsState::new(&settings);
        let compiled_filters = settings.compile_filters();
        let client = ChanClient::with_fixtures(settings.site.clone());
        let archive = ArchiveStore::new(&settings.storage_directory);
        let quick_reply_cache =
            crate::gui::components::quick_reply::QuickReplyComposerCache::default();
        let default_model = crate::model::session::TabSession {
            stream: bough_core::VirtualStream {
                viewport_width: (1280.0_f32 - 250.0).max(400.0),
                viewport_height: (840.0_f32 - 80.0).max(300.0),
                ..Default::default()
            },
            ..Default::default()
        };
        Self {
            default_state: TabSession::from_model(default_model),
            settings,
            settings_state,
            client,
            archive,
            is_refreshing: false,
            current_modifiers: iced::keyboard::Modifiers::empty(),
            window_width: 1030.0,
            window_height: 840.0,
            compiled_filters,
            media_player: bough_iced::ExternalMediaPlayer::new(),
            cookie_store: CookieStore::default(),
            quick_reply_cache,
            last_clipboard_content: None,
            plugin_ctx: None,
            pending_route_target_posts: HashMap::new(),
        }
    }

    pub fn is_sandboxed(&self) -> bool {
        self.plugin_ctx.as_ref().is_none_or(|c| c.is_sandboxed)
    }

    pub fn rebuild_client(&mut self) {
        let prev_private = self.client.private_bytes().clone();
        let mut next = if self.is_sandboxed() {
            ChanClient::with_fixtures(self.settings.site.clone())
        } else {
            ChanClient::new(self.settings.site.clone())
        };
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

    pub fn effective_palette(&self) -> AppPalette {
        self.plugin_ctx
            .as_ref()
            .map(|c| bough_iced::CustomColorsExt::to_palette(&c.effective_theme))
            .unwrap_or(bough_iced::DARK_PALETTE)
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

    /// Resolves the archive target directory corresponding to the active view:
    /// - Thread View: `{storage_dir}/{board}/{YYYY-MM}/{thread_no}`
    /// - Board View: `{storage_dir}/{board}`
    /// - Container View (with focused post): `{storage_dir}/{board}/{YYYY-MM}/{thread_no}`
    /// - Fallback: `{storage_dir}`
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
