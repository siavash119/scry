use std::collections::HashMap;
use std::future::Future;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use bough_core::{
    CompiledKeybinds, CompiledPluginKeybinds, CustomColors, DockablePanelPrefs, ImageScalingMode,
    KeyPressInput, KeySequenceState, MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH,
    PluginKeybindSpec, PluginThemeOverride, SequenceMatchOutcome, SettingsBundle, ShellCommand,
    ShellSettings, ThemePreset, assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive,
    default_stream_keybind_specs, parse_keybind_sequence_csv, resolve_theme_colors,
};

use crate::profile::{ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking};
use crate::route::SettingsStatus;

pub const UNIFIED_FEED_KEYBIND_SCOPE: &str = "__unified_feed__";

/// Which profile storage location is being inspected or relocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePathKind {
    ConfigDir,
    DataDir,
    SessionFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ColorDraftKey {
    Global(String),
    Plugin { plugin_id: String, field: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum KeybindDraftKey {
    Shell(String),
    Stream(String),
    Plugin {
        plugin_id: String,
        action_id: String,
    },
}

/// Summary of a registered plugin's metadata, settings sections, and keybind specs.
#[derive(Debug, Clone)]
pub struct PluginSettingsSummary {
    pub plugin_id: String,
    pub plugin_name: String,
    pub description: String,
    pub enabled: bool,
    pub sections: Vec<(String, String)>,
    pub keybind_specs: Vec<PluginKeybindSpec>,
}

/// Typed status outcome for Settings operations (alias of [`SettingsStatus`]).
pub type SettingsBackupStatus = SettingsStatus;

/// Active two-step confirmation target in `SettingsWindow` or `SettingsTab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingSettingsReset {
    AllSettings,
    PluginSettings {
        plugin_id: String,
        plugin_name: String,
    },
    AllKeybindings,
}

/// Shared copy and pre-computed stepper bounds/dirty flags for the Appearance `"Display & Typography"` card.
pub const DISPLAY_TYPOGRAPHY_CARD_TITLE: &str = "Display & Typography";
pub const DISPLAY_TYPOGRAPHY_CARD_SUBTITLE: &str =
    "Configure application-wide DPI zoom alongside specific base point sizes for UI chrome and sidebar tabs.";
pub const UI_SCALE_ROW_LABEL: &str = "UI & Font Scale";
pub const UI_SCALE_ROW_DESC: &str = "Scales the entire application in 0.1x steps (0.5x – 2.5x).";
pub const UI_FONT_ROW_LABEL: &str = "UI Chrome Font Size";
pub const UI_FONT_ROW_DESC: &str =
    "Base point size (9pt – 24pt, default 13pt) for general shell UI text, buttons, and menus.";
pub const TAB_FONT_ROW_LABEL: &str = "Sidebar Tab Font Size";
pub const TAB_FONT_ROW_DESC: &str =
    "Base point size (9pt – 22pt, default 12pt) for Tree Style Tab titles and sidebar chrome.";

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayTypographyViewModel {
    pub ui_scale: f32,
    pub can_dec_scale: bool,
    pub can_inc_scale: bool,
    pub is_scale_modified: bool,
    pub scale_pill_label: String,
    pub ui_font_pt: u16,
    pub can_dec_ui_pt: bool,
    pub can_inc_ui_pt: bool,
    pub is_ui_pt_modified: bool,
    pub ui_font_pill_label: String,
    pub tab_font_pt: u16,
    pub can_dec_tab_pt: bool,
    pub can_inc_tab_pt: bool,
    pub is_tab_pt_modified: bool,
    pub tab_font_pill_label: String,
    pub any_modified: bool,
}

impl DisplayTypographyViewModel {
    pub fn from_settings(shell_settings: &bough_core::ShellSettings) -> Self {
        let ui_scale = bough_core::normalize_ui_scale(shell_settings.ui_scale);
        let can_dec_scale = ui_scale > bough_core::MIN_UI_SCALE + 0.01;
        let can_inc_scale = ui_scale < bough_core::MAX_UI_SCALE - 0.01;
        let is_scale_modified = (ui_scale - bough_core::DEFAULT_UI_SCALE).abs() > 0.01;

        let ui_font_pt = bough_core::normalize_ui_font_size(shell_settings.ui_font_size);
        let can_dec_ui_pt = ui_font_pt > bough_core::MIN_UI_FONT_SIZE_PT;
        let can_inc_ui_pt = ui_font_pt < bough_core::MAX_UI_FONT_SIZE_PT;
        let is_ui_pt_modified = ui_font_pt != bough_core::DEFAULT_UI_FONT_SIZE_PT;

        let tab_font_pt = bough_core::normalize_tab_font_size(shell_settings.tab_font_size);
        let can_dec_tab_pt = tab_font_pt > bough_core::MIN_TAB_FONT_SIZE_PT;
        let can_inc_tab_pt = tab_font_pt < bough_core::MAX_TAB_FONT_SIZE_PT;
        let is_tab_pt_modified = tab_font_pt != bough_core::DEFAULT_TAB_FONT_SIZE_PT;

        Self {
            ui_scale,
            can_dec_scale,
            can_inc_scale,
            is_scale_modified,
            scale_pill_label: format!("{ui_scale:.1}x ({:.0}%)", ui_scale * 100.0),
            ui_font_pt,
            can_dec_ui_pt,
            can_inc_ui_pt,
            is_ui_pt_modified,
            ui_font_pill_label: format!("{ui_font_pt}pt"),
            tab_font_pt,
            can_dec_tab_pt,
            can_inc_tab_pt,
            is_tab_pt_modified,
            tab_font_pill_label: format!("{tab_font_pt}pt"),
            any_modified: is_scale_modified || is_ui_pt_modified || is_tab_pt_modified,
        }
    }
}

/// Returns the ordered list of left-rail section identifiers for keyboard section cycling.
pub fn ordered_settings_sections(
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
) -> Vec<String> {
    let mut out = vec![
        "appearance".to_string(),
        "keybindings".to_string(),
        "privacy".to_string(),
    ];
    if !is_standalone {
        out.push("plugins".to_string());
    }
    out.push("backup".to_string());
    for plug in plugins {
        if !plug.enabled || plug.sections.is_empty() {
            continue;
        }
        for (sec_id, _) in &plug.sections {
            out.push(format!("{}:{}", plug.plugin_id, sec_id));
        }
    }
    out
}

/// Toolkit-independent messages emitted by `SettingsWindow` / `SettingsTab` controls.
#[derive(Debug, Clone)]
pub enum ShellSettingsMessage {
    SelectSection(String),
    CloseSettingsWindow,
    DismissSettingsStatus,
    IncreaseUiScale,
    DecreaseUiScale,
    ResetUiScale,
    IncreaseUiFontSize,
    DecreaseUiFontSize,
    ResetUiFontSize,
    IncreaseTabFontSize,
    DecreaseTabFontSize,
    ResetTabFontSize,
    ResetDisplayAndTypography,
    SetGlobalTheme(String),
    LoadPresetIntoGlobalCustom(String),
    SetCustomColorField {
        field: String,
        value: String,
    },
    ToggleKeepSidebarGlobal(bool),
    SetImageScalingMode(ImageScalingMode),
    ToggleSmoothWheelScrolling(bool),
    ToggleSmoothKeyboardScrolling(bool),
    ResetSmoothScrolling,
    SetPluginThemeOverride {
        plugin_id: String,
        theme: Option<String>,
    },
    LoadPresetIntoPluginCustom {
        plugin_id: String,
        preset_id: String,
    },
    SetPluginCustomColorField {
        plugin_id: String,
        field: String,
        value: String,
    },
    FilterKeybindsChanged(String),
    SetShellKeybind {
        action_name: String,
        raw_csv: String,
    },
    ResetShellKeybind(String),
    ResetAllShellKeybinds,
    SetStreamKeybind {
        action_id: String,
        raw_csv: String,
    },
    ResetStreamKeybind(String),
    ResetAllStreamKeybinds,
    SetPluginKeybind {
        plugin_id: String,
        action_id: String,
        raw_csv: String,
    },
    ResetPluginKeybind {
        plugin_id: String,
        action_id: String,
    },
    ResetAllPluginKeybinds(String),
    RequestResetAllKeybindings,
    SetFallbackBrowser(String),
    ClearClosedHistory,
    TogglePluginEnabled {
        plugin_id: String,
        enabled: bool,
    },
    MovePluginPriority {
        plugin_id: String,
        up: bool,
    },
    BackupPathChanged(String),
    BrowseSettingsBackupFile,
    OpenBackupFolder,
    ResetSettingsBackupPath,
    BrowseExportSettingsFile,
    BrowseImportSettingsFile,
    ExportAllSettings,
    ImportAllSettings,
    ProfileConfigDirChanged(String),
    SaveProfileConfigDir,
    BrowseProfileConfigDir,
    OpenProfileConfigFolder,
    ResetProfileConfigDir,
    ProfileDataDirChanged(String),
    SaveProfileDataDir,
    BrowseProfileDataDir,
    OpenProfileDataFolder,
    ResetProfileDataDir,
    ProfileSessionFileChanged(String),
    SaveProfileSessionFile,
    BrowseProfileSessionFile,
    OpenProfileSessionFolder,
    ResetProfileSessionFile,
    RequestResetPluginSettings {
        plugin_id: String,
        plugin_name: String,
    },
    RequestResetAllSettings,
    CancelPendingReset,
    ConfirmPendingReset,
}

/// Toolkit-free native file/folder dialog request emitted by [`SettingsController`] when running
/// against a non-sandboxed OS filesystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsPickerKind {
    BackupFile { default_path: PathBuf },
    ExportFile { default_path: PathBuf },
    ImportFile { default_path: PathBuf },
    ProfilePath {
        kind: ProfilePathKind,
        start: PathBuf,
    },
}

