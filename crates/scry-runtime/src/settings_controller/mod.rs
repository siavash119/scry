use std::collections::HashMap;
use std::future::Future;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use scry_core::{
    CompiledKeybinds, CompiledPluginKeybinds, CookieDomainSpec, CookieImportSource, CustomColors,
    DockablePanelPrefs, ImageScalingMode, KeySequenceState, MIN_SETTINGS_WINDOW_HEIGHT,
    MIN_SETTINGS_WINDOW_WIDTH, PluginKeybindSpec, SettingsBundle, ShellCommand, ShellSettings,
    SidebarTabStyle, default_stream_keybind_specs, resolve_theme_colors,
};

use crate::cookies::{BrowserCookieImportReport, PluginCookieTarget};
use crate::plugin::{
    AuthRecoveryRequest, AuthRecoveryResolution, ClipboardPayload, ClipboardReadRequest,
};
use crate::profile::{
    ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking,
    resolve_browser_binary_in_dirs, resolve_browser_binary_on_path,
};
use crate::route::SettingsStatus;
use crate::settings_spec::SettingsSectionSpec;

mod display_media;
mod keybinds;
mod privacy_cookies;
mod profile_backup;
mod search;

use display_media::ColorDraftKey;
use privacy_cookies::{load_browser_cookies_sync, load_cookie_import_file_sync};

pub use keybinds::{
    ActiveKeybindRecording, DEFAULT_KEYBIND_RECORD_TIMEOUT, KeybindDraftKey, KeybindScopeFilter,
    KeybindTarget, RecordingTarget, UNIFIED_FEED_KEYBIND_SCOPE,
};
pub use privacy_cookies::ALL_PLUGINS_COOKIE_SCOPE;
pub use profile_backup::{PluginSettingsSummary, ProfilePathKind};
pub use search::{
    SettingsSearchAction, SettingsSearchGroup, SettingsSearchResults, SettingsSearchState,
    ordered_search_sections, settings_section_display_title,
};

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


