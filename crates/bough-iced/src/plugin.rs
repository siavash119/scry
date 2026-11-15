use std::any::Any;
use std::collections::HashSet;
use std::path::PathBuf;

use bough_core::{
    FeedItem, KeyPressInput, NavAction, PluginKeybindSpec, RouteMeta, ShellCommand, TabBadge,
    TabId, TabTree,
};
use iced::{Element, Subscription, Task, Widget};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::profile::PluginContext;
use crate::search_bar::{SearchStatus, TabSearchState};
use crate::theme::AppPalette;

pub const SYSTEM_PLUGIN_ID: &str = "__bough__";

/// Serializable route envelope stored inside [`TabTree<PluginRoute>`] and [`bough_core::RouteHistory`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PluginRoute {
    pub plugin_id: String,
    pub uri: String,
    pub title: String,
    pub icon: String,
    #[serde(default = "default_display_type")]
    pub display_type: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}

fn default_display_type() -> String {
    "Page".to_string()
}

impl PluginRoute {
    pub fn from_typed<R: Serialize>(
        plugin_id: &str,
        meta: PluginRouteMeta,
        route: &R,
    ) -> Option<Self> {
        let payload = serde_json::to_value(route).ok()?;
        let uri = meta.canonical_uri.unwrap_or_default();
        Some(Self {
            plugin_id: plugin_id.to_string(),
            uri,
            title: meta.default_title,
            icon: meta.icon,
            display_type: meta.display_type,
            payload,
        })
    }

    pub fn decode_payload<R: DeserializeOwned>(&self) -> Option<R> {
        serde_json::from_value(self.payload.clone()).ok()
    }

    /// Built-in `bough://settings` system route (`section` e.g. `Some("appearance")`, `Some("chan:filters")`, or `None`).
    pub fn settings(section: Option<&str>) -> Self {
        let sec = section.map(str::trim).filter(|s| !s.is_empty());
        let uri = match sec {
            Some(s) => format!("bough://settings/{s}"),
            None => "bough://settings".to_string(),
        };
        Self {
            plugin_id: SYSTEM_PLUGIN_ID.to_string(),
            uri,
            title: "Settings".to_string(),
            icon: "⚙".to_string(),
            display_type: "Settings".to_string(),
            payload: serde_json::json!({
                "kind": "settings",
                "section": sec.unwrap_or("appearance"),
            }),
        }
    }

    pub fn is_settings(&self) -> bool {
        self.plugin_id == SYSTEM_PLUGIN_ID
            && self
                .payload
                .get("kind")
                .and_then(|v| v.as_str())
                .is_some_and(|k| k == "settings")
    }

    pub fn settings_section(&self) -> Option<&str> {
        if self.is_settings() {
            self.payload.get("section").and_then(|v| v.as_str())
        } else {
            None
        }
    }

    /// Built-in `bough://unclaimed` fallback route used when CLI/IPC opens an unclaimed URL
    /// and no explicit fallback browser binary is configured (preventing OS default-browser loops).
    pub fn unclaimed(url: &str) -> Self {
        Self {
            plugin_id: SYSTEM_PLUGIN_ID.to_string(),
            uri: url.to_string(),
            title: format!("Unclaimed URL: {}", url),
            icon: "🌐".to_string(),
            display_type: "External Link".to_string(),
            payload: serde_json::json!({
                "kind": "unclaimed",
                "url": url,
            }),
        }
    }

    pub fn unclaimed_url(&self) -> Option<&str> {
        if self.plugin_id == SYSTEM_PLUGIN_ID
            && self
                .payload
                .get("kind")
                .and_then(|v| v.as_str())
                .is_some_and(|k| k == "unclaimed")
        {
            self.payload.get("url").and_then(|v| v.as_str())
        } else {
            None
        }
    }
}

impl RouteMeta for PluginRoute {
    fn canonical_uri(&self) -> Option<String> {
        if self.uri.is_empty() {
            None
        } else {
            Some(self.uri.clone())
        }
    }

    fn default_title(&self) -> String {
        self.title.clone()
    }

    fn default_icon(&self) -> &str {
        if self.icon.is_empty() {
            "🌐"
        } else {
            self.icon.as_str()
        }
    }

    fn display_type(&self) -> &str {
        if self.display_type.is_empty() {
            "Page"
        } else {
            self.display_type.as_str()
        }
    }
}

/// Display metadata returned by [`ViewPlugin::route_meta`] for a typed plugin route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRouteMeta {
    pub canonical_uri: Option<String>,
    pub default_title: String,
    pub icon: String,
    pub display_type: String,
}

/// Extra header button contributed by a [`ViewPlugin`] into the sidebar top bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginHeaderAction {
    pub action_id: String,
    pub icon: String,
    pub label: String,
    pub is_active: bool,
}

