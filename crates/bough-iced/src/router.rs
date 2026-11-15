use std::any::Any;

use iced::widget::{container, text};
use iced::{Element, Length, Subscription, Task, Widget};
use serde::{Deserialize, Serialize};

use bough_core::{NavAction, RouteMeta, ShellTabKind, TabId, TabTree};
use crate::host::{BrowserHost, HostOutcome};
use crate::search_bar::{SearchStatus, TabSearchState};
use crate::sidebar::SidebarHeaderButton;
use crate::theme::{AppPalette, DARK_PALETTE};

/// Generic serializable route descriptor routed by [`ViewRouter`] across registered [`ViewPlugin`]s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginRoute {
    pub plugin_id: String,
    pub uri: String,
    pub title: String,
    pub icon: String,
}

impl RouteMeta for PluginRoute {
    fn canonical_uri(&self) -> Option<String> {
        Some(self.uri.clone())
    }

    fn default_title(&self) -> String {
        self.title.clone()
    }

    fn default_icon(&self) -> &'static str {
        match self.icon.as_str() {
            "📝" => "📝",
            "🔖" => "🔖",
            "📊" => "📊",
            "🗂" => "🗂",
            "🌐" => "🌐",
            "⚙" => "⚙",
            _ => "📄",
        }
    }
}

/// Type-erased cloneable message envelope used internally by [`ViewRouter`].
pub trait DynPluginMessage: std::fmt::Debug + Send + 'static {
    fn clone_box(&self) -> Box<dyn DynPluginMessage>;
    fn into_any(self: Box<Self>) -> Box<dyn Any + Send>;
}

impl<T: Clone + std::fmt::Debug + Send + 'static> DynPluginMessage for T {
    fn clone_box(&self) -> Box<dyn DynPluginMessage> {
        Box::new(self.clone())
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any + Send> {
        self
    }
}

#[derive(Debug)]
pub struct RouterMessage {
    pub plugin_id: String,
    pub payload: Box<dyn DynPluginMessage>,
}

impl Clone for RouterMessage {
    fn clone(&self) -> Self {
        Self {
            plugin_id: self.plugin_id.clone(),
            payload: self.payload.clone_box(),
        }
    }
}

/// Strongly-typed modular content view plugin registered into a [`ViewRouter`].
pub trait ViewPlugin: Send + 'static {
    type Message: Clone + std::fmt::Debug + Send + 'static;

    /// Unique identifier for this plugin (e.g. `"notes"`, `"bookmarks"`).
    fn id(&self) -> &'static str;

    /// Attempts to claim and parse a URL string entered by the user.
    fn parse_url(
        &mut self,
        input: &str,
        is_private: bool,
    ) -> Option<(PluginRoute, Task<Self::Message>)>;

    fn on_tab_activated(
        &mut self,
        _tab_id: TabId,
        _route: &PluginRoute,
        _is_private: bool,
    ) -> Task<Self::Message> {
        Task::none()
    }

    fn on_tab_closed(&mut self, _tab_id: TabId, _is_private: bool) {}

    fn on_all_private_closed(&mut self) {}

    fn update(
        &mut self,
        active_tab: Option<TabId>,
        is_private: bool,
        msg: Self::Message,
    ) -> HostOutcome<PluginRoute, Self::Message>;

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a PluginRoute,
        is_private: bool,
        search: Option<&'a TabSearchState>,
        palette: &'a AppPalette,
    ) -> Element<'a, Self::Message>;

    fn search_status(&self, _tab_id: TabId, _query: &str) -> SearchStatus {
        SearchStatus::default()
    }

    fn on_search_query_changed(
        &mut self,
        _tab_id: TabId,
        _query: &str,
    ) -> Task<Self::Message> {
        Task::none()
    }

    fn on_search_step(
        &mut self,
        _tab_id: TabId,
        _forward: bool,
        _query: &str,
    ) -> Task<Self::Message> {
        Task::none()
    }

    fn on_search_toggle_highlight(
        &mut self,
        _tab_id: TabId,
        _enabled: bool,
    ) -> Task<Self::Message> {
        Task::none()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::none()
    }
}

