use std::path::PathBuf;

use iced::{Element, Subscription, Task};
use serde::de::DeserializeOwned;
use serde::Serialize;

use bough_core::{NavAction, RouteMeta, ShellTabKind, TabBadge, TabId, TabTree};
use crate::search_bar::{SearchStatus, TabSearchState};
use crate::sidebar::SidebarHeaderButton;
use crate::theme::AppPalette;

/// Per-window browser chrome state for secondary `BrowserShell` windows (and `rschan` secondary windows).
#[derive(Debug, Clone)]
pub struct AppWindowState<R> {
    pub window_id: iced::window::Id,
    pub tab_tree: TabTree<R>,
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

impl<R: RouteMeta + Clone> AppWindowState<R> {
    pub fn new(window_id: iced::window::Id, tab_tree: TabTree<R>) -> Self {
        Self {
            window_id,
            tab_tree,
            sidebar_url_input: String::new(),
            sidebar_visible: true,
            is_search_open: false,
            is_history_open: false,
            context_menu_tab: None,
            renaming_tab: None,
            renaming_title: String::new(),
            window_width: 1280.0,
            window_height: 840.0,
            window_position: None,
        }
    }
}

/// Side-effect bundle returned by a [`BrowserHost`] or [`crate::router::ViewPlugin`] on updates.
pub struct HostOutcome<R, M> {
    pub task: Task<M>,
    pub nav_actions: Vec<(Option<TabId>, NavAction<R>)>,
    pub badge_updates: Vec<(TabId, TabBadge)>,
    pub title_updates: Vec<(TabId, String)>,
}

impl<R, M> Default for HostOutcome<R, M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<R, M> HostOutcome<R, M> {
    pub fn none() -> Self {
        Self {
            task: Task::none(),
            nav_actions: Vec::new(),
            badge_updates: Vec::new(),
            title_updates: Vec::new(),
        }
    }

    pub fn from_task(task: Task<M>) -> Self {
        Self {
            task,
            ..Self::none()
        }
    }

    pub fn with_nav(mut self, source_tab: Option<TabId>, action: NavAction<R>) -> Self {
        self.nav_actions.push((source_tab, action));
        self
    }

    pub fn with_badge(mut self, tab_id: TabId, badge: TabBadge) -> Self {
        self.badge_updates.push((tab_id, badge));
        self
    }

    pub fn with_title(mut self, tab_id: TabId, title: impl Into<String>) -> Self {
        self.title_updates.push((tab_id, title.into()));
        self
    }

    pub fn map<N>(self, f: impl FnMut(M) -> N + Send + 'static) -> HostOutcome<R, N>
    where
        M: MaybeSend + 'static,
        N: MaybeSend + 'static,
    {
        HostOutcome {
            task: self.task.map(f),
            nav_actions: self.nav_actions,
            badge_updates: self.badge_updates,
            title_updates: self.title_updates,
        }
    }
}

pub trait MaybeSend: Send {}
impl<T: Send> MaybeSend for T {}

/// Adapter interface connecting a domain application or [`crate::router::ViewRouter`] into [`crate::shell::BrowserShell`].
pub trait BrowserHost: Sized + 'static {
    type Route: RouteMeta + Serialize + DeserializeOwned + Clone + PartialEq + Send + 'static;
    type ViewMessage: Clone + std::fmt::Debug + Send + 'static;
    type HeaderAction: Clone + std::fmt::Debug + Send + 'static;

    fn app_name(&self) -> &str {
        "bough"
    }

    fn application_id(&self) -> &str {
        "bough"
    }

    fn url_placeholder(&self) -> &str {
        "Open URL or route..."
    }

    fn palette(&self) -> &AppPalette;

    fn session_path(&self) -> Option<PathBuf> {
        None
    }

    fn default_tree(&mut self) -> TabTree<Self::Route> {
        let mut tree = TabTree::new();
        tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        tree
    }

    fn header_buttons(
        &self,
        _window_id: Option<iced::window::Id>,
        _is_private_window: bool,
    ) -> Vec<SidebarHeaderButton<Self::HeaderAction>> {
        vec![SidebarHeaderButton::HistoryToggle]
    }

    /// Parses user URL bar input into `(initial_title, route, fetch_task)`.
    fn parse_url(
        &mut self,
        input: &str,
        is_private: bool,
    ) -> Option<(String, Self::Route, Task<Self::ViewMessage>)>;

    fn on_tab_activated(
        &mut self,
        _tab_id: TabId,
        _kind: &ShellTabKind<Self::Route>,
        _is_private: bool,
    ) -> Task<Self::ViewMessage> {
        Task::none()
    }

    fn on_tab_closed(&mut self, _tab_id: TabId, _is_private: bool) {}

    fn on_tab_reopened(
        &mut self,
        tab_id: TabId,
        kind: &ShellTabKind<Self::Route>,
        is_private: bool,
    ) -> Task<Self::ViewMessage> {
        self.on_tab_activated(tab_id, kind, is_private)
    }

    fn on_all_private_closed(&mut self) {}

    fn on_header_action(
        &mut self,
        _window_id: Option<iced::window::Id>,
        _action: Self::HeaderAction,
    ) -> HostOutcome<Self::Route, Self::ViewMessage> {
        HostOutcome::none()
    }

    fn update_view(
        &mut self,
        active_tab: Option<TabId>,
        is_private: bool,
        msg: Self::ViewMessage,
    ) -> HostOutcome<Self::Route, Self::ViewMessage>;

    fn view_route<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a Self::Route,
        is_private: bool,
        search: Option<&'a TabSearchState>,
        palette: &'a AppPalette,
    ) -> Element<'a, Self::ViewMessage>;

    fn view_blank<'a>(
        &'a self,
        _tab_id: TabId,
        _is_private: bool,
        _palette: &'a AppPalette,
    ) -> Option<Element<'a, Self::ViewMessage>> {
        None
    }

    fn view_container<'a>(
        &'a self,
        _tab_id: TabId,
        _tab_tree: &'a TabTree<Self::Route>,
        _is_private: bool,
        _palette: &'a AppPalette,
    ) -> Option<Element<'a, Self::ViewMessage>> {
        None
    }

    fn view_overlay<'a>(
        &'a self,
        _window_id: Option<iced::window::Id>,
        _palette: &'a AppPalette,
    ) -> Option<Element<'a, Self::ViewMessage>> {
        None
    }

    fn search_status(&self, _tab_id: TabId, _query: &str) -> SearchStatus {
        SearchStatus::default()
    }

    fn on_search_query_changed(
        &mut self,
        _tab_id: TabId,
        _query: &str,
    ) -> Task<Self::ViewMessage> {
        Task::none()
    }

    fn on_search_step(
        &mut self,
        _tab_id: TabId,
        _forward: bool,
        _query: &str,
    ) -> Task<Self::ViewMessage> {
        Task::none()
    }

    fn on_search_toggle_highlight(
        &mut self,
        _tab_id: TabId,
        _enabled: bool,
    ) -> Task<Self::ViewMessage> {
        Task::none()
    }

    fn subscription(&self) -> Subscription<Self::ViewMessage> {
        Subscription::none()
    }
}
