//! Unified multi-window `egui` / `eframe` `BrowserShell` embedding `scry_runtime::ShellCore`
//! alongside a disjoint `EguiViewTable`, multi-viewport windows, and Tokio background tasks.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use scry_core::{
    ContainerViewMode, DomainKey, DomainKeyCode, DomainNamedKey, ExternalOpenRequest,
    HistoryDirection, KeyPressInput, MediaExpansionMode, MediaKey, PluginTabStore, ShellCommand,
    ShellTabKind, SubtreeDropPos, TabId, TabModifyOp, TabTree, WindowGeometry, WorkspaceEffects,
};
use scry_runtime::{
    ActiveKeybindRecording, ClipboardPayload, ClipboardReadData, ClipboardReadKind,
    FileDialogKind, FileDialogRequest, FileDialogSpec, FocusCycleIntent, FocusTarget,
    HostCapabilities, HostEffects, KeybindDraftKey, LogicalPanelUiAction, MediaStore, PluginCore,
    PluginHeaderContext, PluginRoute, PluginTask, RouterMessage, RuntimeCliOutcome,
    RuntimeWindowId, SYSTEM_PLUGIN_ID, ScrollSlot, SettingsController, SettingsEvent,
    SettingsOutcome, SettingsPickerKind, ShellAction, ShellBoot, ShellCore, ShellFocusRequest,
    ShellProfile, ShellSettingsMessage, ShellWorkspace, bind_ipc_listener_for_profile,
    resolve_and_dispatch_cli, resolve_target_window, try_forward_for_profile,
};
use egui::{CentralPanel, CornerRadius, Frame, Margin, Stroke, Vec2};

use crate::default_views::FolderOverviewState;
use crate::dockable_panel::{
    DockablePanelId, DockablePanelState, DockablePanelUiAction, render_panel_chrome_bar,
    show_docked_panel_window,
};
use crate::input::{key_press_input_from_egui, modifiers_from_egui, unfocus_all};
use crate::media::{
    SharedTabPrivateMedia, forget_private_media_keys, install_scry_image_loaders_with_registry,
    set_active_private_rendering_tab,
};
use crate::plugin::{EguiPanelMeta, EguiViewContext};
use crate::router::{EguiViewTable, ViewRouter, ViewRouterMut, ViewRouterRef};
use crate::theme::{AppPalette, CustomColorsExt, palette_to_visuals};
use crate::virtual_stream::{
    EguiVirtualStreamState, clear_any_key_pressed_this_frame, mark_any_key_pressed_this_frame,
};

pub const MIN_SIDEBAR_WIDTH: f32 = 140.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 700.0;

/// Per-window transient sidebar, search bar, rename, and focus chrome state.
pub type EguiWindowChrome = scry_runtime::RuntimeWindowChrome;

/// Active live keyboard chord-sequence capture state in `SettingsWindow` or `scry://settings`.
pub type KeybindRecordingState = ActiveKeybindRecording;

/// Active sidebar tab drag-and-drop operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabDragState {
    pub dragged_tab: TabId,
    pub source_window: RuntimeWindowId,
    pub hover_drop: Option<(RuntimeWindowId, SubtreeDropPos)>,
}

fn shared_tokio_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RT: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        let worker_threads = scry_runtime::default_io_worker_threads();
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(worker_threads)
            .thread_name("scry-egui-async")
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
    SaveScreenshotAsPicked {
        tab_id: TabId,
        path: Option<PathBuf>,
    },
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

/// Unified multi-window `egui` browser shell embedding [`ShellCore`] alongside a disjoint
/// immediate-mode `PluginView` table.
pub struct BrowserShell {
    pub(crate) core: ShellCore,
    pub(crate) views: EguiViewTable,
    pub(crate) context_menus: HashMap<RuntimeWindowId, (TabId, Option<egui::Pos2>)>,
    pub(crate) feed_ui: PluginTabStore<EguiVirtualStreamState<u8>>,
    pub(crate) folder_ui: PluginTabStore<FolderOverviewState>,
    pub(crate) last_content_sizes: HashMap<RuntimeWindowId, (f32, f32)>,
    pub(crate) last_window_titles: HashMap<RuntimeWindowId, String>,
    pub(crate) last_scrolled_sidebar_tabs: HashMap<RuntimeWindowId, TabId>,
    pub(crate) last_sidebar_scroll_y: HashMap<RuntimeWindowId, f32>,
    pub(crate) pending_reveal_sidebar_tabs: HashMap<RuntimeWindowId, TabId>,
    pub(crate) initialized_viewports: HashSet<egui::ViewportId>,
    pub(crate) deferred_self: Option<std::sync::Weak<Mutex<BrowserShell>>>,
    pub(crate) pending_x11_wm_snapshots: HashMap<egui::ViewportId, (HashSet<u32>, String, String)>,
    pub(crate) sidebar_width_dirty: bool,
    pub(crate) drag_state: Option<TabDragState>,
    pub(crate) pending_unfocus: bool,
    pub(crate) pending_focus_cycle: Option<FocusCycleIntent>,
    pub(crate) pending_plugin_focus: Vec<(String, FocusTarget)>,
    pub(crate) pending_purged_private_keys: HashSet<MediaKey>,
    pub(crate) tab_private_media: SharedTabPrivateMedia,
    x11_wm_class: crate::x11_wm_class::X11WmClassApplier,
    async_tx: tokio::sync::mpsc::UnboundedSender<AsyncShellEvent>,
    async_rx: tokio::sync::mpsc::UnboundedReceiver<AsyncShellEvent>,
    repaint_ctx: Arc<Mutex<RepaintBroadcast>>,
    plugin_task_tracker: scry_runtime::InFlightTracker,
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
        self.core.screenshot_pool().abort_and_wait();
    }
}

impl BrowserShell {
    fn ensure_egui_toolkit_profile(profile: ShellProfile) -> ShellProfile {
        if profile.toolkit_id == scry_runtime::DEFAULT_TOOLKIT_ID {
            profile.with_toolkit_id("egui")
        } else {
            profile
        }
    }