trait ErasedViewPlugin: Send + 'static {
    fn id(&self) -> &'static str;
    fn parse_url(
        &mut self,
        input: &str,
        is_private: bool,
    ) -> Option<(PluginRoute, Task<RouterMessage>)>;
    fn on_tab_activated(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> Task<RouterMessage>;
    fn on_tab_closed(&mut self, tab_id: TabId, is_private: bool);
    fn on_all_private_closed(&mut self);
    fn update_erased(
        &mut self,
        active_tab: Option<TabId>,
        is_private: bool,
        payload: Box<dyn DynPluginMessage>,
    ) -> HostOutcome<PluginRoute, RouterMessage>;
    fn view_erased<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a PluginRoute,
        is_private: bool,
        search: Option<&'a TabSearchState>,
        palette: &'a AppPalette,
    ) -> Element<'a, RouterMessage>;
    fn search_status(&self, tab_id: TabId, query: &str) -> SearchStatus;
    fn on_search_query_changed(&mut self, tab_id: TabId, query: &str) -> Task<RouterMessage>;
    fn on_search_step(&mut self, tab_id: TabId, forward: bool, query: &str) -> Task<RouterMessage>;
    fn on_search_toggle_highlight(&mut self, tab_id: TabId, enabled: bool) -> Task<RouterMessage>;
    fn subscription(&self) -> Subscription<RouterMessage>;
}

struct PluginWrapper<P: ViewPlugin>(P);

impl<P: ViewPlugin> ErasedViewPlugin for PluginWrapper<P> {
    fn id(&self) -> &'static str {
        self.0.id()
    }

    fn parse_url(
        &mut self,
        input: &str,
        is_private: bool,
    ) -> Option<(PluginRoute, Task<RouterMessage>)> {
        let pid = self.0.id().to_string();
        let (route, task) = self.0.parse_url(input, is_private)?;
        let mapped = task.map(move |m| RouterMessage {
            plugin_id: pid.clone(),
            payload: Box::new(m),
        });
        Some((route, mapped))
    }

    fn on_tab_activated(
        &mut self,
        tab_id: TabId,
        route: &PluginRoute,
        is_private: bool,
    ) -> Task<RouterMessage> {
        let pid = self.0.id().to_string();
        self.0
            .on_tab_activated(tab_id, route, is_private)
            .map(move |m| RouterMessage {
                plugin_id: pid.clone(),
                payload: Box::new(m),
            })
    }

    fn on_tab_closed(&mut self, tab_id: TabId, is_private: bool) {
        self.0.on_tab_closed(tab_id, is_private);
    }

    fn on_all_private_closed(&mut self) {
        self.0.on_all_private_closed();
    }

    fn update_erased(
        &mut self,
        active_tab: Option<TabId>,
        is_private: bool,
        payload: Box<dyn DynPluginMessage>,
    ) -> HostOutcome<PluginRoute, RouterMessage> {
        let pid = self.0.id().to_string();
        if let Ok(typed) = payload.into_any().downcast::<P::Message>() {
            self.0
                .update(active_tab, is_private, *typed)
                .map(move |m| RouterMessage {
                    plugin_id: pid.clone(),
                    payload: Box::new(m),
                })
        } else {
            HostOutcome::none()
        }
    }

    fn view_erased<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a PluginRoute,
        is_private: bool,
        search: Option<&'a TabSearchState>,
        palette: &'a AppPalette,
    ) -> Element<'a, RouterMessage> {
        let pid = self.0.id();
        self.0
            .view(tab_id, route, is_private, search, palette)
            .map(move |m| RouterMessage {
                plugin_id: pid.to_string(),
                payload: Box::new(m),
            })
            .boxed()
    }

    fn search_status(&self, tab_id: TabId, query: &str) -> SearchStatus {
        self.0.search_status(tab_id, query)
    }

    fn on_search_query_changed(&mut self, tab_id: TabId, query: &str) -> Task<RouterMessage> {
        let pid = self.0.id().to_string();
        self.0
            .on_search_query_changed(tab_id, query)
            .map(move |m| RouterMessage {
                plugin_id: pid.clone(),
                payload: Box::new(m),
            })
    }

    fn on_search_step(&mut self, tab_id: TabId, forward: bool, query: &str) -> Task<RouterMessage> {
        let pid = self.0.id().to_string();
        self.0
            .on_search_step(tab_id, forward, query)
            .map(move |m| RouterMessage {
                plugin_id: pid.clone(),
                payload: Box::new(m),
            })
    }

    fn on_search_toggle_highlight(&mut self, tab_id: TabId, enabled: bool) -> Task<RouterMessage> {
        let pid = self.0.id().to_string();
        self.0
            .on_search_toggle_highlight(tab_id, enabled)
            .map(move |m| RouterMessage {
                plugin_id: pid.clone(),
                payload: Box::new(m),
            })
    }

    fn subscription(&self) -> Subscription<RouterMessage> {
        self.0
            .subscription()
            .with(self.0.id())
            .map(|(pid, m)| RouterMessage {
                plugin_id: pid.to_string(),
                payload: Box::new(m),
            })
    }
}