pub fn normalize_settings_section_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("chan:screenshots") {
        "screenshots".to_string()
    } else if trimmed.eq_ignore_ascii_case("media_playback")
        || trimmed.eq_ignore_ascii_case("media-playback")
    {
        "media".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Returns the ordered list of left-rail section identifiers for keyboard section cycling.
pub fn ordered_settings_sections(
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
) -> Vec<String> {
    let mut out = vec![
        "appearance".to_string(),
        "media".to_string(),
        "screenshots".to_string(),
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

#[derive(Debug, Default, Clone, Copy)]
struct ShellSettingsPresence {
    explicit_screenshots: bool,
    explicit_post_font_size: bool,
}

/// Toolkit-independent messages emitted by `SettingsWindow` / `SettingsTab` controls.
#[derive(Debug, Clone)]
pub enum ShellSettingsMessage {
    SelectSection(String),
    SetSettingsSearchQuery(String),
    ShowSettingsSearchResults,
    ClearSettingsSearch,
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
    IncreasePostFontSize,
    DecreasePostFontSize,
    ResetPostFontSize,
    ResetDisplayAndTypography,
    SetGlobalTheme(String),
    LoadPresetIntoGlobalCustom(String),
    SetCustomColorField {
        field: String,
        value: String,
    },
    ToggleKeepSidebarGlobal(bool),
    SetSidebarTabStyle(SidebarTabStyle),
    SetTimestampDisplayMode(scry_core::TimestampDisplayMode),
    SetImageScalingMode(ImageScalingMode),
    SetMediaResidencyPolicy(scry_core::MediaResidencyPolicy),
    SetMediaPinScope(scry_core::MediaPinScope),
    StepMediaWarmBudgetMib(i32),
    SetMediaWarmBudgetInput(String),
    CommitMediaWarmBudgetInput,
    ResetMediaResidency,
    PurgeMediaCaches,
    SetUnifiedFeedCardWidthMode(Option<scry_core::CardWidthMode>),
    StepUnifiedFeedMaxCardWidth(i32),
    SetUnifiedFeedMaxCardWidthInput(String),
    CommitUnifiedFeedMaxCardWidthInput,
    ResetUnifiedFeedCardWidth,
    ToggleUnifiedFeedMediaOnly,
    SetUnifiedFeedFilterDraftAction(scry_core::FeedFilterAction),
    SetUnifiedFeedFilterDraftPattern(String),
    AddUnifiedFeedFilterRule,
    ToggleUnifiedFeedFilterRule(usize),
    RemoveUnifiedFeedFilterRule(usize),
    ClearUnifiedFeedFilterRules,
    SetUnifiedFeedFilterRulesText(String),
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
    SetKeybindSearchQuery(String),
    ToggleKeybindModifiedOnly(bool),
    SelectKeybindScopeFilter(KeybindScopeFilter),
    UpdateKeybindDraft {
        target: KeybindDraftKey,
        raw_csv: String,
    },
    CommitKeybindDraft(KeybindDraftKey),
    BlurKeybindDraft(KeybindDraftKey),
    CancelKeybindDraft(KeybindDraftKey),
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
    StartRecordingKeybind(KeybindDraftKey),
    CommitRecordingKeybind,
    CancelRecordingKeybind,
    RequestResetAllKeybindings,
    SetFallbackBrowser(String),
    SetShortProtocolsText(String),
    ResetShortProtocols,
    SetGlobalArchiveRetentionPolicy(scry_core::RetentionPolicy),
    StepGlobalRollingMaxAgeDays(i32),
    SetGlobalRollingMaxAgeDaysInput(String),
    StepGlobalRollingMaxSizeMib(i32),
    SetGlobalRollingMaxSizeMibInput(String),
    ToggleGlobalArchiveFullMedia(bool),
    SetGlobalRollingCacheDirInput(String),
    SaveGlobalRollingCacheDir,
    ResetGlobalRollingCacheDir,
    SetGlobalSavedMediaDirInput(String),
    SaveGlobalSavedMediaDir,
    ResetGlobalSavedMediaDir,
    ClearAppRollingCache,
    ResetGlobalArchiveSettings,
    SetExternalPlayerCommand(String),
    ResetExternalPlayerCommand,
    SetYtDlpCommand(String),
    ResetYtDlpCommand,
    ResetExternalPlaybackCommands,
    ClearClosedHistory,
    ToggleUseAccountCookiesInPrivateTabs(bool),
    SetDesktopNotifications(scry_core::DesktopNotificationMode),
    SetDefaultUserAgent(String),
    ResetDefaultUserAgent,
    SelectCookieImportScope(String),
    SelectCookieImportSource(CookieImportSource),
    CustomBrowserProfileDirChanged(String),
    SaveCustomBrowserProfileDir,
    BrowseCustomBrowserProfileDir,
    ResetCustomBrowserProfileDir,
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
    ToggleScreenshotSaveToDisk(bool),
    ToggleScreenshotCopyToClipboard(bool),
    SetScreenshotStorageMode(scry_core::ScreenshotStorageMode),
    ScreenshotsDirChanged(String),
    SaveScreenshotsDir,
    BrowseScreenshotsDir,
    OpenScreenshotsFolder,
    ResetScreenshotsDir,
    ToggleScreenshotCustomRenderWidth(bool),
    StepScreenshotRenderWidth(i32),
    SetScreenshotRenderWidthInput(String),
    CommitScreenshotRenderWidthInput,
    ResetScreenshotRenderWidth,
    ScreenshotFilenameTemplateChanged {
        field: String,
        value: String,
    },
    SaveScreenshotFilenameConfig,
    ResetScreenshotFilenameConfig,
    ResetScreenshotSettings,
}

/// Recorded external browser launch in sandboxed/in-memory profiles for deterministic verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalLaunchRecord {
    pub url: String,
    pub browser_command: Option<String>,
}

/// Toolkit-free native file/folder dialog request emitted by [`SettingsController`] when running
/// against a non-sandboxed OS filesystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsPickerKind {
    BackupFile { default_path: PathBuf },
    ExportFile { default_path: PathBuf },
    ImportFile { default_path: PathBuf },
    CookieImportFile { start_dir: PathBuf },
    CustomBrowserProfileDir { start_dir: PathBuf },
    ProfilePath {
        kind: ProfilePathKind,
        start: PathBuf,
    },
    ScreenshotsDirectory { start: PathBuf },
    SaveScreenshotAs {
        tab_id: scry_core::TabId,
        default_path: PathBuf,
    },
    SaveMediaAs {
        export_id: u64,
        default_path: PathBuf,
    },
    ExportArchiveAs {
        url: String,
        format: crate::agent_bridge::ArchiveExportFormat,
        default_path: PathBuf,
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
    CustomBrowserProfileDirPicked(Option<PathBuf>),
    CookieClipboardRead(Option<String>),
    ProfilePathPicked {
        kind: ProfilePathKind,
        path: Option<PathBuf>,
    },
    ScreenshotsDirPicked(Option<PathBuf>),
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
    AuthRecoveryClipboardRead(Box<(String, AuthRecoveryRequest, Option<String>)>),
    AuthRecoveryBrowserCookiesLoaded(
        Box<(String, AuthRecoveryRequest, BrowserCookieImportReport)>,
    ),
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

    pub fn custom_browser_profile_dir_picked(path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::CustomBrowserProfileDirPicked(path))
    }

    pub fn profile_path_picked(kind: ProfilePathKind, path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::ProfilePathPicked { kind, path })
    }

    pub fn screenshots_dir_picked(path: Option<PathBuf>) -> Self {
        Self(SettingsEventInner::ScreenshotsDirPicked(path))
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
    pub unfocus_inputs: bool,
    pub purge_media_caches: bool,
    pub auth_recovery_resolutions: Vec<(String, AuthRecoveryResolution)>,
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
            .field("unfocus_inputs", &self.unfocus_inputs)
            .field("purge_media_caches", &self.purge_media_caches)
            .field("auth_recovery_resolutions", &self.auth_recovery_resolutions)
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
            unfocus_inputs: false,
            purge_media_caches: false,
            auth_recovery_resolutions: Vec::new(),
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
    fn legacy_shared_keybind_migrations(
        &self,
    ) -> Vec<(&str, &'static [(&'static str, &'static str)])> {
        Vec::new()
    }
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
    fn plugin_cookie_domains(&self, _plugin_id: &str) -> Vec<scry_core::CookieDomainSpec> {
        Vec::new()
    }
    fn notify_plugin_cookies_updated(&mut self, _plugin_id: &str) {}
    fn sync_shell_settings(&mut self, _settings: &ShellSettings) {}
    fn enabled_plugin_cookie_targets(
        &self,
        _settings: &ShellSettings,
        _is_standalone: bool,
    ) -> Vec<PluginCookieTarget> {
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
    fn pick_custom_browser_profile_dir(&self, start_dir: PathBuf) -> PickerAction;
    fn pick_profile_path(&self, kind: ProfilePathKind, start: PathBuf) -> PickerAction;
    fn pick_screenshots_dir(&self, start: PathBuf) -> PickerAction;
    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload>;
    fn load_browser_cookies(
        &self,
        source: CookieImportSource,
        explicit_dirs: Option<Vec<PathBuf>>,
        sandbox_dirs: Vec<PathBuf>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport>;
    fn open_folder(&mut self, folder: PathBuf) -> Result<(), String>;
    fn launch_external_url(&mut self, url: &str, fallback_cmd: Option<&str>);
    fn opened_folders(&self) -> &[PathBuf];
    fn external_urls_launched(&self) -> &[String];
    fn external_launches(&self) -> &[ExternalLaunchRecord];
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

    fn pick_custom_browser_profile_dir(&self, start_dir: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::CustomBrowserProfileDir { start_dir })
    }

    fn pick_profile_path(&self, kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::ProfilePath { kind, start })
    }

    fn pick_screenshots_dir(&self, start: PathBuf) -> PickerAction {
        PickerAction::Request(SettingsPickerKind::ScreenshotsDirectory { start })
    }

    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload> {
        SettingsIoFuture::Async(Box::pin(async move {
            tokio::task::spawn_blocking(move || load_cookie_import_file_sync(path, &domain_specs))
                .await
                .map_err(|e| format!("Background cookie file import failed: {e}"))?
        }))
    }

    fn load_browser_cookies(
        &self,
        source: CookieImportSource,
        explicit_dirs: Option<Vec<PathBuf>>,
        sandbox_dirs: Vec<PathBuf>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport> {
        SettingsIoFuture::Async(Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                load_browser_cookies_sync(
                    source,
                    explicit_dirs,
                    sandbox_dirs,
                    &domain_specs,
                    is_sandboxed,
                )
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

    fn external_launches(&self) -> &[ExternalLaunchRecord] {
        &[]
    }
}

#[derive(Debug, Clone, Default)]
struct SandboxedFsIo {
    opened_folders: Vec<PathBuf>,
    external_urls: Vec<String>,
    external_launches: Vec<ExternalLaunchRecord>,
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

    fn pick_custom_browser_profile_dir(&self, _start_dir: PathBuf) -> PickerAction {
        PickerAction::Immediate(None)
    }

    fn pick_profile_path(&self, _kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn pick_screenshots_dir(&self, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload> {
        SettingsIoFuture::Immediate(load_cookie_import_file_sync(path, &domain_specs))
    }

    fn load_browser_cookies(
        &self,
        source: CookieImportSource,
        explicit_dirs: Option<Vec<PathBuf>>,
        sandbox_dirs: Vec<PathBuf>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport> {
        SettingsIoFuture::Immediate(Ok(load_browser_cookies_sync(
            source,
            explicit_dirs,
            sandbox_dirs,
            &domain_specs,
            is_sandboxed,
        )))
    }

    fn open_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        let _ = std::fs::create_dir_all(&folder);
        self.opened_folders.push(folder);
        Ok(())
    }

    fn launch_external_url(&mut self, url: &str, fallback_cmd: Option<&str>) {
        self.external_urls.push(url.to_string());
        self.external_launches.push(ExternalLaunchRecord {
            url: url.to_string(),
            browser_command: fallback_cmd.map(str::to_string),
        });
    }

    fn opened_folders(&self) -> &[PathBuf] {
        &self.opened_folders
    }

    fn external_urls_launched(&self) -> &[String] {
        &self.external_urls
    }

    fn external_launches(&self) -> &[ExternalLaunchRecord] {
        &self.external_launches
    }
}

#[derive(Debug, Clone, Default)]
struct InMemorySettingsIo {
    files: Arc<Mutex<HashMap<PathBuf, String>>>,
    opened_folders: Vec<PathBuf>,
    external_urls: Vec<String>,
    external_launches: Vec<ExternalLaunchRecord>,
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

    fn pick_custom_browser_profile_dir(&self, _start_dir: PathBuf) -> PickerAction {
        PickerAction::Immediate(None)
    }

    fn pick_profile_path(&self, _kind: ProfilePathKind, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn pick_screenshots_dir(&self, start: PathBuf) -> PickerAction {
        PickerAction::Immediate(Some(start))
    }

    fn load_cookie_import_file(
        &self,
        path: PathBuf,
        domain_specs: Vec<CookieDomainSpec>,
    ) -> SettingsIoFuture<CookieFileImportPayload> {
        SettingsIoFuture::Immediate(load_cookie_import_file_sync(path, &domain_specs))
    }

    fn load_browser_cookies(
        &self,
        source: CookieImportSource,
        explicit_dirs: Option<Vec<PathBuf>>,
        sandbox_dirs: Vec<PathBuf>,
        domain_specs: Vec<CookieDomainSpec>,
        is_sandboxed: bool,
    ) -> SettingsIoFuture<BrowserCookieImportReport> {
        SettingsIoFuture::Immediate(Ok(load_browser_cookies_sync(
            source,
            explicit_dirs,
            sandbox_dirs,
            &domain_specs,
            is_sandboxed,
        )))
    }

    fn open_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        self.opened_folders.push(folder);
        Ok(())
    }

    fn launch_external_url(&mut self, url: &str, fallback_cmd: Option<&str>) {
        self.external_urls.push(url.to_string());
        self.external_launches.push(ExternalLaunchRecord {
            url: url.to_string(),
            browser_command: fallback_cmd.map(str::to_string),
        });
    }

    fn opened_folders(&self) -> &[PathBuf] {
        &self.opened_folders
    }

    fn external_urls_launched(&self) -> &[String] {
        &self.external_urls
    }

    fn external_launches(&self) -> &[ExternalLaunchRecord] {
        &self.external_launches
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
    compiled_scoped_stream_keybinds: scry_core::CompiledScopedKeybinds,
    key_seq_state: KeySequenceState,
    cached_global_colors: CustomColors,
    cached_plugin_colors: HashMap<String, CustomColors>,
    is_window_open: bool,
    window_section: String,
    window_search: SettingsSearchState,
    tab_search: SettingsSearchState,
    backup_path_draft: String,
    status: Option<SettingsStatus>,
    profile_config_dir_draft: String,
    profile_data_dir_draft: String,
    profile_session_file_draft: String,
    pending_reset: Option<PendingSettingsReset>,
    custom_color_drafts: HashMap<ColorDraftKey, String>,
    keybind_drafts: HashMap<KeybindDraftKey, String>,
    recording_keybind: Option<ActiveKeybindRecording>,
    keybind_filter_query: String,
    keybind_modified_only: bool,
    keybind_scope_filter: KeybindScopeFilter,
    fallback_browser_draft: String,
    short_protocols_draft: String,
    short_protocols_error: Option<String>,
    archive_rolling_max_age_draft: String,
    archive_rolling_max_size_draft: String,
    rolling_cache_dir_draft: String,
    saved_media_dir_draft: String,
    cached_rolling_cache_stats: crate::rolling_cache::AppRollingCacheStats,
    external_player_draft: String,
    yt_dlp_draft: String,
    media_warm_budget_draft: String,
    unified_feed_max_card_width_draft: String,
    screenshot_render_width_draft: String,
    default_user_agent_draft: String,
    cookie_import_scope: String,
    custom_browser_profile_dir_draft: String,
    cookie_import_domain_draft: String,
    cookie_import_text_draft: String,
    cookie_inspector_plugin_id: Option<String>,
    cookie_inspector_domain: Option<String>,
    domain_user_agent_drafts: HashMap<(String, String), String>,
    screenshots_dir_draft: String,
    screenshot_filename_drafts: scry_core::ScreenshotFilenameConfig,
    uf_filter_draft_action: scry_core::FeedFilterAction,
    uf_filter_draft_pattern: String,
    uf_filter_rules_text_draft: String,
    uf_filter_rules_text_error: Option<String>,
    compiled_uf_filter_rules: Vec<(scry_core::FeedFilterRule, crate::text_matcher::CompiledTextMatcher)>,
    sandbox_browser_dirs: Vec<PathBuf>,
    sandbox_path_dirs: Option<Vec<PathBuf>>,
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
        Self::load(ShellProfile::sandboxed("scry", "scry", false, root))
    }

    /// Creates a fast, zero-disk-I/O [`SettingsController`] backed by a virtual in-memory filesystem.
    pub fn in_memory() -> Self {
        let profile =
            ShellProfile::sandboxed("scry-mem", "scry Memory", false, "/scry-in-memory");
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

    /// Re-runs two-stage bootstrap loading and applies registered plugins' legacy shared keybind
    /// migrations onto the reloaded [`SettingsController`].
    pub fn reload_from_io_with_host(&self, host: &mut impl SettingsPluginHost) -> Self {
        let mut reloaded = self.reload_from_io();
        let _ = reloaded.apply_plugin_keybind_migrations(host);
        reloaded
    }

    /// Applies [`ShellSettings::migrate_plugin_shared_keybinds`] across every registered plugin in
    /// `host`, recompiling stream/plugin keybinds and persisting `shell.json` when any legacy keys
    /// were migrated or pruned.
    pub fn apply_plugin_keybind_migrations(&mut self, host: &mut impl SettingsPluginHost) -> bool {
        let prev = self.settings.clone();
        for (pid, mappings) in host.legacy_shared_keybind_migrations() {
            self.settings.migrate_plugin_shared_keybinds(pid, mappings);
        }
        if self.settings != prev {
            self.recompile_stream_keybinds();
            host.recompile_plugin_keybinds(&self.settings);
            self.persist_shell_settings();
            true
        } else {
            false
        }
    }

    fn load_with_io(mut profile: ShellProfile, io: Box<dyn SettingsIo>) -> Self {
        let (mut settings, presence) =
            Self::load_effective_shell_settings(&profile, io.as_ref());
        profile.apply_shell_path_overrides(&settings);
        let mut migrated_legacy_chan = false;
        if !presence.explicit_screenshots || !presence.explicit_post_font_size {
            let chan_cfg_path = profile.config_dir.join("plugins").join("chan.json");
            if let Some(chan_raw) = io.read_text_file(&chan_cfg_path)
                && let Ok(chan_val) = serde_json::from_str::<serde_json::Value>(&chan_raw)
            {
                if !presence.explicit_screenshots
                    && settings.migrate_legacy_chan_plugin_json(&chan_val)
                {
                    migrated_legacy_chan = true;
                }
                if !presence.explicit_post_font_size
                    && settings.migrate_legacy_chan_post_font_size(&chan_val)
                {
                    migrated_legacy_chan = true;
                }
            }
        }
        let x_cfg_path = profile.config_dir.join("plugins").join("x.json");
        if let Some(raw_x) = io.read_text_file(&x_cfg_path)
            && let Ok(mut x_val) = serde_json::from_str::<serde_json::Value>(&raw_x)
        {
            let (shell_changed, x_cleaned) = settings.migrate_legacy_x_player_settings(&mut x_val);
            if shell_changed && let Ok(shell_json) = settings.to_json_pretty() {
                io.write_text_file(&profile.shell_settings_path(), &shell_json);
            }
            if x_cleaned && let Ok(cleaned_x_json) = serde_json::to_string_pretty(&x_val) {
                io.write_text_file(&x_cfg_path, &cleaned_x_json);
            }
        }
        let compiled_keybinds = CompiledKeybinds::from_overrides(&settings.shell_keybinds);
        let compiled_scoped_stream_keybinds = scry_core::CompiledScopedKeybinds::compile(
            &default_stream_keybind_specs(),
            &settings.stream_keybinds,
        );
        let compiled_stream_keybinds = compiled_scoped_stream_keybinds.tab_map.clone();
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
        let short_protocols_draft =
            scry_core::format_short_protocols_text(&settings.short_protocols);
        let archive_rolling_max_age_draft = settings.archive.rolling_max_age_days.to_string();
        let archive_rolling_max_size_draft = settings.archive.rolling_max_size_mib.to_string();
        let rolling_cache_dir_draft = profile
            .effective_rolling_cache_root(&settings)
            .to_string_lossy()
            .into_owned();
        let saved_media_dir_draft = profile
            .effective_saved_media_dir(&settings)
            .to_string_lossy()
            .into_owned();
        let cached_rolling_cache_stats = crate::rolling_cache::inspect_app_rolling_cache(
            &profile.effective_rolling_cache_root(&settings),
        );
        let external_player_draft = settings.external_player_command.clone();
        let yt_dlp_draft = if settings.yt_dlp_command == scry_core::DEFAULT_YT_DLP_COMMAND {
            String::new()
        } else {
            settings.yt_dlp_command.clone()
        };
        let media_warm_budget_draft =
            scry_core::normalize_media_warm_budget_mib(settings.media_warm_budget_mib).to_string();
        let unified_feed_max_card_width_draft =
            settings.unified_feed_max_card_width.clamp(320, 2400).to_string();
        let screenshot_render_width_draft =
            scry_core::normalize_screenshot_render_width(settings.screenshot_render_width)
                .unwrap_or(scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET)
                .to_string();
        let default_user_agent_draft = settings.default_user_agent.clone();
        let screenshots_dir_draft = profile
            .effective_screenshots_dir(&settings)
            .to_string_lossy()
            .into_owned();
        let screenshot_filename_drafts = settings.screenshot_filename_config.clone();
        let custom_browser_profile_dir_draft = match &settings.cookie_import_source {
            CookieImportSource::CustomDir(p) => p.to_string_lossy().into_owned(),
            _ => String::new(),
        };

        let mut ctrl = Self {
            profile,
            settings,
            compiled_keybinds,
            compiled_stream_keybinds,
            compiled_scoped_stream_keybinds,
            key_seq_state: KeySequenceState::default(),
            cached_global_colors,
            cached_plugin_colors,
            is_window_open: false,
            window_section: "appearance".to_string(),
            window_search: SettingsSearchState::default(),
            tab_search: SettingsSearchState::default(),
            backup_path_draft,
            status: None,
            profile_config_dir_draft,
            profile_data_dir_draft,
            profile_session_file_draft,
            pending_reset: None,
            custom_color_drafts: HashMap::new(),
            keybind_drafts: HashMap::new(),
            recording_keybind: None,
            keybind_filter_query: String::new(),
            keybind_modified_only: false,
            keybind_scope_filter: KeybindScopeFilter::All,
            fallback_browser_draft,
            short_protocols_draft,
            short_protocols_error: None,
            archive_rolling_max_age_draft,
            archive_rolling_max_size_draft,
            rolling_cache_dir_draft,
            saved_media_dir_draft,
            cached_rolling_cache_stats,
            external_player_draft,
            yt_dlp_draft,
            media_warm_budget_draft,
            unified_feed_max_card_width_draft,
            screenshot_render_width_draft,
            default_user_agent_draft,
            cookie_import_scope: ALL_PLUGINS_COOKIE_SCOPE.to_string(),
            custom_browser_profile_dir_draft,
            cookie_import_domain_draft: String::new(),
            cookie_import_text_draft: String::new(),
            cookie_inspector_plugin_id: None,
            cookie_inspector_domain: None,
            domain_user_agent_drafts: HashMap::new(),
            screenshots_dir_draft,
            screenshot_filename_drafts,
            uf_filter_draft_action: scry_core::FeedFilterAction::default(),
            uf_filter_draft_pattern: String::new(),
            uf_filter_rules_text_draft: String::new(),
            uf_filter_rules_text_error: None,
            compiled_uf_filter_rules: Vec::new(),
            sandbox_browser_dirs: Vec::new(),
            sandbox_path_dirs: None,
            sandbox_cookie_import_file: None,
            color_revision: 1,
            io,
        };
        ctrl.recompile_unified_feed_filter_rules();
        ctrl.sync_unified_feed_filter_rules_text();
        if migrated_legacy_chan {
            ctrl.persist_shell_settings();
        }
        ctrl
    }

    fn parse_shell_settings_from_io(
        path: &Path,
        io: &dyn SettingsIo,
    ) -> (ShellSettings, ShellSettingsPresence) {
        let Some(raw) = io.read_text_file(path) else {
            return (ShellSettings::default(), ShellSettingsPresence::default());
        };
        let presence = serde_json::from_str::<serde_json::Value>(&raw)
            .map(|val| ShellSettingsPresence {
                explicit_screenshots: ShellSettings::json_has_explicit_screenshot_settings(&val),
                explicit_post_font_size: ShellSettings::json_has_explicit_post_font_size(&val),
            })
            .unwrap_or_default();
        let parsed = serde_json::from_str::<ShellSettings>(&raw)
            .unwrap_or_default()
            .normalized();
        (parsed, presence)
    }

    fn load_effective_shell_settings(
        profile: &ShellProfile,
        io: &dyn SettingsIo,
    ) -> (ShellSettings, ShellSettingsPresence) {
        let bootstrap_path = profile.bootstrap_shell_settings_path();
        let (bootstrap, bootstrap_presence) =
            Self::parse_shell_settings_from_io(&bootstrap_path, io);
        if let Some(ref custom_cfg) = bootstrap.custom_config_dir
            && !custom_cfg.as_os_str().is_empty()
            && custom_cfg != &profile.default_config_dir
        {
            let relocated_path = custom_cfg.join("shell.json");
            if io.file_exists(&relocated_path) {
                let (mut relocated, relocated_presence) =
                    Self::parse_shell_settings_from_io(&relocated_path, io);
                if relocated.custom_config_dir.is_none() {
                    relocated.custom_config_dir = Some(custom_cfg.clone());
                }
                if relocated.custom_data_dir.is_none() {
                    relocated.custom_data_dir = bootstrap.custom_data_dir.clone();
                }
                if relocated.custom_session_file.is_none() {
                    relocated.custom_session_file = bootstrap.custom_session_file.clone();
                }
                return (
                    relocated.normalized(),
                    ShellSettingsPresence {
                        explicit_screenshots: relocated_presence.explicit_screenshots
                            || bootstrap_presence.explicit_screenshots,
                        explicit_post_font_size: relocated_presence.explicit_post_font_size
                            || bootstrap_presence.explicit_post_font_size,
                    },
                );
            }
        }
        (bootstrap, bootstrap_presence)
    }

    pub(super) fn clear_all_drafts(&mut self) {
        self.custom_color_drafts.clear();
        self.keybind_drafts.clear();
        self.recording_keybind = None;
        self.domain_user_agent_drafts.clear();
        self.pending_reset = None;
        self.fallback_browser_draft = self
            .settings
            .fallback_browser_command
            .clone()
            .unwrap_or_default();
        self.short_protocols_draft =
            scry_core::format_short_protocols_text(&self.settings.short_protocols);
        self.short_protocols_error = None;
        self.archive_rolling_max_age_draft =
            self.settings.archive.rolling_max_age_days.to_string();
        self.archive_rolling_max_size_draft =
            self.settings.archive.rolling_max_size_mib.to_string();
        self.rolling_cache_dir_draft = self
            .profile
            .effective_rolling_cache_root(&self.settings)
            .to_string_lossy()
            .into_owned();
        self.saved_media_dir_draft = self
            .profile
            .effective_saved_media_dir(&self.settings)
            .to_string_lossy()
            .into_owned();
        self.cached_rolling_cache_stats = crate::rolling_cache::inspect_app_rolling_cache(
            &self.profile.effective_rolling_cache_root(&self.settings),
        );
        self.external_player_draft = self.settings.external_player_command.clone();
        self.yt_dlp_draft = if self.settings.yt_dlp_command == scry_core::DEFAULT_YT_DLP_COMMAND {
            String::new()
        } else {
            self.settings.yt_dlp_command.clone()
        };
        self.media_warm_budget_draft = scry_core::normalize_media_warm_budget_mib(
            self.settings.media_warm_budget_mib,
        )
        .to_string();
        self.unified_feed_max_card_width_draft = self
            .settings
            .unified_feed_max_card_width
            .clamp(320, 2400)
            .to_string();
        self.screenshot_render_width_draft =
            scry_core::normalize_screenshot_render_width(self.settings.screenshot_render_width)
                .unwrap_or(scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET)
                .to_string();
        self.default_user_agent_draft = self.settings.default_user_agent.clone();
        self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
        self.custom_browser_profile_dir_draft = match &self.settings.cookie_import_source {
            CookieImportSource::CustomDir(p) => p.to_string_lossy().into_owned(),
            _ => String::new(),
        };
        self.recompile_unified_feed_filter_rules();
        self.sync_unified_feed_filter_rules_text();
        self.sync_profile_drafts(true);
    }

    pub(super) fn clear_plugin_drafts(&mut self, plugin_id: &str) {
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


    pub fn status(&self) -> Option<&SettingsStatus> {
        self.status.as_ref()
    }

    pub fn pending_reset(&self) -> Option<&PendingSettingsReset> {
        self.pending_reset.as_ref()
    }


    pub fn opened_folders(&self) -> &[PathBuf] {
        self.io.opened_folders()
    }

    pub fn external_urls_launched(&self) -> &[String] {
        self.io.external_urls_launched()
    }

    pub fn external_launches(&self) -> &[ExternalLaunchRecord] {
        self.io.external_launches()
    }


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

    /// Launches an `AuthRecoveryBanner` target URL: honors an explicit
    /// `fallback_browser_command` first, otherwise when a specific browser is selected in
    /// [`CookieImportSource`] resolves that browser's executable on `$PATH` (falling back cleanly
    /// to the OS default opener if missing).
    pub fn launch_auth_recovery_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(cmd) = self
            .settings
            .fallback_browser_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.io.launch_external_url(trimmed, Some(cmd));
            return;
        }
        let resolved_browser = self
            .settings
            .cookie_import_source
            .browser_kind()
            .and_then(|kind| {
                if let Some(ref dirs) = self.sandbox_path_dirs {
                    resolve_browser_binary_in_dirs(kind, dirs)
                } else if self.profile.is_sandboxed {
                    None
                } else {
                    resolve_browser_binary_on_path(kind)
                }
            });
        self.io.launch_external_url(trimmed, resolved_browser);
    }

    pub(super) fn open_folder(&mut self, folder: PathBuf) {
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
        let _ = self.cancel_keybind_recording_for_surface(true);
        self.window_section = normalize_settings_section_id(&section.into());
    }

    pub fn mark_window_open(&mut self, section: Option<&str>) {
        if let Some(sec) = section.map(str::trim).filter(|s| !s.is_empty()) {
            let _ = self.cancel_keybind_recording_for_surface(true);
            self.window_section = normalize_settings_section_id(sec);
        }
        self.pending_reset = None;
        self.is_window_open = true;
    }

    pub fn mark_window_closed(&mut self) {
        self.is_window_open = false;
        self.pending_reset = None;
        let _ = self.cancel_keybind_recording_for_surface(true);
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
            let _ = self.cancel_keybind_recording_for_surface(true);
            self.window_search.hide_results_keeping_query();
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
        let prev_short_protocols = self.settings.short_protocols.clone();
        let prev_archive = self.settings.archive;
        let prev_ext_player = self.settings.external_player_command.clone();
        let prev_ytdlp = self.settings.yt_dlp_command.clone();
        let prev_ua = self.settings.default_user_agent.clone();
        let prev_src = self.settings.cookie_import_source.clone();
        let prev_theme = self.settings.theme.clone();
        let prev_colors = self.settings.custom_colors.clone();
        let prev_plugin_themes = self.settings.plugin_themes.clone();

        f(&mut self.settings);
        self.settings = self.settings.clone().normalized();
        for (pid, mappings) in host.legacy_shared_keybind_migrations() {
            self.settings.migrate_plugin_shared_keybinds(pid, mappings);
        }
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
        if self.settings.short_protocols != prev_short_protocols {
            self.short_protocols_draft =
                scry_core::format_short_protocols_text(&self.settings.short_protocols);
            self.short_protocols_error = None;
        }
        if self.settings.archive != prev_archive {
            self.archive_rolling_max_age_draft =
                self.settings.archive.rolling_max_age_days.to_string();
            self.archive_rolling_max_size_draft =
                self.settings.archive.rolling_max_size_mib.to_string();
        }
        self.rolling_cache_dir_draft = self
            .profile
            .effective_rolling_cache_root(&self.settings)
            .to_string_lossy()
            .into_owned();
        self.saved_media_dir_draft = self
            .profile
            .effective_saved_media_dir(&self.settings)
            .to_string_lossy()
            .into_owned();
        if self.settings.external_player_command != prev_ext_player {
            self.external_player_draft = self.settings.external_player_command.clone();
        }
        if self.settings.yt_dlp_command != prev_ytdlp {
            self.yt_dlp_draft =
                if self.settings.yt_dlp_command == scry_core::DEFAULT_YT_DLP_COMMAND {
                    String::new()
                } else {
                    self.settings.yt_dlp_command.clone()
                };
        }
        if self.settings.default_user_agent != prev_ua {
            self.default_user_agent_draft = self.settings.default_user_agent.clone();
        }
        self.screenshots_dir_draft = self
            .profile
            .effective_screenshots_dir(&self.settings)
            .to_string_lossy()
            .into_owned();
        self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
        if self.settings.cookie_import_source != prev_src {
            self.custom_browser_profile_dir_draft = match &self.settings.cookie_import_source {
                CookieImportSource::CustomDir(p) => p.to_string_lossy().into_owned(),
                _ => String::new(),
            };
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
            SettingsEventInner::CustomBrowserProfileDirPicked(opt_path) => {
                if let Some(path) = opt_path {
                    self.custom_browser_profile_dir_draft = path.to_string_lossy().into_owned();
                    self.set_cookie_import_source(CookieImportSource::CustomDir(path), host);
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
            SettingsEventInner::ScreenshotsDirPicked(opt_path) => {
                if let Some(p) = opt_path {
                    return self.relocate_screenshots_dir(Some(p), host);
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
            SettingsEventInner::AuthRecoveryClipboardRead(boxed) => {
                let (plugin_id, req, text) = *boxed;
                self.finish_auth_recovery_clipboard_read(&plugin_id, req, text, host)
            }
            SettingsEventInner::AuthRecoveryBrowserCookiesLoaded(boxed) => {
                let (plugin_id, req, report) = *boxed;
                self.finish_auth_recovery_browser_import(&plugin_id, req, report, host)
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
                let norm = normalize_settings_section_id(&sec);
                self.pending_reset = None;
                let _ = self.cancel_keybind_recording_for_surface(from_window);
                self.search_state_mut(from_window)
                    .hide_results_keeping_query();
                if from_window {
                    self.window_section = norm;
                    SettingsOutcome::none()
                } else {
                    let mut out = SettingsOutcome::none();
                    out.select_tab_section = Some(norm);
                    out
                }
            }
            ShellSettingsMessage::SetSettingsSearchQuery(query) => {
                self.search_state_mut(from_window).set_query(query);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ShowSettingsSearchResults => {
                self.search_state_mut(from_window).show_results();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearSettingsSearch => {
                self.search_state_mut(from_window).clear();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CloseSettingsWindow => {
                self.is_window_open = false;
                self.pending_reset = None;
                let _ = self.cancel_keybind_recording_for_surface(true);
                let mut out = SettingsOutcome::none();
                out.close_window = true;
                out
            }
            ShellSettingsMessage::DismissSettingsStatus => {
                self.dismiss_status();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ClearClosedHistory => {
                let mut out = SettingsOutcome::none();
                out.clear_closed_history = true;
                out
            }
            ShellSettingsMessage::CancelPendingReset => {
                let _ = self.cancel_pending_reset();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ConfirmPendingReset => self.confirm_pending_reset(host),
            m @ (ShellSettingsMessage::IncreaseUiScale
            | ShellSettingsMessage::DecreaseUiScale
            | ShellSettingsMessage::ResetUiScale
            | ShellSettingsMessage::IncreaseUiFontSize
            | ShellSettingsMessage::DecreaseUiFontSize
            | ShellSettingsMessage::ResetUiFontSize
            | ShellSettingsMessage::IncreaseTabFontSize
            | ShellSettingsMessage::DecreaseTabFontSize
            | ShellSettingsMessage::ResetTabFontSize
            | ShellSettingsMessage::IncreasePostFontSize
            | ShellSettingsMessage::DecreasePostFontSize
            | ShellSettingsMessage::ResetPostFontSize
            | ShellSettingsMessage::ResetDisplayAndTypography
            | ShellSettingsMessage::SetGlobalTheme(_)
            | ShellSettingsMessage::LoadPresetIntoGlobalCustom(_)
            | ShellSettingsMessage::SetCustomColorField { .. }
            | ShellSettingsMessage::ToggleKeepSidebarGlobal(_)
            | ShellSettingsMessage::SetSidebarTabStyle(_)
            | ShellSettingsMessage::SetTimestampDisplayMode(_)
            | ShellSettingsMessage::SetImageScalingMode(_)
            | ShellSettingsMessage::SetMediaResidencyPolicy(_)
            | ShellSettingsMessage::SetMediaPinScope(_)
            | ShellSettingsMessage::StepMediaWarmBudgetMib(_)
            | ShellSettingsMessage::SetMediaWarmBudgetInput(_)
            | ShellSettingsMessage::CommitMediaWarmBudgetInput
            | ShellSettingsMessage::ResetMediaResidency
            | ShellSettingsMessage::PurgeMediaCaches
            | ShellSettingsMessage::SetUnifiedFeedCardWidthMode(_)
            | ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(_)
            | ShellSettingsMessage::SetUnifiedFeedMaxCardWidthInput(_)
            | ShellSettingsMessage::CommitUnifiedFeedMaxCardWidthInput
            | ShellSettingsMessage::ResetUnifiedFeedCardWidth
            | ShellSettingsMessage::ToggleUnifiedFeedMediaOnly
            | ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(_)
            | ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern(_)
            | ShellSettingsMessage::AddUnifiedFeedFilterRule
            | ShellSettingsMessage::ToggleUnifiedFeedFilterRule(_)
            | ShellSettingsMessage::RemoveUnifiedFeedFilterRule(_)
            | ShellSettingsMessage::ClearUnifiedFeedFilterRules
            | ShellSettingsMessage::SetUnifiedFeedFilterRulesText(_)
            | ShellSettingsMessage::ToggleSmoothWheelScrolling(_)
            | ShellSettingsMessage::ToggleSmoothKeyboardScrolling(_)
            | ShellSettingsMessage::ResetSmoothScrolling
            | ShellSettingsMessage::SetPluginThemeOverride { .. }
            | ShellSettingsMessage::LoadPresetIntoPluginCustom { .. }
            | ShellSettingsMessage::SetPluginCustomColorField { .. }
            | ShellSettingsMessage::SetFallbackBrowser(_)
            | ShellSettingsMessage::SetShortProtocolsText(_)
            | ShellSettingsMessage::ResetShortProtocols
            | ShellSettingsMessage::SetGlobalArchiveRetentionPolicy(_)
            | ShellSettingsMessage::StepGlobalRollingMaxAgeDays(_)
            | ShellSettingsMessage::SetGlobalRollingMaxAgeDaysInput(_)
            | ShellSettingsMessage::StepGlobalRollingMaxSizeMib(_)
            | ShellSettingsMessage::SetGlobalRollingMaxSizeMibInput(_)
            | ShellSettingsMessage::ToggleGlobalArchiveFullMedia(_)
            | ShellSettingsMessage::SetGlobalRollingCacheDirInput(_)
            | ShellSettingsMessage::SaveGlobalRollingCacheDir
            | ShellSettingsMessage::ResetGlobalRollingCacheDir
            | ShellSettingsMessage::SetGlobalSavedMediaDirInput(_)
            | ShellSettingsMessage::SaveGlobalSavedMediaDir
            | ShellSettingsMessage::ResetGlobalSavedMediaDir
            | ShellSettingsMessage::ClearAppRollingCache
            | ShellSettingsMessage::ResetGlobalArchiveSettings
            | ShellSettingsMessage::SetExternalPlayerCommand(_)
            | ShellSettingsMessage::ResetExternalPlayerCommand
            | ShellSettingsMessage::SetYtDlpCommand(_)
            | ShellSettingsMessage::ResetYtDlpCommand
            | ShellSettingsMessage::ResetExternalPlaybackCommands
            | ShellSettingsMessage::ToggleScreenshotSaveToDisk(_)
            | ShellSettingsMessage::ToggleScreenshotCopyToClipboard(_)
            | ShellSettingsMessage::SetScreenshotStorageMode(_)
            | ShellSettingsMessage::ScreenshotsDirChanged(_)
            | ShellSettingsMessage::SaveScreenshotsDir
            | ShellSettingsMessage::BrowseScreenshotsDir
            | ShellSettingsMessage::OpenScreenshotsFolder
            | ShellSettingsMessage::ResetScreenshotsDir
            | ShellSettingsMessage::ToggleScreenshotCustomRenderWidth(_)
            | ShellSettingsMessage::StepScreenshotRenderWidth(_)
            | ShellSettingsMessage::SetScreenshotRenderWidthInput(_)
            | ShellSettingsMessage::CommitScreenshotRenderWidthInput
            | ShellSettingsMessage::ResetScreenshotRenderWidth
            | ShellSettingsMessage::ScreenshotFilenameTemplateChanged { .. }
            | ShellSettingsMessage::SaveScreenshotFilenameConfig
            | ShellSettingsMessage::ResetScreenshotFilenameConfig
            | ShellSettingsMessage::ResetScreenshotSettings) => {
                self.handle_display_media_message(m, host)
            }
            m @ (ShellSettingsMessage::FilterKeybindsChanged(_)
            | ShellSettingsMessage::SetKeybindSearchQuery(_)
            | ShellSettingsMessage::ToggleKeybindModifiedOnly(_)
            | ShellSettingsMessage::SelectKeybindScopeFilter(_)
            | ShellSettingsMessage::UpdateKeybindDraft { .. }
            | ShellSettingsMessage::CommitKeybindDraft(_)
            | ShellSettingsMessage::BlurKeybindDraft(_)
            | ShellSettingsMessage::CancelKeybindDraft(_)
            | ShellSettingsMessage::SetShellKeybind { .. }
            | ShellSettingsMessage::ResetShellKeybind(_)
            | ShellSettingsMessage::ResetAllShellKeybinds
            | ShellSettingsMessage::SetStreamKeybind { .. }
            | ShellSettingsMessage::ResetStreamKeybind(_)
            | ShellSettingsMessage::ResetAllStreamKeybinds
            | ShellSettingsMessage::SetPluginKeybind { .. }
            | ShellSettingsMessage::ResetPluginKeybind { .. }
            | ShellSettingsMessage::ResetAllPluginKeybinds(_)
            | ShellSettingsMessage::StartRecordingKeybind(_)
            | ShellSettingsMessage::CommitRecordingKeybind
            | ShellSettingsMessage::CancelRecordingKeybind
            | ShellSettingsMessage::RequestResetAllKeybindings) => {
                self.handle_keybind_message(m, from_window, host)
            }
            m @ (ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs(_)
            | ShellSettingsMessage::SetDesktopNotifications(_)
            | ShellSettingsMessage::SetDefaultUserAgent(_)
            | ShellSettingsMessage::ResetDefaultUserAgent
            | ShellSettingsMessage::SelectCookieImportScope(_)
            | ShellSettingsMessage::SelectCookieImportSource(_)
            | ShellSettingsMessage::CustomBrowserProfileDirChanged(_)
            | ShellSettingsMessage::SaveCustomBrowserProfileDir
            | ShellSettingsMessage::BrowseCustomBrowserProfileDir
            | ShellSettingsMessage::ResetCustomBrowserProfileDir
            | ShellSettingsMessage::SetCookieImportDomain(_)
            | ShellSettingsMessage::SetCookieImportText(_)
            | ShellSettingsMessage::ImportCookiesFromText
            | ShellSettingsMessage::PasteAndImportCookies
            | ShellSettingsMessage::BrowseCookieImportFile
            | ShellSettingsMessage::ImportCookiesFromFile(_)
            | ShellSettingsMessage::ImportCookiesFromLocalBrowser
            | ShellSettingsMessage::ImportCookiesFromBrowserDirs(_)
            | ShellSettingsMessage::SelectCookieInspectorPlugin(_)
            | ShellSettingsMessage::SelectCookieInspectorDomain(_)
            | ShellSettingsMessage::SetCookieDomainUserAgent { .. }
            | ShellSettingsMessage::ClearCookieDomainUserAgent { .. }
            | ShellSettingsMessage::ToggleCookieClass { .. }
            | ShellSettingsMessage::DeleteStoredCookie { .. }
            | ShellSettingsMessage::ClearCookieDomain { .. }
            | ShellSettingsMessage::ClearPluginCookies { .. }) => {
                self.handle_privacy_cookie_message(m, host)
            }
            m @ (ShellSettingsMessage::TogglePluginEnabled { .. }
            | ShellSettingsMessage::MovePluginPriority { .. }
            | ShellSettingsMessage::BackupPathChanged(_)
            | ShellSettingsMessage::BrowseSettingsBackupFile
            | ShellSettingsMessage::OpenBackupFolder
            | ShellSettingsMessage::ResetSettingsBackupPath
            | ShellSettingsMessage::BrowseExportSettingsFile
            | ShellSettingsMessage::BrowseImportSettingsFile
            | ShellSettingsMessage::ExportAllSettings
            | ShellSettingsMessage::ImportAllSettings
            | ShellSettingsMessage::ProfileConfigDirChanged(_)
            | ShellSettingsMessage::SaveProfileConfigDir
            | ShellSettingsMessage::BrowseProfileConfigDir
            | ShellSettingsMessage::OpenProfileConfigFolder
            | ShellSettingsMessage::ResetProfileConfigDir
            | ShellSettingsMessage::ProfileDataDirChanged(_)
            | ShellSettingsMessage::SaveProfileDataDir
            | ShellSettingsMessage::BrowseProfileDataDir
            | ShellSettingsMessage::OpenProfileDataFolder
            | ShellSettingsMessage::ResetProfileDataDir
            | ShellSettingsMessage::ProfileSessionFileChanged(_)
            | ShellSettingsMessage::SaveProfileSessionFile
            | ShellSettingsMessage::BrowseProfileSessionFile
            | ShellSettingsMessage::OpenProfileSessionFolder
            | ShellSettingsMessage::ResetProfileSessionFile
            | ShellSettingsMessage::RequestResetPluginSettings { .. }
            | ShellSettingsMessage::RequestResetAllSettings) => {
                self.handle_profile_backup_message(m, host)
            }
        }
    }

    // --- Declarative Global Shell SettingsSectionSpec Projection ---

    /// Emits a complete, toolkit-free [`SettingsSectionSpec<ShellSettingsMessage>`] for any of the
    /// 7 built-in global shell sections (`"appearance"`, `"media"`, `"screenshots"`, `"keybindings"`, `"privacy"`, `"plugins"`, `"backup"`).
    pub fn global_section_spec<H: SettingsPluginHost + ?Sized>(
        &self,
        section_id: &str,
        host: &H,
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let summaries = host.settings_summaries(&self.settings, self.profile.is_standalone);
        match normalize_settings_section_id(section_id).as_str() {
            "media" => self.build_media_spec(),
            "keybindings" => self.build_keybindings_spec(&summaries),
            "privacy" => self.build_privacy_spec(host),
            "screenshots" => self.build_screenshots_spec(),
            "plugins" if !self.profile.is_standalone => self.build_plugins_spec(&summaries),
            "backup" => self.build_backup_spec(),
            _ => self.build_appearance_spec(&summaries),
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cookies::SharedCookieStore;
    use crate::plugin::{PluginCore, PluginTask};
    use crate::route::PluginRouteMeta;
    use crate::router::RuntimeRouter;
    use scry_core::{CookieDomainSpec, NavAction, TestSandbox};

    #[test]
    fn test_global_section_specs_all_5_sections_color_hex_swatches_and_live_keybind_recording() {
        use crate::settings_spec::{SettingsControlSpec, SettingsTone, parse_hex_rgba};
        use scry_core::{
            DomainKeyCode, DomainNamedKey, ImageScalingMode, KeyPressInput, PluginKeybindSpec,
            STREAM_ACTION_BOTTOM, STREAM_ACTION_TOP,
        };
        use std::time::{Duration, Instant};

        struct KeybindAndCookiePlugin {
            id: &'static str,
            name: &'static str,
            domain: &'static str,
            store: SharedCookieStore,
        }

        impl PluginCore for KeybindAndCookiePlugin {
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

            fn description(&self) -> &'static str {
                "Test plugin for declarative global settings"
            }

            fn settings_sections(&self) -> Vec<crate::route::PluginSettingsSection> {
                vec![crate::route::PluginSettingsSection {
                    id: "general".to_string(),
                    label: "General".to_string(),
                }]
            }

            fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
                vec![PluginKeybindSpec {
                    action_id: "refresh_feed".to_string(),
                    label: "Refresh Feed".to_string(),
                    category: Some("Navigation".to_string()),
                    default_sequences: vec!["r".to_string()],
                    allow_while_input_focused: false,
                    scope: scry_core::KeybindScope::Tab,
                }]
            }

            fn route_meta(&self, r: &Self::Route) -> PluginRouteMeta {
                PluginRouteMeta {
                    canonical_uri: Some(format!("{}://{r}", self.id)),
                    default_title: r.clone(),
                    icon: "🔌".to_string(),
                    display_type: "Test".to_string(),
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
        }

        assert_eq!(parse_hex_rgba("#ff3366"), Some([0xff, 0x33, 0x66, 0xff]));
        assert_eq!(parse_hex_rgba("11223380"), Some([0x11, 0x22, 0x33, 0x80]));
        assert_eq!(parse_hex_rgba("#12"), None);

        let sandbox = TestSandbox::new("global_section_spec_all_5");
        let mut ctrl = SettingsController::sandboxed(sandbox.path());
        let alpha_store = SharedCookieStore::in_memory_with_specs(
            "alpha.example",
            &[CookieDomainSpec::new("alpha.example")],
        );
        let _ = alpha_store.import_from_str(
            "Cookie: cf_clearance=spec_cf_tok",
            Some("alpha.example"),
            "cf_clearance",
            false,
        );
        let mut router = RuntimeRouter::new()
            .with_plugin(KeybindAndCookiePlugin {
                id: "alpha",
                name: "Alpha Plugin",
                domain: "alpha.example",
                store: alpha_store,
            })
            .with_plugin(KeybindAndCookiePlugin {
                id: "beta",
                name: "Beta Plugin",
                domain: "beta.example",
                store: SharedCookieStore::in_memory(),
            });

        // 1. Appearance spec: switch to custom, test valid & malformed ColorHexRow swatches + .map(...)
        let _ = ctrl.set_global_theme("custom");
        let _ = ctrl.set_custom_color("accent", "#ff3366");
        let _ = ctrl.set_custom_color("bg_base", "#12");
        ctrl.set_image_scaling_mode(ImageScalingMode::DirectGpu);

        let app_spec = ctrl.global_section_spec("appearance", &router);
        assert!(!app_spec.is_empty());
        let mapped_app = app_spec.map(|msg| format!("{msg:?}"));
        let mut saw_valid_accent = false;
        let mut saw_invalid_bg = false;
        for c in mapped_app.iter_controls() {
            if let SettingsControlSpec::ColorHexRow {
                label,
                value,
                preview_rgba,
                fallback_rgba,
                ..
            } = c
            {
                if label == "Primary Accent" {
                    assert_eq!(value, "#ff3366");
                    assert_eq!(*preview_rgba, Some([0xff, 0x33, 0x66, 0xff]));
                    saw_valid_accent = true;
                }
                if label == "Base Canvas" {
                    assert_eq!(value, "#12");
                    assert_eq!(*preview_rgba, None);
                    assert!(fallback_rgba.is_some());
                    saw_invalid_bg = true;
                }
            }
        }
        assert!(saw_valid_accent && saw_invalid_bg);

        // 2. Keybindings spec & SettingsController chord recording (single chord, multi-chord, timeout, Escape cancel, collision badge)
        assert!(!ctrl.is_recording_keybind());
        let _ = ctrl.handle(
            SettingsEvent::ui(
                ShellSettingsMessage::StartRecordingKeybind(KeybindDraftKey::Shell(
                    "new_tab".to_string(),
                )),
                true,
            ),
            &mut router,
        );
        assert!(ctrl.is_recording_keybind());

        let kb_recording_spec = ctrl.global_section_spec("keybindings", &router);
        let new_tab_row = kb_recording_spec
            .iter_controls()
            .find_map(|c| match c {
                SettingsControlSpec::KeybindCaptureRow {
                    label,
                    is_recording,
                    recording_prompt,
                    ..
                } if label == "New Tab" => Some((*is_recording, recording_prompt.clone())),
                _ => None,
            })
            .expect("New Tab KeybindCaptureRow");
        assert!(new_tab_row.0);
        assert_eq!(new_tab_row.1, "Press keys… (Esc to cancel)");

        // Press Ctrl+w then Enter -> commits "Ctrl+w" to new_tab and strips from close_active_tab
        let _ = ctrl.handle_recording_key_input(
            KeyPressInput::char("w", DomainKeyCode::KeyW).with_ctrl(),
            &mut router,
        );
        let _ = ctrl.handle_recording_key_input(
            KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
            &mut router,
        );
        assert!(!ctrl.is_recording_keybind());
        assert_eq!(
            ctrl.shell_settings().shell_keybinds.get("new_tab"),
            Some(&vec!["Ctrl+w".to_string()])
        );
        assert!(
            !ctrl
                .shell_settings()
                .shell_keybinds
                .get("close_active_tab")
                .cloned()
                .unwrap_or_default()
                .iter()
                .any(|s| s.eq_ignore_ascii_case("Ctrl+w"))
        );

        // Multi-chord capture (`m g`) via timeout auto-commit (does NOT strip `g` on top!)
        ctrl.begin_keybind_recording(
            KeybindDraftKey::Stream(STREAM_ACTION_BOTTOM.to_string()),
            true,
        );
        let _ = ctrl.handle_recording_key_input(
            KeyPressInput::char("m", DomainKeyCode::KeyM),
            &mut router,
        );
        let _ = ctrl.handle_recording_key_input(
            KeyPressInput::char("g", DomainKeyCode::KeyG),
            &mut router,
        );
        assert!(
            ctrl.flush_recording_timeout(
                Instant::now() + Duration::from_secs(3),
                Duration::from_millis(1500),
                &mut router,
            )
            .is_some()
        );
        assert!(!ctrl.is_recording_keybind());
        assert_eq!(
            ctrl.shell_settings()
                .stream_keybinds
                .get(STREAM_ACTION_BOTTOM),
            Some(&vec!["m g".to_string()])
        );
        assert!(!ctrl.shell_settings().stream_keybinds.contains_key(STREAM_ACTION_TOP));

        // Escape cancels recording without mutating binding
        ctrl.begin_keybind_recording(KeybindDraftKey::Shell("open_search".to_string()), true);
        let _ = ctrl.handle_recording_key_input(
            KeyPressInput::char("p", DomainKeyCode::KeyP).with_ctrl(),
            &mut router,
        );
        let _ = ctrl.handle_recording_key_input(
            KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
            &mut router,
        );
        assert!(!ctrl.is_recording_keybind());
        assert!(!ctrl.shell_settings().shell_keybinds.contains_key("open_search"));

        // Bind plugin action to Ctrl+w -> verify collision_badge appears on KeybindCaptureRow!
        ctrl.set_plugin_keybind("alpha", "refresh_feed", "Ctrl+w", &mut router);
        let kb_collision_spec = ctrl.global_section_spec("keybindings", &router);
        let has_collision_badge = kb_collision_spec.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::KeybindCaptureRow {
                    label,
                    collision_badge: Some(badge),
                    ..
                } if label == "Refresh Feed"
                    && badge.tone == SettingsTone::Warning
                    && badge.label == "⚠ Shell"
                    && badge.tooltip.as_deref().is_some_and(|t| t.contains("New Tab"))
            )
        });
        assert!(has_collision_badge, "Expected collision badge on overlapping plugin KeybindCaptureRow");

        // 3. Session & Privacy spec: verifies unmatched-UA warning callout, short protocols, archiving, desktop notifications & cookie class row
        let priv_spec = ctrl.global_section_spec("privacy", &router);
        assert_eq!(priv_spec.cards.len(), 8);
        assert!(priv_spec.cards.iter().any(|c| c.title == "Short Protocols"));
        assert!(priv_spec.cards.iter().any(|c| c.title == "Archiving & Rolling Cache"));
        assert!(priv_spec.cards.iter().any(|c| c.title == "Desktop Notifications"));
        assert!(priv_spec.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::InfoCallout {
                    id: Some(cid),
                    text,
                    tone: SettingsTone::Warning,
                    ..
                } if cid == "scry_settings_privacy_unmatched_ua_warning" && text.contains("cf_clearance")
            )
        }));

        // 4. Plugins spec: priority buttons, enable/disable, and per-plugin Theme Override choices
        let plug_spec = ctrl.global_section_spec("plugins", &router);
        assert!(!plug_spec.is_empty());
        assert!(plug_spec.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::SegmentedChoices { label: Some(lbl), .. }
                if lbl == "Theme Override"
            )
        }));

        // 5. Backup & Reset spec: 4 PathRows (backup bundle + 3 profile paths) + inline factory reset confirmation
        ctrl.request_reset(PendingSettingsReset::AllSettings);
        let backup_spec = ctrl.global_section_spec("backup", &router);
        let path_row_count = backup_spec
            .iter_controls()
            .filter(|c| matches!(c, SettingsControlSpec::PathRow(_)))
            .count();
        assert_eq!(path_row_count, 4);
        assert!(backup_spec.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::ButtonRow { buttons, .. }
                if buttons.iter().any(|b| b.label == "Confirm Reset All")
            )
        }));
    }

    #[test]
    fn test_post_font_size_stepper_and_one_time_chan_json_migration() {
        use crate::settings_spec::SettingsControlSpec;

        let sandbox = scry_core::TestSandbox::new("post_font_size_migration");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.root());
        let chan_cfg = profile.config_dir.join("plugins").join("chan.json");
        std::fs::create_dir_all(chan_cfg.parent().expect("plugins dir"))
            .expect("create plugins dir");
        std::fs::write(&chan_cfg, r#"{ "post_font_size": 18 }"#).expect("write legacy chan.json");

        // 1. First load with no shell.json migrates 18pt from chan.json and persists shell.json.
        let mut ctrl = SettingsController::load(profile.clone());
        assert_eq!(ctrl.shell_settings().effective_post_font_size(), 18);

        let mut router = RuntimeRouter::new();
        let appearance_spec = ctrl.global_section_spec("appearance", &router);
        let post_stepper = appearance_spec.iter_controls().find(|c| {
            matches!(
                c,
                SettingsControlSpec::Stepper { label, value_display, .. }
                if label == "Post Font Size" && value_display == "18pt"
            )
        });
        assert!(
            post_stepper.is_some(),
            "Expected 'Post Font Size' stepper with '18pt' in Appearance -> Display & Typography"
        );

        // 2. Stepper messages mutate and persist post_font_size, and Reset restores 13pt.
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::IncreasePostFontSize, true),
            &mut router,
        );
        assert_eq!(ctrl.shell_settings().effective_post_font_size(), 19);
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::DecreasePostFontSize, true),
            &mut router,
        );
        assert_eq!(ctrl.shell_settings().effective_post_font_size(), 18);
        let _ = ctrl.handle(
            SettingsEvent::ui(ShellSettingsMessage::ResetPostFontSize, true),
            &mut router,
        );
        assert_eq!(ctrl.shell_settings().effective_post_font_size(), 13);

        // 3. Reloading after explicit reset to 13pt does NOT re-migrate 18pt from chan.json!
        let reloaded = SettingsController::load(profile);
        assert_eq!(reloaded.shell_settings().effective_post_font_size(), 13);
    }
}
