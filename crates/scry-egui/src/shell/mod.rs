//! Unified multi-window `egui` / `eframe` `BrowserShell` embedding `scry_runtime::ShellCore`
//! alongside a disjoint `EguiViewTable`, multi-viewport windows, and Tokio background tasks.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use scry_core::{
    ExternalOpenRequest, MediaExpansionMode, MediaKey, PluginTabStore, SubtreeDropPos, TabId,
    TabTree, WorkspaceEffects,
};
use scry_runtime::{
    ActiveKeybindRecording, ClipboardPayload, FocusCycleIntent, FocusTarget, HostCapabilities,
    MediaStore, PluginCore, PluginHeaderContext, PluginRoute, RouterMessage, RuntimeCliOutcome,
    RuntimeWindowId, SettingsController, SettingsEvent, SettingsOutcome, ShellAction, ShellBoot,
    ShellCore, ShellProfile, ShellWorkspace, bind_ipc_listener_for_profile,
    resolve_and_dispatch_cli, try_forward_for_profile,
};

use crate::default_views::FolderOverviewState;
use crate::dockable_panel::DockablePanelId;
use crate::media::{SharedTabPrivateMedia, install_scry_image_loaders_with_registry};
use crate::router::{EguiViewTable, ViewRouter, ViewRouterMut, ViewRouterRef};
use crate::theme::{AppPalette, CustomColorsExt, palette_to_visuals};
use crate::virtual_stream::EguiVirtualStreamState;

mod chrome_view;
mod dockable_panels;
mod effects;
mod input;

pub use scry_runtime::{MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH};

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
    IpcRpc {
        request: scry_runtime::IpcRpcRequest,
        reply: scry_runtime::IpcRpcReplySender,
    },
    SaveScreenshotAsPicked {
        tab_id: TabId,
        path: Option<PathBuf>,
    },
    ShellAction(Box<ShellAction>),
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
    system_tray: Option<scry_runtime::SystemTrayHandle>,
    tray_spawn_failed: bool,
    tray_wake: scry_runtime::TrayWakeCallback,
}

#[cfg(any(feature = "wgpu", feature = "glow"))]
impl Drop for EframeShellApp {
    fn drop(&mut self) {
        self.system_tray = None;
    }
}

#[cfg(any(feature = "wgpu", feature = "glow"))]
impl EframeShellApp {
    fn sync_system_tray(&mut self) {
        let (quitting, desired, is_sandboxed, snapshot) = {
            let Ok(mut sh) = self.shell.lock() else {
                return;
            };
            if sh.quitting {
                sh.tray_active = false;
                (true, false, false, None)
            } else {
                let desired = sh.tray_session_override
                    || sh.core.settings().shell_settings().tray_icon_enabled;
                let is_sandboxed = sh.core.settings().profile().is_sandboxed;
                let snapshot = desired.then(|| sh.system_tray_snapshot());
                (false, desired, is_sandboxed, snapshot)
            }
        };

        if quitting {
            self.system_tray = None;
            self.tray_spawn_failed = false;
            return;
        }

        if desired {
            if let Some(snapshot) = snapshot {
                if let Some(ref mut tray) = self.system_tray {
                    tray.update(snapshot);
                } else if !self.tray_spawn_failed {
                    self.system_tray = scry_runtime::SystemTrayHandle::try_spawn_with_waker(
                        is_sandboxed,
                        snapshot,
                        Some(Arc::clone(&self.tray_wake)),
                    );
                    if self.system_tray.is_none() {
                        self.tray_spawn_failed = true;
                        if let Ok(mut sh) = self.shell.lock() {
                            sh.tray_session_override = false;
                        }
                    }
                }
            }
        } else {
            self.system_tray = None;
            self.tray_spawn_failed = false;
        }

        if let Ok(mut sh) = self.shell.lock() {
            sh.tray_active = self.system_tray.is_some();
        }
    }