/// Custom settings section contributed by a [`ViewPlugin`] into `bough://settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSettingsSection {
    pub id: String,
    pub label: String,
}

/// Specification for opening or updating a plugin-owned [`AuxiliaryWindow`](crate) in `BrowserShell`.
#[derive(Debug, Clone, PartialEq)]
pub struct AuxiliaryWindowSpec {
    pub key: String,
    pub title: String,
    pub application_id_suffix: String,
    pub width: f32,
    pub height: f32,
    pub always_on_top: bool,
    pub focus_widget_id: Option<&'static str>,
}

/// Lifecycle command emitted by a [`ViewPlugin`] for secondary OS windows outside `TabTree`.
#[derive(Debug, Clone, PartialEq)]
pub enum AuxWindowAction {
    Open(AuxiliaryWindowSpec),
    Close(String),
    SetAlwaysOnTop { key: String, always_on_top: bool },
}

/// Navigation mode when a plugin requests opening an arbitrary URL that may belong to another plugin
/// or an external browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossUrlMode {
    OpenChild,
    OpenBackground,
    ReplaceActive,
    ForceExternal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossUrlRequest {
    pub source_tab: Option<TabId>,
    pub url: String,
    pub mode: CrossUrlMode,
}

#[derive(Debug, Clone)]
pub struct RouteInPlaceUpdate<R> {
    pub tab_id: TabId,
    pub route: R,
    pub new_title: Option<String>,
    pub record_history: bool,
}

/// Read-only context supplied to [`ViewPlugin::view`] and [`ViewPlugin::view_container`].
#[derive(Debug, Clone, Copy)]
pub struct PluginViewContext<'a> {
    pub is_private: bool,
    pub search: Option<&'a TabSearchState>,
    pub palette: AppPalette,
    pub window_size: iced::Size,
    pub sidebar_width: f32,
}

/// Context supplied to [`ViewPlugin::update`] and key/mouse dispatch hooks.
#[derive(Debug, Clone, Copy)]
pub struct PluginUpdateContext {
    pub active_tab: Option<TabId>,
    pub is_private: bool,
    pub current_window: Option<iced::window::Id>,
    pub window_size: iced::Size,
    pub modifiers: iced::keyboard::Modifiers,
}

/// Snapshot of an open plugin tab across any `BrowserShell` window, supplied via [`ViewPlugin::sync_open_tree`].
#[derive(Debug, Clone)]
pub struct OpenPluginTab<R> {
    pub tab_id: TabId,
    pub route: R,
    pub title: String,
    pub badge: TabBadge,
    pub is_private: bool,
    pub is_active: bool,
}

/// Snapshot of an open `Container` folder containing child routes of a plugin, supplied via [`ViewPlugin::sync_open_tree`].
#[derive(Debug, Clone)]
pub struct OpenPluginContainer<R> {
    pub container_id: TabId,
    pub title: String,
    pub child_routes: Vec<(TabId, R, String, bool)>,
    pub is_private: bool,
    pub is_active: bool,
}

/// Per-window browser chrome state for secondary `BrowserShell` windows.
#[derive(Debug, Clone)]
pub struct AppWindowState<R = PluginRoute> {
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

/// Non-shifting status feedback displayed in the persistent bottom footer of `SettingsWindow` / `SettingsTab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsStatus {
    Success(String),
    Error(String),
}

impl SettingsStatus {
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success(_))
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Success(m) | Self::Error(m) => m,
        }
    }
}

/// Declarative side-effect bundle returned by [`ViewPlugin`] update and lifecycle methods.
pub struct PluginOutcome<R, M> {
    pub task: Task<M>,
    pub nav_actions: Vec<(Option<TabId>, NavAction<R>)>,
    pub cross_url_actions: Vec<CrossUrlRequest>,
    pub badge_updates: Vec<(TabId, TabBadge)>,
    pub title_updates: Vec<(TabId, String)>,
    pub route_updates: Vec<RouteInPlaceUpdate<R>>,
    pub shell_commands: Vec<ShellCommand>,
    pub open_settings_section: Option<String>,
    pub settings_status: Option<SettingsStatus>,
    pub aux_window_actions: Vec<AuxWindowAction>,
    pub save_settings: bool,
    pub clipboard_write: Option<iced::clipboard::Content>,
}

impl<R, M> Default for PluginOutcome<R, M> {
    fn default() -> Self {
        Self::none()
    }
}

impl<R, M> PluginOutcome<R, M> {
    pub fn none() -> Self {
        Self {
            task: Task::none(),
            nav_actions: Vec::new(),
            cross_url_actions: Vec::new(),
            badge_updates: Vec::new(),
            title_updates: Vec::new(),
            route_updates: Vec::new(),
            shell_commands: Vec::new(),
            open_settings_section: None,
            settings_status: None,
            aux_window_actions: Vec::new(),
            save_settings: false,
            clipboard_write: None,
        }
    }

