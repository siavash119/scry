//! Unified multi-window `egui` / `eframe` `BrowserShell` hosting `ViewRouter`, `ShellWorkspace`,
//! `SettingsController`, `MediaStore`, `DockablePanel`s, multi-viewport windows, and Tokio tasks.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bough_core::{
    ContainerViewMode, DockablePanelPrefs, DomainKey, DomainKeyCode, DomainNamedKey,
    ExternalOpenRequest, FeedItem, HistoryDirection, HistoryPruneOp, KeyModifiers, KeyPressInput,
    KeySequenceState, MediaExpansionMode, MediaKey, NavAction, PluginTabStore,
    STREAM_ACTION_ACTIVATE, STREAM_ACTION_BOTTOM, STREAM_ACTION_NEXT, STREAM_ACTION_PREV,
    STREAM_ACTION_TOP, STREAM_ACTION_ZOOM_MEDIA, SequenceMatchOutcome, ShellCommand, ShellTabKind,
    Size2D, SubtreeDropPos, TabId, TabModifyOp, TabStep, TabTree, TreeArrange, WindowGeometry,
    WorkspaceEffects, matching_feed_item_indices, sort_feed_items_chronologically,
};
use bough_runtime::{
    ActiveKeybindRecording, ClipboardPayload, ClipboardReadData, ClipboardReadKind, CrossUrlMode,
    CrossUrlRequest, FileDialogKind, FileDialogRequest, FileDialogSpec, FocusCycleIntent,
    FocusTarget, HostCapabilities, KeybindDraftKey, MediaStore, OpenPanelInfo, PluginCore,
    PluginEvent, PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginPanelAction,
    PluginRoute, PluginTask, PluginUpdateContext, RouterMessage, RuntimeCliOutcome,
    RuntimeWindowId, SYSTEM_PLUGIN_ID, ScrollAlignMode, ScrollOp, ScrollSlot, SettingsController,
    SettingsEvent, SettingsOutcome, SettingsPickerKind, ShellProfile, ShellWorkspace,
    TabSearchState, UNIFIED_FEED_KEYBIND_SCOPE, apply_plugin_outcome_core_mutations,
    apply_settings_tab_section_update, bind_ipc_listener_for_profile, resolve_and_dispatch_cli,
    resolve_target_window, try_forward_for_profile,
};
use egui::{CentralPanel, CornerRadius, Frame, Margin, Stroke, Vec2};

use crate::default_views::FolderOverviewState;
use crate::dockable_panel::{
    DockablePanelId, DockablePanelState, DockablePanelUiAction, render_panel_chrome_bar,
    show_docked_panel_window,
};
use crate::input::{key_press_input_from_egui, modifiers_from_egui, unfocus_all};
use crate::media::{
    SharedTabPrivateMedia, forget_private_media_keys, install_bough_image_loaders_with_registry,
    set_active_private_rendering_tab,
};
use crate::plugin::{EguiPanelMeta, EguiViewContext};
use crate::router::ViewRouter;
use crate::theme::{AppPalette, CustomColorsExt, palette_to_visuals};
use crate::virtual_stream::{
    EguiVirtualStreamState, clear_any_key_pressed_this_frame, mark_any_key_pressed_this_frame,
};

pub const MIN_SIDEBAR_WIDTH: f32 = 140.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 700.0;

fn shared_tokio_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RT: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        let worker_threads = bough_runtime::default_io_worker_threads();
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(worker_threads)
            .thread_name("bough-egui-async")
            .enable_all()
            .build()
            .ok()
    })
    .as_ref()
}

fn enter_shared_tokio_runtime() -> Option<tokio::runtime::EnterGuard<'static>> {
    shared_tokio_runtime().map(tokio::runtime::Runtime::enter)
}

enum AsyncShellEvent {
    Plugin(RouterMessage),
    Settings(SettingsEvent),
    ExternalOpen(ExternalOpenRequest),
}

#[derive(Default)]
struct EguiScreenshotTrackerState {
    in_flight: usize,
    aborted: bool,
}

#[derive(Default)]
struct EguiScreenshotTracker {
    state: Mutex<EguiScreenshotTrackerState>,
    cvar: std::sync::Condvar,
}

impl EguiScreenshotTracker {
    fn is_aborted(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .aborted
    }

    fn in_flight(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight
    }

    fn abort_and_wait(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.aborted = true;
        while guard.in_flight > 0 {
            guard = self.cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn wait_idle(&self, timeout: Duration) -> bool {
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
}

struct EguiScreenshotInFlightGuard {
    tracker: Arc<EguiScreenshotTracker>,
}

impl EguiScreenshotInFlightGuard {
    fn acquire(tracker: &Arc<EguiScreenshotTracker>) -> Self {
        let mut guard = tracker.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.in_flight = guard.in_flight.saturating_add(1);
        drop(guard);
        Self {
            tracker: Arc::clone(tracker),
        }
    }
}

impl Drop for EguiScreenshotInFlightGuard {
    fn drop(&mut self) {
        let mut guard = self
            .tracker
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.in_flight = guard.in_flight.saturating_sub(1);
        drop(guard);
        self.tracker.cvar.notify_all();
    }
}

/// Per-window transient sidebar, search bar, rename, and focus chrome state.
#[derive(Debug, Clone, Default)]
pub struct EguiWindowChrome {
    pub sidebar_url_input: String,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub context_menu_tab: Option<TabId>,
    pub context_menu_pos: Option<egui::Pos2>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub pending_focus_url: bool,
    pub pending_focus_search: bool,
    pub pending_focus_rename: bool,
}

impl EguiWindowChrome {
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
            self.context_menu_pos = None;
        }
        if self.renaming_tab == Some(tab_id) {
            self.renaming_tab = None;
            self.renaming_title.clear();
        }
    }
}

/// Active live keyboard chord-sequence capture state in `SettingsWindow` or `bough://settings`.
pub type KeybindRecordingState = ActiveKeybindRecording;

/// Active sidebar tab drag-and-drop operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabDragState {
    pub dragged_tab: TabId,
    pub source_window: RuntimeWindowId,
    pub hover_drop: Option<(RuntimeWindowId, SubtreeDropPos)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ViewportTarget {
    BrowserWindow(RuntimeWindowId),
    SettingsWindow,
    DetachedPanel(DockablePanelId),
    Unknown,
}

fn read_child_viewport_info(
    ctx: &egui::Context,
    vp_id: egui::ViewportId,
    vp_class: egui::ViewportClass,
) -> egui::ViewportInfo {
    ctx.input(|i| {
        i.raw.viewports.get(&vp_id).cloned().unwrap_or_else(|| {
            if matches!(
                vp_class,
                egui::ViewportClass::Immediate | egui::ViewportClass::Deferred
            ) {
                i.viewport().clone()
            } else {
                egui::ViewportInfo::default()
            }
        })
    })
}

fn is_viewport_occluded(ctx: &egui::Context, vp_id: egui::ViewportId) -> bool {
    ctx.input(|i| {
        i.raw
            .viewports
            .get(&vp_id)
            .and_then(|v| v.occluded)
            .unwrap_or(false)
    })
}

#[derive(Default)]
pub(crate) struct RepaintBroadcast {
    pub(crate) ctx: Option<egui::Context>,
    pub(crate) visible_viewports: Vec<egui::ViewportId>,
}

impl RepaintBroadcast {
    pub(crate) fn request_all(&self) {
        let Some(ref ctx) = self.ctx else {
            return;
        };
        if self.visible_viewports.is_empty() {
            ctx.request_repaint();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        for &vp_id in &self.visible_viewports {
            ctx.request_repaint_of(vp_id);
        }
    }

    pub(crate) fn request_peer_viewports(&self) {
        let Some(ref ctx) = self.ctx else {
            return;
        };
        if self.visible_viewports.len() <= 1 {
            return;
        }
        for &vp_id in &self.visible_viewports {
            ctx.request_repaint_of(vp_id);
        }
    }
}

#[cfg(any(feature = "wgpu", feature = "glow"))]
struct EframeShellApp {
    shell: Arc<Mutex<BrowserShell>>,
}

#[cfg(any(feature = "wgpu", feature = "glow"))]
impl eframe::App for EframeShellApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let _rt_guard = enter_shared_tokio_runtime();
        if let Ok(mut sh) = self.shell.lock() {
            sh.sync_visible_viewports_from_input(ctx);
            sh.drain_async_events();
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Ok(mut sh) = self.shell.lock() {
            eframe::App::raw_input_hook(&mut *sh, ctx, raw_input);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Ok(mut sh) = self.shell.lock() {
            eframe::App::ui(&mut *sh, ui, frame);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if let Ok(sh) = self.shell.lock() {
            eframe::App::clear_color(&*sh, visuals)
        } else {
            [0.0, 0.0, 0.0, 1.0]
        }
    }
}

/// Unified multi-window `egui` browser shell hosting [`ViewRouter`] and [`ShellWorkspace`].
pub struct BrowserShell {
    pub(crate) capabilities: HostCapabilities,
    pub(crate) settings: SettingsController,
    pub(crate) router: ViewRouter,
    pub(crate) workspace: ShellWorkspace,
    pub(crate) media: MediaStore,
    pub(crate) chrome: HashMap<RuntimeWindowId, EguiWindowChrome>,
    pub(crate) search_states: HashMap<TabId, TabSearchState>,
    pub(crate) unified_feeds: PluginTabStore<EguiVirtualStreamState<()>>,
    pub(crate) folder_overviews: PluginTabStore<FolderOverviewState>,
    pub(crate) dockable_panels: HashMap<DockablePanelId, DockablePanelState>,
    pub(crate) last_content_sizes: HashMap<RuntimeWindowId, (f32, f32)>,
    pub(crate) last_window_titles: HashMap<RuntimeWindowId, String>,
    pub(crate) initialized_viewports: HashSet<egui::ViewportId>,
    pub(crate) deferred_self: Option<std::sync::Weak<Mutex<BrowserShell>>>,
    pub(crate) pending_x11_wm_snapshots: HashMap<egui::ViewportId, (HashSet<u32>, String, String)>,
    pub(crate) sidebar_width_dirty: bool,
    pub(crate) drag_state: Option<TabDragState>,
    pub(crate) current_modifiers: KeyModifiers,
    pub(crate) key_seq_state: KeySequenceState,
    pub(crate) sandbox_clipboard: Option<ClipboardPayload>,
    pub(crate) recorded_external_urls: Vec<String>,
    pub(crate) pending_unfocus: bool,
    pub(crate) pending_focus_cycle: Option<FocusCycleIntent>,
    pub(crate) pending_plugin_focus: Vec<(String, FocusTarget)>,
    pub(crate) pending_purged_private_keys: HashSet<MediaKey>,
    pub(crate) tab_private_media: SharedTabPrivateMedia,
    x11_wm_class: crate::x11_wm_class::X11WmClassApplier,
    async_tx: tokio::sync::mpsc::UnboundedSender<AsyncShellEvent>,
    async_rx: tokio::sync::mpsc::UnboundedReceiver<AsyncShellEvent>,
    repaint_ctx: Arc<Mutex<RepaintBroadcast>>,
    screenshot_tracker: Arc<EguiScreenshotTracker>,
    plugin_task_tracker: Arc<EguiScreenshotTracker>,
    task_aborts: Vec<tokio::task::AbortHandle>,
    timer_aborts: HashMap<String, tokio::task::AbortHandle>,
    wakeup_aborts: HashMap<String, tokio::task::AbortHandle>,
    ipc_abort: Option<tokio::task::AbortHandle>,
}

impl Drop for BrowserShell {
    fn drop(&mut self) {
        if let Some(ab) = self.ipc_abort.take() {
            ab.abort();
        }
        for ab in self.task_aborts.drain(..) {
            ab.abort();
        }
        for (_, ab) in self.timer_aborts.drain() {
            ab.abort();
        }
        for (_, ab) in self.wakeup_aborts.drain() {
            ab.abort();
        }
        self.screenshot_tracker.abort_and_wait();
    }
}

impl BrowserShell {
    fn ensure_egui_toolkit_profile(profile: ShellProfile) -> ShellProfile {
        if profile.toolkit_id == bough_runtime::DEFAULT_TOOLKIT_ID {
            profile.with_toolkit_id("egui")
        } else {
            profile
        }
    }

    /// Unified desktop entry point for `bough` and `rschan` when running on `bough-egui`.
    pub fn run(
        profile: ShellProfile,
        build_router: impl Fn() -> ViewRouter + Send + Sync + 'static,
    ) -> eframe::Result {
        let profile = Self::ensure_egui_toolkit_profile(profile);
        let default_filter = format!(
            "warn,wgpu_hal=error,{}=info,bough=info,bough_core=info,bough_runtime=info,bough_egui=info,bough_plugin_chan=info,bough_plugin_notes=info",
            profile.app_id.replace('-', "_")
        );
        let _ = tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_filter)),
            )
            .try_init();

        let _rt_guard = enter_shared_tokio_runtime();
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
                let profile = Self::ensure_egui_toolkit_profile(*profile);
                if try_forward_for_profile(&profile, &ext_req) {
                    return Ok(());
                }
                let initial_req = (!ext_req.is_empty_default()).then_some(ext_req);
                Self::run_eframe_native(profile, router, initial_req)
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

    #[cfg(any(feature = "wgpu", feature = "glow"))]
    fn run_eframe_native(
        profile: ShellProfile,
        router: ViewRouter,
        initial_open: Option<ExternalOpenRequest>,
    ) -> eframe::Result {
        let mut shell = if let Some(ref req) = initial_open
            && req.private_window
        {
            Self::new_private(profile.clone(), router)
        } else {
            Self::new(profile.clone(), router)
        };
        shell.start_ipc_listener();
        if let Some(req) = initial_open {
            if req.private_window {
                if !req.urls.is_empty()
                    && let Some(wid) = shell.workspace.focused_id()
                {
                    shell.open_external_urls_in_window(wid, &req.urls, true, !req.background);
                }
            } else {
                shell.handle_external_open(req);
            }
        }

        let geom = shell.default_window_geometry();
        let app_name = shell.settings.profile().app_name.clone();
        let app_id = shell.settings.profile().app_id.clone();
        let initial_title = shell.title();
        if let Some(&primary_wid) = shell.workspace.window_ids().first() {
            shell
                .last_window_titles
                .insert(primary_wid, initial_title.clone());
        }

        let renderer = {
            #[cfg(feature = "wgpu")]
            {
                eframe::Renderer::Wgpu
            }
            #[cfg(all(feature = "glow", not(feature = "wgpu")))]
            {
                eframe::Renderer::Glow
            }
        };
        let native_options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title(&initial_title)
                .with_app_id(&app_id)
                .with_inner_size([geom.width, geom.height])
                .with_min_inner_size([480.0, 360.0]),
            renderer,
            #[cfg(feature = "wgpu")]
            wgpu_options: egui_wgpu::WgpuConfiguration::default()
                .with_surface_config(Self::default_wgpu_surface_config()),
            persist_window: false,
            ..Default::default()
        };

