use std::collections::HashMap;
use std::future::Future;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use bough_core::{
    CompiledKeybinds, CompiledPluginKeybinds, CookieClass, CookieDomainSpec, CookieImportFormat,
    CookieStore, CustomColors, DEFAULT_SHELL_USER_AGENT, DockablePanelPrefs, ImageScalingMode,
    KeyPressInput, KeySequenceState, MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH,
    PluginKeybindSpec, PluginThemeOverride, SequenceMatchOutcome, SettingsBundle, ShellCommand,
    ShellSettings, ThemePreset, assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive,
    default_stream_keybind_specs, format_cookie_expiry, normalize_cookie_domain,
    parse_cookie_import_input, parse_keybind_sequence_csv, resolve_domain_key,
    resolve_theme_colors,
};

use crate::cookies::{
    BrowserCookieImportReport, SharedCookieStore, current_unix_timestamp,
    import_cookies_from_browser_dirs, import_from_local_browsers, is_sqlite_cookie_file,
};
use crate::plugin::{ClipboardPayload, ClipboardReadKind, ClipboardReadRequest};
use crate::profile::{ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking};
use crate::route::SettingsStatus;

pub const UNIFIED_FEED_KEYBIND_SCOPE: &str = "__unified_feed__";

/// Scope identifier targeting every enabled plugin that exposes a [`SharedCookieStore`].
pub const ALL_PLUGINS_COOKIE_SCOPE: &str = "__all__";

/// Summary of an enabled cookie-capable plugin for `Session & Privacy` selector pills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyCookieTargetSummary {
    pub plugin_id: String,
    pub plugin_name: String,
    pub total_cookies: usize,
    pub has_warning: bool,
}

/// Summary of a stored or declared origin domain inside the `Session & Privacy` cookie inspector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyCookieDomainSummary {
    pub domain_key: String,
    pub cookie_count: usize,
    pub is_cf_challenged: bool,
    pub has_unverified_clearance_ua: bool,
}

/// Toolkit-independent presentation row for a single [`bough_core::StoredCookie`] in `Session & Privacy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyStoredCookieRow {
    pub name: String,
    pub value_preview: String,
    pub path: String,
    pub secure: bool,
    pub host_only: bool,
    pub class: CookieClass,
    pub class_overridden: bool,
    pub expiry_label: String,
    pub is_expired: bool,
}

/// Complete toolkit-independent snapshot of the `Session & Privacy` Cookie & `User-Agent` Manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyCookiesViewModel {
    pub use_account_cookies_in_private_tabs: bool,
    pub default_user_agent_draft: String,
    pub is_default_user_agent_modified: bool,
    pub import_scope: String,
    pub import_domain_draft: String,
    pub import_domain_pills: Vec<String>,
    pub import_text_draft: String,
    pub targets: Vec<PrivacyCookieTargetSummary>,
    pub active_plugin_id: Option<String>,
    pub active_plugin_name: Option<String>,
    pub active_plugin_total_cookies: usize,
    pub domains: Vec<PrivacyCookieDomainSummary>,
    pub active_domain: Option<String>,
    pub active_domain_is_cf_challenged: bool,
    pub active_domain_has_unverified_clearance_ua: bool,
    pub active_domain_ua_verified: bool,
    pub active_domain_user_agent_draft: String,
    pub active_domain_has_custom_ua: bool,
    pub cookies: Vec<PrivacyStoredCookieRow>,
}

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
    ToggleUseAccountCookiesInPrivateTabs(bool),
    SetDefaultUserAgent(String),
    ResetDefaultUserAgent,
    SelectCookieImportScope(String),
    SetCookieImportDomain(String),
    SetCookieImportText(String),
    ImportCookiesFromText,
    PasteAndImportCookies,
    BrowseCookieImportFile,
    ImportCookiesFromFile(PathBuf),
    ImportCookiesFromLocalBrowser,
    ImportCookiesFromBrowserDirs(Vec<PathBuf>),
    SelectCookieInspectorPlugin(String),
    SelectCookieInspectorDomain(String),
    SetCookieDomainUserAgent {
        plugin_id: String,
        domain_key: String,
        user_agent: String,
    },
    ClearCookieDomainUserAgent {
        plugin_id: String,
        domain_key: String,
    },
    ToggleCookieClass {
        plugin_id: String,
        domain_key: String,
        cookie_name: String,
    },
    DeleteStoredCookie {
        plugin_id: String,
        domain_key: String,
        cookie_name: String,
    },
    ClearCookieDomain {
        plugin_id: String,
        domain_key: String,
    },
    ClearPluginCookies {
        plugin_id: String,
    },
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
    CookieImportFile { start_dir: PathBuf },
    ProfilePath {
        kind: ProfilePathKind,
        start: PathBuf,
    },
}

