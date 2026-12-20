use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use scry_core::{
    CompiledKeybinds, CompiledPluginKeybinds, DomainKey, DomainNamedKey, ExternalOpenRequest,
    HistoryDirection, KeyPressInput, PluginTabStore, ShellCommand, ShellSettings, ShellTabKind,
    TabId, TabModifyOp, TabTree, WindowGeometry, WorkspaceEffects, WorkspaceWindow,
};
use scry_runtime::{
    ArchiveExplorerAction, ClipboardPayload, HostCapabilities, HostEffects, LogicalPanelUiAction,
    MediaLightboxAction, OpenTabsSearchAction, QuickSwitcherAction, RuntimeCliOutcome,
    ShellAction, ShellBoot, ShellCore,
    ShellFocusRequest, resolve_and_dispatch_cli,
};
use iced::{Subscription, Task};

use crate::default_views::{
    DefaultViewMessage, estimate_unified_feed_item_heights_with_config, unified_feed_card_id,
    unified_feed_scroller_id,
};
use crate::dockable_panel::{DockablePanelAction, DockablePanelId, DockablePanelState};
use crate::input_capture::{focus_and_select_all, key_press_input_from_iced};
use crate::ipc::{ipc_incoming_subscription, try_forward_for_profile};
use crate::media::{MediaCache, MediaCacheEpoch, stream_media_id};
use crate::plugin::{
    ClipboardReadData, ClipboardReadKind, CrossUrlMode, CrossUrlRequest, PluginEvent,
    PluginHeaderContext, PluginRoute, PluginUpdateContext, RegisteredPluginTypes, SettingsStatus,
    clipboard_payload_to_iced, modifiers_to_core,
};
use crate::profile::{ShellProfile, os_file_dialog_task};
use crate::keybind_help::keybind_help_input_id;
use crate::open_tabs_search::{
    open_tabs_search_input_id, open_tabs_search_row_id, open_tabs_search_scroll_id,
};
use crate::quick_switcher::{
    quick_switcher_input_id, quick_switcher_row_id, quick_switcher_scroll_id,
};
use crate::router::{
    IcedPreprocessedMessage, IcedViewTable, RouterHeaderAction, RouterMessage, ViewRouter,
    ViewRouterMut, ViewRouterRef, plugin_task_to_iced,
};
use crate::search_bar::{SearchBarMessage, TabSearchState, bottom_search_input_id};
use crate::settings_controller::{
    IcedSettingsChrome, SettingsController, SettingsEvent, SettingsOutcome, ShellSettingsMessage,
};
use crate::settings_view::PendingSettingsReset;
use crate::sidebar::{
    DropPosition, DropTarget, SidebarMessage, TabBlinkState, sidebar_tab_row_id,
    sidebar_tabs_scrollable_id, sidebar_url_input_id, tab_rename_input_id,
};
use crate::virtual_stream::VirtualStreamController;
use crate::workspace::{RuntimeWindowId, ShellWorkspace, WindowChrome, WindowIdBijection};

mod chrome_view;
mod dockable_panels;
mod sidebar_drag;
mod unified_feed;

const MIN_SIDEBAR_WIDTH: f32 = scry_runtime::MIN_SIDEBAR_WIDTH;
const MAX_SIDEBAR_WIDTH: f32 = scry_runtime::MAX_SIDEBAR_WIDTH;

#[derive(Clone)]
pub struct DeferredShellAction(Arc<std::sync::Mutex<Option<ShellAction>>>);

impl DeferredShellAction {
    fn new(action: ShellAction) -> Self {
        Self(Arc::new(std::sync::Mutex::new(Some(action))))
    }

    fn take(&self) -> Option<ShellAction> {
        self.0.lock().ok().and_then(|mut g| g.take())
    }
}

impl std::fmt::Debug for DeferredShellAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeferredShellAction(..)")
    }
}

#[derive(Debug, Clone)]
pub enum ShellMessage {
    Sidebar(SidebarMessage<RouterHeaderAction>),
    SearchBar(SearchBarMessage),
    DefaultView(DefaultViewMessage),
    ArchiveExplorer(Option<iced::window::Id>, ArchiveExplorerAction),
    ArchiveExplorerStream(crate::virtual_stream::VirtualStreamMessage<()>),
    QuickSwitcher(Option<iced::window::Id>, QuickSwitcherAction),
    QuickSwitcherScrolled(f32),
    OpenTabsSearch(Option<iced::window::Id>, OpenTabsSearchAction),
    OpenTabsSearchScrolled(f32),
    CancelHintMode,
    KeybindHelp(Option<iced::window::Id>, scry_runtime::KeybindCheatSheetAction),
    MediaLightbox(MediaLightboxAction),
    ShellAction(DeferredShellAction),
    Settings(SettingsEvent),
    ShellSettingsDeclarative {
        event: crate::settings_form::DeclarativeSettingsEvent<ShellSettingsMessage>,
        is_standalone_window: bool,
    },
    SettingsSearchDeclarative {
        event: crate::settings_form::DeclarativeSettingsEvent<scry_runtime::SettingsSearchAction>,
        is_standalone_window: bool,
    },
    SettingsWindowOpened(iced::window::Id),
    Plugin(RouterMessage),
    ShellCmd(ShellCommand),
    ExternalOpen(ExternalOpenRequest),
    IpcRpc {
        request: scry_runtime::IpcRpcRequest,
        reply: scry_runtime::IpcRpcReplySender,
    },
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
    WindowUnfocused(iced::window::Id),
    WindowMinimizedChecked {
        window_id: iced::window::Id,
        is_minimized: Option<bool>,
    },
    SystemTrayWake,
    WindowScoped(iced::window::Id, Box<ShellMessage>),
    AsyncMediaReady,
    SaveScreenshotAsPicked {
        tab_id: TabId,
        path: Option<PathBuf>,
    },
    DismissTabScreenshotStatus(TabId),
    ScreenshotToastTick,
    DirectGpuAllocated {
        key: scry_core::MediaKey,
        epoch: MediaCacheEpoch,
        handle: iced::widget::image::Handle,
        result: Result<iced::advanced::image::Allocation, iced::advanced::image::Error>,
    },
}

/// Unified multi-window Tree Style Tab desktop browser shell embedding [`scry_runtime::ShellCore`]
/// alongside a disjoint [`IcedViewTable`] so `&self.core` and `&self.views` / `&mut self.views`
/// borrow without conflict.
pub struct BrowserShell {
    pub(crate) core: ShellCore,
    pub(crate) views: IcedViewTable,
    pub(crate) settings_chrome: IcedSettingsChrome,
    pub(crate) last_quick_switcher_selection_rev: u64,
    pub(crate) last_quick_switcher_selected_idx: usize,
    pub(crate) quick_switcher_scroll_y: f32,
    pub(crate) last_open_tabs_search_selection_rev: u64,
    pub(crate) last_open_tabs_search_selected_idx: usize,
    pub(crate) open_tabs_search_scroll_y: f32,
    pub(crate) sidebar_scroll_viewports: HashMap<RuntimeWindowId, crate::sidebar::SidebarScrollViewport>,
    pub(crate) window_ids: WindowIdBijection,
    pub(crate) window_positions: HashMap<RuntimeWindowId, iced::Point>,
    pub(crate) window_scale_factors: HashMap<iced::window::Id, f32>,
    pub(crate) primary_os_window_opened: bool,
    pub(crate) last_applied_icon_variant: Option<scry_core::AppIconVariant>,
    pub(crate) media_cache: MediaCache,
    pub(crate) panel_ui: HashMap<DockablePanelId, DockablePanelState>,
    pending_detached_panel_focus: HashMap<iced::window::Id, (iced::widget::Id, bool)>,
    pub(crate) panel_ui_dirty: bool,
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
    pub(crate) last_scrolled_sidebar_tabs: HashMap<RuntimeWindowId, TabId>,
    pub(crate) current_modifiers: iced::keyboard::Modifiers,
    pub(crate) feed_ui: PluginTabStore<VirtualStreamController<u8>>,
    pub(crate) archive_stream: VirtualStreamController<()>,
    pub(crate) empty_unified_feed: VirtualStreamController<u8>,
    pub(crate) last_clipboard_content: Option<iced::clipboard::Content>,
    pub(crate) captured_plugin_tasks: Option<Vec<scry_runtime::PluginTask<RouterMessage>>>,
    pub(crate) system_tray: Option<scry_runtime::SystemTrayHandle>,
    pub(crate) tray_session_override: bool,
    pub(crate) tray_spawn_failed: bool,
    pub(crate) start_primary_window_hidden: bool,
    /// When `true` (Linux Wayland, where `winit::Window::set_visible(false)` is a no-op),
    /// `HideToTray` closes OS windows and `RestoreFromTray` re-opens them while keeping the
    /// `iced::daemon` process and workspace alive.
    pub(crate) tray_hide_closes_os_windows: bool,
    pub(crate) tray_hidden_os_windows: std::collections::HashSet<iced::window::Id>,
    pub(crate) tray_hidden_os_window_rids: std::collections::HashSet<RuntimeWindowId>,
    pub(crate) quitting: bool,
}

impl Drop for BrowserShell {
    fn drop(&mut self) {
        self.system_tray = None;
        self.core.screenshot_pool().abort_and_wait();
    }
}

impl BrowserShell {
    fn ensure_iced_toolkit_profile(profile: ShellProfile) -> ShellProfile {
        if profile.toolkit_id == scry_runtime::DEFAULT_TOOLKIT_ID {
            profile.with_toolkit_id("iced")
        } else {
            profile
        }
    }

