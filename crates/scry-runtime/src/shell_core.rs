//! Toolkit-independent `ShellCore` shell state machine, `HostCapabilities`, `ShellFrame`
//! projection, `HostEffects` side-effect bundle, and `settle()` headless async executor.
//!
//! Unifies `ShellWorkspace` commit reconciliation, `SettingsController` outcome orchestration,
//! `PluginOutcome` application, window-scoped `ShellCommand` execution, URL claiming, logical
//! `DockablePanel` lifecycle, `ContainerViewMode` resolution, `UnifiedFeed` stream navigation,
//! and capability-aware degradation for single-window or non-detached hosts.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use scry_core::{
    AuthRecoveryAction, ContainerViewMode, CustomColors, DomainKey, DomainKeyCode, DomainNamedKey,
    ExternalOpenRequest, FeedItem, HistoryDirection, HistoryPruneOp, KeyModifiers, KeyPressInput,
    KeySequenceScope, KeySequenceState, MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH,
    MediaKey, NavAction, PluginTabStore, RouteMeta, STREAM_ACTION_ACTIVATE,
    STREAM_ACTION_COPY_TEXT, STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD,
    STREAM_ACTION_OPEN_EXTERNAL_MEDIA, STREAM_ACTION_OPEN_IN_BROWSER, STREAM_ACTION_REFRESH,
    STREAM_ACTION_SCREENSHOT_SAVE_AS, STREAM_ACTION_SCREENSHOT_SELECTED,
    STREAM_ACTION_SCREENSHOT_STREAM, STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND,
    STREAM_ACTION_TOGGLE_INLINE_EXPAND, STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND,
    STREAM_ACTION_ZOOM_MEDIA, ScreenshotCaptureScope, ScreenshotFilenameContext,
    ScreenshotStorageMode, SequenceMatchOutcome, ShellCommand, ShellTabKind, Size2D, StreamCommand,
    SubtreeDropPos, TabId, TabModifyOp, TabStep, TabTree, TestSandbox, TreeArrange, UI_SCALE_STEP,
    VirtualStream, WindowGeometry, WorkspaceEffects, sort_feed_items_chronologically,
};

use crate::chrome_models::{
    BlankTabViewModel, ContainerSurfaceViewModel, DormantPluginViewModel, FolderOverviewChildModel,
    SidebarContextMenuModel, SidebarViewModel, UnclaimedUrlViewModel, project_blank_tab_model,
    project_closed_history, project_container_mode_bar, project_dormant_plugin_model,
    project_folder_overview_rows, project_sidebar_header_buttons, project_sidebar_rows,
    project_tab_context_menu, project_unclaimed_url_model,
};
use crate::media::MediaStore;
use crate::plugin::{
    ClipboardPayload, ClipboardReadData, ClipboardReadKind, ClipboardReadRequest, CrossUrlMode,
    CrossUrlRequest, FocusTarget, OpenPanelInfo, PluginEvent, PluginInputEvent, PluginInputRole,
    PluginOutcome, PluginPanelAction, PluginScreenshotRequest, PluginTask, PluginUpdateContext,
    PreparedStreamScreenshot, ScreenshotWorkerPool, ScrollAlignMode, ScrollIntent, ScrollOp,
    ScrollSlot, StreamScreenshotIntent, TabSearchState, UNIFIED_FEED_SCREENSHOT_PLUGIN_ID,
    UnifiedFeedScreenshotJob, screenshot_worker_concurrency,
};
use crate::profile::ShellProfile;
use crate::verified_io::write_atomic_0600;
use crate::route::{PluginHeaderAction, PluginRoute, SYSTEM_PLUGIN_ID, SettingsStatus};
use crate::router::{RouterHeaderAction, RouterMessage, RuntimeRouter};
use crate::settings_controller::{
    ExternalLaunchRecord, PendingSettingsReset, SettingsAsyncFuture, SettingsController,
    SettingsEvent, SettingsOutcome, SettingsPickerKind, SettingsPluginHost,
};
use crate::settings_spec::FileDialogRequest;
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

/// Declares the OS/host capabilities available to a [`ShellCore`] frontend adapter.
///
/// Desktop multi-window toolkits (`scry-iced`, `scry-egui`) use [`HostCapabilities::desktop`].
/// Single-window or web/TUI/mobile frontends disable `multi_window` and/or
/// `detached_auxiliary_windows`, causing `ShellCore` to degrade `SettingsWindow` open requests
/// to opening/focusing an inline `scry://settings` `SettingsTab`, degrade `NewWindow` /
/// `NewPrivateWindow` / `MoveTabToNewWindow` cleanly without spawning secondary OS windows, and
/// keep `DockablePanel`s docked inline rather than detached `AuxiliaryWindow`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostCapabilities {
    pub multi_window: bool,
    pub detached_auxiliary_windows: bool,
    pub native_file_dialogs: bool,
    pub image_clipboard: bool,
    pub offscreen_capture: bool,
}

impl Default for HostCapabilities {
    fn default() -> Self {
        Self::desktop()
    }
}

impl HostCapabilities {
    /// Full desktop multi-window capabilities (`scry-iced`, `scry-egui`).
    pub const fn desktop() -> Self {
        Self {
            multi_window: true,
            detached_auxiliary_windows: true,
            native_file_dialogs: true,
            image_clipboard: true,
            offscreen_capture: true,
        }
    }

    /// Single-window host capabilities (no secondary OS windows or detached auxiliary windows).
    pub const fn single_window() -> Self {
        Self {
            multi_window: false,
            detached_auxiliary_windows: false,
            native_file_dialogs: false,
            image_clipboard: false,
            offscreen_capture: false,
        }
    }

    /// Headless test capability set (multi-window workspace enabled, native OS modals disabled).
    pub const fn headless() -> Self {
        Self {
            multi_window: true,
            detached_auxiliary_windows: true,
            native_file_dialogs: false,
            image_clipboard: true,
            offscreen_capture: false,
        }
    }
}

/// Resolves the effective target browser window for window-scoped commands and actions,
/// preferring `current_window` when still open in `workspace` and falling back to
/// `workspace.focused_id()`.
pub fn resolve_target_window(
    workspace: &ShellWorkspace,
    current_window: Option<RuntimeWindowId>,
) -> Option<RuntimeWindowId> {
    current_window
        .filter(|w| workspace.contains_window(*w))
        .or_else(|| workspace.focused_id())
}

/// Resolves the effective [`ContainerViewMode`] for a `Container` folder tab from its configured
/// mode, homogeneous custom-merge support, and whether any descendant projects `FeedItem`s.
pub fn resolve_container_view_mode(
    configured: ContainerViewMode,
    can_custom_merge: bool,
    has_any_feed_items: bool,
) -> ContainerViewMode {
    match configured {
        ContainerViewMode::Auto => {
            if can_custom_merge {
                ContainerViewMode::PluginMerged
            } else if has_any_feed_items {
                ContainerViewMode::UnifiedFeed
            } else {
                ContainerViewMode::FolderOverview
            }
        }
        ContainerViewMode::PluginMerged => {
            if can_custom_merge {
                ContainerViewMode::PluginMerged
            } else if has_any_feed_items {
                ContainerViewMode::UnifiedFeed
            } else {
                ContainerViewMode::FolderOverview
            }
        }
        ContainerViewMode::UnifiedFeed => ContainerViewMode::UnifiedFeed,
        ContainerViewMode::FolderOverview => ContainerViewMode::FolderOverview,
    }
}

/// Applies shared toolkit-free [`PluginOutcome`] persistence and status mutations
/// (`save_settings` and `settings_status`) onto [`SettingsController`].
pub fn apply_plugin_outcome_core_mutations<H: SettingsPluginHost>(
    source_plugin_id: Option<&str>,
    settings: &mut SettingsController,
    router: &H,
    save_settings: bool,
    settings_status: Option<SettingsStatus>,
) {
    if save_settings && let Some(pid) = source_plugin_id {
        settings.save_plugin_settings(pid, router);
    }
    if let Some(st) = settings_status {
        settings.set_status(Some(st));
    }
}

/// Applies an inline `SettingsTab` section navigation (`scry://settings/<section>`) onto the
/// focused browser window ONLY when its active tab is already a `scry://settings` route,
/// updating `sidebar_url_input` via `on_active_uri` and recording `RouteHistory`
/// (`record_history: true`) so `Alt+[` / `Alt+]` step backward and forward through visited
/// settings sections.
pub fn apply_settings_tab_section_update(
    workspace: &mut ShellWorkspace,
    section: &str,
    on_active_uri: impl FnOnce(RuntimeWindowId, String),
) -> Option<WorkspaceEffects<RuntimeWindowId, PluginRoute>> {
    let wid = workspace.focused_id()?;
    let active_id = workspace.window(wid).and_then(|w| {
        let act = w.active_tab()?;
        matches!(&act.kind, ShellTabKind::View(r) if r.is_settings()).then_some(act.id)
    })?;
    let new_route = PluginRoute::settings(Some(section));
    if let Some(uri) = new_route.canonical_uri() {
        on_active_uri(wid, uri);
    }
    Some(workspace.modify_tab(
        wid,
        TabModifyOp::UpdateRouteInPlace {
            tab_id: active_id,
            title: Some("Settings".to_string()),
            kind: ShellTabKind::View(new_route),
            record_history: true,
        },
    ))
}

/// Stable compound identifier (`plugin_id` + `panel_key` + optional `tab_id`) for a logical
/// `DockablePanel` managed by [`ShellCore`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LogicalPanelId {
    pub plugin_id: String,
    pub panel_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<TabId>,
}

impl LogicalPanelId {
    pub fn workspace(plugin_id: impl Into<String>, panel_key: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: None,
        }
    }

    pub fn tab(
        plugin_id: impl Into<String>,
        panel_key: impl Into<String>,
        tab_id: TabId,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: Some(tab_id),
        }
    }

    pub fn is_tab_scoped(&self) -> bool {
        self.tab_id.is_some()
    }

    pub fn prefs_key(&self) -> String {
        format!("{}:{}", self.plugin_id, self.panel_key)
    }
}

/// User chrome action emitted by docked or detached `DockablePanel` controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LogicalPanelUiAction {
    TogglePin,
    ToggleCollapse,
    ToggleAlwaysOnTop,
    ToggleDetach,
    Close,
    Resize { width: f32, height: f32 },
    SetDockedPosition { x: f32, y: f32 },
    SetDetachedPosition { x: f32, y: f32 },
}

/// Toolkit-free docking, pinning, collapse, position, and size state for a [`LogicalPanelId`].
#[derive(Debug, Clone, PartialEq)]
pub struct LogicalPanelState {
    pub is_open: bool,
    pub is_detached: bool,
    pub always_on_top: bool,
    pub is_collapsed: bool,
    pub opened_in_private: bool,
    pub pinned_tab_id: Option<TabId>,
    pub docked_pos: Option<(f32, f32)>,
    pub detached_pos: Option<(f32, f32)>,
    pub width: f32,
    pub height: f32,
    pub min_width: f32,
    pub min_height: f32,
}

impl Default for LogicalPanelState {
    fn default() -> Self {
        Self {
            is_open: false,
            is_detached: false,
            always_on_top: false,
            is_collapsed: false,
            opened_in_private: false,
            pinned_tab_id: None,
            docked_pos: None,
            detached_pos: None,
            width: 420.0,
            height: 380.0,
            min_width: 300.0,
            min_height: 180.0,
        }
    }
}

impl LogicalPanelState {
    pub fn effective_width(&self) -> f32 {
        self.width.max(self.min_width).max(160.0)
    }

    pub fn effective_height(&self) -> f32 {
        self.height.max(self.min_height).max(80.0)
    }

    pub fn toggle_pin(&mut self, active_tab: Option<TabId>) {
        if self.pinned_tab_id.is_some() {
            self.pinned_tab_id = None;
        } else {
            self.pinned_tab_id = active_tab;
        }
    }

    pub fn clear_if_pinned_to_missing(&mut self, live_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && !live_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }

    pub fn clear_if_pinned_to_private(&mut self, private_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && private_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }
}

/// Per-window transient sidebar URL bar, search bar, history popover, and tab-rename chrome state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeWindowChrome {
    pub sidebar_url_input: String,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub pending_focus_url: bool,
    pub pending_focus_search: bool,
    pub pending_focus_rename: bool,
}

impl RuntimeWindowChrome {
    pub fn for_tree(tree: &TabTree<PluginRoute>) -> Self {
        let mut ch = Self::default();
        ch.sync_url_from_tree(tree);
        ch
    }

    pub fn sync_url_from_tree(&mut self, tree: &TabTree<PluginRoute>) {
        self.sidebar_url_input = tree
            .active_tab_id
            .and_then(|tid| tree.nodes.get(&tid))
            .and_then(|n| n.kind.canonical_uri())
            .unwrap_or_default();
    }

    pub fn clear_tab_ephemeral(&mut self, tab_id: TabId) {
        if self.context_menu_tab == Some(tab_id) {
            self.context_menu_tab = None;
        }
        if self.renaming_tab == Some(tab_id) {
            self.renaming_tab = None;
            self.renaming_title.clear();
        }
    }
}

/// Logical widget focus request emitted in [`HostEffects`] so UI frontends can focus the matching
/// toolkit widget ID without embedding widget IDs inside `scry-runtime`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellFocusRequest {
    SidebarUrlInput(RuntimeWindowId),
    BottomSearchInput(RuntimeWindowId),
    SettingsSearchInput {
        is_window: bool,
    },
    TabRenameInput(RuntimeWindowId),
    FilterPostsInput(TabId),
    PluginInput {
        plugin_id: String,
        role: PluginInputRole,
        select_all: bool,
    },
    Cycle {
        reverse: bool,
    },
    Unfocus,
}

/// View-layer lifecycle notification emitted in [`HostEffects::view_events`] so GUI frontends
/// keep disjoint `PluginView` state synchronized with [`ShellCore`] without borrowing conflicts.
#[derive(Debug, Clone)]
pub enum ViewLifecycleStep {
    TabStashed {
        plugin_id: Option<String>,
        tab_id: TabId,
        is_private: bool,
    },
    NotifyPrivateTabClosed {
        except_plugin_id: String,
        tab_id: TabId,
    },
    TabClosed {
        except_plugin_id: Option<String>,
        tab_id: TabId,
    },
    PruneClosed,
    PurgeAllPrivate,
    ShellSettingsChanged,
    PluginSettingsSynced,
    PluginUpdated {
        plugin_id: String,
        ctx: PluginUpdateContext,
        scroll_intents: Vec<ScrollIntent>,
    },
    PluginEvent {
        plugin_id: String,
        ctx: PluginUpdateContext,
        event: PluginEvent<PluginRoute>,
        tab_reset: Option<TabId>,
        scroll_intents: Vec<ScrollIntent>,
    },
}

/// Declarative host side-effect bundle returned by [`ShellCore::boot`], [`ShellCore::dispatch`],
/// and [`ShellCore::settle`].
#[derive(Default)]
pub struct HostEffects {
    pub plugin_tasks: PluginTask<RouterMessage>,
    pub settings_async_tasks: Vec<SettingsAsyncFuture>,
    pub clipboard_writes: Vec<ClipboardPayload>,
    pub clipboard_reads: Vec<ClipboardReadRequest<RouterMessage>>,
    pub settings_clipboard_reads: Vec<ClipboardReadRequest<SettingsEvent>>,
    pub file_dialogs: Vec<FileDialogRequest<RouterMessage>>,
    pub settings_pickers: Vec<SettingsPickerKind>,
    pub screenshot_requests: Vec<(String, PluginScreenshotRequest<RouterMessage>)>,
    pub view_events: Vec<ViewLifecycleStep>,
    pub opened_windows: Vec<(RuntimeWindowId, WindowGeometry)>,
    pub closed_windows: Vec<RuntimeWindowId>,
    pub focused_window: Option<RuntimeWindowId>,
    pub matched_existing_tab: Option<TabId>,
    pub open_settings_window: Option<String>,
    pub close_settings_window: bool,
    pub opened_auxiliary_panels: Vec<LogicalPanelId>,
    pub closed_auxiliary_panels: Vec<LogicalPanelId>,
    pub focus_requests: Vec<ShellFocusRequest>,
    pub scroll_intents: Vec<(String, Vec<ScrollIntent>)>,
    pub unified_feed_scroll_ops: Vec<(TabId, ScrollOp)>,
    pub purged_private_media_keys: HashSet<MediaKey>,
    pub clear_private_clipboard: bool,
    pub launched_external_urls: Vec<String>,
    pub session_saved: bool,
    pub key_consumed: bool,
}

impl HostEffects {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn merge(&mut self, other: Self) {
        self.plugin_tasks.extend(other.plugin_tasks);
        self.settings_async_tasks.extend(other.settings_async_tasks);
        self.clipboard_writes.extend(other.clipboard_writes);
        self.clipboard_reads.extend(other.clipboard_reads);
        self.settings_clipboard_reads
            .extend(other.settings_clipboard_reads);
        self.file_dialogs.extend(other.file_dialogs);
        self.settings_pickers.extend(other.settings_pickers);
        self.screenshot_requests.extend(other.screenshot_requests);
        self.view_events.extend(other.view_events);
        self.opened_windows.extend(other.opened_windows);
        self.closed_windows.extend(other.closed_windows);
        if other.focused_window.is_some() {
            self.focused_window = other.focused_window;
        }
        if other.matched_existing_tab.is_some() {
            self.matched_existing_tab = other.matched_existing_tab;
        }
        if other.open_settings_window.is_some() {
            self.open_settings_window = other.open_settings_window;
        }
        if other.close_settings_window {
            self.close_settings_window = true;
        }
        self.opened_auxiliary_panels
            .extend(other.opened_auxiliary_panels);
        self.closed_auxiliary_panels
            .extend(other.closed_auxiliary_panels);
        self.focus_requests.extend(other.focus_requests);
        self.scroll_intents.extend(other.scroll_intents);
        self.unified_feed_scroll_ops
            .extend(other.unified_feed_scroll_ops);
        self.purged_private_media_keys
            .extend(other.purged_private_media_keys);
        if other.clear_private_clipboard {
            self.clear_private_clipboard = true;
        }
        self.launched_external_urls
            .extend(other.launched_external_urls);
        if other.session_saved {
            self.session_saved = true;
        }
        if other.key_consumed {
            self.key_consumed = true;
        }
    }
}

/// Active content surface projected for a browser window in [`ShellFrame`].
#[derive(Debug)]
pub enum ActiveSurface<'a> {
    Blank,
    SettingsTab {
        tab_id: TabId,
        section: &'a str,
    },
    UnclaimedUrl {
        tab_id: TabId,
        url: &'a str,
    },
    DormantPlugin {
        tab_id: TabId,
        route: &'a PluginRoute,
        plugin_name: Option<&'static str>,
    },
    PluginTab {
        tab_id: TabId,
        route: &'a PluginRoute,
        is_private: bool,
    },
    Container {
        container_id: TabId,
        title: &'a str,
        is_private: bool,
        configured_mode: ContainerViewMode,
        resolved_mode: ContainerViewMode,
        custom_plugin_id: Option<&'static str>,
        descendants: Vec<(TabId, &'a PluginRoute)>,
        feed_items: Vec<FeedItem>,
        unprojected_tabs: usize,
    },
}

/// Projected panel descriptor in [`WindowFrame::docked_panels`] or [`ShellFrame::detached_panels`].
#[derive(Debug)]
pub struct PanelFrame<'a> {
    pub id: &'a LogicalPanelId,
    pub state: &'a LogicalPanelState,
    pub target_tab: Option<TabId>,
}

/// Projected read-only view model for a single browser window inside [`ShellFrame`].
#[derive(Debug)]
pub struct WindowFrame<'a> {
    pub id: RuntimeWindowId,
    pub title: String,
    pub is_focused: bool,
    pub is_private_window: bool,
    pub geometry: WindowGeometry,
    pub sidebar_width: f32,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub chrome: &'a RuntimeWindowChrome,
    pub content_colors: CustomColors,
    pub sidebar_colors: CustomColors,
    pub active_surface: ActiveSurface<'a>,
    pub docked_panels: Vec<PanelFrame<'a>>,
    pub search: Option<&'a TabSearchState>,
    pub header_actions: Vec<(String, PluginHeaderAction)>,
}

/// Projected read-only view model for the singleton `SettingsWindow` inside [`ShellFrame`].
#[derive(Debug)]
pub struct SettingsWindowFrame<'a> {
    pub section: &'a str,
    pub width: f32,
    pub height: f32,
    pub colors: CustomColors,
    pub status: Option<&'a SettingsStatus>,
    pub pending_reset: Option<&'a PendingSettingsReset>,
}

/// Borrowed per-frame shell projection computed by [`ShellCore::frame`].
#[derive(Debug)]
pub struct ShellFrame<'a> {
    pub focused_window_id: Option<RuntimeWindowId>,
    pub windows: Vec<WindowFrame<'a>>,
    pub settings_window: Option<SettingsWindowFrame<'a>>,
    pub detached_panels: Vec<PanelFrame<'a>>,
    pub global_colors: CustomColors,
    pub ui_scale: f32,
}

/// Startup configuration passed to [`ShellCore::boot`].
pub struct ShellBoot<R = RuntimeRouter> {
    pub profile: ShellProfile,
    pub router: R,
    pub capabilities: HostCapabilities,
    pub initial_tree: Option<TabTree<PluginRoute>>,
    pub private_window: bool,
    pub custom_container_plugins: Option<HashSet<String>>,
}

impl<R> ShellBoot<R> {
    pub fn new(profile: ShellProfile, router: R) -> Self {
        Self {
            profile,
            router,
            capabilities: HostCapabilities::desktop(),
            initial_tree: None,
            private_window: false,
            custom_container_plugins: None,
        }
    }

