use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bough_core::{
    CompiledKeybinds, CompiledPluginKeybinds, ContainerViewMode, DockablePanelPrefs, DomainKey,
    DomainNamedKey, ExternalOpenRequest, FeedItem, HistoryDirection, HistoryPruneOp,
    KeyPressInput, KeySequenceState, MediaExpansionMode, NavAction, PluginTabStore, RouteMeta,
    STREAM_ACTION_ACTIVATE, STREAM_ACTION_BOTTOM, STREAM_ACTION_NEXT, STREAM_ACTION_PREV,
    STREAM_ACTION_TOP, STREAM_ACTION_ZOOM_MEDIA, SequenceMatchOutcome, ShellCommand, ShellSettings,
    ShellTabKind, SubtreeDropPos, TabId, TabModifyOp, TabStep, TabTree, TreeArrange,
    WindowGeometry, WorkspaceEffects, WorkspaceWindow, matching_feed_item_indices,
    sort_feed_items_chronologically,
};
use bough_runtime::{RuntimeCliOutcome, resolve_and_dispatch_cli};
use iced::widget::{Space, column, container, mouse_area, row};
use iced::{Element, Length, Subscription, Task, Widget};

use crate::default_views::{
    DefaultViewMessage, UnifiedFeedViewContext, build_container_mode_bar,
    estimate_unified_feed_item_heights_with_search, unified_feed_card_id,
    unified_feed_scroller_id, view_blank_tab, view_container_overview_with_bar_and_scroll,
    view_container_unified_feed, view_dormant_plugin_tab, view_unclaimed_url_tab,
};
use crate::virtual_stream::VirtualStreamController;
use crate::dockable_panel::{
    DockableDragOutcome, DockablePanelAction, DockablePanelId, DockablePanelState,
    view_detached_panel, view_docked_panel,
};
use crate::input_capture::{
    capture_focused_keyboard, focus_and_select_all, key_press_input_from_iced,
};
use crate::ipc::{ipc_listener_subscription, try_forward_for_profile};
use crate::media::{MediaCache, MediaCacheEpoch};
use crate::plugin::{
    ClipboardReadData, ClipboardReadKind, CrossUrlMode, CrossUrlRequest, FocusTarget, PluginEvent,
    PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginPanelAction, PluginRoute,
    PluginUpdateContext, PluginViewContext, RegisteredPluginTypes, SYSTEM_PLUGIN_ID,
    SettingsStatus,
};
use crate::profile::{ShellProfile, execute_file_dialog_spec};
use crate::router::{RouterHeaderAction, RouterMessage, ViewRouter};
use crate::search_bar::{
    SearchBar, SearchBarMessage, SearchStatus, TabSearchState, bottom_search_input_id,
};
use crate::settings_controller::{
    IcedSettingsChrome, SettingsController, SettingsControllerIcedExt, SettingsEvent,
    SettingsOutcome, SettingsSurface, run_settings_picker_task,
};
use crate::settings_view::PendingSettingsReset;
use crate::sidebar::{
    DropPosition, DropTarget, Sidebar, SidebarMessage, SidebarViewParams, TabBlinkState,
    sidebar_url_input_id, tab_rename_input_id,
};
use crate::theme::{AppPalette, palette_to_iced_theme};
use crate::workspace::{RuntimeWindowId, ShellWorkspace, WindowChrome, WindowIdBijection};

const MIN_SIDEBAR_WIDTH: f32 = 140.0;
const MAX_SIDEBAR_WIDTH: f32 = 700.0;

#[derive(Debug, Clone)]
pub enum ShellMessage {
    Sidebar(SidebarMessage<RouterHeaderAction>),
    SearchBar(SearchBarMessage),
    DefaultView(DefaultViewMessage),
    Settings(SettingsEvent),
    SettingsWindowOpened(iced::window::Id),
    Plugin(RouterMessage),
    ShellCmd(ShellCommand),
    ExternalOpen(ExternalOpenRequest),
    KeyPressed {
        window_id: Option<iced::window::Id>,
        input: KeyPressInput,
        is_input_focused: bool,
    },
    ModifiersChanged(iced::keyboard::Modifiers),
    MouseBack(Option<iced::window::Id>),
    MouseForward(Option<iced::window::Id>),
    FileDropped(iced::window::Id, PathBuf),
    SidebarResizeStarted,
    SidebarResized(f32),
    SidebarResizeEnded,
    SidebarWidthReset,
    DragCursorMoved {
        window_id: iced::window::Id,
        position: iced::Point,
    },
    DragCursorLeftWindow(iced::window::Id),
    DockablePanel {
        window_id: Option<iced::window::Id>,
        panel_id: DockablePanelId,
        action: DockablePanelAction,
    },
    DockablePanelCursorMoved {
        window_id: iced::window::Id,
        position: iced::Point,
    },
    DockablePanelPointerReleased,
    TabBlinkTick,
    MainWindowOpened(iced::window::Id),
    AppWindowOpened(iced::window::Id),
    DetachedPanelWindowOpened(iced::window::Id),
    WindowOpened {
        window_id: iced::window::Id,
        position: Option<iced::Point>,
        scale_factor: f32,
    },
    WindowPositionUpdated {
        window_id: iced::window::Id,
        position: Option<iced::Point>,
    },
    WindowRescaled {
        window_id: iced::window::Id,
        scale_factor: f32,
    },
    WindowResized {
        window_id: iced::window::Id,
        width: f32,
        height: f32,
    },
    WindowCloseRequested(iced::window::Id),
    WindowClosed(iced::window::Id),
    WindowFocused(iced::window::Id),
    WindowScoped(iced::window::Id, Box<ShellMessage>),
    AsyncMediaReady,
    DirectGpuAllocated {
        key: bough_core::MediaKey,
        epoch: MediaCacheEpoch,
        handle: iced::widget::image::Handle,
        result: Result<iced::advanced::image::Allocation, iced::advanced::image::Error>,
    },
}

struct IcedScreenshotSlot {
    reply: std::sync::Mutex<Option<RouterMessage>>,
    is_done: std::sync::atomic::AtomicBool,
    notify: tokio::sync::Notify,
}

impl IcedScreenshotSlot {
    fn new() -> Self {
        Self {
            reply: std::sync::Mutex::new(None),
            is_done: std::sync::atomic::AtomicBool::new(false),
            notify: tokio::sync::Notify::new(),
        }
    }

    fn finish(&self, reply: Option<RouterMessage>) {
        let mut guard = self.reply.lock().unwrap_or_else(|e| e.into_inner());
        *guard = reply;
        self.is_done
            .store(true, std::sync::atomic::Ordering::Release);
        drop(guard);
        self.notify.notify_waiters();
    }

    fn take_sync(&self) -> Option<RouterMessage> {
        self.reply.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn has_unconsumed(&self) -> bool {
        self.reply
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    async fn wait_and_take_async(self: std::sync::Arc<Self>) -> Option<RouterMessage> {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(msg) = self.take_sync() {
                return Some(msg);
            }
            if self.is_done.load(std::sync::atomic::Ordering::Acquire) {
                return self.take_sync();
            }
            notified.await;
        }
    }
}

#[derive(Default)]
struct IcedScreenshotQueueState {
    in_flight: usize,
    aborted: bool,
    all_slots: std::collections::VecDeque<std::sync::Arc<IcedScreenshotSlot>>,
    completed_order: std::collections::VecDeque<std::sync::Arc<IcedScreenshotSlot>>,
}

#[derive(Default)]
struct IcedScreenshotQueue {
    state: std::sync::Mutex<IcedScreenshotQueueState>,
    cvar: std::sync::Condvar,
}

impl IcedScreenshotQueue {
    fn is_aborted(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .aborted
    }

    fn pending_count(&self) -> usize {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let unconsumed = guard
            .completed_order
            .iter()
            .filter(|s| s.has_unconsumed())
            .count();
        guard.in_flight.saturating_add(unconsumed)
    }

    fn prune_finished(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.completed_order.retain(|s| s.has_unconsumed());
        guard.all_slots.retain(|s| {
            !s.is_done.load(std::sync::atomic::Ordering::Acquire) || s.has_unconsumed()
        });
    }

    fn drain_ready_replies(&self) -> Vec<RouterMessage> {
        let slots: Vec<std::sync::Arc<IcedScreenshotSlot>> = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let drained: Vec<_> = guard.completed_order.drain(..).collect();
            guard
                .all_slots
                .retain(|s| !s.is_done.load(std::sync::atomic::Ordering::Acquire));
            drained
        };
        let mut out = Vec::with_capacity(slots.len());
        for slot in slots {
            if let Some(msg) = slot.take_sync() {
                out.push(msg);
            }
        }
        out
    }

    fn wait_in_flight_idle(&self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while guard.in_flight > 0 {
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            let (next_guard, res) = self
                .cvar
                .wait_timeout(guard, deadline.saturating_duration_since(now))
                .unwrap_or_else(|e| e.into_inner());
            guard = next_guard;
            if res.timed_out() && guard.in_flight > 0 {
                return false;
            }
        }
        true
    }

    fn abort_and_wait(&self) {
        let slots: Vec<std::sync::Arc<IcedScreenshotSlot>> = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.aborted = true;
            guard.completed_order.clear();
            guard.all_slots.drain(..).collect()
        };
        for slot in slots {
            slot.finish(None);
        }
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while guard.in_flight > 0 {
            guard = self.cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }
}

struct IcedScreenshotInFlightGuard {
    queue: std::sync::Arc<IcedScreenshotQueue>,
}

impl IcedScreenshotInFlightGuard {
    fn acquire(
        queue: &std::sync::Arc<IcedScreenshotQueue>,
        slot: &std::sync::Arc<IcedScreenshotSlot>,
    ) -> Self {
        let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.in_flight = guard.in_flight.saturating_add(1);
        guard.all_slots.push_back(std::sync::Arc::clone(slot));
        drop(guard);
        Self {
            queue: std::sync::Arc::clone(queue),
        }
    }
}

impl Drop for IcedScreenshotInFlightGuard {
    fn drop(&mut self) {
        let mut guard = self.queue.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.in_flight = guard.in_flight.saturating_sub(1);
        drop(guard);
        self.queue.cvar.notify_all();
    }
}

/// Unified multi-window Tree Style Tab desktop browser shell hosting one or more [`ViewPlugin`]s.
/// Both multi-plugin `bough` and standalone single-plugin builds (`rschan`) run on this exact struct.
pub struct BrowserShell {
    pub(crate) capabilities: bough_runtime::HostCapabilities,
    pub(crate) settings: SettingsController,
    pub(crate) settings_chrome: IcedSettingsChrome,
    pub(crate) router: ViewRouter,
    pub(crate) workspace: ShellWorkspace,
    pub(crate) window_ids: WindowIdBijection,
    pub(crate) chrome: HashMap<RuntimeWindowId, WindowChrome>,
    pub(crate) window_scale_factors: HashMap<iced::window::Id, f32>,
    pub(crate) primary_os_window_opened: bool,
    pub(crate) media_cache: MediaCache,
    pub(crate) dockable_panels: HashMap<DockablePanelId, DockablePanelState>,
    pub(crate) pending_panel_interaction: Option<(DockablePanelId, bool)>,
    pub(crate) pending_drag_tab: Option<TabId>,
    pub(crate) pending_drag_origin: Option<iced::Point>,
    pub(crate) dragged_tab: Option<TabId>,
    pub(crate) dragged_source_window: Option<iced::window::Id>,
    pub(crate) drop_target: Option<DropTarget>,
    pub(crate) drop_target_window: Option<iced::window::Id>,
    pub(crate) drag_outside_sidebar: bool,
    pub(crate) is_resizing_sidebar: bool,
    pub(crate) tab_blink: Option<TabBlinkState>,
    pub(crate) current_modifiers: iced::keyboard::Modifiers,
    pub(crate) key_seq_state: KeySequenceState,
    pub(crate) search_states: HashMap<TabId, TabSearchState>,
    pub(crate) unified_feeds: PluginTabStore<VirtualStreamController<()>>,
    pub(crate) empty_unified_feed: VirtualStreamController<()>,
    pub(crate) last_clipboard_content: Option<iced::clipboard::Content>,
    screenshot_queue: std::sync::Arc<IcedScreenshotQueue>,
}

impl Drop for BrowserShell {
    fn drop(&mut self) {
        self.screenshot_queue.abort_and_wait();
    }
}

impl BrowserShell {
    fn ensure_iced_toolkit_profile(profile: ShellProfile) -> ShellProfile {
        if profile.toolkit_id == bough_runtime::DEFAULT_TOOLKIT_ID {
            profile.with_toolkit_id("iced")
        } else {
            profile
        }
    }

