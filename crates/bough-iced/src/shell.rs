use std::collections::HashMap;
use std::path::Path;

use iced::widget::{column, container, mouse_area, operation, row, Id, Space};
use iced::{Element, Length, Subscription, Task, Widget};

use bough_core::{
    default_shell_keybinds, parse_action_with_compiled, CompiledKeybinds, NavAction, RouteMeta,
    ShellCommand, ShellTabKind, TabId, TabTree,
};
use crate::default_views::{view_blank_tab, view_container_overview, DefaultViewMessage};
use crate::host::{AppWindowState, BrowserHost, HostOutcome};
use crate::input_capture::{capture_focused_keyboard, key_press_input_from_iced};
use crate::search_bar::{SearchBar, SearchBarMessage, TabSearchState, BOTTOM_SEARCH_INPUT_ID};
use crate::sidebar::{
    DropPosition, DropTarget, Sidebar, SidebarMessage, SidebarViewParams, TabBlinkState,
    SIDEBAR_URL_INPUT_ID, TAB_RENAME_INPUT_ID,
};

const MIN_SIDEBAR_WIDTH: f32 = 140.0;
const MAX_SIDEBAR_WIDTH: f32 = 700.0;
const DEFAULT_SIDEBAR_WIDTH: f32 = 250.0;

pub enum ShellMessage<H: BrowserHost> {
    Sidebar(SidebarMessage<H::HeaderAction>),
    SearchBar(SearchBarMessage),
    DefaultView(DefaultViewMessage),
    View(H::ViewMessage),
    ShellCmd(ShellCommand),
    KeyEventCheckFocus(bough_core::KeyPressInput),
    KeyEventFocusEvaluated(bough_core::KeyPressInput, bool),
    ModifiersChanged(iced::keyboard::Modifiers),
    MouseBack,
    MouseForward,
    SidebarResizeStarted,
    SidebarResized(f32),
    SidebarResizeEnded,
    SidebarWidthReset,
    CursorMovedInWindow(iced::Point),
    GlobalMouseReleased,
    TabBlinkTick,
    MainWindowOpened(iced::window::Id),
    AppWindowOpened(iced::window::Id),
    WindowMoved(iced::window::Id, iced::Point),
    WindowResized(iced::window::Id, f32, f32),
    WindowCloseRequested(iced::window::Id),
    WindowClosed(iced::window::Id),
    WindowFocused(iced::window::Id),
    WindowScoped(iced::window::Id, Box<ShellMessage<H>>),
}

impl<H: BrowserHost> Clone for ShellMessage<H> {
    fn clone(&self) -> Self {
        match self {
            Self::Sidebar(m) => Self::Sidebar(m.clone()),
            Self::SearchBar(m) => Self::SearchBar(m.clone()),
            Self::DefaultView(m) => Self::DefaultView(m.clone()),
            Self::View(m) => Self::View(m.clone()),
            Self::ShellCmd(c) => Self::ShellCmd(*c),
            Self::KeyEventCheckFocus(k) => Self::KeyEventCheckFocus(k.clone()),
            Self::KeyEventFocusEvaluated(k, b) => Self::KeyEventFocusEvaluated(k.clone(), *b),
            Self::ModifiersChanged(m) => Self::ModifiersChanged(*m),
            Self::MouseBack => Self::MouseBack,
            Self::MouseForward => Self::MouseForward,
            Self::SidebarResizeStarted => Self::SidebarResizeStarted,
            Self::SidebarResized(x) => Self::SidebarResized(*x),
            Self::SidebarResizeEnded => Self::SidebarResizeEnded,
            Self::SidebarWidthReset => Self::SidebarWidthReset,
            Self::CursorMovedInWindow(p) => Self::CursorMovedInWindow(*p),
            Self::GlobalMouseReleased => Self::GlobalMouseReleased,
            Self::TabBlinkTick => Self::TabBlinkTick,
            Self::MainWindowOpened(id) => Self::MainWindowOpened(*id),
            Self::AppWindowOpened(id) => Self::AppWindowOpened(*id),
            Self::WindowMoved(id, p) => Self::WindowMoved(*id, *p),
            Self::WindowResized(id, w, h) => Self::WindowResized(*id, *w, *h),
            Self::WindowCloseRequested(id) => Self::WindowCloseRequested(*id),
            Self::WindowClosed(id) => Self::WindowClosed(*id),
            Self::WindowFocused(id) => Self::WindowFocused(*id),
            Self::WindowScoped(id, inner) => Self::WindowScoped(*id, inner.clone()),
        }
    }
}

impl<H: BrowserHost> std::fmt::Debug for ShellMessage<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sidebar(m) => f.debug_tuple("Sidebar").field(m).finish(),
            Self::SearchBar(m) => f.debug_tuple("SearchBar").field(m).finish(),
            Self::DefaultView(m) => f.debug_tuple("DefaultView").field(m).finish(),
            Self::View(m) => f.debug_tuple("View").field(m).finish(),
            Self::ShellCmd(c) => f.debug_tuple("ShellCmd").field(c).finish(),
            Self::KeyEventCheckFocus(k) => f.debug_tuple("KeyEventCheckFocus").field(k).finish(),
            Self::KeyEventFocusEvaluated(k, b) => {
                f.debug_tuple("KeyEventFocusEvaluated").field(k).field(b).finish()
            }
            Self::ModifiersChanged(m) => f.debug_tuple("ModifiersChanged").field(m).finish(),
            Self::MouseBack => write!(f, "MouseBack"),
            Self::MouseForward => write!(f, "MouseForward"),
            Self::SidebarResizeStarted => write!(f, "SidebarResizeStarted"),
            Self::SidebarResized(x) => f.debug_tuple("SidebarResized").field(x).finish(),
            Self::SidebarResizeEnded => write!(f, "SidebarResizeEnded"),
            Self::SidebarWidthReset => write!(f, "SidebarWidthReset"),
            Self::CursorMovedInWindow(p) => f.debug_tuple("CursorMovedInWindow").field(p).finish(),
            Self::GlobalMouseReleased => write!(f, "GlobalMouseReleased"),
            Self::TabBlinkTick => write!(f, "TabBlinkTick"),
            Self::MainWindowOpened(id) => f.debug_tuple("MainWindowOpened").field(id).finish(),
            Self::AppWindowOpened(id) => f.debug_tuple("AppWindowOpened").field(id).finish(),
            Self::WindowMoved(id, p) => f.debug_tuple("WindowMoved").field(id).field(p).finish(),
            Self::WindowResized(id, w, h) => {
                f.debug_tuple("WindowResized").field(id).field(w).field(h).finish()
            }
            Self::WindowCloseRequested(id) => {
                f.debug_tuple("WindowCloseRequested").field(id).finish()
            }
            Self::WindowClosed(id) => f.debug_tuple("WindowClosed").field(id).finish(),
            Self::WindowFocused(id) => f.debug_tuple("WindowFocused").field(id).finish(),
            Self::WindowScoped(id, inner) => {
                f.debug_tuple("WindowScoped").field(id).field(inner).finish()
            }
        }
    }
}

/// Multi-window desktop Tree Style Tab browser shell powered by `iced` `0.15-dev`.
pub struct BrowserShell<H: BrowserHost> {
    pub host: H,
    pub tab_tree: TabTree<H::Route>,
    pub sidebar_url_input: String,
    pub sidebar_visible: bool,
    pub sidebar_width: f32,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub pending_drag_tab: Option<TabId>,
    pub pending_drag_origin: Option<iced::Point>,
    pub dragged_tab: Option<TabId>,
    pub dragged_source_window: Option<iced::window::Id>,
    pub drop_target: Option<DropTarget>,
    pub drop_target_window: Option<iced::window::Id>,
    pub drag_outside_sidebar: bool,
    pub is_resizing_sidebar: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub window_position: Option<iced::Point>,
    pub tab_blink: Option<TabBlinkState>,
    pub current_modifiers: iced::keyboard::Modifiers,
    pub compiled_keybinds: CompiledKeybinds<ShellCommand>,
    pub search_states: HashMap<TabId, TabSearchState>,
    pub main_window_id: Option<iced::window::Id>,
    pub app_windows: HashMap<iced::window::Id, AppWindowState<H::Route>>,
    pub app_window_order: Vec<iced::window::Id>,
}

