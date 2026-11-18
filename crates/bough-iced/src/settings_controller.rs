use std::collections::HashMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bough_core::{
    CompiledKeybinds, CompiledPluginKeybinds, CustomColors, DockablePanelPrefs, DomainKey,
    DomainKeyCode, DomainNamedKey, ImageScalingMode, KeyPressInput, KeySequenceState,
    MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH, PluginThemeOverride,
    SequenceMatchOutcome, SettingsBundle, ShellCommand, ShellSettings, ThemePreset,
    assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive, default_stream_keybind_specs,
    parse_keybind_sequence_csv,
};
use iced::{Element, Size, Task, Widget};

use crate::input_capture::capture_focused_keyboard;
use crate::media::MediaCache;
use crate::plugin::{PluginOutcome, PluginRoute, PluginUpdateContext, SettingsStatus};
use crate::profile::{
    ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking, pick_directory,
    pick_open_settings_file, pick_save_file, pick_save_settings_file,
};
use crate::router::{RouterMessage, ViewRouter};
use crate::settings_view::{
    ColorDraftKey, KeybindDraftKey, PendingSettingsReset, SettingsBackupStatus,
    SettingsBackupUiState, SettingsViewContext, ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE,
    ordered_settings_sections, settings_detail_pane_size, view_settings_tab,
};
use crate::theme::{AppPalette, CustomColorsExt, resolve_palette};

/// Which profile storage location is being inspected or relocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePathKind {
    ConfigDir,
    DataDir,
    SessionFile,
}

/// Identifies which settings surface [`SettingsController::view`] is rendering.
#[derive(Debug, Clone, Copy)]
pub enum SettingsSurface<'a> {
    /// Standalone singleton `SettingsWindow`.
    Window,
    /// Inline `bough://settings[/<section>]` tab inside a browser window.
    Tab {
        section: &'a str,
        surface_size: Size,
    },
}

/// Opaque message envelope routing `SettingsWindow` / `SettingsTab` UI interactions and
/// asynchronous file-picker or bundle I/O completions through [`SettingsController::handle`].
#[derive(Debug, Clone)]
pub struct SettingsEvent(SettingsEventInner);

#[derive(Debug, Clone)]
enum SettingsEventInner {
    Ui {
        msg: ShellSettingsMessage,
        from_window: bool,
    },
    WindowOpened(iced::window::Id),
    BackupFilePicked(Option<PathBuf>),
    ExportFilePicked(Option<PathBuf>),
    ImportFilePicked(Option<PathBuf>),
    ProfilePathPicked {
        kind: ProfilePathKind,
        path: Option<PathBuf>,
    },
    ExportCompleted(Result<PathBuf, String>),
    ImportCompleted(Result<Box<(PathBuf, SettingsBundle)>, String>),
}

impl SettingsEvent {
    pub(crate) fn ui(msg: ShellSettingsMessage, from_window: bool) -> Self {
        Self(SettingsEventInner::Ui { msg, from_window })
    }
}

/// Declarative shell-coordination outcome returned by [`SettingsController`] state transitions.
#[must_use]
pub struct SettingsOutcome {
    pub task: Task<SettingsEvent>,
    pub close_window: Option<iced::window::Id>,
    pub select_tab_section: Option<String>,
    pub clear_closed_history: bool,
    pub rebind_plugins: Option<bool>,
    pub activate_current_tab: bool,
    pub save_session: bool,
}

impl std::fmt::Debug for SettingsOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsOutcome")
            .field("close_window", &self.close_window)
            .field("select_tab_section", &self.select_tab_section)
            .field("clear_closed_history", &self.clear_closed_history)
            .field("rebind_plugins", &self.rebind_plugins)
            .field("activate_current_tab", &self.activate_current_tab)
            .field("save_session", &self.save_session)
            .finish()
    }
}

impl SettingsOutcome {
    pub fn none() -> Self {
        Self {
            task: Task::none(),
            close_window: None,
            select_tab_section: None,
            clear_closed_history: false,
            rebind_plugins: None,
            activate_current_tab: false,
            save_session: false,
        }
    }

    fn with_task(mut self, task: Task<SettingsEvent>) -> Self {
        self.task = task;
        self
    }

    fn with_rebind(mut self, persist_settings: bool) -> Self {
        self.rebind_plugins = Some(persist_settings);
        self
    }
}

enum SettingsIoFuture<T> {
    Immediate(Result<T, String>),
    Async(Task<Result<T, String>>),
}

enum PickerAction {
    Immediate(Option<PathBuf>),
    Async(Task<Option<PathBuf>>),
}

trait SettingsIo: std::fmt::Debug + Send + Sync {
    fn clone_box(&self) -> Box<dyn SettingsIo>;
    fn read_text_file(&self, path: &Path) -> Option<String>;
    fn file_exists(&self, path: &Path) -> bool;
    fn write_text_file(&self, path: &Path, content: &str);
    fn export_bundle(&self, path: PathBuf, bundle: SettingsBundle) -> SettingsIoFuture<PathBuf>;
    fn import_bundle(&self, path: PathBuf) -> SettingsIoFuture<(PathBuf, SettingsBundle)>;
    fn pick_backup_file(&self, default_path: PathBuf) -> PickerAction;
    fn pick_export_file(&self, default_path: PathBuf) -> PickerAction;
    fn pick_import_file(&self, default_path: PathBuf) -> PickerAction;
    fn pick_profile_path(&self, kind: ProfilePathKind, start: PathBuf) -> PickerAction;
    fn open_folder(&mut self, folder: PathBuf) -> Result<(), String>;
    fn launch_external_url(&mut self, url: &str, fallback_cmd: Option<&str>);
    fn opened_folders(&self) -> &[PathBuf];
    fn external_urls_launched(&self) -> &[String];
    fn virtual_file(&self, path: &Path) -> Option<String>;
}

impl Clone for Box<dyn SettingsIo> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

#[derive(Debug, Clone, Default)]
struct OsSettingsIo;

impl SettingsIo for OsSettingsIo {
    fn clone_box(&self) -> Box<dyn SettingsIo> {
        Box::new(self.clone())
    }

    fn read_text_file(&self, path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    fn file_exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn write_text_file(&self, path: &Path, content: &str) {
        persist_file_nonblocking(path.to_path_buf(), content.to_string(), false);
    }

    fn export_bundle(&self, path: PathBuf, bundle: SettingsBundle) -> SettingsIoFuture<PathBuf> {
        SettingsIoFuture::Async(Task::perform(
            async move {
                tokio::task::spawn_blocking(move || bundle.save_to(&path).map(|()| path))
                    .await
                    .unwrap_or_else(|e| Err(format!("Background export failed: {e}")))
            },
            std::convert::identity,
        ))
    }

    fn import_bundle(&self, path: PathBuf) -> SettingsIoFuture<(PathBuf, SettingsBundle)> {
        SettingsIoFuture::Async(Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    SettingsBundle::load_from(&path).map(|b| (path, b))
                })
                .await
                .unwrap_or_else(|e| Err(format!("Background import failed: {e}")))
            },
            std::convert::identity,
        ))
    }

    fn pick_backup_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Async(Task::perform(
            pick_save_settings_file(default_path),
            std::convert::identity,
        ))
    }

    fn pick_export_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Async(Task::perform(
            pick_save_settings_file(default_path),
            std::convert::identity,
        ))
    }

    fn pick_import_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Async(Task::perform(
            pick_open_settings_file(default_path),
            std::convert::identity,
        ))
    }

    fn pick_profile_path(&self, kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        match kind {
            ProfilePathKind::ConfigDir => PickerAction::Async(Task::perform(
                pick_directory("Select Config Directory", start),
                std::convert::identity,
            )),
            ProfilePathKind::DataDir => PickerAction::Async(Task::perform(
                pick_directory("Select Data Directory", start),
                std::convert::identity,
            )),
            ProfilePathKind::SessionFile => PickerAction::Async(Task::perform(
                pick_save_file("Select Session File", start, "JSON Files", &["json"]),
                std::convert::identity,
            )),
        }
    }

    fn open_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        if open_local_folder(&folder) {
            Ok(())
        } else {
            Err(format!("Failed to open folder {}", folder.display()))
        }
    }

    fn launch_external_url(&mut self, url: &str, fallback_cmd: Option<&str>) {
        let _ = launch_external_url(url, fallback_cmd);
    }

    fn opened_folders(&self) -> &[PathBuf] {
        &[]
    }

    fn external_urls_launched(&self) -> &[String] {
        &[]
    }

    fn virtual_file(&self, _path: &Path) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone, Default)]
struct SandboxedFsIo {
    opened_folders: Vec<PathBuf>,
    external_urls: Vec<String>,
}

impl SettingsIo for SandboxedFsIo {
    fn clone_box(&self) -> Box<dyn SettingsIo> {
        Box::new(self.clone())
    }

    fn read_text_file(&self, path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    fn file_exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn write_text_file(&self, path: &Path, content: &str) {
        persist_file_nonblocking(path.to_path_buf(), content.to_string(), true);
    }

    fn export_bundle(&self, path: PathBuf, bundle: SettingsBundle) -> SettingsIoFuture<PathBuf> {
        SettingsIoFuture::Immediate(bundle.save_to(&path).map(|()| path))
    }

    fn import_bundle(&self, path: PathBuf) -> SettingsIoFuture<(PathBuf, SettingsBundle)> {
        SettingsIoFuture::Immediate(SettingsBundle::load_from(&path).map(|b| (path, b)))
    }

    fn pick_backup_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(default_path))
    }

    fn pick_export_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(default_path))
    }

    fn pick_import_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(default_path))
    }

    fn pick_profile_path(&self, _kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn open_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        let _ = std::fs::create_dir_all(&folder);
        self.opened_folders.push(folder);
        Ok(())
    }

    fn launch_external_url(&mut self, url: &str, _fallback_cmd: Option<&str>) {
        self.external_urls.push(url.to_string());
    }

    fn opened_folders(&self) -> &[PathBuf] {
        &self.opened_folders
    }

    fn external_urls_launched(&self) -> &[String] {
        &self.external_urls
    }

    fn virtual_file(&self, _path: &Path) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone, Default)]
struct InMemorySettingsIo {
    files: Arc<Mutex<HashMap<PathBuf, String>>>,
    opened_folders: Vec<PathBuf>,
    external_urls: Vec<String>,
}

impl SettingsIo for InMemorySettingsIo {
    fn clone_box(&self) -> Box<dyn SettingsIo> {
        Box::new(self.clone())
    }

    fn read_text_file(&self, path: &Path) -> Option<String> {
        self.files
            .lock()
            .ok()
            .and_then(|guard| guard.get(path).cloned())
    }