    /// Unified application entry point for both multi-plugin `bough` and single-plugin standalone binaries.
    /// Initializes structured tracing + panic logging, parses `--profile-dir` and dynamic plugin CLI
    /// subcommands before launching `iced`, forwards URLs over single-instance Unix socket IPC when
    /// another instance is active, and runs `iced::daemon`.
    pub fn run(
        profile: ShellProfile,
        build_router: impl Fn() -> ViewRouter + Send + Sync + 'static,
    ) -> iced::Result {
        let profile = Self::ensure_iced_toolkit_profile(profile);
        let default_filter = format!(
            "warn,wgpu_hal=error,{}=info,bough=info,bough_core=info,bough_runtime=info,bough_iced=info,bough_plugin_chan=info,bough_plugin_notes=info",
            profile.app_id.replace('-', "_")
        );
        let _ = tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_filter)),
            )
            .try_init();

        let hook_app_id = profile.app_id.clone();
        std::panic::set_hook(Box::new(move |info| {
            let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
                *s
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.as_str()
            } else {
                "unknown panic payload"
            };
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown location".to_string());
            tracing::error!(app = %hook_app_id, location = %loc, message = %msg, "caught panic");
        }));

        let raw_args: Vec<String> = std::env::args().skip(1).collect();
        let router = build_router();
        match resolve_and_dispatch_cli(&router, profile, &raw_args) {
            Ok(RuntimeCliOutcome::Help(help)) => {
                print!("{help}");
                Ok(())
            }
            Ok(RuntimeCliOutcome::SubcommandExecuted) => Ok(()),
            Ok(RuntimeCliOutcome::GuiLaunch {
                profile,
                request: ext_req,
            }) => {
                let profile = *profile;
                if try_forward_for_profile(&profile, &ext_req) {
                    return Ok(());
                }
                let initial_req = (!ext_req.is_empty_default()).then_some(ext_req);
                let init_ui_font_pt = ShellSettings::load_from(&profile.shell_settings_path())
                    .map(|s| s.ui_font_size)
                    .unwrap_or(bough_core::DEFAULT_UI_FONT_SIZE_PT);
                iced::daemon(
                    move || {
                        BrowserShell::boot_daemon(
                            profile.clone(),
                            build_router(),
                            initial_req.clone(),
                        )
                    },
                    BrowserShell::update,
                    BrowserShell::view_window,
                )
                .settings(iced::Settings {
                    text_size: iced::Pixels(f32::from(init_ui_font_pt)),
                    ..Default::default()
                })
                .title(BrowserShell::window_title)
                .theme(BrowserShell::theme)
                .scale_factor(BrowserShell::daemon_scale_factor)
                .subscription(BrowserShell::subscription)
                .run()
            }
            Err((code, msg)) => {
                if !msg.is_empty() {
                    tracing::error!(message = %msg, "invalid command-line arguments");
                    eprint!("{msg}");
                }
                std::process::exit(code);
            }
        }
    }

    pub fn new(profile: ShellProfile, mut router: ViewRouter) -> (Self, Task<ShellMessage>) {
        let profile = Self::ensure_iced_toolkit_profile(profile);
        let settings = SettingsController::load(profile);
        let init_geom = WindowGeometry {
            width: settings.window_width.max(480.0),
            height: settings.window_height.max(360.0),
            sidebar_visible: true,
        };
        let (workspace, startup_fx) =
            if let Some((ws, fx)) = Self::load_workspace_from_settings(&settings, init_geom) {
                (ws, fx)
            } else {
                let tree = router.default_tree(settings.profile().is_standalone);
                ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, init_geom)
            };
        Self::new_with_settings_and_workspace(settings, router, workspace, startup_fx)
    }

    pub fn new_private(profile: ShellProfile, router: ViewRouter) -> (Self, Task<ShellMessage>) {
        let mut tree = TabTree::new_private_window();
        tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        Self::new_with_tree(profile, router, tree)
    }

    pub fn new_with_tree(
        profile: ShellProfile,
        router: ViewRouter,
        tab_tree: TabTree<PluginRoute>,
    ) -> (Self, Task<ShellMessage>) {
        let profile = Self::ensure_iced_toolkit_profile(profile);
        let settings = SettingsController::load(profile);
        let init_geom = WindowGeometry {
            width: settings.window_width.max(480.0),
            height: settings.window_height.max(360.0),
            sidebar_visible: true,
        };
        let (workspace, startup_fx) =
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tab_tree, init_geom);
        Self::new_with_settings_and_workspace(settings, router, workspace, startup_fx)
    }

    fn new_with_settings_and_workspace(
        settings: SettingsController,
        mut router: ViewRouter,
        workspace: ShellWorkspace,
        startup_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> (Self, Task<ShellMessage>) {
        let init_plugins_task = router
            .init_all(settings.profile(), &settings)
            .map(ShellMessage::Plugin);
        let settings_chrome = IcedSettingsChrome::from_controller(&settings);

        let open_multi_os_windows = workspace.len() > 1;
        let mut shell = Self {
            capabilities: bough_runtime::HostCapabilities::desktop(),
            settings,
            settings_chrome,
            router,
            workspace,
            window_ids: WindowIdBijection::default(),
            chrome: HashMap::new(),
            window_scale_factors: HashMap::new(),
            primary_os_window_opened: false,
            media_cache: MediaCache::new(),
            dockable_panels: HashMap::new(),
            pending_panel_interaction: None,
            pending_drag_tab: None,
            pending_drag_origin: None,
            dragged_tab: None,
            dragged_source_window: None,
            drop_target: None,
            drop_target_window: None,
            drag_outside_sidebar: false,
            is_resizing_sidebar: false,
            tab_blink: None,
            current_modifiers: iced::keyboard::Modifiers::empty(),
            key_seq_state: KeySequenceState::default(),
            search_states: HashMap::new(),
            unified_feeds: PluginTabStore::new(),
            empty_unified_feed: VirtualStreamController::new(),
            last_clipboard_content: None,
            screenshot_queue: std::sync::Arc::new(IcedScreenshotQueue::default()),
        };

        shell.sync_smooth_scrolling_prefs();
        let commit_task = shell.commit_inner(startup_fx, open_multi_os_windows, false);
        (shell, Task::batch(vec![init_plugins_task, commit_task]))
    }

    pub fn boot_daemon(
        profile: ShellProfile,
        router: ViewRouter,
        initial_open: Option<ExternalOpenRequest>,
    ) -> (Self, Task<ShellMessage>) {
        if let Some(ref req) = initial_open
            && req.private_window
        {
            return Self::boot_daemon_private(profile, router, initial_open);
        }
        let (mut shell, init_task) = Self::new(profile, router);
        shell.set_progressive_media(true);
        let open_task = shell.ensure_main_window_opened();
        let mut tasks = vec![open_task, init_task];
        if let Some(mut req) = initial_open {
            req.new_window = false;
            if !req.urls.is_empty() || req.private_tab {
                tasks.push(shell.handle_external_open(req));
            }
        }
        (shell, Task::batch(tasks))
    }

    pub fn boot_daemon_private(
        profile: ShellProfile,
        router: ViewRouter,
        initial_open: Option<ExternalOpenRequest>,
    ) -> (Self, Task<ShellMessage>) {
        let (mut shell, init_task) = Self::new_private(profile, router);
        shell.set_progressive_media(true);
        let open_task = shell.ensure_main_window_opened();
        let mut tasks = vec![open_task, init_task];
        if let Some(req) = initial_open
            && !req.urls.is_empty()
            && let Some(wid) = shell.workspace.focused_id()
        {
            tasks.push(shell.open_external_urls_in_window(wid, &req.urls, true, !req.background));
        }
        (shell, Task::batch(tasks))
    }

    // --- Public Accessors & Query Helpers ---

    fn to_runtime_wid(&self, window_id: iced::window::Id) -> Option<RuntimeWindowId> {
        self.window_ids.to_runtime(window_id)
    }

    fn to_iced_wid(&self, runtime_id: RuntimeWindowId) -> Option<iced::window::Id> {
        self.window_ids.to_iced(runtime_id)
    }

    pub fn profile(&self) -> &ShellProfile {
        self.settings.profile()
    }

    pub fn capabilities(&self) -> bough_runtime::HostCapabilities {
        self.capabilities
    }

    pub fn set_capabilities(&mut self, capabilities: bough_runtime::HostCapabilities) {
        self.capabilities = capabilities;
        if !self.can_open_settings_window() && self.settings.is_window_open() {
            let _ = self.settings_chrome.close_window::<ShellMessage>(&mut self.settings);
        }
        if !self.can_detach_panels() {
            for st in self.dockable_panels.values_mut() {
                st.is_detached = false;
                st.detached_window_id = None;
            }
            self.sync_plugins_open_panels();
        }
    }

    pub fn with_capabilities(mut self, capabilities: bough_runtime::HostCapabilities) -> Self {
        self.set_capabilities(capabilities);
        self
    }

    fn can_open_settings_window(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    fn can_detach_panels(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    pub fn shell_settings(&self) -> &ShellSettings {
        &self.settings
    }

    pub fn settings(&self) -> &SettingsController {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut SettingsController {
        &mut self.settings
    }

    /// Runs a [`SettingsController`] state transition against `self.router` and coordinates all
    /// resulting [`SettingsOutcome`] side effects (plugin rebinding, tab activation, session save,
    /// history clearing, or async I/O tasks).
    pub fn apply_settings(
        &mut self,
        f: impl FnOnce(&mut SettingsController, &mut ViewRouter) -> SettingsOutcome,
    ) -> Task<ShellMessage> {
        let out = f(&mut self.settings, &mut self.router);
        self.apply_settings_outcome(out)
    }

    pub fn router(&self) -> &ViewRouter {
        &self.router
    }

    pub fn router_mut(&mut self) -> &mut ViewRouter {
        &mut self.router
    }

    pub fn workspace(&self) -> &ShellWorkspace {
        &self.workspace
    }

    pub fn focused_window(&self) -> Option<&WorkspaceWindow<PluginRoute>> {
        self.workspace.focused_window()
    }

    pub fn chrome(&self, window_id: iced::window::Id) -> Option<&WindowChrome> {
        self.to_runtime_wid(window_id)
            .and_then(|rid| self.chrome.get(&rid))
    }

    pub fn focused_chrome(&self) -> Option<&WindowChrome> {
        self.workspace
            .focused_id()
            .and_then(|wid| self.chrome.get(&wid))
    }

    pub fn focused_tree(&self) -> Option<&TabTree<PluginRoute>> {
        self.workspace.focused_window().map(|w| w.tab_tree())
    }

    pub fn focused_window_id(&self) -> Option<iced::window::Id> {
        self.workspace
            .focused_id()
            .and_then(|rid| self.to_iced_wid(rid))
    }

    pub fn primary_window_id(&self) -> Option<iced::window::Id> {
        self.workspace
            .primary_id()
            .and_then(|rid| self.to_iced_wid(rid))
    }

    pub fn window(&self, id: iced::window::Id) -> Option<&WorkspaceWindow<PluginRoute>> {
        self.to_runtime_wid(id)
            .and_then(|rid| self.workspace.window(rid))
    }

    pub fn window_ids(&self) -> &[iced::window::Id] {
        self.window_ids.ordered_iced_ids()
    }

    /// Returns the tracked HiDPI physical pixel scale factor for `window_id`, defaulting to `1.0`
    /// before the OS emits `Opened` / `Rescaled` or in headless renders.
    pub fn window_scale_factor(&self, window_id: iced::window::Id) -> f32 {
        self.window_scale_factors
            .get(&window_id)
            .copied()
            .unwrap_or(1.0)
    }

    pub fn ui_scale(&self) -> f32 {
        bough_core::normalize_ui_scale(self.settings.shell_settings().ui_scale)
    }

    fn daemon_scale_factor(&self, _window_id: iced::window::Id) -> f32 {
        self.ui_scale()
    }

    fn normalize_scale_factor(scale_factor: f32) -> f32 {
        if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor.clamp(0.25, 8.0)
        } else {
            1.0
        }
    }

    /// Applies a [`TabModifyOp`] to the focused window and commits all resulting [`WorkspaceEffects`]
    /// through [`ViewRouter::reconcile`] and session persistence, returning `(affected_tab, task)`.
    pub fn modify_focused_tab(
        &mut self,
        op: TabModifyOp<PluginRoute>,
    ) -> (Option<TabId>, Task<ShellMessage>) {
        let Some(wid) = self.workspace.focused_id() else {
            return (None, Task::none());
        };
        let fx = self.workspace.modify_tab(wid, op);
        let affected = fx.affected_tab;
        let task = self.commit(fx);
        (affected, task)
    }

    /// Sets sidebar visibility on the focused window and commits session persistence if needed.
    pub fn set_focused_sidebar_visible(&mut self, visible: bool) -> Task<ShellMessage> {
        let Some(wid) = self.workspace.focused_id() else {
            return Task::none();
        };
        let Some(mut geom) = self.workspace.window(wid).map(|w| w.geometry) else {
            return Task::none();
        };
        geom.sidebar_visible = visible;
        let fx = self.workspace.set_window_geometry(wid, geom);
        self.commit(fx)
    }

    pub fn active_url_input(&self) -> &str {
        self.focused_chrome()
            .map(|c| c.sidebar_url_input.as_str())
            .unwrap_or("")
    }

    pub fn is_sidebar_visible(&self) -> bool {
        self.workspace
            .focused_window()
            .map(|w| w.geometry.sidebar_visible)
            .unwrap_or(true)
    }

    pub fn is_search_open(&self) -> bool {
        self.focused_chrome()
            .map(|c| c.is_search_open)
            .unwrap_or(false)
    }

    pub fn is_history_open(&self) -> bool {
        self.focused_chrome()
            .map(|c| c.is_history_open)
            .unwrap_or(false)
    }

    pub fn is_settings_window_open(&self) -> bool {
        self.settings.is_window_open()
    }

    pub fn settings_window_id(&self) -> Option<iced::window::Id> {
        self.settings_chrome.window_id
    }

    pub fn settings_window_section(&self) -> &str {
        self.settings.window_section()
    }

    pub fn settings_status(&self) -> Option<&SettingsStatus> {
        self.settings.status()
    }

    pub fn pending_settings_reset(&self) -> Option<&PendingSettingsReset> {
        self.settings.pending_reset()
    }

    pub fn fallback_browser_draft(&self) -> String {
        let spec = self.settings.global_section_spec("privacy", &self.router);
        spec.iter_controls()
            .find_map(|c| match c {
                bough_runtime::SettingsControlSpec::TextInput { label, value, .. }
                    if label == "Browser Command" =>
                {
                    Some(value.clone())
                }
                _ => None,
            })
            .unwrap_or_default()
    }

    pub fn opened_profile_folders(&self) -> &[PathBuf] {
        self.settings.opened_folders()
    }

    pub fn external_urls_launched(&self) -> &[String] {
        self.settings.external_urls_launched()
    }

    pub fn last_clipboard_content(&self) -> Option<&iced::clipboard::Content> {
        self.last_clipboard_content.as_ref()
    }

    /// Stages text in the in-memory sandbox clipboard when running under a sandboxed [`ShellProfile`].
    pub fn set_sandbox_clipboard_text(&mut self, text: impl Into<String>) {
        self.last_clipboard_content = Some(iced::clipboard::Content::Text(text.into()));
    }

    fn resolve_cached_clipboard_read(&self, kind: ClipboardReadKind) -> Option<ClipboardReadData> {
        let content = self.last_clipboard_content.as_ref()?;
        let data = clipboard_content_to_read_data(content);
        match kind {
            ClipboardReadKind::Text => data.text.is_some().then_some(data),
            ClipboardReadKind::Image => data.image_png.is_some().then_some(data),
            ClipboardReadKind::TextOrImage => {
                (data.text.as_deref().is_some_and(|s| !s.is_empty()) || data.image_png.is_some())
                    .then_some(data)
            }
        }
    }

    pub fn media_cache(&self) -> &MediaCache {
        &self.media_cache
    }

    pub fn media_cache_mut(&mut self) -> &mut MediaCache {
        &mut self.media_cache
    }

    /// Enables or disables progressive background media decoding and physical tile resampling.
    pub fn set_progressive_media(&mut self, enabled: bool) {
        self.media_cache.set_progressive_async(enabled);
    }

    pub fn dockable_panel(&self, plugin_id: &str, panel_key: &str) -> Option<&DockablePanelState> {
        let ws_id = DockablePanelId::new(plugin_id, panel_key);
        if let Some(st) = self.dockable_panels.get(&ws_id) {
            return Some(st);
        }
        let active_tid = self.focused_tree().and_then(|t| t.active_tab_id)?;
        self.dockable_panels
            .get(&DockablePanelId::for_tab(plugin_id, panel_key, active_tid))
    }

    pub fn dockable_panel_mut(
        &mut self,
        plugin_id: &str,
        panel_key: &str,
    ) -> Option<&mut DockablePanelState> {
        let ws_id = DockablePanelId::new(plugin_id, panel_key);
        if self.dockable_panels.contains_key(&ws_id) {
            return self.dockable_panels.get_mut(&ws_id);
        }
        let active_tid = self.focused_tree().and_then(|t| t.active_tab_id)?;
        self.dockable_panels
            .get_mut(&DockablePanelId::for_tab(plugin_id, panel_key, active_tid))
    }

    pub fn dockable_panel_for_tab(
        &self,
        plugin_id: &str,
        panel_key: &str,
        tab_id: TabId,
    ) -> Option<&DockablePanelState> {
        self.dockable_panels
            .get(&DockablePanelId::for_tab(plugin_id, panel_key, tab_id))
    }

    pub fn dockable_panel_for_tab_mut(
        &mut self,
        plugin_id: &str,
        panel_key: &str,
        tab_id: TabId,
    ) -> Option<&mut DockablePanelState> {
        self.dockable_panels
            .get_mut(&DockablePanelId::for_tab(plugin_id, panel_key, tab_id))
    }

    pub fn is_panel_open(&self, plugin_id: &str, panel_key: &str) -> bool {
        self.dockable_panel(plugin_id, panel_key)
            .is_some_and(|st| st.is_open)
    }

    pub fn is_tab_panel_open(&self, plugin_id: &str, panel_key: &str, tab_id: TabId) -> bool {
        self.dockable_panel_for_tab(plugin_id, panel_key, tab_id)
            .is_some_and(|st| st.is_open)
    }

    pub fn panel_pinned_tab(&self, plugin_id: &str, panel_key: &str) -> Option<TabId> {
        self.dockable_panel(plugin_id, panel_key)
            .filter(|st| st.is_open)
            .and_then(|st| st.pinned_tab_id)
    }

    pub fn plugin_header_context(&self, plugin_id: &str) -> PluginHeaderContext<'_> {
        let active_route = self
            .focused_tree()
            .and_then(|t| t.get_active_tab())
            .and_then(|n| n.kind.as_view())
            .filter(|r| r.plugin_id == plugin_id);
        PluginHeaderContext::new(self.router.open_panels_for(plugin_id), active_route)
    }

    pub fn search_state(&self, tab_id: TabId) -> Option<&TabSearchState> {
        self.search_states.get(&tab_id)
    }

    pub fn tab_blink(&self) -> Option<&TabBlinkState> {
        self.tab_blink.as_ref()
    }

    pub fn pending_drag_tab(&self) -> Option<TabId> {
        self.pending_drag_tab
    }

    pub fn dragged_tab(&self) -> Option<TabId> {
        self.dragged_tab
    }

    pub fn drop_target(&self) -> Option<&DropTarget> {
        self.drop_target.as_ref()
    }

    pub fn drop_target_window(&self) -> Option<iced::window::Id> {
        self.drop_target_window
    }

    pub fn is_resizing_sidebar(&self) -> bool {
        self.is_resizing_sidebar
    }

    pub fn compiled_keybinds(&self) -> &CompiledKeybinds<ShellCommand> {
        self.settings.compiled_keybinds()
    }

    pub fn current_modifiers(&self) -> iced::keyboard::Modifiers {
        self.current_modifiers
    }

    pub fn plugin<P: 'static>(&self, plugin_id: &str) -> Option<&P> {
        self.router.plugin::<P>(plugin_id)
    }

    pub fn plugin_mut<P: 'static>(&mut self, plugin_id: &str) -> Option<&mut P> {
        self.router.plugin_mut::<P>(plugin_id)
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.router.plugin_view::<V>(plugin_id)
    }

    pub fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.router.plugin_view_mut::<V>(plugin_id)
    }

    pub fn plugin_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<&PluginTabStore<P::TabState>> {
        self.router.plugin_tabs::<P>(plugin_id)
    }

    pub fn plugin_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<&mut PluginTabStore<P::TabState>> {
        self.router.plugin_tabs_mut::<P>(plugin_id)
    }

    pub fn plugin_with_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<(&P, &PluginTabStore<P::TabState>)> {
        self.router.plugin_with_tabs::<P>(plugin_id)
    }

    pub fn plugin_with_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<(&mut P, &mut PluginTabStore<P::TabState>)> {
        self.router.plugin_with_tabs_mut::<P>(plugin_id)
    }

    pub fn plugin_with_tabs_and_workspace_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<(&mut P, &mut PluginTabStore<P::TabState>, &ShellWorkspace)> {
        let (plugin, tabs) = self.router.plugin_with_tabs_mut::<P>(plugin_id)?;
        Some((plugin, tabs, &self.workspace))
    }

    pub fn send_plugin_message<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
        msg: P::Message,
    ) -> Task<ShellMessage> {
        self.update(ShellMessage::Plugin(RouterMessage::new(plugin_id, msg)))
    }

    /// Enables in-memory capture of [`bough_runtime::PluginTask`]s emitted by registered plugins
    /// so headless tests can deterministically execute and settle off-thread tasks without an active
    /// `iced::daemon` event loop.
    pub fn enable_headless_task_capture(&mut self) {
        self.router.enable_headless_task_capture();
    }

    /// Returns `true` if any captured [`bough_runtime::PluginTask`]s are awaiting settlement.
    pub fn has_pending_plugin_tasks(&self) -> bool {
        self.router.has_captured_plugin_tasks()
    }

    /// Discards any queued [`bough_runtime::PluginTask`]s without executing them.
    pub fn clear_pending_plugin_tasks(&mut self) {
        let _ = self.router.take_captured_plugin_tasks();
    }

    /// Awaits all captured [`bough_runtime::PluginTask`]s on the caller's async runtime and feeds
    /// resulting [`RouterMessage`]s back through [`Self::update`] until quiescent.
    pub async fn settle_plugin_tasks_async(&mut self) {
        for _ in 0..64 {
            let batch = self.router.take_captured_plugin_tasks();
            if batch.is_empty() {
                break;
            }
            for task in batch {
                let (ready, futures) = task.into_parts();
                for msg in ready {
                    let _ = self.update(ShellMessage::Plugin(msg));
                }
                for fut in futures {
                    let msg = fut.await;
                    let _ = self.update(ShellMessage::Plugin(msg));
                }
            }
        }
    }

    /// Synchronously executes all captured [`bough_runtime::PluginTask`]s on a background Tokio
    /// worker pool (safe to call from both plain `#[test]` and current-thread `#[tokio::test]`)
    /// and feeds resulting [`RouterMessage`]s back through [`Self::update`] until quiescent.
    pub fn settle_plugin_tasks(&mut self) {
        static HEADLESS_RT: std::sync::OnceLock<Option<tokio::runtime::Runtime>> =
            std::sync::OnceLock::new();
        let rt_opt = HEADLESS_RT
            .get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .thread_name("bough-iced-headless-task")
                    .build()
                    .ok()
            })
            .as_ref();

        for _ in 0..64 {
            let batch = self.router.take_captured_plugin_tasks();
            if batch.is_empty() {
                break;
            }
            for task in batch {
                let (ready, futures) = task.into_parts();
                for msg in ready {
                    let _ = self.update(ShellMessage::Plugin(msg));
                }
                if !futures.is_empty()
                    && let Some(rt) = rt_opt
                {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let count = futures.len();
                    for (idx, fut) in futures.into_iter().enumerate() {
                        let tx_i = tx.clone();
                        rt.spawn(async move {
                            let msg = fut.await;
                            let _ = tx_i.send((idx, msg));
                        });
                    }
                    drop(tx);
                    let mut collected: Vec<(usize, RouterMessage)> = Vec::with_capacity(count);
                    while let Ok(item) = rx.recv() {
                        collected.push(item);
                    }
                    collected.sort_by_key(|(idx, _)| *idx);
                    for (_, msg) in collected {
                        let _ = self.update(ShellMessage::Plugin(msg));
                    }
                }
            }
        }
    }

    /// Returns the number of background offscreen screenshot jobs currently in flight or awaiting
    /// completion delivery for this shell.
    pub fn pending_screenshot_count(&self) -> usize {
        self.screenshot_queue.pending_count()
    }

    /// Blocks up to `timeout` until all in-flight offscreen screenshot jobs for this shell finish
    /// and delivers any unconsumed completions through `self.update` in completion order.
    pub fn wait_for_pending_screenshots(&mut self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let now = std::time::Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            if !self.screenshot_queue.wait_in_flight_idle(remaining) {
                for reply in self.screenshot_queue.drain_ready_replies() {
                    let _ = self.update(ShellMessage::Plugin(reply));
                }
                return false;
            }
            for reply in self.screenshot_queue.drain_ready_replies() {
                let _ = self.update(ShellMessage::Plugin(reply));
            }
            if self.screenshot_queue.pending_count() == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
        }
    }

    /// Dispatches an [`iced::widget::text_editor::Action`] to a declarative `SettingsControlSpec::TextArea`
    /// owned by `plugin_id` (`area_id`), updating the synchronized buffer and invoking `on_change` on edits.
    pub fn perform_plugin_settings_text_area_action(
        &mut self,
        plugin_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Task<ShellMessage> {
        if let Some(ev) = self
            .router
            .build_settings_text_area_event(plugin_id, area_id, action)
        {
            self.update(ShellMessage::Plugin(ev))
        } else {
            Task::none()
        }
    }

    /// Triggers the `Browse…` action of a declarative `SettingsControlSpec::PathRow` matching `label`
    /// in `plugin_id`'s `section_id`.
    pub fn trigger_plugin_settings_path_browse(
        &mut self,
        plugin_id: &str,
        section_id: &str,
        label: &str,
    ) -> Task<ShellMessage> {
        if let Some(ev) = self
            .router
            .build_settings_path_browse_event(plugin_id, section_id, label)
        {
            self.update(ShellMessage::Plugin(ev))
        } else {
            Task::none()
        }
    }

    // --- Settings & Session Persistence ---

    pub fn save_shell_settings(&self) {
        self.settings.persist_shell_settings();
    }

    pub fn persist_session(&self) {
        if let Some(json) = self.workspace.to_session_json() {
            self.settings.persist_session_json(&json);
        }
    }

    fn load_workspace_from_settings(
        settings: &SettingsController,
        fallback_geom: WindowGeometry,
    ) -> Option<(
        ShellWorkspace,
        WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    )> {
        let content = settings.read_session_json()?;
        if let Ok((mut ws, fx)) =
            ShellWorkspace::from_session_json(&content, RuntimeWindowId::unique)
        {
            if ws.len() == 1
                && let Some(pid) = ws.primary_id()
            {
                let _ = ws.set_window_geometry(
                    pid,
                    WindowGeometry {
                        width: fallback_geom.width,
                        height: fallback_geom.height,
                        sidebar_visible: ws
                            .window(pid)
                            .map(|w| w.geometry.sidebar_visible)
                            .unwrap_or(true),
                    },
                );
            }
            return Some((ws, fx));
        }
        // Backward-compatible fallback for single-tree session.json files
        let tree: TabTree<PluginRoute> = serde_json::from_str(&content).ok()?;
        Some(ShellWorkspace::from_single_tree(
            RuntimeWindowId::unique(),
            tree,
            fallback_geom,
        ))
    }

    // --- WindowWorkspace & Causal Reconciliation Funnel (`commit`) ---

    fn default_window_geometry(&self) -> WindowGeometry {
        WindowGeometry {
            width: self.settings.window_width.max(480.0),
            height: self.settings.window_height.max(360.0),
            sidebar_visible: true,
        }
    }

    fn bind_os_window_id(&mut self, rid: RuntimeWindowId, new_id: iced::window::Id) {
        if let Some(old_id) = self.window_ids.bind_os_window(rid, new_id)
            && old_id != new_id
            && let Some(sf) = self.window_scale_factors.remove(&old_id)
        {
            self.window_scale_factors.entry(new_id).or_insert(sf);
        }
        if !self.chrome.contains_key(&rid)
            && let Some(win) = self.workspace.window(rid)
        {
            self.chrome
                .insert(rid, WindowChrome::for_tree(win.tab_tree()));
        }
    }

    pub fn ensure_main_window_opened(&mut self) -> Task<ShellMessage> {
        if self.primary_os_window_opened {
            return Task::none();
        }
        let geom = self
            .workspace
            .primary_id()
            .and_then(|id| self.workspace.window(id))
            .map(|win| WindowGeometry {
                width: win.geometry.width.max(480.0),
                height: win.geometry.height.max(360.0),
                sidebar_visible: win.geometry.sidebar_visible,
            })
            .unwrap_or_else(|| self.default_window_geometry());
        let (main_id, open_task) = iced::window::open(Self::window_settings(
            &self.settings.profile().app_id,
            geom.width,
            geom.height,
            iced::window::Position::Centered,
        ));
        if let Some(primary_rid) = self.workspace.primary_id() {
            self.window_ids.sync_from_workspace(&self.workspace);
            self.bind_os_window_id(primary_rid, main_id);
        } else {
            let mut tree = TabTree::new();
            tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            let primary_rid = RuntimeWindowId::unique();
            let _ = self.workspace.open_window(primary_rid, tree, geom, true);
            self.window_ids.sync_from_workspace(&self.workspace);
            self.bind_os_window_id(primary_rid, main_id);
        }
        self.primary_os_window_opened = true;
        open_task.map(ShellMessage::MainWindowOpened)
    }

    fn window_settings(
        #[allow(unused_variables)] app_id: &str,
        width: f32,
        height: f32,
        position: iced::window::Position,
    ) -> iced::window::Settings {
        iced::window::Settings {
            size: iced::Size::new(width, height),
            position,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: app_id.to_string(),
                override_redirect: false,
            },
            ..Default::default()
        }
    }

    pub fn is_app_window(&self, window_id: iced::window::Id) -> bool {
        self.to_runtime_wid(window_id)
            .is_some_and(|rid| self.workspace.contains_window(rid))
    }

    pub fn tab_tree_for_window(&self, window_id: iced::window::Id) -> Option<&TabTree<PluginRoute>> {
        self.window(window_id).map(|w| w.tab_tree())
    }

    pub fn window_owning_tab(&self, id: TabId) -> Option<iced::window::Id> {
        self.workspace
            .window_containing_tab(id)
            .and_then(|rid| self.to_iced_wid(rid))
    }

    pub fn can_move_tab_to_new_window_any_window(&self, id: TabId) -> bool {
        let Some(wid) = self.workspace.window_containing_tab(id) else {
            return false;
        };
        self.workspace
            .window(wid)
            .is_some_and(|w| w.tab_tree().can_move_to_new_window(id))
    }

    pub fn window_geometry(
        &self,
        window_id: iced::window::Id,
    ) -> Option<(bool, f32, f32, Option<iced::Point>)> {
        let rid = self.to_runtime_wid(window_id)?;
        self.workspace.window(rid).map(|w| {
            let pos = self.chrome.get(&rid).and_then(|c| c.screen_position);
            (
                w.geometry.sidebar_visible,
                w.geometry.width,
                w.geometry.height,
                pos,
            )
        })
    }

    pub fn query_all_app_window_positions(&self) -> Task<ShellMessage> {
        let mut tasks = Vec::new();
        for &wid in self.window_ids.ordered_iced_ids() {
            tasks.push(iced::window::position(wid).map(move |position| {
                ShellMessage::WindowPositionUpdated {
                    window_id: wid,
                    position,
                }
            }));
        }
        Task::batch(tasks)
    }

    /// Focuses `target_window_id` in O(1) via [`WindowWorkspace::focus_window`].
    pub fn focus_app_window(&mut self, target_window_id: iced::window::Id) -> bool {
        let Some(rid) = self.to_runtime_wid(target_window_id) else {
            return false;
        };
        let fx = self.workspace.focus_window(rid);
        fx.focused_window.is_some()
    }

    pub fn sync_plugins_open_panels(&mut self) {
        self.router.sync_open_panels(&self.dockable_panels);
    }

    pub fn has_any_open_private_window(&self) -> bool {
        self.workspace.has_any_open_private_window()
    }

    pub fn has_any_live_private_context(&self) -> bool {
        self.workspace.has_any_private_context()
    }

    fn sync_dockable_panel_pins(&mut self, all_private_closed: bool) -> Task<ShellMessage> {
        let live_ids = self.workspace.all_live_tab_ids();
        let private_ids = self.workspace.all_private_live_tab_ids();
        let mut to_close: Vec<DockablePanelId> = Vec::new();
        let mut cleared: Vec<DockablePanelId> = Vec::new();
        for (id, st) in &mut self.dockable_panels {
            if let Some(tid) = id.tab_id {
                if st.is_open
                    && (!live_ids.contains(&tid)
                        || (all_private_closed
                            && (st.opened_in_private || private_ids.contains(&tid))))
                {
                    to_close.push(id.clone());
                }
                continue;
            }
            if all_private_closed
                && st.is_open
                && (st.opened_in_private
                    || st
                        .pinned_tab_id
                        .is_some_and(|p| private_ids.contains(&p) || !live_ids.contains(&p)))
            {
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
        if to_close.is_empty() && cleared.is_empty() {
            return Task::none();
        }
        let mut tasks = Vec::new();
        for id in to_close {
            tasks.push(self.close_dockable_panel(&id, true));
        }
        if !cleared.is_empty() {
            self.sync_plugins_open_panels();
            let ctx = self.make_plugin_update_ctx(None);
            for id in cleared {
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &id.plugin_id,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::PanelPinChanged {
                        panel_key: id.panel_key,
                        pinned_tab_id: None,
                    },
                );
                tasks.push(self.apply_plugin_outcome(Some(&id.plugin_id), out));
            }
        }
        Task::batch(tasks)
    }

    fn close_inactive_tab_scoped_panels(&mut self) -> Task<ShellMessage> {
        let live_ids = self.workspace.all_live_tab_ids();
        let inactive_ids: Vec<DockablePanelId> = self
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
                let active = self.router.is_plugin_panel_active(
                    &self.workspace,
                    &id.plugin_id,
                    &id.panel_key,
                    Some(tid),
                    &self.media_cache,
                    &self.settings,
                    self.settings.profile().is_standalone,
                );
                (!active).then(|| id.clone())
            })
            .collect();
        if inactive_ids.is_empty() {
            return Task::none();
        }
        let mut tasks = Vec::new();
        for id in inactive_ids {
            tasks.push(self.close_dockable_panel(&id, true));
        }
        Task::batch(tasks)
    }

    /// Single causal reconciliation funnel for every [`WindowWorkspace`] mutation:
    /// opens/closes OS windows, updates [`WindowChrome`] & `DockablePanel` pins, runs
    /// [`ViewRouter::reconcile`], and persists `session.json` when `fx.session_dirty` is set.
    pub(crate) fn commit(
        &mut self,
        fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> Task<ShellMessage> {
        self.commit_inner(fx, true, true)
    }

    fn commit_inner(
        &mut self,
        fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
        open_os_windows: bool,
        emit_os_window_close: bool,
    ) -> Task<ShellMessage> {
        let mut tasks: Vec<Task<ShellMessage>> = Vec::new();

        // 1. Sync per-window WindowChrome & close OS windows for closed RuntimeWindowIds before pruning bijection.
        for wid in &fx.closed_windows {
            self.chrome.remove(wid);
            if let Some(iid) = self.window_ids.to_iced(*wid) {
                self.window_scale_factors.remove(&iid);
                if emit_os_window_close {
                    tasks.push(iced::window::close(iid));
                }
            }
        }
        self.window_ids.sync_from_workspace(&self.workspace);

        // 2. Open real OS windows for newly created workspace windows and bind them in window_ids.
        if !fx.opened_windows.is_empty() && open_os_windows {
            let was_primary_opened = self.primary_os_window_opened;
            let main_task = self.ensure_main_window_opened();
            tasks.push(main_task);

            for (idx, (rid, geom)) in fx.opened_windows.iter().copied().enumerate() {
                if !was_primary_opened && idx == 0 && Some(rid) == self.workspace.primary_id() {
                    continue;
                }
                let w = geom.width.max(480.0);
                let h = geom.height.max(360.0);
                let (real_wid, open_task) = iced::window::open(Self::window_settings(
                    &self.settings.profile().app_id,
                    w,
                    h,
                    iced::window::Position::Default,
                ));
                self.bind_os_window_id(rid, real_wid);
                tasks.push(open_task.map(ShellMessage::AppWindowOpened));
            }
        }

        for (wid, _) in &fx.opened_windows {
            if let Some(win) = self.workspace.window(*wid) {
                self.chrome
                    .insert(*wid, WindowChrome::for_tree(win.tab_tree()));
            }
        }
        for (tid, _, is_priv) in &fx.stashed_tabs {
            self.search_states.remove(tid);
            if *is_priv {
                let in_closed_private_window = self
                    .workspace
                    .private_closed_windows()
                    .iter()
                    .any(|entry| entry.window.nodes.contains_key(tid));
                if in_closed_private_window {
                    self.unified_feeds.stash_tab(*tid, true);
                } else {
                    self.unified_feeds.remove(*tid);
                }
            } else {
                self.unified_feeds.stash_tab(*tid, false);
            }
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
            if self.dragged_tab == Some(*tid) {
                self.cancel_drag_state();
            }
        }
        for tid in &fx.discarded_tabs {
            self.search_states.remove(tid);
            self.unified_feeds.remove(*tid);
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
        }
        {
            let mut live_containers: Vec<(TabId, bool, f32, f32)> = Vec::new();
            let mut non_containers: Vec<TabId> = Vec::new();
            for (_, win) in self.workspace.iter_windows() {
                let sidebar_w = if win.geometry.sidebar_visible {
                    self.settings.sidebar_width
                } else {
                    0.0
                };
                let content_w = (win.geometry.width - sidebar_w).max(320.0);
                let content_h = (win.geometry.height - 56.0).max(240.0);
                let is_priv_win = win.is_private_window();
                for (&tid, node) in &win.tab_tree().nodes {
                    if node.is_container() {
                        live_containers.push((tid, is_priv_win || node.is_private, content_w, content_h));
                    } else if self.unified_feeds.contains_live(tid) {
                        non_containers.push(tid);
                    }
                }
            }
            for tid in non_containers {
                self.unified_feeds.remove(tid);
            }
            for (cid, is_priv, content_w, content_h) in live_containers {
                let already_live = self.unified_feeds.contains_live(cid);
                let ctrl = self.unified_feeds.activate_or_open(cid, is_priv, false);
                ctrl.set_smooth_scrolling(
                    self.settings.smooth_wheel_scrolling,
                    self.settings.smooth_keyboard_scrolling,
                );
                if !already_live {
                    ctrl.stream.viewport_width = content_w;
                    ctrl.stream.viewport_height = content_h;
                }
            }
            self.unified_feeds
                .sync_live_private_tabs(&self.workspace.all_private_live_tab_ids());
            if fx.closed_history_changed || !fx.stashed_tabs.is_empty() || !fx.discarded_tabs.is_empty()
            {
                self.unified_feeds
                    .prune_closed(&self.workspace.retained_closed_tab_ids());
            }
            if fx.all_private_closed {
                self.unified_feeds.purge_all_private();
            }
            if fx.all_private_closed || fx.stashed_tabs.iter().any(|(_, _, is_priv)| *is_priv) {
                self.last_clipboard_content = None;
            }
        }
        for (wid, _, _, _) in &fx.activated_tabs {
            if let Some(win) = self.workspace.window(*wid) {
                self.chrome
                    .entry(*wid)
                    .or_default()
                    .sync_url_from_tree(win.tab_tree());
            }
        }
        if let Some(affected) = fx.affected_tab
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

        if let Some(blink_tid) = fx.matched_existing_tab {
            self.tab_blink = Some(TabBlinkState {
                tab_id: blink_tid,
                start_time: std::time::Instant::now(),
            });
        }

        // 3. Reconcile DockablePanel pins against live / private tabs.
        tasks.push(self.sync_dockable_panel_pins(fx.all_private_closed));

        // 4. Reconcile ViewRouter & PluginTabStores in causal order.
        let plugin_outcomes = self.router.reconcile(
            &self.workspace,
            &fx,
            self.current_modifiers,
            &mut self.media_cache,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        for (pid, pout) in plugin_outcomes {
            tasks.push(self.apply_plugin_outcome(Some(&pid), pout));
        }

        // 4b. Close any tab-scoped DockablePanels whose tab reset in-place or switched plugin.
        tasks.push(self.close_inactive_tab_scoped_panels());

        // 5. Persist WorkspaceSession when dirty.
        if fx.session_dirty {
            self.persist_session();
        }

        self.router.sync_before_view(&mut self.media_cache);
        self.sync_active_unified_feed_bodies();
        Task::batch(tasks)
    }

    // --- DockablePanel Hosting ---

    fn ensure_dockable_panel(&mut self, panel_id: &DockablePanelId) -> &mut DockablePanelState {
        let can_detach = self.can_detach_panels();
        let prefs = self
            .settings
            .dockable_panels
            .get(&panel_id.prefs_key())
            .cloned()
            .unwrap_or_default();
        self.dockable_panels
            .entry(panel_id.clone())
            .or_insert_with(|| {
                let mut st = DockablePanelState::new(prefs.width, prefs.height, 300.0, 200.0);
                st.is_detached = prefs.detached && can_detach;
                st.always_on_top = prefs.always_on_top;
                st.position = prefs.x.zip(prefs.y).map(|(x, y)| iced::Point::new(x, y));
                st.detached_position = prefs
                    .detached_x
                    .zip(prefs.detached_y)
                    .map(|(x, y)| iced::Point::new(x, y));
                st
            })
    }

    fn apply_saved_panel_prefs_if_closed(&mut self, panel_id: &DockablePanelId) {
        let can_detach = self.can_detach_panels();
        let prefs_opt = self
            .settings
            .dockable_panels
            .get(&panel_id.prefs_key())
            .cloned();
        let st = self.ensure_dockable_panel(panel_id);
        if !st.is_open
            && let Some(prefs) = prefs_opt
        {
            st.width = prefs.width.max(st.min_width).max(160.0);
            st.height = prefs.height.max(st.min_height).max(80.0);
            st.is_detached = prefs.detached && can_detach;
            st.always_on_top = prefs.always_on_top;
            st.position = prefs.x.zip(prefs.y).map(|(x, y)| iced::Point::new(x, y));
            st.detached_position = prefs
                .detached_x
                .zip(prefs.detached_y)
                .map(|(x, y)| iced::Point::new(x, y));
        }
    }

    fn is_panel_private(&self, panel_id: &DockablePanelId) -> bool {
        let private_tabs = self.workspace.all_private_live_tab_ids();
        if let Some(tid) = panel_id.tab_id {
            if private_tabs.contains(&tid) {
                return true;
            }
            if let Some(st) = self.dockable_panels.get(panel_id) {
                return st.opened_in_private;
            }
            return false;
        }
        if let Some(st) = self.dockable_panels.get(panel_id) {
            if st.opened_in_private {
                return true;
            }
            if let Some(pinned) = st.pinned_tab_id {
                return private_tabs.contains(&pinned);
            }
        }
        self.workspace
            .focused_window()
            .is_some_and(|w| w.tab_tree().is_private_context(w.active_tab_id()))
    }

    fn persist_dockable_panel_prefs(&mut self, panel_id: &DockablePanelId) {
        if self.is_panel_private(panel_id) {
            return;
        }
        let Some(st) = self.dockable_panels.get(panel_id) else {
            return;
        };
        let prefs = DockablePanelPrefs {
            width: st.width,
            height: st.height,
            detached: st.is_detached,
            always_on_top: st.always_on_top,
            x: st.position.map(|p| p.x),
            y: st.position.map(|p| p.y),
            detached_x: st.detached_position.map(|p| p.x),
            detached_y: st.detached_position.map(|p| p.y),
        };
        self.settings.save_panel_prefs(panel_id.prefs_key(), prefs);
    }

    fn find_detached_panel_by_window(
        &self,
        window_id: iced::window::Id,
    ) -> Option<(&DockablePanelId, &DockablePanelState)> {
        self.dockable_panels
            .iter()
            .find(|(_, st)| st.is_open && st.detached_window_id == Some(window_id))
    }

    fn sync_detached_panel_window(&mut self, panel_id: &DockablePanelId) -> Task<ShellMessage> {
        let app_id_base = self.settings.profile().app_id.clone();
        let occupied_positions: Vec<iced::Point> = self
            .dockable_panels
            .iter()
            .filter_map(|(other_id, other_st)| {
                (other_id != panel_id
                    && other_st.is_open
                    && other_st.is_detached
                    && other_st.detached_window_id.is_some())
                .then_some(other_st.detached_position)
                .flatten()
            })
            .collect();
        let Some(st) = self.dockable_panels.get_mut(panel_id) else {
            return Task::none();
        };
        if st.is_open && st.is_detached {
            if let Some(existing_wid) = st.detached_window_id {
                return iced::window::gain_focus(existing_wid);
            }
            if let Some(mut pt) = st.detached_position {
                for _ in 0..32 {
                    let collides = occupied_positions
                        .iter()
                        .any(|p| (p.x - pt.x).abs() < 8.0 && (p.y - pt.y).abs() < 8.0);
                    if !collides {
                        break;
                    }
                    pt = iced::Point::new(pt.x + 28.0, pt.y + 28.0);
                }
                st.detached_position = Some(pt);
            }
            let w = st.effective_width();
            let h = st.height.max(st.min_height).max(200.0);
            let level = if st.always_on_top {
                iced::window::Level::AlwaysOnTop
            } else {
                iced::window::Level::Normal
            };
            let position = st
                .detached_position
                .map(iced::window::Position::Specific)
                .unwrap_or(iced::window::Position::Default);
            #[allow(unused_variables)]
            let app_id_full = format!("{app_id_base},panel-{}", panel_id.panel_key);
            let (win_id, open_task) = iced::window::open(iced::window::Settings {
                size: iced::Size::new(w, h),
                min_size: Some(iced::Size::new(st.min_width.max(160.0), st.min_height.max(120.0))),
                position,
                level,
                #[cfg(target_os = "linux")]
                platform_specific: iced::window::settings::PlatformSpecific {
                    application_id: app_id_full,
                    override_redirect: false,
                },
                ..Default::default()
            });
            st.detached_window_id = Some(win_id);
            open_task.map(ShellMessage::DetachedPanelWindowOpened)
        } else if let Some(wid) = st.detached_window_id.take() {
            iced::window::close(wid)
        } else {
            Task::none()
        }
    }

    fn close_dockable_panel(
        &mut self,
        panel_id: &DockablePanelId,
        notify_plugin: bool,
    ) -> Task<ShellMessage> {
        if self
            .pending_panel_interaction
            .as_ref()
            .is_some_and(|(pid, _)| pid == panel_id)
        {
            self.pending_panel_interaction = None;
        }
        let active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let mut close_win_task = Task::none();
        let target_tab;
        let had_pin;
        if let Some(st) = self.dockable_panels.get_mut(panel_id) {
            if !st.is_open && st.detached_window_id.is_none() {
                return Task::none();
            }
            target_tab = panel_id.tab_id.or(st.pinned_tab_id).or(active_tab);
            had_pin = st.pinned_tab_id.take().is_some();
            st.is_open = false;
            st.opened_in_private = false;
            st.end_pointer_interaction();
            if let Some(wid) = st.detached_window_id.take() {
                close_win_task = iced::window::close(wid);
            }
        } else {
            return Task::none();
        }
        self.sync_plugins_open_panels();

        if notify_plugin {
            let ctx = self.make_plugin_update_ctx(None);
            let mut tasks = vec![close_win_task];
            if had_pin {
                let pin_out = self.router.dispatch_event(
                    &self.workspace,
                    &panel_id.plugin_id,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::PanelPinChanged {
                        panel_key: panel_id.panel_key.clone(),
                        pinned_tab_id: None,
                    },
                );
                tasks.push(self.apply_plugin_outcome(Some(&panel_id.plugin_id), pin_out));
            }
            let out = self.router.dispatch_event(
                &self.workspace,
                &panel_id.plugin_id,
                ctx,
                &mut self.media_cache,
                PluginEvent::PanelClosed {
                    panel_key: panel_id.panel_key.clone(),
                    target_tab,
                },
            );
            tasks.push(self.apply_plugin_outcome(Some(&panel_id.plugin_id), out));
            Task::batch(tasks)
        } else {
            close_win_task
        }
    }

    fn current_context_is_private(&self, explicit_tab: Option<TabId>) -> bool {
        if let Some(tid) = explicit_tab {
            return self.workspace.all_private_live_tab_ids().contains(&tid);
        }
        self.workspace
            .focused_window()
            .is_some_and(|w| w.tab_tree().is_private_context(w.active_tab_id()))
    }

    fn handle_plugin_panel_action(
        &mut self,
        plugin_id: &str,
        action: PluginPanelAction,
    ) -> Task<ShellMessage> {
        match action {
            PluginPanelAction::Open {
                panel_key,
                pin_to_tab,
            } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                let is_priv = self.current_context_is_private(pin_to_tab);
                self.apply_saved_panel_prefs_if_closed(&id);
                let st = self.ensure_dockable_panel(&id);
                st.is_open = true;
                st.is_collapsed = false;
                st.opened_in_private = is_priv;
                if pin_to_tab.is_some() {
                    st.pinned_tab_id = pin_to_tab;
                }
                self.sync_plugins_open_panels();
                self.sync_detached_panel_window(&id)
            }
            PluginPanelAction::OpenForTab { panel_key, tab_id } => {
                let id = DockablePanelId::for_tab(plugin_id, panel_key, tab_id);
                let is_priv = self.current_context_is_private(Some(tab_id));
                self.apply_saved_panel_prefs_if_closed(&id);
                let st = self.ensure_dockable_panel(&id);
                st.is_open = true;
                st.is_collapsed = false;
                st.opened_in_private = is_priv;
                self.sync_plugins_open_panels();
                self.sync_detached_panel_window(&id)
            }
            PluginPanelAction::Toggle { panel_key } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                let already_open = self.dockable_panels.get(&id).is_some_and(|s| s.is_open);
                if already_open {
                    self.close_dockable_panel(&id, true)
                } else {
                    let is_priv = self.current_context_is_private(None);
                    self.apply_saved_panel_prefs_if_closed(&id);
                    let st = self.ensure_dockable_panel(&id);
                    st.is_open = true;
                    st.is_collapsed = false;
                    st.opened_in_private = is_priv;
                    self.sync_plugins_open_panels();
                    self.sync_detached_panel_window(&id)
                }
            }
            PluginPanelAction::ToggleForTab { panel_key, tab_id } => {
                let id = DockablePanelId::for_tab(plugin_id, panel_key, tab_id);
                let already_open = self.dockable_panels.get(&id).is_some_and(|s| s.is_open);
                if already_open {
                    self.close_dockable_panel(&id, true)
                } else {
                    let is_priv = self.current_context_is_private(Some(tab_id));
                    self.apply_saved_panel_prefs_if_closed(&id);
                    let st = self.ensure_dockable_panel(&id);
                    st.is_open = true;
                    st.is_collapsed = false;
                    st.opened_in_private = is_priv;
                    self.sync_plugins_open_panels();
                    self.sync_detached_panel_window(&id)
                }
            }
            PluginPanelAction::Close { panel_key } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                self.close_dockable_panel(&id, false)
            }
            PluginPanelAction::CloseForTab { panel_key, tab_id } => {
                let id = DockablePanelId::for_tab(plugin_id, panel_key, tab_id);
                self.close_dockable_panel(&id, false)
            }
            PluginPanelAction::SetPin {
                panel_key,
                pinned_tab_id,
            } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                let pin_priv = pinned_tab_id.map(|tid| self.current_context_is_private(Some(tid)));
                let st = self.ensure_dockable_panel(&id);
                st.pinned_tab_id = pinned_tab_id;
                if let Some(is_priv) = pin_priv {
                    st.opened_in_private = is_priv;
                }
                self.sync_plugins_open_panels();
                Task::none()
            }
            PluginPanelAction::SetDetached {
                panel_key,
                tab_id,
                detached,
            } => {
                let id = match tab_id {
                    Some(tid) => DockablePanelId::for_tab(plugin_id, panel_key, tid),
                    None => DockablePanelId::new(plugin_id, panel_key),
                };
                let st = self.ensure_dockable_panel(&id);
                st.is_detached = detached;
                st.end_pointer_interaction();
                self.sync_plugins_open_panels();
                self.persist_dockable_panel_prefs(&id);
                self.sync_detached_panel_window(&id)
            }
            PluginPanelAction::ToggleDetach { panel_key, tab_id } => {
                let id = match tab_id {
                    Some(tid) => DockablePanelId::for_tab(plugin_id, panel_key, tid),
                    None => DockablePanelId::new(plugin_id, panel_key),
                };
                let st = self.ensure_dockable_panel(&id);
                st.is_detached = !st.is_detached;
                st.end_pointer_interaction();
                self.sync_plugins_open_panels();
                self.persist_dockable_panel_prefs(&id);
                self.sync_detached_panel_window(&id)
            }
        }
    }

    fn resolve_ui_panel_id(
        &self,
        window_id: Option<iced::window::Id>,
        panel_id: DockablePanelId,
    ) -> DockablePanelId {
        if self.dockable_panels.contains_key(&panel_id) || panel_id.tab_id.is_some() {
            return panel_id;
        }
        let active_tab = window_id
            .and_then(|wid| self.window(wid))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab_id());
        if let Some(tid) = active_tab {
            let scoped = DockablePanelId::for_tab(&panel_id.plugin_id, &panel_id.panel_key, tid);
            if self.dockable_panels.contains_key(&scoped) {
                return scoped;
            }
        }
        panel_id
    }

    fn handle_dockable_panel_ui_action(
        &mut self,
        window_id: Option<iced::window::Id>,
        panel_id: DockablePanelId,
        action: DockablePanelAction,
    ) -> Task<ShellMessage> {
        let panel_id = self.resolve_ui_panel_id(window_id, panel_id);
        match action {
            DockablePanelAction::StartDrag => {
                let st = self.ensure_dockable_panel(&panel_id);
                st.resizing_origin = None;
                self.pending_panel_interaction = Some((panel_id, false));
                Task::none()
            }
            DockablePanelAction::StartResize => {
                let st = self.ensure_dockable_panel(&panel_id);
                st.dragging_offset = None;
                self.pending_panel_interaction = Some((panel_id, true));
                Task::none()
            }
            DockablePanelAction::TogglePin => {
                if panel_id.is_tab_scoped() {
                    return Task::none();
                }
                let active_tab = window_id
                    .and_then(|wid| self.window(wid))
                    .or_else(|| self.workspace.focused_window())
                    .and_then(|w| w.active_tab_id());
                let active_is_priv = active_tab.is_some_and(|tid| self.current_context_is_private(Some(tid)));
                let st = self.ensure_dockable_panel(&panel_id);
                st.toggle_pin(active_tab);
                let new_pin = st.pinned_tab_id;
                if new_pin.is_some() {
                    st.opened_in_private = active_is_priv;
                }
                self.sync_plugins_open_panels();
                let ctx = self.make_plugin_update_ctx(None);
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &panel_id.plugin_id,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::PanelPinChanged {
                        panel_key: panel_id.panel_key,
                        pinned_tab_id: new_pin,
                    },
                );
                self.apply_plugin_outcome(Some(&panel_id.plugin_id), out)
            }
            DockablePanelAction::ToggleCollapse => {
                let st = self.ensure_dockable_panel(&panel_id);
                st.is_collapsed = !st.is_collapsed;
                st.end_pointer_interaction();
                Task::none()
            }
            DockablePanelAction::ToggleAlwaysOnTop => {
                let st = self.ensure_dockable_panel(&panel_id);
                st.always_on_top = !st.always_on_top;
                let always_on_top = st.always_on_top;
                let det_wid = st.detached_window_id;
                self.persist_dockable_panel_prefs(&panel_id);
                if let Some(wid) = det_wid {
                    let level = if always_on_top {
                        iced::window::Level::AlwaysOnTop
                    } else {
                        iced::window::Level::Normal
                    };
                    return iced::window::set_level(wid, level);
                }
                Task::none()
            }
            DockablePanelAction::ToggleDetach => {
                let can_detach = self.can_detach_panels();
                let st = self.ensure_dockable_panel(&panel_id);
                st.is_detached = can_detach && !st.is_detached;
                st.end_pointer_interaction();
                self.sync_plugins_open_panels();
                self.persist_dockable_panel_prefs(&panel_id);
                self.sync_detached_panel_window(&panel_id)
            }
            DockablePanelAction::Close => self.close_dockable_panel(&panel_id, true),
        }
    }

    fn handle_dockable_panel_cursor_moved(
        &mut self,
        window_id: iced::window::Id,
        position: iced::Point,
    ) -> Task<ShellMessage> {
        let (win_w, win_h) = self
            .window(window_id)
            .or_else(|| self.workspace.focused_window())
            .map(|w| (w.geometry.width, w.geometry.height))
            .unwrap_or((1280.0, 800.0));

        if let Some((pending_id, is_resize)) = self.pending_panel_interaction.take() {
            if let Some(st) = self.dockable_panels.get_mut(&pending_id) {
                if is_resize {
                    st.start_resize_at(position);
                } else {
                    st.start_drag_at(position, win_w, win_h);
                }
            }
            return Task::none();
        }

        let active_id = self
            .dockable_panels
            .iter()
            .find_map(|(id, st)| st.is_interacting().then(|| id.clone()));
        let Some(panel_id) = active_id else {
            return Task::none();
        };

        let outcome = if let Some(st) = self.dockable_panels.get_mut(&panel_id) {
            st.on_cursor_moved(position, win_w, win_h)
        } else {
            DockableDragOutcome::None
        };

        if matches!(outcome, DockableDragOutcome::AutoDetach) && self.can_detach_panels() {
            if let Some(st) = self.dockable_panels.get_mut(&panel_id) {
                st.is_detached = true;
            }
            self.sync_plugins_open_panels();
            self.persist_dockable_panel_prefs(&panel_id);
            return self.sync_detached_panel_window(&panel_id);
        }
        Task::none()
    }

    fn handle_dockable_panel_pointer_released(&mut self) {
        self.pending_panel_interaction = None;
        let mut interacted_ids = Vec::new();
        for (id, st) in &mut self.dockable_panels {
            if st.end_pointer_interaction() {
                interacted_ids.push(id.clone());
            }
        }
        for id in interacted_ids {
            self.persist_dockable_panel_prefs(&id);
        }
    }

    // --- Theme & Window Titles ---

    pub fn active_plugin_for_tree<'a>(
        &'a self,
        tab_tree: &'a TabTree<PluginRoute>,
    ) -> Option<&'a str> {
        let active = tab_tree.get_active_tab()?;
        match &active.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID {
                    None
                } else if self.router.is_plugin_enabled(
                    &route.plugin_id,
                    &self.settings,
                    self.settings.profile().is_standalone,
                ) {
                    Some(route.plugin_id.as_str())
                } else {
                    None
                }
            }
            ShellTabKind::Container => {
                if self.resolved_container_view_mode(tab_tree, active.id)
                    == Some(ContainerViewMode::PluginMerged)
                {
                    self.router
                        .homogeneous_container_plugin(
                            tab_tree,
                            active.id,
                            &self.settings,
                            self.settings.profile().is_standalone,
                        )
                        .map(|(pid, _)| pid)
                } else {
                    None
                }
            }
            ShellTabKind::Blank => None,
        }
    }

    /// Resolves the effective [`ContainerViewMode`] (`PluginMerged`, `UnifiedFeed`, or
    /// `FolderOverview`) for `container_id` inside `tab_tree`, returning `None` if `container_id`
    /// is not a `ShellTabKind::Container`.
    pub fn resolved_container_view_mode(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Option<ContainerViewMode> {
        let node = tab_tree.nodes.get(&container_id)?;
        if !node.is_container() {
            return None;
        }
        let can_plugin_merge = self
            .router
            .homogeneous_container_plugin(
                tab_tree,
                container_id,
                &self.settings,
                self.settings.profile().is_standalone,
            )
            .is_some();
        let explicit_mode = tab_tree.container_view_mode(container_id);
        let has_feed_items = match explicit_mode {
            ContainerViewMode::UnifiedFeed | ContainerViewMode::FolderOverview => false,
            ContainerViewMode::PluginMerged if can_plugin_merge => false,
            _ if can_plugin_merge => false,
            _ => self.router.has_any_feed_items(
                &self.workspace,
                tab_tree,
                container_id,
                &self.media_cache,
                &self.settings,
                self.settings.profile().is_standalone,
            ),
        };
        Some(bough_runtime::resolve_container_view_mode(
            explicit_mode,
            can_plugin_merge,
            has_feed_items,
        ))
    }

    fn active_unified_feed_container(&self) -> Option<TabId> {
        let tree = self.focused_tree()?;
        let active = tree.get_active_tab()?;
        if !active.is_container() {
            return None;
        }
        (self.resolved_container_view_mode(tree, active.id)
            == Some(ContainerViewMode::UnifiedFeed))
            .then_some(active.id)
    }

    fn collect_sorted_unified_feed_items(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        let (mut items, _) = self.router.collect_feed_items(
            &self.workspace,
            tab_tree,
            container_id,
            &self.media_cache,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        sort_feed_items_chronologically(&mut items, self.settings.unified_feed_newest_first);
        items
    }

    fn handle_unified_feed_stream_action(
        &mut self,
        container_id: TabId,
        action_id: &str,
    ) -> Task<ShellMessage> {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return Task::none();
        };
        let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return Task::none();
        };

        let len = feed_items.len();
        if len == 0 {
            return Task::none();
        }
        if action_id == STREAM_ACTION_ACTIVATE {
            let ctrl = self.unified_feeds.entry_or_default(container_id, is_priv);
            ctrl.stream.clamp_focus_index(len);
            if let Some(item) = feed_items.get(ctrl.focused_idx()) {
                return self.handle_default_view_message(DefaultViewMessage::OpenFeedItem {
                    source_tab_id: item.source_tab_id,
                    target_url: item.target_url.clone(),
                });
            }
            return Task::none();
        }
        if action_id == STREAM_ACTION_ZOOM_MEDIA {
            let ctrl = self.unified_feeds.entry_or_default(container_id, is_priv);
            ctrl.stream.clamp_focus_index(len);
            let idx = ctrl.focused_idx();
            if let Some(item) = feed_items
                .get(idx)
                .filter(|it| it.thumbnail_path.is_some())
            {
                let item_key = item.stable_u64_key();
                return self.handle_default_view_message(DefaultViewMessage::UnifiedFeedStream {
                    container_id,
                    message: crate::virtual_stream::VirtualStreamMessage::ToggleMediaZoom {
                        index: idx,
                        item_key,
                        sub_key: None,
                    },
                });
            }
            return Task::none();
        }

        let ctrl = self.unified_feeds.entry_or_default(container_id, is_priv);
        let scroller = unified_feed_scroller_id(container_id);
        let card_id_fn = move |idx: usize, _: Option<&()>| unified_feed_card_id(container_id, idx);
        let map_msg_fn = move |m| {
            ShellMessage::DefaultView(DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message: m,
            })
        };
        let task = match action_id {
            STREAM_ACTION_NEXT => ctrl.step_next(len, None, scroller, card_id_fn, map_msg_fn),
            STREAM_ACTION_PREV => ctrl.step_prev(len, None, scroller, card_id_fn, map_msg_fn),
            STREAM_ACTION_TOP => ctrl.jump_top(len, scroller, card_id_fn, map_msg_fn),
            STREAM_ACTION_BOTTOM => ctrl.jump_bottom(len, scroller, card_id_fn, map_msg_fn),
            _ => Task::none(),
        };
        ctrl.hydrate_bodies(len, |idx| {
            feed_items
                .get(idx)
                .map(|it| (it.stable_u64_key(), Cow::Borrowed(it.body_summary.as_str())))
        });
        task
    }

    fn hydrate_unified_feed_for_container(&mut self, container_id: TabId) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
        };
        let Some(feed_items) = self.workspace.window(wid).and_then(|win| {
            (self.resolved_container_view_mode(win.tab_tree(), container_id)
                == Some(ContainerViewMode::UnifiedFeed))
                .then(|| self.collect_sorted_unified_feed_items(win.tab_tree(), container_id))
        }) else {
            return;
        };
        if let Some(ctrl) = self.unified_feeds.get_mut(container_id) {
            ctrl.hydrate_bodies(feed_items.len(), |idx| {
                feed_items
                    .get(idx)
                    .map(|it| (it.stable_u64_key(), Cow::Borrowed(it.body_summary.as_str())))
            });
        }
    }

    fn sync_active_unified_feed_bodies(&mut self) {
        let active_cids: Vec<TabId> = self
            .workspace
            .window_ids()
            .iter()
            .filter_map(|&wid| {
                let win = self.workspace.window(wid)?;
                let tid = win.active_tab_id()?;
                (self.unified_feeds.contains_live(tid)
                    && self.resolved_container_view_mode(win.tab_tree(), tid)
                        == Some(ContainerViewMode::UnifiedFeed))
                    .then_some(tid)
            })
            .collect();
        for cid in active_cids {
            self.hydrate_unified_feed_for_container(cid);
        }
    }

    fn unified_feed_search_status_for_tree(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        query: &str,
    ) -> SearchStatus {
        if query.trim().is_empty() {
            return SearchStatus::default();
        }
        let feed_items = self.collect_sorted_unified_feed_items(tab_tree, container_id);
        let matches = matching_feed_item_indices(&feed_items, query);
        let focused_idx = self
            .unified_feeds
            .get(container_id)
            .map(VirtualStreamController::focused_idx)
            .unwrap_or(0)
            .min(feed_items.len().saturating_sub(1));
        let current_match_idx = matches.iter().position(|&idx| idx == focused_idx);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx,
        }
    }

    /// Returns the live in-page [`SearchStatus`] (`match_count` and `current_match_idx`) for a
    /// `Container`'s `UnifiedFeed` using its current [`TabSearchState`] query.
    pub fn unified_feed_search_status(&self, container_id: TabId) -> SearchStatus {
        let Some(query) = self
            .search_states
            .get(&container_id)
            .map(|s| s.query.as_str())
        else {
            return SearchStatus::default();
        };
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return SearchStatus::default();
        };
        let Some(win) = self.workspace.window(wid) else {
            return SearchStatus::default();
        };
        self.unified_feed_search_status_for_tree(win.tab_tree(), container_id, query)
    }

    fn step_unified_feed_search(
        &mut self,
        container_id: TabId,
        forward: bool,
    ) -> Task<ShellMessage> {
        let query = self
            .search_states
            .get(&container_id)
            .map(|s| s.query.clone())
            .unwrap_or_default();
        if query.trim().is_empty() {
            return Task::none();
        }
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return Task::none();
        };
        let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return Task::none();
        };
        let matches = matching_feed_item_indices(&feed_items, &query);
        if matches.is_empty() {
            return Task::none();
        }
        let ctrl = self.unified_feeds.entry_or_default(container_id, is_priv);
        ctrl.stream.clamp_focus_index(feed_items.len());
        ctrl.step_search_match(
            &matches,
            forward,
            unified_feed_scroller_id(container_id),
            move |idx, _| unified_feed_card_id(container_id, idx),
            move |m| {
                ShellMessage::DefaultView(DefaultViewMessage::UnifiedFeedStream {
                    container_id,
                    message: m,
                })
            },
        )
    }

    /// Returns the focused item index of a live `Container` `UnifiedFeed` stream, if present.
    pub fn unified_feed_focused_idx(&self, container_id: TabId) -> Option<usize> {
        self.unified_feeds
            .get(container_id)
            .map(VirtualStreamController::focused_idx)
    }

    /// Returns the vertical scroll offset (`scroll_y`) of a live `Container` `UnifiedFeed` stream, if present.
    pub fn unified_feed_scroll_y(&self, container_id: TabId) -> Option<f32> {
        self.unified_feeds
            .get(container_id)
            .map(|c| c.stream.scroll_y)
    }

    /// Returns `true` if `container_id` currently retains any live or stashed `UnifiedFeed`
    /// [`VirtualStreamController`] state in memory.
    pub fn has_unified_feed_state(&self, container_id: TabId) -> bool {
        self.unified_feeds.contains_live(container_id)
            || self.unified_feeds.contains_stashed(container_id)
    }

    /// Returns the [`MediaExpansionMode`] for `item_key` in a live `Container` `UnifiedFeed` stream.
    pub fn unified_feed_media_expansion_mode(
        &self,
        container_id: TabId,
        item_key: u64,
    ) -> Option<MediaExpansionMode> {
        self.unified_feeds
            .get(container_id)
            .map(|c| c.stream.root_media_expansion_mode(item_key))
    }

    /// Returns the number of currently hydrated body buffers in a live `Container` `UnifiedFeed` stream.
    pub fn unified_feed_hydrated_body_count(&self, container_id: TabId) -> Option<usize> {
        self.unified_feeds
            .get(container_id)
            .map(|c| c.body_pool.len())
    }

    pub fn compiled_stream_keybinds(&self) -> &CompiledPluginKeybinds {
        self.settings.compiled_stream_keybinds()
    }

    pub fn global_palette(&self) -> AppPalette {
        self.settings_chrome.global_palette(&self.settings)
    }

    pub fn content_palette_for_plugin(&self, plugin_id: Option<&str>) -> AppPalette {
        self.settings_chrome
            .content_palette(&self.settings, plugin_id)
    }

    pub fn content_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        self.content_palette_for_plugin(self.active_plugin_for_tree(tab_tree))
    }

    pub fn sidebar_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        self.settings_chrome
            .sidebar_palette(&self.settings, self.active_plugin_for_tree(tab_tree))
    }

    pub fn theme(&self, window_id: iced::window::Id) -> iced::Theme {
        let app_name = &self.settings.profile().app_name;
        if self.settings_chrome.is_window(window_id) {
            let pal = self.global_palette();
            return palette_to_iced_theme(app_name, &pal);
        }
        if let Some((panel_id, _)) = self.find_detached_panel_by_window(window_id) {
            let pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
            return palette_to_iced_theme(app_name, &pal);
        }
        let pal = if let Some(win) = self
            .window(window_id)
            .or_else(|| self.workspace.focused_window())
        {
            self.content_palette_for_tree(win.tab_tree())
        } else {
            self.global_palette()
        };
        palette_to_iced_theme(app_name, &pal)
    }

    pub fn window_title(&self, window_id: iced::window::Id) -> String {
        let app_name = &self.settings.profile().app_name;
        if self.settings_chrome.is_window(window_id) {
            return format!("{app_name} — Settings");
        }
        if let Some((panel_id, panel_state)) = self.find_detached_panel_by_window(window_id) {
            let target_tab = panel_id
                .tab_id
                .or(panel_state.pinned_tab_id)
                .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
            let pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
            if let Some(content) = self.router.view_plugin_panel(
                &self.workspace,
                &panel_id.plugin_id,
                &panel_id.panel_key,
                target_tab,
                &self.media_cache,
                iced::Size::new(panel_state.width, panel_state.height),
                true,
                pal,
                &self.settings,
                self.settings.profile().is_standalone,
            ) {
                return format!("{app_name} — {}", content.title);
            }
            return format!("{app_name} — {}", panel_id.panel_key);
        }
        let Some(win) = self
            .window(window_id)
            .or_else(|| self.workspace.focused_window())
        else {
            return app_name.clone();
        };
        win.window_title(app_name)
    }

    pub fn title(&self) -> String {
        if let Some(id) = self.focused_window_id() {
            self.window_title(id)
        } else {
            self.settings.profile().app_name.clone()
        }
    }

    fn make_plugin_update_ctx(
        &self,
        current_window: Option<iced::window::Id>,
    ) -> PluginUpdateContext {
        if let Some(wid) = current_window
            && let Some((panel_id, panel_st)) = self.find_detached_panel_by_window(wid)
        {
            let target_tab = panel_id
                .tab_id
                .or(panel_st.pinned_tab_id)
                .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
            let is_priv = panel_st.opened_in_private || self.current_context_is_private(target_tab);
            let host_win = target_tab
                .and_then(|t| self.workspace.window_containing_tab(t))
                .or_else(|| self.workspace.focused_id());
            return PluginUpdateContext {
                active_tab: target_tab,
                is_private: is_priv,
                current_window: host_win,
                window_size: iced::Size::new(panel_st.width, panel_st.height),
                modifiers: self.current_modifiers,
            };
        }
        let runtime_wid = current_window.and_then(|wid| self.to_runtime_wid(wid));
        let win = runtime_wid
            .and_then(|rid| self.workspace.window(rid))
            .or_else(|| self.workspace.focused_window());
        let (active_tab, is_priv, w_size) = if let Some(w) = win {
            let act = w.active_tab_id();
            let priv_flag = w.tab_tree().is_private_context(act);
            (
                act,
                priv_flag,
                iced::Size::new(w.geometry.width, w.geometry.height),
            )
        } else {
            (
                None,
                false,
                iced::Size::new(
                    self.settings.window_width.max(480.0),
                    self.settings.window_height.max(360.0),
                ),
            )
        };
        PluginUpdateContext {
            active_tab,
            is_private: is_priv,
            current_window: runtime_wid.or_else(|| self.workspace.focused_id()),
            window_size: w_size,
            modifiers: self.current_modifiers,
        }
    }

    pub fn launch_or_record_external_url(&mut self, url: &str) {
        self.settings.launch_external_url(url);
    }

    // --- Settings Window & Bundle Delegation ---

    /// Opens or focuses the standalone singleton `SettingsWindow` (optional `section` selects the
    /// left-rail category) without creating or modifying any tab in any browser window.
    pub fn open_settings(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        if !self.can_open_settings_window() {
            return self.open_settings_tab(section);
        }
        self.settings_chrome.open_window(
            &mut self.settings,
            section,
            ShellMessage::SettingsWindowOpened,
        )
    }

    /// Closes the standalone singleton `SettingsWindow` if open, preserving `window_section`
    /// for the current session without adding any entry to closed-tab or closed-window history.
    pub fn close_settings_window(&mut self) -> Task<ShellMessage> {
        self.settings_chrome.close_window(&mut self.settings)
    }

    /// Opens or focuses an inline `SettingsTab` (`bough://settings[/<section>]`) inside the active
    /// browser window.
    pub fn open_settings_tab(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        let Some(wid) = self.workspace.focused_id() else {
            return Task::none();
        };
        let active_id = self.workspace.window(wid).and_then(|w| w.active_tab_id());
        let target_route = PluginRoute::settings(section);
        let fx = self.exec_nav_in_window(
            wid,
            active_id,
            NavAction::FocusOrOpen {
                route: target_route,
                title: "Settings".to_string(),
                focus: true,
            },
        );
        self.commit(fx)
    }

    /// Exports all Browser Shell and registered plugin settings as a versioned `SettingsBundle`
    /// JSON file at `path`, excluding session tabs, auth cookies, and archive databases.
    pub fn export_all_settings_to_path(&mut self, path: &Path) -> Task<ShellMessage> {
        let p = path.to_path_buf();
        self.apply_settings(move |s, r| s.export_to_path(&p, r))
    }

    /// Validates and imports a `SettingsBundle` JSON file from `path`, applying Browser Shell
    /// settings and all matching registered plugin settings live while ignoring unknown plugins.
    pub fn import_all_settings_from_path(&mut self, path: &Path) -> Task<ShellMessage> {
        let p = path.to_path_buf();
        self.apply_settings(move |s, r| s.import_from_path(&p, r))
    }

    /// Resets all Browser Shell and registered plugin settings to factory defaults in memory and
    /// on disk without touching open tabs, auth cookies, or archive databases.
    pub fn reset_all_settings_to_default(&mut self) -> Task<ShellMessage> {
        self.apply_settings(|s, r| s.reset_all(r))
    }

    /// Resets a single registered plugin's configuration, keybindings, and theme override to
    /// factory defaults while preserving all other plugins, shell settings, cookies, tabs, and archives.
    pub fn reset_plugin_settings_to_default(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
    ) -> Task<ShellMessage> {
        let pid = plugin_id.to_string();
        let pname = plugin_name.to_string();
        self.apply_settings(move |s, r| s.reset_plugin(&pid, &pname, r))
    }

    /// Resets all Browser Shell and plugin keyboard shortcuts to factory defaults.
    pub fn reset_all_keybindings_to_default(&mut self) {
        self.settings.reset_all_keybinds(&mut self.router);
    }

    fn sync_smooth_scrolling_prefs(&mut self) {
        let wheel = self.settings.smooth_wheel_scrolling;
        let kb = self.settings.smooth_keyboard_scrolling;
        self.router.sync_shell_settings(&self.settings);
        self.empty_unified_feed.set_smooth_scrolling(wheel, kb);
        for (_, ctrl) in self.unified_feeds.iter_live_mut() {
            ctrl.set_smooth_scrolling(wheel, kb);
        }
    }

    fn apply_settings_outcome(&mut self, out: SettingsOutcome) -> Task<ShellMessage> {
        self.sync_smooth_scrolling_prefs();
        self.settings_chrome.sync_palettes(&self.settings);
        let mut tasks = Vec::new();
        if out.unfocus_inputs {
            tasks.push(iced::advanced::widget::operate(
                iced::advanced::widget::operation::focusable::unfocus(),
            ));
        }
        if let Some(payload) = out.clipboard_write
            && let Some(clip) = crate::plugin::clipboard_payload_to_iced(payload)
        {
            self.last_clipboard_content = Some(clip.clone());
            if !self.settings.profile().is_sandboxed {
                tasks.push(iced::clipboard::write(clip).discard());
            }
        }
        if let Some(read_req) = out.clipboard_read {
            if self.settings.profile().is_sandboxed {
                let data = self
                    .resolve_cached_clipboard_read(read_req.kind)
                    .unwrap_or_default();
                let sev = (read_req.on_read)(data);
                tasks.push(self.update(ShellMessage::Settings(sev)));
            } else {
                let on_read = read_req.on_read;
                tasks.push(
                    iced::clipboard::read(iced::clipboard::Kind::Text).map(move |res| {
                        let data = res
                            .ok()
                            .map(|arc| clipboard_content_to_read_data(&arc))
                            .unwrap_or_default();
                        ShellMessage::Settings(on_read(data))
                    }),
                );
            }
        }
        if let Some(fut) = out.async_task {
            tasks.push(Task::future(fut).map(ShellMessage::Settings));
        }
        if let Some(req) = out.picker_request {
            if self.settings.profile().is_sandboxed {
                use crate::settings_controller::SettingsPickerKind;
                let sev = match req {
                    SettingsPickerKind::BackupFile { .. } => SettingsEvent::backup_file_picked(None),
                    SettingsPickerKind::ExportFile { .. } => SettingsEvent::export_file_picked(None),
                    SettingsPickerKind::ImportFile { .. } => SettingsEvent::import_file_picked(None),
                    SettingsPickerKind::CookieImportFile { .. } => {
                        SettingsEvent::cookie_import_file_picked(None)
                    }
                    SettingsPickerKind::ProfilePath { kind, .. } => {
                        SettingsEvent::profile_path_picked(kind, None)
                    }
                };
                tasks.push(self.update(ShellMessage::Settings(sev)));
            } else {
                tasks.push(run_settings_picker_task(req).map(ShellMessage::Settings));
            }
        }
        if out.close_window {
            tasks.push(self.settings_chrome.close_window(&mut self.settings));
        }
        if let Some(sec) = out.select_tab_section {
            let chrome = &mut self.chrome;
            if let Some(fx) = bough_runtime::apply_settings_tab_section_update(
                &mut self.workspace,
                &sec,
                |wid, uri| {
                    chrome.entry(wid).or_default().sidebar_url_input = uri;
                },
            ) {
                tasks.push(self.commit(fx));
            }
        }
        if out.clear_closed_history {
            let fx = self.workspace.clear_all_closed_history_both_scopes();
            tasks.push(self.commit(fx));
        }
        if let Some(persist_settings) = out.rebind_plugins {
            let ctx = self.make_plugin_update_ctx(None);
            let outcomes = self.settings.rebind_plugins(
                &self.workspace,
                &mut self.router,
                ctx,
                &mut self.media_cache,
                persist_settings,
            );
            for (pid, pout) in outcomes {
                tasks.push(self.apply_plugin_outcome(Some(&pid), pout));
            }
        }
        if out.save_session {
            self.persist_session();
        }
        if out.activate_current_tab {
            tasks.push(self.activate_current_tab());
        }
        tasks.push(self.close_inactive_tab_scoped_panels());
        Task::batch(tasks)
    }

    // --- Spawning Windows, Applying Plugin Outcomes, & Unified Navigation (Phase 4) ---

    pub fn spawn_new_window_with_tree(
        &mut self,
        tree: TabTree<PluginRoute>,
        width: f32,
        height: f32,
        sidebar_visible: bool,
    ) -> (iced::window::Id, Task<ShellMessage>) {
        let rid = RuntimeWindowId::unique();
        let geom = WindowGeometry {
            width: width.max(480.0),
            height: height.max(360.0),
            sidebar_visible,
        };
        let fx = self.workspace.open_window(rid, tree, geom, true);
        let task = self.commit(fx);
        let real_wid = self
            .to_iced_wid(rid)
            .or_else(|| self.focused_window_id())
            .unwrap_or_else(iced::window::Id::unique);
        (real_wid, task)
    }

    fn apply_plugin_outcome(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) -> Task<ShellMessage> {
        let mut tasks = vec![outcome.task.map(ShellMessage::Plugin)];

        bough_runtime::apply_plugin_outcome_core_mutations(
            source_plugin_id,
            &mut self.settings,
            &self.router,
            outcome.save_settings,
            outcome.settings_status,
        );

        if let Some(clip) = outcome.clipboard_write {
            self.last_clipboard_content = Some(clip.clone());
            tasks.push(iced::clipboard::write(clip).discard());
        }

        if let Some(cycle) = outcome.focus_cycle {
            tasks.push(if cycle.reverse {
                iced::widget::operation::focus_previous()
            } else {
                iced::widget::operation::focus_next()
            });
        }

        if let Some(target) = outcome.focus_target {
            match target {
                FocusTarget::FilterPostsInput(tid) => {
                    tasks.push(focus_and_select_all(crate::toolbar::filter_posts_input_id(
                        Some(tid),
                    )));
                }
                FocusTarget::PluginInput { role, select_all } => {
                    if let Some(wid) = source_plugin_id
                        .and_then(|pid| self.router.resolve_plugin_input_id(pid, &role))
                    {
                        tasks.push(if select_all {
                            focus_and_select_all(wid)
                        } else {
                            iced::widget::operation::focus(wid)
                        });
                    }
                }
                FocusTarget::Unfocus => {
                    tasks.push(iced::advanced::widget::operate(
                        iced::advanced::widget::operation::focusable::unfocus(),
                    ));
                }
            }
        }

        for read_req in outcome.clipboard_reads {
            if self.settings.profile().is_sandboxed {
                let data = self
                    .resolve_cached_clipboard_read(read_req.kind)
                    .unwrap_or_default();
                let msg = (read_req.on_read)(data);
                tasks.push(self.update(ShellMessage::Plugin(msg)));
            } else {
                let on_read = read_req.on_read;
                tasks.push(build_os_clipboard_read_task(read_req.kind, on_read));
            }
        }

        for dialog_req in outcome.file_dialogs {
            if self.settings.profile().is_sandboxed {
                let msg = (dialog_req.on_picked)(None);
                tasks.push(self.update(ShellMessage::Plugin(msg)));
            } else {
                let on_picked = dialog_req.on_picked;
                tasks.push(Task::perform(
                    execute_file_dialog_spec(dialog_req.spec),
                    move |picked| ShellMessage::Plugin(on_picked(picked)),
                ));
            }
        }

        let renderer_lookup =
            source_plugin_id.map(|pid| (pid, self.router.plugin_screenshot_renderer(pid)));
        for shot_req in outcome.screenshot_requests {
            match &renderer_lookup {
                Some((pid, Ok(Some(renderer)))) => {
                    let pal = self.content_palette_for_plugin(Some(pid));
                    let private_snapshot = bough_runtime::snapshot_shared_private_bytes(
                        self.media_cache.private_bytes(),
                    );
                    let renderer = std::sync::Arc::clone(renderer);
                    let queue = std::sync::Arc::clone(&self.screenshot_queue);
                    let slot = std::sync::Arc::new(IcedScreenshotSlot::new());
                    let in_flight_guard = IcedScreenshotInFlightGuard::acquire(&queue, &slot);
                    let slot_for_worker = std::sync::Arc::clone(&slot);
                    let queue_for_render = std::sync::Arc::clone(&queue);
                    let queue_for_deliver = std::sync::Arc::clone(&queue);
                    let payload = shot_req.payload;
                    let on_complete = shot_req.on_complete;
                    if let Some(fallback_reply) = bough_runtime::global_screenshot_pool().dispatch(
                        on_complete,
                        move || {
                            if queue_for_render.is_aborted() {
                                return None;
                            }
                            let res = renderer(payload.as_ref(), &private_snapshot, pal);
                            if queue_for_render.is_aborted() {
                                return None;
                            }
                            Some(res)
                        },
                        move |maybe_reply| {
                            let _guard = in_flight_guard;
                            let Some(reply) = maybe_reply else {
                                slot_for_worker.finish(None);
                                return;
                            };
                            {
                                let mut guard = queue_for_deliver
                                    .state
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner());
                                if guard.aborted {
                                    drop(guard);
                                    slot_for_worker.finish(None);
                                    return;
                                }
                                guard
                                    .completed_order
                                    .push_back(std::sync::Arc::clone(&slot_for_worker));
                            }
                            slot_for_worker.finish(Some(reply));
                        },
                    ) {
                        slot.finish(None);
                        tasks.push(self.update(ShellMessage::Plugin(fallback_reply)));
                    } else {
                        let slot_for_task = std::sync::Arc::clone(&slot);
                        let queue_for_task = std::sync::Arc::clone(&self.screenshot_queue);
                        tasks.push(
                            Task::perform(
                                async move {
                                    let out = slot_for_task.wait_and_take_async().await;
                                    queue_for_task.prune_finished();
                                    out
                                },
                                |maybe_reply| maybe_reply.map(ShellMessage::Plugin),
                            )
                            .and_then(Task::done),
                        );
                    }
                }
                Some((_, Ok(None))) => {
                    let reply = (shot_req.on_complete)(Err(
                        "Screenshot rasterizer not implemented for this view".to_string(),
                    ));
                    tasks.push(self.update(ShellMessage::Plugin(reply)));
                }
                Some((_, Err(err))) => {
                    let reply = (shot_req.on_complete)(Err(err.clone()));
                    tasks.push(self.update(ShellMessage::Plugin(reply)));
                }
                None => {
                    let reply = (shot_req.on_complete)(Err(
                        "Screenshot request missing source plugin ID".to_string(),
                    ));
                    tasks.push(self.update(ShellMessage::Plugin(reply)));
                }
            }
        }

        let has_ws_mutations = !outcome.badge_updates.is_empty()
            || !outcome.title_updates.is_empty()
            || !outcome.route_updates.is_empty()
            || !outcome.nav_actions.is_empty();

        if has_ws_mutations {
            let mut plugin_fx = WorkspaceEffects::default();

            for (tid, badge) in outcome.badge_updates {
                plugin_fx.merge(
                    self.workspace
                        .modify_tab_by_id(tid, TabModifyOp::SetBadge { tab_id: tid, badge }),
                );
            }

            for (tid, title) in outcome.title_updates {
                plugin_fx.merge(
                    self.workspace
                        .modify_tab_by_id(tid, TabModifyOp::Rename { tab_id: tid, title }),
                );
            }

            for upd in outcome.route_updates {
                let new_title = upd.new_title.unwrap_or_else(|| upd.route.default_title());
                let new_uri = upd.route.canonical_uri();
                let new_kind = ShellTabKind::View(upd.route);
                if let Some(wid) = self.workspace.window_containing_tab(upd.tab_id) {
                    let is_active = self
                        .workspace
                        .window(wid)
                        .is_some_and(|w| w.active_tab_id() == Some(upd.tab_id));
                    plugin_fx.merge(self.workspace.modify_tab(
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
                    plugin_fx.merge(self.exec_nav_in_window(wid, src, nav));
                }
            }

            tasks.push(self.commit(plugin_fx));
        }

        for req in outcome.cross_url_actions {
            tasks.push(self.handle_cross_url_request(req));
        }

        if let Some(sec) = outcome.open_settings_section {
            tasks.push(self.open_settings(if sec.is_empty() { None } else { Some(&sec) }));
        }

        for cmd in outcome.shell_commands {
            let win = self.focused_window_id();
            tasks.push(self.execute_shell_command(win, cmd));
        }

        if let Some(pid) = source_plugin_id {
            for panel_act in outcome.panel_actions {
                tasks.push(self.handle_plugin_panel_action(pid, panel_act));
            }
        }

        self.router.sync_before_view(&mut self.media_cache);
        self.sync_active_unified_feed_bodies();
        Task::batch(tasks)
    }

    fn should_update_matched_in_place(nav: &NavAction<PluginRoute>) -> bool {
        match nav {
            NavAction::FocusOrOpen { route, .. } => {
                route.is_settings() && route.settings_section().is_some()
            }
            _ => false,
        }
    }

    fn with_nav_focus(nav: NavAction<PluginRoute>, focus: bool) -> NavAction<PluginRoute> {
        match nav {
            NavAction::FocusOrOpen { route, title, .. } => {
                NavAction::FocusOrOpen { route, title, focus }
            }
            NavAction::OpenNew { route, title } | NavAction::ReplaceActive { route, title } => {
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
            NavAction::OpenBackground { route, title } => {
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

    /// Resolves `raw_url` through `ViewRouter::parse_url`, falling back to either external browser
    /// launch (when `allow_os_default_fallback` is true or an explicit `fallback_browser_command`
    /// is configured) or a safe in-tab `bough://unclaimed` route for CLI/IPC opens.
    fn resolve_url_to_nav(
        &mut self,
        raw_url: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        allow_os_default_fallback: bool,
    ) -> Option<(NavAction<PluginRoute>, Task<ShellMessage>)> {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some((parsed_nav, fetch_task)) = self.router.parse_url(
            trimmed,
            active_route,
            is_private,
            &self.settings,
            self.settings.profile().is_standalone,
        ) {
            return Some((parsed_nav, fetch_task.map(ShellMessage::Plugin)));
        }

        let has_explicit_fallback = self
            .settings
            .fallback_browser_command
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        if allow_os_default_fallback || has_explicit_fallback {
            self.launch_or_record_external_url(trimmed);
            None
        } else {
            let unclaimed_route = PluginRoute::unclaimed(trimmed);
            let title = unclaimed_route.title.clone();
            Some((
                NavAction::FocusOrOpen {
                    route: unclaimed_route,
                    title,
                    focus: true,
                },
                Task::none(),
            ))
        }
    }

    fn exec_nav_in_window(
        &mut self,
        wid: RuntimeWindowId,
        source_tab: Option<TabId>,
        nav: NavAction<PluginRoute>,
    ) -> WorkspaceEffects<RuntimeWindowId, PluginRoute> {
        let update_matched = Self::should_update_matched_in_place(&nav);
        let router_ref = &self.router;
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
        let update_matched = Self::should_update_matched_in_place(&nav);
        if !self.capabilities.multi_window
            && let Some(wid) = self.workspace.focused_id()
        {
            let router_ref = &self.router;
            return self.workspace.navigate_in_window_with_privacy(
                wid,
                None,
                is_private,
                nav,
                |a, b| router_ref.routes_match(a, b),
                update_matched,
            );
        }
        let default_geom = self.default_window_geometry();
        let router_ref = &self.router;
        self.workspace.navigate_workspace(
            nav,
            is_private,
            default_geom,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
            RuntimeWindowId::unique,
        )
    }

    fn handle_cross_url_request(&mut self, req: CrossUrlRequest) -> Task<ShellMessage> {
        let trimmed = req.url.trim();
        if trimmed.is_empty() {
            return Task::none();
        }
        if req.mode == CrossUrlMode::ForceExternal {
            self.launch_or_record_external_url(trimmed);
            return Task::none();
        }

        let target_wid = req
            .source_tab
            .and_then(|tid| self.workspace.window_containing_tab(tid))
            .or_else(|| self.workspace.focused_id());
        let Some(wid) = target_wid else {
            return Task::none();
        };

        let (source_tab, is_priv, active_route) = if let Some(win) = self.workspace.window(wid) {
            let src = req.source_tab.or_else(|| win.active_tab_id());
            let priv_ctx = win.tab_tree().is_private_context(src);
            let act_r = src
                .and_then(|tid| win.tab_tree().nodes.get(&tid))
                .and_then(|n| n.kind.as_view().cloned());
            (src, priv_ctx, act_r)
        } else {
            return Task::none();
        };

        let Some((parsed_nav, fetch_task)) =
            self.resolve_url_to_nav(trimmed, active_route.as_ref(), is_priv, true)
        else {
            return Task::none();
        };

        let (route, title) = match &parsed_nav {
            NavAction::OpenNew { route, title }
            | NavAction::OpenBackground { route, title }
            | NavAction::FocusOrOpen { route, title, .. }
            | NavAction::ReplaceActive { route, title } => (route.clone(), title.clone()),
        };

        let effective_nav = match req.mode {
            CrossUrlMode::OpenChildBackground => NavAction::OpenBackground { route, title },
            CrossUrlMode::OpenBackground => NavAction::FocusOrOpen {
                route,
                title,
                focus: false,
            },
            CrossUrlMode::ReplaceActive => NavAction::ReplaceActive { route, title },
            CrossUrlMode::OpenChild | CrossUrlMode::ForceExternal => match parsed_nav {
                NavAction::FocusOrOpen { route, title, .. } => NavAction::FocusOrOpen {
                    route,
                    title,
                    focus: true,
                },
                other => other,
            },
        };

        let fx = self.exec_nav_in_window(wid, source_tab, effective_nav);
        let commit_task = self.commit(fx);
        Task::batch(vec![commit_task, fetch_task])
    }

    /// Handles external CLI or single-instance Unix socket IPC open requests.
    /// Deduplicates `FocusOrOpen` URLs across all open windows in the matching privacy scope,
    /// switches away from `PrivateWindow`s when opening regular URLs, and guards against
    /// OS default-browser infinite recursion on unclaimed URLs.
    pub fn handle_external_open(&mut self, req: ExternalOpenRequest) -> Task<ShellMessage> {
        let mut tasks = Vec::new();
        let mut fx = WorkspaceEffects::default();
        let geom = self.default_window_geometry();
        let focus = !req.background;

        if self.capabilities.multi_window && (req.private_window || req.new_window) {
            let mut tree = if req.private_window {
                TabTree::new_private_window()
            } else {
                TabTree::new()
            };
            if req.urls.is_empty() {
                if req.private_window || req.private_tab {
                    tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                } else {
                    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                }
            }
            let new_wid = RuntimeWindowId::unique();
            fx.merge(self.workspace.open_window(new_wid, tree, geom, true));
            let want_priv = req.private_window || req.private_tab;
            for raw_url in &req.urls {
                if let Some((parsed_nav, fetch_task)) =
                    self.resolve_url_to_nav(raw_url, None, want_priv, false)
                {
                    let nav = Self::with_nav_focus(parsed_nav, focus);
                    fx.merge(self.exec_nav_in_window(new_wid, None, nav));
                    tasks.push(fetch_task);
                }
            }
            let commit_task = self.commit(fx);
            tasks.insert(0, commit_task);
            if focus && let Some(wid) = self.focused_window_id() {
                tasks.push(iced::window::gain_focus(wid));
            }
            return Task::batch(tasks);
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
                if let Some(reg_wid) = self
                    .workspace
                    .window_ids()
                    .iter()
                    .rev()
                    .copied()
                    .find(|&wid| self.workspace.window(wid).is_some_and(|w| !w.is_private_window()))
                {
                    fx.merge(self.workspace.focus_window(reg_wid));
                } else {
                    let mut tree = TabTree::new();
                    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                    let new_wid = RuntimeWindowId::unique();
                    fx.merge(self.workspace.open_window(new_wid, tree, geom, true));
                }
            } else if (want_private || req.new_window)
                && let Some(wid) = self.workspace.focused_id()
            {
                fx.merge(self.workspace.modify_tab(
                    wid,
                    TabModifyOp::AddBlankTab {
                        parent_id: None,
                        force_private: want_private,
                        select: focus,
                    },
                ));
            }
            let commit_task = self.commit(fx);
            tasks.push(commit_task);
            if focus && let Some(wid) = self.focused_window_id() {
                tasks.push(iced::window::gain_focus(wid));
            }
            return Task::batch(tasks);
        }

        for raw_url in &req.urls {
            if let Some((parsed_nav, fetch_task)) =
                self.resolve_url_to_nav(raw_url, None, want_private, false)
            {
                let nav = Self::with_nav_focus(parsed_nav, focus);
                fx.merge(self.exec_nav_workspace(nav, want_private));
                tasks.push(fetch_task);
            }
        }
        let commit_task = self.commit(fx);
        tasks.insert(0, commit_task);
        if focus && let Some(wid) = self.focused_window_id() {
            tasks.push(iced::window::gain_focus(wid));
        }
        Task::batch(tasks)
    }

    fn open_external_urls_in_window(
        &mut self,
        wid: RuntimeWindowId,
        urls: &[String],
        want_private: bool,
        focus: bool,
    ) -> Task<ShellMessage> {
        let mut fx = WorkspaceEffects::default();
        let mut tasks = Vec::new();
        for raw_url in urls {
            if let Some((parsed_nav, fetch_task)) =
                self.resolve_url_to_nav(raw_url, None, want_private, false)
            {
                let nav = Self::with_nav_focus(parsed_nav, focus);
                fx.merge(self.exec_nav_in_window(wid, None, nav));
                tasks.push(fetch_task);
            }
        }
        let commit_task = self.commit(fx);
        tasks.insert(0, commit_task);
        Task::batch(tasks)
    }

    pub fn activate_current_tab(&mut self) -> Task<ShellMessage> {
        let Some(wid) = self.workspace.focused_id() else {
            return Task::none();
        };
        if let Some(win) = self.workspace.window(wid) {
            self.chrome
                .entry(wid)
                .or_default()
                .sync_url_from_tree(win.tab_tree());
        }
        let ctx = self.make_plugin_update_ctx(self.to_iced_wid(wid));
        let outcomes = self.router.activate_window_current_tab(
            &self.workspace,
            wid,
            ctx,
            &mut self.media_cache,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        let mut tasks = Vec::new();
        for (pid, out) in outcomes {
            tasks.push(self.apply_plugin_outcome(Some(&pid), out));
        }
        Task::batch(tasks)
    }

    // --- Main Update Loop ---

    pub fn update(&mut self, message: ShellMessage) -> Task<ShellMessage> {
        match message {
            ShellMessage::ExternalOpen(req) => self.handle_external_open(req),
            ShellMessage::SettingsWindowOpened(_) => Task::none(),
            ShellMessage::MainWindowOpened(id) => {
                if let Some(primary_rid) = self.workspace.primary_id()
                    && self.to_runtime_wid(id).is_none()
                {
                    self.bind_os_window_id(primary_rid, id);
                }
                self.primary_os_window_opened = true;
                self.query_all_app_window_positions()
            }
            ShellMessage::AppWindowOpened(_) => self.query_all_app_window_positions(),
            ShellMessage::DetachedPanelWindowOpened(wid) => {
                iced::window::position(wid).map(move |position| {
                    ShellMessage::WindowPositionUpdated {
                        window_id: wid,
                        position,
                    }
                })
            }
            ShellMessage::WindowOpened {
                window_id,
                position,
                scale_factor,
            } => {
                self.window_scale_factors
                    .insert(window_id, Self::normalize_scale_factor(scale_factor));
                self.update(ShellMessage::WindowPositionUpdated {
                    window_id,
                    position,
                })
            }
            ShellMessage::WindowRescaled {
                window_id,
                scale_factor,
            } => {
                self.window_scale_factors
                    .insert(window_id, Self::normalize_scale_factor(scale_factor));
                Task::none()
            }
            ShellMessage::WindowPositionUpdated {
                window_id,
                position,
            } => {
                if let Some(rid) = self.to_runtime_wid(window_id)
                    && position.is_some()
                {
                    self.chrome.entry(rid).or_default().screen_position = position;
                } else if let Some(pos) = position
                    && let Some(panel_id) = self
                        .find_detached_panel_by_window(window_id)
                        .map(|(id, _)| id.clone())
                {
                    if let Some(st) = self.dockable_panels.get_mut(&panel_id) {
                        st.detached_position = Some(pos);
                    }
                    self.persist_dockable_panel_prefs(&panel_id);
                }
                Task::none()
            }
            ShellMessage::WindowFocused(window_id) => {
                if self.dragged_tab.is_none()
                    && self.is_app_window(window_id)
                    && self.focused_window_id() != Some(window_id)
                {
                    self.focus_app_window(window_id);
                }
                Task::none()
            }
            ShellMessage::WindowResized {
                window_id,
                width,
                height,
            } => {
                if self.settings_chrome.on_window_resized(
                    &mut self.settings,
                    window_id,
                    width,
                    height,
                ) {
                    return Task::none();
                }
                if let Some(panel_id) = self
                    .find_detached_panel_by_window(window_id)
                    .map(|(id, _)| id.clone())
                {
                    if let Some(st) = self.dockable_panels.get_mut(&panel_id) {
                        st.width = width.max(st.min_width);
                        st.height = height.max(st.min_height);
                    }
                    self.persist_dockable_panel_prefs(&panel_id);
                    return Task::none();
                }
                let resolved_wid = self
                    .to_runtime_wid(window_id)
                    .or_else(|| self.workspace.focused_id());
                if let Some(wid) = resolved_wid {
                    let is_focused = self.workspace.focused_id() == Some(wid);
                    let (active_tab, sb_vis) = self
                        .workspace
                        .window(wid)
                        .map(|w| (w.active_tab_id(), w.geometry.sidebar_visible))
                        .unwrap_or((None, true));
                    let fx = self.workspace.set_window_geometry(
                        wid,
                        WindowGeometry {
                            width,
                            height,
                            sidebar_visible: sb_vis,
                        },
                    );
                    if fx.session_dirty {
                        self.persist_session();
                    }
                    if is_focused {
                        self.settings.save_window_size(width, height);
                        let sidebar_w = if sb_vis {
                            self.settings.sidebar_width
                        } else {
                            0.0
                        };
                        let content_w = (width - sidebar_w).max(320.0);
                        let content_h = (height - 56.0).max(240.0);
                        if let Some(cid) = active_tab
                            && let Some(ctrl) = self.unified_feeds.get_mut(cid)
                        {
                            ctrl.stream.viewport_width = content_w;
                            ctrl.stream.viewport_height = content_h;
                        }
                        let ctx = self.make_plugin_update_ctx(self.to_iced_wid(wid));
                        let outcomes = self.router.notify_window_resized(
                            &self.workspace,
                            active_tab,
                            content_w,
                            content_h,
                            ctx,
                            &mut self.media_cache,
                        );
                        let mut tasks = Vec::new();
                        for (pid, out) in outcomes {
                            tasks.push(self.apply_plugin_outcome(Some(&pid), out));
                        }
                        return Task::batch(tasks);
                    }
                }
                Task::none()
            }
            ShellMessage::WindowCloseRequested(window_id) => {
                if self.settings_chrome.is_window(window_id) {
                    return self.close_settings_window();
                }
                if let Some(panel_id) = self
                    .find_detached_panel_by_window(window_id)
                    .map(|(id, _)| id.clone())
                {
                    return self.close_dockable_panel(&panel_id, true);
                }
                self.close_browser_window_by_id(window_id, true)
            }
            ShellMessage::WindowClosed(window_id) => {
                self.window_scale_factors.remove(&window_id);
                if self
                    .settings_chrome
                    .on_window_closed(&mut self.settings, window_id)
                {
                    return Task::none();
                }
                if let Some(panel_id) = self
                    .find_detached_panel_by_window(window_id)
                    .map(|(id, _)| id.clone())
                {
                    if let Some(st) = self.dockable_panels.get_mut(&panel_id) {
                        st.detached_window_id = None;
                    }
                    return self.close_dockable_panel(&panel_id, true);
                }
                if self.is_app_window(window_id) {
                    return self.close_browser_window_by_id(window_id, false);
                }
                Task::none()
            }
            ShellMessage::WindowScoped(window_id, inner_msg) => {
                if let ShellMessage::Sidebar(SidebarMessage::DragOver(target)) = *inner_msg {
                    if let Some(dragged_id) = self.dragged_tab
                        && let Some(target_tree) = self.tab_tree_for_window(window_id)
                        && (target.position == DropPosition::RootEnd
                            || (dragged_id != target.target_id
                                && !target_tree.is_descendant(dragged_id, target.target_id)))
                    {
                        self.drop_target = Some(target);
                        self.drop_target_window = Some(window_id);
                        self.drag_outside_sidebar = false;
                    }
                    return Task::none();
                }
                if let ShellMessage::Sidebar(SidebarMessage::DragLeave) = *inner_msg {
                    if self.drop_target_window == Some(window_id) {
                        self.drop_target = None;
                    }
                    return Task::none();
                }
                if let ShellMessage::Sidebar(SidebarMessage::Drop) = *inner_msg {
                    let target_win = self.drop_target_window.unwrap_or(window_id);
                    if self.is_app_window(target_win)
                        && self.focused_window_id() != Some(target_win)
                    {
                        self.focus_app_window(target_win);
                    }
                    return self.update(*inner_msg);
                }
                if self.is_app_window(window_id) && self.focused_window_id() != Some(window_id) {
                    self.focus_app_window(window_id);
                }
                self.update(*inner_msg)
            }
            ShellMessage::DragCursorMoved {
                window_id,
                position,
            } => self.handle_drag_cursor_moved(window_id, position),
            ShellMessage::DragCursorLeftWindow(window_id) => {
                if self.dragged_tab.is_some()
                    && self.is_app_window(window_id)
                    && (self.drop_target_window.is_none()
                        || self.drop_target_window == Some(window_id))
                {
                    self.drop_target = None;
                    self.drop_target_window = None;
                    self.drag_outside_sidebar = true;
                }
                Task::none()
            }
            ShellMessage::DockablePanel {
                window_id,
                panel_id,
                action,
            } => self.handle_dockable_panel_ui_action(window_id, panel_id, action),
            ShellMessage::DockablePanelCursorMoved {
                window_id,
                position,
            } => self.handle_dockable_panel_cursor_moved(window_id, position),
            ShellMessage::DockablePanelPointerReleased => {
                self.handle_dockable_panel_pointer_released();
                Task::none()
            }
            ShellMessage::FileDropped(window_id, path) => {
                if let Some((panel_id, panel_st)) = self
                    .find_detached_panel_by_window(window_id)
                    .map(|(id, st)| (id.clone(), st.clone()))
                {
                    let target_tab = panel_id
                        .tab_id
                        .or(panel_st.pinned_tab_id)
                        .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
                    let ctx = self.make_plugin_update_ctx(Some(window_id));
                    let out = self.router.dispatch_event(
                        &self.workspace,
                        &panel_id.plugin_id,
                        ctx,
                        &mut self.media_cache,
                        PluginEvent::FileDropped {
                            window_id: ctx.current_window,
                            active_tab: target_tab,
                            path,
                        },
                    );
                    return self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
                }
                if self.is_app_window(window_id) && self.focused_window_id() != Some(window_id) {
                    self.focus_app_window(window_id);
                }
                let active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
                let active_pid = self
                    .focused_tree()
                    .and_then(|t| self.active_plugin_for_tree(t))
                    .map(str::to_string);
                if let Some(pid) = active_pid {
                    let ctx = self.make_plugin_update_ctx(Some(window_id));
                    let out = self.router.dispatch_event(
                        &self.workspace,
                        &pid,
                        ctx,
                        &mut self.media_cache,
                        PluginEvent::FileDropped {
                            window_id: ctx.current_window,
                            active_tab,
                            path,
                        },
                    );
                    return self.apply_plugin_outcome(Some(&pid), out);
                }
                Task::none()
            }
            ShellMessage::Plugin(rmsg) => {
                let pid = rmsg.plugin_id.clone();
                let ctx = self.make_plugin_update_ctx(None);
                let out =
                    self.router
                        .update_plugin(&self.workspace, ctx, &mut self.media_cache, rmsg);
                self.apply_plugin_outcome(Some(&pid), out)
            }
            ShellMessage::Settings(ev) => {
                let out = self.settings.handle(ev, &mut self.router);
                self.apply_settings_outcome(out)
            }
            ShellMessage::DefaultView(dmsg) => self.handle_default_view_message(dmsg),
            ShellMessage::SearchBar(smsg) => self.handle_search_bar_message(smsg),
            ShellMessage::Sidebar(smsg) => self.handle_sidebar_message(smsg),
            ShellMessage::ShellCmd(cmd) => {
                self.execute_shell_command(self.focused_window_id(), cmd)
            }
            ShellMessage::KeyPressed {
                window_id,
                input,
                is_input_focused,
            } => self.handle_key_pressed(window_id, input, is_input_focused),
            ShellMessage::ModifiersChanged(m) => {
                self.current_modifiers = m;
                Task::none()
            }
            ShellMessage::MouseBack(win_opt) => self.handle_mouse_nav(win_opt, false),
            ShellMessage::MouseForward(win_opt) => self.handle_mouse_nav(win_opt, true),
            ShellMessage::SidebarResizeStarted => {
                self.is_resizing_sidebar = true;
                Task::none()
            }
            ShellMessage::SidebarResized(x) => {
                if self.is_resizing_sidebar {
                    self.settings
                        .set_sidebar_width(x.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH), false);
                }
                Task::none()
            }
            ShellMessage::SidebarResizeEnded => {
                self.is_resizing_sidebar = false;
                self.save_shell_settings();
                Task::none()
            }
            ShellMessage::SidebarWidthReset => {
                self.is_resizing_sidebar = false;
                self.settings.reset_sidebar_width();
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
            ShellMessage::AsyncMediaReady => {
                let pending = self.media_cache.drain_pending_gpu_allocations();
                if pending.is_empty() {
                    return Task::none();
                }
                let tasks: Vec<Task<ShellMessage>> = pending
                    .into_iter()
                    .map(|(key, epoch, handle)| {
                        let alloc_handle = handle.clone();
                        iced::widget::image::allocate(alloc_handle).map(move |result| {
                            ShellMessage::DirectGpuAllocated {
                                key: key.clone(),
                                epoch,
                                handle: handle.clone(),
                                result,
                            }
                        })
                    })
                    .collect();
                Task::batch(tasks)
            }
            ShellMessage::DirectGpuAllocated {
                key,
                epoch,
                handle,
                result,
            } => {
                self.media_cache
                    .commit_direct_gpu_allocation(key, epoch, handle, result.ok());
                Task::none()
            }
        }
    }

    fn close_browser_window_by_id(
        &mut self,
        window_id: iced::window::Id,
        emit_os_close: bool,
    ) -> Task<ShellMessage> {
        let Some(rid) = self.to_runtime_wid(window_id) else {
            return if emit_os_close {
                iced::window::close(window_id)
            } else {
                Task::none()
            };
        };

        if self.workspace.len() <= 1 && self.workspace.contains_window(rid) {
            let close_settings_task = self.close_settings_window();
            let mut close_panel_tasks = Vec::new();
            let detached_ids: Vec<iced::window::Id> = self
                .dockable_panels
                .values_mut()
                .filter_map(|st| st.detached_window_id.take())
                .collect();
            for wid in detached_ids {
                close_panel_tasks.push(iced::window::close(wid));
            }
            let mut fx = WorkspaceEffects::default();
            if self
                .workspace
                .window(rid)
                .is_some_and(|w| w.is_private_window())
            {
                fx.merge(self.workspace.close_window(rid));
            }
            fx.merge(self.workspace.purge_all_private_state());
            let commit_task = self.commit_inner(fx, false, false);
            self.persist_session();
            let mut tasks = vec![close_settings_task, commit_task, iced::exit()];
            tasks.extend(close_panel_tasks);
            return Task::batch(tasks);
        }

        if self.workspace.contains_window(rid) {
            let fx = self.workspace.close_window(rid);
            return self.commit_inner(fx, false, emit_os_close);
        }

        if emit_os_close {
            iced::window::close(window_id)
        } else {
            Task::none()
        }
    }

    fn handle_default_view_message(&mut self, dmsg: DefaultViewMessage) -> Task<ShellMessage> {
        match dmsg {
            DefaultViewMessage::FocusChild(cid) => {
                if let Some(wid) = self.workspace.focused_id() {
                    let fx = self.workspace.modify_tab(wid, TabModifyOp::Select(cid));
                    return self.commit(fx);
                }
                Task::none()
            }
            DefaultViewMessage::CloseChild(cid) => self.close_tab_by_id(cid),
            DefaultViewMessage::OpenNewChildTab => {
                if let Some(wid) = self.workspace.focused_id() {
                    let parent = self.workspace.window(wid).and_then(|w| w.active_tab_id());
                    let mut fx = self.workspace.ensure_sidebar_visible(wid);
                    fx.merge(self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id: parent,
                            force_private: false,
                            select: true,
                        },
                    ));
                    self.chrome.entry(wid).or_default().sidebar_url_input.clear();
                    let commit_task = self.commit(fx);
                    return Task::batch(vec![
                        commit_task,
                        focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                    ]);
                }
                Task::none()
            }
            DefaultViewMessage::FocusUrlBar => {
                if let Some(wid) = self.workspace.focused_id() {
                    let fx = self.workspace.ensure_sidebar_visible(wid);
                    let commit_task = self.commit(fx);
                    return Task::batch(vec![
                        commit_task,
                        focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                    ]);
                }
                focus_and_select_all(sidebar_url_input_id(None))
            }
            DefaultViewMessage::SetContainerMode(cid, mode) => {
                if let Some(wid) = self.workspace.focused_id() {
                    let fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::SetContainerViewMode { tab_id: cid, mode },
                    );
                    return self.commit(fx);
                }
                Task::none()
            }
            DefaultViewMessage::ToggleFeedSortOrder => {
                let _ = self.settings.toggle_feed_sort_order();
                self.sync_active_unified_feed_bodies();
                Task::none()
            }
            DefaultViewMessage::OpenFeedItem {
                source_tab_id,
                target_url,
            } => {
                if target_url.is_empty()
                    && let Some(wid) = self.workspace.window_containing_tab(source_tab_id)
                {
                    let mut fx = self.workspace.focus_window(wid);
                    fx.merge(
                        self.workspace
                            .modify_tab(wid, TabModifyOp::Select(source_tab_id)),
                    );
                    return self.commit(fx);
                }
                let eff_source = if self.workspace.window_containing_tab(source_tab_id).is_some() {
                    Some(source_tab_id)
                } else {
                    self.focused_tree().and_then(|t| t.active_tab_id)
                };
                self.handle_cross_url_request(CrossUrlRequest {
                    source_tab: eff_source,
                    url: target_url,
                    mode: CrossUrlMode::OpenChild,
                })
            }
            DefaultViewMessage::OpenFeedItemBackground {
                source_tab_id,
                target_url,
            } => {
                if target_url.trim().is_empty() {
                    return Task::none();
                }
                let eff_source = if self.workspace.window_containing_tab(source_tab_id).is_some() {
                    Some(source_tab_id)
                } else {
                    self.focused_tree().and_then(|t| t.active_tab_id)
                };
                self.handle_cross_url_request(CrossUrlRequest {
                    source_tab: eff_source,
                    url: target_url,
                    mode: CrossUrlMode::OpenChildBackground,
                })
            }
            DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message,
            } => {
                let Some(wid) = self.workspace.window_containing_tab(container_id) else {
                    return Task::none();
                };
                let Some(win) = self.workspace.window(wid) else {
                    return Task::none();
                };
                let tree = win.tab_tree();
                let is_priv = tree.is_private_window
                    || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                let (mut feed_items, _) = self.router.collect_feed_items(
                    &self.workspace,
                    tree,
                    container_id,
                    &self.media_cache,
                    &self.settings,
                    self.settings.profile().is_standalone,
                );
                sort_feed_items_chronologically(
                    &mut feed_items,
                    self.settings.unified_feed_newest_first,
                );
                let newest_first = self.settings.unified_feed_newest_first;
                let search_state = self.search_states.get(&container_id);
                let est_heights = {
                    let ctrl = self.unified_feeds.entry_or_default(container_id, is_priv);
                    ctrl.stream.clamp_focus_index(feed_items.len());
                    estimate_unified_feed_item_heights_with_search(
                        &feed_items,
                        ctrl,
                        newest_first,
                        search_state,
                    )
                };
                let (outcome, task, focused_source_tab) = {
                    let ctrl = self.unified_feeds.entry_or_default(container_id, is_priv);
                    ctrl.set_smooth_scrolling(
                        self.settings.smooth_wheel_scrolling,
                        self.settings.smooth_keyboard_scrolling,
                    );
                    let card_id_fn =
                        |idx: usize, _: Option<&()>| unified_feed_card_id(container_id, idx);
                    let (out, t) = ctrl.update_with_bodies(
                        message,
                        crate::virtual_stream::VirtualStreamUpdateParams::new(
                            unified_feed_scroller_id(container_id),
                            &est_heights,
                            &card_id_fn,
                        ),
                        |idx| {
                            feed_items.get(idx).map(|it| {
                                (it.stable_u64_key(), Cow::Borrowed(it.body_summary.as_str()))
                            })
                        },
                        move |m| {
                            ShellMessage::DefaultView(DefaultViewMessage::UnifiedFeedStream {
                                container_id,
                                message: m,
                            })
                        },
                    );
                    let src_tab = feed_items.get(ctrl.focused_idx()).map(|it| it.source_tab_id);
                    (out, t, src_tab)
                };
                if let crate::virtual_stream::VirtualStreamOutcome::LinkClicked(url) = outcome {
                    let eff_source = focused_source_tab
                        .filter(|&sid| self.workspace.window_containing_tab(sid).is_some())
                        .or(Some(container_id));
                    let link_task = self.handle_cross_url_request(CrossUrlRequest {
                        source_tab: eff_source,
                        url,
                        mode: CrossUrlMode::OpenChild,
                    });
                    return Task::batch(vec![task, link_task]);
                }
                task
            }
            DefaultViewMessage::EnablePlugin(pid) => {
                let out = self.settings.set_plugin_enabled(&pid, true);
                self.apply_settings_outcome(out)
            }
            DefaultViewMessage::OpenSettingsSection(sec) => self.open_settings(Some(&sec)),
            DefaultViewMessage::OpenExplicitFallbackBrowser(url) => {
                self.launch_or_record_external_url(&url);
                Task::none()
            }
        }
    }

    fn handle_search_bar_message(&mut self, smsg: SearchBarMessage) -> Task<ShellMessage> {
        self.handle_search_bar_message_in_window(None, smsg)
    }

    fn handle_search_bar_message_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
        smsg: SearchBarMessage,
    ) -> Task<ShellMessage> {
        let Some(wid) = bough_runtime::resolve_target_window(&self.workspace, window_override)
        else {
            return Task::none();
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return Task::none();
        };
        let is_uf = self
            .workspace
            .window(wid)
            .and_then(|w| {
                let act = w.active_tab()?;
                act.is_container()
                    .then(|| self.resolved_container_view_mode(w.tab_tree(), act.id))
                    .flatten()
            })
            == Some(ContainerViewMode::UnifiedFeed);
        if is_uf {
            return match smsg {
                SearchBarMessage::QueryChanged(q) => {
                    self.search_states.entry(active_id).or_default().query = q;
                    Task::none()
                }
                SearchBarMessage::Next => self.step_unified_feed_search(active_id, true),
                SearchBarMessage::Prev => self.step_unified_feed_search(active_id, false),
                SearchBarMessage::Submit => {
                    let step_task = self.step_unified_feed_search(active_id, true);
                    let unfocus_task = iced::advanced::widget::operate(
                        iced::advanced::widget::operation::focusable::unfocus(),
                    );
                    Task::batch(vec![step_task, unfocus_task])
                }
                SearchBarMessage::ToggleHighlight => {
                    let entry = self.search_states.entry(active_id).or_default();
                    entry.highlight_enabled = !entry.highlight_enabled;
                    Task::none()
                }
                SearchBarMessage::Close => {
                    self.chrome.entry(wid).or_default().is_search_open = false;
                    if let Some(entry) = self.search_states.get_mut(&active_id) {
                        entry.highlight_enabled = false;
                    }
                    Task::none()
                }
            };
        }
        let active_pid = self
            .workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string);
        let Some(pid) = active_pid else {
            if matches!(smsg, SearchBarMessage::Close) {
                self.chrome.entry(wid).or_default().is_search_open = false;
            }
            return Task::none();
        };
        let ctx = self.make_plugin_update_ctx(self.to_iced_wid(wid));
        match smsg {
            SearchBarMessage::QueryChanged(q) => {
                self.search_states.entry(active_id).or_default().query = q.clone();
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::SearchQueryChanged {
                        tab_id: active_id,
                        query: q,
                    },
                );
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::Next => {
                let q = self
                    .search_states
                    .get(&active_id)
                    .map(|s| s.query.clone())
                    .unwrap_or_default();
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::SearchStep {
                        tab_id: active_id,
                        forward: true,
                        query: q,
                    },
                );
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::Submit => {
                let q = self
                    .search_states
                    .get(&active_id)
                    .map(|s| s.query.clone())
                    .unwrap_or_default();
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::SearchStep {
                        tab_id: active_id,
                        forward: true,
                        query: q,
                    },
                );
                let step_task = self.apply_plugin_outcome(Some(&pid), out);
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                Task::batch(vec![step_task, unfocus_task])
            }
            SearchBarMessage::Prev => {
                let q = self
                    .search_states
                    .get(&active_id)
                    .map(|s| s.query.clone())
                    .unwrap_or_default();
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::SearchStep {
                        tab_id: active_id,
                        forward: false,
                        query: q,
                    },
                );
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::ToggleHighlight => {
                let entry = self.search_states.entry(active_id).or_default();
                entry.highlight_enabled = !entry.highlight_enabled;
                let enabled = entry.highlight_enabled;
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::SearchToggleHighlight {
                        tab_id: active_id,
                        enabled,
                    },
                );
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::Close => {
                self.chrome.entry(wid).or_default().is_search_open = false;
                if let Some(entry) = self.search_states.get_mut(&active_id) {
                    entry.highlight_enabled = false;
                }
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::SearchClosed { tab_id: active_id },
                );
                self.apply_plugin_outcome(Some(&pid), out)
            }
        }
    }

    fn handle_mouse_nav(
        &mut self,
        window_id: Option<iced::window::Id>,
        forward: bool,
    ) -> Task<ShellMessage> {
        if let Some(wid) = window_id
            && self.is_app_window(wid)
            && self.focused_window_id() != Some(wid)
        {
            self.focus_app_window(wid);
        }
        let active_pid = self
            .focused_tree()
            .and_then(|t| self.active_plugin_for_tree(t))
            .map(str::to_string);
        if let Some(pid) = active_pid {
            let ctx = self.make_plugin_update_ctx(window_id);
            if let Some(out) = self.router.dispatch_input(
                &self.workspace,
                &pid,
                ctx,
                &mut self.media_cache,
                PluginInputEvent::MouseNav { forward },
            ) {
                return self.apply_plugin_outcome(Some(&pid), out);
            }
        }
        if forward {
            self.navigate_forward()
        } else {
            self.navigate_back()
        }
    }

    fn handle_key_pressed(
        &mut self,
        window_id: Option<iced::window::Id>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> Task<ShellMessage> {
        self.current_modifiers = iced::keyboard::Modifiers::empty();
        if input.ctrl {
            self.current_modifiers |= iced::keyboard::Modifiers::CTRL;
        }
        if input.shift {
            self.current_modifiers |= iced::keyboard::Modifiers::SHIFT;
        }
        if input.alt {
            self.current_modifiers |= iced::keyboard::Modifiers::ALT;
        }
        if input.command {
            self.current_modifiers |= iced::keyboard::Modifiers::LOGO;
        }

        // 0. Standalone SettingsWindow shortcuts & live keybind recording
        if let Some(wid) = window_id
            && let Some(task) = self.settings_chrome.on_window_key(
                &mut self.settings,
                wid,
                &input,
                is_input_focused,
                &mut self.router,
            )
        {
            self.key_seq_state.clear();
            return task;
        }
        if self.settings.is_recording_keybind() {
            let out = self
                .settings
                .handle_recording_key_input(input, &mut self.router);
            self.key_seq_state.clear();
            return self.apply_settings_outcome(out);
        }

        // 1. Detached DockablePanel window shortcuts
        if let Some(wid) = window_id
            && let Some(panel_id) = self
                .find_detached_panel_by_window(wid)
                .map(|(id, _)| id.clone())
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            if let Some(out) = self.router.dispatch_input(
                &self.workspace,
                &panel_id.plugin_id,
                ctx,
                &mut self.media_cache,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            ) {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                return self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
            }
            if matches!(
                self.settings.match_shell_input(&input, is_input_focused),
                (
                    _,
                    SequenceMatchOutcome::Matched(
                        ShellCommand::IncreaseUiScale
                            | ShellCommand::DecreaseUiScale
                            | ShellCommand::ResetUiScale
                    )
                )
            ) {
                let (_, matched) = self.settings.match_shell_input(&input, is_input_focused);
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                if let SequenceMatchOutcome::Matched(cmd) = matched {
                    return self.execute_shell_command(window_id, cmd);
                }
            }
            if matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
                && !input.ctrl
                && !input.alt
                && !input.shift
                && !input.command
            {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                if is_input_focused {
                    return iced::advanced::widget::operate(
                        iced::advanced::widget::operation::focusable::unfocus(),
                    );
                }
                return self.close_dockable_panel(&panel_id, true);
            }
            if let Some(compiled) = self.router.compiled_keybinds_for(&panel_id.plugin_id) {
                match compiled.match_input(
                    &panel_id.plugin_id,
                    &input,
                    is_input_focused,
                    &mut self.key_seq_state,
                ) {
                    SequenceMatchOutcome::Matched(action_id) => {
                        let out = self.router.dispatch_event(
                            &self.workspace,
                            &panel_id.plugin_id,
                            ctx,
                            &mut self.media_cache,
                            PluginEvent::KeybindAction(action_id),
                        );
                        return self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
                    }
                    SequenceMatchOutcome::PendingPrefix | SequenceMatchOutcome::None => {}
                }
            }
            return Task::none();
        }

        if let Some(wid) = window_id
            && self.is_app_window(wid)
            && self.focused_window_id() != Some(wid)
        {
            self.focus_app_window(wid);
        }

        let ctx = self.make_plugin_update_ctx(window_id);

        // 2. Active plugin & open-panel plugins raw key hooks
        let active_pid = self
            .focused_tree()
            .and_then(|t| self.active_plugin_for_tree(t))
            .map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(out) = self.router.dispatch_input(
                &self.workspace,
                pid,
                ctx,
                &mut self.media_cache,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            )
        {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            return self.apply_plugin_outcome(Some(pid), out);
        }
        let focused_active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        for reg_pid in self.router.registered_ids() {
            if active_pid.as_deref() == Some(reg_pid) {
                continue;
            }
            if !self.router.is_plugin_enabled(
                reg_pid,
                &self.settings,
                self.settings.profile().is_standalone,
            ) {
                continue;
            }
            let has_open_panel_in_focused_window = self.dockable_panels.iter().any(|(id, st)| {
                let matches_tab = match id.tab_id {
                    Some(tid) => focused_active_tab == Some(tid),
                    None => match st.pinned_tab_id {
                        Some(ptid) => self
                            .focused_tree()
                            .is_some_and(|t| t.nodes.contains_key(&ptid)),
                        None => true,
                    },
                };
                id.plugin_id == reg_pid
                    && st.is_open
                    && !st.is_detached
                    && matches_tab
                    && self.router.is_plugin_panel_active(
                        &self.workspace,
                        reg_pid,
                        &id.panel_key,
                        id.tab_id.or(st.pinned_tab_id).or(focused_active_tab),
                        &self.media_cache,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
            });
            if !has_open_panel_in_focused_window {
                continue;
            }
            if let Some(out) = self.router.dispatch_input(
                &self.workspace,
                reg_pid,
                ctx,
                &mut self.media_cache,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            ) {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                return self.apply_plugin_outcome(Some(reg_pid), out);
            }
        }

        // 3. BrowserShell shortcuts (`ShellCommand`, supporting single-stroke & multi-stroke sequences)
        let (had_shell_prefix, shell_match) =
            self.settings.match_shell_input(&input, is_input_focused);
        match shell_match {
            SequenceMatchOutcome::Matched(cmd) => {
                if cmd == ShellCommand::CloseOverlay {
                    if had_shell_prefix {
                        self.key_seq_state.clear();
                        return Task::none();
                    }
                    return self.execute_close_overlay(window_id, is_input_focused);
                }
                self.key_seq_state.clear();
                return self.execute_shell_command(window_id, cmd);
            }
            SequenceMatchOutcome::PendingPrefix => {
                self.key_seq_state.clear();
                return Task::none();
            }
            SequenceMatchOutcome::None => {}
        }

        // 3b. Built-in Container UnifiedFeed scoped stream navigation (`ShellSettings::stream_keybinds`)
        if let Some(container_id) = self.active_unified_feed_container() {
            let has_modal_overlay = self.focused_chrome().is_some_and(|ch| {
                ch.renaming_tab.is_some() || ch.context_menu_tab.is_some() || ch.is_history_open
            });
            if !has_modal_overlay {
                match self.settings.compiled_stream_keybinds().match_input(
                    "__unified_feed__",
                    &input,
                    is_input_focused,
                    &mut self.key_seq_state,
                ) {
                    SequenceMatchOutcome::Matched(action_id) => {
                        return self.handle_unified_feed_stream_action(container_id, &action_id);
                    }
                    SequenceMatchOutcome::PendingPrefix => return Task::none(),
                    SequenceMatchOutcome::None => {}
                }
            }
        }

        // 4. Scoped plugin keybinds (supports single-key & multi-key sequences)
        if let Some(ref pid) = active_pid
            && let Some(compiled) = self.router.compiled_keybinds_for(pid)
        {
            match compiled.match_input(
                pid,
                &input,
                is_input_focused,
                &mut self.key_seq_state,
            ) {
                SequenceMatchOutcome::Matched(action_id) => {
                    let out = self.router.dispatch_event(
                        &self.workspace,
                        pid,
                        ctx,
                        &mut self.media_cache,
                        PluginEvent::KeybindAction(action_id),
                    );
                    return self.apply_plugin_outcome(Some(pid), out);
                }
                SequenceMatchOutcome::PendingPrefix => return Task::none(),
                SequenceMatchOutcome::None => {}
            }
        }
        let open_panel_pids: Vec<String> = self
            .router
            .registered_ids()
            .into_iter()
            .filter(|reg_pid| {
                active_pid.as_deref() != Some(*reg_pid)
                    && self.router.is_plugin_enabled(
                        reg_pid,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
                    && self.dockable_panels.iter().any(|(id, st)| {
                        let matches_tab = match id.tab_id {
                            Some(tid) => focused_active_tab == Some(tid),
                            None => match st.pinned_tab_id {
                                Some(ptid) => self
                                    .focused_tree()
                                    .is_some_and(|t| t.nodes.contains_key(&ptid)),
                                None => true,
                            },
                        };
                        id.plugin_id == *reg_pid
                            && st.is_open
                            && !st.is_detached
                            && matches_tab
                            && self.router.is_plugin_panel_active(
                                &self.workspace,
                                reg_pid,
                                &id.panel_key,
                                id.tab_id.or(st.pinned_tab_id).or(focused_active_tab),
                                &self.media_cache,
                                &self.settings,
                                self.settings.profile().is_standalone,
                            )
                    })
            })
            .map(str::to_string)
            .collect();
        for reg_pid in open_panel_pids {
            if let Some(compiled) = self.router.compiled_keybinds_for(&reg_pid) {
                match compiled.match_input(
                    &reg_pid,
                    &input,
                    is_input_focused,
                    &mut self.key_seq_state,
                ) {
                    SequenceMatchOutcome::Matched(action_id) => {
                        let out = self.router.dispatch_event(
                            &self.workspace,
                            &reg_pid,
                            ctx,
                            &mut self.media_cache,
                            PluginEvent::KeybindAction(action_id),
                        );
                        return self.apply_plugin_outcome(Some(&reg_pid), out);
                    }
                    SequenceMatchOutcome::PendingPrefix => return Task::none(),
                    SequenceMatchOutcome::None => {}
                }
            }
        }

        Task::none()
    }

    pub fn navigate_back(&mut self) -> Task<ShellMessage> {
        self.navigate_back_in_window(None)
    }

    pub fn navigate_back_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
    ) -> Task<ShellMessage> {
        let Some(wid) = bough_runtime::resolve_target_window(&self.workspace, window_override)
        else {
            return Task::none();
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return Task::none();
        };
        let fx = self.workspace.modify_tab(
            wid,
            TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Back,
            },
        );
        self.commit(fx)
    }

    pub fn navigate_forward(&mut self) -> Task<ShellMessage> {
        self.navigate_forward_in_window(None)
    }

    pub fn navigate_forward_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
    ) -> Task<ShellMessage> {
        let Some(wid) = bough_runtime::resolve_target_window(&self.workspace, window_override)
        else {
            return Task::none();
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return Task::none();
        };
        let fx = self.workspace.modify_tab(
            wid,
            TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Forward,
            },
        );
        self.commit(fx)
    }

    pub fn close_tab_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        if self.dragged_tab == Some(id) {
            self.cancel_drag_state();
        }
        let fx = self.workspace.close_tab(id);
        self.commit(fx)
    }

    pub fn close_child_tabs_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        let fx = self.workspace.close_child_tabs(id);
        if self
            .dragged_tab
            .is_some_and(|dt| fx.stashed_tabs.iter().any(|(tid, _, _)| *tid == dt))
        {
            self.cancel_drag_state();
        }
        self.commit(fx)
    }

    pub fn close_subtree_dead_tabs_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        let fx = self.workspace.close_subtree_dead_tabs(id);
        if self
            .dragged_tab
            .is_some_and(|dt| fx.stashed_tabs.iter().any(|(tid, _, _)| *tid == dt))
        {
            self.cancel_drag_state();
        }
        self.commit(fx)
    }

    pub fn close_window_dead_tabs_by_id(&mut self, wid: RuntimeWindowId) -> Task<ShellMessage> {
        let fx = self.workspace.close_window_dead_tabs(wid);
        if self
            .dragged_tab
            .is_some_and(|dt| fx.stashed_tabs.iter().any(|(tid, _, _)| *tid == dt))
        {
            self.cancel_drag_state();
        }
        self.commit(fx)
    }

    fn execute_close_overlay(
        &mut self,
        current_window: Option<iced::window::Id>,
        is_input_focused: bool,
    ) -> Task<ShellMessage> {
        if self.settings.has_pending_key_sequence() || !self.key_seq_state.pending.is_empty() {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            return Task::none();
        }
        if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
            self.cancel_drag_state();
            return Task::none();
        }
        if self.pending_panel_interaction.is_some()
            || self
                .dockable_panels
                .values()
                .any(DockablePanelState::is_interacting)
        {
            self.handle_dockable_panel_pointer_released();
            return Task::none();
        }
        let target_iid = current_window.or_else(|| self.focused_window_id());
        let target_rid = current_window
            .and_then(|wid| self.to_runtime_wid(wid))
            .or_else(|| self.workspace.focused_id());
        if let Some(wid) = target_rid
            && let Some(ch) = self.chrome.get_mut(&wid)
        {
            if ch.renaming_tab.is_some() {
                ch.renaming_tab = None;
                ch.renaming_title.clear();
                return Task::none();
            }
            if ch.context_menu_tab.is_some() {
                ch.context_menu_tab = None;
                return Task::none();
            }
            if ch.is_history_open {
                ch.is_history_open = false;
                return Task::none();
            }
            if ch.is_search_open {
                return self.handle_search_bar_message(SearchBarMessage::Close);
            }
        }
        if self.settings.cancel_pending_reset() {
            return Task::none();
        }

        // If an input inside a docked panel or page is focused, unfocus it first unless plugin consumes Escape;
        // otherwise close any visible docked DockablePanel on this window before background plugin overlays.
        let ctx = self.make_plugin_update_ctx(target_iid);
        let active_tab = target_rid
            .and_then(|wid| self.workspace.window(wid))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab_id());
        if !is_input_focused
            && let Some(cur_wid) = current_window
            && let Some(det_panel_id) = self
                .dockable_panels
                .iter()
                .find_map(|(id, st)| (st.detached_window_id == Some(cur_wid)).then(|| id.clone()))
        {
            return self.close_dockable_panel(&det_panel_id, true);
        }
        let visible_docked_panel = if !is_input_focused {
            let is_focused_win = target_rid == self.workspace.focused_id();
            let target_tree = target_rid
                .and_then(|wid| self.workspace.window(wid).map(|w| w.tab_tree()))
                .or_else(|| self.focused_tree());
            let mut candidates: Vec<DockablePanelId> = self
                .dockable_panels
                .iter()
                .filter(|(id, st)| {
                    if !st.is_open || st.is_detached {
                        return false;
                    }
                    let visible_here = if let Some(tid) = id.tab_id {
                        active_tab == Some(tid)
                    } else if let Some(ptid) = st.pinned_tab_id {
                        target_tree.is_some_and(|t| t.nodes.contains_key(&ptid))
                    } else {
                        is_focused_win
                    };
                    if !visible_here {
                        return false;
                    }
                    let panel_target = id.tab_id.or(st.pinned_tab_id).or(active_tab);
                    self.router.is_plugin_panel_active(
                        &self.workspace,
                        &id.plugin_id,
                        &id.panel_key,
                        panel_target,
                        &self.media_cache,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
                })
                .map(|(id, _)| id.clone())
                .collect();
            candidates.sort_by(|a, b| {
                (&a.plugin_id, &a.panel_key, a.tab_id).cmp(&(&b.plugin_id, &b.panel_key, b.tab_id))
            });
            candidates.pop()
        } else {
            None
        };
        if let Some(panel_id) = visible_docked_panel {
            return self.close_dockable_panel(&panel_id, true);
        }

        let active_pid = self
            .focused_tree()
            .and_then(|t| self.active_plugin_for_tree(t))
            .map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(out) = self.router.dispatch_input(
                &self.workspace,
                pid,
                ctx,
                &mut self.media_cache,
                PluginInputEvent::CloseOverlay { is_input_focused },
            )
        {
            return self.apply_plugin_outcome(Some(pid), out);
        }
        for reg_pid in self.router.registered_ids() {
            if active_pid.as_deref() == Some(reg_pid) {
                continue;
            }
            if !self.router.is_plugin_enabled(
                reg_pid,
                &self.settings,
                self.settings.profile().is_standalone,
            ) {
                continue;
            }
            if let Some(out) = self.router.dispatch_input(
                &self.workspace,
                reg_pid,
                ctx,
                &mut self.media_cache,
                PluginInputEvent::CloseOverlay { is_input_focused },
            ) {
                return self.apply_plugin_outcome(Some(reg_pid), out);
            }
        }
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
    }

    pub fn execute_shell_command(
        &mut self,
        current_window: Option<iced::window::Id>,
        cmd: ShellCommand,
    ) -> Task<ShellMessage> {
        let eff_rid = bough_runtime::resolve_target_window(
            &self.workspace,
            current_window.and_then(|w| self.to_runtime_wid(w)),
        );
        let eff_iid = eff_rid
            .and_then(|r| self.to_iced_wid(r))
            .or(current_window)
            .or_else(|| self.focused_window_id());

        match cmd {
            ShellCommand::CloseOverlay => self.execute_close_overlay(current_window, false),
            ShellCommand::OpenSettings => self.open_settings(None),
            ShellCommand::IncreaseUiScale => {
                self.settings.step_ui_scale(bough_core::UI_SCALE_STEP);
                Task::none()
            }
            ShellCommand::DecreaseUiScale => {
                self.settings.step_ui_scale(-bough_core::UI_SCALE_STEP);
                Task::none()
            }
            ShellCommand::ResetUiScale => {
                self.settings.reset_ui_scale();
                Task::none()
            }
            ShellCommand::NewTab => {
                if let Some(wid) = eff_rid {
                    let parent = self.workspace.window(wid).and_then(|w| w.active_tab_id());
                    let mut fx = self.workspace.ensure_sidebar_visible(wid);
                    fx.merge(self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id: parent,
                            force_private: false,
                            select: true,
                        },
                    ));
                    self.chrome.entry(wid).or_default().sidebar_url_input.clear();
                    let commit_task = self.commit(fx);
                    return Task::batch(vec![
                        commit_task,
                        focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                    ]);
                }
                Task::none()
            }
            ShellCommand::NewContainer => {
                if let Some(wid) = eff_rid {
                    let parent = self.workspace.window(wid).and_then(|w| w.active_tab_id());
                    let mut fx = self.workspace.ensure_sidebar_visible(wid);
                    let add_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddContainer {
                            parent_id: parent,
                            title: "Container".to_string(),
                            select: true,
                        },
                    );
                    if let Some(cid) = add_fx.affected_tab {
                        let ch = self.chrome.entry(wid).or_default();
                        ch.renaming_tab = Some(cid);
                        ch.renaming_title = "Container".to_string();
                    }
                    fx.merge(add_fx);
                    let commit_task = self.commit(fx);
                    return Task::batch(vec![
                        commit_task,
                        focus_and_select_all(tab_rename_input_id(self.to_iced_wid(wid))),
                    ]);
                }
                Task::none()
            }
            ShellCommand::NewPrivateTab => {
                if let Some(wid) = eff_rid {
                    let parent = self.workspace.window(wid).and_then(|w| w.active_tab_id());
                    let mut fx = self.workspace.ensure_sidebar_visible(wid);
                    fx.merge(self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id: parent,
                            force_private: true,
                            select: true,
                        },
                    ));
                    self.chrome.entry(wid).or_default().sidebar_url_input.clear();
                    let commit_task = self.commit(fx);
                    return Task::batch(vec![
                        commit_task,
                        focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                    ]);
                }
                Task::none()
            }
            ShellCommand::NewWindow => {
                if !self.capabilities.multi_window {
                    return self.execute_shell_command(eff_iid, ShellCommand::NewTab);
                }
                let (w, h) = eff_rid
                    .and_then(|wid| self.workspace.window(wid))
                    .map(|win| (win.geometry.width, win.geometry.height))
                    .unwrap_or((self.settings.window_width, self.settings.window_height));
                let mut tree = TabTree::new();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let (new_wid, task) = self.spawn_new_window_with_tree(tree, w, h, true);
                Task::batch(vec![
                    task,
                    focus_and_select_all(sidebar_url_input_id(Some(new_wid))),
                ])
            }
            ShellCommand::NewPrivateWindow => {
                if !self.capabilities.multi_window {
                    return self.execute_shell_command(eff_iid, ShellCommand::NewPrivateTab);
                }
                let (w, h) = eff_rid
                    .and_then(|wid| self.workspace.window(wid))
                    .map(|win| (win.geometry.width, win.geometry.height))
                    .unwrap_or((self.settings.window_width, self.settings.window_height));
                let mut tree = TabTree::new_private_window();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let (new_wid, task) = self.spawn_new_window_with_tree(tree, w, h, true);
                Task::batch(vec![
                    task,
                    focus_and_select_all(sidebar_url_input_id(Some(new_wid))),
                ])
            }
            ShellCommand::MoveTabToNewWindow => {
                if let Some(active_id) = eff_rid
                    .and_then(|wid| self.workspace.window(wid))
                    .and_then(|w| w.active_tab_id())
                {
                    return self.move_tab_subtree_to_new_window(active_id);
                }
                Task::none()
            }
            ShellCommand::CloseActiveTab => {
                if let Some(active_id) = eff_rid
                    .and_then(|wid| self.workspace.window(wid))
                    .and_then(|w| w.active_tab_id())
                {
                    return self.close_tab_by_id(active_id);
                }
                Task::none()
            }
            ShellCommand::CloseChildTabs => {
                if let Some(active_id) = eff_rid
                    .and_then(|wid| self.workspace.window(wid))
                    .and_then(|w| w.active_tab_id())
                {
                    return self.close_child_tabs_by_id(active_id);
                }
                Task::none()
            }
            ShellCommand::CloseSubtreeDeadTabs => {
                if let Some(active_id) = eff_rid
                    .and_then(|wid| self.workspace.window(wid))
                    .and_then(|w| w.active_tab_id())
                {
                    return self.close_subtree_dead_tabs_by_id(active_id);
                }
                Task::none()
            }
            ShellCommand::CloseWindowDeadTabs => {
                if let Some(wid) = eff_rid {
                    return self.close_window_dead_tabs_by_id(wid);
                }
                Task::none()
            }
            ShellCommand::ReopenClosedTab => {
                if let Some(wid) = eff_rid {
                    let fx = self.workspace.reopen_closed_tab(wid, None);
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::ReopenClosedWindow => {
                if !self.capabilities.multi_window {
                    return Task::none();
                }
                let fx = self.workspace.reopen_closed_window(
                    eff_rid,
                    None,
                    RuntimeWindowId::unique,
                );
                self.commit(fx)
            }
            ShellCommand::ClearClosedHistory => {
                let fx = self
                    .workspace
                    .prune_closed_history(eff_rid, HistoryPruneOp::ClearAll);
                self.commit(fx)
            }
            ShellCommand::SelectNextTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextVisible));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::SelectPrevTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevVisible));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::SwitchParentTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::Parent));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::SwitchChildTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::FirstChild));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::SwitchPrevSiblingTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevSibling));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::SwitchNextSiblingTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextSibling));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::MoveTabUp => {
                if let Some(wid) = eff_rid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveUp(id)));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::MoveTabDown => {
                if let Some(wid) = eff_rid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveDown(id)));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::IncreaseIndent => {
                if let Some(wid) = eff_rid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::IncreaseIndent(id)));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::DecreaseIndent => {
                if let Some(wid) = eff_rid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::DecreaseIndent(id)));
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::CollapseActiveTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::CollapseOrSelectParent);
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::ExpandActiveTab => {
                if let Some(wid) = eff_rid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::ExpandOrSelectChild);
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::ToggleSidebar => {
                if let Some(wid) = eff_rid {
                    let fx = self.workspace.toggle_sidebar(wid);
                    return self.commit(fx);
                }
                Task::none()
            }
            ShellCommand::FocusUrlInput => {
                if let Some(wid) = eff_rid {
                    let fx = self.workspace.ensure_sidebar_visible(wid);
                    let commit_task = self.commit(fx);
                    return Task::batch(vec![
                        commit_task,
                        focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                    ]);
                }
                focus_and_select_all(sidebar_url_input_id(None))
            }
            ShellCommand::OpenSearch => {
                if let Some(wid) = eff_rid {
                    self.chrome.entry(wid).or_default().is_search_open = true;
                }
                focus_and_select_all(bottom_search_input_id(eff_iid))
            }
            ShellCommand::FindNext => {
                self.handle_search_bar_message_in_window(eff_rid, SearchBarMessage::Next)
            }
            ShellCommand::FindPrev => {
                self.handle_search_bar_message_in_window(eff_rid, SearchBarMessage::Prev)
            }
            ShellCommand::RenameActiveTab => {
                if let Some(wid) = eff_rid
                    && let Some((tid, title)) = self
                        .workspace
                        .window(wid)
                        .and_then(|w| w.active_tab())
                        .map(|t| (t.id, t.title.clone()))
                {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.renaming_tab = Some(tid);
                    ch.renaming_title = title;
                    return focus_and_select_all(tab_rename_input_id(self.to_iced_wid(wid)));
                }
                Task::none()
            }
            ShellCommand::NavigateBack => self.navigate_back_in_window(eff_rid),
            ShellCommand::NavigateForward => self.navigate_forward_in_window(eff_rid),
        }
    }

    pub fn move_tab_subtree_to_new_window(&mut self, id: TabId) -> Task<ShellMessage> {
        if !self.capabilities.multi_window {
            return Task::none();
        }
        let fx = self
            .workspace
            .tear_off_subtree(id, RuntimeWindowId::unique);
        if fx.opened_windows.is_empty() {
            return Task::none();
        }
        self.commit(fx)
    }

    fn handle_sidebar_message(
        &mut self,
        msg: SidebarMessage<RouterHeaderAction>,
    ) -> Task<ShellMessage> {
        match msg {
            SidebarMessage::NavigateBack => self.navigate_back(),
            SidebarMessage::NavigateForward => self.navigate_forward(),
            SidebarMessage::TabSelected(id) => {
                self.key_seq_state.clear();
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                    let fx = self.workspace.modify_tab(wid, TabModifyOp::Select(id));
                    return self.commit(fx);
                }
                Task::none()
            }
            SidebarMessage::CloseTab(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                self.close_tab_by_id(id)
            }
            SidebarMessage::CloseChildTabs(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                self.close_child_tabs_by_id(id)
            }
            SidebarMessage::CloseSubtreeDeadTabs(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                self.close_subtree_dead_tabs_by_id(id)
            }
            SidebarMessage::UrlInputChanged(val) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().sidebar_url_input = val;
                }
                Task::none()
            }
            SidebarMessage::UrlSubmitted => {
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                let Some(wid) = self.workspace.focused_id() else {
                    return unfocus_task;
                };
                let raw = self
                    .chrome
                    .get(&wid)
                    .map(|c| c.sidebar_url_input.trim().to_string())
                    .unwrap_or_default();
                if raw.is_empty() {
                    return unfocus_task;
                }
                let Some((parent_id, is_priv, active_route)) =
                    self.workspace.window(wid).map(|win| {
                        let (target_parent, priv_ctx) = win.tab_tree().url_bar_nav_target();
                        let act_r = win.active_tab().and_then(|n| n.kind.as_view().cloned());
                        (target_parent, priv_ctx, act_r)
                    })
                else {
                    return unfocus_task;
                };

                let Some((nav, fetch_task)) =
                    self.resolve_url_to_nav(&raw, active_route.as_ref(), is_priv, true)
                else {
                    return unfocus_task;
                };

                self.chrome.entry(wid).or_default().sidebar_url_input.clear();
                let update_matched = Self::should_update_matched_in_place(&nav);
                let router_ref = &self.router;
                let fx = self.workspace.navigate_in_window_with_privacy(
                    wid,
                    parent_id,
                    is_priv,
                    nav,
                    |a, b| router_ref.routes_match(a, b),
                    update_matched,
                );
                let had_activation = !fx.activated_tabs.is_empty();
                let commit_task = self.commit(fx);
                if !had_activation
                    && let Some(win) = self.workspace.window(wid)
                {
                    self.chrome
                        .entry(wid)
                        .or_default()
                        .sync_url_from_tree(win.tab_tree());
                }
                Task::batch(vec![commit_task, fetch_task, unfocus_task])
            }
            SidebarMessage::HeaderAction(RouterHeaderAction::OpenSettings) => {
                self.open_settings(None)
            }
            SidebarMessage::HeaderAction(RouterHeaderAction::PluginAction {
                plugin_id,
                action_id,
            }) => {
                let ctx = self.make_plugin_update_ctx(None);
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &plugin_id,
                    ctx,
                    &mut self.media_cache,
                    PluginEvent::HeaderAction(action_id),
                );
                self.apply_plugin_outcome(Some(&plugin_id), out)
            }
            SidebarMessage::ToggleHistory => {
                if let Some(wid) = self.workspace.focused_id() {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.is_history_open = !ch.is_history_open;
                }
                Task::none()
            }
            SidebarMessage::NewPrivateTab(parent_opt) => {
                if let Some(wid) = self.workspace.focused_id() {
                    let parent_id = parent_opt
                        .or_else(|| self.workspace.window(wid).and_then(|w| w.active_tab_id()));
                    let ch = self.chrome.entry(wid).or_default();
                    ch.context_menu_tab = None;
                    ch.sidebar_url_input.clear();
                    let mut fx = self.workspace.ensure_sidebar_visible(wid);
                    fx.merge(self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id,
                            force_private: true,
                            select: true,
                        },
                    ));
                    let commit_task = self.commit(fx);
                    return Task::batch(vec![
                        commit_task,
                        focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                    ]);
                }
                Task::none()
            }
            SidebarMessage::NewPrivateWindow => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                self.execute_shell_command(
                    self.focused_window_id(),
                    ShellCommand::NewPrivateWindow,
                )
            }
            SidebarMessage::ReopenClosedTab(idx) => {
                if let Some(wid) = self.workspace.focused_id() {
                    let fx = self.workspace.reopen_closed_tab(wid, Some(idx));
                    return self.commit(fx);
                }
                Task::none()
            }
            SidebarMessage::DeleteClosedTab(idx) => {
                let fx = self.workspace.prune_closed_history(
                    self.workspace.focused_id(),
                    HistoryPruneOp::DeleteClosedTab(idx),
                );
                self.commit(fx)
            }
            SidebarMessage::ClearClosedTabs => {
                let fx = self.workspace.prune_closed_history(
                    self.workspace.focused_id(),
                    HistoryPruneOp::ClearClosedTabs,
                );
                self.commit(fx)
            }
            SidebarMessage::ReopenClosedWindow(idx) => {
                let fx = self.workspace.reopen_closed_window(
                    self.workspace.focused_id(),
                    Some(idx),
                    RuntimeWindowId::unique,
                );
                self.commit(fx)
            }
            SidebarMessage::DeleteClosedWindow(idx) => {
                let fx = self.workspace.prune_closed_history(
                    self.workspace.focused_id(),
                    HistoryPruneOp::DeleteClosedWindow(idx),
                );
                self.commit(fx)
            }
            SidebarMessage::ClearClosedWindows => {
                let fx = self.workspace.prune_closed_history(
                    self.workspace.focused_id(),
                    HistoryPruneOp::ClearClosedWindows,
                );
                self.commit(fx)
            }
            SidebarMessage::ClearAllHistory => {
                let fx = self
                    .workspace
                    .prune_closed_history(self.workspace.focused_id(), HistoryPruneOp::ClearAll);
                self.commit(fx)
            }
            SidebarMessage::MoveTabToNewWindow(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                self.cancel_drag_state();
                self.move_tab_subtree_to_new_window(id)
            }
            SidebarMessage::TabPressed(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                self.pending_drag_tab = Some(id);
                self.pending_drag_origin = None;
                self.dragged_tab = None;
                self.dragged_source_window = self
                    .window_owning_tab(id)
                    .or_else(|| self.focused_window_id());
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                Task::none()
            }
            SidebarMessage::DragStarted(id) => {
                self.pending_drag_tab = None;
                self.pending_drag_origin = None;
                self.dragged_tab = Some(id);
                self.dragged_source_window = self
                    .window_owning_tab(id)
                    .or_else(|| self.focused_window_id());
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                self.query_all_app_window_positions()
            }
            SidebarMessage::DragOver(target) => {
                if let Some(dragged_id) = self.dragged_tab
                    && (target.position == DropPosition::RootEnd || dragged_id != target.target_id)
                {
                    self.drop_target = Some(target);
                    self.drop_target_window = self.focused_window_id();
                    self.drag_outside_sidebar = false;
                }
                Task::none()
            }
            SidebarMessage::DragLeave => {
                self.drop_target = None;
                Task::none()
            }
            SidebarMessage::Drop => self.finish_drag(),
            SidebarMessage::CancelDrag => {
                self.cancel_drag_state();
                Task::none()
            }
            SidebarMessage::TabContextMenu(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.context_menu_tab = if ch.context_menu_tab == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                }
                Task::none()
            }
            SidebarMessage::CloseContextMenu => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                Task::none()
            }
            SidebarMessage::StartRename(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                    if let Some(title) = self
                        .workspace
                        .window(wid)
                        .and_then(|w| w.tab_tree().nodes.get(&id))
                        .map(|n| n.title.clone())
                    {
                        let ch = self.chrome.entry(wid).or_default();
                        ch.renaming_tab = Some(id);
                        ch.renaming_title = title;
                        return focus_and_select_all(tab_rename_input_id(self.to_iced_wid(wid)));
                    }
                }
                Task::none()
            }
            SidebarMessage::RenameInputChanged(val) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().renaming_title = val;
                }
                Task::none()
            }
            SidebarMessage::RenameSubmitted => {
                if let Some(wid) = self.workspace.focused_id()
                    && let Some((id, trimmed)) = self.chrome.get_mut(&wid).and_then(|ch| {
                        let id = ch.renaming_tab.take()?;
                        let t = ch.renaming_title.trim().to_string();
                        ch.renaming_title.clear();
                        (!t.is_empty()).then_some((id, t))
                    })
                {
                    let fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::Rename {
                            tab_id: id,
                            title: trimmed,
                        },
                    );
                    return self.commit(fx);
                }
                Task::none()
            }
            SidebarMessage::CancelRename => {
                if let Some(wid) = self.workspace.focused_id() {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.renaming_tab = None;
                    ch.renaming_title.clear();
                }
                Task::none()
            }
            SidebarMessage::MoveTabUp(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::MoveUp(id)));
                task
            }
            SidebarMessage::MoveTabDown(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::MoveDown(id)));
                task
            }
            SidebarMessage::IncreaseIndent(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::IncreaseIndent(id)));
                task
            }
            SidebarMessage::DecreaseIndent(id) => {
                if let Some(wid) = self.workspace.focused_id() {
                    self.chrome.entry(wid).or_default().context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::DecreaseIndent(id)));
                task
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

    fn handle_drag_cursor_moved(
        &mut self,
        window_id: iced::window::Id,
        position: iced::Point,
    ) -> Task<ShellMessage> {
        let mut promotion_task = Task::none();
        if self.dragged_tab.is_none()
            && let Some(pending_id) = self.pending_drag_tab
            && self.is_app_window(window_id)
        {
            if let Some(origin) = self.pending_drag_origin {
                let dx = position.x - origin.x;
                let dy = position.y - origin.y;
                if (dx * dx + dy * dy).sqrt() >= 5.0 {
                    self.pending_drag_tab = None;
                    self.pending_drag_origin = None;
                    self.dragged_tab = Some(pending_id);
                    self.drop_target = None;
                    self.drop_target_window = None;
                    self.drag_outside_sidebar = false;
                    promotion_task = self.query_all_app_window_positions();
                }
            } else {
                self.pending_drag_origin = Some(position);
            }
        }

        if let Some(dragged_id) = self.dragged_tab
            && self.is_app_window(window_id)
        {
            let configured_w = if self.settings.sidebar_width < 100.0 {
                250.0
            } else {
                self.settings.sidebar_width
            };
            let (sidebar_vis, win_w, win_h, src_win_pos) = self
                .window_geometry(window_id)
                .unwrap_or((true, 1280.0, 800.0, None));
            let sidebar_w = if sidebar_vis { configured_w } else { 0.0 };
            let in_window = position.x >= 0.0
                && position.y >= 0.0
                && position.x <= win_w
                && position.y <= win_h;
            let in_own_sidebar = sidebar_vis && in_window && position.x <= sidebar_w + 16.0;

            let mut resolved_sidebar: Option<(iced::window::Id, iced::Point, bool)> =
                if in_own_sidebar {
                    Some((window_id, position, false))
                } else {
                    None
                };

            if resolved_sidebar.is_none()
                && let Some(src_pos) = src_win_pos
            {
                for &other_id in self.window_ids() {
                    if other_id == window_id {
                        continue;
                    }
                    if let Some((other_vis, other_w, other_h, Some(other_pos))) =
                        self.window_geometry(other_id)
                    {
                        let local_pos = iced::Point::new(
                            position.x + (src_pos.x - other_pos.x),
                            position.y + (src_pos.y - other_pos.y),
                        );
                        let in_other_win = local_pos.x >= 0.0
                            && local_pos.y >= 0.0
                            && local_pos.x <= other_w
                            && local_pos.y <= other_h;
                        let other_sidebar_w = if other_vis { configured_w } else { 0.0 };
                        if other_vis && in_other_win && local_pos.x <= other_sidebar_w + 16.0 {
                            resolved_sidebar = Some((other_id, local_pos, true));
                            break;
                        }
                    }
                }
            }

            if let Some((target_win_id, local_pos, is_mapped_cross_window)) = resolved_sidebar {
                self.drag_outside_sidebar = false;
                let switched_window = self.drop_target_window != Some(target_win_id);
                self.drop_target_window = Some(target_win_id);
                if (is_mapped_cross_window || switched_window || self.drop_target.is_none())
                    && let Some(target_tree) = self.tab_tree_for_window(target_win_id)
                {
                    self.drop_target =
                        Sidebar::hit_test_drop_target(target_tree, dragged_id, local_pos.y);
                }
            } else {
                let target_has_screen_pos = self
                    .drop_target_window
                    .and_then(|tw| self.window_geometry(tw))
                    .and_then(|(_, _, _, pos)| pos)
                    .is_some();
                if self.drop_target_window.is_none()
                    || self.drop_target_window == Some(window_id)
                    || (src_win_pos.is_some() && target_has_screen_pos)
                {
                    self.drop_target = None;
                    self.drop_target_window = None;
                    self.drag_outside_sidebar = true;
                }
            }
        }
        promotion_task
    }

    fn finish_drag(&mut self) -> Task<ShellMessage> {
        let pending_opt = self.pending_drag_tab.take();
        self.pending_drag_origin = None;
        let dragged_opt = self.dragged_tab.take();
        let dragged_src_win = self.dragged_source_window.take();
        let drop_target_opt = self.drop_target.take();
        let drop_target_win = self.drop_target_window.take();
        let outside_sidebar = std::mem::replace(&mut self.drag_outside_sidebar, false);

        if let Some(pending_id) = pending_opt
            && dragged_opt.is_none()
        {
            if let Some(src_win) = dragged_src_win
                && self.is_app_window(src_win)
                && self.focused_window_id() != Some(src_win)
            {
                self.focus_app_window(src_win);
            }
            return self.handle_sidebar_message(SidebarMessage::TabSelected(pending_id));
        }

        let Some(dragged_id) = dragged_opt else {
            return Task::none();
        };

        if let Some(drop_target) = drop_target_opt {
            let target_win_id = if drop_target.position == DropPosition::RootEnd {
                drop_target_win
            } else {
                self.window_owning_tab(drop_target.target_id)
                    .or(drop_target_win)
            };
            let target_rid = target_win_id
                .and_then(|iid| self.to_runtime_wid(iid))
                .or_else(|| self.workspace.focused_id());

            let Some(target_wid) = target_rid else {
                return Task::none();
            };

            let pos = match drop_target.position {
                DropPosition::Before => SubtreeDropPos::Before(drop_target.target_id),
                DropPosition::Into => SubtreeDropPos::Into(drop_target.target_id),
                DropPosition::After => SubtreeDropPos::After(drop_target.target_id),
                DropPosition::RootEnd => SubtreeDropPos::RootEnd,
            };
            let fx = self.workspace.move_subtree(dragged_id, target_wid, pos);
            return self.commit(fx);
        }

        if outside_sidebar {
            return self.move_tab_subtree_to_new_window(dragged_id);
        }
        Task::none()
    }

    // --- Rendering (`view`, `view_window`, `view_settings_window`, `subscription`) ---

    pub fn view(&self) -> Element<'_, ShellMessage> {
        let wid = self.focused_window_id();
        let Some(win) = self.workspace.focused_window() else {
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        };
        let content_pal = self.content_palette_for_tree(win.tab_tree());
        let sidebar_pal = self.sidebar_palette_for_tree(win.tab_tree());
        self.render_window_chrome(wid, win, sidebar_pal, content_pal)
    }

    pub fn view_settings_window(&self) -> Element<'_, ShellMessage> {
        self.settings.view(
            SettingsSurface::Window,
            &self.router,
            self.global_palette(),
            ShellMessage::Settings,
            ShellMessage::Plugin,
        )
    }

    pub fn view_window(&self, window_id: iced::window::Id) -> Element<'_, ShellMessage> {
        if self.settings_chrome.is_window(window_id) {
            return self.view_settings_window();
        }
        if let Some((panel_id, panel_state)) = self.find_detached_panel_by_window(window_id) {
            let pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
            let target_tab = panel_id
                .tab_id
                .or(panel_state.pinned_tab_id)
                .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
            if let Some(content) = self.router.view_plugin_panel(
                &self.workspace,
                &panel_id.plugin_id,
                &panel_id.panel_key,
                target_tab,
                &self.media_cache,
                iced::Size::new(panel_state.width, panel_state.height),
                true,
                pal,
                &self.settings,
                self.settings.profile().is_standalone,
            ) {
                let mapped_content = content
                    .smooth_wheel_scrolling(self.settings.smooth_wheel_scrolling)
                    .map(ShellMessage::Plugin);
                let pid_owned = panel_id.clone();
                let allow_pin = !panel_id.is_tab_scoped()
                    && (target_tab.is_some() || panel_state.pinned_tab_id.is_some());
                let rendered = view_detached_panel(
                    panel_state,
                    mapped_content,
                    allow_pin,
                    move |action| ShellMessage::DockablePanel {
                        window_id: Some(window_id),
                        panel_id: pid_owned.clone(),
                        action,
                    },
                    &pal,
                );
                return capture_focused_keyboard(rendered);
            }
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        }
        if let Some(win) = self.window(window_id) {
            let content_pal = self.content_palette_for_tree(win.tab_tree());
            let sidebar_pal = self.sidebar_palette_for_tree(win.tab_tree());
            let el = self.render_window_chrome(Some(window_id), win, sidebar_pal, content_pal);
            if self.focused_window_id() == Some(window_id) {
                return el;
            }
            return el
                .map(move |msg| ShellMessage::WindowScoped(window_id, Box::new(msg)))
                .boxed();
        }
        if self.primary_os_window_opened {
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        }
        self.view()
    }

    fn render_window_chrome<'a>(
        &'a self,
        window_id: Option<iced::window::Id>,
        win: &'a WorkspaceWindow<PluginRoute>,
        sidebar_palette: AppPalette,
        content_palette: AppPalette,
    ) -> Element<'a, ShellMessage> {
        let tab_tree = win.tab_tree();
        let window_size = iced::Size::new(win.geometry.width, win.geometry.height);
        let sidebar_visible = win.geometry.sidebar_visible;
        let runtime_wid = window_id
            .and_then(|wid| self.to_runtime_wid(wid))
            .or_else(|| self.workspace.focused_id());
        let chrome = runtime_wid.and_then(|rid| self.chrome.get(&rid));
        let url_input = chrome.map(|c| c.sidebar_url_input.as_str()).unwrap_or("");
        let context_menu_tab = chrome.and_then(|c| c.context_menu_tab);
        let renaming_tab = chrome.and_then(|c| c.renaming_tab);
        let renaming_title = chrome.map(|c| c.renaming_title.as_str()).unwrap_or("");
        let is_history_open = chrome.is_some_and(|c| c.is_history_open);
        let is_search_open = chrome.is_some_and(|c| c.is_search_open);

        let p = content_palette;
        let sb_p = sidebar_palette;
        let sidebar_width = self
            .settings
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);

        let active_route = tab_tree.get_active_tab().and_then(|t| t.kind.as_view());
        let is_settings_active =
            self.settings.is_window_open() || active_route.is_some_and(PluginRoute::is_settings);

        let sidebar_elem = if sidebar_visible {
            let header_buttons = self.router.header_buttons(
                active_route,
                &self.settings,
                self.settings.profile().is_standalone,
                is_settings_active,
            );
            let drop_target = if self.drop_target_window == window_id
                || (window_id == self.focused_window_id() && self.drop_target_window.is_none())
            {
                self.drop_target
            } else {
                None
            };
            let params = SidebarViewParams {
                window_id,
                tab_tree,
                closed_history: self.workspace.closed_history(runtime_wid),
                url_input,
                url_placeholder: &self.settings.profile().url_placeholder,
                header_buttons,
                dragged_tab: self.dragged_tab,
                drop_target,
                context_menu_tab,
                renaming_tab,
                renaming_title,
                is_history_open,
                smooth_wheel_scrolling: self.settings.smooth_wheel_scrolling,
                ui_font_size: self.settings.ui_font_size,
                tab_font_size: self.settings.tab_font_size,
                palette: sb_p,
                tab_blink: self.tab_blink.as_ref(),
            };
            let sb_view = Sidebar::view_for_window(params, sidebar_width)
                .map(ShellMessage::Sidebar)
                .boxed();
            Some(
                container(capture_focused_keyboard(sb_view))
                    .width(Length::Fixed(sidebar_width))
                    .height(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(sb_p.bg_surface.into()),
                        ..Default::default()
                    })
                    .boxed(),
            )
        } else {
            None
        };

        let active_pane_inner: Element<'a, ShellMessage> =
            if let Some(active_tab) = tab_tree.get_active_tab() {
                let is_priv = tab_tree.is_private_window || active_tab.is_private;
                let search_state = self.search_states.get(&active_tab.id);
                let eff_scale_factor = window_id
                    .or_else(|| self.focused_window_id())
                    .map(|wid| self.window_scale_factor(wid))
                    .unwrap_or(1.0)
                    * self.ui_scale();
                let view_ctx = PluginViewContext {
                    is_private: is_priv,
                    search: search_state,
                    palette: p,
                    window_size,
                    sidebar_width: if sidebar_visible { sidebar_width } else { 0.0 },
                    scale_factor: eff_scale_factor,
                    image_scaling_mode: self.settings.image_scaling_mode,
                    scroll: self.settings.shell_settings().scroll_prefs(),
                    smooth_wheel_scrolling: self.settings.smooth_wheel_scrolling,
                    smooth_keyboard_scrolling: self.settings.smooth_keyboard_scrolling,
                    modifiers: self.current_modifiers,
                };
                match &active_tab.kind {
                    ShellTabKind::Blank => {
                        view_blank_tab(is_priv, &self.settings.profile().url_placeholder, &p)
                            .map(ShellMessage::DefaultView)
                            .boxed()
                    }
                    ShellTabKind::Container => {
                        self.render_container_pane(active_tab.id, tab_tree, view_ctx, &p)
                    }
                    ShellTabKind::View(route) => {
                        if route.is_settings() {
                            let sec = route.settings_section().unwrap_or("appearance");
                            let vis_sb = if sidebar_visible {
                                sidebar_width + 5.0
                            } else {
                                0.0
                            };
                            let surface_size = iced::Size::new(
                                (window_size.width - vis_sb).max(320.0),
                                window_size.height.max(320.0),
                            );
                            self.settings.view(
                                SettingsSurface::Tab {
                                    section: sec,
                                    surface_size,
                                },
                                &self.router,
                                self.global_palette(),
                                ShellMessage::Settings,
                                ShellMessage::Plugin,
                            )
                        } else if let Some(unclaimed_url) = route.unclaimed_url() {
                            let has_fb = self
                                .settings
                                .fallback_browser_command
                                .as_deref()
                                .map(str::trim)
                                .is_some_and(|s| !s.is_empty());
                            view_unclaimed_url_tab(
                                unclaimed_url,
                                has_fb,
                                self.settings.profile().is_standalone,
                                &p,
                            )
                            .map(ShellMessage::DefaultView)
                            .boxed()
                        } else if !self.router.is_plugin_enabled(
                            &route.plugin_id,
                            &self.settings,
                            self.settings.profile().is_standalone,
                        ) {
                            let pname = self
                                .router
                                .plugin_name(&route.plugin_id)
                                .unwrap_or(route.plugin_id.as_str());
                            view_dormant_plugin_tab(&route.plugin_id, pname, &active_tab.title, &p)
                                .map(ShellMessage::DefaultView)
                                .boxed()
                        } else {
                            self.router
                                .view_route(
                                    &self.workspace,
                                    active_tab.id,
                                    route,
                                    &self.media_cache,
                                    view_ctx,
                                )
                                .map(ShellMessage::Plugin)
                                .boxed()
                        }
                    }
                }
            } else {
                view_blank_tab(
                    tab_tree.is_private_window,
                    &self.settings.profile().url_placeholder,
                    &p,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            };

        let active_pane = capture_focused_keyboard(active_pane_inner);
        let mut content_col = column![active_pane]
            .width(Length::Fill)
            .height(Length::Fill);

        if is_search_open {
            let (query, highlight_enabled, status) =
                if let Some(active_id) = tab_tree.active_tab_id {
                    let st = self.search_states.get(&active_id);
                    let q = st.map(|s| s.query.as_str()).unwrap_or("");
                    let hl = st.map(|s| s.highlight_enabled).unwrap_or(true);
                    let status = if self.resolved_container_view_mode(tab_tree, active_id)
                        == Some(ContainerViewMode::UnifiedFeed)
                    {
                        self.unified_feed_search_status_for_tree(tab_tree, active_id, q)
                    } else if let Some(pid) = self.active_plugin_for_tree(tab_tree) {
                        self.router.search_status(
                            &self.workspace,
                            pid,
                            active_id,
                            q,
                            &self.media_cache,
                        )
                    } else {
                        Default::default()
                    };
                    (q, hl, status)
                } else {
                    ("", true, Default::default())
                };
            let bar = capture_focused_keyboard(
                SearchBar::view_for_window(
                    window_id,
                    query,
                    status.match_count,
                    status.current_match_idx,
                    highlight_enabled,
                    &p,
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
        let is_focused_win = window_id == self.focused_window_id();
        let active_tab_id = tab_tree.active_tab_id;
        let mut candidate_panels: Vec<&DockablePanelId> = self
            .dockable_panels
            .iter()
            .filter(|(id, st)| {
                if !st.is_open || st.is_detached {
                    return false;
                }
                if let Some(tid) = id.tab_id {
                    active_tab_id == Some(tid)
                } else if let Some(ptid) = st.pinned_tab_id {
                    tab_tree.nodes.contains_key(&ptid)
                } else {
                    is_focused_win
                }
            })
            .map(|(id, _)| id)
            .collect();
        candidate_panels.sort_by(|a, b| {
            (&a.plugin_id, &a.panel_key, a.tab_id).cmp(&(&b.plugin_id, &b.panel_key, b.tab_id))
        });

        for panel_id in candidate_panels {
            if let Some(panel_state) = self.dockable_panels.get(panel_id) {
                let target_tab = panel_id
                    .tab_id
                    .or(panel_state.pinned_tab_id)
                    .or(active_tab_id);
                let panel_pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
                if let Some(content) = self.router.view_plugin_panel(
                    &self.workspace,
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                    &self.media_cache,
                    window_size,
                    false,
                    panel_pal,
                    &self.settings,
                    self.settings.profile().is_standalone,
                ) {
                    let mapped_content = content
                        .smooth_wheel_scrolling(self.settings.smooth_wheel_scrolling)
                        .map(ShellMessage::Plugin);
                    let pid_owned = panel_id.clone();
                    let allow_pin = !panel_id.is_tab_scoped()
                        && (target_tab.is_some() || panel_state.pinned_tab_id.is_some());
                    layers.push(view_docked_panel(
                        panel_state,
                        mapped_content,
                        allow_pin,
                        move |action| ShellMessage::DockablePanel {
                            window_id,
                            panel_id: pid_owned.clone(),
                            action,
                        },
                        &panel_pal,
                    ));
                }
            }
        }

        crate::media::wrap_iced_autoscroll_root(
            iced::widget::Stack::with_children(layers)
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed(),
        )
    }

    /// Resolves the effective [`ContainerViewMode`] rendered for `container_id` on the focused
    /// window's `TabTree` (accounting for `PluginView::supports_custom_container_view` and `FeedItem` availability).
    pub fn effective_container_view_mode(&self, container_id: TabId) -> Option<ContainerViewMode> {
        let tab_tree = self
            .workspace
            .window_containing_tab(container_id)
            .and_then(|wid| self.workspace.window(wid))
            .map(|w| w.tab_tree())?;
        if !tab_tree
            .nodes
            .get(&container_id)
            .is_some_and(|n| n.is_container())
        {
            return None;
        }
        let can_plugin_merge = self
            .router
            .homogeneous_container_plugin(
                tab_tree,
                container_id,
                &self.settings,
                self.settings.profile().is_standalone,
            )
            .is_some();
        let has_feed_items = self.router.has_any_feed_items(
            &self.workspace,
            tab_tree,
            container_id,
            &self.media_cache,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        let explicit_mode = tab_tree.container_view_mode(container_id);
        Some(match explicit_mode {
            ContainerViewMode::PluginMerged if can_plugin_merge => ContainerViewMode::PluginMerged,
            ContainerViewMode::UnifiedFeed => ContainerViewMode::UnifiedFeed,
            ContainerViewMode::FolderOverview => ContainerViewMode::FolderOverview,
            _ => {
                if can_plugin_merge {
                    ContainerViewMode::PluginMerged
                } else if has_feed_items {
                    ContainerViewMode::UnifiedFeed
                } else {
                    ContainerViewMode::FolderOverview
                }
            }
        })
    }

    fn render_container_pane<'a>(
        &'a self,
        container_id: TabId,
        tab_tree: &'a TabTree<PluginRoute>,
        view_ctx: PluginViewContext<'a>,
        palette: &AppPalette,
    ) -> Element<'a, ShellMessage> {
        let p = *palette;
        let hom = self.router.homogeneous_container_plugin(
            tab_tree,
            container_id,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        let can_plugin_merge = hom.is_some();
        let has_feed_items = self.router.has_any_feed_items(
            &self.workspace,
            tab_tree,
            container_id,
            &self.media_cache,
            &self.settings,
            self.settings.profile().is_standalone,
        );

        let explicit_mode = tab_tree.container_view_mode(container_id);
        let active_mode = self
            .effective_container_view_mode(container_id)
            .unwrap_or(ContainerViewMode::FolderOverview);

        let (mut feed_items, unprojected_count) = if active_mode == ContainerViewMode::UnifiedFeed {
            self.router.collect_feed_items(
                &self.workspace,
                tab_tree,
                container_id,
                &self.media_cache,
                &self.settings,
                self.settings.profile().is_standalone,
            )
        } else {
            (Vec::new(), 0)
        };

        let mode_bar = build_container_mode_bar(
            container_id,
            explicit_mode,
            active_mode,
            can_plugin_merge,
            has_feed_items,
            unprojected_count,
            &p,
        );

        match active_mode {
            ContainerViewMode::PluginMerged => {
                if let Some((pid, descendants)) = hom
                    && let Some(custom_el) = self.router.view_custom_container(
                        &self.workspace,
                        pid,
                        container_id,
                        &descendants,
                        &self.media_cache,
                        view_ctx,
                    )
                {
                    return column![
                        mode_bar.map(ShellMessage::DefaultView).boxed(),
                        custom_el.map(ShellMessage::Plugin).boxed(),
                    ]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .boxed();
                }
                view_container_overview_with_bar_and_scroll(
                    container_id,
                    tab_tree,
                    Some(mode_bar),
                    view_ctx.smooth_wheel_scrolling,
                    &p,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
            ContainerViewMode::UnifiedFeed => {
                let newest_first = self.settings.unified_feed_newest_first;
                sort_feed_items_chronologically(&mut feed_items, newest_first);
                let folder_title = tab_tree
                    .nodes
                    .get(&container_id)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| "Container".to_string());
                let stream_ctrl = self
                    .unified_feeds
                    .get(container_id)
                    .unwrap_or(&self.empty_unified_feed);
                view_container_unified_feed(
                    container_id,
                    &folder_title,
                    &feed_items,
                    newest_first,
                    stream_ctrl,
                    UnifiedFeedViewContext {
                        search: view_ctx.search,
                        mode_bar: Some(mode_bar),
                        media_cache: &self.media_cache,
                        image_scaling_mode: view_ctx.image_scaling_mode,
                        modifiers: view_ctx.modifiers,
                        palette: p,
                    },
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
            ContainerViewMode::FolderOverview | ContainerViewMode::Auto => {
                view_container_overview_with_bar_and_scroll(
                    container_id,
                    tab_tree,
                    Some(mode_bar),
                    view_ctx.smooth_wheel_scrolling,
                    &p,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
        }
    }

    pub fn subscription(&self) -> Subscription<ShellMessage> {
        let events = iced::event::listen_with(|event, status, window_id| match event {
            iced::Event::Window(win_ev) => match win_ev {
                iced::window::Event::Opened {
                    position,
                    scale_factor,
                    ..
                } => Some(ShellMessage::WindowOpened {
                    window_id,
                    position,
                    scale_factor,
                }),
                iced::window::Event::Moved(pt) => Some(ShellMessage::WindowPositionUpdated {
                    window_id,
                    position: Some(pt),
                }),
                iced::window::Event::Focused => Some(ShellMessage::WindowFocused(window_id)),
                iced::window::Event::Rescaled(scale_factor) => {
                    Some(ShellMessage::WindowRescaled {
                        window_id,
                        scale_factor,
                    })
                }
                iced::window::Event::Resized(sz) => Some(ShellMessage::WindowResized {
                    window_id,
                    width: sz.width,
                    height: sz.height,
                }),
                iced::window::Event::CloseRequested => {
                    Some(ShellMessage::WindowCloseRequested(window_id))
                }
                iced::window::Event::Closed => Some(ShellMessage::WindowClosed(window_id)),
                iced::window::Event::FileDropped(path) => {
                    Some(ShellMessage::FileDropped(window_id, path))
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
                    let is_input_focused = matches!(status, iced::event::Status::Captured);
                    let code = match physical_key {
                        iced::keyboard::key::Physical::Code(c) => c,
                        _ => iced::keyboard::key::Code::F24,
                    };
                    let input = key_press_input_from_iced(&key, &code, &modifiers);
                    Some(ShellMessage::KeyPressed {
                        window_id: Some(window_id),
                        input,
                        is_input_focused,
                    })
                }
                _ => None,
            },
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(button)) => {
                let is_input_focused = matches!(status, iced::event::Status::Captured);
                if !is_input_focused {
                    match button {
                        iced::mouse::Button::Back => Some(ShellMessage::MouseBack(Some(window_id))),
                        iced::mouse::Button::Forward => {
                            Some(ShellMessage::MouseForward(Some(window_id)))
                        }
                        _ => None,
                    }
                } else {
                    None
                }
            }
            _ => None,
        });

        let mut subs = vec![events];

        if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
            subs.push(iced::event::listen_with(|event, _status, window_id| {
                match event {
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Left,
                    )) => Some(ShellMessage::Sidebar(SidebarMessage::Drop)),
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                        Some(ShellMessage::DragCursorMoved {
                            window_id,
                            position,
                        })
                    }
                    iced::Event::Mouse(iced::mouse::Event::CursorLeft) => {
                        Some(ShellMessage::DragCursorLeftWindow(window_id))
                    }
                    _ => None,
                }
            }));
        }

        if self.is_resizing_sidebar {
            subs.push(iced::event::listen_with(|event, _status, _window_id| {
                match event {
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                        Some(ShellMessage::SidebarResized(position.x))
                    }
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Left,
                    )) => Some(ShellMessage::SidebarResizeEnded),
                    _ => None,
                }
            }));
        }

        if self.pending_panel_interaction.is_some()
            || self
                .dockable_panels
                .values()
                .any(DockablePanelState::is_interacting)
        {
            subs.push(iced::event::listen_with(|event, _status, window_id| {
                match event {
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                        Some(ShellMessage::DockablePanelCursorMoved {
                            window_id,
                            position,
                        })
                    }
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Left,
                    )) => Some(ShellMessage::DockablePanelPointerReleased),
                    _ => None,
                }
            }));
        }

        let active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        subs.push(
            self.router
                .subscription(
                    &self.workspace,
                    active_tab,
                    &self.media_cache,
                    &self.settings,
                    self.settings.profile().is_standalone,
                )
                .map(ShellMessage::Plugin),
        );

        if self.settings.profile().ipc_enabled {
            subs.push(
                ipc_listener_subscription(self.settings.profile().runtime_socket_path.clone())
                    .map(ShellMessage::ExternalOpen),
            );
        }

        if self.tab_blink.is_some() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(50))
                    .map(|_| ShellMessage::TabBlinkTick),
            );
        }

        if self.media_cache.is_progressive_async() {
            subs.push(
                self.media_cache
                    .completion_subscription()
                    .map(|()| ShellMessage::AsyncMediaReady),
            );
        }

        Subscription::batch(subs)
    }
}