impl<H: BrowserHost> BrowserShell<H> {
    pub fn new(mut host: H) -> (Self, Task<ShellMessage<H>>) {
        let initial_tree = if let Some(path) = host.session_path()
            && let Some(loaded) = Self::load_session_from_file(&path)
        {
            loaded
        } else {
            host.default_tree()
        };
        Self::new_with_tree(host, initial_tree)
    }

    pub fn new_private(host: H) -> (Self, Task<ShellMessage<H>>) {
        let mut tree = TabTree::new_private_window();
        tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        Self::new_with_tree(host, tree)
    }

    pub fn new_with_tree(
        mut host: H,
        tab_tree: TabTree<H::Route>,
    ) -> (Self, Task<ShellMessage<H>>) {
        let mut init_task = Task::none();
        let mut initial_url = String::new();
        if let Some(active) = tab_tree.get_active_tab() {
            if let Some(uri) = active.kind.canonical_uri() {
                initial_url = uri;
            }
            let is_priv = tab_tree.is_private_window || active.is_private;
            init_task = host
                .on_tab_activated(active.id, &active.kind, is_priv)
                .map(ShellMessage::View);
        }
        let compiled_keybinds = CompiledKeybinds::compile(&default_shell_keybinds());
        let shell = Self {
            host,
            tab_tree,
            sidebar_url_input: initial_url,
            sidebar_visible: true,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            is_search_open: false,
            is_history_open: false,
            context_menu_tab: None,
            renaming_tab: None,
            renaming_title: String::new(),
            pending_drag_tab: None,
            pending_drag_origin: None,
            dragged_tab: None,
            dragged_source_window: None,
            drop_target: None,
            drop_target_window: None,
            drag_outside_sidebar: false,
            is_resizing_sidebar: false,
            window_width: 1280.0,
            window_height: 840.0,
            window_position: None,
            tab_blink: None,
            current_modifiers: iced::keyboard::Modifiers::empty(),
            compiled_keybinds,
            search_states: HashMap::new(),
            main_window_id: None,
            app_windows: HashMap::new(),
            app_window_order: Vec::new(),
        };
        (shell, init_task)
    }

    pub fn boot_daemon(host: H) -> (Self, Task<ShellMessage<H>>) {
        let app_id = host.application_id().to_string();
        let (mut shell, init_task) = Self::new(host);
        let open_task = shell.ensure_main_window_opened(&app_id);
        (shell, Task::batch(vec![open_task, init_task]))
    }

    pub fn boot_daemon_private(host: H) -> (Self, Task<ShellMessage<H>>) {
        let app_id = host.application_id().to_string();
        let (mut shell, init_task) = Self::new_private(host);
        let open_task = shell.ensure_main_window_opened(&app_id);
        (shell, Task::batch(vec![open_task, init_task]))
    }

    fn ensure_main_window_opened(&mut self, app_id: &str) -> Task<ShellMessage<H>> {
        if self.main_window_id.is_some() {
            return Task::none();
        }
        let (main_id, open_task) = iced::window::open(Self::window_settings(app_id));
        self.main_window_id = Some(main_id);
        if !self.app_window_order.contains(&main_id) {
            self.app_window_order.insert(0, main_id);
        }
        open_task.map(ShellMessage::MainWindowOpened)
    }