    pub fn from_task(task: Task<M>) -> Self {
        Self {
            task,
            ..Self::none()
        }
    }

    pub fn with_task(mut self, task: Task<M>) -> Self
    where
        M: MaybeSend + 'static,
    {
        self.task = Task::batch(vec![self.task, task]);
        self
    }

    pub fn with_nav(mut self, source_tab: Option<TabId>, action: NavAction<R>) -> Self {
        self.nav_actions.push((source_tab, action));
        self
    }

    pub fn with_cross_url(
        mut self,
        source_tab: Option<TabId>,
        url: impl Into<String>,
        mode: CrossUrlMode,
    ) -> Self {
        self.cross_url_actions.push(CrossUrlRequest {
            source_tab,
            url: url.into(),
            mode,
        });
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

    pub fn with_route_update(
        mut self,
        tab_id: TabId,
        route: R,
        new_title: Option<String>,
        record_history: bool,
    ) -> Self {
        self.route_updates.push(RouteInPlaceUpdate {
            tab_id,
            route,
            new_title,
            record_history,
        });
        self
    }

    pub fn with_shell_cmd(mut self, cmd: ShellCommand) -> Self {
        self.shell_commands.push(cmd);
        self
    }

    pub fn with_open_settings(mut self, section: impl Into<String>) -> Self {
        self.open_settings_section = Some(section.into());
        self
    }

    pub fn with_settings_status(mut self, status: SettingsStatus) -> Self {
        self.settings_status = Some(status);
        self
    }

    pub fn with_aux_window(mut self, action: AuxWindowAction) -> Self {
        self.aux_window_actions.push(action);
        self
    }

    pub fn with_save_settings(mut self) -> Self {
        self.save_settings = true;
        self
    }

    pub fn with_clipboard(mut self, content: iced::clipboard::Content) -> Self {
        self.clipboard_write = Some(content);
        self
    }
}

pub trait MaybeSend: Send {}
impl<T: Send> MaybeSend for T {}

/// Single public plugin trait implemented by every site or domain view module (`ChanPlugin`,
/// `NotesPlugin`, future `XPlugin`, `YouTubePlugin`, or a `RuntimeExtension` adapter).
pub trait ViewPlugin: Any + Send + 'static {
    type Route: Serialize
        + DeserializeOwned
        + Clone
        + PartialEq
        + std::fmt::Debug
        + Send
        + Sync
        + 'static;
    type Settings: Serialize
        + DeserializeOwned
        + Default
        + Clone
        + PartialEq
        + std::fmt::Debug
        + Send
        + Sync
        + 'static;
    type Message: Clone + std::fmt::Debug + Send + 'static;

    /// Stable machine identifier (e.g. `"chan"`, `"notes"`, `"youtube"`).
    fn id(&self) -> &'static str;

    /// Human-readable display name shown in `bough://settings/plugins` and dormant tab prompts.
    fn name(&self) -> &'static str;