/// Boxed asynchronous completion future returned by [`SettingsController`] background I/O.
pub type SettingsAsyncFuture = Pin<Box<dyn Future<Output = SettingsEvent> + Send + 'static>>;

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
    pub fn ui(msg: ShellSettingsMessage, from_window: bool) -> Self {
        Self(SettingsEventInner::Ui { msg, from_window })
    }

    pub fn backup_file_picked(path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::BackupFilePicked(path))
    }

    pub fn export_file_picked(path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::ExportFilePicked(path))
    }

    pub fn import_file_picked(path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::ImportFilePicked(path))
    }

    pub fn profile_path_picked(kind: ProfilePathKind, path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::ProfilePathPicked { kind, path })
    }
}

/// Toolkit-free shell-coordination outcome returned by [`SettingsController`] state transitions.
#[must_use]
pub struct SettingsOutcome {
    pub async_task: Option<SettingsAsyncFuture>,
    pub picker_request: Option<SettingsPickerKind>,
    pub close_window: bool,
    pub select_tab_section: Option<String>,
    pub clear_closed_history: bool,
    pub rebind_plugins: Option<bool>,
    pub activate_current_tab: bool,
    pub save_session: bool,
}

impl std::fmt::Debug for SettingsOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsOutcome")
            .field("has_async_task", &self.async_task.is_some())
            .field("picker_request", &self.picker_request)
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
            async_task: None,
            picker_request: None,
            close_window: false,
            select_tab_section: None,
            clear_closed_history: false,
            rebind_plugins: None,
            activate_current_tab: false,
            save_session: false,
        }
    }

    pub fn with_async_task(mut self, task: SettingsAsyncFuture) -> Self {
        self.async_task = Some(task);
        self
    }

    pub fn with_picker_request(mut self, req: SettingsPickerKind) -> Self {
        self.picker_request = Some(req);
        self
    }

    pub fn with_rebind(mut self, persist_settings: bool) -> Self {
        self.rebind_plugins = Some(persist_settings);
        self
    }
}

