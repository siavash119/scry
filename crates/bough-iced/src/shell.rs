use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bough_core::{
    CompiledKeybinds, ContainerViewMode, CustomColors, DomainKey, DomainKeyCode, DomainNamedKey,
    ExternalOpenRequest, KeyPressInput, KeySequenceState, MIN_SETTINGS_WINDOW_HEIGHT,
    MIN_SETTINGS_WINDOW_WIDTH, NavAction, RouteMeta, SequenceMatchOutcome, SettingsBundle,
    ShellCommand, ShellSettings, ShellTabKind, TabId, TabTree, ThemePreset,
    assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive, default_shell_keybinds,
    parse_action_with_compiled, parse_plugin_sequence_csv, parse_shell_chord_csv,
    sort_feed_items_chronologically,
};
use iced::widget::{Id, Space, column, container, mouse_area, operation, row};
use iced::{Element, Length, Subscription, Task, Widget};

use crate::default_views::{
    DefaultViewMessage, build_container_mode_bar, view_blank_tab, view_container_overview_with_bar,
    view_container_unified_feed, view_dormant_plugin_tab, view_unclaimed_url_tab,
};
use crate::input_capture::{capture_focused_keyboard, key_press_input_from_iced};
use crate::ipc::ipc_listener_subscription;
use crate::plugin::{
    AppWindowState, AuxWindowAction, AuxiliaryWindowSpec, CrossUrlMode, CrossUrlRequest,
    PluginOutcome, PluginRoute, PluginUpdateContext, PluginViewContext, SYSTEM_PLUGIN_ID,
    SettingsStatus, ViewPlugin,
};
use crate::profile::{
    ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking, pick_directory,
    pick_open_settings_file, pick_save_file, pick_save_settings_file,
};
use crate::router::{RouterHeaderAction, RouterMessage, ViewRouter};
use crate::search_bar::{BOTTOM_SEARCH_INPUT_ID, SearchBar, SearchBarMessage, TabSearchState};
use crate::settings_view::{
    PendingSettingsReset, SettingsBackupStatus, SettingsBackupUiState, SettingsViewContext,
    ShellSettingsMessage, ordered_settings_sections, settings_detail_pane_size, view_settings_tab,
};
use crate::sidebar::{
    DropPosition, DropTarget, SIDEBAR_URL_INPUT_ID, Sidebar, SidebarMessage, SidebarViewParams,
    TAB_RENAME_INPUT_ID, TabBlinkState,
};
use crate::theme::{AppPalette, CustomColorsExt, palette_to_iced_theme, resolve_palette};

const MIN_SIDEBAR_WIDTH: f32 = 140.0;
const MAX_SIDEBAR_WIDTH: f32 = 700.0;

#[derive(Debug, Clone)]
pub struct ActiveAuxWindow {
    pub plugin_id: String,
    pub key: String,
    pub width: f32,
    pub height: f32,
    pub always_on_top: bool,
}

#[derive(Debug, Clone)]
pub enum ShellMessage {
    Sidebar(SidebarMessage<RouterHeaderAction>),
    SearchBar(SearchBarMessage),
    DefaultView(DefaultViewMessage),
    SettingsUi(ShellSettingsMessage),
    SettingsWindowUi(ShellSettingsMessage),
    ExportSettingsFilePicked(Option<PathBuf>),
    ImportSettingsFilePicked(Option<PathBuf>),
    ProfileConfigDirPicked(Option<PathBuf>),
    ProfileDataDirPicked(Option<PathBuf>),
    ProfileSessionFilePicked(Option<PathBuf>),
    SettingsExportCompleted(Result<PathBuf, String>),
    SettingsImportCompleted(Result<Box<(PathBuf, SettingsBundle)>, String>),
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
    TabBlinkTick,
    MainWindowOpened(iced::window::Id),
    AppWindowOpened(iced::window::Id),
    SettingsWindowOpened(iced::window::Id),
    AuxWindowOpened(iced::window::Id),
    WindowPositionUpdated {
        window_id: iced::window::Id,
        position: Option<iced::Point>,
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
}

/// Unified multi-window Tree Style Tab desktop browser shell hosting one or more [`ViewPlugin`]s.
/// Both multi-plugin `bough` and standalone single-plugin builds (`rschan`) run on this exact struct.
pub struct BrowserShell {
    pub profile: ShellProfile,
    pub shell_settings: ShellSettings,
    pub router: ViewRouter,
    pub tab_tree: TabTree<PluginRoute>,
    pub sidebar_url_input: String,
    pub sidebar_visible: bool,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub pending_drag_tab: Option<TabId>,
    pub pending_drag_origin: Option<iced::Point>,
    pub dragged_tab: Option<TabId>,
    pub dragged_source_window: Option<iced::window::Id>,
    pub drop_target: Option<DropTarget>,
    pub drop_target_window: Option<iced::window::Id>,
    pub drag_outside_sidebar: bool,
    pub is_resizing_sidebar: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub window_position: Option<iced::Point>,
    pub tab_blink: Option<TabBlinkState>,
    pub current_modifiers: iced::keyboard::Modifiers,
    pub compiled_keybinds: CompiledKeybinds<ShellCommand>,
    pub key_seq_state: KeySequenceState,
    pub keybind_filter_query: String,
    pub feed_newest_first: bool,
    pub search_states: HashMap<TabId, TabSearchState>,
    pub main_window_id: Option<iced::window::Id>,
    pub settings_window_id: Option<iced::window::Id>,
    pub is_settings_window_open: bool,
    pub settings_window_section: String,
    pub settings_backup_path: String,
    pub settings_backup_status: Option<SettingsBackupStatus>,
    pub profile_config_dir_draft: String,
    pub profile_data_dir_draft: String,
    pub profile_session_file_draft: String,
    pub confirming_reset_all_settings: bool,
    pub pending_settings_reset: Option<PendingSettingsReset>,
    pub custom_color_drafts: HashMap<String, String>,
    pub keybind_drafts: HashMap<String, String>,
    pub fallback_browser_draft: String,
    pub opened_profile_folders: Vec<PathBuf>,
    pub app_windows: HashMap<iced::window::Id, AppWindowState<PluginRoute>>,
    pub app_window_order: Vec<iced::window::Id>,
    pub aux_windows: HashMap<iced::window::Id, ActiveAuxWindow>,
    pub last_clipboard_content: Option<iced::clipboard::Content>,
    pub external_urls_launched: Vec<String>,
}

impl BrowserShell {
    pub fn new(mut profile: ShellProfile, mut router: ViewRouter) -> (Self, Task<ShellMessage>) {
        let preloaded_settings = Self::load_effective_shell_settings(&profile);
        profile.apply_shell_path_overrides(&preloaded_settings);
        let session_path = profile.session_file_path();
        let initial_tree = if let Some(loaded) = Self::load_session_from_file(&session_path) {
            loaded
        } else {
            router.default_tree(profile.is_standalone)
        };
        Self::new_with_tree(profile, router, initial_tree)
    }

    pub fn new_private(profile: ShellProfile, router: ViewRouter) -> (Self, Task<ShellMessage>) {
        let mut tree = TabTree::new_private_window();
        tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        Self::new_with_tree(profile, router, tree)
    }

    pub fn new_with_tree(
        mut profile: ShellProfile,
        mut router: ViewRouter,
        mut tab_tree: TabTree<PluginRoute>,
    ) -> (Self, Task<ShellMessage>) {
        let shell_settings = Self::load_effective_shell_settings(&profile);
        profile.apply_shell_path_overrides(&shell_settings);
        if tab_tree.session_path.is_none() && !tab_tree.is_private_window {
            tab_tree.session_path = Some(profile.session_file_path());
        }

        let secondary_snapshots = std::mem::take(&mut tab_tree.secondary_windows);

        let mut merged_shell_binds = default_shell_keybinds();
        for (k, v) in &shell_settings.shell_keybinds {
            merged_shell_binds.insert(k.clone(), v.clone());
        }
        let compiled_keybinds = CompiledKeybinds::compile(&merged_shell_binds);

        let init_plugins_task = router
            .init_all(&profile, &shell_settings)
            .map(ShellMessage::Plugin);
        router.notify_session_tree_loaded(&tab_tree);

        let initial_url = tab_tree
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri())
            .unwrap_or_default();

        let default_backup_path = profile
            .default_settings_backup_path()
            .to_string_lossy()
            .to_string();
        let init_cfg_draft = profile.config_dir.to_string_lossy().to_string();
        let init_data_draft = profile.data_dir.to_string_lossy().to_string();
        let init_sess_draft = profile.session_file_path().to_string_lossy().to_string();

        let init_win_width = shell_settings.window_width.max(480.0);
        let init_win_height = shell_settings.window_height.max(360.0);
        let init_feed_newest_first = shell_settings.unified_feed_newest_first;
        let init_fallback_draft = shell_settings
            .fallback_browser_command
            .clone()
            .unwrap_or_default();

        let mut shell = Self {
            profile,
            shell_settings,
            router,
            tab_tree,
            sidebar_url_input: initial_url,
            sidebar_visible: true,
            is_search_open: false,
            is_history_open: false,
            context_menu_tab: None,
            renaming_tab: None,
            renaming_title: String::new(),
            pending_drag_tab: None,
            pending_drag_origin: None,
            dragged_tab: None,
            dragged_source_window: None,
            drop_target: None,
            drop_target_window: None,
            drag_outside_sidebar: false,
            is_resizing_sidebar: false,
            window_width: init_win_width,
            window_height: init_win_height,
            window_position: None,
            tab_blink: None,
            current_modifiers: iced::keyboard::Modifiers::empty(),
            compiled_keybinds,
            key_seq_state: KeySequenceState::default(),
            keybind_filter_query: String::new(),
            feed_newest_first: init_feed_newest_first,
            search_states: HashMap::new(),
            main_window_id: None,
            settings_window_id: None,
            is_settings_window_open: false,
            settings_window_section: "appearance".to_string(),
            settings_backup_path: default_backup_path,
            settings_backup_status: None,
            profile_config_dir_draft: init_cfg_draft,
            profile_data_dir_draft: init_data_draft,
            profile_session_file_draft: init_sess_draft,
            confirming_reset_all_settings: false,
            pending_settings_reset: None,
            custom_color_drafts: HashMap::new(),
            keybind_drafts: HashMap::new(),
            fallback_browser_draft: init_fallback_draft,
            opened_profile_folders: Vec::new(),
            app_windows: HashMap::new(),
            app_window_order: Vec::new(),
            aux_windows: HashMap::new(),
            last_clipboard_content: None,
            external_urls_launched: Vec::new(),
        };

        let mut tasks = vec![init_plugins_task];
        shell.sync_plugins_open_tree();
        tasks.push(shell.activate_current_tab());

        if !secondary_snapshots.is_empty() {
            let open_main = shell.ensure_main_window_opened();
            tasks.insert(0, open_main);
            for snap in secondary_snapshots {
                let next_id = shell.max_next_tab_id();
                let w_width = (snap.width as f32).max(480.0);
                let w_height = (snap.height as f32).max(360.0);
                let w_sidebar = snap.sidebar_visible;
                let sec_tree = TabTree::from_window_snapshot(snap, next_id);
                shell.router.notify_session_tree_loaded(&sec_tree);

                let (sec_id, sec_open_task) = iced::window::open(Self::window_settings(
                    &shell.profile.app_id,
                    w_width,
                    w_height,
                    iced::window::Position::Default,
                ));
                tasks.push(sec_open_task.map(ShellMessage::AppWindowOpened));
                if let Some(active) = sec_tree.get_active_tab().cloned() {
                    let is_priv = sec_tree.is_private_window || active.is_private;
                    if let ShellTabKind::View(route) = &active.kind {
                        let out = shell.router.on_tab_activated(
                            active.id,
                            route,
                            is_priv,
                            &shell.shell_settings,
                            shell.profile.is_standalone,
                        );
                        tasks.push(shell.apply_plugin_outcome(None, out));
                    }
                }
                let mut win_state = AppWindowState::new(sec_id, sec_tree);
                win_state.sidebar_visible = w_sidebar;
                win_state.window_width = w_width;
                win_state.window_height = w_height;
                shell.app_window_order.push(sec_id);
                shell.app_windows.insert(sec_id, win_state);
            }
            shell.sync_global_next_tab_id();
        }

        (shell, Task::batch(tasks))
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
        let open_task = shell.ensure_main_window_opened();
        let mut tasks = vec![open_task, init_task];
        if let Some(req) = initial_open
            && !req.urls.is_empty()
        {
            tasks.push(shell.open_urls_in_active_window(&req.urls, true, !req.background));
        }
        (shell, Task::batch(tasks))
    }

    pub fn plugin<P: ViewPlugin>(&self, plugin_id: &str) -> Option<&P> {
        self.router.plugin::<P>(plugin_id)
    }

    pub fn plugin_mut<P: ViewPlugin>(&mut self, plugin_id: &str) -> Option<&mut P> {
        self.router.plugin_mut::<P>(plugin_id)
    }

    pub fn send_plugin_message<P: ViewPlugin>(
        &mut self,
        plugin_id: &str,
        msg: P::Message,
    ) -> Task<ShellMessage> {
        self.update(ShellMessage::Plugin(RouterMessage::new(plugin_id, msg)))
    }