    fn file_exists(&self, path: &Path) -> bool {
        self.files
            .lock()
            .ok()
            .is_some_and(|guard| guard.contains_key(path))
    }

    fn write_text_file(&self, path: &Path, content: &str) {
        if let Ok(mut guard) = self.files.lock() {
            guard.insert(path.to_path_buf(), content.to_string());
        }
    }

    fn export_bundle(&self, path: PathBuf, bundle: SettingsBundle) -> SettingsIoFuture<PathBuf> {
        let res = bundle.to_json_pretty().map(|json| {
            self.write_text_file(&path, &json);
            path
        });
        SettingsIoFuture::Immediate(res)
    }

    fn import_bundle(&self, path: PathBuf) -> SettingsIoFuture<(PathBuf, SettingsBundle)> {
        let res = match self.read_text_file(&path) {
            Some(raw) => SettingsBundle::from_json_str(&raw).map(|b| (path, b)),
            None => Err(format!(
                "Failed to read settings bundle from {}: virtual file not found",
                path.display()
            )),
        };
        SettingsIoFuture::Immediate(res)
    }

    fn pick_backup_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(default_path))
    }

    fn pick_export_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(default_path))
    }

    fn pick_import_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(default_path))
    }

    fn pick_profile_path(&self, _kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn open_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        self.opened_folders.push(folder);
        Ok(())
    }

    fn launch_external_url(&mut self, url: &str, _fallback_cmd: Option<&str>) {
        self.external_urls.push(url.to_string());
    }

    fn opened_folders(&self) -> &[PathBuf] {
        &self.opened_folders
    }

    fn external_urls_launched(&self) -> &[String] {
        &self.external_urls
    }

    fn virtual_file(&self, path: &Path) -> Option<String> {
        self.read_text_file(path)
    }
}

/// Deep module owning [`ShellProfile`], [`ShellSettings`], compiled shell keybindings,
/// pre-cached [`AppPalette`]s, singleton `SettingsWindow` state, typed input drafts,
/// confirmation choreography, and profile/bundle persistence.
#[derive(Debug, Clone)]
pub struct SettingsController {
    profile: ShellProfile,
    settings: ShellSettings,
    compiled_keybinds: CompiledKeybinds<ShellCommand>,
    compiled_stream_keybinds: CompiledPluginKeybinds,
    key_seq_state: KeySequenceState,
    cached_global_palette: AppPalette,
    cached_plugin_palettes: HashMap<String, AppPalette>,
    window_id: Option<iced::window::Id>,
    is_window_open: bool,
    window_section: String,
    backup_path_draft: String,
    status: Option<SettingsStatus>,
    profile_config_dir_draft: String,
    profile_data_dir_draft: String,
    profile_session_file_draft: String,
    pending_reset: Option<PendingSettingsReset>,
    custom_color_drafts: HashMap<ColorDraftKey, String>,
    keybind_drafts: HashMap<KeybindDraftKey, String>,
    keybind_filter_query: String,
    fallback_browser_draft: String,
    io: Box<dyn SettingsIo>,
}

impl Deref for SettingsController {
    type Target = ShellSettings;

    fn deref(&self) -> &Self::Target {
        &self.settings
    }
}

impl SettingsController {
    /// Bootstraps [`SettingsController`] from `profile`, resolving two-stage relocated
    /// `custom_config_dir/shell.json` overrides, compiling shell keybindings, and pre-caching palettes.
    pub fn load(profile: ShellProfile) -> Self {
        let io: Box<dyn SettingsIo> = if profile.is_sandboxed {
            Box::new(SandboxedFsIo::default())
        } else {
            Box::new(OsSettingsIo)
        };
        Self::load_with_io(profile, io)
    }

    /// Creates an isolated filesystem-backed [`SettingsController`] rooted inside `root`.
    pub fn sandboxed(root: impl AsRef<Path>) -> Self {
        Self::load(ShellProfile::sandboxed("bough", "Bough", false, root))
    }

    /// Creates a fast, zero-disk-I/O [`SettingsController`] backed by a virtual in-memory filesystem.
    pub fn in_memory() -> Self {
        let profile =
            ShellProfile::sandboxed("bough-mem", "Bough Memory", false, "/bough-in-memory");
        Self::load_with_io(profile, Box::new(InMemorySettingsIo::default()))
    }

    /// Re-runs two-stage bootstrap loading against the same underlying I/O store (real, sandboxed,
    /// or virtual in-memory) to verify persistence and relocated profile recovery.
    pub fn reload_from_io(&self) -> Self {
        let mut base = self.profile.clone();
        base.config_dir = base.default_config_dir.clone();
        base.data_dir = base.default_data_dir.clone();
        base.custom_session_file = None;
        Self::load_with_io(base, self.io.clone_box())
    }

    fn load_with_io(mut profile: ShellProfile, io: Box<dyn SettingsIo>) -> Self {
        let settings = Self::load_effective_shell_settings(&profile, io.as_ref());
        profile.apply_shell_path_overrides(&settings);
        let compiled_keybinds = CompiledKeybinds::from_overrides(&settings.shell_keybinds);
        let compiled_stream_keybinds = CompiledPluginKeybinds::compile(
            &default_stream_keybind_specs(),
            &settings.stream_keybinds,
        );
        let cached_global_palette =
            resolve_palette(&settings.theme, settings.custom_colors.as_ref());
        let mut cached_plugin_palettes = HashMap::new();
        for (pid, ov) in &settings.plugin_themes {
            cached_plugin_palettes.insert(
                pid.clone(),
                resolve_palette(&ov.theme, ov.custom_colors.as_ref()),
            );
        }
        let backup_path_draft = profile
            .default_settings_backup_path()
            .to_string_lossy()
            .into_owned();
        let profile_config_dir_draft = profile.config_dir.to_string_lossy().into_owned();
        let profile_data_dir_draft = profile.data_dir.to_string_lossy().into_owned();
        let profile_session_file_draft = profile.session_file_path().to_string_lossy().into_owned();
        let fallback_browser_draft = settings
            .fallback_browser_command
            .clone()
            .unwrap_or_default();

        Self {
            profile,
            settings,
            compiled_keybinds,
            compiled_stream_keybinds,
            key_seq_state: KeySequenceState::default(),
            cached_global_palette,
            cached_plugin_palettes,
            window_id: None,
            is_window_open: false,
            window_section: "appearance".to_string(),
            backup_path_draft,
            status: None,
            profile_config_dir_draft,
            profile_data_dir_draft,
            profile_session_file_draft,
            pending_reset: None,
            custom_color_drafts: HashMap::new(),
            keybind_drafts: HashMap::new(),
            keybind_filter_query: String::new(),
            fallback_browser_draft,
            io,
        }
    }

    fn parse_shell_settings_from_io(path: &Path, io: &dyn SettingsIo) -> ShellSettings {
        io.read_text_file(path)
            .and_then(|s| serde_json::from_str::<ShellSettings>(&s).ok())
            .unwrap_or_default()
            .normalized()
    }