    pub fn with_capabilities(mut self, capabilities: HostCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_initial_tree(mut self, tree: TabTree<PluginRoute>) -> Self {
        self.initial_tree = Some(tree);
        self
    }

    pub fn private(mut self, private_window: bool) -> Self {
        self.private_window = private_window;
        self
    }

    pub fn with_custom_container_plugins(mut self, plugins: HashSet<String>) -> Self {
        self.custom_container_plugins = Some(plugins);
        self
    }
}

/// Toolkit-free user, window, settings, and plugin actions accepted by [`ShellCore::dispatch`].
pub enum ShellAction {
    Command {
        window_id: Option<RuntimeWindowId>,
        command: ShellCommand,
    },
    CloseOverlay {
        window_id: Option<RuntimeWindowId>,
        is_input_focused: bool,
    },
    KeyPressed {
        window_id: Option<RuntimeWindowId>,
        input: KeyPressInput,
        is_input_focused: bool,
    },
    SettingsWindowKeyPressed {
        input: KeyPressInput,
        is_input_focused: bool,
    },
    DetachedPanelKeyPressed {
        panel_id: LogicalPanelId,
        input: KeyPressInput,
        is_input_focused: bool,
    },
    ModifiersChanged(KeyModifiers),
    MouseNav {
        window_id: Option<RuntimeWindowId>,
        forward: bool,
    },
    SubmitUrl {
        window_id: Option<RuntimeWindowId>,
        url: Option<String>,
    },
    SetUrlInput {
        window_id: RuntimeWindowId,
        text: String,
    },
    ExternalOpen(ExternalOpenRequest),
    CrossUrl(CrossUrlRequest),
    OpenSettings {
        section: Option<String>,
    },
    OpenSettingsTab {
        window_id: Option<RuntimeWindowId>,
        section: Option<String>,
    },
    CloseSettingsWindow,
    SettingsWindowResized {
        width: f32,
        height: f32,
    },
    Settings(SettingsEvent),
    PluginMessage(RouterMessage),
    PluginEvent {
        plugin_id: String,
        window_id: Option<RuntimeWindowId>,
        event: PluginEvent<PluginRoute>,
    },
    HeaderAction {
        window_id: Option<RuntimeWindowId>,
        action: RouterHeaderAction,
    },
    SelectTab {
        window_id: Option<RuntimeWindowId>,
        tab_id: TabId,
    },
    ModifyTab {
        window_id: RuntimeWindowId,
        op: TabModifyOp<PluginRoute>,
    },
    CloseTab(TabId),
    CloseChildTabs(TabId),
    CloseSubtreeDeadTabs(TabId),
    CloseWindowDeadTabs(RuntimeWindowId),
    MoveSubtree {
        tab_id: TabId,
        target_window: RuntimeWindowId,
        pos: SubtreeDropPos,
    },
    MoveTabToNewWindow(TabId),
    ReopenClosedEntry {
        window_id: Option<RuntimeWindowId>,
        index: usize,
    },
    PruneClosedHistory {
        window_id: Option<RuntimeWindowId>,
        op: HistoryPruneOp,
    },
    ToggleHistoryPopover(RuntimeWindowId),
    CloseHistoryPopover(RuntimeWindowId),
    StartTabRename {
        window_id: RuntimeWindowId,
        tab_id: TabId,
    },
    SetTabRenameTitle {
        window_id: RuntimeWindowId,
        title: String,
    },
    CommitTabRename {
        window_id: RuntimeWindowId,
    },
    CancelTabRename {
        window_id: RuntimeWindowId,
    },
    SetFolderOverviewScroll {
        container_id: TabId,
        is_private: bool,
        offset_y: f32,
    },
    FocusWindow(RuntimeWindowId),
    CloseWindow(RuntimeWindowId),
    ResizeWindow {
        window_id: RuntimeWindowId,
        width: f32,
        height: f32,
        content_width: f32,
        content_height: f32,
    },
    SetSidebarWidth {
        window_id: RuntimeWindowId,
        width: f32,
    },
    SetSidebarVisible {
        window_id: RuntimeWindowId,
        visible: bool,
    },
    FileDropped {
        window_id: RuntimeWindowId,
        path: PathBuf,
    },
    SearchQueryChanged {
        window_id: RuntimeWindowId,
        query: String,
    },
    SearchStep {
        window_id: Option<RuntimeWindowId>,
        forward: bool,
    },
    SearchToggleHighlight {
        window_id: RuntimeWindowId,
    },
    SearchClose {
        window_id: RuntimeWindowId,
    },
    PanelAction {
        plugin_id: String,
        action: PluginPanelAction,
    },
    PanelUi {
        panel_id: LogicalPanelId,
        action: LogicalPanelUiAction,
    },
    UnifiedFeedStreamAction {
        container_id: TabId,
        action_id: String,
    },
    SetContainerViewMode {
        container_id: TabId,
        mode: ContainerViewMode,
    },
    CaptureTabScreenshot {
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
    },
    SaveTabScreenshotAs {
        tab_id: TabId,
    },
    SaveScreenshotAsPicked {
        tab_id: TabId,
        path: Option<PathBuf>,
    },
    DismissTabScreenshotStatus(TabId),
    ToggleUnifiedFeedCardSelection {
        container_id: TabId,
        item_key: u64,
    },
    ClearUnifiedFeedSelection {
        container_id: TabId,
    },
    ToggleUnifiedFeedSelectedOnly {
        container_id: TabId,
    },
    SetUnifiedFeedFilterQuery {
        container_id: TabId,
        query: String,
    },
    ToggleUnifiedFeedFilterStub {
        container_id: TabId,
        item_key: u64,
    },
}

#[derive(Debug, Clone)]
struct ShellScreenshotCompletion {
    seq: u64,
    plugin_id: String,
    tab_id: TabId,
    is_private: bool,
    private_epoch: u64,
    cancelled: bool,
    copy_to_clipboard: bool,
    saved_path: Option<PathBuf>,
    persist_err: Option<String>,
    clipboard_rgba: Option<(u32, u32, Arc<Vec<u8>>)>,
    render_err: Option<String>,
}

/// Toolkit-independent browser shell state machine owning `ShellWorkspace`, `SettingsController`,
/// `RuntimeRouter` (or a frontend `ViewRouter`), `MediaStore`, `ScreenshotWorkerPool`, per-window
/// chrome, logical `DockablePanel`s, per-tab `TabSearchState`, and `UnifiedFeed` virtual streams.
pub struct ShellCore<R = RuntimeRouter> {
    capabilities: HostCapabilities,
    custom_container_plugins: Option<HashSet<String>>,
    settings: SettingsController,
    router: R,
    workspace: ShellWorkspace,
    media: MediaStore,
    screenshot_pool: ScreenshotWorkerPool,
    chrome: HashMap<RuntimeWindowId, RuntimeWindowChrome>,
    sidebar_widths: HashMap<RuntimeWindowId, f32>,
    dockable_panels: HashMap<LogicalPanelId, LogicalPanelState>,
    search_states: HashMap<TabId, TabSearchState>,
    unified_feeds: PluginTabStore<VirtualStream<u8>>,
    unified_feed_filters: PluginTabStore<(String, crate::text_matcher::CompiledTextMatcher)>,
    folder_overview_scrolls: PluginTabStore<f32>,
    plugin_merged_containers: HashMap<TabId, (String, Vec<(TabId, PluginRoute)>)>,
    syncing_container_inputs: bool,
    next_screenshot_seq: u64,
    latest_clipboard_screenshot_seq: u64,
    latest_toast_screenshot_seq: HashMap<TabId, u64>,
    private_screenshot_epoch: Arc<AtomicU64>,
    clipboard_holds_private_screenshot: bool,
    tab_screenshot_statuses: HashMap<TabId, (String, Option<Instant>, u64)>,
    staged_save_screenshot_path: Option<PathBuf>,
    current_modifiers: KeyModifiers,
    key_seq_state: KeySequenceState,
    sandbox_clipboard: Option<ClipboardPayload>,
    recorded_external_urls: Vec<String>,
    recorded_external_media: Vec<String>,
    empty_chrome: RuntimeWindowChrome,
    settle_capture: bool,
    queued_effects: HostEffects,
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    /// Boots a new [`ShellCore`] from `boot`, restoring saved session JSON (when non-private and
    /// `initial_tree` is `None`), initializing all registered plugins, and reconciling the initial
    /// workspace topology.
    pub fn boot(boot: ShellBoot<R>) -> (Self, HostEffects) {
        let mut settings = SettingsController::load(boot.profile);
        let default_geom = WindowGeometry {
            width: settings.window_width.max(480.0),
            height: settings.window_height.max(360.0),
            sidebar_visible: true,
        };
        let mut router = boot.router;
        let _ = settings.apply_plugin_keybind_migrations(&mut router);
        let is_standalone = settings.profile().is_standalone;

        let (workspace, init_ws_fx) = if let Some(tree) = boot.initial_tree {
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, default_geom)
        } else if boot.private_window {
            let mut tree = TabTree::new_private_window();
            tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, default_geom)
        } else if let Some(saved_ws) = settings.read_session_json().and_then(|json| {
            if let Ok((mut ws, fx)) =
                ShellWorkspace::from_session_json(&json, RuntimeWindowId::unique)
            {
                if ws.len() == 1
                    && let Some(pid) = ws.primary_id()
                {
                    let _ = ws.set_window_geometry(
                        pid,
                        WindowGeometry {
                            width: default_geom.width,
                            height: default_geom.height,
                            sidebar_visible: ws
                                .window(pid)
                                .map(|w| w.geometry.sidebar_visible)
                                .unwrap_or(true),
                        },
                    );
                }
                return Some((ws, fx));
            }
            let tree: TabTree<PluginRoute> = serde_json::from_str(&json).ok()?;
            Some(ShellWorkspace::from_single_tree(
                RuntimeWindowId::unique(),
                tree,
                default_geom,
            ))
        }) {
            saved_ws
        } else {
            let tree = router.as_mut().default_tree(is_standalone);
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, default_geom)
        };

        let mut chrome = HashMap::new();
        let mut sidebar_widths = HashMap::new();
        for &wid in workspace.window_ids() {
            if let Some(win) = workspace.window(wid) {
                chrome.insert(wid, RuntimeWindowChrome::for_tree(win.tab_tree()));
                sidebar_widths.insert(wid, settings.sidebar_width);
            }
        }

        let init_tasks = router.as_mut().init_all(settings.profile(), &settings);
        let media = MediaStore::new();
        media.set_residency_config(settings.media_residency_config());
        let mut core = Self {
            capabilities: boot.capabilities,
            custom_container_plugins: boot.custom_container_plugins,
            settings,
            router,
            workspace,
            media,
            screenshot_pool: ScreenshotWorkerPool::new_lazy(screenshot_worker_concurrency()),
            chrome,
            sidebar_widths,
            dockable_panels: HashMap::new(),
            search_states: HashMap::new(),
            unified_feeds: PluginTabStore::new(),
            unified_feed_filters: PluginTabStore::new(),
            folder_overview_scrolls: PluginTabStore::new(),
            plugin_merged_containers: HashMap::new(),
            syncing_container_inputs: false,
            next_screenshot_seq: 1,
            latest_clipboard_screenshot_seq: 0,
            latest_toast_screenshot_seq: HashMap::new(),
            private_screenshot_epoch: Arc::new(AtomicU64::new(1)),
            clipboard_holds_private_screenshot: false,
            tab_screenshot_statuses: HashMap::new(),
            staged_save_screenshot_path: None,
            current_modifiers: KeyModifiers::default(),
            key_seq_state: KeySequenceState::default(),
            sandbox_clipboard: None,
            recorded_external_urls: Vec::new(),
            recorded_external_media: Vec::new(),
            empty_chrome: RuntimeWindowChrome::default(),
            settle_capture: false,
            queued_effects: HostEffects::none(),
        };

        let mut effects = HostEffects::none();
        core.settings
            .sync_cookie_import_sources_to_host(&core.router);
        effects.plugin_tasks.extend(init_tasks);
        effects.merge(core.commit_workspace_effects(init_ws_fx));
        (core, effects)
    }

    /// Creates an isolated sandboxed [`ShellCore`] backed by a fresh [`TestSandbox`], enabling
    /// settle-capture mode and queuing initial boot tasks so [`ShellCore::settle`] drains them
    /// cleanly in headless tests.
    pub fn sandboxed(test_name: &str, router: R) -> (TestSandbox, Self) {
        Self::sandboxed_with_capabilities(test_name, router, HostCapabilities::desktop())
    }

    /// Creates an isolated sandboxed [`ShellCore`] with custom [`HostCapabilities`].
    pub fn sandboxed_with_capabilities(
        test_name: &str,
        router: R,
        capabilities: HostCapabilities,
    ) -> (TestSandbox, Self) {
        let sandbox = TestSandbox::new(test_name);
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let (mut core, boot_fx) =
            Self::boot(ShellBoot::new(profile, router).with_capabilities(capabilities));
        core.settle_capture = true;
        core.queued_effects.merge(boot_fx);
        (sandbox, core)
    }

    pub fn settle_capture(&self) -> bool {
        self.settle_capture
    }

    /// Enables or disables buffering of async/callback effects for [`ShellCore::settle`].
    /// Live GUI hosts keep this `false` (the default on [`ShellCore::boot`]) so [`ShellCore::dispatch`]
    /// returns full [`HostEffects`] directly with zero internal buffering.
    pub fn set_settle_capture(&mut self, enabled: bool) {
        self.settle_capture = enabled;
        if !enabled {
            self.queued_effects = HostEffects::none();
        }
    }

    pub fn capabilities(&self) -> HostCapabilities {
        self.capabilities
    }

    pub fn set_capabilities(&mut self, capabilities: HostCapabilities) -> HostEffects {
        self.capabilities = capabilities;
        let mut fx = HostEffects::none();
        if !self.can_detach_panels() {
            for (id, st) in &mut self.dockable_panels {
                if st.is_detached {
                    st.is_detached = false;
                    if st.is_open {
                        fx.closed_auxiliary_panels.push(id.clone());
                    }
                }
            }
            self.sync_plugins_open_panels();
        }
        if !self.can_open_settings_window() && self.settings.is_window_open() {
            let sec = self.settings.window_section().to_string();
            self.settings.mark_window_closed();
            fx.close_settings_window = true;
            fx.merge(self.open_settings_tab_internal(None, Some(&sec)));
        }
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    pub fn screenshot_pool(&self) -> &ScreenshotWorkerPool {
        &self.screenshot_pool
    }

    pub fn tab_screenshot_status(&self, tab_id: TabId) -> Option<&str> {
        let (msg, expires_at, _) = self.tab_screenshot_statuses.get(&tab_id)?;
        if let Some(exp) = expires_at
            && Instant::now() >= *exp
        {
            return None;
        }
        Some(msg.as_str())
    }

    pub fn dismiss_tab_screenshot_status(&mut self, tab_id: TabId) {
        self.tab_screenshot_statuses.remove(&tab_id);
    }

    /// Stages an explicit destination path for the next `Save Screenshot As…` (`Alt+Shift+S`)
    /// invocation in headless or sandboxed tests.
    pub fn stage_next_save_screenshot_path(&mut self, path: Option<PathBuf>) {
        self.staged_save_screenshot_path = path;
    }

    pub fn settings(&self) -> &SettingsController {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut SettingsController {
        &mut self.settings
    }

    pub fn router(&self) -> &R {
        &self.router
    }

    pub fn router_mut(&mut self) -> &mut R {
        &mut self.router
    }

    pub fn router_mut_and_workspace(&mut self) -> (&mut R, &ShellWorkspace) {
        (&mut self.router, &self.workspace)
    }

    pub fn workspace(&self) -> &ShellWorkspace {
        &self.workspace
    }

    pub fn workspace_mut(&mut self) -> &mut ShellWorkspace {
        &mut self.workspace
    }

    pub fn media_store(&self) -> &MediaStore {
        &self.media
    }

    pub fn media_store_mut(&mut self) -> &mut MediaStore {
        &mut self.media
    }

    pub fn sandbox_clipboard(&self) -> Option<&ClipboardPayload> {
        self.sandbox_clipboard.as_ref()
    }

    pub fn set_sandbox_clipboard(&mut self, payload: Option<ClipboardPayload>) {
        self.sandbox_clipboard = payload;
    }

    pub fn read_internal_clipboard(&self, kind: ClipboardReadKind) -> ClipboardReadData {
        self.read_sandbox_clipboard(kind)
    }

    pub fn merge_fallback_clipboard_read(
        &self,
        kind: ClipboardReadKind,
        os_data: ClipboardReadData,
    ) -> ClipboardReadData {
        if !self.capabilities.image_clipboard
            && os_data.text.is_none()
            && os_data.image_png.is_none()
            && matches!(kind, ClipboardReadKind::Image | ClipboardReadKind::TextOrImage)
        {
            return self.read_sandbox_clipboard(ClipboardReadKind::Image);
        }
        os_data
    }

    pub fn recorded_external_urls(&self) -> &[String] {
        &self.recorded_external_urls
    }

    pub fn external_launches(&self) -> &[ExternalLaunchRecord] {
        self.settings.external_launches()
    }

    pub fn set_sandbox_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.settings.set_sandbox_browser_dirs(dirs);
        self.settings
            .sync_cookie_import_sources_to_host(&self.router);
    }

    pub fn set_sandbox_path_dirs(&mut self, dirs: Option<Vec<PathBuf>>) {
        self.settings.set_sandbox_path_dirs(dirs);
    }

    pub fn recorded_external_media(&self) -> &[String] {
        &self.recorded_external_media
    }

    pub fn external_media_player(&self) -> crate::player::ExternalMediaPlayer {
        crate::player::ExternalMediaPlayer::from_settings(self.settings.shell_settings())
    }

    pub fn play_unified_feed_external_media(&mut self, target: &str, is_file: bool) -> bool {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return false;
        }
        let is_sandboxed = self.settings.profile().is_sandboxed;
        let player = self.external_media_player();
        let ok = if is_file {
            player.play(trimmed, is_sandboxed).is_ok()
        } else {
            player.play_url(trimmed, is_sandboxed).is_ok()
        };
        if ok {
            self.recorded_external_media.push(trimmed.to_string());
        }
        ok
    }

    /// Reloads `shell.json` from the active profile I/O store and applies all registered plugins'
    /// legacy shared keybind migrations onto the refreshed settings.
    pub fn reload_settings_from_io(&mut self) {
        self.settings = self.settings.reload_from_io_with_host(&mut self.router);
        self.router.as_mut().recompile_plugin_keybinds(&self.settings);
        self.router.as_mut().sync_shell_settings(&self.settings);
        self.settings
            .sync_cookie_import_sources_to_host(&self.router);
    }

    pub fn dockable_panels(&self) -> &HashMap<LogicalPanelId, LogicalPanelState> {
        &self.dockable_panels
    }

    pub fn dockable_panels_mut(&mut self) -> &mut HashMap<LogicalPanelId, LogicalPanelState> {
        &mut self.dockable_panels
    }

    pub fn window_chrome(&self, wid: RuntimeWindowId) -> &RuntimeWindowChrome {
        self.chrome.get(&wid).unwrap_or(&self.empty_chrome)
    }

    pub fn window_chrome_mut(&mut self, wid: RuntimeWindowId) -> &mut RuntimeWindowChrome {
        self.chrome.entry(wid).or_default()
    }

    pub fn sidebar_width(&self, wid: RuntimeWindowId) -> f32 {
        self.sidebar_widths
            .get(&wid)
            .copied()
            .unwrap_or(self.settings.sidebar_width)
    }

    pub fn search_state(&self, tab_id: TabId) -> Option<&TabSearchState> {
        self.search_states.get(&tab_id)
    }

    pub fn search_states(&self) -> &HashMap<TabId, TabSearchState> {
        &self.search_states
    }

    pub fn search_states_mut(&mut self) -> &mut HashMap<TabId, TabSearchState> {
        &mut self.search_states
    }

    pub fn unified_feed_stream(&self, container_id: TabId) -> Option<&VirtualStream<u8>> {
        self.unified_feeds.get(container_id)
    }

    pub fn sync_unified_feed_media_residency(&self, container_id: TabId, feed_items: &[FeedItem]) {
        let Some(uf) = self.unified_feeds.get(container_id) else {
            self.media.demote_tab_expanded(container_id);
            return;
        };
        if uf.expanded_media.is_empty() {
            self.media.demote_tab_expanded(container_id);
            return;
        }
        let mut expanded_keys = HashSet::new();
        for item in feed_items {
            if !item.has_media() {
                continue;
            }
            let ik = item.stable_u64_key();
            for (ti, att) in item.effective_media().iter().enumerate().take(u8::MAX as usize) {
                let sub = (ti > 0).then_some(ti as u8);
                if uf.media_expansion_mode(ik, sub.as_ref()).is_expanded()
                    && let Some(ref fk) = att.full_media
                {
                    expanded_keys.insert(fk.clone());
                }
            }
        }
        self.media.sync_tab_expanded_keys(container_id, expanded_keys);
    }

    pub fn unified_feed_stream_mut(
        &mut self,
        container_id: TabId,
        is_private: bool,
    ) -> &mut VirtualStream<u8> {
        self.unified_feeds.entry_or_default(container_id, is_private)
    }

    pub fn unified_feeds(&self) -> &PluginTabStore<VirtualStream<u8>> {
        &self.unified_feeds
    }

    pub fn unified_feeds_mut(&mut self) -> &mut PluginTabStore<VirtualStream<u8>> {
        &mut self.unified_feeds
    }

    pub fn unified_feed_jump_list(
        &self,
        container_id: TabId,
    ) -> Option<&scry_core::StreamJumpList<u8>> {
        self.unified_feeds.get(container_id).map(|uf| &uf.jump_list)
    }

    pub fn unified_feed_jump_list_mut(
        &mut self,
        container_id: TabId,
        is_private: bool,
    ) -> &mut scry_core::StreamJumpList<u8> {
        &mut self
            .unified_feeds
            .entry_or_default(container_id, is_private)
            .jump_list
    }

    pub fn unified_feed_filter_query(&self, container_id: TabId) -> &str {
        self.unified_feed_filters
            .get(container_id)
            .map_or("", |(q, _)| q.as_str())
    }

    /// Computes in-page search match indices on a `Container`'s projected `UnifiedFeed` items
    /// using [`crate::text_matcher::CompiledTextMatcher`] (`/regex/i` + Unicode case-folding).
    pub fn unified_feed_search_matches(
        &self,
        window_id: Option<RuntimeWindowId>,
        container_id: TabId,
        query: &str,
    ) -> Vec<usize> {
        let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
            return Vec::new();
        };
        let Some(win) = self.workspace.window(wid) else {
            return Vec::new();
        };
        let items = self.collect_sorted_unified_feed_items(win.tab_tree(), container_id);
        crate::text_matcher::matching_feed_item_indices(&items, query)
    }

    /// Resolves the effective `(CardWidthMode, max_card_width_px)` for a `Container`'s
    /// `UnifiedFeed`, honoring an explicit `ShellSettings::unified_feed_card_width_mode` override
    /// when set, or inheriting the preferred card width of participating plugins in `Auto` mode.
    pub fn effective_unified_feed_card_width(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> (scry_core::CardWidthMode, f32) {
        let Some(win) = self.workspace.window(wid) else {
            return (
                self.settings
                    .unified_feed_card_width_mode
                    .unwrap_or(scry_core::CardWidthMode::Fixed),
                self.settings.unified_feed_max_card_width.clamp(320, 2400) as f32,
            );
        };
        self.effective_unified_feed_card_width_for_tree(win.tab_tree(), container_id)
    }

    pub fn effective_unified_feed_card_width_for_tree(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> (scry_core::CardWidthMode, f32) {
        if let Some(explicit) = self.settings.unified_feed_card_width_mode {
            return (
                explicit,
                self.settings.unified_feed_max_card_width.clamp(320, 2400) as f32,
            );
        }
        let is_standalone = self.settings.profile().is_standalone;
        let reg_ids = self.router.as_ref().registered_ids();
        let ordered = self.settings.effective_plugin_order(&reg_ids);

        let mut descendants = Vec::new();
        crate::router::collect_view_descendants(tree, container_id, &mut descendants);
        for pid in &ordered {
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(pid, &self.settings, is_standalone)
            {
                continue;
            }
            if descendants.iter().any(|(_, r)| r.plugin_id == *pid)
                && let Some((mode, max_w)) = self.router.as_ref().plugin_preferred_card_width(pid)
            {
                return (mode, max_w);
            }
        }
        for pid in &ordered {
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(pid, &self.settings, is_standalone)
            {
                continue;
            }
            if let Some((mode, max_w)) = self.router.as_ref().plugin_preferred_card_width(pid) {
                return (mode, max_w);
            }
        }
        (
            scry_core::CardWidthMode::Fixed,
            self.settings.unified_feed_max_card_width.clamp(320, 2400) as f32,
        )
    }

    pub fn folder_overview_scroll(&self, container_id: TabId) -> f32 {
        self.folder_overview_scrolls
            .get(container_id)
            .copied()
            .unwrap_or(0.0)
    }

    pub fn current_modifiers(&self) -> KeyModifiers {
        self.current_modifiers
    }

    pub fn set_modifiers(&mut self, modifiers: KeyModifiers) {
        self.current_modifiers = modifiers;
    }

    pub fn apply_settings_with<T>(
        &mut self,
        f: impl FnOnce(&mut SettingsController, &mut R) -> T,
    ) -> T {
        f(&mut self.settings, &mut self.router)
    }

    pub fn has_pending_key_sequence(&self) -> bool {
        self.settings.has_pending_key_sequence() || !self.key_seq_state.pending.is_empty()
    }

    pub fn clear_all_key_sequences(&mut self) {
        self.settings.clear_key_sequence();
        self.key_seq_state.clear();
    }

    pub fn homogeneous_container_plugin<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Option<(&'static str, Vec<(TabId, &'a PluginRoute)>)> {
        let custom = &self.custom_container_plugins;
        self.router.as_ref().homogeneous_container_plugin_with_filter(
            tab_tree,
            container_id,
            &self.settings,
            self.settings.profile().is_standalone,
            |pid| custom.as_ref().is_none_or(|s| s.contains(pid)),
        )
    }

    /// Projects the toolkit-free [`SidebarViewModel`] for browser window `wid`.
    pub fn sidebar_view_model(&self, wid: RuntimeWindowId) -> Option<SidebarViewModel> {
        let win = self.workspace.window(wid)?;
        let tree = win.tab_tree();
        let active_id = tree.active_tab_id;
        let can_go_back = active_id.is_some_and(|tid| tree.can_go_back(tid));
        let can_go_forward = active_id.is_some_and(|tid| tree.can_go_forward(tid));
        let active_route = active_id
            .and_then(|tid| tree.nodes.get(&tid))
            .and_then(|n| n.kind.as_view());
        let is_standalone = self.settings.profile().is_standalone;
        let plugin_actions = self.router.as_ref().sidebar_header_actions(
            active_route,
            &self.settings,
            is_standalone,
        );
        let chrome = self.window_chrome(wid);
        let is_settings_active = self.settings.is_window_open()
            || active_route.is_some_and(PluginRoute::is_settings);
        let header_buttons = project_sidebar_header_buttons(
            plugin_actions,
            chrome.is_history_open,
            is_settings_active,
        );
        let closed_history = chrome
            .is_history_open
            .then(|| project_closed_history(self.workspace.closed_history(Some(wid))));
        let rows = project_sidebar_rows(tree);
        let context_menu = chrome.context_menu_tab.and_then(|tid| {
            project_tab_context_menu(tree, tid, self.capabilities.multi_window)
        });
        let shell_settings = self.settings.shell_settings();

        Some(SidebarViewModel {
            window_id: wid,
            is_private_window: tree.is_private_window,
            tabs_header_label: if tree.is_private_window {
                "🕶️ TABS [PRIVATE]"
            } else {
                "TABS"
            },
            can_go_back,
            can_go_forward,
            url_input: chrome.sidebar_url_input.clone(),
            url_placeholder: self.settings.profile().url_placeholder.clone(),
            header_buttons,
            is_history_open: chrome.is_history_open,
            closed_history,
            rows,
            context_menu,
            renaming_tab: chrome.renaming_tab,
            renaming_title: chrome.renaming_title.clone(),
            ui_font_size: shell_settings.ui_font_size,
            tab_font_size: shell_settings.tab_font_size,
            tab_style: shell_settings.sidebar_tab_style,
            smooth_wheel_scrolling: shell_settings.smooth_wheel_scrolling,
        })
    }

    /// Projects right-click context-menu enablement for `tab_id` inside browser window `wid`.
    pub fn tab_context_menu_model(
        &self,
        wid: RuntimeWindowId,
        tab_id: TabId,
    ) -> Option<SidebarContextMenuModel> {
        let win = self.workspace.window(wid)?;
        project_tab_context_menu(win.tab_tree(), tab_id, self.capabilities.multi_window)
    }

    /// Projects the toolkit-free [`BlankTabViewModel`] for a public or `PrivateTab` blank surface.
    pub fn blank_tab_view_model(&self, is_private: bool) -> BlankTabViewModel {
        project_blank_tab_model(is_private, &self.settings.profile().url_placeholder)
    }

    /// Projects the toolkit-free [`DormantPluginViewModel`] for a disabled plugin's preserved tab.
    pub fn dormant_plugin_view_model(
        &self,
        plugin_id: &str,
        tab_title: &str,
    ) -> DormantPluginViewModel {
        let plugin_name = self
            .router
            .as_ref()
            .plugin_name(plugin_id)
            .unwrap_or(plugin_id);
        project_dormant_plugin_model(plugin_id, plugin_name, tab_title)
    }

    /// Projects the toolkit-free [`UnclaimedUrlViewModel`] for an unclaimed external link tab.
    pub fn unclaimed_url_view_model(&self, url: &str) -> UnclaimedUrlViewModel {
        let has_explicit_fallback = self
            .settings
            .fallback_browser_command
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        project_unclaimed_url_model(
            url,
            has_explicit_fallback,
            self.settings.profile().is_standalone,
        )
    }

    /// Projects the toolkit-free [`ContainerSurfaceViewModel`] (lazy feed probing, mode-bar buttons,
    /// `unprojected_note`, and sorted `UnifiedFeed` items when active) for `container_id` in `wid`.
    pub fn container_surface_view_model(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> Option<ContainerSurfaceViewModel> {
        let win = self.workspace.window(wid)?;
        let tree = win.tab_tree();
        let node = tree.nodes.get(&container_id)?;
        let configured_mode = node.container_view_mode;
        let folder_title = node.title.clone();
        let is_private = tree.is_private_window || node.is_private;
        let is_standalone = self.settings.profile().is_standalone;
        let newest_first = self.settings.unified_feed_newest_first;
        let media_only = self.settings.unified_feed_media_only;
        let (card_width_mode, max_card_width) =
            self.effective_unified_feed_card_width_for_tree(tree, container_id);
        let mut all_descendants = Vec::new();
        crate::router::collect_view_descendants(tree, container_id, &mut all_descendants);
        let child_tab_count = all_descendants.len();

        let merge_plugin_id = self
            .homogeneous_container_plugin(tree, container_id)
            .map(|(pid, _)| pid);
        let can_plugin_merge = merge_plugin_id.is_some();
        let needs_eager_feed = matches!(configured_mode, ContainerViewMode::UnifiedFeed)
            || (!can_plugin_merge
                && matches!(
                    configured_mode,
                    ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                ));

        let (mut feed_items, mut unprojected_count, has_feed_items) = if needs_eager_feed {
            let (items, unproj) = self.router.as_ref().collect_feed_items(
                &self.workspace,
                tree,
                container_id,
                &self.media,
                &self.settings,
                is_standalone,
            );
            let non_empty = !items.is_empty();
            (items, unproj, non_empty)
        } else {
            let any = self.router.as_ref().has_any_feed_items(
                &self.workspace,
                tree,
                container_id,
                &self.media,
                &self.settings,
                is_standalone,
            );
            (Vec::new(), 0, any)
        };

        let mut mode_bar = project_container_mode_bar(
            container_id,
            configured_mode,
            can_plugin_merge,
            has_feed_items,
            unprojected_count,
        );
        if mode_bar.resolved_mode == ContainerViewMode::UnifiedFeed
            && feed_items.is_empty()
            && has_feed_items
        {
            let (items, unproj) = self.router.as_ref().collect_feed_items(
                &self.workspace,
                tree,
                container_id,
                &self.media,
                &self.settings,
                is_standalone,
            );
            feed_items = items;
            unprojected_count = unproj;
            mode_bar = project_container_mode_bar(
                container_id,
                configured_mode,
                can_plugin_merge,
                has_feed_items,
                unprojected_count,
            );
        }
        let filter_query = self.unified_feed_filter_query(container_id).to_string();
        let mut collapsed_stub_reasons = HashMap::new();
        let (selected_count, selected_only) = self
            .unified_feeds
            .get(container_id)
            .map(|uf| (uf.selected_count(), uf.is_selected_only()))
            .unwrap_or((0, false));
        if mode_bar.resolved_mode == ContainerViewMode::UnifiedFeed {
            collapsed_stub_reasons =
                self.apply_unified_feed_filters_and_stubs(&mut feed_items, container_id);
            if media_only {
                feed_items.retain(FeedItem::has_media);
            }
            if selected_only
                && let Some(uf) = self.unified_feeds.get(container_id)
            {
                feed_items.retain(|it| uf.is_card_selected(it.stable_u64_key()));
            }
            if !feed_items.is_empty() {
                sort_feed_items_chronologically(&mut feed_items, newest_first);
            }
        }

        Some(ContainerSurfaceViewModel {
            container_id,
            folder_title,
            is_private,
            mode_bar,
            merge_plugin_id,
            feed_items,
            collapsed_stub_reasons,
            filter_query,
            newest_first,
            media_only,
            selected_count,
            selected_only,
            card_width_mode,
            max_card_width,
            child_tab_count,
        })
    }

    /// Projects recursive descendant rows for a `Container`'s `FolderOverview` surface.
    pub fn folder_overview_rows(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> Vec<FolderOverviewChildModel> {
        let Some(win) = self.workspace.window(wid) else {
            return Vec::new();
        };
        project_folder_overview_rows(win.tab_tree(), container_id)
    }

    pub fn commit_workspace(
        &mut self,
        ws_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> HostEffects {
        let mut fx = self.commit_workspace_effects(ws_fx);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    pub fn apply_plugin_outcome(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) -> HostEffects {
        let mut fx = self.apply_plugin_outcome_internal(source_plugin_id, outcome);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    pub fn apply_settings_outcome(&mut self, out: SettingsOutcome) -> HostEffects {
        let mut fx = self.apply_settings_outcome_internal(out);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    /// Projects the current per-frame read-only shell view model across all open browser windows,
    /// `SettingsWindow`, and `DockablePanel`s.
    pub fn frame(&self) -> ShellFrame<'_> {
        let focused_id = self.workspace.focused_id();
        let is_standalone = self.settings.profile().is_standalone;
        let app_name = &self.settings.profile().app_name;

        let mut windows = Vec::with_capacity(self.workspace.len());
        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            let tree = win.tab_tree();
            let active_id = win.active_tab_id();
            let active_pid = self.active_plugin_for_tree(tree);
            let content_colors = self.settings.content_colors(active_pid).clone();
            let sidebar_colors = self.settings.sidebar_colors(active_pid).clone();
            let can_go_back = active_id.is_some_and(|tid| tree.can_go_back(tid));
            let can_go_forward = active_id.is_some_and(|tid| tree.can_go_forward(tid));
            let chrome = self.chrome.get(&wid).unwrap_or(&self.empty_chrome);
            let sidebar_width = self
                .sidebar_widths
                .get(&wid)
                .copied()
                .unwrap_or(self.settings.sidebar_width);

            let active_route = win.active_tab().and_then(|n| n.kind.as_view());
            let header_actions = self.router.as_ref().sidebar_header_actions(
                active_route,
                &self.settings,
                is_standalone,
            );

            let active_surface = match win.active_tab() {
                None => ActiveSurface::Blank,
                Some(node) => match &node.kind {
                    ShellTabKind::Blank => ActiveSurface::Blank,
                    ShellTabKind::View(route) => {
                        if route.is_settings() {
                            ActiveSurface::SettingsTab {
                                tab_id: node.id,
                                section: route.settings_section().unwrap_or("appearance"),
                            }
                        } else if let Some(url) = route.unclaimed_url() {
                            ActiveSurface::UnclaimedUrl {
                                tab_id: node.id,
                                url,
                            }
                        } else if !self.router.as_ref().is_plugin_enabled(
                            &route.plugin_id,
                            &self.settings,
                            is_standalone,
                        ) {
                            ActiveSurface::DormantPlugin {
                                tab_id: node.id,
                                route,
                                plugin_name: self.router.as_ref().plugin_name(&route.plugin_id),
                            }
                        } else {
                            ActiveSurface::PluginTab {
                                tab_id: node.id,
                                route,
                                is_private: tree.is_private_window || node.is_private,
                            }
                        }
                    }
                    ShellTabKind::Container => {
                        let hom = self.homogeneous_container_plugin(tree, node.id);
                        let custom_plugin_id = hom.as_ref().map(|(pid, _)| *pid);
                        let can_plugin_merge = custom_plugin_id.is_some();
                        let descendants = hom
                            .map(|(_, desc)| desc)
                            .unwrap_or_else(|| {
                                let mut desc = Vec::new();
                                crate::router::collect_view_descendants(tree, node.id, &mut desc);
                                desc
                            });
                        let (mut feed_items, unprojected_tabs) =
                            self.router.as_ref().collect_feed_items(
                                &self.workspace,
                                tree,
                                node.id,
                                &self.media,
                                &self.settings,
                                is_standalone,
                            );
                        let has_feed_items = !feed_items.is_empty();
                        let resolved_mode = resolve_container_view_mode(
                            node.container_view_mode,
                            can_plugin_merge,
                            has_feed_items,
                        );
                        if resolved_mode == ContainerViewMode::UnifiedFeed {
                            if self.settings.unified_feed_media_only {
                                feed_items.retain(FeedItem::has_media);
                            }
                            if let Some(uf) = self.unified_feeds.get(node.id)
                                && uf.is_selected_only()
                            {
                                feed_items.retain(|it| uf.is_card_selected(it.stable_u64_key()));
                            }
                        }
                        if !feed_items.is_empty() {
                            sort_feed_items_chronologically(
                                &mut feed_items,
                                self.settings.unified_feed_newest_first,
                            );
                        }
                        ActiveSurface::Container {
                            container_id: node.id,
                            title: &node.title,
                            is_private: tree.is_private_window || node.is_private,
                            configured_mode: node.container_view_mode,
                            resolved_mode,
                            custom_plugin_id,
                            descendants,
                            feed_items,
                            unprojected_tabs,
                        }
                    }
                },
            };

            let is_focused = focused_id == Some(wid);
            let mut docked_panels: Vec<PanelFrame<'_>> = self
                .dockable_panels
                .iter()
                .filter_map(|(id, st)| {
                    if !st.is_open || (st.is_detached && self.can_detach_panels()) {
                        return None;
                    }
                    let visible_here = if let Some(tid) = id.tab_id {
                        active_id == Some(tid)
                    } else if let Some(ptid) = st.pinned_tab_id {
                        tree.nodes.contains_key(&ptid)
                    } else {
                        is_focused
                    };
                    if !visible_here {
                        return None;
                    }
                    let target_tab = id.tab_id.or(st.pinned_tab_id).or(active_id);
                    self.router
                        .as_ref()
                        .is_plugin_panel_active(
                            &self.workspace,
                            &id.plugin_id,
                            &id.panel_key,
                            target_tab,
                            &self.media,
                            &self.settings,
                            is_standalone,
                        )
                        .then_some(PanelFrame {
                            id,
                            state: st,
                            target_tab,
                        })
                })
                .collect();
            docked_panels.sort_by(|a, b| {
                (&a.id.plugin_id, &a.id.panel_key, a.id.tab_id).cmp(&(
                    &b.id.plugin_id,
                    &b.id.panel_key,
                    b.id.tab_id,
                ))
            });

            let search = active_id.and_then(|tid| self.search_states.get(&tid));

            windows.push(WindowFrame {
                id: wid,
                title: win.window_title(app_name),
                is_focused,
                is_private_window: win.is_private_window(),
                geometry: win.geometry,
                sidebar_width,
                can_go_back,
                can_go_forward,
                chrome,
                content_colors,
                sidebar_colors,
                active_surface,
                docked_panels,
                search,
                header_actions,
            });
        }

        let settings_window = if self.can_open_settings_window() && self.settings.is_window_open() {
            Some(SettingsWindowFrame {
                section: self.settings.window_section(),
                width: self
                    .settings
                    .settings_window_width
                    .max(MIN_SETTINGS_WINDOW_WIDTH),
                height: self
                    .settings
                    .settings_window_height
                    .max(MIN_SETTINGS_WINDOW_HEIGHT),
                colors: self.settings.global_colors().clone(),
                status: self.settings.status(),
                pending_reset: self.settings.pending_reset(),
            })
        } else {
            None
        };

        let mut detached_panels: Vec<PanelFrame<'_>> = if self.can_detach_panels() {
            let fallback_active = self
                .workspace
                .focused_window()
                .and_then(|w| w.active_tab_id());
            self.dockable_panels
                .iter()
                .filter_map(|(id, st)| {
                    if !st.is_open || !st.is_detached {
                        return None;
                    }
                    let target_tab = id.tab_id.or(st.pinned_tab_id).or(fallback_active);
                    self.router
                        .as_ref()
                        .is_plugin_panel_active(
                            &self.workspace,
                            &id.plugin_id,
                            &id.panel_key,
                            target_tab,
                            &self.media,
                            &self.settings,
                            is_standalone,
                        )
                        .then_some(PanelFrame {
                            id,
                            state: st,
                            target_tab,
                        })
                })
                .collect()
        } else {
            Vec::new()
        };
        detached_panels.sort_by(|a, b| {
            (&a.id.plugin_id, &a.id.panel_key, a.id.tab_id).cmp(&(
                &b.id.plugin_id,
                &b.id.panel_key,
                b.id.tab_id,
            ))
        });

        ShellFrame {
            focused_window_id: focused_id,
            windows,
            settings_window,
            detached_panels,
            global_colors: self.settings.global_colors().clone(),
            ui_scale: self.settings.ui_scale,
        }
    }

    /// Dispatches a single [`ShellAction`] against the shell state machine and returns the
    /// resulting declarative [`HostEffects`]. When `settle_capture` is enabled
    /// ([`ShellCore::sandboxed`] / [`ShellCore::set_settle_capture`]), async tasks and host
    /// callbacks are buffered for [`ShellCore::settle`]; otherwise full [`HostEffects`] are
    /// returned directly to the live GUI host without buffering.
    pub fn dispatch(&mut self, action: ShellAction) -> HostEffects {
        let mut fx = self.dispatch_inner(action);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    fn buffer_settle_effects(&mut self, out: &mut HostEffects) {
        self.queued_effects
            .plugin_tasks
            .extend(std::mem::take(&mut out.plugin_tasks));
        self.queued_effects
            .settings_async_tasks
            .extend(std::mem::take(&mut out.settings_async_tasks));
        self.queued_effects
            .clipboard_reads
            .extend(std::mem::take(&mut out.clipboard_reads));
        self.queued_effects
            .settings_clipboard_reads
            .extend(std::mem::take(&mut out.settings_clipboard_reads));
        self.queued_effects
            .file_dialogs
            .extend(std::mem::take(&mut out.file_dialogs));
        self.queued_effects
            .settings_pickers
            .extend(std::mem::take(&mut out.settings_pickers));
        self.queued_effects
            .screenshot_requests
            .extend(std::mem::take(&mut out.screenshot_requests));
    }

    /// Drains all queued `PluginTask`s (both immediate messages and async futures),
    /// `SettingsAsyncFuture`s, and headless clipboard/file-dialog/screenshot callbacks until
    /// quiescent, returning the aggregated non-task [`HostEffects`].
    pub async fn settle(&mut self) -> HostEffects {
        let mut total = HostEffects::none();
        loop {
            let pending = std::mem::take(&mut self.queued_effects);
            let (ready_msgs, plugin_futs) = pending.plugin_tasks.into_parts();
            let settings_futs = pending.settings_async_tasks;
            let clip_reads = pending.clipboard_reads;
            let settings_clip_reads = pending.settings_clipboard_reads;
            let file_dialogs = pending.file_dialogs;
            let settings_pickers = pending.settings_pickers;
            let screenshots = pending.screenshot_requests;

            total.clipboard_writes.extend(pending.clipboard_writes);
            total.view_events.extend(pending.view_events);
            total.opened_windows.extend(pending.opened_windows);
            total.closed_windows.extend(pending.closed_windows);
            if pending.focused_window.is_some() {
                total.focused_window = pending.focused_window;
            }
            if pending.matched_existing_tab.is_some() {
                total.matched_existing_tab = pending.matched_existing_tab;
            }
            if pending.open_settings_window.is_some() {
                total.open_settings_window = pending.open_settings_window;
            }
            if pending.close_settings_window {
                total.close_settings_window = true;
            }
            total
                .opened_auxiliary_panels
                .extend(pending.opened_auxiliary_panels);
            total
                .closed_auxiliary_panels
                .extend(pending.closed_auxiliary_panels);
            total.focus_requests.extend(pending.focus_requests);
            total.scroll_intents.extend(pending.scroll_intents);
            total
                .unified_feed_scroll_ops
                .extend(pending.unified_feed_scroll_ops);
            total
                .purged_private_media_keys
                .extend(pending.purged_private_media_keys);
            if pending.clear_private_clipboard {
                total.clear_private_clipboard = true;
            }
            total
                .launched_external_urls
                .extend(pending.launched_external_urls);
            if pending.session_saved {
                total.session_saved = true;
            }
            if pending.key_consumed {
                total.key_consumed = true;
            }

            let has_work = !ready_msgs.is_empty()
                || !plugin_futs.is_empty()
                || !settings_futs.is_empty()
                || !clip_reads.is_empty()
                || !settings_clip_reads.is_empty()
                || !file_dialogs.is_empty()
                || !settings_pickers.is_empty()
                || !screenshots.is_empty();
            if !has_work {
                break;
            }

            for msg in ready_msgs {
                let step_fx = self.dispatch_inner(ShellAction::PluginMessage(msg));
                self.queued_effects.merge(step_fx);
            }

            if !clip_reads.is_empty()
                || !settings_clip_reads.is_empty()
                || !file_dialogs.is_empty()
                || !settings_pickers.is_empty()
                || !screenshots.is_empty()
            {
                struct HeadlessSettleAdapter {
                    actions: Vec<ShellAction>,
                }
                impl crate::host_effects::HostEffectAdapter for HeadlessSettleAdapter {
                    fn read_os_clipboard(
                        &mut self,
                        _kind: ClipboardReadKind,
                        fallback_image: Option<ClipboardReadData>,
                        on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
                    ) {
                        self.actions
                            .push(on_done(fallback_image.unwrap_or_default()));
                    }

                    fn run_os_file_dialog(
                        &mut self,
                        _spec: crate::settings_spec::FileDialogSpec,
                        on_picked: Box<dyn FnOnce(Option<PathBuf>) -> ShellAction + Send>,
                    ) {
                        self.actions.push(on_picked(None));
                    }

                    fn resolve_screenshot_renderer(
                        &mut self,
                        _plugin_id: &str,
                    ) -> Result<Option<crate::host_effects::ScreenshotRenderJob>, String> {
                        Err(
                            "Screenshot rasterizer not available on headless ShellCore"
                                .to_string(),
                        )
                    }

                    fn enqueue_immediate_action(&mut self, action: ShellAction) {
                        self.actions.push(action);
                    }
                }

                let mut policy = self.host_effect_policy();
                policy.is_sandboxed = true;
                let mut adapter = HeadlessSettleAdapter {
                    actions: Vec::new(),
                };
                crate::host_effects::HostEffectExecutor::execute_runtime_batch(
                    &policy,
                    crate::host_effects::RuntimeEffectBatch {
                        clipboard_reads: clip_reads,
                        settings_clipboard_reads: settings_clip_reads,
                        file_dialogs,
                        settings_pickers,
                        screenshot_requests: screenshots,
                    },
                    &mut adapter,
                );
                for action in adapter.actions {
                    let step_fx = self.dispatch_inner(action);
                    self.queued_effects.merge(step_fx);
                }
            }

            for fut in plugin_futs {
                let msg = fut.await;
                let step_fx = self.dispatch_inner(ShellAction::PluginMessage(msg));
                self.queued_effects.merge(step_fx);
            }
            for fut in settings_futs {
                let sev = fut.await;
                let step_fx = self.dispatch_inner(ShellAction::Settings(sev));
                self.queued_effects.merge(step_fx);
            }
        }
        total
    }

    /// Builds the toolkit-free [`crate::HostEffectPolicyInput`] snapshot used by
    /// [`crate::HostEffectExecutor`] across `BrowserShell` adapters and headless tests.
    pub fn host_effect_policy(&self) -> crate::host_effects::HostEffectPolicyInput<'_> {
        crate::host_effects::HostEffectPolicyInput {
            is_sandboxed: self.settings.profile().is_sandboxed,
            capabilities: self.capabilities,
            screenshot_pool: &self.screenshot_pool,
            private_bytes: self.media.private_bytes(),
            internal_text_clipboard: self.read_internal_clipboard(ClipboardReadKind::Text),
            internal_image_clipboard: self.read_internal_clipboard(ClipboardReadKind::Image),
        }
    }

    // --- Internal Implementation ---

    fn can_open_settings_window(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    fn can_detach_panels(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    fn dispatch_plugin_event_and_record(
        &mut self,
        plugin_id: &str,
        ctx: PluginUpdateContext,
        event: PluginEvent<PluginRoute>,
    ) -> HostEffects {
        let skip_cid = match &event {
            PluginEvent::ContainerActivated { container_id, .. }
            | PluginEvent::ContainerChildrenChanged { container_id, .. }
            | PluginEvent::ContainerInputsChanged { container_id, .. } => Some(*container_id),
            _ => None,
        };
        let (pout, tab_reset) = self.router.as_mut().dispatch_event_with_meta(
            &self.workspace,
            plugin_id,
            ctx,
            &mut self.media,
            event.clone(),
        );
        let mut fx = HostEffects::none();
        fx.view_events.push(ViewLifecycleStep::PluginEvent {
            plugin_id: plugin_id.to_string(),
            ctx,
            event,
            tab_reset,
            scroll_intents: pout.scroll_intents.clone(),
        });
        fx.merge(self.apply_plugin_outcome_with_skip(Some(plugin_id), pout, skip_cid));
        fx
    }

    fn dispatch_inner(&mut self, action: ShellAction) -> HostEffects {
        match action {
            ShellAction::Command { window_id, command } => {
                self.execute_shell_command_internal(window_id, command)
            }
            ShellAction::CloseOverlay {
                window_id,
                is_input_focused,
            } => {
                let eff_wid = resolve_target_window(&self.workspace, window_id);
                self.execute_close_overlay_internal(eff_wid, is_input_focused)
            }
            ShellAction::KeyPressed {
                window_id,
                input,
                is_input_focused,
            } => self.handle_key_pressed_internal(window_id, input, is_input_focused),
            ShellAction::SettingsWindowKeyPressed {
                input,
                is_input_focused,
            } => self.handle_settings_window_key_internal(input, is_input_focused),
            ShellAction::DetachedPanelKeyPressed {
                panel_id,
                input,
                is_input_focused,
            } => self.handle_detached_panel_key_internal(panel_id, input, is_input_focused),
            ShellAction::ModifiersChanged(mods) => {
                self.current_modifiers = mods;
                HostEffects::none()
            }
            ShellAction::MouseNav { window_id, forward } => {
                let mut fx = HostEffects::none();
                if let Some(wid) = window_id
                    && self.workspace.contains_window(wid)
                    && self.workspace.focused_id() != Some(wid)
                {
                    let ws_fx = self.workspace.focus_window(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
                let eff_wid = resolve_target_window(&self.workspace, window_id);
                let ctx = self.make_plugin_update_ctx(eff_wid);
                let active_pid = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
                    .map(str::to_string);
                if let Some(ref pid) = active_pid
                    && let Some(pout) = self.router.as_mut().dispatch_input(
                        &self.workspace,
                        pid,
                        ctx,
                        &mut self.media,
                        PluginInputEvent::MouseNav { forward },
                    )
                {
                    fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                        plugin_id: pid.clone(),
                        ctx,
                        scroll_intents: pout.scroll_intents.clone(),
                    });
                    fx.merge(self.apply_plugin_outcome_internal(Some(pid), pout));
                    return fx;
                }
                if active_pid.is_none()
                    && let Some(cid) = self.active_unified_feed_container(eff_wid)
                {
                    let jump_action = if forward {
                        STREAM_ACTION_JUMP_FORWARD
                    } else {
                        STREAM_ACTION_JUMP_BACK
                    };
                    let jump_fx = self.handle_unified_feed_stream_action_internal(cid, jump_action);
                    if !jump_fx.unified_feed_scroll_ops.is_empty() {
                        fx.merge(jump_fx);
                        return fx;
                    }
                }
                if let Some(wid) = eff_wid
                    && let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::StepHistory {
                            tab_id: active_id,
                            direction: if forward {
                                HistoryDirection::Forward
                            } else {
                                HistoryDirection::Back
                            },
                        },
                    );
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
                fx
            }
            ShellAction::SubmitUrl { window_id, url } => {
                let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
                    return HostEffects::none();
                };
                if let Some(u) = url {
                    self.chrome.entry(wid).or_default().sidebar_url_input = u;
                }
                self.submit_window_url_internal(wid)
            }
            ShellAction::SetUrlInput { window_id, text } => {
                if self.workspace.contains_window(window_id) {
                    self.chrome.entry(window_id).or_default().sidebar_url_input = text;
                }
                HostEffects::none()
            }
            ShellAction::ExternalOpen(req) => self.handle_external_open_internal(req),
            ShellAction::CrossUrl(req) => self.handle_cross_url_internal(req),
            ShellAction::OpenSettings { section } => {
                self.open_settings_internal(section.as_deref())
            }
            ShellAction::OpenSettingsTab { window_id, section } => {
                self.open_settings_tab_internal(window_id, section.as_deref())
            }
            ShellAction::CloseSettingsWindow => {
                self.settings.mark_window_closed();
                let mut fx = HostEffects::none();
                fx.close_settings_window = true;
                fx
            }
            ShellAction::SettingsWindowResized { width, height } => {
                self.settings.on_settings_window_resized(width, height);
                HostEffects::none()
            }
            ShellAction::Settings(ev) => {
                let sout = self.settings.handle(ev, &mut self.router);
                self.apply_settings_outcome_internal(sout)
            }
            ShellAction::PluginMessage(rmsg) => {
                if rmsg.plugin_id == SYSTEM_PLUGIN_ID
                    && let Some(comp) = rmsg.downcast_ref::<ShellScreenshotCompletion>().cloned()
                {
                    return self.finish_stream_screenshot_completion(comp);
                }
                let pid = rmsg.plugin_id.clone();
                let ctx = self.make_plugin_update_ctx(None);
                let pout = self.router.as_mut().update_plugin(
                    &self.workspace,
                    ctx,
                    &mut self.media,
                    rmsg,
                );
                let mut fx = HostEffects::none();
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: pid.clone(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(&pid), pout));
                fx
            }
            ShellAction::PluginEvent {
                plugin_id,
                window_id,
                event,
            } => {
                let ctx = self.make_plugin_update_ctx(window_id);
                self.dispatch_plugin_event_and_record(&plugin_id, ctx, event)
            }
            ShellAction::HeaderAction { window_id, action } => match action {
                RouterHeaderAction::OpenSettings => self.open_settings_internal(None),
                RouterHeaderAction::PluginAction {
                    plugin_id,
                    action_id,
                } => {
                    let ctx = self.make_plugin_update_ctx(window_id);
                    self.dispatch_plugin_event_and_record(
                        &plugin_id,
                        ctx,
                        PluginEvent::HeaderAction(action_id),
                    )
                }
            },
            ShellAction::SelectTab { window_id, tab_id } => {
                self.key_seq_state.clear();
                self.settings.clear_key_sequence();
                let wid = window_id
                    .filter(|w| self.workspace.contains_window(*w))
                    .or_else(|| self.workspace.window_containing_tab(tab_id))
                    .or_else(|| self.workspace.focused_id());
                let Some(wid) = wid else {
                    return HostEffects::none();
                };
                let ws_fx = self.workspace.modify_tab(wid, TabModifyOp::Select(tab_id));
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::ModifyTab { window_id, op } => {
                let ws_fx = self.workspace.modify_tab(window_id, op);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseTab(id) => {
                let ws_fx = self.workspace.close_tab(id);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseChildTabs(id) => {
                let ws_fx = self.workspace.close_child_tabs(id);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseSubtreeDeadTabs(id) => {
                let ws_fx = self.workspace.close_subtree_dead_tabs(id);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseWindowDeadTabs(wid) => {
                let ws_fx = self.workspace.close_window_dead_tabs(wid);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::MoveSubtree {
                tab_id,
                target_window,
                pos,
            } => {
                let ws_fx = self.workspace.move_subtree(tab_id, target_window, pos);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::MoveTabToNewWindow(id) => {
                if !self.capabilities.multi_window {
                    return HostEffects::none();
                }
                let ws_fx = self
                    .workspace
                    .tear_off_subtree(id, RuntimeWindowId::unique);
                if ws_fx.opened_windows.is_empty() {
                    HostEffects::none()
                } else {
                    self.commit_workspace_effects(ws_fx)
                }
            }
            ShellAction::ReopenClosedEntry { window_id, index } => {
                let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
                    return HostEffects::none();
                };
                let ws_fx = self.workspace.reopen_closed_tab(wid, Some(index));
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::PruneClosedHistory { window_id, op } => {
                let wid = resolve_target_window(&self.workspace, window_id);
                let ws_fx = self.workspace.prune_closed_history(wid, op);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::ToggleHistoryPopover(wid) => {
                if self.workspace.contains_window(wid) {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.is_history_open = !ch.is_history_open;
                }
                HostEffects::none()
            }
            ShellAction::CloseHistoryPopover(wid) => {
                if let Some(ch) = self.chrome.get_mut(&wid) {
                    ch.is_history_open = false;
                }
                HostEffects::none()
            }
            ShellAction::StartTabRename { window_id, tab_id } => {
                let mut fx = HostEffects::none();
                if let Some(title) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.tab_tree().nodes.get(&tab_id))
                    .map(|n| n.title.clone())
                {
                    let ch = self.chrome.entry(window_id).or_default();
                    ch.renaming_tab = Some(tab_id);
                    ch.renaming_title = title;
                    ch.pending_focus_rename = true;
                    fx.focus_requests
                        .push(ShellFocusRequest::TabRenameInput(window_id));
                }
                fx
            }
            ShellAction::SetTabRenameTitle { window_id, title } => {
                if self.workspace.contains_window(window_id) {
                    self.chrome.entry(window_id).or_default().renaming_title = title;
                }
                HostEffects::none()
            }
            ShellAction::CommitTabRename { window_id } => {
                let pending = self.chrome.get_mut(&window_id).and_then(|ch| {
                    let tid = ch.renaming_tab.take()?;
                    let title = std::mem::take(&mut ch.renaming_title);
                    Some((tid, title))
                });
                if let Some((tid, raw_title)) = pending {
                    let trimmed = raw_title.trim();
                    if !trimmed.is_empty() {
                        let ws_fx = self.workspace.modify_tab(
                            window_id,
                            TabModifyOp::Rename {
                                tab_id: tid,
                                title: trimmed.to_string(),
                            },
                        );
                        let mut fx = self.commit_workspace_effects(ws_fx);
                        fx.focus_requests.push(ShellFocusRequest::Unfocus);
                        return fx;
                    }
                }
                let mut fx = HostEffects::none();
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
                fx
            }
            ShellAction::CancelTabRename { window_id } => {
                if let Some(ch) = self.chrome.get_mut(&window_id) {
                    ch.renaming_tab = None;
                    ch.renaming_title.clear();
                }
                let mut fx = HostEffects::none();
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
                fx
            }
            ShellAction::SetFolderOverviewScroll {
                container_id,
                is_private,
                offset_y,
            } => {
                self.folder_overview_scrolls
                    .insert(container_id, offset_y.max(0.0), is_private);
                HostEffects::none()
            }
            ShellAction::FocusWindow(wid) => {
                let ws_fx = self.workspace.focus_window(wid);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::CloseWindow(wid) => {
                let ws_fx = self.workspace.close_window(wid);
                self.commit_workspace_effects(ws_fx)
            }
            ShellAction::ResizeWindow {
                window_id,
                width,
                height,
                content_width,
                content_height,
            } => {
                let sidebar_vis = self
                    .workspace
                    .window(window_id)
                    .is_none_or(|w| w.geometry.sidebar_visible);
                let ws_fx = self.workspace.set_window_geometry(
                    window_id,
                    WindowGeometry {
                        width,
                        height,
                        sidebar_visible: sidebar_vis,
                    },
                );
                let mut fx = self.commit_workspace_effects(ws_fx);
                self.settings.save_window_size(width, height);
                let active_tab = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.active_tab_id());
                let ctx = self.make_plugin_update_ctx(Some(window_id));
                let steps = self.router.as_mut().notify_window_resized_detailed(
                    &self.workspace,
                    active_tab,
                    content_width,
                    content_height,
                    ctx,
                    &mut self.media,
                );
                for step in steps {
                    if let Some(ev) = step.event {
                        fx.view_events.push(ViewLifecycleStep::PluginEvent {
                            plugin_id: step.plugin_id.clone(),
                            ctx: step.ctx,
                            event: ev,
                            tab_reset: step.tab_reset,
                            scroll_intents: step.outcome.scroll_intents.clone(),
                        });
                    }
                    fx.merge(self.apply_plugin_outcome_internal(Some(&step.plugin_id), step.outcome));
                }
                fx
            }
            ShellAction::SetSidebarWidth { window_id, width } => {
                let clamped = width.clamp(140.0, 700.0);
                if self.workspace.contains_window(window_id) {
                    self.sidebar_widths.insert(window_id, clamped);
                    self.settings.set_sidebar_width(clamped, true);
                }
                HostEffects::none()
            }
            ShellAction::SetSidebarVisible { window_id, visible } => {
                if let Some(win) = self.workspace.window(window_id)
                    && win.geometry.sidebar_visible != visible
                {
                    let ws_fx = self.workspace.toggle_sidebar(window_id);
                    return self.commit_workspace_effects(ws_fx);
                }
                HostEffects::none()
            }
            ShellAction::FileDropped { window_id, path } => {
                let active_tab = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.active_tab_id());
                let ctx = self.make_plugin_update_ctx(Some(window_id));
                let is_standalone = self.settings.profile().is_standalone;
                let mut fx = HostEffects::none();
                let pids: Vec<&'static str> = self.router.as_ref().registered_ids();
                for pid in pids {
                    if !self
                        .router
                        .as_ref()
                        .is_plugin_enabled(pid, &self.settings, is_standalone)
                    {
                        continue;
                    }
                    fx.merge(self.dispatch_plugin_event_and_record(
                        pid,
                        ctx,
                        PluginEvent::FileDropped {
                            window_id: Some(window_id),
                            active_tab,
                            path: path.clone(),
                        },
                    ));
                }
                fx
            }
            ShellAction::SearchQueryChanged { window_id, query } => {
                let Some(active_id) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.active_tab_id())
                else {
                    return HostEffects::none();
                };
                let st = self.search_states.entry(active_id).or_default();
                st.query = query.clone();
                if let Some(pid) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
                    .map(str::to_string)
                {
                    let ctx = self.make_plugin_update_ctx(Some(window_id));
                    return self.dispatch_plugin_event_and_record(
                        &pid,
                        ctx,
                        PluginEvent::SearchQueryChanged {
                            tab_id: active_id,
                            query,
                        },
                    );
                }
                HostEffects::none()
            }
            ShellAction::SearchStep { window_id, forward } => {
                self.step_search_internal(window_id, forward)
            }
            ShellAction::SearchToggleHighlight { window_id } => {
                let Some(active_id) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| w.active_tab_id())
                else {
                    return HostEffects::none();
                };
                let enabled = {
                    let st = self.search_states.entry(active_id).or_default();
                    st.highlight_enabled = !st.highlight_enabled;
                    st.highlight_enabled
                };
                if let Some(pid) = self
                    .workspace
                    .window(window_id)
                    .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
                    .map(str::to_string)
                {
                    let ctx = self.make_plugin_update_ctx(Some(window_id));
                    return self.dispatch_plugin_event_and_record(
                        &pid,
                        ctx,
                        PluginEvent::SearchToggleHighlight {
                            tab_id: active_id,
                            enabled,
                        },
                    );
                }
                HostEffects::none()
            }
            ShellAction::SearchClose { window_id } => self.close_search_internal(window_id),
            ShellAction::PanelAction { plugin_id, action } => {
                self.handle_plugin_panel_action_internal(&plugin_id, action)
            }
            ShellAction::PanelUi { panel_id, action } => {
                self.handle_panel_ui_action_internal(&panel_id, action)
            }
            ShellAction::UnifiedFeedStreamAction {
                container_id,
                action_id,
            } => self.handle_unified_feed_stream_action_internal(container_id, &action_id),
            ShellAction::SetContainerViewMode { container_id, mode } => {
                if let Some(wid) = self.workspace.window_containing_tab(container_id) {
                    let ws_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::SetContainerViewMode {
                            tab_id: container_id,
                            mode,
                        },
                    );
                    self.commit_workspace_effects(ws_fx)
                } else {
                    HostEffects::none()
                }
            }
            ShellAction::CaptureTabScreenshot { tab_id, scope } => {
                self.start_tab_screenshot_internal(tab_id, scope, None, None)
            }
            ShellAction::SaveTabScreenshotAs { tab_id } => {
                self.start_save_screenshot_as_internal(tab_id, None)
            }
            ShellAction::SaveScreenshotAsPicked { tab_id, path } => {
                if let Some(dest) = path {
                    self.start_tab_screenshot_internal(
                        tab_id,
                        ScreenshotCaptureScope::SelectedOrFocused,
                        Some(dest),
                        None,
                    )
                } else {
                    HostEffects::none()
                }
            }
            ShellAction::DismissTabScreenshotStatus(tab_id) => {
                self.tab_screenshot_statuses.remove(&tab_id);
                HostEffects::none()
            }
            ShellAction::ToggleUnifiedFeedCardSelection {
                container_id,
                item_key,
            } => {
                self.toggle_unified_feed_card_selection_internal(container_id, item_key);
                HostEffects::none()
            }
            ShellAction::ClearUnifiedFeedSelection { container_id } => {
                self.clear_unified_feed_selection_internal(container_id);
                HostEffects::none()
            }
            ShellAction::ToggleUnifiedFeedSelectedOnly { container_id } => {
                self.toggle_unified_feed_selected_only_internal(container_id);
                HostEffects::none()
            }
            ShellAction::SetUnifiedFeedFilterQuery {
                container_id,
                query,
            } => {
                let is_priv = self.workspace.is_tab_private(container_id);
                let matcher = crate::text_matcher::CompiledTextMatcher::compile_search(&query);
                *self
                    .unified_feed_filters
                    .entry_or_default(container_id, is_priv) = (query, matcher);
                if let Some(wid) = self.workspace.window_containing_tab(container_id)
                    && let Some(win) = self.workspace.window(wid)
                {
                    let len = self
                        .collect_sorted_unified_feed_items(win.tab_tree(), container_id)
                        .len();
                    self.unified_feeds
                        .entry_or_default(container_id, is_priv)
                        .clamp_focus_index(len);
                }
                HostEffects::none()
            }
            ShellAction::ToggleUnifiedFeedFilterStub {
                container_id,
                item_key,
            } => {
                let is_priv = self.workspace.is_tab_private(container_id);
                self.unified_feeds
                    .entry_or_default(container_id, is_priv)
                    .toggle_filter_stub_expanded(item_key);
                HostEffects::none()
            }
        }
    }

    fn default_window_geometry(&self) -> WindowGeometry {
        WindowGeometry {
            width: self.settings.window_width.max(480.0),
            height: self.settings.window_height.max(360.0),
            sidebar_visible: true,
        }
    }

    fn active_plugin_for_tree<'a>(&self, tree: &'a TabTree<PluginRoute>) -> Option<&'a str> {
        let is_standalone = self.settings.profile().is_standalone;
        let act = tree.get_active_tab()?;
        match &act.kind {
            ShellTabKind::View(r) => {
                if r.plugin_id == SYSTEM_PLUGIN_ID {
                    return None;
                }
                self.router
                    .as_ref()
                    .is_plugin_enabled(&r.plugin_id, &self.settings, is_standalone)
                    .then_some(r.plugin_id.as_str())
            }
            ShellTabKind::Container => {
                if !matches!(
                    act.container_view_mode,
                    ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                ) {
                    return None;
                }
                self.homogeneous_container_plugin(tree, act.id)
                    .map(|(pid, _)| pid)
            }
            ShellTabKind::Blank => None,
        }
    }

    pub fn make_plugin_update_ctx(
        &self,
        window_override: Option<RuntimeWindowId>,
    ) -> PluginUpdateContext {
        let eff_wid = resolve_target_window(&self.workspace, window_override);
        let (active_tab, is_private, window_size) = eff_wid
            .and_then(|w| self.workspace.window(w))
            .map(|win| {
                let act = win.active_tab_id();
                let priv_flag = win.tab_tree().is_private_context(act);
                let sz = Size2D::new(win.geometry.width, win.geometry.height);
                (act, priv_flag, sz)
            })
            .unwrap_or((None, false, Size2D::new(1280.0, 840.0)));
        PluginUpdateContext {
            active_tab,
            is_private,
            current_window: eff_wid,
            window_size,
            modifiers: self.current_modifiers,
        }
    }

    fn open_settings_internal(&mut self, section: Option<&str>) -> HostEffects {
        if !self.can_open_settings_window() {
            return self.open_settings_tab_internal(None, section);
        }
        self.settings.mark_window_open(section);
        let mut fx = HostEffects::none();
        fx.open_settings_window = Some(self.settings.window_section().to_string());
        fx
    }

    fn open_settings_tab_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        section: Option<&str>,
    ) -> HostEffects {
        let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
            return HostEffects::none();
        };
        let active_id = self.workspace.window(wid).and_then(|w| w.active_tab_id());
        let target_route = PluginRoute::settings(section);
        let ws_fx = self.exec_nav_in_window(
            wid,
            active_id,
            NavAction::FocusOrOpen {
                route: target_route,
                title: "Settings".to_string(),
                focus: true,
            },
        );
        self.commit_workspace_effects(ws_fx)
    }

    fn should_update_matched_in_place(nav: &NavAction<PluginRoute>) -> bool {
        matches!(
            nav,
            NavAction::FocusOrOpen { route, .. }
                if route.is_settings() && route.settings_section().is_some()
        )
    }

    fn with_nav_focus(nav: NavAction<PluginRoute>, focus: bool) -> NavAction<PluginRoute> {
        match nav {
            NavAction::FocusOrOpen { route, title, .. } => {
                NavAction::FocusOrOpen { route, title, focus }
            }
            NavAction::OpenNew { route, title }
            | NavAction::ReplaceActive { route, title }
            | NavAction::OpenBackground { route, title } => {
                if focus {
                    NavAction::FocusOrOpen {
                        route,
                        title,
                        focus: true,
                    }
                } else {
                    NavAction::OpenBackground { route, title }
                }
            }
        }
    }

    fn exec_nav_in_window(
        &mut self,
        wid: RuntimeWindowId,
        source_tab: Option<TabId>,
        nav: NavAction<PluginRoute>,
    ) -> WorkspaceEffects<RuntimeWindowId, PluginRoute> {
        let update_matched = Self::should_update_matched_in_place(&nav);
        let router_ref = self.router.as_ref();
        self.workspace.navigate_in_window(
            wid,
            source_tab,
            nav,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
        )
    }

    fn exec_nav_workspace(
        &mut self,
        nav: NavAction<PluginRoute>,
        is_private: bool,
    ) -> WorkspaceEffects<RuntimeWindowId, PluginRoute> {
        if !self.capabilities.multi_window
            && let Some(wid) = self.workspace.focused_id()
        {
            let update_matched = Self::should_update_matched_in_place(&nav);
            let router_ref = self.router.as_ref();
            return self.workspace.navigate_in_window_with_privacy(
                wid,
                None,
                is_private,
                nav,
                |a, b| router_ref.routes_match(a, b),
                update_matched,
            );
        }
        let update_matched = Self::should_update_matched_in_place(&nav);
        let default_geom = self.default_window_geometry();
        let router_ref = self.router.as_ref();
        self.workspace.navigate_workspace(
            nav,
            is_private,
            default_geom,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
            RuntimeWindowId::unique,
        )
    }

    fn launch_or_record_external_url(&mut self, url: &str, fx: &mut HostEffects) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recorded_external_urls.push(trimmed.to_string());
        fx.launched_external_urls.push(trimmed.to_string());
        self.settings.launch_external_url(trimmed);
    }

    fn resolve_url_to_nav(
        &mut self,
        raw_url: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        allow_os_default_fallback: bool,
        fx: &mut HostEffects,
    ) -> Option<NavAction<PluginRoute>> {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() {
            return None;
        }
        let is_standalone = self.settings.profile().is_standalone;
        if let Some((parsed_nav, fetch_task)) = self.router.as_mut().parse_url(
            trimmed,
            active_route,
            is_private,
            &self.settings,
            is_standalone,
        ) {
            fx.plugin_tasks.extend(fetch_task);
            return Some(parsed_nav);
        }

        let has_explicit_fallback = self
            .settings
            .fallback_browser_command
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        if allow_os_default_fallback || has_explicit_fallback {
            self.launch_or_record_external_url(trimmed, fx);
            None
        } else {
            let unclaimed_route = PluginRoute::unclaimed(trimmed);
            let title = unclaimed_route.title.clone();
            Some(NavAction::FocusOrOpen {
                route: unclaimed_route,
                title,
                focus: true,
            })
        }
    }

    fn submit_window_url_internal(&mut self, wid: RuntimeWindowId) -> HostEffects {
        let mut fx = HostEffects::none();
        let raw = self
            .chrome
            .get(&wid)
            .map(|c| c.sidebar_url_input.trim().to_string())
            .unwrap_or_default();
        if raw.is_empty() {
            fx.focus_requests.push(ShellFocusRequest::Unfocus);
            return fx;
        }
        let Some((parent_id, is_priv, active_route)) = self.workspace.window(wid).map(|win| {
            let (target_parent, priv_ctx) = win.tab_tree().url_bar_nav_target();
            let act_r = win.active_tab().and_then(|n| n.kind.as_view().cloned());
            (target_parent, priv_ctx, act_r)
        }) else {
            return fx;
        };
        let Some(nav) =
            self.resolve_url_to_nav(&raw, active_route.as_ref(), is_priv, true, &mut fx)
        else {
            fx.focus_requests.push(ShellFocusRequest::Unfocus);
            return fx;
        };
        self.chrome.entry(wid).or_default().sidebar_url_input.clear();
        let update_matched = Self::should_update_matched_in_place(&nav);
        let router_ref = self.router.as_ref();
        let ws_fx = self.workspace.navigate_in_window_with_privacy(
            wid,
            parent_id,
            is_priv,
            nav,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
        );
        let had_activation = !ws_fx.activated_tabs.is_empty();
        fx.merge(self.commit_workspace_effects(ws_fx));
        if !had_activation && let Some(win) = self.workspace.window(wid) {
            self.chrome
                .entry(wid)
                .or_default()
                .sync_url_from_tree(win.tab_tree());
        }
        fx.focus_requests.push(ShellFocusRequest::Unfocus);
        fx
    }

    fn handle_cross_url_internal(&mut self, req: CrossUrlRequest) -> HostEffects {
        let mut fx = HostEffects::none();
        let trimmed = req.url.trim();
        if trimmed.is_empty() {
            return fx;
        }
        if req.mode == CrossUrlMode::ForceExternal {
            self.launch_or_record_external_url(trimmed, &mut fx);
            return fx;
        }
        let target_wid = req
            .source_tab
            .and_then(|tid| self.workspace.window_containing_tab(tid))
            .or_else(|| self.workspace.focused_id());
        let Some(wid) = target_wid else {
            return fx;
        };
        let force_priv = matches!(
            req.mode,
            CrossUrlMode::OpenPrivateChild | CrossUrlMode::OpenPrivateChildBackground
        );
        let Some((source_tab, is_priv, active_route)) = self.workspace.window(wid).map(|win| {
            let src = req.source_tab.or_else(|| win.active_tab_id());
            let priv_ctx = force_priv || win.tab_tree().is_private_context(src);
            let act_r = src
                .and_then(|tid| win.tab_tree().nodes.get(&tid))
                .and_then(|n| n.kind.as_view().cloned());
            (src, priv_ctx, act_r)
        }) else {
            return fx;
        };
        let Some(parsed_nav) =
            self.resolve_url_to_nav(trimmed, active_route.as_ref(), is_priv, true, &mut fx)
        else {
            return fx;
        };
        let (route, title) = match &parsed_nav {
            NavAction::OpenNew { route, title }
            | NavAction::OpenBackground { route, title }
            | NavAction::FocusOrOpen { route, title, .. }
            | NavAction::ReplaceActive { route, title } => (route.clone(), title.clone()),
        };
        let effective_nav = match req.mode {
            CrossUrlMode::OpenChildBackground | CrossUrlMode::OpenPrivateChildBackground => {
                NavAction::OpenBackground { route, title }
            }
            CrossUrlMode::OpenBackground => NavAction::FocusOrOpen {
                route,
                title,
                focus: false,
            },
            CrossUrlMode::ReplaceActive => NavAction::ReplaceActive { route, title },
            CrossUrlMode::OpenChild
            | CrossUrlMode::OpenPrivateChild
            | CrossUrlMode::ForceExternal => match parsed_nav {
                NavAction::FocusOrOpen { route, title, .. } => NavAction::FocusOrOpen {
                    route,
                    title,
                    focus: true,
                },
                other => other,
            },
        };
        let update_matched = Self::should_update_matched_in_place(&effective_nav);
        let router_ref = self.router.as_ref();
        let ws_fx = self.workspace.navigate_in_window_with_privacy(
            wid,
            source_tab,
            force_priv,
            effective_nav,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
        );
        fx.merge(self.commit_workspace_effects(ws_fx));
        fx
    }

    fn handle_external_open_internal(&mut self, req: ExternalOpenRequest) -> HostEffects {
        let mut fx = HostEffects::none();
        let mut ws_fx = WorkspaceEffects::default();
        let geom = self.default_window_geometry();
        let focus = !req.background;

        if self.capabilities.multi_window && (req.private_window || req.new_window) {
            let mut tree = if req.private_window {
                TabTree::new_private_window()
            } else {
                TabTree::new()
            };
            tree.bump_next_id(self.workspace.next_tab_id());
            if req.urls.is_empty() {
                if req.private_window || req.private_tab {
                    tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                } else {
                    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                }
            }
            let new_wid = RuntimeWindowId::unique();
            ws_fx.merge(self.workspace.open_window(new_wid, tree, geom, true));
            let want_priv = req.private_window || req.private_tab;
            for raw_url in &req.urls {
                if let Some(parsed_nav) =
                    self.resolve_url_to_nav(raw_url, None, want_priv, false, &mut fx)
                {
                    let nav = Self::with_nav_focus(parsed_nav, focus);
                    ws_fx.merge(self.exec_nav_in_window(new_wid, None, nav));
                }
            }
            fx.merge(self.commit_workspace_effects(ws_fx));
            return fx;
        }

        let want_private = req.private_window || req.private_tab;
        if req.urls.is_empty() {
            if !want_private
                && self.capabilities.multi_window
                && self
                    .workspace
                    .focused_window()
                    .is_some_and(|w| w.is_private_window())
            {
                if let Some(reg_wid) = self.workspace.window_ids().iter().rev().copied().find(|&w| {
                    self.workspace
                        .window(w)
                        .is_some_and(|win| !win.is_private_window())
                }) {
                    ws_fx.merge(self.workspace.focus_window(reg_wid));
                } else {
                    let mut tree = TabTree::new();
                    tree.bump_next_id(self.workspace.next_tab_id());
                    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                    let new_wid = RuntimeWindowId::unique();
                    ws_fx.merge(self.workspace.open_window(new_wid, tree, geom, true));
                }
            } else if let Some(wid) = self.workspace.focused_id()
                && (want_private || req.new_window)
            {
                ws_fx.merge(self.workspace.modify_tab(
                    wid,
                    TabModifyOp::AddBlankTab {
                        parent_id: None,
                        force_private: want_private,
                        select: focus,
                    },
                ));
            }
            fx.merge(self.commit_workspace_effects(ws_fx));
            return fx;
        }

        for raw_url in &req.urls {
            if let Some(parsed_nav) =
                self.resolve_url_to_nav(raw_url, None, want_private, false, &mut fx)
            {
                let nav = Self::with_nav_focus(parsed_nav, focus);
                ws_fx.merge(self.exec_nav_workspace(nav, want_private));
            }
        }
        fx.merge(self.commit_workspace_effects(ws_fx));
        fx
    }

    fn execute_shell_command_internal(
        &mut self,
        current_window: Option<RuntimeWindowId>,
        cmd: ShellCommand,
    ) -> HostEffects {
        let eff_wid = resolve_target_window(&self.workspace, current_window);
        let mut fx = HostEffects::none();

        match cmd {
            ShellCommand::CloseOverlay => return self.execute_close_overlay_internal(eff_wid, false),
            ShellCommand::OpenSettings => return self.open_settings_internal(None),
            ShellCommand::IncreaseUiScale => {
                self.settings.step_ui_scale(UI_SCALE_STEP);
            }
            ShellCommand::DecreaseUiScale => {
                self.settings.step_ui_scale(-UI_SCALE_STEP);
            }
            ShellCommand::ResetUiScale => {
                self.settings.reset_ui_scale();
            }
            ShellCommand::NewTab => {
                if let Some(wid) = eff_wid {
                    let (active_id, sibling_parent) = self
                        .workspace
                        .window(wid)
                        .map(|w| {
                            let aid = w.active_tab_id();
                            let pid = aid
                                .and_then(|id| w.tab_tree().nodes.get(&id))
                                .and_then(|n| n.parent_id);
                            (aid, pid)
                        })
                        .unwrap_or((None, None));
                    let mut ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    let add_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id: sibling_parent,
                            force_private: false,
                            select: true,
                        },
                    );
                    let new_id = add_fx.affected_tab;
                    ws_fx.merge(add_fx);
                    if let (Some(nid), Some(aid)) = (new_id, active_id) {
                        let _ = self.workspace.place_sibling_after(wid, nid, aid);
                    }
                    let ch = self.chrome.entry(wid).or_default();
                    ch.sidebar_url_input.clear();
                    ch.pending_focus_url = true;
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    fx.focus_requests
                        .push(ShellFocusRequest::SidebarUrlInput(wid));
                }
            }
            ShellCommand::NewContainer => {
                if let Some(wid) = eff_wid {
                    let (active_id, sibling_parent) = self
                        .workspace
                        .window(wid)
                        .map(|w| {
                            let aid = w.active_tab_id();
                            let pid = aid
                                .and_then(|id| w.tab_tree().nodes.get(&id))
                                .and_then(|n| n.parent_id);
                            (aid, pid)
                        })
                        .unwrap_or((None, None));
                    let mut ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    let add_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddContainer {
                            parent_id: sibling_parent,
                            title: "Container".to_string(),
                            select: true,
                        },
                    );
                    let new_id = add_fx.affected_tab;
                    if let Some(cid) = new_id {
                        let ch = self.chrome.entry(wid).or_default();
                        ch.renaming_tab = Some(cid);
                        ch.renaming_title = "Container".to_string();
                        ch.pending_focus_rename = true;
                    }
                    ws_fx.merge(add_fx);
                    if let (Some(cid), Some(aid)) = (new_id, active_id) {
                        let _ = self.workspace.place_sibling_after(wid, cid, aid);
                    }
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    fx.focus_requests
                        .push(ShellFocusRequest::TabRenameInput(wid));
                }
            }
            ShellCommand::NewPrivateTab => {
                if let Some(wid) = eff_wid {
                    let (active_id, sibling_parent) = self
                        .workspace
                        .window(wid)
                        .map(|w| {
                            let aid = w.active_tab_id();
                            let pid = aid
                                .and_then(|id| w.tab_tree().nodes.get(&id))
                                .and_then(|n| n.parent_id);
                            (aid, pid)
                        })
                        .unwrap_or((None, None));
                    let mut ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    let add_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id: sibling_parent,
                            force_private: true,
                            select: true,
                        },
                    );
                    let new_id = add_fx.affected_tab;
                    ws_fx.merge(add_fx);
                    if let (Some(nid), Some(aid)) = (new_id, active_id) {
                        let _ = self.workspace.place_sibling_after(wid, nid, aid);
                    }
                    let ch = self.chrome.entry(wid).or_default();
                    ch.sidebar_url_input.clear();
                    ch.pending_focus_url = true;
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    fx.focus_requests
                        .push(ShellFocusRequest::SidebarUrlInput(wid));
                }
            }
            ShellCommand::NewWindow => {
                if !self.capabilities.multi_window {
                    return self.execute_shell_command_internal(eff_wid, ShellCommand::NewTab);
                }
                let geom = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .map(|win| WindowGeometry {
                        width: win.geometry.width.max(480.0),
                        height: win.geometry.height.max(360.0),
                        sidebar_visible: true,
                    })
                    .unwrap_or_else(|| self.default_window_geometry());
                let mut tree = TabTree::new();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let new_wid = RuntimeWindowId::unique();
                let ws_fx = self.workspace.open_window(new_wid, tree, geom, true);
                fx.merge(self.commit_workspace_effects(ws_fx));
                self.chrome.entry(new_wid).or_default().pending_focus_url = true;
                fx.focus_requests
                    .push(ShellFocusRequest::SidebarUrlInput(new_wid));
            }
            ShellCommand::NewPrivateWindow => {
                if !self.capabilities.multi_window {
                    return self
                        .execute_shell_command_internal(eff_wid, ShellCommand::NewPrivateTab);
                }
                let geom = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .map(|win| WindowGeometry {
                        width: win.geometry.width.max(480.0),
                        height: win.geometry.height.max(360.0),
                        sidebar_visible: true,
                    })
                    .unwrap_or_else(|| self.default_window_geometry());
                let mut tree = TabTree::new_private_window();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let new_wid = RuntimeWindowId::unique();
                let ws_fx = self.workspace.open_window(new_wid, tree, geom, true);
                fx.merge(self.commit_workspace_effects(ws_fx));
                self.chrome.entry(new_wid).or_default().pending_focus_url = true;
                fx.focus_requests
                    .push(ShellFocusRequest::SidebarUrlInput(new_wid));
            }
            ShellCommand::MoveTabToNewWindow => {
                if self.capabilities.multi_window
                    && let Some(active_id) = eff_wid
                        .and_then(|w| self.workspace.window(w))
                        .and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .tear_off_subtree(active_id, RuntimeWindowId::unique);
                    if !ws_fx.opened_windows.is_empty() {
                        fx.merge(self.commit_workspace_effects(ws_fx));
                    }
                }
            }
            ShellCommand::CloseActiveTab => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.close_tab(active_id);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CloseChildTabs => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.close_child_tabs(active_id);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CloseSubtreeDeadTabs => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.close_subtree_dead_tabs(active_id);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CloseWindowDeadTabs => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.close_window_dead_tabs(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ReopenClosedTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.reopen_closed_tab(wid, None);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ReopenClosedWindow => {
                if self.capabilities.multi_window {
                    let ws_fx = self.workspace.reopen_closed_window(
                        eff_wid,
                        None,
                        RuntimeWindowId::unique,
                    );
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ClearClosedHistory => {
                let ws_fx = self
                    .workspace
                    .prune_closed_history(eff_wid, HistoryPruneOp::ClearAll);
                fx.merge(self.commit_workspace_effects(ws_fx));
            }
            ShellCommand::SelectNextTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextVisible));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SelectPrevTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevVisible));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchParentTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::Parent));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchChildTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::FirstChild));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchPrevSiblingTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevSibling));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchNextSiblingTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextSibling));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::MoveTabUp => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveUp(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::MoveTabDown => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveDown(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::IncreaseIndent => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::IncreaseIndent(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::DecreaseIndent => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::DecreaseIndent(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CollapseActiveTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::CollapseOrSelectParent);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ExpandActiveTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::ExpandOrSelectChild);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ToggleSidebar => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.toggle_sidebar(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::FocusUrlInput => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    self.chrome.entry(wid).or_default().pending_focus_url = true;
                    fx.focus_requests
                        .push(ShellFocusRequest::SidebarUrlInput(wid));
                }
            }
            ShellCommand::OpenSearch => {
                if let Some(wid) = eff_wid {
                    let is_settings_tab = self
                        .workspace
                        .window(wid)
                        .and_then(|w| w.active_tab())
                        .is_some_and(|t| matches!(&t.kind, ShellTabKind::View(r) if r.is_settings()));
                    if is_settings_tab {
                        fx.focus_requests
                            .push(ShellFocusRequest::SettingsSearchInput { is_window: false });
                    } else {
                        let ch = self.chrome.entry(wid).or_default();
                        ch.is_search_open = true;
                        ch.pending_focus_search = true;
                        fx.focus_requests
                            .push(ShellFocusRequest::BottomSearchInput(wid));
                    }
                }
            }
            ShellCommand::FindNext => return self.step_search_internal(eff_wid, true),
            ShellCommand::FindPrev => return self.step_search_internal(eff_wid, false),
            ShellCommand::RenameActiveTab => {
                if let Some(wid) = eff_wid
                    && let Some((tid, title)) = self
                        .workspace
                        .window(wid)
                        .and_then(|w| w.active_tab())
                        .map(|t| (t.id, t.title.clone()))
                {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.renaming_tab = Some(tid);
                    ch.renaming_title = title;
                    ch.pending_focus_rename = true;
                    fx.focus_requests
                        .push(ShellFocusRequest::TabRenameInput(wid));
                }
            }
            ShellCommand::NavigateBack => {
                if let Some(wid) = eff_wid
                    && let Some(active_id) =
                        self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::StepHistory {
                            tab_id: active_id,
                            direction: HistoryDirection::Back,
                        },
                    );
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::NavigateForward => {
                if let Some(wid) = eff_wid
                    && let Some(active_id) =
                        self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::StepHistory {
                            tab_id: active_id,
                            direction: HistoryDirection::Forward,
                        },
                    );
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
        }
        fx
    }

    fn execute_close_overlay_internal(
        &mut self,
        target_wid: Option<RuntimeWindowId>,
        is_input_focused: bool,
    ) -> HostEffects {
        if self.settings.has_pending_key_sequence() || !self.key_seq_state.pending.is_empty() {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            return HostEffects::none();
        }
        if let Some(wid) = target_wid
            && let Some(ch) = self.chrome.get_mut(&wid)
        {
            if ch.renaming_tab.is_some() {
                ch.renaming_tab = None;
                ch.renaming_title.clear();
                return HostEffects::none();
            }
            if ch.context_menu_tab.is_some() {
                ch.context_menu_tab = None;
                return HostEffects::none();
            }
            if ch.is_history_open {
                ch.is_history_open = false;
                return HostEffects::none();
            }
            if ch.is_search_open {
                return self.close_search_internal(wid);
            }
        }
        let is_settings_tab = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab())
            .is_some_and(|t| matches!(&t.kind, ShellTabKind::View(r) if r.is_settings()));
        if is_settings_tab && self.settings.handle_settings_escape(false) {
            let mut fx = HostEffects::none();
            if is_input_focused {
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
            }
            return fx;
        }
        if !is_settings_tab && self.settings.cancel_pending_reset() {
            return HostEffects::none();
        }

        let is_standalone = self.settings.profile().is_standalone;
        let active_tab = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab_id());

        if !is_input_focused {
            let is_focused_win = target_wid == self.workspace.focused_id();
            let target_tree = target_wid
                .and_then(|w| self.workspace.window(w).map(|win| win.tab_tree()))
                .or_else(|| self.workspace.focused_window().map(|w| w.tab_tree()));
            let can_detach = self.can_detach_panels();
            let mut candidates: Vec<LogicalPanelId> = self
                .dockable_panels
                .iter()
                .filter(|(id, st)| {
                    if !st.is_open || (st.is_detached && can_detach) {
                        return false;
                    }
                    let visible_here = if let Some(tid) = id.tab_id {
                        active_tab == Some(tid)
                    } else if let Some(ptid) = st.pinned_tab_id {
                        target_tree.is_some_and(|t| t.nodes.contains_key(&ptid))
                    } else {
                        is_focused_win
                    };
                    visible_here
                        && self.router.as_ref().is_plugin_panel_active(
                            &self.workspace,
                            &id.plugin_id,
                            &id.panel_key,
                            id.tab_id.or(st.pinned_tab_id).or(active_tab),
                            &self.media,
                            &self.settings,
                            is_standalone,
                        )
                })
                .map(|(id, _)| id.clone())
                .collect();
            candidates.sort_by(|a, b| {
                (&a.plugin_id, &a.panel_key, a.tab_id).cmp(&(&b.plugin_id, &b.panel_key, b.tab_id))
            });
            if let Some(panel_id) = candidates.pop() {
                return self.close_dockable_panel_internal(&panel_id, true);
            }
        }

        let ctx = self.make_plugin_update_ctx(target_wid);
        let active_pid = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                pid,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            )
        {
            let mut fx = HostEffects::none();
            fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                plugin_id: pid.clone(),
                ctx,
                scroll_intents: pout.scroll_intents.clone(),
            });
            fx.merge(self.apply_plugin_outcome_internal(Some(pid), pout));
            return fx;
        }
        let pids: Vec<&'static str> = self.router.as_ref().registered_ids();
        for reg_pid in pids {
            if active_pid.as_deref() == Some(reg_pid) {
                continue;
            }
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(reg_pid, &self.settings, is_standalone)
            {
                continue;
            }
            if let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                reg_pid,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            ) {
                let mut fx = HostEffects::none();
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: reg_pid.to_string(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(reg_pid), pout));
                return fx;
            }
        }
        let mut fx = HostEffects::none();
        fx.focus_requests.push(ShellFocusRequest::Unfocus);
        fx
    }

    fn docked_panel_plugin_ids_in_window(
        &self,
        wid: Option<RuntimeWindowId>,
        exclude_pid: Option<&str>,
    ) -> Vec<String> {
        let Some(target_wid) = wid else {
            return Vec::new();
        };
        let Some(win) = self.workspace.window(target_wid) else {
            return Vec::new();
        };
        let tree = win.tab_tree();
        let active_tab = win.active_tab_id();
        let is_focused_win = self.workspace.focused_id() == Some(target_wid);
        let can_detach = self.can_detach_panels();
        let is_standalone = self.settings.profile().is_standalone;

        let mut pids: Vec<String> = Vec::new();
        for (id, st) in &self.dockable_panels {
            if !st.is_open || (st.is_detached && can_detach) {
                continue;
            }
            if exclude_pid == Some(id.plugin_id.as_str()) || pids.iter().any(|p| p == &id.plugin_id)
            {
                continue;
            }
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(&id.plugin_id, &self.settings, is_standalone)
            {
                continue;
            }
            let visible_here = if let Some(tid) = id.tab_id {
                active_tab == Some(tid)
            } else if let Some(ptid) = st.pinned_tab_id {
                tree.nodes.contains_key(&ptid)
            } else {
                is_focused_win
            };
            if visible_here
                && self.router.as_ref().is_plugin_panel_active(
                    &self.workspace,
                    &id.plugin_id,
                    &id.panel_key,
                    id.tab_id.or(st.pinned_tab_id).or(active_tab),
                    &self.media,
                    &self.settings,
                    is_standalone,
                )
            {
                pids.push(id.plugin_id.clone());
            }
        }
        pids.sort();
        pids
    }

    fn docked_open_panels_in_window(
        &self,
        wid: Option<RuntimeWindowId>,
        active_pid: Option<&str>,
    ) -> Vec<(String, String)> {
        let Some(target_wid) = wid else {
            return Vec::new();
        };
        let Some(win) = self.workspace.window(target_wid) else {
            return Vec::new();
        };
        let tree = win.tab_tree();
        let active_tab = win.active_tab_id();
        let is_focused_win = self.workspace.focused_id() == Some(target_wid);
        let can_detach = self.can_detach_panels();
        let is_standalone = self.settings.profile().is_standalone;

        let mut pairs: Vec<(String, String)> = Vec::new();
        for (id, st) in &self.dockable_panels {
            if !st.is_open || (st.is_detached && can_detach) {
                continue;
            }
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(&id.plugin_id, &self.settings, is_standalone)
            {
                continue;
            }
            let visible_here = if let Some(tid) = id.tab_id {
                active_tab == Some(tid)
            } else if let Some(ptid) = st.pinned_tab_id {
                tree.nodes.contains_key(&ptid)
            } else {
                is_focused_win
            };
            if visible_here
                && self.router.as_ref().is_plugin_panel_active(
                    &self.workspace,
                    &id.plugin_id,
                    &id.panel_key,
                    id.tab_id.or(st.pinned_tab_id).or(active_tab),
                    &self.media,
                    &self.settings,
                    is_standalone,
                )
            {
                let pair = (id.plugin_id.clone(), id.panel_key.clone());
                if !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
        }
        pairs.sort_by(|a, b| {
            let a_active = active_pid == Some(a.0.as_str());
            let b_active = active_pid == Some(b.0.as_str());
            b_active
                .cmp(&a_active)
                .then_with(|| a.0.cmp(&b.0))
                .then_with(|| a.1.cmp(&b.1))
        });
        pairs
    }

    fn handle_key_pressed_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        self.current_modifiers = input.modifiers();

        if let Some(wid) = window_id
            && self.workspace.contains_window(wid)
            && self.workspace.focused_id() != Some(wid)
        {
            let ws_fx = self.workspace.focus_window(wid);
            fx.merge(self.commit_workspace_effects(ws_fx));
        }

        if self.settings.is_recording_keybind() {
            let sout = self
                .settings
                .handle_recording_key_input(input, &mut self.router);
            fx.merge(self.apply_settings_outcome_internal(sout));
            fx.key_consumed = true;
            return fx;
        }

        let eff_wid = resolve_target_window(&self.workspace, window_id);
        let is_settings_tab = eff_wid
            .and_then(|w| self.workspace.window(w))
            .and_then(|w| w.active_tab())
            .is_some_and(|t| matches!(&t.kind, ShellTabKind::View(r) if r.is_settings()));
        let is_f = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("f"))
            || input.code == DomainKeyCode::KeyF;
        if is_settings_tab && (input.ctrl || input.command) && !input.alt && !input.shift && is_f {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            fx.focus_requests
                .push(ShellFocusRequest::SettingsSearchInput { is_window: false });
            fx.key_consumed = true;
            return fx;
        }
        let ctx = self.make_plugin_update_ctx(eff_wid);

        let active_pid = eff_wid
            .and_then(|w| self.workspace.window(w))
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string);
        let open_panel_pids = self.docked_panel_plugin_ids_in_window(eff_wid, active_pid.as_deref());
        let custom_control_focused = active_pid.as_deref().is_some_and(|pid| {
            self.router.as_ref().has_focused_custom_control(
                &self.workspace,
                pid,
                ctx.active_tab,
                &self.media,
            )
        }) || open_panel_pids.iter().any(|pid| {
            self.router.as_ref().has_focused_custom_control(
                &self.workspace,
                pid,
                ctx.active_tab,
                &self.media,
            )
        });

        // Stage 1: Global ShellCommand evaluation (evaluated BEFORE plugin RawKeyPress)
        let (had_shell_prefix, shell_match) = self
            .settings
            .match_shell_input(&input, is_input_focused || custom_control_focused);
        match shell_match {
            SequenceMatchOutcome::Matched(cmd) => {
                if matches!(cmd, ShellCommand::CloseOverlay) {
                    if had_shell_prefix || !self.key_seq_state.pending.is_empty() {
                        self.settings.clear_key_sequence();
                        self.key_seq_state.clear();
                        fx.key_consumed = true;
                        return fx;
                    }
                    self.settings.clear_key_sequence();
                    self.key_seq_state.clear();
                    fx.merge(self.execute_close_overlay_internal(
                        eff_wid,
                        is_input_focused || custom_control_focused,
                    ));
                } else {
                    self.settings.clear_key_sequence();
                    self.key_seq_state.clear();
                    fx.merge(self.execute_shell_command_internal(eff_wid, cmd));
                }
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::PendingPrefix => {
                self.key_seq_state.clear();
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::None => {}
        }

        // Stage 2: Modal / Composer RawKeyPress arbitration
        if let Some(ref pid) = active_pid
            && let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                pid,
                ctx,
                &mut self.media,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            )
        {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                plugin_id: pid.clone(),
                ctx,
                scroll_intents: pout.scroll_intents.clone(),
            });
            fx.merge(self.apply_plugin_outcome_internal(Some(pid), pout));
            fx.key_consumed = true;
            return fx;
        }

        for panel_pid in &open_panel_pids {
            if let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                panel_pid,
                ctx,
                &mut self.media,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            ) {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: panel_pid.clone(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(panel_pid), pout));
                fx.key_consumed = true;
                return fx;
            }
        }

        let has_modal = eff_wid.and_then(|w| self.chrome.get(&w)).is_some_and(|c| {
            c.renaming_tab.is_some() || c.context_menu_tab.is_some() || c.is_history_open
        });

        #[derive(Clone)]
        enum DispatchStage {
            PanelSpecific { plugin_id: String, panel_key: String },
            SharedAnyPanel { plugin_id: String },
            UnifiedFeed { container_id: TabId },
            PluginTab { plugin_id: String },
            SharedStreamTab { plugin_id: String },
        }

        impl DispatchStage {
            fn sequence_scope(&self) -> KeySequenceScope {
                match self {
                    Self::PanelSpecific {
                        plugin_id,
                        panel_key,
                    } => KeySequenceScope::PluginPanel {
                        plugin_id: plugin_id.clone(),
                        panel_key: panel_key.clone(),
                        detached: false,
                    },
                    Self::SharedAnyPanel { .. } => KeySequenceScope::SharedPanel,
                    Self::UnifiedFeed { .. } => KeySequenceScope::UnifiedFeed,
                    Self::PluginTab { plugin_id } => KeySequenceScope::PluginTab(plugin_id.clone()),
                    Self::SharedStreamTab { .. } => KeySequenceScope::SharedStream,
                }
            }
        }

        let mut stages: Vec<DispatchStage> = Vec::new();
        let open_panels = self.docked_open_panels_in_window(eff_wid, active_pid.as_deref());
        // Stage 3: Open DockablePanel PanelKeybinds (`Panel(panel_key)` then `AnyOpenPanel`)
        for (panel_pid, panel_key) in &open_panels {
            stages.push(DispatchStage::PanelSpecific {
                plugin_id: panel_pid.clone(),
                panel_key: panel_key.clone(),
            });
        }
        if let Some((shared_panel_pid, _)) = open_panels.iter().find(|(pid, _)| {
            self.router
                .as_ref()
                .plugin_supports_shared_stream_keybinds(pid)
        }) {
            stages.push(DispatchStage::SharedAnyPanel {
                plugin_id: shared_panel_pid.clone(),
            });
        }
        // Stage 4: Active Tab Surface (`UnifiedFeed` OR active plugin `Tab` -> `SharedKeybind` `Tab`)
        if active_pid.is_none()
            && !has_modal
            && let Some(cid) = self.active_unified_feed_container(eff_wid)
        {
            stages.push(DispatchStage::UnifiedFeed { container_id: cid });
        } else if let Some(ref pid) = active_pid {
            stages.push(DispatchStage::PluginTab {
                plugin_id: pid.clone(),
            });
            if self
                .router
                .as_ref()
                .plugin_supports_shared_stream_keybinds(pid)
            {
                stages.push(DispatchStage::SharedStreamTab {
                    plugin_id: pid.clone(),
                });
            }
        }

        let eval_stage = |this: &Self,
                          stage: &DispatchStage,
                          seq_state: &mut KeySequenceState|
         -> SequenceMatchOutcome {
            let scope = stage.sequence_scope();
            match stage {
                DispatchStage::PanelSpecific {
                    plugin_id,
                    panel_key,
                } => this
                    .router
                    .as_ref()
                    .compiled_panel_keybinds_for(plugin_id, panel_key)
                    .map_or(SequenceMatchOutcome::None, |c| {
                        c.match_input_scoped(&scope, &input, is_input_focused, seq_state)
                    }),
                DispatchStage::SharedAnyPanel { .. } => this
                    .settings
                    .compiled_shared_panel_keybinds()
                    .match_input_scoped(&scope, &input, is_input_focused, seq_state),
                DispatchStage::UnifiedFeed { .. } | DispatchStage::SharedStreamTab { .. } => this
                    .settings
                    .compiled_stream_keybinds()
                    .match_input_scoped(&scope, &input, is_input_focused, seq_state),
                DispatchStage::PluginTab { plugin_id } => this
                    .router
                    .as_ref()
                    .compiled_tab_keybinds_for(plugin_id)
                    .map_or(SequenceMatchOutcome::None, |c| {
                        c.match_input_scoped(&scope, &input, is_input_focused, seq_state)
                    }),
            }
        };

        let execute_matched = |this: &mut Self, stage: &DispatchStage, action_id: String| -> HostEffects {
            match stage {
                DispatchStage::UnifiedFeed { container_id } => {
                    this.handle_unified_feed_stream_action_internal(*container_id, &action_id)
                }
                DispatchStage::SharedAnyPanel { plugin_id }
                | DispatchStage::SharedStreamTab { plugin_id }
                    if matches!(
                        action_id.as_str(),
                        STREAM_ACTION_SCREENSHOT_SELECTED
                            | STREAM_ACTION_SCREENSHOT_STREAM
                            | STREAM_ACTION_SCREENSHOT_SAVE_AS
                    ) =>
                {
                    let Some(tid) = ctx.active_tab else {
                        return HostEffects::none();
                    };
                    match action_id.as_str() {
                        STREAM_ACTION_SCREENSHOT_SELECTED => this.start_tab_screenshot_internal(
                            tid,
                            ScreenshotCaptureScope::SelectedOrFocused,
                            None,
                            Some(plugin_id),
                        ),
                        STREAM_ACTION_SCREENSHOT_STREAM => this.start_tab_screenshot_internal(
                            tid,
                            ScreenshotCaptureScope::FullStream,
                            None,
                            Some(plugin_id),
                        ),
                        STREAM_ACTION_SCREENSHOT_SAVE_AS => {
                            this.start_save_screenshot_as_internal(tid, Some(plugin_id))
                        }
                        _ => HostEffects::none(),
                    }
                }
                DispatchStage::PanelSpecific { plugin_id, .. }
                | DispatchStage::SharedAnyPanel { plugin_id }
                | DispatchStage::PluginTab { plugin_id }
                | DispatchStage::SharedStreamTab { plugin_id } => this
                    .dispatch_plugin_event_and_record(
                        plugin_id,
                        ctx,
                        PluginEvent::KeybindAction(action_id),
                    ),
            }
        };

        // Continue any active multi-chord prefix in its originating stage first
        if !self.key_seq_state.pending.is_empty() {
            let pending_scope = self.key_seq_state.scope.clone();
            if let Some(pending_stage) = stages
                .iter()
                .find(|s| Some(s.sequence_scope()) == pending_scope)
                .cloned()
            {
                let mut seq_copy = self.key_seq_state.clone();
                let outcome = eval_stage(self, &pending_stage, &mut seq_copy);
                self.key_seq_state = seq_copy;
                match outcome {
                    SequenceMatchOutcome::Matched(action_id) => {
                        self.key_seq_state.clear();
                        fx.merge(execute_matched(self, &pending_stage, action_id));
                        fx.key_consumed = true;
                        return fx;
                    }
                    SequenceMatchOutcome::PendingPrefix => {
                        fx.key_consumed = true;
                        return fx;
                    }
                    SequenceMatchOutcome::None => {
                        self.key_seq_state.clear();
                    }
                }
            } else {
                self.key_seq_state.clear();
            }
        }

        for stage in &stages {
            let mut local_seq = KeySequenceState::default();
            match eval_stage(self, stage, &mut local_seq) {
                SequenceMatchOutcome::Matched(action_id) => {
                    self.key_seq_state.clear();
                    fx.merge(execute_matched(self, stage, action_id));
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::PendingPrefix => {
                    self.key_seq_state = local_seq;
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::None => {}
            }
        }

        if stages.is_empty() {
            self.key_seq_state.clear();
        }

        fx
    }

    fn handle_detached_panel_key_internal(
        &mut self,
        panel_id: LogicalPanelId,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        self.current_modifiers = input.modifiers();

        if self.settings.is_recording_keybind() {
            let sout = self
                .settings
                .handle_recording_key_input(input, &mut self.router);
            fx.merge(self.apply_settings_outcome_internal(sout));
            fx.key_consumed = true;
            return fx;
        }

        let is_w = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("w"))
            || input.code == DomainKeyCode::KeyW;
        if (input.ctrl || input.command) && !input.alt && !input.shift && is_w {
            let mut close_fx = self.close_dockable_panel_internal(&panel_id, true);
            close_fx.key_consumed = true;
            return close_fx;
        }

        if !self.router.as_ref().is_plugin_enabled(
            &panel_id.plugin_id,
            &self.settings,
            self.settings.profile().is_standalone,
        ) {
            return fx;
        }

        let target_tab = panel_id
            .tab_id
            .or_else(|| {
                self.dockable_panels
                    .get(&panel_id)
                    .and_then(|s| s.pinned_tab_id)
            })
            .or_else(|| {
                self.workspace
                    .focused_window()
                    .and_then(|w| w.active_tab_id())
            });
        let owner_wid = target_tab.and_then(|tid| self.workspace.window_containing_tab(tid));
        let mut ctx = self.make_plugin_update_ctx(owner_wid);
        if let Some(tid) = target_tab {
            ctx.active_tab = Some(tid);
        }
        ctx.is_private = self.is_panel_private(&panel_id);

        if let Some(pout) = self.router.as_mut().dispatch_input(
            &self.workspace,
            &panel_id.plugin_id,
            ctx,
            &mut self.media,
            PluginInputEvent::RawKeyPress {
                input: input.clone(),
                is_input_focused,
            },
        ) {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                plugin_id: panel_id.plugin_id.clone(),
                ctx,
                scroll_intents: pout.scroll_intents.clone(),
            });
            fx.merge(self.apply_plugin_outcome_internal(Some(&panel_id.plugin_id), pout));
            fx.key_consumed = true;
            return fx;
        }

        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let (_, shell_match) = self.settings.match_shell_input(&input, is_input_focused);
        self.settings.clear_key_sequence();
        match shell_match {
            SequenceMatchOutcome::Matched(ShellCommand::IncreaseUiScale) => {
                self.key_seq_state.clear();
                self.settings.step_ui_scale(UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::DecreaseUiScale) => {
                self.key_seq_state.clear();
                self.settings.step_ui_scale(-UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::ResetUiScale) => {
                self.key_seq_state.clear();
                self.settings.reset_ui_scale();
                fx.key_consumed = true;
                return fx;
            }
            _ => {}
        }

        let is_close_overlay = is_plain_escape
            || matches!(
                shell_match,
                SequenceMatchOutcome::Matched(ShellCommand::CloseOverlay)
            );
        if is_close_overlay {
            if !self.key_seq_state.pending.is_empty() {
                self.key_seq_state.clear();
                fx.key_consumed = true;
                return fx;
            }
            if let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                &panel_id.plugin_id,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            ) {
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: panel_id.plugin_id.clone(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(&panel_id.plugin_id), pout));
                fx.key_consumed = true;
                return fx;
            }
            if is_input_focused {
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
                fx.key_consumed = true;
                return fx;
            }
            let mut close_fx = self.close_dockable_panel_internal(&panel_id, true);
            close_fx.key_consumed = true;
            return close_fx;
        }

        let panel_scope = KeySequenceScope::PluginPanel {
            plugin_id: panel_id.plugin_id.clone(),
            panel_key: panel_id.panel_key.clone(),
            detached: true,
        };
        let detached_panel_compiled = self
            .router
            .as_ref()
            .compiled_panel_keybinds_for(&panel_id.plugin_id, &panel_id.panel_key);
        if let Some(compiled) = detached_panel_compiled {
            let mut local_seq = if self.key_seq_state.matches_scope(&panel_scope) {
                self.key_seq_state.clone()
            } else {
                KeySequenceState::default()
            };
            match compiled.match_input_scoped(&panel_scope, &input, is_input_focused, &mut local_seq) {
                SequenceMatchOutcome::Matched(action_id) => {
                    self.key_seq_state.clear();
                    fx.merge(self.dispatch_plugin_event_and_record(
                        &panel_id.plugin_id,
                        ctx,
                        PluginEvent::KeybindAction(action_id),
                    ));
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::PendingPrefix => {
                    self.key_seq_state = local_seq;
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::None => {
                    if self.key_seq_state.matches_scope(&panel_scope) {
                        self.key_seq_state.clear();
                    }
                }
            }
        }

        if self
            .router
            .as_ref()
            .plugin_supports_shared_stream_keybinds(&panel_id.plugin_id)
        {
            let shared_scope = KeySequenceScope::DetachedSharedPanel(panel_id.plugin_id.clone());
            let mut local_seq = if self.key_seq_state.matches_scope(&shared_scope) {
                self.key_seq_state.clone()
            } else {
                KeySequenceState::default()
            };
            match self.settings.compiled_shared_panel_keybinds().match_input_scoped(
                &shared_scope,
                &input,
                is_input_focused,
                &mut local_seq,
            ) {
                SequenceMatchOutcome::Matched(action_id) => {
                    self.key_seq_state.clear();
                    fx.merge(self.dispatch_plugin_event_and_record(
                        &panel_id.plugin_id,
                        ctx,
                        PluginEvent::KeybindAction(action_id),
                    ));
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::PendingPrefix => {
                    self.key_seq_state = local_seq;
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::None => {
                    if self.key_seq_state.matches_scope(&shared_scope) {
                        self.key_seq_state.clear();
                    }
                }
            }
        }

        fx
    }

    fn handle_settings_window_key_internal(
        &mut self,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        self.current_modifiers = input.modifiers();
        if self.settings.is_recording_keybind() {
            let sout = self
                .settings
                .handle_recording_key_input(input, &mut self.router);
            fx.merge(self.apply_settings_outcome_internal(sout));
            fx.key_consumed = true;
            return fx;
        }
        let is_w = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("w"))
            || input.code == DomainKeyCode::KeyW;
        if (input.ctrl || input.command) && !input.alt && !input.shift && is_w {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            self.settings.mark_window_closed();
            fx.close_settings_window = true;
            fx.key_consumed = true;
            return fx;
        }
        let is_tab = input.code == DomainKeyCode::Tab
            || matches!(input.key, DomainKey::Named(DomainNamedKey::Tab));
        let is_page_down = input.code == DomainKeyCode::PageDown
            || matches!(input.key, DomainKey::Named(DomainNamedKey::PageDown));
        let is_page_up = input.code == DomainKeyCode::PageUp
            || matches!(input.key, DomainKey::Named(DomainNamedKey::PageUp));
        if input.ctrl && !input.alt && !input.command && (is_tab || is_page_down || is_page_up) {
            if (is_page_down || is_page_up) && input.shift {
                // Shift+PageUp/PageDown is not a section-cycle chord.
            } else {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                let forward = if is_page_up {
                    false
                } else if is_page_down {
                    true
                } else {
                    !input.shift
                };
                self.settings.cycle_window_section(forward, &self.router);
                fx.key_consumed = true;
                return fx;
            }
        }
        let is_f = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("f"))
            || input.code == DomainKeyCode::KeyF;
        let is_slash = matches!(&input.key, DomainKey::Character(s) if s == "/")
            || input.code == DomainKeyCode::Slash;
        if ((input.ctrl || input.command) && !input.alt && !input.shift && is_f)
            || (!is_input_focused
                && !input.ctrl
                && !input.alt
                && !input.shift
                && !input.command
                && is_slash)
        {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            fx.focus_requests
                .push(ShellFocusRequest::SettingsSearchInput { is_window: true });
            fx.key_consumed = true;
            return fx;
        }
        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let (_, shell_match) = self.settings.match_shell_input(&input, is_input_focused);
        self.settings.clear_key_sequence();
        self.key_seq_state.clear();
        match shell_match {
            SequenceMatchOutcome::Matched(ShellCommand::IncreaseUiScale) => {
                self.settings.step_ui_scale(UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::DecreaseUiScale) => {
                self.settings.step_ui_scale(-UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::ResetUiScale) => {
                self.settings.reset_ui_scale();
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::OpenSearch) => {
                fx.focus_requests
                    .push(ShellFocusRequest::SettingsSearchInput { is_window: true });
                fx.key_consumed = true;
                return fx;
            }
            _ => {}
        }
        if is_plain_escape
            || matches!(
                shell_match,
                SequenceMatchOutcome::Matched(ShellCommand::CloseOverlay)
            )
        {
            if self.settings.handle_settings_escape(true) {
                if is_input_focused {
                    fx.focus_requests.push(ShellFocusRequest::Unfocus);
                }
                fx.key_consumed = true;
                return fx;
            }
            if is_input_focused {
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
            } else {
                self.settings.mark_window_closed();
                fx.close_settings_window = true;
            }
            fx.key_consumed = true;
        }
        fx
    }

    fn commit_workspace_effects(
        &mut self,
        ws_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        for wid in &ws_fx.closed_windows {
            self.chrome.remove(wid);
            self.sidebar_widths.remove(wid);
            self.media.remove_surface_pass(wid.as_u64());
            fx.closed_windows.push(*wid);
        }
        for (wid, geom) in &ws_fx.opened_windows {
            if let Some(win) = self.workspace.window(*wid) {
                self.chrome
                    .insert(*wid, RuntimeWindowChrome::for_tree(win.tab_tree()));
                self.sidebar_widths
                    .insert(*wid, self.settings.sidebar_width);
            }
            fx.opened_windows.push((*wid, *geom));
        }
        if ws_fx.focused_window.is_some() {
            fx.focused_window = ws_fx.focused_window;
        }
        if ws_fx.matched_existing_tab.is_some() {
            fx.matched_existing_tab = ws_fx.matched_existing_tab;
        }
        for (tid, maybe_route, is_priv) in &ws_fx.stashed_tabs {
            self.search_states.remove(tid);
            if *is_priv {
                let in_closed_private_window = self
                    .workspace
                    .private_closed_windows()
                    .iter()
                    .any(|entry| entry.window.nodes.contains_key(tid));
                if in_closed_private_window {
                    self.unified_feeds.stash_tab(*tid, true);
                    self.unified_feed_filters.stash_tab(*tid, true);
                    self.folder_overview_scrolls.stash_tab(*tid, true);
                } else {
                    self.unified_feeds.remove(*tid);
                    self.unified_feed_filters.remove(*tid);
                    self.folder_overview_scrolls.remove(*tid);
                    let purged = self.media.purge_tab_ephemeral(*tid);
                    fx.purged_private_media_keys.extend(purged);
                }
            } else {
                self.unified_feeds.stash_tab(*tid, false);
                self.unified_feed_filters.stash_tab(*tid, false);
                self.folder_overview_scrolls.stash_tab(*tid, false);
                let purged_origs = self.media.purge_tab_ephemeral_originals(*tid);
                fx.purged_private_media_keys.extend(purged_origs);
            }
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
            if *is_priv {
                self.sandbox_clipboard = None;
            }
            if let Some(r) = maybe_route {
                let eff_priv =
                    *is_priv || self.router.as_ref().is_tab_private_in(&r.plugin_id, *tid);
                fx.view_events.push(ViewLifecycleStep::TabStashed {
                    plugin_id: Some(r.plugin_id.clone()),
                    tab_id: *tid,
                    is_private: eff_priv,
                });
                if *is_priv {
                    fx.view_events
                        .push(ViewLifecycleStep::NotifyPrivateTabClosed {
                            except_plugin_id: r.plugin_id.clone(),
                            tab_id: *tid,
                        });
                }
            } else {
                let eff_priv = *is_priv || self.router.as_ref().is_tab_private_any(*tid);
                fx.view_events.push(ViewLifecycleStep::TabStashed {
                    plugin_id: None,
                    tab_id: *tid,
                    is_private: eff_priv,
                });
            }
        }
        for tid in &ws_fx.discarded_tabs {
            self.search_states.remove(tid);
            self.tab_screenshot_statuses.remove(tid);
            self.latest_toast_screenshot_seq.remove(tid);
            self.unified_feeds.remove(*tid);
            self.unified_feed_filters.remove(*tid);
            self.folder_overview_scrolls.remove(*tid);
            let purged = self.media.purge_tab_ephemeral(*tid);
            fx.purged_private_media_keys.extend(purged);
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
            fx.view_events.push(ViewLifecycleStep::TabClosed {
                except_plugin_id: None,
                tab_id: *tid,
            });
        }
        for (wid, tid, _, is_priv) in &ws_fx.restored_tabs {
            if self
                .workspace
                .window(*wid)
                .and_then(|w| w.tab_tree().nodes.get(tid))
                .is_some_and(|n| n.is_container())
            {
                let _ = self.unified_feeds.restore_tab(*tid, *is_priv);
                let _ = self.unified_feed_filters.restore_tab(*tid, *is_priv);
                let _ = self.folder_overview_scrolls.restore_tab(*tid, *is_priv);
            }
        }
        for wid in self.workspace.window_ids().to_vec() {
            if let Some(win) = self.workspace.window(wid) {
                let tree = win.tab_tree();
                for (&tid, node) in &tree.nodes {
                    if node.is_container() {
                        let is_priv = tree.is_private_window || node.is_private;
                        let _ = self.unified_feeds.activate_or_open(tid, is_priv, false);
                        let _ = self.unified_feed_filters.restore_tab(tid, is_priv);
                        let _ = self.folder_overview_scrolls.restore_tab(tid, is_priv);
                    }
                }
            }
        }
        for (_, tid, route, _) in &ws_fx.background_opened_tabs {
            fx.view_events.push(ViewLifecycleStep::TabClosed {
                except_plugin_id: Some(route.plugin_id.clone()),
                tab_id: *tid,
            });
        }
        for (wid, tid, kind, _) in &ws_fx.activated_tabs {
            let keep_pid = match kind {
                ShellTabKind::View(r) => Some(r.plugin_id.clone()),
                ShellTabKind::Container => self
                    .workspace
                    .window(*wid)
                    .and_then(|win| self.homogeneous_container_plugin(win.tab_tree(), *tid))
                    .map(|(pid, _)| pid.to_string()),
                ShellTabKind::Blank => None,
            };
            fx.view_events.push(ViewLifecycleStep::TabClosed {
                except_plugin_id: keep_pid,
                tab_id: *tid,
            });
        }
        let live_tab_ids = self.workspace.all_live_tab_ids();
        let retained = self.workspace.retained_closed_tab_ids();
        for tid in self.unified_feeds.live_ids() {
            if !live_tab_ids.contains(&tid) {
                if retained.contains(&tid) {
                    let in_priv_win = self
                        .workspace
                        .private_closed_windows()
                        .iter()
                        .any(|entry| entry.window.nodes.contains_key(&tid));
                    self.unified_feeds.stash_tab(tid, in_priv_win);
                } else {
                    self.unified_feeds.remove(tid);
                }
            }
        }
        for tid in self.folder_overview_scrolls.live_ids() {
            if !live_tab_ids.contains(&tid) {
                if retained.contains(&tid) {
                    let in_priv_win = self
                        .workspace
                        .private_closed_windows()
                        .iter()
                        .any(|entry| entry.window.nodes.contains_key(&tid));
                    self.folder_overview_scrolls.stash_tab(tid, in_priv_win);
                } else {
                    self.folder_overview_scrolls.remove(tid);
                }
            }
        }
        for tid in self.unified_feed_filters.live_ids() {
            if !live_tab_ids.contains(&tid) {
                if retained.contains(&tid) {
                    let in_priv_win = self
                        .workspace
                        .private_closed_windows()
                        .iter()
                        .any(|entry| entry.window.nodes.contains_key(&tid));
                    self.unified_feed_filters.stash_tab(tid, in_priv_win);
                } else {
                    self.unified_feed_filters.remove(tid);
                }
            }
        }
        if ws_fx.closed_history_changed
            || !ws_fx.stashed_tabs.is_empty()
            || !ws_fx.discarded_tabs.is_empty()
        {
            self.unified_feeds.prune_closed(&retained);
            self.unified_feed_filters.prune_closed(&retained);
            self.folder_overview_scrolls.prune_closed(&retained);
            let mut keep_ephemeral_tabs = live_tab_ids.clone();
            keep_ephemeral_tabs.extend(retained.iter().copied());
            let pruned_ephem = self.media.prune_closed_ephemeral_tabs(&keep_ephemeral_tabs);
            fx.purged_private_media_keys.extend(pruned_ephem);
            fx.view_events.push(ViewLifecycleStep::PruneClosed);
        }
        let closed_any_private_tab = ws_fx.stashed_tabs.iter().any(|(_, _, is_priv)| *is_priv);
        let no_private_left =
            ws_fx.all_private_closed || (closed_any_private_tab && !self.workspace.has_any_private_context());
        if no_private_left {
            self.private_screenshot_epoch.fetch_add(1, Ordering::AcqRel);
            if self.clipboard_holds_private_screenshot {
                self.clipboard_holds_private_screenshot = false;
                fx.clear_private_clipboard = true;
            }
        }
        if ws_fx.all_private_closed {
            self.sandbox_clipboard = None;
            self.unified_feeds.purge_all_private();
            self.unified_feed_filters.purge_all_private();
            self.folder_overview_scrolls.purge_all_private();
            let purged = self.media.clear_private();
            fx.purged_private_media_keys.extend(purged);
            fx.view_events.push(ViewLifecycleStep::PurgeAllPrivate);
        }
        for (wid, _, _, _) in &ws_fx.activated_tabs {
            if let Some(win) = self.workspace.window(*wid) {
                self.chrome
                    .entry(*wid)
                    .or_default()
                    .sync_url_from_tree(win.tab_tree());
            }
        }
        self.sync_media_active_tabs();
        if let Some(affected) = ws_fx.affected_tab
            && let Some(wid) = self.workspace.window_containing_tab(affected)
            && let Some(win) = self.workspace.window(wid)
            && win.active_tab_id() == Some(affected)
            && win.active_tab().is_some_and(|n| n.kind.is_blank())
        {
            self.chrome
                .entry(wid)
                .or_default()
                .sync_url_from_tree(win.tab_tree());
        }

        fx.merge(self.sync_dockable_panel_pins(ws_fx.all_private_closed));

        let is_standalone = self.settings.profile().is_standalone;
        let custom = &self.custom_container_plugins;
        let steps = self
            .router
            .as_mut()
            .reconcile_detailed_with_container_filter(
                &self.workspace,
                &ws_fx,
                self.current_modifiers,
                &mut self.media,
                &self.settings,
                is_standalone,
                |pid| custom.as_ref().is_none_or(|s| s.contains(pid)),
            );
        let mut notified_containers = HashSet::new();
        for step in steps {
            let skip_cid = match &step.event {
                Some(
                    PluginEvent::ContainerActivated { container_id, .. }
                    | PluginEvent::ContainerChildrenChanged { container_id, .. }
                    | PluginEvent::ContainerInputsChanged { container_id, .. },
                ) => {
                    notified_containers.insert(*container_id);
                    Some(*container_id)
                }
                _ => None,
            };
            if let Some(ev) = step.event {
                fx.view_events.push(ViewLifecycleStep::PluginEvent {
                    plugin_id: step.plugin_id.clone(),
                    ctx: step.ctx,
                    event: ev,
                    tab_reset: step.tab_reset,
                    scroll_intents: step.outcome.scroll_intents.clone(),
                });
            }
            fx.merge(self.apply_plugin_outcome_with_skip(
                Some(&step.plugin_id),
                step.outcome,
                skip_cid,
            ));
        }

        let (sync_fx, _) = self.refresh_and_sync_plugin_merged_containers(
            None,
            &HashSet::new(),
            &notified_containers,
        );
        fx.merge(sync_fx);

        fx.merge(self.close_inactive_tab_scoped_panels());

        if ws_fx.session_dirty
            && let Some(json) = self.workspace.to_session_json()
        {
            self.settings.persist_session_json(&json);
            fx.session_saved = true;
        }
        fx
    }

    fn refresh_and_sync_plugin_merged_containers(
        &mut self,
        mutated_plugin_id: Option<&str>,
        mutated_tabs: &HashSet<TabId>,
        skip_containers: &HashSet<TabId>,
    ) -> (HostEffects, HashSet<TabId>) {
        if self.syncing_container_inputs {
            return (HostEffects::none(), HashSet::new());
        }

        struct OpenMergedContainerDesc {
            window_id: RuntimeWindowId,
            container_id: TabId,
            is_private: bool,
            plugin_id: String,
            descendants: Vec<(TabId, PluginRoute)>,
        }

        let mut current_open: Vec<OpenMergedContainerDesc> = Vec::new();
        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            let tree = win.tab_tree();
            for (&cid, node) in &tree.nodes {
                if !node.is_container()
                    || !matches!(
                        node.container_view_mode,
                        ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                    )
                {
                    continue;
                }
                let Some((pid, desc_refs)) = self.homogeneous_container_plugin(tree, cid) else {
                    continue;
                };
                if !self.router.as_ref().plugin_has_live_tab(pid, cid) {
                    continue;
                }
                let is_priv = tree.is_private_window || node.is_private;
                let desc_owned: Vec<(TabId, PluginRoute)> = desc_refs
                    .into_iter()
                    .map(|(tid, r)| (tid, r.clone()))
                    .collect();
                current_open.push(OpenMergedContainerDesc {
                    window_id: wid,
                    container_id: cid,
                    is_private: is_priv,
                    plugin_id: pid.to_string(),
                    descendants: desc_owned,
                });
            }
        }

        let live_cids: HashSet<TabId> = current_open.iter().map(|c| c.container_id).collect();
        self.plugin_merged_containers
            .retain(|cid, _| live_cids.contains(cid));

        let mut to_notify = Vec::new();
        for OpenMergedContainerDesc {
            window_id: wid,
            container_id: cid,
            is_private: is_priv,
            plugin_id: pid,
            descendants: desc_owned,
        } in current_open
        {
            let desc_changed = self
                .plugin_merged_containers
                .get(&cid)
                .is_some_and(|(prev_pid, prev_desc)| prev_pid != &pid || prev_desc != &desc_owned);
            let child_state_mutated = mutated_plugin_id == Some(pid.as_str())
                && desc_owned
                    .iter()
                    .any(|(tid, _)| mutated_tabs.contains(tid));
            self.plugin_merged_containers
                .insert(cid, (pid.clone(), desc_owned.clone()));
            if !skip_containers.contains(&cid) && (desc_changed || child_state_mutated) {
                to_notify.push((wid, cid, is_priv, pid, desc_owned));
            }
        }

        let mut fx = HostEffects::none();
        let mut notified = HashSet::new();
        if !to_notify.is_empty() {
            self.syncing_container_inputs = true;
            for (wid, cid, is_priv, pid, desc_owned) in to_notify {
                notified.insert(cid);
                let mut ctx = self.make_plugin_update_ctx(Some(wid));
                ctx.is_private = is_priv;
                fx.merge(self.dispatch_plugin_event_and_record(
                    &pid,
                    ctx,
                    PluginEvent::ContainerInputsChanged {
                        container_id: cid,
                        descendants: desc_owned,
                        is_private: is_priv,
                    },
                ));
                let _ = self.router.as_mut().take_plugin_mutated_tabs(&pid);
            }
            self.syncing_container_inputs = false;
        }
        (fx, notified)
    }

    fn apply_plugin_outcome_internal(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) -> HostEffects {
        self.apply_plugin_outcome_with_skip(source_plugin_id, outcome, None)
    }

    fn apply_plugin_outcome_with_skip(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
        skip_container: Option<TabId>,
    ) -> HostEffects {
        let mutated_tabs = if !self.syncing_container_inputs {
            source_plugin_id
                .map(|pid| self.router.as_mut().take_plugin_mutated_tabs(pid))
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        let mut fx = HostEffects::none();
        fx.plugin_tasks.extend(outcome.tasks);

        if outcome.save_settings || outcome.settings_status.is_some() {
            fx.view_events.push(ViewLifecycleStep::PluginSettingsSynced);
        }
        let explicit_plugin_status = outcome.settings_status.clone();
        apply_plugin_outcome_core_mutations(
            source_plugin_id,
            &mut self.settings,
            &self.router,
            outcome.save_settings,
            outcome.settings_status,
        );

        if let Some(pid) = source_plugin_id
            && !outcome.scroll_intents.is_empty()
        {
            fx.scroll_intents
                .push((pid.to_string(), outcome.scroll_intents));
        }

        if let Some(cycle) = outcome.focus_cycle {
            fx.focus_requests.push(ShellFocusRequest::Cycle {
                reverse: cycle.reverse,
            });
        }
        if let Some(target) = outcome.focus_target {
            match target {
                FocusTarget::FilterPostsInput(tid) => {
                    fx.focus_requests
                        .push(ShellFocusRequest::FilterPostsInput(tid));
                }
                FocusTarget::PluginInput { role, select_all } => {
                    if let Some(pid) = source_plugin_id {
                        fx.focus_requests.push(ShellFocusRequest::PluginInput {
                            plugin_id: pid.to_string(),
                            role,
                            select_all,
                        });
                    }
                }
                FocusTarget::Unfocus => {
                    fx.focus_requests.push(ShellFocusRequest::Unfocus);
                }
            }
        }

        if let Some(payload) = outcome.clipboard_write {
            self.sandbox_clipboard = Some(payload.clone());
            if self.capabilities.image_clipboard
                || matches!(payload, ClipboardPayload::Text(_))
            {
                fx.clipboard_writes.push(payload);
            }
        }
        let mut immediate_followups: Vec<RouterMessage> = Vec::new();
        for read_req in outcome.clipboard_reads {
            if !self.capabilities.image_clipboard && read_req.kind == ClipboardReadKind::Image {
                let data = self.read_sandbox_clipboard(ClipboardReadKind::Image);
                immediate_followups.push((read_req.on_read)(data));
            } else {
                fx.clipboard_reads.push(read_req);
            }
        }
        for dlg in outcome.file_dialogs {
            if self.capabilities.native_file_dialogs {
                fx.file_dialogs.push(dlg);
            } else {
                immediate_followups.push((dlg.on_picked)(None));
            }
        }
        if let Some(pid) = source_plugin_id {
            for sreq in outcome.screenshot_requests {
                if self.capabilities.offscreen_capture {
                    fx.screenshot_requests.push((pid.to_string(), sreq));
                } else {
                    immediate_followups.push((sreq.on_complete)(Err(
                        "Offscreen screenshot capture disabled by host capabilities".to_string(),
                    )));
                }
            }
        }
        if !immediate_followups.is_empty() {
            let ctx = self.make_plugin_update_ctx(None);
            for msg in immediate_followups {
                let follow_pid = msg.plugin_id.clone();
                let follow_out = self.router.as_mut().update_plugin(
                    &self.workspace,
                    ctx,
                    &mut self.media,
                    msg,
                );
                fx.merge(self.apply_plugin_outcome_internal(Some(&follow_pid), follow_out));
            }
        }

        let has_ws_mutations = !outcome.badge_updates.is_empty()
            || !outcome.title_updates.is_empty()
            || !outcome.route_updates.is_empty()
            || !outcome.nav_actions.is_empty()
            || !outcome.private_nav_actions.is_empty();
        if has_ws_mutations {
            let mut ws_fx = WorkspaceEffects::default();
            for (tid, badge) in outcome.badge_updates {
                ws_fx.merge(
                    self.workspace
                        .modify_tab_by_id(tid, TabModifyOp::SetBadge { tab_id: tid, badge }),
                );
            }
            for (tid, title) in outcome.title_updates {
                ws_fx.merge(
                    self.workspace
                        .modify_tab_by_id(tid, TabModifyOp::Rename { tab_id: tid, title }),
                );
            }
            for upd in outcome.route_updates {
                let new_title = upd.new_title.unwrap_or_else(|| upd.route.title.clone());
                let new_uri = (!upd.route.uri.is_empty()).then(|| upd.route.uri.clone());
                let new_kind = ShellTabKind::View(upd.route);
                if let Some(wid) = self.workspace.window_containing_tab(upd.tab_id) {
                    let is_active = self
                        .workspace
                        .window(wid)
                        .is_some_and(|w| w.active_tab_id() == Some(upd.tab_id));
                    ws_fx.merge(self.workspace.modify_tab(
                        wid,
                        TabModifyOp::UpdateRouteInPlace {
                            tab_id: upd.tab_id,
                            title: Some(new_title),
                            kind: new_kind,
                            record_history: upd.record_history,
                        },
                    ));
                    if is_active && let Some(uri) = new_uri {
                        self.chrome.entry(wid).or_default().sidebar_url_input = uri;
                    }
                }
            }
            for (src, nav) in outcome.nav_actions {
                let target_wid = src
                    .and_then(|tid| self.workspace.window_containing_tab(tid))
                    .or_else(|| self.workspace.focused_id());
                if let Some(wid) = target_wid {
                    ws_fx.merge(self.exec_nav_in_window(wid, src, nav));
                }
            }
            for (src, nav) in outcome.private_nav_actions {
                let target_wid = src
                    .and_then(|tid| self.workspace.window_containing_tab(tid))
                    .or_else(|| self.workspace.focused_id());
                if let Some(wid) = target_wid {
                    let update_matched = Self::should_update_matched_in_place(&nav);
                    let router_ref = self.router.as_ref();
                    ws_fx.merge(self.workspace.navigate_in_window_with_privacy(
                        wid,
                        src,
                        true,
                        nav,
                        |a, b| router_ref.routes_match(a, b),
                        update_matched,
                    ));
                }
            }
            fx.merge(self.commit_workspace_effects(ws_fx));
        }

        for req in outcome.cross_url_actions {
            fx.merge(self.handle_cross_url_internal(req));
        }
        if let Some(sec) = outcome.open_settings_section {
            fx.merge(self.open_settings_internal(if sec.is_empty() {
                None
            } else {
                Some(&sec)
            }));
        }
        for cmd in outcome.shell_commands {
            fx.merge(self.execute_shell_command_internal(self.workspace.focused_id(), cmd));
        }
        if let Some(pid) = source_plugin_id {
            for pact in outcome.panel_actions {
                fx.merge(self.handle_plugin_panel_action_internal(pid, pact));
            }
            for req in outcome.auth_recovery_requests {
                if req.action == AuthRecoveryAction::OpenBrowser {
                    let trimmed = req.browser_url.trim();
                    if !trimmed.is_empty() {
                        self.recorded_external_urls.push(trimmed.to_string());
                        self.settings.launch_auth_recovery_url(trimmed);
                    }
                } else {
                    let set_out =
                        self.settings
                            .handle_auth_recovery_request(pid, req, &mut self.router);
                    fx.merge(self.apply_settings_outcome_internal(set_out));
                }
            }
        }
        if !outcome.shell_settings_messages.is_empty() {
            for smsg in outcome.shell_settings_messages {
                let out = self
                    .settings
                    .handle(SettingsEvent::ui(smsg, false), self.router.as_mut());
                fx.merge(self.apply_settings_outcome(out));
            }
            if let Some(st) = explicit_plugin_status {
                self.settings.set_status(Some(st));
            }
        }
        for s_intent in outcome.stream_screenshot_intents {
            match s_intent {
                StreamScreenshotIntent::Capture { tab_id, scope } => {
                    fx.merge(self.start_tab_screenshot_internal(
                        tab_id,
                        scope,
                        None,
                        source_plugin_id,
                    ));
                }
                StreamScreenshotIntent::SaveAs { tab_id } => {
                    fx.merge(self.start_save_screenshot_as_internal(tab_id, source_plugin_id));
                }
            }
        }
        if !self.syncing_container_inputs && (!mutated_tabs.is_empty() || skip_container.is_some())
        {
            let mut skip_set = HashSet::new();
            if let Some(cid) = skip_container {
                skip_set.insert(cid);
            }
            let (sync_fx, _) = self.refresh_and_sync_plugin_merged_containers(
                source_plugin_id,
                &mutated_tabs,
                &skip_set,
            );
            fx.merge(sync_fx);
        }
        fx
    }

    fn sync_media_active_tabs(&self) {
        let mut active_tabs = HashSet::new();
        for &wid in self.workspace.window_ids() {
            if let Some(win) = self.workspace.window(wid)
                && let Some(aid) = win.active_tab_id()
            {
                active_tabs.insert(aid);
                if win
                    .tab_tree()
                    .nodes
                    .get(&aid)
                    .is_some_and(|n| n.is_container())
                {
                    let mut desc = Vec::new();
                    crate::router::collect_view_descendants(win.tab_tree(), aid, &mut desc);
                    active_tabs.extend(desc.into_iter().map(|(tid, _)| tid));
                }
            }
        }
        self.media.set_active_tabs(active_tabs);
    }

    fn apply_settings_outcome_internal(&mut self, out: SettingsOutcome) -> HostEffects {
        let mut fx = HostEffects::none();
        self.media
            .set_residency_config(self.settings.media_residency_config());
        if out.purge_media_caches {
            let purged = self.media.purge_cached_media();
            fx.purged_private_media_keys.extend(purged);
        }
        self.router.as_mut().sync_shell_settings(&self.settings);
        self.settings
            .sync_cookie_import_sources_to_host(&self.router);
        fx.view_events.push(ViewLifecycleStep::ShellSettingsChanged);
        fx.view_events.push(ViewLifecycleStep::PluginSettingsSynced);

        for (pid, res) in out.auth_recovery_resolutions {
            let ctx = self.make_plugin_update_ctx(None);
            fx.merge(self.dispatch_plugin_event_and_record(
                &pid,
                ctx,
                PluginEvent::AuthRecoveryResolved(res),
            ));
        }

        if out.unfocus_inputs {
            fx.focus_requests.push(ShellFocusRequest::Unfocus);
        }
        if let Some(payload) = out.clipboard_write {
            self.sandbox_clipboard = Some(payload.clone());
            if self.capabilities.image_clipboard
                || matches!(payload, ClipboardPayload::Text(_))
            {
                fx.clipboard_writes.push(payload);
            }
        }
        if let Some(read_req) = out.clipboard_read {
            if !self.capabilities.image_clipboard && read_req.kind == ClipboardReadKind::Image {
                let data = self.read_sandbox_clipboard(ClipboardReadKind::Image);
                let sev = (read_req.on_read)(data);
                let follow = self.settings.handle(sev, &mut self.router);
                fx.merge(self.apply_settings_outcome_internal(follow));
            } else {
                fx.settings_clipboard_reads.push(read_req);
            }
        }
        if let Some(fut) = out.async_task {
            fx.settings_async_tasks.push(fut);
        }
        if let Some(picker) = out.picker_request {
            if self.capabilities.native_file_dialogs {
                fx.settings_pickers.push(picker);
            } else {
                match crate::host_effects::settings_picker_followup_action(picker, None) {
                    ShellAction::Settings(sev) => {
                        let follow = self.settings.handle(sev, &mut self.router);
                        fx.merge(self.apply_settings_outcome_internal(follow));
                    }
                    other => {
                        fx.merge(self.dispatch_inner(other));
                    }
                }
            }
        }
        if out.close_window {
            self.settings.mark_window_closed();
            fx.close_settings_window = true;
        }
        if let Some(sec) = out.select_tab_section {
            let chrome = &mut self.chrome;
            if let Some(ws_fx) =
                apply_settings_tab_section_update(&mut self.workspace, &sec, |wid, uri| {
                    chrome.entry(wid).or_default().sidebar_url_input = uri;
                })
            {
                fx.merge(self.commit_workspace_effects(ws_fx));
            }
        }
        if out.clear_closed_history {
            let ws_fx = self.workspace.clear_all_closed_history_both_scopes();
            fx.merge(self.commit_workspace_effects(ws_fx));
        }
        if let Some(also_save) = out.rebind_plugins {
            let ctx = self.make_plugin_update_ctx(None);
            let pids: Vec<&'static str> = self.router.as_ref().registered_ids();
            for pid in pids {
                let pctx = self
                    .settings
                    .profile()
                    .plugin_context_for(pid, &self.settings);
                fx.merge(self.dispatch_plugin_event_and_record(
                    pid,
                    ctx,
                    PluginEvent::ProfilePathsChanged(Box::new(pctx)),
                ));
                if also_save {
                    self.settings.save_plugin_settings(pid, &self.router);
                }
            }
        }
        if out.activate_current_tab
            && let Some(wid) = self.workspace.focused_id()
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            let is_standalone = self.settings.profile().is_standalone;
            let custom = &self.custom_container_plugins;
            let steps = self
                .router
                .as_mut()
                .activate_window_current_tab_detailed_with_container_filter(
                    &self.workspace,
                    wid,
                    ctx,
                    &mut self.media,
                    &self.settings,
                    is_standalone,
                    |pid| custom.as_ref().is_none_or(|s| s.contains(pid)),
                );
            for step in steps {
                if let Some(ev) = step.event {
                    fx.view_events.push(ViewLifecycleStep::PluginEvent {
                        plugin_id: step.plugin_id.clone(),
                        ctx: step.ctx,
                        event: ev,
                        tab_reset: step.tab_reset,
                        scroll_intents: step.outcome.scroll_intents.clone(),
                    });
                }
                fx.merge(self.apply_plugin_outcome_internal(Some(&step.plugin_id), step.outcome));
            }
        }
        if out.save_session
            && let Some(json) = self.workspace.to_session_json()
        {
            self.settings.persist_session_json(&json);
            fx.session_saved = true;
        }
        fx.merge(self.close_inactive_tab_scoped_panels());
        fx
    }

    // --- Logical DockablePanel Lifecycle ---

    fn sync_plugins_open_panels(&mut self) {
        let can_detach = self.can_detach_panels();
        let mut by_plugin: HashMap<String, Vec<OpenPanelInfo>> = HashMap::new();
        for (id, st) in &self.dockable_panels {
            if st.is_open {
                by_plugin
                    .entry(id.plugin_id.clone())
                    .or_default()
                    .push(OpenPanelInfo {
                        panel_key: id.panel_key.clone(),
                        tab_id: id.tab_id,
                        pinned_tab_id: st.pinned_tab_id,
                        is_detached: st.is_detached && can_detach,
                    });
            }
        }
        for panels in by_plugin.values_mut() {
            panels.sort_by(|a, b| (&a.panel_key, a.tab_id).cmp(&(&b.panel_key, b.tab_id)));
        }
        self.router.as_mut().sync_open_panels(&by_plugin);
    }

    fn is_panel_private(&self, panel_id: &LogicalPanelId) -> bool {
        if let Some(st) = self.dockable_panels.get(panel_id)
            && st.opened_in_private
        {
            return true;
        }
        let target = panel_id.tab_id.or_else(|| {
            self.dockable_panels
                .get(panel_id)
                .and_then(|s| s.pinned_tab_id)
        });
        if let Some(tid) = target
            && let Some(wid) = self.workspace.window_containing_tab(tid)
            && let Some(win) = self.workspace.window(wid)
        {
            return win.tab_tree().is_private_context(Some(tid));
        }
        self.workspace
            .focused_window()
            .is_some_and(|w| w.tab_tree().is_private_context(w.active_tab_id()))
    }

    fn ensure_panel_entry(&mut self, panel_id: &LogicalPanelId) -> &mut LogicalPanelState {
        let saved = self
            .settings
            .dockable_panels
            .get(&panel_id.prefs_key())
            .cloned();
        let (def_w, def_h, min_w, min_h) = self
            .router
            .as_ref()
            .panel_default_geometry(&panel_id.plugin_id, &panel_id.panel_key);
        let eff_min_w = min_w.max(160.0);
        let eff_min_h = min_h.max(80.0);
        let can_detach = self.can_detach_panels();
        let st = self
            .dockable_panels
            .entry(panel_id.clone())
            .or_insert_with(|| {
                let mut st = LogicalPanelState {
                    width: def_w.max(eff_min_w),
                    height: def_h.max(eff_min_h),
                    min_width: eff_min_w,
                    min_height: eff_min_h,
                    ..LogicalPanelState::default()
                };
                if let Some(prefs) = saved {
                    st.docked_pos = prefs.x.zip(prefs.y);
                    st.detached_pos = prefs.detached_x.zip(prefs.detached_y);
                    st.width = prefs.width.max(st.min_width);
                    st.height = prefs.height.max(st.min_height);
                    st.is_detached = prefs.detached && can_detach;
                    st.always_on_top = prefs.always_on_top;
                }
                st
            });
        st.min_width = st.min_width.max(eff_min_w);
        st.min_height = st.min_height.max(eff_min_h);
        st.width = st.width.max(st.min_width);
        st.height = st.height.max(st.min_height);
        st
    }

    fn persist_panel_prefs(&mut self, panel_id: &LogicalPanelId) {
        if self.is_panel_private(panel_id) {
            return;
        }
        if let Some(st) = self.dockable_panels.get(panel_id) {
            let prefs = scry_core::DockablePanelPrefs {
                x: st.docked_pos.map(|(x, _)| x),
                y: st.docked_pos.map(|(_, y)| y),
                detached_x: st.detached_pos.map(|(x, _)| x),
                detached_y: st.detached_pos.map(|(_, y)| y),
                width: st.effective_width(),
                height: st.effective_height(),
                detached: st.is_detached,
                always_on_top: st.always_on_top,
            };
            self.settings.save_panel_prefs(panel_id.prefs_key(), prefs);
        }
    }

    fn open_dockable_panel_internal(
        &mut self,
        panel_id: LogicalPanelId,
        pin_to_tab: Option<TabId>,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        let target_tab = panel_id.tab_id.or(pin_to_tab).or_else(|| {
            self.workspace
                .focused_window()
                .and_then(|w| w.active_tab_id())
        });
        let opened_priv = if let Some(tid) = target_tab
            && let Some(wid) = self.workspace.window_containing_tab(tid)
            && let Some(win) = self.workspace.window(wid)
        {
            win.tab_tree().is_private_context(Some(tid))
        } else {
            self.workspace
                .focused_window()
                .is_some_and(|w| w.tab_tree().is_private_context(w.active_tab_id()))
        };
        let can_detach = self.can_detach_panels();
        let was_open = self
            .dockable_panels
            .get(&panel_id)
            .is_some_and(|s| s.is_open);
        let saved_prefs = (!was_open)
            .then(|| {
                self.settings
                    .dockable_panels
                    .get(&panel_id.prefs_key())
                    .cloned()
            })
            .flatten();
        let st = self.ensure_panel_entry(&panel_id);
        if let Some(prefs) = saved_prefs {
            st.docked_pos = prefs.x.zip(prefs.y);
            st.detached_pos = prefs.detached_x.zip(prefs.detached_y);
            st.width = prefs.width.max(st.min_width);
            st.height = prefs.height.max(st.min_height);
            st.is_detached = prefs.detached && can_detach;
            st.always_on_top = prefs.always_on_top;
        }
        st.is_open = true;
        st.is_collapsed = false;
        st.opened_in_private = opened_priv;
        if !can_detach {
            st.is_detached = false;
        }
        if !panel_id.is_tab_scoped() && let Some(pin) = pin_to_tab {
            st.pinned_tab_id = Some(pin);
        }
        if st.is_detached {
            fx.opened_auxiliary_panels.push(panel_id);
        }
        self.sync_plugins_open_panels();
        fx
    }

    fn close_dockable_panel_internal(
        &mut self,
        panel_id: &LogicalPanelId,
        notify_plugin: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        let active_tab = self
            .workspace
            .focused_window()
            .and_then(|w| w.active_tab_id());
        let (was_open, was_detached, target_tab, had_pin) =
            if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                let target = panel_id.tab_id.or(st.pinned_tab_id).or(active_tab);
                let was = (
                    st.is_open,
                    st.is_detached,
                    target,
                    st.pinned_tab_id.take().is_some(),
                );
                st.is_open = false;
                st.opened_in_private = false;
                was
            } else {
                (false, false, None, false)
            };
        if !was_open {
            return fx;
        }
        if was_detached {
            fx.closed_auxiliary_panels.push(panel_id.clone());
        }
        self.sync_plugins_open_panels();
        if notify_plugin {
            let ctx = self.make_plugin_update_ctx(None);
            if had_pin {
                fx.merge(self.dispatch_plugin_event_and_record(
                    &panel_id.plugin_id,
                    ctx,
                    PluginEvent::PanelPinChanged {
                        panel_key: panel_id.panel_key.clone(),
                        pinned_tab_id: None,
                    },
                ));
            }
            fx.merge(self.dispatch_plugin_event_and_record(
                &panel_id.plugin_id,
                ctx,
                PluginEvent::PanelClosed {
                    panel_key: panel_id.panel_key.clone(),
                    target_tab,
                },
            ));
        }
        fx
    }

    fn handle_plugin_panel_action_internal(
        &mut self,
        plugin_id: &str,
        action: PluginPanelAction,
    ) -> HostEffects {
        match action {
            PluginPanelAction::Open {
                panel_key,
                pin_to_tab,
            } => self.open_dockable_panel_internal(
                LogicalPanelId::workspace(plugin_id, panel_key),
                pin_to_tab,
            ),
            PluginPanelAction::OpenForTab { panel_key, tab_id } => {
                self.open_dockable_panel_internal(LogicalPanelId::tab(plugin_id, panel_key, tab_id), None)
            }
            PluginPanelAction::Toggle { panel_key } => {
                let id = LogicalPanelId::workspace(plugin_id, panel_key);
                if self.dockable_panels.get(&id).is_some_and(|s| s.is_open) {
                    self.close_dockable_panel_internal(&id, true)
                } else {
                    self.open_dockable_panel_internal(id, None)
                }
            }
            PluginPanelAction::ToggleForTab { panel_key, tab_id } => {
                let id = LogicalPanelId::tab(plugin_id, panel_key, tab_id);
                if self.dockable_panels.get(&id).is_some_and(|s| s.is_open) {
                    self.close_dockable_panel_internal(&id, true)
                } else {
                    self.open_dockable_panel_internal(id, None)
                }
            }
            PluginPanelAction::Close { panel_key } => {
                let id = LogicalPanelId::workspace(plugin_id, panel_key);
                self.close_dockable_panel_internal(&id, false)
            }
            PluginPanelAction::CloseForTab { panel_key, tab_id } => {
                let id = LogicalPanelId::tab(plugin_id, panel_key, tab_id);
                self.close_dockable_panel_internal(&id, false)
            }
            PluginPanelAction::SetPin {
                panel_key,
                pinned_tab_id,
            } => {
                let id = LogicalPanelId::workspace(plugin_id, panel_key);
                let st = self.ensure_panel_entry(&id);
                st.pinned_tab_id = pinned_tab_id;
                self.sync_plugins_open_panels();
                HostEffects::none()
            }
            PluginPanelAction::SetDetached {
                panel_key,
                tab_id,
                detached,
            } => {
                let id = match tab_id {
                    Some(tid) => LogicalPanelId::tab(plugin_id, panel_key, tid),
                    None => LogicalPanelId::workspace(plugin_id, panel_key),
                };
                let effective = detached && self.can_detach_panels();
                let mut fx = HostEffects::none();
                let st = self.ensure_panel_entry(&id);
                let prev = st.is_detached;
                st.is_detached = effective;
                if st.is_open && prev != effective {
                    if effective {
                        fx.opened_auxiliary_panels.push(id.clone());
                    } else {
                        fx.closed_auxiliary_panels.push(id.clone());
                    }
                }
                self.persist_panel_prefs(&id);
                self.sync_plugins_open_panels();
                fx
            }
            PluginPanelAction::ToggleDetach { panel_key, tab_id } => {
                let id = match tab_id {
                    Some(tid) => LogicalPanelId::tab(plugin_id, panel_key, tid),
                    None => LogicalPanelId::workspace(plugin_id, panel_key),
                };
                self.handle_panel_ui_action_internal(&id, LogicalPanelUiAction::ToggleDetach)
            }
        }
    }

    fn handle_panel_ui_action_internal(
        &mut self,
        panel_id: &LogicalPanelId,
        action: LogicalPanelUiAction,
    ) -> HostEffects {
        match action {
            LogicalPanelUiAction::Close => self.close_dockable_panel_internal(panel_id, true),
            LogicalPanelUiAction::ToggleCollapse => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.is_collapsed = !st.is_collapsed;
                }
                HostEffects::none()
            }
            LogicalPanelUiAction::ToggleAlwaysOnTop => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.always_on_top = !st.always_on_top;
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
            LogicalPanelUiAction::ToggleDetach => {
                if !self.can_detach_panels() {
                    if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                        st.is_detached = false;
                    }
                    self.sync_plugins_open_panels();
                    return HostEffects::none();
                }
                let mut fx = HostEffects::none();
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.is_detached = !st.is_detached;
                    st.is_collapsed = false;
                    if st.is_open {
                        if st.is_detached {
                            fx.opened_auxiliary_panels.push(panel_id.clone());
                        } else {
                            fx.closed_auxiliary_panels.push(panel_id.clone());
                        }
                    }
                }
                self.persist_panel_prefs(panel_id);
                self.sync_plugins_open_panels();
                fx
            }
            LogicalPanelUiAction::TogglePin => {
                if panel_id.is_tab_scoped() {
                    return HostEffects::none();
                }
                let active_tab = self
                    .workspace
                    .focused_window()
                    .and_then(|w| w.active_tab_id());
                let new_pin = if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.toggle_pin(active_tab);
                    Some(st.pinned_tab_id)
                } else {
                    None
                };
                if let Some(pinned_tab_id) = new_pin {
                    self.sync_plugins_open_panels();
                    let ctx = self.make_plugin_update_ctx(None);
                    return self.dispatch_plugin_event_and_record(
                        &panel_id.plugin_id,
                        ctx,
                        PluginEvent::PanelPinChanged {
                            panel_key: panel_id.panel_key.clone(),
                            pinned_tab_id,
                        },
                    );
                }
                HostEffects::none()
            }
            LogicalPanelUiAction::Resize { width, height } => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.width = width.max(st.min_width);
                    st.height = height.max(st.min_height);
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
            LogicalPanelUiAction::SetDockedPosition { x, y } => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.docked_pos = Some((x, y));
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
            LogicalPanelUiAction::SetDetachedPosition { x, y } => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.detached_pos = Some((x, y));
                }
                self.persist_panel_prefs(panel_id);
                HostEffects::none()
            }
        }
    }

    fn sync_dockable_panel_pins(&mut self, all_private_closed: bool) -> HostEffects {
        let mut fx = HostEffects::none();
        let live_ids = self.workspace.all_live_tab_ids();
        let private_ids = self.workspace.all_private_live_tab_ids();
        let mut to_close = Vec::new();
        let mut cleared = Vec::new();
        for (id, st) in &mut self.dockable_panels {
            if let Some(tid) = id.tab_id {
                if !live_ids.contains(&tid) || (all_private_closed && st.opened_in_private) {
                    if st.is_open {
                        to_close.push(id.clone());
                    }
                    continue;
                }
            } else if all_private_closed && st.opened_in_private && st.is_open {
                to_close.push(id.clone());
                continue;
            }
            let mut did_clear = st.clear_if_pinned_to_missing(&live_ids);
            if all_private_closed && st.clear_if_pinned_to_private(&private_ids) {
                did_clear = true;
            }
            if did_clear {
                cleared.push(id.clone());
            }
        }
        for id in to_close {
            fx.merge(self.close_dockable_panel_internal(&id, true));
        }
        if !cleared.is_empty() {
            self.sync_plugins_open_panels();
            let ctx = self.make_plugin_update_ctx(None);
            for id in cleared {
                fx.merge(self.dispatch_plugin_event_and_record(
                    &id.plugin_id,
                    ctx,
                    PluginEvent::PanelPinChanged {
                        panel_key: id.panel_key,
                        pinned_tab_id: None,
                    },
                ));
            }
        }
        fx
    }

    fn close_inactive_tab_scoped_panels(&mut self) -> HostEffects {
        let mut fx = HostEffects::none();
        let live_ids = self.workspace.all_live_tab_ids();
        let is_standalone = self.settings.profile().is_standalone;
        let inactive: Vec<LogicalPanelId> = self
            .dockable_panels
            .iter()
            .filter_map(|(id, st)| {
                let tid = id.tab_id?;
                if !st.is_open {
                    return None;
                }
                if !live_ids.contains(&tid) {
                    return Some(id.clone());
                }
                let active = self.router.as_ref().is_plugin_panel_active(
                    &self.workspace,
                    &id.plugin_id,
                    &id.panel_key,
                    Some(tid),
                    &self.media,
                    &self.settings,
                    is_standalone,
                );
                (!active).then(|| id.clone())
            })
            .collect();
        for id in inactive {
            fx.merge(self.close_dockable_panel_internal(&id, true));
        }
        fx
    }

    // --- Search & UnifiedFeed Stream Navigation ---

    fn active_unified_feed_container(&self, window_id: Option<RuntimeWindowId>) -> Option<TabId> {
        let wid = resolve_target_window(&self.workspace, window_id)?;
        let win = self.workspace.window(wid)?;
        let tree = win.tab_tree();
        let active_id = tree.active_tab_id?;
        let node = tree.nodes.get(&active_id)?;
        if !node.is_container() {
            return None;
        }
        let is_standalone = self.settings.profile().is_standalone;
        let can_merge = self
            .homogeneous_container_plugin(tree, active_id)
            .is_some();
        let has_items = self.router.as_ref().has_any_feed_items(
            &self.workspace,
            tree,
            active_id,
            &self.media,
            &self.settings,
            is_standalone,
        );
        let resolved =
            resolve_container_view_mode(node.container_view_mode, can_merge, has_items);
        (resolved == ContainerViewMode::UnifiedFeed).then_some(active_id)
    }

    fn apply_unified_feed_filters_and_stubs(
        &self,
        items: &mut Vec<FeedItem>,
        container_id: TabId,
    ) -> HashMap<u64, String> {
        let mut collapsed_stub_reasons = HashMap::new();
        if let Some((_, quick_matcher)) = self.unified_feed_filters.get(container_id)
            && !quick_matcher.is_empty()
        {
            items.retain(|it| crate::text_matcher::feed_item_matches_matcher(it, quick_matcher));
        }

        let rules = self.settings.compiled_unified_feed_filter_rules();
        if rules.is_empty() {
            return collapsed_stub_reasons;
        }

        items.retain(|it| {
            let mut first_stub: Option<&str> = None;
            for (rule, matcher) in rules {
                if !rule.enabled || matcher.is_empty() {
                    continue;
                }
                if !crate::text_matcher::feed_item_matches_matcher(it, matcher) {
                    continue;
                }
                match rule.action {
                    scry_core::FeedFilterAction::Hide => return false,
                    scry_core::FeedFilterAction::CollapseStub => {
                        if first_stub.is_none() {
                            first_stub = Some(rule.pattern.as_str());
                        }
                    }
                }
            }
            if let Some(pat) = first_stub {
                collapsed_stub_reasons.insert(it.stable_u64_key(), pat.to_string());
            }
            true
        });
        collapsed_stub_reasons
    }

    fn unified_feed_item_is_collapsed_stub(&self, item: &FeedItem) -> bool {
        let rules = self.settings.compiled_unified_feed_filter_rules();
        for (rule, matcher) in rules {
            if !rule.enabled || matcher.is_empty() {
                continue;
            }
            if crate::text_matcher::feed_item_matches_matcher(item, matcher) {
                return rule.action == scry_core::FeedFilterAction::CollapseStub;
            }
        }
        false
    }

    pub fn collect_sorted_unified_feed_items_for_tree(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        self.collect_sorted_unified_feed_items(tree, container_id)
    }

    fn collect_sorted_unified_feed_items(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        let mut items = self.collect_unfiltered_sorted_unified_feed_items(tree, container_id);
        if let Some(uf) = self.unified_feeds.get(container_id)
            && uf.is_selected_only()
        {
            items.retain(|it| uf.is_card_selected(it.stable_u64_key()));
        }
        items
    }

    fn collect_unfiltered_sorted_unified_feed_items(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        self.collect_unfiltered_sorted_unified_feed_items_with_stubs(tree, container_id)
            .0
    }

    fn collect_unfiltered_sorted_unified_feed_items_with_stubs(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> (Vec<FeedItem>, HashMap<u64, String>) {
        let (mut items, _) = self.router.as_ref().collect_feed_items(
            &self.workspace,
            tree,
            container_id,
            &self.media,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        let mut collapsed_stub_reasons =
            self.apply_unified_feed_filters_and_stubs(&mut items, container_id);
        if self.settings.unified_feed_media_only {
            items.retain(FeedItem::has_media);
            collapsed_stub_reasons
                .retain(|k, _| items.iter().any(|it| it.stable_u64_key() == *k));
        }
        sort_feed_items_chronologically(&mut items, self.settings.unified_feed_newest_first);
        (items, collapsed_stub_reasons)
    }

    fn handle_unified_feed_stream_action_internal(
        &mut self,
        container_id: TabId,
        action_id: &str,
    ) -> HostEffects {
        const fn uf_tile_sub(tile_idx: u8) -> Option<u8> {
            if tile_idx == 0 { None } else { Some(tile_idx) }
        }

        let mut fx = HostEffects::none();
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return fx;
        };

        if action_id == scry_core::STREAM_ACTION_TOGGLE_MEDIA_ONLY {
            let _ = self.settings.toggle_feed_media_only();
            if let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
                let tree = win.tab_tree();
                let priv_flag = tree.is_private_window
                    || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                (
                    self.collect_sorted_unified_feed_items(tree, container_id),
                    priv_flag,
                )
            }) {
                let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                uf.clamp_focus_index(feed_items.len());
            }
            return fx;
        }

        if action_id == STREAM_ACTION_REFRESH {
            let is_standalone = self.settings.profile().is_standalone;
            let descendants: Vec<(TabId, PluginRoute, bool)> = self
                .workspace
                .container_descendants(container_id)
                .into_iter()
                .map(|(tid, r, _, child_priv)| (tid, r.clone(), child_priv))
                .collect();
            for (child_tid, child_route, child_priv) in descendants {
                let pid = child_route.plugin_id.as_str();
                if pid == SYSTEM_PLUGIN_ID
                    || !self
                        .router
                        .as_ref()
                        .is_plugin_enabled(pid, &self.settings, is_standalone)
                {
                    continue;
                }
                let mut child_ctx = self.make_plugin_update_ctx(Some(wid));
                child_ctx.active_tab = Some(child_tid);
                child_ctx.is_private = child_priv;
                let refresh_act = if !self
                    .router
                    .as_ref()
                    .plugin_supports_shared_stream_keybinds(pid)
                    && self
                        .router
                        .as_ref()
                        .plugin_keybind_specs(pid)
                        .iter()
                        .any(|s| s.action_id == "refresh_view")
                {
                    "refresh_view"
                } else {
                    STREAM_ACTION_REFRESH
                };
                fx.merge(self.dispatch_plugin_event_and_record(
                    pid,
                    child_ctx,
                    PluginEvent::KeybindAction(refresh_act.to_string()),
                ));
            }
            return fx;
        }

        if let Some(stream_cmd) = StreamCommand::from_action_name(action_id) {
            if matches!(
                stream_cmd,
                StreamCommand::ToggleSelection
                    | StreamCommand::ClearSelection
                    | StreamCommand::ToggleSelectedOnly
            ) {
                let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
                    let tree = win.tab_tree();
                    let priv_flag = tree.is_private_window
                        || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                    (
                        self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                        priv_flag,
                    )
                }) else {
                    return fx;
                };
                let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                let vis_keys: Vec<u64> = if uf.is_selected_only() {
                    all_items
                        .iter()
                        .map(FeedItem::stable_u64_key)
                        .filter(|&k| uf.is_card_selected(k))
                        .collect()
                } else {
                    all_items.iter().map(FeedItem::stable_u64_key).collect()
                };
                let prev_key = vis_keys.get(uf.focused_idx).copied();
                let res = uf.execute_command(stream_cmd, &vis_keys, 80.0);
                if res.selection_changed {
                    let new_vis_keys: Vec<u64> = if uf.is_selected_only() {
                        all_items
                            .iter()
                            .map(FeedItem::stable_u64_key)
                            .filter(|&k| uf.is_card_selected(k))
                            .collect()
                    } else {
                        all_items.iter().map(FeedItem::stable_u64_key).collect()
                    };
                    if let Some(pk) = prev_key
                        && let Some(pos) = new_vis_keys.iter().position(|&k| k == pk)
                    {
                        uf.focused_idx = pos;
                    } else {
                        uf.clamp_focus_index(new_vis_keys.len());
                    }
                }
                return fx;
            }

            let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
                let tree = win.tab_tree();
                let priv_flag = tree.is_private_window
                    || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                (
                    self.collect_sorted_unified_feed_items(tree, container_id),
                    priv_flag,
                )
            }) else {
                return fx;
            };
            if feed_items.is_empty() {
                return fx;
            }
            let item_keys: Vec<u64> = feed_items.iter().map(FeedItem::stable_u64_key).collect();
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            let res = uf.execute_command(stream_cmd, &item_keys, 80.0);
            if let Some(y) = res.scroll_to_y {
                fx.unified_feed_scroll_ops
                    .push((container_id, ScrollOp::ScrollToY(y)));
            } else if let Some(dy) = res.scroll_delta {
                fx.unified_feed_scroll_ops
                    .push((container_id, ScrollOp::ScrollBy(dy)));
            } else if let Some(target) = res.scroll_target {
                let op = match target {
                    scry_core::StreamScrollTarget::SnapStart => ScrollOp::SnapTop,
                    scry_core::StreamScrollTarget::SnapEnd => ScrollOp::SnapBottom,
                    scry_core::StreamScrollTarget::FocusStep { index, is_down, .. }
                    | scry_core::StreamScrollTarget::FocusBody { index, is_down, .. } => {
                        let item_key = item_keys.get(index).copied().unwrap_or(index as u64);
                        ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down },
                        }
                    }
                    scry_core::StreamScrollTarget::AlignEdge {
                        index, align_top, ..
                    }
                    | scry_core::StreamScrollTarget::AlignBody {
                        index, align_top, ..
                    } => {
                        let item_key = item_keys.get(index).copied().unwrap_or(index as u64);
                        ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::AlignEdge { align_top },
                        }
                    }
                };
                fx.unified_feed_scroll_ops.push((container_id, op));
            }
            return fx;
        }

        if action_id == STREAM_ACTION_SCREENSHOT_SELECTED {
            return self.start_tab_screenshot_internal(
                container_id,
                ScreenshotCaptureScope::SelectedOrFocused,
                None,
                None,
            );
        }
        if action_id == STREAM_ACTION_SCREENSHOT_STREAM {
            return self.start_tab_screenshot_internal(
                container_id,
                ScreenshotCaptureScope::FullStream,
                None,
                None,
            );
        }
        if action_id == STREAM_ACTION_SCREENSHOT_SAVE_AS {
            return self.start_save_screenshot_as_internal(container_id, None);
        }

        let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return fx;
        };
        let len = feed_items.len();
        if len == 0 {
            return fx;
        }

        if matches!(
            action_id,
            STREAM_ACTION_ACTIVATE
                | scry_core::STREAM_ACTION_OPEN_BACKGROUND
                | scry_core::STREAM_ACTION_OPEN_PRIVATE
                | scry_core::STREAM_ACTION_OPEN_PRIVATE_BACKGROUND
        ) {
            if action_id == STREAM_ACTION_ACTIVATE {
                let candidate = {
                    let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                    uf.clamp_focus_index(len);
                    feed_items.get(uf.focused_idx).map(|it| {
                        let key = it.stable_u64_key();
                        (it, key, uf.is_filter_stub_expanded(key))
                    })
                };
                if let Some((it, stub_key, is_exp)) = candidate
                    && !is_exp
                    && self.unified_feed_item_is_collapsed_stub(it)
                {
                    self.unified_feeds
                        .entry_or_default(container_id, is_priv)
                        .toggle_filter_stub_expanded(stub_key);
                    return fx;
                }
            }
            let mode = match action_id {
                scry_core::STREAM_ACTION_OPEN_BACKGROUND => CrossUrlMode::OpenChildBackground,
                scry_core::STREAM_ACTION_OPEN_PRIVATE => CrossUrlMode::OpenPrivateChild,
                scry_core::STREAM_ACTION_OPEN_PRIVATE_BACKGROUND => {
                    CrossUrlMode::OpenPrivateChildBackground
                }
                _ => CrossUrlMode::OpenChild,
            };
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                return self.handle_cross_url_internal(CrossUrlRequest {
                    source_tab: Some(item.source_tab_id),
                    url: item.target_url.clone(),
                    mode,
                });
            }
            return fx;
        }

        if action_id == STREAM_ACTION_OPEN_IN_BROWSER {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items
                .get(uf.focused_idx)
                .filter(|it| !it.target_url.trim().is_empty())
            {
                return self.handle_cross_url_internal(CrossUrlRequest {
                    source_tab: Some(item.source_tab_id),
                    url: item.target_url.clone(),
                    mode: CrossUrlMode::ForceExternal,
                });
            }
            return fx;
        }

        if action_id == STREAM_ACTION_OPEN_EXTERNAL_MEDIA {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                let is_sandboxed = self.settings.profile().is_sandboxed;
                let media_list = item.effective_media();
                let active_idx = uf
                    .sub_focus
                    .map(usize::from)
                    .filter(|&i| i < media_list.len())
                    .unwrap_or(0);
                let chosen = media_list.get(active_idx);
                let key_candidate = chosen
                    .and_then(|m| m.full_media.as_ref().or(m.thumbnail.as_ref()))
                    .or(item.thumbnail_path.as_ref());
                let disk_candidate = key_candidate
                    .and_then(MediaKey::as_disk_path)
                    .filter(|p| p.is_file())
                    .map(|p| p.to_string_lossy().into_owned());
                let ephem_candidate = key_candidate
                    .filter(|k| k.is_ephemeral())
                    .and_then(|k| self.media.get_private_bytes(k).map(|b| (b, k.extension())));
                let ext_url_candidate = chosen
                    .and_then(|m| m.external_url.as_deref())
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                    .map(str::to_string);
                if let Some(path_str) = disk_candidate {
                    let _ = self.play_unified_feed_external_media(&path_str, true);
                } else if let Some((bytes, ext)) = ephem_candidate {
                    let player = self.external_media_player();
                    if let Ok(staged) = crate::player::open_ephemeral_media_player_with(
                        &player,
                        &bytes,
                        ext,
                        is_sandboxed,
                    ) {
                        self.recorded_external_media
                            .push(staged.to_string_lossy().into_owned());
                    }
                } else if let Some(ext_url) = ext_url_candidate {
                    let _ = self.play_unified_feed_external_media(&ext_url, false);
                } else if !item.target_url.trim().is_empty() {
                    let target = item.target_url.trim().to_string();
                    let _ = self.play_unified_feed_external_media(&target, false);
                }
            }
            return fx;
        }

        if action_id == STREAM_ACTION_COPY_TEXT {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                let text = if !item.body_summary.trim().is_empty() {
                    item.body_summary.clone()
                } else {
                    item.target_url.clone()
                };
                if !text.is_empty() {
                    let payload = ClipboardPayload::Text(text);
                    self.sandbox_clipboard = Some(payload.clone());
                    fx.clipboard_writes.push(payload);
                }
            }
            return fx;
        }

        if action_id == scry_core::STREAM_ACTION_PREV_ATTACHMENT
            || action_id == scry_core::STREAM_ACTION_NEXT_ATTACHMENT
        {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                let count = item.media_count().min(u8::MAX as usize);
                if count > 0 {
                    let forward = action_id == scry_core::STREAM_ACTION_NEXT_ATTACHMENT;
                    let next_tile = match uf.sub_focus {
                        Some(cur) if usize::from(cur) < count => {
                            if forward {
                                ((usize::from(cur) + 1) % count) as u8
                            } else if cur == 0 {
                                (count - 1) as u8
                            } else {
                                cur - 1
                            }
                        }
                        _ => {
                            if forward {
                                if count > 1 { 1 } else { 0 }
                            } else {
                                (count - 1) as u8
                            }
                        }
                    };
                    uf.sub_focus = Some(next_tile);
                }
            }
            return fx;
        }

        if action_id == STREAM_ACTION_TOGGLE_INLINE_EXPAND {
            let candidate = {
                let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                uf.clamp_focus_index(len);
                feed_items.get(uf.focused_idx).map(|it| {
                    let key = it.stable_u64_key();
                    (it, key, uf.is_filter_stub_expanded(key))
                })
            };
            if let Some((it, stub_key, is_exp)) = candidate
                && self.unified_feed_item_is_collapsed_stub(it)
                && (!is_exp || !it.has_media())
            {
                self.unified_feeds
                    .entry_or_default(container_id, is_priv)
                    .toggle_filter_stub_expanded(stub_key);
                return fx;
            }
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx).filter(|it| it.has_media()) {
                let item_key = item.stable_u64_key();
                let media_list = item.effective_media();
                let tile_idx = uf
                    .sub_focus
                    .filter(|&i| usize::from(i) < media_list.len())
                    .unwrap_or(0);
                if let Some(att) = media_list.get(usize::from(tile_idx)) {
                    if att.sensitive_blurred
                        && !uf.is_sensitive_revealed(item_key, Some(&tile_idx))
                    {
                        uf.reveal_sensitive_media(item_key, Some(tile_idx));
                        return fx;
                    }
                    if att.kind == scry_core::CardMediaTileKind::Video {
                        let target_opt = att
                            .full_media
                            .as_ref()
                            .and_then(MediaKey::as_disk_path)
                            .filter(|p| p.is_file())
                            .map(|p| (true, p.to_string_lossy().into_owned()))
                            .or_else(|| {
                                att.external_url
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|u| !u.is_empty())
                                    .map(|u| (false, u.to_string()))
                            });
                        if let Some((is_file, target_str)) = target_opt {
                            let _ = self.play_unified_feed_external_media(&target_str, is_file);
                            return fx;
                        }
                    }
                }
                let is_expanded = uf.toggle_media_expanded(item_key, uf_tile_sub(tile_idx));
                self.sync_unified_feed_media_residency(container_id, &feed_items);
                fx.unified_feed_scroll_ops.push((
                    container_id,
                    ScrollOp::AlignItem {
                        item_key,
                        sub_path: (tile_idx > 0).then(|| vec![u64::from(tile_idx)]),
                        slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                        mode: ScrollAlignMode::ExpandedMedia {
                            is_expanded,
                            is_selected: true,
                        },
                    },
                ));
            }
            return fx;
        }

        if action_id == STREAM_ACTION_TOGGLE_POST_MEDIA_EXPAND {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx).filter(|it| it.has_media()) {
                let item_key = item.stable_u64_key();
                let media_list = item.effective_media();
                let expandable: Vec<u8> = media_list
                    .iter()
                    .enumerate()
                    .take(u8::MAX as usize)
                    .filter(|(_, m)| m.kind != scry_core::CardMediaTileKind::Video)
                    .map(|(i, _)| i as u8)
                    .collect();
                if !expandable.is_empty() {
                    let all_exp = expandable
                        .iter()
                        .all(|&ti| uf.is_media_expanded(item_key, uf_tile_sub(ti).as_ref()));
                    let target = !all_exp;
                    for &ti in &expandable {
                        if target {
                            uf.reveal_sensitive_media(item_key, Some(ti));
                        }
                        uf.set_media_expanded(item_key, uf_tile_sub(ti), target);
                    }
                    let target_tile = uf
                        .sub_focus
                        .filter(|ti| expandable.contains(ti))
                        .or_else(|| expandable.first().copied())
                        .unwrap_or(0);
                    self.sync_unified_feed_media_residency(container_id, &feed_items);
                    fx.unified_feed_scroll_ops.push((
                        container_id,
                        ScrollOp::AlignItem {
                            item_key,
                            sub_path: (target_tile > 0).then(|| vec![u64::from(target_tile)]),
                            slot: ScrollSlot::for_media_attachment(usize::from(target_tile)),
                            mode: ScrollAlignMode::ExpandedMedia {
                                is_expanded: target,
                                is_selected: true,
                            },
                        },
                    ));
                }
            }
            return fx;
        }

        if action_id == STREAM_ACTION_TOGGLE_ALL_MEDIA_EXPAND {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            let mut expandable_pairs: Vec<(u64, u8)> = Vec::new();
            for it in &feed_items {
                if !it.has_media() {
                    continue;
                }
                let ik = it.stable_u64_key();
                for (ti, m) in it.effective_media().iter().enumerate().take(u8::MAX as usize) {
                    if m.kind != scry_core::CardMediaTileKind::Video {
                        expandable_pairs.push((ik, ti as u8));
                    }
                }
            }
            if !expandable_pairs.is_empty() {
                let all_expanded = expandable_pairs
                    .iter()
                    .all(|&(ik, ti)| uf.is_media_expanded(ik, uf_tile_sub(ti).as_ref()));
                let target_expanded = !all_expanded;
                for &(ik, ti) in &expandable_pairs {
                    if target_expanded {
                        uf.reveal_sensitive_media(ik, Some(ti));
                    }
                    uf.set_media_expanded(ik, uf_tile_sub(ti), target_expanded);
                }
                let focused_key = feed_items
                    .get(uf.focused_idx)
                    .map_or(uf.focused_idx as u64, FeedItem::stable_u64_key);
                self.sync_unified_feed_media_residency(container_id, &feed_items);
                fx.unified_feed_scroll_ops.push((
                    container_id,
                    ScrollOp::AlignItem {
                        item_key: focused_key,
                        sub_path: None,
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::AlignEdge { align_top: true },
                    },
                ));
            }
            return fx;
        }

        if action_id == STREAM_ACTION_ZOOM_MEDIA {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx).filter(|it| it.has_media()) {
                let item_key = item.stable_u64_key();
                let media_list = item.effective_media();
                let tile_idx = uf
                    .sub_focus
                    .filter(|&i| usize::from(i) < media_list.len())
                    .unwrap_or(0);
                if media_list
                    .get(usize::from(tile_idx))
                    .is_some_and(|m| m.kind == scry_core::CardMediaTileKind::Video)
                {
                    return fx;
                }
                uf.reveal_sensitive_media(item_key, Some(tile_idx));
                let mode = uf.toggle_media_zoom(item_key, uf_tile_sub(tile_idx));
                self.sync_unified_feed_media_residency(container_id, &feed_items);
                fx.unified_feed_scroll_ops.push((
                    container_id,
                    ScrollOp::AlignItem {
                        item_key,
                        sub_path: (tile_idx > 0).then(|| vec![u64::from(tile_idx)]),
                        slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                        mode: ScrollAlignMode::ExpandedMedia {
                            is_expanded: mode.is_expanded(),
                            is_selected: true,
                        },
                    },
                ));
            }
            return fx;
        }

        fx
    }

    fn step_search_internal(
        &mut self,
        window_override: Option<RuntimeWindowId>,
        forward: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        let Some(wid) = resolve_target_window(&self.workspace, window_override) else {
            return fx;
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return fx;
        };
        let q = self
            .search_states
            .get(&active_id)
            .map(|s| s.query.clone())
            .unwrap_or_default();
        if let Some(pid) = self
            .workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string)
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            return self.dispatch_plugin_event_and_record(
                &pid,
                ctx,
                PluginEvent::SearchStep {
                    tab_id: active_id,
                    forward,
                    query: q,
                },
            );
        }
        if self.active_unified_feed_container(Some(wid)) == Some(active_id)
            && !q.trim().is_empty()
            && let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
                let tree = win.tab_tree();
                let priv_flag = tree.is_private_window
                    || tree.nodes.get(&active_id).is_some_and(|n| n.is_private);
                (
                    self.collect_sorted_unified_feed_items(tree, active_id),
                    priv_flag,
                )
            })
        {
            let hits = crate::text_matcher::matching_feed_item_indices(&feed_items, &q);
            if !hits.is_empty() {
                let uf = self.unified_feeds.entry_or_default(active_id, is_priv);
                uf.clamp_focus_index(feed_items.len());
                let prev_idx = uf.focused_idx;
                let prev_scroll_y = uf.scroll_y;
                if let Some(target) = uf.step_search_match(&hits, forward) {
                    let (index, mode) = match target {
                        scry_core::StreamScrollTarget::AlignEdge {
                            index, align_top, ..
                        } => (index, ScrollAlignMode::AlignEdge { align_top }),
                        scry_core::StreamScrollTarget::FocusStep { index, is_down, .. } => {
                            (index, ScrollAlignMode::FocusStep { is_down })
                        }
                        _ => (uf.focused_idx, ScrollAlignMode::AlignEdge { align_top: true }),
                    };
                    if index != prev_idx
                        && let Some(prev_item) = feed_items.get(prev_idx)
                    {
                        uf.jump_list
                            .record_jump(scry_core::StreamJumpEntry::root(
                                prev_item.stable_u64_key(),
                                prev_scroll_y,
                            ));
                    }
                    let item_key = feed_items
                        .get(index)
                        .map_or(index as u64, FeedItem::stable_u64_key);
                    fx.unified_feed_scroll_ops.push((
                        active_id,
                        ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode,
                        },
                    ));
                }
            }
        }
        fx
    }

    fn close_search_internal(&mut self, wid: RuntimeWindowId) -> HostEffects {
        if let Some(ch) = self.chrome.get_mut(&wid) {
            ch.is_search_open = false;
        }
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return HostEffects::none();
        };
        if let Some(st) = self.search_states.get_mut(&active_id) {
            st.highlight_enabled = false;
        }
        if let Some(pid) = self
            .workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string)
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            return self.dispatch_plugin_event_and_record(
                &pid,
                ctx,
                PluginEvent::SearchClosed { tab_id: active_id },
            );
        }
        HostEffects::none()
    }

    fn read_sandbox_clipboard(&self, kind: ClipboardReadKind) -> ClipboardReadData {
        let Some(ref last) = self.sandbox_clipboard else {
            return ClipboardReadData::default();
        };
        match (kind, last) {
            (
                ClipboardReadKind::Text | ClipboardReadKind::TextOrImage,
                ClipboardPayload::Text(s),
            ) => ClipboardReadData {
                text: Some(s.clone()),
                image_png: None,
            },
            (
                ClipboardReadKind::Image | ClipboardReadKind::TextOrImage,
                ClipboardPayload::RgbaImage {
                    width,
                    height,
                    rgba,
                },
            ) => {
                let png = image::RgbaImage::from_raw(*width, *height, (**rgba).clone()).and_then(
                    |img| {
                        let mut buf = Vec::new();
                        image::DynamicImage::ImageRgba8(img)
                            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
                            .ok()?;
                        Some(buf)
                    },
                );
                ClipboardReadData {
                    text: None,
                    image_png: png,
                }
            }
            _ => ClipboardReadData::default(),
        }
    }

    // --- Unified Stream Selection & Offscreen Screenshot Orchestration ---

    fn toggle_unified_feed_card_selection_internal(&mut self, container_id: TabId, item_key: u64) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
        };
        let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return;
        };
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        let prev_key = if uf.is_selected_only() {
            let vis: Vec<&FeedItem> = all_items
                .iter()
                .filter(|it| uf.is_card_selected(it.stable_u64_key()))
                .collect();
            vis.get(uf.focused_idx).map(|it| it.stable_u64_key())
        } else {
            all_items.get(uf.focused_idx).map(FeedItem::stable_u64_key)
        };
        let _ = uf.toggle_card_selected(item_key);
        let new_vis_keys: Vec<u64> = if uf.is_selected_only() {
            all_items
                .iter()
                .map(FeedItem::stable_u64_key)
                .filter(|&k| uf.is_card_selected(k))
                .collect()
        } else {
            all_items.iter().map(FeedItem::stable_u64_key).collect()
        };
        if let Some(pk) = prev_key
            && let Some(pos) = new_vis_keys.iter().position(|&k| k == pk)
        {
            uf.focused_idx = pos;
        } else {
            uf.clamp_focus_index(new_vis_keys.len());
        }
    }

    fn clear_unified_feed_selection_internal(&mut self, container_id: TabId) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
        };
        let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return;
        };
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        let focused_key = if uf.is_selected_only() {
            let vis: Vec<&FeedItem> = all_items
                .iter()
                .filter(|it| uf.is_card_selected(it.stable_u64_key()))
                .collect();
            vis.get(uf.focused_idx).map(|it| it.stable_u64_key())
        } else {
            all_items.get(uf.focused_idx).map(FeedItem::stable_u64_key)
        };
        let _ = uf.clear_selection();
        if let Some(fk) = focused_key
            && let Some(pos) = all_items.iter().position(|it| it.stable_u64_key() == fk)
        {
            uf.focused_idx = pos;
        } else {
            uf.clamp_focus_index(all_items.len());
        }
    }

    fn toggle_unified_feed_selected_only_internal(&mut self, container_id: TabId) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
        };
        let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return;
        };
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        if !uf.is_selected_only() && uf.selected_count() == 0 {
            return;
        }
        let prev_key = if uf.is_selected_only() {
            let vis: Vec<&FeedItem> = all_items
                .iter()
                .filter(|it| uf.is_card_selected(it.stable_u64_key()))
                .collect();
            vis.get(uf.focused_idx).map(|it| it.stable_u64_key())
        } else {
            all_items.get(uf.focused_idx).map(FeedItem::stable_u64_key)
        };
        let now_sel_only = uf.toggle_selected_only();
        let new_vis_keys: Vec<u64> = if now_sel_only {
            all_items
                .iter()
                .map(FeedItem::stable_u64_key)
                .filter(|&k| uf.is_card_selected(k))
                .collect()
        } else {
            all_items.iter().map(FeedItem::stable_u64_key).collect()
        };
        if let Some(pk) = prev_key
            && let Some(pos) = new_vis_keys.iter().position(|&k| k == pk)
        {
            uf.focused_idx = pos;
        } else {
            uf.clamp_focus_index(new_vis_keys.len());
        }
    }

    fn current_unix_seconds() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    fn resolve_screenshot_default_path(&self, prep: &PreparedStreamScreenshot) -> PathBuf {
        let dir = if !prep.is_private
            && self.settings.screenshot_storage_mode == ScreenshotStorageMode::RelativeToArchive
            && let Some(ref arch_dir) = prep.archive_screenshots_dir
        {
            arch_dir.clone()
        } else {
            self.settings.effective_screenshots_directory()
        };
        let fname = prep.preformatted_filename.clone().unwrap_or_else(|| {
            self.settings
                .screenshot_filename_config
                .format_filename_utc(&prep.metadata, Self::current_unix_seconds())
        });
        dir.join(fname)
    }

    pub fn prepare_tab_screenshot_snapshot(
        &mut self,
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
        preferred_plugin_id: Option<&str>,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some(wid) = self.workspace.window_containing_tab(tab_id) else {
            return Err("Target tab is no longer open".to_string());
        };
        let Some(win) = self.workspace.window(wid) else {
            return Err("Target window is no longer open".to_string());
        };
        let tree = win.tab_tree();
        let Some(node) = tree.nodes.get(&tab_id) else {
            return Err("Target tab is no longer open".to_string());
        };
        let is_private = tree.is_private_window || node.is_private;
        let is_standalone = self.settings.profile().is_standalone;
        let render_width_override = self.settings.screenshot_render_width;

        match &node.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID {
                    return Err("Screenshots are only available on stream tabs".to_string());
                }
                if !self.router.as_ref().is_plugin_enabled(
                    &route.plugin_id,
                    &self.settings,
                    is_standalone,
                ) {
                    return Err("Plugin is currently disabled".to_string());
                }
                let pid = route.plugin_id.clone();
                let eff_theme = self.settings.content_colors(Some(&pid)).clone();
                let mut ctx = self.make_plugin_update_ctx(Some(wid));
                ctx.active_tab = Some(tab_id);
                ctx.is_private = is_private;
                self.router.as_mut().prepare_plugin_screenshot(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media,
                    tab_id,
                    scope,
                    render_width_override,
                    eff_theme,
                )
            }
            ShellTabKind::Container => {
                if matches!(
                    node.container_view_mode,
                    ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                ) {
                    if let Some(pid) = self
                        .homogeneous_container_plugin(tree, tab_id)
                        .map(|(pid, _)| pid.to_string())
                    {
                        let eff_theme = self.settings.content_colors(Some(&pid)).clone();
                        let mut ctx = self.make_plugin_update_ctx(Some(wid));
                        ctx.active_tab = Some(tab_id);
                        ctx.is_private = is_private;
                        return self.router.as_mut().prepare_plugin_screenshot(
                            &self.workspace,
                            &pid,
                            ctx,
                            &mut self.media,
                            tab_id,
                            scope,
                            render_width_override,
                            eff_theme,
                        );
                    }
                    let fallback_pid = preferred_plugin_id.map(str::to_string).or_else(|| {
                        is_standalone
                            .then(|| {
                                self.router
                                    .as_ref()
                                    .registered_ids()
                                    .into_iter()
                                    .find(|pid| *pid != SYSTEM_PLUGIN_ID)
                                    .map(str::to_string)
                            })
                            .flatten()
                    });
                    if let Some(pid) = fallback_pid {
                        let eff_theme = self.settings.content_colors(Some(&pid)).clone();
                        let mut ctx = self.make_plugin_update_ctx(Some(wid));
                        ctx.active_tab = Some(tab_id);
                        ctx.is_private = is_private;
                        if let Ok(prep) = self.router.as_mut().prepare_plugin_screenshot(
                            &self.workspace,
                            &pid,
                            ctx,
                            &mut self.media,
                            tab_id,
                            scope,
                            render_width_override,
                            eff_theme,
                        ) {
                            return Ok(prep);
                        }
                    }
                }
                self.prepare_unified_feed_screenshot(wid, tab_id, scope)
            }
            ShellTabKind::Blank => Err("Blank tabs have no cards to screenshot".to_string()),
        }
    }

    fn prepare_unified_feed_screenshot(
        &mut self,
        wid: RuntimeWindowId,
        container_id: TabId,
        scope: ScreenshotCaptureScope,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some((folder_title, is_private, win_geom, sidebar_w, all_items, mut stub_reasons)) =
            self.workspace.window(wid).and_then(|win| {
                let tree = win.tab_tree();
                let node = tree.nodes.get(&container_id)?;
                let is_priv = tree.is_private_window || node.is_private;
                let (items, stubs) =
                    self.collect_unfiltered_sorted_unified_feed_items_with_stubs(tree, container_id);
                let sw = if win.geometry.sidebar_visible {
                    self.sidebar_width(wid)
                } else {
                    0.0
                };
                Some((node.title.clone(), is_priv, win.geometry, sw, items, stubs))
            })
        else {
            return Err("Unified Feed container is no longer open".to_string());
        };
        if all_items.is_empty() {
            return Err("Unified Feed has no cards to screenshot".to_string());
        }

        let (card_width_mode, max_card_width) =
            self.effective_unified_feed_card_width(wid, container_id);
        let uf_stream = self
            .unified_feeds
            .entry_or_default(container_id, is_private)
            .clone();

        let target_items: Vec<FeedItem> = match scope {
            ScreenshotCaptureScope::FullStream => {
                if uf_stream.is_selected_only() {
                    all_items
                        .into_iter()
                        .filter(|it| uf_stream.is_card_selected(it.stable_u64_key()))
                        .collect()
                } else {
                    all_items
                }
            }
            ScreenshotCaptureScope::SelectedOrFocused => {
                if uf_stream.selected_count() > 0 {
                    all_items
                        .into_iter()
                        .filter(|it| uf_stream.is_card_selected(it.stable_u64_key()))
                        .collect()
                } else {
                    let vis_items: Vec<FeedItem> = if uf_stream.is_selected_only() {
                        all_items
                            .into_iter()
                            .filter(|it| uf_stream.is_card_selected(it.stable_u64_key()))
                            .collect()
                    } else {
                        all_items
                    };
                    let idx = uf_stream
                        .focused_idx
                        .min(vis_items.len().saturating_sub(1));
                    vis_items.get(idx).cloned().into_iter().collect()
                }
            }
        };
        if target_items.is_empty() {
            return Err("No cards matched screenshot selection".to_string());
        }

        let content_w = (win_geom.width - sidebar_w).max(360.0);
        let render_width = scry_core::normalize_screenshot_render_width(
            self.settings.screenshot_render_width,
        )
        .map(|px| px as f32)
        .unwrap_or_else(|| {
            if uf_stream.viewport_width > 200.0 {
                uf_stream.viewport_width
            } else {
                content_w
            }
        });
        let render_height = if uf_stream.viewport_height > 120.0 {
            uf_stream.viewport_height
        } else {
            win_geom.height.max(480.0)
        };
        let item_ids: Vec<u64> = target_items
            .iter()
            .map(FeedItem::stable_u64_key)
            .collect();
        stub_reasons.retain(|k, _| {
            !uf_stream.is_filter_stub_expanded(*k) && item_ids.contains(k)
        });
        let crop_to_content_width = matches!(
            card_width_mode,
            scry_core::CardWidthMode::Tight | scry_core::CardWidthMode::Fixed
        ) && self.settings.screenshot_render_width.is_none();
        let job = UnifiedFeedScreenshotJob {
            container_id,
            items: target_items,
            collapsed_stub_reasons: stub_reasons,
            stream: uf_stream,
            render_width,
            render_height,
            font_scale: self.settings.ui_scale
                * self.settings.shell_settings().effective_post_font_scale(),
            card_width_mode,
            max_card_width,
            crop_to_content_width,
            effective_theme: self.settings.global_colors().clone(),
            is_private,
        };
        Ok(PreparedStreamScreenshot {
            plugin_id: UNIFIED_FEED_SCREENSHOT_PLUGIN_ID.to_string(),
            tab_id: container_id,
            is_private,
            metadata: ScreenshotFilenameContext {
                plugin: "feed".to_string(),
                site: "scry".to_string(),
                collection: "feed".to_string(),
                stream: container_id.to_string(),
                author: String::new(),
                title: folder_title,
                mode: "unified-feed".to_string(),
                scope,
                item_ids,
                is_container: true,
            },
            preformatted_filename: None,
            archive_screenshots_dir: None,
            payload: Box::new(job),
        })
    }

    fn start_save_screenshot_as_internal(
        &mut self,
        tab_id: TabId,
        preferred_plugin_id: Option<&str>,
    ) -> HostEffects {
        let prep = match self.prepare_tab_screenshot_snapshot(
            tab_id,
            ScreenshotCaptureScope::SelectedOrFocused,
            preferred_plugin_id,
        ) {
            Ok(p) => p,
            Err(err) => {
                let seq = self.next_screenshot_seq;
                self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
                let msg = format!("⚠ {err}");
                if let Some(pid) = preferred_plugin_id {
                    self.router
                        .as_mut()
                        .notify_plugin_screenshot_status(pid, tab_id, Some(&msg), false);
                }
                self.tab_screenshot_statuses
                    .insert(tab_id, (msg, Some(Instant::now() + Duration::from_secs(3)), seq));
                return HostEffects::none();
            }
        };

        if let Some(staged) = self.staged_save_screenshot_path.take() {
            return self.enqueue_prepared_screenshot(prep, Some(staged));
        }

        let default_path = self.resolve_screenshot_default_path(&prep);
        if self.settings.profile().is_sandboxed || !self.capabilities.native_file_dialogs {
            return self.enqueue_prepared_screenshot(prep, Some(default_path));
        }

        let mut fx = HostEffects::none();
        fx.settings_pickers.push(SettingsPickerKind::SaveScreenshotAs {
            tab_id,
            default_path,
        });
        fx
    }

    fn start_tab_screenshot_internal(
        &mut self,
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
        explicit_dest: Option<PathBuf>,
        preferred_plugin_id: Option<&str>,
    ) -> HostEffects {
        match self.prepare_tab_screenshot_snapshot(tab_id, scope, preferred_plugin_id) {
            Ok(prep) => self.enqueue_prepared_screenshot(prep, explicit_dest),
            Err(err) => {
                let seq = self.next_screenshot_seq;
                self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
                let msg = format!("⚠ {err}");
                if let Some(pid) = preferred_plugin_id {
                    self.router
                        .as_mut()
                        .notify_plugin_screenshot_status(pid, tab_id, Some(&msg), false);
                }
                self.tab_screenshot_statuses
                    .insert(tab_id, (msg, Some(Instant::now() + Duration::from_secs(3)), seq));
                HostEffects::none()
            }
        }
    }

    fn enqueue_prepared_screenshot(
        &mut self,
        prep: PreparedStreamScreenshot,
        explicit_dest: Option<PathBuf>,
    ) -> HostEffects {
        let seq = self.next_screenshot_seq;
        self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
        let tab_id = prep.tab_id;
        let is_private = prep.is_private;

        let (save_to_disk, copy_to_clipboard) = if explicit_dest.is_some() {
            (true, false)
        } else if is_private {
            // PrivateTab safety: NEVER auto-write screenshots to disk!
            (false, self.settings.screenshot_copy_to_clipboard)
        } else {
            (
                self.settings.screenshot_save_to_disk,
                self.settings.screenshot_copy_to_clipboard,
            )
        };

        if !save_to_disk && !copy_to_clipboard {
            let msg = if is_private {
                "⚠ Enable Copy to Clipboard or use Save Screenshot As… in Private Tabs".to_string()
            } else {
                "⚠ Screenshot outputs are disabled in Settings → Screenshots".to_string()
            };
            self.router.as_mut().notify_plugin_screenshot_status(
                &prep.plugin_id,
                tab_id,
                Some(&msg),
                false,
            );
            self.tab_screenshot_statuses.insert(
                tab_id,
                (msg, Some(Instant::now() + Duration::from_secs(3)), seq),
            );
            return HostEffects::none();
        }

        if !self.capabilities.offscreen_capture {
            let msg = "⚠ Offscreen screenshot capture disabled by host capabilities".to_string();
            self.router.as_mut().notify_plugin_screenshot_status(
                &prep.plugin_id,
                tab_id,
                Some(&msg),
                false,
            );
            self.tab_screenshot_statuses.insert(
                tab_id,
                (msg, Some(Instant::now() + Duration::from_secs(3)), seq),
            );
            return HostEffects::none();
        }

        let private_epoch = self.private_screenshot_epoch.load(Ordering::Acquire);
        if is_private && copy_to_clipboard {
            self.clipboard_holds_private_screenshot = true;
        }
        self.tab_screenshot_statuses
            .insert(tab_id, ("⏳ Capturing screenshot...".to_string(), None, seq));
        self.router.as_mut().notify_plugin_screenshot_status(
            &prep.plugin_id,
            tab_id,
            Some("⏳ Capturing screenshot..."),
            true,
        );

        let target_dest = explicit_dest.or_else(|| {
            save_to_disk.then(|| self.resolve_screenshot_default_path(&prep))
        });
        let epoch_arc = Arc::clone(&self.private_screenshot_epoch);
        let plugin_id = prep.plugin_id;
        let pid_for_cb = plugin_id.clone();
        let req = PluginScreenshotRequest {
            tab_id: Some(tab_id),
            payload: prep.payload,
            on_complete: Box::new(move |res| {
                if is_private && epoch_arc.load(Ordering::Acquire) != private_epoch {
                    return RouterMessage::new(
                        SYSTEM_PLUGIN_ID,
                        ShellScreenshotCompletion {
                            seq,
                            plugin_id: pid_for_cb,
                            tab_id,
                            is_private,
                            private_epoch,
                            cancelled: true,
                            copy_to_clipboard,
                            saved_path: None,
                            persist_err: None,
                            clipboard_rgba: None,
                            render_err: None,
                        },
                    );
                }
                match res {
                    Ok(rendered) => {
                        let mut saved_path = None;
                        let mut persist_err = None;
                        if let Some(dest) = target_dest {
                            match write_atomic_0600(&dest, &rendered.png_bytes) {
                                Ok(()) => saved_path = Some(dest),
                                Err(e) => persist_err = Some(e),
                            }
                        }
                        let clipboard_rgba = copy_to_clipboard.then_some((
                            rendered.width,
                            rendered.height,
                            rendered.rgba,
                        ));
                        RouterMessage::new(
                            SYSTEM_PLUGIN_ID,
                            ShellScreenshotCompletion {
                                seq,
                                plugin_id: pid_for_cb,
                                tab_id,
                                is_private,
                                private_epoch,
                                cancelled: false,
                                copy_to_clipboard,
                                saved_path,
                                persist_err,
                                clipboard_rgba,
                                render_err: None,
                            },
                        )
                    }
                    Err(err) => RouterMessage::new(
                        SYSTEM_PLUGIN_ID,
                        ShellScreenshotCompletion {
                            seq,
                            plugin_id: pid_for_cb,
                            tab_id,
                            is_private,
                            private_epoch,
                            cancelled: false,
                            copy_to_clipboard,
                            saved_path: None,
                            persist_err: None,
                            clipboard_rgba: None,
                            render_err: Some(err),
                        },
                    ),
                }
            }),
        };

        let mut fx = HostEffects::none();
        fx.screenshot_requests.push((plugin_id, req));
        fx
    }

    fn finish_stream_screenshot_completion(
        &mut self,
        comp: ShellScreenshotCompletion,
    ) -> HostEffects {
        if comp.cancelled
            || (comp.is_private
                && comp.private_epoch != self.private_screenshot_epoch.load(Ordering::Acquire))
        {
            if self
                .tab_screenshot_statuses
                .get(&comp.tab_id)
                .is_some_and(|(_, _, s)| *s == comp.seq)
            {
                self.tab_screenshot_statuses.remove(&comp.tab_id);
                self.router.as_mut().notify_plugin_screenshot_status(
                    &comp.plugin_id,
                    comp.tab_id,
                    None,
                    false,
                );
            }
            return HostEffects::none();
        }

        let mut fx = HostEffects::none();
        if comp.copy_to_clipboard && comp.seq >= self.latest_clipboard_screenshot_seq {
            self.latest_clipboard_screenshot_seq = comp.seq;
            if let Some((width, height, rgba)) = comp.clipboard_rgba.clone() {
                self.clipboard_holds_private_screenshot = comp.is_private;
                let payload = ClipboardPayload::RgbaImage {
                    width,
                    height,
                    rgba,
                };
                self.sandbox_clipboard = Some(payload.clone());
                self.router
                    .as_mut()
                    .notify_plugin_screenshot_clipboard(&comp.plugin_id, &payload);
                if self.capabilities.image_clipboard {
                    fx.clipboard_writes.push(payload);
                }
            }
        }

        let latest_for_tab = self
            .latest_toast_screenshot_seq
            .get(&comp.tab_id)
            .copied()
            .unwrap_or(0);
        if comp.seq >= latest_for_tab {
            self.latest_toast_screenshot_seq
                .insert(comp.tab_id, comp.seq);
            let status_msg = if let Some(err) = comp.render_err.or(comp.persist_err) {
                format!("⚠ Screenshot failed: {err}")
            } else {
                let fname = comp
                    .saved_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "screenshot.png".to_string());
                match (comp.saved_path.is_some(), comp.copy_to_clipboard) {
                    (true, true) => format!("📸 Saved & Copied ({fname})"),
                    (true, false) => format!("📸 Saved {fname}"),
                    (false, true) => "📸 Copied to clipboard".to_string(),
                    (false, false) => "📸 Screenshot complete".to_string(),
                }
            };
            self.router.as_mut().notify_plugin_screenshot_status(
                &comp.plugin_id,
                comp.tab_id,
                Some(&status_msg),
                false,
            );
            self.tab_screenshot_statuses.insert(
                comp.tab_id,
                (
                    status_msg,
                    Some(Instant::now() + Duration::from_secs(3)),
                    comp.seq,
                ),
            );
        }

        fx
    }
}