#[derive(Debug, Clone)]
pub enum RouterHeaderAction {
    ToggleTheme,
}

/// Composable `BrowserHost` that dispatches URL schemes, tabs, search hooks, and messages across multiple [`ViewPlugin`]s.
pub struct ViewRouter {
    app_name: String,
    application_id: String,
    url_placeholder: String,
    palette: AppPalette,
    is_light: bool,
    plugins: Vec<Box<dyn ErasedViewPlugin>>,
    tab_owners: std::collections::HashMap<TabId, String>,
    initial_routes: Vec<(Option<usize>, PluginRoute)>,
}

impl ViewRouter {
    pub fn new(app_name: impl Into<String>) -> Self {
        let name = app_name.into();
        Self {
            application_id: name.to_lowercase().replace(' ', "-"),
            app_name: name,
            url_placeholder: "Open URL (e.g. note://welcome or bookmarks://all)...".to_string(),
            palette: DARK_PALETTE,
            is_light: false,
            plugins: Vec::new(),
            tab_owners: std::collections::HashMap::new(),
            initial_routes: Vec::new(),
        }
    }

    pub fn with_url_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.url_placeholder = placeholder.into();
        self
    }

    pub fn with_plugin<P: ViewPlugin>(mut self, plugin: P) -> Self {
        self.plugins.push(Box::new(PluginWrapper(plugin)));
        self
    }

    pub fn with_initial_tab(mut self, parent_idx: Option<usize>, route: PluginRoute) -> Self {
        self.initial_routes.push((parent_idx, route));
        self
    }

    fn find_plugin_mut(&mut self, plugin_id: &str) -> Option<&mut Box<dyn ErasedViewPlugin>> {
        self.plugins.iter_mut().find(|p| p.id() == plugin_id)
    }

    fn find_plugin(&self, plugin_id: &str) -> Option<&dyn ErasedViewPlugin> {
        self.plugins
            .iter()
            .find(|p| p.id() == plugin_id)
            .map(|b| b.as_ref())
    }
}

impl BrowserHost for ViewRouter {
    type Route = PluginRoute;
    type ViewMessage = RouterMessage;
    type HeaderAction = RouterHeaderAction;

    fn app_name(&self) -> &str {
        &self.app_name
    }

    fn application_id(&self) -> &str {
        &self.application_id
    }

    fn url_placeholder(&self) -> &str {
        &self.url_placeholder
    }

    fn palette(&self) -> &AppPalette {
        &self.palette
    }

    fn default_tree(&mut self) -> TabTree<Self::Route> {
        let mut tree = TabTree::new();
        if self.initial_routes.is_empty() {
            tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            return tree;
        }
        let mut added_ids: Vec<TabId> = Vec::new();
        let initial = self.initial_routes.clone();
        for (parent_idx, route) in initial {
            let parent = parent_idx.and_then(|idx| added_ids.get(idx).copied());
            let title = route.title.clone();
            let pid = route.plugin_id.clone();
            let id = tree.add_tab(parent, title, ShellTabKind::View(route));
            self.tab_owners.insert(id, pid);
            added_ids.push(id);
        }
        if let Some(&first) = added_ids.first() {
            tree.select_tab(first);
        }
        tree
    }

    fn header_buttons(
        &self,
        _window_id: Option<iced::window::Id>,
        _is_private_window: bool,
    ) -> Vec<SidebarHeaderButton<Self::HeaderAction>> {
        vec![
            SidebarHeaderButton::HistoryToggle,
            SidebarHeaderButton::Host(crate::sidebar::SidebarActionSpec {
                icon: if self.is_light { "🌙" } else { "☀" },
                label: "Theme",
                is_active: self.is_light,
                action: RouterHeaderAction::ToggleTheme,
            }),
        ]
    }