fn build_os_clipboard_read_task(
    kind: ClipboardReadKind,
    on_read: std::sync::Arc<dyn Fn(ClipboardReadData) -> RouterMessage + Send + Sync>,
) -> Task<ShellMessage> {
    match kind {
        ClipboardReadKind::Text => iced::clipboard::read(iced::clipboard::Kind::Text).map(
            move |res| {
                let data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                ShellMessage::Plugin(on_read(data))
            },
        ),
        ClipboardReadKind::Image => iced::clipboard::read(iced::clipboard::Kind::Image).map(
            move |res| {
                let data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                ShellMessage::Plugin(on_read(data))
            },
        ),
        ClipboardReadKind::TextOrImage => {
            iced::clipboard::read(iced::clipboard::Kind::Text).then(move |res| {
                let cb_img = std::sync::Arc::clone(&on_read);
                let cb_txt = std::sync::Arc::clone(&on_read);
                resolve_clipboard_text_or_fallback(
                    res.ok(),
                    move || {
                        iced::clipboard::read(iced::clipboard::Kind::Image).map(move |img_res| {
                            let data = img_res
                                .ok()
                                .map(|arc| clipboard_content_to_read_data(&arc))
                                .unwrap_or_default();
                            ShellMessage::Plugin(cb_img(data))
                        })
                    },
                    move |txt_data| Task::done(ShellMessage::Plugin(cb_txt(txt_data))),
                )
            })
        }
    }
}

