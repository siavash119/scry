use std::any::Any;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use bough_core::{
    ContainerViewMode, FeedItem, KeyPressInput, NavAction, PluginCliSubcommand, PluginKeybindSpec,
    PluginTabStore, RouteMeta, ShellCommand, TabBadge, TabId,
};
use iced::{Element, Subscription, Task, Widget};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::dockable_panel::DockablePanelContent;
use crate::media::MediaCache;
use crate::profile::PluginContext;
use crate::scroll_ops::MaybeSend;
use crate::search_bar::{SearchStatus, TabSearchState};
use crate::theme::AppPalette;
use crate::workspace::ShellWorkspace;

pub const SYSTEM_PLUGIN_ID: &str = "__bough__";

/// Serializable route envelope stored inside [`bough_core::TabTree<PluginRoute>`] and [`bough_core::RouteHistory`].
/// Caches the decoded typed plugin route in a thread-safe [`OnceLock`] so live topology queries
/// (`state.route(tab_id)`, `snap.container_children(id)`, `snap.open_tabs()`) return `&R` with zero
/// repeated JSON deserialization.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct PluginRoute {
    pub plugin_id: String,
    pub uri: String,
    pub title: String,
    pub icon: String,
    #[serde(default = "default_display_type")]
    pub display_type: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    #[serde(skip, default = "empty_route_cache")]
    cached: Arc<OnceLock<Arc<dyn Any + Send + Sync>>>,
}

fn default_display_type() -> String {
    "Page".to_string()
}

fn empty_route_cache() -> Arc<OnceLock<Arc<dyn Any + Send + Sync>>> {
    Arc::new(OnceLock::new())
}

impl Clone for PluginRoute {
    fn clone(&self) -> Self {
        Self {
            plugin_id: self.plugin_id.clone(),
            uri: self.uri.clone(),
            title: self.title.clone(),
            icon: self.icon.clone(),
            display_type: self.display_type.clone(),
            payload: self.payload.clone(),
            cached: Arc::clone(&self.cached),
        }
    }
}

impl std::fmt::Debug for PluginRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginRoute")
            .field("plugin_id", &self.plugin_id)
            .field("uri", &self.uri)
            .field("title", &self.title)
            .field("icon", &self.icon)
            .field("display_type", &self.display_type)
            .field("payload", &self.payload)
            .finish()
    }
}

impl PartialEq for PluginRoute {
    fn eq(&self, other: &Self) -> bool {
        self.plugin_id == other.plugin_id
            && self.uri == other.uri
            && self.title == other.title
            && self.icon == other.icon
            && self.display_type == other.display_type
            && self.payload == other.payload
    }
}

impl Eq for PluginRoute {}

impl PluginRoute {
    pub fn from_typed<R: Serialize + Clone + Send + Sync + 'static>(
        plugin_id: &str,
        meta: PluginRouteMeta,
        route: &R,
    ) -> Option<Self> {
        let payload = serde_json::to_value(route).ok()?;
        let uri = meta.canonical_uri.unwrap_or_default();
        let lock = OnceLock::new();
        let cached_any: Arc<dyn Any + Send + Sync> = Arc::new(route.clone());
        let _ = lock.set(cached_any);
        Some(Self {
            plugin_id: plugin_id.to_string(),
            uri,
            title: meta.default_title,
            icon: meta.icon,
            display_type: meta.display_type,
            payload,
            cached: Arc::new(lock),
        })
    }

    /// Decodes the typed route payload at most once and returns a borrowed `&R` directly.
    pub fn typed<R: DeserializeOwned + Send + Sync + 'static>(&self) -> Option<&R> {
        if let Some(existing) = self.cached.get() {
            return existing.downcast_ref::<R>();
        }
        let decoded: R = serde_json::from_value(self.payload.clone()).ok()?;
        let cached_any: Arc<dyn Any + Send + Sync> = Arc::new(decoded);
        let _ = self.cached.set(cached_any);
        self.cached.get().and_then(|v| v.downcast_ref::<R>())
    }

    /// Convenience helper returning an owned `R` using the cached typed payload when available.
    pub fn decode_payload<R: DeserializeOwned + Clone + Send + Sync + 'static>(&self) -> Option<R> {
        self.typed::<R>().cloned()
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
            cached: empty_route_cache(),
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
            cached: empty_route_cache(),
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