    fn ensure_tray_for_pending_hide(&mut self) {
        let has_pending_hide = self
            .shell
            .lock()
            .map(|sh| sh.pending_tray_hide)
            .unwrap_or(false);
        if !has_pending_hide {
            return;
        }
        if self.system_tray.is_none() {
            if let Ok(mut sh) = self.shell.lock() {
                sh.tray_session_override = true;
            }
            self.tray_spawn_failed = false;
            self.sync_system_tray();
            if self.system_tray.is_none() {
                tracing::warn!("cannot hide to system tray: no host tray service available");
                if let Ok(mut sh) = self.shell.lock() {
                    sh.pending_tray_hide = false;
                    sh.tray_session_override = false;
                    sh.core.set_hidden_in_tray(false);
                }
            }
        }
    }

    fn poll_system_tray_events(&mut self) {
        let Some(events) = self
            .system_tray
            .as_ref()
            .map(scry_runtime::SystemTrayHandle::poll_events)
        else {
            return;
        };
        if events.is_empty() {
            return;
        }
        if let Ok(mut sh) = self.shell.lock() {
            for event in events {
                match event {
                    scry_runtime::SystemTrayEvent::ToggleVisibility => {
                        if sh.core.is_hidden_in_tray() {
                            let _ = sh.dispatch_shell(ShellAction::RestoreFromTray);
                        } else {
                            let _ = sh.dispatch_shell(ShellAction::HideToTray);
                        }
                    }
                    scry_runtime::SystemTrayEvent::OpenSettings => {
                        if sh.core.is_hidden_in_tray() {
                            let _ = sh.dispatch_shell(ShellAction::RestoreFromTray);
                        }
                        let _ = sh.dispatch_shell(ShellAction::OpenSettings { section: None });
                    }
                    scry_runtime::SystemTrayEvent::QuitApplication => {
                        let _ = sh.dispatch_shell(ShellAction::QuitApplication);
                    }
                }
            }
        }
    }
}