pub(crate) fn resolve_clipboard_text_or_fallback<T>(
    text_content: Option<std::sync::Arc<iced::clipboard::Content>>,
    read_image_fallback: impl FnOnce() -> T,
    deliver_text: impl FnOnce(ClipboardReadData) -> T,
) -> T {
    if let Some(arc) = text_content {
        let data = clipboard_content_to_read_data(&arc);
        if data.text.as_deref().is_some_and(|s| !s.is_empty()) {
            return deliver_text(data);
        }
    }
    read_image_fallback()
}

pub(crate) fn clipboard_content_to_read_data(
    content: &iced::clipboard::Content,
) -> ClipboardReadData {
    match content {
        iced::clipboard::Content::Text(s) => ClipboardReadData {
            text: Some(s.clone()),
            image_png: None,
        },
        iced::clipboard::Content::Image(img) => {
            let png = image::RgbaImage::from_raw(img.size.width, img.size.height, img.rgba.to_vec())
                .and_then(|rgba_img| {
                    let mut buf = Vec::new();
                    image::DynamicImage::ImageRgba8(rgba_img)
                        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                        .ok()?;
                    Some(buf)
                });
            ClipboardReadData {
                text: None,
                image_png: png,
            }
        }
        _ => ClipboardReadData::default(),
    }
}