/// Declarative commands emitted by a [`ViewPlugin`] for shell-hosted [`crate::dockable_panel::DockablePanelState`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginPanelAction {
    Open {
        panel_key: String,
        pin_to_tab: Option<TabId>,
    },
    OpenForTab {
        panel_key: String,
        tab_id: TabId,
    },
    Toggle {
        panel_key: String,
    },
    ToggleForTab {
        panel_key: String,
        tab_id: TabId,
    },
    Close {
        panel_key: String,
    },
    CloseForTab {
        panel_key: String,
        tab_id: TabId,
    },
    SetPin {
        panel_key: String,
        pinned_tab_id: Option<TabId>,
    },
    SetDetached {
        panel_key: String,
        tab_id: Option<TabId>,
        detached: bool,
    },
    ToggleDetach {
        panel_key: String,
        tab_id: Option<TabId>,
    },
}

/// Navigation mode when a plugin requests opening an arbitrary URL that may belong to another plugin
/// or an external browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossUrlMode {
    OpenChild,
    OpenChildBackground,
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
    pub scale_factor: f32,
    pub image_scaling_mode: bough_core::ImageScalingMode,
    pub modifiers: iced::keyboard::Modifiers,
}

/// Context supplied to [`ViewPlugin::update`], [`ViewPlugin::on_event`], and [`ViewPlugin::on_input`].
#[derive(Debug, Clone, Copy)]
pub struct PluginUpdateContext {
    pub active_tab: Option<TabId>,
    pub is_private: bool,
    pub current_window: Option<iced::window::Id>,
    pub window_size: iced::Size,
    pub modifiers: iced::keyboard::Modifiers,
}

/// Lightweight borrowed descriptor of a live open tab belonging to a [`ViewPlugin`].
#[derive(Debug)]
pub struct LivePluginTab<'a, R> {
    pub tab_id: TabId,
    pub parent_id: Option<TabId>,
    pub route: &'a R,
    pub title: &'a str,
    pub badge: &'a TabBadge,
    pub is_private: bool,
}

impl<R> Clone for LivePluginTab<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R> Copy for LivePluginTab<'_, R> {}

/// Read-only snapshot of an open [`DockablePanel`](crate::DockablePanelState) owned by a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPanelInfo {
    /// Plugin-local panel key (e.g. `"quick_reply"`, `"quick_note"`).
    pub panel_key: String,
    /// Owning tab when this panel is tab-scoped (`None` for workspace-scoped panels).
    pub tab_id: Option<TabId>,
    /// Tab pinned to this workspace-scoped panel, if any (`None` means follow active tab).
    pub pinned_tab_id: Option<TabId>,
    /// Whether this panel is currently detached into a separate OS auxiliary window.
    pub is_detached: bool,
}

/// Read-only shell context supplied to [`ViewPlugin::sidebar_header_actions`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PluginHeaderContext<'a> {
    /// Open dockable panels owned by this plugin.
    pub open_panels: &'a [OpenPanelInfo],
    /// Active view route in the window rendering the sidebar header, if any.
    pub active_route: Option<&'a PluginRoute>,
}

impl<'a> PluginHeaderContext<'a> {
    pub fn new(open_panels: &'a [OpenPanelInfo], active_route: Option<&'a PluginRoute>) -> Self {
        Self {
            open_panels,
            active_route,
        }
    }

    /// Returns the typed active route if the active tab belongs to this plugin.
    pub fn active_typed<R: DeserializeOwned + Send + Sync + 'static>(&self) -> Option<&'a R> {
        self.active_route.and_then(|r| r.typed::<R>())
    }

    /// Returns `true` if any open panel matches `panel_key`.
    pub fn is_panel_open(&self, panel_key: &str) -> bool {
        self.open_panels.iter().any(|p| p.panel_key == panel_key)
    }

    /// Returns `true` if `panel_key` is open for `tab_id` (either tab-scoped to `tab_id` or workspace-scoped).
    pub fn is_tab_panel_open(&self, panel_key: &str, tab_id: TabId) -> bool {
        self.open_panels.iter().any(|p| {
            p.panel_key == panel_key && (p.tab_id == Some(tab_id) || p.tab_id.is_none())
        })
    }

    /// Returns the pinned `TabId` for the open workspace-scoped panel `panel_key`, if pinned.
    pub fn panel_pinned_tab(&self, panel_key: &str) -> Option<TabId> {
        self.open_panels
            .iter()
            .find(|p| p.panel_key == panel_key && p.tab_id.is_none())
            .and_then(|p| p.pinned_tab_id)
    }

    /// Returns `true` if any open panel `panel_key` is currently detached into an auxiliary window.
    pub fn is_panel_detached(&self, panel_key: &str) -> bool {
        self.open_panels
            .iter()
            .any(|p| p.panel_key == panel_key && p.is_detached)
    }
}

