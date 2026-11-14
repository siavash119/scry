pub mod message;
pub mod state;
pub mod tasks;
pub mod update;
pub mod view;

pub use crate::gui::components::settings_modal::{
    SettingsMessage, SettingsModal, SettingsModalState, SettingsTab,
};
pub use message::Message;
pub use state::{is_post_visible, is_thread_visible, TabSession};
pub use tasks::{
    download_and_load_clipboard_media, download_and_open_video, download_thread_post_original,
    load_media_clipboard_content,
};

use std::collections::HashMap;
use std::path::PathBuf;
use iced::{Subscription, Task};

use crate::gui::app::tasks::{fetch_archive_threads, fetch_board, fetch_catalog, fetch_container, fetch_thread};
use crate::gui::components::navbar::Navbar;
use crate::gui::components::sidebar::{DropTarget, SidebarMessage};
use crate::gui::video::VideoPlayer;
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};

#[derive(Debug, Clone)]
pub struct TabBlinkState {
    pub tab_id: TabId,
    pub start_time: std::time::Instant,
}

#[derive(Debug, Clone)]
pub struct AppWindowState {
    pub window_id: iced::window::Id,
    pub tab_tree: TabTree,
    pub sidebar_url_input: String,
    pub sidebar_visible: bool,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub window_width: f32,
    pub window_height: f32,
    pub window_position: Option<iced::Point>,
}

pub struct IcedApp {
    pub tab_tree: TabTree,
    pub settings: AppSettings,
    pub navbar: Navbar,
    pub tab_states: HashMap<TabId, TabSession>,
    pub default_state: TabSession,
    pub sidebar_url_input: String,
    pub is_refreshing: bool,
    pub sidebar_visible: bool,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub video_player: Option<VideoPlayer>,
    pub gif_cache: HashMap<PathBuf, crate::gui::gif::GifAnimation>,
    pub animation_start: std::time::Instant,
    pub pending_drag_tab: Option<TabId>,
    pub pending_drag_origin: Option<iced::Point>,
    pub dragged_tab: Option<TabId>,
    pub dragged_source_window: Option<iced::window::Id>,
    pub drop_target: Option<DropTarget>,
    pub drop_target_window: Option<iced::window::Id>,
    pub drag_outside_sidebar: bool,
    pub is_resizing_sidebar: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub active_palette: crate::gui::theme::AppPalette,
    pub settings_modal: SettingsModalState,
    pub compiled_filters: Vec<crate::model::filter::FilterRule>,
    pub compiled_keybinds: crate::model::command::CompiledKeybinds,
    pub window_width: f32,
    pub window_height: f32,
    pub window_position: Option<iced::Point>,
    pub tab_blink: Option<TabBlinkState>,
    pub current_modifiers: iced::keyboard::Modifiers,
    pub last_clipboard_content: Option<iced::clipboard::Content>,
    pub cookie_store: crate::model::cookie_store::CookieStore,
    pub quick_reply_window: crate::gui::components::quick_reply::QuickReplyWindowState,
    pub settings_window_id: Option<iced::window::Id>,
    pub settings_window_width: f32,
    pub settings_window_height: f32,
    pub main_window_id: Option<iced::window::Id>,
    pub app_windows: HashMap<iced::window::Id, AppWindowState>,
    pub app_window_order: Vec<iced::window::Id>,
    pub closed_tab_sessions: HashMap<TabId, TabSession>,
}

impl IcedApp {
    pub fn new() -> (Self, Task<Message>) {
        Self::new_with_tree(TabTree::load_or_default())
    }

    pub fn new_private() -> (Self, Task<Message>) {
        let mut tree = TabTree::new_private_window();
        tree.add_private_tab(None, "New Tab".to_string(), TabKind::Blank);
        Self::new_with_tree(tree)
    }

    pub fn boot_daemon() -> (Self, Task<Message>) {
        let (mut app, initial_task) = Self::new();
        let mut tasks = vec![initial_task];
        if app.main_window_id.is_none() {
            let (main_id, open_task) = iced::window::open(iced::window::Settings {
                size: iced::Size::new(1280.0, 840.0),
                position: iced::window::Position::Centered,
                #[cfg(target_os = "linux")]
                platform_specific: iced::window::settings::PlatformSpecific {
                    application_id: "rschan".to_string(),
                    override_redirect: false,
                },
                ..Default::default()
            });
            app.main_window_id = Some(main_id);
            if !app.app_window_order.contains(&main_id) {
                app.app_window_order.insert(0, main_id);
            }
            tasks.insert(0, open_task.map(Message::MainWindowOpened));
        }
        (app, Task::batch(tasks))
    }

    pub fn boot_daemon_private() -> (Self, Task<Message>) {
        let (mut app, initial_task) = Self::new_private();
        let mut tasks = vec![initial_task];
        if app.main_window_id.is_none() {
            let (main_id, open_task) = iced::window::open(iced::window::Settings {
                size: iced::Size::new(1280.0, 840.0),
                position: iced::window::Position::Centered,
                #[cfg(target_os = "linux")]
                platform_specific: iced::window::settings::PlatformSpecific {
                    application_id: "rschan".to_string(),
                    override_redirect: false,
                },
                ..Default::default()
            });
            app.main_window_id = Some(main_id);
            if !app.app_window_order.contains(&main_id) {
                app.app_window_order.insert(0, main_id);
            }
            tasks.insert(0, open_task.map(Message::MainWindowOpened));
        }
        (app, Task::batch(tasks))
    }