    /// Brief summary shown in `bough://settings/plugins`.
    fn description(&self) -> &'static str {
        ""
    }

    /// Initializes the plugin with isolated directories (`<config_dir>/plugins/<id>.json` and
    /// `<data_dir>/plugins/<id>/`) and persisted settings.
    fn init(&mut self, _ctx: &PluginContext, _settings: Self::Settings) -> Task<Self::Message> {
        Task::none()
    }

    /// Notifies the plugin when the user changes or resets the active profile's `config_dir` or `data_dir` at runtime.
    fn on_profile_paths_changed(&mut self, _ctx: &PluginContext) {}

    fn settings(&self) -> Self::Settings {
        Self::Settings::default()
    }

    /// Returns a portable copy of the plugin's settings suitable for [`bough_core::SettingsBundle`] export.
    fn export_settings(&self) -> Self::Settings {
        self.settings()
    }

    fn apply_settings(&mut self, _settings: Self::Settings) {}

    /// Display metadata (canonical URI, default title, icon, display type) for a typed route.
    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta;

    /// Attempts to claim and parse a URL or shorthand string into a [`NavAction`] and optional fetch [`Task`].
    #[allow(clippy::type_complexity)]
    fn parse_url(
        &mut self,
        input: &str,
        active_route: Option<&Self::Route>,
        is_private: bool,
    ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)>;

    fn routes_match(&self, a: &Self::Route, b: &Self::Route) -> bool {
        a == b
    }

    /// Default initial tabs created when launching a standalone single-plugin build with no saved session.
    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        Vec::new()
    }

    /// Optional extra action buttons placed in the sidebar top bar.
    fn sidebar_header_actions(&self) -> Vec<PluginHeaderAction> {
        Vec::new()
    }

    fn on_header_action(
        &mut self,
        _action_id: &str,
        _ctx: PluginUpdateContext,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_session_tree_loaded(&mut self, _tabs: &[(TabId, Self::Route, TabBadge, bool)]) {}

    /// Synchronizes the full live set of open tabs and containers owned by this plugin across all windows.
    fn sync_open_tree(
        &mut self,
        _tabs: &[OpenPluginTab<Self::Route>],
        _containers: &[OpenPluginContainer<Self::Route>],
    ) {
    }

    fn on_tab_activated(
        &mut self,
        _tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_tab_opened_background(
        &mut self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.on_tab_activated(tab_id, route, is_private)
    }

    fn on_tab_stashed(&mut self, _tab_id: TabId, _is_private: bool) {}

    fn on_tab_restored(
        &mut self,
        _tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_closed_tabs_pruned(&mut self, _retained_closed_ids: &HashSet<TabId>) {}

    fn on_all_private_closed(&mut self) {}

    fn on_container_activated(
        &mut self,
        _container_id: TabId,
        _descendants: &[(TabId, Self::Route)],
        _is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_container_children_changed(
        &mut self,
        _container_id: TabId,
        _descendants: &[(TabId, Self::Route)],
        _is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message>;

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &Self::Route,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, Self::Message>;

    fn supports_custom_container(&self) -> bool {
        false
    }

    fn view_container<'a>(
        &'a self,
        _container_id: TabId,
        _descendants: &[(TabId, Self::Route)],
        _ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, Self::Message>> {
        None
    }

    fn feed_items(&self, _tab_id: TabId, _route: &Self::Route) -> Vec<FeedItem> {
        Vec::new()
    }

    fn view_overlay<'a>(
        &'a self,
        _window_id: Option<iced::window::Id>,
        _active_tab: Option<TabId>,
        _window_size: iced::Size,
        _palette: AppPalette,
    ) -> Option<Element<'a, Self::Message>> {
        None
    }

    fn view_auxiliary_window<'a>(
        &'a self,
        _aux_key: &str,
        _window_id: iced::window::Id,
        _window_size: iced::Size,
        _palette: AppPalette,
    ) -> Element<'a, Self::Message> {
        iced::widget::Space::new().boxed()
    }

    fn auxiliary_window_title(&self, _aux_key: &str) -> String {
        self.name().to_string()
    }

    fn on_auxiliary_window_resized(
        &mut self,
        _aux_key: &str,
        _width: f32,
        _height: f32,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_auxiliary_window_moved(
        &mut self,
        _aux_key: &str,
        _pos: iced::Point,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_auxiliary_window_close_requested(
        &mut self,
        _aux_key: &str,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_window_resized(
        &mut self,
        _active_tab: Option<TabId>,
        _content_width: f32,
        _content_height: f32,
    ) {
    }

    fn on_file_dropped(
        &mut self,
        _window_id: iced::window::Id,
        _active_tab: Option<TabId>,
        _path: PathBuf,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        Vec::new()
    }

    fn on_keybind_action(
        &mut self,
        _action_id: &str,
        _ctx: PluginUpdateContext,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_raw_key_press(
        &mut self,
        _input: &KeyPressInput,
        _is_input_focused: bool,
        _ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        None
    }

    /// Invoked when `ShellCommand::CloseOverlay` (default `Escape`) triggers and `BrowserShell`
    /// has no higher-priority shell popup open. Return `Some(outcome)` if the plugin dismissed
    /// an active plugin overlay, composer, inline confirmation, or media/reply state.
    fn on_close_overlay(
        &mut self,
        _is_input_focused: bool,
        _ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        None
    }

    fn on_mouse_nav(
        &mut self,
        _forward: bool,
        _ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        None
    }

    fn search_status(&self, _tab_id: TabId, _query: &str) -> SearchStatus {
        SearchStatus::default()
    }

    fn on_search_query_changed(
        &mut self,
        _tab_id: TabId,
        _query: &str,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_search_step(
        &mut self,
        _tab_id: TabId,
        _forward: bool,
        _query: &str,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_search_toggle_highlight(
        &mut self,
        _tab_id: TabId,
        _enabled: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_search_closed(&mut self, _tab_id: TabId) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        Vec::new()
    }

    fn view_settings_section<'a>(
        &'a self,
        _section_id: &str,
        _viewport_size: iced::Size,
        _palette: AppPalette,
    ) -> Element<'a, Self::Message> {
        iced::widget::Space::new().boxed()
    }

    fn subscription(
        &self,
        _open_tabs: &[(TabId, Self::Route, TabBadge, bool)],
    ) -> Subscription<Self::Message> {
        Subscription::none()
    }
}