/// Toolkit-independent host abstraction allowing [`SettingsController`] to coordinate plugin
/// keybindings, settings summaries, JSON export/import, and factory resets across any router.
pub trait SettingsPluginHost {
    fn registered_ids(&self) -> Vec<&str>;
    fn settings_summaries(
        &self,
        settings: &ShellSettings,
        is_standalone: bool,
    ) -> Vec<PluginSettingsSummary>;
    fn plugin_keybind_specs(&self, plugin_id: &str) -> Vec<PluginKeybindSpec>;
    fn recompile_plugin_keybinds(&mut self, settings: &ShellSettings);
    fn export_all_plugin_settings(&self) -> HashMap<String, serde_json::Value>;
    fn import_all_plugin_settings_with_writer(
        &mut self,
        plugins: &HashMap<String, serde_json::Value>,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> Result<usize, String>;
    fn save_plugin_settings_with_writer(
        &self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    );
    fn reset_plugin_settings_with_writer(
        &mut self,
        plugin_id: &str,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    ) -> bool;
    fn reset_all_plugin_settings_with_writer(
        &mut self,
        profile: &ShellProfile,
        settings: &ShellSettings,
        write_fn: &mut dyn FnMut(&Path, &str),
    );
    fn plugin_cookie_store(&self, _plugin_id: &str) -> Option<crate::cookies::SharedCookieStore> {
        None
    }
    fn plugin_cookie_domains(&self, _plugin_id: &str) -> Vec<bough_core::CookieDomainSpec> {
        Vec::new()
    }
    fn notify_plugin_cookies_updated(&mut self, _plugin_id: &str) {}
    #[allow(clippy::type_complexity)]
    fn enabled_plugin_cookie_targets(
        &self,
        _settings: &ShellSettings,
        _is_standalone: bool,
    ) -> Vec<(
        String,
        String,
        crate::cookies::SharedCookieStore,
        Vec<bough_core::CookieDomainSpec>,
    )> {
        Vec::new()
    }
}

enum SettingsIoFuture<T> {
    Immediate(Result<T, String>),
    Async(Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'static>>),
}

enum PickerAction {
    Immediate(Option<PathBuf>),
    Request(SettingsPickerKind),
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
        SettingsIoFuture::Async(Box::pin(async move {
            tokio::task::spawn_blocking(move || bundle.save_to(&path).map(|()| path))
                .await
                .unwrap_or_else(|e| Err(format!("Background export failed: {e}")))
        }))
    }