    /// Unified desktop entry point for `scry` and `scry-chan` when running on `scry-egui`.
    pub fn run(
        profile: ShellProfile,
        build_router: impl Fn() -> ViewRouter + Send + Sync + 'static,
    ) -> eframe::Result {
        let profile = Self::ensure_egui_toolkit_profile(profile);
        scry_runtime::init_shell_tracing(&profile, &["wgpu_hal=error"]);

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
                if !req.urls.is_empty() {
                    let mut open_in_priv = req;
                    open_in_priv.private_window = false;
                    open_in_priv.new_window = false;
                    open_in_priv.private_tab = true;
                    shell.handle_external_open(open_in_priv);
                }
            } else {
                shell.handle_external_open(req);
            }
        }

        let geom = WindowGeometry {
            width: shell.settings().window_width.max(480.0),
            height: shell.settings().window_height.max(360.0),
            sidebar_visible: true,
        };
        let app_name = shell.settings().profile().app_name.clone();
        let app_id = shell.settings().profile().app_id.clone();
        let initial_title = shell.title();
        if let Some(&primary_wid) = shell.workspace().window_ids().first() {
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
                let root_class = shell.settings().profile().app_id.clone();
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

    #[cfg(feature = "wgpu")]
    pub fn default_wgpu_surface_config() -> egui_wgpu::SurfaceConfig {
        egui_wgpu::SurfaceConfig {
            present_mode: wgpu::PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: Some(2),
        }
    }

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
            "No eframe GPU renderer feature enabled on scry-egui (enable `wgpu` or `glow`)",
        ))))
    }

    /// Concise `egui` desktop entry point for single-plugin standalone binaries (`scry-chan`, `scry-x`).
    pub fn run_standalone<P: crate::router::IntoRegisteredPlugin>(
        profile: ShellProfile,
        build_plugin: impl Fn() -> P + Send + Sync + 'static,
    ) -> eframe::Result {
        Self::run(profile.with_toolkit_id("egui"), move || {
            ViewRouter::new().with_plugin(build_plugin())
        })
    }

    /// Constructs a single-plugin standalone [`BrowserShell`] registered with `plugin`.
    pub fn new_standalone<P: crate::router::IntoRegisteredPlugin>(
        profile: ShellProfile,
        plugin: P,
    ) -> Self {
        Self::new(
            Self::ensure_egui_toolkit_profile(profile),
            ViewRouter::new().with_plugin(plugin),
        )
    }

    pub fn new(profile: ShellProfile, router: ViewRouter) -> Self {
        Self::from_boot(profile, router, None, false)
    }

    pub fn new_private(profile: ShellProfile, router: ViewRouter) -> Self {
        Self::from_boot(profile, router, None, true)
    }

    pub fn new_with_tree(
        profile: ShellProfile,
        router: ViewRouter,
        tab_tree: TabTree<PluginRoute>,
    ) -> Self {
        Self::from_boot(profile, router, Some(tab_tree), false)
    }

    fn from_boot(
        profile: ShellProfile,
        router: ViewRouter,
        initial_tree: Option<TabTree<PluginRoute>>,
        private_window: bool,
    ) -> Self {
        let _rt_guard = enter_shared_tokio_runtime();
        let profile = Self::ensure_egui_toolkit_profile(profile);
        let (runtime, views, custom_containers) = router.into_parts();
        let mut boot = ShellBoot::new(profile, runtime)
            .with_capabilities(HostCapabilities::desktop())
            .with_custom_container_plugins(custom_containers)
            .private(private_window);
        if let Some(tree) = initial_tree {
            boot = boot.with_initial_tree(tree);
        }
        let (core, boot_fx) = ShellCore::boot(boot);
        let (async_tx, async_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut shell = Self {
            core,
            views,
            context_menus: HashMap::new(),
            feed_ui: PluginTabStore::new(),
            folder_ui: PluginTabStore::new(),
            last_content_sizes: HashMap::new(),
            last_window_titles: HashMap::new(),
            last_scrolled_sidebar_tabs: HashMap::new(),
            last_sidebar_scroll_y: HashMap::new(),
            pending_reveal_sidebar_tabs: HashMap::new(),
            initialized_viewports: HashSet::new(),
            deferred_self: None,
            pending_x11_wm_snapshots: HashMap::new(),
            sidebar_width_dirty: false,
            drag_state: None,
            pending_unfocus: false,
            pending_focus_cycle: None,
            pending_plugin_focus: Vec::new(),
            pending_purged_private_keys: HashSet::new(),
            tab_private_media: Arc::new(std::sync::RwLock::new(HashMap::new())),
            x11_wm_class: crate::x11_wm_class::X11WmClassApplier::new(),
            async_tx,
            async_rx,
            repaint_ctx: Arc::new(Mutex::new(RepaintBroadcast::default())),
            plugin_task_tracker: scry_runtime::InFlightTracker::new(),
            task_aborts: Vec::new(),
            timer_aborts: HashMap::new(),
            wakeup_aborts: HashMap::new(),
            ipc_abort: None,
        };
        shell.apply_host_effects(boot_fx);
        shell.sync_plugin_subscriptions();
        shell
    }

    pub fn install_loaders(&mut self, ctx: &egui::Context) {
        install_scry_image_loaders_with_registry(
            ctx,
            self.core.media_store().private_bytes().clone(),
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
        for &sec_wid in self.core.workspace().window_ids().iter().skip(1) {
            let vp = Self::secondary_viewport_id(sec_wid);
            if !is_occ(vp) && !visible.contains(&vp) {
                visible.push(vp);
            }
        }
        let can_detach =
            self.core.capabilities().multi_window && self.core.capabilities().detached_auxiliary_windows;
        if can_detach {
            for (panel_id, st) in self.core.dockable_panels() {
                if st.is_open && st.is_detached {
                    let vp = DockablePanelId::from_logical(panel_id).viewport_id();
                    if !is_occ(vp) && !visible.contains(&vp) {
                        visible.push(vp);
                    }
                }
            }
        }
        if self.is_settings_window_open() {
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

    fn sync_zoom_factor_before_pass(&self, ctx: &egui::Context) {
        const EGUI_MAX_CLICK_DIST_PX: f32 = 9.0;
        if ctx.options(|o| {
            o.zoom_with_keyboard
                || (o.input_options.max_click_dist - EGUI_MAX_CLICK_DIST_PX).abs() > 1e-3
        }) {
            ctx.options_mut(|o| {
                o.zoom_with_keyboard = false;
                o.input_options.max_click_dist = EGUI_MAX_CLICK_DIST_PX;
            });
        }
        let desired = scry_core::normalize_ui_scale(self.core.settings().shell_settings().ui_scale);
        if (ctx.zoom_factor() - desired).abs() > 1e-4 {
            ctx.set_zoom_factor(desired);
        }
        let global_p = self.global_palette();
        let ui_font_pt = self.core.settings().shell_settings().ui_font_size;
        let scroll_prefs = self.core.settings().shell_settings().scroll_prefs();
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
        let desired = scry_core::normalize_ui_scale(self.core.settings().shell_settings().ui_scale);
        if (ctx.zoom_factor() - desired).abs() > 1e-4 {
            ctx.request_repaint();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    pub fn start_ipc_listener(&mut self) {
        if !self.core.settings().profile().ipc_enabled || self.ipc_abort.is_some() {
            return;
        }
        let Some(rt) = shared_tokio_runtime() else {
            return;
        };
        let prof = self.core.settings().profile().clone();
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

    pub fn run_headless_frame(
        &mut self,
        ctx: &egui::Context,
        mut raw_input: egui::RawInput,
    ) -> egui::FullOutput {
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

    pub fn settings_viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("scry_settings_window")
    }

    pub(crate) fn secondary_viewport_id(wid: RuntimeWindowId) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(("scry_window", wid))
    }

    pub fn viewport_id_for_window(&self, wid: RuntimeWindowId) -> egui::ViewportId {
        if self.core.workspace().window_ids().first() == Some(&wid) {
            egui::ViewportId::ROOT
        } else {
            Self::secondary_viewport_id(wid)
        }
    }

    fn find_detached_panel_by_viewport(&self, vp_id: egui::ViewportId) -> Option<DockablePanelId> {
        let can_detach =
            self.core.capabilities().multi_window && self.core.capabilities().detached_auxiliary_windows;
        if !can_detach {
            return None;
        }
        self.core.dockable_panels().iter().find_map(|(id, st)| {
            if st.is_open && st.is_detached {
                let did = DockablePanelId::from_logical(id);
                (did.viewport_id() == vp_id).then_some(did)
            } else {
                None
            }
        })
    }

    fn classify_viewport(&self, vp_id: egui::ViewportId) -> ViewportTarget {
        if vp_id == Self::settings_viewport_id() && self.is_settings_window_open() {
            return ViewportTarget::SettingsWindow;
        }
        if let Some(panel_id) = self.find_detached_panel_by_viewport(vp_id) {
            return ViewportTarget::DetachedPanel(panel_id);
        }
        if let Some(&sec_wid) = self
            .core
            .workspace()
            .window_ids()
            .iter()
            .skip(1)
            .find(|&&w| Self::secondary_viewport_id(w) == vp_id)
        {
            return ViewportTarget::BrowserWindow(sec_wid);
        }
        if vp_id == egui::ViewportId::ROOT
            && let Some(&primary_wid) = self.core.workspace().window_ids().first()
        {
            return ViewportTarget::BrowserWindow(primary_wid);
        }
        ViewportTarget::Unknown
    }

    // --- ShellCore Accessors & Public Inspection Helpers ---

    pub fn shell_core(&self) -> &ShellCore {
        &self.core
    }

    pub fn shell_core_mut(&mut self) -> &mut ShellCore {
        &mut self.core
    }

    pub fn profile(&self) -> &ShellProfile {
        self.core.settings().profile()
    }

    pub fn capabilities(&self) -> HostCapabilities {
        self.core.capabilities()
    }

    pub fn set_capabilities(&mut self, capabilities: HostCapabilities) {
        let fx = self.core.set_capabilities(capabilities);
        self.apply_host_effects(fx);
    }

    pub fn with_capabilities(mut self, capabilities: HostCapabilities) -> Self {
        self.set_capabilities(capabilities);
        self
    }

    pub fn is_settings_window_open(&self) -> bool {
        self.core.capabilities().multi_window
            && self.core.capabilities().detached_auxiliary_windows
            && self.core.settings().is_window_open()
    }

    pub fn close_settings_window(&mut self) {
        let _ = self.dispatch_shell(ShellAction::CloseSettingsWindow);
    }

    pub fn window_title(&self, wid: RuntimeWindowId) -> String {
        let app_name = &self.core.settings().profile().app_name;
        self.core
            .workspace()
            .window(wid)
            .or_else(|| self.core.workspace().focused_window())
            .map(|win| win.window_title(app_name))
            .unwrap_or_else(|| app_name.clone())
    }

    pub fn title(&self) -> String {
        if let Some(wid) = self
            .core
            .workspace()
            .focused_id()
            .or_else(|| self.core.workspace().window_ids().first().copied())
        {
            self.window_title(wid)
        } else {
            self.core.settings().profile().app_name.clone()
        }
    }

    pub fn settings(&self) -> &SettingsController {
        self.core.settings()
    }

    pub fn settings_mut(&mut self) -> &mut SettingsController {
        self.core.settings_mut()
    }

    pub fn apply_settings(
        &mut self,
        f: impl FnOnce(&mut SettingsController, &mut ViewRouterMut<'_>) -> SettingsOutcome,
    ) {
        let core = &mut self.core;
        let views = &mut self.views;
        let out = core.apply_settings_with(|settings, runtime| {
            let mut vr = ViewRouterMut { runtime, views };
            f(settings, &mut vr)
        });
        let fx = self.core.apply_settings_outcome(out);
        self.apply_host_effects(fx);
    }

    pub fn set_sandbox_clipboard_text(&mut self, text: impl Into<String>) {
        let payload = ClipboardPayload::Text(text.into());
        self.core.set_sandbox_clipboard(Some(payload.clone()));
        self.write_clipboard(payload);
    }

    pub fn workspace(&self) -> &ShellWorkspace {
        self.core.workspace()
    }

    pub fn workspace_mut(&mut self) -> &mut ShellWorkspace {
        self.core.workspace_mut()
    }

    pub fn commit(&mut self, ws_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>) {
        self.sync_local_ui_stores_for_workspace(&ws_fx);
        let fx = self.core.commit_workspace(ws_fx);
        self.apply_host_effects(fx);
    }

    pub fn router(&self) -> ViewRouterRef<'_> {
        ViewRouterRef {
            runtime: self.core.router(),
            views: &self.views,
        }
    }

    pub fn router_mut(&mut self) -> ViewRouterMut<'_> {
        ViewRouterMut {
            runtime: self.core.router_mut(),
            views: &mut self.views,
        }
    }

    pub fn media_store(&self) -> &MediaStore {
        self.core.media_store()
    }

    pub fn media_store_mut(&mut self) -> &mut MediaStore {
        self.core.media_store_mut()
    }

    pub fn plugin<C: PluginCore>(&self, plugin_id: &str) -> Option<&C> {
        self.core.router().plugin::<C>(plugin_id)
    }

    pub fn plugin_mut<C: PluginCore>(&mut self, plugin_id: &str) -> Option<&mut C> {
        self.core.router_mut().plugin_mut::<C>(plugin_id)
    }

    pub fn plugin_tabs<C: PluginCore>(
        &self,
        plugin_id: &str,
    ) -> Option<&scry_core::PluginTabStore<C::TabState>> {
        self.core.router().plugin_tabs::<C>(plugin_id)
    }

    pub fn focused_tree(&self) -> Option<&TabTree<PluginRoute>> {
        self.core.workspace().focused_window().map(|w| w.tab_tree())
    }

    pub fn active_url_input(&self) -> &str {
        self.core
            .workspace()
            .focused_id()
            .map(|wid| self.core.window_chrome(wid).sidebar_url_input.as_str())
            .unwrap_or("")
    }

    pub fn recorded_external_urls(&self) -> &[String] {
        self.core.recorded_external_urls()
    }

    pub fn sandbox_clipboard(&self) -> Option<&ClipboardPayload> {
        self.core.sandbox_clipboard()
    }

    pub fn is_panel_open(&self, plugin_id: &str, panel_key: &str) -> bool {
        self.core
            .dockable_panels()
            .iter()
            .any(|(id, st)| id.plugin_id == plugin_id && id.panel_key == panel_key && st.is_open)
    }

    pub fn plugin_header_context(&self, plugin_id: &str) -> PluginHeaderContext<'_> {
        let active_route = self
            .focused_tree()
            .and_then(|t| t.active_tab_id.and_then(|id| t.nodes.get(&id)))
            .and_then(|n| n.kind.as_view());
        PluginHeaderContext::new(self.core.router().open_panels_for(plugin_id), active_route)
    }

    pub fn global_palette(&self) -> AppPalette {
        self.core.settings().global_colors().to_palette()
    }

    pub fn active_plugin_for_tree<'a>(&self, tree: &'a TabTree<PluginRoute>) -> Option<&'a str> {
        let active_id = tree.active_tab_id?;
        let node = tree.nodes.get(&active_id)?;
        match &node.kind {
            ShellTabKind::View(r) => {
                if r.plugin_id == SYSTEM_PLUGIN_ID {
                    return None;
                }
                self.core
                    .router()
                    .is_plugin_enabled(
                        &r.plugin_id,
                        self.core.settings(),
                        self.core.settings().profile().is_standalone,
                    )
                    .then_some(r.plugin_id.as_str())
            }
            ShellTabKind::Container => {
                if !matches!(
                    node.container_view_mode,
                    ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                ) {
                    return None;
                }
                self.core
                    .homogeneous_container_plugin(tree, active_id)
                    .map(|(pid, _)| pid)
            }
            ShellTabKind::Blank => None,
        }
    }

    pub fn content_palette_for_window(&self, wid: RuntimeWindowId) -> AppPalette {
        let pid = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()));
        self.core.settings().content_colors(pid).to_palette()
    }

    pub fn sidebar_palette_for_window(&self, wid: RuntimeWindowId) -> AppPalette {
        let pid = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()));
        self.core.settings().sidebar_colors(pid).to_palette()
    }

    pub fn content_palette(&self) -> AppPalette {
        self.core
            .workspace()
            .focused_id()
            .map(|w| self.content_palette_for_window(w))
            .unwrap_or_else(|| self.global_palette())
    }

    pub fn sidebar_palette(&self) -> AppPalette {
        self.core
            .workspace()
            .focused_id()
            .map(|w| self.sidebar_palette_for_window(w))
            .unwrap_or_else(|| self.global_palette())
    }

    pub fn unified_feed_focused_idx(&self, container_id: TabId) -> Option<usize> {
        self.core
            .unified_feed_stream(container_id)
            .map(|s| s.focused_idx)
            .or_else(|| {
                self.feed_ui
                    .get(container_id)
                    .map(EguiVirtualStreamState::focused_idx)
            })
    }

    pub fn unified_feed_scroll_y(&self, container_id: TabId) -> Option<f32> {
        self.feed_ui.get(container_id).map(|uf| uf.stream.scroll_y)
    }

    pub fn unified_feed_mounted_range(&self, container_id: TabId) -> Option<std::ops::Range<usize>> {
        self.feed_ui
            .get(container_id)
            .map(|uf| uf.last_mounted_range.clone())
    }

    pub fn unified_feed_autoscroll_origin(&self, container_id: TabId) -> Option<egui::Pos2> {
        self.feed_ui
            .get(container_id)
            .and_then(|uf| uf.autoscroll.origin())
    }

    pub fn folder_overview_scroll_y(&self, container_id: TabId) -> Option<f32> {
        self.folder_ui.get(container_id).map(|fo| fo.scroll_y)
    }

    pub fn folder_overview_autoscroll_origin(&self, container_id: TabId) -> Option<egui::Pos2> {
        self.folder_ui
            .get(container_id)
            .and_then(|fo| fo.autoscroll.origin())
    }

    pub fn has_unified_feed_state(&self, container_id: TabId) -> bool {
        self.core.unified_feeds().contains_live(container_id)
            || self.core.unified_feeds().contains_stashed(container_id)
            || self.feed_ui.contains_live(container_id)
            || self.feed_ui.contains_stashed(container_id)
    }

    pub fn unified_feed_media_expansion_mode(
        &self,
        container_id: TabId,
        item_key: u64,
    ) -> Option<MediaExpansionMode> {
        self.core
            .unified_feed_stream(container_id)
            .map(|uf| uf.root_media_expansion_mode(item_key))
            .or_else(|| {
                self.feed_ui
                    .get(container_id)
                    .map(|uf| uf.stream.root_media_expansion_mode(item_key))
            })
    }

    // --- Central ShellCore Dispatch & HostEffects Execution ---

    pub fn dispatch_shell(&mut self, action: ShellAction) -> bool {
        let _rt_guard = enter_shared_tokio_runtime();
        let fx = self.core.dispatch(action);
        let consumed = fx.key_consumed;
        self.apply_host_effects(fx);
        self.sync_local_ui_stores_with_core();
        consumed
    }

    fn sync_local_ui_stores_for_workspace(
        &mut self,
        ws_fx: &WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) {
        for wid in &ws_fx.closed_windows {
            self.context_menus.remove(wid);
            self.last_content_sizes.remove(wid);
            self.last_window_titles.remove(wid);
        }
        for (tid, _, is_priv) in &ws_fx.stashed_tabs {
            self.feed_ui.stash_tab(*tid, *is_priv);
            self.folder_ui.stash_tab(*tid, *is_priv);
            self.context_menus.retain(|_, (ctid, _)| ctid != tid);
        }
        for tid in &ws_fx.discarded_tabs {
            self.feed_ui.remove(*tid);
            self.folder_ui.remove(*tid);
            self.context_menus.retain(|_, (ctid, _)| ctid != tid);
        }
        for (wid, tid, _, is_priv) in &ws_fx.restored_tabs {
            if self
                .core
                .workspace()
                .window(*wid)
                .and_then(|w| w.tab_tree().nodes.get(tid))
                .is_some_and(|n| n.is_container())
            {
                let _ = self.feed_ui.restore_tab(*tid, *is_priv);
                let _ = self.folder_ui.restore_tab(*tid, *is_priv);
            }
        }
    }

    fn sync_local_ui_stores_with_core(&mut self) {
        let live_ids = self.core.workspace().all_live_tab_ids();
        let retained_closed = self.core.workspace().retained_closed_tab_ids();
        for tid in self
            .feed_ui
            .iter_live()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
        {
            if !live_ids.contains(&tid) {
                if retained_closed.contains(&tid) {
                    self.feed_ui.stash_tab(tid, false);
                } else {
                    self.feed_ui.remove(tid);
                }
            }
        }
        for tid in self
            .folder_ui
            .iter_live()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
        {
            if !live_ids.contains(&tid) {
                if retained_closed.contains(&tid) {
                    self.folder_ui.stash_tab(tid, false);
                } else {
                    self.folder_ui.remove(tid);
                }
            }
        }
        self.feed_ui.prune_closed(&retained_closed);
        self.folder_ui.prune_closed(&retained_closed);
        self.context_menus
            .retain(|wid, (tid, _)| self.core.workspace().contains_window(*wid) && live_ids.contains(tid));
    }

    pub(crate) fn apply_host_effects(&mut self, fx: HostEffects) {
        let _rt_guard = enter_shared_tokio_runtime();

        for wid in &fx.closed_windows {
            self.context_menus.remove(wid);
            self.last_content_sizes.remove(wid);
            self.last_window_titles.remove(wid);
            self.last_scrolled_sidebar_tabs.remove(wid);
            self.last_sidebar_scroll_y.remove(wid);
            self.pending_reveal_sidebar_tabs.remove(wid);
        }

        if let Some(matched_tid) = fx.matched_existing_tab
            && let Some(owner_wid) = self.core.workspace().window_containing_tab(matched_tid)
        {
            self.pending_reveal_sidebar_tabs
                .insert(owner_wid, matched_tid);
        }

        let live_private_tabs = self.core.workspace().all_private_live_tab_ids();
        let mut per_tab_evicted: HashSet<MediaKey> = HashSet::new();
        for step in &fx.view_events {
            match step {
                scry_runtime::ViewLifecycleStep::TabStashed {
                    tab_id,
                    is_private,
                    ..
                } => {
                    if *is_private
                        && let Ok(mut guard) = self.tab_private_media.write()
                        && let Some(closed_keys) = guard.remove(tab_id)
                    {
                        guard.retain(|other_tid, _| live_private_tabs.contains(other_tid));
                        for key in closed_keys {
                            let still_used = guard.values().any(|set| set.contains(&key));
                            if !still_used {
                                if let MediaKey::Ephemeral(ref ephem) = key
                                    && let Ok(mut pbytes) =
                                        self.core.media_store().private_bytes().write()
                                {
                                    pbytes.remove(ephem);
                                }
                                self.core.media_store_mut().invalidate_key(key.clone());
                                per_tab_evicted.insert(key);
                            }
                        }
                    }
                }
                scry_runtime::ViewLifecycleStep::TabClosed { tab_id, .. } => {
                    if let Ok(mut guard) = self.tab_private_media.write()
                        && let Some(closed_keys) = guard.remove(tab_id)
                    {
                        guard.retain(|other_tid, _| live_private_tabs.contains(other_tid));
                        for key in closed_keys {
                            let still_used = guard.values().any(|set| set.contains(&key));
                            if !still_used {
                                if let MediaKey::Ephemeral(ref ephem) = key
                                    && let Ok(mut pbytes) =
                                        self.core.media_store().private_bytes().write()
                                {
                                    pbytes.remove(ephem);
                                }
                                self.core.media_store_mut().invalidate_key(key.clone());
                                per_tab_evicted.insert(key);
                            }
                        }
                    }
                }
                scry_runtime::ViewLifecycleStep::PurgeAllPrivate => {
                    self.feed_ui.purge_all_private();
                    self.folder_ui.purge_all_private();
                    if let Ok(mut guard) = self.tab_private_media.write() {
                        guard.clear();
                    }
                }
                _ => {}
            }
            self.views.apply_view_lifecycle(step, self.core.workspace());
        }
        if !per_tab_evicted.is_empty() {
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                forget_private_media_keys(ctx, &per_tab_evicted);
            }
            self.pending_purged_private_keys.extend(per_tab_evicted);
        }

        for (pid, intents) in &fx.scroll_intents {
            self.views.notify_scroll_intents(pid, intents);
        }

        for (cid, op) in fx.unified_feed_scroll_ops {
            let is_priv = self.core.workspace().is_tab_private(cid);
            if let Some(core_stream) = self.core.unified_feed_stream(cid).cloned() {
                let uf = self.feed_ui.entry_or_default(cid, is_priv);
                let prev_y = uf.stream.scroll_y;
                let prev_h = uf.stream.content_height;
                let expansion_changed =
                    uf.stream.expansion_state_hash() != core_stream.expansion_state_hash();
                uf.stream = core_stream;
                uf.stream.scroll_y = prev_y;
                uf.stream.content_height = prev_h;
                if let scry_runtime::ScrollOp::ScrollToY(y) = op {
                    uf.stream.scroll_y = y;
                }
                if expansion_changed
                    || matches!(
                        op,
                        scry_runtime::ScrollOp::AlignItem {
                            slot: ScrollSlot::Media | ScrollSlot::MediaAttachment(_),
                            ..
                        }
                    )
                {
                    uf.clear_measured_heights();
                    uf.virtual_list.reset();
                }
                uf.queue_scroll_op(op);
            }
        }

        for freq in fx.focus_requests {
            match freq {
                ShellFocusRequest::Unfocus => {
                    self.pending_unfocus = true;
                }
                ShellFocusRequest::Cycle { reverse } => {
                    self.pending_focus_cycle = Some(FocusCycleIntent { reverse });
                }
                ShellFocusRequest::FilterPostsInput(tid) => {
                    for pid in self.core.router().registered_ids() {
                        self.pending_plugin_focus
                            .push((pid.to_string(), FocusTarget::FilterPostsInput(tid)));
                    }
                }
                ShellFocusRequest::PluginInput {
                    plugin_id,
                    role,
                    select_all,
                } => {
                    self.pending_plugin_focus.push((
                        plugin_id,
                        FocusTarget::PluginInput { role, select_all },
                    ));
                }
                ShellFocusRequest::SidebarUrlInput(_)
                | ShellFocusRequest::BottomSearchInput(_)
                | ShellFocusRequest::TabRenameInput(_) => {}
            }
        }

        let mut all_evicted = fx.purged_private_media_keys;
        all_evicted.extend(self.core.media_store().drain_evicted_keys());
        if !all_evicted.is_empty() {
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                forget_private_media_keys(ctx, &all_evicted);
            }
            self.pending_purged_private_keys.extend(all_evicted);
        }

        if fx.clear_private_clipboard {
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.copy_text(String::new());
            }
            if !self.core.settings().profile().is_sandboxed
                && let Ok(mut cb) = arboard::Clipboard::new()
            {
                let _ = cb.set_text(String::new());
            }
        }

        for payload in fx.clipboard_writes {
            self.write_clipboard(payload);
        }

        let mut immediate_plugin_followups: Vec<RouterMessage> = Vec::new();
        let mut immediate_settings_followups: Vec<SettingsEvent> = Vec::new();
        let is_sandboxed = self.core.settings().profile().is_sandboxed;

        for read_req in fx.clipboard_reads {
            if is_sandboxed {
                let data = self.core.read_internal_clipboard(read_req.kind);
                immediate_plugin_followups.push((read_req.on_read)(data));
            } else if let Some(rt) = shared_tokio_runtime() {
                let tx = self.async_tx.clone();
                let repaint = Arc::clone(&self.repaint_ctx);
                let fallback_img = (!self.core.capabilities().image_clipboard)
                    .then(|| self.core.read_internal_clipboard(ClipboardReadKind::Image));
                let handle = rt.spawn(async move {
                    let kind = read_req.kind;
                    let mut data = tokio::task::spawn_blocking(move || read_os_clipboard_blocking(kind))
                        .await
                        .unwrap_or_default();
                    if data.text.is_none()
                        && data.image_png.is_none()
                        && let Some(fb) = fallback_img
                    {
                        data = fb;
                    }
                    let msg = (read_req.on_read)(data);
                    let _ = tx.send(AsyncShellEvent::Plugin(msg));
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                });
                self.task_aborts.push(handle.abort_handle());
            }
        }

        for read_req in fx.settings_clipboard_reads {
            if is_sandboxed {
                let data = self.core.read_internal_clipboard(read_req.kind);
                immediate_settings_followups.push((read_req.on_read)(data));
            } else if let Some(rt) = shared_tokio_runtime() {
                let tx = self.async_tx.clone();
                let repaint = Arc::clone(&self.repaint_ctx);
                let handle = rt.spawn(async move {
                    let kind = read_req.kind;
                    let data = tokio::task::spawn_blocking(move || read_os_clipboard_blocking(kind))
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

        for dlg in fx.file_dialogs {
            if is_sandboxed {
                immediate_plugin_followups.push((dlg.on_picked)(None));
            } else {
                let on_picked = dlg.on_picked;
                self.spawn_os_file_dialog(dlg.spec, move |picked| {
                    AsyncShellEvent::Plugin(on_picked(picked))
                });
            }
        }

        let mut immediate_save_screenshot_followups: Vec<(TabId, Option<PathBuf>)> = Vec::new();
        for picker in fx.settings_pickers {
            if is_sandboxed {
                match picker {
                    SettingsPickerKind::BackupFile { .. } => {
                        immediate_settings_followups.push(SettingsEvent::backup_file_picked(None));
                    }
                    SettingsPickerKind::ExportFile { .. } => {
                        immediate_settings_followups.push(SettingsEvent::export_file_picked(None));
                    }
                    SettingsPickerKind::ImportFile { .. } => {
                        immediate_settings_followups.push(SettingsEvent::import_file_picked(None));
                    }
                    SettingsPickerKind::CookieImportFile { .. } => {
                        immediate_settings_followups
                            .push(SettingsEvent::cookie_import_file_picked(None));
                    }
                    SettingsPickerKind::CustomBrowserProfileDir { .. } => {
                        immediate_settings_followups
                            .push(SettingsEvent::custom_browser_profile_dir_picked(None));
                    }
                    SettingsPickerKind::ProfilePath { kind, .. } => {
                        immediate_settings_followups
                            .push(SettingsEvent::profile_path_picked(kind, None));
                    }
                    SettingsPickerKind::ScreenshotsDirectory { .. } => {
                        immediate_settings_followups
                            .push(SettingsEvent::screenshots_dir_picked(None));
                    }
                    SettingsPickerKind::SaveScreenshotAs { tab_id, .. } => {
                        immediate_save_screenshot_followups.push((tab_id, None));
                    }
                }
            } else {
                self.spawn_settings_picker_dialog(picker);
            }
        }

        for (pid, shot_req) in fx.screenshot_requests {
            let renderer_res: Result<Option<crate::plugin::OffscreenScreenshotRenderer>, String> =
                if pid == scry_runtime::UNIFIED_FEED_SCREENSHOT_PLUGIN_ID {
                    Ok(Some(Arc::new(
                        crate::screenshot::render_unified_feed_screenshot,
                    )))
                } else {
                    self.views.plugin_screenshot_renderer(&pid)
                };
            match renderer_res {
                Ok(Some(renderer)) => {
                    let private_snapshot = scry_runtime::snapshot_shared_private_bytes(
                        self.core.media_store().private_bytes(),
                    );
                    let repaint = Arc::clone(&self.repaint_ctx);
                    let payload = shot_req.payload;
                    let on_complete = shot_req.on_complete;
                    if let Err(fallback_reply) = self.core.screenshot_pool().submit(
                        on_complete,
                        move |cancel| {
                            if cancel.is_aborted() {
                                return None;
                            }
                            let res = renderer(payload.as_ref(), &private_snapshot);
                            if cancel.is_aborted() {
                                return None;
                            }
                            Some(res)
                        },
                        move || {
                            if let Ok(guard) = repaint.lock() {
                                guard.request_all();
                            }
                        },
                    ) {
                        immediate_plugin_followups.push(fallback_reply);
                    }
                }
                Ok(None) => {
                    immediate_plugin_followups.push((shot_req.on_complete)(Err(
                        "Screenshot rasterizer not implemented for this view".to_string(),
                    )));
                }
                Err(err) => {
                    immediate_plugin_followups.push((shot_req.on_complete)(Err(err)));
                }
            }
        }

        self.spawn_plugin_task(fx.plugin_tasks);

        if let Some(rt) = shared_tokio_runtime() {
            for fut in fx.settings_async_tasks {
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
        }

        for (tab_id, path) in immediate_save_screenshot_followups {
            let next_fx = self
                .core
                .dispatch(ShellAction::SaveScreenshotAsPicked { tab_id, path });
            self.apply_host_effects(next_fx);
        }
        for sev in immediate_settings_followups {
            let next_fx = self.core.dispatch(ShellAction::Settings(sev));
            self.apply_host_effects(next_fx);
        }
        for rmsg in immediate_plugin_followups {
            let next_fx = self.core.dispatch(ShellAction::PluginMessage(rmsg));
            self.apply_host_effects(next_fx);
        }

        self.sync_plugin_subscriptions();
        self.request_peer_viewports_repaint();
    }

    pub fn send_plugin_message<C: PluginCore>(&mut self, plugin_id: &str, msg: C::Message) {
        let _ = self.dispatch_shell(ShellAction::PluginMessage(RouterMessage::new(plugin_id, msg)));
    }

    pub fn submit_url(&mut self, url: &str) {
        let _ = self.dispatch_shell(ShellAction::SubmitUrl {
            window_id: None,
            url: Some(url.to_string()),
        });
    }

    pub fn submit_window_url(&mut self, wid: RuntimeWindowId) {
        let _ = self.dispatch_shell(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: None,
        });
    }

    // --- Async Bridge, Subscriptions, Clipboard & File Dialogs ---

    pub fn drain_async_events(&mut self) {
        let _rt_guard = enter_shared_tokio_runtime();
        for rmsg in self.core.screenshot_pool().drain_ready::<RouterMessage>() {
            let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
        }
        let mut batch = Vec::new();
        while let Ok(ev) = self.async_rx.try_recv() {
            batch.push(ev);
        }
        for ev in batch {
            match ev {
                AsyncShellEvent::Plugin(rmsg) => {
                    let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
                }
                AsyncShellEvent::Settings(sev) => {
                    let _ = self.dispatch_shell(ShellAction::Settings(sev));
                }
                AsyncShellEvent::ExternalOpen(req) => {
                    let _ = self.dispatch_shell(ShellAction::ExternalOpen(req));
                }
                AsyncShellEvent::SaveScreenshotAsPicked { tab_id, path } => {
                    let _ = self.dispatch_shell(ShellAction::SaveScreenshotAsPicked {
                        tab_id,
                        path,
                    });
                }
            }
        }
    }

    pub fn pending_screenshot_count(&self) -> usize {
        self.core.screenshot_pool().pending_count()
    }

    pub fn stage_next_save_screenshot_path(&mut self, path: Option<std::path::PathBuf>) {
        self.core.stage_next_save_screenshot_path(path);
    }

    pub fn wait_for_pending_screenshots(&mut self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let now = std::time::Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            if !self.core.screenshot_pool().wait_idle(remaining) {
                self.drain_async_events();
                return false;
            }
            self.drain_async_events();
            if self.core.screenshot_pool().pending_count() == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
        }
    }

    pub fn pending_plugin_task_count(&self) -> usize {
        self.plugin_task_tracker.in_flight()
    }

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
            let next_fx = self.core.dispatch(ShellAction::PluginMessage(msg));
            self.apply_host_effects(next_fx);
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
            let in_flight_guard = self.plugin_task_tracker.acquire();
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
        let subs = self.core.router().plugin_subscriptions(
            self.core.workspace(),
            active_tab,
            self.core.media_store(),
            self.core.settings(),
            self.core.settings().profile().is_standalone,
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
        if self.core.settings().profile().is_sandboxed {
            if let ClipboardPayload::Text(ref s) = payload
                && let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.copy_text(s.clone());
            }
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

    fn spawn_os_file_dialog(
        &mut self,
        spec: FileDialogSpec,
        wrap: impl FnOnce(Option<PathBuf>) -> AsyncShellEvent + Send + 'static,
    ) {
        let Some(rt) = shared_tokio_runtime() else {
            return;
        };
        let tx = self.async_tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let handle = rt.spawn(async move {
            let picked = tokio::task::spawn_blocking(move || {
                let mut dlg = rfd::FileDialog::new().set_title(&spec.title);
                if let Some(ref init) = spec.initial_path {
                    if init.is_dir() {
                        dlg = dlg.set_directory(init);
                    } else {
                        if let Some(parent) = init.parent() {
                            dlg = dlg.set_directory(parent);
                        }
                        if let Some(fname) = init.file_name().and_then(|n| n.to_str()) {
                            dlg = dlg.set_file_name(fname);
                        }
                    }
                }
                match spec.kind {
                    FileDialogKind::PickDirectory => dlg.pick_folder(),
                    FileDialogKind::PickFile {
                        filter_name,
                        extensions,
                    } => {
                        let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                        if !ext_refs.is_empty() {
                            dlg = dlg.add_filter(&filter_name, &ext_refs);
                        }
                        dlg.pick_file()
                    }
                    FileDialogKind::PickSaveFile {
                        filter_name,
                        extensions,
                    } => {
                        let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                        if !ext_refs.is_empty() {
                            dlg = dlg.add_filter(&filter_name, &ext_refs);
                        }
                        dlg.save_file()
                    }
                }
            })
            .await
            .ok()
            .flatten();
            let _ = tx.send(wrap(picked));
            if let Ok(guard) = repaint.lock() {
                guard.request_all();
            }
        });
        self.task_aborts.push(handle.abort_handle());
    }

    fn spawn_settings_picker_dialog(&mut self, picker: SettingsPickerKind) {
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
            SettingsPickerKind::CustomBrowserProfileDir { start_dir } => {
                let spec =
                    FileDialogSpec::directory("Select Browser Profile Directory", Some(start_dir));
                self.spawn_os_file_dialog(spec, |p| {
                    AsyncShellEvent::Settings(SettingsEvent::custom_browser_profile_dir_picked(p))
                });
            }
            SettingsPickerKind::ProfilePath { kind, start } => {
                let spec = match kind {
                    scry_runtime::ProfilePathKind::SessionFile => FileDialogSpec::save_file(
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
            SettingsPickerKind::ScreenshotsDirectory { start } => {
                let spec = FileDialogSpec::directory("Select Screenshots Directory", Some(start));
                self.spawn_os_file_dialog(spec, |p| {
                    AsyncShellEvent::Settings(SettingsEvent::screenshots_dir_picked(p))
                });
            }
            SettingsPickerKind::SaveScreenshotAs {
                tab_id,
                default_path,
            } => {
                let spec = FileDialogSpec::save_file(
                    "Save Screenshot As",
                    Some(default_path),
                    "PNG Images",
                    ["png"],
                );
                self.spawn_os_file_dialog(spec, move |path| {
                    AsyncShellEvent::SaveScreenshotAsPicked { tab_id, path }
                });
            }
        }
    }

    pub(crate) fn trigger_plugin_file_dialog(
        &mut self,
        dialog_req: FileDialogRequest<RouterMessage>,
    ) {
        if !self.core.capabilities().native_file_dialogs
            || self.core.settings().profile().is_sandboxed
        {
            let rmsg = (dialog_req.on_picked)(None);
            let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
        } else {
            let on_picked = dialog_req.on_picked;
            self.spawn_os_file_dialog(dialog_req.spec, move |picked| {
                AsyncShellEvent::Plugin(on_picked(picked))
            });
        }
    }

    pub(crate) fn trigger_shell_settings_file_dialog(
        &mut self,
        dialog_req: FileDialogRequest<ShellSettingsMessage>,
        from_window: bool,
    ) {
        if !self.core.capabilities().native_file_dialogs
            || self.core.settings().profile().is_sandboxed
        {
            let msg = (dialog_req.on_picked)(None);
            self.apply_settings_event(SettingsEvent::ui(msg, from_window));
        } else {
            let on_picked = dialog_req.on_picked;
            self.spawn_os_file_dialog(dialog_req.spec, move |picked| {
                AsyncShellEvent::Settings(SettingsEvent::ui(on_picked(picked), from_window))
            });
        }
    }

    pub fn handle_external_open(&mut self, req: ExternalOpenRequest) {
        let _ = self.dispatch_shell(ShellAction::ExternalOpen(req));
    }

    pub fn open_settings(&mut self, section: Option<&str>) {
        let _ = self.dispatch_shell(ShellAction::OpenSettings {
            section: section.map(str::to_string),
        });
    }

    pub fn open_settings_tab(&mut self, section: Option<&str>) {
        let _ = self.dispatch_shell(ShellAction::OpenSettingsTab {
            window_id: None,
            section: section.map(str::to_string),
        });
    }

    pub fn apply_settings_event(&mut self, ev: SettingsEvent) {
        let _ = self.dispatch_shell(ShellAction::Settings(ev));
    }

    pub fn begin_keybind_recording(&mut self, target: KeybindDraftKey, from_window: bool) {
        self.pending_unfocus = true;
        self.core
            .settings_mut()
            .begin_keybind_recording(target, from_window);
    }

    pub fn active_keybind_recording(&self) -> Option<&KeybindRecordingState> {
        self.core.settings().active_keybind_recording()
    }

    pub fn cancel_keybind_recording(&mut self) -> bool {
        self.core.settings_mut().cancel_keybind_recording()
    }

    pub fn finish_keybind_recording(&mut self) -> bool {
        if !self.core.settings().is_recording_keybind() {
            return false;
        }
        let out = self
            .core
            .apply_settings_with(|settings, router| settings.finish_keybind_recording(router));
        let fx = self.core.apply_settings_outcome(out);
        self.apply_host_effects(fx);
        true
    }

    pub fn handle_dockable_panel_ui_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        panel_id: &DockablePanelId,
        action: DockablePanelUiAction,
    ) {
        if let Some(wid) = window_id
            && self.core.workspace().contains_window(wid)
            && self.core.workspace().focused_id() != Some(wid)
        {
            let _ = self.dispatch_shell(ShellAction::FocusWindow(wid));
        }
        let logical_action = match action {
            DockablePanelUiAction::TogglePin => LogicalPanelUiAction::TogglePin,
            DockablePanelUiAction::ToggleCollapse => LogicalPanelUiAction::ToggleCollapse,
            DockablePanelUiAction::ToggleAlwaysOnTop => LogicalPanelUiAction::ToggleAlwaysOnTop,
            DockablePanelUiAction::ToggleDetach => LogicalPanelUiAction::ToggleDetach,
            DockablePanelUiAction::Close => LogicalPanelUiAction::Close,
        };
        let _ = self.dispatch_shell(ShellAction::PanelUi {
            panel_id: panel_id.to_logical(),
            action: logical_action,
        });
    }

    // --- ShellCommand & Keyboard Dispatch ---

    pub fn navigate_back(&mut self) {
        self.navigate_back_in_window(None);
    }

    pub fn navigate_back_in_window(&mut self, window_override: Option<RuntimeWindowId>) {
        let Some(wid) = resolve_target_window(self.core.workspace(), window_override) else {
            return;
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return;
        };
        let _ = self.dispatch_shell(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Back,
            },
        });
    }

    pub fn navigate_forward(&mut self) {
        self.navigate_forward_in_window(None);
    }

    pub fn navigate_forward_in_window(&mut self, window_override: Option<RuntimeWindowId>) {
        let Some(wid) = resolve_target_window(self.core.workspace(), window_override) else {
            return;
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return;
        };
        let _ = self.dispatch_shell(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Forward,
            },
        });
    }

    pub fn close_tab_by_id(&mut self, id: TabId) {
        if self.drag_state.is_some_and(|d| d.dragged_tab == id) {
            self.drag_state = None;
        }
        let _ = self.dispatch_shell(ShellAction::CloseTab(id));
    }

    pub fn close_child_tabs_by_id(&mut self, id: TabId) {
        let _ = self.dispatch_shell(ShellAction::CloseChildTabs(id));
        if let Some(d) = self.drag_state
            && !self.core.workspace().all_live_tab_ids().contains(&d.dragged_tab)
        {
            self.drag_state = None;
        }
    }

    pub fn close_subtree_dead_tabs_by_id(&mut self, id: TabId) {
        let _ = self.dispatch_shell(ShellAction::CloseSubtreeDeadTabs(id));
        if let Some(d) = self.drag_state
            && !self.core.workspace().all_live_tab_ids().contains(&d.dragged_tab)
        {
            self.drag_state = None;
        }
    }

    pub fn close_window_dead_tabs_by_id(&mut self, wid: RuntimeWindowId) {
        let _ = self.dispatch_shell(ShellAction::CloseWindowDeadTabs(wid));
        if let Some(d) = self.drag_state
            && !self.core.workspace().all_live_tab_ids().contains(&d.dragged_tab)
        {
            self.drag_state = None;
        }
    }

    pub fn move_tab_subtree_to_new_window(&mut self, id: TabId) {
        let _ = self.dispatch_shell(ShellAction::MoveTabToNewWindow(id));
    }

    fn cancel_transient_egui_overlay(&mut self, target_wid: Option<RuntimeWindowId>) -> bool {
        if self.core.has_pending_key_sequence() {
            return false;
        }
        if self.drag_state.is_some() {
            self.drag_state = None;
            return true;
        }
        if let Some(active_id) = target_wid
            .and_then(|w| self.core.workspace().window(w))
            .and_then(|w| w.active_tab_id())
        {
            if let Some(uf) = self.feed_ui.get_mut(active_id)
                && uf.autoscroll.cancel()
            {
                return true;
            }
            if let Some(fo) = self.folder_ui.get_mut(active_id)
                && fo.autoscroll.cancel()
            {
                return true;
            }
        }
        if let Some(wid) = target_wid {
            if self.core.window_chrome(wid).renaming_tab.is_some() {
                return false;
            }
            if self.context_menus.remove(&wid).is_some() {
                return true;
            }
        }
        false
    }

    pub fn execute_shell_command(
        &mut self,
        current_window: Option<RuntimeWindowId>,
        cmd: ShellCommand,
    ) {
        let eff_wid = resolve_target_window(self.core.workspace(), current_window);
        if cmd == ShellCommand::CloseOverlay && self.cancel_transient_egui_overlay(eff_wid) {
            return;
        }
        let is_scale = matches!(
            cmd,
            ShellCommand::IncreaseUiScale
                | ShellCommand::DecreaseUiScale
                | ShellCommand::ResetUiScale
        );
        let _ = self.dispatch_shell(ShellAction::Command {
            window_id: current_window,
            command: cmd,
        });
        if is_scale {
            self.request_visible_viewports_repaint();
        }
    }

    pub fn handle_key_pressed(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> bool {
        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let eff_wid = resolve_target_window(self.core.workspace(), window_id);
        if is_plain_escape
            && !self.core.settings().is_recording_keybind()
            && self.cancel_transient_egui_overlay(eff_wid)
        {
            return true;
        }
        if let Some(wid) = eff_wid
            && self.context_menus.contains_key(&wid)
            && !is_plain_escape
        {
            // While a sidebar context menu popup is open, block UnifiedFeed stream navigation
            // unless a global ShellCommand / plugin RawKeyPress matches.
            let prev_scale = self.core.settings().ui_scale;
            let consumed = self.dispatch_shell(ShellAction::KeyPressed {
                window_id,
                input,
                is_input_focused,
            });
            if (self.core.settings().ui_scale - prev_scale).abs() > 1e-6 {
                self.request_visible_viewports_repaint();
            }
            return consumed;
        }

        let prev_scale = self.core.settings().ui_scale;
        let consumed = self.dispatch_shell(ShellAction::KeyPressed {
            window_id,
            input,
            is_input_focused,
        });
        if (self.core.settings().ui_scale - prev_scale).abs() > 1e-6 {
            self.request_visible_viewports_repaint();
        }
        consumed
    }

    fn intercept_events(
        &mut self,
        ctx: &egui::Context,
        vp_id: egui::ViewportId,
        modifiers: egui::Modifiers,
        events: &mut Vec<egui::Event>,
    ) {
        clear_any_key_pressed_this_frame(ctx);
        self.core.set_modifiers(modifiers_from_egui(modifiers));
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
                        && self.core.workspace().focused_id() != Some(wid)
                    {
                        let _ = self.dispatch_shell(ShellAction::FocusWindow(wid));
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
                    if self.core.settings().is_recording_keybind() {
                        let _ = self.dispatch_shell(ShellAction::KeyPressed {
                            window_id: None,
                            input: kp,
                            is_input_focused,
                        });
                        suppress_next_text_for_consumed_key = true;
                        suppress_next_text_unconditionally = true;
                        continue;
                    }

                    suppress_next_text_unconditionally = false;
                    let prev_scale = self.core.settings().ui_scale;
                    let consumed = match self.classify_viewport(vp_id) {
                        ViewportTarget::SettingsWindow => {
                            self.dispatch_shell(ShellAction::SettingsWindowKeyPressed {
                                input: kp,
                                is_input_focused,
                            })
                        }
                        ViewportTarget::DetachedPanel(panel_id) => {
                            self.dispatch_shell(ShellAction::DetachedPanelKeyPressed {
                                panel_id: panel_id.to_logical(),
                                input: kp,
                                is_input_focused,
                            })
                        }
                        ViewportTarget::BrowserWindow(wid) => {
                            self.handle_key_pressed(Some(wid), kp, is_input_focused)
                        }
                        ViewportTarget::Unknown => {
                            let focused_wid = self.core.workspace().focused_id();
                            self.handle_key_pressed(focused_wid, kp, is_input_focused)
                        }
                    };
                    if (self.core.settings().ui_scale - prev_scale).abs() > 1e-6 {
                        self.request_visible_viewports_repaint();
                    }
                    if consumed {
                        suppress_next_text_for_consumed_key = true;
                    } else {
                        suppress_next_text_for_consumed_key = false;
                        kept_events.push(ev);
                    }
                }
                egui::Event::Text(_)
                    if suppress_next_text_unconditionally
                        || (suppress_next_text_for_consumed_key && !is_input_focused) => {}
                egui::Event::PointerButton {
                    button,
                    pressed: true,
                    ..
                } => {
                    let vp_target = self.classify_viewport(vp_id);
                    if self.drag_state.is_none()
                        && let ViewportTarget::BrowserWindow(wid) = vp_target
                        && self.core.workspace().focused_id() != Some(wid)
                    {
                        let _ = self.dispatch_shell(ShellAction::FocusWindow(wid));
                    }
                    match button {
                        egui::PointerButton::Extra1 => {
                            if let ViewportTarget::BrowserWindow(wid) = vp_target {
                                let _ = self.dispatch_shell(ShellAction::MouseNav {
                                    window_id: Some(wid),
                                    forward: false,
                                });
                            }
                        }
                        egui::PointerButton::Extra2 => {
                            if let ViewportTarget::BrowserWindow(wid) = vp_target {
                                let _ = self.dispatch_shell(ShellAction::MouseNav {
                                    window_id: Some(wid),
                                    forward: true,
                                });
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
        if !self.core.settings().smooth_wheel_scrolling {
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
                self.views.notify_focus_target(&pid, &target, ctx);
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
        let smooth_wheel = self.core.settings().smooth_wheel_scrolling;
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
            .core
            .workspace()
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
            let fx = self.core.workspace_mut().set_window_geometry(wid, new_geom);
            if fx.session_dirty
                && let Some(json) = self.core.workspace().to_session_json()
            {
                self.core.settings_mut().persist_session_json(&json);
            }
            if !is_priv {
                self.core.settings_mut().save_window_size(width, height);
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
        let Some(geom) = self.core.workspace().window(wid).map(|w| w.geometry) else {
            return;
        };
        let _ = self.dispatch_shell(ShellAction::ResizeWindow {
            window_id: wid,
            width: geom.width,
            height: geom.height,
            content_width,
            content_height,
        });
    }

    // --- Immediate-Mode Rendering ---

    pub fn ui_root(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        let mut upfront_evicted = std::mem::take(&mut self.pending_purged_private_keys);
        upfront_evicted.extend(self.core.media_store().drain_evicted_keys());
        if !upfront_evicted.is_empty() {
            forget_private_media_keys(&ctx, &upfront_evicted);
        }

        self.apply_pending_focus_ops(&ctx);

        let global_p = self.global_palette();
        let ui_font_pt = self.core.settings().shell_settings().ui_font_size;
        let scroll_prefs = self.core.settings().shell_settings().scroll_prefs();
        let mut global_style = (*ctx.global_style()).clone();
        global_style.animation_time = 0.0;
        crate::theme::apply_typography_with_size_to_style(&mut global_style, ui_font_pt);
        global_style.visuals = palette_to_visuals(&global_p);
        crate::theme::apply_scroll_prefs_to_style(&mut global_style, scroll_prefs);
        if *ctx.global_style() != global_style {
            ctx.set_global_style(global_style);
        }

        let mut active_viewports: HashSet<egui::ViewportId> = HashSet::new();

        let all_wids = self.core.workspace().window_ids().to_vec();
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

        for &sec_wid in all_wids.iter().skip(1) {
            let Some(geom) = self.core.workspace().window(sec_wid).map(|win| win.geometry) else {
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
            let app_id = self.core.settings().profile().app_id.clone();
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

        self.ui_detached_panels(&ctx, &mut active_viewports);

        if self.is_settings_window_open() {
            self.ui_settings_viewport(&ctx, &mut active_viewports);
        }

        self.initialized_viewports
            .retain(|vp_id| active_viewports.contains(vp_id));
        self.pending_x11_wm_snapshots
            .retain(|vp_id, _| active_viewports.contains(vp_id));
        self.last_window_titles
            .retain(|wid, _| self.core.workspace().contains_window(*wid));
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
            let _ = self.dispatch_shell(ShellAction::CloseWindow(sec_wid));
            return;
        }
        if !self.core.workspace().contains_window(sec_wid) {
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
        self.core.media_store().begin_surface_pass(wid.as_u64());
        let sidebar_p = self.sidebar_palette_for_window(wid);
        let content_p = self.content_palette_for_window(wid);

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
            let _ = self.dispatch_shell(ShellAction::FileDropped {
                window_id: wid,
                path,
            });
        }

        let sidebar_visible = self
            .core
            .workspace()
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

            let sb_id = egui::Id::unique(("scry_sidebar", wid));
            let configured_sb_w = self
                .core
                .settings()
                .sidebar_width
                .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
            let primary_down = ui.input(|i| i.pointer.primary_down());
            let panel_id = ui.make_persistent_id(sb_id);
            if !primary_down
                && !self.sidebar_width_dirty
                && let Some(mut st) = egui::containers::panel::PanelState::load(&ctx, panel_id)
                && (st.outer_rect.width() - configured_sb_w).abs() > 1.0
            {
                st.outer_rect.max.x = st.outer_rect.min.x + configured_sb_w;
                ctx.data_mut(|d| d.insert_persisted(panel_id, st));
            }
            let resp = egui::Panel::left(sb_id)
                .resizable(true)
                .default_size(configured_sb_w)
                .size_range(MIN_SIDEBAR_WIDTH..=MAX_SIDEBAR_WIDTH)
                .frame(sb_frame)
                .show(ui, |sb_ui| {
                    sb_ui.set_style(sb_style);
                    let inner_rect = sb_ui.max_rect();
                    sb_ui.shrink_clip_rect(inner_rect);
                    sb_ui.set_min_size(inner_rect.size());
                    let mut content_ui = sb_ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(inner_rect)
                            .layout(*sb_ui.layout()),
                    );
                    content_ui.set_min_size(inner_rect.size());
                    crate::sidebar::ui_sidebar_for_window(self, &mut content_ui, wid, &sidebar_p);
                });
            actual_sidebar_w = resp.response.rect.width();
            let clamped = actual_sidebar_w.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
            let width_changed = (clamped - self.core.settings().sidebar_width).abs() > 1.0;
            if width_changed {
                if primary_down {
                    self.core.settings_mut().set_sidebar_width(clamped, false);
                    self.sidebar_width_dirty = true;
                } else {
                    let _ = self.dispatch_shell(ShellAction::SetSidebarWidth {
                        window_id: wid,
                        width: clamped,
                    });
                    self.sidebar_width_dirty = false;
                }
            } else if self.sidebar_width_dirty && !primary_down {
                let current_w = self.core.settings().sidebar_width;
                let _ = self.dispatch_shell(ShellAction::SetSidebarWidth {
                    window_id: wid,
                    width: current_w,
                });
                self.sidebar_width_dirty = false;
            }
        }

        let is_search_open = self.core.window_chrome(wid).is_search_open;
        if is_search_open {
            let mut search_style = (*ctx.global_style()).clone();
            search_style.visuals = palette_to_visuals(&content_p);
            let bar_frame = Frame::NONE
                .fill(content_p.bg_surface)
                .stroke(Stroke::new(1.0, content_p.border_color))
                .inner_margin(Margin::symmetric(12, 6));
            egui::Panel::bottom(egui::Id::unique(("scry_search_bar", wid)))
                .frame(bar_frame)
                .show(ui, |bar_ui| {
                    bar_ui.set_style(search_style);
                    crate::search_bar::ui_search_bar_for_window(self, bar_ui, wid, &content_p);
                });
        }

        if let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
            && let Some(shot_msg) = self
                .core
                .tab_screenshot_status(active_id)
                .map(str::to_string)
        {
            let is_err = shot_msg.starts_with("Screenshot failed")
                || shot_msg.starts_with("Screenshot error")
                || shot_msg.contains("failed");
            let dot = if is_err { "⚠" } else { "✓" };
            let fg = if is_err {
                content_p.danger
            } else {
                content_p.accent_green
            };
            let toast_frame = Frame::NONE
                .fill(content_p.bg_surface)
                .stroke(Stroke::new(1.0, content_p.border_subtle))
                .inner_margin(Margin::symmetric(12, 6));
            let mut dismiss_toast = false;
            egui::Panel::bottom(egui::Id::unique(("scry_screenshot_toast", wid)))
                .frame(toast_frame)
                .show(ui, |toast_ui| {
                    toast_ui.horizontal(|row_ui| {
                        row_ui.label(
                            egui::RichText::new(format!("{dot} {shot_msg}"))
                                .size(12.0)
                                .color(fg),
                        );
                        row_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r_ui| {
                            if r_ui.small_button("✕").clicked() {
                                dismiss_toast = true;
                            }
                        });
                    });
                });
            if dismiss_toast {
                let _ = self.dispatch_shell(ShellAction::DismissTabScreenshotStatus(active_id));
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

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

        self.ui_docked_panels_for_window(&ctx, wid, central_resp.response.rect, &content_p);
        self.core.media_store().finish_surface_pass(wid.as_u64());
        let evicted = self.core.media_store().drain_evicted_keys();
        if !evicted.is_empty() {
            forget_private_media_keys(&ctx, &evicted);
        }
    }

    fn ui_window_active_content(
        &mut self,
        ui: &mut egui::Ui,
        wid: RuntimeWindowId,
        sidebar_width: f32,
        palette: &AppPalette,
    ) {
        let Some((active_id, kind, tab_title, is_private)) =
            self.core.workspace().window(wid).and_then(|win| {
                let tid = win.active_tab_id()?;
                let node = win.tab_tree().nodes.get(&tid)?;
                let is_priv = win.tab_tree().is_private_context(Some(tid));
                Some((tid, node.kind.clone(), node.title.clone(), is_priv))
            })
        else {
            return;
        };

        let window_size = self
            .core
            .workspace()
            .window(wid)
            .map(|w| Vec2::new(w.geometry.width.max(480.0), w.geometry.height.max(360.0)))
            .unwrap_or_else(|| {
                let win_rect = ui.ctx().content_rect();
                Vec2::new(win_rect.width().max(480.0), win_rect.height().max(360.0))
            });
        let search_clone = self.core.search_state(active_id).cloned();
        let view_ctx = EguiViewContext {
            is_private,
            search: search_clone.as_ref(),
            palette: *palette,
            window_size,
            sidebar_width,
            scale_factor: ui.ctx().pixels_per_point(),
            image_scaling_mode: self.core.settings().image_scaling_mode,
            scroll: self.core.settings().shell_settings().scroll_prefs(),
            smooth_wheel_scrolling: self.core.settings().smooth_wheel_scrolling,
            smooth_keyboard_scrolling: self.core.settings().smooth_keyboard_scrolling,
            modifiers: self.core.current_modifiers(),
        };

        match kind {
            ShellTabKind::Blank => {
                crate::default_views::ui_blank_tab(self, ui, wid, is_private, palette);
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
                if !self.core.router().is_plugin_enabled(
                    &route.plugin_id,
                    self.core.settings(),
                    self.core.settings().profile().is_standalone,
                ) {
                    crate::default_views::ui_dormant_plugin_tab(
                        self,
                        ui,
                        &route.plugin_id,
                        &tab_title,
                        palette,
                    );
                    return;
                }

                let ctx_for_priv = ui.ctx().clone();
                set_active_private_rendering_tab(&ctx_for_priv, is_private.then_some(active_id));
                let mut out_msgs = Vec::new();
                {
                    // Disjoint borrow: `&self.core` + `&mut self.views` simultaneously!
                    let core_ref = &self.core;
                    let views_mut = &mut self.views;
                    views_mut.ui_plugin_tab(
                        ui,
                        core_ref.router(),
                        core_ref.workspace(),
                        core_ref.media_store(),
                        active_id,
                        &route,
                        &view_ctx,
                        &mut out_msgs,
                    );
                }
                set_active_private_rendering_tab(&ctx_for_priv, None);
                let had_out_msgs = !out_msgs.is_empty();
                for rmsg in out_msgs {
                    let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
                }
                if had_out_msgs {
                    ui.ctx().request_repaint();
                }
            }
            ShellTabKind::Container => {
                crate::default_views::ui_container_tab(self, ui, wid, active_id, &view_ctx);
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
        let is_focused_win = self.core.workspace().focused_id() == Some(wid);
        let active_tab = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id());
        let can_detach =
            self.core.capabilities().multi_window && self.core.capabilities().detached_auxiliary_windows;
        let is_standalone = self.core.settings().profile().is_standalone;

        let visible_ids: Vec<(DockablePanelId, Option<TabId>)> = self
            .core
            .dockable_panels()
            .iter()
            .filter_map(|(id, st)| {
                if !st.is_open || (st.is_detached && can_detach) {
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
                self.core
                    .router()
                    .is_plugin_panel_active(
                        self.core.workspace(),
                        &id.plugin_id,
                        &id.panel_key,
                        target_tab,
                        self.core.media_store(),
                        self.core.settings(),
                        is_standalone,
                    )
                    .then(|| (DockablePanelId::from_logical(id), target_tab))
            })
            .collect();

        for (panel_id, target_tab) in visible_ids {
            let logical_id = panel_id.to_logical();
            let meta = self
                .views
                .panel_meta(
                    self.core.router(),
                    self.core.workspace(),
                    self.core.media_store(),
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                )
                .unwrap_or_else(|| EguiPanelMeta::new(panel_id.panel_key.clone()));

            let Some(mut state_copy) = self
                .core
                .dockable_panels()
                .get(&logical_id)
                .map(DockablePanelState::from_logical)
            else {
                continue;
            };
            let prev_pos = state_copy.position;
            let prev_w = state_copy.width;
            let prev_h = state_copy.height;

            let mut out_msgs = Vec::new();
            let actions = {
                let core_ref = &self.core;
                let views_mut = &mut self.views;
                show_docked_panel_window(
                    ctx,
                    wid.0,
                    constrain_rect,
                    &panel_id,
                    &mut state_copy,
                    &meta,
                    palette,
                    |body_ui| {
                        let _ = views_mut.ui_plugin_panel(
                            body_ui,
                            core_ref.router(),
                            core_ref.workspace(),
                            core_ref.media_store(),
                            &panel_id.plugin_id,
                            &panel_id.panel_key,
                            target_tab,
                            palette,
                            false,
                            &mut out_msgs,
                        );
                    },
                )
            };

            if let Some(slot) = self.core.dockable_panels_mut().get_mut(&logical_id) {
                slot.min_width = state_copy.min_width;
                slot.min_height = state_copy.min_height;
            }
            if state_copy.position != prev_pos
                && let Some(pos) = state_copy.position
            {
                let _ = self.dispatch_shell(ShellAction::PanelUi {
                    panel_id: logical_id.clone(),
                    action: LogicalPanelUiAction::SetDockedPosition { x: pos.x, y: pos.y },
                });
            }
            if (state_copy.width - prev_w).abs() > 0.5 || (state_copy.height - prev_h).abs() > 0.5 {
                let _ = self.dispatch_shell(ShellAction::PanelUi {
                    panel_id: logical_id,
                    action: LogicalPanelUiAction::Resize {
                        width: state_copy.width,
                        height: state_copy.height,
                    },
                });
            }

            for rmsg in out_msgs {
                let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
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
        let can_detach =
            self.core.capabilities().multi_window && self.core.capabilities().detached_auxiliary_windows;
        if !can_detach {
            return;
        }
        let focused_active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let is_standalone = self.core.settings().profile().is_standalone;
        let detached_ids: Vec<(DockablePanelId, Option<TabId>)> = self
            .core
            .dockable_panels()
            .iter()
            .filter_map(|(id, st)| {
                if !st.is_open || !st.is_detached {
                    return None;
                }
                let target_tab = id.tab_id.or(st.pinned_tab_id).or(focused_active_tab);
                self.core
                    .router()
                    .is_plugin_panel_active(
                        self.core.workspace(),
                        &id.plugin_id,
                        &id.panel_key,
                        target_tab,
                        self.core.media_store(),
                        self.core.settings(),
                        is_standalone,
                    )
                    .then(|| (DockablePanelId::from_logical(id), target_tab))
            })
            .collect();

        for (panel_id, target_tab) in detached_ids {
            let logical_id = panel_id.to_logical();
            let meta = self
                .views
                .panel_meta(
                    self.core.router(),
                    self.core.workspace(),
                    self.core.media_store(),
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                )
                .unwrap_or_else(|| EguiPanelMeta::new(panel_id.panel_key.clone()));

            let min_w = meta.min_width.max(160.0);
            let min_h = meta.min_height.max(80.0);
            if let Some(slot) = self.core.dockable_panels_mut().get_mut(&logical_id) {
                slot.min_width = min_w;
                slot.min_height = min_h;
            }
            let Some(st) = self
                .core
                .dockable_panels()
                .get(&logical_id)
                .map(DockablePanelState::from_logical)
            else {
                continue;
            };
            let vp_id = panel_id.viewport_id();
            active_viewports.insert(vp_id);
            let is_initial = self.initialized_viewports.insert(vp_id);

            let p = self
                .core
                .settings()
                .content_colors(Some(&panel_id.plugin_id))
                .to_palette();
            let wm_class = self.core.settings().profile().app_id.clone();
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
                .with_title(format!(
                    "{} — {}",
                    self.core.settings().profile().app_name,
                    meta.title
                ))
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
            .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::ZERO))
            .show(vp_ui, |ui| {
                ui.set_style(style);
                ui.spacing_mut().item_spacing.y = 0.0;
                let hdr_resp = Frame::NONE
                    .fill(p.bg_card)
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        render_panel_chrome_bar(ui, panel_id, st, meta, p, &mut actions);
                    });
                let hr = hdr_resp.response.rect;
                ui.painter().line_segment(
                    [egui::pos2(hr.min.x, hr.max.y), egui::pos2(hr.max.x, hr.max.y)],
                    egui::Stroke::new(1.0, p.border_color),
                );
                Frame::NONE
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let core_ref = &self.core;
                        let views_mut = &mut self.views;
                        let _ = views_mut.ui_plugin_panel(
                            ui,
                            core_ref.router(),
                            core_ref.workspace(),
                            core_ref.media_store(),
                            &panel_id.plugin_id,
                            &panel_id.panel_key,
                            target_tab,
                            p,
                            true,
                            &mut out_msgs,
                        );
                    });
            });

        let logical_id = panel_id.to_logical();
        if let Some((nw, nh)) = synced_size
            && ((st.width - nw).abs() > 0.5 || (st.height - nh).abs() > 0.5)
        {
            let _ = self.dispatch_shell(ShellAction::PanelUi {
                panel_id: logical_id.clone(),
                action: LogicalPanelUiAction::Resize {
                    width: nw,
                    height: nh,
                },
            });
        }
        if let Some(npos) = synced_pos {
            let pos_diff = st
                .detached_position
                .is_none_or(|prev| (prev.x - npos.x).abs() > 0.5 || (prev.y - npos.y).abs() > 0.5);
            if pos_diff {
                let _ = self.dispatch_shell(ShellAction::PanelUi {
                    panel_id: logical_id,
                    action: LogicalPanelUiAction::SetDetachedPosition {
                        x: npos.x,
                        y: npos.y,
                    },
                });
            }
        }

        if close_req {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            actions.push(DockablePanelUiAction::Close);
        }
        for rmsg in out_msgs {
            let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
        }
        let owner_wid = target_tab.and_then(|tid| self.core.workspace().window_containing_tab(tid));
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
        let w = self.core.settings().settings_window_width.max(560.0);
        let h = self.core.settings().settings_window_height.max(420.0);
        let app_id = self.core.settings().profile().app_id.clone();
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
            .with_title(format!(
                "{} — Settings",
                self.core.settings().profile().app_name
            ))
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
            self.core.settings().shell_settings().ui_font_size,
        );
        style.visuals = palette_to_visuals(global_p);
        CentralPanel::default()
            .frame(Frame::NONE.fill(global_p.bg_base).inner_margin(Margin::ZERO))
            .show(vp_ui, |ui| {
                ui.set_style(style);
                let sec = self.core.settings().window_section().to_string();
                crate::settings_view::ui_settings_surface(self, ui, &sec, true, global_p);
            });

        if let Some((nw, nh)) = resized_to {
            let _ = self.dispatch_shell(ShellAction::SettingsWindowResized {
                width: nw,
                height: nh,
            });
        }
        if close_req {
            self.initialized_viewports.remove(&vp_id);
            self.pending_x11_wm_snapshots.remove(&vp_id);
            let _ = self.dispatch_shell(ShellAction::CloseSettingsWindow);
        }
    }

    pub fn panel_meta(
        &self,
        plugin_id: &str,
        panel_key: &str,
        target_tab: Option<TabId>,
    ) -> Option<EguiPanelMeta> {
        self.views.panel_meta(
            self.core.router(),
            self.core.workspace(),
            self.core.media_store(),
            plugin_id,
            panel_key,
            target_tab,
        )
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

fn read_os_clipboard_blocking(kind: ClipboardReadKind) -> ClipboardReadData {
    let mut out = ClipboardReadData::default();
    let Ok(mut cb) = arboard::Clipboard::new() else {
        return out;
    };
    if matches!(
        kind,
        ClipboardReadKind::Image | ClipboardReadKind::TextOrImage
    ) && let Ok(img_data) = cb.get_image()
        && let Some(rgba_img) = image::RgbaImage::from_raw(
            img_data.width as u32,
            img_data.height as u32,
            img_data.bytes.into_owned(),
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
    if matches!(
        kind,
        ClipboardReadKind::Text | ClipboardReadKind::TextOrImage
    ) && let Ok(txt) = cb.get_text()
        && !txt.is_empty()
    {
        out.text = Some(txt);
    }
    out
}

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