    fn initial_fetch_task_for_tree(
        tab_tree: &TabTree,
        storage_dir: PathBuf,
    ) -> Task<Message> {
        if let Some(tab) = tab_tree.get_active_tab() {
            let tab_id = tab.id;
            let is_private = tab_tree.is_private_window || tab.is_private;
            let fetch_dir = if is_private {
                None
            } else {
                Some(storage_dir.clone())
            };
            match &tab.kind {
                TabKind::Board {
                    board_code, page, ..
                } => fetch_board(tab_id, board_code, *page, fetch_dir),
                TabKind::Catalog { board_code, .. } => {
                    fetch_catalog(tab_id, board_code, fetch_dir)
                }
                TabKind::Thread {
                    board_code,
                    thread_no,
                    ..
                } => fetch_thread(tab_id, board_code, *thread_no, fetch_dir),
                TabKind::Container => fetch_container(tab_id, tab_tree, tab.id, fetch_dir),
                TabKind::Archive { board_code } => {
                    fetch_archive_threads(tab_id, board_code.clone(), storage_dir)
                }
                _ => Task::none(),
            }
        } else {
            Task::none()
        }
    }

    pub fn new_with_tree(mut tab_tree: TabTree) -> (Self, Task<Message>) {
        let settings = AppSettings::load_or_default();
        if tab_tree.session_path.is_none() {
            tab_tree.session_path = settings.session_path.clone();
        }
        let cookie_store = crate::model::cookie_store::CookieStore::load_or_default(
            settings.config_path.as_deref(),
        );
        let active_palette = settings.resolve_palette();
        let video_player = VideoPlayer::new().ok();
        let storage_dir = settings.storage_directory.clone();
        let mut settings_modal = SettingsModalState::new(&settings);
        settings_modal.sync_cookies(&cookie_store);
        let compiled_filters = settings.compile_filters();
        let compiled_keybinds = settings.compile_keybinds();

        let secondary_snapshots = std::mem::take(&mut tab_tree.secondary_windows);
        let has_active_tab = tab_tree.get_active_tab().is_some();
        let mut tasks = vec![Self::initial_fetch_task_for_tree(
            &tab_tree,
            storage_dir.clone(),
        )];

        let mut tab_states = HashMap::new();
        for (&id, node) in &tab_tree.nodes {
            if node.unread_count > 0 || node.unread_you_count > 0 || node.is_dead {
                let state = TabSession {
                    unread_count: node.unread_count,
                    unread_you_count: node.unread_you_count,
                    is_dead: node.is_dead,
                    viewport_width: (1280.0_f32 - 250.0).max(400.0),
                    viewport_height: (840.0_f32 - 80.0).max(300.0),
                    ..Default::default()
                };
                tab_states.insert(id, state);
            }
        }

        let quick_reply_window = crate::gui::components::quick_reply::QuickReplyWindowState {
            width: settings.quick_reply_width.max(320.0),
            height: settings.quick_reply_height.max(240.0),
            ..Default::default()
        };
        let settings_window_width = settings.settings_window_width.max(540.0);
        let settings_window_height = settings.settings_window_height.max(420.0);
        let mut app = Self {
            tab_tree,
            settings,
            navbar: Navbar::new(),
            tab_states,
            default_state: TabSession {
                viewport_width: (1280.0_f32 - 250.0).max(400.0),
                viewport_height: (840.0_f32 - 80.0).max(300.0),
                ..Default::default()
            },
            sidebar_url_input: String::new(),
            is_refreshing: has_active_tab,
            sidebar_visible: true,
            is_search_open: false,
            is_history_open: false,
            video_player,
            gif_cache: HashMap::new(),
            animation_start: std::time::Instant::now(),
            pending_drag_tab: None,
            pending_drag_origin: None,
            dragged_tab: None,
            dragged_source_window: None,
            drop_target: None,
            drop_target_window: None,
            drag_outside_sidebar: false,
            is_resizing_sidebar: false,
            context_menu_tab: None,
            renaming_tab: None,
            renaming_title: String::new(),
            active_palette,
            settings_modal,
            compiled_filters,
            compiled_keybinds,
            window_width: 1280.0,
            window_height: 840.0,
            window_position: None,
            tab_blink: None,
            current_modifiers: iced::keyboard::Modifiers::empty(),
            last_clipboard_content: None,
            cookie_store,
            quick_reply_window,
            settings_window_id: None,
            settings_window_width,
            settings_window_height,
            main_window_id: None,
            app_windows: HashMap::new(),
            app_window_order: Vec::new(),
            closed_tab_sessions: HashMap::new(),
        };
        if let Some(active_id) = app.tab_tree.active_tab_id {
            app.load_you_posts_for_tab(active_id);
        }

        if !secondary_snapshots.is_empty() {
            let (main_id, main_open_task) = iced::window::open(iced::window::Settings {
                size: iced::Size::new(1280.0, 840.0),
                position: iced::window::Position::Centered,
                #[cfg(target_os = "linux")]
                platform_specific: iced::window::settings::PlatformSpecific {
                    application_id: "rschan".to_string(),
                    override_redirect: false,
                },
                ..Default::default()
            });
            app.main_window_id = Some(main_id);
            app.app_window_order.push(main_id);
            tasks.insert(0, main_open_task.map(Message::MainWindowOpened));

            for snap in secondary_snapshots {
                let next_id = app.max_next_tab_id();
                let w_width = (snap.width as f32).max(480.0);
                let w_height = (snap.height as f32).max(360.0);
                let w_sidebar = snap.sidebar_visible;
                let sec_tree = TabTree::from_window_snapshot(snap, next_id);
                for (&id, node) in &sec_tree.nodes {
                    if node.unread_count > 0 || node.unread_you_count > 0 || node.is_dead {
                        app.tab_states.insert(
                            id,
                            TabSession {
                                unread_count: node.unread_count,
                                unread_you_count: node.unread_you_count,
                                is_dead: node.is_dead,
                                viewport_width: (w_width - 250.0).max(400.0),
                                viewport_height: (w_height - 80.0).max(300.0),
                                ..Default::default()
                            },
                        );
                    }
                }
                if let Some(active_id) = sec_tree.active_tab_id {
                    app.load_you_posts_for_tab(active_id);
                }
                tasks.push(Self::initial_fetch_task_for_tree(
                    &sec_tree,
                    storage_dir.clone(),
                ));
                let (sec_id, sec_open_task) = iced::window::open(iced::window::Settings {
                    size: iced::Size::new(w_width, w_height),
                    position: iced::window::Position::Default,
                    #[cfg(target_os = "linux")]
                    platform_specific: iced::window::settings::PlatformSpecific {
                        application_id: "rschan".to_string(),
                        override_redirect: false,
                    },
                    ..Default::default()
                });
                tasks.push(sec_open_task.map(Message::AppWindowOpened));
                app.app_window_order.push(sec_id);
                app.app_windows.insert(
                    sec_id,
                    AppWindowState {
                        window_id: sec_id,
                        tab_tree: sec_tree,
                        sidebar_url_input: String::new(),
                        sidebar_visible: w_sidebar,
                        is_search_open: false,
                        is_history_open: false,
                        context_menu_tab: None,
                        renaming_tab: None,
                        renaming_title: String::new(),
                        window_width: w_width,
                        window_height: w_height,
                        window_position: None,
                    },
                );
            }
            app.sync_global_next_tab_id();
        }

        (app, Task::batch(tasks))
    }