        eframe::run_native(
            &app_name,
            native_options,
            Box::new(move |cc: &eframe::CreationContext<'_>| {
                let root_class = shell.settings.profile().app_id.clone();
                shell
                    .x11_wm_class
                    .init_from_creation_context(cc, &root_class, &root_class);
                shell.install_loaders(&cc.egui_ctx);
                let shared_shell = shell.into_shared();
                Ok(Box::new(EframeShellApp {
                    shell: shared_shell,
                }))
            }),
        )
    }

    /// Non-blocking `wgpu` swapchain configuration (`PresentMode::AutoNoVsync` / `Mailbox` with
    /// `desired_maximum_frame_latency = Some(2)`) so multi-window X11/Wayland sessions never stall
    /// `vkAcquireNextImageKHR` for `1,000ms` when a peer window is unmapped or occluded by the WM.
    #[cfg(feature = "wgpu")]
    pub fn default_wgpu_surface_config() -> egui_wgpu::SurfaceConfig {
        egui_wgpu::SurfaceConfig {
            present_mode: wgpu::PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: Some(2),
        }
    }

    /// Wraps this [`BrowserShell`] in a shared handle so native child viewports (`SecondaryWindow`,
    /// detached `DockablePanel`s, and `SettingsWindow`) render independently via
    /// [`egui::Context::show_viewport_deferred`].
    pub fn into_shared(self) -> Arc<Mutex<Self>> {
        let arc = Arc::new(Mutex::new(self));
        if let Ok(mut guard) = arc.lock() {
            guard.deferred_self = Some(Arc::downgrade(&arc));
        }
        arc
    }

    #[cfg(not(any(feature = "wgpu", feature = "glow")))]
    fn run_eframe_native(
        _profile: ShellProfile,
        _router: ViewRouter,
        _initial_open: Option<ExternalOpenRequest>,
    ) -> eframe::Result {
        Err(eframe::Error::AppCreation(Box::new(std::io::Error::other(
            "No eframe GPU renderer feature enabled on bough-egui (enable `wgpu` or `glow`)",
        ))))
    }

    pub fn new(profile: ShellProfile, mut router: ViewRouter) -> Self {
        let profile = Self::ensure_egui_toolkit_profile(profile);
        let settings = SettingsController::load(profile);
        let init_geom = WindowGeometry {
            width: settings.window_width.max(480.0),
            height: settings.window_height.max(360.0),
            sidebar_visible: true,
        };
        let (workspace, startup_fx) = if let Some(json) = settings.read_session_json()
            && let Ok((ws, fx)) =
                ShellWorkspace::from_session_json(&json, RuntimeWindowId::unique)
        {
            (ws, fx)
        } else {
            let tree = router.default_tree(settings.profile().is_standalone);
            ShellWorkspace::from_single_tree(RuntimeWindowId::unique(), tree, init_geom)
        };
        Self::new_with_settings_and_workspace(settings, router, workspace, startup_fx)
    }

    pub fn new_private(profile: ShellProfile, router: ViewRouter) -> Self {
        let mut tree = TabTree::new_private_window();
        tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        Self::new_with_tree(profile, router, tree)
    }

    pub fn new_with_tree(
        profile: ShellProfile,
        router: ViewRouter,
        tab_tree: TabTree<PluginRoute>,
    ) -> Self {
        let profile = Self::ensure_egui_toolkit_profile(profile);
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
    ) -> Self {
        let _rt_guard = enter_shared_tokio_runtime();
        let (async_tx, async_rx) = tokio::sync::mpsc::unbounded_channel();
        let init_task = router.init_all(settings.profile(), &settings);
        let mut shell = Self {
            capabilities: HostCapabilities::desktop(),
            settings,
            router,
            workspace,
            media: MediaStore::new(),
            chrome: HashMap::new(),
            search_states: HashMap::new(),
            unified_feeds: PluginTabStore::new(),
            folder_overviews: PluginTabStore::new(),
            dockable_panels: HashMap::new(),
            last_content_sizes: HashMap::new(),
            last_window_titles: HashMap::new(),
            initialized_viewports: HashSet::new(),
            deferred_self: None,
            pending_x11_wm_snapshots: HashMap::new(),
            sidebar_width_dirty: false,
            drag_state: None,
            current_modifiers: KeyModifiers::EMPTY,
            key_seq_state: KeySequenceState::default(),
            sandbox_clipboard: None,
            recorded_external_urls: Vec::new(),
            pending_unfocus: false,
            pending_focus_cycle: None,
            pending_plugin_focus: Vec::new(),
            pending_purged_private_keys: HashSet::new(),
            tab_private_media: Arc::new(std::sync::RwLock::new(HashMap::new())),
            x11_wm_class: crate::x11_wm_class::X11WmClassApplier::new(),
            async_tx,
            async_rx,
            repaint_ctx: Arc::new(Mutex::new(RepaintBroadcast::default())),
            screenshot_tracker: Arc::new(EguiScreenshotTracker::default()),
            plugin_task_tracker: Arc::new(EguiScreenshotTracker::default()),
            task_aborts: Vec::new(),
            timer_aborts: HashMap::new(),
            wakeup_aborts: HashMap::new(),
            ipc_abort: None,
        };
        shell.spawn_plugin_task(init_task);
        shell.commit(startup_fx);
        shell.sync_plugin_subscriptions();
        shell
    }

    /// Installs `egui_extras` local image loaders and `PrivateMediaBytesLoader` onto `ctx`,
    /// disables `egui`'s end-of-pass keyboard zoom hook so `pixels_per_point` only changes before
    /// `begin_pass`, synchronizes `ui_scale`, and registers `ctx` for background task wakeups.
    pub fn install_loaders(&mut self, ctx: &egui::Context) {
        install_bough_image_loaders_with_registry(
            ctx,
            self.media.private_bytes().clone(),
            Arc::clone(&self.tab_private_media),
        );
        self.sync_zoom_factor_before_pass(ctx);
        if let Ok(mut guard) = self.repaint_ctx.lock() {
            guard.ctx = Some(ctx.clone());
        }
        self.sync_visible_viewports_from_input(ctx);
    }

    pub(crate) fn sync_visible_viewports_from_map(
        &self,
        ctx: &egui::Context,
        vp_map: Option<&egui::ViewportIdMap<egui::ViewportInfo>>,
    ) {
        let is_occ = |vp_id: egui::ViewportId| -> bool {
            if let Some(map) = vp_map {
                map.get(&vp_id).and_then(|v| v.occluded).unwrap_or(false)
            } else {
                is_viewport_occluded(ctx, vp_id)
            }
        };
        let mut visible = Vec::with_capacity(4);
        if !is_occ(egui::ViewportId::ROOT) {
            visible.push(egui::ViewportId::ROOT);
        }
        for &sec_wid in self.workspace.window_ids().iter().skip(1) {
            let vp = Self::secondary_viewport_id(sec_wid);
            if !is_occ(vp) && !visible.contains(&vp) {
                visible.push(vp);
            }
        }
        for (panel_id, st) in &self.dockable_panels {
            if st.is_open && st.is_detached {
                let vp = panel_id.viewport_id();
                if !is_occ(vp) && !visible.contains(&vp) {
                    visible.push(vp);
                }
            }
        }
        if self.settings.is_window_open() {
            let vp = Self::settings_viewport_id();
            if !is_occ(vp) && !visible.contains(&vp) {
                visible.push(vp);
            }
        }
        if let Ok(mut guard) = self.repaint_ctx.lock() {
            guard.ctx = Some(ctx.clone());
            guard.visible_viewports = visible;
        }
    }

    pub(crate) fn sync_visible_viewports_from_input(&self, ctx: &egui::Context) {
        self.sync_visible_viewports_from_map(ctx, None);
    }

    pub(crate) fn request_visible_viewports_repaint(&self) {
        if let Ok(guard) = self.repaint_ctx.lock() {
            guard.request_all();
        }
    }

    pub(crate) fn request_peer_viewports_repaint(&self) {
        if let Ok(guard) = self.repaint_ctx.lock() {
            guard.request_peer_viewports();
        }
    }

    /// Synchronizes [`egui::Context::zoom_factor`] and global [`egui::Style`] (`TextOptions`,
    /// `ui_font_size`, and scroll preferences) strictly before a root layout pass begins so neither
    /// `pixels_per_point` nor `TextOptions` (`FontColorTransferFunction`) mutates mid-pass between
    /// `ViewportId::ROOT` and nested `Immediate` child viewports (`SettingsWindow` / panels).
    fn sync_zoom_factor_before_pass(&self, ctx: &egui::Context) {
        if ctx.options(|o| o.zoom_with_keyboard) {
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
        }
        let desired = bough_core::normalize_ui_scale(self.settings.shell_settings().ui_scale);
        if (ctx.zoom_factor() - desired).abs() > 1e-4 {
            ctx.set_zoom_factor(desired);
        }
        let global_p = self.global_palette();
        let ui_font_pt = self.settings.shell_settings().ui_font_size;
        let scroll_prefs = self.settings.shell_settings().scroll_prefs();
        let mut desired_style = (*ctx.global_style()).clone();
        desired_style.animation_time = 0.0;
        crate::theme::apply_typography_with_size_to_style(&mut desired_style, ui_font_pt);
        desired_style.visuals = palette_to_visuals(&global_p);
        crate::theme::apply_scroll_prefs_to_style(&mut desired_style, scroll_prefs);
        if *ctx.global_style() != desired_style {
            ctx.set_global_style(desired_style);
        }
    }

    fn request_zoom_repaint_if_dirty(&self, ctx: &egui::Context) {
        let desired = bough_core::normalize_ui_scale(self.settings.shell_settings().ui_scale);
        if (ctx.zoom_factor() - desired).abs() > 1e-4 {
            ctx.request_repaint();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    /// Starts the single-instance Unix domain socket IPC listener (`<app>-egui.sock`) on the
    /// background Tokio runtime when `profile.ipc_enabled` is `true`.
    pub fn start_ipc_listener(&mut self) {
        if !self.settings.profile().ipc_enabled || self.ipc_abort.is_some() {
            return;
        }
        let Some(rt) = shared_tokio_runtime() else {
            return;
        };
        let prof = self.settings.profile().clone();
        let tx = self.async_tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let handle = rt.spawn(async move {
            if let Ok(Some(listener)) = bind_ipc_listener_for_profile(&prof).await {
                while let Some(req) = listener.next_request().await {
                    if tx.send(AsyncShellEvent::ExternalOpen(req)).is_err() {
                        break;
                    }
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                }
            }
        });
        self.ipc_abort = Some(handle.abort_handle());
    }

    /// Executes one complete headless frame against `ctx` (draining background tasks, processing
    /// keyboard/pointer input, laying out all panels & multi-window viewports, and clearing
    /// `textures_delta` so `epaint`'s `Drop` debug assertion never panics without a GPU renderer).
    pub fn run_headless_frame(&mut self, ctx: &egui::Context, mut raw_input: egui::RawInput) -> egui::FullOutput {
        let _rt_guard = enter_shared_tokio_runtime();
        self.install_loaders(ctx);
        self.drain_async_events();
        raw_input.viewports.entry(raw_input.viewport_id).or_default();
        self.intercept_raw_input(ctx, &mut raw_input);
        self.sync_zoom_factor_before_pass(ctx);
        if raw_input.viewport_id != egui::ViewportId::ROOT {
            raw_input.viewport_id = egui::ViewportId::ROOT;
            raw_input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default();
        }
        let mut output = ctx.run_ui(raw_input, |ui| {
            self.ui_root(ui);
        });
        self.drain_async_events();
        self.request_zoom_repaint_if_dirty(ctx);
        output.textures_delta.clear();
        output
    }

    /// Stable [`egui::ViewportId`] for the standalone `SettingsWindow`.
    pub fn settings_viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("bough_settings_window")
    }

    pub(crate) fn secondary_viewport_id(wid: RuntimeWindowId) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(("bough_window", wid))
    }

    /// Returns the [`egui::ViewportId`] hosting `wid` (`ViewportId::ROOT` for the primary window,
    /// or its secondary viewport ID otherwise).
    pub fn viewport_id_for_window(&self, wid: RuntimeWindowId) -> egui::ViewportId {
        if self.workspace.window_ids().first() == Some(&wid) {
            egui::ViewportId::ROOT
        } else {
            Self::secondary_viewport_id(wid)
        }
    }

    fn find_detached_panel_by_viewport(&self, vp_id: egui::ViewportId) -> Option<DockablePanelId> {
        self.dockable_panels
            .iter()
            .find(|(id, st)| st.is_open && st.is_detached && id.viewport_id() == vp_id)
            .map(|(id, _)| id.clone())
    }

    fn classify_viewport(&self, vp_id: egui::ViewportId) -> ViewportTarget {
        if vp_id == Self::settings_viewport_id() && self.settings.is_window_open() {
            return ViewportTarget::SettingsWindow;
        }
        if let Some(panel_id) = self.find_detached_panel_by_viewport(vp_id) {
            return ViewportTarget::DetachedPanel(panel_id);
        }
        if let Some(&sec_wid) = self
            .workspace
            .window_ids()
            .iter()
            .skip(1)
            .find(|&&w| Self::secondary_viewport_id(w) == vp_id)
        {
            return ViewportTarget::BrowserWindow(sec_wid);
        }
        if vp_id == egui::ViewportId::ROOT
            && let Some(&primary_wid) = self.workspace.window_ids().first()
        {
            return ViewportTarget::BrowserWindow(primary_wid);
        }
        ViewportTarget::Unknown
    }

    // --- Public Inspection & Control Helpers ---

    pub fn profile(&self) -> &ShellProfile {
        self.settings.profile()
    }

    pub fn capabilities(&self) -> HostCapabilities {
        self.capabilities
    }

    pub fn set_capabilities(&mut self, capabilities: HostCapabilities) {
        self.capabilities = capabilities;
        if !self.can_open_settings_window() && self.settings.is_window_open() {
            self.settings.mark_window_closed();
        }
        if !self.can_detach_panels() {
            for st in self.dockable_panels.values_mut() {
                st.is_detached = false;
            }
            self.sync_plugins_open_panels();
        }
    }

    pub fn with_capabilities(mut self, capabilities: HostCapabilities) -> Self {
        self.set_capabilities(capabilities);
        self
    }

    pub fn is_settings_window_open(&self) -> bool {
        self.can_open_settings_window() && self.settings.is_window_open()
    }

    pub fn close_settings_window(&mut self) {
        self.settings.mark_window_closed();
    }

    fn can_open_settings_window(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    fn can_detach_panels(&self) -> bool {
        self.capabilities.multi_window && self.capabilities.detached_auxiliary_windows
    }

    pub fn window_title(&self, wid: RuntimeWindowId) -> String {
        let app_name = &self.settings.profile().app_name;
        self.workspace
            .window(wid)
            .or_else(|| self.workspace.focused_window())
            .map(|win| win.window_title(app_name))
            .unwrap_or_else(|| app_name.clone())
    }

    pub fn title(&self) -> String {
        if let Some(wid) = self
            .workspace
            .focused_id()
            .or_else(|| self.workspace.window_ids().first().copied())
        {
            self.window_title(wid)
        } else {
            self.settings.profile().app_name.clone()
        }
    }

    pub fn settings(&self) -> &SettingsController {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut SettingsController {
        &mut self.settings
    }

    /// Runs a [`SettingsController`] state transition against `self.router` and coordinates all
    /// resulting [`SettingsOutcome`] side effects.
    pub fn apply_settings(
        &mut self,
        f: impl FnOnce(&mut SettingsController, &mut ViewRouter) -> SettingsOutcome,
    ) {
        let out = f(&mut self.settings, &mut self.router);
        self.apply_settings_outcome(out);
    }

    /// Stages text in the in-memory sandbox clipboard when running under a sandboxed [`ShellProfile`].
    pub fn set_sandbox_clipboard_text(&mut self, text: impl Into<String>) {
        self.write_clipboard(ClipboardPayload::Text(text.into()));
    }

    pub fn workspace(&self) -> &ShellWorkspace {
        &self.workspace
    }

    pub fn router(&self) -> &ViewRouter {
        &self.router
    }

    pub fn router_mut(&mut self) -> &mut ViewRouter {
        &mut self.router
    }

    pub fn media_store(&self) -> &MediaStore {
        &self.media
    }

    pub fn media_store_mut(&mut self) -> &mut MediaStore {
        &mut self.media
    }

    pub fn plugin<C: PluginCore>(&self, plugin_id: &str) -> Option<&C> {
        self.router.plugin::<C>(plugin_id)
    }

    pub fn plugin_mut<C: PluginCore>(&mut self, plugin_id: &str) -> Option<&mut C> {
        self.router.plugin_mut::<C>(plugin_id)
    }

    pub fn plugin_tabs<C: PluginCore>(
        &self,
        plugin_id: &str,
    ) -> Option<&bough_core::PluginTabStore<C::TabState>> {
        self.router.plugin_tabs::<C>(plugin_id)
    }

    pub fn focused_tree(&self) -> Option<&TabTree<PluginRoute>> {
        self.workspace.focused_window().map(|w| w.tab_tree())
    }

    pub fn active_url_input(&self) -> &str {
        self.workspace
            .focused_id()
            .and_then(|wid| self.chrome.get(&wid))
            .map(|c| c.sidebar_url_input.as_str())
            .unwrap_or("")
    }

    pub fn recorded_external_urls(&self) -> &[String] {
        &self.recorded_external_urls
    }

    pub fn sandbox_clipboard(&self) -> Option<&ClipboardPayload> {
        self.sandbox_clipboard.as_ref()
    }

    pub fn is_panel_open(&self, plugin_id: &str, panel_key: &str) -> bool {
        self.dockable_panels
            .iter()
            .any(|(id, st)| id.plugin_id == plugin_id && id.panel_key == panel_key && st.is_open)
    }

    pub fn plugin_header_context(&self, plugin_id: &str) -> PluginHeaderContext<'_> {
        let active_route = self
            .focused_tree()
            .and_then(|t| t.active_tab_id.and_then(|id| t.nodes.get(&id)))
            .and_then(|n| n.kind.as_view());
        PluginHeaderContext::new(self.router.open_panels_for(plugin_id), active_route)
    }

    pub fn global_palette(&self) -> AppPalette {
        self.settings.global_colors().to_palette()
    }

    pub fn active_plugin_for_tree<'a>(&self, tree: &'a TabTree<PluginRoute>) -> Option<&'a str> {
        let active_id = tree.active_tab_id?;
        let node = tree.nodes.get(&active_id)?;
        match &node.kind {
            ShellTabKind::View(r) => {
                if r.plugin_id == SYSTEM_PLUGIN_ID {
                    return None;
                }
                self.router
                    .is_plugin_enabled(
                        &r.plugin_id,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
                    .then_some(r.plugin_id.as_str())
            }
            ShellTabKind::Container => {
                let (pid, _) = self.router.homogeneous_container_plugin(
                    tree,
                    active_id,
                    &self.settings,
                    self.settings.profile().is_standalone,
                )?;
                let mode = node.container_view_mode;
                if matches!(mode, ContainerViewMode::Auto | ContainerViewMode::PluginMerged) {
                    Some(pid)
                } else {
                    None
                }
            }
            ShellTabKind::Blank => None,
        }
    }

    pub fn content_palette_for_window(&self, wid: RuntimeWindowId) -> AppPalette {
        let pid = self
            .workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()));
        self.settings.content_colors(pid).to_palette()
    }

    pub fn sidebar_palette_for_window(&self, wid: RuntimeWindowId) -> AppPalette {
        let pid = self
            .workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()));
        self.settings.sidebar_colors(pid).to_palette()
    }

    pub fn content_palette(&self) -> AppPalette {
        self.workspace
            .focused_id()
            .map(|w| self.content_palette_for_window(w))
            .unwrap_or_else(|| self.global_palette())
    }

    pub fn sidebar_palette(&self) -> AppPalette {
        self.workspace
            .focused_id()
            .map(|w| self.sidebar_palette_for_window(w))
            .unwrap_or_else(|| self.global_palette())
    }

    /// Returns the focused item index of a live `Container` `UnifiedFeed` stream, if present.
    pub fn unified_feed_focused_idx(&self, container_id: TabId) -> Option<usize> {
        self.unified_feeds
            .get(container_id)
            .map(EguiVirtualStreamState::focused_idx)
    }

    /// Returns the vertical scroll offset (`scroll_y`) of a live `Container` `UnifiedFeed` stream, if present.
    pub fn unified_feed_scroll_y(&self, container_id: TabId) -> Option<f32> {
        self.unified_feeds
            .get(container_id)
            .map(|uf| uf.stream.scroll_y)
    }

    /// Returns the most recently mounted item index range of a live `Container` `UnifiedFeed` `VirtualList`.
    pub fn unified_feed_mounted_range(&self, container_id: TabId) -> Option<std::ops::Range<usize>> {
        self.unified_feeds
            .get(container_id)
            .map(|uf| uf.last_mounted_range.clone())
    }

    /// Returns the active middle-click auto-scroll origin for `container_id` in `UnifiedFeed`, if active.
    pub fn unified_feed_autoscroll_origin(&self, container_id: TabId) -> Option<egui::Pos2> {
        self.unified_feeds
            .get(container_id)
            .and_then(|uf| uf.autoscroll.origin())
    }

    /// Returns the vertical scroll offset (`scroll_y`) of a live `Container` `FolderOverview` view, if present.
    pub fn folder_overview_scroll_y(&self, container_id: TabId) -> Option<f32> {
        self.folder_overviews.get(container_id).map(|fo| fo.scroll_y)
    }

    /// Returns the active middle-click auto-scroll origin for `container_id` in `FolderOverview`, if active.
    pub fn folder_overview_autoscroll_origin(&self, container_id: TabId) -> Option<egui::Pos2> {
        self.folder_overviews
            .get(container_id)
            .and_then(|fo| fo.autoscroll.origin())
    }

    /// Returns `true` if `container_id` currently retains any live or stashed `UnifiedFeed` state in memory.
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
            .map(|uf| uf.stream.root_media_expansion_mode(item_key))
    }

    fn collect_sorted_unified_feed_items(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        let (mut items, _) = self.router.collect_feed_items(
            &self.workspace,
            tree,
            container_id,
            &self.media,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        sort_feed_items_chronologically(&mut items, self.settings.unified_feed_newest_first);
        items
    }

    fn active_unified_feed_container(&self, window_id: Option<RuntimeWindowId>) -> Option<TabId> {
        let wid = window_id
            .filter(|w| self.workspace.contains_window(*w))
            .or_else(|| self.workspace.focused_id())?;
        let win = self.workspace.window(wid)?;
        let tree = win.tab_tree();
        let active_id = tree.active_tab_id?;
        let node = tree.nodes.get(&active_id)?;
        if !node.is_container() {
            return None;
        }
        let is_standalone = self.settings.profile().is_standalone;
        let can_merge = self
            .router
            .homogeneous_container_plugin(tree, active_id, &self.settings, is_standalone)
            .is_some_and(|(pid, _)| self.router.supports_custom_container_view(pid));
        let (items, _) = self.router.collect_feed_items(
            &self.workspace,
            tree,
            active_id,
            &self.media,
            &self.settings,
            is_standalone,
        );
        let resolved = crate::default_views::resolve_container_view_mode(
            node.container_view_mode,
            can_merge,
            !items.is_empty(),
        );
        (resolved == ContainerViewMode::UnifiedFeed).then_some(active_id)
    }

    fn handle_unified_feed_stream_action(&mut self, container_id: TabId, action_id: &str) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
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
            return;
        };

        let len = feed_items.len();
        if len == 0 {
            return;
        }

        if action_id == STREAM_ACTION_ACTIVATE {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.stream.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx()) {
                self.handle_cross_url_request(CrossUrlRequest {
                    source_tab: Some(item.source_tab_id),
                    url: item.target_url.clone(),
                    mode: CrossUrlMode::OpenChild,
                });
            }
            return;
        }

        if action_id == STREAM_ACTION_ZOOM_MEDIA {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.stream.clamp_focus_index(len);
            let idx = uf.focused_idx();
            if let Some(item) = feed_items
                .get(idx)
                .filter(|it| it.thumbnail_path.is_some())
            {
                let item_key = item.stable_u64_key();
                let mode = uf.stream.toggle_media_zoom(item_key, None);
                uf.virtual_list.reset();
                uf.queue_scroll_op(ScrollOp::AlignItem {
                    item_key,
                    sub_path: None,
                    slot: ScrollSlot::Media,
                    mode: ScrollAlignMode::ExpandedMedia {
                        is_expanded: mode.is_expanded(),
                        is_selected: true,
                    },
                });
            }
            return;
        }

        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        uf.stream.clamp_focus_index(len);
        let maybe_target = match action_id {
            STREAM_ACTION_NEXT => uf.stream.navigate_next(len, None),
            STREAM_ACTION_PREV => uf.stream.navigate_prev(len, None),
            STREAM_ACTION_TOP => uf.stream.navigate_top(len),
            STREAM_ACTION_BOTTOM => uf.stream.navigate_bottom(len),
            _ => None,
        };
        if let Some(target) = maybe_target {
            uf.queue_stream_scroll_target(target, |idx, _| {
                let ikey = feed_items
                    .get(idx)
                    .map_or(idx as u64, FeedItem::stable_u64_key);
                (ikey, None)
            });
        }
    }

    pub fn send_plugin_message<C: PluginCore>(&mut self, plugin_id: &str, msg: C::Message) {
        let _rt_guard = enter_shared_tokio_runtime();
        let ctx = self.make_plugin_update_ctx(None);
        let out = self.router.send_plugin_message::<C>(
            &self.workspace,
            ctx,
            &mut self.media,
            plugin_id,
            msg,
        );
        self.apply_plugin_outcome(Some(plugin_id), out);
    }

    pub fn submit_url(&mut self, url: &str) {
        let Some(wid) = self.workspace.focused_id() else {
            return;
        };
        self.chrome.entry(wid).or_default().sidebar_url_input = url.to_string();
        self.submit_window_url(wid);
    }

    pub fn submit_window_url(&mut self, wid: RuntimeWindowId) {
        let raw = self
            .chrome
            .get(&wid)
            .map(|c| c.sidebar_url_input.trim().to_string())
            .unwrap_or_default();
        if raw.is_empty() {
            self.pending_unfocus = true;
            return;
        }
        let Some((parent_id, is_priv, active_route)) = self.workspace.window(wid).map(|win| {
            let (target_parent, priv_ctx) = win.tab_tree().url_bar_nav_target();
            let act_r = win.active_tab().and_then(|n| n.kind.as_view().cloned());
            (target_parent, priv_ctx, act_r)
        }) else {
            return;
        };
        let Some(nav) = self.resolve_url_to_nav(&raw, active_route.as_ref(), is_priv, true) else {
            self.pending_unfocus = true;
            return;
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
        self.commit(fx);
        if !had_activation && let Some(win) = self.workspace.window(wid) {
            self.chrome
                .entry(wid)
                .or_default()
                .sync_url_from_tree(win.tab_tree());
        }
        self.pending_unfocus = true;
    }

    // --- Async Bridge, Subscriptions, Clipboard & File Dialogs ---

    pub fn drain_async_events(&mut self) {
        let _rt_guard = enter_shared_tokio_runtime();
        let mut batch = Vec::new();
        while let Ok(ev) = self.async_rx.try_recv() {
            batch.push(ev);
        }
        for ev in batch {
            match ev {
                AsyncShellEvent::Plugin(rmsg) => {
                    let pid = rmsg.plugin_id.clone();
                    let ctx = self.make_plugin_update_ctx(None);
                    let out = self
                        .router
                        .update_plugin(&self.workspace, ctx, &mut self.media, rmsg);
                    self.apply_plugin_outcome(Some(&pid), out);
                }
                AsyncShellEvent::Settings(sev) => {
                    let out = self.settings.handle(sev, &mut self.router);
                    self.apply_settings_outcome(out);
                }
                AsyncShellEvent::ExternalOpen(req) => {
                    self.handle_external_open(req);
                }
            }
        }
    }

    /// Returns the number of background offscreen screenshot jobs currently in flight for this shell.
    pub fn pending_screenshot_count(&self) -> usize {
        self.screenshot_tracker.in_flight()
    }

    /// Blocks up to `timeout` until all in-flight offscreen screenshot jobs for this shell finish,
    /// then drains resulting async plugin completions onto the shell state.
    pub fn wait_for_pending_screenshots(&mut self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let now = std::time::Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            if !self.screenshot_tracker.wait_idle(remaining) {
                self.drain_async_events();
                return false;
            }
            self.drain_async_events();
            if self.screenshot_tracker.in_flight() == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
        }
    }

    /// Returns the number of background `PluginTask` futures currently in flight for this shell.
    pub fn pending_plugin_task_count(&self) -> usize {
        self.plugin_task_tracker.in_flight()
    }

    /// Blocks up to `timeout` until all in-flight `PluginTask` futures (and any follow-up tasks
    /// spawned while draining their completions) finish, draining them onto the shell state.
    pub fn wait_for_pending_plugin_tasks(&mut self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let now = std::time::Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            if !self.plugin_task_tracker.wait_idle(remaining) {
                self.drain_async_events();
                return false;
            }
            self.drain_async_events();
            if self.plugin_task_tracker.in_flight() == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
        }
    }

    fn spawn_plugin_task(&mut self, task: PluginTask<RouterMessage>) {
        let (ready, futures) = task.into_parts();
        for msg in ready {
            let pid = msg.plugin_id.clone();
            let ctx = self.make_plugin_update_ctx(None);
            let out = self
                .router
                .update_plugin(&self.workspace, ctx, &mut self.media, msg);
            self.apply_plugin_outcome(Some(&pid), out);
        }
        if futures.is_empty() {
            return;
        }
        let Some(rt) = shared_tokio_runtime() else {
            return;
        };
        for fut in futures {
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let in_flight_guard = EguiScreenshotInFlightGuard::acquire(&self.plugin_task_tracker);
            let handle = rt.spawn(async move {
                let _guard = in_flight_guard;
                let msg = fut.await;
                let _ = tx.send(AsyncShellEvent::Plugin(msg));
                if let Ok(guard) = repaint.lock() {
                    guard.request_all();
                }
            });
            self.task_aborts.push(handle.abort_handle());
        }
    }

    fn sync_plugin_subscriptions(&mut self) {
        let active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let subs = self.router.plugin_subscriptions(
            &self.workspace,
            active_tab,
            &self.media,
            &self.settings,
            self.settings.profile().is_standalone,
        );

        let desired_timers: HashSet<String> = subs
            .timers
            .iter()
            .map(|t| format!("{}@{}", t.id, t.every.as_millis()))
            .collect();
        self.timer_aborts.retain(|k, ab| {
            if desired_timers.contains(k) {
                true
            } else {
                ab.abort();
                false
            }
        });

        let desired_wakeups: HashSet<String> =
            subs.wakeups.iter().map(|w| w.id.to_string()).collect();
        self.wakeup_aborts.retain(|k, ab| {
            if desired_wakeups.contains(k) {
                true
            } else {
                ab.abort();
                false
            }
        });

        let Some(rt) = shared_tokio_runtime() else {
            return;
        };

        for t in subs.timers {
            let tkey = format!("{}@{}", t.id, t.every.as_millis());
            if self.timer_aborts.contains_key(&tkey) {
                continue;
            }
            let every = t.every.max(Duration::from_millis(16));
            let on_tick = t.on_tick;
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let handle = rt.spawn(async move {
                let mut interval = tokio::time::interval(every);
                interval.tick().await;
                loop {
                    interval.tick().await;
                    let msg = on_tick();
                    if tx.send(AsyncShellEvent::Plugin(msg)).is_err() {
                        break;
                    }
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                }
            });
            self.timer_aborts.insert(tkey, handle.abort_handle());
        }

        for w in subs.wakeups {
            if self.wakeup_aborts.contains_key(w.id) {
                continue;
            }
            let notify = w.notify;
            let on_wake = w.on_wake;
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let handle = rt.spawn(async move {
                loop {
                    notify.notified().await;
                    let msg = on_wake();
                    if tx.send(AsyncShellEvent::Plugin(msg)).is_err() {
                        break;
                    }
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                }
            });
            self.wakeup_aborts.insert(w.id.to_string(), handle.abort_handle());
        }
    }

    fn write_clipboard(&mut self, payload: ClipboardPayload) {
        if self.settings.profile().is_sandboxed {
            if let ClipboardPayload::Text(ref s) = payload
                && let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.copy_text(s.clone());
            }
            self.sandbox_clipboard = Some(payload);
            return;
        }

        match payload {
            ClipboardPayload::Text(s) => {
                if let Ok(guard) = self.repaint_ctx.lock()
                    && let Some(ref ctx) = guard.ctx
                {
                    ctx.copy_text(s.clone());
                }
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(s);
                }
            }
            ClipboardPayload::RgbaImage {
                width,
                height,
                rgba,
            } => {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_image(arboard::ImageData {
                        width: width as usize,
                        height: height as usize,
                        bytes: std::borrow::Cow::Borrowed(rgba.as_slice()),
                    });
                }
            }
            ClipboardPayload::Files(paths) => {
                let joined = paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("\n");
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(joined);
                }
            }
        }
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

    fn spawn_os_file_dialog(
        &mut self,
        spec: FileDialogSpec,
        on_done: impl FnOnce(Option<PathBuf>) -> AsyncShellEvent + Send + 'static,
    ) {
        let Some(rt) = shared_tokio_runtime() else {
            return;
        };
        let tx = self.async_tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let handle = rt.spawn(async move {
            let mut dialog = rfd::AsyncFileDialog::new().set_title(&spec.title);
            if let Some(ref init) = spec.initial_path {
                if init.is_dir() {
                    dialog = dialog.set_directory(init);
                } else {
                    if let Some(parent) = init.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        dialog = dialog.set_directory(parent);
                    }
                    if let Some(fname) = init.file_name().and_then(|s| s.to_str()) {
                        dialog = dialog.set_file_name(fname);
                    }
                }
            }
            let picked = match spec.kind {
                FileDialogKind::PickDirectory => {
                    dialog.pick_folder().await.map(|h| h.path().to_path_buf())
                }
                FileDialogKind::PickFile {
                    filter_name,
                    extensions,
                } => {
                    if !extensions.is_empty() {
                        let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                        dialog = dialog.add_filter(&filter_name, &ext_refs);
                    }
                    dialog.pick_file().await.map(|h| h.path().to_path_buf())
                }
                FileDialogKind::PickSaveFile {
                    filter_name,
                    extensions,
                } => {
                    if !extensions.is_empty() {
                        let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                        dialog = dialog.add_filter(&filter_name, &ext_refs);
                    }
                    dialog.save_file().await.map(|h| h.path().to_path_buf())
                }
            };
            let _ = tx.send(on_done(picked));
            if let Ok(guard) = repaint.lock() {
                guard.request_all();
            }
        });
        self.task_aborts.push(handle.abort_handle());
    }

    // --- Workspace Commit & Plugin Outcome Reconciliation ---

    pub(crate) fn default_window_geometry(&self) -> WindowGeometry {
        WindowGeometry {
            width: self.settings.window_width.max(480.0),
            height: self.settings.window_height.max(360.0),
            sidebar_visible: true,
        }
    }

    pub(crate) fn make_plugin_update_ctx(
        &self,
        window_override: Option<RuntimeWindowId>,
    ) -> PluginUpdateContext {
        let eff_wid = window_override
            .filter(|w| self.workspace.contains_window(*w))
            .or_else(|| self.workspace.focused_id());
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

    pub(crate) fn make_detached_panel_update_ctx(
        &self,
        panel_id: &DockablePanelId,
    ) -> PluginUpdateContext {
        let focused_active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let (target_tab, window_size) = if let Some(st) = self.dockable_panels.get(panel_id) {
            (
                panel_id.tab_id.or(st.pinned_tab_id).or(focused_active_tab),
                Size2D::new(st.effective_width(), st.effective_height()),
            )
        } else {
            (
                panel_id.tab_id.or(focused_active_tab),
                Size2D::new(420.0, 320.0),
            )
        };
        let current_window = target_tab
            .and_then(|t| self.workspace.window_containing_tab(t))
            .or_else(|| self.workspace.focused_id());
        PluginUpdateContext {
            active_tab: target_tab,
            is_private: self.is_panel_private(panel_id),
            current_window,
            window_size,
            modifiers: self.current_modifiers,
        }
    }

    pub(crate) fn commit(&mut self, fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>) {
        let _rt_guard = enter_shared_tokio_runtime();
        for wid in &fx.closed_windows {
            self.chrome.remove(wid);
            self.last_content_sizes.remove(wid);
        }
        for (wid, _) in &fx.opened_windows {
            if let Some(win) = self.workspace.window(*wid) {
                self.chrome
                    .insert(*wid, EguiWindowChrome::for_tree(win.tab_tree()));
            }
        }
        let live_private_tabs = self.workspace.all_private_live_tab_ids();
        let mut per_tab_evicted: HashSet<MediaKey> = HashSet::new();
        for (tid, _, is_priv) in &fx.stashed_tabs {
            self.search_states.remove(tid);
            if let Some(uf) = self.unified_feeds.get_mut(*tid) {
                uf.autoscroll.cancel();
            }
            if let Some(fo) = self.folder_overviews.get_mut(*tid) {
                fo.autoscroll.cancel();
            }
            self.unified_feeds.stash_tab(*tid, *is_priv);
            self.folder_overviews.stash_tab(*tid, *is_priv);
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
            if *is_priv {
                self.sandbox_clipboard = None;
                if !fx.all_private_closed
                    && let Ok(mut guard) = self.tab_private_media.write()
                    && let Some(closed_keys) = guard.remove(tid)
                {
                    guard.retain(|other_tid, _| live_private_tabs.contains(other_tid));
                    for key in closed_keys {
                        let still_used = guard.values().any(|set| set.contains(&key));
                        if !still_used {
                            if let MediaKey::Ephemeral(ref ephem) = key
                                && let Ok(mut pbytes) = self.media.private_bytes().write()
                            {
                                pbytes.remove(ephem);
                            }
                            self.media.invalidate_key(key.clone());
                            per_tab_evicted.insert(key);
                        }
                    }
                }
            }
            if self.drag_state.is_some_and(|d| d.dragged_tab == *tid) {
                self.drag_state = None;
            }
        }
        if !per_tab_evicted.is_empty() {
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                forget_private_media_keys(ctx, &per_tab_evicted);
            }
            self.pending_purged_private_keys.extend(per_tab_evicted);
        }
        for tid in &fx.discarded_tabs {
            self.search_states.remove(tid);
            self.unified_feeds.remove(*tid);
            self.folder_overviews.remove(*tid);
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
        }
        for (wid, tid, _, is_priv) in &fx.restored_tabs {
            if self
                .workspace
                .window(*wid)
                .and_then(|w| w.tab_tree().nodes.get(tid))
                .is_some_and(|n| n.is_container())
            {
                let _ = self.unified_feeds.restore_tab(*tid, *is_priv);
                let _ = self.folder_overviews.restore_tab(*tid, *is_priv);
            }
        }
        if fx.closed_history_changed || !fx.stashed_tabs.is_empty() || !fx.discarded_tabs.is_empty()
        {
            let retained = self.workspace.retained_closed_tab_ids();
            self.unified_feeds.prune_closed(&retained);
            self.folder_overviews.prune_closed(&retained);
        }

        if fx.all_private_closed {
            self.sandbox_clipboard = None;
            self.unified_feeds.purge_all_private();
            self.folder_overviews.purge_all_private();
            if let Ok(mut guard) = self.tab_private_media.write() {
                guard.clear();
            }
            let purged = self.media.clear_private();
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                forget_private_media_keys(ctx, &purged);
            }
            self.pending_purged_private_keys.extend(purged);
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

        self.sync_dockable_panel_pins(fx.all_private_closed);

        let plugin_outcomes = self.router.reconcile_all(
            &self.workspace,
            &fx,
            self.current_modifiers,
            &mut self.media,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        for (pid, pout) in plugin_outcomes {
            self.apply_plugin_outcome(Some(&pid), pout);
        }

        self.close_inactive_tab_scoped_panels();

        if fx.session_dirty {
            self.persist_session();
        }
        self.sync_plugin_subscriptions();
        self.request_peer_viewports_repaint();
    }

    pub(crate) fn persist_session(&self) {
        if let Some(json) = self.workspace.to_session_json() {
            self.settings.persist_session_json(&json);
        }
    }

    pub(crate) fn apply_plugin_outcome(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) {
        apply_plugin_outcome_core_mutations(
            source_plugin_id,
            &mut self.settings,
            &self.router,
            outcome.save_settings,
            outcome.settings_status,
        );

        if let Some(pid) = source_plugin_id {
            if !outcome.scroll_intents.is_empty() {
                self.router
                    .notify_scroll_intents(pid, &outcome.scroll_intents);
            }
            if let Some(ref target) = outcome.focus_target {
                if matches!(target, FocusTarget::Unfocus) {
                    self.pending_unfocus = true;
                } else {
                    self.pending_plugin_focus
                        .push((pid.to_string(), target.clone()));
                }
            }
        }

        if let Some(fc) = outcome.focus_cycle {
            self.pending_focus_cycle = Some(fc);
        }

        if let Some(payload) = outcome.clipboard_write {
            self.write_clipboard(payload);
        }

        let mut immediate_followups: Vec<RouterMessage> = Vec::new();
        for read_req in outcome.clipboard_reads {
            if self.settings.profile().is_sandboxed {
                let data = self.read_sandbox_clipboard(read_req.kind);
                immediate_followups.push((read_req.on_read)(data));
            } else if let Some(rt) = shared_tokio_runtime() {
                let tx = self.async_tx.clone();
                let repaint = Arc::clone(&self.repaint_ctx);
                let handle = rt.spawn(async move {
                    let kind = read_req.kind;
                    let data = tokio::task::spawn_blocking(move || {
                        let mut out = ClipboardReadData::default();
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            if matches!(
                                kind,
                                ClipboardReadKind::Text | ClipboardReadKind::TextOrImage
                            ) && let Ok(t) = cb.get_text()
                                && !t.is_empty()
                            {
                                out.text = Some(t);
                                if kind == ClipboardReadKind::Text {
                                    return out;
                                }
                            }
                            if out.text.is_none()
                                && matches!(
                                    kind,
                                    ClipboardReadKind::Image | ClipboardReadKind::TextOrImage
                                )
                                && let Ok(img) = cb.get_image()
                                && let Some(rgba_img) = image::RgbaImage::from_raw(
                                    img.width as u32,
                                    img.height as u32,
                                    img.bytes.into_owned(),
                                )
                            {
                                let mut buf = Vec::new();
                                if image::DynamicImage::ImageRgba8(rgba_img)
                                    .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
                                    .is_ok()
                                {
                                    out.image_png = Some(buf);
                                }
                            }
                        }
                        out
                    })
                    .await
                    .unwrap_or_default();
                    let msg = (read_req.on_read)(data);
                    let _ = tx.send(AsyncShellEvent::Plugin(msg));
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                });
                self.task_aborts.push(handle.abort_handle());
            }
        }

        for dialog_req in outcome.file_dialogs {
            if self.settings.profile().is_sandboxed {
                immediate_followups.push((dialog_req.on_picked)(None));
            } else {
                let on_picked = dialog_req.on_picked;
                self.spawn_os_file_dialog(dialog_req.spec, move |picked| {
                    AsyncShellEvent::Plugin(on_picked(picked))
                });
            }
        }

        if let Some(pid) = source_plugin_id {
            let renderer_lookup = self.router.plugin_screenshot_renderer(pid);
            for shot_req in outcome.screenshot_requests {
                match &renderer_lookup {
                    Ok(Some(renderer)) => {
                        let renderer = Arc::clone(renderer);
                        let private_snapshot = bough_runtime::snapshot_shared_private_bytes(
                            self.media.private_bytes(),
                        );
                        let tx = self.async_tx.clone();
                        let repaint = Arc::clone(&self.repaint_ctx);
                        let tracker = Arc::clone(&self.screenshot_tracker);
                        let tracker_for_render = Arc::clone(&tracker);
                        let in_flight_guard = EguiScreenshotInFlightGuard::acquire(&tracker);
                        let payload = shot_req.payload;
                        let on_complete = shot_req.on_complete;
                        if let Some(fallback_reply) =
                            bough_runtime::global_screenshot_pool().dispatch(
                                on_complete,
                                move || {
                                    if tracker_for_render.is_aborted() {
                                        return None;
                                    }
                                    let res = renderer(payload.as_ref(), &private_snapshot);
                                    if tracker_for_render.is_aborted() {
                                        return None;
                                    }
                                    Some(res)
                                },
                                move |maybe_reply| {
                                    let _guard = in_flight_guard;
                                    if tracker.is_aborted() {
                                        return;
                                    }
                                    if let Some(reply) = maybe_reply {
                                        let _ = tx.send(AsyncShellEvent::Plugin(reply));
                                        if let Ok(guard) = repaint.lock() {
                                            guard.request_all();
                                        }
                                    }
                                },
                            )
                        {
                            immediate_followups.push(fallback_reply);
                        }
                    }
                    Ok(None) => {
                        immediate_followups.push((shot_req.on_complete)(Err(
                            "Screenshot rasterizer not implemented for this view".to_string(),
                        )));
                    }
                    Err(err) => {
                        immediate_followups.push((shot_req.on_complete)(Err(err.clone())));
                    }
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
                let new_title = upd.new_title.unwrap_or_else(|| upd.route.title.clone());
                let new_uri = (!upd.route.uri.is_empty()).then(|| upd.route.uri.clone());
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
            self.commit(plugin_fx);
        }

        for req in outcome.cross_url_actions {
            self.handle_cross_url_request(req);
        }

        if let Some(sec) = outcome.open_settings_section {
            self.open_settings(if sec.is_empty() { None } else { Some(&sec) });
        }

        for cmd in outcome.shell_commands {
            self.execute_shell_command(self.workspace.focused_id(), cmd);
        }

        if let Some(pid) = source_plugin_id {
            for panel_act in outcome.panel_actions {
                self.handle_plugin_panel_action(pid, panel_act);
            }
        }

        self.spawn_plugin_task(outcome.tasks);

        for msg in immediate_followups {
            let pid = msg.plugin_id.clone();
            let ctx = self.make_plugin_update_ctx(None);
            let out = self
                .router
                .update_plugin(&self.workspace, ctx, &mut self.media, msg);
            self.apply_plugin_outcome(Some(&pid), out);
        }
        self.request_peer_viewports_repaint();
    }

    pub(crate) fn apply_settings_outcome(&mut self, out: SettingsOutcome) {
        if let Some(payload) = out.clipboard_write {
            self.write_clipboard(payload);
        }

        if let Some(read_req) = out.clipboard_read {
            if self.settings.profile().is_sandboxed {
                let data = self.read_sandbox_clipboard(read_req.kind);
                let sev = (read_req.on_read)(data);
                let next = self.settings.handle(sev, &mut self.router);
                self.apply_settings_outcome(next);
            } else if let Some(rt) = shared_tokio_runtime() {
                let tx = self.async_tx.clone();
                let repaint = Arc::clone(&self.repaint_ctx);
                let handle = rt.spawn(async move {
                    let kind = read_req.kind;
                    let data = tokio::task::spawn_blocking(move || {
                        let mut res = ClipboardReadData::default();
                        if let Ok(mut cb) = arboard::Clipboard::new()
                            && matches!(
                                kind,
                                ClipboardReadKind::Text | ClipboardReadKind::TextOrImage
                            )
                            && let Ok(t) = cb.get_text()
                            && !t.is_empty()
                        {
                            res.text = Some(t);
                        }
                        res
                    })
                    .await
                    .unwrap_or_default();
                    let sev = (read_req.on_read)(data);
                    let _ = tx.send(AsyncShellEvent::Settings(sev));
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                });
                self.task_aborts.push(handle.abort_handle());
            }
        }

        if let Some(fut) = out.async_task
            && let Some(rt) = shared_tokio_runtime()
        {
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let handle = rt.spawn(async move {
                let sev = fut.await;
                let _ = tx.send(AsyncShellEvent::Settings(sev));
                if let Ok(guard) = repaint.lock() {
                    guard.request_all();
                }
            });
            self.task_aborts.push(handle.abort_handle());
        }

        if let Some(picker) = out.picker_request {
            if self.settings.profile().is_sandboxed {
                let sev = match picker {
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
                let next = self.settings.handle(sev, &mut self.router);
                self.apply_settings_outcome(next);
            } else {
                match picker {
                    SettingsPickerKind::BackupFile { default_path } => {
                        let spec = FileDialogSpec::save_file(
                            "Select Settings Backup File",
                            Some(default_path),
                            "JSON",
                            ["json"],
                        );
                        self.spawn_os_file_dialog(spec, |p| {
                            AsyncShellEvent::Settings(SettingsEvent::backup_file_picked(p))
                        });
                    }
                    SettingsPickerKind::ExportFile { default_path } => {
                        let spec = FileDialogSpec::save_file(
                            "Export Settings Bundle",
                            Some(default_path),
                            "JSON",
                            ["json"],
                        );
                        self.spawn_os_file_dialog(spec, |p| {
                            AsyncShellEvent::Settings(SettingsEvent::export_file_picked(p))
                        });
                    }
                    SettingsPickerKind::ImportFile { default_path } => {
                        let spec = FileDialogSpec::open_file(
                            "Import Settings Bundle",
                            Some(default_path),
                            "JSON",
                            ["json"],
                        );
                        self.spawn_os_file_dialog(spec, |p| {
                            AsyncShellEvent::Settings(SettingsEvent::import_file_picked(p))
                        });
                    }
                    SettingsPickerKind::CookieImportFile { start_dir } => {
                        let spec = FileDialogSpec::open_file(
                            "Import Cookies",
                            Some(start_dir),
                            "Cookie & Browser Files",
                            ["txt", "json", "curl", "sqlite", "sqlite3", "db"],
                        );
                        self.spawn_os_file_dialog(spec, |p| {
                            AsyncShellEvent::Settings(SettingsEvent::cookie_import_file_picked(p))
                        });
                    }
                    SettingsPickerKind::ProfilePath { kind, start } => {
                        let spec = match kind {
                            bough_runtime::ProfilePathKind::SessionFile => FileDialogSpec::save_file(
                                "Select Session File",
                                Some(start),
                                "JSON",
                                ["json"],
                            ),
                            _ => FileDialogSpec::directory("Select Profile Directory", Some(start)),
                        };
                        self.spawn_os_file_dialog(spec, move |p| {
                            AsyncShellEvent::Settings(SettingsEvent::profile_path_picked(kind, p))
                        });
                    }
                }
            }
        }

        if out.unfocus_inputs {
            self.pending_unfocus = true;
        }

        if out.close_window {
            self.settings.mark_window_closed();
        }

        if let Some(sec) = out.select_tab_section {
            let chrome = &mut self.chrome;
            if let Some(fx) =
                apply_settings_tab_section_update(&mut self.workspace, &sec, |wid, uri| {
                    chrome.entry(wid).or_default().sidebar_url_input = uri;
                })
            {
                self.commit(fx);
            }
        }

        if out.clear_closed_history {
            let fx = self.workspace.clear_all_closed_history_both_scopes();
            self.commit(fx);
        }

        if let Some(also_save) = out.rebind_plugins {
            let ctx = self.make_plugin_update_ctx(None);
            let pids: Vec<String> = self
                .router
                .registered_ids()
                .into_iter()
                .map(str::to_string)
                .collect();
            for pid in pids {
                let pctx = self
                    .settings
                    .profile()
                    .plugin_context_for(&pid, &self.settings);
                let pout = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    ctx,
                    &mut self.media,
                    PluginEvent::ProfilePathsChanged(Box::new(pctx)),
                );
                self.apply_plugin_outcome(Some(&pid), pout);
                if also_save {
                    self.settings.save_plugin_settings(&pid, &self.router);
                }
            }
        }

        if out.activate_current_tab
            && let Some(wid) = self.workspace.focused_id()
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            let outcomes = self.router.activate_window_current_tab(
                &self.workspace,
                wid,
                ctx,
                &mut self.media,
                &self.settings,
                self.settings.profile().is_standalone,
            );
            for (pid, pout) in outcomes {
                self.apply_plugin_outcome(Some(&pid), pout);
            }
        }

        if out.save_session {
            self.persist_session();
        }
        self.request_peer_viewports_repaint();
    }

    // --- URL & Navigation Helpers ---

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

    fn launch_or_record_external_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recorded_external_urls.push(trimmed.to_string());
        if !self.settings.profile().is_sandboxed {
            self.settings.launch_external_url(trimmed);
        }
    }

    fn resolve_url_to_nav(
        &mut self,
        raw_url: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        allow_os_default_fallback: bool,
    ) -> Option<NavAction<PluginRoute>> {
        let _rt_guard = enter_shared_tokio_runtime();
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
            self.spawn_plugin_task(fetch_task);
            return Some(parsed_nav);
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
            Some(NavAction::FocusOrOpen {
                route: unclaimed_route,
                title,
                focus: true,
            })
        }
    }

    pub(crate) fn exec_nav_in_window(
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

    pub(crate) fn exec_nav_workspace(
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

    pub(crate) fn handle_cross_url_request(&mut self, req: CrossUrlRequest) {
        let trimmed = req.url.trim();
        if trimmed.is_empty() {
            return;
        }
        if req.mode == CrossUrlMode::ForceExternal {
            self.launch_or_record_external_url(trimmed);
            return;
        }
        let target_wid = req
            .source_tab
            .and_then(|tid| self.workspace.window_containing_tab(tid))
            .or_else(|| self.workspace.focused_id());
        let Some(wid) = target_wid else {
            return;
        };
        let Some((source_tab, is_priv, active_route)) = self.workspace.window(wid).map(|win| {
            let src = req.source_tab.or_else(|| win.active_tab_id());
            let priv_ctx = win.tab_tree().is_private_context(src);
            let act_r = src
                .and_then(|tid| win.tab_tree().nodes.get(&tid))
                .and_then(|n| n.kind.as_view().cloned());
            (src, priv_ctx, act_r)
        }) else {
            return;
        };
        let Some(parsed_nav) =
            self.resolve_url_to_nav(trimmed, active_route.as_ref(), is_priv, true)
        else {
            return;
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
        self.commit(fx);
    }

    pub fn handle_external_open(&mut self, req: ExternalOpenRequest) {
        let mut fx = WorkspaceEffects::default();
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
            fx.merge(self.workspace.open_window(new_wid, tree, geom, true));
            let want_priv = req.private_window || req.private_tab;
            for raw_url in &req.urls {
                if let Some(parsed_nav) = self.resolve_url_to_nav(raw_url, None, want_priv, false) {
                    let nav = Self::with_nav_focus(parsed_nav, focus);
                    fx.merge(self.exec_nav_in_window(new_wid, None, nav));
                }
            }
            self.commit(fx);
            return;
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
                    tree.bump_next_id(self.workspace.next_tab_id());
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
            self.commit(fx);
            return;
        }

        for raw_url in &req.urls {
            if let Some(parsed_nav) = self.resolve_url_to_nav(raw_url, None, want_private, false) {
                let nav = Self::with_nav_focus(parsed_nav, focus);
                fx.merge(self.exec_nav_workspace(nav, want_private));
            }
        }
        self.commit(fx);
    }

    #[cfg(any(feature = "wgpu", feature = "glow"))]
    fn open_external_urls_in_window(
        &mut self,
        wid: RuntimeWindowId,
        urls: &[String],
        want_private: bool,
        focus: bool,
    ) {
        let mut fx = WorkspaceEffects::default();
        for raw_url in urls {
            if let Some(parsed_nav) = self.resolve_url_to_nav(raw_url, None, want_private, false) {
                let nav = Self::with_nav_focus(parsed_nav, focus);
                fx.merge(self.exec_nav_in_window(wid, None, nav));
            }
        }
        self.commit(fx);
    }

    pub fn open_settings(&mut self, section: Option<&str>) {
        if !self.can_open_settings_window() {
            self.open_settings_tab(section);
            return;
        }
        self.settings.mark_window_open(section);
    }

    pub fn apply_settings_event(&mut self, ev: SettingsEvent) {
        let out = self.settings.handle(ev, &mut self.router);
        self.apply_settings_outcome(out);
    }

    /// Starts live keyboard chord/sequence capture for `target` in `SettingsWindow` (`from_window == true`)
    /// or `bough://settings` (`from_window == false`).
    pub fn begin_keybind_recording(&mut self, target: KeybindDraftKey, from_window: bool) {
        self.pending_unfocus = true;
        self.settings.begin_keybind_recording(target, from_window);
    }

    /// Returns the active live keybind recording session, if any.
    pub fn active_keybind_recording(&self) -> Option<&KeybindRecordingState> {
        self.settings.active_keybind_recording()
    }

    /// Cancels active live keybind recording without modifying stored keybindings.
    pub fn cancel_keybind_recording(&mut self) -> bool {
        self.settings.cancel_keybind_recording()
    }

    /// Commits any captured chords from the active live keybind recording session (stripping
    /// conflicting bindings in the same scope) and exits recording mode.
    pub fn finish_keybind_recording(&mut self) -> bool {
        if !self.settings.is_recording_keybind() {
            return false;
        }
        let out = self.settings.finish_keybind_recording(&mut self.router);
        self.apply_settings_outcome(out);
        true
    }

    pub(crate) fn trigger_plugin_file_dialog(
        &mut self,
        dialog_req: FileDialogRequest<RouterMessage>,
    ) {
        if self.settings.profile().is_sandboxed {
            let rmsg = (dialog_req.on_picked)(None);
            let pid = rmsg.plugin_id.clone();
            let ctx = self.make_plugin_update_ctx(None);
            let out = self
                .router
                .update_plugin(&self.workspace, ctx, &mut self.media, rmsg);
            self.apply_plugin_outcome(Some(&pid), out);
        } else {
            let on_picked = dialog_req.on_picked;
            self.spawn_os_file_dialog(dialog_req.spec, move |picked| {
                AsyncShellEvent::Plugin(on_picked(picked))
            });
        }
    }

    pub fn open_settings_tab(&mut self, section: Option<&str>) {
        let Some(wid) = self.workspace.focused_id() else {
            return;
        };
        let parent = self.workspace.window(wid).and_then(|w| w.active_tab_id());
        let route = PluginRoute::settings(section);
        let fx = self.exec_nav_in_window(
            wid,
            parent,
            NavAction::FocusOrOpen {
                route,
                title: "Settings".to_string(),
                focus: true,
            },
        );
        self.commit(fx);
    }

    // --- DockablePanel Lifecycle ---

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
                let mut st = DockablePanelState::new(prefs.width, prefs.height, 300.0, 180.0);
                st.is_detached = prefs.detached && can_detach;
                st.always_on_top = prefs.always_on_top;
                st.position = prefs.x.zip(prefs.y).map(|(x, y)| egui::Pos2::new(x, y));
                st.detached_position = prefs
                    .detached_x
                    .zip(prefs.detached_y)
                    .map(|(x, y)| egui::Pos2::new(x, y));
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
            st.position = prefs.x.zip(prefs.y).map(|(x, y)| egui::Pos2::new(x, y));
            st.detached_position = prefs
                .detached_x
                .zip(prefs.detached_y)
                .map(|(x, y)| egui::Pos2::new(x, y));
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

    pub(crate) fn persist_dockable_panel_prefs(&mut self, panel_id: &DockablePanelId) {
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

    fn sync_plugins_open_panels(&mut self) {
        let mut by_plugin: HashMap<String, Vec<OpenPanelInfo>> = HashMap::new();
        for (id, st) in &self.dockable_panels {
            if !st.is_open {
                continue;
            }
            by_plugin
                .entry(id.plugin_id.clone())
                .or_default()
                .push(OpenPanelInfo {
                    panel_key: id.panel_key.clone(),
                    tab_id: id.tab_id,
                    pinned_tab_id: st.pinned_tab_id,
                    is_detached: st.is_detached,
                });
        }
        self.router.sync_open_panels(&by_plugin);
    }

    pub(crate) fn close_dockable_panel(&mut self, panel_id: &DockablePanelId, notify_plugin: bool) {
        let was_open = if let Some(st) = self.dockable_panels.get_mut(panel_id) {
            let open = st.is_open;
            st.is_open = false;
            st.opened_in_private = false;
            open
        } else {
            false
        };
        self.sync_plugins_open_panels();
        if was_open && notify_plugin {
            let ctx = self.make_plugin_update_ctx(None);
            let out = self.router.dispatch_event(
                &self.workspace,
                &panel_id.plugin_id,
                ctx,
                &mut self.media,
                PluginEvent::PanelClosed {
                    panel_key: panel_id.panel_key.clone(),
                    target_tab: panel_id.tab_id,
                },
            );
            self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
        }
    }

    fn handle_plugin_panel_action(&mut self, plugin_id: &str, action: PluginPanelAction) {
        let cur_priv = self
            .workspace
            .focused_window()
            .is_some_and(|w| w.tab_tree().is_private_context(w.active_tab_id()));
        match action {
            PluginPanelAction::Open {
                panel_key,
                pin_to_tab,
            } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                self.apply_saved_panel_prefs_if_closed(&id);
                let st = self.ensure_dockable_panel(&id);
                st.is_open = true;
                st.opened_in_private = cur_priv;
                if let Some(pin) = pin_to_tab {
                    st.pinned_tab_id = Some(pin);
                }
                self.sync_plugins_open_panels();
            }
            PluginPanelAction::OpenForTab { panel_key, tab_id } => {
                let is_tab_priv = self.workspace.is_tab_private(tab_id);
                let id = DockablePanelId::for_tab(plugin_id, panel_key, tab_id);
                self.apply_saved_panel_prefs_if_closed(&id);
                let st = self.ensure_dockable_panel(&id);
                st.is_open = true;
                st.opened_in_private = is_tab_priv || cur_priv;
                self.sync_plugins_open_panels();
            }
            PluginPanelAction::Toggle { panel_key } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                let currently_open = self
                    .dockable_panels
                    .get(&id)
                    .is_some_and(|st| st.is_open);
                if currently_open {
                    self.close_dockable_panel(&id, true);
                } else {
                    self.apply_saved_panel_prefs_if_closed(&id);
                    let st = self.ensure_dockable_panel(&id);
                    st.is_open = true;
                    st.opened_in_private = cur_priv;
                    self.sync_plugins_open_panels();
                }
            }
            PluginPanelAction::ToggleForTab { panel_key, tab_id } => {
                let id = DockablePanelId::for_tab(plugin_id, panel_key, tab_id);
                let currently_open = self
                    .dockable_panels
                    .get(&id)
                    .is_some_and(|st| st.is_open);
                if currently_open {
                    self.close_dockable_panel(&id, true);
                } else {
                    let is_tab_priv = self.workspace.is_tab_private(tab_id);
                    self.apply_saved_panel_prefs_if_closed(&id);
                    let st = self.ensure_dockable_panel(&id);
                    st.is_open = true;
                    st.opened_in_private = is_tab_priv || cur_priv;
                    self.sync_plugins_open_panels();
                }
            }
            PluginPanelAction::Close { panel_key } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                self.close_dockable_panel(&id, false);
            }
            PluginPanelAction::CloseForTab { panel_key, tab_id } => {
                let id = DockablePanelId::for_tab(plugin_id, panel_key, tab_id);
                self.close_dockable_panel(&id, false);
            }
            PluginPanelAction::SetPin {
                panel_key,
                pinned_tab_id,
            } => {
                let id = DockablePanelId::new(plugin_id, panel_key);
                let st = self.ensure_dockable_panel(&id);
                st.pinned_tab_id = pinned_tab_id;
                self.sync_plugins_open_panels();
            }
            PluginPanelAction::SetDetached {
                panel_key,
                tab_id,
                detached,
            } => {
                let can_detach = self.can_detach_panels();
                let id = match tab_id {
                    Some(tid) => DockablePanelId::for_tab(plugin_id, panel_key, tid),
                    None => DockablePanelId::new(plugin_id, panel_key),
                };
                let st = self.ensure_dockable_panel(&id);
                st.is_detached = detached && can_detach;
                self.persist_dockable_panel_prefs(&id);
                self.sync_plugins_open_panels();
            }
            PluginPanelAction::ToggleDetach { panel_key, tab_id } => {
                let can_detach = self.can_detach_panels();
                let id = match tab_id {
                    Some(tid) => DockablePanelId::for_tab(plugin_id, panel_key, tid),
                    None => DockablePanelId::new(plugin_id, panel_key),
                };
                let st = self.ensure_dockable_panel(&id);
                st.is_detached = can_detach && !st.is_detached;
                self.persist_dockable_panel_prefs(&id);
                self.sync_plugins_open_panels();
            }
        }
    }

    pub fn handle_dockable_panel_ui_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        panel_id: &DockablePanelId,
        action: DockablePanelUiAction,
    ) {
        let active_tab = window_id
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab_id());
        match action {
            DockablePanelUiAction::Close => {
                self.close_dockable_panel(panel_id, true);
            }
            DockablePanelUiAction::ToggleCollapse => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.is_collapsed = !st.is_collapsed;
                }
            }
            DockablePanelUiAction::ToggleAlwaysOnTop => {
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.always_on_top = !st.always_on_top;
                }
                self.persist_dockable_panel_prefs(panel_id);
            }
            DockablePanelUiAction::ToggleDetach => {
                let can_detach = self.can_detach_panels();
                if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.is_detached = can_detach && !st.is_detached;
                    st.is_collapsed = false;
                }
                self.persist_dockable_panel_prefs(panel_id);
                self.sync_plugins_open_panels();
            }
            DockablePanelUiAction::TogglePin => {
                let new_pin = if let Some(st) = self.dockable_panels.get_mut(panel_id) {
                    st.toggle_pin(active_tab);
                    st.pinned_tab_id
                } else {
                    None
                };
                self.sync_plugins_open_panels();
                let ctx = self.make_plugin_update_ctx(window_id);
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &panel_id.plugin_id,
                    ctx,
                    &mut self.media,
                    PluginEvent::PanelPinChanged {
                        panel_key: panel_id.panel_key.clone(),
                        pinned_tab_id: new_pin,
                    },
                );
                self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
            }
        }
    }

    fn sync_dockable_panel_pins(&mut self, all_private_closed: bool) {
        let live_ids = self.workspace.all_live_tab_ids();
        let private_ids = self.workspace.all_private_live_tab_ids();
        let mut to_close = Vec::new();
        let mut cleared = Vec::new();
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
        for id in to_close {
            self.close_dockable_panel(&id, true);
        }
        if !cleared.is_empty() {
            self.sync_plugins_open_panels();
            let ctx = self.make_plugin_update_ctx(None);
            for id in cleared {
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &id.plugin_id,
                    ctx,
                    &mut self.media,
                    PluginEvent::PanelPinChanged {
                        panel_key: id.panel_key,
                        pinned_tab_id: None,
                    },
                );
                self.apply_plugin_outcome(Some(&id.plugin_id), out);
            }
        }
    }

    fn close_inactive_tab_scoped_panels(&mut self) {
        let live_ids = self.workspace.all_live_tab_ids();
        let inactive: Vec<DockablePanelId> = self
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
                    &self.media,
                    &self.settings,
                    self.settings.profile().is_standalone,
                );
                (!active).then(|| id.clone())
            })
            .collect();
        for id in inactive {
            self.close_dockable_panel(&id, true);
        }
    }

    // --- ShellCommand & Keyboard Dispatch ---

    pub fn navigate_back(&mut self) {
        self.navigate_back_in_window(None);
    }

    pub fn navigate_back_in_window(&mut self, window_override: Option<RuntimeWindowId>) {
        let Some(wid) = window_override
            .filter(|w| self.workspace.contains_window(*w))
            .or_else(|| self.workspace.focused_id())
        else {
            return;
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return;
        };
        let fx = self.workspace.modify_tab(
            wid,
            TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Back,
            },
        );
        self.commit(fx);
    }

    pub fn navigate_forward(&mut self) {
        self.navigate_forward_in_window(None);
    }

    pub fn navigate_forward_in_window(&mut self, window_override: Option<RuntimeWindowId>) {
        let Some(wid) = window_override
            .filter(|w| self.workspace.contains_window(*w))
            .or_else(|| self.workspace.focused_id())
        else {
            return;
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return;
        };
        let fx = self.workspace.modify_tab(
            wid,
            TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Forward,
            },
        );
        self.commit(fx);
    }

    pub fn close_tab_by_id(&mut self, id: TabId) {
        if self.drag_state.is_some_and(|d| d.dragged_tab == id) {
            self.drag_state = None;
        }
        let fx = self.workspace.close_tab(id);
        self.commit(fx);
    }

    pub fn close_child_tabs_by_id(&mut self, id: TabId) {
        let fx = self.workspace.close_child_tabs(id);
        if self
            .drag_state
            .is_some_and(|d| fx.stashed_tabs.iter().any(|(tid, _, _)| *tid == d.dragged_tab))
        {
            self.drag_state = None;
        }
        self.commit(fx);
    }

    pub fn close_subtree_dead_tabs_by_id(&mut self, id: TabId) {
        let fx = self.workspace.close_subtree_dead_tabs(id);
        if self
            .drag_state
            .is_some_and(|d| fx.stashed_tabs.iter().any(|(tid, _, _)| *tid == d.dragged_tab))
        {
            self.drag_state = None;
        }
        self.commit(fx);
    }

    pub fn close_window_dead_tabs_by_id(&mut self, wid: RuntimeWindowId) {
        let fx = self.workspace.close_window_dead_tabs(wid);
        if self
            .drag_state
            .is_some_and(|d| fx.stashed_tabs.iter().any(|(tid, _, _)| *tid == d.dragged_tab))
        {
            self.drag_state = None;
        }
        self.commit(fx);
    }

    pub fn move_tab_subtree_to_new_window(&mut self, id: TabId) {
        if !self.capabilities.multi_window {
            return;
        }
        let fx = self
            .workspace
            .tear_off_subtree(id, RuntimeWindowId::unique);
        if !fx.opened_windows.is_empty() {
            self.commit(fx);
        }
    }

    pub fn execute_shell_command(
        &mut self,
        current_window: Option<RuntimeWindowId>,
        cmd: ShellCommand,
    ) {
        let eff_wid = resolve_target_window(&self.workspace, current_window);

        match cmd {
            ShellCommand::CloseOverlay => self.execute_close_overlay(eff_wid, false),
            ShellCommand::OpenSettings => self.open_settings(None),
            ShellCommand::IncreaseUiScale => {
                self.settings.step_ui_scale(bough_core::UI_SCALE_STEP);
                self.request_visible_viewports_repaint();
            }
            ShellCommand::DecreaseUiScale => {
                self.settings.step_ui_scale(-bough_core::UI_SCALE_STEP);
                self.request_visible_viewports_repaint();
            }
            ShellCommand::ResetUiScale => {
                self.settings.reset_ui_scale();
                self.request_visible_viewports_repaint();
            }
            ShellCommand::NewTab => {
                if let Some(wid) = eff_wid {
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
                    let ch = self.chrome.entry(wid).or_default();
                    ch.sidebar_url_input.clear();
                    ch.pending_focus_url = true;
                    self.commit(fx);
                }
            }
            ShellCommand::NewContainer => {
                if let Some(wid) = eff_wid {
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
                        ch.pending_focus_rename = true;
                    }
                    fx.merge(add_fx);
                    self.commit(fx);
                }
            }
            ShellCommand::NewPrivateTab => {
                if let Some(wid) = eff_wid {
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
                    let ch = self.chrome.entry(wid).or_default();
                    ch.sidebar_url_input.clear();
                    ch.pending_focus_url = true;
                    self.commit(fx);
                }
            }
            ShellCommand::NewWindow => {
                if !self.capabilities.multi_window {
                    self.execute_shell_command(eff_wid, ShellCommand::NewTab);
                    return;
                }
                let geom = self.default_window_geometry();
                let mut tree = TabTree::new();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let new_wid = RuntimeWindowId::unique();
                let fx = self.workspace.open_window(new_wid, tree, geom, true);
                self.commit(fx);
                self.chrome.entry(new_wid).or_default().pending_focus_url = true;
            }
            ShellCommand::NewPrivateWindow => {
                if !self.capabilities.multi_window {
                    self.execute_shell_command(eff_wid, ShellCommand::NewPrivateTab);
                    return;
                }
                let geom = self.default_window_geometry();
                let mut tree = TabTree::new_private_window();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let new_wid = RuntimeWindowId::unique();
                let fx = self.workspace.open_window(new_wid, tree, geom, true);
                self.commit(fx);
                self.chrome.entry(new_wid).or_default().pending_focus_url = true;
            }
            ShellCommand::MoveTabToNewWindow => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    self.move_tab_subtree_to_new_window(active_id);
                }
            }
            ShellCommand::CloseActiveTab => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    self.close_tab_by_id(active_id);
                }
            }
            ShellCommand::CloseChildTabs => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    self.close_child_tabs_by_id(active_id);
                }
            }
            ShellCommand::CloseSubtreeDeadTabs => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    self.close_subtree_dead_tabs_by_id(active_id);
                }
            }
            ShellCommand::CloseWindowDeadTabs => {
                if let Some(wid) = eff_wid {
                    self.close_window_dead_tabs_by_id(wid);
                }
            }
            ShellCommand::ReopenClosedTab => {
                if let Some(wid) = eff_wid {
                    let fx = self.workspace.reopen_closed_tab(wid, None);
                    self.commit(fx);
                }
            }
            ShellCommand::ReopenClosedWindow => {
                if self.capabilities.multi_window {
                    let fx = self.workspace.reopen_closed_window(
                        eff_wid,
                        None,
                        RuntimeWindowId::unique,
                    );
                    self.commit(fx);
                }
            }
            ShellCommand::ClearClosedHistory => {
                let fx = self
                    .workspace
                    .prune_closed_history(eff_wid, HistoryPruneOp::ClearAll);
                self.commit(fx);
            }
            ShellCommand::SelectNextTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextVisible));
                    self.commit(fx);
                }
            }
            ShellCommand::SelectPrevTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevVisible));
                    self.commit(fx);
                }
            }
            ShellCommand::SwitchParentTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::Parent));
                    self.commit(fx);
                }
            }
            ShellCommand::SwitchChildTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::FirstChild));
                    self.commit(fx);
                }
            }
            ShellCommand::SwitchPrevSiblingTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevSibling));
                    self.commit(fx);
                }
            }
            ShellCommand::SwitchNextSiblingTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextSibling));
                    self.commit(fx);
                }
            }
            ShellCommand::MoveTabUp => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveUp(id)));
                    self.commit(fx);
                }
            }
            ShellCommand::MoveTabDown => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveDown(id)));
                    self.commit(fx);
                }
            }
            ShellCommand::IncreaseIndent => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::IncreaseIndent(id)));
                    self.commit(fx);
                }
            }
            ShellCommand::DecreaseIndent => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::DecreaseIndent(id)));
                    self.commit(fx);
                }
            }
            ShellCommand::CollapseActiveTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::CollapseOrSelectParent);
                    self.commit(fx);
                }
            }
            ShellCommand::ExpandActiveTab => {
                if let Some(wid) = eff_wid {
                    let fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::ExpandOrSelectChild);
                    self.commit(fx);
                }
            }
            ShellCommand::ToggleSidebar => {
                if let Some(wid) = eff_wid {
                    let fx = self.workspace.toggle_sidebar(wid);
                    self.commit(fx);
                }
            }
            ShellCommand::FocusUrlInput => {
                if let Some(wid) = eff_wid {
                    let fx = self.workspace.ensure_sidebar_visible(wid);
                    self.commit(fx);
                    self.chrome.entry(wid).or_default().pending_focus_url = true;
                }
            }
            ShellCommand::OpenSearch => {
                if let Some(wid) = eff_wid {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.is_search_open = true;
                    ch.pending_focus_search = true;
                }
            }
            ShellCommand::FindNext => self.step_search_in_window(eff_wid, true),
            ShellCommand::FindPrev => self.step_search_in_window(eff_wid, false),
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
                }
            }
            ShellCommand::NavigateBack => self.navigate_back_in_window(eff_wid),
            ShellCommand::NavigateForward => self.navigate_forward_in_window(eff_wid),
        }
    }

    pub(crate) fn step_search(&mut self, forward: bool) {
        self.step_search_in_window(None, forward);
    }

    pub(crate) fn step_search_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
        forward: bool,
    ) {
        let Some(wid) = window_override
            .filter(|w| self.workspace.contains_window(*w))
            .or_else(|| self.workspace.focused_id())
        else {
            return;
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return;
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
            let out = self.router.dispatch_event(
                &self.workspace,
                &pid,
                ctx,
                &mut self.media,
                PluginEvent::SearchStep {
                    tab_id: active_id,
                    forward,
                    query: q,
                },
            );
            self.apply_plugin_outcome(Some(&pid), out);
            return;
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
            let hits = matching_feed_item_indices(&feed_items, &q);
            if !hits.is_empty() {
                let uf = self.unified_feeds.entry_or_default(active_id, is_priv);
                uf.stream.clamp_focus_index(feed_items.len());
                if let Some(target) = uf.stream.step_search_match(&hits, forward) {
                    uf.queue_stream_scroll_target(target, |idx, _| {
                        let ikey = feed_items
                            .get(idx)
                            .map_or(idx as u64, FeedItem::stable_u64_key);
                        (ikey, None)
                    });
                }
            }
        }
    }

    pub(crate) fn close_search(&mut self, wid: RuntimeWindowId) {
        if let Some(ch) = self.chrome.get_mut(&wid) {
            ch.is_search_open = false;
        }
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return;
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
            let out = self.router.dispatch_event(
                &self.workspace,
                &pid,
                ctx,
                &mut self.media,
                PluginEvent::SearchClosed { tab_id: active_id },
            );
            self.apply_plugin_outcome(Some(&pid), out);
        }
    }

    fn execute_close_overlay(
        &mut self,
        current_window: Option<RuntimeWindowId>,
        is_input_focused: bool,
    ) {
        if self.settings.has_pending_key_sequence() || !self.key_seq_state.pending.is_empty() {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            return;
        }
        if self.drag_state.is_some() {
            self.drag_state = None;
            return;
        }
        let target_wid = current_window.or_else(|| self.workspace.focused_id());
        if let Some(active_id) = target_wid
            .and_then(|w| self.workspace.window(w))
            .and_then(|w| w.active_tab_id())
        {
            if let Some(uf) = self.unified_feeds.get_mut(active_id)
                && uf.autoscroll.cancel()
            {
                return;
            }
            if let Some(fo) = self.folder_overviews.get_mut(active_id)
                && fo.autoscroll.cancel()
            {
                return;
            }
        }
        if let Some(wid) = target_wid
            && let Some(ch) = self.chrome.get_mut(&wid)
        {
            if ch.renaming_tab.is_some() {
                ch.renaming_tab = None;
                ch.renaming_title.clear();
                return;
            }
            if ch.context_menu_tab.is_some() {
                ch.context_menu_tab = None;
                ch.context_menu_pos = None;
                return;
            }
            if ch.is_history_open {
                ch.is_history_open = false;
                return;
            }
            if ch.is_search_open {
                self.close_search(wid);
                return;
            }
        }
        if self.settings.cancel_pending_reset() {
            return;
        }

        let active_tab = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab_id());

        if !is_input_focused {
            let is_focused_win = target_wid == self.workspace.focused_id();
            let target_tree = target_wid
                .and_then(|w| self.workspace.window(w).map(|win| win.tab_tree()))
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
                    visible_here
                        && self.router.is_plugin_panel_active(
                            &self.workspace,
                            &id.plugin_id,
                            &id.panel_key,
                            id.tab_id.or(st.pinned_tab_id).or(active_tab),
                            &self.media,
                            &self.settings,
                            self.settings.profile().is_standalone,
                        )
                })
                .map(|(id, _)| id.clone())
                .collect();
            candidates.sort_by(|a, b| {
                (&a.plugin_id, &a.panel_key, a.tab_id).cmp(&(&b.plugin_id, &b.panel_key, b.tab_id))
            });
            if let Some(panel_id) = candidates.pop() {
                self.close_dockable_panel(&panel_id, true);
                return;
            }
        }

        let ctx = self.make_plugin_update_ctx(target_wid);
        let active_pid = self
            .focused_tree()
            .and_then(|t| self.active_plugin_for_tree(t))
            .map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(out) = self.router.dispatch_input(
                &self.workspace,
                pid,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            )
        {
            self.apply_plugin_outcome(Some(pid), out);
            return;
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
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            ) {
                self.apply_plugin_outcome(Some(reg_pid), out);
                return;
            }
        }
        self.pending_unfocus = true;
    }

    /// Processes a single [`KeyPressInput`]. Returns `true` if a shell or plugin command consumed
    /// the key event so `RawInput` can strip it before widgets process it.
    pub fn handle_key_pressed(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> bool {
        self.current_modifiers = input.modifiers();

        if let Some(wid) = window_id
            && self.workspace.contains_window(wid)
            && self.workspace.focused_id() != Some(wid)
        {
            let fx = self.workspace.focus_window(wid);
            self.commit(fx);
        }

        let ctx = self.make_plugin_update_ctx(window_id);

        // 1. Active plugin & visible docked-panel plugins raw key hooks
        let active_pid = self
            .focused_tree()
            .and_then(|t| self.active_plugin_for_tree(t))
            .map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(out) = self.router.dispatch_input(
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
            self.apply_plugin_outcome(Some(pid), out);
            return true;
        }

        let focused_active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let reg_ids: Vec<String> = self
            .router
            .registered_ids()
            .into_iter()
            .map(str::to_string)
            .collect();
        for reg_pid in &reg_ids {
            if active_pid.as_deref() == Some(reg_pid.as_str()) {
                continue;
            }
            if !self.router.is_plugin_enabled(
                reg_pid,
                &self.settings,
                self.settings.profile().is_standalone,
            ) {
                continue;
            }
            let has_open_panel = self.dockable_panels.iter().any(|(id, st)| {
                let matches_tab = match id.tab_id {
                    Some(tid) => focused_active_tab == Some(tid),
                    None => match st.pinned_tab_id {
                        Some(ptid) => self
                            .focused_tree()
                            .is_some_and(|t| t.nodes.contains_key(&ptid)),
                        None => true,
                    },
                };
                &id.plugin_id == reg_pid
                    && st.is_open
                    && !st.is_detached
                    && matches_tab
                    && self.router.is_plugin_panel_active(
                        &self.workspace,
                        reg_pid,
                        &id.panel_key,
                        id.tab_id.or(st.pinned_tab_id).or(focused_active_tab),
                        &self.media,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
            });
            if !has_open_panel {
                continue;
            }
            if let Some(out) = self.router.dispatch_input(
                &self.workspace,
                reg_pid,
                ctx,
                &mut self.media,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            ) {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                self.apply_plugin_outcome(Some(reg_pid), out);
                return true;
            }
        }

        // 2. Global BrowserShell shortcuts (`ShellCommand`)
        let (had_shell_prefix, shell_match) =
            self.settings.match_shell_input(&input, is_input_focused);
        match shell_match {
            SequenceMatchOutcome::Matched(cmd) => {
                if cmd == ShellCommand::CloseOverlay {
                    if had_shell_prefix {
                        self.key_seq_state.clear();
                        return true;
                    }
                    self.execute_close_overlay(window_id, is_input_focused);
                    return true;
                }
                self.key_seq_state.clear();
                self.execute_shell_command(window_id, cmd);
                return true;
            }
            SequenceMatchOutcome::PendingPrefix => {
                self.key_seq_state.clear();
                return true;
            }
            SequenceMatchOutcome::None => {}
        }

        // 2b. Built-in Container UnifiedFeed scoped stream navigation (`ShellSettings::stream_keybinds`)
        if let Some(container_id) = self.active_unified_feed_container(window_id) {
            let eff_wid = window_id.or_else(|| self.workspace.focused_id());
            let has_modal_overlay = eff_wid.and_then(|w| self.chrome.get(&w)).is_some_and(|ch| {
                ch.renaming_tab.is_some() || ch.context_menu_tab.is_some() || ch.is_history_open
            });
            if !has_modal_overlay {
                match self.settings.compiled_stream_keybinds().match_input(
                    UNIFIED_FEED_KEYBIND_SCOPE,
                    &input,
                    is_input_focused,
                    &mut self.key_seq_state,
                ) {
                    SequenceMatchOutcome::Matched(action_id) => {
                        self.handle_unified_feed_stream_action(container_id, &action_id);
                        return true;
                    }
                    SequenceMatchOutcome::PendingPrefix => return true,
                    SequenceMatchOutcome::None => {}
                }
            }
        }

        // 3. Scoped active plugin keybinds (single-key & multi-key sequences)
        if let Some(ref pid) = active_pid
            && let Some(compiled) = self.router.compiled_keybinds_for(pid)
        {
            match compiled.match_input(pid, &input, is_input_focused, &mut self.key_seq_state) {
                SequenceMatchOutcome::Matched(action_id) => {
                    let out = self.router.dispatch_event(
                        &self.workspace,
                        pid,
                        ctx,
                        &mut self.media,
                        PluginEvent::KeybindAction(action_id),
                    );
                    self.apply_plugin_outcome(Some(pid), out);
                    return true;
                }
                SequenceMatchOutcome::PendingPrefix => return true,
                SequenceMatchOutcome::None => {}
            }
        }

        // 4. Open docked-panel plugin keybinds
        for reg_pid in &reg_ids {
            if active_pid.as_deref() == Some(reg_pid.as_str()) {
                continue;
            }
            if !self.router.is_plugin_enabled(
                reg_pid,
                &self.settings,
                self.settings.profile().is_standalone,
            ) {
                continue;
            }
            let has_open_panel = self.dockable_panels.iter().any(|(id, st)| {
                let matches_tab = match id.tab_id {
                    Some(tid) => focused_active_tab == Some(tid),
                    None => match st.pinned_tab_id {
                        Some(ptid) => self
                            .focused_tree()
                            .is_some_and(|t| t.nodes.contains_key(&ptid)),
                        None => true,
                    },
                };
                &id.plugin_id == reg_pid
                    && st.is_open
                    && !st.is_detached
                    && matches_tab
                    && self.router.is_plugin_panel_active(
                        &self.workspace,
                        reg_pid,
                        &id.panel_key,
                        id.tab_id.or(st.pinned_tab_id).or(focused_active_tab),
                        &self.media,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
            });
            if !has_open_panel {
                continue;
            }
            if let Some(compiled) = self.router.compiled_keybinds_for(reg_pid) {
                match compiled.match_input(
                    reg_pid,
                    &input,
                    is_input_focused,
                    &mut self.key_seq_state,
                ) {
                    SequenceMatchOutcome::Matched(action_id) => {
                        let out = self.router.dispatch_event(
                            &self.workspace,
                            reg_pid,
                            ctx,
                            &mut self.media,
                            PluginEvent::KeybindAction(action_id),
                        );
                        self.apply_plugin_outcome(Some(reg_pid), out);
                        return true;
                    }
                    SequenceMatchOutcome::PendingPrefix => return true,
                    SequenceMatchOutcome::None => {}
                }
            }
        }

        false
    }

    fn handle_settings_viewport_key(
        &mut self,
        input: &KeyPressInput,
        is_input_focused: bool,
    ) -> bool {
        self.current_modifiers = input.modifiers();

        let is_close_window_chord = (input.ctrl || input.command)
            && !input.alt
            && !input.shift
            && (input.code == DomainKeyCode::KeyW
                || matches!(&input.key, DomainKey::Character(c) if c.eq_ignore_ascii_case("w")));
        if is_close_window_chord {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            self.settings.mark_window_closed();
            return true;
        }

        let is_tab = input.code == DomainKeyCode::Tab
            || matches!(input.key, DomainKey::Named(DomainNamedKey::Tab));
        let is_page_down = input.code == DomainKeyCode::PageDown
            || matches!(input.key, DomainKey::Named(DomainNamedKey::PageDown));
        let is_page_up = input.code == DomainKeyCode::PageUp
            || matches!(input.key, DomainKey::Named(DomainNamedKey::PageUp));
        if input.ctrl && !input.alt && !input.command && (is_tab || is_page_down || is_page_up) {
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
            return true;
        }

        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let (_, shell_match) = self.settings.match_shell_input(input, is_input_focused);
        self.settings.clear_key_sequence();
        self.key_seq_state.clear();

        if matches!(
            shell_match,
            SequenceMatchOutcome::Matched(
                ShellCommand::IncreaseUiScale
                    | ShellCommand::DecreaseUiScale
                    | ShellCommand::ResetUiScale
            )
        ) {
            if let SequenceMatchOutcome::Matched(cmd) = shell_match {
                self.execute_shell_command(None, cmd);
            }
            return true;
        }

        let is_close_overlay = is_plain_escape
            || matches!(
                shell_match,
                SequenceMatchOutcome::Matched(ShellCommand::CloseOverlay)
            );

        if is_close_overlay {
            if self.settings.cancel_pending_reset() {
                return true;
            }
            if is_input_focused {
                self.pending_unfocus = true;
                return true;
            }
            self.settings.mark_window_closed();
            return true;
        }

        false
    }

    fn handle_detached_panel_viewport_key(
        &mut self,
        panel_id: &DockablePanelId,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> bool {
        self.current_modifiers = input.modifiers();
        if !self.router.is_plugin_enabled(
            &panel_id.plugin_id,
            &self.settings,
            self.settings.profile().is_standalone,
        ) {
            return false;
        }

        let ctx = self.make_detached_panel_update_ctx(panel_id);

        if let Some(out) = self.router.dispatch_input(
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
            self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
            return true;
        }

        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let (_, shell_match) = self.settings.match_shell_input(&input, is_input_focused);
        self.settings.clear_key_sequence();
        if matches!(
            shell_match,
            SequenceMatchOutcome::Matched(
                ShellCommand::IncreaseUiScale
                    | ShellCommand::DecreaseUiScale
                    | ShellCommand::ResetUiScale
            )
        ) {
            self.key_seq_state.clear();
            if let SequenceMatchOutcome::Matched(cmd) = shell_match {
                self.execute_shell_command(None, cmd);
            }
            return true;
        }
        let is_close_overlay = is_plain_escape
            || matches!(
                shell_match,
                SequenceMatchOutcome::Matched(ShellCommand::CloseOverlay)
            );
        if is_close_overlay {
            self.key_seq_state.clear();
            if let Some(out) = self.router.dispatch_input(
                &self.workspace,
                &panel_id.plugin_id,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            ) {
                self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
                return true;
            }
            if is_input_focused {
                self.pending_unfocus = true;
            } else {
                self.close_dockable_panel(panel_id, true);
            }
            return true;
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
                        &mut self.media,
                        PluginEvent::KeybindAction(action_id),
                    );
                    self.apply_plugin_outcome(Some(&panel_id.plugin_id), out);
                    return true;
                }
                SequenceMatchOutcome::PendingPrefix => return true,
                SequenceMatchOutcome::None => {}
            }
        }

        false
    }

    fn intercept_events(
        &mut self,
        ctx: &egui::Context,
        vp_id: egui::ViewportId,
        modifiers: egui::Modifiers,
        events: &mut Vec<egui::Event>,
    ) {
        clear_any_key_pressed_this_frame(ctx);
        self.current_modifiers = modifiers_from_egui(modifiers);
        let is_input_focused = ctx.text_edit_focused();

        let mut kept_events = Vec::with_capacity(events.len());
        let mut suppress_next_text_for_consumed_key = false;
        let mut suppress_next_text_unconditionally = false;

        for ev in events.drain(..) {
            match ev {
                egui::Event::WindowFocused(true) => {
                    self.sync_visible_viewports_from_input(ctx);
                    if self.drag_state.is_none()
                        && let ViewportTarget::BrowserWindow(wid) = self.classify_viewport(vp_id)
                        && self.workspace.focused_id() != Some(wid)
                    {
                        let fx = self.workspace.focus_window(wid);
                        self.commit(fx);
                    }
                    self.request_visible_viewports_repaint();
                    kept_events.push(ev);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    mark_any_key_pressed_this_frame(ctx);
                    let kp = key_press_input_from_egui(key, modifiers);
                    if self.settings.is_recording_keybind() {
                        let out = self.settings.handle_recording_key_input(kp, &mut self.router);
                        self.apply_settings_outcome(out);
                        suppress_next_text_for_consumed_key = true;
                        suppress_next_text_unconditionally = true;
                        continue;
                    }

                    suppress_next_text_unconditionally = false;
                    let consumed = match self.classify_viewport(vp_id) {
                        ViewportTarget::SettingsWindow => {
                            self.handle_settings_viewport_key(&kp, is_input_focused)
                        }
                        ViewportTarget::DetachedPanel(panel_id) => {
                            self.handle_detached_panel_viewport_key(&panel_id, kp, is_input_focused)
                        }
                        ViewportTarget::BrowserWindow(wid) => {
                            self.handle_key_pressed(Some(wid), kp, is_input_focused)
                        }
                        ViewportTarget::Unknown => {
                            let focused_wid = self.workspace.focused_id();
                            self.handle_key_pressed(focused_wid, kp, is_input_focused)
                        }
                    };
                    if consumed {
                        suppress_next_text_for_consumed_key = true;
                    } else {
                        suppress_next_text_for_consumed_key = false;
                        kept_events.push(ev);
                    }
                }
                egui::Event::Text(_)
                    if suppress_next_text_unconditionally
                        || (suppress_next_text_for_consumed_key && !is_input_focused) =>
                {
                    // Consumed shortcut or live-recorded chord must not inject printable text.
                }
                egui::Event::PointerButton {
                    button,
                    pressed: true,
                    ..
                } => {
                    let vp_target = self.classify_viewport(vp_id);
                    if self.drag_state.is_none()
                        && let ViewportTarget::BrowserWindow(wid) = vp_target
                        && self.workspace.focused_id() != Some(wid)
                    {
                        let fx = self.workspace.focus_window(wid);
                        self.commit(fx);
                    }
                    match button {
                        egui::PointerButton::Extra1 => {
                            if let ViewportTarget::BrowserWindow(wid) = vp_target {
                                self.navigate_back_in_window(Some(wid));
                            }
                        }
                        egui::PointerButton::Extra2 => {
                            if let ViewportTarget::BrowserWindow(wid) = vp_target {
                                self.navigate_forward_in_window(Some(wid));
                            }
                        }
                        _ => {
                            kept_events.push(ev);
                        }
                    }
                }
                other => {
                    kept_events.push(other);
                }
            }
        }
        *events = kept_events;
    }

    fn intercept_raw_input(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let vp_id = raw_input.viewport_id;
        let mods = ctx.input(|i| i.modifiers);
        self.intercept_events(ctx, vp_id, mods, &mut raw_input.events);
        if !self.settings.smooth_wheel_scrolling {
            let input_opts = ctx.options(|o| o.input_options);
            let vp_h = raw_input
                .screen_rect
                .map(|r| r.height())
                .unwrap_or_else(|| ctx.content_rect().height())
                .max(200.0);
            rewrite_wheel_events_for_instant_scroll(&mut raw_input.events, &input_opts, vp_h);
        }
    }

    fn apply_pending_focus_ops(&mut self, ctx: &egui::Context) {
        if self.pending_unfocus {
            self.pending_unfocus = false;
            unfocus_all(ctx);
        }

        if let Some(fc) = self.pending_focus_cycle.take() {
            ctx.memory_mut(|m| {
                m.move_focus(if fc.reverse {
                    egui::FocusDirection::Previous
                } else {
                    egui::FocusDirection::Next
                });
            });
        }

        if !self.pending_plugin_focus.is_empty() {
            let targets = std::mem::take(&mut self.pending_plugin_focus);
            for (pid, target) in targets {
                self.router.notify_focus_target(&pid, &target, ctx);
            }
        }
    }

    fn intercept_child_viewport_input(
        &mut self,
        ctx: &egui::Context,
        vp_id: egui::ViewportId,
        vp_class: egui::ViewportClass,
    ) {
        if vp_class != egui::ViewportClass::Immediate {
            return;
        }
        let input_opts = ctx.options(|o| o.input_options);
        let (mods, mut vp_events, vp_h) = ctx.input_mut(|i| {
            (
                i.modifiers,
                std::mem::take(&mut i.events),
                i.viewport_rect().height().max(200.0),
            )
        });
        self.intercept_events(ctx, vp_id, mods, &mut vp_events);
        let smooth_wheel = self.settings.smooth_wheel_scrolling;
        let instant_delta =
            (!smooth_wheel).then(|| compute_instant_wheel_delta(&vp_events, &input_opts, vp_h));
        ctx.input_mut(|i| {
            i.raw.events = vp_events.clone();
            i.events = vp_events;
            if let Some(delta) = instant_delta {
                i.smooth_scroll_delta = delta;
            }
        });
        self.apply_pending_focus_ops(ctx);
    }

    fn sync_browser_window_size(&mut self, wid: RuntimeWindowId, width: f32, height: f32) {
        if width < 480.0 || height < 360.0 {
            return;
        }
        let Some((cur_geom, is_priv)) = self
            .workspace
            .window(wid)
            .map(|w| (w.geometry, w.is_private_window()))
        else {
            return;
        };
        if (cur_geom.width - width).abs() > 0.5 || (cur_geom.height - height).abs() > 0.5 {
            let new_geom = WindowGeometry {
                width,
                height,
                sidebar_visible: cur_geom.sidebar_visible,
            };
            let fx = self.workspace.set_window_geometry(wid, new_geom);
            if fx.session_dirty {
                self.persist_session();
            }
            if !is_priv {
                self.settings.save_window_size(width, height);
            }
        }
    }

    fn sync_window_content_pane_size(
        &mut self,
        wid: RuntimeWindowId,
        content_width: f32,
        content_height: f32,
    ) {
        if content_width < 80.0 || content_height < 80.0 {
            return;
        }
        let changed = self
            .last_content_sizes
            .get(&wid)
            .is_none_or(|&(pw, ph)| {
                (pw - content_width).abs() > 0.5 || (ph - content_height).abs() > 0.5
            });
        if !changed {
            return;
        }
        self.last_content_sizes
            .insert(wid, (content_width, content_height));
        let active_tab = self.workspace.window(wid).and_then(|w| w.active_tab_id());
        let uctx = self.make_plugin_update_ctx(Some(wid));
        let outcomes = self.router.notify_window_resized(
            &self.workspace,
            active_tab,
            content_width,
            content_height,
            uctx,
            &mut self.media,
        );
        for (pid, pout) in outcomes {
            self.apply_plugin_outcome(Some(&pid), pout);
        }
    }

    // --- Immediate-Mode Rendering ---

    pub fn ui_root(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        if !self.pending_purged_private_keys.is_empty() {
            let purged = std::mem::take(&mut self.pending_purged_private_keys);
            forget_private_media_keys(&ctx, &purged);
        }

        self.apply_pending_focus_ops(&ctx);

        // Apply global shell palette & scroll physics/animation preferences as default Context style
        let global_p = self.global_palette();
        let ui_font_pt = self.settings.shell_settings().ui_font_size;
        let scroll_prefs = self.settings.shell_settings().scroll_prefs();
        let mut global_style = (*ctx.global_style()).clone();
        global_style.animation_time = 0.0;
        crate::theme::apply_typography_with_size_to_style(&mut global_style, ui_font_pt);
        global_style.visuals = palette_to_visuals(&global_p);
        crate::theme::apply_scroll_prefs_to_style(&mut global_style, scroll_prefs);
        if *ctx.global_style() != global_style {
            ctx.set_global_style(global_style);
        }

        let mut active_viewports: HashSet<egui::ViewportId> = HashSet::new();

        let all_wids = self.workspace.window_ids().to_vec();
        if let Some(&primary_wid) = all_wids.first() {
            let primary_rect = ctx
                .input(|i| i.viewport().inner_rect)
                .unwrap_or_else(|| ctx.content_rect());
            self.sync_browser_window_size(
                primary_wid,
                primary_rect.width(),
                primary_rect.height(),
            );
            self.ui_browser_window(ui, primary_wid);
            let primary_title = self.window_title(primary_wid);
            if self.last_window_titles.get(&primary_wid).map(String::as_str)
                != Some(primary_title.as_str())
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(primary_title.clone()));
                self.last_window_titles.insert(primary_wid, primary_title);
            }
        }

        // Render secondary & PrivateWindow viewports (`show_viewport_deferred` on native eframe,
        // or occlusion-guarded `show_viewport_immediate` in non-shared headless tests)
        for &sec_wid in all_wids.iter().skip(1) {
            let Some(geom) = self.workspace.window(sec_wid).map(|win| win.geometry) else {
                continue;
            };
            let win_title = self.window_title(sec_wid);
            let vp_id = Self::secondary_viewport_id(sec_wid);
            active_viewports.insert(vp_id);
            let is_initial = self.initialized_viewports.insert(vp_id);
            if is_initial {
                self.last_window_titles
                    .insert(sec_wid, win_title.clone());
            }
            let app_id = self.settings.profile().app_id.clone();
            if is_initial
                && let Some(before) = self
                    .x11_wm_class
                    .snapshot_before_child_viewport(true, ctx.embed_viewports())
            {
                self.pending_x11_wm_snapshots
                    .insert(vp_id, (before, app_id.clone(), app_id.clone()));
            }
            let has_pending_x11 = self.pending_x11_wm_snapshots.contains_key(&vp_id);
            let mut builder = egui::ViewportBuilder::default()
                .with_title(win_title)
                .with_app_id(&app_id)
                .with_min_inner_size([480.0, 360.0]);
            if is_initial {
                builder = builder.with_inner_size([geom.width.max(480.0), geom.height.max(360.0)]);
                if has_pending_x11 {
                    builder = builder.with_visible(false);
                }
            } else if self.x11_wm_class.is_active_x11()
                && !ctx.embed_viewports()
                && !has_pending_x11
            {
                builder = builder.with_visible(true);
            }

            if ctx.embed_viewports() {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_secondary_viewport_contents(vp_ui, vp_class, sec_wid, vp_id);
                });
            } else if let Some(arc) = self.deferred_self.as_ref().and_then(std::sync::Weak::upgrade)
            {
                ctx.show_viewport_deferred(vp_id, builder, move |vp_ui, vp_class| {
                    let _rt_guard = enter_shared_tokio_runtime();
                    if let Ok(mut sh) = arc.lock() {
                        sh.render_secondary_viewport_contents(vp_ui, vp_class, sec_wid, vp_id);
                    }
                });
            } else if is_viewport_occluded(&ctx, vp_id) {
                ctx.show_viewport_deferred(vp_id, builder, |_, _| {});
            } else {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_secondary_viewport_contents(vp_ui, vp_class, sec_wid, vp_id);
                });
            }
        }

        // Render detached `AuxiliaryWindow` DockablePanels
        self.ui_detached_panels(&ctx, &mut active_viewports);

        // Render standalone `SettingsWindow` viewport when open
        if self.settings.is_window_open() {
            self.ui_settings_viewport(&ctx, &mut active_viewports);
        }

        self.initialized_viewports
            .retain(|vp_id| active_viewports.contains(vp_id));
        self.pending_x11_wm_snapshots
            .retain(|vp_id, _| active_viewports.contains(vp_id));
        self.last_window_titles
            .retain(|wid, _| self.workspace.contains_window(*wid));
        self.sync_visible_viewports_from_input(&ctx);
    }

    fn render_secondary_viewport_contents(
        &mut self,
        vp_ui: &mut egui::Ui,
        vp_class: egui::ViewportClass,
        sec_wid: RuntimeWindowId,
        vp_id: egui::ViewportId,
    ) {
        let vp_ctx = vp_ui.ctx().clone();
        if let Some((before, inst, cls)) = self.pending_x11_wm_snapshots.remove(&vp_id) {
            self.x11_wm_class
                .apply_to_new_child_viewport(&before, &inst, &cls);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            vp_ctx.request_repaint();
        }
        if vp_class == egui::ViewportClass::Immediate {
            self.intercept_child_viewport_input(&vp_ctx, vp_id, vp_class);
        } else {
            self.apply_pending_focus_ops(&vp_ctx);
        }
        let vp_info = read_child_viewport_info(&vp_ctx, vp_id, vp_class);
        if vp_info.close_requested() {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            let fx = self.workspace.close_window(sec_wid);
            self.commit(fx);
            return;
        }
        if !self.workspace.contains_window(sec_wid) {
            return;
        }
        if let Some(rect) = vp_info.inner_rect.or_else(|| {
            matches!(
                vp_class,
                egui::ViewportClass::Immediate | egui::ViewportClass::Deferred
            )
            .then(|| vp_ctx.content_rect())
        }) {
            self.sync_browser_window_size(sec_wid, rect.width(), rect.height());
        }
        self.ui_browser_window(vp_ui, sec_wid);
        let cur_title = self.window_title(sec_wid);
        if self.last_window_titles.get(&sec_wid).map(String::as_str) != Some(cur_title.as_str()) {
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Title(cur_title.clone()));
            self.last_window_titles.insert(sec_wid, cur_title);
        }
    }

    fn ui_browser_window(&mut self, ui: &mut egui::Ui, wid: RuntimeWindowId) {
        let ctx = ui.ctx().clone();
        let sidebar_p = self.sidebar_palette_for_window(wid);
        let content_p = self.content_palette_for_window(wid);

        // Sync dropped files in this viewport
        let dropped_paths: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| {
                    let p = f.path();
                    (!p.as_os_str().is_empty()).then(|| p.to_path_buf())
                })
                .collect()
        });
        for path in dropped_paths {
            let active_tab = self.workspace.window(wid).and_then(|w| w.active_tab_id());
            if let Some(pid) = self
                .workspace
                .window(wid)
                .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
                .map(str::to_string)
            {
                let uctx = self.make_plugin_update_ctx(Some(wid));
                let out = self.router.dispatch_event(
                    &self.workspace,
                    &pid,
                    uctx,
                    &mut self.media,
                    PluginEvent::FileDropped {
                        window_id: Some(wid),
                        active_tab,
                        path,
                    },
                );
                self.apply_plugin_outcome(Some(&pid), out);
            }
        }

        let sidebar_visible = self
            .workspace
            .window(wid)
            .map(|w| w.geometry.sidebar_visible)
            .unwrap_or(true);

        let mut actual_sidebar_w = 0.0;
        if sidebar_visible {
            let mut sb_style = (*ctx.global_style()).clone();
            sb_style.visuals = palette_to_visuals(&sidebar_p);

            let sb_frame = Frame::NONE
                .fill(sidebar_p.bg_surface)
                .stroke(Stroke::new(1.0, sidebar_p.border_subtle))
                .inner_margin(Margin::same(8));

            let sb_id = egui::Id::unique(("bough_sidebar", wid));
            let resp = egui::Panel::left(sb_id)
                .resizable(true)
                .default_size(
                    self.settings
                        .sidebar_width
                        .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH),
                )
                .size_range(MIN_SIDEBAR_WIDTH..=MAX_SIDEBAR_WIDTH)
                .frame(sb_frame)
                .show(ui, |sb_ui| {
                    sb_ui.set_style(sb_style);
                    crate::sidebar::ui_sidebar_for_window(self, sb_ui, wid, &sidebar_p);
                });
            actual_sidebar_w = resp.response.rect.width();
            let clamped = actual_sidebar_w.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
            let width_changed = (clamped - self.settings.sidebar_width).abs() > 1.0;
            let primary_down = ui.input(|i| i.pointer.primary_down());
            if width_changed {
                if primary_down {
                    self.settings.set_sidebar_width(clamped, false);
                    self.sidebar_width_dirty = true;
                } else {
                    self.settings.set_sidebar_width(clamped, true);
                    self.sidebar_width_dirty = false;
                }
            } else if self.sidebar_width_dirty && !primary_down {
                let current_w = self.settings.sidebar_width;
                self.settings.set_sidebar_width(current_w, true);
                self.sidebar_width_dirty = false;
            }
        }

        // Bottom In-Page Search Bar (`Ctrl+f` / `/`)
        let is_search_open = self
            .chrome
            .get(&wid)
            .is_some_and(|c| c.is_search_open);
        if is_search_open {
            let mut search_style = (*ctx.global_style()).clone();
            search_style.visuals = palette_to_visuals(&content_p);
            let bar_frame = Frame::NONE
                .fill(content_p.bg_surface)
                .stroke(Stroke::new(1.0, content_p.border_color))
                .inner_margin(Margin::symmetric(12, 6));
            egui::Panel::bottom(egui::Id::unique(("bough_search_bar", wid)))
                .frame(bar_frame)
                .show(ui, |bar_ui| {
                    bar_ui.set_style(search_style);
                    crate::search_bar::ui_search_bar_for_window(self, bar_ui, wid, &content_p);
                });
        }

        // Active Tab Central Content Pane
        let mut content_style = (*ctx.global_style()).clone();
        content_style.visuals = palette_to_visuals(&content_p);
        let content_frame = Frame::NONE
            .fill(content_p.bg_base)
            .corner_radius(CornerRadius::ZERO)
            .inner_margin(Margin::ZERO);

        let central_resp = CentralPanel::default().frame(content_frame).show(ui, |c_ui| {
            c_ui.set_style(content_style);
            let content_rect = c_ui.max_rect();
            self.sync_window_content_pane_size(wid, content_rect.width(), content_rect.height());
            self.ui_window_active_content(c_ui, wid, actual_sidebar_w, &content_p);
        });

        // Docked `egui::Window` DockablePanels constrained to this window's central viewport
        self.ui_docked_panels_for_window(&ctx, wid, central_resp.response.rect, &content_p);
    }

    fn ui_window_active_content(
        &mut self,
        ui: &mut egui::Ui,
        wid: RuntimeWindowId,
        sidebar_width: f32,
        palette: &AppPalette,
    ) {
        let Some((active_id, kind, tab_title, is_private, container_mode)) =
            self.workspace.window(wid).and_then(|win| {
                let tid = win.active_tab_id()?;
                let node = win.tab_tree().nodes.get(&tid)?;
                let is_priv = win.tab_tree().is_private_context(Some(tid));
                Some((
                    tid,
                    node.kind.clone(),
                    node.title.clone(),
                    is_priv,
                    node.container_view_mode,
                ))
            })
        else {
            return;
        };

        let window_size = self
            .workspace
            .window(wid)
            .map(|w| Vec2::new(w.geometry.width.max(480.0), w.geometry.height.max(360.0)))
            .unwrap_or_else(|| {
                let win_rect = ui.ctx().content_rect();
                Vec2::new(win_rect.width().max(480.0), win_rect.height().max(360.0))
            });
        let search_clone = self.search_states.get(&active_id).cloned();
        let view_ctx = EguiViewContext {
            is_private,
            search: search_clone.as_ref(),
            palette: *palette,
            window_size,
            sidebar_width,
            scale_factor: ui.ctx().pixels_per_point(),
            image_scaling_mode: self.settings.image_scaling_mode,
            scroll: self.settings.shell_settings().scroll_prefs(),
            smooth_wheel_scrolling: self.settings.smooth_wheel_scrolling,
            smooth_keyboard_scrolling: self.settings.smooth_keyboard_scrolling,
            modifiers: self.current_modifiers,
        };

        match kind {
            ShellTabKind::Blank => {
                let placeholder = self.settings.profile().url_placeholder.clone();
                crate::default_views::ui_blank_tab(self, ui, wid, is_private, &placeholder, palette);
            }
            ShellTabKind::View(route) => {
                if route.is_settings() {
                    let sec = route.settings_section().unwrap_or("appearance").to_string();
                    crate::settings_view::ui_settings_surface(self, ui, &sec, false, palette);
                    return;
                }
                if let Some(unclaimed_url) = route.unclaimed_url() {
                    let url_owned = unclaimed_url.to_string();
                    crate::default_views::ui_unclaimed_url_tab(self, ui, &url_owned, palette);
                    return;
                }
                if !self.router.is_plugin_enabled(
                    &route.plugin_id,
                    &self.settings,
                    self.settings.profile().is_standalone,
                ) {
                    let pname = self
                        .router
                        .plugin_name(&route.plugin_id)
                        .unwrap_or("Unknown")
                        .to_string();
                    crate::default_views::ui_dormant_plugin_tab(
                        self,
                        ui,
                        &route.plugin_id,
                        &pname,
                        &tab_title,
                        palette,
                    );
                    return;
                }

                let ctx_for_priv = ui.ctx().clone();
                set_active_private_rendering_tab(&ctx_for_priv, is_private.then_some(active_id));
                let mut out_msgs = Vec::new();
                self.router.ui_plugin_tab(
                    ui,
                    &self.workspace,
                    &self.media,
                    active_id,
                    &route,
                    &view_ctx,
                    &mut out_msgs,
                );
                set_active_private_rendering_tab(&ctx_for_priv, None);
                let had_out_msgs = !out_msgs.is_empty();
                for rmsg in out_msgs {
                    let pid = rmsg.plugin_id.clone();
                    let uctx = self.make_plugin_update_ctx(Some(wid));
                    let out = self
                        .router
                        .update_plugin(&self.workspace, uctx, &mut self.media, rmsg);
                    self.apply_plugin_outcome(Some(&pid), out);
                }
                if had_out_msgs {
                    ui.ctx().request_repaint();
                }
            }
            ShellTabKind::Container => {
                crate::default_views::ui_container_tab(
                    self,
                    ui,
                    wid,
                    active_id,
                    container_mode,
                    &view_ctx,
                );
            }
        }
    }

    fn ui_docked_panels_for_window(
        &mut self,
        ctx: &egui::Context,
        wid: RuntimeWindowId,
        constrain_rect: egui::Rect,
        palette: &AppPalette,
    ) {
        let is_focused_win = self.workspace.focused_id() == Some(wid);
        let active_tab = self.workspace.window(wid).and_then(|w| w.active_tab_id());
        let visible_ids: Vec<(DockablePanelId, Option<TabId>)> = self
            .dockable_panels
            .iter()
            .filter_map(|(id, st)| {
                if !st.is_open || st.is_detached {
                    return None;
                }
                let visible_here = if let Some(tid) = id.tab_id {
                    active_tab == Some(tid)
                } else if let Some(ptid) = st.pinned_tab_id {
                    active_tab == Some(ptid)
                } else {
                    is_focused_win
                };
                if !visible_here {
                    return None;
                }
                let target_tab = id.tab_id.or(st.pinned_tab_id).or(active_tab);
                self.router
                    .is_plugin_panel_active(
                        &self.workspace,
                        &id.plugin_id,
                        &id.panel_key,
                        target_tab,
                        &self.media,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
                    .then(|| (id.clone(), target_tab))
            })
            .collect();

        for (panel_id, target_tab) in visible_ids {
            let meta = self
                .router
                .panel_meta(
                    &self.workspace,
                    &self.media,
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                )
                .unwrap_or_else(|| EguiPanelMeta::new(panel_id.panel_key.clone()));

            let Some(mut state_copy) = self.dockable_panels.get(&panel_id).cloned() else {
                continue;
            };
            let prev_pos = state_copy.position;
            let prev_w = state_copy.width;
            let prev_h = state_copy.height;

            let mut out_msgs = Vec::new();
            let router_ref = &mut self.router;
            let ws_ref = &self.workspace;
            let media_ref = &self.media;
            let actions = show_docked_panel_window(
                ctx,
                wid.0,
                constrain_rect,
                &panel_id,
                &mut state_copy,
                &meta,
                palette,
                |body_ui| {
                    let _ = router_ref.ui_plugin_panel(
                        body_ui,
                        ws_ref,
                        media_ref,
                        &panel_id.plugin_id,
                        &panel_id.panel_key,
                        target_tab,
                        palette,
                        false,
                        &mut out_msgs,
                    );
                },
            );

            let geom_changed = state_copy.position != prev_pos
                || (state_copy.width - prev_w).abs() > 0.5
                || (state_copy.height - prev_h).abs() > 0.5;
            if let Some(slot) = self.dockable_panels.get_mut(&panel_id) {
                slot.position = state_copy.position;
                slot.width = state_copy.width;
                slot.height = state_copy.height;
                slot.min_width = state_copy.min_width;
                slot.min_height = state_copy.min_height;
            }
            if geom_changed {
                self.persist_dockable_panel_prefs(&panel_id);
            }

            for rmsg in out_msgs {
                let pid = rmsg.plugin_id.clone();
                let uctx = self.make_plugin_update_ctx(Some(wid));
                let out = self
                    .router
                    .update_plugin(&self.workspace, uctx, &mut self.media, rmsg);
                self.apply_plugin_outcome(Some(&pid), out);
            }
            for act in actions {
                self.handle_dockable_panel_ui_action(Some(wid), &panel_id, act);
            }
        }
    }

    fn ui_detached_panels(
        &mut self,
        ctx: &egui::Context,
        active_viewports: &mut HashSet<egui::ViewportId>,
    ) {
        let focused_active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let detached_ids: Vec<(DockablePanelId, Option<TabId>)> = self
            .dockable_panels
            .iter()
            .filter_map(|(id, st)| {
                if !st.is_open || !st.is_detached {
                    return None;
                }
                let target_tab = id.tab_id.or(st.pinned_tab_id).or(focused_active_tab);
                self.router
                    .is_plugin_panel_active(
                        &self.workspace,
                        &id.plugin_id,
                        &id.panel_key,
                        target_tab,
                        &self.media,
                        &self.settings,
                        self.settings.profile().is_standalone,
                    )
                    .then(|| (id.clone(), target_tab))
            })
            .collect();

        for (panel_id, target_tab) in detached_ids {
            let meta = self
                .router
                .panel_meta(
                    &self.workspace,
                    &self.media,
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                )
                .unwrap_or_else(|| EguiPanelMeta::new(panel_id.panel_key.clone()));

            let min_w = meta.min_width.max(160.0);
            let min_h = meta.min_height.max(80.0);
            if let Some(slot) = self.dockable_panels.get_mut(&panel_id) {
                slot.min_width = min_w;
                slot.min_height = min_h;
            }
            let Some(st) = self.dockable_panels.get(&panel_id).cloned() else {
                continue;
            };
            let vp_id = panel_id.viewport_id();
            active_viewports.insert(vp_id);
            let is_initial = self.initialized_viewports.insert(vp_id);

            let p = self
                .settings
                .content_colors(Some(&panel_id.plugin_id))
                .to_palette();
            let wm_class = self.settings.profile().app_id.clone();
            let wm_instance = meta
                .window_instance
                .clone()
                .unwrap_or_else(|| panel_id.panel_key.clone());
            if is_initial
                && let Some(before) = self
                    .x11_wm_class
                    .snapshot_before_child_viewport(true, ctx.embed_viewports())
            {
                self.pending_x11_wm_snapshots
                    .insert(vp_id, (before, wm_instance.clone(), wm_class.clone()));
            }
            let has_pending_x11 = self.pending_x11_wm_snapshots.contains_key(&vp_id);
            let mut builder = egui::ViewportBuilder::default()
                .with_title(format!("{} — {}", self.settings.profile().app_name, meta.title))
                .with_app_id(&wm_class)
                .with_min_inner_size([min_w, min_h]);
            if is_initial {
                builder = builder.with_inner_size([st.effective_width(), st.effective_height()]);
                if let Some(pos) = st.detached_position {
                    builder = builder.with_position([pos.x, pos.y]);
                }
                if has_pending_x11 {
                    builder = builder.with_visible(false);
                }
            } else if self.x11_wm_class.is_active_x11()
                && !ctx.embed_viewports()
                && !has_pending_x11
            {
                builder = builder.with_visible(true);
            }
            if st.always_on_top {
                builder = builder.with_always_on_top();
            }

            if ctx.embed_viewports() {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_detached_panel_viewport_contents(
                        vp_ui, vp_class, &panel_id, vp_id, target_tab, &st, &meta, min_w, min_h,
                        &p,
                    );
                });
            } else if let Some(arc) = self.deferred_self.as_ref().and_then(std::sync::Weak::upgrade)
            {
                let pid_cl = panel_id.clone();
                let st_cl = st.clone();
                let meta_cl = meta.clone();
                ctx.show_viewport_deferred(vp_id, builder, move |vp_ui, vp_class| {
                    let _rt_guard = enter_shared_tokio_runtime();
                    if let Ok(mut sh) = arc.lock() {
                        sh.render_detached_panel_viewport_contents(
                            vp_ui, vp_class, &pid_cl, vp_id, target_tab, &st_cl, &meta_cl, min_w,
                            min_h, &p,
                        );
                    }
                });
            } else if is_viewport_occluded(ctx, vp_id) {
                ctx.show_viewport_deferred(vp_id, builder, |_, _| {});
            } else {
                ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                    self.render_detached_panel_viewport_contents(
                        vp_ui, vp_class, &panel_id, vp_id, target_tab, &st, &meta, min_w, min_h,
                        &p,
                    );
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_detached_panel_viewport_contents(
        &mut self,
        vp_ui: &mut egui::Ui,
        vp_class: egui::ViewportClass,
        panel_id: &DockablePanelId,
        vp_id: egui::ViewportId,
        target_tab: Option<TabId>,
        st: &DockablePanelState,
        meta: &EguiPanelMeta,
        min_w: f32,
        min_h: f32,
        p: &AppPalette,
    ) {
        let vp_ctx = vp_ui.ctx().clone();
        if let Some((before, inst, cls)) = self.pending_x11_wm_snapshots.remove(&vp_id) {
            self.x11_wm_class
                .apply_to_new_child_viewport(&before, &inst, &cls);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            vp_ctx.request_repaint();
        }
        if vp_class == egui::ViewportClass::Immediate {
            self.intercept_child_viewport_input(&vp_ctx, vp_id, vp_class);
        } else {
            self.apply_pending_focus_ops(&vp_ctx);
        }
        let vp_info = read_child_viewport_info(&vp_ctx, vp_id, vp_class);
        let close_req = vp_info.close_requested();
        let synced_size = vp_info
            .inner_rect
            .map(|inner| (inner.width().max(min_w), inner.height().max(min_h)));
        let synced_pos = vp_info.outer_rect.or(vp_info.inner_rect).map(|r| r.min);

        let mut out_msgs = Vec::new();
        let mut actions = Vec::new();
        let mut style = (*vp_ctx.global_style()).clone();
        style.visuals = palette_to_visuals(p);
        CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::same(10)))
            .show(vp_ui, |ui| {
                ui.set_style(style);
                render_panel_chrome_bar(ui, panel_id, st, meta, p, &mut actions);
                ui.separator();
                let _ = self.router.ui_plugin_panel(
                    ui,
                    &self.workspace,
                    &self.media,
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                    p,
                    true,
                    &mut out_msgs,
                );
            });

        let mut geom_changed = false;
        if let Some(slot) = self.dockable_panels.get_mut(panel_id) {
            if let Some((nw, nh)) = synced_size
                && ((slot.width - nw).abs() > 0.5 || (slot.height - nh).abs() > 0.5)
            {
                slot.width = nw;
                slot.height = nh;
                geom_changed = true;
            }
            if let Some(npos) = synced_pos {
                let pos_diff = slot
                    .detached_position
                    .is_none_or(|prev| (prev.x - npos.x).abs() > 0.5 || (prev.y - npos.y).abs() > 0.5);
                if pos_diff {
                    slot.detached_position = Some(npos);
                    geom_changed = true;
                }
            }
        }
        if geom_changed {
            self.persist_dockable_panel_prefs(panel_id);
        }
        if close_req {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            actions.push(DockablePanelUiAction::Close);
        }
        for rmsg in out_msgs {
            let pid = rmsg.plugin_id.clone();
            let uctx = self.make_detached_panel_update_ctx(panel_id);
            let out = self
                .router
                .update_plugin(&self.workspace, uctx, &mut self.media, rmsg);
            self.apply_plugin_outcome(Some(&pid), out);
        }
        let owner_wid = self.make_detached_panel_update_ctx(panel_id).current_window;
        for act in actions {
            self.handle_dockable_panel_ui_action(owner_wid, panel_id, act);
        }
    }

    fn ui_settings_viewport(
        &mut self,
        ctx: &egui::Context,
        active_viewports: &mut HashSet<egui::ViewportId>,
    ) {
        let global_p = self.global_palette();
        let vp_id = Self::settings_viewport_id();
        active_viewports.insert(vp_id);
        let is_initial = self.initialized_viewports.insert(vp_id);
        let w = self.settings.settings_window_width.max(560.0);
        let h = self.settings.settings_window_height.max(420.0);
        let app_id = self.settings.profile().app_id.clone();
        if is_initial
            && let Some(before) = self
                .x11_wm_class
                .snapshot_before_child_viewport(true, ctx.embed_viewports())
        {
            self.pending_x11_wm_snapshots
                .insert(vp_id, (before, "settings".to_string(), app_id.clone()));
        }
        let has_pending_x11 = self.pending_x11_wm_snapshots.contains_key(&vp_id);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(format!("{} — Settings", self.settings.profile().app_name))
            .with_app_id(&app_id)
            .with_min_inner_size([560.0, 420.0]);
        if is_initial {
            builder = builder.with_inner_size([w, h]);
            if has_pending_x11 {
                builder = builder.with_visible(false);
            }
        } else if self.x11_wm_class.is_active_x11()
            && !ctx.embed_viewports()
            && !has_pending_x11
        {
            builder = builder.with_visible(true);
        }

        if ctx.embed_viewports() {
            ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                self.render_settings_viewport_contents(vp_ui, vp_class, vp_id, w, h, &global_p);
            });
        } else if let Some(arc) = self.deferred_self.as_ref().and_then(std::sync::Weak::upgrade) {
            ctx.show_viewport_deferred(vp_id, builder, move |vp_ui, vp_class| {
                let _rt_guard = enter_shared_tokio_runtime();
                if let Ok(mut sh) = arc.lock() {
                    sh.render_settings_viewport_contents(vp_ui, vp_class, vp_id, w, h, &global_p);
                }
            });
        } else if is_viewport_occluded(ctx, vp_id) {
            ctx.show_viewport_deferred(vp_id, builder, |_, _| {});
        } else {
            ctx.show_viewport_immediate(vp_id, builder, |vp_ui, vp_class| {
                self.render_settings_viewport_contents(vp_ui, vp_class, vp_id, w, h, &global_p);
            });
        }
    }

    fn render_settings_viewport_contents(
        &mut self,
        vp_ui: &mut egui::Ui,
        vp_class: egui::ViewportClass,
        vp_id: egui::ViewportId,
        w: f32,
        h: f32,
        global_p: &AppPalette,
    ) {
        let vp_ctx = vp_ui.ctx().clone();
        if let Some((before, inst, cls)) = self.pending_x11_wm_snapshots.remove(&vp_id) {
            self.x11_wm_class
                .apply_to_new_child_viewport(&before, &inst, &cls);
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            vp_ctx.request_repaint();
        }
        if vp_class == egui::ViewportClass::Immediate {
            self.intercept_child_viewport_input(&vp_ctx, vp_id, vp_class);
        } else {
            self.apply_pending_focus_ops(&vp_ctx);
        }
        let vp_info = read_child_viewport_info(&vp_ctx, vp_id, vp_class);
        let close_req = vp_info.close_requested();
        let resized_to = vp_info.inner_rect.and_then(|inner_rect| {
            let iw = inner_rect.width();
            let ih = inner_rect.height();
            (iw >= 560.0 && ih >= 420.0 && ((iw - w).abs() > 1.0 || (ih - h).abs() > 1.0))
                .then_some((iw, ih))
        });

        let mut style = (*vp_ctx.global_style()).clone();
        crate::theme::apply_typography_with_size_to_style(
            &mut style,
            self.settings.shell_settings().ui_font_size,
        );
        style.visuals = palette_to_visuals(global_p);
        CentralPanel::default()
            .frame(Frame::NONE.fill(global_p.bg_base).inner_margin(Margin::ZERO))
            .show(vp_ui, |ui| {
                ui.set_style(style);
                let sec = self.settings.window_section().to_string();
                crate::settings_view::ui_settings_surface(self, ui, &sec, true, global_p);
            });

        if let Some((nw, nh)) = resized_to {
            self.settings.on_settings_window_resized(nw, nh);
        }
        if close_req {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            self.settings.mark_window_closed();
        }
    }

    /// Queries the current [`EguiPanelMeta`] reported by `(plugin_id, panel_key)` for `target_tab`.
    pub fn panel_meta(
        &self,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta> {
        self.router
            .panel_meta(&self.workspace, &self.media, plugin_id, panel_key, target_tab)
    }
}