    pub fn run(
        profile: ShellProfile,
        build_router: impl Fn() -> ViewRouter + Send + Sync + 'static,
    ) -> iced::Result {
        let profile = Self::ensure_iced_toolkit_profile(profile);
        scry_runtime::init_shell_tracing(&profile, &["wgpu_hal=error"]);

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
            Ok(RuntimeCliOutcome::KeybindsExportPng {
                profile,
                output_path,
                width,
                plugin_filter,
                show_all_plugins,
                theme_override,
            }) => {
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
                    crate::theme::resolve_palette(preset.id(), None)
                } else {
                    let sh = settings.shell_settings();
                    crate::theme::resolve_palette(&sh.theme, sh.custom_colors.as_ref())
                };
                let subtitle = match (&plugin_filter, show_all_plugins) {
                    (Some(pid), false) => format!("Shell + Stream + {pid} — Effective Keybindings"),
                    _ => "All Plugins — Effective Keybindings".to_string(),
                };
                match crate::keybind_help::render_keybind_cheat_sheet_png(
                    "scry — Keyboard Shortcuts",
                    &subtitle,
                    &groups,
                    width as f32,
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
                let profile = *profile;
                if cli_proxy_override.is_none() && try_forward_for_profile(&profile, &ext_req) {
                    return Ok(());
                }
                let initial_req = (!ext_req.is_empty_default()).then_some(ext_req);
                let init_ui_font_pt = ShellSettings::load_from(&profile.shell_settings_path())
                    .map(|s| s.ui_font_size)
                    .unwrap_or(scry_core::DEFAULT_UI_FONT_SIZE_PT);
                iced::daemon(
                    move || {
                        BrowserShell::boot_daemon_with_proxy(
                            profile.clone(),
                            build_router(),
                            initial_req.clone(),
                            cli_proxy_override.clone(),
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

    /// Concise Iced desktop entry point for single-plugin standalone binaries (`scry-chan`, `scry-x`).
    pub fn run_standalone<P: crate::router::IntoRegisteredPlugin>(
        profile: ShellProfile,
        build_plugin: impl Fn() -> P + Send + Sync + 'static,
    ) -> iced::Result {
        Self::run(profile.with_toolkit_id("iced"), move || {
            ViewRouter::new().with_plugin(build_plugin())
        })
    }

    /// Constructs a single-plugin standalone [`BrowserShell`] registered with `plugin`.
    pub fn new_standalone<P: crate::router::IntoRegisteredPlugin>(
        profile: ShellProfile,
        plugin: P,
    ) -> (Self, Task<ShellMessage>) {
        Self::new(
            Self::ensure_iced_toolkit_profile(profile),
            ViewRouter::new().with_plugin(plugin),
        )
    }

    pub fn new(profile: ShellProfile, router: ViewRouter) -> (Self, Task<ShellMessage>) {
        Self::from_boot(profile, router, None, false, None)
    }

    pub fn new_private(profile: ShellProfile, router: ViewRouter) -> (Self, Task<ShellMessage>) {
        Self::from_boot(profile, router, None, true, None)
    }

    pub fn new_with_tree(
        profile: ShellProfile,
        router: ViewRouter,
        tab_tree: TabTree<PluginRoute>,
    ) -> (Self, Task<ShellMessage>) {
        Self::from_boot(profile, router, Some(tab_tree), false, None)
    }

    fn from_boot(
        profile: ShellProfile,
        router: ViewRouter,
        initial_tree: Option<TabTree<PluginRoute>>,
        private_window: bool,
        cli_proxy_override: Option<scry_core::ProxyPolicy>,
    ) -> (Self, Task<ShellMessage>) {
        Self::from_boot_with_options(
            profile,
            router,
            initial_tree,
            private_window,
            cli_proxy_override,
            false,
        )
    }

    fn from_boot_with_options(
        profile: ShellProfile,
        router: ViewRouter,
        initial_tree: Option<TabTree<PluginRoute>>,
        private_window: bool,
        cli_proxy_override: Option<scry_core::ProxyPolicy>,
        defer_wayland_os_windows: bool,
    ) -> (Self, Task<ShellMessage>) {
        let profile = Self::ensure_iced_toolkit_profile(profile);
        let (runtime, mut views, custom_containers) = router.into_parts();
        let mut boot = ShellBoot::new(profile, runtime)
            .with_capabilities(HostCapabilities::desktop().with_chrome_insets(5.0, 56.0))
            .with_custom_container_plugins(custom_containers)
            .with_cli_proxy_override(cli_proxy_override)
            .private(private_window);
        if let Some(tree) = initial_tree {
            boot = boot.with_initial_tree(tree);
        }
        let (core, boot_fx) = ShellCore::boot(boot);
        views.init_views(core.router(), core.settings());
        let settings_chrome = IcedSettingsChrome::from_controller(core.settings());
        let media_cache = MediaCache::from_store(core.media_store().clone());
        let open_multi_os_windows = core.workspace().len() > 1;

        let mut shell = Self {
            core,
            views,
            settings_chrome,
            last_quick_switcher_selection_rev: 0,
            last_quick_switcher_selected_idx: 0,
            quick_switcher_scroll_y: 0.0,
            last_open_tabs_search_selection_rev: 0,
            last_open_tabs_search_selected_idx: 0,
            open_tabs_search_scroll_y: 0.0,
            sidebar_scroll_viewports: HashMap::new(),
            window_ids: WindowIdBijection::default(),
            window_positions: HashMap::new(),
            window_scale_factors: HashMap::new(),
            primary_os_window_opened: false,
            last_applied_icon_variant: None,
            media_cache,
            panel_ui: HashMap::new(),
            pending_detached_panel_focus: HashMap::new(),
            panel_ui_dirty: false,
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
            last_scrolled_sidebar_tabs: HashMap::new(),
            current_modifiers: iced::keyboard::Modifiers::empty(),
            feed_ui: PluginTabStore::new(),
            archive_stream: VirtualStreamController::new(),
            empty_unified_feed: VirtualStreamController::new(),
            last_clipboard_content: None,
            captured_plugin_tasks: None,
            system_tray: None,
            tray_session_override: false,
            tray_spawn_failed: false,
            start_primary_window_hidden: false,
            tray_hide_closes_os_windows: scry_runtime::is_wayland_display(),
            tray_hidden_os_windows: std::collections::HashSet::new(),
            tray_hidden_os_window_rids: std::collections::HashSet::new(),
            quitting: false,
        };

        shell.sync_smooth_scrolling_prefs();
        let open_multi = open_multi_os_windows && !(defer_wayland_os_windows && shell.tray_hide_closes_os_windows);
        let boot_task = shell.apply_host_effects_with_policy(boot_fx, open_multi, false);
        (shell, boot_task)
    }

    pub fn boot_daemon(
        profile: ShellProfile,
        router: ViewRouter,
        initial_open: Option<ExternalOpenRequest>,
    ) -> (Self, Task<ShellMessage>) {
        Self::boot_daemon_with_proxy(profile, router, initial_open, None)
    }

    fn apply_start_minimized_boot(&mut self, start_minimized: bool) -> bool {
        if !start_minimized {
            return false;
        }
        self.tray_session_override = true;
        self.tray_spawn_failed = false;
        self.sync_system_tray();
        if self.system_tray.is_some() {
            self.start_primary_window_hidden = true;
            true
        } else {
            self.tray_session_override = false;
            tracing::warn!(
                "--start-minimized requested but system tray is unavailable; opening window normally"
            );
            false
        }
    }

    fn boot_initial_window_tasks(
        &mut self,
        init_task: Task<ShellMessage>,
        start_minimized: bool,
    ) -> Vec<Task<ShellMessage>> {
        let start_hidden = self.apply_start_minimized_boot(start_minimized);
        let mut tasks = vec![init_task];
        if start_hidden && self.tray_hide_closes_os_windows {
            self.start_primary_window_hidden = false;
            let primary_rid = self.core.workspace().primary_id();
            for &rid in self.core.workspace().window_ids() {
                if Some(rid) != primary_rid {
                    self.tray_hidden_os_window_rids.insert(rid);
                }
            }
            tasks.push(self.dispatch_core(ShellAction::HideToTray));
        } else {
            tasks.push(self.ensure_main_window_opened());
            if start_hidden {
                tasks.push(self.dispatch_core(ShellAction::HideToTray));
            }
        }
        tasks
    }

    pub fn boot_daemon_with_proxy(
        profile: ShellProfile,
        router: ViewRouter,
        initial_open: Option<ExternalOpenRequest>,
        cli_proxy_override: Option<scry_core::ProxyPolicy>,
    ) -> (Self, Task<ShellMessage>) {
        if let Some(ref req) = initial_open
            && req.private_window
        {
            return Self::boot_daemon_private_with_proxy(
                profile,
                router,
                initial_open,
                cli_proxy_override,
            );
        }
        let start_minimized = initial_open.as_ref().is_some_and(|r| r.start_minimized);
        let (mut shell, init_task) = Self::from_boot_with_options(
            profile,
            router,
            None,
            false,
            cli_proxy_override,
            start_minimized,
        );
        shell.set_progressive_media(true);
        let mut tasks = shell.boot_initial_window_tasks(init_task, start_minimized);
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
        Self::boot_daemon_private_with_proxy(profile, router, initial_open, None)
    }

    fn boot_daemon_private_with_proxy(
        profile: ShellProfile,
        router: ViewRouter,
        initial_open: Option<ExternalOpenRequest>,
        cli_proxy_override: Option<scry_core::ProxyPolicy>,
    ) -> (Self, Task<ShellMessage>) {
        let start_minimized = initial_open.as_ref().is_some_and(|r| r.start_minimized);
        let (mut shell, init_task) = Self::from_boot_with_options(
            profile,
            router,
            None,
            true,
            cli_proxy_override,
            start_minimized,
        );
        shell.set_progressive_media(true);
        let mut tasks = shell.boot_initial_window_tasks(init_task, start_minimized);
        if let Some(mut req) = initial_open
            && !req.urls.is_empty()
        {
            req.private_window = false;
            req.new_window = false;
            req.private_tab = true;
            tasks.push(shell.handle_external_open(req));
        }
        (shell, Task::batch(tasks))
    }

    // --- Public Accessors & Query Helpers ---

    pub fn shell_core(&self) -> &ShellCore {
        &self.core
    }

    pub fn shell_core_mut(&mut self) -> &mut ShellCore {
        &mut self.core
    }

    fn to_runtime_wid(&self, window_id: iced::window::Id) -> Option<RuntimeWindowId> {
        self.window_ids.to_runtime(window_id)
    }

    fn to_runtime_wid_opt(&self, window_id: Option<iced::window::Id>) -> Option<RuntimeWindowId> {
        window_id.and_then(|wid| self.to_runtime_wid(wid))
    }

    fn to_iced_wid(&self, runtime_id: RuntimeWindowId) -> Option<iced::window::Id> {
        self.window_ids.to_iced(runtime_id)
    }

    pub fn profile(&self) -> &ShellProfile {
        self.core.settings().profile()
    }

    pub fn capabilities(&self) -> HostCapabilities {
        self.core.capabilities()
    }

    pub fn set_capabilities(&mut self, capabilities: HostCapabilities) {
        self.flush_dirty_panel_ui_to_core();
        let fx = self.core.set_capabilities(capabilities);
        if !self.can_open_settings_window() {
            let _ = self
                .settings_chrome
                .close_window::<ShellMessage>(self.core.settings_mut());
        }
        if !self.can_detach_panels() {
            for st in self.panel_ui.values_mut() {
                st.is_detached = false;
                st.detached_window_id = None;
            }
        }
        let _ = self.apply_host_effects(fx);
    }

    pub fn with_capabilities(mut self, capabilities: HostCapabilities) -> Self {
        self.set_capabilities(capabilities);
        self
    }

    fn can_open_settings_window(&self) -> bool {
        let caps = self.core.capabilities();
        caps.multi_window && caps.detached_auxiliary_windows
    }

    fn can_detach_panels(&self) -> bool {
        let caps = self.core.capabilities();
        caps.multi_window && caps.detached_auxiliary_windows
    }

    pub fn shell_settings(&self) -> &ShellSettings {
        self.core.settings()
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
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let views = &mut self.views;
        let out = self.core.apply_settings_with(|settings, runtime| {
            let mut vr = ViewRouterMut { runtime, views };
            f(settings, &mut vr)
        });
        let fx = self.core.apply_settings_outcome(out);
        self.apply_host_effects(fx)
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

    pub fn workspace(&self) -> &ShellWorkspace {
        self.core.workspace()
    }

    pub fn focused_window(&self) -> Option<&WorkspaceWindow<PluginRoute>> {
        self.core.workspace().focused_window()
    }

    pub fn chrome(&self, window_id: iced::window::Id) -> Option<&WindowChrome> {
        let rid = self.to_runtime_wid(window_id)?;
        self.core
            .workspace()
            .contains_window(rid)
            .then(|| self.core.window_chrome(rid))
    }

    pub fn focused_chrome(&self) -> Option<&WindowChrome> {
        let wid = self.core.workspace().focused_id()?;
        Some(self.core.window_chrome(wid))
    }

    pub fn focused_tree(&self) -> Option<&TabTree<PluginRoute>> {
        self.core.workspace().focused_window().map(|w| w.tab_tree())
    }

    pub fn focused_window_id(&self) -> Option<iced::window::Id> {
        self.core
            .workspace()
            .focused_id()
            .and_then(|rid| self.to_iced_wid(rid))
    }

    pub fn primary_window_id(&self) -> Option<iced::window::Id> {
        self.core
            .workspace()
            .primary_id()
            .and_then(|rid| self.to_iced_wid(rid))
    }

    pub fn window(&self, id: iced::window::Id) -> Option<&WorkspaceWindow<PluginRoute>> {
        self.to_runtime_wid(id)
            .and_then(|rid| self.core.workspace().window(rid))
    }

    pub fn window_ids(&self) -> &[iced::window::Id] {
        self.window_ids.ordered_iced_ids()
    }

    pub fn window_scale_factor(&self, window_id: iced::window::Id) -> f32 {
        self.window_scale_factors
            .get(&window_id)
            .copied()
            .unwrap_or(1.0)
    }

    pub fn ui_scale(&self) -> f32 {
        scry_core::normalize_ui_scale(self.core.settings().shell_settings().ui_scale)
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

    pub fn modify_focused_tab(
        &mut self,
        op: TabModifyOp<PluginRoute>,
    ) -> (Option<TabId>, Task<ShellMessage>) {
        let Some(wid) = self.core.workspace().focused_id() else {
            return (None, Task::none());
        };
        let ws_fx = self.core.workspace_mut().modify_tab(wid, op);
        let affected = ws_fx.affected_tab;
        let task = self.commit(ws_fx);
        (affected, task)
    }

    pub fn set_focused_sidebar_visible(&mut self, visible: bool) -> Task<ShellMessage> {
        let Some(wid) = self.core.workspace().focused_id() else {
            return Task::none();
        };
        self.dispatch_core(ShellAction::SetSidebarVisible {
            window_id: wid,
            visible,
        })
    }

    pub fn active_url_input(&self) -> &str {
        self.focused_chrome()
            .map(|c| c.sidebar_url_input.as_str())
            .unwrap_or("")
    }

    pub fn is_sidebar_visible(&self) -> bool {
        self.core
            .workspace()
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
        self.core.settings().is_window_open()
    }

    pub fn settings_window_id(&self) -> Option<iced::window::Id> {
        self.settings_chrome.window_id
    }

    pub fn settings_window_section(&self) -> &str {
        self.core.settings().window_section()
    }

    pub fn settings_status(&self) -> Option<&SettingsStatus> {
        self.core.settings().status()
    }

    pub fn pending_settings_reset(&self) -> Option<&PendingSettingsReset> {
        self.core.settings().pending_reset()
    }

    pub fn fallback_browser_draft(&self) -> String {
        self.core.settings().fallback_browser_draft().to_string()
    }

    pub fn opened_profile_folders(&self) -> &[PathBuf] {
        self.core.settings().opened_folders()
    }

    pub fn external_urls_launched(&self) -> &[String] {
        self.core.settings().external_urls_launched()
    }

    pub fn last_clipboard_content(&self) -> Option<&iced::clipboard::Content> {
        self.last_clipboard_content.as_ref()
    }

    pub fn set_sandbox_clipboard_text(&mut self, text: impl Into<String>) {
        let s = text.into();
        self.core
            .set_sandbox_clipboard(Some(ClipboardPayload::Text(s.clone())));
        self.last_clipboard_content = Some(iced::clipboard::Content::Text(s));
    }

    fn resolve_cached_clipboard_read(&self, kind: ClipboardReadKind) -> Option<ClipboardReadData> {
        let core_data = self.core.read_internal_clipboard(kind);
        if core_data.text.is_some()
            || core_data.image_png.is_some()
            || !core_data.files.is_empty()
        {
            return Some(core_data);
        }
        let content = self.last_clipboard_content.as_ref()?;
        if kind == ClipboardReadKind::Text
            && matches!(content, iced::clipboard::Content::Image(_))
        {
            return None;
        }
        if kind == ClipboardReadKind::Image
            && !matches!(content, iced::clipboard::Content::Image(_))
        {
            return None;
        }
        if kind == ClipboardReadKind::Files
            && !matches!(content, iced::clipboard::Content::Files(_))
        {
            return None;
        }
        let data = clipboard_content_to_read_data(content);
        match kind {
            ClipboardReadKind::Text => data.text.is_some().then_some(data),
            ClipboardReadKind::Image => data.image_png.is_some().then_some(data),
            ClipboardReadKind::Files => (!data.files.is_empty()).then_some(data),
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

    pub fn set_progressive_media(&mut self, enabled: bool) {
        self.media_cache.set_progressive_async(enabled);
    }


    pub fn plugin_header_context(&self, plugin_id: &str) -> PluginHeaderContext<'_> {
        let active_route = self
            .focused_tree()
            .and_then(|t| t.get_active_tab())
            .and_then(|n| n.kind.as_view())
            .filter(|r| r.plugin_id == plugin_id);
        PluginHeaderContext::new(self.core.router().open_panels_for(plugin_id), active_route)
    }

    pub fn search_state(&self, tab_id: TabId) -> Option<&TabSearchState> {
        self.core.search_state(tab_id)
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
        self.core.settings().compiled_keybinds()
    }

    pub fn compiled_stream_keybinds(&self) -> &CompiledPluginKeybinds {
        self.core.settings().compiled_stream_keybinds()
    }

    pub fn current_modifiers(&self) -> iced::keyboard::Modifiers {
        self.current_modifiers
    }

    pub fn plugin<P: 'static>(&self, plugin_id: &str) -> Option<&P> {
        self.core.router().plugin::<P>(plugin_id)
    }

    pub fn plugin_mut<P: 'static>(&mut self, plugin_id: &str) -> Option<&mut P> {
        self.core.router_mut().plugin_mut::<P>(plugin_id)
    }

    pub fn plugin_view<V: 'static>(&self, plugin_id: &str) -> Option<&V> {
        self.views.plugin_view::<V>(plugin_id)
    }

    pub fn plugin_view_mut<V: 'static>(&mut self, plugin_id: &str) -> Option<&mut V> {
        self.views.plugin_view_mut::<V>(plugin_id)
    }

    pub fn plugin_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<&PluginTabStore<P::TabState>> {
        self.core.router().plugin_tabs::<P>(plugin_id)
    }

    pub fn plugin_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<&mut PluginTabStore<P::TabState>> {
        self.core.router_mut().plugin_tabs_mut::<P>(plugin_id)
    }

    pub fn plugin_with_tabs<P: RegisteredPluginTypes>(
        &self,
        plugin_id: &str,
    ) -> Option<(&P, &PluginTabStore<P::TabState>)> {
        self.core.router().plugin_with_tabs::<P>(plugin_id)
    }

    pub fn plugin_with_tabs_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<(&mut P, &mut PluginTabStore<P::TabState>)> {
        self.core.router_mut().plugin_with_tabs_mut::<P>(plugin_id)
    }

    pub fn plugin_with_tabs_and_workspace_mut<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
    ) -> Option<(&mut P, &mut PluginTabStore<P::TabState>, &ShellWorkspace)> {
        let (router, workspace) = self.core.router_mut_and_workspace();
        let (plugin, tabs) = router.plugin_with_tabs_mut::<P>(plugin_id)?;
        Some((plugin, tabs, workspace))
    }

    pub fn send_plugin_message<P: RegisteredPluginTypes>(
        &mut self,
        plugin_id: &str,
        msg: P::Message,
    ) -> Task<ShellMessage> {
        self.update(ShellMessage::Plugin(RouterMessage::new(plugin_id, msg)))
    }

    pub fn enable_headless_task_capture(&mut self) {
        if self.captured_plugin_tasks.is_none() {
            self.captured_plugin_tasks = Some(Vec::new());
        }
    }

    pub fn has_pending_plugin_tasks(&self) -> bool {
        self.captured_plugin_tasks
            .as_ref()
            .is_some_and(|q| q.iter().any(|t| !t.is_empty()))
    }

    pub fn clear_pending_plugin_tasks(&mut self) {
        if let Some(ref mut q) = self.captured_plugin_tasks {
            q.clear();
        }
    }

    pub fn take_pending_plugin_tasks(&mut self) -> Vec<scry_runtime::PluginTask<RouterMessage>> {
        self.captured_plugin_tasks
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub async fn settle_plugin_tasks_async(&mut self) {
        for _ in 0..64 {
            let batch = self.take_pending_plugin_tasks();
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

    pub fn settle_plugin_tasks(&mut self) {
        static HEADLESS_RT: std::sync::OnceLock<Option<tokio::runtime::Runtime>> =
            std::sync::OnceLock::new();
        let rt_opt = HEADLESS_RT
            .get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .thread_name("scry-iced-headless-task")
                    .build()
                    .ok()
            })
            .as_ref();

        for _ in 0..64 {
            let batch = self.take_pending_plugin_tasks();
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

    pub fn pending_screenshot_count(&self) -> usize {
        self.core.screenshot_pool().pending_count()
    }

    pub fn stage_next_save_screenshot_path(&mut self, path: Option<std::path::PathBuf>) {
        self.core.stage_next_save_screenshot_path(path);
    }

    pub fn wait_for_pending_screenshots(&mut self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let now = std::time::Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            if !self.core.screenshot_pool().wait_idle(remaining) {
                for reply in self.core.screenshot_pool().drain_ready::<RouterMessage>() {
                    let _ = self.update(ShellMessage::Plugin(reply));
                }
                return false;
            }
            for reply in self.core.screenshot_pool().drain_ready::<RouterMessage>() {
                let _ = self.update(ShellMessage::Plugin(reply));
            }
            if self.core.screenshot_pool().pending_count() == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
        }
    }

    pub fn perform_plugin_settings_text_area_action(
        &mut self,
        plugin_id: &str,
        area_id: &str,
        action: iced::widget::text_editor::Action,
    ) -> Task<ShellMessage> {
        if let Some(ev) = self.views.build_settings_text_area_event(
            self.core.router(),
            plugin_id,
            area_id,
            action,
        ) {
            self.update(ShellMessage::Plugin(ev))
        } else {
            Task::none()
        }
    }

    pub fn trigger_plugin_settings_path_browse(
        &mut self,
        plugin_id: &str,
        section_id: &str,
        label: &str,
    ) -> Task<ShellMessage> {
        if let Some(ev) = self.views.build_settings_path_browse_event(
            self.core.router(),
            plugin_id,
            section_id,
            label,
        ) {
            self.update(ShellMessage::Plugin(ev))
        } else {
            Task::none()
        }
    }

    pub fn save_shell_settings(&self) {
        self.core.settings().persist_shell_settings();
    }

    pub fn persist_session(&self) {
        if let Some(json) = self.core.workspace().to_session_json() {
            self.core.settings().persist_session_json(&json);
        }
    }

    fn default_window_geometry(&self) -> WindowGeometry {
        WindowGeometry {
            width: self.core.settings().window_width.max(480.0),
            height: self.core.settings().window_height.max(360.0),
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
    }

    pub fn ensure_main_window_opened(&mut self) -> Task<ShellMessage> {
        if self.primary_os_window_opened {
            return Task::none();
        }
        let geom = self
            .core
            .workspace()
            .primary_id()
            .and_then(|id| self.core.workspace().window(id))
            .map(|win| WindowGeometry {
                width: win.geometry.width.max(480.0),
                height: win.geometry.height.max(360.0),
                sidebar_visible: win.geometry.sidebar_visible,
            })
            .unwrap_or_else(|| self.default_window_geometry());
        let icon_variant = self.app_icon_variant();
        let visible = !std::mem::take(&mut self.start_primary_window_hidden);
        let (main_id, open_task) = iced::window::open(Self::window_settings(
            &self.core.settings().profile().app_id,
            geom.width,
            geom.height,
            iced::window::Position::Centered,
            icon_variant,
            visible,
        ));
        if let Some(primary_rid) = self.core.workspace().primary_id() {
            self.window_ids.sync_from_workspace(self.core.workspace());
            self.bind_os_window_id(primary_rid, main_id);
        } else {
            let mut tree = TabTree::new();
            tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            let primary_rid = RuntimeWindowId::unique();
            let _ = self
                .core
                .workspace_mut()
                .open_window(primary_rid, tree, geom, true);
            self.window_ids.sync_from_workspace(self.core.workspace());
            self.bind_os_window_id(primary_rid, main_id);
        }
        self.primary_os_window_opened = true;
        self.last_applied_icon_variant = Some(icon_variant);
        open_task.map(ShellMessage::MainWindowOpened)
    }

    pub(super) fn app_icon_variant(&self) -> scry_core::AppIconVariant {
        self.core.settings().shell_settings().app_icon_variant()
    }

    fn system_tray_snapshot(&self) -> scry_runtime::SystemTraySnapshot {
        let profile = self.core.settings().profile();
        scry_runtime::SystemTraySnapshot {
            app_id: profile.app_id.clone(),
            app_name: profile.app_name.clone(),
            tooltip: self.core.tray_tooltip_summary(),
            is_hidden: self.core.is_hidden_in_tray(),
            icon_variant: self.app_icon_variant(),
        }
    }

    fn sync_system_tray(&mut self) {
        if self.quitting {
            self.system_tray = None;
            self.tray_spawn_failed = false;
            return;
        }
        let desired = self.tray_session_override
            || self.core.settings().shell_settings().tray_icon_enabled;
        if desired {
            let snapshot = self.system_tray_snapshot();
            if let Some(ref mut tray) = self.system_tray {
                tray.update(snapshot);
            } else if !self.tray_spawn_failed {
                let is_sandboxed = self.core.settings().profile().is_sandboxed;
                self.system_tray = scry_runtime::SystemTrayHandle::try_spawn_with_waker(
                    is_sandboxed,
                    snapshot,
                    None,
                );
                if self.system_tray.is_none() {
                    self.tray_spawn_failed = true;
                    self.tray_session_override = false;
                }
            }
        } else {
            self.system_tray = None;
            self.tray_spawn_failed = false;
        }
    }

    fn all_open_os_window_ids(&self) -> Vec<iced::window::Id> {
        let mut ids: Vec<iced::window::Id> = self.window_ids.ordered_iced_ids().to_vec();
        if let Some(settings_wid) = self.settings_chrome.window_id {
            ids.push(settings_wid);
        }
        for st in self.panel_ui.values() {
            if let Some(panel_wid) = st.detached_window_id {
                ids.push(panel_wid);
            }
        }
        ids
    }

    fn sync_window_icons(&mut self, tasks: &mut Vec<Task<ShellMessage>>) {
        if !self.primary_os_window_opened {
            return;
        }
        let variant = self.app_icon_variant();
        if self.last_applied_icon_variant == Some(variant) {
            return;
        }
        self.last_applied_icon_variant = Some(variant);
        let Some(icon) = crate::icons::app_window_icon(variant) else {
            return;
        };
        for &wid in self.window_ids.ordered_iced_ids() {
            tasks.push(iced::window::set_icon(wid, icon.clone()));
        }
        if let Some(settings_wid) = self.settings_chrome.window_id {
            tasks.push(iced::window::set_icon(settings_wid, icon.clone()));
        }
        for st in self.panel_ui.values() {
            if let Some(panel_wid) = st.detached_window_id {
                tasks.push(iced::window::set_icon(panel_wid, icon.clone()));
            }
        }
    }

    fn window_settings(
        #[allow(unused_variables)] app_id: &str,
        width: f32,
        height: f32,
        position: iced::window::Position,
        icon_variant: scry_core::AppIconVariant,
        visible: bool,
    ) -> iced::window::Settings {
        iced::window::Settings {
            size: iced::Size::new(width, height),
            position,
            visible,
            exit_on_close_request: false,
            icon: crate::icons::app_window_icon(icon_variant),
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
            .is_some_and(|rid| self.core.workspace().contains_window(rid))
    }

    pub fn tab_tree_for_window(&self, window_id: iced::window::Id) -> Option<&TabTree<PluginRoute>> {
        self.window(window_id).map(|w| w.tab_tree())
    }

    pub fn window_owning_tab(&self, id: TabId) -> Option<iced::window::Id> {
        self.core
            .workspace()
            .window_containing_tab(id)
            .and_then(|rid| self.to_iced_wid(rid))
    }

    pub fn can_move_tab_to_new_window_any_window(&self, id: TabId) -> bool {
        let Some(wid) = self.core.workspace().window_containing_tab(id) else {
            return false;
        };
        self.core
            .workspace()
            .window(wid)
            .is_some_and(|w| w.tab_tree().can_move_to_new_window(id))
    }

    pub fn window_geometry(
        &self,
        window_id: iced::window::Id,
    ) -> Option<(bool, f32, f32, Option<iced::Point>)> {
        let rid = self.to_runtime_wid(window_id)?;
        self.core.workspace().window(rid).map(|w| {
            let pos = self.window_positions.get(&rid).copied();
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

    pub fn focus_app_window(&mut self, target_window_id: iced::window::Id) -> bool {
        let Some(rid) = self.to_runtime_wid(target_window_id) else {
            return false;
        };
        if !self.core.workspace().contains_window(rid) {
            return false;
        }
        let _ = self.dispatch_core(ShellAction::FocusWindow(rid));
        true
    }

    pub fn sync_plugins_open_panels(&mut self) {
        self.flush_dirty_panel_ui_to_core();
    }

    pub fn has_any_open_private_window(&self) -> bool {
        self.core.workspace().has_any_open_private_window()
    }

    pub fn has_any_live_private_context(&self) -> bool {
        self.core.workspace().has_any_private_context()
    }

    // --- ShellCore Dispatch & HostEffects Execution ---


    pub(crate) fn dispatch_core(&mut self, action: ShellAction) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let fx = self.core.dispatch(action);
        self.apply_host_effects(fx)
    }

    pub(crate) fn commit(
        &mut self,
        ws_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let fx = self.core.commit_workspace(ws_fx);
        self.apply_host_effects(fx)
    }

    fn apply_host_effects(&mut self, fx: HostEffects) -> Task<ShellMessage> {
        self.apply_host_effects_with_policy(fx, true, true)
    }

    fn apply_host_effects_with_policy(
        &mut self,
        fx: HostEffects,
        open_os_windows: bool,
        emit_os_window_close: bool,
    ) -> Task<ShellMessage> {
        let mut tasks: Vec<Task<ShellMessage>> = Vec::new();

        self.sync_smooth_scrolling_prefs();
        self.settings_chrome.sync_palettes(self.core.settings());
        self.settings_chrome
            .sync_text_areas(self.core.settings(), Some(self.core.router()));

        let focused_iid = self.focused_window_id();
        let window_ids = &self.window_ids;
        let mut sync_modal_scroll = |is_open: bool,
                                     window_id: Option<scry_runtime::RuntimeWindowId>,
                                     item_count: usize,
                                     selected_idx: usize,
                                     selection_rev: u64,
                                     last_rev: &mut u64,
                                     last_idx: &mut usize,
                                     scroll_id_fn: fn(Option<iced::window::Id>) -> iced::widget::Id,
                                     row_id_fn: fn(Option<iced::window::Id>, usize) -> iced::widget::Id| {
            if is_open && selection_rev != *last_rev {
                *last_rev = selection_rev;
                if item_count > 0 {
                    let iid = window_id
                        .and_then(|rwid| window_ids.to_iced(rwid))
                        .or(focused_iid);
                    let sel_idx = selected_idx.min(item_count - 1);
                    let is_down = sel_idx >= *last_idx;
                    *last_idx = sel_idx;
                    tasks.push(crate::scroll_ops::scroll_into_view(
                        scroll_id_fn(iid),
                        row_id_fn(iid, sel_idx),
                        scry_core::ScrollAlignmentMode::FocusStep { is_down },
                    ));
                }
            }
        };

        let qs = self.core.quick_switcher();
        if !qs.is_open {
            self.quick_switcher_scroll_y = 0.0;
        }
        sync_modal_scroll(
            qs.is_open,
            qs.window_id,
            qs.items.len(),
            qs.selected_idx,
            qs.selection_rev,
            &mut self.last_quick_switcher_selection_rev,
            &mut self.last_quick_switcher_selected_idx,
            quick_switcher_scroll_id,
            quick_switcher_row_id,
        );

        let ots = self.core.open_tabs_search();
        if !ots.is_open {
            self.open_tabs_search_scroll_y = 0.0;
        }
        sync_modal_scroll(
            ots.is_open,
            ots.window_id,
            ots.hits.len(),
            ots.selected_idx,
            ots.selection_rev,
            &mut self.last_open_tabs_search_selection_rev,
            &mut self.last_open_tabs_search_selected_idx,
            open_tabs_search_scroll_id,
            open_tabs_search_row_id,
        );

        // 1. Closed OS browser windows
        for wid in &fx.closed_windows {
            self.window_positions.remove(wid);
            self.last_scrolled_sidebar_tabs.remove(wid);
            self.sidebar_scroll_viewports.remove(wid);
            if let Some(iid) = self.window_ids.to_iced(*wid) {
                self.window_scale_factors.remove(&iid);
                if emit_os_window_close {
                    tasks.push(iced::window::close(iid));
                }
            }
        }
        self.window_ids.sync_from_workspace(self.core.workspace());

        // 2. Newly opened OS browser windows
        if !fx.opened_windows.is_empty() && open_os_windows {
            if self.tray_hide_closes_os_windows && self.core.is_hidden_in_tray() {
                for &(rid, _) in &fx.opened_windows {
                    if self.primary_os_window_opened || Some(rid) != self.core.workspace().primary_id()
                    {
                        self.tray_hidden_os_window_rids.insert(rid);
                    }
                }
            } else {
                let was_primary_opened = self.primary_os_window_opened;
                let main_task = self.ensure_main_window_opened();
                tasks.push(main_task);

                for (idx, (rid, geom)) in fx.opened_windows.iter().copied().enumerate() {
                    if !was_primary_opened
                        && idx == 0
                        && Some(rid) == self.core.workspace().primary_id()
                    {
                        continue;
                    }
                    let w = geom.width.max(480.0);
                    let h = geom.height.max(360.0);
                    let icon_variant = self.app_icon_variant();
                    let (real_wid, open_task) = iced::window::open(Self::window_settings(
                        &self.core.settings().profile().app_id,
                        w,
                        h,
                        iced::window::Position::Default,
                        icon_variant,
                        !self.core.is_hidden_in_tray(),
                    ));
                    self.bind_os_window_id(rid, real_wid);
                    tasks.push(open_task.map(ShellMessage::AppWindowOpened));
                }
            }
        }

        if let Some(dragged) = self.dragged_tab
            && !self.core.workspace().all_live_tab_ids().contains(&dragged)
        {
            self.cancel_drag_state();
        }

        if let Some(blink_tid) = fx.matched_existing_tab {
            self.tab_blink = Some(TabBlinkState {
                tab_id: blink_tid,
                start_time: std::time::Instant::now(),
            });
        }

        // Scroll tree sidebar to keep newly selected or re-focused active tab visible
        let smooth_kb_sidebar = self.core.settings().smooth_keyboard_scrolling;
        for rid in self.core.workspace().window_ids().to_vec() {
            if let Some(win) = self.core.workspace().window(rid) {
                if let Some(active_tid) = win.active_tab_id() {
                    let prev_tid = self.last_scrolled_sidebar_tabs.insert(rid, active_tid);
                    let force_reveal = fx.matched_existing_tab == Some(active_tid);
                    if prev_tid != Some(active_tid) {
                        if let Some(saved_y) =
                            self.core.unified_feed_stream(active_tid).map(|s| s.scroll_y)
                            && saved_y.is_finite()
                            && saved_y >= 0.0
                        {
                            let y = saved_y.max(0.0);
                            if let Some(ctrl) = self.feed_ui.get_mut(active_tid) {
                                ctrl.stream.scroll_y = y;
                                if y > 0.0 {
                                    ctrl.stream.suppress_next_scroll_focus_clamp = true;
                                }
                            }
                            tasks.push(iced::widget::operation::scrollable::scroll_to(
                                unified_feed_scroller_id(active_tid),
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: None,
                                    y: Some(y),
                                },
                                crate::scroll_ops::scroll_animation(false),
                            ));
                        } else if win.active_tab().is_some_and(|n| {
                            matches!(&n.kind, scry_core::ShellTabKind::View(r) if r.is_archive())
                        }) {
                            let y = self.archive_stream.stream.scroll_y.max(0.0);
                            if y > 0.0 {
                                self.archive_stream.stream.suppress_next_scroll_focus_clamp = true;
                            }
                            tasks.push(iced::widget::operation::scrollable::scroll_to(
                                crate::archive_explorer::archive_explorer_scroller_id(),
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: None,
                                    y: Some(y),
                                },
                                crate::scroll_ops::scroll_animation(false),
                            ));
                        } else if win
                            .active_tab()
                            .is_some_and(|n| matches!(n.kind, scry_core::ShellTabKind::Container))
                        {
                            let y = self.core.folder_overview_scroll(active_tid).max(0.0);
                            tasks.push(iced::widget::operation::scrollable::scroll_to(
                                crate::default_views::folder_overview_scroller_id(active_tid),
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: None,
                                    y: Some(y),
                                },
                                crate::scroll_ops::scroll_animation(false),
                            ));
                        }
                    }
                    if win.geometry.sidebar_visible && (prev_tid != Some(active_tid) || force_reveal)
                    {
                        let iced_wid = self.to_iced_wid(rid);
                        tasks.push(crate::scroll_ops::scroll_into_view_with_inset_animated(
                            sidebar_tabs_scrollable_id(iced_wid),
                            sidebar_tab_row_id(iced_wid, active_tid),
                            crate::scroll_ops::ScrollAlignmentMode::CollapsedCard,
                            0.0,
                            smooth_kb_sidebar,
                        ));
                    }
                } else {
                    self.last_scrolled_sidebar_tabs.remove(&rid);
                }
            }
        }

        // 3. SettingsWindow open / close
        if let Some(ref sec) = fx.open_settings_window {
            tasks.push(self.settings_chrome.open_window(
                self.core.settings_mut(),
                Some(sec),
                ShellMessage::SettingsWindowOpened,
            ));
        }
        if fx.close_settings_window {
            tasks.push(self.settings_chrome.close_window(self.core.settings_mut()));
        }

        // 4. Purged private media & clipboard cache cleanup
        if !fx.purged_private_media_keys.is_empty() {
            self.media_cache
                .purge_private_keys(&fx.purged_private_media_keys);
            self.last_clipboard_content = None;
        }
        if self.core.sandbox_clipboard().is_none()
            && fx.view_events.iter().any(|s| {
                matches!(
                    s,
                    scry_runtime::ViewLifecycleStep::PurgeAllPrivate
                        | scry_runtime::ViewLifecycleStep::TabStashed {
                            is_private: true,
                            ..
                        }
                )
            })
        {
            self.last_clipboard_content = None;
        }

        // 5. View lifecycle steps & view scroll tasks (disjoint borrow of `self.views` + `self.core`)
        {
            let shell_settings_clone = self.core.settings().shell_settings().clone();
            let (runtime, workspace) = self.core.router_mut_and_workspace();
            for step in &fx.view_events {
                let view_task = self.views.apply_view_lifecycle(
                    step,
                    runtime,
                    workspace,
                    &mut self.media_cache,
                    &shell_settings_clone,
                );
                tasks.push(view_task.map(ShellMessage::Plugin));
            }
        }

        // 6. Sync DockablePanel UI & UnifiedFeed UI stores with ShellCore
        if fx
            .view_events
            .iter()
            .any(|s| matches!(s, scry_runtime::ViewLifecycleStep::PurgeAllPrivate))
        {
            self.feed_ui.purge_all_private();
        }
        if !fx.purged_private_media_keys.is_empty() {
            self.media_cache
                .purge_private_keys(&fx.purged_private_media_keys);
        }
        self.media_cache.sync_evictions();
        tasks.push(self.sync_panel_ui_from_core(&fx.opened_auxiliary_panels));
        self.sync_feed_ui_from_core();
        self.sync_window_icons(&mut tasks);

        for (cid, op) in fx.unified_feed_scroll_ops {
            tasks.push(self.execute_unified_feed_scroll_op(cid, op));
        }

        self.archive_stream
            .set_scroll_prefs(self.core.settings().scroll_prefs());
        self.archive_stream.stream.focused_idx = self.core.archive_explorer().focused_idx();
        for op in fx.archive_scroll_ops {
            tasks.push(self.execute_archive_scroll_op(op));
        }
        let archive_load_fx = self.core.ensure_archive_explorer_loaded();
        if !archive_load_fx.shell_tasks.is_empty() {
            tasks.push(self.apply_host_effects(archive_load_fx));
        }

        // 7. Focus requests
        for freq in fx.focus_requests {
            match freq {
                ShellFocusRequest::SidebarUrlInput(rid) => {
                    tasks.push(focus_and_select_all(sidebar_url_input_id(
                        self.to_iced_wid(rid),
                    )));
                }
                ShellFocusRequest::BottomSearchInput(rid) => {
                    let iid = self.to_iced_wid(rid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(bottom_search_input_id(iid)));
                }
                ShellFocusRequest::QuickSwitcherInput(rwid) => {
                    let iid = self.to_iced_wid(rwid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(quick_switcher_input_id(iid)));
                }
                ShellFocusRequest::OpenTabsSearchInput(rwid) => {
                    let iid = self.to_iced_wid(rwid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(open_tabs_search_input_id(iid)));
                }
                ShellFocusRequest::KeybindHelpInput(rwid) => {
                    let iid = self.to_iced_wid(rwid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(keybind_help_input_id(iid)));
                }
                ShellFocusRequest::SettingsSearchInput { is_window } => {
                    tasks.push(focus_and_select_all(
                        crate::settings_view::settings_search_input_id(is_window),
                    ));
                }
                ShellFocusRequest::ArchiveSearchInput => {
                    tasks.push(focus_and_select_all(
                        crate::archive_explorer::archive_search_input_id(),
                    ));
                }
                ShellFocusRequest::TabRenameInput(rid) => {
                    tasks.push(focus_and_select_all(tab_rename_input_id(
                        self.to_iced_wid(rid),
                    )));
                }
                ShellFocusRequest::FilterPostsInput(tid) => {
                    tasks.push(focus_and_select_all(crate::toolbar::filter_posts_input_id(
                        Some(tid),
                    )));
                }
                ShellFocusRequest::PluginInput {
                    plugin_id,
                    role,
                    select_all,
                } => {
                    if let Some(wid) = self.views.resolve_plugin_input_id(&plugin_id, &role) {
                        let active_tab = self
                            .core
                            .workspace()
                            .focused_id()
                            .and_then(|wid| self.core.workspace().window(wid))
                            .and_then(|w| w.active_tab_id());
                        let mut target_det_win: Option<iced::window::Id> = None;
                        for (pid, st) in &self.panel_ui {
                            if pid.plugin_id == plugin_id
                                && st.is_open
                                && let Some(det_win) = st.detached_window_id
                            {
                                let matches_active = active_tab.is_some()
                                    && (pid.tab_id == active_tab
                                        || st.pinned_tab_id == active_tab);
                                if matches_active || (target_det_win.is_none() && pid.tab_id.is_none())
                                {
                                    target_det_win = Some(det_win);
                                }
                            }
                        }
                        if let Some(det_win) = target_det_win {
                            self.pending_detached_panel_focus
                                .insert(det_win, (wid.clone(), select_all));
                            tasks.push(iced::window::gain_focus(det_win));
                        }
                        tasks.push(if select_all {
                            focus_and_select_all(wid)
                        } else {
                            iced::widget::operation::focus(wid)
                        });
                    }
                }
                ShellFocusRequest::Cycle { reverse } => {
                    tasks.push(if reverse {
                        iced::widget::operation::focus_previous()
                    } else {
                        iced::widget::operation::focus_next()
                    });
                }
                ShellFocusRequest::Unfocus => {
                    tasks.push(iced::advanced::widget::operate(
                        iced::advanced::widget::operation::focusable::unfocus(),
                    ));
                }
            }
        }

        // 8. Clipboard writes & reads
        if let Some(rwid) = fx.export_keybind_cheat_sheet_png {
            let iid = self.to_iced_wid(rwid);
            let groups = self.core.keybind_help().groups.clone();
            let subtitle = match (
                &self.core.keybind_help().active_plugin_label,
                self.core.keybind_help().show_all_plugins,
            ) {
                (_, true) => "All Plugins — Live Effective Keybindings".to_string(),
                (Some(lbl), false) => format!("Shell + Stream + {lbl} — Live Effective Keybindings"),
                (None, false) => "Shell + Stream — Live Effective Keybindings".to_string(),
            };
            let out_path = self
                .core
                .settings()
                .profile()
                .data_dir
                .join("screenshots")
                .join("scry-keybinds.png");
            let palette = self.global_palette();
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let rendered = crate::keybind_help::render_keybind_cheat_sheet_png(
                            "scry — Keyboard Shortcuts",
                            &subtitle,
                            &groups,
                            1480.0,
                            palette,
                        )?;
                        scry_runtime::verified_io::write_atomic_0600(&out_path, &rendered.png_bytes)
                            .map_err(|e| e.to_string())?;
                        Ok::<PathBuf, String>(out_path)
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                },
                move |res| {
                    ShellMessage::KeybindHelp(
                        iid,
                        scry_runtime::KeybindCheatSheetAction::ExportPngCompleted(res),
                    )
                },
            ));
        }

        let is_sandboxed = self.core.settings().profile().is_sandboxed;
        if fx.clear_private_clipboard {
            self.last_clipboard_content = None;
            if !is_sandboxed {
                tasks.push(iced::clipboard::write(iced::clipboard::Content::Text(String::new())).discard());
            }
        }
        for payload in fx.clipboard_writes {
            if let Some(clip) = clipboard_payload_to_iced(payload) {
                self.last_clipboard_content = Some(clip.clone());
                if !is_sandboxed {
                    tasks.push(iced::clipboard::write(clip).discard());
                }
            }
        }
        if self.last_clipboard_content.is_none()
            && !self.core.capabilities().image_clipboard
            && let Some(internal_clip) = self.core.sandbox_clipboard().cloned()
            && !matches!(internal_clip, ClipboardPayload::Text(_))
            && let Some(clip) = clipboard_payload_to_iced(internal_clip)
        {
            self.last_clipboard_content = Some(clip);
        }

        // 8–10. Clipboard reads, file dialogs, settings pickers, and offscreen screenshots
        // via `scry-runtime`'s shared `HostEffectExecutor`
        tasks.push(self.execute_runtime_effect_batch(scry_runtime::RuntimeEffectBatch {
            clipboard_reads: fx.clipboard_reads,
            settings_clipboard_reads: fx.settings_clipboard_reads,
            file_dialogs: fx.file_dialogs,
            settings_pickers: fx.settings_pickers,
            screenshot_requests: fx.screenshot_requests,
        }));

        // 11. Async plugin & settings tasks
        if !fx.plugin_tasks.is_empty() {
            if let Some(ref mut captured) = self.captured_plugin_tasks {
                captured.push(fx.plugin_tasks);
            } else {
                tasks.push(plugin_task_to_iced(fx.plugin_tasks).map(ShellMessage::Plugin));
            }
        }
        for fut in fx.shell_tasks {
            tasks.push(Task::future(fut).map(|action| {
                ShellMessage::ShellAction(DeferredShellAction::new(action))
            }));
        }

        self.views
            .sync_before_view(self.core.router(), &mut self.media_cache);
        self.sync_active_unified_feed_bodies();

        // 12. SystemTray hide / restore / quit & live snapshot sync
        if fx.quit_application {
            self.quitting = true;
            self.system_tray = None;
            let close_settings_task = self.close_settings_window();
            let detached_ids: Vec<iced::window::Id> = self
                .panel_ui
                .values_mut()
                .filter_map(|st| st.detached_window_id.take())
                .collect();
            tasks.push(close_settings_task);
            for wid in detached_ids {
                tasks.push(iced::window::close(wid));
            }
            tasks.push(iced::exit());
            return Task::batch(tasks);
        }
        if fx.hide_to_tray {
            tasks.extend(self.hide_os_windows_for_tray());
        }
        if fx.restore_from_tray {
            tasks.extend(self.restore_os_windows_from_tray());
        }
        self.sync_system_tray();

        Task::batch(tasks)
    }

    fn hide_os_windows_for_tray(&mut self) -> Vec<Task<ShellMessage>> {
        let mut tasks = Vec::new();
        if self.system_tray.is_none() {
            self.tray_session_override = true;
            self.tray_spawn_failed = false;
            self.sync_system_tray();
        }
        if self.system_tray.is_none() {
            tracing::warn!("cannot hide to system tray: no host tray service available");
            self.core.set_hidden_in_tray(false);
            return tasks;
        }
        if self.tray_hide_closes_os_windows {
            if self.primary_os_window_opened {
                for &rid in self.core.workspace().window_ids() {
                    if !self.tray_hidden_os_window_rids.contains(&rid)
                        && let Some(wid) = self.to_iced_wid(rid)
                    {
                        self.tray_hidden_os_windows.insert(wid);
                        self.tray_hidden_os_window_rids.insert(rid);
                        tasks.push(iced::window::close(wid));
                    }
                }
            }
            if let Some(settings_wid) = self.settings_chrome.window_id.take() {
                self.tray_hidden_os_windows.insert(settings_wid);
                tasks.push(iced::window::close(settings_wid));
            }
            for st in self.panel_ui.values_mut() {
                if let Some(panel_wid) = st.detached_window_id.take() {
                    self.tray_hidden_os_windows.insert(panel_wid);
                    tasks.push(iced::window::close(panel_wid));
                }
            }
        } else {
            for wid in self.all_open_os_window_ids() {
                tasks.push(iced::window::set_mode(wid, iced::window::Mode::Hidden));
            }
        }
        tasks
    }

    fn restore_os_windows_from_tray(&mut self) -> Vec<Task<ShellMessage>> {
        let mut tasks = Vec::new();
        if self.tray_hide_closes_os_windows
            || !self.tray_hidden_os_window_rids.is_empty()
            || !self.primary_os_window_opened
        {
            let mut hidden_rids = std::mem::take(&mut self.tray_hidden_os_window_rids);
            if !self.primary_os_window_opened {
                tasks.push(self.ensure_main_window_opened());
                if let Some(primary_rid) = self.core.workspace().primary_id() {
                    hidden_rids.remove(&primary_rid);
                }
            }
            let mut focus_wid: Option<iced::window::Id> = None;
            let ordered_rids: Vec<RuntimeWindowId> = self.core.workspace().window_ids().to_vec();
            for rid in ordered_rids {
                if !hidden_rids.contains(&rid) {
                    continue;
                }
                let geom = self
                    .core
                    .workspace()
                    .window(rid)
                    .map(|w| WindowGeometry {
                        width: w.geometry.width.max(480.0),
                        height: w.geometry.height.max(360.0),
                        sidebar_visible: w.geometry.sidebar_visible,
                    })
                    .unwrap_or_else(|| self.default_window_geometry());
                let pos = self
                    .window_positions
                    .get(&rid)
                    .copied()
                    .map(iced::window::Position::Specific)
                    .unwrap_or(iced::window::Position::Centered);
                let icon_variant = self.app_icon_variant();
                let (new_wid, open_task) = iced::window::open(Self::window_settings(
                    &self.core.settings().profile().app_id,
                    geom.width,
                    geom.height,
                    pos,
                    icon_variant,
                    true,
                ));
                self.bind_os_window_id(rid, new_wid);
                if self.core.workspace().focused_id() == Some(rid) || focus_wid.is_none() {
                    focus_wid = Some(new_wid);
                }
                tasks.push(open_task.discard());
            }
            if self.core.settings().is_window_open() && self.settings_chrome.window_id.is_none() {
                tasks.push(self.settings_chrome.open_window(
                    self.core.settings_mut(),
                    None,
                    ShellMessage::SettingsWindowOpened,
                ));
            }
            let panel_ids: Vec<DockablePanelId> = self
                .panel_ui
                .iter()
                .filter_map(|(id, st)| {
                    (st.is_open && st.is_detached && st.detached_window_id.is_none())
                        .then_some(id.clone())
                })
                .collect();
            for panel_id in panel_ids {
                tasks.push(self.sync_detached_panel_window(&panel_id, false));
            }
            if let Some(wid) = focus_wid
                .or_else(|| self.focused_window_id())
                .or_else(|| self.window_ids.ordered_iced_ids().first().copied())
            {
                tasks.push(iced::window::gain_focus(wid));
            }
        } else {
            for wid in self.all_open_os_window_ids() {
                tasks.push(iced::window::set_mode(wid, iced::window::Mode::Windowed));
            }
            if let Some(focus_wid) = self
                .focused_window_id()
                .or_else(|| self.window_ids.ordered_iced_ids().first().copied())
            {
                tasks.push(iced::window::gain_focus(focus_wid));
            }
        }
        tasks
    }

    fn execute_runtime_effect_batch(
        &mut self,
        batch: scry_runtime::RuntimeEffectBatch,
    ) -> Task<ShellMessage> {
        struct IcedHostEffectAdapter<'a> {
            views: &'a crate::router::IcedViewTable,
            router: &'a scry_runtime::RuntimeRouter,
            settings: &'a SettingsController,
            settings_chrome: &'a IcedSettingsChrome,
            media_cache: &'a MediaCache,
            parent_window: Option<iced::window::Id>,
            cached_text_clip: Option<ClipboardReadData>,
            cached_image_clip: Option<ClipboardReadData>,
            tasks: Vec<Task<ShellMessage>>,
            immediate_actions: Vec<ShellAction>,
        }

        impl scry_runtime::HostEffectAdapter for IcedHostEffectAdapter<'_> {
            fn read_sandbox_clipboard(
                &mut self,
                kind: ClipboardReadKind,
            ) -> Option<ClipboardReadData> {
                match kind {
                    ClipboardReadKind::Text => self.cached_text_clip.clone(),
                    ClipboardReadKind::Image => self.cached_image_clip.clone(),
                    ClipboardReadKind::Files => None,
                    ClipboardReadKind::TextOrImage => self
                        .cached_text_clip
                        .clone()
                        .filter(|d| d.text.is_some())
                        .or_else(|| self.cached_image_clip.clone()),
                }
            }

            fn read_os_clipboard(
                &mut self,
                kind: ClipboardReadKind,
                fallback_image: Option<ClipboardReadData>,
                on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
            ) {
                self.tasks
                    .push(build_os_clipboard_read_task(kind, on_done, fallback_image));
            }

            fn run_os_file_dialog(
                &mut self,
                spec: scry_runtime::FileDialogSpec,
                on_picked: Box<dyn FnOnce(Option<PathBuf>) -> ShellAction + Send>,
            ) {
                let app_name = self.settings.profile().app_name.clone();
                self.tasks.push(
                    os_file_dialog_task(spec, app_name, self.parent_window, move |picked| {
                        shell_action_to_iced_msg(on_picked(picked))
                    })
                    .then(|opt| opt.map(Task::done).unwrap_or_else(Task::none)),
                );
            }

            fn resolve_screenshot_renderer(
                &mut self,
                plugin_id: &str,
            ) -> Result<Option<scry_runtime::ScreenshotRenderJob>, String> {
                let renderer_opt = if plugin_id == scry_runtime::UNIFIED_FEED_SCREENSHOT_PLUGIN_ID {
                    Some(std::sync::Arc::new(
                        crate::screenshot::render_unified_feed_screenshot,
                    ) as crate::plugin::OffscreenScreenshotRenderer)
                } else {
                    self.views
                        .plugin_screenshot_renderer(self.router, plugin_id)?
                };
                let Some(renderer) = renderer_opt else {
                    return Ok(None);
                };
                let pal_plugin = (plugin_id != scry_runtime::UNIFIED_FEED_SCREENSHOT_PLUGIN_ID)
                    .then_some(plugin_id);
                let pal = self
                    .settings_chrome
                    .content_palette(self.settings, pal_plugin);
                Ok(Some(Box::new(move |payload, private_snapshot| {
                    renderer(payload, private_snapshot, pal)
                })))
            }

            fn screenshot_private_bytes(&self) -> Option<&scry_runtime::SharedPrivateBytes> {
                Some(self.media_cache.private_bytes())
            }

            fn on_screenshot_ticket(&mut self, ticket: scry_runtime::ScreenshotJobTicket) {
                self.tasks.push(
                    Task::future(ticket.wait_ready_batch::<RouterMessage>()).then(|replies| {
                        Task::batch(
                            replies
                                .into_iter()
                                .map(|r| Task::done(ShellMessage::Plugin(r))),
                        )
                    }),
                );
            }

            fn enqueue_immediate_action(&mut self, action: ShellAction) {
                self.immediate_actions.push(action);
            }
        }

        if batch.is_empty() {
            return Task::none();
        }
        let cached_text_clip = if batch.has_clipboard_reads() {
            self.resolve_cached_clipboard_read(ClipboardReadKind::Text)
        } else {
            None
        };
        let cached_image_clip = if batch.has_image_clipboard_reads() {
            self.resolve_cached_clipboard_read(ClipboardReadKind::Image)
        } else {
            None
        };
        let parent_window = self.focused_window_id();
        let (mut tasks, immediate_actions) = {
            let policy = self.core.host_effect_policy_for_batch(&batch);
            let mut adapter = IcedHostEffectAdapter {
                views: &self.views,
                router: self.core.router(),
                settings: self.core.settings(),
                settings_chrome: &self.settings_chrome,
                media_cache: &self.media_cache,
                parent_window,
                cached_text_clip,
                cached_image_clip,
                tasks: Vec::new(),
                immediate_actions: Vec::new(),
            };
            scry_runtime::HostEffectExecutor::execute_runtime_batch(&policy, batch, &mut adapter);
            (adapter.tasks, adapter.immediate_actions)
        };
        for action in immediate_actions {
            if let Some(msg) = shell_action_to_iced_msg(action) {
                tasks.push(self.update(msg));
            }
        }
        Task::batch(tasks)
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
            let is_priv = panel_st.opened_in_private
                || target_tab.is_some_and(|tid| self.core.workspace().is_tab_private(tid));
            let host_win = target_tab
                .and_then(|t| self.core.workspace().window_containing_tab(t))
                .or_else(|| self.core.workspace().focused_id());
            return PluginUpdateContext {
                active_tab: target_tab,
                is_private: is_priv,
                current_window: host_win,
                window_size: iced::Size::new(panel_st.width, panel_st.height),
                modifiers: self.current_modifiers,
            };
        }
        let runtime_wid = current_window.and_then(|wid| self.to_runtime_wid(wid));
        let core_ctx = self.core.make_plugin_update_ctx(runtime_wid);
        PluginUpdateContext {
            active_tab: core_ctx.active_tab,
            is_private: core_ctx.is_private,
            current_window: core_ctx.current_window,
            window_size: iced::Size::new(core_ctx.window_size.width, core_ctx.window_size.height),
            modifiers: self.current_modifiers,
        }
    }