/// Zero-sync live topology view over [`ShellWorkspace`] scoped to a single [`ViewPlugin`].
/// Because this handle is `Copy` and yields `'a`-bound references directly from `&'a ShellWorkspace`,
/// plugins can query routes, container children, titles, badges, and privacy while mutating
/// [`PluginTabStore`] or [`MediaCache`] without borrow conflicts or shadow trees.
pub struct PluginTopology<'a, R> {
    pub workspace: &'a ShellWorkspace,
    pub plugin_id: &'a str,
    pub active_tab: Option<TabId>,
    pub open_panels: &'a [OpenPanelInfo],
    _marker: PhantomData<fn() -> &'a R>,
}

impl<R> Clone for PluginTopology<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R> Copy for PluginTopology<'_, R> {}

impl<'a, R> PluginTopology<'a, R> {
    pub fn new(
        workspace: &'a ShellWorkspace,
        plugin_id: &'a str,
        active_tab: Option<TabId>,
        open_panels: &'a [OpenPanelInfo],
    ) -> Self {
        Self {
            workspace,
            plugin_id,
            active_tab,
            open_panels,
            _marker: PhantomData,
        }
    }

    pub fn tab_title(&self, tab_id: TabId) -> Option<&'a str> {
        self.workspace.get_tab(tab_id).map(|n| n.title.as_str())
    }

    pub fn tab_badge(&self, tab_id: TabId) -> Option<&'a TabBadge> {
        self.workspace.get_tab(tab_id).map(|n| &n.badge)
    }

    pub fn tab_parent(&self, tab_id: TabId) -> Option<TabId> {
        self.workspace.get_tab(tab_id).and_then(|n| n.parent_id)
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.workspace.is_tab_private(tab_id)
    }

    pub fn is_container(&self, tab_id: TabId) -> bool {
        self.workspace
            .get_tab(tab_id)
            .is_some_and(|n| n.is_container())
    }

    pub fn container_view_mode(&self, tab_id: TabId) -> Option<ContainerViewMode> {
        self.workspace
            .get_tab(tab_id)
            .filter(|n| n.is_container())
            .map(|n| n.container_view_mode)
    }

    pub fn is_panel_open(&self, panel_key: &str) -> bool {
        self.open_panels.iter().any(|p| p.panel_key == panel_key)
    }

    pub fn is_tab_panel_open(&self, panel_key: &str, tab_id: TabId) -> bool {
        self.open_panels.iter().any(|p| {
            p.panel_key == panel_key && (p.tab_id == Some(tab_id) || p.tab_id.is_none())
        })
    }

    pub fn is_tab_panel_detached(&self, panel_key: &str, tab_id: TabId) -> bool {
        self.open_panels.iter().any(|p| {
            p.panel_key == panel_key
                && (p.tab_id == Some(tab_id) || p.tab_id.is_none())
                && p.is_detached
        })
    }

    pub fn panel_pinned_tab(&self, panel_key: &str) -> Option<TabId> {
        self.open_panels
            .iter()
            .find(|p| p.panel_key == panel_key && p.tab_id.is_none())
            .and_then(|p| p.pinned_tab_id)
    }

    pub fn is_panel_detached(&self, panel_key: &str) -> bool {
        self.open_panels
            .iter()
            .any(|p| p.panel_key == panel_key && p.is_detached)
    }
}

impl<'a, R: DeserializeOwned + Send + Sync + 'static> PluginTopology<'a, R> {
    pub fn route(&self, tab_id: TabId) -> Option<&'a R> {
        let node = self.workspace.get_tab(tab_id)?;
        let pr = node.kind.as_view()?;
        if pr.plugin_id != self.plugin_id {
            return None;
        }
        pr.typed::<R>()
    }

    pub fn active_route(&self) -> Option<(TabId, &'a R)> {
        let tid = self.active_tab?;
        Some((tid, self.route(tid)?))
    }

    pub fn container_children(&self, container_id: TabId) -> Vec<(TabId, &'a R)> {
        self.workspace
            .container_descendants(container_id)
            .into_iter()
            .filter(|(_, pr, _, _)| pr.plugin_id == self.plugin_id)
            .filter_map(|(cid, pr, _, _)| Some((cid, pr.typed::<R>()?)))
            .collect()
    }

    pub fn open_tabs(&self) -> Vec<LivePluginTab<'a, R>> {
        let mut out = Vec::new();
        for (_, win) in self.workspace.iter_windows() {
            let tree = win.tab_tree();
            let is_priv_win = tree.is_private_window;
            let mut stack: Vec<TabId> = tree.root_tabs.iter().rev().copied().collect();
            while let Some(tid) = stack.pop() {
                if let Some(node) = tree.nodes.get(&tid) {
                    if let Some(pr) = node.kind.as_view()
                        && pr.plugin_id == self.plugin_id
                        && let Some(typed) = pr.typed::<R>()
                    {
                        out.push(LivePluginTab {
                            tab_id: tid,
                            parent_id: node.parent_id,
                            route: typed,
                            title: node.title.as_str(),
                            badge: &node.badge,
                            is_private: is_priv_win || node.is_private,
                        });
                    }
                    for &child_id in node.children.iter().rev() {
                        stack.push(child_id);
                    }
                }
            }
        }
        out
    }
}

