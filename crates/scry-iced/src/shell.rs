use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use scry_core::{
    CompiledKeybinds, CompiledPluginKeybinds, ContainerViewMode, DomainKey, DomainNamedKey,
    ExternalOpenRequest, FeedItem, HistoryDirection, HistoryPruneOp, KeyPressInput,
    MediaExpansionMode, PluginTabStore, ShellCommand, ShellSettings, ShellTabKind,
    StreamScrollTarget, SubtreeDropPos, TabId, TabModifyOp, TabTree, TreeArrange, WindowGeometry,
    WorkspaceEffects, WorkspaceWindow,
};
use scry_runtime::{
    ClipboardPayload, HostCapabilities, HostEffects, LogicalPanelId, LogicalPanelUiAction,
    RuntimeCliOutcome, ScrollAlignMode, ScrollOp, ScrollSlot, ShellAction, ShellBoot, ShellCore,
    ShellFocusRequest, matching_feed_item_indices, resolve_and_dispatch_cli,
};
use iced::widget::{Space, column, container, mouse_area, row};
use iced::{Element, Length, Subscription, Task, Widget};

use crate::default_views::{
    DefaultViewMessage, UnifiedFeedViewContext, build_container_mode_bar_from_model,
    estimate_unified_feed_item_heights_with_config, unified_feed_card_id,
    unified_feed_scroller_id, view_blank_tab_from_model, view_container_overview_from_rows,
    view_container_unified_feed, view_dormant_plugin_tab_from_model,
    view_unclaimed_url_tab_from_model,
};
use crate::dockable_panel::{
    DockableDragOutcome, DockablePanelAction, DockablePanelId, DockablePanelState,
    view_detached_panel, view_docked_panel,
};
use crate::input_capture::{
    capture_focused_keyboard, focus_and_select_all, key_press_input_from_iced,
};
use crate::ipc::{ipc_listener_subscription, try_forward_for_profile};
use crate::media::{MediaCache, MediaCacheEpoch, stream_media_id};
use crate::plugin::{
    ClipboardReadData, ClipboardReadKind, CrossUrlMode, CrossUrlRequest, PluginEvent,
    PluginHeaderContext, PluginRoute, PluginUpdateContext, PluginViewContext,
    RegisteredPluginTypes, SYSTEM_PLUGIN_ID, SettingsStatus, clipboard_payload_to_iced,
    modifiers_to_core,
};
use crate::profile::{ShellProfile, execute_file_dialog_spec};
use crate::router::{
    IcedPreprocessedMessage, IcedViewTable, RouterHeaderAction, RouterMessage, ViewRouter,
    ViewRouterMut, ViewRouterRef, plugin_task_to_iced,
};
use crate::scroll_ops::scroll_expanded_media_into_view_animated;
use crate::search_bar::{
    SearchBar, SearchBarMessage, SearchStatus, TabSearchState, bottom_search_input_id,
};
use crate::settings_controller::{
    IcedSettingsChrome, SettingsController, SettingsEvent, SettingsOutcome, SettingsSurface,
    ShellSettingsMessage,
};
use crate::settings_view::PendingSettingsReset;
use crate::sidebar::{
    DropPosition, DropTarget, Sidebar, SidebarMessage, TabBlinkState, sidebar_tab_row_id,
    sidebar_tabs_scrollable_id, sidebar_url_input_id, tab_rename_input_id,
};
use crate::theme::{AppPalette, palette_to_iced_theme};
use crate::virtual_stream::VirtualStreamController;
use crate::workspace::{RuntimeWindowId, ShellWorkspace, WindowChrome, WindowIdBijection};

const MIN_SIDEBAR_WIDTH: f32 = 140.0;
const MAX_SIDEBAR_WIDTH: f32 = 700.0;

#[derive(Debug, Clone)]
pub enum ShellMessage {
    Sidebar(SidebarMessage<RouterHeaderAction>),
    SearchBar(SearchBarMessage),
    DefaultView(DefaultViewMessage),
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
    pub(crate) window_ids: WindowIdBijection,
    pub(crate) window_positions: HashMap<RuntimeWindowId, iced::Point>,
    pub(crate) window_scale_factors: HashMap<iced::window::Id, f32>,
    pub(crate) primary_os_window_opened: bool,
    pub(crate) media_cache: MediaCache,
    pub(crate) panel_ui: HashMap<DockablePanelId, DockablePanelState>,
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
    pub(crate) empty_unified_feed: VirtualStreamController<u8>,
    pub(crate) last_clipboard_content: Option<iced::clipboard::Content>,
    pub(crate) captured_plugin_tasks: Option<Vec<scry_runtime::PluginTask<RouterMessage>>>,
}

impl Drop for BrowserShell {
    fn drop(&mut self) {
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
                    .unwrap_or(scry_core::DEFAULT_UI_FONT_SIZE_PT);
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
        Self::from_boot(profile, router, None, false)
    }

    pub fn new_private(profile: ShellProfile, router: ViewRouter) -> (Self, Task<ShellMessage>) {
        Self::from_boot(profile, router, None, true)
    }

    pub fn new_with_tree(
        profile: ShellProfile,
        router: ViewRouter,
        tab_tree: TabTree<PluginRoute>,
    ) -> (Self, Task<ShellMessage>) {
        Self::from_boot(profile, router, Some(tab_tree), false)
    }

    fn from_boot(
        profile: ShellProfile,
        router: ViewRouter,
        initial_tree: Option<TabTree<PluginRoute>>,
        private_window: bool,
    ) -> (Self, Task<ShellMessage>) {
        let profile = Self::ensure_iced_toolkit_profile(profile);
        let (runtime, mut views, custom_containers) = router.into_parts();
        let mut boot = ShellBoot::new(profile, runtime)
            .with_capabilities(HostCapabilities::desktop())
            .with_custom_container_plugins(custom_containers)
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
            window_ids: WindowIdBijection::default(),
            window_positions: HashMap::new(),
            window_scale_factors: HashMap::new(),
            primary_os_window_opened: false,
            media_cache,
            panel_ui: HashMap::new(),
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
            empty_unified_feed: VirtualStreamController::new(),
            last_clipboard_content: None,
            captured_plugin_tasks: None,
        };

        shell.sync_smooth_scrolling_prefs();
        let boot_task =
            shell.apply_host_effects_with_policy(boot_fx, open_multi_os_windows, false);
        (shell, boot_task)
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
        if core_data.text.is_some() || core_data.image_png.is_some() {
            return Some(core_data);
        }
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

    pub fn set_progressive_media(&mut self, enabled: bool) {
        self.media_cache.set_progressive_async(enabled);
    }

    pub fn dockable_panel(&self, plugin_id: &str, panel_key: &str) -> Option<&DockablePanelState> {
        let ws_id = DockablePanelId::new(plugin_id, panel_key);
        if let Some(st) = self.panel_ui.get(&ws_id) {
            return Some(st);
        }
        let active_tid = self.focused_tree().and_then(|t| t.active_tab_id)?;
        self.panel_ui
            .get(&DockablePanelId::for_tab(plugin_id, panel_key, active_tid))
    }