impl eframe::App for BrowserShell {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let _rt_guard = enter_shared_tokio_runtime();
        self.sync_visible_viewports_from_map(ctx, Some(&raw_input.viewports));
        self.drain_async_events();
        self.intercept_raw_input(ctx, raw_input);
        self.sync_zoom_factor_before_pass(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _rt_guard = enter_shared_tokio_runtime();
        let ctx = ui.ctx().clone();
        self.ui_root(ui);
        self.request_zoom_repaint_if_dirty(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.global_palette().bg_base.to_normalized_gamma_f32()
    }
}

/// Rewrites non-zoom [`egui::Event::MouseWheel`] ticks into sub-`7.0`-point
/// [`egui::MouseWheelUnit::Point`] chunks so `egui`'s internal `WheelState` applies 100% of the
/// wheel movement on the current frame (`unprocessed_wheel_delta == Vec2::ZERO`) without
/// multi-frame exponential smoothing.
fn rewrite_wheel_events_for_instant_scroll(
    events: &mut Vec<egui::Event>,
    input_opts: &egui::InputOptions,
    viewport_height: f32,
) {
    let needs_rewrite = events.iter().any(|ev| {
        matches!(
            ev,
            egui::Event::MouseWheel {
                unit,
                delta,
                phase: egui::TouchPhase::Move,
                modifiers,
                ..
            } if !modifiers.matches_any(input_opts.zoom_modifier)
                && (*unit != egui::MouseWheelUnit::Point || (delta.x.abs() + delta.y.abs()) >= 7.5)
        )
    });
    if !needs_rewrite {
        return;
    }

    let mut out = Vec::with_capacity(events.len() + 8);
    for ev in events.drain(..) {
        match ev {
            egui::Event::MouseWheel {
                unit,
                delta,
                phase: egui::TouchPhase::Move,
                source,
                modifiers,
            } if !modifiers.matches_any(input_opts.zoom_modifier) => {
                let pts = match unit {
                    egui::MouseWheelUnit::Point => delta,
                    egui::MouseWheelUnit::Line => input_opts.line_scroll_speed * delta,
                    egui::MouseWheelUnit::Page => viewport_height * delta,
                };
                let abs_sum = pts.x.abs() + pts.y.abs();
                if abs_sum == 0.0 {
                    continue;
                }
                if abs_sum < 7.5 {
                    out.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: pts,
                        phase: egui::TouchPhase::Move,
                        source,
                        modifiers,
                    });
                } else {
                    let steps = ((abs_sum / 7.0).ceil() as usize).clamp(1, 2048);
                    let step_delta = pts / (steps as f32);
                    for _ in 0..steps {
                        out.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: step_delta,
                            phase: egui::TouchPhase::Move,
                            source,
                            modifiers,
                        });
                    }
                }
            }
            other => out.push(other),
        }
    }
    *events = out;
}