    fn import_bundle(&self, path: PathBuf) -> SettingsIoFuture<(PathBuf, SettingsBundle)> {
        SettingsIoFuture::Async(Box::pin(async move {
            tokio::task::spawn_blocking(move || SettingsBundle::load_from(&path).map(|b| (path, b)))
                .await
                .unwrap_or_else(|e| Err(format!("Background import failed: {e}")))
        }))
    }

    fn pick_backup_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::BackupFile { default_path })
    }

    fn pick_export_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::ExportFile { default_path })
    }

    fn pick_import_file(&self, default_path: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::ImportFile { default_path })
    }

    fn pick_profile_path(&self, kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::ProfilePath { kind, start })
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

/// Toolkit-independent module owning [`ShellProfile`], [`ShellSettings`], compiled shell and
/// stream keybindings, pre-cached semantic [`CustomColors`], singleton `SettingsWindow` open/section
/// state, typed input drafts, confirmation choreography, and profile/bundle persistence.
#[derive(Debug, Clone)]
pub struct SettingsController {
    profile: ShellProfile,
    settings: ShellSettings,
    compiled_keybinds: CompiledKeybinds<ShellCommand>,
    compiled_stream_keybinds: CompiledPluginKeybinds,
    key_seq_state: KeySequenceState,
    cached_global_colors: CustomColors,
    cached_plugin_colors: HashMap<String, CustomColors>,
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
    color_revision: u64,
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
    /// `custom_config_dir/shell.json` overrides, compiling shell keybindings, and pre-caching semantic colors.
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
        let cached_global_colors =
            resolve_theme_colors(&settings.theme, settings.custom_colors.as_ref());
        let mut cached_plugin_colors = HashMap::new();
        for (pid, ov) in &settings.plugin_themes {
            cached_plugin_colors.insert(
                pid.clone(),
                resolve_theme_colors(&ov.theme, ov.custom_colors.as_ref()),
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
            cached_global_colors,
            cached_plugin_colors,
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
            color_revision: 1,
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

    fn refresh_cached_colors(&mut self) {
        self.cached_global_colors = resolve_theme_colors(
            &self.settings.theme,
            self.settings.custom_colors.as_ref(),
        );
        self.cached_plugin_colors.clear();
        for (pid, ov) in &self.settings.plugin_themes {
            self.cached_plugin_colors.insert(
                pid.clone(),
                resolve_theme_colors(&ov.theme, ov.custom_colors.as_ref()),
            );
        }
        self.color_revision = self.color_revision.wrapping_add(1);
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

    // --- Read Accessors ---

    pub fn profile(&self) -> &ShellProfile {
        &self.profile
    }

    pub fn shell_settings(&self) -> &ShellSettings {
        &self.settings
    }

    pub fn color_revision(&self) -> u64 {
        self.color_revision
    }

    pub fn global_colors(&self) -> &CustomColors {
        &self.cached_global_colors
    }

    pub fn plugin_colors_map(&self) -> &HashMap<String, CustomColors> {
        &self.cached_plugin_colors
    }

    pub fn content_colors(&self, plugin_id: Option<&str>) -> &CustomColors {
        plugin_id
            .and_then(|pid| self.cached_plugin_colors.get(pid))
            .unwrap_or(&self.cached_global_colors)
    }

    pub fn sidebar_colors(&self, plugin_id: Option<&str>) -> &CustomColors {
        if self.settings.keep_sidebar_global_theme {
            &self.cached_global_colors
        } else {
            self.content_colors(plugin_id)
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

    pub fn custom_color_drafts(&self) -> &HashMap<ColorDraftKey, String> {
        &self.custom_color_drafts
    }

    pub fn keybind_drafts(&self) -> &HashMap<KeybindDraftKey, String> {
        &self.keybind_drafts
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

    pub fn write_file_via_io(&self, path: &Path, content: &str) {
        self.io.write_text_file(path, content);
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

    pub fn read_plugin_settings_json(&self, plugin_id: &str) -> Option<serde_json::Value> {
        let ctx = self.profile.plugin_context_for(plugin_id, &self.settings);
        let raw = self.io.read_text_file(&ctx.config_file)?;
        serde_json::from_str(&raw).ok()
    }

    pub fn write_plugin_settings_json(&self, plugin_id: &str, value: &serde_json::Value) {
        let ctx = self.profile.plugin_context_for(plugin_id, &self.settings);
        if let Ok(json) = serde_json::to_string_pretty(value) {
            self.io.write_text_file(&ctx.config_file, &json);
        }
    }

    pub fn save_plugin_settings(&self, plugin_id: &str, host: &impl SettingsPluginHost) {
        let mut writer = |path: &Path, json: &str| self.io.write_text_file(path, json);
        host.save_plugin_settings_with_writer(
            plugin_id,
            &self.profile,
            &self.settings,
            &mut writer,
        );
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

    // --- Singleton SettingsWindow Logical State ---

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

    pub fn mark_window_open(&mut self, section: Option<&str>) {
        if let Some(sec) = section.map(str::trim).filter(|s| !s.is_empty()) {
            self.window_section = sec.to_string();
        }
        self.pending_reset = None;
        self.is_window_open = true;
    }

    pub fn mark_window_closed(&mut self) {
        self.is_window_open = false;
        self.pending_reset = None;
    }

    pub fn on_settings_window_resized(&mut self, width: f32, height: f32) {
        self.settings.settings_window_width = width.max(MIN_SETTINGS_WINDOW_WIDTH);
        self.settings.settings_window_height = height.max(MIN_SETTINGS_WINDOW_HEIGHT);
        self.persist_shell_settings();
    }

    pub fn cycle_window_section(&mut self, forward: bool, host: &impl SettingsPluginHost) {
        let summaries = host.settings_summaries(&self.settings, self.profile.is_standalone);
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

    // --- Chrome & Programmatic Settings Mutations ---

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

    pub fn move_plugin_priority(
        &mut self,
        plugin_id: &str,
        up: bool,
        host: &impl SettingsPluginHost,
    ) {
        let reg_ids = host.registered_ids();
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

    pub fn confirm_pending_reset(&mut self, host: &mut impl SettingsPluginHost) -> SettingsOutcome {
        match self.pending_reset.clone() {
            Some(PendingSettingsReset::AllSettings) => self.reset_all(host),
            Some(PendingSettingsReset::PluginSettings {
                plugin_id,
                plugin_name,
            }) => self.reset_plugin(&plugin_id, &plugin_name, host),
            Some(PendingSettingsReset::AllKeybindings) => {
                self.reset_all_keybinds(host);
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
            let cur = self.cached_global_colors.clone();
            self.settings.custom_colors = Some(cur);
        }
        self.custom_color_drafts
            .retain(|k, _| !matches!(k, ColorDraftKey::Global(_)));
        self.settings.theme = theme_id;
        self.refresh_cached_colors();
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
        self.refresh_cached_colors();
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
                self.refresh_cached_colors();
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

    pub fn set_smooth_wheel_scrolling(&mut self, enabled: bool) {
        self.settings.smooth_wheel_scrolling = enabled;
        self.persist_shell_settings();
    }

    pub fn set_smooth_keyboard_scrolling(&mut self, enabled: bool) {
        self.settings.smooth_keyboard_scrolling = enabled;
        self.persist_shell_settings();
    }

    pub fn reset_smooth_scrolling(&mut self) {
        self.settings.smooth_wheel_scrolling = false;
        self.settings.smooth_keyboard_scrolling = false;
        self.persist_shell_settings();
    }

    pub fn step_ui_scale(&mut self, delta: f32) -> f32 {
        let next = self.settings.step_ui_scale(delta);
        self.persist_shell_settings();
        next
    }

    pub fn reset_ui_scale(&mut self) {
        self.settings.reset_ui_scale();
        self.persist_shell_settings();
    }

    pub fn step_ui_font_size(&mut self, delta: i16) -> u16 {
        let next = self.settings.step_ui_font_size(delta);
        self.persist_shell_settings();
        next
    }

    pub fn reset_ui_font_size(&mut self) {
        self.settings.reset_ui_font_size();
        self.persist_shell_settings();
    }

    pub fn step_tab_font_size(&mut self, delta: i16) -> u16 {
        let next = self.settings.step_tab_font_size(delta);
        self.persist_shell_settings();
        next
    }

    pub fn reset_tab_font_size(&mut self) {
        self.settings.reset_tab_font_size();
        self.persist_shell_settings();
    }

    pub fn reset_display_and_typography(&mut self) {
        self.settings.reset_display_and_typography();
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
                Some(
                    existing_custom
                        .unwrap_or_else(|| self.content_colors(Some(&plugin_id)).clone()),
                )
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
        self.refresh_cached_colors();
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
        self.refresh_cached_colors();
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
                .unwrap_or_else(|| self.content_colors(Some(&plugin_id)).clone());
            if colors.set_field(&field, norm) {
                self.settings.plugin_themes.insert(
                    plugin_id,
                    PluginThemeOverride {
                        theme: "custom".to_string(),
                        custom_colors: Some(colors),
                    },
                );
                self.refresh_cached_colors();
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
        host: &mut impl SettingsPluginHost,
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
            let specs = host.plugin_keybind_specs(&plugin_id);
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
            host.recompile_plugin_keybinds(&self.settings);
            self.persist_shell_settings();
        }
    }

    pub fn reset_plugin_keybind(
        &mut self,
        plugin_id: &str,
        action_id: &str,
        host: &mut impl SettingsPluginHost,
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
        host.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
    }

    pub fn reset_all_plugin_keybinds(
        &mut self,
        plugin_id: &str,
        host: &mut impl SettingsPluginHost,
    ) {
        self.settings.plugin_keybinds.remove(plugin_id);
        self.keybind_drafts.retain(|k, _| {
            !matches!(k, KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == plugin_id)
        });
        host.recompile_plugin_keybinds(&self.settings);
        self.persist_shell_settings();
    }

    pub fn reset_all_keybinds(&mut self, host: &mut impl SettingsPluginHost) {
        self.settings.shell_keybinds.clear();
        self.settings.stream_keybinds.clear();
        self.settings.plugin_keybinds.clear();
        self.keybind_drafts.clear();
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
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

    pub fn export_bundle(&self, host: &impl SettingsPluginHost) -> SettingsBundle {
        let plugins = host.export_all_plugin_settings();
        SettingsBundle::new(self.settings.for_portable_export(), plugins)
    }

    pub fn import_bundle(
        &mut self,
        source_label: &Path,
        bundle: SettingsBundle,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let mut writer = |path: &Path, json: &str| self.io.write_text_file(path, json);
        let applied_count = match host.import_all_plugin_settings_with_writer(
            &bundle.plugins,
            &self.profile,
            &self.settings,
            &mut writer,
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
        self.refresh_cached_colors();
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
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

    pub fn export_to_path(
        &mut self,
        path: &Path,
        host: &impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let bundle = self.export_bundle(host);
        match self.io.export_bundle(path.to_path_buf(), bundle) {
            SettingsIoFuture::Immediate(res) => {
                self.finish_export(res);
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => SettingsOutcome::none().with_async_task(Box::pin(
                async move { SettingsEvent(SettingsEventInner::ExportCompleted(fut.await)) },
            )),
        }
    }

    pub fn import_from_path(
        &mut self,
        path: &Path,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match self.io.import_bundle(path.to_path_buf()) {
            SettingsIoFuture::Immediate(Ok((p, bundle))) => self.import_bundle(&p, bundle, host),
            SettingsIoFuture::Immediate(Err(err)) => {
                self.status = Some(SettingsBackupStatus::Error(err));
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => SettingsOutcome::none().with_async_task(Box::pin(
                async move {
                    SettingsEvent(SettingsEventInner::ImportCompleted(
                        fut.await.map(Box::new),
                    ))
                },
            )),
        }
    }

    pub fn export_to_draft_path(&mut self, host: &impl SettingsPluginHost) -> SettingsOutcome {
        let target = self.resolved_backup_path();
        if self.backup_path_draft.trim().is_empty() {
            self.backup_path_draft = target.to_string_lossy().into_owned();
        }
        self.export_to_path(&target, host)
    }

    pub fn import_from_draft_path(
        &mut self,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let target = self.resolved_backup_path();
        if self.backup_path_draft.trim().is_empty() {
            self.backup_path_draft = target.to_string_lossy().into_owned();
        }
        self.import_from_path(&target, host)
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

    pub fn reset_all(&mut self, host: &mut impl SettingsPluginHost) -> SettingsOutcome {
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
        self.refresh_cached_colors();
        {
            let mut writer = |path: &Path, json: &str| self.io.write_text_file(path, json);
            host.reset_all_plugin_settings_with_writer(
                &self.profile,
                &self.settings,
                &mut writer,
            );
        }
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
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
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        self.settings.plugin_keybinds.remove(plugin_id);
        self.settings.plugin_themes.remove(plugin_id);
        self.refresh_cached_colors();
        {
            let mut writer = |path: &Path, json: &str| self.io.write_text_file(path, json);
            let _ = host.reset_plugin_settings_with_writer(
                plugin_id,
                &self.profile,
                &self.settings,
                &mut writer,
            );
        }
        self.clear_plugin_drafts(plugin_id);
        host.recompile_plugin_keybinds(&self.settings);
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
    /// refreshing cached colors, recompiling keybindings, updating [`ShellProfile`] path
    /// overrides, and persisting `shell.json`.
    pub fn modify(
        &mut self,
        host: &mut impl SettingsPluginHost,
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

        self.refresh_cached_colors();
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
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

    // --- Opaque Event Handling ---

    pub fn handle(
        &mut self,
        event: SettingsEvent,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match event.0 {
            SettingsEventInner::BackupFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.backup_path_draft = path.to_string_lossy().into_owned();
                }
                SettingsOutcome::none()
            }
            SettingsEventInner::ExportFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.backup_path_draft = path.to_string_lossy().into_owned();
                    return self.export_to_path(&path, host);
                }
                SettingsOutcome::none()
            }
            SettingsEventInner::ImportFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.backup_path_draft = path.to_string_lossy().into_owned();
                    return self.import_from_path(&path, host);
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
                    self.import_bundle(&path, bundle, host)
                }
                Err(err) => {
                    self.status = Some(SettingsBackupStatus::Error(err));
                    SettingsOutcome::none()
                }
            },
            SettingsEventInner::Ui { msg, from_window } => {
                self.handle_ui_message(msg, from_window, host)
            }
        }
    }

    fn handle_ui_message(
        &mut self,
        msg: ShellSettingsMessage,
        from_window: bool,
        host: &mut impl SettingsPluginHost,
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
                out.close_window = true;
                out
            }
            ShellSettingsMessage::DismissSettingsStatus => {
                self.dismiss_status();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::IncreaseUiScale => {
                self.step_ui_scale(bough_core::UI_SCALE_STEP);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreaseUiScale => {
                self.step_ui_scale(-bough_core::UI_SCALE_STEP);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetUiScale => {
                self.reset_ui_scale();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::IncreaseUiFontSize => {
                self.step_ui_font_size(1);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreaseUiFontSize => {
                self.step_ui_font_size(-1);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetUiFontSize => {
                self.reset_ui_font_size();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::IncreaseTabFontSize => {
                self.step_tab_font_size(1);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreaseTabFontSize => {
                self.step_tab_font_size(-1);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetTabFontSize => {
                self.reset_tab_font_size();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetDisplayAndTypography => {
                self.reset_display_and_typography();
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
            ShellSettingsMessage::ToggleSmoothWheelScrolling(enabled) => {
                self.set_smooth_wheel_scrolling(enabled);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleSmoothKeyboardScrolling(enabled) => {
                self.set_smooth_keyboard_scrolling(enabled);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetSmoothScrolling => {
                self.reset_smooth_scrolling();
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
                self.set_plugin_keybind(plugin_id, action_id, raw_csv, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetPluginKeybind {
                plugin_id,
                action_id,
            } => {
                self.reset_plugin_keybind(&plugin_id, &action_id, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetAllPluginKeybinds(plugin_id) => {
                self.reset_all_plugin_keybinds(&plugin_id, host);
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
                self.move_plugin_priority(&plugin_id, up, host);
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
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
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
                        self.export_to_path(&path, host)
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::BrowseImportSettingsFile => {
                let default_path = self.resolved_backup_path();
                match self.io.pick_import_file(default_path) {
                    PickerAction::Immediate(Some(path)) => {
                        self.backup_path_draft = path.to_string_lossy().into_owned();
                        self.import_from_path(&path, host)
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::ExportAllSettings => self.export_to_draft_path(host),
            ShellSettingsMessage::ImportAllSettings => self.import_from_draft_path(host),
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
            ShellSettingsMessage::ConfirmPendingReset => self.confirm_pending_reset(host),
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
            PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
        }
    }
}