    fn parse_url(
        &mut self,
        input: &str,
        is_private: bool,
    ) -> Option<(String, Self::Route, Task<Self::ViewMessage>)> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }
        for plugin in &mut self.plugins {
            if let Some((route, task)) = plugin.parse_url(trimmed, is_private) {
                let title = route.title.clone();
                return Some((title, route, task));
            }
        }
        None
    }

    fn on_tab_activated(
        &mut self,
        tab_id: TabId,
        kind: &ShellTabKind<Self::Route>,
        is_private: bool,
    ) -> Task<Self::ViewMessage> {
        if let ShellTabKind::View(route) = kind {
            self.tab_owners.insert(tab_id, route.plugin_id.clone());
            if let Some(plugin) = self.find_plugin_mut(&route.plugin_id) {
                return plugin.on_tab_activated(tab_id, route, is_private);
            }
        }
        Task::none()
    }

    fn on_tab_closed(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(pid) = self.tab_owners.remove(&tab_id)
            && let Some(plugin) = self.find_plugin_mut(&pid)
        {
            plugin.on_tab_closed(tab_id, is_private);
        }
    }

    fn on_all_private_closed(&mut self) {
        for plugin in &mut self.plugins {
            plugin.on_all_private_closed();
        }
    }

    fn on_header_action(
        &mut self,
        _window_id: Option<iced::window::Id>,
        action: Self::HeaderAction,
    ) -> HostOutcome<Self::Route, Self::ViewMessage> {
        match action {
            RouterHeaderAction::ToggleTheme => {
                self.is_light = !self.is_light;
                self.palette = if self.is_light {
                    crate::theme::LIGHT_PALETTE
                } else {
                    crate::theme::DARK_PALETTE
                };
                HostOutcome::none()
            }
        }
    }

    fn update_view(
        &mut self,
        active_tab: Option<TabId>,
        is_private: bool,
        msg: Self::ViewMessage,
    ) -> HostOutcome<Self::Route, Self::ViewMessage> {
        let Some(plugin) = self.find_plugin_mut(&msg.plugin_id) else {
            return HostOutcome::none();
        };
        let mut outcome = plugin.update_erased(active_tab, is_private, msg.payload);
        // Ensure any Cross-plugin URL string navigation can also resolve if needed
        for (_src, nav) in &mut outcome.nav_actions {
            let route = match nav {
                NavAction::OpenNew { route, .. }
                | NavAction::OpenBackground { route, .. }
                | NavAction::FocusOrOpen { route, .. }
                | NavAction::ReplaceActive { route, .. } => route,
            };
            if route.plugin_id.is_empty() {
                for p in &mut self.plugins {
                    if let Some((resolved, _)) = p.parse_url(&route.uri, is_private) {
                        *route = resolved;
                        break;
                    }
                }
            }
        }
        outcome
    }

    fn view_route<'a>(
        &'a self,
        tab_id: TabId,
        route: &'a Self::Route,
        is_private: bool,
        search: Option<&'a TabSearchState>,
        palette: &'a AppPalette,
    ) -> Element<'a, Self::ViewMessage> {
        if let Some(plugin) = self.find_plugin(&route.plugin_id) {
            plugin.view_erased(tab_id, route, is_private, search, palette)
        } else {
            let p = *palette;
            container(
                text(format!("No plugin registered for '{}'", route.plugin_id))
                    .size(14)
                    .color(p.danger),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .boxed()
        }
    }

    fn search_status(&self, tab_id: TabId, query: &str) -> SearchStatus {
        if let Some(pid) = self.tab_owners.get(&tab_id)
            && let Some(plugin) = self.find_plugin(pid)
        {
            return plugin.search_status(tab_id, query);
        }
        SearchStatus::default()
    }

    fn on_search_query_changed(
        &mut self,
        tab_id: TabId,
        query: &str,
    ) -> Task<Self::ViewMessage> {
        if let Some(pid) = self.tab_owners.get(&tab_id).cloned()
            && let Some(plugin) = self.find_plugin_mut(&pid)
        {
            return plugin.on_search_query_changed(tab_id, query);
        }
        Task::none()
    }

    fn on_search_step(
        &mut self,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> Task<Self::ViewMessage> {
        if let Some(pid) = self.tab_owners.get(&tab_id).cloned()
            && let Some(plugin) = self.find_plugin_mut(&pid)
        {
            return plugin.on_search_step(tab_id, forward, query);
        }
        Task::none()
    }

    fn on_search_toggle_highlight(
        &mut self,
        tab_id: TabId,
        enabled: bool,
    ) -> Task<Self::ViewMessage> {
        if let Some(pid) = self.tab_owners.get(&tab_id).cloned()
            && let Some(plugin) = self.find_plugin_mut(&pid)
        {
            return plugin.on_search_toggle_highlight(tab_id, enabled);
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Self::ViewMessage> {
        let subs: Vec<Subscription<Self::ViewMessage>> =
            self.plugins.iter().map(|p| p.subscription()).collect();
        Subscription::batch(subs)
    }
}