/// Computes the exact single-frame `smooth_scroll_delta` for an `Immediate` child viewport when
/// `smooth_wheel_scrolling` is disabled (`eframe` invokes `show_viewport_immediate` without
/// calling `App::raw_input_hook`).
fn compute_instant_wheel_delta(
    events: &[egui::Event],
    input_opts: &egui::InputOptions,
    viewport_height: f32,
) -> egui::Vec2 {
    let mut total = egui::Vec2::ZERO;
    for ev in events {
        if let egui::Event::MouseWheel {
            unit,
            delta,
            phase: egui::TouchPhase::Move,
            modifiers,
            ..
        } = ev
        {
            if modifiers.matches_any(input_opts.zoom_modifier) {
                continue;
            }
            let mut pts = match unit {
                egui::MouseWheelUnit::Point => *delta,
                egui::MouseWheelUnit::Line => input_opts.line_scroll_speed * *delta,
                egui::MouseWheelUnit::Page => viewport_height * *delta,
            };
            let is_horiz = modifiers.matches_any(input_opts.horizontal_scroll_modifier);
            let is_vert = modifiers.matches_any(input_opts.vertical_scroll_modifier);
            if is_horiz && !is_vert {
                pts = egui::vec2(pts.x + pts.y, 0.0);
            } else if !is_horiz && is_vert {
                pts = egui::vec2(0.0, pts.x + pts.y);
            }
            total += pts;
        }
    }
    total
}