    pub fn dockable_panel_mut(
        &mut self,
        plugin_id: &str,
        panel_key: &str,
    ) -> Option<&mut DockablePanelState> {
        self.panel_ui_dirty = true;
        let ws_id = DockablePanelId::new(plugin_id, panel_key);
        if self.panel_ui.contains_key(&ws_id) {
            return self.panel_ui.get_mut(&ws_id);
        }
        let active_tid = self.focused_tree().and_then(|t| t.active_tab_id)?;
        self.panel_ui
            .get_mut(&DockablePanelId::for_tab(plugin_id, panel_key, active_tid))
    }

    pub fn dockable_panel_for_tab(
        &self,
        plugin_id: &str,
        panel_key: &str,
        tab_id: TabId,
    ) -> Option<&DockablePanelState> {
        self.panel_ui
            .get(&DockablePanelId::for_tab(plugin_id, panel_key, tab_id))
    }

    pub fn dockable_panel_for_tab_mut(
        &mut self,
        plugin_id: &str,
        panel_key: &str,
        tab_id: TabId,
    ) -> Option<&mut DockablePanelState> {
        self.panel_ui_dirty = true;
        self.panel_ui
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
        let (main_id, open_task) = iced::window::open(Self::window_settings(
            &self.core.settings().profile().app_id,
            geom.width,
            geom.height,
            iced::window::Position::Centered,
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

    fn flush_dirty_panel_ui_to_core(&mut self) {
        if !self.panel_ui_dirty {
            return;
        }
        self.panel_ui_dirty = false;
        for (pid, ui_st) in &self.panel_ui {
            let logical_id = pid.to_logical();
            let entry = self.core.dockable_panels_mut().entry(logical_id).or_default();
            ui_st.sync_to_logical(entry);
        }
    }

    fn sync_panel_ui_from_core(
        &mut self,
        opened_auxiliary_panels: &[LogicalPanelId],
    ) -> Task<ShellMessage> {
        let mut tasks = Vec::new();
        let can_detach = self.can_detach_panels();

        let existing_keys: Vec<DockablePanelId> = self.panel_ui.keys().cloned().collect();
        for pid in existing_keys {
            let logical_id = pid.to_logical();
            if !self.core.dockable_panels().contains_key(&logical_id)
                && let Some(mut removed) = self.panel_ui.remove(&pid)
                && let Some(wid) = removed.detached_window_id.take()
            {
                tasks.push(iced::window::close(wid));
            }
        }

        let core_ids: Vec<LogicalPanelId> = self.core.dockable_panels().keys().cloned().collect();
        for logical_id in core_ids {
            let Some(logical_st) = self.core.dockable_panels().get(&logical_id).cloned() else {
                continue;
            };
            let focus_existing = opened_auxiliary_panels.contains(&logical_id);
            let pid = DockablePanelId::from_logical(&logical_id);
            let ui_st = self
                .panel_ui
                .entry(pid.clone())
                .or_insert_with(|| DockablePanelState::from_logical(&logical_st));
            let is_interacting = ui_st.is_interacting();
            if !is_interacting {
                ui_st.sync_from_logical(&logical_st);
            } else {
                ui_st.is_open = logical_st.is_open;
                ui_st.is_detached = logical_st.is_detached;
                ui_st.always_on_top = logical_st.always_on_top;
                ui_st.is_collapsed = logical_st.is_collapsed;
                ui_st.opened_in_private = logical_st.opened_in_private;
                ui_st.pinned_tab_id = logical_st.pinned_tab_id;
                if !ui_st.is_open {
                    ui_st.end_pointer_interaction();
                }
            }
            if !can_detach {
                ui_st.is_detached = false;
            }
            tasks.push(self.sync_detached_panel_window(&pid, focus_existing));
        }
        Task::batch(tasks)
    }

    fn sync_feed_ui_from_core(&mut self) {
        let wheel = self.core.settings().smooth_wheel_scrolling;
        let kb = self.core.settings().smooth_keyboard_scrolling;
        self.empty_unified_feed.set_smooth_scrolling(wheel, kb);

        let retained_closed = self.core.workspace().retained_closed_tab_ids();
        let priv_live = self.core.workspace().all_private_live_tab_ids();

        let existing_live: Vec<TabId> = self.feed_ui.iter_live().map(|(id, _)| id).collect();
        for tid in existing_live {
            if !self.core.unified_feeds().contains_live(tid) {
                if self.core.unified_feeds().contains_stashed(tid) {
                    let is_priv = self.core.unified_feeds().is_tab_private(tid);
                    self.feed_ui.stash_tab(tid, is_priv);
                } else {
                    self.feed_ui.remove(tid);
                }
            }
        }

        let core_live: Vec<(TabId, scry_core::VirtualStream<u8>)> = self
            .core
            .unified_feeds()
            .iter_live()
            .map(|(tid, st)| (tid, st.clone()))
            .collect();
        for (cid, core_stream) in core_live {
            let is_priv = priv_live.contains(&cid);
            let ctrl = self.feed_ui.activate_or_open(cid, is_priv, false);
            ctrl.set_smooth_scrolling(wheel, kb);
            ctrl.stream.focused_idx = core_stream.focused_idx;
            ctrl.stream.sub_focus = core_stream.sub_focus;
            ctrl.stream.selection = core_stream.selection;
            ctrl.stream.expanded_media = core_stream.expanded_media;
            ctrl.stream.zoomed_media = core_stream.zoomed_media;
            ctrl.stream.revealed_sensitive_media = core_stream.revealed_sensitive_media;
            ctrl.stream.expanded_bodies = core_stream.expanded_bodies;
            ctrl.stream.expanded_filter_stubs = core_stream.expanded_filter_stubs;
            ctrl.stream.jump_list = core_stream.jump_list;
            if core_stream.suppress_next_scroll_focus_clamp {
                ctrl.stream.scroll_y = core_stream.scroll_y;
                ctrl.stream.suppress_next_scroll_focus_clamp = true;
            }
            if core_stream.viewport_width > 0.0 {
                ctrl.stream.viewport_width = core_stream.viewport_width;
            }
            if core_stream.viewport_height > 0.0 {
                ctrl.stream.viewport_height = core_stream.viewport_height;
            }
        }

        self.feed_ui.sync_live_private_tabs(&priv_live);
        self.feed_ui.prune_closed(&retained_closed);
    }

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

        // 1. Closed OS browser windows
        for wid in &fx.closed_windows {
            self.window_positions.remove(wid);
            self.last_scrolled_sidebar_tabs.remove(wid);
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
            let was_primary_opened = self.primary_os_window_opened;
            let main_task = self.ensure_main_window_opened();
            tasks.push(main_task);

            for (idx, (rid, geom)) in fx.opened_windows.iter().copied().enumerate() {
                if !was_primary_opened && idx == 0 && Some(rid) == self.core.workspace().primary_id()
                {
                    continue;
                }
                let w = geom.width.max(480.0);
                let h = geom.height.max(360.0);
                let (real_wid, open_task) = iced::window::open(Self::window_settings(
                    &self.core.settings().profile().app_id,
                    w,
                    h,
                    iced::window::Position::Default,
                ));
                self.bind_os_window_id(rid, real_wid);
                tasks.push(open_task.map(ShellMessage::AppWindowOpened));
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

        for (cid, op) in fx.unified_feed_scroll_ops {
            tasks.push(self.execute_unified_feed_scroll_op(cid, op));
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
                ShellFocusRequest::SettingsSearchInput { is_window } => {
                    tasks.push(focus_and_select_all(
                        crate::settings_view::settings_search_input_id(is_window),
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
        if let Some(internal_clip) = self.core.sandbox_clipboard().cloned()
            && !self.core.capabilities().image_clipboard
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
        for fut in fx.settings_async_tasks {
            tasks.push(Task::future(fut).map(ShellMessage::Settings));
        }

        self.views
            .sync_before_view(self.core.router(), &mut self.media_cache);
        self.sync_active_unified_feed_bodies();
        Task::batch(tasks)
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
                let on_picked = std::sync::Arc::new(std::sync::Mutex::new(Some(on_picked)));
                self.tasks.push(
                    Task::perform(execute_file_dialog_spec(spec), move |picked| {
                        on_picked
                            .lock()
                            .ok()
                            .and_then(|mut g| g.take())
                            .and_then(|cb| shell_action_to_iced_msg(cb(picked)))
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

        let cached_text_clip = self.resolve_cached_clipboard_read(ClipboardReadKind::Text);
        let cached_image_clip = self.resolve_cached_clipboard_read(ClipboardReadKind::Image);
        let (mut tasks, immediate_actions) = {
            let policy = self.core.host_effect_policy();
            let mut adapter = IcedHostEffectAdapter {
                views: &self.views,
                router: self.core.router(),
                settings: self.core.settings(),
                settings_chrome: &self.settings_chrome,
                media_cache: &self.media_cache,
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

    // --- DockablePanel OS Window Hosting & Pointer Drag/Resize ---

    fn find_detached_panel_by_window(
        &self,
        window_id: iced::window::Id,
    ) -> Option<(&DockablePanelId, &DockablePanelState)> {
        self.panel_ui
            .iter()
            .find(|(_, st)| st.is_open && st.detached_window_id == Some(window_id))
    }

    fn sync_detached_panel_window(
        &mut self,
        panel_id: &DockablePanelId,
        focus_existing: bool,
    ) -> Task<ShellMessage> {
        let app_id_base = self.core.settings().profile().app_id.clone();
        let occupied_positions: Vec<iced::Point> = self
            .panel_ui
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
        let can_detach = self.can_detach_panels();
        let Some(st) = self.panel_ui.get_mut(panel_id) else {
            return Task::none();
        };
        if st.is_open && st.is_detached && can_detach {
            if let Some(existing_wid) = st.detached_window_id {
                return if focus_existing {
                    iced::window::gain_focus(existing_wid)
                } else {
                    Task::none()
                };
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
                if let Some(slot) = self.core.dockable_panels_mut().get_mut(&panel_id.to_logical())
                {
                    slot.detached_pos = Some((pt.x, pt.y));
                }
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
            let app_id_full = crate::settings_controller::format_linux_window_application_id(
                &format!("panel-{}", panel_id.panel_key),
                &app_id_base,
            );
            let (win_id, open_task) = iced::window::open(iced::window::Settings {
                size: iced::Size::new(w, h),
                min_size: Some(iced::Size::new(
                    st.min_width.max(160.0),
                    st.min_height.max(120.0),
                )),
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

    fn resolve_ui_panel_id(
        &self,
        window_id: Option<iced::window::Id>,
        panel_id: DockablePanelId,
    ) -> DockablePanelId {
        if self.panel_ui.contains_key(&panel_id) || panel_id.tab_id.is_some() {
            return panel_id;
        }
        let active_tab = window_id
            .and_then(|wid| self.window(wid))
            .or_else(|| self.core.workspace().focused_window())
            .and_then(|w| w.active_tab_id());
        if let Some(tid) = active_tab {
            let scoped = DockablePanelId::for_tab(&panel_id.plugin_id, &panel_id.panel_key, tid);
            if self.panel_ui.contains_key(&scoped) {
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
        self.flush_dirty_panel_ui_to_core();
        let panel_id = self.resolve_ui_panel_id(window_id, panel_id);
        match action {
            DockablePanelAction::StartDrag => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.resizing_origin = None;
                }
                self.pending_panel_interaction = Some((panel_id, false));
                Task::none()
            }
            DockablePanelAction::StartResize => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.dragging_offset = None;
                }
                self.pending_panel_interaction = Some((panel_id, true));
                Task::none()
            }
            DockablePanelAction::TogglePin => {
                if let Some(wid) = window_id
                    && self.is_app_window(wid)
                    && self.focused_window_id() != Some(wid)
                {
                    self.focus_app_window(wid);
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id: panel_id.to_logical(),
                    action: LogicalPanelUiAction::TogglePin,
                })
            }
            DockablePanelAction::ToggleCollapse => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.end_pointer_interaction();
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id: panel_id.to_logical(),
                    action: LogicalPanelUiAction::ToggleCollapse,
                })
            }
            DockablePanelAction::ToggleAlwaysOnTop => {
                let det_wid = self
                    .panel_ui
                    .get(&panel_id)
                    .and_then(|st| st.detached_window_id);
                let task = self.dispatch_core(ShellAction::PanelUi {
                    panel_id: panel_id.to_logical(),
                    action: LogicalPanelUiAction::ToggleAlwaysOnTop,
                });
                let always_on_top = self
                    .panel_ui
                    .get(&panel_id)
                    .is_some_and(|st| st.always_on_top);
                if let Some(wid) = det_wid {
                    let level = if always_on_top {
                        iced::window::Level::AlwaysOnTop
                    } else {
                        iced::window::Level::Normal
                    };
                    return Task::batch(vec![task, iced::window::set_level(wid, level)]);
                }
                task
            }
            DockablePanelAction::ToggleDetach => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.end_pointer_interaction();
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id: panel_id.to_logical(),
                    action: LogicalPanelUiAction::ToggleDetach,
                })
            }
            DockablePanelAction::Close => {
                if self
                    .pending_panel_interaction
                    .as_ref()
                    .is_some_and(|(pid, _)| pid == &panel_id)
                {
                    self.pending_panel_interaction = None;
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id: panel_id.to_logical(),
                    action: LogicalPanelUiAction::Close,
                })
            }
        }
    }

    fn handle_dockable_panel_cursor_moved(
        &mut self,
        window_id: iced::window::Id,
        position: iced::Point,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let (win_w, win_h) = self
            .window(window_id)
            .or_else(|| self.core.workspace().focused_window())
            .map(|w| (w.geometry.width, w.geometry.height))
            .unwrap_or((1280.0, 800.0));

        if let Some((pending_id, is_resize)) = self.pending_panel_interaction.take() {
            if let Some(st) = self.panel_ui.get_mut(&pending_id) {
                if is_resize {
                    st.start_resize_at(position);
                } else {
                    st.start_drag_at(position, win_w, win_h);
                }
            }
            return Task::none();
        }

        let active_id = self
            .panel_ui
            .iter()
            .find_map(|(id, st)| st.is_interacting().then(|| id.clone()));
        let Some(panel_id) = active_id else {
            return Task::none();
        };

        let outcome = if let Some(st) = self.panel_ui.get_mut(&panel_id) {
            st.on_cursor_moved(position, win_w, win_h)
        } else {
            DockableDragOutcome::None
        };

        if let Some(st) = self.panel_ui.get(&panel_id)
            && let Some(logical) = self.core.dockable_panels_mut().get_mut(&panel_id.to_logical())
        {
            st.sync_to_logical(logical);
        }

        if matches!(outcome, DockableDragOutcome::AutoDetach) && self.can_detach_panels() {
            return self.dispatch_core(ShellAction::PanelUi {
                panel_id: panel_id.to_logical(),
                action: LogicalPanelUiAction::ToggleDetach,
            });
        }
        Task::none()
    }

    fn handle_dockable_panel_pointer_released(&mut self) {
        self.pending_panel_interaction = None;
        let mut interacted_ids = Vec::new();
        for (id, st) in &mut self.panel_ui {
            if st.end_pointer_interaction() {
                interacted_ids.push((id.clone(), st.position, st.width, st.height));
            }
        }
        for (id, pos_opt, w, h) in interacted_ids {
            let logical_id = id.to_logical();
            if let Some(pos) = pos_opt {
                let _ = self.core.dispatch(ShellAction::PanelUi {
                    panel_id: logical_id.clone(),
                    action: LogicalPanelUiAction::SetDockedPosition { x: pos.x, y: pos.y },
                });
            }
            let _ = self.core.dispatch(ShellAction::PanelUi {
                panel_id: logical_id,
                action: LogicalPanelUiAction::Resize {
                    width: w,
                    height: h,
                },
            });
        }
    }

    // --- UnifiedFeed & Container Helpers ---

    pub fn active_plugin_for_tree<'a>(
        &'a self,
        tab_tree: &'a TabTree<PluginRoute>,
    ) -> Option<&'a str> {
        let active = tab_tree.get_active_tab()?;
        match &active.kind {
            ShellTabKind::View(route) => {
                if route.plugin_id == SYSTEM_PLUGIN_ID {
                    None
                } else if self.core.router().is_plugin_enabled(
                    &route.plugin_id,
                    self.core.settings(),
                    self.core.settings().profile().is_standalone,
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
                    self.core
                        .homogeneous_container_plugin(tab_tree, active.id)
                        .map(|(pid, _)| pid)
                } else {
                    None
                }
            }
            ShellTabKind::Blank => None,
        }
    }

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
            .core
            .homogeneous_container_plugin(tab_tree, container_id)
            .is_some();
        let explicit_mode = tab_tree.container_view_mode(container_id);
        let has_feed_items = match explicit_mode {
            ContainerViewMode::UnifiedFeed | ContainerViewMode::FolderOverview => false,
            ContainerViewMode::PluginMerged if can_plugin_merge => false,
            _ if can_plugin_merge => false,
            _ => self.core.router().has_any_feed_items(
                self.core.workspace(),
                tab_tree,
                container_id,
                self.core.media_store(),
                self.core.settings(),
                self.core.settings().profile().is_standalone,
            ),
        };
        Some(scry_runtime::resolve_container_view_mode(
            explicit_mode,
            can_plugin_merge,
            has_feed_items,
        ))
    }

    fn collect_sorted_unified_feed_items(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        self.core
            .collect_sorted_unified_feed_items_for_tree(tab_tree, container_id)
    }

    fn execute_unified_feed_scroll_op(
        &mut self,
        container_id: TabId,
        op: ScrollOp,
    ) -> Task<ShellMessage> {
        let Some(wid) = self.core.workspace().window_containing_tab(container_id) else {
            return Task::none();
        };
        let Some((feed_items, is_priv)) = self.core.workspace().window(wid).map(|win| {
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
        let scroller = unified_feed_scroller_id(container_id);
        let card_id_fn = move |idx: usize, _: Option<&u8>| unified_feed_card_id(container_id, idx);
        let map_msg_fn = move |m| {
            ShellMessage::DefaultView(DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message: m,
            })
        };
        let smooth_kb = self.core.settings().smooth_keyboard_scrolling;
        let ctrl = self.feed_ui.entry_or_default(container_id, is_priv);
        let task = match op {
            ScrollOp::SnapTop => ctrl.scroll_to_target(
                StreamScrollTarget::SnapStart,
                scroller,
                card_id_fn,
                map_msg_fn,
            ),
            ScrollOp::SnapBottom => ctrl.scroll_to_target(
                StreamScrollTarget::SnapEnd,
                scroller,
                card_id_fn,
                map_msg_fn,
            ),
            ScrollOp::ScrollBy(delta) => iced::widget::operation::scrollable::scroll_by(
                scroller,
                iced::widget::operation::scrollable::AbsoluteOffset { x: 0.0, y: delta },
                crate::scroll_ops::scroll_animation(smooth_kb),
            ),
            ScrollOp::ScrollToY(y) => {
                ctrl.stream.scroll_y = y;
                ctrl.stream.pending_scroll_realign = None;
                ctrl.stream.suppress_next_scroll_focus_clamp = true;
                iced::widget::operation::scrollable::scroll_to(
                    scroller,
                    iced::widget::operation::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(y),
                    },
                    crate::scroll_ops::scroll_animation(smooth_kb),
                )
            }
            ScrollOp::AlignItem {
                item_key,
                sub_path,
                slot: slot @ (ScrollSlot::Media | ScrollSlot::MediaAttachment(_)),
                mode,
            } => {
                let index = feed_items
                    .iter()
                    .position(|it| it.stable_u64_key() == item_key)
                    .unwrap_or_else(|| ctrl.stream.focused_idx.min(len - 1));
                let is_grid = feed_items
                    .get(index)
                    .is_some_and(|it| it.media_layout == scry_core::FeedMediaLayout::PostBodyGrid);
                let tile_idx = sub_path
                    .as_deref()
                    .and_then(|p| p.first().copied())
                    .map(|v| v as usize)
                    .unwrap_or_else(|| slot.media_attachment_index());
                let media_widget_id = if is_grid {
                    crate::media_grid::stream_media_tile_id(item_key, tile_idx)
                } else if tile_idx == 0 {
                    stream_media_id(item_key)
                } else {
                    iced::widget::Id::from(format!(
                        "vs_media_{}_{}",
                        scry_core::clamp_stream_item_key(item_key),
                        tile_idx
                    ))
                };
                let (is_expanded, is_selected) = match mode {
                    ScrollAlignMode::ExpandedMedia {
                        is_expanded,
                        is_selected,
                    } => (is_expanded, is_selected),
                    _ => (true, true),
                };
                scroll_expanded_media_into_view_animated(
                    scroller,
                    media_widget_id,
                    Some(unified_feed_card_id(container_id, index)),
                    is_expanded,
                    is_selected,
                    smooth_kb,
                )
            }
            ScrollOp::AlignItem {
                item_key, mode, ..
            } => {
                let index = feed_items
                    .iter()
                    .position(|it| it.stable_u64_key() == item_key)
                    .unwrap_or_else(|| ctrl.stream.focused_idx.min(len - 1));
                let target = match mode {
                    ScrollAlignMode::AlignEdge { align_top } => StreamScrollTarget::AlignEdge {
                        index,
                        sub_key: None,
                        align_top,
                    },
                    ScrollAlignMode::FocusStep { is_down } => StreamScrollTarget::FocusStep {
                        index,
                        sub_key: None,
                        is_down,
                    },
                    ScrollAlignMode::ExpandedCard
                    | ScrollAlignMode::CollapsedCard
                    | ScrollAlignMode::ExpandedMedia { .. } => StreamScrollTarget::FocusStep {
                        index,
                        sub_key: None,
                        is_down: true,
                    },
                };
                ctrl.scroll_to_target(target, scroller, card_id_fn, map_msg_fn)
            }
        };
        ctrl.hydrate_bodies(len, |idx| {
            feed_items
                .get(idx)
                .map(|it| (it.stable_u64_key(), Cow::Borrowed(it.body_summary.as_str())))
        });
        task
    }

    fn hydrate_unified_feed_for_container(&mut self, container_id: TabId) {
        let Some(wid) = self.core.workspace().window_containing_tab(container_id) else {
            return;
        };
        let Some((feed_items, is_priv)) = self.core.workspace().window(wid).and_then(|win| {
            let tree = win.tab_tree();
            (self.resolved_container_view_mode(tree, container_id)
                == Some(ContainerViewMode::UnifiedFeed))
                .then(|| {
                    let priv_flag = tree.is_private_window
                        || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                    (
                        self.collect_sorted_unified_feed_items(tree, container_id),
                        priv_flag,
                    )
                })
        }) else {
            return;
        };
        let _ = self.core.unified_feed_stream_mut(container_id, is_priv);
        let wheel = self.core.settings().smooth_wheel_scrolling;
        let kb = self.core.settings().smooth_keyboard_scrolling;
        let ctrl = self.feed_ui.entry_or_default(container_id, is_priv);
        ctrl.set_smooth_scrolling(wheel, kb);
        ctrl.hydrate_bodies(feed_items.len(), |idx| {
            feed_items
                .get(idx)
                .map(|it| (it.stable_u64_key(), Cow::Borrowed(it.body_summary.as_str())))
        });
    }

    fn sync_active_unified_feed_bodies(&mut self) {
        let active_cids: Vec<TabId> = self
            .core
            .workspace()
            .window_ids()
            .iter()
            .filter_map(|&wid| {
                let win = self.core.workspace().window(wid)?;
                let tid = win.active_tab_id()?;
                (self.resolved_container_view_mode(win.tab_tree(), tid)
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
            .unified_feed_focused_idx(container_id)
            .unwrap_or(0)
            .min(feed_items.len().saturating_sub(1));
        let current_match_idx = matches.iter().position(|&idx| idx == focused_idx);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx,
        }
    }

    pub fn unified_feed_search_status(&self, container_id: TabId) -> SearchStatus {
        let Some(query) = self.core.search_state(container_id).map(|s| s.query.as_str()) else {
            return SearchStatus::default();
        };
        let Some(wid) = self.core.workspace().window_containing_tab(container_id) else {
            return SearchStatus::default();
        };
        let Some(win) = self.core.workspace().window(wid) else {
            return SearchStatus::default();
        };
        self.unified_feed_search_status_for_tree(win.tab_tree(), container_id, query)
    }

    pub fn unified_feed_focused_idx(&self, container_id: TabId) -> Option<usize> {
        self.core
            .unified_feed_stream(container_id)
            .map(|s| s.focused_idx)
            .or_else(|| {
                self.feed_ui
                    .get(container_id)
                    .map(VirtualStreamController::focused_idx)
            })
    }

    pub fn unified_feed_scroll_y(&self, container_id: TabId) -> Option<f32> {
        self.feed_ui.get(container_id).map(|c| c.stream.scroll_y)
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
            .map(|c| c.root_media_expansion_mode(item_key))
            .or_else(|| {
                self.feed_ui
                    .get(container_id)
                    .map(|c| c.stream.root_media_expansion_mode(item_key))
            })
    }

    pub fn unified_feed_hydrated_body_count(&self, container_id: TabId) -> Option<usize> {
        self.feed_ui
            .get(container_id)
            .map(|c| c.body_pool.len())
    }

    // --- Theme & Window Titles ---

    pub fn global_palette(&self) -> AppPalette {
        self.settings_chrome.global_palette(self.core.settings())
    }

    pub fn content_palette_for_plugin(&self, plugin_id: Option<&str>) -> AppPalette {
        self.settings_chrome
            .content_palette(self.core.settings(), plugin_id)
    }

    pub fn content_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        self.content_palette_for_plugin(self.active_plugin_for_tree(tab_tree))
    }

    pub fn sidebar_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        self.settings_chrome
            .sidebar_palette(self.core.settings(), self.active_plugin_for_tree(tab_tree))
    }

    pub fn theme(&self, window_id: iced::window::Id) -> iced::Theme {
        let app_name = &self.core.settings().profile().app_name;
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
            .or_else(|| self.core.workspace().focused_window())
        {
            self.content_palette_for_tree(win.tab_tree())
        } else {
            self.global_palette()
        };
        palette_to_iced_theme(app_name, &pal)
    }

    pub fn window_title(&self, window_id: iced::window::Id) -> String {
        let app_name = &self.core.settings().profile().app_name;
        if self.settings_chrome.is_window(window_id) {
            return format!("{app_name} — Settings");
        }
        if let Some((panel_id, panel_state)) = self.find_detached_panel_by_window(window_id) {
            let target_tab = panel_id
                .tab_id
                .or(panel_state.pinned_tab_id)
                .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
            let pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
            if let Some(content) = self.views.view_plugin_panel(
                self.core.router(),
                self.core.workspace(),
                &panel_id.plugin_id,
                &panel_id.panel_key,
                target_tab,
                &self.media_cache,
                iced::Size::new(panel_state.width, panel_state.height),
                true,
                pal,
                self.core.settings(),
                self.core.settings().profile().is_standalone,
            ) {
                return format!("{app_name} — {}", content.title);
            }
            return format!("{app_name} — {}", panel_id.panel_key);
        }
        let Some(win) = self
            .window(window_id)
            .or_else(|| self.core.workspace().focused_window())
        else {
            return app_name.clone();
        };
        win.window_title(app_name)
    }

    pub fn title(&self) -> String {
        if let Some(id) = self.focused_window_id() {
            self.window_title(id)
        } else {
            self.core.settings().profile().app_name.clone()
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
        let wheel = self.core.settings().smooth_wheel_scrolling;
        let kb = self.core.settings().smooth_keyboard_scrolling;
        self.views.sync_shell_settings(self.core.settings());
        self.empty_unified_feed.set_smooth_scrolling(wheel, kb);
        for (_, ctrl) in self.feed_ui.iter_live_mut() {
            ctrl.set_smooth_scrolling(wheel, kb);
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
                        panel_id: panel_id.to_logical(),
                        action: LogicalPanelUiAction::SetDetachedPosition { x: pos.x, y: pos.y },
                    });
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
                        panel_id: panel_id.to_logical(),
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
                    let sidebar_w = if sb_vis {
                        self.core.settings().sidebar_width
                    } else {
                        0.0
                    };
                    let content_w = (width - sidebar_w).max(320.0);
                    let content_h = (height - 56.0).max(240.0);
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
                        panel_id: panel_id.to_logical(),
                        action: LogicalPanelUiAction::Close,
                    });
                }
                self.close_browser_window_by_id(window_id, true)
            }
            ShellMessage::WindowClosed(window_id) => {
                self.window_scale_factors.remove(&window_id);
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
                        panel_id: panel_id.to_logical(),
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
                    entry.1.perform(action);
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
                        Task::perform(execute_file_dialog_spec(dlg.spec), move |picked| {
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
                    self.core
                        .settings_mut()
                        .set_sidebar_width(clamped, false);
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
            let mut tasks = vec![close_settings_task, commit_task, iced::exit()];
            tasks.extend(close_panel_tasks);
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
                entry.1.perform(action);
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
                    Task::perform(execute_file_dialog_spec(dlg.spec), move |picked| {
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
                let wheel = self.core.settings().smooth_wheel_scrolling;
                let kb = self.core.settings().smooth_keyboard_scrolling;
                let (outcome, task, focused_source_tab, synced_stream) = {
                    let ctrl = self.feed_ui.entry_or_default(container_id, is_priv);
                    ctrl.set_smooth_scrolling(wheel, kb);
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
                let step_task = self.dispatch_core(ShellAction::SearchStep {
                    window_id: Some(wid),
                    forward: true,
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
            let logical_id = panel_id.to_logical();
            return self.dispatch_core(ShellAction::DetachedPanelKeyPressed {
                panel_id: logical_id,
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
                let logical_id = det_panel_id.to_logical();
                return self.dispatch_core(ShellAction::PanelUi {
                    panel_id: logical_id,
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

    fn handle_sidebar_message(
        &mut self,
        msg: SidebarMessage<RouterHeaderAction>,
    ) -> Task<ShellMessage> {
        match msg {
            SidebarMessage::NavigateBack => self.navigate_back(),
            SidebarMessage::NavigateForward => self.navigate_forward(),
            SidebarMessage::TabSelected(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    return self.dispatch_core(ShellAction::SelectTab {
                        window_id: Some(wid),
                        tab_id: id,
                    });
                }
                Task::none()
            }
            SidebarMessage::CloseTab(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.close_tab_by_id(id)
            }
            SidebarMessage::CloseChildTabs(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.close_child_tabs_by_id(id)
            }
            SidebarMessage::CloseSubtreeDeadTabs(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.close_subtree_dead_tabs_by_id(id)
            }
            SidebarMessage::UrlInputChanged(val) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SetUrlInput {
                        window_id: wid,
                        text: val,
                    });
                }
                Task::none()
            }
            SidebarMessage::UrlSubmitted => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SubmitUrl {
                        window_id: Some(wid),
                        url: None,
                    });
                }
                iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
            }
            SidebarMessage::HeaderAction(action) => self.dispatch_core(ShellAction::HeaderAction {
                window_id: self.core.workspace().focused_id(),
                action,
            }),
            SidebarMessage::ToggleHistory => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::ToggleHistoryPopover(wid));
                }
                Task::none()
            }
            SidebarMessage::NewTab(parent_opt) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    if let Some(parent_id) = parent_opt {
                        self.core.window_chrome_mut(wid).sidebar_url_input.clear();
                        let mut ws_fx = self.core.workspace_mut().ensure_sidebar_visible(wid);
                        ws_fx.merge(self.core.workspace_mut().modify_tab(
                            wid,
                            TabModifyOp::AddBlankTab {
                                parent_id: Some(parent_id),
                                force_private: false,
                                select: true,
                            },
                        ));
                        let commit_task = self.commit(ws_fx);
                        return Task::batch(vec![
                            commit_task,
                            focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                        ]);
                    }
                }
                self.execute_shell_command(self.focused_window_id(), ShellCommand::NewTab)
            }
            SidebarMessage::NewContainer(parent_opt) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    if let Some(parent_id) = parent_opt {
                        let mut ws_fx = self.core.workspace_mut().ensure_sidebar_visible(wid);
                        let add_fx = self.core.workspace_mut().modify_tab(
                            wid,
                            TabModifyOp::AddContainer {
                                parent_id: Some(parent_id),
                                title: "Container".to_string(),
                                select: true,
                            },
                        );
                        let cid = add_fx.affected_tab;
                        ws_fx.merge(add_fx);
                        let commit_task = self.commit(ws_fx);
                        if let Some(cid) = cid {
                            let rename_task = self.dispatch_core(ShellAction::StartTabRename {
                                window_id: wid,
                                tab_id: cid,
                            });
                            return Task::batch(vec![commit_task, rename_task]);
                        }
                        return commit_task;
                    }
                }
                self.execute_shell_command(self.focused_window_id(), ShellCommand::NewContainer)
            }
            SidebarMessage::NewPrivateTab(parent_opt) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    if let Some(parent_id) = parent_opt {
                        self.core.window_chrome_mut(wid).sidebar_url_input.clear();
                        let mut ws_fx = self.core.workspace_mut().ensure_sidebar_visible(wid);
                        ws_fx.merge(self.core.workspace_mut().modify_tab(
                            wid,
                            TabModifyOp::AddBlankTab {
                                parent_id: Some(parent_id),
                                force_private: true,
                                select: true,
                            },
                        ));
                        let commit_task = self.commit(ws_fx);
                        return Task::batch(vec![
                            commit_task,
                            focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                        ]);
                    }
                }
                self.execute_shell_command(self.focused_window_id(), ShellCommand::NewPrivateTab)
            }
            SidebarMessage::NewPrivateWindow => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.execute_shell_command(
                    self.focused_window_id(),
                    ShellCommand::NewPrivateWindow,
                )
            }
            SidebarMessage::ReopenClosedTab(idx) => {
                self.dispatch_core(ShellAction::ReopenClosedEntry {
                    window_id: self.core.workspace().focused_id(),
                    index: idx,
                })
            }
            SidebarMessage::DeleteClosedTab(idx) => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::DeleteClosedTab(idx),
                })
            }
            SidebarMessage::ClearClosedTabs => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::ClearClosedTabs,
                })
            }
            SidebarMessage::ReopenClosedWindow(idx) => {
                let focused_wid = self.core.workspace().focused_id();
                let ws_fx = self.core.workspace_mut().reopen_closed_window(
                    focused_wid,
                    Some(idx),
                    RuntimeWindowId::unique,
                );
                self.commit(ws_fx)
            }
            SidebarMessage::DeleteClosedWindow(idx) => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::DeleteClosedWindow(idx),
                })
            }
            SidebarMessage::ClearClosedWindows => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::ClearClosedWindows,
                })
            }
            SidebarMessage::ClearAllHistory => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::ClearAll,
                })
            }
            SidebarMessage::MoveTabToNewWindow(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.cancel_drag_state();
                self.move_tab_subtree_to_new_window(id)
            }
            SidebarMessage::TabPressed(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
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
                if let Some(wid) = self.core.workspace().focused_id() {
                    let ch = self.core.window_chrome_mut(wid);
                    ch.context_menu_tab = if ch.context_menu_tab == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                }
                Task::none()
            }
            SidebarMessage::CloseContextMenu => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                Task::none()
            }
            SidebarMessage::StartRename(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    return self.dispatch_core(ShellAction::StartTabRename {
                        window_id: wid,
                        tab_id: id,
                    });
                }
                Task::none()
            }
            SidebarMessage::RenameInputChanged(val) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SetTabRenameTitle {
                        window_id: wid,
                        title: val,
                    });
                }
                Task::none()
            }
            SidebarMessage::RenameSubmitted => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::CommitTabRename { window_id: wid });
                }
                Task::none()
            }
            SidebarMessage::CancelRename => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::CancelTabRename { window_id: wid });
                }
                Task::none()
            }
            SidebarMessage::MoveTabUp(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::MoveUp(id)));
                task
            }
            SidebarMessage::MoveTabDown(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::MoveDown(id)));
                task
            }
            SidebarMessage::IncreaseIndent(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::IncreaseIndent(id)));
                task
            }
            SidebarMessage::DecreaseIndent(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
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
                if (dx * dx + dy * dy).sqrt() >= 6.0 {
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
            let configured_w = if self.core.settings().sidebar_width < 100.0 {
                250.0
            } else {
                self.core.settings().sidebar_width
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
                .or_else(|| self.core.workspace().focused_id());

            let Some(target_wid) = target_rid else {
                return Task::none();
            };

            let pos = match drop_target.position {
                DropPosition::Before => SubtreeDropPos::Before(drop_target.target_id),
                DropPosition::Into => SubtreeDropPos::Into(drop_target.target_id),
                DropPosition::After => SubtreeDropPos::After(drop_target.target_id),
                DropPosition::RootEnd => SubtreeDropPos::RootEnd,
            };
            return self.dispatch_core(ShellAction::MoveSubtree {
                tab_id: dragged_id,
                target_window: target_wid,
                pos,
            });
        }

        if outside_sidebar {
            return self.move_tab_subtree_to_new_window(dragged_id);
        }
        Task::none()
    }

    // --- Rendering (`view`, `view_window`, `view_settings_window`, `subscription`) ---

    pub fn view(&self) -> Element<'_, ShellMessage> {
        let wid = self.focused_window_id();
        let Some(win) = self.core.workspace().focused_window() else {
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
        self.settings_chrome.view_settings(
            self.core.settings(),
            SettingsSurface::Window,
            self.router(),
            ShellMessage::Settings,
            |event, is_standalone_window| ShellMessage::ShellSettingsDeclarative {
                event,
                is_standalone_window,
            },
            |event, is_standalone_window| ShellMessage::SettingsSearchDeclarative {
                event,
                is_standalone_window,
            },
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
            if let Some(content) = self.views.view_plugin_panel(
                self.core.router(),
                self.core.workspace(),
                &panel_id.plugin_id,
                &panel_id.panel_key,
                target_tab,
                &self.media_cache,
                iced::Size::new(panel_state.width, panel_state.height),
                true,
                pal,
                self.core.settings(),
                self.core.settings().profile().is_standalone,
            ) {
                let mapped_content = content
                    .smooth_wheel_scrolling(self.core.settings().smooth_wheel_scrolling)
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
            .or_else(|| self.core.workspace().focused_id());
        let surf_id = runtime_wid.map_or(0, |rid| rid.as_u64());
        self.media_cache.store().begin_surface_pass(surf_id);
        let chrome = runtime_wid.map(|rid| self.core.window_chrome(rid));
        let is_search_open = chrome.is_some_and(|c| c.is_search_open);

        let p = content_palette;
        let sb_p = sidebar_palette;
        let sidebar_width = self
            .core
            .settings()
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);

        let sidebar_elem = if sidebar_visible
            && let Some(rid) = runtime_wid
            && let Some(sb_model) = self.core.sidebar_view_model(rid)
        {
            let drop_target = if self.drop_target_window == window_id
                || (window_id == self.focused_window_id() && self.drop_target_window.is_none())
            {
                self.drop_target
            } else {
                None
            };
            let sb_view = Sidebar::view_from_model(
                &sb_model,
                tab_tree,
                window_id,
                self.dragged_tab,
                drop_target,
                sb_p,
                self.tab_blink.as_ref(),
                sidebar_width,
            )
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
                let search_state = self.core.search_state(active_tab.id);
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
                    post_font_size: self
                        .core
                        .settings()
                        .shell_settings()
                        .effective_post_font_size(),
                    image_scaling_mode: self.core.settings().image_scaling_mode,
                    timestamp_display_mode: self
                        .core
                        .settings()
                        .shell_settings()
                        .timestamp_display_mode,
                    scroll: self.core.settings().shell_settings().scroll_prefs(),
                    smooth_wheel_scrolling: self.core.settings().smooth_wheel_scrolling,
                    smooth_keyboard_scrolling: self.core.settings().smooth_keyboard_scrolling,
                    modifiers: self.current_modifiers,
                };
                match &active_tab.kind {
                    ShellTabKind::Blank => {
                        let model = self.core.blank_tab_view_model(is_priv);
                        view_blank_tab_from_model(&model, &p)
                            .map(ShellMessage::DefaultView)
                            .boxed()
                    }
                    ShellTabKind::Container => {
                        self.render_container_pane(runtime_wid, active_tab.id, tab_tree, view_ctx, &p)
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
                            self.settings_chrome.view_settings(
                                self.core.settings(),
                                SettingsSurface::Tab {
                                    section: sec,
                                    surface_size,
                                },
                                self.router(),
                                ShellMessage::Settings,
                                |event, is_standalone_window| {
                                    ShellMessage::ShellSettingsDeclarative {
                                        event,
                                        is_standalone_window,
                                    }
                                },
                                |event, is_standalone_window| {
                                    ShellMessage::SettingsSearchDeclarative {
                                        event,
                                        is_standalone_window,
                                    }
                                },
                                ShellMessage::Plugin,
                            )
                        } else if let Some(unclaimed_url) = route.unclaimed_url() {
                            let model = self.core.unclaimed_url_view_model(unclaimed_url);
                            view_unclaimed_url_tab_from_model(&model, &p)
                                .map(ShellMessage::DefaultView)
                                .boxed()
                        } else if !self.core.router().is_plugin_enabled(
                            &route.plugin_id,
                            self.core.settings(),
                            self.core.settings().profile().is_standalone,
                        ) {
                            let model = self
                                .core
                                .dormant_plugin_view_model(&route.plugin_id, &active_tab.title);
                            view_dormant_plugin_tab_from_model(&model, &p)
                                .map(ShellMessage::DefaultView)
                                .boxed()
                        } else {
                            self.views
                                .view_route(
                                    self.core.router(),
                                    self.core.workspace(),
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
                let model = self.core.blank_tab_view_model(tab_tree.is_private_window);
                view_blank_tab_from_model(&model, &p)
                    .map(ShellMessage::DefaultView)
                    .boxed()
            };

        let active_pane = capture_focused_keyboard(active_pane_inner);
        let mut content_col = column![active_pane]
            .width(Length::Fill)
            .height(Length::Fill);

        if let Some(active_id) = tab_tree.active_tab_id
            && let Some(shot_msg) = self.core.tab_screenshot_status(active_id)
        {
            let is_err = shot_msg.starts_with("Screenshot failed")
                || shot_msg.starts_with("Screenshot error")
                || shot_msg.contains("failed");
            let dot = if is_err { "⚠" } else { "✓" };
            let fg = if is_err { p.danger } else { p.accent_green };
            let msg_owned = format!("{dot} {shot_msg}");
            let dismiss_btn = iced::widget::button(
                iced::widget::text("✕").size(11).color(p.text_secondary),
            )
            .padding([2, 6])
            .style(move |_theme, st| iced::widget::button::Style {
                background: Some(
                    if matches!(st, iced::widget::button::Status::Hovered) {
                        p.bg_card_hover
                    } else {
                        p.bg_surface
                    }
                    .into(),
                ),
                border: iced::Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                text_color: p.text_secondary,
                ..Default::default()
            })
            .on_press(ShellMessage::DismissTabScreenshotStatus(active_id));

            let toast_bar = container(
                row![
                    container(
                        iced::widget::text(msg_owned)
                            .size(12)
                            .color(fg)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .width(Length::Fill)
                    .clip(true),
                    dismiss_btn,
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            )
            .width(Length::Fill)
            .padding([6, 12])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            })
            .boxed();
            content_col = content_col.push(toast_bar);
        }

        if is_search_open {
            let (query, highlight_enabled, status) =
                if let Some(active_id) = tab_tree.active_tab_id {
                    let st = self.core.search_state(active_id);
                    let q = st.map(|s| s.query.as_str()).unwrap_or("");
                    let hl = st.is_some_and(|s| s.highlight_enabled);
                    let status = if self.resolved_container_view_mode(tab_tree, active_id)
                        == Some(ContainerViewMode::UnifiedFeed)
                    {
                        self.unified_feed_search_status_for_tree(tab_tree, active_id, q)
                    } else if let Some(pid) = self.active_plugin_for_tree(tab_tree) {
                        self.core.router().search_status(
                            self.core.workspace(),
                            pid,
                            active_id,
                            q,
                            self.core.media_store(),
                        )
                    } else {
                        Default::default()
                    };
                    (q, hl, status)
                } else {
                    ("", false, Default::default())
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
        let can_detach = self.can_detach_panels();
        let mut candidate_panels: Vec<&DockablePanelId> = self
            .panel_ui
            .iter()
            .filter(|(id, st)| {
                if !st.is_open || (st.is_detached && can_detach) {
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
            if let Some(panel_state) = self.panel_ui.get(panel_id) {
                let target_tab = panel_id
                    .tab_id
                    .or(panel_state.pinned_tab_id)
                    .or(active_tab_id);
                let panel_pal = self.content_palette_for_plugin(Some(&panel_id.plugin_id));
                if let Some(content) = self.views.view_plugin_panel(
                    self.core.router(),
                    self.core.workspace(),
                    &panel_id.plugin_id,
                    &panel_id.panel_key,
                    target_tab,
                    &self.media_cache,
                    window_size,
                    false,
                    panel_pal,
                    self.core.settings(),
                    self.core.settings().profile().is_standalone,
                ) {
                    let mapped_content = content
                        .smooth_wheel_scrolling(self.core.settings().smooth_wheel_scrolling)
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

        self.media_cache.store().finish_surface_pass(surf_id);
        self.media_cache.sync_evictions();
        crate::media::wrap_iced_autoscroll_root(
            iced::widget::Stack::with_children(layers)
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed(),
        )
    }

    pub fn effective_container_view_mode(&self, container_id: TabId) -> Option<ContainerViewMode> {
        let tab_tree = self
            .core
            .workspace()
            .window_containing_tab(container_id)
            .and_then(|wid| self.core.workspace().window(wid))
            .map(|w| w.tab_tree())?;
        self.resolved_container_view_mode(tab_tree, container_id)
    }

    fn render_container_pane<'a>(
        &'a self,
        runtime_wid: Option<RuntimeWindowId>,
        container_id: TabId,
        tab_tree: &'a TabTree<PluginRoute>,
        view_ctx: PluginViewContext<'a>,
        palette: &AppPalette,
    ) -> Element<'a, ShellMessage> {
        let p = *palette;
        let resolved_wid = runtime_wid.or_else(|| self.core.workspace().window_containing_tab(container_id));
        let Some(wid) = resolved_wid else {
            let rows = scry_runtime::project_folder_overview_rows(tab_tree, container_id);
            let folder_title = tab_tree
                .nodes
                .get(&container_id)
                .map(|n| n.title.as_str())
                .unwrap_or("Container");
            return view_container_overview_from_rows(
                folder_title,
                &rows,
                None,
                view_ctx.smooth_wheel_scrolling,
                &p,
            )
            .map(ShellMessage::DefaultView)
            .boxed();
        };
        let Some(surface) = self.core.container_surface_view_model(wid, container_id) else {
            let rows = self.core.folder_overview_rows(wid, container_id);
            return view_container_overview_from_rows(
                "Container",
                &rows,
                None,
                view_ctx.smooth_wheel_scrolling,
                &p,
            )
            .map(ShellMessage::DefaultView)
            .boxed();
        };

        let mode_bar = build_container_mode_bar_from_model(&surface.mode_bar, &p);

        match surface.mode_bar.resolved_mode {
            ContainerViewMode::PluginMerged => {
                if let Some((pid, descendants)) =
                    self.core.homogeneous_container_plugin(tab_tree, container_id)
                    && let Some(custom_el) = self.views.view_custom_container(
                        self.core.router(),
                        self.core.workspace(),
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
                let rows = self.core.folder_overview_rows(wid, container_id);
                view_container_overview_from_rows(
                    &surface.folder_title,
                    &rows,
                    Some(mode_bar),
                    view_ctx.smooth_wheel_scrolling,
                    &p,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
            ContainerViewMode::UnifiedFeed => {
                let stream_ctrl = self
                    .feed_ui
                    .get(container_id)
                    .unwrap_or(&self.empty_unified_feed);
                view_container_unified_feed(
                    container_id,
                    &surface.folder_title,
                    &surface.feed_items,
                    surface.newest_first,
                    stream_ctrl,
                    UnifiedFeedViewContext {
                        search: view_ctx.search,
                        mode_bar: Some(mode_bar),
                        media_cache: &self.media_cache,
                        image_scaling_mode: view_ctx.image_scaling_mode,
                        timestamp_display_mode: view_ctx.timestamp_display_mode,
                        scale_factor: view_ctx.scale_factor,
                        post_font_size: view_ctx.post_font_size,
                        smooth_wheel_scrolling: view_ctx.smooth_wheel_scrolling,
                        card_width_mode: surface.card_width_mode,
                        max_card_width: surface.max_card_width,
                        media_only: surface.media_only,
                        selected_count: surface.selected_count,
                        selected_only: surface.selected_only,
                        filter_query: self.core.unified_feed_filter_query(container_id),
                        collapsed_stub_reasons: surface.collapsed_stub_reasons,
                        child_tab_count: surface.child_tab_count,
                        modifiers: view_ctx.modifiers,
                        palette: p,
                    },
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
            ContainerViewMode::FolderOverview | ContainerViewMode::Auto => {
                let rows = self.core.folder_overview_rows(wid, container_id);
                view_container_overview_from_rows(
                    &surface.folder_title,
                    &rows,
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
                ipc_listener_subscription(self.core.settings().profile().runtime_socket_path.clone())
                    .map(ShellMessage::ExternalOpen),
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

fn shell_action_to_iced_msg(action: ShellAction) -> Option<ShellMessage> {
    match action {
        ShellAction::PluginMessage(m) => Some(ShellMessage::Plugin(m)),
        ShellAction::Settings(ev) => Some(ShellMessage::Settings(ev)),
        ShellAction::SaveScreenshotAsPicked { tab_id, path } => {
            Some(ShellMessage::SaveScreenshotAsPicked { tab_id, path })
        }
        _ => None,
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