    pub fn open_app_window_count(&self) -> usize {
        (usize::from(self.main_window_id.is_some()) + self.app_windows.len()).max(1)
    }

    pub fn is_app_window(&self, window_id: iced::window::Id) -> bool {
        self.main_window_id == Some(window_id) || self.app_windows.contains_key(&window_id)
    }

    pub fn ensure_primary_window_id(&mut self) -> iced::window::Id {
        if let Some(id) = self.main_window_id {
            if !self.app_window_order.contains(&id) {
                self.app_window_order.insert(0, id);
            }
            id
        } else {
            let (id, _) = iced::window::open(iced::window::Settings::default());
            self.main_window_id = Some(id);
            self.app_window_order.insert(0, id);
            id
        }
    }

    pub fn max_next_tab_id(&self) -> u64 {
        let mut next = self.tab_tree.next_id_value();
        for w in self.app_windows.values() {
            next = next.max(w.tab_tree.next_id_value());
        }
        next
    }

    pub fn sync_global_next_tab_id(&mut self) {
        let next = self.max_next_tab_id();
        self.tab_tree.bump_next_id(next);
        for w in self.app_windows.values_mut() {
            w.tab_tree.bump_next_id(next);
        }
    }

    pub fn find_node_any_window(&self, id: TabId) -> Option<&crate::model::tab::TabNode> {
        self.tab_tree
            .get_node(id)
            .or_else(|| self.app_windows.values().find_map(|w| w.tab_tree.get_node(id)))
    }

    pub fn tab_tree_for_window(&self, window_id: iced::window::Id) -> Option<&TabTree> {
        if self.main_window_id == Some(window_id) {
            Some(&self.tab_tree)
        } else {
            self.app_windows.get(&window_id).map(|w| &w.tab_tree)
        }
    }

    pub fn window_owning_tab(&self, id: TabId) -> Option<iced::window::Id> {
        if self.tab_tree.nodes.contains_key(&id) {
            return self.main_window_id;
        }
        self.app_windows
            .iter()
            .find_map(|(&wid, w)| w.tab_tree.nodes.contains_key(&id).then_some(wid))
    }

    pub fn can_move_tab_to_new_window_any_window(&self, id: TabId) -> bool {
        if self.tab_tree.nodes.contains_key(&id) {
            return self.tab_tree.can_move_to_new_window(id);
        }
        self.app_windows
            .values()
            .find(|w| w.tab_tree.nodes.contains_key(&id))
            .is_some_and(|w| w.tab_tree.can_move_to_new_window(id))
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        if let Some(node) = self.tab_tree.get_node(tab_id) {
            return self.tab_tree.is_private_window || node.is_private;
        }
        for w in self.app_windows.values() {
            if let Some(node) = w.tab_tree.get_node(tab_id) {
                return w.tab_tree.is_private_window || node.is_private;
            }
        }
        self.tab_tree.is_private_window
    }