#[derive(Debug, Clone)]
enum CookieFileImportPayload {
    Text {
        path: PathBuf,
        content: String,
    },
    BrowserDb {
        path: PathBuf,
        report: BrowserCookieImportReport,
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
    CookieImportFilePicked(Option<PathBuf>),
    CookieClipboardRead(Option<String>),
    ProfilePathPicked {
        kind: ProfilePathKind,
        path: Option<PathBuf>,
    },
    ExportCompleted(Result<PathBuf, String>),
    ImportCompleted(Result<Box<(PathBuf, SettingsBundle)>, String>),
    CookieFileLoaded {
        scope: String,
        fallback_domain: Option<String>,
        result: Result<Box<CookieFileImportPayload>, String>,
    },
    BrowserCookiesLoaded {
        scope: String,
        report: BrowserCookieImportReport,
    },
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

    pub fn cookie_import_file_picked(path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::CookieImportFilePicked(path))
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
    pub clipboard_write: Option<ClipboardPayload>,
    pub clipboard_read: Option<ClipboardReadRequest<SettingsEvent>>,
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
            .field("clipboard_write", &self.clipboard_write)
            .field("clipboard_read", &self.clipboard_read)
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
            clipboard_write: None,
            clipboard_read: None,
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

    pub fn with_clipboard_write(mut self, payload: ClipboardPayload) -> Self {
        self.clipboard_write = Some(payload);
        self
    }

    pub fn with_clipboard_read(mut self, req: ClipboardReadRequest<SettingsEvent>) -> Self {
        self.clipboard_read = Some(req);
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
    fn sync_shell_settings(&mut self, _settings: &ShellSettings) {}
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
    fn pick_cookie_import_file(&self, start_dir: PathBuf) -> PickerAction;
    fn pick_profile_path(&self, kind: ProfilePathKind, start: PathBuf) -> PickerAction;
    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload>;
    fn load_browser_cookies(
        &self,
        custom_dirs: Option<Vec<PathBuf>>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport>;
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

    fn pick_cookie_import_file(&self, start_dir: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::CookieImportFile { start_dir })
    }

    fn pick_profile_path(&self, kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::ProfilePath { kind, start })
    }

    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload> {
        SettingsIoFuture::Async(Box::pin(async move {
            let p_probe = path.clone();
            let is_sqlite = tokio::task::spawn_blocking(move || is_sqlite_cookie_file(&p_probe))
                .await
                .unwrap_or(false);
            if is_sqlite {
                let p_db = path.clone();
                let report = tokio::task::spawn_blocking(move || {
                    import_cookies_from_browser_dirs(&[p_db], &domain_specs)
                })
                .await
                .map_err(|e| format!("Background SQLite cookie import failed: {e}"))?;
                Ok(CookieFileImportPayload::BrowserDb { path, report })
            } else {
                let content = tokio::fs::read_to_string(&path).await.map_err(|e| {
                    format!("Failed to read cookie file {}: {e}", path.display())
                })?;
                Ok(CookieFileImportPayload::Text { path, content })
            }
        }))
    }

    fn load_browser_cookies(
        &self,
        custom_dirs: Option<Vec<PathBuf>>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport> {
        SettingsIoFuture::Async(Box::pin(async move {
            tokio::task::spawn_blocking(move || match custom_dirs {
                Some(dirs) => import_cookies_from_browser_dirs(&dirs, &domain_specs),
                None => import_from_local_browsers(&domain_specs, is_sandboxed),
            })
            .await
            .map_err(|e| format!("Background browser cookie import failed: {e}"))
        }))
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

    fn pick_cookie_import_file(&self, _start_dir: PathBuf) -> PickerAction {
        PickerAction::Immediate(None)
    }

    fn pick_profile_path(&self, _kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload> {
        let res = if is_sqlite_cookie_file(&path) {
            let report = import_cookies_from_browser_dirs(std::slice::from_ref(&path), &domain_specs);
            Ok(CookieFileImportPayload::BrowserDb { path, report })
        } else {
            std::fs::read_to_string(&path)
                .map(|content| CookieFileImportPayload::Text { path: path.clone(), content })
                .map_err(|e| format!("Failed to read cookie file {}: {e}", path.display()))
        };
        SettingsIoFuture::Immediate(res)
    }

    fn load_browser_cookies(
        &self,
        custom_dirs: Option<Vec<PathBuf>>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport> {
        let report = match custom_dirs {
            Some(dirs) => import_cookies_from_browser_dirs(&dirs, &domain_specs),
            None => import_from_local_browsers(&domain_specs, is_sandboxed),
        };
        SettingsIoFuture::Immediate(Ok(report))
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

    fn pick_cookie_import_file(&self, _start_dir: PathBuf) -> PickerAction {
        PickerAction::Immediate(None)
    }

    fn pick_profile_path(&self, _kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload> {
        let res = if is_sqlite_cookie_file(&path) {
            let report = import_cookies_from_browser_dirs(std::slice::from_ref(&path), &domain_specs);
            Ok(CookieFileImportPayload::BrowserDb { path, report })
        } else {
            std::fs::read_to_string(&path)
                .map(|content| CookieFileImportPayload::Text { path: path.clone(), content })
                .map_err(|e| format!("Failed to read cookie file {}: {e}", path.display()))
        };
        SettingsIoFuture::Immediate(res)
    }

    fn load_browser_cookies(
        &self,
        custom_dirs: Option<Vec<PathBuf>>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport> {
        let report = match custom_dirs {
            Some(dirs) => import_cookies_from_browser_dirs(&dirs, &domain_specs),
            None => import_from_local_browsers(&domain_specs, is_sandboxed),
        };
        SettingsIoFuture::Immediate(Ok(report))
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
    default_user_agent_draft: String,
    cookie_import_scope: String,
    cookie_import_domain_draft: String,
    cookie_import_text_draft: String,
    cookie_inspector_plugin_id: Option<String>,
    cookie_inspector_domain: Option<String>,
    domain_user_agent_drafts: HashMap<(String, String), String>,
    sandbox_browser_dirs: Vec<PathBuf>,
    sandbox_cookie_import_file: Option<PathBuf>,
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
        let default_user_agent_draft = settings.default_user_agent.clone();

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
            default_user_agent_draft,
            cookie_import_scope: ALL_PLUGINS_COOKIE_SCOPE.to_string(),
            cookie_import_domain_draft: String::new(),
            cookie_import_text_draft: String::new(),
            cookie_inspector_plugin_id: None,
            cookie_inspector_domain: None,
            domain_user_agent_drafts: HashMap::new(),
            sandbox_browser_dirs: Vec::new(),
            sandbox_cookie_import_file: None,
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
        self.domain_user_agent_drafts.clear();
        self.pending_reset = None;
        self.fallback_browser_draft = self
            .settings
            .fallback_browser_command
            .clone()
            .unwrap_or_default();
        self.default_user_agent_draft = self.settings.default_user_agent.clone();
        self.sync_profile_drafts(true);
    }

    fn clear_plugin_drafts(&mut self, plugin_id: &str) {
        self.custom_color_drafts.retain(|k, _| {
            !matches!(k, ColorDraftKey::Plugin { plugin_id: pid, .. } if pid == plugin_id)
        });
        self.keybind_drafts.retain(|k, _| {
            !matches!(k, KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == plugin_id)
        });
        self.domain_user_agent_drafts
            .retain(|(pid, _), _| pid != plugin_id);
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
        host.sync_shell_settings(&self.settings);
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
        let prev_ua = self.settings.default_user_agent.clone();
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
        if self.settings.default_user_agent != prev_ua {
            self.default_user_agent_draft = self.settings.default_user_agent.clone();
        }
        let theme_changed = self.settings.theme != prev_theme
            || self.settings.custom_colors != prev_colors
            || self.settings.plugin_themes != prev_plugin_themes;

        self.refresh_cached_colors();
        self.recompile_shell_keybinds();
        host.recompile_plugin_keybinds(&self.settings);
        host.sync_shell_settings(&self.settings);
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
            SettingsEventInner::CookieImportFilePicked(opt_path) => {
                if let Some(path) = opt_path {
                    return self.start_cookie_file_import(path, host);
                }
                SettingsOutcome::none()
            }
            SettingsEventInner::CookieClipboardRead(opt_text) => match opt_text {
                Some(raw) if !raw.trim().is_empty() => {
                    let scope = self.cookie_import_scope.clone();
                    let fallback_dom = (!self.cookie_import_domain_draft.trim().is_empty())
                        .then(|| self.cookie_import_domain_draft.trim().to_string());
                    self.apply_raw_cookie_text_for_scope(&scope, fallback_dom.as_deref(), &raw, host)
                }
                _ => {
                    self.status = Some(SettingsStatus::Error(
                        "Clipboard does not contain text to import.".to_string(),
                    ));
                    SettingsOutcome::none()
                }
            },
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
            SettingsEventInner::CookieFileLoaded {
                scope,
                fallback_domain,
                result,
            } => match result {
                Ok(boxed) => match *boxed {
                    CookieFileImportPayload::Text { path, content } => self
                        .apply_raw_cookie_text_for_scope_with_source(
                            &scope,
                            fallback_domain.as_deref(),
                            &content,
                            Some(&path),
                            host,
                        ),
                    CookieFileImportPayload::BrowserDb { path, report } => {
                        self.apply_browser_report_for_scope(&scope, report, Some(&path), host)
                    }
                },
                Err(err) => {
                    self.status = Some(SettingsStatus::Error(err));
                    SettingsOutcome::none()
                }
            },
            SettingsEventInner::BrowserCookiesLoaded { scope, report } => {
                self.apply_browser_report_for_scope(&scope, report, None, host)
            }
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
            ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs(enabled) => {
                self.set_use_account_cookies_in_private_tabs(enabled);
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetDefaultUserAgent(ua) => {
                self.set_default_user_agent(ua);
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetDefaultUserAgent => {
                self.reset_default_user_agent();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SelectCookieImportScope(scope) => {
                self.select_cookie_import_scope(scope);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetCookieImportDomain(dom) => {
                self.cookie_import_domain_draft = dom;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetCookieImportText(txt) => {
                self.cookie_import_text_draft = txt;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ImportCookiesFromText => {
                let raw = self.cookie_import_text_draft.clone();
                if raw.trim().is_empty() {
                    self.status = Some(SettingsStatus::Error(
                        "Paste cURL, HTTP headers, JSON, or cookies.txt before importing."
                            .to_string(),
                    ));
                    return SettingsOutcome::none();
                }
                let scope = self.cookie_import_scope.clone();
                let fallback_dom = (!self.cookie_import_domain_draft.trim().is_empty())
                    .then(|| self.cookie_import_domain_draft.trim().to_string());
                let out = self.apply_raw_cookie_text_for_scope(
                    &scope,
                    fallback_dom.as_deref(),
                    &raw,
                    host,
                );
                if matches!(self.status, Some(SettingsStatus::Success(_))) {
                    self.cookie_import_text_draft.clear();
                }
                out
            }
            ShellSettingsMessage::PasteAndImportCookies => SettingsOutcome::none()
                .with_clipboard_read(ClipboardReadRequest::new(ClipboardReadKind::Text, |data| {
                    SettingsEvent(SettingsEventInner::CookieClipboardRead(data.text))
                })),
            ShellSettingsMessage::BrowseCookieImportFile => {
                if let Some(staged) = self.sandbox_cookie_import_file.clone() {
                    return self.start_cookie_file_import(staged, host);
                }
                let start = self.profile.config_dir.clone();
                match self.io.pick_cookie_import_file(start) {
                    PickerAction::Immediate(Some(path)) => self.start_cookie_file_import(path, host),
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::ImportCookiesFromFile(path) => {
                self.start_cookie_file_import(path, host)
            }
            ShellSettingsMessage::ImportCookiesFromLocalBrowser => {
                let custom = if self.profile.is_sandboxed && !self.sandbox_browser_dirs.is_empty() {
                    Some(self.sandbox_browser_dirs.clone())
                } else {
                    None
                };
                self.start_browser_cookie_import(custom, host)
            }
            ShellSettingsMessage::ImportCookiesFromBrowserDirs(dirs) => {
                self.start_browser_cookie_import(Some(dirs), host)
            }
            ShellSettingsMessage::SelectCookieInspectorPlugin(pid) => {
                self.cookie_inspector_plugin_id = Some(pid);
                self.cookie_inspector_domain = None;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SelectCookieInspectorDomain(dom) => {
                let norm = normalize_cookie_domain(&dom);
                if !norm.is_empty() {
                    self.cookie_inspector_domain = Some(norm);
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetCookieDomainUserAgent {
                plugin_id,
                domain_key,
                user_agent,
            } => {
                self.set_cookie_domain_user_agent(&plugin_id, &domain_key, user_agent, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearCookieDomainUserAgent {
                plugin_id,
                domain_key,
            } => {
                self.clear_cookie_domain_user_agent(&plugin_id, &domain_key, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleCookieClass {
                plugin_id,
                domain_key,
                cookie_name,
            } => {
                self.toggle_stored_cookie_class(&plugin_id, &domain_key, &cookie_name, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DeleteStoredCookie {
                plugin_id,
                domain_key,
                cookie_name,
            } => {
                self.delete_stored_cookie(&plugin_id, &domain_key, &cookie_name, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearCookieDomain {
                plugin_id,
                domain_key,
            } => {
                self.clear_cookie_domain(&plugin_id, &domain_key, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearPluginCookies { plugin_id } => {
                self.clear_plugin_cookies(&plugin_id, host);
                SettingsOutcome::none()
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

    // --- Session & Privacy: HTTP User-Agent, Private Policy, Cookie Import & Inspector ---

    pub fn default_user_agent_draft(&self) -> &str {
        &self.default_user_agent_draft
    }

    pub fn cookie_import_scope(&self) -> &str {
        &self.cookie_import_scope
    }

    pub fn cookie_import_domain_draft(&self) -> &str {
        &self.cookie_import_domain_draft
    }

    pub fn cookie_import_text_draft(&self) -> &str {
        &self.cookie_import_text_draft
    }

    /// Configures deterministic sandbox browser profile directories used when
    /// [`ShellSettingsMessage::ImportCookiesFromLocalBrowser`] runs inside a sandboxed profile.
    pub fn set_sandbox_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.sandbox_browser_dirs = dirs;
    }

    /// Stages a deterministic sandbox cookie file path used when
    /// [`ShellSettingsMessage::BrowseCookieImportFile`] runs inside a sandboxed profile.
    pub fn set_sandbox_cookie_import_file(&mut self, file: Option<PathBuf>) {
        self.sandbox_cookie_import_file = file;
    }

    pub fn set_use_account_cookies_in_private_tabs(&mut self, enabled: bool) {
        self.settings.use_account_cookies_in_private_tabs = enabled;
        self.persist_shell_settings();
    }

    pub fn set_default_user_agent(&mut self, user_agent: impl Into<String>) {
        let raw = user_agent.into();
        let sanitized: String = raw.chars().filter(|&c| c != '\r' && c != '\n').collect();
        self.default_user_agent_draft = sanitized.clone();
        let trimmed = sanitized.trim();
        if !trimmed.is_empty() {
            self.settings.default_user_agent = trimmed.to_string();
            self.persist_shell_settings();
        }
    }

    pub fn reset_default_user_agent(&mut self) {
        self.settings.reset_default_user_agent();
        self.default_user_agent_draft = self.settings.default_user_agent.clone();
        self.persist_shell_settings();
    }

    pub fn select_cookie_import_scope(&mut self, scope: impl Into<String>) {
        let s = scope.into();
        let trimmed = s.trim();
        if trimmed.is_empty() {
            self.cookie_import_scope = ALL_PLUGINS_COOKIE_SCOPE.to_string();
        } else {
            self.cookie_import_scope = trimmed.to_string();
            if trimmed != ALL_PLUGINS_COOKIE_SCOPE {
                self.cookie_inspector_plugin_id = Some(trimmed.to_string());
            }
        }
    }

    fn effective_plugin_specs(
        store: &SharedCookieStore,
        declared: &[CookieDomainSpec],
    ) -> Vec<CookieDomainSpec> {
        if !declared.is_empty() {
            if store.domain_specs() != declared {
                store.set_domain_specs(declared.to_vec());
            }
            declared.to_vec()
        } else {
            store.domain_specs()
        }
    }

    fn collect_scope_domain_specs<H: SettingsPluginHost + ?Sized>(
        &self,
        scope: &str,
        host: &H,
    ) -> Vec<CookieDomainSpec> {
        let mut out: Vec<CookieDomainSpec> = Vec::new();
        if scope == ALL_PLUGINS_COOKIE_SCOPE {
            for (_pid, _pname, store, specs) in
                host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone)
            {
                for spec in Self::effective_plugin_specs(&store, &specs) {
                    if !out.contains(&spec) {
                        out.push(spec);
                    }
                }
            }
        } else if let Some(store) = host.plugin_cookie_store(scope) {
            let declared = host.plugin_cookie_domains(scope);
            for spec in Self::effective_plugin_specs(&store, &declared) {
                if !out.contains(&spec) {
                    out.push(spec);
                }
            }
            let custom_dom = normalize_cookie_domain(&self.cookie_import_domain_draft);
            if !custom_dom.is_empty() && !out.iter().any(|s| s.matches_host(&custom_dom)) {
                out.push(CookieDomainSpec::new(custom_dom));
            }
        }
        out
    }

    fn start_cookie_file_import(
        &mut self,
        path: PathBuf,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let scope = self.cookie_import_scope.clone();
        let fallback_domain = (!self.cookie_import_domain_draft.trim().is_empty())
            .then(|| self.cookie_import_domain_draft.trim().to_string());
        let specs = self.collect_scope_domain_specs(&scope, host);
        match self.io.load_cookie_import_file(path, specs) {
            SettingsIoFuture::Immediate(Ok(CookieFileImportPayload::Text { path, content })) => {
                self.apply_raw_cookie_text_for_scope_with_source(
                    &scope,
                    fallback_domain.as_deref(),
                    &content,
                    Some(&path),
                    host,
                )
            }
            SettingsIoFuture::Immediate(Ok(CookieFileImportPayload::BrowserDb { path, report })) => {
                self.apply_browser_report_for_scope(&scope, report, Some(&path), host)
            }
            SettingsIoFuture::Immediate(Err(err)) => {
                self.status = Some(SettingsStatus::Error(err));
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => {
                SettingsOutcome::none().with_async_task(Box::pin(async move {
                    SettingsEvent(SettingsEventInner::CookieFileLoaded {
                        scope,
                        fallback_domain,
                        result: fut.await.map(Box::new),
                    })
                }))
            }
        }
    }

    fn start_browser_cookie_import(
        &mut self,
        custom_dirs: Option<Vec<PathBuf>>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let scope = self.cookie_import_scope.clone();
        let specs = self.collect_scope_domain_specs(&scope, host);
        if specs.is_empty() {
            self.status = Some(SettingsStatus::Error(
                "No enabled plugin cookie domains are configured to import.".to_string(),
            ));
            return SettingsOutcome::none();
        }
        match self
            .io
            .load_browser_cookies(custom_dirs, specs, self.profile.is_sandboxed)
        {
            SettingsIoFuture::Immediate(Ok(report)) => {
                self.apply_browser_report_for_scope(&scope, report, None, host)
            }
            SettingsIoFuture::Immediate(Err(err)) => {
                self.status = Some(SettingsStatus::Error(err));
                SettingsOutcome::none()
            }
            SettingsIoFuture::Async(fut) => {
                SettingsOutcome::none().with_async_task(Box::pin(async move {
                    let report = match fut.await {
                        Ok(r) => r,
                        Err(e) => BrowserCookieImportReport {
                            diagnostics: vec![e],
                            ..BrowserCookieImportReport::default()
                        },
                    };
                    SettingsEvent(SettingsEventInner::BrowserCookiesLoaded { scope, report })
                }))
            }
        }
    }

    fn parse_batch_with_store_json_fallback(
        raw: &str,
        fallback_domain: Option<&str>,
        specs: &[CookieDomainSpec],
    ) -> bough_core::CookieImportBatch {
        let mut parsed = parse_cookie_import_input(raw, fallback_domain, "cf_clearance", specs);
        if parsed.entries.is_empty()
            && parsed.user_agents.is_empty()
            && parsed.metadata.is_empty()
            && raw.trim().starts_with('{')
        {
            let legacy_dom = fallback_domain
                .or_else(|| specs.first().map(|s| s.primary_domain.as_str()))
                .unwrap_or("");
            if let Ok(loaded) = CookieStore::load_or_migrate(raw, legacy_dom, specs) {
                for (dkey, jar) in loaded.origins {
                    if let Some(ua) = jar.user_agent {
                        parsed.user_agents.insert(dkey.clone(), ua);
                        if jar.ua_verified && !parsed.verified_ua_domains.contains(&dkey) {
                            parsed.verified_ua_domains.push(dkey.clone());
                        }
                    }
                    for (_, cookie) in jar.cookies {
                        parsed.entries.push(bough_core::ImportedCookieEntry {
                            domain_key: dkey.clone(),
                            cookie,
                        });
                    }
                }
                parsed.metadata = loaded.metadata;
            }
        }
        parsed
    }

    fn apply_raw_cookie_text_for_scope(
        &mut self,
        scope: &str,
        fallback_domain: Option<&str>,
        raw: &str,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        self.apply_raw_cookie_text_for_scope_with_source(scope, fallback_domain, raw, None, host)
    }

    fn apply_raw_cookie_text_for_scope_with_source(
        &mut self,
        scope: &str,
        fallback_domain: Option<&str>,
        raw: &str,
        source_path: Option<&Path>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let src_suffix = source_path
            .map(|p| format!(" from {}", p.display()))
            .unwrap_or_default();

        if scope == ALL_PLUGINS_COOKIE_SCOPE {
            let targets =
                host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone);
            if targets.is_empty() {
                self.status = Some(SettingsStatus::Error(
                    "No enabled plugins use cookie storage.".to_string(),
                ));
                return SettingsOutcome::none();
            }

            let mut total_applied = 0usize;
            let mut plugin_hits = 0usize;
            let mut first_hit: Option<(String, Option<String>)> = None;
            let mut warnings: Vec<String> = Vec::new();

            for (pid, _pname, store, specs) in targets {
                let eff_specs = Self::effective_plugin_specs(&store, &specs);
                let parsed =
                    Self::parse_batch_with_store_json_fallback(raw, fallback_domain, &eff_specs);
                for w in &parsed.warnings {
                    if !warnings.contains(w) {
                        warnings.push(w.clone());
                    }
                }
                let filtered = parsed.filtered_to_specs(&eff_specs);
                let count = store.apply_import_batch(&filtered);
                if count > 0 {
                    for dom in filtered.user_agents.keys() {
                        self.domain_user_agent_drafts
                            .remove(&(pid.clone(), dom.clone()));
                    }
                    store.save_nonblocking(self.profile.is_sandboxed);
                    host.notify_plugin_cookies_updated(&pid);
                    if first_hit.is_none() {
                        let first_dom = filtered
                            .entries
                            .first()
                            .map(|e| resolve_domain_key(&e.cookie.domain, &eff_specs))
                            .or_else(|| filtered.user_agents.keys().next().cloned());
                        first_hit = Some((pid.clone(), first_dom));
                    }
                    total_applied = total_applied.saturating_add(count);
                    plugin_hits = plugin_hits.saturating_add(1);
                }
            }

            if total_applied > 0 {
                if let Some((hit_pid, hit_dom)) = first_hit
                    && self.cookie_inspector_plugin_id.is_none()
                {
                    self.cookie_inspector_plugin_id = Some(hit_pid);
                    if let Some(d) = hit_dom {
                        self.cookie_inspector_domain = Some(d);
                    }
                }
                self.status = Some(SettingsStatus::Success(format!(
                    "Imported {total_applied} cookie update(s) across {plugin_hits} plugin(s){src_suffix}."
                )));
            } else if let Some(first_warn) = warnings.first() {
                self.status = Some(SettingsStatus::Error(first_warn.clone()));
            } else {
                self.status = Some(SettingsStatus::Error(format!(
                    "No cookies matched any enabled plugin's declared domains{src_suffix}."
                )));
            }
            return SettingsOutcome::none();
        }

        // Single-plugin target scope
        let Some(store) = host.plugin_cookie_store(scope) else {
            self.status = Some(SettingsStatus::Error(format!(
                "Plugin '{scope}' does not expose a CookieStore."
            )));
            return SettingsOutcome::none();
        };
        let declared = host.plugin_cookie_domains(scope);
        let eff_specs = Self::effective_plugin_specs(&store, &declared);
        let mut parse_specs = eff_specs.clone();
        if let Some(fb) = fallback_domain {
            let norm_fb = normalize_cookie_domain(fb);
            if !norm_fb.is_empty() && !parse_specs.iter().any(|s| s.matches_host(&norm_fb)) {
                parse_specs.push(CookieDomainSpec::new(norm_fb));
            }
        }
        let default_fb = fallback_domain
            .map(str::to_string)
            .or_else(|| {
                (self.cookie_inspector_plugin_id.as_deref() == Some(scope))
                    .then(|| self.cookie_inspector_domain.clone())
                    .flatten()
            })
            .or_else(|| eff_specs.first().map(|s| s.primary_domain.clone()));

        let parsed =
            Self::parse_batch_with_store_json_fallback(raw, default_fb.as_deref(), &parse_specs);
        let batch = if matches!(
            parsed.format,
            Some(CookieImportFormat::NetscapeCookiesTxt | CookieImportFormat::CookieEditorJson)
        ) && !parse_specs.is_empty()
        {
            parsed.filtered_to_specs(&parse_specs)
        } else {
            parsed.clone()
        };

        let count = store.apply_import_batch(&batch);
        if count > 0 {
            for dom in batch.user_agents.keys() {
                self.domain_user_agent_drafts
                    .remove(&(scope.to_string(), dom.clone()));
            }
            store.save_nonblocking(self.profile.is_sandboxed);
            host.notify_plugin_cookies_updated(scope);
            self.cookie_inspector_plugin_id = Some(scope.to_string());
            if let Some(first_dom) = batch
                .entries
                .first()
                .map(|e| resolve_domain_key(&e.cookie.domain, &parse_specs))
                .or_else(|| batch.user_agents.keys().next().cloned())
            {
                self.cookie_inspector_domain = Some(first_dom);
            }
            self.status = Some(SettingsStatus::Success(format!(
                "Imported {count} cookie update(s) into {scope}{src_suffix}."
            )));
        } else if let Some(first_warn) = parsed.warnings.first() {
            self.status = Some(SettingsStatus::Error(first_warn.clone()));
        } else {
            self.status = Some(SettingsStatus::Error(format!(
                "No matching cookies found for {scope}{src_suffix}."
            )));
        }
        SettingsOutcome::none()
    }

    fn apply_browser_report_for_scope(
        &mut self,
        scope: &str,
        report: BrowserCookieImportReport,
        source_path: Option<&Path>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let src_label = if let Some(p) = source_path {
            format!("from {}", p.display())
        } else if !report.scanned_profiles.is_empty() {
            format!("from {} browser profile(s)", report.scanned_profiles.len())
        } else {
            "from local browser profiles".to_string()
        };

        if scope == ALL_PLUGINS_COOKIE_SCOPE {
            let targets =
                host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone);
            let mut total_applied = 0usize;
            let mut plugin_hits = 0usize;
            let mut first_hit: Option<(String, Option<String>)> = None;

            for (pid, _pname, store, specs) in targets {
                let eff_specs = Self::effective_plugin_specs(&store, &specs);
                let filtered = report.batch.filtered_to_specs(&eff_specs);
                let count = store.apply_import_batch(&filtered);
                if count > 0 {
                    for dom in filtered.user_agents.keys() {
                        self.domain_user_agent_drafts
                            .remove(&(pid.clone(), dom.clone()));
                    }
                    store.save_nonblocking(self.profile.is_sandboxed);
                    host.notify_plugin_cookies_updated(&pid);
                    if first_hit.is_none() {
                        let first_dom = filtered
                            .entries
                            .first()
                            .map(|e| resolve_domain_key(&e.cookie.domain, &eff_specs))
                            .or_else(|| filtered.user_agents.keys().next().cloned());
                        first_hit = Some((pid.clone(), first_dom));
                    }
                    total_applied = total_applied.saturating_add(count);
                    plugin_hits = plugin_hits.saturating_add(1);
                }
            }

            if total_applied > 0 {
                if let Some((hit_pid, hit_dom)) = first_hit
                    && self.cookie_inspector_plugin_id.is_none()
                {
                    self.cookie_inspector_plugin_id = Some(hit_pid);
                    if let Some(d) = hit_dom {
                        self.cookie_inspector_domain = Some(d);
                    }
                }
                self.status = Some(SettingsStatus::Success(format!(
                    "Imported {total_applied} cookie update(s) across {plugin_hits} plugin(s) {src_label}."
                )));
            } else if let Some(diag) = report.diagnostics.first() {
                self.status = Some(SettingsStatus::Error(diag.clone()));
            } else {
                self.status = Some(SettingsStatus::Error(format!(
                    "No matching cookies found {src_label}."
                )));
            }
            return SettingsOutcome::none();
        }

        let Some(store) = host.plugin_cookie_store(scope) else {
            self.status = Some(SettingsStatus::Error(format!(
                "Plugin '{scope}' does not expose a CookieStore."
            )));
            return SettingsOutcome::none();
        };
        let declared = host.plugin_cookie_domains(scope);
        let mut filter_specs = Self::effective_plugin_specs(&store, &declared);
        let custom_dom = normalize_cookie_domain(&self.cookie_import_domain_draft);
        if !custom_dom.is_empty() && !filter_specs.iter().any(|s| s.matches_host(&custom_dom)) {
            filter_specs.push(CookieDomainSpec::new(custom_dom));
        }
        let filtered = report.batch.filtered_to_specs(&filter_specs);
        let count = store.apply_import_batch(&filtered);
        if count > 0 {
            for dom in filtered.user_agents.keys() {
                self.domain_user_agent_drafts
                    .remove(&(scope.to_string(), dom.clone()));
            }
            store.save_nonblocking(self.profile.is_sandboxed);
            host.notify_plugin_cookies_updated(scope);
            self.cookie_inspector_plugin_id = Some(scope.to_string());
            if let Some(first_dom) = filtered
                .entries
                .first()
                .map(|e| resolve_domain_key(&e.cookie.domain, &filter_specs))
                .or_else(|| filtered.user_agents.keys().next().cloned())
            {
                self.cookie_inspector_domain = Some(first_dom);
            }
            self.status = Some(SettingsStatus::Success(format!(
                "Imported {count} cookie update(s) into {scope} {src_label}."
            )));
        } else if let Some(diag) = report.diagnostics.first() {
            self.status = Some(SettingsStatus::Error(diag.clone()));
        } else {
            self.status = Some(SettingsStatus::Error(format!(
                "No matching cookies found for {scope} {src_label}."
            )));
        }
        SettingsOutcome::none()
    }

    pub fn set_cookie_domain_user_agent(
        &mut self,
        plugin_id: &str,
        domain_key: &str,
        user_agent: impl Into<String>,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return;
        };
        let specs = Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(plugin_id));
        let norm_dom = resolve_domain_key(domain_key, &specs);
        if norm_dom.is_empty() {
            return;
        }
        let raw = user_agent.into();
        let sanitized: String = raw.chars().filter(|&c| c != '\r' && c != '\n').collect();
        self.domain_user_agent_drafts
            .insert((plugin_id.to_string(), norm_dom.clone()), sanitized.clone());
        let trimmed = sanitized.trim();
        let opt_ua = (!trimmed.is_empty()).then(|| trimmed.to_string());
        store.write(|s| s.set_domain_user_agent(&norm_dom, opt_ua));
        store.save_nonblocking(self.profile.is_sandboxed);
        host.notify_plugin_cookies_updated(plugin_id);
    }

    pub fn clear_cookie_domain_user_agent(
        &mut self,
        plugin_id: &str,
        domain_key: &str,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return;
        };
        let specs = Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(plugin_id));
        let norm_dom = resolve_domain_key(domain_key, &specs);
        if norm_dom.is_empty() {
            return;
        }
        self.domain_user_agent_drafts
            .remove(&(plugin_id.to_string(), norm_dom.clone()));
        store.write(|s| s.set_domain_user_agent(&norm_dom, None));
        store.save_nonblocking(self.profile.is_sandboxed);
        host.notify_plugin_cookies_updated(plugin_id);
    }

    pub fn toggle_stored_cookie_class(
        &mut self,
        plugin_id: &str,
        domain_key: &str,
        cookie_name: &str,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return;
        };
        let specs = Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(plugin_id));
        let norm_dom = resolve_domain_key(domain_key, &specs);
        let toggled = store.write(|s| s.toggle_cookie_class(&norm_dom, cookie_name));
        if toggled.is_some() {
            store.save_nonblocking(self.profile.is_sandboxed);
            host.notify_plugin_cookies_updated(plugin_id);
        }
    }

    pub fn delete_stored_cookie(
        &mut self,
        plugin_id: &str,
        domain_key: &str,
        cookie_name: &str,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return;
        };
        let specs = Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(plugin_id));
        let norm_dom = resolve_domain_key(domain_key, &specs);
        let removed = store.write(|s| s.remove_cookie(&norm_dom, cookie_name));
        if removed {
            store.save_nonblocking(self.profile.is_sandboxed);
            host.notify_plugin_cookies_updated(plugin_id);
        }
    }

    pub fn clear_cookie_domain(
        &mut self,
        plugin_id: &str,
        domain_key: &str,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return;
        };
        let specs = Self::effective_plugin_specs(&store, &host.plugin_cookie_domains(plugin_id));
        let norm_dom = resolve_domain_key(domain_key, &specs);
        self.domain_user_agent_drafts
            .remove(&(plugin_id.to_string(), norm_dom.clone()));
        if store.clear_domain(&norm_dom) {
            store.save_nonblocking(self.profile.is_sandboxed);
            host.notify_plugin_cookies_updated(plugin_id);
            self.status = Some(SettingsStatus::Success(format!(
                "Cleared cookies and User-Agent binding for {norm_dom}."
            )));
        }
    }

    pub fn clear_plugin_cookies(&mut self, plugin_id: &str, host: &mut impl SettingsPluginHost) {
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return;
        };
        self.domain_user_agent_drafts
            .retain(|(pid, _), _| pid != plugin_id);
        store.clear_all();
        store.save_nonblocking(self.profile.is_sandboxed);
        host.notify_plugin_cookies_updated(plugin_id);
        self.status = Some(SettingsStatus::Success(format!(
            "Cleared all stored cookies for {plugin_id}."
        )));
    }

    /// Builds a pure, toolkit-independent [`PrivacyCookiesViewModel`] snapshot for `Session & Privacy`.
    pub fn privacy_cookies_view_model<H: SettingsPluginHost + ?Sized>(
        &self,
        host: &H,
    ) -> PrivacyCookiesViewModel {
        let now_unix = current_unix_timestamp();
        let raw_targets =
            host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone);

        let mut targets: Vec<PrivacyCookieTargetSummary> = Vec::with_capacity(raw_targets.len());
        let mut import_domain_pills: Vec<String> = Vec::new();

        for (pid, pname, store, specs) in &raw_targets {
            let eff_specs = Self::effective_plugin_specs(store, specs);
            let snap = store.snapshot();
            let challenged = store.cf_challenged_domains();
            let total_cookies: usize = snap.origins.values().map(|j| j.cookies.len()).sum();
            let has_warning = !challenged.is_empty()
                || snap
                    .origins
                    .keys()
                    .any(|dk| snap.has_unverified_clearance_ua(dk));

            targets.push(PrivacyCookieTargetSummary {
                plugin_id: pid.clone(),
                plugin_name: pname.clone(),
                total_cookies,
                has_warning,
            });

            if self.cookie_import_scope == ALL_PLUGINS_COOKIE_SCOPE
                || self.cookie_import_scope == *pid
            {
                for spec in &eff_specs {
                    let dom = normalize_cookie_domain(&spec.primary_domain);
                    if !dom.is_empty() && !import_domain_pills.contains(&dom) {
                        import_domain_pills.push(dom);
                    }
                }
                for dom in snap.origins.keys() {
                    if !dom.is_empty() && !import_domain_pills.contains(dom) {
                        import_domain_pills.push(dom.clone());
                    }
                }
            }
        }

        let eff_import_scope = if self.cookie_import_scope == ALL_PLUGINS_COOKIE_SCOPE
            || raw_targets
                .iter()
                .any(|(pid, _, _, _)| pid == &self.cookie_import_scope)
        {
            self.cookie_import_scope.clone()
        } else {
            ALL_PLUGINS_COOKIE_SCOPE.to_string()
        };

        let resolved_plugin = self
            .cookie_inspector_plugin_id
            .as_ref()
            .and_then(|sel| raw_targets.iter().find(|(pid, _, _, _)| pid == sel))
            .or_else(|| raw_targets.first());

        let mut domains: Vec<PrivacyCookieDomainSummary> = Vec::new();
        let mut active_plugin_id: Option<String> = None;
        let mut active_plugin_name: Option<String> = None;
        let mut active_plugin_total_cookies = 0usize;
        let mut active_domain: Option<String> = None;
        let mut active_domain_is_cf_challenged = false;
        let mut active_domain_has_unverified_clearance_ua = false;
        let mut active_domain_ua_verified = false;
        let mut active_domain_user_agent_draft = String::new();
        let mut active_domain_has_custom_ua = false;
        let mut cookies: Vec<PrivacyStoredCookieRow> = Vec::new();

        if let Some((pid, pname, store, specs)) = resolved_plugin {
            active_plugin_id = Some(pid.clone());
            active_plugin_name = Some(pname.clone());
            let eff_specs = Self::effective_plugin_specs(store, specs);
            let snap = store.snapshot();
            active_plugin_total_cookies = snap.origins.values().map(|j| j.cookies.len()).sum();

            let mut candidate_domains: Vec<String> = Vec::new();
            for spec in &eff_specs {
                let d = normalize_cookie_domain(&spec.primary_domain);
                if !d.is_empty() && !candidate_domains.contains(&d) {
                    candidate_domains.push(d);
                }
            }
            for dk in snap.origins.keys() {
                if !dk.is_empty() && !candidate_domains.contains(dk) {
                    candidate_domains.push(dk.clone());
                }
            }
            for ch in store.cf_challenged_domains() {
                if !ch.is_empty() && !candidate_domains.contains(&ch) {
                    candidate_domains.push(ch);
                }
            }

            for dk in &candidate_domains {
                let count = snap.origins.get(dk).map_or(0, |j| j.cookies.len());
                let is_cf = store.is_cf_challenged(dk);
                let unverified_ua = snap.has_unverified_clearance_ua(dk);
                domains.push(PrivacyCookieDomainSummary {
                    domain_key: dk.clone(),
                    cookie_count: count,
                    is_cf_challenged: is_cf,
                    has_unverified_clearance_ua: unverified_ua,
                });
            }

            let chosen_dom = self
                .cookie_inspector_domain
                .as_ref()
                .filter(|d| candidate_domains.contains(d))
                .cloned()
                .or_else(|| {
                    domains
                        .iter()
                        .find(|d| d.cookie_count > 0 || d.is_cf_challenged)
                        .map(|d| d.domain_key.clone())
                })
                .or_else(|| candidate_domains.first().cloned());

            if let Some(dom) = chosen_dom {
                active_domain_is_cf_challenged = store.is_cf_challenged(&dom);
                active_domain_has_unverified_clearance_ua = snap.has_unverified_clearance_ua(&dom);
                let stored_ua = snap
                    .origins
                    .get(&dom)
                    .and_then(|j| j.user_agent.as_deref())
                    .unwrap_or("");
                active_domain_ua_verified =
                    snap.origins.get(&dom).is_some_and(|j| j.ua_verified);
                active_domain_has_custom_ua = !stored_ua.trim().is_empty();
                active_domain_user_agent_draft = self
                    .domain_user_agent_drafts
                    .get(&(pid.clone(), dom.clone()))
                    .cloned()
                    .unwrap_or_else(|| stored_ua.to_string());

                if let Some(jar) = snap.origins.get(&dom) {
                    for cookie in jar.cookies.values() {
                        cookies.push(PrivacyStoredCookieRow {
                            name: cookie.name.clone(),
                            value_preview: mask_cookie_value_preview(&cookie.value),
                            path: cookie.path.clone(),
                            secure: cookie.secure,
                            host_only: cookie.host_only,
                            class: cookie.class,
                            class_overridden: cookie.class_overridden,
                            expiry_label: format_cookie_expiry(cookie.expires_at, now_unix),
                            is_expired: cookie.is_expired(now_unix),
                        });
                    }
                }
                active_domain = Some(dom);
            }
        }

        let is_default_user_agent_modified =
            self.settings.default_user_agent != DEFAULT_SHELL_USER_AGENT
                || self.default_user_agent_draft.trim() != DEFAULT_SHELL_USER_AGENT;

        PrivacyCookiesViewModel {
            use_account_cookies_in_private_tabs: self.settings.use_account_cookies_in_private_tabs,
            default_user_agent_draft: self.default_user_agent_draft.clone(),
            is_default_user_agent_modified,
            import_scope: eff_import_scope,
            import_domain_draft: self.cookie_import_domain_draft.clone(),
            import_domain_pills,
            import_text_draft: self.cookie_import_text_draft.clone(),
            targets,
            active_plugin_id,
            active_plugin_name,
            active_plugin_total_cookies,
            domains,
            active_domain,
            active_domain_is_cf_challenged,
            active_domain_has_unverified_clearance_ua,
            active_domain_ua_verified,
            active_domain_user_agent_draft,
            active_domain_has_custom_ua,
            cookies,
        }
    }
}

fn mask_cookie_value_preview(value: &str) -> String {
    let trimmed = value.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.is_empty() {
        return "(empty)".to_string();
    }
    if chars.len() <= 8 {
        return trimmed.to_string();
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars
        .iter()
        .skip(chars.len().saturating_sub(3))
        .collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cookies::SharedCookieStore;
    use crate::plugin::{ClipboardReadData, PluginCore, PluginTask};
    use crate::profile::PluginContext;
    use crate::route::PluginRouteMeta;
    use crate::router::RuntimeRouter;
    use bough_core::{
        CookieClass, CookieDomainSpec, DEFAULT_SHELL_USER_AGENT, NavAction, PluginTabStore,
        TestSandbox,
    };

    struct MockCookiePlugin {
        id: &'static str,
        name: &'static str,
        domain: &'static str,
        store: SharedCookieStore,
        updated_count: usize,
    }

    impl MockCookiePlugin {
        fn new(id: &'static str, name: &'static str, domain: &'static str) -> Self {
            Self {
                id,
                name,
                domain,
                store: SharedCookieStore::in_memory(),
                updated_count: 0,
            }
        }
    }

    impl PluginCore for MockCookiePlugin {
        type Route = String;
        type Settings = ();
        type Message = ();
        type TabState = ();

        fn id(&self) -> &'static str {
            self.id
        }

        fn name(&self) -> &'static str {
            self.name
        }

        fn init(
            &mut self,
            ctx: &PluginContext,
            _settings: Self::Settings,
            _tabs: &mut PluginTabStore<Self::TabState>,
        ) -> PluginTask<Self::Message> {
            let specs = self.cookie_domains();
            self.store = SharedCookieStore::load_from_path(
                ctx.plugin_data_dir.join("cookies.json"),
                self.domain,
                &specs,
            );
            PluginTask::none()
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("{}://{route}", self.id)),
                default_title: format!("{}: {route}", self.name),
                icon: "🍪".to_string(),
                display_type: self.name.to_string(),
            }
        }

        fn parse_url(
            &mut self,
            _input: &str,
            _active: Option<&Self::Route>,
            _priv: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            None
        }

        fn update(
            &mut self,
            _ctx: crate::plugin::PluginUpdateContext,
            _state: crate::plugin::PluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> crate::plugin::PluginOutcome<Self::Route, Self::Message> {
            crate::plugin::PluginOutcome::none()
        }

        fn cookie_store(&self) -> Option<SharedCookieStore> {
            Some(self.store.clone())
        }

        fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
            vec![CookieDomainSpec::new(self.domain)]
        }

        fn on_cookies_updated(&mut self) {
            self.updated_count += 1;
        }
    }

    fn create_gecko_fixture(dir: &Path) {
        std::fs::create_dir_all(dir).expect("gecko dir");
        std::fs::write(
            dir.join("compatibility.ini"),
            "[Compatibility]\nLastVersion=139.0_20260501000000/20260501000000\n",
        )
        .expect("compat ini");
        let conn = rusqlite::Connection::open(dir.join("cookies.sqlite")).expect("open gecko db");
        conn.execute_batch(
            "CREATE TABLE moz_cookies (
                id INTEGER PRIMARY KEY,
                name TEXT,
                value TEXT,
                host TEXT,
                path TEXT,
                expiry INTEGER,
                isSecure INTEGER
            );
            INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure) VALUES
                ('cf_clearance', 'gecko_alpha_cf', '.alpha.example', '/', 1999999999, 1),
                ('alpha_sess', 'gecko_alpha_acct', '.alpha.example', '/', 1999999999, 1),
                ('ignored_tok', 'should_drop', '.unrelated.example', '/', 1999999999, 1);",
        )
        .expect("seed gecko db");
    }

    fn create_chromium_fixture(browser_root: &Path) {
        let def_dir = browser_root.join("Default");
        std::fs::create_dir_all(&def_dir).expect("chromium default dir");
        std::fs::write(browser_root.join("Last Version"), "136.0.7103.92\n").expect("last version");
        let conn = rusqlite::Connection::open(def_dir.join("Cookies")).expect("open chromium db");
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
            INSERT INTO meta (key, value) VALUES ('version', '20');
            CREATE TABLE cookies (
                host_key TEXT,
                name TEXT,
                value TEXT,
                encrypted_value BLOB,
                path TEXT,
                expires_utc INTEGER,
                is_secure INTEGER
            );
            INSERT INTO cookies (host_key, name, value, encrypted_value, path, expires_utc, is_secure) VALUES
                ('.beta.example', 'cf_clearance', 'chrome_beta_cf', X'', '/', 13900000000000000, 1),
                ('.beta.example', 'beta_login', 'chrome_beta_acct', X'', '/', 13900000000000000, 1),
                ('.other.example', 'other_tok', 'should_drop', X'', '/', 13900000000000000, 1);",
        )
        .expect("seed chromium db");
    }

    #[tokio::test]
    async fn test_slice1_privacy_policy_multi_plugin_cookie_isolation_async_io_and_inspector_vm() {
        let sandbox = TestSandbox::new("settings_ctrl_privacy_cookies_slice1");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let mut router = RuntimeRouter::new()
            .with_plugin(MockCookiePlugin::new("alpha", "Alpha", "alpha.example"))
            .with_plugin(MockCookiePlugin::new("beta", "Beta", "beta.example"));
        let _ = router.init_all(ctrl.profile(), ctrl.shell_settings());

        // 1. Policy toggle & default_user_agent editing/reset persist to shell.json
        assert!(!ctrl.shell_settings().use_account_cookies_in_private_tabs);
        assert_eq!(ctrl.shell_settings().default_user_agent, DEFAULT_SHELL_USER_AGENT);

        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs(true),
                false,
            ),
            &mut router,
        );
        let custom_ua = "Mozilla/5.0 (X11; Linux x86_64) CustomTestBrowser/1.0";
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetDefaultUserAgent(custom_ua.to_string()),
                false,
            ),
            &mut router,
        );

        let reloaded = ctrl.reload_from_io();
        assert!(reloaded.shell_settings().use_account_cookies_in_private_tabs);
        assert_eq!(reloaded.shell_settings().default_user_agent, custom_ua);

        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ResetDefaultUserAgent, false),
            &mut router,
        );
        assert_eq!(
            ctrl.reload_from_io().shell_settings().default_user_agent,
            DEFAULT_SHELL_USER_AGENT
        );

        // 2. Global "All Enabled Plugins" clipboard import (Netscape cookies.txt without UA):
        //    - Emits ClipboardReadRequest
        //    - Routes alpha.example ONLY to alpha/cookies.json and beta.example ONLY to beta/cookies.json
        //    - Surfaces has_unverified_clearance_ua warning until domain UA is set!
        assert_eq!(
            ctrl.privacy_cookies_view_model(&router).import_scope,
            ALL_PLUGINS_COOKIE_SCOPE
        );
        let paste_out = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::PasteAndImportCookies, false),
            &mut router,
        );
        let clip_req = paste_out
            .clipboard_read
            .expect("PasteAndImportCookies must emit ClipboardReadRequest");
        let cookies_txt = concat!(
            "# Netscape HTTP Cookie File\n",
            ".alpha.example\tTRUE\t/\tTRUE\t1999999999\tcf_clearance\ttxt_alpha_cf\n",
            ".beta.example\tTRUE\t/\tTRUE\t1999999999\tbeta_token\ttxt_beta_tok\n",
            ".stranger.example\tTRUE\t/\tTRUE\t1999999999\tleak\tnope\n",
        );
        let clip_ev = (clip_req.on_read)(ClipboardReadData {
            text: Some(cookies_txt.to_string()),
            image_png: None,
        });
        let _ = ctrl.handle(clip_ev, &mut router);

        let alpha_cookie_file = ctrl
            .profile()
            .plugin_context_for("alpha", ctrl.shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let beta_cookie_file = ctrl
            .profile()
            .plugin_context_for("beta", ctrl.shell_settings())
            .plugin_data_dir
            .join("cookies.json");
        let alpha_disk = std::fs::read_to_string(&alpha_cookie_file).expect("alpha/cookies.json");
        let beta_disk = std::fs::read_to_string(&beta_cookie_file).expect("beta/cookies.json");
        assert!(alpha_disk.contains("txt_alpha_cf"));
        assert!(!alpha_disk.contains("txt_beta_tok"));
        assert!(!alpha_disk.contains("stranger.example"));
        assert!(beta_disk.contains("txt_beta_tok"));
        assert!(!beta_disk.contains("txt_alpha_cf"));
        assert_eq!(router.plugin::<MockCookiePlugin>("alpha").unwrap().updated_count, 1);
        assert_eq!(router.plugin::<MockCookiePlugin>("beta").unwrap().updated_count, 1);

        // 3. Missing-UA warning appears on alpha.example (cf_clearance from cookies.txt without UA)
        //    and clears once per-domain User-Agent is set!
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SelectCookieInspectorPlugin("alpha".to_string()),
                false,
            ),
            &mut router,
        );
        let vm_before_ua = ctrl.privacy_cookies_view_model(&router);
        assert_eq!(vm_before_ua.active_plugin_id.as_deref(), Some("alpha"));
        assert_eq!(vm_before_ua.active_domain.as_deref(), Some("alpha.example"));
        assert!(
            vm_before_ua.active_domain_has_unverified_clearance_ua,
            "cf_clearance imported from cookies.txt without UA must flag missing-UA warning"
        );

        let domain_ua = "Mozilla/5.0 (X11; Linux x86_64; rv:139.0) Gecko/20100101 Firefox/139.0";
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SetCookieDomainUserAgent {
                    plugin_id: "alpha".to_string(),
                    domain_key: "alpha.example".to_string(),
                    user_agent: domain_ua.to_string(),
                },
                false,
            ),
            &mut router,
        );
        let vm_after_ua = ctrl.privacy_cookies_view_model(&router);
        assert!(!vm_after_ua.active_domain_has_unverified_clearance_ua);
        assert_eq!(vm_after_ua.active_domain_user_agent_draft, domain_ua);

        // 4. Access <-> Account toggle, single cookie delete, domain clear, and plugin clear
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::SelectCookieInspectorPlugin("beta".to_string()),
                false,
            ),
            &mut router,
        );
        let vm_beta = ctrl.privacy_cookies_view_model(&router);
        assert_eq!(vm_beta.cookies.len(), 1);
        assert_eq!(vm_beta.cookies[0].name, "beta_token");
        assert_eq!(vm_beta.cookies[0].class, CookieClass::Account);

        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::ToggleCookieClass {
                    plugin_id: "beta".to_string(),
                    domain_key: "beta.example".to_string(),
                    cookie_name: "beta_token".to_string(),
                },
                false,
            ),
            &mut router,
        );
        let vm_beta_toggled = ctrl.privacy_cookies_view_model(&router);
        assert_eq!(vm_beta_toggled.cookies[0].class, CookieClass::Access);
        assert!(vm_beta_toggled.cookies[0].class_overridden);

        // Clear alpha domain leaves beta untouched
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::ClearCookieDomain {
                    plugin_id: "alpha".to_string(),
                    domain_key: "alpha.example".to_string(),
                },
                false,
            ),
            &mut router,
        );
        assert!(
            router
                .plugin::<MockCookiePlugin>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins
                .is_empty()
        );
        assert_eq!(
            router
                .plugin::<MockCookiePlugin>("beta")
                .unwrap()
                .store
                .snapshot()
                .origins
                .len(),
            1
        );

        // 5. Global Import from Local Browser (with sandbox Gecko + Chromium DBs) + async OsSettingsIo file/DB path
        let gecko_dir = sandbox.path().join("browsers/firefox-prof");
        let chrome_root = sandbox.path().join("browsers/google-chrome");
        create_gecko_fixture(&gecko_dir);
        create_chromium_fixture(&chrome_root);

        ctrl.set_sandbox_browser_dirs(vec![gecko_dir.clone(), chrome_root.clone()]);
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ImportCookiesFromLocalBrowser, false),
            &mut router,
        );

        let alpha_snap = router
            .plugin::<MockCookiePlugin>("alpha")
            .unwrap()
            .store
            .snapshot();
        let beta_snap = router
            .plugin::<MockCookiePlugin>("beta")
            .unwrap()
            .store
            .snapshot();
        assert_eq!(
            alpha_snap.origins["alpha.example"].cookies["cf_clearance"].value,
            "gecko_alpha_cf"
        );
        assert!(alpha_snap.origins["alpha.example"].ua_verified);
        assert!(!alpha_snap.origins.contains_key("beta.example"));
        assert!(!alpha_snap.origins.contains_key("unrelated.example"));

        assert_eq!(
            beta_snap.origins["beta.example"].cookies["cf_clearance"].value,
            "chrome_beta_cf"
        );
        assert!(beta_snap.origins["beta.example"].ua_verified);
        assert!(!beta_snap.origins.contains_key("alpha.example"));
        assert!(!beta_snap.origins.contains_key("other.example"));

        // Verify OsSettingsIo non-blocking async file & browser DB completion futures too!
        let mut async_ctrl = SettingsController::load_with_io(
            ctrl.profile().clone(),
            Box::new(OsSettingsIo),
        );
        let curl_file = sandbox.path().join("exported.curl");
        std::fs::write(
            &curl_file,
            "curl 'https://alpha.example/thread/1' -H 'User-Agent: AsyncCurlUA/2.0' -H 'Cookie: cf_clearance=async_file_cf'",
        )
        .expect("write curl file");
        let file_out = async_ctrl.handle(
            SettingsEvent::cookie_import_file_picked(Some(curl_file)),
            &mut router,
        );
        let file_ev = file_out
            .async_task
            .expect("OsSettingsIo file import must run off the UI thread")
            .await;
        let _ = async_ctrl.handle(file_ev, &mut router);
        assert_eq!(
            router
                .plugin::<MockCookiePlugin>("alpha")
                .unwrap()
                .store
                .snapshot()
                .origins["alpha.example"]
                .cookies["cf_clearance"]
                .value,
            "async_file_cf"
        );
    }
}