    fn window_settings(#[allow(unused_variables)] app_id: &str) -> iced::window::Settings {
        iced::window::Settings {
            size: iced::Size::new(1280.0, 840.0),
            position: iced::window::Position::Centered,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: app_id.to_string(),
                override_redirect: false,
            },
            ..Default::default()
        }
    }

    fn load_session_from_file(path: &Path) -> Option<TabTree<H::Route>> {
        let content = std::fs::read_to_string(path).ok()?;
        let mut tree: TabTree<H::Route> = serde_json::from_str(&content).ok()?;
        let next = tree.next_id_value();
        tree.bump_next_id(next);
        Some(tree)
    }

    pub fn save_session(&self) {
        if self.tab_tree.is_private_window {
            return;
        }
        let Some(path) = self.host.session_path() else {
            return;
        };
        let sanitized = self.tab_tree.sanitized_for_session_save();
        if let Ok(json) = serde_json::to_string_pretty(&sanitized) {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, json);
        }
    }

    pub fn max_next_tab_id(&self) -> u64 {
        let mut max_id = self.tab_tree.next_id_value();
        for win in self.app_windows.values() {
            max_id = max_id.max(win.tab_tree.next_id_value());
        }
        max_id
    }

    pub fn has_any_live_private_context(&self) -> bool {
        if self.tab_tree.has_any_private_tabs() {
            return true;
        }
        self.app_windows
            .values()
            .any(|w| w.tab_tree.has_any_private_tabs())
    }

    fn cleanup_private_state_if_all_closed(&mut self) {
        if !self.has_any_live_private_context() {
            self.tab_tree.clear_all_private_closed_history();
            self.host.on_all_private_closed();
        }
    }

    pub fn active_window_id(&self) -> Option<iced::window::Id> {
        self.app_window_order.last().copied().or(self.main_window_id)
    }

    pub fn window_title(&self, window_id: iced::window::Id) -> String {
        let app_name = self.host.app_name();
        let tree = if let Some(win) = self.app_windows.get(&window_id) {
            &win.tab_tree
        } else {
            &self.tab_tree
        };
        let priv_suffix = if tree.is_private_window {
            " [Private]"
        } else {
            ""
        };
        if let Some(tab) = tree.get_active_tab() {
            format!("{} — {}{}", tab.title, app_name, priv_suffix)
        } else {
            format!("{}{}", app_name, priv_suffix)
        }
    }

    fn with_scoped_window(
        &mut self,
        window_id: iced::window::Id,
        inner: ShellMessage<H>,
    ) -> Task<ShellMessage<H>> {
        if Some(window_id) == self.main_window_id || !self.app_windows.contains_key(&window_id) {
            return self.update_unscoped(Some(window_id), inner);
        }
        let Some(mut win) = self.app_windows.remove(&window_id) else {
            return Task::none();
        };
        win.tab_tree.closed_tabs = std::mem::take(&mut self.tab_tree.closed_tabs);
        win.tab_tree.closed_windows = std::mem::take(&mut self.tab_tree.closed_windows);
        win.tab_tree.private_closed_tabs = std::mem::take(&mut self.tab_tree.private_closed_tabs);
        win.tab_tree.private_closed_windows =
            std::mem::take(&mut self.tab_tree.private_closed_windows);

        std::mem::swap(&mut self.tab_tree, &mut win.tab_tree);
        std::mem::swap(&mut self.sidebar_url_input, &mut win.sidebar_url_input);
        std::mem::swap(&mut self.sidebar_visible, &mut win.sidebar_visible);
        std::mem::swap(&mut self.is_search_open, &mut win.is_search_open);
        std::mem::swap(&mut self.is_history_open, &mut win.is_history_open);
        std::mem::swap(&mut self.context_menu_tab, &mut win.context_menu_tab);
        std::mem::swap(&mut self.renaming_tab, &mut win.renaming_tab);
        std::mem::swap(&mut self.renaming_title, &mut win.renaming_title);
        std::mem::swap(&mut self.window_width, &mut win.window_width);
        std::mem::swap(&mut self.window_height, &mut win.window_height);
        std::mem::swap(&mut self.window_position, &mut win.window_position);

        let task = self.update_unscoped(Some(window_id), inner);

        std::mem::swap(&mut self.tab_tree, &mut win.tab_tree);
        std::mem::swap(&mut self.sidebar_url_input, &mut win.sidebar_url_input);
        std::mem::swap(&mut self.sidebar_visible, &mut win.sidebar_visible);
        std::mem::swap(&mut self.is_search_open, &mut win.is_search_open);
        std::mem::swap(&mut self.is_history_open, &mut win.is_history_open);
        std::mem::swap(&mut self.context_menu_tab, &mut win.context_menu_tab);
        std::mem::swap(&mut self.renaming_tab, &mut win.renaming_tab);
        std::mem::swap(&mut self.renaming_title, &mut win.renaming_title);
        std::mem::swap(&mut self.window_width, &mut win.window_width);
        std::mem::swap(&mut self.window_height, &mut win.window_height);
        std::mem::swap(&mut self.window_position, &mut win.window_position);

        self.tab_tree.closed_tabs = std::mem::take(&mut win.tab_tree.closed_tabs);
        self.tab_tree.closed_windows = std::mem::take(&mut win.tab_tree.closed_windows);
        self.tab_tree.private_closed_tabs = std::mem::take(&mut win.tab_tree.private_closed_tabs);
        self.tab_tree.private_closed_windows =
            std::mem::take(&mut win.tab_tree.private_closed_windows);

        let is_empty = win.tab_tree.nodes.is_empty();
        self.app_windows.insert(window_id, win);

        let mapped = task.map(move |m| ShellMessage::WindowScoped(window_id, Box::new(m)));
        if is_empty {
            let close_task = self.close_secondary_window(window_id, false);
            Task::batch(vec![mapped, close_task])
        } else {
            mapped
        }
    }

    pub fn update(&mut self, message: ShellMessage<H>) -> Task<ShellMessage<H>> {
        match message {
            ShellMessage::WindowScoped(window_id, inner) => {
                self.with_scoped_window(window_id, *inner)
            }
            ShellMessage::MainWindowOpened(_) | ShellMessage::AppWindowOpened(_) => Task::none(),
            ShellMessage::WindowFocused(window_id) => {
                self.app_window_order.retain(|&id| id != window_id);
                self.app_window_order.push(window_id);
                Task::none()
            }
            ShellMessage::WindowMoved(window_id, pos) => {
                if let Some(win) = self.app_windows.get_mut(&window_id) {
                    win.window_position = Some(pos);
                } else if Some(window_id) == self.main_window_id || self.main_window_id.is_none() {
                    self.window_position = Some(pos);
                }
                Task::none()
            }
            ShellMessage::WindowResized(window_id, w, h) => {
                if let Some(win) = self.app_windows.get_mut(&window_id) {
                    win.window_width = w;
                    win.window_height = h;
                } else {
                    self.window_width = w;
                    self.window_height = h;
                }
                Task::none()
            }
            ShellMessage::WindowCloseRequested(window_id) => {
                self.close_browser_window_requested(window_id)
            }
            ShellMessage::WindowClosed(window_id) => {
                self.app_window_order.retain(|&id| id != window_id);
                self.app_windows.remove(&window_id);
                if self.main_window_id == Some(window_id) {
                    self.main_window_id = None;
                }
                self.cleanup_private_state_if_all_closed();
                Task::none()
            }
            other => {
                if let Some(focused_id) = self.active_window_id()
                    && self.app_windows.contains_key(&focused_id)
                {
                    return self.with_scoped_window(focused_id, other);
                }
                let main_id = self.main_window_id;
                self.update_unscoped(main_id, other)
            }
        }
    }

    fn close_secondary_window(
        &mut self,
        window_id: iced::window::Id,
        record_history: bool,
    ) -> Task<ShellMessage<H>> {
        if let Some(win) = self.app_windows.remove(&window_id) {
            for &tid in win.tab_tree.nodes.keys() {
                let is_priv = win.tab_tree.is_private_window
                    || win.tab_tree.nodes.get(&tid).is_some_and(|n| n.is_private);
                self.host.on_tab_closed(tid, is_priv);
                self.search_states.remove(&tid);
            }
            if record_history {
                let snap = win.tab_tree.to_window_snapshot(
                    win.window_width.round().max(320.0) as u32,
                    win.window_height.round().max(240.0) as u32,
                    win.sidebar_visible,
                );
                self.tab_tree.push_closed_window(snap);
            }
        }
        self.app_window_order.retain(|&id| id != window_id);
        self.cleanup_private_state_if_all_closed();
        self.save_session();
        iced::window::close(window_id)
    }

    fn close_browser_window_requested(
        &mut self,
        window_id: iced::window::Id,
    ) -> Task<ShellMessage<H>> {
        if self.app_windows.contains_key(&window_id) {
            return self.close_secondary_window(window_id, true);
        }
        if Some(window_id) == self.main_window_id {
            if let Some(&promote_id) = self
                .app_window_order
                .iter()
                .find(|&&id| Some(id) != self.main_window_id && self.app_windows.contains_key(&id))
            {
                if let Some(promoted) = self.app_windows.remove(&promote_id) {
                    let old_w = self.window_width.round().max(320.0) as u32;
                    let old_h = self.window_height.round().max(240.0) as u32;
                    let old_sb = self.sidebar_visible;
                    let old_tree = std::mem::replace(&mut self.tab_tree, promoted.tab_tree);
                    self.tab_tree.closed_tabs = old_tree.closed_tabs.clone();
                    self.tab_tree.closed_windows = old_tree.closed_windows.clone();
                    self.tab_tree.private_closed_tabs = old_tree.private_closed_tabs.clone();
                    self.tab_tree.private_closed_windows = old_tree.private_closed_windows.clone();
                    self.tab_tree
                        .push_closed_window(old_tree.to_window_snapshot(old_w, old_h, old_sb));

                    self.sidebar_url_input = promoted.sidebar_url_input;
                    self.sidebar_visible = promoted.sidebar_visible;
                    self.is_search_open = promoted.is_search_open;
                    self.is_history_open = promoted.is_history_open;
                    self.context_menu_tab = promoted.context_menu_tab;
                    self.renaming_tab = promoted.renaming_tab;
                    self.renaming_title = promoted.renaming_title;
                    self.window_width = promoted.window_width;
                    self.window_height = promoted.window_height;
                    self.window_position = promoted.window_position;
                    self.main_window_id = Some(promote_id);
                }
                self.app_window_order.retain(|&id| id != window_id);
                self.cleanup_private_state_if_all_closed();
                self.save_session();
                return iced::window::close(window_id);
            }
            self.save_session();
            return iced::exit();
        }
        iced::window::close(window_id)
    }

    pub fn spawn_secondary_window(
        &mut self,
        mut tree: TabTree<H::Route>,
    ) -> (iced::window::Id, Task<ShellMessage<H>>) {
        let next_id = self.max_next_tab_id();
        tree.bump_next_id(next_id);
        let app_id = self.host.application_id().to_string();
        let (win_id, open_task) = iced::window::open(Self::window_settings(&app_id));
        let mut init_task = Task::none();
        if let Some(active) = tree.get_active_tab() {
            let is_priv = tree.is_private_window || active.is_private;
            init_task = self
                .host
                .on_tab_activated(active.id, &active.kind, is_priv)
                .map(ShellMessage::View);
        }
        self.app_windows
            .insert(win_id, AppWindowState::new(win_id, tree));
        self.app_window_order.push(win_id);
        (
            win_id,
            Task::batch(vec![open_task.map(ShellMessage::AppWindowOpened), init_task]),
        )
    }

    fn apply_host_outcome(
        &mut self,
        outcome: HostOutcome<H::Route, H::ViewMessage>,
    ) -> Task<ShellMessage<H>> {
        let mut tasks = vec![outcome.task.map(ShellMessage::View)];
        for (tid, badge) in outcome.badge_updates {
            if let Some(node) = self.tab_tree.nodes.get_mut(&tid) {
                node.badge = badge;
            } else {
                for win in self.app_windows.values_mut() {
                    if let Some(node) = win.tab_tree.nodes.get_mut(&tid) {
                        node.badge = badge;
                        break;
                    }
                }
            }
        }
        for (tid, title) in outcome.title_updates {
            self.tab_tree.rename_tab(tid, title.clone());
            for win in self.app_windows.values_mut() {
                win.tab_tree.rename_tab(tid, title.clone());
            }
        }
        for (src, nav) in outcome.nav_actions {
            let nav_out = self.tab_tree.apply_nav_action(src, nav, |a, b| a == b);
            if let Some(node) = self.tab_tree.nodes.get(&nav_out.tab_id).cloned() {
                if self.tab_tree.active_tab_id == Some(nav_out.tab_id)
                    && let Some(uri) = node.kind.canonical_uri()
                {
                    self.sidebar_url_input = uri;
                }
                let is_priv = self.tab_tree.is_private_window || node.is_private;
                tasks.push(
                    self.host
                        .on_tab_activated(nav_out.tab_id, &node.kind, is_priv)
                        .map(ShellMessage::View),
                );
            }
            if nav_out.was_existing {
                self.tab_blink = Some(TabBlinkState {
                    tab_id: nav_out.tab_id,
                    start_time: std::time::Instant::now(),
                });
            }
        }
        self.save_session();
        Task::batch(tasks)
    }

    fn activate_current_tab(&mut self) -> Task<ShellMessage<H>> {
        if let Some(active) = self.tab_tree.get_active_tab().cloned() {
            if let Some(uri) = active.kind.canonical_uri() {
                self.sidebar_url_input = uri;
            } else {
                self.sidebar_url_input.clear();
            }
            let is_priv = self.tab_tree.is_private_window || active.is_private;
            return self
                .host
                .on_tab_activated(active.id, &active.kind, is_priv)
                .map(ShellMessage::View);
        }
        Task::none()
    }

    fn update_unscoped(
        &mut self,
        current_window: Option<iced::window::Id>,
        message: ShellMessage<H>,
    ) -> Task<ShellMessage<H>> {
        match message {
            ShellMessage::View(vmsg) => {
                let active_id = self.tab_tree.active_tab_id;
                let is_priv = self.tab_tree.is_private_window
                    || self
                        .tab_tree
                        .get_active_tab()
                        .is_some_and(|t| t.is_private);
                let outcome = self.host.update_view(active_id, is_priv, vmsg);
                self.apply_host_outcome(outcome)
            }
            ShellMessage::DefaultView(dmsg) => match dmsg {
                DefaultViewMessage::FocusChild(cid) => {
                    self.tab_tree.select_tab(cid);
                    self.save_session();
                    self.activate_current_tab()
                }
                DefaultViewMessage::CloseChild(cid) => self.close_tab_by_id(cid),
                DefaultViewMessage::OpenNewChildTab => {
                    let parent = self.tab_tree.active_tab_id;
                    self.sidebar_visible = true;
                    self.tab_tree
                        .add_tab(parent, "New Tab".to_string(), ShellTabKind::Blank);
                    self.sidebar_url_input.clear();
                    self.save_session();
                    operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
                }
                DefaultViewMessage::FocusUrlBar => {
                    self.sidebar_visible = true;
                    operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
                }
            },
            ShellMessage::SearchBar(smsg) => {
                let Some(active_id) = self.tab_tree.active_tab_id else {
                    return Task::none();
                };
                match smsg {
                    SearchBarMessage::QueryChanged(q) => {
                        self.search_states
                            .entry(active_id)
                            .or_default()
                            .query = q.clone();
                        self.host
                            .on_search_query_changed(active_id, &q)
                            .map(ShellMessage::View)
                    }
                    SearchBarMessage::Next | SearchBarMessage::Submit => {
                        let q = self
                            .search_states
                            .get(&active_id)
                            .map(|s| s.query.clone())
                            .unwrap_or_default();
                        self.host
                            .on_search_step(active_id, true, &q)
                            .map(ShellMessage::View)
                    }
                    SearchBarMessage::Prev => {
                        let q = self
                            .search_states
                            .get(&active_id)
                            .map(|s| s.query.clone())
                            .unwrap_or_default();
                        self.host
                            .on_search_step(active_id, false, &q)
                            .map(ShellMessage::View)
                    }
                    SearchBarMessage::ToggleHighlight => {
                        let entry = self.search_states.entry(active_id).or_default();
                        entry.highlight_enabled = !entry.highlight_enabled;
                        let enabled = entry.highlight_enabled;
                        self.host
                            .on_search_toggle_highlight(active_id, enabled)
                            .map(ShellMessage::View)
                    }
                    SearchBarMessage::Close => {
                        self.is_search_open = false;
                        Task::none()
                    }
                }
            }
            ShellMessage::MouseBack => self.navigate_back(),
            ShellMessage::MouseForward => self.navigate_forward(),
            ShellMessage::SidebarResizeStarted => {
                self.is_resizing_sidebar = true;
                Task::none()
            }
            ShellMessage::SidebarResized(x) => {
                if self.is_resizing_sidebar {
                    self.sidebar_width = x.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
                }
                Task::none()
            }
            ShellMessage::SidebarResizeEnded => {
                self.is_resizing_sidebar = false;
                Task::none()
            }
            ShellMessage::SidebarWidthReset => {
                self.is_resizing_sidebar = false;
                self.sidebar_width = DEFAULT_SIDEBAR_WIDTH;
                Task::none()
            }
            ShellMessage::TabBlinkTick => {
                if let Some(b) = &self.tab_blink
                    && b.start_time.elapsed() >= std::time::Duration::from_millis(700)
                {
                    self.tab_blink = None;
                }
                Task::none()
            }
            ShellMessage::ModifiersChanged(m) => {
                self.current_modifiers = m;
                Task::none()
            }
            ShellMessage::KeyEventCheckFocus(input) => {
                let is_esc = matches!(
                    input.key,
                    bough_core::DomainKey::Named(bough_core::DomainNamedKey::Escape)
                );
                if is_esc {
                    return self.handle_key_evaluated(current_window, input, false);
                }
                operation::is_focused(Id::new(SIDEBAR_URL_INPUT_ID))
                    .chain(operation::is_focused(Id::new(TAB_RENAME_INPUT_ID)))
                    .chain(operation::is_focused(Id::new(BOTTOM_SEARCH_INPUT_ID)))
                    .collect()
                    .map(move |focused_vec| {
                        let any_focused = focused_vec.into_iter().any(|b| b);
                        ShellMessage::KeyEventFocusEvaluated(input.clone(), any_focused)
                    })
            }
            ShellMessage::KeyEventFocusEvaluated(input, input_focused) => {
                self.handle_key_evaluated(current_window, input, input_focused)
            }
            ShellMessage::ShellCmd(cmd) => self.execute_shell_command(current_window, cmd),
            ShellMessage::CursorMovedInWindow(point) => {
                self.handle_cursor_moved(current_window, point)
            }
            ShellMessage::GlobalMouseReleased => self.finish_drag(current_window),
            ShellMessage::Sidebar(smsg) => self.handle_sidebar_message(current_window, smsg),
            _ => Task::none(),
        }
    }

    fn handle_key_evaluated(
        &mut self,
        current_window: Option<iced::window::Id>,
        input: bough_core::KeyPressInput,
        input_focused: bool,
    ) -> Task<ShellMessage<H>> {
        if let Some(cmd) =
            parse_action_with_compiled(&input, input_focused, &self.compiled_keybinds)
        {
            return self.execute_shell_command(current_window, cmd);
        }
        Task::none()
    }

    pub fn navigate_back(&mut self) -> Task<ShellMessage<H>> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        if self.tab_tree.go_back(active_id).is_some() {
            self.save_session();
            return self.activate_current_tab();
        }
        Task::none()
    }

    pub fn navigate_forward(&mut self) -> Task<ShellMessage<H>> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        if self.tab_tree.go_forward(active_id).is_some() {
            self.save_session();
            return self.activate_current_tab();
        }
        Task::none()
    }

    fn close_tab_by_id(&mut self, id: TabId) -> Task<ShellMessage<H>> {
        if let Some(subtree) = self.tab_tree.extract_subtree(id) {
            let is_priv_subtree = subtree.is_private() || self.tab_tree.is_private_window;
            for node in &subtree.nodes {
                self.host
                    .on_tab_closed(node.id, is_priv_subtree || node.is_private);
                self.search_states.remove(&node.id);
            }
            self.tab_tree.push_closed_tab(subtree);
        }
        if self.tab_tree.nodes.is_empty() && self.app_windows.is_empty() {
            if self.tab_tree.is_private_window {
                self.tab_tree
                    .add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            } else {
                self.tab_tree
                    .add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            }
        }
        self.cleanup_private_state_if_all_closed();
        self.save_session();
        self.activate_current_tab()
    }

    pub fn execute_shell_command(
        &mut self,
        _current_window: Option<iced::window::Id>,
        cmd: ShellCommand,
    ) -> Task<ShellMessage<H>> {
        match cmd {
            ShellCommand::CloseOverlay => {
                if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
                    self.cancel_drag_state();
                    return Task::none();
                }
                if self.renaming_tab.is_some() {
                    self.renaming_tab = None;
                    self.renaming_title.clear();
                    return Task::none();
                }
                if self.context_menu_tab.is_some() {
                    self.context_menu_tab = None;
                    return Task::none();
                }
                if self.is_search_open {
                    self.is_search_open = false;
                    return Task::none();
                }
                iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                )
            }
            ShellCommand::NewTab => {
                self.sidebar_visible = true;
                let parent = self.tab_tree.active_tab_id;
                if self.tab_tree.is_private_window {
                    self.tab_tree
                        .add_private_tab(parent, "New Tab".to_string(), ShellTabKind::Blank);
                } else {
                    self.tab_tree
                        .add_tab(parent, "New Tab".to_string(), ShellTabKind::Blank);
                }
                self.sidebar_url_input.clear();
                self.save_session();
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            ShellCommand::NewContainer => {
                self.sidebar_visible = true;
                let parent = self.tab_tree.active_tab_id;
                let id = self.tab_tree.add_container(parent, "Container".to_string());
                self.renaming_tab = Some(id);
                self.renaming_title = "Container".to_string();
                self.save_session();
                operation::focus(Id::new(TAB_RENAME_INPUT_ID))
            }
            ShellCommand::NewPrivateTab => {
                self.sidebar_visible = true;
                let parent = self.tab_tree.active_tab_id;
                self.tab_tree
                    .add_private_tab(parent, "New Tab".to_string(), ShellTabKind::Blank);
                self.sidebar_url_input.clear();
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            ShellCommand::NewWindow => {
                let mut tree = TabTree::new();
                tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let (_id, task) = self.spawn_secondary_window(tree);
                task
            }
            ShellCommand::NewPrivateWindow => {
                let mut tree = TabTree::new_private_window();
                tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let (_id, task) = self.spawn_secondary_window(tree);
                task
            }
            ShellCommand::MoveTabToNewWindow => {
                if let Some(active_id) = self.tab_tree.active_tab_id
                    && self.tab_tree.can_move_to_new_window(active_id)
                    && let Some(subtree) = self.tab_tree.extract_subtree(active_id)
                {
                    let mut new_tree = if self.tab_tree.is_private_window {
                        TabTree::new_private_window()
                    } else {
                        TabTree::new()
                    };
                    new_tree.insert_subtree(subtree, None, None);
                    self.save_session();
                    let (_id, task) = self.spawn_secondary_window(new_tree);
                    return task;
                }
                Task::none()
            }
            ShellCommand::CloseActiveTab => {
                if let Some(active_id) = self.tab_tree.active_tab_id {
                    return self.close_tab_by_id(active_id);
                }
                Task::none()
            }
            ShellCommand::ReopenClosedTab => {
                let is_priv = self.tab_tree.is_private_context(None);
                let entry_opt = if is_priv {
                    self.tab_tree.pop_private_closed_tab()
                } else {
                    self.tab_tree.pop_closed_tab()
                };
                if let Some(entry) = entry_opt
                    && let Some(reopened_id) = self.tab_tree.restore_closed_tab_entry(entry)
                {
                    self.save_session();
                    if let Some(node) = self.tab_tree.nodes.get(&reopened_id).cloned() {
                        return self
                            .host
                            .on_tab_reopened(reopened_id, &node.kind, is_priv || node.is_private)
                            .map(ShellMessage::View);
                    }
                }
                Task::none()
            }
            ShellCommand::ReopenClosedWindow => {
                let is_priv = self.tab_tree.is_private_context(None);
                let entry_opt = if is_priv {
                    self.tab_tree.pop_private_closed_window()
                } else {
                    self.tab_tree.pop_closed_window()
                };
                if let Some(entry) = entry_opt {
                    let restored =
                        TabTree::from_window_snapshot(entry.window, self.max_next_tab_id());
                    let (_id, task) = self.spawn_secondary_window(restored);
                    return task;
                }
                Task::none()
            }
            ShellCommand::ClearClosedHistory => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_all_private_closed_history();
                } else {
                    self.tab_tree.clear_all_closed_history();
                }
                self.save_session();
                Task::none()
            }
            ShellCommand::SelectNextTab => {
                self.tab_tree.select_next();
                self.save_session();
                self.activate_current_tab()
            }
            ShellCommand::SelectPrevTab => {
                self.tab_tree.select_prev();
                self.save_session();
                self.activate_current_tab()
            }
            ShellCommand::SwitchParentTab => {
                if self.tab_tree.select_parent() {
                    self.save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::SwitchChildTab => {
                if self.tab_tree.select_child() {
                    self.save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::SwitchPrevSiblingTab => {
                if self.tab_tree.select_prev_sibling() {
                    self.save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::SwitchNextSiblingTab => {
                if self.tab_tree.select_next_sibling() {
                    self.save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::MoveTabUp => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_up(id);
                    self.save_session();
                }
                Task::none()
            }
            ShellCommand::MoveTabDown => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_down(id);
                    self.save_session();
                }
                Task::none()
            }
            ShellCommand::IncreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.increase_indent(id);
                    self.save_session();
                }
                Task::none()
            }
            ShellCommand::DecreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.decrease_indent(id);
                    self.save_session();
                }
                Task::none()
            }
            ShellCommand::CollapseActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    if let Some(node) = self.tab_tree.nodes.get(&id)
                        && !node.children.is_empty()
                        && !node.is_collapsed
                    {
                        self.tab_tree.set_collapsed(id, true);
                        self.save_session();
                    } else if self.tab_tree.select_parent() {
                        self.save_session();
                        return self.activate_current_tab();
                    }
                }
                Task::none()
            }
            ShellCommand::ExpandActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id
                    && let Some(node) = self.tab_tree.nodes.get(&id)
                    && !node.children.is_empty()
                {
                    if node.is_collapsed {
                        self.tab_tree.set_collapsed(id, false);
                        self.save_session();
                    } else if self.tab_tree.select_child() {
                        self.save_session();
                        return self.activate_current_tab();
                    }
                }
                Task::none()
            }
            ShellCommand::ToggleSidebar => {
                self.sidebar_visible = !self.sidebar_visible;
                Task::none()
            }
            ShellCommand::FocusUrlInput => {
                self.sidebar_visible = true;
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            ShellCommand::OpenSearch => {
                self.is_search_open = true;
                operation::focus(Id::new(BOTTOM_SEARCH_INPUT_ID))
            }
            ShellCommand::FindNext => {
                if let Some(active_id) = self.tab_tree.active_tab_id {
                    let q = self
                        .search_states
                        .get(&active_id)
                        .map(|s| s.query.clone())
                        .unwrap_or_default();
                    return self
                        .host
                        .on_search_step(active_id, true, &q)
                        .map(ShellMessage::View);
                }
                Task::none()
            }
            ShellCommand::FindPrev => {
                if let Some(active_id) = self.tab_tree.active_tab_id {
                    let q = self
                        .search_states
                        .get(&active_id)
                        .map(|s| s.query.clone())
                        .unwrap_or_default();
                    return self
                        .host
                        .on_search_step(active_id, false, &q)
                        .map(ShellMessage::View);
                }
                Task::none()
            }
            ShellCommand::RenameActiveTab => {
                if let Some(tab) = self.tab_tree.get_active_tab() {
                    self.renaming_tab = Some(tab.id);
                    self.renaming_title = tab.title.clone();
                    return operation::focus(Id::new(TAB_RENAME_INPUT_ID));
                }
                Task::none()
            }
            ShellCommand::NavigateBack => self.navigate_back(),
            ShellCommand::NavigateForward => self.navigate_forward(),
        }
    }

    fn handle_sidebar_message(
        &mut self,
        current_window: Option<iced::window::Id>,
        msg: SidebarMessage<H::HeaderAction>,
    ) -> Task<ShellMessage<H>> {
        match msg {
            SidebarMessage::NavigateBack => self.navigate_back(),
            SidebarMessage::NavigateForward => self.navigate_forward(),
            SidebarMessage::TabSelected(id) => {
                self.context_menu_tab = None;
                if self.tab_tree.active_tab_id == Some(id) {
                    if let Some(n) = self.tab_tree.nodes.get(&id)
                        && (!n.children.is_empty() || matches!(n.kind, ShellTabKind::Container))
                    {
                        self.tab_tree.toggle_collapse(id);
                    }
                    self.save_session();
                    return Task::none();
                }
                self.tab_tree.select_tab(id);
                self.save_session();
                self.activate_current_tab()
            }
            SidebarMessage::CloseTab(id) => {
                self.context_menu_tab = None;
                self.close_tab_by_id(id)
            }
            SidebarMessage::UrlInputChanged(val) => {
                self.sidebar_url_input = val;
                Task::none()
            }
            SidebarMessage::UrlSubmitted => {
                let raw = self.sidebar_url_input.trim().to_string();
                if raw.is_empty() {
                    return Task::none();
                }
                let is_priv = self.tab_tree.is_private_context(None);
                let Some((title, route, fetch_task)) = self.host.parse_url(&raw, is_priv) else {
                    return Task::none();
                };
                let active_is_blank = self
                    .tab_tree
                    .get_active_tab()
                    .is_some_and(|t| matches!(t.kind, ShellTabKind::Blank));
                if active_is_blank
                    && let Some(active_id) = self.tab_tree.active_tab_id
                {
                    self.tab_tree.navigate_tab_in_place(
                        active_id,
                        title,
                        ShellTabKind::View(route.clone()),
                    );
                    if let Some(uri) = route.canonical_uri() {
                        self.sidebar_url_input = uri;
                    }
                    let act_task = self.host.on_tab_activated(
                        active_id,
                        &ShellTabKind::View(route),
                        is_priv,
                    );
                    self.save_session();
                    return Task::batch(vec![
                        act_task.map(ShellMessage::View),
                        fetch_task.map(ShellMessage::View),
                    ]);
                }
                let nav_out = self.tab_tree.apply_nav_action(
                    self.tab_tree.active_tab_id,
                    NavAction::FocusOrOpen {
                        route: route.clone(),
                        title,
                        focus: true,
                    },
                    |a, b| a == b,
                );
                if let Some(uri) = route.canonical_uri() {
                    self.sidebar_url_input = uri;
                }
                let act_task = self.host.on_tab_activated(
                    nav_out.tab_id,
                    &ShellTabKind::View(route),
                    is_priv,
                );
                if nav_out.was_existing {
                    self.tab_blink = Some(TabBlinkState {
                        tab_id: nav_out.tab_id,
                        start_time: std::time::Instant::now(),
                    });
                }
                self.save_session();
                Task::batch(vec![
                    act_task.map(ShellMessage::View),
                    fetch_task.map(ShellMessage::View),
                ])
            }
            SidebarMessage::HeaderAction(action) => {
                let outcome = self.host.on_header_action(current_window, action);
                self.apply_host_outcome(outcome)
            }
            SidebarMessage::ToggleHistory => {
                self.is_history_open = !self.is_history_open;
                Task::none()
            }
            SidebarMessage::NewPrivateTab(parent_opt) => {
                self.context_menu_tab = None;
                let parent_id = parent_opt.or(self.tab_tree.active_tab_id);
                self.tab_tree
                    .add_private_tab(parent_id, "New Tab".to_string(), ShellTabKind::Blank);
                self.sidebar_url_input.clear();
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            SidebarMessage::NewPrivateWindow => {
                self.context_menu_tab = None;
                self.execute_shell_command(current_window, ShellCommand::NewPrivateWindow)
            }
            SidebarMessage::ReopenClosedTab(idx) => {
                let is_priv = self.tab_tree.is_private_context(None);
                let entry_opt = if is_priv {
                    self.tab_tree.remove_private_closed_tab_at(idx)
                } else {
                    self.tab_tree.remove_closed_tab_at(idx)
                };
                if let Some(entry) = entry_opt
                    && let Some(reopened_id) = self.tab_tree.restore_closed_tab_entry(entry)
                {
                    self.save_session();
                    if let Some(node) = self.tab_tree.nodes.get(&reopened_id).cloned() {
                        return self
                            .host
                            .on_tab_reopened(reopened_id, &node.kind, is_priv || node.is_private)
                            .map(ShellMessage::View);
                    }
                }
                Task::none()
            }
            SidebarMessage::DeleteClosedTab(idx) => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.remove_private_closed_tab_at(idx);
                } else {
                    self.tab_tree.remove_closed_tab_at(idx);
                }
                self.save_session();
                Task::none()
            }
            SidebarMessage::ClearClosedTabs => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_private_closed_tabs();
                } else {
                    self.tab_tree.clear_closed_tabs();
                }
                self.save_session();
                Task::none()
            }
            SidebarMessage::ReopenClosedWindow(idx) => {
                let is_priv = self.tab_tree.is_private_context(None);
                let entry_opt = if is_priv {
                    self.tab_tree.remove_private_closed_window_at(idx)
                } else {
                    self.tab_tree.remove_closed_window_at(idx)
                };
                if let Some(entry) = entry_opt {
                    let restored =
                        TabTree::from_window_snapshot(entry.window, self.max_next_tab_id());
                    let (_id, task) = self.spawn_secondary_window(restored);
                    return task;
                }
                Task::none()
            }
            SidebarMessage::DeleteClosedWindow(idx) => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.remove_private_closed_window_at(idx);
                } else {
                    self.tab_tree.remove_closed_window_at(idx);
                }
                self.save_session();
                Task::none()
            }
            SidebarMessage::ClearClosedWindows => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_private_closed_windows();
                } else {
                    self.tab_tree.clear_closed_windows();
                }
                self.save_session();
                Task::none()
            }
            SidebarMessage::ClearAllHistory => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_all_private_closed_history();
                } else {
                    self.tab_tree.clear_all_closed_history();
                }
                self.save_session();
                Task::none()
            }
            SidebarMessage::MoveTabToNewWindow(id) => {
                self.context_menu_tab = None;
                if self.tab_tree.can_move_to_new_window(id)
                    && let Some(subtree) = self.tab_tree.extract_subtree(id)
                {
                    let mut new_tree = if self.tab_tree.is_private_window {
                        TabTree::new_private_window()
                    } else {
                        TabTree::new()
                    };
                    new_tree.insert_subtree(subtree, None, None);
                    self.save_session();
                    let (_id, task) = self.spawn_secondary_window(new_tree);
                    return task;
                }
                Task::none()
            }
            SidebarMessage::TabPressed(id) => {
                self.context_menu_tab = None;
                self.pending_drag_tab = Some(id);
                self.pending_drag_origin = None;
                Task::none()
            }
            SidebarMessage::DragStarted(id) => {
                self.pending_drag_tab = None;
                self.dragged_tab = Some(id);
                self.dragged_source_window = current_window.or(self.main_window_id);
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                Task::none()
            }
            SidebarMessage::DragOver(dt) => {
                self.drop_target = Some(dt);
                self.drop_target_window = current_window.or(self.main_window_id);
                self.drag_outside_sidebar = false;
                Task::none()
            }
            SidebarMessage::DragLeave => {
                self.drop_target = None;
                Task::none()
            }
            SidebarMessage::Drop => self.finish_drag(current_window),
            SidebarMessage::CancelDrag => {
                self.cancel_drag_state();
                Task::none()
            }
            SidebarMessage::TabContextMenu(id) => {
                if self.context_menu_tab == Some(id) {
                    self.context_menu_tab = None;
                } else {
                    self.context_menu_tab = Some(id);
                }
                Task::none()
            }
            SidebarMessage::CloseContextMenu => {
                self.context_menu_tab = None;
                Task::none()
            }
            SidebarMessage::StartRename(id) => {
                self.context_menu_tab = None;
                if let Some(node) = self.tab_tree.nodes.get(&id) {
                    self.renaming_tab = Some(id);
                    self.renaming_title = node.title.clone();
                    return operation::focus(Id::new(TAB_RENAME_INPUT_ID));
                }
                Task::none()
            }
            SidebarMessage::RenameInputChanged(val) => {
                self.renaming_title = val;
                Task::none()
            }
            SidebarMessage::RenameSubmitted => {
                if let Some(id) = self.renaming_tab.take() {
                    self.tab_tree.rename_tab(id, self.renaming_title.clone());
                    self.renaming_title.clear();
                    self.save_session();
                }
                Task::none()
            }
            SidebarMessage::CancelRename => {
                self.renaming_tab = None;
                self.renaming_title.clear();
                Task::none()
            }
            SidebarMessage::MoveTabUp(id) => {
                self.context_menu_tab = None;
                self.tab_tree.move_up(id);
                self.save_session();
                Task::none()
            }
            SidebarMessage::MoveTabDown(id) => {
                self.context_menu_tab = None;
                self.tab_tree.move_down(id);
                self.save_session();
                Task::none()
            }
            SidebarMessage::IncreaseIndent(id) => {
                self.context_menu_tab = None;
                self.tab_tree.increase_indent(id);
                self.save_session();
                Task::none()
            }
            SidebarMessage::DecreaseIndent(id) => {
                self.context_menu_tab = None;
                self.tab_tree.decrease_indent(id);
                self.save_session();
                Task::none()
            }
        }
    }

    fn cancel_drag_state(&mut self) {
        self.pending_drag_tab = None;
        self.pending_drag_origin = None;
        self.dragged_tab = None;
        self.dragged_source_window = None;
        self.drop_target = None;
        self.drop_target_window = None;
        self.drag_outside_sidebar = false;
    }

    fn handle_cursor_moved(
        &mut self,
        current_window: Option<iced::window::Id>,
        point: iced::Point,
    ) -> Task<ShellMessage<H>> {
        if self.is_resizing_sidebar {
            self.sidebar_width = point.x.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
            return Task::none();
        }
        if let Some(pending_id) = self.pending_drag_tab {
            if let Some(origin) = self.pending_drag_origin {
                let dist = ((point.x - origin.x).powi(2) + (point.y - origin.y).powi(2)).sqrt();
                if dist >= 6.0 {
                    self.pending_drag_tab = None;
                    self.pending_drag_origin = None;
                    self.dragged_tab = Some(pending_id);
                    self.dragged_source_window = current_window.or(self.main_window_id);
                }
            } else {
                self.pending_drag_origin = Some(point);
            }
            return Task::none();
        }
        if let Some(dragged_id) = self.dragged_tab {
            let sidebar_w = if self.sidebar_visible {
                self.sidebar_width
            } else {
                0.0
            };
            if point.x >= 0.0
                && point.x <= sidebar_w + 24.0
                && point.y >= 0.0
                && point.y <= self.window_height
            {
                self.drop_target =
                    Sidebar::hit_test_drop_target(&self.tab_tree, dragged_id, point.y);
                self.drop_target_window = current_window.or(self.main_window_id);
                self.drag_outside_sidebar = false;
            } else {
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = true;
            }
        }
        Task::none()
    }

    fn finish_drag(
        &mut self,
        current_window: Option<iced::window::Id>,
    ) -> Task<ShellMessage<H>> {
        if let Some(clicked_id) = self.pending_drag_tab.take() {
            self.pending_drag_origin = None;
            return self
                .handle_sidebar_message(current_window, SidebarMessage::TabSelected(clicked_id));
        }
        let Some(dragged_id) = self.dragged_tab.take() else {
            self.cancel_drag_state();
            return Task::none();
        };
        let drop_target = self.drop_target.take();
        let outside = self.drag_outside_sidebar;
        self.cancel_drag_state();

        if let Some(dt) = drop_target {
            match dt.position {
                DropPosition::Before => {
                    self.tab_tree.drop_before(dragged_id, dt.target_id);
                }
                DropPosition::After => {
                    self.tab_tree.drop_after(dragged_id, dt.target_id);
                }
                DropPosition::Into => {
                    self.tab_tree.drop_into(dragged_id, dt.target_id);
                }
                DropPosition::RootEnd => {
                    self.tab_tree.move_to_root_end(dragged_id);
                }
            }
            self.save_session();
            return Task::none();
        }

        if outside
            && self.tab_tree.can_move_to_new_window(dragged_id)
            && let Some(subtree) = self.tab_tree.extract_subtree(dragged_id)
        {
            let mut new_tree = if self.tab_tree.is_private_window {
                TabTree::new_private_window()
            } else {
                TabTree::new()
            };
            new_tree.insert_subtree(subtree, None, None);
            self.save_session();
            let (_id, task) = self.spawn_secondary_window(new_tree);
            return task;
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, ShellMessage<H>> {
        self.render_window_chrome(
            self.main_window_id,
            &self.tab_tree,
            &self.tab_tree,
            &self.sidebar_url_input,
            self.sidebar_visible,
            self.is_search_open,
            self.is_history_open,
            self.context_menu_tab,
            self.renaming_tab,
            &self.renaming_title,
        )
    }

    pub fn view_window(&self, window_id: iced::window::Id) -> Element<'_, ShellMessage<H>> {
        if let Some(win) = self.app_windows.get(&window_id) {
            return self
                .render_window_chrome(
                    Some(window_id),
                    &win.tab_tree,
                    &self.tab_tree,
                    &win.sidebar_url_input,
                    win.sidebar_visible,
                    win.is_search_open,
                    win.is_history_open,
                    win.context_menu_tab,
                    win.renaming_tab,
                    &win.renaming_title,
                )
                .map(move |msg| ShellMessage::WindowScoped(window_id, Box::new(msg)))
                .boxed();
        }
        if self.main_window_id.is_some() && Some(window_id) != self.main_window_id {
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        }
        self.view()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_window_chrome<'a>(
        &'a self,
        window_id: Option<iced::window::Id>,
        tab_tree: &'a TabTree<H::Route>,
        history_tree: &'a TabTree<H::Route>,
        url_input: &'a str,
        sidebar_visible: bool,
        is_search_open: bool,
        is_history_open: bool,
        context_menu_tab: Option<TabId>,
        renaming_tab: Option<TabId>,
        renaming_title: &'a str,
    ) -> Element<'a, ShellMessage<H>> {
        let palette = self.host.palette();
        let p = *palette;

        let sidebar_elem = if sidebar_visible {
            let header_buttons = self
                .host
                .header_buttons(window_id, tab_tree.is_private_window);
            let drop_target = if self.drop_target_window == window_id
                || (window_id == self.main_window_id && self.drop_target_window.is_none())
            {
                self.drop_target
            } else {
                None
            };
            let params = SidebarViewParams {
                tab_tree,
                history_tree,
                url_input,
                url_placeholder: self.host.url_placeholder(),
                header_buttons,
                dragged_tab: self.dragged_tab,
                drop_target,
                context_menu_tab,
                renaming_tab,
                renaming_title,
                is_history_open,
                palette,
                tab_blink: self.tab_blink.as_ref(),
            };
            Some(capture_focused_keyboard(
                Sidebar::view_for_window(params, self.sidebar_width)
                    .map(ShellMessage::Sidebar)
                    .boxed(),
            ))
        } else {
            None
        };

        let active_pane: Element<'a, ShellMessage<H>> =
            if let Some(active_tab) = tab_tree.get_active_tab() {
                let is_priv = tab_tree.is_private_window || active_tab.is_private;
                let search_state = self.search_states.get(&active_tab.id);
                match &active_tab.kind {
                    ShellTabKind::Blank => {
                        if let Some(custom) = self.host.view_blank(active_tab.id, is_priv, palette)
                        {
                            custom.map(ShellMessage::View).boxed()
                        } else {
                            view_blank_tab(is_priv, self.host.url_placeholder(), palette)
                                .map(ShellMessage::DefaultView)
                                .boxed()
                        }
                    }
                    ShellTabKind::Container => {
                        if let Some(custom) =
                            self.host
                                .view_container(active_tab.id, tab_tree, is_priv, palette)
                        {
                            custom.map(ShellMessage::View).boxed()
                        } else {
                            view_container_overview(active_tab.id, tab_tree, palette)
                                .map(ShellMessage::DefaultView)
                                .boxed()
                        }
                    }
                    ShellTabKind::View(route) => self
                        .host
                        .view_route(active_tab.id, route, is_priv, search_state, palette)
                        .map(ShellMessage::View)
                        .boxed(),
                }
            } else {
                view_blank_tab(
                    tab_tree.is_private_window,
                    self.host.url_placeholder(),
                    palette,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            };

        let mut content_col = column![active_pane]
            .width(Length::Fill)
            .height(Length::Fill);

        if is_search_open {
            let (query, highlight_enabled, status) =
                if let Some(active_id) = tab_tree.active_tab_id {
                    let st = self.search_states.get(&active_id);
                    let q = st.map(|s| s.query.as_str()).unwrap_or("");
                    let hl = st.map(|s| s.highlight_enabled).unwrap_or(true);
                    let status = self.host.search_status(active_id, q);
                    (q, hl, status)
                } else {
                    ("", true, Default::default())
                };
            let bar = capture_focused_keyboard(
                SearchBar::view(
                    query,
                    status.match_count,
                    status.current_match_idx,
                    highlight_enabled,
                    palette,
                )
                .map(ShellMessage::SearchBar)
                .boxed(),
            );
            content_col = content_col.push(bar);
        }

        let mut main_body = row![].width(Length::Fill).height(Length::Fill);
        if let Some(s) = sidebar_elem {
            main_body = main_body.push(s);

            let is_resizing = self.is_resizing_sidebar;
            let resizer = mouse_area(
                container(Space::new())
                    .width(Length::Fixed(5.0))
                    .height(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: if is_resizing {
                            Some(p.accent.into())
                        } else {
                            Some(p.border_color.into())
                        },
                        ..Default::default()
                    }),
            )
            .interaction(iced::mouse::Interaction::ResizingHorizontally)
            .on_press(ShellMessage::SidebarResizeStarted)
            .on_release(ShellMessage::SidebarResizeEnded)
            .on_double_click(ShellMessage::SidebarWidthReset);

            main_body = main_body.push(resizer.boxed());
        }
        main_body = main_body.push(content_col.boxed());

        let base = container(main_body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            })
            .boxed();

        let mut layers = vec![base];
        if let Some(overlay) = self.host.view_overlay(window_id, palette) {
            layers.push(overlay.map(ShellMessage::View).boxed());
        }
        // Always wrap in Stack even when layers.len() == 1 so modal overlays never reset Scrollable state.
        iced::widget::Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    }

    pub fn subscription(&self) -> Subscription<ShellMessage<H>> {
        let events = iced::event::listen_with(|event, status, window_id| {
            let wrap = move |msg: ShellMessage<H>| {
                ShellMessage::WindowScoped(window_id, Box::new(msg))
            };
            match event {
                iced::Event::Window(win_ev) => match win_ev {
                    iced::window::Event::CloseRequested => {
                        Some(ShellMessage::WindowCloseRequested(window_id))
                    }
                    iced::window::Event::Closed => Some(ShellMessage::WindowClosed(window_id)),
                    iced::window::Event::Focused => Some(ShellMessage::WindowFocused(window_id)),
                    iced::window::Event::Moved(pt) => {
                        Some(ShellMessage::WindowMoved(window_id, pt))
                    }
                    iced::window::Event::Resized(sz) => {
                        Some(ShellMessage::WindowResized(window_id, sz.width, sz.height))
                    }
                    _ => None,
                },
                iced::Event::Mouse(mouse_ev) => match mouse_ev {
                    iced::mouse::Event::CursorMoved { position } => {
                        Some(wrap(ShellMessage::CursorMovedInWindow(position)))
                    }
                    iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left) => {
                        Some(wrap(ShellMessage::GlobalMouseReleased))
                    }
                    iced::mouse::Event::ButtonPressed(iced::mouse::Button::Back) => {
                        Some(wrap(ShellMessage::MouseBack))
                    }
                    iced::mouse::Event::ButtonPressed(iced::mouse::Button::Forward) => {
                        Some(wrap(ShellMessage::MouseForward))
                    }
                    _ => None,
                },
                iced::Event::Keyboard(kb_ev) => match kb_ev {
                    iced::keyboard::Event::ModifiersChanged(mods) => {
                        Some(ShellMessage::ModifiersChanged(mods))
                    }
                    iced::keyboard::Event::KeyPressed {
                        key,
                        physical_key,
                        modifiers,
                        ..
                    } => {
                        let is_esc = matches!(
                            key.as_ref(),
                            iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
                        );
                        if status == iced::event::Status::Captured && !is_esc {
                            return None;
                        }
                        let code = match physical_key {
                            iced::keyboard::key::Physical::Code(c) => c,
                            _ => iced::keyboard::key::Code::F24,
                        };
                        let input = key_press_input_from_iced(&key, &code, &modifiers);
                        Some(wrap(ShellMessage::KeyEventCheckFocus(input)))
                    }
                    _ => None,
                },
                _ => None,
            }
        });

        let mut subs = vec![events, self.host.subscription().map(ShellMessage::View)];
        if self.tab_blink.is_some() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(50))
                    .map(|_| ShellMessage::TabBlinkTick),
            );
        }
        Subscription::batch(subs)
    }
}