    pub fn is_active_context_private(&self) -> bool {
        self.tab_tree.is_private_window
            || self
                .tab_tree
                .get_active_tab()
                .is_some_and(|t| t.is_private)
    }

    pub fn fetch_storage_dir_for_tab(&self, tab_id: TabId) -> Option<PathBuf> {
        if self.is_tab_private(tab_id) {
            None
        } else {
            Some(self.settings.storage_directory.clone())
        }
    }

    pub fn media_storage_dir_for_tab(&self, tab_id: TabId) -> PathBuf {
        if self.is_tab_private(tab_id) {
            PathBuf::from(crate::model::archive_store::PRIVATE_MEDIA_ROOT)
        } else {
            self.settings.storage_directory.clone()
        }
    }

    pub fn has_any_open_private_window(&self) -> bool {
        self.tab_tree.is_private_window
            || self.app_windows.values().any(|w| w.tab_tree.is_private_window)
    }

    pub fn has_any_open_private_tab_or_window(&self) -> bool {
        self.has_any_open_private_window()
            || self.tab_tree.nodes.values().any(|n| n.is_private)
            || self
                .app_windows
                .values()
                .any(|w| w.tab_tree.nodes.values().any(|n| n.is_private))
    }

    pub fn clear_all_private_history_and_media(&mut self) {
        self.tab_tree.clear_all_private_closed_history();
        for w in self.app_windows.values_mut() {
            w.tab_tree.clear_all_private_closed_history();
        }
        self.prune_closed_tab_sessions();
        if !self.has_any_open_private_tab_or_window() {
            crate::gui::media::clear_private_media_cache();
            self.gif_cache
                .retain(|p, _| !crate::model::archive_store::ArchiveStore::is_private_path(p));
        }
    }

    pub fn cleanup_private_history_if_last_private_window_closed(&mut self) {
        if !self.has_any_open_private_window() {
            self.clear_all_private_history_and_media();
        }
    }

    /// Switches active application window state to `target_window_id`, swapping the previously
    /// active window into `self.app_windows` while keeping shared closed-history stacks and
    /// monotonic `TabId` allocation on `self.tab_tree`.
    pub fn focus_app_window(&mut self, target_window_id: iced::window::Id) -> bool {
        if self.main_window_id == Some(target_window_id) {
            return true;
        }
        let Some(mut target_state) = self.app_windows.remove(&target_window_id) else {
            return false;
        };
        let next_id = self.max_next_tab_id();
        let closed_tabs = std::mem::take(&mut self.tab_tree.closed_tabs);
        let closed_windows = std::mem::take(&mut self.tab_tree.closed_windows);
        let private_closed_tabs = std::mem::take(&mut self.tab_tree.private_closed_tabs);
        let private_closed_windows = std::mem::take(&mut self.tab_tree.private_closed_windows);
        let session_path = self.tab_tree.session_path.clone();

        if let Some(old_main_id) = self.main_window_id {
            let mut old_tree = std::mem::take(&mut self.tab_tree);
            old_tree.bump_next_id(next_id);
            self.app_windows.insert(
                old_main_id,
                AppWindowState {
                    window_id: old_main_id,
                    tab_tree: old_tree,
                    sidebar_url_input: std::mem::take(&mut self.sidebar_url_input),
                    sidebar_visible: self.sidebar_visible,
                    is_search_open: self.is_search_open,
                    is_history_open: self.is_history_open,
                    context_menu_tab: self.context_menu_tab.take(),
                    renaming_tab: self.renaming_tab.take(),
                    renaming_title: std::mem::take(&mut self.renaming_title),
                    window_width: self.window_width,
                    window_height: self.window_height,
                    window_position: self.window_position,
                },
            );
        }

        target_state.tab_tree.closed_tabs = closed_tabs;
        target_state.tab_tree.closed_windows = closed_windows;
        target_state.tab_tree.private_closed_tabs = private_closed_tabs;
        target_state.tab_tree.private_closed_windows = private_closed_windows;
        target_state.tab_tree.session_path = session_path;
        target_state.tab_tree.bump_next_id(next_id);

        self.tab_tree = target_state.tab_tree;
        self.sidebar_url_input = target_state.sidebar_url_input;
        self.sidebar_visible = target_state.sidebar_visible;
        self.is_search_open = target_state.is_search_open;
        self.is_history_open = target_state.is_history_open;
        self.context_menu_tab = target_state.context_menu_tab;
        self.renaming_tab = target_state.renaming_tab;
        self.renaming_title = target_state.renaming_title;
        self.window_width = target_state.window_width;
        self.window_height = target_state.window_height;
        self.window_position = target_state.window_position;
        self.main_window_id = Some(target_window_id);
        true
    }