    fn load_shell_settings(path: &Path) -> ShellSettings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<ShellSettings>(&s).ok())
            .unwrap_or_default()
            .normalized()
    }

    fn load_effective_shell_settings(profile: &ShellProfile) -> ShellSettings {
        let bootstrap_path = profile.bootstrap_shell_settings_path();
        let bootstrap = Self::load_shell_settings(&bootstrap_path);
        if let Some(ref custom_cfg) = bootstrap.custom_config_dir
            && !custom_cfg.as_os_str().is_empty()
            && custom_cfg != &profile.default_config_dir
        {
            let relocated_path = custom_cfg.join("shell.json");
            if relocated_path.is_file() {
                let mut relocated = Self::load_shell_settings(&relocated_path);
                if relocated.custom_config_dir.is_none() {
                    relocated.custom_config_dir = Some(custom_cfg.clone());
                }
                if relocated.custom_data_dir.is_none() {
                    relocated.custom_data_dir = bootstrap.custom_data_dir.clone();
                }
                if relocated.custom_session_file.is_none() {
                    relocated.custom_session_file = bootstrap.custom_session_file.clone();
                }
                return relocated.normalized();
            }
        }
        bootstrap
    }

    pub fn save_shell_settings(&self) {
        if let Ok(json) = self.shell_settings.to_json_pretty() {
            let primary = self.profile.shell_settings_path();
            persist_file_nonblocking(
                primary.clone(),
                json.clone(),
                self.profile.is_sandboxed,
            );
            let bootstrap = self.profile.bootstrap_shell_settings_path();
            if bootstrap != primary {
                persist_file_nonblocking(bootstrap, json, self.profile.is_sandboxed);
            }
        }
    }

    fn sync_profile_path_drafts(&mut self) {
        self.profile_config_dir_draft = self.profile.config_dir.to_string_lossy().to_string();
        self.profile_data_dir_draft = self.profile.data_dir.to_string_lossy().to_string();
        self.profile_session_file_draft = self
            .profile
            .session_file_path()
            .to_string_lossy()
            .to_string();
    }

    fn apply_profile_config_dir(&mut self, new_dir_opt: Option<PathBuf>) {
        let prev_default_backup = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .to_string();
        self.shell_settings.custom_config_dir = new_dir_opt
            .filter(|p| !p.as_os_str().is_empty() && p != &self.profile.default_config_dir);
        self.profile.apply_shell_path_overrides(&self.shell_settings);
        if self.settings_backup_path == prev_default_backup {
            self.settings_backup_path = self
                .profile
                .default_settings_backup_path()
                .to_string_lossy()
                .to_string();
        }
        self.sync_profile_path_drafts();
        self.router.rebind_profile(&self.profile);
        for pid in self.router.registered_ids() {
            self.router.save_plugin_settings(pid, &self.profile);
        }
        self.save_shell_settings();
        self.settings_backup_status = Some(SettingsStatus::Success(format!(
            "Saved Config Directory: {}",
            self.profile.config_dir.display()
        )));
    }

    fn apply_profile_data_dir(&mut self, new_dir_opt: Option<PathBuf>) {
        self.shell_settings.custom_data_dir = new_dir_opt
            .filter(|p| !p.as_os_str().is_empty() && p != &self.profile.default_data_dir);
        self.profile.apply_shell_path_overrides(&self.shell_settings);
        self.sync_profile_path_drafts();
        self.router.rebind_profile(&self.profile);
        for pid in self.router.registered_ids() {
            self.router.save_plugin_settings(pid, &self.profile);
        }
        self.save_shell_settings();
        self.sync_and_save_session();
        self.settings_backup_status = Some(SettingsStatus::Success(format!(
            "Saved Data Directory: {}",
            self.profile.data_dir.display()
        )));
    }

    fn apply_profile_session_file(&mut self, new_file_opt: Option<PathBuf>) {
        let default_sess = self.profile.default_session_file_path();
        self.shell_settings.custom_session_file =
            new_file_opt.filter(|p| !p.as_os_str().is_empty() && p != &default_sess);
        self.profile.apply_shell_path_overrides(&self.shell_settings);
        self.sync_profile_path_drafts();
        self.save_shell_settings();
        self.sync_and_save_session();
        self.settings_backup_status = Some(SettingsStatus::Success(format!(
            "Saved Session File: {}",
            self.profile.session_file_path().display()
        )));
    }

    fn recompile_shell_keybinds(&mut self) {
        let mut merged = default_shell_keybinds();
        for (k, v) in &self.shell_settings.shell_keybinds {
            merged.insert(k.clone(), v.clone());
        }
        self.compiled_keybinds = CompiledKeybinds::compile(&merged);
    }

    fn load_session_from_file(path: &Path) -> Option<TabTree<PluginRoute>> {
        let content = std::fs::read_to_string(path).ok()?;
        let mut tree: TabTree<PluginRoute> = serde_json::from_str(&content).ok()?;
        tree.session_path = Some(path.to_path_buf());
        let next = tree.next_id_value();
        tree.bump_next_id(next);
        Some(tree)
    }

    pub fn ensure_main_window_opened(&mut self) -> Task<ShellMessage> {
        if let Some(id) = self.main_window_id {
            if !self.app_window_order.contains(&id) {
                self.app_window_order.insert(0, id);
            }
            return Task::none();
        }
        let w = self.window_width.max(480.0);
        let h = self.window_height.max(360.0);
        let (main_id, open_task) = iced::window::open(Self::window_settings(
            &self.profile.app_id,
            w,
            h,
            iced::window::Position::Centered,
        ));
        self.main_window_id = Some(main_id);
        if !self.app_window_order.contains(&main_id) {
            self.app_window_order.insert(0, main_id);
        }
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
        self.main_window_id == Some(window_id) || self.app_windows.contains_key(&window_id)
    }

    pub fn max_next_tab_id(&self) -> u64 {
        let mut next = self.tab_tree.next_id_value();
        for w in self.app_windows.values() {
            next = next.max(w.tab_tree.next_id_value());
        }
        next
    }

    pub fn sync_global_next_tab_id(&mut self) {
        let next = self.max_next_tab_id();
        self.tab_tree.bump_next_id(next);
        for w in self.app_windows.values_mut() {
            w.tab_tree.bump_next_id(next);
        }
    }

    pub fn tab_tree_for_window(&self, window_id: iced::window::Id) -> Option<&TabTree<PluginRoute>> {
        if self.main_window_id == Some(window_id) {
            Some(&self.tab_tree)
        } else {
            self.app_windows.get(&window_id).map(|w| &w.tab_tree)
        }
    }

    pub fn window_owning_tab(&self, id: TabId) -> Option<iced::window::Id> {
        if self.tab_tree.nodes.contains_key(&id) {
            return self.main_window_id;
        }
        self.app_windows
            .iter()
            .find_map(|(&wid, w)| w.tab_tree.nodes.contains_key(&id).then_some(wid))
    }

    pub fn can_move_tab_to_new_window_any_window(&self, id: TabId) -> bool {
        if self.tab_tree.nodes.contains_key(&id) {
            return self.tab_tree.can_move_to_new_window(id);
        }
        self.app_windows
            .values()
            .find(|w| w.tab_tree.nodes.contains_key(&id))
            .is_some_and(|w| w.tab_tree.can_move_to_new_window(id))
    }

    pub fn window_geometry(
        &self,
        window_id: iced::window::Id,
    ) -> Option<(bool, f32, f32, Option<iced::Point>)> {
        if Some(window_id) == self.main_window_id {
            Some((
                self.sidebar_visible,
                self.window_width,
                self.window_height,
                self.window_position,
            ))
        } else {
            self.app_windows.get(&window_id).map(|w| {
                (
                    w.sidebar_visible,
                    w.window_width,
                    w.window_height,
                    w.window_position,
                )
            })
        }
    }

    pub fn query_all_app_window_positions(&self) -> Task<ShellMessage> {
        let mut tasks = Vec::new();
        if let Some(main_id) = self.main_window_id {
            tasks.push(iced::window::position(main_id).map(move |position| {
                ShellMessage::WindowPositionUpdated {
                    window_id: main_id,
                    position,
                }
            }));
        }
        for &wid in self.app_windows.keys() {
            if Some(wid) != self.main_window_id {
                tasks.push(iced::window::position(wid).map(move |position| {
                    ShellMessage::WindowPositionUpdated {
                        window_id: wid,
                        position,
                    }
                }));
            }
        }
        Task::batch(tasks)
    }

    /// Swaps `target_window_id` into primary active state (`self.tab_tree`), preserving global
    /// closed-tab/window stacks and monotonic `TabId` allocation across all windows.
    pub fn focus_app_window(&mut self, target_window_id: iced::window::Id) -> bool {
        if self.main_window_id == Some(target_window_id) {
            self.app_window_order.retain(|&id| id != target_window_id);
            self.app_window_order.push(target_window_id);
            return true;
        }
        let Some(mut target_state) = self.app_windows.remove(&target_window_id) else {
            return false;
        };
        let next_id = self.max_next_tab_id();
        let closed_tabs = std::mem::take(&mut self.tab_tree.closed_tabs);
        let closed_windows = std::mem::take(&mut self.tab_tree.closed_windows);
        let private_closed_tabs = std::mem::take(&mut self.tab_tree.private_closed_tabs);
        let private_closed_windows = std::mem::take(&mut self.tab_tree.private_closed_windows);
        let session_path = self
            .tab_tree
            .session_path
            .clone()
            .or_else(|| Some(self.profile.session_file_path()));

        if let Some(old_main_id) = self.main_window_id {
            let mut old_tree = std::mem::take(&mut self.tab_tree);
            old_tree.bump_next_id(next_id);
            let mut old_win = AppWindowState::new(old_main_id, old_tree);
            old_win.sidebar_url_input = std::mem::take(&mut self.sidebar_url_input);
            old_win.sidebar_visible = self.sidebar_visible;
            old_win.is_search_open = self.is_search_open;
            old_win.is_history_open = self.is_history_open;
            old_win.context_menu_tab = self.context_menu_tab.take();
            old_win.renaming_tab = self.renaming_tab.take();
            old_win.renaming_title = std::mem::take(&mut self.renaming_title);
            old_win.window_width = self.window_width;
            old_win.window_height = self.window_height;
            old_win.window_position = self.window_position;
            self.app_windows.insert(old_main_id, old_win);
        }

        target_state.tab_tree.closed_tabs = closed_tabs;
        target_state.tab_tree.closed_windows = closed_windows;
        target_state.tab_tree.private_closed_tabs = private_closed_tabs;
        target_state.tab_tree.private_closed_windows = private_closed_windows;
        if !target_state.tab_tree.is_private_window {
            target_state.tab_tree.session_path = session_path;
        }
        target_state.tab_tree.bump_next_id(next_id);

        self.tab_tree = target_state.tab_tree;
        self.sidebar_url_input = target_state.sidebar_url_input;
        self.sidebar_visible = target_state.sidebar_visible;
        self.is_search_open = target_state.is_search_open;
        self.is_history_open = target_state.is_history_open;
        self.context_menu_tab = target_state.context_menu_tab;
        self.renaming_tab = target_state.renaming_tab;
        self.renaming_title = target_state.renaming_title;
        self.window_width = target_state.window_width;
        self.window_height = target_state.window_height;
        self.window_position = target_state.window_position;
        self.main_window_id = Some(target_window_id);
        self.app_window_order.retain(|&id| id != target_window_id);
        self.app_window_order.push(target_window_id);
        self.sync_plugins_open_tree();
        true
    }

    pub fn sync_plugins_open_tree(&mut self) {
        let mut trees: Vec<&TabTree<PluginRoute>> = vec![&self.tab_tree];
        for win in self.app_windows.values() {
            trees.push(&win.tab_tree);
        }
        self.router.sync_open_trees(&trees);
    }

    pub fn sync_and_save_session(&mut self) {
        self.sync_global_next_tab_id();
        self.sync_plugins_open_tree();
        let sess_path = self.profile.session_file_path();
        if !self.tab_tree.is_private_window {
            self.tab_tree.session_path = Some(sess_path.clone());
            let mut secondary = Vec::new();
            for &win_id in &self.app_window_order {
                if Some(win_id) != self.main_window_id
                    && let Some(w) = self.app_windows.get(&win_id)
                    && !w.tab_tree.is_private_window
                {
                    secondary.push(w.tab_tree.to_window_snapshot(
                        w.window_width.round().max(320.0) as u32,
                        w.window_height.round().max(240.0) as u32,
                        w.sidebar_visible,
                    ));
                }
            }
            self.tab_tree.secondary_windows = secondary;
            if let Ok(json) = self.tab_tree.serialize_session_pretty() {
                persist_file_nonblocking(sess_path, json, self.profile.is_sandboxed);
            }
        } else {
            let mut regular_win_ids = self.app_window_order.iter().copied().filter(|&wid| {
                Some(wid) != self.main_window_id
                    && self
                        .app_windows
                        .get(&wid)
                        .is_some_and(|w| !w.tab_tree.is_private_window)
            });
            if let Some(first_reg_id) = regular_win_ids.next()
                && let Some(first_reg) = self.app_windows.get(&first_reg_id)
            {
                let mut save_tree = first_reg.tab_tree.clone();
                save_tree.session_path = Some(sess_path.clone());
                save_tree.closed_tabs = self.tab_tree.closed_tabs.clone();
                save_tree.closed_windows = self.tab_tree.closed_windows.clone();
                let mut secondary = Vec::new();
                for wid in regular_win_ids {
                    if let Some(w) = self.app_windows.get(&wid) {
                        secondary.push(w.tab_tree.to_window_snapshot(
                            w.window_width.round().max(320.0) as u32,
                            w.window_height.round().max(240.0) as u32,
                            w.sidebar_visible,
                        ));
                    }
                }
                save_tree.secondary_windows = secondary;
                if let Ok(json) = save_tree.serialize_session_pretty() {
                    persist_file_nonblocking(sess_path, json, self.profile.is_sandboxed);
                }
            }
        }
    }

    pub fn has_any_open_private_window(&self) -> bool {
        self.tab_tree.is_private_window
            || self.app_windows.values().any(|w| w.tab_tree.is_private_window)
    }

    pub fn has_any_live_private_context(&self) -> bool {
        self.has_any_open_private_window()
            || self.tab_tree.has_any_private_tabs()
            || self
                .app_windows
                .values()
                .any(|w| w.tab_tree.has_any_private_tabs())
    }

    fn notify_closed_tabs_pruned(&mut self) {
        let mut retained = HashSet::new();
        for entry in self
            .tab_tree
            .closed_tabs
            .iter()
            .chain(self.tab_tree.private_closed_tabs.iter())
        {
            for node in &entry.subtree.nodes {
                retained.insert(node.id);
            }
        }
        for entry in self
            .tab_tree
            .closed_windows
            .iter()
            .chain(self.tab_tree.private_closed_windows.iter())
        {
            for &id in entry.window.nodes.keys() {
                retained.insert(id);
            }
        }
        self.router.on_closed_tabs_pruned(&retained);
    }

    fn cleanup_private_state_if_needed(&mut self) {
        if !self.has_any_open_private_window() {
            self.tab_tree.clear_all_private_closed_history();
            for w in self.app_windows.values_mut() {
                w.tab_tree.clear_all_private_closed_history();
            }
            self.notify_closed_tabs_pruned();
        }
        if !self.has_any_live_private_context() {
            self.tab_tree.clear_all_private_closed_history();
            self.notify_closed_tabs_pruned();
            self.router.on_all_private_closed();
        }
    }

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
                    &self.shell_settings,
                    self.profile.is_standalone,
                ) {
                    Some(route.plugin_id.as_str())
                } else {
                    None
                }
            }
            ShellTabKind::Container => self
                .router
                .homogeneous_container_plugin(
                    tab_tree,
                    active.id,
                    &self.shell_settings,
                    self.profile.is_standalone,
                )
                .map(|(pid, _)| pid),
            ShellTabKind::Blank => None,
        }
    }

    pub fn global_palette(&self) -> AppPalette {
        resolve_palette(
            &self.shell_settings.theme,
            self.shell_settings.custom_colors.as_ref(),
        )
    }

    pub fn content_palette_for_plugin(&self, plugin_id: Option<&str>) -> AppPalette {
        if let Some(pid) = plugin_id
            && let Some(ov) = self.shell_settings.plugin_themes.get(pid)
        {
            return resolve_palette(&ov.theme, ov.custom_colors.as_ref());
        }
        self.global_palette()
    }

    pub fn content_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        self.content_palette_for_plugin(self.active_plugin_for_tree(tab_tree))
    }

    pub fn sidebar_palette_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> AppPalette {
        if self.shell_settings.keep_sidebar_global_theme {
            self.global_palette()
        } else {
            self.content_palette_for_tree(tab_tree)
        }
    }

    pub fn theme(&self, window_id: iced::window::Id) -> iced::Theme {
        if self.settings_window_id == Some(window_id) {
            let pal = self.global_palette();
            return palette_to_iced_theme(&self.profile.app_name, &pal);
        }
        if let Some(aux) = self.aux_windows.get(&window_id) {
            let pal = self.content_palette_for_plugin(Some(&aux.plugin_id));
            return palette_to_iced_theme(&self.profile.app_name, &pal);
        }
        let pal = if let Some(win) = self.app_windows.get(&window_id) {
            self.content_palette_for_tree(&win.tab_tree)
        } else {
            self.content_palette_for_tree(&self.tab_tree)
        };
        palette_to_iced_theme(&self.profile.app_name, &pal)
    }

    pub fn window_title(&self, window_id: iced::window::Id) -> String {
        if self.settings_window_id == Some(window_id) {
            return format!("{} — Settings", self.profile.app_name);
        }
        if let Some(aux) = self.aux_windows.get(&window_id) {
            let sub = self.router.auxiliary_window_title(&aux.plugin_id, &aux.key);
            return format!("{} — {}", self.profile.app_name, sub);
        }
        let tree = if let Some(win) = self.app_windows.get(&window_id) {
            &win.tab_tree
        } else {
            &self.tab_tree
        };
        let prefix = if tree.is_private_window {
            format!("{} [Private]", self.profile.app_name)
        } else {
            self.profile.app_name.clone()
        };
        if let Some(tab) = tree.get_active_tab() {
            let t = tab.title.trim();
            if !t.is_empty() {
                if tab.is_private && !tree.is_private_window {
                    return format!("{} - 🕶️ {}", prefix, t);
                }
                return format!("{} - {}", prefix, t);
            }
        }
        prefix
    }

    pub fn title(&self) -> String {
        if let Some(id) = self.main_window_id {
            self.window_title(id)
        } else {
            self.profile.app_name.clone()
        }
    }

    fn make_plugin_update_ctx(
        &self,
        current_window: Option<iced::window::Id>,
    ) -> PluginUpdateContext {
        let is_priv = self.tab_tree.is_private_window
            || self
                .tab_tree
                .get_active_tab()
                .is_some_and(|t| t.is_private);
        PluginUpdateContext {
            active_tab: self.tab_tree.active_tab_id,
            is_private: is_priv,
            current_window: current_window.or(self.main_window_id),
            window_size: iced::Size::new(self.window_width, self.window_height),
            modifiers: self.current_modifiers,
        }
    }

    pub fn launch_or_record_external_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.profile.is_sandboxed {
            self.external_urls_launched.push(trimmed.to_string());
            return;
        }
        let _ = launch_external_url(trimmed, self.shell_settings.fallback_browser_command.as_deref());
    }

    fn set_pending_reset(&mut self, pending: Option<PendingSettingsReset>) {
        self.confirming_reset_all_settings =
            matches!(pending, Some(PendingSettingsReset::AllSettings));
        self.pending_settings_reset = pending;
    }

    /// Opens or focuses the standalone singleton `SettingsWindow` (optional `section` selects the
    /// left-rail category) without creating or modifying any tab in any browser window.
    pub fn open_settings(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        if let Some(sec) = section.map(str::trim).filter(|s| !s.is_empty()) {
            self.settings_window_section = sec.to_string();
        }
        self.set_pending_reset(None);
        self.is_settings_window_open = true;

        if let Some(existing_id) = self.settings_window_id {
            return iced::window::gain_focus(existing_id);
        }

        let w = self
            .shell_settings
            .settings_window_width
            .max(MIN_SETTINGS_WINDOW_WIDTH);
        let h = self
            .shell_settings
            .settings_window_height
            .max(MIN_SETTINGS_WINDOW_HEIGHT);
        #[allow(unused_variables)]
        let app_id_full = format!("{},settings", self.profile.app_id);
        let (win_id, open_task) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(w, h),
            min_size: Some(iced::Size::new(
                MIN_SETTINGS_WINDOW_WIDTH,
                MIN_SETTINGS_WINDOW_HEIGHT,
            )),
            position: iced::window::Position::Centered,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: app_id_full,
                override_redirect: false,
            },
            ..Default::default()
        });
        self.settings_window_id = Some(win_id);
        open_task.map(ShellMessage::SettingsWindowOpened)
    }

    /// Closes the standalone singleton `SettingsWindow` if open, preserving `settings_window_section`
    /// for the current session without adding any entry to closed-tab or closed-window history.
    pub fn close_settings_window(&mut self) -> Task<ShellMessage> {
        self.is_settings_window_open = false;
        self.set_pending_reset(None);
        if let Some(wid) = self.settings_window_id.take() {
            iced::window::close(wid)
        } else {
            Task::none()
        }
    }

    /// Opens or focuses an inline `SettingsTab` (`bough://settings[/<section>]`) inside the active
    /// browser window.
    pub fn open_settings_tab(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        let target_route = PluginRoute::settings(section);
        let nav_out = self.tab_tree.apply_nav_action(
            self.tab_tree.active_tab_id,
            NavAction::FocusOrOpen {
                route: target_route.clone(),
                title: "Settings".to_string(),
                focus: true,
            },
            |a, b| self.router.routes_match(a, b),
        );
        if nav_out.was_existing && section.is_some() {
            self.tab_tree.replace_tab_in_place(
                nav_out.tab_id,
                "Settings".to_string(),
                ShellTabKind::View(target_route.clone()),
            );
        }
        if let Some(uri) = target_route.canonical_uri() {
            self.sidebar_url_input = uri;
        }
        self.sync_and_save_session();
        Task::none()
    }

    fn cycle_settings_window_section(&mut self, forward: bool) {
        let summaries = self
            .router
            .settings_summaries(&self.shell_settings, self.profile.is_standalone);
        let sections = ordered_settings_sections(self.profile.is_standalone, &summaries);
        if sections.is_empty() {
            return;
        }
        let cur_idx = sections
            .iter()
            .position(|s| s == &self.settings_window_section)
            .unwrap_or(0);
        let next_idx = if forward {
            (cur_idx + 1) % sections.len()
        } else if cur_idx == 0 {
            sections.len() - 1
        } else {
            cur_idx - 1
        };
        if let Some(sec) = sections.get(next_idx) {
            self.settings_window_section = sec.clone();
            self.set_pending_reset(None);
        }
    }

    /// Exports all Browser Shell and registered plugin settings as a versioned `SettingsBundle`
    /// JSON file at `path`, excluding session tabs, auth cookies, and archive databases.
    pub fn export_all_settings_to_path(&mut self, path: &Path) -> Task<ShellMessage> {
        let plugins = self.router.export_all_plugin_settings();
        let bundle = SettingsBundle::new(self.shell_settings.for_portable_export(), plugins);
        if self.profile.is_sandboxed {
            match bundle.save_to(path) {
                Ok(()) => {
                    self.settings_backup_status = Some(SettingsBackupStatus::Success(format!(
                        "Exported all settings to {}",
                        path.display()
                    )));
                }
                Err(err) => {
                    self.settings_backup_status = Some(SettingsBackupStatus::Error(err));
                }
            }
            return Task::none();
        }
        let target = path.to_path_buf();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || bundle.save_to(&target).map(|()| target))
                    .await
                    .unwrap_or_else(|e| Err(format!("Background export failed: {e}")))
            },
            ShellMessage::SettingsExportCompleted,
        )
    }

    fn apply_imported_settings_bundle(
        &mut self,
        path: &Path,
        bundle: SettingsBundle,
    ) -> Task<ShellMessage> {
        let applied_count = match self
            .router
            .import_all_plugin_settings(&bundle.plugins, &self.profile)
        {
            Ok(n) => n,
            Err(err) => {
                self.settings_backup_status = Some(SettingsBackupStatus::Error(err));
                return Task::none();
            }
        };
        let prev_cfg = self.shell_settings.custom_config_dir.clone();
        let prev_data = self.shell_settings.custom_data_dir.clone();
        let prev_sess = self.shell_settings.custom_session_file.clone();
        self.shell_settings = bundle.shell.normalized();
        if self.shell_settings.custom_config_dir.is_none() {
            self.shell_settings.custom_config_dir = prev_cfg;
        }
        if self.shell_settings.custom_data_dir.is_none() {
            self.shell_settings.custom_data_dir = prev_data;
        }
        if self.shell_settings.custom_session_file.is_none() {
            self.shell_settings.custom_session_file = prev_sess;
        }
        self.profile.apply_shell_path_overrides(&self.shell_settings);
        self.router.rebind_profile(&self.profile);
        self.sync_profile_path_drafts();
        self.feed_newest_first = self.shell_settings.unified_feed_newest_first;
        self.custom_color_drafts.clear();
        self.keybind_drafts.clear();
        self.fallback_browser_draft = self
            .shell_settings
            .fallback_browser_command
            .clone()
            .unwrap_or_default();
        self.recompile_shell_keybinds();
        self.router.recompile_plugin_keybinds(&self.shell_settings);
        self.save_shell_settings();
        self.set_pending_reset(None);
        self.settings_backup_status = Some(SettingsBackupStatus::Success(format!(
            "Imported Browser Shell settings and {} plugin profile(s) from {}",
            applied_count,
            path.display()
        )));
        self.activate_current_tab()
    }

    /// Validates and imports a `SettingsBundle` JSON file from `path`, applying Browser Shell
    /// settings and all matching registered plugin settings live while ignoring unknown plugins.
    pub fn import_all_settings_from_path(&mut self, path: &Path) -> Task<ShellMessage> {
        if self.profile.is_sandboxed {
            let bundle = match SettingsBundle::load_from(path) {
                Ok(b) => b,
                Err(err) => {
                    self.settings_backup_status = Some(SettingsBackupStatus::Error(err));
                    return Task::none();
                }
            };
            return self.apply_imported_settings_bundle(path, bundle);
        }
        let target = path.to_path_buf();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    SettingsBundle::load_from(&target).map(|b| Box::new((target, b)))
                })
                .await
                .unwrap_or_else(|e| Err(format!("Background import failed: {e}")))
            },
            ShellMessage::SettingsImportCompleted,
        )
    }

    /// Resets all Browser Shell and registered plugin settings to factory defaults in memory and
    /// on disk without touching open tabs, auth cookies, or archive databases.
    pub fn reset_all_settings_to_default(&mut self) -> Task<ShellMessage> {
        let prev_default_backup = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .to_string();
        self.shell_settings = ShellSettings::default();
        self.profile.apply_shell_path_overrides(&self.shell_settings);
        self.router.rebind_profile(&self.profile);
        self.sync_profile_path_drafts();
        if self.settings_backup_path == prev_default_backup {
            self.settings_backup_path = self
                .profile
                .default_settings_backup_path()
                .to_string_lossy()
                .to_string();
        }
        self.feed_newest_first = self.shell_settings.unified_feed_newest_first;
        self.custom_color_drafts.clear();
        self.keybind_drafts.clear();
        self.fallback_browser_draft.clear();
        self.router.reset_all_plugin_settings(&self.profile);
        self.recompile_shell_keybinds();
        self.router.recompile_plugin_keybinds(&self.shell_settings);
        self.save_shell_settings();
        self.sync_and_save_session();
        self.set_pending_reset(None);
        self.settings_backup_status = Some(SettingsBackupStatus::Success(
            "Reset all Browser Shell and plugin settings to factory defaults.".to_string(),
        ));
        self.activate_current_tab()
    }

    /// Resets a single registered plugin's configuration, keybindings, and theme override to
    /// factory defaults while preserving all other plugins, shell settings, cookies, tabs, and archives.
    pub fn reset_plugin_settings_to_default(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
    ) -> Task<ShellMessage> {
        let _ = self.router.reset_plugin_settings(plugin_id, &self.profile);
        self.shell_settings.plugin_keybinds.remove(plugin_id);
        self.shell_settings.plugin_themes.remove(plugin_id);
        let prefix = format!("plugin:{plugin_id}:");
        self.custom_color_drafts
            .retain(|k, _| !k.starts_with(&prefix));
        self.keybind_drafts.retain(|k, _| !k.starts_with(&prefix));
        self.router.recompile_plugin_keybinds(&self.shell_settings);
        self.save_shell_settings();
        self.set_pending_reset(None);
        self.settings_backup_status = Some(SettingsBackupStatus::Success(format!(
            "Reset {plugin_name} settings, keybindings, and theme override to factory defaults."
        )));
        self.activate_current_tab()
    }

    /// Resets all Browser Shell and plugin keyboard shortcuts to factory defaults.
    pub fn reset_all_keybindings_to_default(&mut self) {
        self.shell_settings.shell_keybinds.clear();
        self.shell_settings.plugin_keybinds.clear();
        self.keybind_drafts.clear();
        self.recompile_shell_keybinds();
        self.router.recompile_plugin_keybinds(&self.shell_settings);
        self.save_shell_settings();
        self.set_pending_reset(None);
    }

    fn open_or_record_profile_folder(&mut self, folder: PathBuf) {
        let _ = std::fs::create_dir_all(&folder);
        if self.profile.is_sandboxed {
            self.opened_profile_folders.push(folder.clone());
            self.settings_backup_status = Some(SettingsBackupStatus::Success(format!(
                "Opened folder {}",
                folder.display()
            )));
            return;
        }
        if open_local_folder(&folder) {
            self.settings_backup_status = Some(SettingsBackupStatus::Success(format!(
                "Opened folder {}",
                folder.display()
            )));
        } else {
            self.settings_backup_status = Some(SettingsBackupStatus::Error(format!(
                "Failed to open folder {}",
                folder.display()
            )));
        }
    }

    pub fn spawn_new_window_with_tree(
        &mut self,
        mut tree: TabTree<PluginRoute>,
        width: f32,
        height: f32,
        sidebar_visible: bool,
    ) -> (iced::window::Id, Task<ShellMessage>) {
        let main_open_task = self.ensure_main_window_opened();
        let next_id = self.max_next_tab_id();
        tree.bump_next_id(next_id);

        let w = width.max(480.0);
        let h = height.max(360.0);
        let (win_id, open_task) = iced::window::open(Self::window_settings(
            &self.profile.app_id,
            w,
            h,
            iced::window::Position::Default,
        ));

        let mut win_state = AppWindowState::new(win_id, tree);
        win_state.sidebar_visible = sidebar_visible;
        win_state.window_width = w;
        win_state.window_height = h;
        self.app_window_order.push(win_id);
        self.app_windows.insert(win_id, win_state);
        self.focus_app_window(win_id);
        self.sync_and_save_session();
        let act_task = self.activate_current_tab();
        (
            win_id,
            Task::batch(vec![
                main_open_task,
                open_task.map(ShellMessage::AppWindowOpened),
                act_task,
            ]),
        )
    }

    fn apply_plugin_outcome(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) -> Task<ShellMessage> {
        let mut tasks = vec![outcome.task.map(ShellMessage::Plugin)];

        if outcome.save_settings
            && let Some(pid) = source_plugin_id
        {
            self.router.save_plugin_settings(pid, &self.profile);
        }

        if let Some(st) = outcome.settings_status {
            self.settings_backup_status = Some(st);
        }

        if let Some(clip) = outcome.clipboard_write {
            self.last_clipboard_content = Some(clip.clone());
            tasks.push(iced::clipboard::write(clip).discard());
        }

        for (tid, badge) in outcome.badge_updates {
            if let Some(node) = self.tab_tree.nodes.get_mut(&tid) {
                node.badge = badge;
            } else {
                for win in self.app_windows.values_mut() {
                    if let Some(node) = win.tab_tree.nodes.get_mut(&tid) {
                        node.badge = badge;
                        break;
                    }
                }
            }
        }

        for (tid, title) in outcome.title_updates {
            self.tab_tree.rename_tab(tid, title.clone());
            for win in self.app_windows.values_mut() {
                win.tab_tree.rename_tab(tid, title.clone());
            }
        }

        for upd in outcome.route_updates {
            let new_title = upd
                .new_title
                .unwrap_or_else(|| upd.route.default_title());
            let new_kind = ShellTabKind::View(upd.route.clone());
            if self.tab_tree.nodes.contains_key(&upd.tab_id) {
                if upd.record_history {
                    self.tab_tree
                        .navigate_tab_in_place(upd.tab_id, new_title, new_kind);
                } else {
                    self.tab_tree.set_tab_kind_without_history(
                        upd.tab_id,
                        Some(new_title),
                        new_kind,
                    );
                }
                if self.tab_tree.active_tab_id == Some(upd.tab_id)
                    && let Some(uri) = upd.route.canonical_uri()
                {
                    self.sidebar_url_input = uri;
                }
            } else {
                for win in self.app_windows.values_mut() {
                    if win.tab_tree.nodes.contains_key(&upd.tab_id) {
                        if upd.record_history {
                            win.tab_tree
                                .navigate_tab_in_place(upd.tab_id, new_title, new_kind);
                        } else {
                            win.tab_tree.set_tab_kind_without_history(
                                upd.tab_id,
                                Some(new_title),
                                new_kind,
                            );
                        }
                        break;
                    }
                }
            }
        }

        for (src, nav) in outcome.nav_actions {
            let eff_src = src.or_else(|| {
                self.tab_tree
                    .active_tab_id
                    .filter(|&id| self.tab_tree.is_replaceable_blank_tab(id))
            });
            let router_ref = &self.router;
            let nav_out = self
                .tab_tree
                .apply_nav_action(eff_src, nav, |a, b| router_ref.routes_match(a, b));
            self.sync_plugins_open_tree();
            if let Some(node) = self.tab_tree.nodes.get(&nav_out.tab_id).cloned() {
                let is_now_active = self.tab_tree.active_tab_id == Some(nav_out.tab_id);
                if is_now_active
                    && let Some(uri) = node.kind.canonical_uri()
                {
                    self.sidebar_url_input = uri;
                }
                let is_priv = self.tab_tree.is_private_window || node.is_private;
                if let ShellTabKind::View(route) = &node.kind {
                    if is_now_active {
                        let act_out = self.router.on_tab_activated(
                            nav_out.tab_id,
                            route,
                            is_priv,
                            &self.shell_settings,
                            self.profile.is_standalone,
                        );
                        tasks.push(self.apply_plugin_outcome(Some(&route.plugin_id), act_out));
                    } else if !nav_out.was_existing {
                        let bg_out = self.router.on_tab_opened_background(
                            nav_out.tab_id,
                            route,
                            is_priv,
                            &self.shell_settings,
                            self.profile.is_standalone,
                        );
                        tasks.push(self.apply_plugin_outcome(Some(&route.plugin_id), bg_out));
                    }
                }
            }
            if nav_out.was_existing {
                self.tab_blink = Some(TabBlinkState {
                    tab_id: nav_out.tab_id,
                    start_time: std::time::Instant::now(),
                });
            }
        }

        for req in outcome.cross_url_actions {
            tasks.push(self.handle_cross_url_request(req));
        }

        if let Some(sec) = outcome.open_settings_section {
            tasks.push(self.open_settings(if sec.is_empty() { None } else { Some(&sec) }));
        }

        for cmd in outcome.shell_commands {
            let win = self.main_window_id;
            tasks.push(self.execute_shell_command(win, cmd));
        }

        if let Some(pid) = source_plugin_id {
            for aux_act in outcome.aux_window_actions {
                tasks.push(self.handle_aux_window_action(pid, aux_act));
            }
        }

        self.sync_and_save_session();
        Task::batch(tasks)
    }

    fn handle_aux_window_action(
        &mut self,
        plugin_id: &str,
        action: AuxWindowAction,
    ) -> Task<ShellMessage> {
        match action {
            AuxWindowAction::Open(spec) => self.open_auxiliary_window(plugin_id, spec),
            AuxWindowAction::Close(key) => {
                let existing_id = self
                    .aux_windows
                    .iter()
                    .find_map(|(&wid, a)| (a.plugin_id == plugin_id && a.key == key).then_some(wid));
                if let Some(wid) = existing_id {
                    self.aux_windows.remove(&wid);
                    return iced::window::close(wid);
                }
                Task::none()
            }
            AuxWindowAction::SetAlwaysOnTop { key, always_on_top } => {
                if let Some((&wid, aux)) = self
                    .aux_windows
                    .iter_mut()
                    .find(|(_, a)| a.plugin_id == plugin_id && a.key == key)
                {
                    aux.always_on_top = always_on_top;
                    let level = if always_on_top {
                        iced::window::Level::AlwaysOnTop
                    } else {
                        iced::window::Level::Normal
                    };
                    return iced::window::set_level(wid, level);
                }
                Task::none()
            }
        }
    }

    fn open_auxiliary_window(
        &mut self,
        plugin_id: &str,
        spec: AuxiliaryWindowSpec,
    ) -> Task<ShellMessage> {
        if let Some(&existing_id) = self
            .aux_windows
            .iter()
            .find_map(|(wid, a)| (a.plugin_id == plugin_id && a.key == spec.key).then_some(wid))
        {
            let mut tasks = vec![iced::window::gain_focus(existing_id)];
            if let Some(fid) = spec.focus_widget_id {
                tasks.push(operation::focus(Id::new(fid)));
            }
            return Task::batch(tasks);
        }

        #[allow(unused_variables)]
        let app_id_full = if spec.application_id_suffix.is_empty() {
            self.profile.app_id.clone()
        } else {
            format!("{},{}", self.profile.app_id, spec.application_id_suffix)
        };
        let w = spec.width.max(240.0);
        let h = spec.height.max(180.0);
        let level = if spec.always_on_top {
            iced::window::Level::AlwaysOnTop
        } else {
            iced::window::Level::Normal
        };
        let (win_id, open_task) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(w, h),
            position: iced::window::Position::Default,
            level,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: app_id_full,
                override_redirect: false,
            },
            ..Default::default()
        });
        self.aux_windows.insert(
            win_id,
            ActiveAuxWindow {
                plugin_id: plugin_id.to_string(),
                key: spec.key,
                width: w,
                height: h,
                always_on_top: spec.always_on_top,
            },
        );
        let mut tasks = vec![open_task.map(ShellMessage::AuxWindowOpened)];
        if let Some(fid) = spec.focus_widget_id {
            tasks.push(operation::focus(Id::new(fid)));
        }
        Task::batch(tasks)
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

        let source_tab = req.source_tab.or(self.tab_tree.active_tab_id);
        let is_priv = self.tab_tree.is_private_context(source_tab);
        let active_route = source_tab
            .and_then(|tid| self.tab_tree.nodes.get(&tid))
            .and_then(|n| match &n.kind {
                ShellTabKind::View(r) => Some(r.clone()),
                _ => None,
            });

        let Some((parsed_nav, fetch_task)) = self.router.parse_url(
            trimmed,
            active_route.as_ref(),
            is_priv,
            &self.shell_settings,
            self.profile.is_standalone,
        ) else {
            self.launch_or_record_external_url(trimmed);
            return Task::none();
        };

        let (route, title) = match &parsed_nav {
            NavAction::OpenNew { route, title }
            | NavAction::OpenBackground { route, title }
            | NavAction::FocusOrOpen { route, title, .. }
            | NavAction::ReplaceActive { route, title } => (route.clone(), title.clone()),
        };

        let effective_nav = match req.mode {
            CrossUrlMode::OpenBackground => NavAction::FocusOrOpen {
                route: route.clone(),
                title,
                focus: false,
            },
            CrossUrlMode::ReplaceActive => NavAction::ReplaceActive {
                route: route.clone(),
                title,
            },
            CrossUrlMode::OpenChild | CrossUrlMode::ForceExternal => match parsed_nav {
                NavAction::FocusOrOpen { route, title, .. } => NavAction::FocusOrOpen {
                    route,
                    title,
                    focus: true,
                },
                other => other,
            },
        };

        let router_ref = &self.router;
        let nav_out = self
            .tab_tree
            .apply_nav_action(source_tab, effective_nav, |a, b| router_ref.routes_match(a, b));
        if self.tab_tree.active_tab_id == Some(nav_out.tab_id)
            && let Some(uri) = route.canonical_uri()
        {
            self.sidebar_url_input = uri;
        }
        if nav_out.was_existing && req.mode != CrossUrlMode::OpenBackground {
            self.tab_blink = Some(TabBlinkState {
                tab_id: nav_out.tab_id,
                start_time: std::time::Instant::now(),
            });
        }
        self.sync_plugins_open_tree();
        let pid = route.plugin_id.clone();
        let act_out = self.router.on_tab_activated(
            nav_out.tab_id,
            &route,
            is_priv,
            &self.shell_settings,
            self.profile.is_standalone,
        );
        let act_task = self.apply_plugin_outcome(Some(&pid), act_out);
        self.sync_and_save_session();
        Task::batch(vec![act_task, fetch_task.map(ShellMessage::Plugin)])
    }

    /// Handles external CLI or single-instance Unix socket IPC open requests.
    pub fn handle_external_open(&mut self, req: ExternalOpenRequest) -> Task<ShellMessage> {
        let mut tasks = Vec::new();

        let def_w = self.shell_settings.window_width.max(480.0);
        let def_h = self.shell_settings.window_height.max(360.0);

        // 1. Resolve target window (never hijack an existing PrivateWindow unless creating one)
        if req.private_window {
            let mut tree = TabTree::new_private_window();
            if req.urls.is_empty() {
                tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            }
            let (_wid, win_task) = self.spawn_new_window_with_tree(tree, def_w, def_h, true);
            tasks.push(win_task);
        } else if req.new_window {
            let mut tree = TabTree::new();
            if req.urls.is_empty() {
                tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            }
            let (_wid, win_task) = self.spawn_new_window_with_tree(tree, def_w, def_h, true);
            tasks.push(win_task);
        } else if self.tab_tree.is_private_window {
            // Find the most recently focused non-private window, or spawn a fresh regular window
            let last_regular = self.app_window_order.iter().rev().copied().find(|&wid| {
                Some(wid) != self.main_window_id
                    && self
                        .app_windows
                        .get(&wid)
                        .is_some_and(|w| !w.tab_tree.is_private_window)
            });
            if let Some(reg_id) = last_regular {
                self.focus_app_window(reg_id);
            } else {
                let tree = TabTree::new();
                let (_wid, win_task) = self.spawn_new_window_with_tree(tree, def_w, def_h, true);
                tasks.push(win_task);
            }
        }

        if req.urls.is_empty() {
            if req.private_tab && !req.private_window {
                let id =
                    self.tab_tree
                        .add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                self.tab_tree.select_tab(id);
            }
            if !req.background
                && let Some(wid) = self.main_window_id
            {
                tasks.push(iced::window::gain_focus(wid));
            }
            self.sync_and_save_session();
            return Task::batch(tasks);
        }

        let want_private_tab = req.private_tab || self.tab_tree.is_private_window;
        tasks.push(self.open_urls_in_active_window(&req.urls, want_private_tab, !req.background));

        if !req.background
            && let Some(wid) = self.main_window_id
        {
            tasks.push(iced::window::gain_focus(wid));
        }
        self.sync_and_save_session();
        Task::batch(tasks)
    }

    fn open_urls_in_active_window(
        &mut self,
        urls: &[String],
        want_private_tab: bool,
        focus: bool,
    ) -> Task<ShellMessage> {
        let mut tasks = Vec::new();
        for raw_url in urls {
            let trimmed = raw_url.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((parsed_nav, fetch_task)) = self.router.parse_url(
                trimmed,
                None,
                want_private_tab,
                &self.shell_settings,
                self.profile.is_standalone,
            ) {
                let (route, title) = match parsed_nav {
                    NavAction::OpenNew { route, title }
                    | NavAction::OpenBackground { route, title }
                    | NavAction::FocusOrOpen { route, title, .. }
                    | NavAction::ReplaceActive { route, title } => (route, title),
                };
                let tab_id = self.open_external_route_in_current_tree(
                    title,
                    route.clone(),
                    want_private_tab,
                    focus,
                );
                self.sync_plugins_open_tree();
                let pid = route.plugin_id.clone();
                let act_out = self.router.on_tab_activated(
                    tab_id,
                    &route,
                    want_private_tab,
                    &self.shell_settings,
                    self.profile.is_standalone,
                );
                tasks.push(self.apply_plugin_outcome(Some(&pid), act_out));
                tasks.push(fetch_task.map(ShellMessage::Plugin));
            } else {
                // Unclaimed URL from CLI/IPC:
                // Only invoke external browser automatically if an explicit fallback browser binary
                // is configured; otherwise open a safe `bough://unclaimed` tab to prevent OS
                // default-browser spawn loops (`xdg-open -> bough -> xdg-open`).
                let has_explicit_fallback = self
                    .shell_settings
                    .fallback_browser_command
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|s| !s.is_empty());
                if has_explicit_fallback {
                    self.launch_or_record_external_url(trimmed);
                } else {
                    let unclaimed_route = PluginRoute::unclaimed(trimmed);
                    let title = unclaimed_route.title.clone();
                    let _ = self.open_external_route_in_current_tree(
                        title,
                        unclaimed_route,
                        want_private_tab,
                        focus,
                    );
                }
            }
        }
        self.sync_and_save_session();
        Task::batch(tasks)
    }

    fn open_external_route_in_current_tree(
        &mut self,
        title: String,
        route: PluginRoute,
        want_private: bool,
        focus: bool,
    ) -> TabId {
        // Replace single initial Blank tab if tree only has that Blank tab
        if self.tab_tree.nodes.len() == 1
            && let Some(active_id) = self.tab_tree.active_tab_id
            && self.tab_tree.is_replaceable_blank_tab(active_id)
            && self
                .tab_tree
                .nodes
                .get(&active_id)
                .is_some_and(|n| n.is_private == want_private || self.tab_tree.is_private_window)
        {
            self.tab_tree
                .replace_tab_in_place(active_id, title, ShellTabKind::View(route.clone()));
            if focus && let Some(uri) = route.canonical_uri() {
                self.sidebar_url_input = uri;
            }
            return active_id;
        }

        let prev_active = self.tab_tree.active_tab_id;
        let id = if want_private {
            self.tab_tree
                .add_private_tab(None, title, ShellTabKind::View(route.clone()))
        } else {
            self.tab_tree
                .add_tab(None, title, ShellTabKind::View(route.clone()))
        };
        if focus {
            self.tab_tree.select_tab(id);
            if let Some(uri) = route.canonical_uri() {
                self.sidebar_url_input = uri;
            }
        } else if let Some(prev) = prev_active {
            self.tab_tree.active_tab_id = Some(prev);
        }
        id
    }

    pub fn activate_current_tab(&mut self) -> Task<ShellMessage> {
        self.sync_plugins_open_tree();
        let Some(active) = self.tab_tree.get_active_tab().cloned() else {
            return Task::none();
        };
        if let Some(uri) = active.kind.canonical_uri() {
            self.sidebar_url_input = uri;
        } else {
            self.sidebar_url_input.clear();
        }
        let is_priv = self.tab_tree.is_private_window || active.is_private;
        match &active.kind {
            ShellTabKind::View(route) => {
                let pid = route.plugin_id.clone();
                let out = self.router.on_tab_activated(
                    active.id,
                    route,
                    is_priv,
                    &self.shell_settings,
                    self.profile.is_standalone,
                );
                self.apply_plugin_outcome(Some(&pid), out)
            }
            ShellTabKind::Container => {
                let out = self.router.on_container_activated(
                    &self.tab_tree,
                    active.id,
                    is_priv,
                    &self.shell_settings,
                    self.profile.is_standalone,
                );
                self.apply_plugin_outcome(None, out)
            }
            ShellTabKind::Blank => Task::none(),
        }
    }

    fn notify_active_container_if_needed(&mut self) -> Task<ShellMessage> {
        self.sync_plugins_open_tree();
        if let Some(active) = self.tab_tree.get_active_tab().cloned()
            && matches!(active.kind, ShellTabKind::Container)
        {
            let is_priv = self.tab_tree.is_private_window || active.is_private;
            let out = self.router.on_container_children_changed(
                &self.tab_tree,
                active.id,
                is_priv,
                &self.shell_settings,
                self.profile.is_standalone,
            );
            return self.apply_plugin_outcome(None, out);
        }
        Task::none()
    }

    pub fn update(&mut self, message: ShellMessage) -> Task<ShellMessage> {
        match message {
            ShellMessage::ExternalOpen(req) => self.handle_external_open(req),
            ShellMessage::MainWindowOpened(id) => {
                self.main_window_id = Some(id);
                if !self.app_window_order.contains(&id) {
                    self.app_window_order.insert(0, id);
                }
                self.query_all_app_window_positions()
            }
            ShellMessage::AppWindowOpened(_) => self.query_all_app_window_positions(),
            ShellMessage::SettingsWindowOpened(id) => {
                self.settings_window_id = Some(id);
                self.is_settings_window_open = true;
                Task::none()
            }
            ShellMessage::AuxWindowOpened(_) => Task::none(),
            ShellMessage::WindowPositionUpdated {
                window_id,
                position,
            } => {
                if let Some(aux) = self.aux_windows.get(&window_id).cloned()
                    && let Some(pos) = position
                {
                    let out = self
                        .router
                        .on_auxiliary_window_moved(&aux.plugin_id, &aux.key, pos);
                    return self.apply_plugin_outcome(Some(&aux.plugin_id), out);
                }
                if Some(window_id) == self.main_window_id {
                    if position.is_some() {
                        self.window_position = position;
                    }
                } else if let Some(w) = self.app_windows.get_mut(&window_id)
                    && position.is_some()
                {
                    w.window_position = position;
                }
                Task::none()
            }
            ShellMessage::WindowFocused(window_id) => {
                if self.dragged_tab.is_none()
                    && self.is_app_window(window_id)
                    && self.main_window_id != Some(window_id)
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
                if self.settings_window_id == Some(window_id) {
                    self.shell_settings.settings_window_width =
                        width.max(MIN_SETTINGS_WINDOW_WIDTH);
                    self.shell_settings.settings_window_height =
                        height.max(MIN_SETTINGS_WINDOW_HEIGHT);
                    self.save_shell_settings();
                    return Task::none();
                }
                if let Some(aux) = self.aux_windows.get_mut(&window_id) {
                    aux.width = width;
                    aux.height = height;
                    let pid = aux.plugin_id.clone();
                    let key = aux.key.clone();
                    let out = self
                        .router
                        .on_auxiliary_window_resized(&pid, &key, width, height);
                    return self.apply_plugin_outcome(Some(&pid), out);
                }
                if let Some(win) = self.app_windows.get_mut(&window_id) {
                    win.window_width = width;
                    win.window_height = height;
                } else {
                    self.window_width = width;
                    self.window_height = height;
                    let clamped_w = width.max(480.0);
                    let clamped_h = height.max(360.0);
                    if (self.shell_settings.window_width - clamped_w).abs() > 0.5
                        || (self.shell_settings.window_height - clamped_h).abs() > 0.5
                    {
                        self.shell_settings.window_width = clamped_w;
                        self.shell_settings.window_height = clamped_h;
                        self.save_shell_settings();
                    }
                    let sidebar_w = if self.sidebar_visible {
                        self.shell_settings.sidebar_width
                    } else {
                        0.0
                    };
                    let content_w = (width - sidebar_w).max(320.0);
                    let content_h = (height - 56.0).max(240.0);
                    self.router.notify_window_resized(
                        self.tab_tree.active_tab_id,
                        content_w,
                        content_h,
                    );
                }
                Task::none()
            }
            ShellMessage::WindowCloseRequested(window_id) => {
                if self.settings_window_id == Some(window_id) {
                    return self.close_settings_window();
                }
                if let Some(aux) = self.aux_windows.remove(&window_id) {
                    let out = self
                        .router
                        .on_auxiliary_window_close_requested(&aux.plugin_id, &aux.key);
                    let plug_task = self.apply_plugin_outcome(Some(&aux.plugin_id), out);
                    return Task::batch(vec![plug_task, iced::window::close(window_id)]);
                }
                self.close_browser_window_requested(window_id)
            }
            ShellMessage::WindowClosed(window_id) => {
                if self.settings_window_id == Some(window_id) {
                    self.settings_window_id = None;
                    self.is_settings_window_open = false;
                    self.set_pending_reset(None);
                    return Task::none();
                }
                if let Some(aux) = self.aux_windows.remove(&window_id) {
                    let out = self
                        .router
                        .on_auxiliary_window_close_requested(&aux.plugin_id, &aux.key);
                    return self.apply_plugin_outcome(Some(&aux.plugin_id), out);
                }
                if let Some(win) = self.app_windows.remove(&window_id) {
                    self.app_window_order.retain(|&id| id != window_id);
                    for (&tid, node) in &win.tab_tree.nodes {
                        let is_priv = win.tab_tree.is_private_window || node.is_private;
                        if let ShellTabKind::View(r) = &node.kind {
                            self.router.on_tab_stashed(tid, &r.plugin_id, is_priv);
                        }
                        self.search_states.remove(&tid);
                    }
                    let snap = win.tab_tree.to_window_snapshot(
                        win.window_width.round().max(320.0) as u32,
                        win.window_height.round().max(240.0) as u32,
                        win.sidebar_visible,
                    );
                    self.tab_tree.push_closed_window(snap);
                    self.notify_closed_tabs_pruned();
                    self.cleanup_private_state_if_needed();
                    self.sync_and_save_session();
                    return Task::none();
                }
                if self.main_window_id == Some(window_id) {
                    let next_win_id = self
                        .app_window_order
                        .iter()
                        .copied()
                        .find(|&id| Some(id) != self.main_window_id && self.app_windows.contains_key(&id));
                    if let Some(next_id) = next_win_id {
                        self.focus_app_window(next_id);
                        if let Some(closed_old) = self.app_windows.remove(&window_id) {
                            for (&tid, node) in &closed_old.tab_tree.nodes {
                                let is_priv =
                                    closed_old.tab_tree.is_private_window || node.is_private;
                                if let ShellTabKind::View(r) = &node.kind {
                                    self.router.on_tab_stashed(tid, &r.plugin_id, is_priv);
                                }
                            }
                            let snap = closed_old.tab_tree.to_window_snapshot(
                                closed_old.window_width.round().max(320.0) as u32,
                                closed_old.window_height.round().max(240.0) as u32,
                                closed_old.sidebar_visible,
                            );
                            self.tab_tree.push_closed_window(snap);
                        }
                        self.app_window_order.retain(|&id| id != window_id);
                        self.notify_closed_tabs_pruned();
                        self.cleanup_private_state_if_needed();
                        self.sync_and_save_session();
                        return Task::none();
                    }
                    self.main_window_id = None;
                    self.app_window_order.retain(|&id| id != window_id);
                    let close_settings_task = self.close_settings_window();
                    self.cleanup_private_state_if_needed();
                    self.sync_and_save_session();
                    return Task::batch(vec![close_settings_task, iced::exit()]);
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
                    if self.is_app_window(target_win) && self.main_window_id != Some(target_win) {
                        self.focus_app_window(target_win);
                    }
                    return self.update(*inner_msg);
                }
                if self.is_app_window(window_id) && self.main_window_id != Some(window_id) {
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
            ShellMessage::FileDropped(window_id, path) => {
                if let Some(aux) = self.aux_windows.get(&window_id).cloned() {
                    let out = self.router.on_file_dropped(
                        &aux.plugin_id,
                        window_id,
                        self.tab_tree.active_tab_id,
                        path,
                    );
                    return self.apply_plugin_outcome(Some(&aux.plugin_id), out);
                }
                if self.is_app_window(window_id) && self.main_window_id != Some(window_id) {
                    self.focus_app_window(window_id);
                }
                if let Some(pid) = self.active_plugin_for_tree(&self.tab_tree).map(str::to_string) {
                    let out = self.router.on_file_dropped(
                        &pid,
                        window_id,
                        self.tab_tree.active_tab_id,
                        path,
                    );
                    return self.apply_plugin_outcome(Some(&pid), out);
                }
                Task::none()
            }
            ShellMessage::Plugin(rmsg) => {
                let pid = rmsg.plugin_id.clone();
                let ctx = self.make_plugin_update_ctx(self.main_window_id);
                let out = self.router.update_plugin(ctx, rmsg);
                self.apply_plugin_outcome(Some(&pid), out)
            }
            ShellMessage::SettingsUi(smsg) => self.handle_settings_ui_message(smsg, false),
            ShellMessage::SettingsWindowUi(smsg) => self.handle_settings_ui_message(smsg, true),
            ShellMessage::ExportSettingsFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.settings_backup_path = path.to_string_lossy().to_string();
                    return self.export_all_settings_to_path(&path);
                }
                Task::none()
            }
            ShellMessage::ImportSettingsFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.settings_backup_path = path.to_string_lossy().to_string();
                    return self.import_all_settings_from_path(&path);
                }
                Task::none()
            }
            ShellMessage::ProfileConfigDirPicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.apply_profile_config_dir(Some(path));
                }
                Task::none()
            }
            ShellMessage::ProfileDataDirPicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.apply_profile_data_dir(Some(path));
                }
                Task::none()
            }
            ShellMessage::ProfileSessionFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.apply_profile_session_file(Some(path));
                }
                Task::none()
            }
            ShellMessage::SettingsExportCompleted(res) => {
                match res {
                    Ok(path) => {
                        self.settings_backup_status = Some(SettingsBackupStatus::Success(format!(
                            "Exported all settings to {}",
                            path.display()
                        )));
                    }
                    Err(err) => {
                        self.settings_backup_status = Some(SettingsBackupStatus::Error(err));
                    }
                }
                Task::none()
            }
            ShellMessage::SettingsImportCompleted(res) => match res {
                Ok(boxed) => {
                    let (path, bundle) = *boxed;
                    self.apply_imported_settings_bundle(&path, bundle)
                }
                Err(err) => {
                    self.settings_backup_status = Some(SettingsBackupStatus::Error(err));
                    Task::none()
                }
            },
            ShellMessage::DefaultView(dmsg) => self.handle_default_view_message(dmsg),
            ShellMessage::SearchBar(smsg) => self.handle_search_bar_message(smsg),
            ShellMessage::Sidebar(smsg) => self.handle_sidebar_message(smsg),
            ShellMessage::ShellCmd(cmd) => self.execute_shell_command(self.main_window_id, cmd),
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
                    self.shell_settings.sidebar_width =
                        x.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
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
                self.shell_settings.sidebar_width = 250.0;
                self.save_shell_settings();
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
        }
    }

    fn close_browser_window_requested(&mut self, window_id: iced::window::Id) -> Task<ShellMessage> {
        if let Some(win) = self.app_windows.remove(&window_id) {
            self.app_window_order.retain(|&id| id != window_id);
            for (&tid, node) in &win.tab_tree.nodes {
                let is_priv = win.tab_tree.is_private_window || node.is_private;
                if let ShellTabKind::View(r) = &node.kind {
                    self.router.on_tab_stashed(tid, &r.plugin_id, is_priv);
                }
                self.search_states.remove(&tid);
            }
            let snap = win.tab_tree.to_window_snapshot(
                win.window_width.round().max(320.0) as u32,
                win.window_height.round().max(240.0) as u32,
                win.sidebar_visible,
            );
            self.tab_tree.push_closed_window(snap);
            self.notify_closed_tabs_pruned();
            self.cleanup_private_state_if_needed();
            self.sync_and_save_session();
            return iced::window::close(window_id);
        }

        if Some(window_id) == self.main_window_id {
            let next_win_id = self
                .app_window_order
                .iter()
                .copied()
                .find(|&id| Some(id) != self.main_window_id && self.app_windows.contains_key(&id));
            if let Some(next_id) = next_win_id {
                self.focus_app_window(next_id);
                if let Some(closed_old) = self.app_windows.remove(&window_id) {
                    for (&tid, node) in &closed_old.tab_tree.nodes {
                        let is_priv = closed_old.tab_tree.is_private_window || node.is_private;
                        if let ShellTabKind::View(r) = &node.kind {
                            self.router.on_tab_stashed(tid, &r.plugin_id, is_priv);
                        }
                    }
                    let snap = closed_old.tab_tree.to_window_snapshot(
                        closed_old.window_width.round().max(320.0) as u32,
                        closed_old.window_height.round().max(240.0) as u32,
                        closed_old.sidebar_visible,
                    );
                    self.tab_tree.push_closed_window(snap);
                }
                self.app_window_order.retain(|&id| id != window_id);
                self.notify_closed_tabs_pruned();
                self.cleanup_private_state_if_needed();
                self.sync_and_save_session();
                return iced::window::close(window_id);
            }
            let close_settings_task = self.close_settings_window();
            self.cleanup_private_state_if_needed();
            self.sync_and_save_session();
            return Task::batch(vec![close_settings_task, iced::exit()]);
        }
        iced::window::close(window_id)
    }

    fn handle_settings_ui_message(
        &mut self,
        msg: ShellSettingsMessage,
        from_settings_window: bool,
    ) -> Task<ShellMessage> {
        match msg {
            ShellSettingsMessage::SelectSection(sec) => {
                self.set_pending_reset(None);
                if from_settings_window {
                    self.settings_window_section = sec;
                    return Task::none();
                }
                if let Some(active_id) = self.tab_tree.active_tab_id
                    && let Some(node) = self.tab_tree.nodes.get(&active_id)
                    && matches!(&node.kind, ShellTabKind::View(r) if r.is_settings())
                {
                    let new_route = PluginRoute::settings(Some(&sec));
                    if let Some(uri) = new_route.canonical_uri() {
                        self.sidebar_url_input = uri;
                    }
                    self.tab_tree.replace_tab_in_place(
                        active_id,
                        "Settings".to_string(),
                        ShellTabKind::View(new_route),
                    );
                    self.sync_and_save_session();
                }
                Task::none()
            }
            ShellSettingsMessage::CloseSettingsWindow => self.close_settings_window(),
            ShellSettingsMessage::DismissSettingsStatus => {
                self.settings_backup_status = None;
                Task::none()
            }
            ShellSettingsMessage::SetGlobalTheme(theme_id) => {
                if theme_id.eq_ignore_ascii_case("custom")
                    && self.shell_settings.custom_colors.is_none()
                {
                    let cur = self.global_palette();
                    self.shell_settings.custom_colors = Some(CustomColors::from_palette(&cur));
                }
                self.custom_color_drafts
                    .retain(|k, _| !k.starts_with("global:"));
                self.shell_settings.theme = theme_id;
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::LoadPresetIntoGlobalCustom(preset_id) => {
                if let Some(preset) = ThemePreset::from_id(&preset_id) {
                    self.shell_settings.custom_colors = Some(preset.colors());
                    self.shell_settings.theme = "custom".to_string();
                    self.custom_color_drafts
                        .retain(|k, _| !k.starts_with("global:"));
                    self.save_shell_settings();
                }
                Task::none()
            }
            ShellSettingsMessage::SetCustomColorField { field, value } => {
                self.custom_color_drafts
                    .insert(format!("global:{field}"), value.clone());
                if let Some(norm) = CustomColors::normalize_hex_color(&value) {
                    let mut colors = self
                        .shell_settings
                        .custom_colors
                        .clone()
                        .unwrap_or_else(|| self.shell_settings.global_colors());
                    if colors.set_field(&field, norm) {
                        self.shell_settings.custom_colors = Some(colors);
                        self.shell_settings.theme = "custom".to_string();
                        self.save_shell_settings();
                    }
                }
                Task::none()
            }
            ShellSettingsMessage::ToggleKeepSidebarGlobal(val) => {
                self.shell_settings.keep_sidebar_global_theme = val;
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::SetPluginThemeOverride { plugin_id, theme } => {
                let prefix = format!("plugin:{plugin_id}:");
                self.custom_color_drafts
                    .retain(|k, _| !k.starts_with(&prefix));
                if let Some(t) = theme {
                    let existing_custom = self
                        .shell_settings
                        .plugin_themes
                        .get(&plugin_id)
                        .and_then(|o| o.custom_colors.clone());
                    let custom_colors = if t.eq_ignore_ascii_case("custom") {
                        Some(existing_custom.unwrap_or_else(|| {
                            let prev_pal = self.content_palette_for_plugin(Some(&plugin_id));
                            CustomColors::from_palette(&prev_pal)
                        }))
                    } else {
                        existing_custom
                    };
                    self.shell_settings.plugin_themes.insert(
                        plugin_id,
                        bough_core::PluginThemeOverride {
                            theme: t,
                            custom_colors,
                        },
                    );
                } else {
                    self.shell_settings.plugin_themes.remove(&plugin_id);
                }
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::LoadPresetIntoPluginCustom {
                plugin_id,
                preset_id,
            } => {
                if let Some(preset) = ThemePreset::from_id(&preset_id) {
                    let prefix = format!("plugin:{plugin_id}:");
                    self.custom_color_drafts
                        .retain(|k, _| !k.starts_with(&prefix));
                    self.shell_settings.plugin_themes.insert(
                        plugin_id,
                        bough_core::PluginThemeOverride {
                            theme: "custom".to_string(),
                            custom_colors: Some(preset.colors()),
                        },
                    );
                    self.save_shell_settings();
                }
                Task::none()
            }
            ShellSettingsMessage::SetPluginCustomColorField {
                plugin_id,
                field,
                value,
            } => {
                self.custom_color_drafts
                    .insert(format!("plugin:{plugin_id}:{field}"), value.clone());
                if let Some(norm) = CustomColors::normalize_hex_color(&value) {
                    let mut colors = self
                        .shell_settings
                        .plugin_themes
                        .get(&plugin_id)
                        .and_then(|o| o.custom_colors.clone())
                        .unwrap_or_else(|| {
                            let prev_pal = self.content_palette_for_plugin(Some(&plugin_id));
                            CustomColors::from_palette(&prev_pal)
                        });
                    if colors.set_field(&field, norm) {
                        self.shell_settings.plugin_themes.insert(
                            plugin_id,
                            bough_core::PluginThemeOverride {
                                theme: "custom".to_string(),
                                custom_colors: Some(colors),
                            },
                        );
                        self.save_shell_settings();
                    }
                }
                Task::none()
            }
            ShellSettingsMessage::FilterKeybindsChanged(q) => {
                self.keybind_filter_query = q;
                Task::none()
            }
            ShellSettingsMessage::SetShellKeybind {
                action_name,
                raw_csv,
            } => {
                let draft_key = format!("shell:{action_name}");
                self.keybind_drafts
                    .insert(draft_key.clone(), raw_csv.clone());
                if let Ok(parsed) = parse_shell_chord_csv(&raw_csv) {
                    assign_shell_keybind_exclusive(
                        &mut self.shell_settings.shell_keybinds,
                        &action_name,
                        parsed,
                    );
                    self.keybind_drafts
                        .retain(|k, _| k == &draft_key || !k.starts_with("shell:"));
                    self.recompile_shell_keybinds();
                    self.save_shell_settings();
                }
                Task::none()
            }
            ShellSettingsMessage::ResetShellKeybind(action_name) => {
                self.shell_settings.shell_keybinds.remove(&action_name);
                self.keybind_drafts.remove(&format!("shell:{action_name}"));
                self.recompile_shell_keybinds();
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::ResetAllShellKeybinds => {
                self.shell_settings.shell_keybinds.clear();
                self.keybind_drafts.retain(|k, _| !k.starts_with("shell:"));
                self.recompile_shell_keybinds();
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::SetPluginKeybind {
                plugin_id,
                action_id,
                raw_csv,
            } => {
                let draft_key = format!("plugin:{plugin_id}:{action_id}");
                let prefix = format!("plugin:{plugin_id}:");
                self.keybind_drafts
                    .insert(draft_key.clone(), raw_csv.clone());
                if let Ok(parsed) = parse_plugin_sequence_csv(&raw_csv) {
                    let specs = self.router.plugin_keybind_specs(&plugin_id);
                    assign_plugin_keybind_exclusive(
                        self.shell_settings
                            .plugin_keybinds
                            .entry(plugin_id)
                            .or_default(),
                        &specs,
                        &action_id,
                        parsed,
                    );
                    self.keybind_drafts
                        .retain(|k, _| k == &draft_key || !k.starts_with(&prefix));
                    self.router.recompile_plugin_keybinds(&self.shell_settings);
                    self.save_shell_settings();
                }
                Task::none()
            }
            ShellSettingsMessage::ResetPluginKeybind {
                plugin_id,
                action_id,
            } => {
                if let Some(m) = self.shell_settings.plugin_keybinds.get_mut(&plugin_id) {
                    m.remove(&action_id);
                    if m.is_empty() {
                        self.shell_settings.plugin_keybinds.remove(&plugin_id);
                    }
                }
                self.keybind_drafts
                    .remove(&format!("plugin:{plugin_id}:{action_id}"));
                self.router.recompile_plugin_keybinds(&self.shell_settings);
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::ResetAllPluginKeybinds(plugin_id) => {
                self.shell_settings.plugin_keybinds.remove(&plugin_id);
                let prefix = format!("plugin:{plugin_id}:");
                self.keybind_drafts.retain(|k, _| !k.starts_with(&prefix));
                self.router.recompile_plugin_keybinds(&self.shell_settings);
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::RequestResetAllKeybindings => {
                self.set_pending_reset(Some(PendingSettingsReset::AllKeybindings));
                Task::none()
            }
            ShellSettingsMessage::SetFallbackBrowser(val) => {
                self.fallback_browser_draft = val.clone();
                let trimmed = val.trim();
                self.shell_settings.fallback_browser_command = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                };
                self.save_shell_settings();
                Task::none()
            }
            ShellSettingsMessage::ClearClosedHistory => {
                self.tab_tree.clear_all_closed_history();
                self.tab_tree.clear_all_private_closed_history();
                self.notify_closed_tabs_pruned();
                self.sync_and_save_session();
                Task::none()
            }
            ShellSettingsMessage::TogglePluginEnabled { plugin_id, enabled } => {
                self.shell_settings.set_plugin_enabled(&plugin_id, enabled);
                self.save_shell_settings();
                if enabled {
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellSettingsMessage::MovePluginPriority { plugin_id, up } => {
                let reg_ids = self.router.registered_ids();
                let mut order = self.shell_settings.effective_plugin_order(&reg_ids);
                if let Some(idx) = order.iter().position(|id| id == &plugin_id) {
                    if up && idx > 0 {
                        order.swap(idx, idx - 1);
                    } else if !up && idx + 1 < order.len() {
                        order.swap(idx, idx + 1);
                    }
                    self.shell_settings.plugin_order = order;
                    self.save_shell_settings();
                }
                Task::none()
            }
            ShellSettingsMessage::BackupPathChanged(val) => {
                self.settings_backup_path = val;
                Task::none()
            }
            ShellSettingsMessage::BrowseExportSettingsFile => {
                let raw = self.settings_backup_path.trim();
                let default_path = if raw.is_empty() {
                    self.profile.default_settings_backup_path()
                } else {
                    PathBuf::from(raw)
                };
                if self.profile.is_sandboxed {
                    self.settings_backup_path = default_path.to_string_lossy().to_string();
                    return self.export_all_settings_to_path(&default_path);
                }
                Task::perform(
                    pick_save_settings_file(default_path),
                    ShellMessage::ExportSettingsFilePicked,
                )
            }
            ShellSettingsMessage::BrowseImportSettingsFile => {
                let raw = self.settings_backup_path.trim();
                let default_path = if raw.is_empty() {
                    self.profile.default_settings_backup_path()
                } else {
                    PathBuf::from(raw)
                };
                if self.profile.is_sandboxed {
                    return self.import_all_settings_from_path(&default_path);
                }
                Task::perform(
                    pick_open_settings_file(default_path),
                    ShellMessage::ImportSettingsFilePicked,
                )
            }
            ShellSettingsMessage::ExportAllSettings => {
                let raw = self.settings_backup_path.trim();
                let target = if raw.is_empty() {
                    let def = self.profile.default_settings_backup_path();
                    self.settings_backup_path = def.to_string_lossy().to_string();
                    def
                } else {
                    PathBuf::from(raw)
                };
                self.export_all_settings_to_path(&target)
            }
            ShellSettingsMessage::ImportAllSettings => {
                let raw = self.settings_backup_path.trim();
                let target = if raw.is_empty() {
                    let def = self.profile.default_settings_backup_path();
                    self.settings_backup_path = def.to_string_lossy().to_string();
                    def
                } else {
                    PathBuf::from(raw)
                };
                self.import_all_settings_from_path(&target)
            }
            ShellSettingsMessage::ProfileConfigDirChanged(val) => {
                self.profile_config_dir_draft = val;
                Task::none()
            }
            ShellSettingsMessage::SaveProfileConfigDir => {
                let raw = self.profile_config_dir_draft.trim().to_string();
                if raw.is_empty() {
                    self.settings_backup_status = Some(SettingsStatus::Error(
                        "Config Directory cannot be empty (use Reset to restore default)."
                            .to_string(),
                    ));
                } else {
                    self.apply_profile_config_dir(Some(PathBuf::from(raw)));
                }
                Task::none()
            }
            ShellSettingsMessage::BrowseProfileConfigDir => {
                let raw = self.profile_config_dir_draft.trim();
                let start = if raw.is_empty() {
                    self.profile.config_dir.clone()
                } else {
                    PathBuf::from(raw)
                };
                if self.profile.is_sandboxed {
                    self.apply_profile_config_dir(Some(start));
                    return Task::none();
                }
                Task::perform(
                    pick_directory("Select Config Directory", start),
                    ShellMessage::ProfileConfigDirPicked,
                )
            }
            ShellSettingsMessage::OpenProfileConfigFolder => {
                let dir = self.profile.config_dir.clone();
                self.open_or_record_profile_folder(dir);
                Task::none()
            }
            ShellSettingsMessage::ResetProfileConfigDir => {
                self.apply_profile_config_dir(None);
                Task::none()
            }
            ShellSettingsMessage::ProfileDataDirChanged(val) => {
                self.profile_data_dir_draft = val;
                Task::none()
            }
            ShellSettingsMessage::SaveProfileDataDir => {
                let raw = self.profile_data_dir_draft.trim().to_string();
                if raw.is_empty() {
                    self.settings_backup_status = Some(SettingsStatus::Error(
                        "Data Directory cannot be empty (use Reset to restore default)."
                            .to_string(),
                    ));
                } else {
                    self.apply_profile_data_dir(Some(PathBuf::from(raw)));
                }
                Task::none()
            }
            ShellSettingsMessage::BrowseProfileDataDir => {
                let raw = self.profile_data_dir_draft.trim();
                let start = if raw.is_empty() {
                    self.profile.data_dir.clone()
                } else {
                    PathBuf::from(raw)
                };
                if self.profile.is_sandboxed {
                    self.apply_profile_data_dir(Some(start));
                    return Task::none();
                }
                Task::perform(
                    pick_directory("Select Data Directory", start),
                    ShellMessage::ProfileDataDirPicked,
                )
            }
            ShellSettingsMessage::OpenProfileDataFolder => {
                let dir = self.profile.data_dir.clone();
                self.open_or_record_profile_folder(dir);
                Task::none()
            }
            ShellSettingsMessage::ResetProfileDataDir => {
                self.apply_profile_data_dir(None);
                Task::none()
            }
            ShellSettingsMessage::ProfileSessionFileChanged(val) => {
                self.profile_session_file_draft = val;
                Task::none()
            }
            ShellSettingsMessage::SaveProfileSessionFile => {
                let raw = self.profile_session_file_draft.trim().to_string();
                if raw.is_empty() {
                    self.settings_backup_status = Some(SettingsStatus::Error(
                        "Session File cannot be empty (use Reset to restore default).".to_string(),
                    ));
                } else {
                    self.apply_profile_session_file(Some(PathBuf::from(raw)));
                }
                Task::none()
            }
            ShellSettingsMessage::BrowseProfileSessionFile => {
                let raw = self.profile_session_file_draft.trim();
                let start = if raw.is_empty() {
                    self.profile.session_file_path()
                } else {
                    PathBuf::from(raw)
                };
                if self.profile.is_sandboxed {
                    self.apply_profile_session_file(Some(start));
                    return Task::none();
                }
                Task::perform(
                    pick_save_file("Select Session File", start, "JSON Files", &["json"]),
                    ShellMessage::ProfileSessionFilePicked,
                )
            }
            ShellSettingsMessage::OpenProfileSessionFolder => {
                let dir = self
                    .profile
                    .session_file_path()
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| self.profile.data_dir.clone());
                self.open_or_record_profile_folder(dir);
                Task::none()
            }
            ShellSettingsMessage::ResetProfileSessionFile => {
                self.apply_profile_session_file(None);
                Task::none()
            }
            ShellSettingsMessage::RequestResetPluginSettings {
                plugin_id,
                plugin_name,
            } => {
                self.set_pending_reset(Some(PendingSettingsReset::PluginSettings {
                    plugin_id,
                    plugin_name,
                }));
                Task::none()
            }
            ShellSettingsMessage::RequestResetAllSettings => {
                self.set_pending_reset(Some(PendingSettingsReset::AllSettings));
                Task::none()
            }
            ShellSettingsMessage::CancelResetAllSettings
            | ShellSettingsMessage::CancelPendingReset => {
                self.set_pending_reset(None);
                Task::none()
            }
            ShellSettingsMessage::ConfirmResetAllSettings => self.reset_all_settings_to_default(),
            ShellSettingsMessage::ConfirmPendingReset => match self.pending_settings_reset.clone() {
                Some(PendingSettingsReset::AllSettings) => self.reset_all_settings_to_default(),
                Some(PendingSettingsReset::PluginSettings {
                    plugin_id,
                    plugin_name,
                }) => self.reset_plugin_settings_to_default(&plugin_id, &plugin_name),
                Some(PendingSettingsReset::AllKeybindings) => {
                    self.reset_all_keybindings_to_default();
                    self.settings_backup_status = Some(SettingsStatus::Success(
                        "Reset all Browser Shell and plugin keyboard shortcuts to factory defaults."
                            .to_string(),
                    ));
                    Task::none()
                }
                None => Task::none(),
            },
        }
    }

    fn handle_default_view_message(&mut self, dmsg: DefaultViewMessage) -> Task<ShellMessage> {
        match dmsg {
            DefaultViewMessage::FocusChild(cid) => {
                self.tab_tree.select_tab(cid);
                self.sync_and_save_session();
                self.activate_current_tab()
            }
            DefaultViewMessage::CloseChild(cid) => self.close_tab_by_id(cid),
            DefaultViewMessage::OpenNewChildTab => {
                let parent = self.tab_tree.active_tab_id;
                self.sidebar_visible = true;
                if self.tab_tree.is_private_context(parent) {
                    self.tab_tree
                        .add_private_tab(parent, "New Tab".to_string(), ShellTabKind::Blank);
                } else {
                    self.tab_tree
                        .add_tab(parent, "New Tab".to_string(), ShellTabKind::Blank);
                }
                self.sidebar_url_input.clear();
                self.sync_and_save_session();
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            DefaultViewMessage::FocusUrlBar => {
                self.sidebar_visible = true;
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            DefaultViewMessage::SetContainerMode(cid, mode) => {
                self.tab_tree.set_container_view_mode(cid, mode);
                self.sync_and_save_session();
                if matches!(
                    mode,
                    ContainerViewMode::Auto
                        | ContainerViewMode::PluginMerged
                        | ContainerViewMode::UnifiedFeed
                ) {
                    return self.activate_current_tab();
                }
                Task::none()
            }
            DefaultViewMessage::ToggleFeedSortOrder => {
                self.feed_newest_first = !self.feed_newest_first;
                self.shell_settings.unified_feed_newest_first = self.feed_newest_first;
                self.save_shell_settings();
                Task::none()
            }
            DefaultViewMessage::OpenFeedItem {
                source_tab_id,
                target_url,
            } => {
                if self.tab_tree.nodes.contains_key(&source_tab_id) && target_url.is_empty() {
                    self.tab_tree.select_tab(source_tab_id);
                    self.sync_and_save_session();
                    return self.activate_current_tab();
                }
                self.handle_cross_url_request(CrossUrlRequest {
                    source_tab: Some(source_tab_id),
                    url: target_url,
                    mode: CrossUrlMode::OpenChild,
                })
            }
            DefaultViewMessage::EnablePlugin(pid) => {
                self.shell_settings.set_plugin_enabled(&pid, true);
                self.save_shell_settings();
                self.activate_current_tab()
            }
            DefaultViewMessage::OpenSettingsSection(sec) => self.open_settings(Some(&sec)),
            DefaultViewMessage::OpenExplicitFallbackBrowser(url) => {
                self.launch_or_record_external_url(&url);
                Task::none()
            }
        }
    }

    fn handle_search_bar_message(&mut self, smsg: SearchBarMessage) -> Task<ShellMessage> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        let Some(pid) = self.active_plugin_for_tree(&self.tab_tree).map(str::to_string) else {
            if matches!(smsg, SearchBarMessage::Close) {
                self.is_search_open = false;
            }
            return Task::none();
        };
        match smsg {
            SearchBarMessage::QueryChanged(q) => {
                self.search_states.entry(active_id).or_default().query = q.clone();
                let out = self.router.on_search_query_changed(&pid, active_id, &q);
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::Next => {
                let q = self
                    .search_states
                    .get(&active_id)
                    .map(|s| s.query.clone())
                    .unwrap_or_default();
                let out = self.router.on_search_step(&pid, active_id, true, &q);
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::Submit => {
                let q = self
                    .search_states
                    .get(&active_id)
                    .map(|s| s.query.clone())
                    .unwrap_or_default();
                let out = self.router.on_search_step(&pid, active_id, true, &q);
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
                let out = self.router.on_search_step(&pid, active_id, false, &q);
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::ToggleHighlight => {
                let entry = self.search_states.entry(active_id).or_default();
                entry.highlight_enabled = !entry.highlight_enabled;
                let enabled = entry.highlight_enabled;
                let out = self
                    .router
                    .on_search_toggle_highlight(&pid, active_id, enabled);
                self.apply_plugin_outcome(Some(&pid), out)
            }
            SearchBarMessage::Close => {
                self.is_search_open = false;
                if let Some(entry) = self.search_states.get_mut(&active_id) {
                    entry.highlight_enabled = false;
                }
                let out = self.router.on_search_closed(&pid, active_id);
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
            && self.main_window_id != Some(wid)
        {
            self.focus_app_window(wid);
        }
        if let Some(pid) = self.active_plugin_for_tree(&self.tab_tree).map(str::to_string) {
            let ctx = self.make_plugin_update_ctx(window_id);
            if let Some(out) = self.router.on_mouse_nav(&pid, forward, ctx) {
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

        // 0. If focused in the standalone SettingsWindow, handle SettingsWindow-scoped shortcuts
        // without dispatching to background browser tabs or plugins.
        if let Some(wid) = window_id
            && self.settings_window_id == Some(wid)
        {
            self.key_seq_state.clear();
            let is_w = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("w"))
                || input.code == DomainKeyCode::KeyW;
            if (input.ctrl || input.command) && !input.alt && !input.shift && is_w {
                return self.close_settings_window();
            }
            if input.ctrl && !input.alt && !input.command {
                match input.key {
                    DomainKey::Named(DomainNamedKey::Tab) => {
                        self.cycle_settings_window_section(!input.shift);
                        return Task::none();
                    }
                    DomainKey::Named(DomainNamedKey::PageDown) if !input.shift => {
                        self.cycle_settings_window_section(true);
                        return Task::none();
                    }
                    DomainKey::Named(DomainNamedKey::PageUp) if !input.shift => {
                        self.cycle_settings_window_section(false);
                        return Task::none();
                    }
                    _ => {}
                }
            }
            if matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
                && !input.ctrl
                && !input.alt
                && !input.shift
                && !input.command
            {
                if self.pending_settings_reset.is_some() || self.confirming_reset_all_settings {
                    self.set_pending_reset(None);
                    return Task::none();
                }
                if is_input_focused {
                    return iced::advanced::widget::operate(
                        iced::advanced::widget::operation::focusable::unfocus(),
                    );
                }
                return self.close_settings_window();
            }
            return Task::none();
        }

        // 1. If focused in an AuxiliaryWindow (e.g. detached Quick Reply), dispatch to its plugin first.
        if let Some(wid) = window_id
            && let Some(aux) = self.aux_windows.get(&wid).cloned()
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            if let Some(out) =
                self.router
                    .on_raw_key_press(&aux.plugin_id, &input, is_input_focused, ctx)
            {
                self.key_seq_state.clear();
                return self.apply_plugin_outcome(Some(&aux.plugin_id), out);
            }
            if matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)) {
                return self.update(ShellMessage::WindowCloseRequested(wid));
            }
            return Task::none();
        }

        if let Some(wid) = window_id
            && self.is_app_window(wid)
            && self.main_window_id != Some(wid)
        {
            self.focus_app_window(wid);
        }

        let ctx = self.make_plugin_update_ctx(window_id);

        // 2. Active plugin (and other enabled plugins with active modal/pinned overlays) raw key hook.
        let active_pid = self.active_plugin_for_tree(&self.tab_tree).map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(out) = self
                .router
                .on_raw_key_press(pid, &input, is_input_focused, ctx)
        {
            self.key_seq_state.clear();
            return self.apply_plugin_outcome(Some(pid), out);
        }
        for reg_pid in self.router.registered_ids() {
            if active_pid.as_deref() == Some(reg_pid) {
                continue;
            }
            if !self.router.is_plugin_enabled(
                reg_pid,
                &self.shell_settings,
                self.profile.is_standalone,
            ) {
                continue;
            }
            if let Some(out) = self
                .router
                .on_raw_key_press(reg_pid, &input, is_input_focused, ctx)
            {
                self.key_seq_state.clear();
                return self.apply_plugin_outcome(Some(reg_pid), out);
            }
        }

        // 3. BrowserShell shortcuts (`ShellCommand`).
        if let Some(cmd) = parse_action_with_compiled(&input, is_input_focused, &self.compiled_keybinds)
        {
            if cmd == ShellCommand::CloseOverlay {
                return self.execute_close_overlay(window_id, is_input_focused);
            }
            self.key_seq_state.clear();
            return self.execute_shell_command(window_id, cmd);
        }

        // 4. Scoped plugin keybinds (supports single-key & multi-key sequences like `g g`).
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
                    let out = self.router.on_keybind_action(pid, &action_id, ctx);
                    return self.apply_plugin_outcome(Some(pid), out);
                }
                SequenceMatchOutcome::PendingPrefix | SequenceMatchOutcome::None => {}
            }
        }

        Task::none()
    }

    pub fn navigate_back(&mut self) -> Task<ShellMessage> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        if self.tab_tree.go_back(active_id).is_some() {
            self.sync_and_save_session();
            return self.activate_current_tab();
        }
        Task::none()
    }

    pub fn navigate_forward(&mut self) -> Task<ShellMessage> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        if self.tab_tree.go_forward(active_id).is_some() {
            self.sync_and_save_session();
            return self.activate_current_tab();
        }
        Task::none()
    }

    pub fn close_tab_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        if self.renaming_tab == Some(id) {
            self.renaming_tab = None;
            self.renaming_title.clear();
        }
        if self.dragged_tab == Some(id) {
            self.cancel_drag_state();
        }
        let prev_active = self.tab_tree.active_tab_id;
        if let Some(subtree) = self.tab_tree.extract_subtree(id) {
            let is_priv_subtree = subtree.is_private() || self.tab_tree.is_private_window;
            for node in &subtree.nodes {
                if let ShellTabKind::View(r) = &node.kind {
                    self.router
                        .on_tab_stashed(node.id, &r.plugin_id, is_priv_subtree || node.is_private);
                }
                self.search_states.remove(&node.id);
            }
            self.tab_tree.push_closed_tab(subtree);
            self.notify_closed_tabs_pruned();
        }

        if self.tab_tree.nodes.is_empty() && !self.app_windows.is_empty() {
            return self.close_current_window_if_empty();
        }
        if self.tab_tree.nodes.is_empty() && self.app_windows.is_empty() {
            if self.tab_tree.is_private_window {
                self.tab_tree
                    .add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            } else {
                self.tab_tree
                    .add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            }
        }
        self.cleanup_private_state_if_needed();
        self.sync_and_save_session();
        let mut tasks = vec![self.notify_active_container_if_needed()];
        if self.tab_tree.active_tab_id != prev_active && self.tab_tree.active_tab_id.is_some() {
            tasks.push(self.activate_current_tab());
        }
        Task::batch(tasks)
    }

    fn close_current_window_if_empty(&mut self) -> Task<ShellMessage> {
        if !self.tab_tree.nodes.is_empty() || self.app_windows.is_empty() {
            return Task::none();
        }
        let closing_id = self.main_window_id;
        let next_win_id = self
            .app_window_order
            .iter()
            .copied()
            .find(|wid| Some(*wid) != closing_id && self.app_windows.contains_key(wid))
            .or_else(|| self.app_windows.keys().next().copied());

        if let Some(next_id) = next_win_id {
            self.focus_app_window(next_id);
            if let Some(cid) = closing_id {
                self.app_windows.remove(&cid);
                self.app_window_order.retain(|&w| w != cid);
                self.cleanup_private_state_if_needed();
                self.sync_and_save_session();
                return iced::window::close(cid);
            }
        }
        Task::none()
    }

    fn execute_close_overlay(
        &mut self,
        current_window: Option<iced::window::Id>,
        is_input_focused: bool,
    ) -> Task<ShellMessage> {
        if !self.key_seq_state.pending.is_empty() {
            self.key_seq_state.clear();
            return Task::none();
        }
        if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
            self.cancel_drag_state();
            return Task::none();
        }
        if self.renaming_tab.is_some() {
            self.renaming_tab = None;
            self.renaming_title.clear();
            return Task::none();
        }
        if self.context_menu_tab.is_some() {
            self.context_menu_tab = None;
            return Task::none();
        }
        if self.is_history_open {
            self.is_history_open = false;
            return Task::none();
        }
        if self.is_search_open {
            return self.handle_search_bar_message(SearchBarMessage::Close);
        }
        if self.pending_settings_reset.is_some() || self.confirming_reset_all_settings {
            self.set_pending_reset(None);
            return Task::none();
        }
        let ctx = self.make_plugin_update_ctx(current_window);
        let active_pid = self.active_plugin_for_tree(&self.tab_tree).map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(out) = self.router.on_close_overlay(pid, is_input_focused, ctx)
        {
            return self.apply_plugin_outcome(Some(pid), out);
        }
        for reg_pid in self.router.registered_ids() {
            if active_pid.as_deref() == Some(reg_pid) {
                continue;
            }
            if !self.router.is_plugin_enabled(
                reg_pid,
                &self.shell_settings,
                self.profile.is_standalone,
            ) {
                continue;
            }
            if let Some(out) = self.router.on_close_overlay(reg_pid, is_input_focused, ctx) {
                return self.apply_plugin_outcome(Some(reg_pid), out);
            }
        }
        iced::advanced::widget::operate(
            iced::advanced::widget::operation::focusable::unfocus(),
        )
    }

    pub fn execute_shell_command(
        &mut self,
        current_window: Option<iced::window::Id>,
        cmd: ShellCommand,
    ) -> Task<ShellMessage> {
        match cmd {
            ShellCommand::CloseOverlay => self.execute_close_overlay(current_window, false),
            ShellCommand::OpenSettings => self.open_settings(None),
            ShellCommand::NewTab => {
                self.sidebar_visible = true;
                let parent = self.tab_tree.active_tab_id;
                if self.tab_tree.is_private_window {
                    let id = self.tab_tree.add_private_tab(
                        parent,
                        "New Tab".to_string(),
                        ShellTabKind::Blank,
                    );
                    self.tab_tree.select_tab(id);
                } else {
                    let id =
                        self.tab_tree
                            .add_tab(parent, "New Tab".to_string(), ShellTabKind::Blank);
                    self.tab_tree.select_tab(id);
                }
                self.sidebar_url_input.clear();
                self.sync_and_save_session();
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            ShellCommand::NewContainer => {
                self.sidebar_visible = true;
                let parent = self.tab_tree.active_tab_id;
                let id = self.tab_tree.add_container(parent, "Container".to_string());
                self.tab_tree.select_tab(id);
                self.renaming_tab = Some(id);
                self.renaming_title = "Container".to_string();
                self.sync_and_save_session();
                operation::focus(Id::new(TAB_RENAME_INPUT_ID))
            }
            ShellCommand::NewPrivateTab => {
                self.sidebar_visible = true;
                let parent = self.tab_tree.active_tab_id;
                let id = self.tab_tree.add_private_tab(
                    parent,
                    "New Tab".to_string(),
                    ShellTabKind::Blank,
                );
                self.tab_tree.select_tab(id);
                self.sidebar_url_input.clear();
                self.sync_and_save_session();
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            ShellCommand::NewWindow => {
                let mut tree = TabTree::new();
                tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let (_id, task) =
                    self.spawn_new_window_with_tree(tree, self.window_width, self.window_height, true);
                Task::batch(vec![task, operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))])
            }
            ShellCommand::NewPrivateWindow => {
                let mut tree = TabTree::new_private_window();
                tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let (_id, task) =
                    self.spawn_new_window_with_tree(tree, self.window_width, self.window_height, true);
                Task::batch(vec![task, operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))])
            }
            ShellCommand::MoveTabToNewWindow => {
                if let Some(active_id) = self.tab_tree.active_tab_id {
                    return self.move_tab_subtree_to_new_window(active_id);
                }
                Task::none()
            }
            ShellCommand::CloseActiveTab => {
                if let Some(active_id) = self.tab_tree.active_tab_id {
                    return self.close_tab_by_id(active_id);
                }
                Task::none()
            }
            ShellCommand::ReopenClosedTab => {
                let is_priv = self.tab_tree.is_private_context(None);
                let entry_opt = if is_priv {
                    self.tab_tree.pop_private_closed_tab()
                } else {
                    self.tab_tree.pop_closed_tab()
                };
                if let Some(entry) = entry_opt {
                    return self.restore_closed_tab_entry(entry);
                }
                Task::none()
            }
            ShellCommand::ReopenClosedWindow => {
                let is_priv = self.tab_tree.is_private_context(None);
                let entry_opt = if is_priv {
                    self.tab_tree.pop_private_closed_window()
                } else {
                    self.tab_tree.pop_closed_window()
                };
                if let Some(entry) = entry_opt {
                    return self.restore_closed_window_entry(entry);
                }
                Task::none()
            }
            ShellCommand::ClearClosedHistory => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_all_private_closed_history();
                } else {
                    self.tab_tree.clear_all_closed_history();
                }
                self.notify_closed_tabs_pruned();
                self.sync_and_save_session();
                Task::none()
            }
            ShellCommand::SelectNextTab => {
                self.tab_tree.select_next();
                self.sync_and_save_session();
                self.activate_current_tab()
            }
            ShellCommand::SelectPrevTab => {
                self.tab_tree.select_prev();
                self.sync_and_save_session();
                self.activate_current_tab()
            }
            ShellCommand::SwitchParentTab => {
                if self.tab_tree.select_parent() {
                    self.sync_and_save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::SwitchChildTab => {
                if self.tab_tree.select_child() {
                    self.sync_and_save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::SwitchPrevSiblingTab => {
                if self.tab_tree.select_prev_sibling() {
                    self.sync_and_save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::SwitchNextSiblingTab => {
                if self.tab_tree.select_next_sibling() {
                    self.sync_and_save_session();
                    return self.activate_current_tab();
                }
                Task::none()
            }
            ShellCommand::MoveTabUp => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_up(id);
                    self.sync_and_save_session();
                }
                Task::none()
            }
            ShellCommand::MoveTabDown => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_down(id);
                    self.sync_and_save_session();
                }
                Task::none()
            }
            ShellCommand::IncreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.increase_indent(id);
                    self.sync_and_save_session();
                    return self.notify_active_container_if_needed();
                }
                Task::none()
            }
            ShellCommand::DecreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.decrease_indent(id);
                    self.sync_and_save_session();
                    return self.notify_active_container_if_needed();
                }
                Task::none()
            }
            ShellCommand::CollapseActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    if let Some(node) = self.tab_tree.nodes.get(&id)
                        && !node.children.is_empty()
                        && !node.is_collapsed
                    {
                        self.tab_tree.set_collapsed(id, true);
                        self.sync_and_save_session();
                    } else if self.tab_tree.select_parent() {
                        self.sync_and_save_session();
                        return self.activate_current_tab();
                    }
                }
                Task::none()
            }
            ShellCommand::ExpandActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id
                    && let Some(node) = self.tab_tree.nodes.get(&id)
                    && !node.children.is_empty()
                {
                    if node.is_collapsed {
                        self.tab_tree.set_collapsed(id, false);
                        self.sync_and_save_session();
                    } else if self.tab_tree.select_child() {
                        self.sync_and_save_session();
                        return self.activate_current_tab();
                    }
                }
                Task::none()
            }
            ShellCommand::ToggleSidebar => {
                self.sidebar_visible = !self.sidebar_visible;
                self.sync_and_save_session();
                Task::none()
            }
            ShellCommand::FocusUrlInput => {
                self.sidebar_visible = true;
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            ShellCommand::OpenSearch => {
                self.is_search_open = true;
                operation::focus(Id::new(BOTTOM_SEARCH_INPUT_ID))
            }
            ShellCommand::FindNext => self.handle_search_bar_message(SearchBarMessage::Next),
            ShellCommand::FindPrev => self.handle_search_bar_message(SearchBarMessage::Prev),
            ShellCommand::RenameActiveTab => {
                if let Some(tab) = self.tab_tree.get_active_tab() {
                    self.renaming_tab = Some(tab.id);
                    self.renaming_title = tab.title.clone();
                    return operation::focus(Id::new(TAB_RENAME_INPUT_ID));
                }
                Task::none()
            }
            ShellCommand::NavigateBack => self.navigate_back(),
            ShellCommand::NavigateForward => self.navigate_forward(),
        }
    }

    fn restore_closed_tab_entry(
        &mut self,
        entry: bough_core::ClosedTabEntry<PluginRoute>,
    ) -> Task<ShellMessage> {
        let is_priv_win = self.tab_tree.is_private_window;
        let nodes_info: Vec<(TabId, Option<PluginRoute>, bool)> = entry
            .subtree
            .nodes
            .iter()
            .map(|n| {
                let r = match &n.kind {
                    ShellTabKind::View(r) => Some(r.clone()),
                    _ => None,
                };
                (n.id, r, is_priv_win || n.is_private)
            })
            .collect();

        let _ = self.tab_tree.restore_closed_tab_entry(entry);
        let mut tasks = Vec::new();
        for (tid, r_opt, is_priv) in nodes_info {
            if let Some(r) = r_opt {
                let pid = r.plugin_id.clone();
                let out = self.router.on_tab_restored(tid, &r, is_priv);
                tasks.push(self.apply_plugin_outcome(Some(&pid), out));
            }
        }
        self.sync_and_save_session();
        tasks.push(self.activate_current_tab());
        Task::batch(tasks)
    }

    fn restore_closed_window_entry(
        &mut self,
        entry: bough_core::ClosedWindowEntry<PluginRoute>,
    ) -> Task<ShellMessage> {
        let w = (entry.window.width as f32).max(480.0);
        let h = (entry.window.height as f32).max(360.0);
        let sb = entry.window.sidebar_visible;
        let is_priv_win = entry.window.is_private_window;
        let nodes_info: Vec<(TabId, Option<PluginRoute>, bool)> = entry
            .window
            .nodes
            .iter()
            .map(|(&tid, n)| {
                let r = match &n.kind {
                    ShellTabKind::View(r) => Some(r.clone()),
                    _ => None,
                };
                (tid, r, is_priv_win || n.is_private)
            })
            .collect();

        let next_id = self.max_next_tab_id();
        let tree = TabTree::from_window_snapshot(entry.window, next_id);
        let (_win_id, open_task) = self.spawn_new_window_with_tree(tree, w, h, sb);
        let mut tasks = vec![open_task];
        for (tid, r_opt, is_priv) in nodes_info {
            if let Some(r) = r_opt {
                let pid = r.plugin_id.clone();
                let out = self.router.on_tab_restored(tid, &r, is_priv);
                tasks.push(self.apply_plugin_outcome(Some(&pid), out));
            }
        }
        Task::batch(tasks)
    }

    pub fn move_tab_subtree_to_new_window(&mut self, id: TabId) -> Task<ShellMessage> {
        if !self.can_move_tab_to_new_window_any_window(id) {
            return Task::none();
        }
        let mut src_is_private_win = false;
        let subtree_opt = if self.tab_tree.nodes.contains_key(&id) {
            src_is_private_win = self.tab_tree.is_private_window;
            self.tab_tree.extract_subtree(id)
        } else {
            let src_wid = self
                .app_windows
                .iter()
                .find_map(|(&wid, w)| w.tab_tree.nodes.contains_key(&id).then_some(wid));
            src_wid
                .and_then(|wid| self.app_windows.get_mut(&wid))
                .and_then(|w| {
                    src_is_private_win = w.tab_tree.is_private_window;
                    w.tab_tree.extract_subtree(id)
                })
        };
        let Some(subtree) = subtree_opt else {
            return Task::none();
        };
        let make_private_win = src_is_private_win || subtree.is_private();
        let next_id = self.max_next_tab_id();
        let mut new_tree = if make_private_win {
            TabTree::new_private_window()
        } else {
            TabTree::new()
        };
        new_tree.bump_next_id(next_id);
        new_tree.insert_subtree(subtree, None, None);
        new_tree.select_tab(id);

        let w = self.window_width;
        let h = self.window_height;
        let sb = self.sidebar_visible;
        let (_win_id, open_task) = self.spawn_new_window_with_tree(new_tree, w, h, sb);
        open_task
    }

    fn handle_sidebar_message(
        &mut self,
        msg: SidebarMessage<RouterHeaderAction>,
    ) -> Task<ShellMessage> {
        match msg {
            SidebarMessage::NavigateBack => self.navigate_back(),
            SidebarMessage::NavigateForward => self.navigate_forward(),
            SidebarMessage::TabSelected(id) => {
                self.context_menu_tab = None;
                self.tab_tree.select_tab(id);
                self.sync_and_save_session();
                self.activate_current_tab()
            }
            SidebarMessage::CloseTab(id) => {
                self.context_menu_tab = None;
                self.close_tab_by_id(id)
            }
            SidebarMessage::UrlInputChanged(val) => {
                self.sidebar_url_input = val;
                Task::none()
            }
            SidebarMessage::UrlSubmitted => {
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                let raw = self.sidebar_url_input.trim().to_string();
                if raw.is_empty() {
                    return unfocus_task;
                }
                let parent_id = self.tab_tree.active_tab_id;
                let is_priv = self.tab_tree.is_private_context(parent_id);
                let active_route = parent_id
                    .and_then(|tid| self.tab_tree.nodes.get(&tid))
                    .and_then(|n| match &n.kind {
                        ShellTabKind::View(r) => Some(r.clone()),
                        _ => None,
                    });

                let Some((nav, fetch_task)) = self.router.parse_url(
                    &raw,
                    active_route.as_ref(),
                    is_priv,
                    &self.shell_settings,
                    self.profile.is_standalone,
                ) else {
                    self.launch_or_record_external_url(&raw);
                    return unfocus_task;
                };

                self.sidebar_url_input.clear();
                let active_is_blank = parent_id
                    .is_some_and(|tid| self.tab_tree.is_replaceable_blank_tab(tid));

                let (route, title) = match &nav {
                    NavAction::OpenNew { route, title }
                    | NavAction::OpenBackground { route, title }
                    | NavAction::FocusOrOpen { route, title, .. }
                    | NavAction::ReplaceActive { route, title } => (route.clone(), title.clone()),
                };

                let router_ref = &self.router;
                let (target_tab_id, was_existing) = if active_is_blank
                    && let Some(active_id) = parent_id
                    && !matches!(nav, NavAction::FocusOrOpen { .. })
                {
                    let tid = self.tab_tree.open_or_replace_blank(
                        Some(active_id),
                        title,
                        ShellTabKind::View(route.clone()),
                    );
                    (tid, false)
                } else {
                    let out = self
                        .tab_tree
                        .apply_nav_action(parent_id, nav, |a, b| router_ref.routes_match(a, b));
                    if out.was_existing
                        && route.is_settings()
                        && route.settings_section().is_some()
                    {
                        self.tab_tree.replace_tab_in_place(
                            out.tab_id,
                            title,
                            ShellTabKind::View(route.clone()),
                        );
                    }
                    (out.tab_id, out.was_existing)
                };

                if let Some(uri) = route.canonical_uri() {
                    self.sidebar_url_input = uri;
                }
                if was_existing {
                    self.tab_blink = Some(TabBlinkState {
                        tab_id: target_tab_id,
                        start_time: std::time::Instant::now(),
                    });
                }
                self.sync_plugins_open_tree();
                let pid = route.plugin_id.clone();
                let act_out = self.router.on_tab_activated(
                    target_tab_id,
                    &route,
                    is_priv,
                    &self.shell_settings,
                    self.profile.is_standalone,
                );
                let act_task = self.apply_plugin_outcome(Some(&pid), act_out);
                self.sync_and_save_session();
                Task::batch(vec![
                    act_task,
                    fetch_task.map(ShellMessage::Plugin),
                    unfocus_task,
                ])
            }
            SidebarMessage::HeaderAction(RouterHeaderAction::OpenSettings) => {
                self.open_settings(None)
            }
            SidebarMessage::HeaderAction(RouterHeaderAction::PluginAction {
                plugin_id,
                action_id,
            }) => {
                let ctx = self.make_plugin_update_ctx(self.main_window_id);
                let out = self
                    .router
                    .on_plugin_header_action(&plugin_id, &action_id, ctx);
                self.apply_plugin_outcome(Some(&plugin_id), out)
            }
            SidebarMessage::ToggleHistory => {
                self.is_history_open = !self.is_history_open;
                Task::none()
            }
            SidebarMessage::NewPrivateTab(parent_opt) => {
                self.context_menu_tab = None;
                let parent_id = parent_opt.or(self.tab_tree.active_tab_id);
                let id = self.tab_tree.add_private_tab(
                    parent_id,
                    "New Tab".to_string(),
                    ShellTabKind::Blank,
                );
                self.tab_tree.select_tab(id);
                self.sidebar_visible = true;
                self.sidebar_url_input.clear();
                self.sync_and_save_session();
                operation::focus(Id::new(SIDEBAR_URL_INPUT_ID))
            }
            SidebarMessage::NewPrivateWindow => {
                self.context_menu_tab = None;
                self.execute_shell_command(self.main_window_id, ShellCommand::NewPrivateWindow)
            }
            SidebarMessage::ReopenClosedTab(idx) => {
                let entry_opt = if self.tab_tree.is_private_context(None) {
                    self.tab_tree.remove_private_closed_tab_at(idx)
                } else {
                    self.tab_tree.remove_closed_tab_at(idx)
                };
                if let Some(entry) = entry_opt {
                    return self.restore_closed_tab_entry(entry);
                }
                Task::none()
            }
            SidebarMessage::DeleteClosedTab(idx) => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.remove_private_closed_tab_at(idx);
                } else {
                    self.tab_tree.remove_closed_tab_at(idx);
                }
                self.notify_closed_tabs_pruned();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::ClearClosedTabs => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_private_closed_tabs();
                } else {
                    self.tab_tree.clear_closed_tabs();
                }
                self.notify_closed_tabs_pruned();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::ReopenClosedWindow(idx) => {
                let entry_opt = if self.tab_tree.is_private_context(None) {
                    self.tab_tree.remove_private_closed_window_at(idx)
                } else {
                    self.tab_tree.remove_closed_window_at(idx)
                };
                if let Some(entry) = entry_opt {
                    return self.restore_closed_window_entry(entry);
                }
                Task::none()
            }
            SidebarMessage::DeleteClosedWindow(idx) => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.remove_private_closed_window_at(idx);
                } else {
                    self.tab_tree.remove_closed_window_at(idx);
                }
                self.notify_closed_tabs_pruned();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::ClearClosedWindows => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_private_closed_windows();
                } else {
                    self.tab_tree.clear_closed_windows();
                }
                self.notify_closed_tabs_pruned();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::ClearAllHistory => {
                if self.tab_tree.is_private_context(None) {
                    self.tab_tree.clear_all_private_closed_history();
                } else {
                    self.tab_tree.clear_all_closed_history();
                }
                self.notify_closed_tabs_pruned();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::MoveTabToNewWindow(id) => {
                self.context_menu_tab = None;
                self.cancel_drag_state();
                self.move_tab_subtree_to_new_window(id)
            }
            SidebarMessage::TabPressed(id) => {
                self.context_menu_tab = None;
                self.pending_drag_tab = Some(id);
                self.pending_drag_origin = None;
                self.dragged_tab = None;
                self.dragged_source_window = self.window_owning_tab(id).or(self.main_window_id);
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                Task::none()
            }
            SidebarMessage::DragStarted(id) => {
                self.pending_drag_tab = None;
                self.pending_drag_origin = None;
                self.dragged_tab = Some(id);
                self.dragged_source_window = self.window_owning_tab(id).or(self.main_window_id);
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
                    self.drop_target_window = self.main_window_id;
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
                self.context_menu_tab = if self.context_menu_tab == Some(id) {
                    None
                } else {
                    Some(id)
                };
                Task::none()
            }
            SidebarMessage::CloseContextMenu => {
                self.context_menu_tab = None;
                Task::none()
            }
            SidebarMessage::StartRename(id) => {
                self.context_menu_tab = None;
                if let Some(node) = self.tab_tree.nodes.get(&id) {
                    self.renaming_tab = Some(id);
                    self.renaming_title = node.title.clone();
                    return operation::focus(Id::new(TAB_RENAME_INPUT_ID));
                }
                Task::none()
            }
            SidebarMessage::RenameInputChanged(val) => {
                self.renaming_title = val;
                Task::none()
            }
            SidebarMessage::RenameSubmitted => {
                if let Some(id) = self.renaming_tab.take() {
                    let trimmed = self.renaming_title.trim().to_string();
                    if !trimmed.is_empty() {
                        self.tab_tree.rename_tab(id, trimmed);
                        self.sync_and_save_session();
                    }
                    self.renaming_title.clear();
                }
                Task::none()
            }
            SidebarMessage::CancelRename => {
                self.renaming_tab = None;
                self.renaming_title.clear();
                Task::none()
            }
            SidebarMessage::MoveTabUp(id) => {
                self.context_menu_tab = None;
                self.tab_tree.move_up(id);
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::MoveTabDown(id) => {
                self.context_menu_tab = None;
                self.tab_tree.move_down(id);
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::IncreaseIndent(id) => {
                self.context_menu_tab = None;
                self.tab_tree.increase_indent(id);
                self.sync_and_save_session();
                self.notify_active_container_if_needed()
            }
            SidebarMessage::DecreaseIndent(id) => {
                self.context_menu_tab = None;
                self.tab_tree.decrease_indent(id);
                self.sync_and_save_session();
                self.notify_active_container_if_needed()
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
            let configured_w = if self.shell_settings.sidebar_width < 100.0 {
                250.0
            } else {
                self.shell_settings.sidebar_width
            };
            let (sidebar_vis, win_w, win_h, src_win_pos) = self
                .window_geometry(window_id)
                .unwrap_or((true, self.window_width, self.window_height, None));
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
                let mut candidate_windows = Vec::new();
                if let Some(main_id) = self.main_window_id
                    && main_id != window_id
                {
                    candidate_windows.push(main_id);
                }
                for &wid in &self.app_window_order {
                    if wid != window_id && !candidate_windows.contains(&wid) {
                        candidate_windows.push(wid);
                    }
                }
                for &wid in self.app_windows.keys() {
                    if wid != window_id && !candidate_windows.contains(&wid) {
                        candidate_windows.push(wid);
                    }
                }
                for other_id in candidate_windows {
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
                && self.main_window_id != Some(src_win)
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
            if let Some(target_win) = target_win_id
                && self.is_app_window(target_win)
                && self.main_window_id != Some(target_win)
            {
                self.focus_app_window(target_win);
            }

            if self.tab_tree.nodes.contains_key(&dragged_id) {
                match drop_target.position {
                    DropPosition::Before => {
                        self.tab_tree.drop_before(dragged_id, drop_target.target_id);
                    }
                    DropPosition::Into => {
                        self.tab_tree.drop_into(dragged_id, drop_target.target_id);
                    }
                    DropPosition::After => {
                        self.tab_tree.drop_after(dragged_id, drop_target.target_id);
                    }
                    DropPosition::RootEnd => {
                        self.tab_tree.move_to_root_end(dragged_id);
                    }
                }
                self.sync_and_save_session();
                return self.notify_active_container_if_needed();
            }

            let source_win_id = self
                .app_windows
                .iter()
                .find_map(|(&wid, w)| w.tab_tree.nodes.contains_key(&dragged_id).then_some(wid));
            if let Some(src_wid) = source_win_id
                && let Some(src_win) = self.app_windows.get_mut(&src_wid)
                && let Some(subtree) = src_win.tab_tree.extract_subtree(dragged_id)
            {
                let src_empty = src_win.tab_tree.nodes.is_empty();
                self.tab_tree.insert_subtree(subtree, None, None);
                match drop_target.position {
                    DropPosition::Before => {
                        self.tab_tree.drop_before(dragged_id, drop_target.target_id);
                    }
                    DropPosition::Into => {
                        self.tab_tree.drop_into(dragged_id, drop_target.target_id);
                    }
                    DropPosition::After => {
                        self.tab_tree.drop_after(dragged_id, drop_target.target_id);
                    }
                    DropPosition::RootEnd => {
                        self.tab_tree.move_to_root_end(dragged_id);
                    }
                }
                self.tab_tree.select_tab(dragged_id);
                let mut tasks = Vec::new();
                if src_empty {
                    self.app_windows.remove(&src_wid);
                    self.app_window_order.retain(|&w| w != src_wid);
                    self.cleanup_private_state_if_needed();
                    tasks.push(iced::window::close(src_wid));
                }
                self.sync_and_save_session();
                tasks.push(self.activate_current_tab());
                return Task::batch(tasks);
            }
            return Task::none();
        }

        if outside_sidebar {
            return self.move_tab_subtree_to_new_window(dragged_id);
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, ShellMessage> {
        let content_pal = self.content_palette_for_tree(&self.tab_tree);
        let sidebar_pal = self.sidebar_palette_for_tree(&self.tab_tree);
        self.render_window_chrome(
            self.main_window_id,
            &self.tab_tree,
            &self.tab_tree,
            &self.sidebar_url_input,
            self.sidebar_visible,
            self.is_search_open,
            self.is_history_open,
            self.context_menu_tab,
            self.renaming_tab,
            &self.renaming_title,
            iced::Size::new(self.window_width, self.window_height),
            sidebar_pal,
            content_pal,
        )
    }

    pub fn view_settings_window(&self) -> Element<'_, ShellMessage> {
        let p = self.global_palette();
        let sec = self.settings_window_section.as_str();
        let surface_size = iced::Size::new(
            self.shell_settings
                .settings_window_width
                .max(MIN_SETTINGS_WINDOW_WIDTH),
            self.shell_settings
                .settings_window_height
                .max(MIN_SETTINGS_WINDOW_HEIGHT),
        );
        let detail_size = settings_detail_pane_size(surface_size);
        let summaries = self
            .router
            .settings_summaries(&self.shell_settings, self.profile.is_standalone);
        let collisions = self.router.keybind_collisions(
            &self.compiled_keybinds,
            &self.shell_settings,
            self.profile.is_standalone,
        );
        let active_plugin = self.router.active_plugin_for_settings_section(
            sec,
            &self.shell_settings,
            self.profile.is_standalone,
        );
        let custom_body = self
            .router
            .view_plugin_settings_section(
                sec,
                detail_size,
                p,
                &self.shell_settings,
                self.profile.is_standalone,
            )
            .map(|el| capture_focused_keyboard(el.map(ShellMessage::Plugin).boxed()));
        let backup_ui = SettingsBackupUiState {
            backup_path: &self.settings_backup_path,
            status: self.settings_backup_status.as_ref(),
            confirming_reset_all: self.confirming_reset_all_settings,
            is_standalone_window: true,
        };
        let settings_ctx = SettingsViewContext {
            active_section: sec,
            surface_size,
            is_standalone: self.profile.is_standalone,
            active_plugin,
            pending_reset: self.pending_settings_reset.as_ref(),
            settings_status: self.settings_backup_status.as_ref(),
            profile: &self.profile,
            shell_settings: &self.shell_settings,
            config_dir_draft: &self.profile_config_dir_draft,
            data_dir_draft: &self.profile_data_dir_draft,
            session_file_draft: &self.profile_session_file_draft,
            keybind_filter: &self.keybind_filter_query,
            custom_color_drafts: &self.custom_color_drafts,
            keybind_drafts: &self.keybind_drafts,
            fallback_browser_draft: &self.fallback_browser_draft,
            backup_ui,
            plugins: &summaries,
            collisions: &collisions,
        };
        view_settings_tab(
            settings_ctx,
            custom_body,
            ShellMessage::SettingsWindowUi,
            &p,
        )
    }

    pub fn view_window(&self, window_id: iced::window::Id) -> Element<'_, ShellMessage> {
        if self.settings_window_id == Some(window_id) {
            return self.view_settings_window();
        }
        if let Some(aux) = self.aux_windows.get(&window_id) {
            let pal = self.content_palette_for_plugin(Some(&aux.plugin_id));
            let body = self
                .router
                .view_auxiliary_window(
                    &aux.plugin_id,
                    &aux.key,
                    window_id,
                    iced::Size::new(aux.width, aux.height),
                    pal,
                )
                .map(ShellMessage::Plugin)
                .boxed();
            return capture_focused_keyboard(body);
        }
        if let Some(win) = self.app_windows.get(&window_id) {
            let content_pal = self.content_palette_for_tree(&win.tab_tree);
            let sidebar_pal = self.sidebar_palette_for_tree(&win.tab_tree);
            return self
                .render_window_chrome(
                    Some(window_id),
                    &win.tab_tree,
                    &self.tab_tree,
                    &win.sidebar_url_input,
                    win.sidebar_visible,
                    win.is_search_open,
                    win.is_history_open,
                    win.context_menu_tab,
                    win.renaming_tab,
                    &win.renaming_title,
                    iced::Size::new(win.window_width, win.window_height),
                    sidebar_pal,
                    content_pal,
                )
                .map(move |msg| ShellMessage::WindowScoped(window_id, Box::new(msg)))
                .boxed();
        }
        if self.main_window_id.is_some() && Some(window_id) != self.main_window_id {
            return Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed();
        }
        self.view()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_window_chrome<'a>(
        &'a self,
        window_id: Option<iced::window::Id>,
        tab_tree: &'a TabTree<PluginRoute>,
        history_tree: &'a TabTree<PluginRoute>,
        url_input: &'a str,
        sidebar_visible: bool,
        is_search_open: bool,
        is_history_open: bool,
        context_menu_tab: Option<TabId>,
        renaming_tab: Option<TabId>,
        renaming_title: &'a str,
        window_size: iced::Size,
        sidebar_palette: AppPalette,
        content_palette: AppPalette,
    ) -> Element<'a, ShellMessage> {
        let p = content_palette;
        let sb_p = sidebar_palette;
        let sidebar_width = self
            .shell_settings
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);

        let is_settings_active = self.is_settings_window_open
            || tab_tree
                .get_active_tab()
                .is_some_and(|t| matches!(&t.kind, ShellTabKind::View(r) if r.is_settings()));

        let sidebar_elem = if sidebar_visible {
            let header_buttons = self.router.header_buttons(
                &self.shell_settings,
                self.profile.is_standalone,
                is_settings_active,
            );
            let drop_target = if self.drop_target_window == window_id
                || (window_id == self.main_window_id && self.drop_target_window.is_none())
            {
                self.drop_target
            } else {
                None
            };
            let params = SidebarViewParams {
                tab_tree,
                history_tree,
                url_input,
                url_placeholder: &self.profile.url_placeholder,
                header_buttons,
                dragged_tab: self.dragged_tab,
                drop_target,
                context_menu_tab,
                renaming_tab,
                renaming_title,
                is_history_open,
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
                let view_ctx = PluginViewContext {
                    is_private: is_priv,
                    search: search_state,
                    palette: p,
                    window_size,
                    sidebar_width: if sidebar_visible { sidebar_width } else { 0.0 },
                };
                match &active_tab.kind {
                    ShellTabKind::Blank => {
                        view_blank_tab(is_priv, &self.profile.url_placeholder, &p)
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
                            let detail_size = settings_detail_pane_size(surface_size);
                            let summaries = self
                                .router
                                .settings_summaries(&self.shell_settings, self.profile.is_standalone);
                            let collisions = self.router.keybind_collisions(
                                &self.compiled_keybinds,
                                &self.shell_settings,
                                self.profile.is_standalone,
                            );
                            let active_plugin = self.router.active_plugin_for_settings_section(
                                sec,
                                &self.shell_settings,
                                self.profile.is_standalone,
                            );
                            let custom_body = self
                                .router
                                .view_plugin_settings_section(
                                    sec,
                                    detail_size,
                                    p,
                                    &self.shell_settings,
                                    self.profile.is_standalone,
                                )
                                .map(|el| capture_focused_keyboard(el.map(ShellMessage::Plugin).boxed()));
                            let backup_ui = SettingsBackupUiState {
                                backup_path: &self.settings_backup_path,
                                status: self.settings_backup_status.as_ref(),
                                confirming_reset_all: self.confirming_reset_all_settings,
                                is_standalone_window: false,
                            };
                            let settings_ctx = SettingsViewContext {
                                active_section: sec,
                                surface_size,
                                is_standalone: self.profile.is_standalone,
                                active_plugin,
                                pending_reset: self.pending_settings_reset.as_ref(),
                                settings_status: self.settings_backup_status.as_ref(),
                                profile: &self.profile,
                                shell_settings: &self.shell_settings,
                                config_dir_draft: &self.profile_config_dir_draft,
                                data_dir_draft: &self.profile_data_dir_draft,
                                session_file_draft: &self.profile_session_file_draft,
                                keybind_filter: &self.keybind_filter_query,
                                custom_color_drafts: &self.custom_color_drafts,
                                keybind_drafts: &self.keybind_drafts,
                                fallback_browser_draft: &self.fallback_browser_draft,
                                backup_ui,
                                plugins: &summaries,
                                collisions: &collisions,
                            };
                            view_settings_tab(
                                settings_ctx,
                                custom_body,
                                ShellMessage::SettingsUi,
                                &p,
                            )
                        } else if let Some(unclaimed_url) = route.unclaimed_url() {
                            let has_fb = self
                                .shell_settings
                                .fallback_browser_command
                                .as_deref()
                                .map(str::trim)
                                .is_some_and(|s| !s.is_empty());
                            view_unclaimed_url_tab(
                                unclaimed_url,
                                has_fb,
                                self.profile.is_standalone,
                                &p,
                            )
                            .map(ShellMessage::DefaultView)
                            .boxed()
                        } else if !self.router.is_plugin_enabled(
                            &route.plugin_id,
                            &self.shell_settings,
                            self.profile.is_standalone,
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
                                .view_route(active_tab.id, route, view_ctx)
                                .map(ShellMessage::Plugin)
                                .boxed()
                        }
                    }
                }
            } else {
                view_blank_tab(tab_tree.is_private_window, &self.profile.url_placeholder, &p)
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
                    let status = if let Some(pid) = self.active_plugin_for_tree(tab_tree) {
                        self.router.search_status(pid, active_id, q)
                    } else {
                        Default::default()
                    };
                    (q, hl, status)
                } else {
                    ("", true, Default::default())
                };
            let bar = capture_focused_keyboard(
                SearchBar::view(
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
        for ov in self.router.view_overlays(
            window_id,
            tab_tree.active_tab_id,
            window_size,
            p,
            &self.shell_settings,
            self.profile.is_standalone,
        ) {
            layers.push(capture_focused_keyboard(ov.map(ShellMessage::Plugin).boxed()));
        }

        iced::widget::Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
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
            &self.shell_settings,
            self.profile.is_standalone,
        );
        let can_plugin_merge = hom.is_some();
        let (mut feed_items, unprojected_count) = self.router.collect_feed_items(
            tab_tree,
            container_id,
            &self.shell_settings,
            self.profile.is_standalone,
        );
        let has_feed_items = !feed_items.is_empty();

        let explicit_mode = tab_tree.container_view_mode(container_id);
        let active_mode = match explicit_mode {
            ContainerViewMode::PluginMerged if can_plugin_merge => {
                ContainerViewMode::PluginMerged
            }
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
                    && let Some(custom_el) = self
                        .router
                        .view_custom_container(pid, container_id, &descendants, view_ctx)
                {
                    return column![
                        mode_bar.map(ShellMessage::DefaultView).boxed(),
                        custom_el.map(ShellMessage::Plugin).boxed(),
                    ]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .boxed();
                }
                view_container_overview_with_bar(container_id, tab_tree, Some(mode_bar), &p)
                    .map(ShellMessage::DefaultView)
                    .boxed()
            }
            ContainerViewMode::UnifiedFeed => {
                sort_feed_items_chronologically(&mut feed_items, self.feed_newest_first);
                let folder_title = tab_tree
                    .nodes
                    .get(&container_id)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| "Container".to_string());
                view_container_unified_feed(
                    &folder_title,
                    &feed_items,
                    self.feed_newest_first,
                    Some(mode_bar),
                    &p,
                )
                .map(ShellMessage::DefaultView)
                .boxed()
            }
            ContainerViewMode::FolderOverview | ContainerViewMode::Auto => {
                view_container_overview_with_bar(container_id, tab_tree, Some(mode_bar), &p)
                    .map(ShellMessage::DefaultView)
                    .boxed()
            }
        }
    }

    pub fn subscription(&self) -> Subscription<ShellMessage> {
        let events = iced::event::listen_with(|event, status, window_id| match event {
            iced::Event::Window(win_ev) => match win_ev {
                iced::window::Event::Opened { position, .. } => {
                    Some(ShellMessage::WindowPositionUpdated {
                        window_id,
                        position,
                    })
                }
                iced::window::Event::Moved(pt) => Some(ShellMessage::WindowPositionUpdated {
                    window_id,
                    position: Some(pt),
                }),
                iced::window::Event::Focused => Some(ShellMessage::WindowFocused(window_id)),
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

        let mut all_trees: Vec<&TabTree<PluginRoute>> = vec![&self.tab_tree];
        for w in self.app_windows.values() {
            all_trees.push(&w.tab_tree);
        }
        subs.push(
            self.router
                .subscription(&all_trees, &self.shell_settings, self.profile.is_standalone)
                .map(ShellMessage::Plugin),
        );

        if self.profile.ipc_enabled {
            subs.push(
                ipc_listener_subscription(self.profile.runtime_socket_path.clone())
                    .map(ShellMessage::ExternalOpen),
            );
        }

        if self.tab_blink.is_some() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(50))
                    .map(|_| ShellMessage::TabBlinkTick),
            );
        }

        Subscription::batch(subs)
    }
}