    fn load_effective_shell_settings(profile: &ShellProfile, io: &dyn SettingsIo) -> ShellSettings {
        let bootstrap_path = profile.bootstrap_shell_settings_path();
        let bootstrap = Self::parse_shell_settings_from_io(&bootstrap_path, io);
        if let Some(ref custom_cfg) = bootstrap.custom_config_dir
            && !custom_cfg.as_os_str().is_empty()
            && custom_cfg != &profile.default_config_dir
        {
            let relocated_path = custom_cfg.join("shell.json");
            if io.file_exists(&relocated_path) {
                let mut relocated = Self::parse_shell_settings_from_io(&relocated_path, io);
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

    fn refresh_cached_palettes(&mut self) {
        self.cached_global_palette =
            resolve_palette(&self.settings.theme, self.settings.custom_colors.as_ref());
        self.cached_plugin_palettes.clear();
        for (pid, ov) in &self.settings.plugin_themes {
            self.cached_plugin_palettes.insert(
                pid.clone(),
                resolve_palette(&ov.theme, ov.custom_colors.as_ref()),
            );
        }
    }

    fn recompile_shell_keybinds(&mut self) {
        self.compiled_keybinds = CompiledKeybinds::from_overrides(&self.settings.shell_keybinds);
        self.compiled_stream_keybinds = CompiledPluginKeybinds::compile(
            &default_stream_keybind_specs(),
            &self.settings.stream_keybinds,
        );
        self.key_seq_state.clear();
    }

    fn recompile_stream_keybinds(&mut self) {
        self.compiled_stream_keybinds = CompiledPluginKeybinds::compile(
            &default_stream_keybind_specs(),
            &self.settings.stream_keybinds,
        );
        self.key_seq_state.clear();
    }

    fn sync_profile_drafts(&mut self, update_backup_default: bool) {
        self.profile_config_dir_draft = self.profile.config_dir.to_string_lossy().into_owned();
        self.profile_data_dir_draft = self.profile.data_dir.to_string_lossy().into_owned();
        self.profile_session_file_draft = self
            .profile
            .session_file_path()
            .to_string_lossy()
            .into_owned();
        if update_backup_default {
            self.backup_path_draft = self
                .profile
                .default_settings_backup_path()
                .to_string_lossy()
                .into_owned();
        }
    }

    fn clear_all_drafts(&mut self) {
        self.custom_color_drafts.clear();
        self.keybind_drafts.clear();
        self.pending_reset = None;
        self.fallback_browser_draft = self
            .settings
            .fallback_browser_command
            .clone()
            .unwrap_or_default();
        self.sync_profile_drafts(true);
    }

    fn clear_plugin_drafts(&mut self, plugin_id: &str) {
        self.custom_color_drafts.retain(|k, _| {
            !matches!(k, ColorDraftKey::Plugin { plugin_id: pid, .. } if pid == plugin_id)
        });
        self.keybind_drafts.retain(|k, _| {
            !matches!(k, KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == plugin_id)
        });
    }

    // --- Hot-Path Read Accessors ---

    pub fn profile(&self) -> &ShellProfile {
        &self.profile
    }

    pub fn shell_settings(&self) -> &ShellSettings {
        &self.settings
    }

    /// Pre-cached global [`AppPalette`] (zero hex parsing during 60fps `view`).
    pub fn global_palette(&self) -> AppPalette {
        self.cached_global_palette
    }

    /// Pre-cached content [`AppPalette`] for `plugin_id` (falling back to [`Self::global_palette`]).
    pub fn content_palette(&self, plugin_id: Option<&str>) -> AppPalette {
        plugin_id
            .and_then(|pid| self.cached_plugin_palettes.get(pid).copied())
            .unwrap_or(self.cached_global_palette)
    }

    /// Pre-cached sidebar [`AppPalette`] for `plugin_id`, honoring `keep_sidebar_global_theme`.
    pub fn sidebar_palette(&self, plugin_id: Option<&str>) -> AppPalette {
        if self.settings.keep_sidebar_global_theme {
            self.cached_global_palette
        } else {
            self.content_palette(plugin_id)
        }
    }

    pub fn compiled_keybinds(&self) -> &CompiledKeybinds<ShellCommand> {
        &self.compiled_keybinds
    }

    pub fn compiled_stream_keybinds(&self) -> &CompiledPluginKeybinds {
        &self.compiled_stream_keybinds
    }

    pub fn has_pending_key_sequence(&self) -> bool {
        !self.key_seq_state.pending.is_empty()
    }

    pub fn clear_key_sequence(&mut self) {
        self.key_seq_state.clear();
    }

    pub fn match_shell_input(
        &mut self,
        input: &KeyPressInput,
        is_input_focused: bool,
    ) -> (bool, SequenceMatchOutcome<ShellCommand>) {
        let had_prefix = !self.key_seq_state.pending.is_empty();
        let out = self
            .compiled_keybinds
            .match_input(input, is_input_focused, &mut self.key_seq_state);
        (had_prefix, out)
    }

    pub fn status(&self) -> Option<&SettingsStatus> {
        self.status.as_ref()
    }

    pub fn pending_reset(&self) -> Option<&PendingSettingsReset> {
        self.pending_reset.as_ref()
    }

    pub fn backup_path_draft(&self) -> &str {
        &self.backup_path_draft
    }

    pub fn resolved_backup_path(&self) -> PathBuf {
        let trimmed = self.backup_path_draft.trim();
        if trimmed.is_empty() {
            self.profile.default_settings_backup_path()
        } else {
            PathBuf::from(trimmed)
        }
    }

    pub fn fallback_browser_draft(&self) -> &str {
        &self.fallback_browser_draft
    }

    pub fn keybind_filter_query(&self) -> &str {
        &self.keybind_filter_query
    }

    pub fn global_color_draft(&self, field: &str) -> Option<&str> {
        self.custom_color_drafts
            .get(&ColorDraftKey::Global(field.to_string()))
            .map(String::as_str)
    }

    pub fn plugin_color_draft(&self, plugin_id: &str, field: &str) -> Option<&str> {
        self.custom_color_drafts
            .get(&ColorDraftKey::Plugin {
                plugin_id: plugin_id.to_string(),
                field: field.to_string(),
            })
            .map(String::as_str)
    }

    pub fn shell_keybind_draft(&self, action_name: &str) -> Option<&str> {
        self.keybind_drafts
            .get(&KeybindDraftKey::Shell(action_name.to_string()))
            .map(String::as_str)
    }

    pub fn stream_keybind_draft(&self, action_id: &str) -> Option<&str> {
        self.keybind_drafts
            .get(&KeybindDraftKey::Stream(action_id.to_string()))
            .map(String::as_str)
    }

    pub fn plugin_keybind_draft(&self, plugin_id: &str, action_id: &str) -> Option<&str> {
        self.keybind_drafts
            .get(&KeybindDraftKey::Plugin {
                plugin_id: plugin_id.to_string(),
                action_id: action_id.to_string(),
            })
            .map(String::as_str)
    }

    pub fn profile_path_draft(&self, kind: ProfilePathKind) -> &str {
        match kind {
            ProfilePathKind::ConfigDir => &self.profile_config_dir_draft,
            ProfilePathKind::DataDir => &self.profile_data_dir_draft,
            ProfilePathKind::SessionFile => &self.profile_session_file_draft,
        }
    }

    pub fn opened_folders(&self) -> &[PathBuf] {
        self.io.opened_folders()
    }

    pub fn external_urls_launched(&self) -> &[String] {
        self.io.external_urls_launched()
    }

    pub fn virtual_file(&self, path: &Path) -> Option<String> {
        self.io.virtual_file(path)
    }

    // --- Persistence & Plugin Coordination ---

    pub fn persist_shell_settings(&self) {
        if let Ok(json) = self.settings.to_json_pretty() {
            let primary = self.profile.shell_settings_path();
            self.io.write_text_file(&primary, &json);
            let bootstrap = self.profile.bootstrap_shell_settings_path();
            if bootstrap != primary {
                self.io.write_text_file(&bootstrap, &json);
            }
        }
    }

    pub fn read_session_json(&self) -> Option<String> {
        self.io.read_text_file(&self.profile.session_file_path())
    }

    pub fn persist_session_json(&self, json: &str) {
        self.io
            .write_text_file(&self.profile.session_file_path(), json);
    }

    pub fn save_plugin_settings(&self, plugin_id: &str, router: &ViewRouter) {
        router.save_plugin_settings_with_writer(
            plugin_id,
            &self.profile,
            &self.settings,
            |path, json| self.io.write_text_file(path, json),
        );
    }

    pub fn rebind_plugins(
        &self,
        workspace: &crate::workspace::ShellWorkspace,
        router: &mut ViewRouter,
        ctx: PluginUpdateContext,
        media: &mut MediaCache,
        persist_settings: bool,
    ) -> Vec<(String, PluginOutcome<PluginRoute, RouterMessage>)> {
        router.rebind_profile_with_writer(
            workspace,
            &self.profile,
            &self.settings,
            ctx,
            media,
            persist_settings,
            |path, json| self.io.write_text_file(path, json),
        )
    }

    pub fn launch_external_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        self.io.launch_external_url(
            trimmed,
            self.settings.fallback_browser_command.as_deref(),
        );
    }

    pub fn open_folder(&mut self, folder: PathBuf) {
        match self.io.open_folder(folder.clone()) {
            Ok(()) => {
                self.status = Some(SettingsBackupStatus::Success(format!(
                    "Opened folder {}",
                    folder.display()
                )));
            }
            Err(err) => {
                self.status = Some(SettingsBackupStatus::Error(err));
            }
        }
    }

    // --- Singleton SettingsWindow Lifecycle & Shortcuts ---

    pub fn is_window(&self, window_id: iced::window::Id) -> bool {
        self.window_id == Some(window_id)
    }

    pub fn window_id(&self) -> Option<iced::window::Id> {
        self.window_id
    }

    pub fn is_window_open(&self) -> bool {
        self.is_window_open
    }

    pub fn window_section(&self) -> &str {
        &self.window_section
    }

    pub fn select_window_section(&mut self, section: impl Into<String>) {
        self.pending_reset = None;
        self.window_section = section.into();
    }

    pub fn open_window(&mut self, section: Option<&str>) -> Task<SettingsEvent> {
        if let Some(sec) = section.map(str::trim).filter(|s| !s.is_empty()) {
            self.window_section = sec.to_string();
        }
        self.pending_reset = None;
        self.is_window_open = true;

        if let Some(existing_id) = self.window_id {
            return iced::window::gain_focus(existing_id);
        }

        let w = self
            .settings
            .settings_window_width
            .max(MIN_SETTINGS_WINDOW_WIDTH);
        let h = self
            .settings
            .settings_window_height
            .max(MIN_SETTINGS_WINDOW_HEIGHT);
        #[allow(unused_variables)]
        let app_id_full = format!("{},settings", self.profile.app_id);
        let (win_id, open_task) = iced::window::open(iced::window::Settings {
            size: Size::new(w, h),
            min_size: Some(Size::new(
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
        self.window_id = Some(win_id);
        open_task.map(|id| SettingsEvent(SettingsEventInner::WindowOpened(id)))
    }

    pub fn close_window(&mut self) -> Task<SettingsEvent> {
        self.is_window_open = false;
        self.pending_reset = None;
        if let Some(wid) = self.window_id.take() {
            iced::window::close(wid)
        } else {
            Task::none()
        }
    }

    pub fn on_window_resized(&mut self, window_id: iced::window::Id, width: f32, height: f32) -> bool {
        if self.window_id != Some(window_id) {
            return false;
        }
        self.settings.settings_window_width = width.max(MIN_SETTINGS_WINDOW_WIDTH);
        self.settings.settings_window_height = height.max(MIN_SETTINGS_WINDOW_HEIGHT);
        self.persist_shell_settings();
        true
    }

    pub fn on_window_closed(&mut self, window_id: iced::window::Id) -> bool {
        if self.window_id != Some(window_id) {
            return false;
        }
        self.window_id = None;
        self.is_window_open = false;
        self.pending_reset = None;
        true
    }

    pub fn cycle_window_section(&mut self, forward: bool, router: &ViewRouter) {
        let summaries = router.settings_summaries(&self.settings, self.profile.is_standalone);
        let sections = ordered_settings_sections(self.profile.is_standalone, &summaries);
        if sections.is_empty() {
            return;
        }
        let cur_idx = sections
            .iter()
            .position(|s| s == &self.window_section)
            .unwrap_or(0);
        let next_idx = if forward {
            (cur_idx + 1) % sections.len()
        } else if cur_idx == 0 {
            sections.len() - 1
        } else {
            cur_idx - 1
        };
        if let Some(sec) = sections.get(next_idx) {
            self.window_section = sec.clone();
            self.pending_reset = None;
        }
    }

    pub fn on_window_key(
        &mut self,
        window_id: iced::window::Id,
        input: &KeyPressInput,
        is_input_focused: bool,
        router: &ViewRouter,
    ) -> Option<Task<SettingsEvent>> {
        if self.window_id != Some(window_id) {
            return None;
        }
        let is_w = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("w"))
            || input.code == DomainKeyCode::KeyW;
        if (input.ctrl || input.command) && !input.alt && !input.shift && is_w {
            return Some(self.close_window());
        }
        if input.ctrl && !input.alt && !input.command {
            match input.key {
                DomainKey::Named(DomainNamedKey::Tab) => {
                    self.cycle_window_section(!input.shift, router);
                    return Some(Task::none());
                }
                DomainKey::Named(DomainNamedKey::PageDown) if !input.shift => {
                    self.cycle_window_section(true, router);
                    return Some(Task::none());
                }
                DomainKey::Named(DomainNamedKey::PageUp) if !input.shift => {
                    self.cycle_window_section(false, router);
                    return Some(Task::none());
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
            if self.cancel_pending_reset() {
                return Some(Task::none());
            }
            if is_input_focused {
                return Some(iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                ));
            }
            return Some(self.close_window());
        }
        Some(Task::none())
    }

    // --- Lightweight Chrome & Programmatic Settings Mutations ---

    pub fn set_sidebar_width(&mut self, width: f32, persist: bool) {
        self.settings.sidebar_width = width.clamp(140.0, 700.0);
        if persist {
            self.persist_shell_settings();
        }
    }

    pub fn reset_sidebar_width(&mut self) {
        self.settings.sidebar_width = 250.0;
        self.persist_shell_settings();
    }

    pub fn save_window_size(&mut self, width: f32, height: f32) {
        let clamped_w = width.max(480.0);
        let clamped_h = height.max(360.0);
        if (self.settings.window_width - clamped_w).abs() > 0.5
            || (self.settings.window_height - clamped_h).abs() > 0.5
        {
            self.settings.window_width = clamped_w;
            self.settings.window_height = clamped_h;
            self.persist_shell_settings();
        }
    }

    pub fn save_panel_prefs(&mut self, prefs_key: String, prefs: DockablePanelPrefs) {
        self.settings
            .dockable_panels
            .insert(prefs_key, prefs.normalized());
        self.persist_shell_settings();
    }

    pub fn toggle_feed_sort_order(&mut self) -> bool {
        self.settings.unified_feed_newest_first = !self.settings.unified_feed_newest_first;
        self.persist_shell_settings();
        self.settings.unified_feed_newest_first
    }

    pub fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) -> SettingsOutcome {
        self.settings.set_plugin_enabled(plugin_id, enabled);
        self.persist_shell_settings();
        let mut out = SettingsOutcome::none();
        out.activate_current_tab = enabled;
        out
    }

    pub fn move_plugin_priority(&mut self, plugin_id: &str, up: bool, router: &ViewRouter) {
        let reg_ids = router.registered_ids();
        self.settings.move_plugin_priority(&reg_ids, plugin_id, up);
        self.persist_shell_settings();
    }

    pub fn set_status(&mut self, status: Option<SettingsStatus>) {
        self.status = status;
    }

    pub fn dismiss_status(&mut self) {
        self.status = None;
    }

    pub fn cancel_pending_reset(&mut self) -> bool {
        self.pending_reset.take().is_some()
    }

    pub fn request_reset(&mut self, pending: PendingSettingsReset) {
        self.pending_reset = Some(pending);
    }

    pub fn confirm_pending_reset(&mut self, router: &mut ViewRouter) -> SettingsOutcome {
        match self.pending_reset.clone() {
            Some(PendingSettingsReset::AllSettings) => self.reset_all(router),
            Some(PendingSettingsReset::PluginSettings {
                plugin_id,
                plugin_name,
            }) => self.reset_plugin(&plugin_id, &plugin_name, router),
            Some(PendingSettingsReset::AllKeybindings) => {
                self.reset_all_keybinds(router);
                self.status = Some(SettingsStatus::Success(
                    "Reset all Browser Shell and plugin keyboard shortcuts to factory defaults."
                        .to_string(),
                ));
                SettingsOutcome::none()
            }
            None => SettingsOutcome::none(),
        }
    }

    pub fn set_global_theme(&mut self, theme_id: impl Into<String>) -> SettingsOutcome {
        let theme_id = theme_id.into();
        if theme_id.eq_ignore_ascii_case("custom") && self.settings.custom_colors.is_none() {
            let cur = self.global_palette();
            self.settings.custom_colors = Some(CustomColors::from_palette(&cur));
        }
        self.custom_color_drafts
            .retain(|k, _| !matches!(k, ColorDraftKey::Global(_)));
        self.settings.theme = theme_id;
        self.refresh_cached_palettes();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn load_preset_into_global_custom(&mut self, preset_id: &str) -> SettingsOutcome {
        let Some(preset) = ThemePreset::from_id(preset_id) else {
            return SettingsOutcome::none();
        };
        self.settings.custom_colors = Some(preset.colors());
        self.settings.theme = "custom".to_string();
        self.custom_color_drafts
            .retain(|k, _| !matches!(k, ColorDraftKey::Global(_)));
        self.refresh_cached_palettes();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn set_custom_color(
        &mut self,
        field: impl Into<String>,
        value: impl Into<String>,
    ) -> SettingsOutcome {
        let field = field.into();
        let value = value.into();
        self.custom_color_drafts
            .insert(ColorDraftKey::Global(field.clone()), value.clone());
        if let Some(norm) = CustomColors::normalize_hex_color(&value) {
            let mut colors = self
                .settings
                .custom_colors
                .clone()
                .unwrap_or_else(|| self.settings.global_colors());
            if colors.set_field(&field, norm) {
                self.settings.custom_colors = Some(colors);
                self.settings.theme = "custom".to_string();
                self.refresh_cached_palettes();
                self.persist_shell_settings();
                return SettingsOutcome::none().with_rebind(false);
            }
        }
        SettingsOutcome::none()
    }

    pub fn set_keep_sidebar_global(&mut self, keep: bool) {
        self.settings.keep_sidebar_global_theme = keep;
        self.persist_shell_settings();
    }

    pub fn set_image_scaling_mode(&mut self, mode: ImageScalingMode) {
        self.settings.image_scaling_mode = mode;
        self.persist_shell_settings();
    }

    pub fn set_plugin_theme_override(
        &mut self,
        plugin_id: impl Into<String>,
        theme: Option<String>,
    ) -> SettingsOutcome {
        let plugin_id = plugin_id.into();
        self.custom_color_drafts.retain(|k, _| {
            !matches!(k, ColorDraftKey::Plugin { plugin_id: pid, .. } if pid == &plugin_id)
        });
        if let Some(t) = theme {
            let existing_custom = self
                .settings
                .plugin_themes
                .get(&plugin_id)
                .and_then(|o| o.custom_colors.clone());
            let custom_colors = if t.eq_ignore_ascii_case("custom") {
                Some(existing_custom.unwrap_or_else(|| {
                    let prev_pal = self.content_palette(Some(&plugin_id));
                    CustomColors::from_palette(&prev_pal)
                }))
            } else {
                existing_custom
            };
            self.settings.plugin_themes.insert(
                plugin_id,
                PluginThemeOverride {
                    theme: t,
                    custom_colors,
                },
            );
        } else {
            self.settings.plugin_themes.remove(&plugin_id);
        }
        self.refresh_cached_palettes();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn load_preset_into_plugin_custom(
        &mut self,
        plugin_id: impl Into<String>,
        preset_id: &str,
    ) -> SettingsOutcome {
        let Some(preset) = ThemePreset::from_id(preset_id) else {
            return SettingsOutcome::none();
        };
        let plugin_id = plugin_id.into();
        self.custom_color_drafts.retain(|k, _| {
            !matches!(k, ColorDraftKey::Plugin { plugin_id: pid, .. } if pid == &plugin_id)
        });
        self.settings.plugin_themes.insert(
            plugin_id,
            PluginThemeOverride {
                theme: "custom".to_string(),
                custom_colors: Some(preset.colors()),
            },
        );
        self.refresh_cached_palettes();
        self.persist_shell_settings();
        SettingsOutcome::none().with_rebind(false)
    }

    pub fn set_plugin_custom_color(
        &mut self,
        plugin_id: impl Into<String>,
        field: impl Into<String>,
        value: impl Into<String>,
    ) -> SettingsOutcome {
        let plugin_id = plugin_id.into();
        let field = field.into();
        let value = value.into();
        self.custom_color_drafts.insert(
            ColorDraftKey::Plugin {
                plugin_id: plugin_id.clone(),
                field: field.clone(),
            },
            value.clone(),
        );
        if let Some(norm) = CustomColors::normalize_hex_color(&value) {
            let mut colors = self
                .settings
                .plugin_themes
                .get(&plugin_id)
                .and_then(|o| o.custom_colors.clone())
                .unwrap_or_else(|| {
                    let prev_pal = self.content_palette(Some(&plugin_id));
                    CustomColors::from_palette(&prev_pal)
                });
            if colors.set_field(&field, norm) {
                self.settings.plugin_themes.insert(
                    plugin_id,
                    PluginThemeOverride {
                        theme: "custom".to_string(),
                        custom_colors: Some(colors),
                    },
                );
                self.refresh_cached_palettes();
                self.persist_shell_settings();
                return SettingsOutcome::none().with_rebind(false);
            }
        }
        SettingsOutcome::none()
    }

    pub fn set_keybind_filter_query(&mut self, query: impl Into<String>) {
        self.keybind_filter_query = query.into();
    }

    pub fn set_shell_keybind(
        &mut self,
        action_name: impl Into<String>,
        raw_csv: impl Into<String>,
    ) {
        let action_name = action_name.into();
        let raw_csv = raw_csv.into();
        let draft_key = KeybindDraftKey::Shell(action_name.clone());
        self.keybind_drafts
            .insert(draft_key.clone(), raw_csv.clone());
        if let Ok(parsed) = parse_keybind_sequence_csv(&raw_csv) {
            assign_shell_keybind_exclusive(
                &mut self.settings.shell_keybinds,
                &action_name,
                parsed,
            );
            self.keybind_drafts
                .retain(|k, _| k == &draft_key || !matches!(k, KeybindDraftKey::Shell(_)));
            self.recompile_shell_keybinds();
            self.persist_shell_settings();
        }
    }

    pub fn reset_shell_keybind(&mut self, action_name: &str) {
        self.settings.shell_keybinds.remove(action_name);
        self.keybind_drafts
            .remove(&KeybindDraftKey::Shell(action_name.to_string()));
        self.recompile_shell_keybinds();
        self.persist_shell_settings();
    }

    pub fn reset_all_shell_keybinds(&mut self) {
        self.settings.shell_keybinds.clear();
        self.keybind_drafts
            .retain(|k, _| !matches!(k, KeybindDraftKey::Shell(_)));
        self.recompile_shell_keybinds();
        self.persist_shell_settings();
    }

    pub fn set_stream_keybind(
        &mut self,
        action_id: impl Into<String>,
        raw_csv: impl Into<String>,
    ) {
        let action_id = action_id.into();
        let raw_csv = raw_csv.into();
        let draft_key = KeybindDraftKey::Stream(action_id.clone());
        self.keybind_drafts
            .insert(draft_key.clone(), raw_csv.clone());
        if let Ok(parsed) = parse_keybind_sequence_csv(&raw_csv) {
            let specs = default_stream_keybind_specs();
            assign_plugin_keybind_exclusive(
                &mut self.settings.stream_keybinds,
                &specs,
                &action_id,
                parsed,
            );
            self.keybind_drafts
                .retain(|k, _| k == &draft_key || !matches!(k, KeybindDraftKey::Stream(_)));
            self.recompile_stream_keybinds();
            self.persist_shell_settings();
        }
    }

    pub fn reset_stream_keybind(&mut self, action_id: &str) {
        self.settings.stream_keybinds.remove(action_id);
        self.keybind_drafts
            .remove(&KeybindDraftKey::Stream(action_id.to_string()));
        self.recompile_stream_keybinds();
        self.persist_shell_settings();
    }

    pub fn reset_all_stream_keybinds(&mut self) {
        self.settings.stream_keybinds.clear();
        self.keybind_drafts
            .retain(|k, _| !matches!(k, KeybindDraftKey::Stream(_)));
        self.recompile_stream_keybinds();
        self.persist_shell_settings();
    }

    pub fn set_plugin_keybind(
        &mut self,
        plugin_id: impl Into<String>,
        action_id: impl Into<String>,
        raw_csv: impl Into<String>,
        router: &mut ViewRouter,
    ) {
        let plugin_id = plugin_id.into();
        let action_id = action_id.into();
        let raw_csv = raw_csv.into();
        let draft_key = KeybindDraftKey::Plugin {
            plugin_id: plugin_id.clone(),
            action_id: action_id.clone(),
        };
        self.keybind_drafts
            .insert(draft_key.clone(), raw_csv.clone());
        if let Ok(parsed) = parse_keybind_sequence_csv(&raw_csv) {
            let specs = router.plugin_keybind_specs(&plugin_id);
            assign_plugin_keybind_exclusive(
                self.settings
                    .plugin_keybinds
                    .entry(plugin_id.clone())
                    .or_default(),
                &specs,
                &action_id,
                parsed,
            );
            self.keybind_drafts.retain(|k, _| {
                k == &draft_key
                    || !matches!(
                        k,
                        KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == &plugin_id
                    )
            });
            router.recompile_plugin_keybinds(&self.settings);
            self.persist_shell_settings();
        }
    }

    pub fn reset_plugin_keybind(
        &mut self,
        plugin_id: &str,
        action_id: &str,
        router: &mut ViewRouter,
    ) {
        if let Some(m) = self.settings.plugin_keybinds.get_mut(plugin_id) {
            m.remove(action_id);
            if m.is_empty() {
                self.settings.plugin_keybinds.remove(plugin_id);
            }
        }
        self.keybind_drafts.remove(&KeybindDraftKey::Plugin {
            plugin_id: plugin_id.to_string(),
            action_id: action_id.to_string(),
        });
        router.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
    }

    pub fn reset_all_plugin_keybinds(&mut self, plugin_id: &str, router: &mut ViewRouter) {
        self.settings.plugin_keybinds.remove(plugin_id);
        self.keybind_drafts.retain(|k, _| {
            !matches!(k, KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == plugin_id)
        });
        router.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
    }

    pub fn reset_all_keybinds(&mut self, router: &mut ViewRouter) {
        self.settings.shell_keybinds.clear();
        self.settings.stream_keybinds.clear();
        self.settings.plugin_keybinds.clear();
        self.keybind_drafts.clear();
        self.recompile_shell_keybinds();
        router.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
        self.pending_reset = None;
    }

    pub fn set_fallback_browser(&mut self, command: impl Into<String>) {
        let val = command.into();
        self.fallback_browser_draft = val.clone();
        let trimmed = val.trim();
        self.settings.fallback_browser_command = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.persist_shell_settings();
    }

    pub fn set_backup_path_draft(&mut self, draft: impl Into<String>) {
        self.backup_path_draft = draft.into();
    }

    pub fn reset_backup_path(&mut self) {
        self.backup_path_draft = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .into_owned();
    }

    pub fn open_backup_folder(&mut self) {
        let dir = self
            .resolved_backup_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.profile.config_dir.clone());
        self.open_folder(dir);
    }

    pub fn export_bundle(&self, router: &ViewRouter) -> SettingsBundle {
        let plugins = router.export_all_plugin_settings();
        SettingsBundle::new(self.settings.for_portable_export(), plugins)
    }

    pub fn import_bundle(
        &mut self,
        source_label: &Path,
        bundle: SettingsBundle,
        router: &mut ViewRouter,
    ) -> SettingsOutcome {
        let applied_count = match router.import_all_plugin_settings_with_writer(
            &bundle.plugins,
            &self.profile,
            &self.settings,
            |path, json| self.io.write_text_file(path, json),
        ) {
            Ok(n) => n,
            Err(err) => {
                self.status = Some(SettingsBackupStatus::Error(err));
                return SettingsOutcome::none();
            }
        };

        let prev_cfg = self.settings.custom_config_dir.clone();
        let prev_data = self.settings.custom_data_dir.clone();
        let prev_sess = self.settings.custom_session_file.clone();
        self.settings = bundle.shell.normalized();
        if self.settings.custom_config_dir.is_none() {
            self.settings.custom_config_dir = prev_cfg;
        }
        if self.settings.custom_data_dir.is_none() {
            self.settings.custom_data_dir = prev_data;
        }
        if self.settings.custom_session_file.is_none() {
            self.settings.custom_session_file = prev_sess;
        }
        self.profile.apply_shell_path_overrides(&self.settings);
        let prev_backup = self.backup_path_draft.clone();
        self.clear_all_drafts();
        if !prev_backup.trim().is_empty() {
            self.backup_path_draft = prev_backup;
        }
        self.refresh_cached_palettes();
        self.recompile_shell_keybinds();
        router.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
        self.status = Some(SettingsBackupStatus::Success(format!(
            "Imported Browser Shell settings and {} plugin profile(s) from {}",
            applied_count,
            source_label.display()
        )));

        let mut out = SettingsOutcome::none().with_rebind(true);
        out.activate_current_tab = true;
        out
    }

    pub fn export_to_path(&mut self, path: &Path, router: &ViewRouter) -> SettingsOutcome {
        let bundle = self.export_bundle(router);
        match self.io.export_bundle(path.to_path_buf(), bundle) {
            SettingsIoFuture::Immediate(res) => {
                self.finish_export(res);
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(task) => SettingsOutcome::none()
                .with_task(task.map(|res| SettingsEvent(SettingsEventInner::ExportCompleted(res)))),
        }
    }

    pub fn import_from_path(&mut self, path: &Path, router: &mut ViewRouter) -> SettingsOutcome {
        match self.io.import_bundle(path.to_path_buf()) {
            SettingsIoFuture::Immediate(Ok((p, bundle))) => self.import_bundle(&p, bundle, router),
            SettingsIoFuture::Immediate(Err(err)) => {
                self.status = Some(SettingsBackupStatus::Error(err));
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(task) => SettingsOutcome::none().with_task(task.map(|res| {
                SettingsEvent(SettingsEventInner::ImportCompleted(res.map(Box::new)))
            })),
        }
    }

    pub fn export_to_draft_path(&mut self, router: &ViewRouter) -> SettingsOutcome {
        let target = self.resolved_backup_path();
        if self.backup_path_draft.trim().is_empty() {
            self.backup_path_draft = target.to_string_lossy().into_owned();
        }
        self.export_to_path(&target, router)
    }

    pub fn import_from_draft_path(&mut self, router: &mut ViewRouter) -> SettingsOutcome {
        let target = self.resolved_backup_path();
        if self.backup_path_draft.trim().is_empty() {
            self.backup_path_draft = target.to_string_lossy().into_owned();
        }
        self.import_from_path(&target, router)
    }

    fn finish_export(&mut self, res: Result<PathBuf, String>) {
        match res {
            Ok(path) => {
                self.status = Some(SettingsBackupStatus::Success(format!(
                    "Exported all settings to {}",
                    path.display()
                )));
            }
            Err(err) => {
                self.status = Some(SettingsBackupStatus::Error(err));
            }
        }
    }

    pub fn reset_all(&mut self, router: &mut ViewRouter) -> SettingsOutcome {
        let prev_default_backup = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .into_owned();
        let was_default_backup = self.backup_path_draft.trim() == prev_default_backup;
        let preserved_backup = self.backup_path_draft.clone();

        self.settings = ShellSettings::default();
        self.profile.apply_shell_path_overrides(&self.settings);
        self.clear_all_drafts();
        if !was_default_backup && !preserved_backup.trim().is_empty() {
            self.backup_path_draft = preserved_backup;
        }
        self.refresh_cached_palettes();
        router.reset_all_plugin_settings_with_writer(
            &self.profile,
            &self.settings,
            |path, json| self.io.write_text_file(path, json),
        );
        self.recompile_shell_keybinds();
        router.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
        self.status = Some(SettingsBackupStatus::Success(
            "Reset all Browser Shell and plugin settings to factory defaults.".to_string(),
        ));

        let mut out = SettingsOutcome::none().with_rebind(false);
        out.activate_current_tab = true;
        out.save_session = true;
        out
    }

    pub fn reset_plugin(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
        router: &mut ViewRouter,
    ) -> SettingsOutcome {
        self.settings.plugin_keybinds.remove(plugin_id);
        self.settings.plugin_themes.remove(plugin_id);
        self.refresh_cached_palettes();
        let _ = router.reset_plugin_settings_with_writer(
            plugin_id,
            &self.profile,
            &self.settings,
            |path, json| self.io.write_text_file(path, json),
        );
        self.clear_plugin_drafts(plugin_id);
        router.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
        self.pending_reset = None;
        self.status = Some(SettingsBackupStatus::Success(format!(
            "Reset {plugin_name} settings, keybindings, and theme override to factory defaults."
        )));

        let mut out = SettingsOutcome::none().with_rebind(false);
        out.activate_current_tab = true;
        out
    }

    pub fn set_profile_path_draft(&mut self, kind: ProfilePathKind, draft: impl Into<String>) {
        let val = draft.into();
        match kind {
            ProfilePathKind::ConfigDir => self.profile_config_dir_draft = val,
            ProfilePathKind::DataDir => self.profile_data_dir_draft = val,
            ProfilePathKind::SessionFile => self.profile_session_file_draft = val,
        }
    }

    pub fn save_profile_path_draft(&mut self, kind: ProfilePathKind) -> SettingsOutcome {
        let raw = self.profile_path_draft(kind).trim().to_string();
        if raw.is_empty() {
            let label = match kind {
                ProfilePathKind::ConfigDir => "Config Directory",
                ProfilePathKind::DataDir => "Data Directory",
                ProfilePathKind::SessionFile => "Session File",
            };
            self.status = Some(SettingsStatus::Error(format!(
                "{label} cannot be empty (use Reset to restore default)."
            )));
            return SettingsOutcome::none();
        }
        self.relocate_profile_path(kind, Some(PathBuf::from(raw)))
    }

    pub fn open_profile_folder(&mut self, kind: ProfilePathKind) {
        let dir = match kind {
            ProfilePathKind::ConfigDir => self.profile.config_dir.clone(),
            ProfilePathKind::DataDir => self.profile.data_dir.clone(),
            ProfilePathKind::SessionFile => self
                .profile
                .session_file_path()
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.profile.data_dir.clone()),
        };
        self.open_folder(dir);
    }

    pub fn relocate_profile_path(
        &mut self,
        kind: ProfilePathKind,
        new_path: Option<PathBuf>,
    ) -> SettingsOutcome {
        match kind {
            ProfilePathKind::ConfigDir => {
                let prev_default_backup = self
                    .profile
                    .default_settings_backup_path()
                    .to_string_lossy()
                    .into_owned();
                let was_default_backup = self.backup_path_draft.trim() == prev_default_backup;
                self.settings.custom_config_dir = new_path
                    .filter(|p| !p.as_os_str().is_empty() && p != &self.profile.default_config_dir);
                self.profile.apply_shell_path_overrides(&self.settings);
                self.sync_profile_drafts(was_default_backup);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(format!(
                    "Saved Config Directory: {}",
                    self.profile.config_dir.display()
                )));
                SettingsOutcome::none().with_rebind(true)
            }
            ProfilePathKind::DataDir => {
                self.settings.custom_data_dir = new_path
                    .filter(|p| !p.as_os_str().is_empty() && p != &self.profile.default_data_dir);
                self.profile.apply_shell_path_overrides(&self.settings);
                self.sync_profile_drafts(false);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(format!(
                    "Saved Data Directory: {}",
                    self.profile.data_dir.display()
                )));
                let mut out = SettingsOutcome::none().with_rebind(true);
                out.save_session = true;
                out
            }
            ProfilePathKind::SessionFile => {
                let default_sess = self.profile.default_session_file_path();
                self.settings.custom_session_file =
                    new_path.filter(|p| !p.as_os_str().is_empty() && p != &default_sess);
                self.profile.apply_shell_path_overrides(&self.settings);
                self.sync_profile_drafts(false);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(format!(
                    "Saved Session File: {}",
                    self.profile.session_file_path().display()
                )));
                let mut out = SettingsOutcome::none();
                out.save_session = true;
                out
            }
        }
    }

    /// Applies an arbitrary programmatic mutation to [`ShellSettings`], normalizing invariants,
    /// refreshing cached palettes, recompiling keybindings, updating [`ShellProfile`] path
    /// overrides, and persisting `shell.json`.
    pub fn modify(
        &mut self,
        router: &mut ViewRouter,
        f: impl FnOnce(&mut ShellSettings),
    ) -> SettingsOutcome {
        let prev_cfg = self.settings.custom_config_dir.clone();
        let prev_data = self.settings.custom_data_dir.clone();
        let prev_sess = self.settings.custom_session_file.clone();
        let prev_fb = self.settings.fallback_browser_command.clone();
        let prev_theme = self.settings.theme.clone();
        let prev_colors = self.settings.custom_colors.clone();
        let prev_plugin_themes = self.settings.plugin_themes.clone();

        f(&mut self.settings);
        self.settings = self.settings.clone().normalized();
        self.profile.apply_shell_path_overrides(&self.settings);

        let path_changed = self.settings.custom_config_dir != prev_cfg
            || self.settings.custom_data_dir != prev_data
            || self.settings.custom_session_file != prev_sess;
        if path_changed {
            self.sync_profile_drafts(self.settings.custom_config_dir != prev_cfg);
        }
        if self.settings.fallback_browser_command != prev_fb {
            self.fallback_browser_draft = self
                .settings
                .fallback_browser_command
                .clone()
                .unwrap_or_default();
        }
        let theme_changed = self.settings.theme != prev_theme
            || self.settings.custom_colors != prev_colors
            || self.settings.plugin_themes != prev_plugin_themes;

        self.refresh_cached_palettes();
        self.recompile_shell_keybinds();
        router.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();

        let mut out = SettingsOutcome::none();
        if path_changed {
            out.rebind_plugins = Some(true);
            out.save_session = self.settings.custom_data_dir != prev_data
                || self.settings.custom_session_file != prev_sess;
        } else if theme_changed {
            out.rebind_plugins = Some(false);
        }
        out
    }

    // --- Opaque Event Handling & Rendering ---

    pub fn handle(&mut self, event: SettingsEvent, router: &mut ViewRouter) -> SettingsOutcome {
        match event.0 {
            SettingsEventInner::WindowOpened(id) => {
                self.window_id = Some(id);
                self.is_window_open = true;
                SettingsOutcome::none()
            }
            SettingsEventInner::BackupFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.backup_path_draft = path.to_string_lossy().into_owned();
                }
                SettingsOutcome::none()
            }
            SettingsEventInner::ExportFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.backup_path_draft = path.to_string_lossy().into_owned();
                    return self.export_to_path(&path, router);
                }
                SettingsOutcome::none()
            }
            SettingsEventInner::ImportFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.backup_path_draft = path.to_string_lossy().into_owned();
                    return self.import_from_path(&path, router);
                }
                SettingsOutcome::none()
            }
            SettingsEventInner::ProfilePathPicked { kind, path } => {
                if let Some(p) = path {
                    return self.relocate_profile_path(kind, Some(p));
                }
                SettingsOutcome::none()
            }
            SettingsEventInner::ExportCompleted(res) => {
                self.finish_export(res);
                SettingsOutcome::none()
            }
            SettingsEventInner::ImportCompleted(res) => match res {
                Ok(boxed) => {
                    let (path, bundle) = *boxed;
                    self.import_bundle(&path, bundle, router)
                }
                Err(err) => {
                    self.status = Some(SettingsBackupStatus::Error(err));
                    SettingsOutcome::none()
                }
            },
            SettingsEventInner::Ui { msg, from_window } => {
                self.handle_ui_message(msg, from_window, router)
            }
        }
    }

    fn handle_ui_message(
        &mut self,
        msg: ShellSettingsMessage,
        from_window: bool,
        router: &mut ViewRouter,
    ) -> SettingsOutcome {
        match msg {
            ShellSettingsMessage::SelectSection(sec) => {
                self.pending_reset = None;
                if from_window {
                    self.window_section = sec;
                    SettingsOutcome::none()
                } else {
                    let mut out = SettingsOutcome::none();
                    out.select_tab_section = Some(sec);
                    out
                }
            }
            ShellSettingsMessage::CloseSettingsWindow => {
                self.is_window_open = false;
                self.pending_reset = None;
                let mut out = SettingsOutcome::none();
                out.close_window = self.window_id.take();
                out
            }
            ShellSettingsMessage::DismissSettingsStatus => {
                self.dismiss_status();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetGlobalTheme(theme_id) => self.set_global_theme(theme_id),
            ShellSettingsMessage::LoadPresetIntoGlobalCustom(preset_id) => {
                self.load_preset_into_global_custom(&preset_id)
            }
            ShellSettingsMessage::SetCustomColorField { field, value } => {
                self.set_custom_color(field, value)
            }
            ShellSettingsMessage::ToggleKeepSidebarGlobal(val) => {
                self.set_keep_sidebar_global(val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetImageScalingMode(mode) => {
                self.set_image_scaling_mode(mode);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetPluginThemeOverride { plugin_id, theme } => {
                self.set_plugin_theme_override(plugin_id, theme)
            }
            ShellSettingsMessage::LoadPresetIntoPluginCustom {
                plugin_id,
                preset_id,
            } => self.load_preset_into_plugin_custom(plugin_id, &preset_id),
            ShellSettingsMessage::SetPluginCustomColorField {
                plugin_id,
                field,
                value,
            } => self.set_plugin_custom_color(plugin_id, field, value),
            ShellSettingsMessage::FilterKeybindsChanged(q) => {
                self.set_keybind_filter_query(q);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetShellKeybind {
                action_name,
                raw_csv,
            } => {
                self.set_shell_keybind(action_name, raw_csv);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetShellKeybind(action_name) => {
                self.reset_shell_keybind(&action_name);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetAllShellKeybinds => {
                self.reset_all_shell_keybinds();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetStreamKeybind { action_id, raw_csv } => {
                self.set_stream_keybind(action_id, raw_csv);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetStreamKeybind(action_id) => {
                self.reset_stream_keybind(&action_id);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetAllStreamKeybinds => {
                self.reset_all_stream_keybinds();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetPluginKeybind {
                plugin_id,
                action_id,
                raw_csv,
            } => {
                self.set_plugin_keybind(plugin_id, action_id, raw_csv, router);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetPluginKeybind {
                plugin_id,
                action_id,
            } => {
                self.reset_plugin_keybind(&plugin_id, &action_id, router);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetAllPluginKeybinds(plugin_id) => {
                self.reset_all_plugin_keybinds(&plugin_id, router);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::RequestResetAllKeybindings => {
                self.request_reset(PendingSettingsReset::AllKeybindings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetFallbackBrowser(val) => {
                self.set_fallback_browser(val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearClosedHistory => {
                let mut out = SettingsOutcome::none();
                out.clear_closed_history = true;
                out
            }
            ShellSettingsMessage::TogglePluginEnabled { plugin_id, enabled } => {
                self.set_plugin_enabled(&plugin_id, enabled)
            }
            ShellSettingsMessage::MovePluginPriority { plugin_id, up } => {
                self.move_plugin_priority(&plugin_id, up, router);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BackupPathChanged(val) => {
                self.set_backup_path_draft(val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BrowseSettingsBackupFile => {
                let default_path = self.resolved_backup_path();
                match self.io.pick_backup_file(default_path) {
                    PickerAction::Immediate(Some(path)) => {
                        self.backup_path_draft = path.to_string_lossy().into_owned();
                        SettingsOutcome::none()
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Async(task) => SettingsOutcome::none().with_task(
                        task.map(|p| SettingsEvent(SettingsEventInner::BackupFilePicked(p))),
                    ),
                }
            }
            ShellSettingsMessage::OpenBackupFolder => {
                self.open_backup_folder();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetSettingsBackupPath => {
                self.reset_backup_path();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BrowseExportSettingsFile => {
                let default_path = self.resolved_backup_path();
                match self.io.pick_export_file(default_path) {
                    PickerAction::Immediate(Some(path)) => {
                        self.backup_path_draft = path.to_string_lossy().into_owned();
                        self.export_to_path(&path, router)
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Async(task) => SettingsOutcome::none().with_task(
                        task.map(|p| SettingsEvent(SettingsEventInner::ExportFilePicked(p))),
                    ),
                }
            }
            ShellSettingsMessage::BrowseImportSettingsFile => {
                let default_path = self.resolved_backup_path();
                match self.io.pick_import_file(default_path) {
                    PickerAction::Immediate(Some(path)) => {
                        self.backup_path_draft = path.to_string_lossy().into_owned();
                        self.import_from_path(&path, router)
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Async(task) => SettingsOutcome::none().with_task(
                        task.map(|p| SettingsEvent(SettingsEventInner::ImportFilePicked(p))),
                    ),
                }
            }
            ShellSettingsMessage::ExportAllSettings => self.export_to_draft_path(router),
            ShellSettingsMessage::ImportAllSettings => self.import_from_draft_path(router),
            ShellSettingsMessage::ProfileConfigDirChanged(val) => {
                self.set_profile_path_draft(ProfilePathKind::ConfigDir, val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveProfileConfigDir => {
                self.save_profile_path_draft(ProfilePathKind::ConfigDir)
            }
            ShellSettingsMessage::BrowseProfileConfigDir => {
                self.browse_profile_path(ProfilePathKind::ConfigDir)
            }
            ShellSettingsMessage::OpenProfileConfigFolder => {
                self.open_profile_folder(ProfilePathKind::ConfigDir);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetProfileConfigDir => {
                self.relocate_profile_path(ProfilePathKind::ConfigDir, None)
            }
            ShellSettingsMessage::ProfileDataDirChanged(val) => {
                self.set_profile_path_draft(ProfilePathKind::DataDir, val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveProfileDataDir => {
                self.save_profile_path_draft(ProfilePathKind::DataDir)
            }
            ShellSettingsMessage::BrowseProfileDataDir => {
                self.browse_profile_path(ProfilePathKind::DataDir)
            }
            ShellSettingsMessage::OpenProfileDataFolder => {
                self.open_profile_folder(ProfilePathKind::DataDir);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetProfileDataDir => {
                self.relocate_profile_path(ProfilePathKind::DataDir, None)
            }
            ShellSettingsMessage::ProfileSessionFileChanged(val) => {
                self.set_profile_path_draft(ProfilePathKind::SessionFile, val);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveProfileSessionFile => {
                self.save_profile_path_draft(ProfilePathKind::SessionFile)
            }
            ShellSettingsMessage::BrowseProfileSessionFile => {
                self.browse_profile_path(ProfilePathKind::SessionFile)
            }
            ShellSettingsMessage::OpenProfileSessionFolder => {
                self.open_profile_folder(ProfilePathKind::SessionFile);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetProfileSessionFile => {
                self.relocate_profile_path(ProfilePathKind::SessionFile, None)
            }
            ShellSettingsMessage::RequestResetPluginSettings {
                plugin_id,
                plugin_name,
            } => {
                self.request_reset(PendingSettingsReset::PluginSettings {
                    plugin_id,
                    plugin_name,
                });
                SettingsOutcome::none()
            }
            ShellSettingsMessage::RequestResetAllSettings => {
                self.request_reset(PendingSettingsReset::AllSettings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CancelPendingReset => {
                let _ = self.cancel_pending_reset();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ConfirmPendingReset => self.confirm_pending_reset(router),
        }
    }

    fn browse_profile_path(&mut self, kind: ProfilePathKind) -> SettingsOutcome {
        let raw = self.profile_path_draft(kind).trim();
        let start = if raw.is_empty() {
            match kind {
                ProfilePathKind::ConfigDir => self.profile.config_dir.clone(),
                ProfilePathKind::DataDir => self.profile.data_dir.clone(),
                ProfilePathKind::SessionFile => self.profile.session_file_path(),
            }
        } else {
            PathBuf::from(raw)
        };
        match self.io.pick_profile_path(kind, start) {
            PickerAction::Immediate(Some(path)) => self.relocate_profile_path(kind, Some(path)),
            PickerAction::Immediate(None) => SettingsOutcome::none(),
            PickerAction::Async(task) => SettingsOutcome::none().with_task(task.map(move |path| {
                SettingsEvent(SettingsEventInner::ProfilePathPicked { kind, path })
            })),
        }
    }

    /// Renders either the standalone `SettingsWindow` or an inline `bough://settings` `SettingsTab`.
    pub fn view<'a, M: Clone + 'static>(
        &'a self,
        surface: SettingsSurface<'a>,
        router: &'a ViewRouter,
        map_event: fn(SettingsEvent) -> M,
        map_plugin: fn(RouterMessage) -> M,
    ) -> Element<'a, M> {
        let (sec, surface_size, is_standalone_window) = match surface {
            SettingsSurface::Window => (
                self.window_section.as_str(),
                Size::new(
                    self.settings
                        .settings_window_width
                        .max(MIN_SETTINGS_WINDOW_WIDTH),
                    self.settings
                        .settings_window_height
                        .max(MIN_SETTINGS_WINDOW_HEIGHT),
                ),
                true,
            ),
            SettingsSurface::Tab {
                section,
                surface_size,
            } => (section, surface_size, false),
        };

        let p = self.global_palette();
        let detail_size = settings_detail_pane_size(surface_size);
        let summaries = router.settings_summaries(&self.settings, self.profile.is_standalone);
        let mut collisions = router.keybind_collisions(
            &self.compiled_keybinds,
            &self.settings,
            self.profile.is_standalone,
        );
        if !self.profile.is_standalone || !self.settings.stream_keybinds.is_empty() {
            collisions.extend(
                self.compiled_stream_keybinds
                    .detect_shell_collisions(UNIFIED_FEED_KEYBIND_SCOPE, &self.compiled_keybinds),
            );
        }
        let active_plugin = router.active_plugin_for_settings_section(
            sec,
            &self.settings,
            self.profile.is_standalone,
        );
        let custom_body = router
            .view_plugin_settings_section(
                sec,
                detail_size,
                p,
                &self.settings,
                self.profile.is_standalone,
            )
            .map(|el| capture_focused_keyboard(el.map(map_plugin).boxed()));
        let backup_ui = SettingsBackupUiState {
            backup_path: &self.backup_path_draft,
            status: self.status.as_ref(),
            is_standalone_window,
        };
        let settings_ctx = SettingsViewContext {
            active_section: sec,
            surface_size,
            is_standalone: self.profile.is_standalone,
            active_plugin,
            pending_reset: self.pending_reset.as_ref(),
            settings_status: self.status.as_ref(),
            profile: &self.profile,
            shell_settings: &self.settings,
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
            move |smsg| map_event(SettingsEvent::ui(smsg, is_standalone_window)),
            &p,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{PluginRouteMeta, PluginSnapshot, PluginStateRef, PluginViewContext, ViewPlugin};
    use bough_core::{NavAction, PluginKeybindSpec, TabId, TestSandbox};
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
    struct MockPluginSettings {
        pub font_size: u16,
        pub tag: String,
    }

    #[derive(Debug, Default)]
    struct MockPlugin {
        settings: MockPluginSettings,
    }

    impl ViewPlugin for MockPlugin {
        type Route = String;
        type Settings = MockPluginSettings;
        type Message = ();
        type TabState = ();

        fn id(&self) -> &'static str {
            "mock"
        }

        fn name(&self) -> &'static str {
            "Mock Plugin"
        }

        fn settings(&self) -> Self::Settings {
            self.settings.clone()
        }

        fn export_settings(&self) -> Self::Settings {
            self.settings.clone()
        }

        fn apply_settings(
            &mut self,
            settings: Self::Settings,
            _tabs: &mut bough_core::PluginTabStore<Self::TabState>,
        ) {
            self.settings = settings;
        }

        fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
            vec![
                PluginKeybindSpec {
                    action_id: "refresh".to_string(),
                    label: "Refresh".to_string(),
                    category: Some("General".to_string()),
                    default_sequences: vec!["r".to_string()],
                    allow_while_input_focused: false,
                },
                PluginKeybindSpec {
                    action_id: "bookmark".to_string(),
                    label: "Bookmark".to_string(),
                    category: Some("General".to_string()),
                    default_sequences: vec!["b".to_string()],
                    allow_while_input_focused: false,
                },
            ]
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("mock://{route}")),
                default_title: route.clone(),
                icon: "🧪".to_string(),
                display_type: "Mock".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
            let rest = input.strip_prefix("mock://")?;
            Some((
                NavAction::FocusOrOpen {
                    route: rest.to_string(),
                    title: rest.to_string(),
                    focus: true,
                },
                Task::none(),
            ))
        }

        fn update(
            &mut self,
            _ctx: PluginUpdateContext,
            _state: PluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> PluginOutcome<Self::Route, Self::Message> {
            PluginOutcome::none()
        }

        fn view<'a>(
            &'a self,
            _tab_id: TabId,
            route: &Self::Route,
            _snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
            _ctx: PluginViewContext<'a>,
        ) -> Element<'a, Self::Message> {
            iced::widget::text(route.clone()).boxed()
        }
    }

    #[test]
    fn test_in_memory_theme_switching_custom_seeding_malformed_hex_and_cached_palettes() {
        let mut ctrl = SettingsController::in_memory();
        assert_eq!(ctrl.theme, "dark");
        assert_eq!(ctrl.global_palette(), resolve_palette("dark", None));

        // Switch preset -> updates cached global palette
        let out = ctrl.set_global_theme("nord");
        assert_eq!(out.rebind_plugins, Some(false));
        let nord_pal = resolve_palette("nord", None);
        assert_eq!(ctrl.global_palette(), nord_pal);
        assert_eq!(ctrl.content_palette(Some("mock")), nord_pal);

        // Switching to "custom" seeds custom_colors from previously active Nord palette
        let _ = ctrl.set_global_theme("custom");
        assert_eq!(ctrl.theme, "custom");
        assert_eq!(
            ctrl.custom_colors,
            Some(CustomColors::from_palette(&nord_pal))
        );
        assert_eq!(ctrl.global_palette(), nord_pal);

        // Malformed hex retains raw draft without corrupting active palette or custom_colors
        let prev_accent = ctrl.global_palette().accent;
        let out_bad = ctrl.set_custom_color("accent", "#zzzzzz");
        assert_eq!(out_bad.rebind_plugins, None);
        assert_eq!(ctrl.global_color_draft("accent"), Some("#zzzzzz"));
        assert_eq!(ctrl.global_palette().accent, prev_accent);

        // Valid hex normalizes, promotes theme to custom, and updates cached palette immediately
        let out_good = ctrl.set_custom_color("accent", "#ff5500");
        assert_eq!(out_good.rebind_plugins, Some(false));
        assert_eq!(
            ctrl.custom_colors.as_ref().map(|c| c.accent.as_str()),
            Some("#ff5500")
        );
        assert_ne!(ctrl.global_palette().accent, prev_accent);

        // Plugin theme override + keep_sidebar_global_theme
        let _ = ctrl.set_plugin_theme_override("mock", Some("solarized_light".to_string()));
        let sol_pal = resolve_palette("solarized_light", None);
        assert_eq!(ctrl.content_palette(Some("mock")), sol_pal);
        assert_eq!(ctrl.sidebar_palette(Some("mock")), sol_pal);

        ctrl.set_keep_sidebar_global(true);
        assert_eq!(ctrl.content_palette(Some("mock")), sol_pal);
        assert_eq!(ctrl.sidebar_palette(Some("mock")), ctrl.global_palette());
    }

    #[test]
    fn test_in_memory_keybind_editing_malformed_draft_conflict_stripping_and_reset() {
        let mut ctrl = SettingsController::in_memory();
        let mut router = ViewRouter::new().with_plugin(MockPlugin::default());

        // Malformed CSV retains raw draft and leaves shell_keybinds untouched
        ctrl.set_shell_keybind("new_tab", "Ctrl+NotARealKey!!!");
        assert_eq!(
            ctrl.shell_keybind_draft("new_tab"),
            Some("Ctrl+NotARealKey!!!")
        );
        assert!(!ctrl.shell_keybinds.contains_key("new_tab"));

        // Assign Ctrl+B to new_tab and then re-assign Ctrl+B to open_search -> conflict stripped
        ctrl.set_shell_keybind("new_tab", "Ctrl+B");
        assert_eq!(
            ctrl.shell_keybinds.get("new_tab"),
            Some(&vec!["Ctrl+B".to_string()])
        );
        ctrl.set_shell_keybind("open_search", "Ctrl+B");
        assert_eq!(
            ctrl.shell_keybinds.get("open_search"),
            Some(&vec!["Ctrl+B".to_string()])
        );
        assert_eq!(ctrl.shell_keybinds.get("new_tab"), Some(&Vec::new()));
        // Stale draft on displaced sibling action is cleared automatically
        assert_eq!(ctrl.shell_keybind_draft("new_tab"), None);

        // Plugin keybind conflict stripping ("r" moved from refresh to bookmark)
        ctrl.set_plugin_keybind("mock", "bookmark", "r", &mut router);
        assert_eq!(
            ctrl.plugin_keybinds
                .get("mock")
                .and_then(|m| m.get("bookmark")),
            Some(&vec!["r".to_string()])
        );
        assert_eq!(
            ctrl.plugin_keybinds
                .get("mock")
                .and_then(|m| m.get("refresh")),
            Some(&Vec::new())
        );

        // reset_all_keybinds clears shell, stream, & plugin overrides and drafts
        ctrl.set_stream_keybind("stream_next", "d");
        assert_eq!(
            ctrl.stream_keybinds.get("stream_next"),
            Some(&vec!["d".to_string()])
        );
        ctrl.reset_all_keybinds(&mut router);
        assert!(ctrl.shell_keybinds.is_empty());
        assert!(ctrl.stream_keybinds.is_empty());
        assert!(ctrl.plugin_keybinds.is_empty());
        assert_eq!(ctrl.shell_keybind_draft("open_search"), None);
        assert_eq!(ctrl.stream_keybind_draft("stream_next"), None);
        assert_eq!(ctrl.plugin_keybind_draft("mock", "bookmark"), None);
    }

    #[test]
    fn test_stream_keybinds_customization_conflict_stripping_persistence_and_reset() {
        let mut ctrl = SettingsController::in_memory();
        let mut seq = KeySequenceState::default();

        // Malformed CSV retains raw draft without mutating stream_keybinds
        ctrl.set_stream_keybind("stream_next", "Ctrl+NotARealKey!!!");
        assert_eq!(
            ctrl.stream_keybind_draft("stream_next"),
            Some("Ctrl+NotARealKey!!!")
        );
        assert!(!ctrl.stream_keybinds.contains_key("stream_next"));

        // Rebind stream_next -> "d", then rebind stream_prev -> "d" (strips "d" from stream_next)
        ctrl.set_stream_keybind("stream_next", "d");
        assert_eq!(
            ctrl.compiled_stream_keybinds().match_input(
                "__unified_feed__",
                &KeyPressInput::char("d", DomainKeyCode::KeyD),
                false,
                &mut seq,
            ),
            SequenceMatchOutcome::Matched("stream_next".to_string())
        );

        ctrl.set_stream_keybind("stream_prev", "d");
        assert_eq!(ctrl.stream_keybinds.get("stream_next"), Some(&Vec::new()));
        assert_eq!(
            ctrl.stream_keybinds.get("stream_prev"),
            Some(&vec!["d".to_string()])
        );

        // Reload from persisted shell.json preserves stream_keybinds & compiled_stream_keybinds
        let reloaded = ctrl.reload_from_io();
        assert_eq!(
            reloaded.stream_keybinds.get("stream_prev"),
            Some(&vec!["d".to_string()])
        );
        assert_eq!(
            reloaded.compiled_stream_keybinds().match_input(
                "__unified_feed__",
                &KeyPressInput::char("d", DomainKeyCode::KeyD),
                false,
                &mut seq,
            ),
            SequenceMatchOutcome::Matched("stream_prev".to_string())
        );

        // Individual & section reset restore defaults
        ctrl.reset_stream_keybind("stream_prev");
        assert!(!ctrl.stream_keybinds.contains_key("stream_prev"));
        ctrl.reset_all_stream_keybinds();
        assert!(ctrl.stream_keybinds.is_empty());
        assert_eq!(
            ctrl.compiled_stream_keybinds().match_input(
                "__unified_feed__",
                &KeyPressInput::char("j", DomainKeyCode::KeyJ),
                false,
                &mut seq,
            ),
            SequenceMatchOutcome::Matched("stream_next".to_string())
        );
    }

    #[test]
    fn test_unified_pending_reset_confirmation_and_escape_cancellation() {
        let mut ctrl = SettingsController::in_memory();
        let mut router = ViewRouter::new().with_plugin(MockPlugin {
            settings: MockPluginSettings {
                font_size: 22,
                tag: "edited".to_string(),
            },
        });
        let _ = ctrl.set_global_theme("dracula");

        assert_eq!(ctrl.pending_reset(), None);
        assert!(!ctrl.cancel_pending_reset());

        // Request reset -> Escape cancels without resetting
        ctrl.request_reset(PendingSettingsReset::AllSettings);
        assert_eq!(ctrl.pending_reset(), Some(&PendingSettingsReset::AllSettings));
        assert!(ctrl.cancel_pending_reset());
        assert_eq!(ctrl.pending_reset(), None);
        assert_eq!(ctrl.theme, "dracula");

        // Request plugin reset -> confirm resets only that plugin
        let _ = ctrl.set_plugin_theme_override("mock", Some("nord".to_string()));
        ctrl.request_reset(PendingSettingsReset::PluginSettings {
            plugin_id: "mock".to_string(),
            plugin_name: "Mock Plugin".to_string(),
        });
        let out = ctrl.confirm_pending_reset(&mut router);
        assert!(out.activate_current_tab);
        assert_eq!(ctrl.pending_reset(), None);
        assert!(!ctrl.plugin_themes.contains_key("mock"));
        assert_eq!(
            router.plugin::<MockPlugin>("mock").map(|p| p.settings.font_size),
            Some(0)
        );
        assert_eq!(ctrl.theme, "dracula");

        // Request all settings reset -> confirm restores factory defaults
        ctrl.request_reset(PendingSettingsReset::AllSettings);
        let out_all = ctrl.confirm_pending_reset(&mut router);
        assert!(out_all.activate_current_tab);
        assert!(out_all.save_session);
        assert_eq!(ctrl.theme, "dark");
        assert_eq!(ctrl.pending_reset(), None);
    }

    #[test]
    fn test_profile_path_relocation_dual_writes_bootstrap_and_reloads_cleanly() {
        let sandbox = TestSandbox::new("settings-ctrl-relocate");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let default_bootstrap = ctrl.profile().bootstrap_shell_settings_path();

        let reloc_cfg = sandbox.path().join("relocated-cfg");
        let reloc_data = sandbox.path().join("relocated-data");
        let reloc_sess = sandbox.path().join("sessions").join("custom.json");

        let out_cfg =
            ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, Some(reloc_cfg.clone()));
        assert_eq!(out_cfg.rebind_plugins, Some(true));
        assert_eq!(ctrl.profile().config_dir, reloc_cfg);

        let out_data =
            ctrl.relocate_profile_path(ProfilePathKind::DataDir, Some(reloc_data.clone()));
        assert_eq!(out_data.rebind_plugins, Some(true));
        assert!(out_data.save_session);

        let out_sess =
            ctrl.relocate_profile_path(ProfilePathKind::SessionFile, Some(reloc_sess.clone()));
        assert!(out_sess.save_session);

        let _ = ctrl.set_global_theme("gruvbox_dark");

        // Both relocated shell.json and default bootstrap shell.json exist on disk
        assert!(reloc_cfg.join("shell.json").is_file());
        assert!(default_bootstrap.is_file());

        // Rebootstrapping a fresh SettingsController from the original sandbox root recovers all overrides!
        let reloaded = SettingsController::sandboxed(sandbox.path());
        assert_eq!(reloaded.profile().config_dir, reloc_cfg);
        assert_eq!(reloaded.profile().data_dir, reloc_data);
        assert_eq!(reloaded.profile().session_file_path(), reloc_sess);
        assert_eq!(reloaded.theme, "gruvbox_dark");
    }

    #[test]
    fn test_portable_settings_bundle_export_import_preserves_local_path_overrides() {
        let mut src_ctrl = SettingsController::in_memory();
        let src_router = ViewRouter::new().with_plugin(MockPlugin {
            settings: MockPluginSettings {
                font_size: 18,
                tag: "portable".to_string(),
            },
        });
        let _ = src_ctrl.relocate_profile_path(
            ProfilePathKind::DataDir,
            Some(PathBuf::from("/machine-a/data")),
        );
        let _ = src_ctrl.set_global_theme("tokyo_night");
        src_ctrl.set_fallback_browser("firefox --new-tab %u");

        let bundle_path = PathBuf::from("/bough-in-memory/exported-bundle.json");
        let _ = src_ctrl.export_to_path(&bundle_path, &src_router);
        let raw_json = src_ctrl
            .virtual_file(&bundle_path)
            .expect("virtual bundle written");
        let exported = SettingsBundle::from_json_str(&raw_json).expect("valid bundle");
        assert_eq!(exported.shell.custom_data_dir, None);

        // Import onto machine B which has its own local custom_data_dir
        let mut dst_ctrl = SettingsController::in_memory();
        let mut dst_router = ViewRouter::new().with_plugin(MockPlugin::default());
        let machine_b_data = PathBuf::from("/machine-b/local-data");
        let _ = dst_ctrl
            .relocate_profile_path(ProfilePathKind::DataDir, Some(machine_b_data.clone()));

        let out = dst_ctrl.import_bundle(&bundle_path, exported, &mut dst_router);
        assert_eq!(out.rebind_plugins, Some(true));
        assert!(out.activate_current_tab);
        assert_eq!(dst_ctrl.theme, "tokyo_night");
        assert_eq!(
            dst_ctrl.fallback_browser_command.as_deref(),
            Some("firefox --new-tab %u")
        );
        assert_eq!(dst_ctrl.profile().data_dir, machine_b_data);
        assert_eq!(
            dst_router.plugin::<MockPlugin>("mock").map(|p| &p.settings),
            Some(&MockPluginSettings {
                font_size: 18,
                tag: "portable".to_string(),
            })
        );
    }
}