    pub fn sync_and_save_session(&mut self) {
        self.sync_global_next_tab_id();
        if !self.tab_tree.is_private_window {
            let mut secondary = Vec::new();
            for &win_id in &self.app_window_order {
                if Some(win_id) != self.main_window_id
                    && let Some(w) = self.app_windows.get(&win_id)
                    && !w.tab_tree.is_private_window
                {
                    secondary.push(w.tab_tree.to_window_snapshot(
                        w.window_width as u32,
                        w.window_height as u32,
                        w.sidebar_visible,
                    ));
                }
            }
            self.tab_tree.secondary_windows = secondary;
            let _ = self.tab_tree.save_session();
        } else {
            let mut regular_win_ids = self.app_window_order.iter().copied().filter(|&wid| {
                Some(wid) != self.main_window_id
                    && self
                        .app_windows
                        .get(&wid)
                        .is_some_and(|w| !w.tab_tree.is_private_window)
            });
            if let Some(first_reg_id) = regular_win_ids.next()
                && let Some(first_reg) = self.app_windows.get(&first_reg_id)
            {
                let mut save_tree = first_reg.tab_tree.clone();
                save_tree.session_path = self.tab_tree.session_path.clone();
                save_tree.closed_tabs = self.tab_tree.closed_tabs.clone();
                save_tree.closed_windows = self.tab_tree.closed_windows.clone();
                let mut secondary = Vec::new();
                for wid in regular_win_ids {
                    if let Some(w) = self.app_windows.get(&wid) {
                        secondary.push(w.tab_tree.to_window_snapshot(
                            w.window_width as u32,
                            w.window_height as u32,
                            w.sidebar_visible,
                        ));
                    }
                }
                save_tree.secondary_windows = secondary;
                let _ = save_tree.save_session();
            }
        }
    }

    pub fn prune_closed_tab_sessions(&mut self) {
        let mut retained = std::collections::HashSet::new();
        for entry in self
            .tab_tree
            .closed_tabs
            .iter()
            .chain(self.tab_tree.private_closed_tabs.iter())
        {
            for node in &entry.subtree.nodes {
                retained.insert(node.id);
            }
        }
        for entry in self
            .tab_tree
            .closed_windows
            .iter()
            .chain(self.tab_tree.private_closed_windows.iter())
        {
            for &id in entry.window.nodes.keys() {
                retained.insert(id);
            }
        }
        self.closed_tab_sessions.retain(|id, _| retained.contains(id));
    }