/// Read-only snapshot of shell-managed per-tab state, live [`ShellWorkspace`] topology, open panels, and media cache.
pub struct PluginSnapshot<'a, R, S> {
    pub tabs: &'a PluginTabStore<S>,
    pub topology: PluginTopology<'a, R>,
    pub media: &'a MediaCache,
}

impl<R, S> Clone for PluginSnapshot<'_, R, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R, S> Copy for PluginSnapshot<'_, R, S> {}

impl<'a, R, S> std::ops::Deref for PluginSnapshot<'a, R, S> {
    type Target = PluginTopology<'a, R>;

    fn deref(&self) -> &Self::Target {
        &self.topology
    }
}

impl<'a, R, S> PluginSnapshot<'a, R, S> {
    pub fn topology(&self) -> PluginTopology<'a, R> {
        self.topology
    }

    pub fn tab(&self, id: TabId) -> Option<&'a S> {
        self.tabs.get(id)
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.topology.is_tab_private(tab_id) || self.tabs.is_tab_private(tab_id)
    }
}

/// Mutable handle to shell-managed per-tab state, live [`ShellWorkspace`] topology, open panels, and media cache.
pub struct PluginStateRef<'a, R, S> {
    pub tabs: &'a mut PluginTabStore<S>,
    pub topology: PluginTopology<'a, R>,
    pub media: &'a mut MediaCache,
}

impl<'a, R, S> std::ops::Deref for PluginStateRef<'a, R, S> {
    type Target = PluginTopology<'a, R>;

    fn deref(&self) -> &Self::Target {
        &self.topology
    }
}

impl<'a, R, S> PluginStateRef<'a, R, S> {
    pub fn topology(&self) -> PluginTopology<'a, R> {
        self.topology
    }

    pub fn tab(&self, id: TabId) -> Option<&S> {
        self.tabs.get(id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut S> {
        self.tabs.get_mut(id)
    }

    pub fn tab_or_default(&mut self, id: TabId, is_private: bool) -> &mut S
    where
        S: Default,
    {
        self.tabs.entry_or_default(id, is_private)
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.topology.is_tab_private(tab_id) || self.tabs.is_tab_private(tab_id)
    }

    pub fn as_snapshot(&self) -> PluginSnapshot<'_, R, S> {
        PluginSnapshot {
            tabs: self.tabs,
            topology: self.topology,
            media: self.media,
        }
    }
}

/// Lifecycle, search, panel, and shell events delivered to [`ViewPlugin::on_event`].
#[derive(Debug, Clone)]
pub enum PluginEvent<R> {
    ProfilePathsChanged(Box<PluginContext>),
    SessionTreeLoaded(Vec<(TabId, R, TabBadge, bool)>),
    TabActivated {
        tab_id: TabId,
        route: R,
        is_private: bool,
    },
    TabOpenedBackground {
        tab_id: TabId,
        route: R,
        is_private: bool,
    },
    TabRestored {
        tab_id: TabId,
        route: R,
        is_private: bool,
    },
    AllPrivateClosed,
    ContainerActivated {
        container_id: TabId,
        descendants: Vec<(TabId, R)>,
        is_private: bool,
    },
    ContainerChildrenChanged {
        container_id: TabId,
        descendants: Vec<(TabId, R)>,
        is_private: bool,
    },
    HeaderAction(String),
    KeybindAction(String),
    WindowResized {
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
    },
    FileDropped {
        window_id: iced::window::Id,
        active_tab: Option<TabId>,
        path: PathBuf,
    },
    SearchQueryChanged {
        tab_id: TabId,
        query: String,
    },
    SearchStep {
        tab_id: TabId,
        forward: bool,
        query: String,
    },
    SearchToggleHighlight {
        tab_id: TabId,
        enabled: bool,
    },
    SearchClosed {
        tab_id: TabId,
    },
    PanelClosed {
        panel_key: String,
        target_tab: Option<TabId>,
    },
    PanelPinChanged {
        panel_key: String,
        pinned_tab_id: Option<TabId>,
    },
}