#[cfg(any(feature = "wgpu", feature = "glow"))]
impl eframe::App for EframeShellApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let _rt_guard = enter_shared_tokio_runtime();
        self.poll_system_tray_events();
        if let Ok(mut sh) = self.shell.lock() {
            sh.sync_visible_viewports_from_input(ctx);
            sh.drain_async_events();
        }
        self.ensure_tray_for_pending_hide();
        self.sync_system_tray();
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Ok(mut sh) = self.shell.lock() {
            eframe::App::raw_input_hook(&mut *sh, ctx, raw_input);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.ensure_tray_for_pending_hide();
        if let Ok(mut sh) = self.shell.lock() {
            eframe::App::ui(&mut *sh, ui, frame);
        }
        self.ensure_tray_for_pending_hide();
        self.sync_system_tray();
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
    pub(crate) archive_stream: EguiVirtualStreamState<()>,
    pub(crate) folder_ui: PluginTabStore<FolderOverviewState>,
    pub(crate) last_content_sizes: HashMap<RuntimeWindowId, (f32, f32)>,
    pub(crate) last_window_titles: HashMap<RuntimeWindowId, String>,
    pub(crate) last_applied_icon_variant: Option<scry_core::AppIconVariant>,
    pub(crate) last_scrolled_sidebar_tabs: HashMap<RuntimeWindowId, TabId>,
    pub(crate) last_sidebar_scroll_y: HashMap<RuntimeWindowId, f32>,
    pub(crate) pending_reveal_sidebar_tabs: HashMap<RuntimeWindowId, TabId>,
    pub(crate) tab_blink: Option<crate::sidebar::TabBlinkState>,
    pub(crate) initialized_viewports: HashSet<egui::ViewportId>,
    pub(crate) deferred_self: Option<std::sync::Weak<Mutex<BrowserShell>>>,
    pub(crate) pending_x11_wm_snapshots: HashMap<egui::ViewportId, (HashSet<u32>, String, String)>,
    pub(crate) sidebar_width_dirty: bool,
    pub(crate) drag_state: Option<TabDragState>,
    pub(crate) pending_unfocus: bool,
    pub(crate) pending_focus_settings_search: Option<bool>,
    pub(crate) pending_focus_archive_search: bool,
    pub(crate) pending_focus_unified_feed_filter: Option<TabId>,
    pub(crate) pending_focus_quick_switcher: Option<RuntimeWindowId>,
    pub(crate) pending_focus_open_tabs_search: Option<RuntimeWindowId>,
    pub(crate) pending_focus_keybind_help: Option<RuntimeWindowId>,
    pub(crate) pending_focus_cycle: Option<FocusCycleIntent>,
    pub(crate) pending_plugin_focus: Vec<(String, FocusTarget)>,
    pub(crate) pending_focus_detached_panels: Vec<scry_runtime::LogicalPanelId>,
    pub(crate) pending_purged_private_keys: HashSet<MediaKey>,
    pending_os_file_dialogs: Vec<effects::PendingOsFileDialog>,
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
    pub(crate) tray_active: bool,
    pub(crate) tray_session_override: bool,
    pub(crate) pending_tray_hide: bool,
    pub(crate) pending_tray_restore: bool,
    pub(crate) is_wayland: bool,
    pub(crate) quitting: bool,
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
            Ok(RuntimeCliOutcome::KeybindsExportPng {
                profile,
                output_path,
                width,
                plugin_filter,
                show_all_plugins,
                theme_override,
            }) => {
                use crate::theme::CustomColorsExt as _;
                let settings = scry_runtime::SettingsController::load(*profile);
                let summaries = router.as_ref().settings_summaries(
                    settings.shell_settings(),
                    settings.profile().is_standalone,
                );
                let sources: Vec<scry_runtime::KeybindCheatSheetPluginSource> = summaries
                    .into_iter()
                    .map(|s| scry_runtime::KeybindCheatSheetPluginSource {
                        plugin_id: s.plugin_id,
                        plugin_label: s.short_name,
                        enabled: s.enabled || settings.profile().is_standalone,
                        keybind_specs: s.keybind_specs,
                    })
                    .collect();
                let (groups, _, _) = scry_runtime::build_keybind_cheat_sheet_groups(
                    settings.shell_settings(),
                    &sources,
                    plugin_filter.as_deref(),
                    show_all_plugins,
                    "",
                );
                let palette = if let Some(ref raw_theme) = theme_override {
                    let norm = raw_theme.replace('-', "_");
                    let preset = scry_core::ThemePreset::ALL
                        .iter()
                        .copied()
                        .find(|t| {
                            t.id().eq_ignore_ascii_case(&norm)
                                || t.label().eq_ignore_ascii_case(raw_theme)
                        })
                        .unwrap_or(scry_core::ThemePreset::Dark);
                    scry_core::resolve_theme_colors(preset.id(), None).to_palette()
                } else {
                    let sh = settings.shell_settings();
                    scry_core::resolve_theme_colors(&sh.theme, sh.custom_colors.as_ref())
                        .to_palette()
                };
                let subtitle = match (&plugin_filter, show_all_plugins) {
                    (Some(pid), false) => format!("Shell + Stream + {pid} — Effective Keybindings"),
                    _ => "All Plugins — Effective Keybindings".to_string(),
                };
                match crate::keybind_help::render_keybind_cheat_sheet_png(
                    "scry — Keyboard Shortcuts",
                    &subtitle,
                    &groups,
                    width,
                    palette,
                )
                .and_then(|rendered| {
                    scry_runtime::verified_io::write_atomic_0600(
                        &output_path,
                        &rendered.png_bytes,
                    )
                    .map_err(|e| e.to_string())?;
                    Ok((rendered.width, rendered.height))
                }) {
                    Ok((w, h)) => {
                        println!(
                            "Saved keybind cheat sheet PNG to {} ({}x{})",
                            output_path.display(),
                            w,
                            h
                        );
                        Ok(())
                    }
                    Err(err) => {
                        eprintln!("Error: {err}");
                        std::process::exit(1);
                    }
                }
            }
            Ok(RuntimeCliOutcome::GuiLaunch {
                profile,
                request: ext_req,
                cli_proxy_override,
            }) => {
                let profile = Self::ensure_egui_toolkit_profile(*profile);
                if cli_proxy_override.is_none() && try_forward_for_profile(&profile, &ext_req) {
                    return Ok(());
                }
                let initial_req = (!ext_req.is_empty_default()).then_some(ext_req);
                Self::run_eframe_native(profile, router, initial_req, cli_proxy_override)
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
        cli_proxy_override: Option<scry_core::ProxyPolicy>,
    ) -> eframe::Result {
        let mut shell = if let Some(ref req) = initial_open
            && req.private_window
        {
            Self::from_boot(profile.clone(), router, None, true, cli_proxy_override)
        } else {
            Self::from_boot(profile.clone(), router, None, false, cli_proxy_override)
        };
        let start_minimized = initial_open.as_ref().is_some_and(|r| r.start_minimized);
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
            } else if !req.urls.is_empty() || req.private_tab || req.new_window {
                shell.handle_external_open(req);
            }
        }
        let start_minimized = if start_minimized && shell.is_wayland {
            tracing::warn!(
                "--start-minimized is unsupported by egui/eframe on Wayland (set_visible(false) is a no-op); opening window normally"
            );
            false
        } else {
            start_minimized
        };
        if start_minimized {
            shell.tray_session_override = true;
        }

        let geom = scry_core::WindowGeometry {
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
        let icon_variant = shell.settings().shell_settings().app_icon_variant();
        shell.last_applied_icon_variant = Some(icon_variant);
        let mut viewport = crate::icons::with_app_icon(
            egui::ViewportBuilder::default()
                .with_title(&initial_title)
                .with_app_id(&app_id)
                .with_inner_size([geom.width, geom.height])
                .with_min_inner_size([480.0, 360.0]),
            icon_variant,
        );
        if start_minimized {
            viewport = viewport.with_visible(false);
        }
        let native_options = eframe::NativeOptions {
            viewport,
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
                let wake_ctx = cc.egui_ctx.clone();
                let tray_wake: scry_runtime::TrayWakeCallback =
                    Arc::new(move || wake_ctx.request_repaint());
                let mut app = EframeShellApp {
                    shell: shared_shell,
                    system_tray: None,
                    tray_spawn_failed: false,
                    tray_wake,
                };
                app.sync_system_tray();
                if start_minimized {
                    if app.system_tray.is_some() {
                        if let Ok(mut sh) = app.shell.lock() {
                            let _ = sh.dispatch_shell(ShellAction::HideToTray);
                            sh.pending_tray_hide = false;
                        }
                        app.sync_system_tray();
                    } else {
                        tracing::warn!(
                            "--start-minimized requested but system tray is unavailable; opening window normally"
                        );
                        if let Ok(mut sh) = app.shell.lock() {
                            sh.tray_session_override = false;
                            sh.pending_tray_restore = true;
                        }
                        cc.egui_ctx.request_repaint();
                    }
                }
                Ok(Box::new(app))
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
        _cli_proxy_override: Option<scry_core::ProxyPolicy>,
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
        Self::from_boot(profile, router, None, false, None)
    }

    pub fn new_private(profile: ShellProfile, router: ViewRouter) -> Self {
        Self::from_boot(profile, router, None, true, None)
    }

    pub fn new_with_tree(
        profile: ShellProfile,
        router: ViewRouter,
        tab_tree: TabTree<PluginRoute>,
    ) -> Self {
        Self::from_boot(profile, router, Some(tab_tree), false, None)
    }

    fn from_boot(
        profile: ShellProfile,
        router: ViewRouter,
        initial_tree: Option<TabTree<PluginRoute>>,
        private_window: bool,
        cli_proxy_override: Option<scry_core::ProxyPolicy>,
    ) -> Self {
        let _rt_guard = enter_shared_tokio_runtime();
        let profile = Self::ensure_egui_toolkit_profile(profile);
        let (runtime, views, custom_containers) = router.into_parts();
        let mut boot = ShellBoot::new(profile, runtime)
            .with_capabilities(HostCapabilities::desktop())
            .with_custom_container_plugins(custom_containers)
            .with_cli_proxy_override(cli_proxy_override)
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
            archive_stream: EguiVirtualStreamState::new(),
            folder_ui: PluginTabStore::new(),
            last_content_sizes: HashMap::new(),
            last_window_titles: HashMap::new(),
            last_applied_icon_variant: None,
            last_scrolled_sidebar_tabs: HashMap::new(),
            last_sidebar_scroll_y: HashMap::new(),
            pending_reveal_sidebar_tabs: HashMap::new(),
            tab_blink: None,
            initialized_viewports: HashSet::new(),
            deferred_self: None,
            pending_x11_wm_snapshots: HashMap::new(),
            sidebar_width_dirty: false,
            drag_state: None,
            pending_unfocus: false,
            pending_focus_settings_search: None,
            pending_focus_archive_search: false,
            pending_focus_unified_feed_filter: None,
            pending_focus_quick_switcher: None,
            pending_focus_open_tabs_search: None,
            pending_focus_keybind_help: None,
            pending_focus_cycle: None,
            pending_plugin_focus: Vec::new(),
            pending_focus_detached_panels: Vec::new(),
            pending_purged_private_keys: HashSet::new(),
            pending_os_file_dialogs: Vec::new(),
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
            tray_active: false,
            tray_session_override: false,
            pending_tray_hide: false,
            pending_tray_restore: false,
            is_wayland: scry_runtime::is_wayland_display(),
            quitting: false,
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
                    let vp = crate::dockable_panel::panel_viewport_id(panel_id);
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
                while let Some(inc) = listener.next_incoming().await {
                    let ev = match inc {
                        scry_runtime::IpcIncoming::ExternalOpen(req) => {
                            AsyncShellEvent::ExternalOpen(req)
                        }
                        scry_runtime::IpcIncoming::Rpc { request, reply } => {
                            AsyncShellEvent::IpcRpc { request, reply }
                        }
                    };
                    if tx.send(ev).is_err() {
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

    pub fn tab_blink(&self) -> Option<&crate::sidebar::TabBlinkState> {
        self.tab_blink.as_ref()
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
        self.core.window_title(wid)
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
        self.core.active_plugin_for_tree(tree)
    }

    pub fn content_palette_for_window(&self, wid: RuntimeWindowId) -> AppPalette {
        self.core.content_colors_for_window(wid).to_palette()
    }

    pub fn sidebar_palette_for_window(&self, wid: RuntimeWindowId) -> AppPalette {
        self.core.sidebar_colors_for_window(wid).to_palette()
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

}

impl eframe::App for BrowserShell {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let _rt_guard = enter_shared_tokio_runtime();
        self.sync_visible_viewports_from_map(ctx, Some(&raw_input.viewports));
        self.drain_async_events();
        self.intercept_raw_input(ctx, raw_input);
        self.sync_zoom_factor_before_pass(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let _rt_guard = enter_shared_tokio_runtime();
        let ctx = ui.ctx().clone();
        self.ui_root(ui);
        self.flush_pending_os_file_dialogs(Some(frame));
        self.request_zoom_repaint_if_dirty(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.global_palette().bg_base.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tray_send_tests {
    use super::*;

    #[test]
    fn browser_shell_remains_send_for_deferred_viewports() {
        fn assert_send<T: Send>() {}
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send::<BrowserShell>();
        assert_send_sync::<Arc<Mutex<BrowserShell>>>();
    }
}