    pub fn spawn_new_window_with_tree(
        &mut self,
        mut tree: TabTree,
        width: f32,
        height: f32,
        sidebar_visible: bool,
    ) -> (iced::window::Id, Task<Message>) {
        self.ensure_primary_window_id();
        let next_id = self.max_next_tab_id();
        tree.bump_next_id(next_id);

        let w = width.max(480.0);
        let h = height.max(360.0);
        let (win_id, open_task) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(w, h),
            position: iced::window::Position::Default,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: "rschan".to_string(),
                override_redirect: false,
            },
            ..Default::default()
        });

        self.app_window_order.push(win_id);
        self.app_windows.insert(
            win_id,
            AppWindowState {
                window_id: win_id,
                tab_tree: tree,
                sidebar_url_input: String::new(),
                sidebar_visible,
                is_search_open: false,
                is_history_open: false,
                context_menu_tab: None,
                renaming_tab: None,
                renaming_title: String::new(),
                window_width: w,
                window_height: h,
                window_position: None,
            },
        );
        self.focus_app_window(win_id);
        self.sync_and_save_session();
        (win_id, open_task.map(Message::AppWindowOpened))
    }

    pub fn query_all_app_window_positions(&self) -> Task<Message> {
        let mut tasks = Vec::new();
        if let Some(main_id) = self.main_window_id {
            tasks.push(iced::window::position(main_id).map(move |position| {
                Message::WindowPositionUpdated {
                    window_id: main_id,
                    position,
                }
            }));
        }
        for &wid in self.app_windows.keys() {
            if Some(wid) != self.main_window_id {
                tasks.push(iced::window::position(wid).map(move |position| {
                    Message::WindowPositionUpdated {
                        window_id: wid,
                        position,
                    }
                }));
            }
        }
        Task::batch(tasks)
    }

    pub fn window_geometry(
        &self,
        window_id: iced::window::Id,
    ) -> Option<(bool, f32, f32, Option<iced::Point>)> {
        if Some(window_id) == self.main_window_id {
            Some((
                self.sidebar_visible,
                self.window_width,
                self.window_height,
                self.window_position,
            ))
        } else {
            self.app_windows.get(&window_id).map(|w| {
                (
                    w.sidebar_visible,
                    w.window_width,
                    w.window_height,
                    w.window_position,
                )
            })
        }
    }

    pub fn window_title(&self, window_id: iced::window::Id) -> String {
        if Some(window_id) == self.settings_window_id {
            return "rschan — Settings".to_string();
        }
        if Some(window_id) == self.quick_reply_window.detached_window_id {
            if let Some(target_id) = self.quick_reply_target_tab_id()
                && let Some(node) = self.find_node_any_window(target_id)
            {
                return format!(
                    "rschan — {}",
                    crate::gui::components::quick_reply::QuickReplyPanel::header_title(&node.kind)
                );
            }
            return "rschan — Quick Reply".to_string();
        }
        if let Some(win) = self.app_windows.get(&window_id) {
            let prefix = if win.tab_tree.is_private_window {
                "rschan [Private]"
            } else {
                "rschan"
            };
            if let Some(tab) = win.tab_tree.get_active_tab() {
                let tab_title = tab.title.trim();
                if !tab_title.is_empty() {
                    if tab.is_private && !win.tab_tree.is_private_window {
                        return format!("{} - 🕶️ {}", prefix, tab_title);
                    }
                    return format!("{} - {}", prefix, tab_title);
                }
            }
            return prefix.to_string();
        }
        self.title()
    }

    pub fn theme(&self, _window_id: iced::window::Id) -> iced::Theme {
        if self.settings.theme.eq_ignore_ascii_case("light") {
            iced::Theme::Light
        } else {
            iced::Theme::Dark
        }
    }

    pub fn title(&self) -> String {
        let prefix = if self.tab_tree.is_private_window {
            "rschan [Private]"
        } else {
            "rschan"
        };
        if let Some(tab) = self.tab_tree.get_active_tab() {
            let tab_title = tab.title.trim();
            if tab_title.is_empty() {
                prefix.to_string()
            } else if tab.is_private && !self.tab_tree.is_private_window {
                format!("{} - 🕶️ {}", prefix, tab_title)
            } else {
                format!("{} - {}", prefix, tab_title)
            }
        } else {
            prefix.to_string()
        }
    }

    /// Resolves the archive target directory corresponding to the active view:
    /// - Thread View: `{storage_dir}/{board}/{YYYY-MM}/{thread_no}`
    /// - Board View: `{storage_dir}/{board}`
    /// - Container View (with focused post): `{storage_dir}/{board}/{YYYY-MM}/{thread_no}`
    /// - Fallback: `{storage_dir}`
    pub fn active_target_archive_dir(&self) -> std::path::PathBuf {
        let storage_dir = self.settings.storage_directory.clone();
        let store = crate::model::archive_store::ArchiveStore::new(&storage_dir);
        if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { board_code, thread_no, .. } => {
                    let op_time = self
                        .tab_tree
                        .active_tab_id
                        .and_then(|id| self.tab_states.get(&id))
                        .and_then(|s| s.thread_data.as_ref())
                        .and_then(|t| t.op().map(|op| op.time))
                        .unwrap_or(1729324800);
                    store.resolve_thread_dir(board_code, op_time, *thread_no)
                }
                TabKind::Board { board_code, .. } => {
                    storage_dir.join(crate::model::archive_store::ArchiveStore::clean_board(board_code))
                }
                TabKind::Container => {
                    if let Some(id) = self.tab_tree.active_tab_id
                        && let Some(state) = self.tab_states.get(&id)
                        && let Some(item) = state.merged_posts.get(state.focused_idx)
                    {
                        store.resolve_thread_dir(&item.board_code, item.post.time, item.thread_no)
                    } else {
                        storage_dir
                    }
                }
                TabKind::Archive { board_code } => {
                    if let Some(b) = board_code {
                        storage_dir.join(crate::model::archive_store::ArchiveStore::clean_board(b))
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

    pub fn subscription(&self) -> Subscription<Message> {
        let window_sub = iced::event::listen_with(|event, status, window_id| match event {
            iced::Event::Window(iced::window::Event::Opened { position, .. }) => {
                Some(Message::WindowPositionUpdated {
                    window_id,
                    position,
                })
            }
            iced::Event::Window(iced::window::Event::Moved(position)) => {
                Some(Message::WindowPositionUpdated {
                    window_id,
                    position: Some(position),
                })
            }
            iced::Event::Window(iced::window::Event::Focused) => {
                Some(Message::WindowFocused(window_id))
            }
            iced::Event::Window(iced::window::Event::Resized(size)) => {
                Some(Message::WindowResized {
                    window_id: Some(window_id),
                    width: size.width,
                    height: size.height,
                })
            }
            iced::Event::Window(iced::window::Event::Closed) => {
                Some(Message::WindowClosed(window_id))
            }
            iced::Event::Window(iced::window::Event::FileDropped(path)) => {
                Some(Message::FileDropped(path))
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) => {
                let is_input_focused = matches!(status, iced::event::Status::Captured);
                let code = match physical_key {
                    iced::keyboard::key::Physical::Code(c) => c,
                    _ => iced::keyboard::key::Code::F24,
                };
                Some(Message::KeyPressed {
                    key,
                    code,
                    modifiers,
                    is_input_focused,
                })
            }
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                Some(Message::ModifiersChanged(modifiers))
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(button)) => {
                let is_input_focused = matches!(status, iced::event::Status::Captured);
                if !is_input_focused {
                    match button {
                        iced::mouse::Button::Back => {
                            Some(Message::CommandTriggered(crate::model::command::AppCommand::JumpBackward))
                        }
                        iced::mouse::Button::Forward => {
                            Some(Message::CommandTriggered(crate::model::command::AppCommand::JumpForward))
                        }
                        _ => None,
                    }
                } else {
                    None
                }
            }
            _ => None,
        });

        let mut subs = vec![window_sub];

        if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
            subs.push(iced::event::listen_with(|event, _status, window_id| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                    Some(Message::Sidebar(SidebarMessage::Drop))
                }
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::DragCursorMoved {
                        window_id,
                        position,
                    })
                }
                iced::Event::Mouse(iced::mouse::Event::CursorLeft) => {
                    Some(Message::DragCursorLeftWindow(window_id))
                }
                _ => None,
            }));
        }

        if self.is_resizing_sidebar {
            subs.push(iced::event::listen_with(|event, _status, _window_id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::SidebarResized(position.x))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                    Some(Message::SidebarResizeEnded)
                }
                _ => None,
            }));
        }

        if self.quick_reply_window.is_dragging || self.quick_reply_window.is_resizing {
            subs.push(iced::event::listen_with(|event, _status, _window_id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::QuickReply(
                        crate::gui::components::quick_reply::QuickReplyMessage::PointerMoved(
                            position,
                        ),
                    ))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::QuickReply(
                    crate::gui::components::quick_reply::QuickReplyMessage::PointerReleased,
                )),
                _ => None,
            }));
        }

        let has_auto_updating_threads = self
            .tab_tree
            .nodes
            .iter()
            .chain(
                self.app_windows
                    .values()
                    .flat_map(|w| w.tab_tree.nodes.iter()),
            )
            .any(|(&id, node)| {
                !node.is_dead
                    && matches!(node.kind, TabKind::Thread { .. })
                    && self
                        .tab_states
                        .get(&id)
                        .map(|s| s.is_auto_update_enabled(self.settings.auto_update_threads))
                        .unwrap_or(self.settings.auto_update_threads)
            });
        if has_auto_updating_threads {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::AutoUpdateTick),
            );
        }

        // Animate expanded GIFs continuously (~25 FPS) when present in thread or container tabs
        let has_expanded_gifs = self.tab_states.values().any(|state| {
            let has_thread_gif = if let Some(thread) = &state.thread_data {
                thread.posts.iter().any(|p| {
                    state.expanded_media.iter().any(|path| path.last() == Some(&p.no))
                        && p.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false)
                })
            } else {
                false
            };
            let has_merged_gif = state.merged_posts.iter().any(|item| {
                state.expanded_media.iter().any(|path| path.last() == Some(&item.post.no))
                    && item.post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false)
            });
            has_thread_gif || has_merged_gif
        });

        if has_expanded_gifs {
            subs.push(iced::time::every(std::time::Duration::from_millis(40)).map(|_| Message::AnimationTick));
        }

        if crate::model::api::client::has_active_media_downloads() {
            subs.push(iced::time::every(std::time::Duration::from_millis(100)).map(|_| Message::MediaDownloadTick));
        }

        if self
            .tab_states
            .values()
            .any(|s| s.has_pending_frame_request())
        {
            subs.push(iced::window::frames().map(|_| Message::ProcessPendingFrameLifecycle));
        }

        if self.tab_blink.is_some() {
            subs.push(iced::time::every(std::time::Duration::from_millis(50)).map(|_| Message::TabBlinkTick));
        }

        let has_active_captcha_timer = self
            .quick_reply_target_tab_id()
            .and_then(|id| self.tab_states.get(&id))
            .map(|s| s.draft.is_open && s.draft.captcha_challenge.is_some())
            .unwrap_or(false);
        if has_active_captcha_timer {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::AnimationTick),
            );
        }

        Subscription::batch(subs)
    }
}