/// Raw input events delivered to [`ViewPlugin::on_input`] when a plugin needs custom modal handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginInputEvent {
    RawKeyPress {
        input: KeyPressInput,
        is_input_focused: bool,
    },
    CloseOverlay {
        is_input_focused: bool,
    },
    MouseNav {
        forward: bool,
    },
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
    pub panel_actions: Vec<PluginPanelAction>,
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
            panel_actions: Vec::new(),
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

    pub fn push_task(&mut self, task: Task<M>)
    where
        M: MaybeSend + 'static,
    {
        let prev = std::mem::replace(&mut self.task, Task::none());
        self.task = Task::batch(vec![prev, task]);
    }

    pub fn merge(&mut self, other: Self)
    where
        M: MaybeSend + 'static,
    {
        let prev = std::mem::replace(&mut self.task, Task::none());
        self.task = Task::batch(vec![prev, other.task]);
        self.nav_actions.extend(other.nav_actions);
        self.cross_url_actions.extend(other.cross_url_actions);
        self.badge_updates.extend(other.badge_updates);
        self.title_updates.extend(other.title_updates);
        self.route_updates.extend(other.route_updates);
        self.shell_commands.extend(other.shell_commands);
        if other.open_settings_section.is_some() {
            self.open_settings_section = other.open_settings_section;
        }
        if other.settings_status.is_some() {
            self.settings_status = other.settings_status;
        }
        self.panel_actions.extend(other.panel_actions);
        self.save_settings |= other.save_settings;
        if other.clipboard_write.is_some() {
            self.clipboard_write = other.clipboard_write;
        }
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

    pub fn with_panel_action(mut self, action: PluginPanelAction) -> Self {
        self.panel_actions.push(action);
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
    type TabState: Default + Send + 'static;

    /// Stable machine identifier (e.g. `"chan"`, `"notes"`, `"youtube"`).
    fn id(&self) -> &'static str;

    /// Human-readable display name shown in `bough://settings/plugins` and dormant tab prompts.
    fn name(&self) -> &'static str;

    /// Brief summary shown in `bough://settings/plugins`.
    fn description(&self) -> &'static str {
        ""
    }

    /// Initializes the plugin with isolated directories (`<config_dir>/plugins/<id>.json` and
    /// `<data_dir>/plugins/<id>/`), persisted settings, and per-tab state store.
    fn init(
        &mut self,
        _ctx: &PluginContext,
        _settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> Task<Self::Message> {
        Task::none()
    }

    fn settings(&self) -> Self::Settings {
        Self::Settings::default()
    }

    /// Returns a portable copy of the plugin's settings suitable for [`bough_core::SettingsBundle`] export.
    fn export_settings(&self) -> Self::Settings {
        self.settings()
    }

    fn apply_settings(
        &mut self,
        _settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
    }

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
    fn sidebar_header_actions(&self, _ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        Vec::new()
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        Vec::new()
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message>;

    fn on_event(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        PluginOutcome::none()
    }

    fn on_input(
        &mut self,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, Self::Route, Self::TabState>,
        _input: PluginInputEvent,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        None
    }

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, Self::Message>;

    fn supports_custom_container(&self) -> bool {
        false
    }

    fn view_container<'a>(
        &'a self,
        _container_id: TabId,
        _descendants: &[(TabId, Self::Route)],
        _snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        _ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, Self::Message>> {
        None
    }

    fn feed_items(
        &self,
        _tab_id: TabId,
        _route: &Self::Route,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        Vec::new()
    }

    /// Lightweight query returning `true` when `panel_key` is currently active/visible for `target_tab`
    /// without constructing any `iced::Element` widget tree (used by `Escape` / `CloseOverlay` and input routing).
    fn is_panel_active(
        &self,
        _panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn view_panel<'a>(
        &'a self,
        _panel_key: &str,
        _target_tab: Option<TabId>,
        _snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        _window_size: iced::Size,
        _is_detached: bool,
        _palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, Self::Message>> {
        None
    }

    fn search_status(
        &self,
        _tab_id: TabId,
        _query: &str,
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        SearchStatus::default()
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
        _snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Subscription<Self::Message> {
        Subscription::none()
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        &[]
    }

    fn execute_cli(
        &self,
        _ctx: &PluginContext,
        _subcommand: &str,
        _args: &[String],
    ) -> Result<(), i32> {
        Err(1)
    }
}