    pub fn launch_or_record_external_url(&mut self, url: &str) {
        let _ = self.dispatch_core(ShellAction::CrossUrl(CrossUrlRequest {
            source_tab: None,
            url: url.to_string(),
            mode: CrossUrlMode::ForceExternal,
        }));
    }

    // --- Settings Window & Bundle Delegation ---

    pub fn open_settings(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::OpenSettings {
            section: section.map(str::to_string),
        })
    }

    pub fn close_settings_window(&mut self) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseSettingsWindow)
    }

    pub fn open_settings_tab(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::OpenSettingsTab {
            window_id: None,
            section: section.map(str::to_string),
        })
    }

    pub fn export_all_settings_to_path(&mut self, path: &Path) -> Task<ShellMessage> {
        let p = path.to_path_buf();
        self.apply_settings(move |s, r| s.export_to_path(&p, r))
    }

    pub fn import_all_settings_from_path(&mut self, path: &Path) -> Task<ShellMessage> {
        let p = path.to_path_buf();
        self.apply_settings(move |s, r| s.import_from_path(&p, r))
    }

    pub fn reset_all_settings_to_default(&mut self) -> Task<ShellMessage> {
        self.apply_settings(|s, r| s.reset_all(r))
    }

    pub fn reset_plugin_settings_to_default(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
    ) -> Task<ShellMessage> {
        let pid = plugin_id.to_string();
        let pname = plugin_name.to_string();
        self.apply_settings(move |s, r| s.reset_plugin(&pid, &pname, r))
    }

    pub fn reset_all_keybindings_to_default(&mut self) {
        let views = &mut self.views;
        self.core.apply_settings_with(|s, runtime| {
            let mut vr = ViewRouterMut { runtime, views };
            s.reset_all_keybinds(&mut vr);
        });
    }

    fn sync_smooth_scrolling_prefs(&mut self) {
        let scroll_prefs = self.core.settings().scroll_prefs();
        self.views.sync_shell_settings(self.core.settings());
        self.empty_unified_feed.set_scroll_prefs(scroll_prefs);
        for (_, ctrl) in self.feed_ui.iter_live_mut() {
            ctrl.set_scroll_prefs(scroll_prefs);
        }
    }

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
        let ws_fx = self.core.workspace_mut().open_window(rid, tree, geom, true);
        let task = self.commit(ws_fx);
        let real_wid = self
            .to_iced_wid(rid)
            .or_else(|| self.focused_window_id())
            .unwrap_or_else(iced::window::Id::unique);
        (real_wid, task)
    }

    pub fn handle_external_open(&mut self, req: ExternalOpenRequest) -> Task<ShellMessage> {
        let focus = !req.background;
        let task = self.dispatch_core(ShellAction::ExternalOpen(req));
        if focus && let Some(wid) = self.focused_window_id() {
            return Task::batch(vec![task, iced::window::gain_focus(wid)]);
        }
        task
    }

    pub fn activate_current_tab(&mut self) -> Task<ShellMessage> {
        let Some(wid) = self.core.workspace().focused_id() else {
            return Task::none();
        };
        if let Some(tree_clone) = self
            .core
            .workspace()
            .window(wid)
            .map(|w| w.tab_tree().clone())
        {
            self.core.window_chrome_mut(wid).sync_url_from_tree(&tree_clone);
        }
        let mut out = SettingsOutcome::none();
        out.activate_current_tab = true;
        let fx = self.core.apply_settings_outcome(out);
        self.apply_host_effects(fx)
    }

    // --- Main Update Loop ---

    pub fn update(&mut self, message: ShellMessage) -> Task<ShellMessage> {
        match message {
            ShellMessage::ExternalOpen(req) => self.handle_external_open(req),
            ShellMessage::IpcRpc { request, reply } => {
                let (resp, fx) = self.core.handle_ipc_rpc(request);
                reply.send(resp);
                self.apply_host_effects(fx)
            }
            ShellMessage::SettingsWindowOpened(_) => Task::none(),
            ShellMessage::MainWindowOpened(id) => {
                if let Some(primary_rid) = self.core.workspace().primary_id()
                    && self.to_runtime_wid(id).is_none()
                {
                    self.bind_os_window_id(primary_rid, id);
                }
                self.primary_os_window_opened = true;
                self.query_all_app_window_positions()
            }
            ShellMessage::AppWindowOpened(_) => self.query_all_app_window_positions(),
            ShellMessage::DetachedPanelWindowOpened(wid) => {
                let pos_task = iced::window::position(wid).map(move |position| {
                    ShellMessage::WindowPositionUpdated {
                        window_id: wid,
                        position,
                    }
                });
                if let Some((focus_id, select_all)) =
                    self.pending_detached_panel_focus.remove(&wid)
                {
                    let focus_task = if select_all {
                        focus_and_select_all(focus_id)
                    } else {
                        iced::widget::operation::focus(focus_id)
                    };
                    Task::batch([pos_task, iced::window::gain_focus(wid), focus_task])
                } else {
                    pos_task
                }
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
                    && let Some(pos) = position
                {
                    self.window_positions.insert(rid, pos);
                } else if let Some(pos) = position
                    && let Some(panel_id) = self
                        .find_detached_panel_by_window(window_id)
                        .map(|(id, _)| id.clone())
                {
                    if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                        st.detached_position = Some(pos);
                    }
                    let _ = self.core.dispatch(ShellAction::PanelUi {
                        panel_id,
                        action: LogicalPanelUiAction::SetDetachedPosition { x: pos.x, y: pos.y },
                    });
                }
                Task::none()
            }
            ShellMessage::WindowFocused(window_id) => {
                if let Some(rid) = self.to_runtime_wid(window_id)
                    && self.core.workspace().contains_window(rid)
                {
                    let _ = self.dispatch_core(ShellAction::SetOsWindowFocused {
                        window_id: rid,
                        focused: true,
                    });
                }
                if self.dragged_tab.is_none()
                    && self.is_app_window(window_id)
                    && self.focused_window_id() != Some(window_id)
                {
                    self.focus_app_window(window_id);
                }
                if let Some((focus_id, select_all)) =
                    self.pending_detached_panel_focus.remove(&window_id)
                {
                    return if select_all {
                        focus_and_select_all(focus_id)
                    } else {
                        iced::widget::operation::focus(focus_id)
                    };
                }
                Task::none()
            }
            ShellMessage::WindowUnfocused(window_id) => {
                if let Some(rid) = self.to_runtime_wid(window_id)
                    && self.core.workspace().contains_window(rid)
                {
                    let _ = self.dispatch_core(ShellAction::SetOsWindowFocused {
                        window_id: rid,
                        focused: false,
                    });
                }
                let is_active_win = self.focused_window_id() == Some(window_id);
                if self.is_resizing_sidebar && is_active_win {
                    return self.update(ShellMessage::SidebarResizeEnded);
                }
                if (self.pending_panel_interaction.is_some()
                    || self.panel_ui.values().any(DockablePanelState::is_interacting))
                    && (is_active_win || self.find_detached_panel_by_window(window_id).is_some())
                {
                    self.handle_dockable_panel_pointer_released();
                }
                if self.core.settings().shell_settings().minimize_to_tray
                    && self.system_tray.is_some()
                    && !self.core.is_hidden_in_tray()
                    && !self.quitting
                    && self.is_app_window(window_id)
                    && self.core.workspace().len() <= 1
                {
                    return iced::window::is_minimized(window_id).map(move |is_minimized| {
                        ShellMessage::WindowMinimizedChecked {
                            window_id,
                            is_minimized,
                        }
                    });
                }
                Task::none()
            }
            ShellMessage::WindowMinimizedChecked {
                window_id,
                is_minimized,
            } => {
                if is_minimized == Some(true)
                    && self.core.settings().shell_settings().minimize_to_tray
                    && self.system_tray.is_some()
                    && !self.core.is_hidden_in_tray()
                    && !self.quitting
                    && self.is_app_window(window_id)
                    && self.core.workspace().len() <= 1
                {
                    return Task::batch(vec![
                        iced::window::minimize(window_id, false),
                        self.dispatch_core(ShellAction::HideToTray),
                    ]);
                }
                Task::none()
            }
            ShellMessage::SystemTrayWake => {
                let mut tasks = Vec::new();
                let events = self
                    .system_tray
                    .as_ref()
                    .map(scry_runtime::SystemTrayHandle::poll_events)
                    .unwrap_or_default();
                for event in events {
                    match event {
                        scry_runtime::SystemTrayEvent::ToggleVisibility => {
                            if self.core.is_hidden_in_tray() {
                                tasks.push(self.dispatch_core(ShellAction::RestoreFromTray));
                            } else {
                                tasks.push(self.dispatch_core(ShellAction::HideToTray));
                            }
                        }
                        scry_runtime::SystemTrayEvent::OpenSettings => {
                            if self.core.is_hidden_in_tray() {
                                tasks.push(self.dispatch_core(ShellAction::RestoreFromTray));
                            }
                            tasks.push(
                                self.dispatch_core(ShellAction::OpenSettings { section: None }),
                            );
                        }
                        scry_runtime::SystemTrayEvent::QuitApplication => {
                            tasks.push(self.dispatch_core(ShellAction::QuitApplication));
                        }
                    }
                }
                self.sync_system_tray();
                Task::batch(tasks)
            }
            ShellMessage::WindowResized {
                window_id,
                width,
                height,
            } => {
                if self.settings_chrome.on_window_resized(
                    self.core.settings_mut(),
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
                    let (clamped_w, clamped_h) = if let Some(st) = self.panel_ui.get_mut(&panel_id)
                    {
                        st.width = width.max(st.min_width);
                        st.height = height.max(st.min_height);
                        (st.width, st.height)
                    } else {
                        (width, height)
                    };
                    return self.dispatch_core(ShellAction::PanelUi {
                        panel_id,
                        action: LogicalPanelUiAction::Resize {
                            width: clamped_w,
                            height: clamped_h,
                        },
                    });
                }
                let resolved_wid = self
                    .to_runtime_wid(window_id)
                    .or_else(|| self.core.workspace().focused_id());
                if let Some(wid) = resolved_wid {
                    let is_focused = self.core.workspace().focused_id() == Some(wid);
                    let sb_vis = self
                        .core
                        .workspace()
                        .window(wid)
                        .map(|w| w.geometry.sidebar_visible)
                        .unwrap_or(true);
                    if !is_focused {
                        let ws_fx = self.core.workspace_mut().set_window_geometry(
                            wid,
                            WindowGeometry {
                                width,
                                height,
                                sidebar_visible: sb_vis,
                            },
                        );
                        if ws_fx.session_dirty {
                            self.persist_session();
                        }
                        return Task::none();
                    }
                    let (content_w, content_h) =
                        self.core.compute_content_pane_size(wid, width, height);
                    return self.dispatch_core(ShellAction::ResizeWindow {
                        window_id: wid,
                        width,
                        height,
                        content_width: content_w,
                        content_height: content_h,
                    });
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
                    return self.dispatch_core(ShellAction::PanelUi {
                        panel_id,
                        action: LogicalPanelUiAction::Close,
                    });
                }
                if self.is_app_window(window_id)
                    && self.core.workspace().len() <= 1
                    && self.core.settings().shell_settings().close_to_tray
                    && self.system_tray.is_some()
                    && !self.quitting
                {
                    return self.dispatch_core(ShellAction::HideToTray);
                }
                self.close_browser_window_by_id(window_id, true)
            }
            ShellMessage::WindowClosed(window_id) => {
                self.window_scale_factors.remove(&window_id);
                if let Some(rid) = self.window_ids.to_runtime(window_id) {
                    self.sidebar_scroll_viewports.remove(&rid);
                }
                if self.tray_hidden_os_windows.remove(&window_id) {
                    return Task::none();
                }
                if self
                    .settings_chrome
                    .on_window_closed(self.core.settings_mut(), window_id)
                {
                    return Task::none();
                }
                if let Some(panel_id) = self
                    .find_detached_panel_by_window(window_id)
                    .map(|(id, _)| id.clone())
                {
                    if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                        st.detached_window_id = None;
                    }
                    return self.dispatch_core(ShellAction::PanelUi {
                        panel_id,
                        action: LogicalPanelUiAction::Close,
                    });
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
                    let host_win = target_tab
                        .and_then(|t| self.core.workspace().window_containing_tab(t))
                        .or_else(|| self.core.workspace().focused_id());
                    return self.dispatch_core(ShellAction::PluginEvent {
                        plugin_id: panel_id.plugin_id,
                        window_id: host_win,
                        event: PluginEvent::FileDropped {
                            window_id: host_win,
                            active_tab: target_tab,
                            path,
                        },
                    });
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
                    let host_win = self
                        .to_runtime_wid(window_id)
                        .or_else(|| self.core.workspace().focused_id());
                    return self.dispatch_core(ShellAction::PluginEvent {
                        plugin_id: pid,
                        window_id: host_win,
                        event: PluginEvent::FileDropped {
                            window_id: host_win,
                            active_tab,
                            path,
                        },
                    });
                }
                Task::none()
            }
            ShellMessage::Plugin(rmsg) => {
                self.flush_dirty_panel_ui_to_core();
                let ctx = self.make_plugin_update_ctx(None).to_core_context();
                let pre = {
                    let (runtime, workspace) = self.core.router_mut_and_workspace();
                    self.views.preprocess_plugin_message(
                        runtime,
                        workspace,
                        ctx,
                        &mut self.media_cache,
                        rmsg,
                    )
                };
                match pre {
                    (pid, IcedPreprocessedMessage::Core(payload)) => {
                        self.dispatch_core(ShellAction::PluginMessage(RouterMessage {
                            plugin_id: pid,
                            payload,
                        }))
                    }
                    (pid, IcedPreprocessedMessage::ViewHandled {
                        core_outcome,
                        view_task,
                    }) => {
                        let mapped_view = view_task.map(ShellMessage::Plugin);
                        if let Some(co) = core_outcome {
                            let fx = self.core.apply_plugin_outcome(Some(&pid), co);
                            let fx_task = self.apply_host_effects(fx);
                            Task::batch(vec![fx_task, mapped_view])
                        } else {
                            self.views
                                .sync_before_view(self.core.router(), &mut self.media_cache);
                            mapped_view
                        }
                    }
                    (_, IcedPreprocessedMessage::BrowseDialog(dlg)) => {
                        self.execute_runtime_effect_batch(scry_runtime::RuntimeEffectBatch {
                            file_dialogs: vec![dlg],
                            ..Default::default()
                        })
                    }
                    (_, IcedPreprocessedMessage::NoOp) => Task::none(),
                }
            }
            ShellMessage::Settings(ev) => self.dispatch_core(ShellAction::Settings(ev)),
            ShellMessage::ShellSettingsDeclarative {
                event,
                is_standalone_window,
            } => match event {
                crate::settings_form::DeclarativeSettingsEvent::Plugin(smsg) => {
                    self.dispatch_core(ShellAction::Settings(SettingsEvent::ui(
                        smsg,
                        is_standalone_window,
                    )))
                }
                crate::settings_form::DeclarativeSettingsEvent::TextAreaAction {
                    id,
                    action,
                    on_change,
                } => {
                    let is_edit = action.is_edit();
                    let entry = self
                        .settings_chrome
                        .shell_settings_text_areas
                        .entry(id)
                        .or_insert_with(|| (String::new(), iced::widget::text_editor::Content::new()));
                    crate::perform_text_editor_action(&mut entry.1, action);
                    if is_edit {
                        let new_text = entry.1.text();
                        entry.0 = new_text.clone();
                        self.dispatch_core(ShellAction::Settings(SettingsEvent::ui(
                            on_change(new_text),
                            is_standalone_window,
                        )))
                    } else {
                        Task::none()
                    }
                }
                crate::settings_form::DeclarativeSettingsEvent::BrowseDialog(dlg) => {
                    if !self.core.capabilities().native_file_dialogs
                        || self.core.settings().profile().is_sandboxed
                    {
                        let smsg = (dlg.on_picked)(None);
                        self.dispatch_core(ShellAction::Settings(SettingsEvent::ui(
                            smsg,
                            is_standalone_window,
                        )))
                    } else {
                        let on_picked = dlg.on_picked;
                        let app_name = self.core.settings().profile().app_name.clone();
                        let parent_window = if is_standalone_window {
                            self.settings_window_id().or_else(|| self.focused_window_id())
                        } else {
                            self.focused_window_id()
                        };
                        os_file_dialog_task(dlg.spec, app_name, parent_window, move |picked| {
                            ShellMessage::Settings(SettingsEvent::ui(
                                on_picked(picked),
                                is_standalone_window,
                            ))
                        })
                    }
                }
            },
            ShellMessage::SettingsSearchDeclarative {
                event,
                is_standalone_window,
            } => self.handle_settings_search_declarative(event, is_standalone_window),
            ShellMessage::DefaultView(dmsg) => self.handle_default_view_message(dmsg),
            ShellMessage::ArchiveExplorer(wid, action) => {
                self.dispatch_core(ShellAction::ArchiveExplorer {
                    window_id: self.to_runtime_wid_opt(wid),
                    action,
                })
            }
            ShellMessage::ArchiveExplorerStream(message) => {
                let len = self.core.archive_explorer().active_item_count();
                let est_heights: Vec<f32> = (0..len)
                    .map(|idx| self.core.archive_explorer().estimated_card_height(idx))
                    .collect();
                let card_id_fn = |idx: usize, _: Option<&()>| {
                    crate::archive_explorer::archive_explorer_card_id(idx)
                };
                let (_, task) = self.archive_stream.update_with_bodies(
                    message,
                    crate::virtual_stream::VirtualStreamUpdateParams::new(
                        crate::archive_explorer::archive_explorer_scroller_id(),
                        &est_heights,
                        &card_id_fn,
                    ),
                    |idx| {
                        self.core
                            .archive_explorer()
                            .item_key_at(idx)
                            .map(|k| (k, std::borrow::Cow::Borrowed("")))
                    },
                    ShellMessage::ArchiveExplorerStream,
                );
                self.core.archive_explorer_mut().sync_viewport_from_toolkit(
                    self.archive_stream.focused_idx(),
                    self.archive_stream.stream.scroll_y,
                    self.archive_stream.stream.viewport_height,
                );
                task
            }
            ShellMessage::QuickSwitcher(wid, action) => {
                if matches!(
                    action,
                    QuickSwitcherAction::SetQuery(_) | QuickSwitcherAction::Close
                ) {
                    self.quick_switcher_scroll_y = 0.0;
                }
                self.dispatch_core(ShellAction::QuickSwitcher {
                    window_id: self.to_runtime_wid_opt(wid),
                    action,
                })
            }
            ShellMessage::QuickSwitcherScrolled(y) => {
                self.quick_switcher_scroll_y = y.max(0.0);
                Task::none()
            }
            ShellMessage::CancelHintMode => {
                self.core.cancel_hint_mode();
                Task::none()
            }
            ShellMessage::OpenTabsSearch(wid, action) => {
                if matches!(
                    action,
                    OpenTabsSearchAction::SetQuery(_)
                        | OpenTabsSearchAction::ToggleAllWindows
                        | OpenTabsSearchAction::Close
                ) {
                    self.open_tabs_search_scroll_y = 0.0;
                }
                self.dispatch_core(ShellAction::OpenTabsSearch {
                    window_id: self.to_runtime_wid_opt(wid),
                    action,
                })
            }
            ShellMessage::OpenTabsSearchScrolled(y) => {
                self.open_tabs_search_scroll_y = y.max(0.0);
                Task::none()
            }
            ShellMessage::KeybindHelp(wid, action) => {
                self.dispatch_core(ShellAction::KeybindHelp {
                    window_id: self.to_runtime_wid_opt(wid),
                    action,
                })
            }
            ShellMessage::MediaLightbox(action) => {
                let window_id = self
                    .core
                    .media_lightbox()
                    .window_id
                    .or_else(|| self.to_runtime_wid_opt(self.focused_window_id()));
                self.dispatch_core(ShellAction::MediaLightbox { window_id, action })
            }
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
                let _ = self.core.dispatch(ShellAction::ModifiersChanged(modifiers_to_core(m)));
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
                    let clamped = x.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
                    if let Some(wid) = self.core.workspace().focused_id() {
                        let fx = self.core.set_sidebar_width_live(wid, clamped);
                        return self.apply_host_effects(fx);
                    }
                    self.core
                        .settings_mut()
                        .set_sidebar_width(clamped, false);
                }
                Task::none()
            }
            ShellMessage::SidebarResizeEnded => {
                self.is_resizing_sidebar = false;
                let width = self.core.settings().sidebar_width;
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SetSidebarWidth {
                        window_id: wid,
                        width,
                    });
                }
                self.save_shell_settings();
                Task::none()
            }
            ShellMessage::SidebarWidthReset => {
                self.is_resizing_sidebar = false;
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::ResetSidebarWidth { window_id: wid });
                }
                self.core.settings_mut().reset_sidebar_width();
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
            ShellMessage::SaveScreenshotAsPicked { tab_id, path } => {
                self.dispatch_core(ShellAction::SaveScreenshotAsPicked { tab_id, path })
            }
            ShellMessage::ShellAction(slot) => {
                if let Some(act) = slot.take() {
                    self.dispatch_core(act)
                } else {
                    Task::none()
                }
            }
            ShellMessage::DismissTabScreenshotStatus(tid) => {
                self.dispatch_core(ShellAction::DismissTabScreenshotStatus(tid))
            }
            ShellMessage::ScreenshotToastTick => Task::none(),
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

        if self.core.workspace().len() <= 1 && self.core.workspace().contains_window(rid) {
            let close_settings_task = self.close_settings_window();
            let mut close_panel_tasks = Vec::new();
            let detached_ids: Vec<iced::window::Id> = self
                .panel_ui
                .values_mut()
                .filter_map(|st| st.detached_window_id.take())
                .collect();
            for wid in detached_ids {
                close_panel_tasks.push(iced::window::close(wid));
            }
            let mut ws_fx = WorkspaceEffects::default();
            if self
                .core
                .workspace()
                .window(rid)
                .is_some_and(|w| w.is_private_window())
            {
                ws_fx.merge(self.core.workspace_mut().close_window(rid));
            }
            ws_fx.merge(self.core.workspace_mut().purge_all_private_state());
            let fx = self.core.commit_workspace(ws_fx);
            let commit_task = self.apply_host_effects_with_policy(fx, false, false);
            self.persist_session();
            self.quitting = true;
            self.system_tray = None;
            let mut tasks = vec![close_settings_task, commit_task];
            if emit_os_close {
                tasks.push(iced::window::close(window_id));
            }
            tasks.extend(close_panel_tasks);
            tasks.push(iced::exit());
            return Task::batch(tasks);
        }

        if self.core.workspace().contains_window(rid) {
            let ws_fx = self.core.workspace_mut().close_window(rid);
            let fx = self.core.commit_workspace(ws_fx);
            return self.apply_host_effects_with_policy(fx, false, emit_os_close);
        }

        if emit_os_close {
            iced::window::close(window_id)
        } else {
            Task::none()
        }
    }

    fn dispatch_settings_search_action(
        &mut self,
        action: scry_runtime::SettingsSearchAction,
        is_standalone_window: bool,
    ) -> Task<ShellMessage> {
        match action {
            scry_runtime::SettingsSearchAction::Shell(smsg) => self.dispatch_core(
                ShellAction::Settings(SettingsEvent::ui(smsg, is_standalone_window)),
            ),
            scry_runtime::SettingsSearchAction::Plugin(rmsg) => {
                self.update(ShellMessage::Plugin(rmsg))
            }
        }
    }

    fn handle_settings_search_declarative(
        &mut self,
        event: crate::settings_form::DeclarativeSettingsEvent<scry_runtime::SettingsSearchAction>,
        is_standalone_window: bool,
    ) -> Task<ShellMessage> {
        match event {
            crate::settings_form::DeclarativeSettingsEvent::Plugin(act) => {
                self.dispatch_settings_search_action(act, is_standalone_window)
            }
            crate::settings_form::DeclarativeSettingsEvent::TextAreaAction {
                id,
                action,
                on_change,
            } => {
                let is_edit = action.is_edit();
                let entry = self
                    .settings_chrome
                    .shell_settings_text_areas
                    .entry(id)
                    .or_insert_with(|| (String::new(), iced::widget::text_editor::Content::new()));
                crate::perform_text_editor_action(&mut entry.1, action);
                if is_edit {
                    let new_text = entry.1.text();
                    entry.0 = new_text.clone();
                    self.dispatch_settings_search_action(on_change(new_text), is_standalone_window)
                } else {
                    Task::none()
                }
            }
            crate::settings_form::DeclarativeSettingsEvent::BrowseDialog(dlg) => {
                if !self.core.capabilities().native_file_dialogs
                    || self.core.settings().profile().is_sandboxed
                {
                    let act = (dlg.on_picked)(None);
                    self.dispatch_settings_search_action(act, is_standalone_window)
                } else {
                    let on_picked = dlg.on_picked;
                    let app_name = self.core.settings().profile().app_name.clone();
                    let parent_window = if is_standalone_window {
                        self.settings_window_id().or_else(|| self.focused_window_id())
                    } else {
                        self.focused_window_id()
                    };
                    os_file_dialog_task(dlg.spec, app_name, parent_window, move |picked| {
                        ShellMessage::SettingsSearchDeclarative {
                            event: crate::settings_form::DeclarativeSettingsEvent::Plugin(
                                on_picked(picked),
                            ),
                            is_standalone_window,
                        }
                    })
                }
            }
        }
    }

    fn handle_default_view_message(&mut self, dmsg: DefaultViewMessage) -> Task<ShellMessage> {
        match dmsg {
            DefaultViewMessage::FocusChild(cid) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SelectTab {
                        window_id: Some(wid),
                        tab_id: cid,
                    });
                }
                Task::none()
            }
            DefaultViewMessage::FolderOverviewScrolled(container_id, offset_y) => {
                let is_private = self.core.workspace().is_tab_private(container_id);
                let _ = self.core.dispatch(ShellAction::SetFolderOverviewScroll {
                    container_id,
                    is_private,
                    offset_y,
                });
                Task::none()
            }
            DefaultViewMessage::CloseChild(cid) => self.close_tab_by_id(cid),
            DefaultViewMessage::OpenNewChildTab => {
                self.execute_shell_command(self.focused_window_id(), ShellCommand::NewTab)
            }
            DefaultViewMessage::FocusUrlBar => {
                self.execute_shell_command(self.focused_window_id(), ShellCommand::FocusUrlInput)
            }
            DefaultViewMessage::SetContainerMode(cid, mode) => {
                self.dispatch_core(ShellAction::SetContainerViewMode {
                    container_id: cid,
                    mode,
                })
            }
            DefaultViewMessage::ToggleFeedSortOrder => {
                self.core.settings_mut().toggle_feed_sort_order();
                self.sync_active_unified_feed_bodies();
                Task::none()
            }
            DefaultViewMessage::ToggleFeedMediaOnly => {
                self.core.settings_mut().toggle_feed_media_only();
                self.sync_active_unified_feed_bodies();
                Task::none()
            }
            DefaultViewMessage::ToggleFeedCardSelection {
                container_id,
                item_key,
            } => self.dispatch_core(ShellAction::ToggleUnifiedFeedCardSelection {
                container_id,
                item_key,
            }),
            DefaultViewMessage::ClearFeedSelection(container_id) => {
                self.dispatch_core(ShellAction::ClearUnifiedFeedSelection { container_id })
            }
            DefaultViewMessage::ToggleFeedSelectedOnly(container_id) => {
                self.dispatch_core(ShellAction::ToggleUnifiedFeedSelectedOnly { container_id })
            }
            DefaultViewMessage::SetUnifiedFeedFilterQuery {
                container_id,
                query,
            } => self.dispatch_core(ShellAction::SetUnifiedFeedFilterQuery {
                container_id,
                query,
            }),
            DefaultViewMessage::ToggleFeedFilterStub {
                container_id,
                item_key,
            } => self.dispatch_core(ShellAction::ToggleUnifiedFeedFilterStub {
                container_id,
                item_key,
            }),
            DefaultViewMessage::RefreshUnifiedFeed(cid) => {
                self.dispatch_core(ShellAction::UnifiedFeedStreamAction {
                    container_id: cid,
                    action_id: scry_core::STREAM_ACTION_REFRESH.to_string(),
                })
            }
            DefaultViewMessage::RevealFeedSensitive {
                container_id,
                item_key,
                tile_idx,
            } => {
                let is_priv = self.core.workspace().is_tab_private(container_id);
                self.core
                    .unified_feed_stream_mut(container_id, is_priv)
                    .reveal_sensitive_media(item_key, Some(tile_idx));
                self.feed_ui
                    .entry_or_default(container_id, is_priv)
                    .stream
                    .reveal_sensitive_media(item_key, Some(tile_idx));
                Task::none()
            }
            DefaultViewMessage::PlayFeedMediaExternal { target, is_file } => {
                let _ = self.core.play_unified_feed_external_media(&target, is_file);
                Task::none()
            }
            DefaultViewMessage::OpenFeedItem {
                source_tab_id,
                target_url,
            } => {
                if target_url.is_empty()
                    && let Some(wid) = self.core.workspace().window_containing_tab(source_tab_id)
                {
                    let _ = self.dispatch_core(ShellAction::FocusWindow(wid));
                    return self.dispatch_core(ShellAction::SelectTab {
                        window_id: Some(wid),
                        tab_id: source_tab_id,
                    });
                }
                let eff_source = if self
                    .core
                    .workspace()
                    .window_containing_tab(source_tab_id)
                    .is_some()
                {
                    Some(source_tab_id)
                } else {
                    self.focused_tree().and_then(|t| t.active_tab_id)
                };
                self.dispatch_core(ShellAction::CrossUrl(CrossUrlRequest {
                    source_tab: eff_source,
                    url: target_url,
                    mode: CrossUrlMode::OpenChild,
                }))
            }
            DefaultViewMessage::OpenFeedItemBackground {
                source_tab_id,
                target_url,
            } => {
                if target_url.trim().is_empty() {
                    return Task::none();
                }
                let eff_source = if self
                    .core
                    .workspace()
                    .window_containing_tab(source_tab_id)
                    .is_some()
                {
                    Some(source_tab_id)
                } else {
                    self.focused_tree().and_then(|t| t.active_tab_id)
                };
                self.dispatch_core(ShellAction::CrossUrl(CrossUrlRequest {
                    source_tab: eff_source,
                    url: target_url,
                    mode: CrossUrlMode::OpenChildBackground,
                }))
            }
            DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message,
            } => {
                let Some(wid) = self.core.workspace().window_containing_tab(container_id) else {
                    return Task::none();
                };
                let Some(win) = self.core.workspace().window(wid) else {
                    return Task::none();
                };
                let tree = win.tab_tree();
                let is_priv = tree.is_private_window
                    || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                let feed_items = self.collect_sorted_unified_feed_items(tree, container_id);
                let newest_first = self.core.settings().unified_feed_newest_first;
                let media_only = self.core.settings().unified_feed_media_only;
                let (card_width_mode, max_card_width) = self
                    .core
                    .effective_unified_feed_card_width_for_tree(tree, container_id);
                let search_state = self.core.search_state(container_id).cloned();
                let est_heights = {
                    let ctrl = self.feed_ui.entry_or_default(container_id, is_priv);
                    ctrl.stream.clamp_focus_index(feed_items.len());
                    estimate_unified_feed_item_heights_with_config(
                        &feed_items,
                        ctrl,
                        newest_first,
                        media_only,
                        card_width_mode,
                        max_card_width,
                        search_state.as_ref(),
                        Some(&self.media_cache),
                    )
                };
                let scroll_prefs = self.core.settings().scroll_prefs();
                let (outcome, task, focused_source_tab, synced_stream) = {
                    let ctrl = self.feed_ui.entry_or_default(container_id, is_priv);
                    ctrl.set_scroll_prefs(scroll_prefs);
                    let card_id_fn =
                        |idx: usize, _: Option<&u8>| unified_feed_card_id(container_id, idx);
                    let media_id_fn = |idx: usize, ik: u64, sub: Option<&u8>| {
                        let is_grid = feed_items.get(idx).is_some_and(|it| {
                            it.media_layout == scry_core::FeedMediaLayout::PostBodyGrid
                        });
                        let ti = sub.copied().unwrap_or(0) as usize;
                        if is_grid {
                            crate::media_grid::stream_media_tile_id(ik, ti)
                        } else if ti == 0 {
                            stream_media_id(ik)
                        } else {
                            iced::widget::Id::from(format!(
                                "vs_media_{}_{}",
                                scry_core::clamp_stream_item_key(ik),
                                ti
                            ))
                        }
                    };
                    let (out, t) = ctrl.update_with_bodies(
                        message,
                        crate::virtual_stream::VirtualStreamUpdateParams::new(
                            unified_feed_scroller_id(container_id),
                            &est_heights,
                            &card_id_fn,
                        )
                        .with_media_id(&media_id_fn),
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
                    if let Some(tile_u8) = ctrl.stream.sub_focus
                        && let Some(it) = feed_items.get(ctrl.focused_idx())
                    {
                        let _ = ctrl
                            .stream
                            .set_active_attachment_at_path(vec![it.stable_u64_key()], usize::from(tile_u8));
                    }
                    let src_tab = feed_items.get(ctrl.focused_idx()).map(|it| it.source_tab_id);
                    (out, t, src_tab, ctrl.stream.clone())
                };
                *self.core.unified_feed_stream_mut(container_id, is_priv) = synced_stream;
                self.core
                    .sync_unified_feed_media_residency(container_id, &feed_items);
                if let crate::virtual_stream::VirtualStreamOutcome::LinkClicked(url) = outcome {
                    let eff_source = focused_source_tab
                        .filter(|&sid| self.core.workspace().window_containing_tab(sid).is_some())
                        .or(Some(container_id));
                    let link_task = self.dispatch_core(ShellAction::CrossUrl(CrossUrlRequest {
                        source_tab: eff_source,
                        url,
                        mode: CrossUrlMode::OpenChild,
                    }));
                    return Task::batch(vec![task, link_task]);
                }
                task
            }
            DefaultViewMessage::EnablePlugin(pid) => {
                let out = self.core.settings_mut().set_plugin_enabled(&pid, true);
                let fx = self.core.apply_settings_outcome(out);
                self.apply_host_effects(fx)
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
        let Some(wid) =
            scry_runtime::resolve_target_window(self.core.workspace(), window_override)
        else {
            return Task::none();
        };
        match smsg {
            SearchBarMessage::QueryChanged(q) => self.dispatch_core(ShellAction::SearchQueryChanged {
                window_id: wid,
                query: q,
            }),
            SearchBarMessage::Next => self.dispatch_core(ShellAction::SearchStep {
                window_id: Some(wid),
                forward: true,
            }),
            SearchBarMessage::Prev => self.dispatch_core(ShellAction::SearchStep {
                window_id: Some(wid),
                forward: false,
            }),
            SearchBarMessage::Submit => {
                let forward = !self.core.current_modifiers().shift;
                let step_task = self.dispatch_core(ShellAction::SearchStep {
                    window_id: Some(wid),
                    forward,
                });
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                Task::batch(vec![step_task, unfocus_task])
            }
            SearchBarMessage::ToggleHighlight => {
                self.dispatch_core(ShellAction::SearchToggleHighlight { window_id: wid })
            }
            SearchBarMessage::Close => self.dispatch_core(ShellAction::SearchClose { window_id: wid }),
        }
    }

    fn handle_mouse_nav(
        &mut self,
        window_id: Option<iced::window::Id>,
        forward: bool,
    ) -> Task<ShellMessage> {
        let rid = window_id.and_then(|wid| self.to_runtime_wid(wid));
        self.dispatch_core(ShellAction::MouseNav {
            window_id: rid,
            forward,
        })
    }

    fn handle_key_pressed(
        &mut self,
        window_id: Option<iced::window::Id>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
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

        if let Some(wid) = window_id
            && self.settings_chrome.is_window(wid)
        {
            return self.dispatch_core(ShellAction::SettingsWindowKeyPressed {
                input,
                is_input_focused,
            });
        }
        if let Some(wid) = window_id
            && let Some((panel_id, _)) = self.find_detached_panel_by_window(wid)
        {
            let panel_id = panel_id.clone();
            return self.dispatch_core(ShellAction::DetachedPanelKeyPressed {
                panel_id,
                input,
                is_input_focused,
            });
        }

        let is_plain_escape = matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
            && !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command;
        if is_plain_escape
            && !self.core.settings().is_recording_keybind()
            && !self.core.has_pending_key_sequence()
        {
            if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
                self.cancel_drag_state();
                return Task::none();
            }
            if self.pending_panel_interaction.is_some()
                || self.panel_ui.values().any(DockablePanelState::is_interacting)
            {
                self.handle_dockable_panel_pointer_released();
                return Task::none();
            }
        }

        let rid = window_id.and_then(|wid| self.to_runtime_wid(wid));
        self.dispatch_core(ShellAction::KeyPressed {
            window_id: rid,
            input,
            is_input_focused,
        })
    }

    pub fn navigate_back(&mut self) -> Task<ShellMessage> {
        self.navigate_back_in_window(None)
    }

    pub fn navigate_back_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
    ) -> Task<ShellMessage> {
        let Some(wid) =
            scry_runtime::resolve_target_window(self.core.workspace(), window_override)
        else {
            return Task::none();
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return Task::none();
        };
        self.dispatch_core(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Back,
            },
        })
    }

    pub fn navigate_forward(&mut self) -> Task<ShellMessage> {
        self.navigate_forward_in_window(None)
    }

    pub fn navigate_forward_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
    ) -> Task<ShellMessage> {
        let Some(wid) =
            scry_runtime::resolve_target_window(self.core.workspace(), window_override)
        else {
            return Task::none();
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return Task::none();
        };
        self.dispatch_core(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Forward,
            },
        })
    }

    pub fn close_tab_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        if self.dragged_tab == Some(id) {
            self.cancel_drag_state();
        }
        self.dispatch_core(ShellAction::CloseTab(id))
    }

    pub fn close_child_tabs_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseChildTabs(id))
    }

    pub fn close_subtree_dead_tabs_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseSubtreeDeadTabs(id))
    }

    pub fn close_window_dead_tabs_by_id(&mut self, wid: RuntimeWindowId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseWindowDeadTabs(wid))
    }

    pub fn execute_shell_command(
        &mut self,
        current_window: Option<iced::window::Id>,
        cmd: ShellCommand,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        if cmd == ShellCommand::CloseOverlay && !self.core.has_pending_key_sequence() {
            if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
                self.cancel_drag_state();
                return Task::none();
            }
            if self.pending_panel_interaction.is_some()
                || self.panel_ui.values().any(DockablePanelState::is_interacting)
            {
                self.handle_dockable_panel_pointer_released();
                return Task::none();
            }
            if let Some(cur_wid) = current_window
                && let Some((det_panel_id, _)) = self.find_detached_panel_by_window(cur_wid)
            {
                let panel_id = det_panel_id.clone();
                return self.dispatch_core(ShellAction::PanelUi {
                    panel_id,
                    action: LogicalPanelUiAction::Close,
                });
            }
        }
        let rid = current_window.and_then(|w| self.to_runtime_wid(w));
        self.dispatch_core(ShellAction::Command {
            window_id: rid,
            command: cmd,
        })
    }

    pub fn move_tab_subtree_to_new_window(&mut self, id: TabId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::MoveTabToNewWindow(id))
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
                iced::window::Event::Unfocused => Some(ShellMessage::WindowUnfocused(window_id)),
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

        if self.core.hint_mode().active {
            subs.push(iced::event::listen_with(|event, _status, _window_id| {
                if matches!(
                    event,
                    iced::Event::Mouse(iced::mouse::Event::WheelScrolled { .. })
                ) {
                    Some(ShellMessage::CancelHintMode)
                } else {
                    None
                }
            }));
        }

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
            || self.panel_ui.values().any(DockablePanelState::is_interacting)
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
            self.views
                .subscription(
                    self.core.router(),
                    self.core.workspace(),
                    active_tab,
                    &self.media_cache,
                    self.core.settings(),
                    self.core.settings().profile().is_standalone,
                )
                .map(ShellMessage::Plugin),
        );

        if self.core.settings().profile().ipc_enabled {
            subs.push(
                ipc_incoming_subscription(
                    self.core.settings().profile().runtime_socket_path.clone(),
                )
                .map(|inc| match inc {
                    scry_runtime::IpcIncoming::ExternalOpen(req) => {
                        ShellMessage::ExternalOpen(req)
                    }
                    scry_runtime::IpcIncoming::Rpc { request, reply } => {
                        ShellMessage::IpcRpc { request, reply }
                    }
                }),
            );
        }

        if self.tab_blink.is_some() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(50))
                    .map(|_| ShellMessage::TabBlinkTick),
            );
        }

        if active_tab
            .and_then(|tid| self.core.tab_screenshot_status(tid))
            .is_some()
        {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(250))
                    .map(|_| ShellMessage::ScreenshotToastTick),
            );
        }

        if self.core.media_lightbox().is_open
            && self
                .core
                .media_lightbox()
                .current_item()
                .is_some_and(|it| it.kind == scry_core::CardMediaTileKind::Gif)
        {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(33))
                    .map(|_| ShellMessage::AsyncMediaReady),
            );
        }

        if let Some(ref tray) = self.system_tray {
            subs.push(
                iced::Subscription::run_with(
                    TrayNotifySubscriptionData(tray.event_notify()),
                    build_tray_wake_stream,
                )
                .map(|()| ShellMessage::SystemTrayWake),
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

struct TrayNotifySubscriptionData(std::sync::Arc<tokio::sync::Notify>);

impl std::hash::Hash for TrayNotifySubscriptionData {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::sync::Arc::as_ptr(&self.0).hash(state);
    }
}

fn build_tray_wake_stream(
    data: &TrayNotifySubscriptionData,
) -> impl iced::futures::Stream<Item = ()> + use<> {
    let notify = std::sync::Arc::clone(&data.0);
    iced::stream::channel(
        32,
        move |mut output: iced::futures::channel::mpsc::Sender<()>| async move {
            use iced::futures::SinkExt;
            loop {
                notify.notified().await;
                if output.send(()).await.is_err() {
                    break;
                }
            }
        },
    )
}

fn shell_action_to_iced_msg(action: ShellAction) -> Option<ShellMessage> {
    match action {
        ShellAction::PluginMessage(m) => Some(ShellMessage::Plugin(m)),
        ShellAction::Settings(ev) => Some(ShellMessage::Settings(ev)),
        ShellAction::SaveScreenshotAsPicked { tab_id, path } => {
            Some(ShellMessage::SaveScreenshotAsPicked { tab_id, path })
        }
        other => Some(ShellMessage::ShellAction(DeferredShellAction::new(other))),
    }
}

fn build_os_clipboard_read_task(
    kind: ClipboardReadKind,
    on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
    fallback_image: Option<ClipboardReadData>,
) -> Task<ShellMessage> {
    let cb = std::sync::Arc::new(std::sync::Mutex::new(Some(on_done)));
    let cb_finish = std::sync::Arc::clone(&cb);
    let finish = move |data: ClipboardReadData| -> Task<ShellMessage> {
        cb_finish
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .and_then(|f| shell_action_to_iced_msg(f(data)))
            .map(Task::done)
            .unwrap_or_else(Task::none)
    };
    match kind {
        ClipboardReadKind::Files => iced::clipboard::read(iced::clipboard::Kind::Files).then(
            move |res| {
                let data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                finish(data)
            },
        ),
        ClipboardReadKind::Text => iced::clipboard::read(iced::clipboard::Kind::Text).then(
            move |res| {
                let data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                finish(data)
            },
        ),
        ClipboardReadKind::Image => iced::clipboard::read(iced::clipboard::Kind::Image).then(
            move |res| {
                let mut data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                if data.image_png.is_none()
                    && let Some(ref fb) = fallback_image
                {
                    data = fb.clone();
                }
                finish(data)
            },
        ),
        ClipboardReadKind::TextOrImage => {
            let cb_txt = std::sync::Arc::clone(&cb);
            let cb_img = std::sync::Arc::clone(&cb);
            iced::clipboard::read(iced::clipboard::Kind::Text).then(move |res| {
                let cb_img_inner = std::sync::Arc::clone(&cb_img);
                let cb_txt_inner = std::sync::Arc::clone(&cb_txt);
                let fb_img = fallback_image.clone();
                resolve_clipboard_text_or_fallback(
                    res.ok(),
                    move || {
                        iced::clipboard::read(iced::clipboard::Kind::Image).then(move |img_res| {
                            let mut data = img_res
                                .ok()
                                .map(|arc| clipboard_content_to_read_data(&arc))
                                .unwrap_or_default();
                            if data.image_png.is_none()
                                && let Some(ref fb) = fb_img
                            {
                                data = fb.clone();
                            }
                            cb_img_inner
                                .lock()
                                .ok()
                                .and_then(|mut g| g.take())
                                .and_then(|f| shell_action_to_iced_msg(f(data)))
                                .map(Task::done)
                                .unwrap_or_else(Task::none)
                        })
                    },
                    move |txt_data| {
                        cb_txt_inner
                            .lock()
                            .ok()
                            .and_then(|mut g| g.take())
                            .and_then(|f| shell_action_to_iced_msg(f(txt_data)))
                            .map(Task::done)
                            .unwrap_or_else(Task::none)
                    },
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
            ..Default::default()
        },
        iced::clipboard::Content::Files(files) => ClipboardReadData {
            files: files
                .iter()
                .cloned()
                .map(scry_runtime::normalize_local_file_path)
                .collect(),
            ..Default::default()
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
                image_png: png,
                ..Default::default()
            }
        }
        _ => ClipboardReadData::default(),
    }
}

#[cfg(test)]
mod tray_wayland_tests {
    use super::*;

    #[test]
    fn window_settings_disables_exit_on_close_request_for_tray_interception() {
        let settings = BrowserShell::window_settings(
            "scry",
            1280.0,
            800.0,
            iced::window::Position::Centered,
            scry_core::AppIconVariant::Dark,
            true,
        );
        assert!(
            !settings.exit_on_close_request,
            "iced window settings must set exit_on_close_request: false so WindowCloseRequested reaches BrowserShell::update"
        );
    }

    #[test]
    fn wayland_tray_hide_closes_os_window_without_quitting_and_restore_rebinds_new_os_window() {
        let sb = scry_core::TestSandbox::new("iced_wayland_tray_close_reopen");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sb.path());
        let (mut shell, _) = BrowserShell::from_boot(profile, ViewRouter::new(), None, false, None);
        shell.tray_hide_closes_os_windows = true;
        shell.primary_os_window_opened = true;
        let primary_rid = shell.core.workspace().primary_id().expect("primary rid");
        let initial_wid = shell.to_iced_wid(primary_rid).expect("initial iced wid");

        // Simulate Wayland HideToTray closing the OS window (recorded in tray_hidden_os_windows).
        shell.tray_hidden_os_windows.insert(initial_wid);
        shell.tray_hidden_os_window_rids.insert(primary_rid);
        shell.core.set_hidden_in_tray(true);

        // WindowClosed for a tray-hidden OS window must NOT quit or remove the workspace window.
        let _ = shell.update(ShellMessage::WindowClosed(initial_wid));
        assert!(
            !shell.quitting,
            "Tray-hidden Wayland WindowClosed must not set quitting"
        );
        assert_eq!(shell.core.workspace().len(), 1);
        assert!(shell.tray_hidden_os_windows.is_empty());

        // RestoreFromTray must re-open and bind a fresh OS window ID for primary_rid.
        let _ = shell.dispatch_core(ShellAction::RestoreFromTray);
        assert!(!shell.core.is_hidden_in_tray());
        assert!(shell.tray_hidden_os_window_rids.is_empty());
        let restored_wid = shell.to_iced_wid(primary_rid).expect("restored iced wid");
        assert_ne!(
            restored_wid, initial_wid,
            "Wayland RestoreFromTray must open and bind a fresh OS window ID"
        );

        // Now with close_to_tray disabled, WindowCloseRequested on restored_wid must quit cleanly.
        let _ = shell.update(ShellMessage::WindowCloseRequested(restored_wid));
        assert!(
            shell.quitting,
            "WindowCloseRequested with close_to_tray=false must quit cleanly"
        );
    }

    #[test]
    fn wayland_start_minimized_and_double_hide_do_not_leak_or_duplicate_windows() {
        let sb = scry_core::TestSandbox::new("iced_wayland_start_min_double_hide");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sb.path());
        let (mut shell, _) = BrowserShell::from_boot(profile, ViewRouter::new(), None, false, None);
        shell.tray_hide_closes_os_windows = true;
        assert!(!shell.primary_os_window_opened);

        // HideToTray before primary_os_window_opened must NOT leak synthetic IDs into tray_hidden_os_windows.
        shell.core.set_hidden_in_tray(true);
        let _ = shell.apply_host_effects_with_policy(
            scry_runtime::HostEffects {
                hide_to_tray: true,
                ..Default::default()
            },
            false,
            false,
        );
        assert!(shell.tray_hidden_os_windows.is_empty());
        assert!(shell.tray_hidden_os_window_rids.is_empty());

        // RestoreFromTray opens the primary window exactly once (setting primary_os_window_opened = true).
        let _ = shell.dispatch_core(ShellAction::RestoreFromTray);
        assert!(shell.primary_os_window_opened);
        assert!(shell.tray_hidden_os_window_rids.is_empty());
    }
}