/// Converts an `iced::keyboard` key event into the `iced`-free [`crate::model::command::KeyPressInput`] domain struct.
pub fn key_press_input_from_iced(
    key: &iced::keyboard::Key,
    code: &iced::keyboard::key::Code,
    modifiers: &iced::keyboard::Modifiers,
) -> crate::model::command::KeyPressInput {
    use crate::model::command::{DomainKey, DomainKeyCode, DomainNamedKey, KeyPressInput};
    use iced::keyboard::key::{Code, Named};
    use iced::keyboard::Key;

    let domain_key = match key {
        Key::Character(s) => DomainKey::Character(s.to_string()),
        Key::Named(named) => DomainKey::Named(match named {
            Named::Tab => DomainNamedKey::Tab,
            Named::Escape => DomainNamedKey::Escape,
            Named::Enter => DomainNamedKey::Enter,
            Named::Space => DomainNamedKey::Space,
            Named::Backspace => DomainNamedKey::Backspace,
            Named::Delete => DomainNamedKey::Delete,
            Named::ArrowUp => DomainNamedKey::ArrowUp,
            Named::ArrowDown => DomainNamedKey::ArrowDown,
            Named::ArrowLeft => DomainNamedKey::ArrowLeft,
            Named::ArrowRight => DomainNamedKey::ArrowRight,
            Named::PageUp => DomainNamedKey::PageUp,
            Named::PageDown => DomainNamedKey::PageDown,
            Named::Home => DomainNamedKey::Home,
            Named::End => DomainNamedKey::End,
            Named::F2 => DomainNamedKey::F2,
            _ => DomainNamedKey::Other,
        }),
        Key::Unidentified => DomainKey::Unidentified,
    };

    let domain_code = match code {
        Code::KeyA => DomainKeyCode::KeyA,
        Code::KeyB => DomainKeyCode::KeyB,
        Code::KeyC => DomainKeyCode::KeyC,
        Code::KeyD => DomainKeyCode::KeyD,
        Code::KeyE => DomainKeyCode::KeyE,
        Code::KeyF => DomainKeyCode::KeyF,
        Code::KeyG => DomainKeyCode::KeyG,
        Code::KeyH => DomainKeyCode::KeyH,
        Code::KeyI => DomainKeyCode::KeyI,
        Code::KeyJ => DomainKeyCode::KeyJ,
        Code::KeyK => DomainKeyCode::KeyK,
        Code::KeyL => DomainKeyCode::KeyL,
        Code::KeyM => DomainKeyCode::KeyM,
        Code::KeyN => DomainKeyCode::KeyN,
        Code::KeyO => DomainKeyCode::KeyO,
        Code::KeyP => DomainKeyCode::KeyP,
        Code::KeyQ => DomainKeyCode::KeyQ,
        Code::KeyR => DomainKeyCode::KeyR,
        Code::KeyS => DomainKeyCode::KeyS,
        Code::KeyT => DomainKeyCode::KeyT,
        Code::KeyU => DomainKeyCode::KeyU,
        Code::KeyV => DomainKeyCode::KeyV,
        Code::KeyW => DomainKeyCode::KeyW,
        Code::KeyX => DomainKeyCode::KeyX,
        Code::KeyY => DomainKeyCode::KeyY,
        Code::KeyZ => DomainKeyCode::KeyZ,
        Code::Digit0 => DomainKeyCode::Digit0,
        Code::Digit1 => DomainKeyCode::Digit1,
        Code::Digit2 => DomainKeyCode::Digit2,
        Code::Digit3 => DomainKeyCode::Digit3,
        Code::Digit4 => DomainKeyCode::Digit4,
        Code::Digit5 => DomainKeyCode::Digit5,
        Code::Digit6 => DomainKeyCode::Digit6,
        Code::Digit7 => DomainKeyCode::Digit7,
        Code::Digit8 => DomainKeyCode::Digit8,
        Code::Digit9 => DomainKeyCode::Digit9,
        Code::Numpad0 => DomainKeyCode::Numpad0,
        Code::Numpad1 => DomainKeyCode::Numpad1,
        Code::Numpad2 => DomainKeyCode::Numpad2,
        Code::Numpad3 => DomainKeyCode::Numpad3,
        Code::Numpad4 => DomainKeyCode::Numpad4,
        Code::Numpad5 => DomainKeyCode::Numpad5,
        Code::Numpad6 => DomainKeyCode::Numpad6,
        Code::Numpad7 => DomainKeyCode::Numpad7,
        Code::Numpad8 => DomainKeyCode::Numpad8,
        Code::Numpad9 => DomainKeyCode::Numpad9,
        Code::NumpadAdd => DomainKeyCode::NumpadAdd,
        Code::NumpadSubtract => DomainKeyCode::NumpadSubtract,
        Code::Equal => DomainKeyCode::Equal,
        Code::Minus => DomainKeyCode::Minus,
        Code::BracketLeft => DomainKeyCode::BracketLeft,
        Code::BracketRight => DomainKeyCode::BracketRight,
        Code::Slash => DomainKeyCode::Slash,
        Code::Comma => DomainKeyCode::Comma,
        Code::Tab => DomainKeyCode::Tab,
        Code::Escape => DomainKeyCode::Escape,
        Code::Enter => DomainKeyCode::Enter,
        Code::Space => DomainKeyCode::Space,
        Code::Backspace => DomainKeyCode::Backspace,
        Code::Delete => DomainKeyCode::Delete,
        Code::ArrowUp => DomainKeyCode::ArrowUp,
        Code::ArrowDown => DomainKeyCode::ArrowDown,
        Code::ArrowLeft => DomainKeyCode::ArrowLeft,
        Code::ArrowRight => DomainKeyCode::ArrowRight,
        Code::PageUp => DomainKeyCode::PageUp,
        Code::PageDown => DomainKeyCode::PageDown,
        Code::F2 => DomainKeyCode::F2,
        _ => DomainKeyCode::Other,
    };

    KeyPressInput {
        key: domain_key,
        code: domain_code,
        ctrl: modifiers.control(),
        shift: modifiers.shift(),
        alt: modifiers.alt(),
        command: modifiers.command(),
    }
}

impl Drop for IcedApp {
    fn drop(&mut self) {
        if crate::model::settings::is_test_env()
            && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err()
        {
            let root = crate::model::settings::test_temp_root();
            let remove_under_root = |path: &std::path::Path| {
                if path.starts_with(&root) && path != root {
                    if let Some(parent) = path.parent()
                        && parent != root
                        && parent.starts_with(&root)
                    {
                        let _ = std::fs::remove_dir_all(parent);
                    } else if path.is_dir() {
                        let _ = std::fs::remove_dir_all(path);
                    } else {
                        let _ = std::fs::remove_file(path);
                    }
                }
            };
            remove_under_root(&self.settings.storage_directory);
            if let Some(cfg) = &self.settings.config_path {
                remove_under_root(cfg);
            }
            if let Some(sess) = &self.settings.session_path {
                remove_under_root(sess);
            }
            if let Some(cookie) = &self.cookie_store.cookie_path {
                remove_under_root(cookie);
            }
            crate::model::settings::cleanup_test_temp_root();
        }
    }
}
