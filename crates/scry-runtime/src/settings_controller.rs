use std::collections::HashMap;
use std::future::Future;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use scry_core::{
    AuthRecoveryAction, CompiledKeybinds, CompiledPluginKeybinds, CookieClass, CookieDomainSpec,
    CookieImportFormat, CookieImportSource, CookieImportSourceOption, CookieStore, CustomColors,
    DEFAULT_SHELL_USER_AGENT, DockablePanelPrefs, DomainKey, DomainKeyCode, DomainNamedKey,
    ImageScalingMode, KeyPressInput, KeySequenceState, KeybindChord, KeybindSequence,
    MIN_SETTINGS_WINDOW_HEIGHT, MIN_SETTINGS_WINDOW_WIDTH, PluginKeybindSpec, PluginThemeOverride,
    SequenceMatchOutcome, SettingsBundle, ShellCommand, ShellSettings, SidebarTabStyle,
    ThemePreset, assign_plugin_keybind_exclusive, assign_shell_keybind_exclusive,
    deduplicate_keybind_sequences, default_shell_keybinds, default_stream_keybind_specs,
    extract_candidate_chords, format_cookie_expiry, normalize_cookie_domain,
    parse_cookie_import_input, parse_keybind_sequence_csv, resolve_bare_cookie_name,
    resolve_domain_key, resolve_theme_colors, shell_command_category,
};

use crate::cookies::{
    BrowserCookieImportReport, PluginCookieTarget, SharedCookieStore,
    build_cookie_import_source_options, current_unix_timestamp, discover_browser_profiles_in_dirs,
    discover_local_browser_profiles, import_cookies_from_browser_dirs, import_cookies_from_source,
    import_cookies_from_sqlite_file, is_sqlite_cookie_file,
};
use crate::plugin::{
    AuthRecoveryRequest, AuthRecoveryResolution, ClipboardPayload, ClipboardReadKind,
    ClipboardReadRequest,
};
use crate::profile::{
    ShellProfile, launch_external_url, open_local_folder, persist_file_nonblocking,
    resolve_browser_binary_in_dirs, resolve_browser_binary_on_path,
};
use crate::route::SettingsStatus;
use crate::settings_spec::{
    SettingsBadgeSpec, SettingsButtonSpec, SettingsCardSpec, SettingsChoiceOption,
    SettingsControlSpec, SettingsInlineInput, SettingsPathRowData, SettingsSectionSpec,
    SettingsTone, parse_hex_rgba,
};

pub const UNIFIED_FEED_KEYBIND_SCOPE: &str = "__unified_feed__";

/// Scope identifier targeting every enabled plugin that exposes a [`SharedCookieStore`].
pub const ALL_PLUGINS_COOKIE_SCOPE: &str = "__all__";

/// Default idle window after which a multi-chord recording auto-commits when ticked by a host shell.
pub const DEFAULT_KEYBIND_RECORD_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyCookieTargetSummary {
    plugin_id: String,
    plugin_name: String,
    total_cookies: usize,
    has_warning: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyCookieDomainSummary {
    domain_key: String,
    cookie_count: usize,
    is_cf_challenged: bool,
    has_unverified_clearance_ua: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyStoredCookieRow {
    name: String,
    value_preview: String,
    path: String,
    secure: bool,
    host_only: bool,
    class: CookieClass,
    class_overridden: bool,
    expiry_label: String,
    is_expired: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct PrivacyCookiesViewModel {
    use_account_cookies_in_private_tabs: bool,
    default_user_agent_draft: String,
    is_default_user_agent_modified: bool,
    cookie_import_source: CookieImportSource,
    cookie_import_source_options: Vec<CookieImportSourceOption>,
    custom_browser_profile_dir_draft: String,
    import_scope: String,
    import_domain_draft: String,
    import_domain_pills: Vec<String>,
    import_text_draft: String,
    targets: Vec<PrivacyCookieTargetSummary>,
    active_plugin_id: Option<String>,
    active_plugin_name: Option<String>,
    active_plugin_total_cookies: usize,
    domains: Vec<PrivacyCookieDomainSummary>,
    active_domain: Option<String>,
    active_domain_is_cf_challenged: bool,
    active_domain_has_unverified_clearance_ua: bool,
    active_domain_ua_verified: bool,
    active_domain_user_agent_draft: String,
    active_domain_has_custom_ua: bool,
    cookies: Vec<PrivacyStoredCookieRow>,
}

/// Which profile storage location is being inspected or relocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePathKind {
    ConfigDir,
    DataDir,
    SessionFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ColorDraftKey {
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

/// Alias identifying the target action of a staged text draft or live key-chord capture in [`SettingsController`].
pub type KeybindTarget = KeybindDraftKey;

/// Alias identifying the target action of an active key-chord capture in [`SettingsController`].
pub type RecordingTarget = KeybindDraftKey;

/// Scope selector filter for the `Keybindings` settings section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum KeybindScopeFilter {
    #[default]
    All,
    Shared,
    Shell,
    Plugin(String),
}

/// Active live keybind chord/sequence recording state owned by [`SettingsController`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveKeybindRecording {
    pub target: RecordingTarget,
    pub steps: Vec<KeybindChord>,
    pub last_step_at: Instant,
    pub from_window: bool,
}

/// Summary of a registered plugin's metadata, settings sections, and keybind specs.
#[derive(Debug, Clone)]
pub struct PluginSettingsSummary {
    pub plugin_id: String,
    pub plugin_name: String,
    pub short_name: String,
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

const DISPLAY_TYPOGRAPHY_CARD_TITLE: &str = "Display & Typography";
const DISPLAY_TYPOGRAPHY_CARD_SUBTITLE: &str =
    "Configure application-wide DPI zoom alongside specific base point sizes for UI chrome and sidebar tabs.";
const UI_SCALE_ROW_LABEL: &str = "UI & Font Scale";
const UI_SCALE_ROW_DESC: &str = "Scales the entire application in 0.1x steps (0.5x – 2.5x).";
const UI_FONT_ROW_LABEL: &str = "UI Chrome Font Size";
const UI_FONT_ROW_DESC: &str =
    "Base point size (9pt – 24pt, default 13pt) for general shell UI text, buttons, and menus.";
const TAB_FONT_ROW_LABEL: &str = "Sidebar Tab Font Size";
const TAB_FONT_ROW_DESC: &str =
    "Base point size (9pt – 22pt, default 12pt) for Tree Style Tab titles and sidebar chrome.";

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
struct DisplayTypographyViewModel {
    ui_scale: f32,
    can_dec_scale: bool,
    can_inc_scale: bool,
    is_scale_modified: bool,
    scale_pill_label: String,
    ui_font_pt: u16,
    can_dec_ui_pt: bool,
    can_inc_ui_pt: bool,
    is_ui_pt_modified: bool,
    ui_font_pill_label: String,
    tab_font_pt: u16,
    can_dec_tab_pt: bool,
    can_inc_tab_pt: bool,
    is_tab_pt_modified: bool,
    tab_font_pill_label: String,
    any_modified: bool,
}

impl DisplayTypographyViewModel {
    fn from_settings(shell_settings: &scry_core::ShellSettings) -> Self {
        let ui_scale = scry_core::normalize_ui_scale(shell_settings.ui_scale);
        let can_dec_scale = ui_scale > scry_core::MIN_UI_SCALE + 0.01;
        let can_inc_scale = ui_scale < scry_core::MAX_UI_SCALE - 0.01;
        let is_scale_modified = (ui_scale - scry_core::DEFAULT_UI_SCALE).abs() > 0.01;

        let ui_font_pt = scry_core::normalize_ui_font_size(shell_settings.ui_font_size);
        let can_dec_ui_pt = ui_font_pt > scry_core::MIN_UI_FONT_SIZE_PT;
        let can_inc_ui_pt = ui_font_pt < scry_core::MAX_UI_FONT_SIZE_PT;
        let is_ui_pt_modified = ui_font_pt != scry_core::DEFAULT_UI_FONT_SIZE_PT;

        let tab_font_pt = scry_core::normalize_tab_font_size(shell_settings.tab_font_size);
        let can_dec_tab_pt = tab_font_pt > scry_core::MIN_TAB_FONT_SIZE_PT;
        let can_inc_tab_pt = tab_font_pt < scry_core::MAX_TAB_FONT_SIZE_PT;
        let is_tab_pt_modified = tab_font_pt != scry_core::DEFAULT_TAB_FONT_SIZE_PT;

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

/// Normalizes legacy plugin screenshot section identifiers (`"chan:screenshots"`) to the unified
/// global `"screenshots"` section and aliases (`"media_playback"`, `"media-playback"`) to `"media"`.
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
    SetSidebarTabStyle(SidebarTabStyle),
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
    SetExternalPlayerCommand(String),
    ResetExternalPlayerCommand,
    SetYtDlpCommand(String),
    ResetYtDlpCommand,
    ResetExternalPlaybackCommands,
    ClearClosedHistory,
    ToggleUseAccountCookiesInPrivateTabs(bool),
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

fn load_cookie_import_file_sync(
    path: PathBuf,
    domain_specs: &[CookieDomainSpec],
) -> Result<CookieFileImportPayload, String> {
    if is_sqlite_cookie_file(&path) {
        let report = import_cookies_from_sqlite_file(&path, domain_specs);
        Ok(CookieFileImportPayload::BrowserDb { path, report })
    } else {
        std::fs::read_to_string(&path)
            .map(|content| CookieFileImportPayload::Text {
                path: path.clone(),
                content,
            })
            .map_err(|e| format!("Failed to read cookie file {}: {e}", path.display()))
    }
}

fn load_browser_cookies_sync(
    source: CookieImportSource,
    explicit_dirs: Option<Vec<PathBuf>>,
    sandbox_dirs: Vec<PathBuf>,
    domain_specs: &[CookieDomainSpec],
    is_sandboxed: bool,
) -> BrowserCookieImportReport {
    match explicit_dirs {
        Some(dirs) => import_cookies_from_browser_dirs(&dirs, domain_specs),
        None => {
            let staged = (!sandbox_dirs.is_empty()).then_some(sandbox_dirs.as_slice());
            import_cookies_from_source(&source, domain_specs, is_sandboxed, staged)
        }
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

    fn virtual_file(&self, _path: &Path) -> Option<String> {
        None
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

    fn virtual_file(&self, _path: &Path) -> Option<String> {
        None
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
    compiled_scoped_stream_keybinds: scry_core::CompiledScopedKeybinds,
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
    recording_keybind: Option<ActiveKeybindRecording>,
    keybind_filter_query: String,
    keybind_modified_only: bool,
    keybind_scope_filter: KeybindScopeFilter,
    fallback_browser_draft: String,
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
        let (mut settings, had_explicit_screenshots) =
            Self::load_effective_shell_settings(&profile, io.as_ref());
        profile.apply_shell_path_overrides(&settings);
        let mut migrated_legacy_screenshots = false;
        if !had_explicit_screenshots {
            let chan_cfg_path = profile.config_dir.join("plugins").join("chan.json");
            if let Some(chan_raw) = io.read_text_file(&chan_cfg_path)
                && let Ok(chan_val) = serde_json::from_str::<serde_json::Value>(&chan_raw)
                && settings.migrate_legacy_chan_plugin_json(&chan_val)
            {
                migrated_legacy_screenshots = true;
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
        if migrated_legacy_screenshots {
            ctrl.persist_shell_settings();
        }
        ctrl
    }

    fn parse_shell_settings_from_io(path: &Path, io: &dyn SettingsIo) -> (ShellSettings, bool) {
        let Some(raw) = io.read_text_file(path) else {
            return (ShellSettings::default(), false);
        };
        let had_explicit_screenshots = serde_json::from_str::<serde_json::Value>(&raw)
            .is_ok_and(|val| ShellSettings::json_has_explicit_screenshot_settings(&val));
        let parsed = serde_json::from_str::<ShellSettings>(&raw)
            .unwrap_or_default()
            .normalized();
        (parsed, had_explicit_screenshots)
    }

    fn load_effective_shell_settings(
        profile: &ShellProfile,
        io: &dyn SettingsIo,
    ) -> (ShellSettings, bool) {
        let bootstrap_path = profile.bootstrap_shell_settings_path();
        let (bootstrap, bootstrap_explicit) =
            Self::parse_shell_settings_from_io(&bootstrap_path, io);
        if let Some(ref custom_cfg) = bootstrap.custom_config_dir
            && !custom_cfg.as_os_str().is_empty()
            && custom_cfg != &profile.default_config_dir
        {
            let relocated_path = custom_cfg.join("shell.json");
            if io.file_exists(&relocated_path) {
                let (mut relocated, relocated_explicit) =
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
                return (relocated.normalized(), relocated_explicit || bootstrap_explicit);
            }
        }
        (bootstrap, bootstrap_explicit)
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
        self.compiled_scoped_stream_keybinds = scry_core::CompiledScopedKeybinds::compile(
            &default_stream_keybind_specs(),
            &self.settings.stream_keybinds,
        );
        self.compiled_stream_keybinds = self.compiled_scoped_stream_keybinds.tab_map.clone();
        self.key_seq_state.clear();
    }

    fn recompile_stream_keybinds(&mut self) {
        self.compiled_scoped_stream_keybinds = scry_core::CompiledScopedKeybinds::compile(
            &default_stream_keybind_specs(),
            &self.settings.stream_keybinds,
        );
        self.compiled_stream_keybinds = self.compiled_scoped_stream_keybinds.tab_map.clone();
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
        self.screenshots_dir_draft = self
            .profile
            .effective_screenshots_dir(&self.settings)
            .to_string_lossy()
            .into_owned();
    }

    fn clear_all_drafts(&mut self) {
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

    pub fn effective_screenshots_directory(&self) -> PathBuf {
        self.profile.effective_screenshots_dir(&self.settings)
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

    pub fn compiled_shared_panel_keybinds(&self) -> &CompiledPluginKeybinds {
        &self.compiled_scoped_stream_keybinds.any_panel_map
    }

    pub fn compiled_scoped_stream_keybinds(&self) -> &scry_core::CompiledScopedKeybinds {
        &self.compiled_scoped_stream_keybinds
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

    pub fn keybind_filter_query(&self) -> &str {
        &self.keybind_filter_query
    }

    pub fn keybind_modified_only(&self) -> bool {
        self.keybind_modified_only
    }

    pub fn keybind_scope_filter(&self) -> &KeybindScopeFilter {
        &self.keybind_scope_filter
    }

    pub fn global_color_draft(&self, field: &str) -> Option<&str> {
        self.custom_color_drafts
            .get(&ColorDraftKey::Global(field.to_string()))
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

    pub fn fallback_browser_draft(&self) -> &str {
        &self.fallback_browser_draft
    }

    // --- Live Keybind Chord & Sequence Recording ---

    pub fn is_recording_keybind(&self) -> bool {
        self.recording_keybind.is_some()
    }

    pub fn active_keybind_recording(&self) -> Option<&ActiveKeybindRecording> {
        self.recording_keybind.as_ref()
    }

    pub fn begin_keybind_recording(&mut self, target: RecordingTarget, from_window: bool) {
        self.keybind_drafts.remove(&target);
        self.recording_keybind = Some(ActiveKeybindRecording {
            target,
            steps: Vec::new(),
            last_step_at: Instant::now(),
            from_window,
        });
    }

    pub fn cancel_keybind_recording(&mut self) -> bool {
        self.recording_keybind.take().is_some()
    }

    pub fn cancel_keybind_recording_for_surface(&mut self, from_window: bool) -> bool {
        if self
            .recording_keybind
            .as_ref()
            .is_some_and(|r| r.from_window == from_window)
        {
            self.recording_keybind = None;
            true
        } else {
            false
        }
    }

    pub fn finish_keybind_recording(&mut self, host: &mut impl SettingsPluginHost) -> SettingsOutcome {
        let Some(rec) = self.recording_keybind.take() else {
            return SettingsOutcome::none();
        };
        if rec.steps.is_empty() {
            return SettingsOutcome::none();
        }
        let formatted = KeybindSequence { steps: rec.steps }.format_display();
        match rec.target {
            KeybindDraftKey::Shell(action_name) => {
                self.set_shell_keybind(action_name, formatted);
            }
            KeybindDraftKey::Stream(action_id) => {
                self.set_stream_keybind(action_id, formatted);
            }
            KeybindDraftKey::Plugin {
                plugin_id,
                action_id,
            } => {
                self.set_plugin_keybind(plugin_id, action_id, formatted, host);
            }
        }
        SettingsOutcome::none()
    }

    pub fn flush_recording_timeout(
        &mut self,
        now: Instant,
        timeout: Duration,
        host: &mut impl SettingsPluginHost,
    ) -> Option<SettingsOutcome> {
        let expired = self.recording_keybind.as_ref().is_some_and(|rec| {
            !rec.steps.is_empty() && now.saturating_duration_since(rec.last_step_at) >= timeout
        });
        expired.then(|| self.finish_keybind_recording(host))
    }

    pub fn handle_recording_key_input(
        &mut self,
        input: KeyPressInput,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        if self.recording_keybind.is_none() {
            return SettingsOutcome::none();
        }
        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        if is_plain_escape {
            self.recording_keybind = None;
            return SettingsOutcome::none();
        }

        let is_plain_enter = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Enter
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Enter)));
        if is_plain_enter
            && self
                .recording_keybind
                .as_ref()
                .is_some_and(|r| !r.steps.is_empty())
        {
            return self.finish_keybind_recording(host);
        }

        if let Some(chord) = extract_candidate_chords(&input).into_iter().next()
            && let Some(ref mut rec) = self.recording_keybind
        {
            rec.steps.push(chord);
            rec.last_step_at = Instant::now();
        }
        SettingsOutcome::none()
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

    pub fn toggle_feed_media_only(&mut self) -> bool {
        self.settings.unified_feed_media_only = !self.settings.unified_feed_media_only;
        self.persist_shell_settings();
        self.settings.unified_feed_media_only
    }

    pub fn set_unified_feed_card_width_mode(&mut self, mode: Option<scry_core::CardWidthMode>) {
        self.settings.unified_feed_card_width_mode = mode;
        self.persist_shell_settings();
    }

    pub fn step_unified_feed_max_card_width(&mut self, delta: i32) -> u32 {
        let cur = self.settings.unified_feed_max_card_width.clamp(320, 2400) as i32;
        let next = (cur + delta).clamp(320, 2400) as u32;
        self.settings.unified_feed_max_card_width = next;
        self.unified_feed_max_card_width_draft = next.to_string();
        self.persist_shell_settings();
        next
    }

    pub fn set_unified_feed_max_card_width_input(&mut self, raw: String) {
        if let Ok(parsed) = raw.trim().parse::<u32>()
            && (320..=2400).contains(&parsed)
        {
            self.settings.unified_feed_max_card_width = parsed;
            self.persist_shell_settings();
        }
        self.unified_feed_max_card_width_draft = raw;
    }

    pub fn commit_unified_feed_max_card_width_input(&mut self) {
        if let Ok(parsed) = self.unified_feed_max_card_width_draft.trim().parse::<i64>() {
            let clamped = parsed.clamp(320, 2400) as u32;
            self.settings.unified_feed_max_card_width = clamped;
            self.unified_feed_max_card_width_draft = clamped.to_string();
            self.persist_shell_settings();
        } else {
            self.unified_feed_max_card_width_draft = self
                .settings
                .unified_feed_max_card_width
                .clamp(320, 2400)
                .to_string();
        }
    }

    pub fn reset_unified_feed_card_width(&mut self) {
        self.settings.unified_feed_card_width_mode = None;
        self.settings.unified_feed_max_card_width = 860;
        self.unified_feed_max_card_width_draft = "860".to_string();
        self.persist_shell_settings();
    }

    pub fn compiled_unified_feed_filter_rules(
        &self,
    ) -> &[(
        scry_core::FeedFilterRule,
        crate::text_matcher::CompiledTextMatcher,
    )] {
        &self.compiled_uf_filter_rules
    }

    pub fn recompile_unified_feed_filter_rules(&mut self) {
        self.compiled_uf_filter_rules = self
            .settings
            .unified_feed_filter_rules
            .iter()
            .map(|r| {
                let matcher =
                    crate::text_matcher::CompiledTextMatcher::compile_filter_pattern(&r.pattern);
                (r.clone(), matcher)
            })
            .collect();
    }

    pub fn unified_feed_filter_rules_text(&self) -> &str {
        &self.uf_filter_rules_text_draft
    }

    pub fn sync_unified_feed_filter_rules_text(&mut self) {
        self.uf_filter_rules_text_draft =
            scry_core::format_feed_filter_rules_text(&self.settings.unified_feed_filter_rules);
        self.uf_filter_rules_text_error = None;
    }

    pub fn set_unified_feed_filter_rules_text(&mut self, raw: String) -> SettingsOutcome {
        self.uf_filter_rules_text_draft = raw.clone();
        match scry_core::parse_feed_filter_rules_text(&raw) {
            Ok(rules) => {
                for rule in &rules {
                    if let Some((pat, flags)) =
                        crate::text_matcher::CompiledTextMatcher::parse_slash_regex(&rule.pattern)
                        && let Err(err) =
                            crate::text_matcher::CompiledTextMatcher::try_compile_slash_regex(
                                pat, flags, true,
                            )
                    {
                        self.uf_filter_rules_text_error = Some(err.clone());
                        self.status = Some(SettingsStatus::Error(err));
                        return SettingsOutcome::none();
                    }
                }
                self.uf_filter_rules_text_error = None;
                self.settings.unified_feed_filter_rules = rules;
                self.recompile_unified_feed_filter_rules();
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            Err(err) => {
                self.uf_filter_rules_text_error = Some(err.clone());
                self.status = Some(SettingsStatus::Error(err));
                SettingsOutcome::none()
            }
        }
    }

    pub fn add_unified_feed_filter_rule(&mut self) -> SettingsOutcome {
        let trimmed = self.uf_filter_draft_pattern.trim();
        if trimmed.is_empty() {
            self.status = Some(SettingsStatus::Error(
                "Unified Feed filter pattern cannot be empty.".to_string(),
            ));
            return SettingsOutcome::none();
        }
        if let Some((pat, flags)) =
            crate::text_matcher::CompiledTextMatcher::parse_slash_regex(trimmed)
            && let Err(err) =
                crate::text_matcher::CompiledTextMatcher::try_compile_slash_regex(pat, flags, true)
        {
            self.status = Some(SettingsStatus::Error(err));
            return SettingsOutcome::none();
        }
        let rule = scry_core::FeedFilterRule::new(trimmed.to_string(), self.uf_filter_draft_action);
        self.uf_filter_draft_pattern.clear();
        self.settings.unified_feed_filter_rules.push(rule);
        self.recompile_unified_feed_filter_rules();
        self.sync_unified_feed_filter_rules_text();
        self.persist_shell_settings();
        self.status = Some(SettingsStatus::Success(
            "Added Unified Feed filter rule.".to_string(),
        ));
        SettingsOutcome::none()
    }

    pub fn toggle_unified_feed_filter_rule(&mut self, index: usize) -> SettingsOutcome {
        if let Some(rule) = self.settings.unified_feed_filter_rules.get_mut(index) {
            rule.enabled = !rule.enabled;
            self.recompile_unified_feed_filter_rules();
            self.sync_unified_feed_filter_rules_text();
            self.persist_shell_settings();
        }
        SettingsOutcome::none()
    }

    pub fn remove_unified_feed_filter_rule(&mut self, index: usize) -> SettingsOutcome {
        if index < self.settings.unified_feed_filter_rules.len() {
            self.settings.unified_feed_filter_rules.remove(index);
            self.recompile_unified_feed_filter_rules();
            self.sync_unified_feed_filter_rules_text();
            self.persist_shell_settings();
        }
        SettingsOutcome::none()
    }

    pub fn clear_unified_feed_filter_rules(&mut self) -> SettingsOutcome {
        self.settings.unified_feed_filter_rules.clear();
        self.recompile_unified_feed_filter_rules();
        self.sync_unified_feed_filter_rules_text();
        self.persist_shell_settings();
        self.status = Some(SettingsStatus::Success(
            "Cleared Unified Feed filter rules.".to_string(),
        ));
        SettingsOutcome::none()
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

    pub fn set_sidebar_tab_style(&mut self, style: SidebarTabStyle) {
        self.settings.sidebar_tab_style = style;
        self.persist_shell_settings();
    }

    pub fn set_image_scaling_mode(&mut self, mode: ImageScalingMode) {
        self.settings.image_scaling_mode = mode;
        self.persist_shell_settings();
    }

    pub fn set_media_residency_policy(&mut self, policy: scry_core::MediaResidencyPolicy) {
        self.settings.media_residency_policy = policy;
        self.persist_shell_settings();
    }

    pub fn set_media_pin_scope(&mut self, scope: scry_core::MediaPinScope) {
        self.settings.media_pin_scope = scope;
        self.persist_shell_settings();
    }

    pub fn step_media_warm_budget_mib(&mut self, delta_mib: i32) {
        let next = self.settings.step_media_warm_budget_mib(delta_mib);
        self.media_warm_budget_draft = next.to_string();
        self.persist_shell_settings();
    }

    pub fn set_media_warm_budget_input(&mut self, raw: String) {
        if let Ok(parsed) = raw.trim().parse::<u32>()
            && (scry_core::MIN_MEDIA_WARM_BUDGET_MIB..=scry_core::MAX_MEDIA_WARM_BUDGET_MIB)
                .contains(&parsed)
        {
            self.settings.media_warm_budget_mib = parsed;
            self.persist_shell_settings();
        }
        self.media_warm_budget_draft = raw;
    }

    pub fn commit_media_warm_budget_input(&mut self) {
        if let Ok(parsed) = self.media_warm_budget_draft.trim().parse::<i64>() {
            let raw_u32 = parsed.clamp(0, i64::from(u32::MAX)) as u32;
            let clamped = scry_core::normalize_media_warm_budget_mib(raw_u32);
            self.settings.media_warm_budget_mib = clamped;
            self.media_warm_budget_draft = clamped.to_string();
            self.persist_shell_settings();
        } else {
            self.media_warm_budget_draft = scry_core::normalize_media_warm_budget_mib(
                self.settings.media_warm_budget_mib,
            )
            .to_string();
        }
    }

    pub fn reset_media_residency(&mut self) {
        self.settings.reset_media_residency();
        self.media_warm_budget_draft = scry_core::normalize_media_warm_budget_mib(
            self.settings.media_warm_budget_mib,
        )
        .to_string();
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

    pub fn set_keybind_modified_only(&mut self, modified_only: bool) {
        self.keybind_modified_only = modified_only;
    }

    pub fn set_keybind_scope_filter(&mut self, scope: KeybindScopeFilter) {
        self.keybind_scope_filter = scope;
    }

    /// Stages a direct-typed chord CSV draft for `target` without mutating [`ShellSettings`]
    /// or conflict-stripping any other row mid-keystroke.
    pub fn update_keybind_draft(&mut self, target: KeybindDraftKey, raw_csv: impl Into<String>) {
        self.keybind_drafts.insert(target, raw_csv.into());
    }

    /// Discards any uncommitted staged text draft for `target`, reverting the input to its active binding.
    pub fn cancel_keybind_draft(&mut self, target: &KeybindDraftKey) -> bool {
        self.keybind_drafts.remove(target).is_some()
    }

    fn effective_sequences_for_target(
        &self,
        target: &KeybindDraftKey,
        host: &impl SettingsPluginHost,
    ) -> Vec<String> {
        match target {
            KeybindDraftKey::Shell(action_name) => self
                .settings
                .shell_keybinds
                .get(action_name)
                .cloned()
                .unwrap_or_else(|| {
                    default_shell_keybinds()
                        .remove(action_name)
                        .unwrap_or_default()
                }),
            KeybindDraftKey::Stream(action_id) => self
                .settings
                .stream_keybinds
                .get(action_id)
                .cloned()
                .unwrap_or_else(|| {
                    default_stream_keybind_specs()
                        .into_iter()
                        .find(|s| &s.action_id == action_id)
                        .map(|s| s.default_sequences)
                        .unwrap_or_default()
                }),
            KeybindDraftKey::Plugin {
                plugin_id,
                action_id,
            } => self
                .settings
                .plugin_keybinds
                .get(plugin_id)
                .and_then(|m| m.get(action_id))
                .cloned()
                .unwrap_or_else(|| {
                    host.plugin_keybind_specs(plugin_id)
                        .into_iter()
                        .find(|s| &s.action_id == action_id)
                        .map(|s| s.default_sequences)
                        .unwrap_or_default()
                }),
        }
    }

    /// Commits a valid staged text draft for `target` (empty `""` commits `Unbound` `Vec::new()`;
    /// non-empty deduplicates via [`deduplicate_keybind_sequences`] and applies exclusive stripping
    /// strictly within `target`'s own scope). Leaves invalid syntax untouched until corrected or cancelled.
    pub fn commit_keybind_draft(
        &mut self,
        target: KeybindDraftKey,
        host: &mut impl SettingsPluginHost,
    ) -> bool {
        let Some(raw_csv) = self.keybind_drafts.get(&target).cloned() else {
            return false;
        };
        let Ok(parsed) = parse_keybind_sequence_csv(&raw_csv) else {
            return false;
        };
        let deduped = deduplicate_keybind_sequences(&parsed);
        let deduped_csv = deduped.join(", ");
        match target {
            KeybindDraftKey::Shell(action_name) => {
                self.set_shell_keybind(action_name, deduped_csv);
            }
            KeybindDraftKey::Stream(action_id) => {
                self.set_stream_keybind(action_id, deduped_csv);
            }
            KeybindDraftKey::Plugin {
                plugin_id,
                action_id,
            } => {
                self.set_plugin_keybind(plugin_id, action_id, deduped_csv, host);
            }
        }
        true
    }

    /// Handles input unfocus (`on_blur`) for `target`: commits valid drafts (skipping redundant writes
    /// when unchanged from effective sequences) and discards invalid drafts back to the last valid binding.
    pub fn blur_keybind_draft(
        &mut self,
        target: KeybindDraftKey,
        host: &mut impl SettingsPluginHost,
    ) {
        let Some(raw_csv) = self.keybind_drafts.get(&target).cloned() else {
            return;
        };
        match parse_keybind_sequence_csv(&raw_csv) {
            Ok(parsed) => {
                let deduped = deduplicate_keybind_sequences(&parsed);
                let current_eff = self.effective_sequences_for_target(&target, host);
                if deduped == current_eff {
                    self.keybind_drafts.remove(&target);
                } else {
                    let _ = self.commit_keybind_draft(target, host);
                }
            }
            Err(_) => {
                self.keybind_drafts.remove(&target);
            }
        }
    }

    fn apply_keybind_csv_for_scope(
        &mut self,
        draft_key: KeybindDraftKey,
        raw_csv: String,
        same_scope_draft: impl Fn(&KeybindDraftKey) -> bool,
        assign_fn: impl FnOnce(&mut ShellSettings, Vec<String>),
    ) -> bool {
        match parse_keybind_sequence_csv(&raw_csv) {
            Ok(parsed) => {
                let canonical_csv = deduplicate_keybind_sequences(&parsed).join(", ");
                assign_fn(&mut self.settings, parsed);
                self.keybind_drafts.retain(|k, _| !same_scope_draft(k));
                if raw_csv != canonical_csv {
                    self.keybind_drafts.insert(draft_key, raw_csv);
                }
                true
            }
            Err(_) => {
                self.keybind_drafts.insert(draft_key, raw_csv);
                false
            }
        }
    }

    pub fn set_shell_keybind(
        &mut self,
        action_name: impl Into<String>,
        raw_csv: impl Into<String>,
    ) {
        let action_name = action_name.into();
        let draft_key = KeybindDraftKey::Shell(action_name.clone());
        if self.apply_keybind_csv_for_scope(
            draft_key,
            raw_csv.into(),
            |k| matches!(k, KeybindDraftKey::Shell(_)),
            |settings, parsed| {
                assign_shell_keybind_exclusive(&mut settings.shell_keybinds, &action_name, parsed);
            },
        ) {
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
        let draft_key = KeybindDraftKey::Stream(action_id.clone());
        let specs = default_stream_keybind_specs();
        if self.apply_keybind_csv_for_scope(
            draft_key,
            raw_csv.into(),
            |k| matches!(k, KeybindDraftKey::Stream(_)),
            |settings, parsed| {
                assign_plugin_keybind_exclusive(
                    &mut settings.stream_keybinds,
                    &specs,
                    &action_id,
                    parsed,
                );
            },
        ) {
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
        let draft_key = KeybindDraftKey::Plugin {
            plugin_id: plugin_id.clone(),
            action_id: action_id.clone(),
        };
        let specs = host.plugin_keybind_specs(&plugin_id);
        let pid_filter = plugin_id.clone();
        if self.apply_keybind_csv_for_scope(
            draft_key,
            raw_csv.into(),
            |k| matches!(k, KeybindDraftKey::Plugin { plugin_id: pid, .. } if pid == &pid_filter),
            |settings, parsed| {
                assign_plugin_keybind_exclusive(
                    settings
                        .plugin_keybinds
                        .entry(plugin_id.clone())
                        .or_default(),
                    &specs,
                    &action_id,
                    parsed,
                );
            },
        ) {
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
        host.sync_shell_settings(&self.settings);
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

    pub fn set_external_player_command(&mut self, command: impl Into<String>) {
        let raw = command.into();
        let sanitized: String = raw.chars().filter(|&c| c != '\r' && c != '\n').collect();
        self.external_player_draft = sanitized.clone();
        self.settings.external_player_command = sanitized.trim().to_string();
        self.persist_shell_settings();
    }

    pub fn reset_external_player_command(&mut self) {
        self.settings.external_player_command =
            scry_core::DEFAULT_EXTERNAL_PLAYER_COMMAND.to_string();
        self.external_player_draft = self.settings.external_player_command.clone();
        self.persist_shell_settings();
    }

    pub fn set_yt_dlp_command(&mut self, command: impl Into<String>) {
        let raw = command.into();
        let sanitized: String = raw.chars().filter(|&c| c != '\r' && c != '\n').collect();
        self.yt_dlp_draft = sanitized.clone();
        let trimmed = sanitized.trim();
        self.settings.yt_dlp_command = if trimmed.is_empty() {
            scry_core::DEFAULT_YT_DLP_COMMAND.to_string()
        } else {
            trimmed.to_string()
        };
        self.persist_shell_settings();
    }

    pub fn reset_yt_dlp_command(&mut self) {
        self.settings.yt_dlp_command = scry_core::DEFAULT_YT_DLP_COMMAND.to_string();
        self.yt_dlp_draft.clear();
        self.persist_shell_settings();
    }

    pub fn reset_external_playback_commands(&mut self) {
        self.settings.reset_external_playback_commands();
        self.external_player_draft = self.settings.external_player_command.clone();
        self.yt_dlp_draft = if self.settings.yt_dlp_command == scry_core::DEFAULT_YT_DLP_COMMAND {
            String::new()
        } else {
            self.settings.yt_dlp_command.clone()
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
        for (pid, mappings) in host.legacy_shared_keybind_migrations() {
            self.settings.migrate_plugin_shared_keybinds(pid, mappings);
        }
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
        host.sync_shell_settings(&self.settings);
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
        host.sync_shell_settings(&self.settings);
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
                if from_window {
                    self.window_section = norm;
                    SettingsOutcome::none()
                } else {
                    let mut out = SettingsOutcome::none();
                    out.select_tab_section = Some(norm);
                    out
                }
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
            ShellSettingsMessage::IncreaseUiScale => {
                self.step_ui_scale(scry_core::UI_SCALE_STEP);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::DecreaseUiScale => {
                self.step_ui_scale(-scry_core::UI_SCALE_STEP);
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
            ShellSettingsMessage::SetSidebarTabStyle(style) => {
                self.set_sidebar_tab_style(style);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetImageScalingMode(mode) => {
                self.set_image_scaling_mode(mode);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetMediaResidencyPolicy(policy) => {
                self.set_media_residency_policy(policy);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetMediaPinScope(scope) => {
                self.set_media_pin_scope(scope);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::StepMediaWarmBudgetMib(delta) => {
                self.step_media_warm_budget_mib(delta);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetMediaWarmBudgetInput(raw) => {
                self.set_media_warm_budget_input(raw);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitMediaWarmBudgetInput => {
                self.commit_media_warm_budget_input();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetMediaResidency => {
                self.reset_media_residency();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::PurgeMediaCaches => {
                let mut out = SettingsOutcome::none();
                out.purge_media_caches = true;
                out
            }
            ShellSettingsMessage::SetUnifiedFeedCardWidthMode(mode) => {
                self.set_unified_feed_card_width_mode(mode);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(delta) => {
                self.step_unified_feed_max_card_width(delta);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetUnifiedFeedMaxCardWidthInput(raw) => {
                self.set_unified_feed_max_card_width_input(raw);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitUnifiedFeedMaxCardWidthInput => {
                self.commit_unified_feed_max_card_width_input();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetUnifiedFeedCardWidth => {
                self.reset_unified_feed_card_width();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleUnifiedFeedMediaOnly => {
                self.toggle_feed_media_only();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(action) => {
                self.uf_filter_draft_action = action;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern(pattern) => {
                self.uf_filter_draft_pattern = pattern;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::AddUnifiedFeedFilterRule => self.add_unified_feed_filter_rule(),
            ShellSettingsMessage::ToggleUnifiedFeedFilterRule(idx) => {
                self.toggle_unified_feed_filter_rule(idx)
            }
            ShellSettingsMessage::RemoveUnifiedFeedFilterRule(idx) => {
                self.remove_unified_feed_filter_rule(idx)
            }
            ShellSettingsMessage::ClearUnifiedFeedFilterRules => {
                self.clear_unified_feed_filter_rules()
            }
            ShellSettingsMessage::SetUnifiedFeedFilterRulesText(raw) => {
                self.set_unified_feed_filter_rules_text(raw)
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
            ShellSettingsMessage::FilterKeybindsChanged(q)
            | ShellSettingsMessage::SetKeybindSearchQuery(q) => {
                self.set_keybind_filter_query(q);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleKeybindModifiedOnly(modified_only) => {
                self.set_keybind_modified_only(modified_only);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SelectKeybindScopeFilter(scope) => {
                self.set_keybind_scope_filter(scope);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::UpdateKeybindDraft { target, raw_csv } => {
                self.update_keybind_draft(target, raw_csv);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitKeybindDraft(target) => {
                let _ = self.commit_keybind_draft(target, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BlurKeybindDraft(target) => {
                self.blur_keybind_draft(target, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CancelKeybindDraft(target) => {
                let _ = self.cancel_keybind_draft(&target);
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
            ShellSettingsMessage::StartRecordingKeybind(target) => {
                self.begin_keybind_recording(target, from_window);
                let mut out = SettingsOutcome::none();
                out.unfocus_inputs = true;
                out
            }
            ShellSettingsMessage::CommitRecordingKeybind => self.finish_keybind_recording(host),
            ShellSettingsMessage::CancelRecordingKeybind => {
                let _ = self.cancel_keybind_recording();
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
            ShellSettingsMessage::SetExternalPlayerCommand(cmd) => {
                self.set_external_player_command(cmd);
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetExternalPlayerCommand => {
                self.reset_external_player_command();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetYtDlpCommand(cmd) => {
                self.set_yt_dlp_command(cmd);
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetYtDlpCommand => {
                self.reset_yt_dlp_command();
                host.sync_shell_settings(&self.settings);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetExternalPlaybackCommands => {
                self.reset_external_playback_commands();
                host.sync_shell_settings(&self.settings);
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
            ShellSettingsMessage::SelectCookieImportSource(source) => {
                self.set_cookie_import_source(source, host);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CustomBrowserProfileDirChanged(val) => {
                self.custom_browser_profile_dir_draft = val;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveCustomBrowserProfileDir => {
                let raw = self.custom_browser_profile_dir_draft.trim().to_string();
                if raw.is_empty() {
                    self.status = Some(SettingsStatus::Error(
                        "Custom browser profile directory cannot be empty.".to_string(),
                    ));
                } else {
                    let path = PathBuf::from(&raw);
                    self.set_cookie_import_source(CookieImportSource::CustomDir(path), host);
                    self.status = Some(SettingsStatus::Success(format!(
                        "Selected custom browser profile directory: {raw}"
                    )));
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::BrowseCustomBrowserProfileDir => {
                let start = if self.custom_browser_profile_dir_draft.trim().is_empty() {
                    self.profile.config_dir.clone()
                } else {
                    PathBuf::from(self.custom_browser_profile_dir_draft.trim())
                };
                match self.io.pick_custom_browser_profile_dir(start) {
                    PickerAction::Immediate(Some(path)) => {
                        self.custom_browser_profile_dir_draft =
                            path.to_string_lossy().into_owned();
                        self.set_cookie_import_source(CookieImportSource::CustomDir(path), host);
                        SettingsOutcome::none()
                    }
                    PickerAction::Immediate(None) => SettingsOutcome::none(),
                    PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
                }
            }
            ShellSettingsMessage::ResetCustomBrowserProfileDir => {
                self.custom_browser_profile_dir_draft.clear();
                self.set_cookie_import_source(CookieImportSource::Auto, host);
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
                self.start_browser_cookie_import(None, host)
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
            ShellSettingsMessage::ToggleScreenshotSaveToDisk(enabled) => {
                self.settings.screenshot_save_to_disk = enabled;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ToggleScreenshotCopyToClipboard(enabled) => {
                self.settings.screenshot_copy_to_clipboard = enabled;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetScreenshotStorageMode(mode) => {
                self.settings.screenshot_storage_mode = mode;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ScreenshotsDirChanged(val) => {
                self.screenshots_dir_draft = val;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveScreenshotsDir => self.save_screenshots_dir_draft(host),
            ShellSettingsMessage::BrowseScreenshotsDir => self.browse_screenshots_dir(host),
            ShellSettingsMessage::OpenScreenshotsFolder => {
                let dir = self.effective_screenshots_directory();
                self.open_folder(dir);
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotsDir => self.relocate_screenshots_dir(None, host),
            ShellSettingsMessage::ToggleScreenshotCustomRenderWidth(custom) => {
                self.settings.screenshot_render_width = if custom {
                    let w = scry_core::normalize_screenshot_render_width(
                        self.settings.screenshot_render_width,
                    )
                    .unwrap_or(scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET);
                    self.screenshot_render_width_draft = w.to_string();
                    Some(w)
                } else {
                    None
                };
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::StepScreenshotRenderWidth(delta) => {
                let cur = scry_core::normalize_screenshot_render_width(
                    self.settings.screenshot_render_width,
                )
                .unwrap_or(scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET);
                let next_raw =
                    (cur as i32 + delta).max(scry_core::MIN_SCREENSHOT_RENDER_WIDTH as i32) as u32;
                let norm = scry_core::normalize_screenshot_render_width(Some(next_raw));
                if let Some(w) = norm {
                    self.screenshot_render_width_draft = w.to_string();
                }
                self.settings.screenshot_render_width = norm;
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SetScreenshotRenderWidthInput(raw) => {
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && (scry_core::MIN_SCREENSHOT_RENDER_WIDTH
                        ..=scry_core::MAX_SCREENSHOT_RENDER_WIDTH)
                        .contains(&parsed)
                {
                    self.settings.screenshot_render_width = Some(parsed);
                    host.sync_shell_settings(&self.settings);
                    self.persist_shell_settings();
                }
                self.screenshot_render_width_draft = raw;
                SettingsOutcome::none()
            }
            ShellSettingsMessage::CommitScreenshotRenderWidthInput => {
                if let Ok(parsed) = self.screenshot_render_width_draft.trim().parse::<i64>() {
                    let raw_u32 = parsed.clamp(0, i64::from(u32::MAX)) as u32;
                    if let Some(clamped) =
                        scry_core::normalize_screenshot_render_width(Some(raw_u32))
                    {
                        self.settings.screenshot_render_width = Some(clamped);
                        self.screenshot_render_width_draft = clamped.to_string();
                        host.sync_shell_settings(&self.settings);
                        self.persist_shell_settings();
                    }
                } else if let Some(cur) =
                    scry_core::normalize_screenshot_render_width(self.settings.screenshot_render_width)
                {
                    self.screenshot_render_width_draft = cur.to_string();
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotRenderWidth => {
                self.settings.screenshot_render_width = None;
                self.screenshot_render_width_draft =
                    scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET.to_string();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ScreenshotFilenameTemplateChanged { field, value } => {
                match field.as_str() {
                    "thread_template" => self.screenshot_filename_drafts.thread_template = value,
                    "container_template" => {
                        self.screenshot_filename_drafts.container_template = value
                    }
                    "target_single_post" => {
                        self.screenshot_filename_drafts.target_single_post = value
                    }
                    "target_selected_posts" => {
                        self.screenshot_filename_drafts.target_selected_posts = value
                    }
                    "target_full_stream" => {
                        self.screenshot_filename_drafts.target_full_stream = value
                    }
                    _ => {}
                }
                SettingsOutcome::none()
            }
            ShellSettingsMessage::SaveScreenshotFilenameConfig => {
                self.settings.screenshot_filename_config =
                    self.screenshot_filename_drafts.clone().normalized();
                self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Saved screenshot filename templates.".to_string(),
                ));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotFilenameConfig => {
                self.settings.screenshot_filename_config =
                    scry_core::ScreenshotFilenameConfig::default();
                self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Reset screenshot filename templates to default.".to_string(),
                ));
                SettingsOutcome::none()
            }
            ShellSettingsMessage::ResetScreenshotSettings => {
                self.settings.screenshot_save_to_disk = true;
                self.settings.screenshot_copy_to_clipboard = true;
                self.settings.screenshots_directory_override = None;
                self.settings.screenshot_storage_mode = scry_core::ScreenshotStorageMode::default();
                self.settings.screenshot_render_width = None;
                self.settings.screenshot_filename_config =
                    scry_core::ScreenshotFilenameConfig::default();
                self.screenshots_dir_draft = self
                    .effective_screenshots_directory()
                    .to_string_lossy()
                    .into_owned();
                self.screenshot_render_width_draft =
                    scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET.to_string();
                self.screenshot_filename_drafts = self.settings.screenshot_filename_config.clone();
                host.sync_shell_settings(&self.settings);
                self.persist_shell_settings();
                self.status = Some(SettingsStatus::Success(
                    "Reset screenshot settings to factory defaults.".to_string(),
                ));
                SettingsOutcome::none().with_rebind(false)
            }
        }
    }

    fn save_screenshots_dir_draft(
        &mut self,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let raw = self.screenshots_dir_draft.trim().to_string();
        if raw.is_empty() {
            self.status = Some(SettingsStatus::Error(
                "Screenshots Directory cannot be empty (use Reset to restore default).".to_string(),
            ));
            return SettingsOutcome::none();
        }
        self.relocate_screenshots_dir(Some(PathBuf::from(raw)), host)
    }

    fn relocate_screenshots_dir(
        &mut self,
        new_path: Option<PathBuf>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let default_dir = self.profile.default_screenshots_dir();
        self.settings.screenshots_directory_override =
            new_path.filter(|p| !p.as_os_str().is_empty() && p != &default_dir);
        let eff = self.effective_screenshots_directory();
        self.screenshots_dir_draft = eff.to_string_lossy().into_owned();
        host.sync_shell_settings(&self.settings);
        self.persist_shell_settings();
        self.status = Some(SettingsStatus::Success(format!(
            "Saved Screenshots Directory: {}",
            eff.display()
        )));
        SettingsOutcome::none().with_rebind(false)
    }

    fn browse_screenshots_dir(&mut self, host: &mut impl SettingsPluginHost) -> SettingsOutcome {
        let raw = self.screenshots_dir_draft.trim();
        let start = if raw.is_empty() {
            self.effective_screenshots_directory()
        } else {
            PathBuf::from(raw)
        };
        match self.io.pick_screenshots_dir(start) {
            PickerAction::Immediate(Some(path)) => self.relocate_screenshots_dir(Some(path), host),
            PickerAction::Immediate(None) => SettingsOutcome::none(),
            PickerAction::Request(req) => SettingsOutcome::none().with_picker_request(req),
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

    /// Configures deterministic sandbox browser profile directories used when
    /// [`ShellSettingsMessage::ImportCookiesFromLocalBrowser`] runs inside a sandboxed profile.
    pub fn set_sandbox_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.sandbox_browser_dirs = dirs;
    }

    pub fn sandbox_browser_dirs(&self) -> &[PathBuf] {
        &self.sandbox_browser_dirs
    }

    /// Configures deterministic `$PATH` directories used when resolving browser executables inside
    /// a sandboxed test profile.
    pub fn set_sandbox_path_dirs(&mut self, dirs: Option<Vec<PathBuf>>) {
        self.sandbox_path_dirs = dirs;
    }

    pub fn cookie_import_source(&self) -> &CookieImportSource {
        &self.settings.cookie_import_source
    }

    pub fn available_cookie_import_sources(&self) -> Vec<CookieImportSourceOption> {
        let detected = if !self.sandbox_browser_dirs.is_empty() || self.profile.is_sandboxed {
            discover_browser_profiles_in_dirs(&self.sandbox_browser_dirs)
        } else {
            discover_local_browser_profiles(false)
        };
        build_cookie_import_source_options(&detected, &self.settings.cookie_import_source)
    }

    pub fn sync_cookie_import_sources_to_host<H: SettingsPluginHost + ?Sized>(&self, host: &H) {
        let options = self.available_cookie_import_sources();
        for pid in host.registered_ids() {
            if let Some(store) = host.plugin_cookie_store(pid) {
                store.set_cookie_import_source(self.settings.cookie_import_source.clone());
                store.set_available_import_sources(options.clone());
            }
        }
    }

    pub fn set_cookie_import_source(
        &mut self,
        source: CookieImportSource,
        host: &mut impl SettingsPluginHost,
    ) {
        if let CookieImportSource::CustomDir(ref p) = source {
            self.custom_browser_profile_dir_draft = p.to_string_lossy().into_owned();
        }
        self.settings.cookie_import_source = source;
        self.settings = self.settings.clone().normalized();
        self.persist_shell_settings();
        host.sync_shell_settings(&self.settings);
        self.sync_cookie_import_sources_to_host(host);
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

    fn select_cookie_import_scope(&mut self, scope: impl Into<String>) {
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
            for target in
                host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone)
            {
                for spec in Self::effective_plugin_specs(&target.store, &target.domains) {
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
        match self.io.load_browser_cookies(
            self.settings.cookie_import_source.clone(),
            custom_dirs,
            self.sandbox_browser_dirs.clone(),
            specs,
            self.profile.is_sandboxed,
        ) {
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
    ) -> scry_core::CookieImportBatch {
        let bare_name = resolve_bare_cookie_name(fallback_domain, specs);
        let mut parsed = parse_cookie_import_input(raw, fallback_domain, bare_name, specs);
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
                        parsed.entries.push(scry_core::ImportedCookieEntry {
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
            let mut resolutions: Vec<(String, AuthRecoveryResolution)> = Vec::new();

            for target in targets {
                let eff_specs = Self::effective_plugin_specs(&target.store, &target.domains);
                let parsed =
                    Self::parse_batch_with_store_json_fallback(raw, fallback_domain, &eff_specs);
                for w in &parsed.warnings {
                    if !warnings.contains(w) {
                        warnings.push(w.clone());
                    }
                }
                let filtered = parsed.filtered_to_specs(&eff_specs);
                let count = target.store.apply_import_batch(&filtered);
                let ua_count = filtered.user_agents.len();
                if count > 0 || ua_count > 0 {
                    for dom in filtered.user_agents.keys() {
                        self.domain_user_agent_drafts
                            .remove(&(target.plugin_id.clone(), dom.clone()));
                    }
                    target.store.save_nonblocking(self.profile.is_sandboxed);
                    host.notify_plugin_cookies_updated(&target.plugin_id);
                    let applied = count.max(usize::from(ua_count > 0));
                    resolutions.push((
                        target.plugin_id.clone(),
                        AuthRecoveryResolution {
                            tab_id: None,
                            sub_key: None,
                            is_private: false,
                            is_manual_retry: false,
                            imported_count: applied,
                            status_feedback: None,
                        },
                    ));
                    if first_hit.is_none() {
                        let first_dom = filtered
                            .entries
                            .first()
                            .map(|e| resolve_domain_key(&e.cookie.domain, &eff_specs))
                            .or_else(|| filtered.user_agents.keys().next().cloned());
                        first_hit = Some((target.plugin_id.clone(), first_dom));
                    }
                    total_applied = total_applied.saturating_add(applied);
                    plugin_hits = plugin_hits.saturating_add(1);
                }
            }

            let mut out = SettingsOutcome::none();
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
                out.auth_recovery_resolutions = resolutions;
            } else if let Some(first_warn) = warnings.first() {
                self.status = Some(SettingsStatus::Error(first_warn.clone()));
            } else {
                self.status = Some(SettingsStatus::Error(format!(
                    "No cookies matched any enabled plugin's declared domains{src_suffix}."
                )));
            }
            return out;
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

        let mut out = SettingsOutcome::none();
        let count = store.apply_import_batch(&batch);
        let ua_count = batch.user_agents.len();
        if count > 0 || ua_count > 0 {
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
            let reported = count.max(usize::from(ua_count > 0));
            self.status = Some(SettingsStatus::Success(format!(
                "Imported {reported} cookie update(s) into {scope}{src_suffix}."
            )));
            out.auth_recovery_resolutions.push((
                scope.to_string(),
                AuthRecoveryResolution {
                    tab_id: None,
                    sub_key: None,
                    is_private: false,
                    is_manual_retry: false,
                    imported_count: reported,
                    status_feedback: None,
                },
            ));
        } else if let Some(first_warn) = parsed.warnings.first() {
            self.status = Some(SettingsStatus::Error(first_warn.clone()));
        } else {
            self.status = Some(SettingsStatus::Error(format!(
                "No matching cookies found for {scope}{src_suffix}."
            )));
        }
        out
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
            let mut resolutions: Vec<(String, AuthRecoveryResolution)> = Vec::new();

            for target in targets {
                let eff_specs = Self::effective_plugin_specs(&target.store, &target.domains);
                let filtered = report.batch.filtered_to_specs(&eff_specs);
                let count = target.store.apply_import_batch(&filtered);
                if count > 0 {
                    for dom in filtered.user_agents.keys() {
                        self.domain_user_agent_drafts
                            .remove(&(target.plugin_id.clone(), dom.clone()));
                    }
                    target.store.save_nonblocking(self.profile.is_sandboxed);
                    host.notify_plugin_cookies_updated(&target.plugin_id);
                    resolutions.push((
                        target.plugin_id.clone(),
                        AuthRecoveryResolution {
                            tab_id: None,
                            sub_key: None,
                            is_private: false,
                            is_manual_retry: false,
                            imported_count: count,
                            status_feedback: None,
                        },
                    ));
                    if first_hit.is_none() {
                        let first_dom = filtered
                            .entries
                            .first()
                            .map(|e| resolve_domain_key(&e.cookie.domain, &eff_specs))
                            .or_else(|| filtered.user_agents.keys().next().cloned());
                        first_hit = Some((target.plugin_id.clone(), first_dom));
                    }
                    total_applied = total_applied.saturating_add(count);
                    plugin_hits = plugin_hits.saturating_add(1);
                }
            }

            let mut out = SettingsOutcome::none();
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
                out.auth_recovery_resolutions = resolutions;
            } else if let Some(diag) = report.diagnostics.first() {
                self.status = Some(SettingsStatus::Error(diag.clone()));
            } else {
                self.status = Some(SettingsStatus::Error(format!(
                    "No matching cookies found {src_label}."
                )));
            }
            return out;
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
        let mut out = SettingsOutcome::none();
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
            out.auth_recovery_resolutions.push((
                scope.to_string(),
                AuthRecoveryResolution {
                    tab_id: None,
                    sub_key: None,
                    is_private: false,
                    is_manual_retry: false,
                    imported_count: count,
                    status_feedback: None,
                },
            ));
        } else if let Some(diag) = report.diagnostics.first() {
            self.status = Some(SettingsStatus::Error(diag.clone()));
        } else {
            self.status = Some(SettingsStatus::Error(format!(
                "No matching cookies found for {scope} {src_label}."
            )));
        }
        out
    }

    /// Executes an inline [`AuthRecoveryRequest`] for `plugin_id` centrally through
    /// [`SettingsController`], returning any async/clipboard/picker tasks or ready
    /// [`AuthRecoveryResolution`]s.
    pub fn handle_auth_recovery_request(
        &mut self,
        plugin_id: &str,
        req: AuthRecoveryRequest,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        match req.action.clone() {
            AuthRecoveryAction::OpenBrowser => {
                self.launch_auth_recovery_url(&req.browser_url);
                SettingsOutcome::none()
            }
            AuthRecoveryAction::SelectSource(source) => {
                self.set_cookie_import_source(source, host);
                SettingsOutcome::none()
            }
            AuthRecoveryAction::BrowseCustomSourceDir => {
                self.handle_ui_message(ShellSettingsMessage::BrowseCustomBrowserProfileDir, false, host)
            }
            AuthRecoveryAction::Retry => {
                let mut out = SettingsOutcome::none();
                out.auth_recovery_resolutions.push((
                    plugin_id.to_string(),
                    AuthRecoveryResolution {
                        tab_id: req.tab_id,
                        sub_key: req.sub_key,
                        is_private: req.is_private,
                        is_manual_retry: true,
                        imported_count: 0,
                        status_feedback: None,
                    },
                ));
                out
            }
            AuthRecoveryAction::PasteCookies => {
                let pid = plugin_id.to_string();
                SettingsOutcome::none().with_clipboard_read(ClipboardReadRequest::new(
                    ClipboardReadKind::Text,
                    move |data| {
                        SettingsEvent(SettingsEventInner::AuthRecoveryClipboardRead(Box::new((
                            pid.clone(),
                            req.clone(),
                            data.text,
                        ))))
                    },
                ))
            }
            AuthRecoveryAction::ImportFromBrowser => {
                let Some(store) = host.plugin_cookie_store(plugin_id) else {
                    return SettingsOutcome::none();
                };
                let declared = host.plugin_cookie_domains(plugin_id);
                let mut specs = Self::effective_plugin_specs(&store, &declared);
                let norm_dom = normalize_cookie_domain(&req.domain);
                if !norm_dom.is_empty() && !specs.iter().any(|s| s.matches_host(&norm_dom)) {
                    specs.push(CookieDomainSpec::new(norm_dom));
                }
                let staged_dirs = if !self.sandbox_browser_dirs.is_empty() {
                    self.sandbox_browser_dirs.clone()
                } else {
                    req.sandbox_browser_dirs.clone()
                };
                let pid = plugin_id.to_string();
                let req_clone = req.clone();
                match self.io.load_browser_cookies(
                    self.settings.cookie_import_source.clone(),
                    None,
                    staged_dirs,
                    specs,
                    self.profile.is_sandboxed,
                ) {
                    SettingsIoFuture::Immediate(Ok(report)) => {
                        self.finish_auth_recovery_browser_import(&pid, req_clone, report, host)
                    }
                    SettingsIoFuture::Immediate(Err(err)) => {
                        let mut out = SettingsOutcome::none();
                        out.auth_recovery_resolutions.push((
                            pid,
                            AuthRecoveryResolution {
                                tab_id: req.tab_id,
                                sub_key: req.sub_key,
                                is_private: req.is_private,
                                is_manual_retry: false,
                                imported_count: 0,
                                status_feedback: Some(err),
                            },
                        ));
                        out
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
                            SettingsEvent(SettingsEventInner::AuthRecoveryBrowserCookiesLoaded(
                                Box::new((pid, req_clone, report)),
                            ))
                        }))
                    }
                }
            }
        }
    }

    fn finish_auth_recovery_browser_import(
        &mut self,
        plugin_id: &str,
        req: AuthRecoveryRequest,
        report: BrowserCookieImportReport,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let mut out = SettingsOutcome::none();
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return out;
        };
        let declared = host.plugin_cookie_domains(plugin_id);
        let mut filter_specs = Self::effective_plugin_specs(&store, &declared);
        let norm_dom = normalize_cookie_domain(&req.domain);
        if !norm_dom.is_empty() && !filter_specs.iter().any(|s| s.matches_host(&norm_dom)) {
            filter_specs.push(CookieDomainSpec::new(norm_dom.clone()));
        }
        let filtered = report.batch.filtered_to_specs(&filter_specs);
        let count = store.apply_import_batch_with_privacy(&filtered, req.is_private);
        if count > 0 {
            if !req.is_private {
                for dom in filtered.user_agents.keys() {
                    self.domain_user_agent_drafts
                        .remove(&(plugin_id.to_string(), dom.clone()));
                }
                store.save_nonblocking(self.profile.is_sandboxed);
            }
            host.notify_plugin_cookies_updated(plugin_id);
        }
        let src_label = self.settings.cookie_import_source.display_label();
        let target_label = if norm_dom.is_empty() {
            plugin_id
        } else {
            norm_dom.as_str()
        };
        let feedback = if count > 0 {
            None
        } else if let Some(diag) = report.diagnostics.first() {
            Some(diag.clone())
        } else {
            Some(format!(
                "No matching cookies found in {src_label} for {target_label}."
            ))
        };
        out.auth_recovery_resolutions.push((
            plugin_id.to_string(),
            AuthRecoveryResolution {
                tab_id: req.tab_id,
                sub_key: req.sub_key,
                is_private: req.is_private,
                is_manual_retry: false,
                imported_count: count,
                status_feedback: feedback,
            },
        ));
        out
    }

    fn finish_auth_recovery_clipboard_read(
        &mut self,
        plugin_id: &str,
        req: AuthRecoveryRequest,
        text: Option<String>,
        host: &mut impl SettingsPluginHost,
    ) -> SettingsOutcome {
        let mut out = SettingsOutcome::none();
        let Some(raw) = text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
            out.auth_recovery_resolutions.push((
                plugin_id.to_string(),
                AuthRecoveryResolution {
                    tab_id: req.tab_id,
                    sub_key: req.sub_key,
                    is_private: req.is_private,
                    is_manual_retry: false,
                    imported_count: 0,
                    status_feedback: Some(
                        "Clipboard does not contain cookies, HTTP headers, or a Copy as cURL command."
                            .to_string(),
                    ),
                },
            ));
            return out;
        };
        let Some(store) = host.plugin_cookie_store(plugin_id) else {
            return out;
        };
        let declared = host.plugin_cookie_domains(plugin_id);
        let eff_specs = Self::effective_plugin_specs(&store, &declared);
        let mut parse_specs = eff_specs.clone();
        let norm_dom = normalize_cookie_domain(&req.domain);
        if !norm_dom.is_empty() && !parse_specs.iter().any(|s| s.matches_host(&norm_dom)) {
            parse_specs.push(CookieDomainSpec::new(norm_dom.clone()));
        }
        let fallback_dom = (!norm_dom.is_empty())
            .then_some(norm_dom.as_str())
            .or_else(|| eff_specs.first().map(|s| s.primary_domain.as_str()));
        let parsed = Self::parse_batch_with_store_json_fallback(&raw, fallback_dom, &parse_specs);
        let filtered = if !parse_specs.is_empty() {
            parsed.filtered_to_specs(&parse_specs)
        } else {
            parsed.clone()
        };
        let count = store.apply_import_batch_with_privacy(&filtered, req.is_private);
        let ua_count = filtered.user_agents.len();
        let applied = count.max(usize::from(ua_count > 0));
        if applied > 0 {
            if !req.is_private {
                for dom in filtered.user_agents.keys() {
                    self.domain_user_agent_drafts
                        .remove(&(plugin_id.to_string(), dom.clone()));
                }
                store.save_nonblocking(self.profile.is_sandboxed);
            }
            host.notify_plugin_cookies_updated(plugin_id);
        }
        let target_label = fallback_dom.unwrap_or(plugin_id);
        let feedback = if applied > 0 {
            None
        } else if let Some(first_warn) = parsed.warnings.first() {
            Some(first_warn.clone())
        } else {
            Some(format!(
                "No matching cookies found in clipboard for {target_label}."
            ))
        };
        out.auth_recovery_resolutions.push((
            plugin_id.to_string(),
            AuthRecoveryResolution {
                tab_id: req.tab_id,
                sub_key: req.sub_key,
                is_private: req.is_private,
                is_manual_retry: false,
                imported_count: applied,
                status_feedback: feedback,
            },
        ));
        out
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

    fn privacy_cookies_view_model<H: SettingsPluginHost + ?Sized>(
        &self,
        host: &H,
    ) -> PrivacyCookiesViewModel {
        let now_unix = current_unix_timestamp();
        let raw_targets =
            host.enabled_plugin_cookie_targets(&self.settings, self.profile.is_standalone);

        let mut targets: Vec<PrivacyCookieTargetSummary> = Vec::with_capacity(raw_targets.len());
        let mut import_domain_pills: Vec<String> = Vec::new();

        for target in &raw_targets {
            let eff_specs = Self::effective_plugin_specs(&target.store, &target.domains);
            let snap = target.store.snapshot();
            let challenged = target.store.cf_challenged_domains();
            let total_cookies: usize = snap.origins.values().map(|j| j.cookies.len()).sum();
            let has_warning = !challenged.is_empty()
                || snap
                    .origins
                    .keys()
                    .any(|dk| snap.has_unverified_clearance_ua(dk));

            targets.push(PrivacyCookieTargetSummary {
                plugin_id: target.plugin_id.clone(),
                plugin_name: target.plugin_name.clone(),
                total_cookies,
                has_warning,
            });

            if self.cookie_import_scope == ALL_PLUGINS_COOKIE_SCOPE
                || self.cookie_import_scope == target.plugin_id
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
                .any(|t| t.plugin_id == self.cookie_import_scope)
        {
            self.cookie_import_scope.clone()
        } else {
            ALL_PLUGINS_COOKIE_SCOPE.to_string()
        };

        let resolved_plugin = self
            .cookie_inspector_plugin_id
            .as_ref()
            .and_then(|sel| raw_targets.iter().find(|t| &t.plugin_id == sel))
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

        if let Some(target) = resolved_plugin {
            let pid = &target.plugin_id;
            let pname = &target.plugin_name;
            let store = &target.store;
            let specs = &target.domains;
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
            cookie_import_source: self.settings.cookie_import_source.clone(),
            cookie_import_source_options: self.available_cookie_import_sources(),
            custom_browser_profile_dir_draft: self.custom_browser_profile_dir_draft.clone(),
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

    fn build_screenshots_spec(&self) -> SettingsSectionSpec<ShellSettingsMessage> {
        let default_shots_str = self
            .profile
            .default_screenshots_dir()
            .to_string_lossy()
            .into_owned();
        let active_shots_str = self
            .effective_screenshots_directory()
            .to_string_lossy()
            .into_owned();
        let is_shots_custom = self.settings.screenshots_directory_override.is_some();
        let show_shots_reset =
            is_shots_custom || self.screenshots_dir_draft.trim() != default_shots_str;

        let mut shots_path_row = SettingsPathRowData::new(
            "Screenshots Directory",
            "Path to screenshots directory...",
            &self.screenshots_dir_draft,
            &active_shots_str,
            ShellSettingsMessage::ScreenshotsDirChanged,
        )
        .with_save(ShellSettingsMessage::SaveScreenshotsDir)
        .with_on_browse(ShellSettingsMessage::BrowseScreenshotsDir)
        .with_open_folder(ShellSettingsMessage::OpenScreenshotsFolder)
        .with_reset(show_shots_reset.then_some(ShellSettingsMessage::ResetScreenshotsDir));
        shots_path_row.show_active_caption = is_shots_custom;

        let storage_mode = self.settings.screenshot_storage_mode;
        let storage_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_screenshot_storage_hard_path",
                "Global Screenshots Folder",
                storage_mode == scry_core::ScreenshotStorageMode::HardPath,
                ShellSettingsMessage::SetScreenshotStorageMode(
                    scry_core::ScreenshotStorageMode::HardPath,
                ),
            ),
            SettingsChoiceOption::new(
                "scry_settings_screenshot_storage_relative_archive",
                "Relative to Archive",
                storage_mode == scry_core::ScreenshotStorageMode::RelativeToArchive,
                ShellSettingsMessage::SetScreenshotStorageMode(
                    scry_core::ScreenshotStorageMode::RelativeToArchive,
                ),
            ),
        ];

        let outputs_card = SettingsCardSpec::new(
            "Outputs & Destination",
            vec![
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_screenshot_save_to_disk",
                    "Save screenshots to disk",
                    Some(
                        "Automatically write captured PNGs to disk on public tabs. Private tabs never auto-write to disk unless saved explicitly via Save Screenshot As…."
                            .to_string(),
                    ),
                    self.settings.screenshot_save_to_disk,
                    ShellSettingsMessage::ToggleScreenshotSaveToDisk,
                ),
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_screenshot_copy_to_clipboard",
                    "Copy screenshots to clipboard",
                    Some(
                        "Copy captured RGBA images directly to the system clipboard."
                            .to_string(),
                    ),
                    self.settings.screenshot_copy_to_clipboard,
                    ShellSettingsMessage::ToggleScreenshotCopyToClipboard,
                ),
                SettingsControlSpec::SegmentedChoices {
                    label: Some("Storage Mode".to_string()),
                    description: Some(
                        "Relative to Archive saves inside a thread or conversation's local archive screenshots/ folder when archived/pinned, and falls back cleanly to Screenshots Directory for unarchived streams and Unified Feeds."
                            .to_string(),
                    ),
                    options: storage_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                },
                SettingsControlSpec::PathRow(shots_path_row),
            ],
        )
        .with_id("scry_settings_screenshots_outputs_card")
        .with_subtitle(
            "Configure where card and stream screenshots are saved and copied across all plugins and Unified Feeds.",
        );

        let custom_width = self.settings.screenshot_render_width;
        let width_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_screenshot_width_viewport",
                "Active Viewport Width",
                custom_width.is_none(),
                ShellSettingsMessage::ToggleScreenshotCustomRenderWidth(false),
            ),
            SettingsChoiceOption::new(
                "scry_settings_screenshot_width_fixed",
                "Fixed Width Override",
                custom_width.is_some(),
                ShellSettingsMessage::ToggleScreenshotCustomRenderWidth(true),
            ),
        ];
        let mut geom_controls = vec![SettingsControlSpec::SegmentedChoices {
            label: Some("Offscreen Render Width".to_string()),
            description: Some(
                "Use the active tab's content width or lock offscreen captures to a consistent pixel width."
                    .to_string(),
            ),
            options: width_opts,
            trailing_badges: Vec::new(),
            reset: None,
        }];
        if let Some(clamped) = scry_core::normalize_screenshot_render_width(custom_width) {
            geom_controls.push(SettingsControlSpec::Stepper {
                label: "Fixed Render Width".to_string(),
                description: Some(
                    "Logical pixel width for offscreen card layout (240px – 4096px)."
                        .to_string(),
                ),
                value_display: format!("{clamped}px"),
                inline_input: Some(SettingsInlineInput {
                    value: self.screenshot_render_width_draft.clone(),
                    placeholder: scry_core::DEFAULT_SCREENSHOT_RENDER_WIDTH_PRESET.to_string(),
                    width_px: 56.0,
                    on_input: Arc::new(ShellSettingsMessage::SetScreenshotRenderWidthInput),
                    on_submit: Some(ShellSettingsMessage::CommitScreenshotRenderWidthInput),
                }),
                decrement_label: "−80px".to_string(),
                on_decrement: (clamped > scry_core::MIN_SCREENSHOT_RENDER_WIDTH).then_some(
                    ShellSettingsMessage::StepScreenshotRenderWidth(
                        -scry_core::SCREENSHOT_RENDER_WIDTH_STEP,
                    ),
                ),
                increment_label: "+80px".to_string(),
                on_increment: (clamped < scry_core::MAX_SCREENSHOT_RENDER_WIDTH).then_some(
                    ShellSettingsMessage::StepScreenshotRenderWidth(
                        scry_core::SCREENSHOT_RENDER_WIDTH_STEP,
                    ),
                ),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::chip(
                    "Use Viewport",
                    ShellSettingsMessage::ResetScreenshotRenderWidth,
                )),
            });
        }
        let geom_card = SettingsCardSpec::new("Render Geometry", geom_controls).with_subtitle(
            "Cards are rendered headlessly without focus rings, hover highlights, or selection checkboxes.",
        );

        let fn_draft = &self.screenshot_filename_drafts;
        let fn_saved = &self.settings.screenshot_filename_config;
        let fn_default = scry_core::ScreenshotFilenameConfig::default();
        let fn_dirty = fn_draft.clone().normalized() != *fn_saved;
        let fn_modified = *fn_saved != fn_default || fn_dirty;
        let sample_preview = fn_draft.clone().normalized().format_filename_utc(
            &scry_core::ScreenshotFilenameContext {
                plugin: "chan".to_string(),
                site: "4chan".to_string(),
                collection: "g".to_string(),
                stream: "110203754".to_string(),
                author: "Anonymous".to_string(),
                title: "rust-daily".to_string(),
                mode: "thread".to_string(),
                scope: scry_core::ScreenshotCaptureScope::SelectedOrFocused,
                item_ids: vec![110203754, 110203800],
                is_container: false,
            },
            1_750_000_000,
        );

        let make_tpl_row = |field_key: &'static str,
                            label: &'static str,
                            desc: &'static str,
                            val: &str,
                            placeholder: &'static str| {
            SettingsControlSpec::TextInput {
                label: label.to_string(),
                description: Some(desc.to_string()),
                value: val.to_string(),
                placeholder: placeholder.to_string(),
                is_password: false,
                input_width: Some(320.0),
                on_input: Arc::new(move |value| {
                    ShellSettingsMessage::ScreenshotFilenameTemplateChanged {
                        field: field_key.to_string(),
                        value,
                    }
                }),
                on_submit: Some(ShellSettingsMessage::SaveScreenshotFilenameConfig),
                trailing_button: None,
                reset: None,
            }
        };

        let templates_card = SettingsCardSpec::new(
            "Filename Templates",
            vec![
                SettingsControlSpec::InfoCallout {
                    id: Some("scry_settings_screenshot_tokens_help".to_string()),
                    text: format!(
                        "Tokens: {{plugin}}, {{site}}, {{collection}}/{{board}}, {{stream}}/{{thread}}, {{author}}, {{title}}, {{mode}}, {{target}}, {{post}}, {{first}}, {{last}}, {{count}}, and strftime {{%Y%m%d-%H%M%S}}. Preview: {sample_preview}"
                    ),
                    tone: SettingsTone::Info,
                    trailing_button: None,
                },
                make_tpl_row(
                    "thread_template",
                    "Stream / Thread Filename",
                    "Used for single-tab threads, conversations, and timelines.",
                    &fn_draft.thread_template,
                    scry_core::DEFAULT_SCREENSHOT_THREAD_TEMPLATE,
                ),
                make_tpl_row(
                    "container_template",
                    "Container / Unified Feed Filename",
                    "Used for merged containers and cross-plugin Unified Feeds.",
                    &fn_draft.container_template,
                    scry_core::DEFAULT_SCREENSHOT_CONTAINER_TEMPLATE,
                ),
                make_tpl_row(
                    "target_single_post",
                    "Single Card {target} Segment",
                    "Substituted into {target} when capturing one card.",
                    &fn_draft.target_single_post,
                    scry_core::DEFAULT_SCREENSHOT_TARGET_SINGLE_POST,
                ),
                make_tpl_row(
                    "target_selected_posts",
                    "Selected Cards {target} Segment",
                    "Substituted into {target} when capturing multiple selected cards.",
                    &fn_draft.target_selected_posts,
                    scry_core::DEFAULT_SCREENSHOT_TARGET_SELECTED_POSTS,
                ),
                make_tpl_row(
                    "target_full_stream",
                    "Full Stream {target} Segment",
                    "Substituted into {target} on Screenshot Stream.",
                    &fn_draft.target_full_stream,
                    scry_core::DEFAULT_SCREENSHOT_TARGET_FULL_STREAM,
                ),
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: {
                        let mut btns = vec![SettingsButtonSpec::secondary(
                            "Save Filename Templates",
                            ShellSettingsMessage::SaveScreenshotFilenameConfig,
                        )];
                        if fn_modified {
                            btns.push(SettingsButtonSpec::secondary(
                                "Reset Filename Templates",
                                ShellSettingsMessage::ResetScreenshotFilenameConfig,
                            ));
                        }
                        btns.push(SettingsButtonSpec::secondary(
                            "Reset All Screenshot Settings",
                            ShellSettingsMessage::ResetScreenshotSettings,
                        ));
                        btns
                    },
                },
            ],
        )
        .with_subtitle("Customize automatic PNG filenames across all plugins.");

        SettingsSectionSpec::new(vec![outputs_card, geom_card, templates_card])
    }

    fn build_appearance_spec(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::new();
        let is_custom = self.settings.theme.eq_ignore_ascii_case("custom");

        // 1. Global Shell Theme
        let mut preset_opts = Vec::with_capacity(ThemePreset::ALL.len() + 1);
        for &preset in ThemePreset::ALL {
            preset_opts.push(SettingsChoiceOption::new(
                preset.id(),
                preset.label(),
                self.settings.theme.eq_ignore_ascii_case(preset.id()),
                ShellSettingsMessage::SetGlobalTheme(preset.id().to_string()),
            ));
        }
        preset_opts.push(SettingsChoiceOption::new(
            "custom",
            "Custom",
            is_custom,
            ShellSettingsMessage::SetGlobalTheme("custom".to_string()),
        ));

        let mut global_theme_controls = vec![SettingsControlSpec::SegmentedChoices {
            label: None,
            description: None,
            options: preset_opts,
            trailing_badges: Vec::new(),
            reset: None,
        }];
        if is_custom {
            let seed_buttons: Vec<SettingsButtonSpec<ShellSettingsMessage>> = ThemePreset::ALL
                .iter()
                .map(|&preset| {
                    SettingsButtonSpec::secondary(
                        preset.label(),
                        ShellSettingsMessage::LoadPresetIntoGlobalCustom(preset.id().to_string()),
                    )
                })
                .collect();
            global_theme_controls.push(SettingsControlSpec::ButtonRow {
                label: Some("Load Preset into Custom".to_string()),
                description: Some(
                    "Seed all 19 semantic color tokens from a built-in theme preset.".to_string(),
                ),
                buttons: seed_buttons,
            });
        }
        cards.push(
            SettingsCardSpec::new("Global Shell Theme", global_theme_controls).with_subtitle(
                "Applies across Browser Shell chrome and plugins that follow the global theme.",
            ),
        );

        if is_custom {
            let custom = self
                .settings
                .custom_colors
                .clone()
                .unwrap_or_else(|| self.settings.global_colors());
            self.append_custom_color_group_cards(
                &mut cards,
                &custom,
                None,
                |field, value| ShellSettingsMessage::SetCustomColorField { field, value },
            );
        }

        // 2. Display & Typography
        let vm = DisplayTypographyViewModel::from_settings(&self.settings);
        let mut typo_card = SettingsCardSpec::new(
            DISPLAY_TYPOGRAPHY_CARD_TITLE,
            vec![
                SettingsControlSpec::Stepper {
                    label: UI_SCALE_ROW_LABEL.to_string(),
                    description: Some(UI_SCALE_ROW_DESC.to_string()),
                    value_display: vm.scale_pill_label,
                    inline_input: None,
                    decrement_label: "−".to_string(),
                    on_decrement: vm
                        .can_dec_scale
                        .then_some(ShellSettingsMessage::DecreaseUiScale),
                    increment_label: "+".to_string(),
                    on_increment: vm
                        .can_inc_scale
                        .then_some(ShellSettingsMessage::IncreaseUiScale),
                    extra_chips: Vec::new(),
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        vm.is_scale_modified,
                        ShellSettingsMessage::ResetUiScale,
                    )),
                },
                SettingsControlSpec::Stepper {
                    label: UI_FONT_ROW_LABEL.to_string(),
                    description: Some(UI_FONT_ROW_DESC.to_string()),
                    value_display: vm.ui_font_pill_label,
                    inline_input: None,
                    decrement_label: "−1pt".to_string(),
                    on_decrement: vm
                        .can_dec_ui_pt
                        .then_some(ShellSettingsMessage::DecreaseUiFontSize),
                    increment_label: "+1pt".to_string(),
                    on_increment: vm
                        .can_inc_ui_pt
                        .then_some(ShellSettingsMessage::IncreaseUiFontSize),
                    extra_chips: Vec::new(),
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        vm.is_ui_pt_modified,
                        ShellSettingsMessage::ResetUiFontSize,
                    )),
                },
                SettingsControlSpec::Stepper {
                    label: TAB_FONT_ROW_LABEL.to_string(),
                    description: Some(TAB_FONT_ROW_DESC.to_string()),
                    value_display: vm.tab_font_pill_label,
                    inline_input: None,
                    decrement_label: "−1pt".to_string(),
                    on_decrement: vm
                        .can_dec_tab_pt
                        .then_some(ShellSettingsMessage::DecreaseTabFontSize),
                    increment_label: "+1pt".to_string(),
                    on_increment: vm
                        .can_inc_tab_pt
                        .then_some(ShellSettingsMessage::IncreaseTabFontSize),
                    extra_chips: Vec::new(),
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        vm.is_tab_pt_modified,
                        ShellSettingsMessage::ResetTabFontSize,
                    )),
                },
            ],
        )
        .with_subtitle(DISPLAY_TYPOGRAPHY_CARD_SUBTITLE);
        if vm.any_modified {
            typo_card = typo_card.with_reset(
                "Reset All",
                ShellSettingsMessage::ResetDisplayAndTypography,
            );
        }
        cards.push(typo_card);

        // 3. Sidebar Tabs
        let tab_style_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = SidebarTabStyle::ALL
            .iter()
            .map(|&style| {
                SettingsChoiceOption::new(
                    format!("scry_settings_sidebar_tab_style_{}", style.id()),
                    style.label(),
                    self.settings.sidebar_tab_style == style,
                    ShellSettingsMessage::SetSidebarTabStyle(style),
                )
            })
            .collect();
        let mut sidebar_tabs_card = SettingsCardSpec::new(
            "Sidebar Tabs",
            vec![SettingsControlSpec::SegmentedChoices {
                label: Some("Tab Row Background".to_string()),
                description: Some(
                    "Choose transparent minimal rows or filled card backgrounds in the sidebar tab tree."
                        .to_string(),
                ),
                options: tab_style_opts,
                trailing_badges: Vec::new(),
                reset: None,
            }],
        );
        if self.settings.sidebar_tab_style != SidebarTabStyle::default() {
            sidebar_tabs_card = sidebar_tabs_card.with_reset(
                "Reset",
                ShellSettingsMessage::SetSidebarTabStyle(SidebarTabStyle::default()),
            );
        }
        cards.push(sidebar_tabs_card);

        // 4. Smooth Scrolling
        let mut smooth_card = SettingsCardSpec::new(
            "Smooth Scrolling",
            vec![
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_smooth_wheel_scrolling",
                    "Mouse wheel & scrollbar",
                    Some(
                        "Smoothly interpolate discrete mouse-wheel notches and scrollbar rail clicks across frames."
                            .to_string(),
                    ),
                    self.settings.smooth_wheel_scrolling,
                    ShellSettingsMessage::ToggleSmoothWheelScrolling,
                ),
                SettingsControlSpec::toggle_with_id(
                    "scry_settings_smooth_keyboard_scrolling",
                    "Keyboard & navigation",
                    Some(
                        "Animate keyboard steps, half/full-page scrolls, quote jumps, and search navigation."
                            .to_string(),
                    ),
                    self.settings.smooth_keyboard_scrolling,
                    ShellSettingsMessage::ToggleSmoothKeyboardScrolling,
                ),
            ],
        )
        .with_subtitle(
            "Interpolate scroll movements across frames instead of jumping immediately. Disabled by default for instant response.",
        );
        if self.settings.smooth_wheel_scrolling || self.settings.smooth_keyboard_scrolling {
            smooth_card =
                smooth_card.with_reset("Reset", ShellSettingsMessage::ResetSmoothScrolling);
        }
        cards.push(smooth_card);

        // 5. Sidebar Chrome & Per-Plugin Theme Overrides (multi-plugin shell)
        if !self.profile.is_standalone && !plugins.is_empty() {
            cards.push(SettingsCardSpec::new(
                "Sidebar Chrome Theme",
                vec![SettingsControlSpec::toggle(
                    "Keep sidebar on global theme",
                    Some(
                        "Keep sidebar chrome on the global theme when viewing plugin tabs with custom overrides."
                            .to_string(),
                    ),
                    self.settings.keep_sidebar_global_theme,
                    ShellSettingsMessage::ToggleKeepSidebarGlobal,
                )],
            ));

            for plug in plugins {
                let current_override = self.settings.plugin_themes.get(&plug.plugin_id);
                let current_theme = current_override.map(|o| o.theme.as_str());
                let plug_is_custom =
                    current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case("custom"));

                let ov_opts = self.build_plugin_theme_override_options(&plug.plugin_id, current_theme);
                let mut plug_controls = vec![SettingsControlSpec::SegmentedChoices {
                    label: None,
                    description: None,
                    options: ov_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                }];

                if plug_is_custom {
                    let pid_seed = plug.plugin_id.clone();
                    let seed_buttons: Vec<SettingsButtonSpec<ShellSettingsMessage>> =
                        ThemePreset::ALL
                            .iter()
                            .map(|&preset| {
                                SettingsButtonSpec::secondary(
                                    preset.label(),
                                    ShellSettingsMessage::LoadPresetIntoPluginCustom {
                                        plugin_id: pid_seed.clone(),
                                        preset_id: preset.id().to_string(),
                                    },
                                )
                            })
                            .collect();
                    plug_controls.push(SettingsControlSpec::ButtonRow {
                        label: Some("Load Preset into Custom".to_string()),
                        description: None,
                        buttons: seed_buttons,
                    });
                }

                let mut plug_card = SettingsCardSpec::new(
                    format!("{} ({})", plug.plugin_name, plug.plugin_id),
                    plug_controls,
                )
                .with_subtitle("Per-plugin theme override.");
                if current_theme.is_some() {
                    plug_card = plug_card.with_reset(
                        "Reset",
                        ShellSettingsMessage::SetPluginThemeOverride {
                            plugin_id: plug.plugin_id.clone(),
                            theme: None,
                        },
                    );
                }
                cards.push(plug_card);

                if plug_is_custom {
                    let plug_colors = current_override
                        .and_then(|o| o.custom_colors.clone())
                        .unwrap_or_else(|| self.settings.global_colors());
                    let pid_edit = plug.plugin_id.clone();
                    self.append_custom_color_group_cards(
                        &mut cards,
                        &plug_colors,
                        Some(&plug.plugin_id),
                        move |field, value| ShellSettingsMessage::SetPluginCustomColorField {
                            plugin_id: pid_edit.clone(),
                            field,
                            value,
                        },
                    );
                }
            }
        }

        // 6. Unified Feed Cards
        let uf_mode = self.settings.unified_feed_card_width_mode;
        let uf_max_w = self.settings.unified_feed_max_card_width.clamp(320, 2400);
        let uf_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_uf_width_auto",
                "Auto (Match Plugins)",
                uf_mode.is_none(),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(None),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_width_tight",
                "Tight",
                uf_mode == Some(scry_core::CardWidthMode::Tight),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(
                    scry_core::CardWidthMode::Tight,
                )),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_width_fixed",
                "Fixed",
                uf_mode == Some(scry_core::CardWidthMode::Fixed),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(
                    scry_core::CardWidthMode::Fixed,
                )),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_width_expand",
                "Expand",
                uf_mode == Some(scry_core::CardWidthMode::Expand),
                ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(
                    scry_core::CardWidthMode::Expand,
                )),
            ),
        ];
        let mut uf_controls = vec![SettingsControlSpec::SegmentedChoices {
            label: Some("Card Width Mode".to_string()),
            description: Some(
                "Auto inherits participating plugins' Tight/Fixed/Expand preference; or override explicitly."
                    .to_string(),
            ),
            options: uf_opts,
            trailing_badges: Vec::new(),
            reset: None,
        }];
        if matches!(
            uf_mode,
            Some(scry_core::CardWidthMode::Tight | scry_core::CardWidthMode::Fixed)
        ) {
            uf_controls.push(SettingsControlSpec::Stepper {
                label: "Max Card Width".to_string(),
                description: Some(
                    "Maximum width cap in logical pixels (320px – 2400px, default 860px)."
                        .to_string(),
                ),
                value_display: format!("{uf_max_w}px"),
                inline_input: Some(SettingsInlineInput {
                    value: self.unified_feed_max_card_width_draft.clone(),
                    placeholder: "860".to_string(),
                    width_px: 56.0,
                    on_input: Arc::new(ShellSettingsMessage::SetUnifiedFeedMaxCardWidthInput),
                    on_submit: Some(ShellSettingsMessage::CommitUnifiedFeedMaxCardWidthInput),
                }),
                decrement_label: "−40px".to_string(),
                on_decrement: (uf_max_w > 320)
                    .then_some(ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(-40)),
                increment_label: "+40px".to_string(),
                on_increment: (uf_max_w < 2400)
                    .then_some(ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(40)),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::reset_chip_if(
                    uf_max_w != 860,
                    ShellSettingsMessage::StepUnifiedFeedMaxCardWidth(860 - uf_max_w as i32),
                )),
            });
        }
        let mut uf_card = SettingsCardSpec::new("Unified Feed Cards", uf_controls).with_subtitle(
            "Controls card width behavior across cross-plugin Container Unified Feeds.",
        );
        if uf_mode.is_some() || uf_max_w != 860 {
            uf_card =
                uf_card.with_reset("Reset", ShellSettingsMessage::ResetUnifiedFeedCardWidth);
        }
        cards.push(uf_card);

        // 7. Unified Feed Content Filters
        let uf_filter_action_opts = vec![
            SettingsChoiceOption::new(
                "scry_settings_uf_filter_hide",
                "Hide",
                self.uf_filter_draft_action == scry_core::FeedFilterAction::Hide,
                ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(
                    scry_core::FeedFilterAction::Hide,
                ),
            ),
            SettingsChoiceOption::new(
                "scry_settings_uf_filter_stub",
                "Collapse Stub",
                self.uf_filter_draft_action == scry_core::FeedFilterAction::CollapseStub,
                ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(
                    scry_core::FeedFilterAction::CollapseStub,
                ),
            ),
        ];
        let mut uf_filter_controls = vec![
            SettingsControlSpec::SegmentedChoices {
                label: Some("Match Action".to_string()),
                description: Some(
                    "Hide removes matching items; Collapse Stub keeps a compact expandable stub."
                        .to_string(),
                ),
                options: uf_filter_action_opts,
                trailing_badges: vec![SettingsBadgeSpec::muted(format!(
                    "{} active",
                    self.settings
                        .unified_feed_filter_rules
                        .iter()
                        .filter(|r| r.enabled)
                        .count()
                ))],
                reset: (!self.settings.unified_feed_filter_rules.is_empty()).then(|| {
                    SettingsButtonSpec::chip(
                        "Clear All",
                        ShellSettingsMessage::ClearUnifiedFeedFilterRules,
                    )
                }),
            },
            SettingsControlSpec::TextInput {
                label: "Pattern".to_string(),
                description: None,
                value: self.uf_filter_draft_pattern.clone(),
                placeholder: "keyword, #hashtag, @handle, or /regex/i".to_string(),
                is_password: false,
                input_width: None,
                on_input: Arc::new(ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern),
                on_submit: Some(ShellSettingsMessage::AddUnifiedFeedFilterRule),
                trailing_button: Some(SettingsButtonSpec::primary(
                    "Add Rule",
                    ShellSettingsMessage::AddUnifiedFeedFilterRule,
                )),
                reset: None,
            },
        ];
        for (idx, rule) in self.settings.unified_feed_filter_rules.iter().enumerate() {
            let act_lbl = match rule.action {
                scry_core::FeedFilterAction::Hide => "Hide",
                scry_core::FeedFilterAction::CollapseStub => "Collapse Stub",
            };
            uf_filter_controls.push(SettingsControlSpec::SegmentedChoices {
                label: Some(format!("{} · {}", rule.pattern, act_lbl)),
                description: None,
                options: vec![SettingsChoiceOption::new(
                    format!("scry_settings_uf_rule_{idx}"),
                    if rule.enabled { "Enabled" } else { "Paused" },
                    rule.enabled,
                    ShellSettingsMessage::ToggleUnifiedFeedFilterRule(idx),
                )],
                trailing_badges: Vec::new(),
                reset: Some(SettingsButtonSpec::chip(
                    "✕ Remove",
                    ShellSettingsMessage::RemoveUnifiedFeedFilterRule(idx),
                )),
            });
        }
        uf_filter_controls.push(SettingsControlSpec::section_header(
            "Rule Syntax (Bulk Edit / Copy-Paste)",
        ));
        uf_filter_controls.push(SettingsControlSpec::TextArea {
            id: "unified_feed_filter_rules_text".to_string(),
            label: None,
            description: Some(
                "One rule per line: /pattern/i; stub, #hashtag; hide, @handle; stub, keyword; hide, or # disabled: ... (# comments ignored)."
                    .to_string(),
            ),
            summary_badge: None,
            value: self.uf_filter_rules_text_draft.clone(),
            placeholder:
                "# Example rules:\n/spoiler\\s+alert/i; stub\n#ad; stub\n@noisy_bot; hide\ncrypto scam; hide"
                    .to_string(),
            min_height: 120.0,
            on_change: Arc::new(ShellSettingsMessage::SetUnifiedFeedFilterRulesText),
            header_reset: None,
            footer_caption: None,
        });
        if let Some(ref text_err) = self.uf_filter_rules_text_error {
            uf_filter_controls.push(SettingsControlSpec::InfoCallout {
                id: None,
                text: text_err.clone(),
                tone: SettingsTone::Danger,
                trailing_button: None,
            });
        }
        let mut uf_filter_card =
            SettingsCardSpec::new("Unified Feed Content Filters", uf_filter_controls)
                .with_subtitle(
                    "Filter cross-plugin Unified Feed items using keywords, #hashtags, @handles, or /regex/i.",
                );
        if !self.settings.unified_feed_filter_rules.is_empty() {
            uf_filter_card = uf_filter_card.with_reset(
                "Clear Rules",
                ShellSettingsMessage::ClearUnifiedFeedFilterRules,
            );
        }
        cards.push(uf_filter_card);

        SettingsSectionSpec::new(cards)
    }

    fn build_media_spec(&self) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::with_capacity(3);

        // 1. External Media Playback (placed first so both command inputs are immediately visible above the fold)
        let is_player_modified =
            self.settings.external_player_command != scry_core::DEFAULT_EXTERNAL_PLAYER_COMMAND;
        let is_ytdlp_modified = self.settings.yt_dlp_command != scry_core::DEFAULT_YT_DLP_COMMAND
            || (!self.yt_dlp_draft.is_empty()
                && self.yt_dlp_draft.trim() != scry_core::DEFAULT_YT_DLP_COMMAND);
        let mut playback_card = SettingsCardSpec::new(
            "External Media Playback",
            vec![
                SettingsControlSpec::TextInput {
                    label: "External Media Player Command".to_string(),
                    description: Some(
                        "Leave empty to use your OS default media player, or set a custom player command (e.g. mpv --keep-open=yes or vlc)."
                            .to_string(),
                    ),
                    value: self.external_player_draft.clone(),
                    placeholder: "OS Default Media Player (e.g. mpv --keep-open=yes)".to_string(),
                    is_password: false,
                    input_width: Some(250.0),
                    on_input: Arc::new(ShellSettingsMessage::SetExternalPlayerCommand),
                    on_submit: None,
                    trailing_button: None,
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        is_player_modified,
                        ShellSettingsMessage::ResetExternalPlayerCommand,
                    )),
                },
                SettingsControlSpec::TextInput {
                    label: "yt-dlp Command".to_string(),
                    description: Some(
                        "Leave empty to use default yt-dlp on PATH, or enter a custom executable path / flags (e.g. /usr/local/bin/yt-dlp)."
                            .to_string(),
                    ),
                    value: self.yt_dlp_draft.clone(),
                    placeholder: "Default: yt-dlp (e.g. /usr/local/bin/yt-dlp)".to_string(),
                    is_password: false,
                    input_width: Some(250.0),
                    on_input: Arc::new(ShellSettingsMessage::SetYtDlpCommand),
                    on_submit: None,
                    trailing_button: None,
                    reset: Some(SettingsButtonSpec::reset_chip_if(
                        is_ytdlp_modified,
                        ShellSettingsMessage::ResetYtDlpCommand,
                    )),
                },
            ],
        )
        .with_subtitle(
            "Shared across all plugins and Unified Feed containers when opening videos, animations, or media in an external player.",
        );
        if is_player_modified || is_ytdlp_modified {
            playback_card = playback_card.with_reset(
                "Reset",
                ShellSettingsMessage::ResetExternalPlaybackCommands,
            );
        }
        cards.push(playback_card);

        // 2. Expanded Image Scaling
        let scaling_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = ImageScalingMode::ALL
            .iter()
            .map(|&mode| {
                SettingsChoiceOption::new(
                    format!("scry_settings_image_scaling_{}", mode.id()),
                    mode.label(),
                    self.settings.image_scaling_mode == mode,
                    ShellSettingsMessage::SetImageScalingMode(mode),
                )
            })
            .collect();
        let mut scaling_card = SettingsCardSpec::new(
            "Expanded Image Scaling",
            vec![SettingsControlSpec::SegmentedChoices {
                label: Some("Scaling Backend".to_string()),
                description: Some(
                    "Switch live to compare sharpness and scrolling performance.".to_string(),
                ),
                options: scaling_opts,
                trailing_badges: Vec::new(),
                reset: None,
            }],
        )
        .with_subtitle(
            "Tiled CPU resamples static expanded images with Catmull-Rom bicubic filtering to exact window physical pixels across seamless synchronous tiles; Direct GPU uploads uncapped full-resolution textures directly.",
        );
        if self.settings.image_scaling_mode != ImageScalingMode::default() {
            scaling_card = scaling_card.with_reset(
                "Reset",
                ShellSettingsMessage::SetImageScalingMode(ImageScalingMode::default()),
            );
        }
        cards.push(scaling_card);

        // 2. Media Memory & Residency
        let cur_res_policy = self.settings.media_residency_policy;
        let cur_pin_scope = self.settings.media_pin_scope;
        let warm_mib =
            scry_core::normalize_media_warm_budget_mib(self.settings.media_warm_budget_mib);
        let res_policy_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::MediaResidencyPolicy::ALL
                .iter()
                .map(|&pol| {
                    SettingsChoiceOption::new(
                        format!("scry_settings_media_residency_{}", pol.id()),
                        pol.label(),
                        cur_res_policy == pol,
                        ShellSettingsMessage::SetMediaResidencyPolicy(pol),
                    )
                })
                .collect();
        let pin_scope_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> =
            scry_core::MediaPinScope::ALL
                .iter()
                .map(|&scope| {
                    SettingsChoiceOption::new(
                        format!("scry_settings_media_pin_scope_{}", scope.id()),
                        scope.label(),
                        cur_pin_scope == scope,
                        ShellSettingsMessage::SetMediaPinScope(scope),
                    )
                })
                .collect();
        let mut residency_controls = vec![
            SettingsControlSpec::SegmentedChoices {
                label: Some("Collapse & Retention Policy".to_string()),
                description: Some(
                    "Warm LRU Budget keeps collapsed full-resolution media warm up to a byte ceiling for instant re-expansion; Evict on Collapse drops full-resolution assets immediately when unpinned."
                        .to_string(),
                ),
                options: res_policy_opts,
                trailing_badges: Vec::new(),
                reset: None,
            },
            SettingsControlSpec::SegmentedChoices {
                label: Some("Active Pinning Scope".to_string()),
                description: Some(
                    "Visible Viewport Only pins expanded media mounted in an active viewport so Expand All stays bounded; All Active-Tab Expanded keeps off-screen expanded items on active tabs pinned."
                        .to_string(),
                ),
                options: pin_scope_opts,
                trailing_badges: Vec::new(),
                reset: None,
            },
        ];
        if cur_res_policy == scry_core::MediaResidencyPolicy::WarmLru {
            residency_controls.push(SettingsControlSpec::Stepper {
                label: "Warm Media Budget".to_string(),
                description: Some(
                    "Maximum warm memory ceiling for collapsed or off-screen full-resolution media (32 MiB – 2048 MiB, default 256 MiB; thumbnails use an isolated 64 MiB floor)."
                        .to_string(),
                ),
                value_display: format!("{warm_mib} MiB"),
                inline_input: Some(SettingsInlineInput {
                    value: self.media_warm_budget_draft.clone(),
                    placeholder: "256".to_string(),
                    width_px: 56.0,
                    on_input: Arc::new(ShellSettingsMessage::SetMediaWarmBudgetInput),
                    on_submit: Some(ShellSettingsMessage::CommitMediaWarmBudgetInput),
                }),
                decrement_label: format!("−{} MiB", scry_core::MEDIA_WARM_BUDGET_STEP_MIB),
                on_decrement: (warm_mib > scry_core::MIN_MEDIA_WARM_BUDGET_MIB).then_some(
                    ShellSettingsMessage::StepMediaWarmBudgetMib(
                        -scry_core::MEDIA_WARM_BUDGET_STEP_MIB,
                    ),
                ),
                increment_label: format!("+{} MiB", scry_core::MEDIA_WARM_BUDGET_STEP_MIB),
                on_increment: (warm_mib < scry_core::MAX_MEDIA_WARM_BUDGET_MIB).then_some(
                    ShellSettingsMessage::StepMediaWarmBudgetMib(
                        scry_core::MEDIA_WARM_BUDGET_STEP_MIB,
                    ),
                ),
                extra_chips: Vec::new(),
                reset: Some(SettingsButtonSpec::reset_chip_if(
                    warm_mib != scry_core::DEFAULT_MEDIA_WARM_BUDGET_MIB,
                    ShellSettingsMessage::StepMediaWarmBudgetMib(
                        scry_core::DEFAULT_MEDIA_WARM_BUDGET_MIB as i32 - warm_mib as i32,
                    ),
                )),
            });
        }
        residency_controls.push(SettingsControlSpec::ButtonRow {
            label: Some("Immediate Reclamation".to_string()),
            description: Some(
                "Drop all cached decoded previews, resampled tiles, streamed GIF frames, and GPU textures while preserving private-tab source bytes and disk archives."
                    .to_string(),
            ),
            buttons: vec![
                SettingsButtonSpec::secondary(
                    "Purge Cached Media Now",
                    ShellSettingsMessage::PurgeMediaCaches,
                )
                .with_id("scry_settings_purge_media_caches"),
            ],
        });
        let mut residency_card = SettingsCardSpec::new(
            "Media Memory & Residency",
            residency_controls,
        )
        .with_subtitle(
            "Bounds resident memory across expanded images, physical tiles, streamed GIF rings, GPU textures, and unpinned original downloads.",
        );
        if cur_res_policy != scry_core::MediaResidencyPolicy::default()
            || cur_pin_scope != scry_core::MediaPinScope::default()
            || warm_mib != scry_core::DEFAULT_MEDIA_WARM_BUDGET_MIB
        {
            residency_card =
                residency_card.with_reset("Reset", ShellSettingsMessage::ResetMediaResidency);
        }
        cards.push(residency_card);

        SettingsSectionSpec::new(cards)
    }

    fn build_plugin_theme_override_options(
        &self,
        plugin_id: &str,
        current_theme: Option<&str>,
    ) -> Vec<SettingsChoiceOption<ShellSettingsMessage>> {
        let mut opts = Vec::with_capacity(ThemePreset::ALL.len() + 2);
        opts.push(SettingsChoiceOption::new(
            format!("{plugin_id}_theme_inherit"),
            "Inherit Global",
            current_theme.is_none(),
            ShellSettingsMessage::SetPluginThemeOverride {
                plugin_id: plugin_id.to_string(),
                theme: None,
            },
        ));
        for &preset in ThemePreset::ALL {
            opts.push(SettingsChoiceOption::new(
                format!("{plugin_id}_theme_{}", preset.id()),
                preset.label(),
                current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case(preset.id())),
                ShellSettingsMessage::SetPluginThemeOverride {
                    plugin_id: plugin_id.to_string(),
                    theme: Some(preset.id().to_string()),
                },
            ));
        }
        opts.push(SettingsChoiceOption::new(
            format!("{plugin_id}_theme_custom"),
            "Custom",
            current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case("custom")),
            ShellSettingsMessage::SetPluginThemeOverride {
                plugin_id: plugin_id.to_string(),
                theme: Some("custom".to_string()),
            },
        ));
        opts
    }

    fn append_custom_color_group_cards(
        &self,
        cards: &mut Vec<SettingsCardSpec<ShellSettingsMessage>>,
        colors: &CustomColors,
        plugin_scope: Option<&str>,
        make_msg: impl Fn(String, String) -> ShellSettingsMessage + Clone + Send + Sync + 'static,
    ) {
        for &(group_title, fields) in CustomColors::GROUPS {
            let mut rows = Vec::with_capacity(fields.len());
            for &(field_key, field_label) in fields {
                let valid_hex = colors.get_field(field_key).unwrap_or("#000000").to_string();
                let draft_key = match plugin_scope {
                    Some(pid) => ColorDraftKey::Plugin {
                        plugin_id: pid.to_string(),
                        field: field_key.to_string(),
                    },
                    None => ColorDraftKey::Global(field_key.to_string()),
                };
                let shown_val = self
                    .custom_color_drafts
                    .get(&draft_key)
                    .cloned()
                    .unwrap_or_else(|| valid_hex.clone());
                let preview_rgba = parse_hex_rgba(&shown_val);
                let fallback_rgba = parse_hex_rgba(&valid_hex);
                let fk_change = field_key.to_string();
                let cb = make_msg.clone();
                let revert_btn = (shown_val != valid_hex).then(|| {
                    SettingsButtonSpec::chip(
                        "Revert",
                        make_msg(field_key.to_string(), valid_hex.clone()),
                    )
                });
                rows.push(SettingsControlSpec::ColorHexRow {
                    label: field_label.to_string(),
                    description: Some(field_key.to_string()),
                    value: shown_val,
                    preview_rgba,
                    fallback_rgba,
                    on_change: Arc::new(move |val| cb(fk_change.clone(), val)),
                    reset: revert_btn,
                });
            }
            let card_title = match plugin_scope {
                Some(pid) => format!("{group_title} ({pid})"),
                None => group_title.to_string(),
            };
            cards.push(SettingsCardSpec::new(card_title, rows));
        }
    }

    fn collect_cross_scope_overlap_badges(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> HashMap<KeybindDraftKey, SettingsBadgeSpec> {
        #[derive(Clone, PartialEq, Eq)]
        enum ScopeGroup {
            Shell,
            Shared,
            Plugin(String),
        }

        struct BoundActionEntry {
            key: KeybindDraftKey,
            group: ScopeGroup,
            scope: scry_core::KeybindScope,
            short_scope: String,
            full_scope: String,
            action_label: String,
            sequences: Vec<KeybindSequence>,
        }

        fn effective_with_intra_scope_stripping(
            defaults_order: &[(String, Vec<String>)],
            overrides: &HashMap<String, Vec<String>>,
        ) -> HashMap<String, Vec<KeybindSequence>> {
            let claimed_by_overrides: Vec<KeybindSequence> = overrides
                .iter()
                .filter(|(aid, _)| defaults_order.iter().any(|(d_id, _)| d_id == *aid))
                .flat_map(|(_, list)| list.iter().filter_map(|s| KeybindSequence::parse(s)))
                .collect();

            let mut out = HashMap::with_capacity(defaults_order.len());
            for (aid, def_seqs) in defaults_order {
                let seqs: Vec<KeybindSequence> = if let Some(custom) = overrides.get(aid) {
                    deduplicate_keybind_sequences(custom)
                        .iter()
                        .filter_map(|s| KeybindSequence::parse(s))
                        .collect()
                } else {
                    deduplicate_keybind_sequences(def_seqs)
                        .iter()
                        .filter_map(|s| KeybindSequence::parse(s))
                        .filter(|parsed| {
                            !claimed_by_overrides
                                .iter()
                                .any(|claimed| claimed.conflicts_with(parsed))
                        })
                        .collect()
                };
                out.insert(aid.clone(), seqs);
            }
            out
        }

        let mut entries: Vec<BoundActionEntry> = Vec::new();

        // 1. Browser Shell
        let shell_defaults_map = default_shell_keybinds();
        let shell_order: Vec<(String, Vec<String>)> = ShellCommand::ALL
            .iter()
            .map(|&cmd| {
                let name = cmd.action_name().to_string();
                let def = shell_defaults_map.get(&name).cloned().unwrap_or_default();
                (name, def)
            })
            .collect();
        let mut shell_eff =
            effective_with_intra_scope_stripping(&shell_order, &self.settings.shell_keybinds);
        for &cmd in ShellCommand::ALL {
            let act_name = cmd.action_name();
            let seqs = shell_eff.remove(act_name).unwrap_or_default();
            if !seqs.is_empty() {
                entries.push(BoundActionEntry {
                    key: KeybindDraftKey::Shell(act_name.to_string()),
                    group: ScopeGroup::Shell,
                    scope: scry_core::KeybindScope::Tab,
                    short_scope: "Shell".to_string(),
                    full_scope: "Shell".to_string(),
                    action_label: cmd.description().to_string(),
                    sequences: seqs,
                });
            }
        }

        // 2. Shared Stream & Composer (always active, including standalone)
        let stream_specs = default_stream_keybind_specs();
        let stream_order: Vec<(String, Vec<String>)> = stream_specs
            .iter()
            .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
            .collect();
        let mut stream_eff =
            effective_with_intra_scope_stripping(&stream_order, &self.settings.stream_keybinds);
        for spec in &stream_specs {
            let seqs = stream_eff.remove(&spec.action_id).unwrap_or_default();
            if !seqs.is_empty() {
                entries.push(BoundActionEntry {
                    key: KeybindDraftKey::Stream(spec.action_id.clone()),
                    group: ScopeGroup::Shared,
                    scope: spec.scope.clone(),
                    short_scope: "Shared".to_string(),
                    full_scope: "Shared Stream & Composer".to_string(),
                    action_label: spec.label.clone(),
                    sequences: seqs,
                });
            }
        }

        // 3. Enabled Plugins
        let empty_overrides = HashMap::new();
        for plug in plugins {
            if !self.profile.is_standalone && !plug.enabled {
                continue;
            }
            if plug.keybind_specs.is_empty() {
                continue;
            }
            let ov = self
                .settings
                .plugin_keybinds
                .get(&plug.plugin_id)
                .unwrap_or(&empty_overrides);
            let plug_order: Vec<(String, Vec<String>)> = plug
                .keybind_specs
                .iter()
                .map(|s| (s.action_id.clone(), s.default_sequences.clone()))
                .collect();
            let mut plug_eff = effective_with_intra_scope_stripping(&plug_order, ov);
            let short_name = if plug.short_name.trim().is_empty() {
                plug.plugin_name.clone()
            } else {
                plug.short_name.trim().to_string()
            };
            for spec in &plug.keybind_specs {
                let seqs = plug_eff.remove(&spec.action_id).unwrap_or_default();
                if !seqs.is_empty() {
                    entries.push(BoundActionEntry {
                        key: KeybindDraftKey::Plugin {
                            plugin_id: plug.plugin_id.clone(),
                            action_id: spec.action_id.clone(),
                        },
                        group: ScopeGroup::Plugin(plug.plugin_id.clone()),
                        scope: spec.scope.clone(),
                        short_scope: short_name.clone(),
                        full_scope: plug.plugin_name.clone(),
                        action_label: spec.label.clone(),
                        sequences: seqs,
                    });
                }
            }
        }

        let mut badges = HashMap::new();
        for (idx_a, a) in entries.iter().enumerate() {
            let mut best_match: Option<(u8, &BoundActionEntry, &KeybindSequence)> = None;
            for (idx_b, b) in entries.iter().enumerate() {
                if idx_a == idx_b || a.group == b.group {
                    continue;
                }
                // Two disjoint plugins' Tab shortcuts do not compete on the same tab surface,
                // whereas an open DockablePanel's PanelKeybind CAN overlap another plugin's Tab or PanelKeybind!
                if matches!(
                    (&a.group, &b.group),
                    (ScopeGroup::Plugin(_), ScopeGroup::Plugin(_))
                ) && matches!(a.scope, scry_core::KeybindScope::Tab)
                    && matches!(b.scope, scry_core::KeybindScope::Tab)
                {
                    continue;
                }
                if let Some(conflict_seq) = a
                    .sequences
                    .iter()
                    .find(|sa| b.sequences.iter().any(|sb| sa.conflicts_with(sb)))
                {
                    let priority = match b.group {
                        ScopeGroup::Shell => 0,
                        ScopeGroup::Shared => 1,
                        ScopeGroup::Plugin(_) => 2,
                    };
                    if best_match.as_ref().is_none_or(|(p, _, _)| priority < *p) {
                        best_match = Some((priority, b, conflict_seq));
                    }
                }
            }
            if let Some((_, other, seq)) = best_match {
                let badge = SettingsBadgeSpec::new(
                    format!("⚠ {}", other.short_scope),
                    SettingsTone::Warning,
                )
                .with_tooltip(format!(
                    "Overlaps {} '{}' ({})",
                    other.full_scope,
                    other.action_label,
                    seq.format_display()
                ));
                badges.insert(a.key.clone(), badge);
            }
        }
        badges
    }

    #[allow(clippy::too_many_arguments)]
    fn make_keybind_capture_row(
        &self,
        draft_key: KeybindDraftKey,
        label: String,
        description: Option<String>,
        default_vec: &[String],
        effective_vec: &[String],
        collision_badge: Option<SettingsBadgeSpec>,
        reset_msg: ShellSettingsMessage,
    ) -> SettingsControlSpec<ShellSettingsMessage> {
        let deduped_default = deduplicate_keybind_sequences(default_vec);
        let deduped_effective = deduplicate_keybind_sequences(effective_vec);
        let effective_csv = deduped_effective.join(", ");
        let staged_draft = self.keybind_drafts.get(&draft_key).cloned();
        let has_dirty_draft = staged_draft
            .as_ref()
            .is_some_and(|d| d != &effective_csv);
        let shown_csv = staged_draft.unwrap_or_else(|| effective_csv.clone());
        let is_modified = deduped_effective != deduped_default;
        let is_invalid = parse_keybind_sequence_csv(&shown_csv).is_err();

        let active_rec = self
            .recording_keybind
            .as_ref()
            .filter(|r| r.target == draft_key);
        let is_recording = active_rec.is_some();
        let has_steps = active_rec.is_some_and(|r| !r.steps.is_empty());
        let recording_prompt = match active_rec {
            Some(rec) if !rec.steps.is_empty() => format!(
                "{} (Enter to save, Esc to cancel)",
                KeybindSequence {
                    steps: rec.steps.clone()
                }
                .format_display()
            ),
            _ => "Press keys… (Esc to cancel)".to_string(),
        };

        let target_for_change = draft_key.clone();
        let on_csv_submit =
            (!is_invalid).then(|| ShellSettingsMessage::CommitKeybindDraft(draft_key.clone()));
        let on_csv_blur = Some(ShellSettingsMessage::BlurKeybindDraft(draft_key.clone()));
        let on_csv_cancel = Some(ShellSettingsMessage::CancelKeybindDraft(draft_key.clone()));

        SettingsControlSpec::KeybindCaptureRow {
            label,
            description,
            sequences: deduped_effective,
            is_modified,
            is_recording,
            recording_prompt,
            collision_badge,
            csv_value: shown_csv,
            has_dirty_draft,
            is_invalid,
            on_csv_change: Some(Arc::new(move |raw_csv| {
                ShellSettingsMessage::UpdateKeybindDraft {
                    target: target_for_change.clone(),
                    raw_csv,
                }
            })),
            on_csv_submit,
            on_csv_blur,
            on_csv_cancel,
            on_start_record: ShellSettingsMessage::StartRecordingKeybind(draft_key),
            on_commit_record: has_steps.then_some(ShellSettingsMessage::CommitRecordingKeybind),
            on_cancel_record: ShellSettingsMessage::CancelRecordingKeybind,
            on_reset: is_modified.then_some(reset_msg),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn keybind_row_matches_filters(
        &self,
        filter_lower: &str,
        draft_key: &KeybindDraftKey,
        action_id: &str,
        label: &str,
        category_title: &str,
        scope_title: &str,
        default_vec: &[String],
        effective_vec: &[String],
    ) -> bool {
        let deduped_default = deduplicate_keybind_sequences(default_vec);
        let deduped_effective = deduplicate_keybind_sequences(effective_vec);
        let is_modified = deduped_effective != deduped_default;
        let effective_csv = deduped_effective.join(", ");
        let shown_csv = self
            .keybind_drafts
            .get(draft_key)
            .cloned()
            .unwrap_or_else(|| effective_csv.clone());
        let has_dirty_draft = shown_csv != effective_csv;
        let is_recording = self
            .recording_keybind
            .as_ref()
            .is_some_and(|r| &r.target == draft_key);

        if self.keybind_modified_only && !is_modified && !has_dirty_draft && !is_recording {
            return false;
        }

        if !filter_lower.is_empty() {
            let matches_query = action_id.to_lowercase().contains(filter_lower)
                || label.to_lowercase().contains(filter_lower)
                || category_title.to_lowercase().contains(filter_lower)
                || scope_title.to_lowercase().contains(filter_lower)
                || effective_csv.to_lowercase().contains(filter_lower)
                || shown_csv.to_lowercase().contains(filter_lower);
            if !matches_query {
                return false;
            }
        }

        true
    }

    fn build_keybindings_spec(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::new();
        let filter_lower = self.keybind_filter_query.trim().to_lowercase();
        let is_filtering = !filter_lower.is_empty() || self.keybind_modified_only;
        let defaults = default_shell_keybinds();
        let overlap_badges = self.collect_cross_scope_overlap_badges(plugins);

        let visible_plugins: Vec<&PluginSettingsSummary> = plugins
            .iter()
            .filter(|p| (self.profile.is_standalone || p.enabled) && !p.keybind_specs.is_empty())
            .collect();

        let eff_scope = match &self.keybind_scope_filter {
            KeybindScopeFilter::Plugin(pid)
                if !visible_plugins.iter().any(|p| &p.plugin_id == pid) =>
            {
                KeybindScopeFilter::All
            }
            other => other.clone(),
        };

        // 0. Search, Modified Only & Scope Filter Header Card
        let mut scope_options = vec![
            SettingsChoiceOption::new(
                "kb_scope_all",
                "All",
                eff_scope == KeybindScopeFilter::All,
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::All),
            ),
            SettingsChoiceOption::new(
                "kb_scope_shared",
                "Shared Stream & Composer",
                eff_scope == KeybindScopeFilter::Shared,
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::Shared),
            ),
            SettingsChoiceOption::new(
                "kb_scope_shell",
                "Shell",
                eff_scope == KeybindScopeFilter::Shell,
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::Shell),
            ),
        ];
        for plug in &visible_plugins {
            scope_options.push(SettingsChoiceOption::new(
                format!("kb_scope_plugin_{}", plug.plugin_id),
                plug.plugin_name.clone(),
                eff_scope == KeybindScopeFilter::Plugin(plug.plugin_id.clone()),
                ShellSettingsMessage::SelectKeybindScopeFilter(KeybindScopeFilter::Plugin(
                    plug.plugin_id.clone(),
                )),
            ));
        }

        let mut header_controls = vec![
            SettingsControlSpec::TextInput {
                label: "Filter Shortcuts".to_string(),
                description: Some(
                    "Filter actions by name, category, or bound chord sequence.".to_string(),
                ),
                value: self.keybind_filter_query.clone(),
                placeholder: "Filter by action or chord…".to_string(),
                is_password: false,
                input_width: Some(260.0),
                on_input: Arc::new(ShellSettingsMessage::SetKeybindSearchQuery),
                on_submit: None,
                trailing_button: None,
                reset: Some(if !self.keybind_filter_query.is_empty() {
                    SettingsButtonSpec::chip(
                        "Clear",
                        ShellSettingsMessage::SetKeybindSearchQuery(String::new()),
                    )
                } else {
                    SettingsButtonSpec::disabled_chip("Clear")
                }),
            },
            SettingsControlSpec::toggle_with_id(
                "scry_settings_keybind_modified_only",
                "Modified Only",
                Some("Show only shortcuts customized away from factory defaults.".to_string()),
                self.keybind_modified_only,
                ShellSettingsMessage::ToggleKeybindModifiedOnly,
            ),
            SettingsControlSpec::SegmentedChoices {
                label: None,
                description: None,
                options: scope_options,
                trailing_badges: Vec::new(),
                reset: None,
            },
        ];

        let reset_all_buttons =
            if matches!(self.pending_reset, Some(PendingSettingsReset::AllKeybindings)) {
                vec![
                    SettingsButtonSpec::danger(
                        "Confirm Reset All Keybindings",
                        ShellSettingsMessage::ConfirmPendingReset,
                    ),
                    SettingsButtonSpec::secondary(
                        "Cancel",
                        ShellSettingsMessage::CancelPendingReset,
                    ),
                ]
            } else {
                vec![SettingsButtonSpec::secondary(
                    "Reset All Keybindings",
                    ShellSettingsMessage::RequestResetAllKeybindings,
                )]
            };
        header_controls.push(SettingsControlSpec::ButtonRow {
            label: None,
            description: None,
            buttons: reset_all_buttons,
        });

        // 1. Shared Stream & Composer Card (ALWAYS shown when scope is All or Shared, including standalone scry-chan!)
        let mut scope_cards = Vec::new();
        if matches!(eff_scope, KeybindScopeFilter::All | KeybindScopeFilter::Shared) {
            let stream_specs = default_stream_keybind_specs();
            let has_stream_overrides = !self.settings.stream_keybinds.is_empty();
            let mut stream_categories: Vec<String> = Vec::new();
            for spec in &stream_specs {
                let cat = normalize_keybind_category_title(
                    spec.category.as_deref().unwrap_or("Stream Navigation"),
                );
                if !stream_categories.contains(&cat) {
                    stream_categories.push(cat);
                }
            }

            let mut stream_controls = Vec::new();
            for cat in &stream_categories {
                let mut cat_rows = Vec::new();
                for spec in &stream_specs {
                    let spec_cat = normalize_keybind_category_title(
                        spec.category.as_deref().unwrap_or("Stream Navigation"),
                    );
                    if &spec_cat != cat {
                        continue;
                    }
                    let effective_seqs = self
                        .settings
                        .stream_keybinds
                        .get(&spec.action_id)
                        .unwrap_or(&spec.default_sequences);
                    let draft_key = KeybindDraftKey::Stream(spec.action_id.clone());
                    if !self.keybind_row_matches_filters(
                        &filter_lower,
                        &draft_key,
                        &spec.action_id,
                        &spec.label,
                        &spec_cat,
                        "Shared Stream & Composer",
                        &spec.default_sequences,
                        effective_seqs,
                    ) {
                        continue;
                    }
                    let badge = overlap_badges.get(&draft_key).cloned();
                    cat_rows.push(self.make_keybind_capture_row(
                        draft_key,
                        spec.label.clone(),
                        Some(spec.action_id.clone()),
                        &spec.default_sequences,
                        effective_seqs,
                        badge,
                        ShellSettingsMessage::ResetStreamKeybind(spec.action_id.clone()),
                    ));
                }
                if !cat_rows.is_empty() {
                    stream_controls.push(SettingsControlSpec::section_header(cat.clone()));
                    stream_controls.extend(cat_rows);
                }
            }

            if !stream_controls.is_empty() || !is_filtering {
                let mut stream_card =
                    SettingsCardSpec::new("Shared Stream & Composer", stream_controls)
                        .with_subtitle("Shared across Unified Feed and participating plugins");
                if has_stream_overrides {
                    stream_card = stream_card.with_reset(
                        "Reset Section",
                        ShellSettingsMessage::ResetAllStreamKeybinds,
                    );
                }
                scope_cards.push(stream_card);
            }
        }

        // 2. Shell Card (38 ShellCommands grouped into 4 Title-Case categories)
        if matches!(eff_scope, KeybindScopeFilter::All | KeybindScopeFilter::Shell) {
            let has_shell_overrides = !self.settings.shell_keybinds.is_empty();
            const SHELL_CATEGORIES: &[&str] = &[
                "Navigation & History",
                "Tabs & Windows",
                "Tree Structure",
                "Search & Appearance",
            ];
            let mut shell_controls = Vec::new();
            for &cat in SHELL_CATEGORIES {
                let mut cat_rows = Vec::new();
                for &cmd in ShellCommand::ALL {
                    if shell_command_category(cmd) != cat {
                        continue;
                    }
                    let act_name = cmd.action_name();
                    let desc = cmd.description();
                    let default_vec = defaults.get(act_name).cloned().unwrap_or_default();
                    let effective_vec = self
                        .settings
                        .shell_keybinds
                        .get(act_name)
                        .cloned()
                        .unwrap_or_else(|| default_vec.clone());
                    let draft_key = KeybindDraftKey::Shell(act_name.to_string());
                    if !self.keybind_row_matches_filters(
                        &filter_lower,
                        &draft_key,
                        act_name,
                        desc,
                        cat,
                        "Shell",
                        &default_vec,
                        &effective_vec,
                    ) {
                        continue;
                    }
                    let badge = overlap_badges.get(&draft_key).cloned();
                    cat_rows.push(self.make_keybind_capture_row(
                        draft_key,
                        desc.to_string(),
                        Some(act_name.to_string()),
                        &default_vec,
                        &effective_vec,
                        badge,
                        ShellSettingsMessage::ResetShellKeybind(act_name.to_string()),
                    ));
                }
                if !cat_rows.is_empty() {
                    shell_controls.push(SettingsControlSpec::section_header(cat));
                    shell_controls.extend(cat_rows);
                }
            }

            if !shell_controls.is_empty() || !is_filtering {
                let mut shell_card = SettingsCardSpec::new("Shell", shell_controls)
                    .with_subtitle("Global window, tab tree, history, and search shortcuts");
                if has_shell_overrides {
                    shell_card = shell_card.with_reset(
                        "Reset Section",
                        ShellSettingsMessage::ResetAllShellKeybinds,
                    );
                }
                scope_cards.push(shell_card);
            }
        }

        // 3. Per-Plugin Keybind Cards
        for plug in &visible_plugins {
            let show_plug = match &eff_scope {
                KeybindScopeFilter::All => true,
                KeybindScopeFilter::Plugin(pid) => pid == &plug.plugin_id,
                _ => false,
            };
            if !show_plug {
                continue;
            }
            let plug_overrides = self.settings.plugin_keybinds.get(&plug.plugin_id);
            let has_plug_overrides = plug_overrides.is_some_and(|m| !m.is_empty());

            let mut category_order: Vec<String> = Vec::new();
            for spec in &plug.keybind_specs {
                let cat = normalize_keybind_category_title(
                    spec.category
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("General"),
                );
                if !category_order.contains(&cat) {
                    category_order.push(cat);
                }
            }

            let mut plug_controls = Vec::new();
            for cat in &category_order {
                let mut cat_rows = Vec::new();
                for spec in &plug.keybind_specs {
                    let spec_cat = normalize_keybind_category_title(
                        spec.category
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("General"),
                    );
                    if &spec_cat != cat {
                        continue;
                    }
                    let effective_seqs = plug_overrides
                        .and_then(|m| m.get(&spec.action_id))
                        .unwrap_or(&spec.default_sequences);
                    let draft_key = KeybindDraftKey::Plugin {
                        plugin_id: plug.plugin_id.clone(),
                        action_id: spec.action_id.clone(),
                    };
                    if !self.keybind_row_matches_filters(
                        &filter_lower,
                        &draft_key,
                        &spec.action_id,
                        &spec.label,
                        &spec_cat,
                        &plug.plugin_name,
                        &spec.default_sequences,
                        effective_seqs,
                    ) {
                        continue;
                    }
                    let badge = overlap_badges.get(&draft_key).cloned();
                    cat_rows.push(self.make_keybind_capture_row(
                        draft_key,
                        spec.label.clone(),
                        Some(spec.action_id.clone()),
                        &spec.default_sequences,
                        effective_seqs,
                        badge,
                        ShellSettingsMessage::ResetPluginKeybind {
                            plugin_id: plug.plugin_id.clone(),
                            action_id: spec.action_id.clone(),
                        },
                    ));
                }
                if !cat_rows.is_empty() {
                    plug_controls.push(SettingsControlSpec::section_header(cat.clone()));
                    plug_controls.extend(cat_rows);
                }
            }

            if !plug_controls.is_empty() || !is_filtering {
                let mut plug_card = SettingsCardSpec::new(&plug.plugin_name, plug_controls);
                if has_plug_overrides {
                    plug_card = plug_card.with_reset(
                        "Reset Section",
                        ShellSettingsMessage::ResetAllPluginKeybinds(plug.plugin_id.clone()),
                    );
                }
                scope_cards.push(plug_card);
            }
        }

        if scope_cards.is_empty() && is_filtering {
            header_controls.push(SettingsControlSpec::InfoCallout {
                id: None,
                text: "No shortcuts match the current filter.".to_string(),
                tone: SettingsTone::Muted,
                trailing_button: None,
            });
        }

        cards.push(
            SettingsCardSpec::new("Keyboard Shortcuts", header_controls).with_subtitle(
                "Type chord names directly (Enter or unfocus to save) or click Record to capture live key sequences.",
            ),
        );
        cards.extend(scope_cards);

        SettingsSectionSpec::new(cards)
    }

    fn build_privacy_spec<H: SettingsPluginHost + ?Sized>(
        &self,
        host: &H,
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let vm = self.privacy_cookies_view_model(host);
        let mut cards = Vec::with_capacity(5);

        // 1. Privacy & HTTP User-Agent Policy Card
        let ua_reset = SettingsButtonSpec::reset_chip_if(
            vm.is_default_user_agent_modified,
            ShellSettingsMessage::ResetDefaultUserAgent,
        );
        cards.push(
            SettingsCardSpec::new(
                "Privacy & HTTP User-Agent Policy",
                vec![
                    SettingsControlSpec::toggle_with_id(
                        "scry_settings_privacy_account_in_private_toggle",
                        "Use Account Cookies in Private Tabs",
                        Some(
                            "Allow Private Tabs and Private Windows to send AccountCookies (login and session tokens). Set-Cookie updates in Private Tabs remain ephemeral in RAM and are never written to disk."
                                .to_string(),
                        ),
                        vm.use_account_cookies_in_private_tabs,
                        ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs,
                    ),
                    SettingsControlSpec::TextInput {
                        label: "Global Default HTTP User-Agent".to_string(),
                        description: Some(
                            "Standard browser User-Agent sent when a domain does not have an imported or custom User-Agent binding."
                                .to_string(),
                        ),
                        value: vm.default_user_agent_draft,
                        placeholder: DEFAULT_SHELL_USER_AGENT.to_string(),
                        is_password: false,
                        input_width: Some(300.0),
                        on_input: Arc::new(ShellSettingsMessage::SetDefaultUserAgent),
                        on_submit: None,
                        trailing_button: None,
                        reset: Some(ua_reset),
                    },
                ],
            )
            .with_id("scry_settings_privacy_policy_card")
            .with_subtitle(
                "Control how AccountCookies behave in Private Tabs and configure the global fallback HTTP User-Agent.",
            ),
        );

        // 2. Import Cookies & Browser Clearance Card
        let mut scope_opts = vec![SettingsChoiceOption::new(
            ALL_PLUGINS_COOKIE_SCOPE,
            "All Enabled Plugins",
            vm.import_scope == ALL_PLUGINS_COOKIE_SCOPE,
            ShellSettingsMessage::SelectCookieImportScope(ALL_PLUGINS_COOKIE_SCOPE.to_string()),
        )];
        for target in &vm.targets {
            scope_opts.push(SettingsChoiceOption::new(
                format!("import_scope_{}", target.plugin_id),
                target.plugin_name.clone(),
                vm.import_scope == target.plugin_id,
                ShellSettingsMessage::SelectCookieImportScope(target.plugin_id.clone()),
            ));
        }

        let mut dom_opts = vec![SettingsChoiceOption::new(
            "import_dom_auto",
            "Auto-detect",
            vm.import_domain_draft.trim().is_empty(),
            ShellSettingsMessage::SetCookieImportDomain(String::new()),
        )];
        for dom in &vm.import_domain_pills {
            dom_opts.push(SettingsChoiceOption::new(
                format!("import_dom_{dom}"),
                dom.clone(),
                vm.import_domain_draft.trim().eq_ignore_ascii_case(dom),
                ShellSettingsMessage::SetCookieImportDomain(dom.clone()),
            ));
        }

        let import_text_btn = if !vm.import_text_draft.trim().is_empty() {
            SettingsButtonSpec::primary_active(
                "Import Text",
                true,
                ShellSettingsMessage::ImportCookiesFromText,
            )
        } else {
            SettingsButtonSpec::disabled("Import Text")
        };

        let mut source_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = vm
            .cookie_import_source_options
            .iter()
            .enumerate()
            .map(|(idx, opt)| {
                SettingsChoiceOption::new(
                    format!("scry_settings_cookie_source_{idx}"),
                    opt.label.clone(),
                    vm.cookie_import_source == opt.source,
                    ShellSettingsMessage::SelectCookieImportSource(opt.source.clone()),
                )
            })
            .collect();
        let source_reset = (vm.cookie_import_source != CookieImportSource::Auto).then(|| {
            SettingsButtonSpec::chip(
                "Reset",
                ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::Auto),
            )
        });
        // Ensure explicit Custom Dir chip is always reachable even before typing/browsing
        if !matches!(vm.cookie_import_source, CookieImportSource::CustomDir(_)) {
            let seed_dir = if !vm.custom_browser_profile_dir_draft.trim().is_empty() {
                PathBuf::from(vm.custom_browser_profile_dir_draft.trim())
            } else {
                self.profile.config_dir.clone()
            };
            source_opts.push(SettingsChoiceOption::new(
                "scry_settings_cookie_source_custom_dir",
                "Custom Dir…",
                false,
                ShellSettingsMessage::SelectCookieImportSource(CookieImportSource::CustomDir(
                    seed_dir,
                )),
            ));
        }

        let show_custom_dir_reset = matches!(vm.cookie_import_source, CookieImportSource::CustomDir(_))
            || !vm.custom_browser_profile_dir_draft.trim().is_empty();
        let custom_dir_row = SettingsPathRowData::new(
            "Custom Browser Profile Directory",
            "Path to Firefox or Chromium profile directory…",
            &vm.custom_browser_profile_dir_draft,
            "",
            ShellSettingsMessage::CustomBrowserProfileDirChanged,
        )
        .with_save(ShellSettingsMessage::SaveCustomBrowserProfileDir)
        .with_on_browse(ShellSettingsMessage::BrowseCustomBrowserProfileDir)
        .with_reset(
            show_custom_dir_reset.then_some(ShellSettingsMessage::ResetCustomBrowserProfileDir),
        );

        cards.push(
            SettingsCardSpec::new(
                "Import Cookies & Browser Clearance",
                vec![
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Browser Cookie Source".to_string()),
                        description: Some(
                            "Auto resolves duplicate cookies across browsers by newest timestamp; or pin a specific browser, profile, or custom directory."
                                .to_string(),
                        ),
                        options: source_opts,
                        trailing_badges: Vec::new(),
                        reset: source_reset,
                    },
                    SettingsControlSpec::PathRow(custom_dir_row),
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Target Plugin Scope".to_string()),
                        description: None,
                        options: scope_opts,
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::SegmentedChoices {
                        label: Some("Optional Domain Scope".to_string()),
                        description: Some(
                            "For hostless Cookie: strings or Request Cookies JSON.".to_string(),
                        ),
                        options: dom_opts,
                        trailing_badges: Vec::new(),
                        reset: None,
                    },
                    SettingsControlSpec::TextInput {
                        label: "Domain Override".to_string(),
                        description: None,
                        value: vm.import_domain_draft,
                        placeholder: "e.g. 4chan.org or desuarchive.org".to_string(),
                        is_password: false,
                        input_width: Some(220.0),
                        on_input: Arc::new(ShellSettingsMessage::SetCookieImportDomain),
                        on_submit: None,
                        trailing_button: None,
                        reset: None,
                    },
                    SettingsControlSpec::TextInput {
                        label: "Raw Cookie / cURL Input".to_string(),
                        description: None,
                        value: vm.import_text_draft,
                        placeholder:
                            "Paste Copy as cURL, Request Headers / Request Cookies JSON, Cookie-Editor JSON, or cookies.txt…"
                                .to_string(),
                        is_password: false,
                        input_width: Some(320.0),
                        on_input: Arc::new(ShellSettingsMessage::SetCookieImportText),
                        on_submit: Some(ShellSettingsMessage::ImportCookiesFromText),
                        trailing_button: None,
                        reset: None,
                    },
                    SettingsControlSpec::ButtonRow {
                        label: None,
                        description: None,
                        buttons: vec![
                            import_text_btn,
                            SettingsButtonSpec::secondary(
                                "📋 Paste & Import Clipboard",
                                ShellSettingsMessage::PasteAndImportCookies,
                            )
                            .with_id("scry_settings_privacy_paste_import_btn"),
                            SettingsButtonSpec::secondary(
                                "📂 Import Cookie File…",
                                ShellSettingsMessage::BrowseCookieImportFile,
                            ),
                            SettingsButtonSpec::secondary(
                                "🌐 Import from Local Browser",
                                ShellSettingsMessage::ImportCookiesFromLocalBrowser,
                            )
                            .with_id("scry_settings_privacy_local_browser_import_btn"),
                        ],
                    },
                ],
            )
            .with_id("scry_settings_privacy_import_card")
            .with_subtitle(
                "Import Cloudflare clearance and session cookies from DevTools Copy as cURL, HTTP headers, Cookie-Editor JSON, Netscape cookies.txt, or local Firefox and Chromium profiles.",
            ),
        );

        // 3. Stored Cookies & Per-Domain User-Agent Card
        let mut insp_controls = Vec::new();
        if vm.targets.is_empty() {
            insp_controls.push(SettingsControlSpec::InfoCallout {
                id: None,
                text: "No enabled plugins use cookie storage.".to_string(),
                tone: SettingsTone::Muted,
                trailing_button: None,
            });
        } else {
            let plug_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = vm
                .targets
                .iter()
                .map(|target| {
                    let is_active =
                        vm.active_plugin_id.as_deref() == Some(target.plugin_id.as_str());
                    let warn_suffix = if target.has_warning { " ⚠" } else { "" };
                    let lbl = format!(
                        "{} ({}){}",
                        target.plugin_name, target.total_cookies, warn_suffix
                    );
                    SettingsChoiceOption::new(
                        format!("insp_plug_{}", target.plugin_id),
                        lbl,
                        is_active,
                        ShellSettingsMessage::SelectCookieInspectorPlugin(
                            target.plugin_id.clone(),
                        ),
                    )
                })
                .collect();
            let clear_plug_btn = vm
                .active_plugin_id
                .as_ref()
                .filter(|_| vm.active_plugin_total_cookies > 0)
                .map(|pid| {
                    SettingsButtonSpec::danger(
                        "Clear Plugin Cookies",
                        ShellSettingsMessage::ClearPluginCookies {
                            plugin_id: pid.clone(),
                        },
                    )
                });
            insp_controls.push(SettingsControlSpec::SegmentedChoices {
                label: None,
                description: None,
                options: plug_opts,
                trailing_badges: Vec::new(),
                reset: clear_plug_btn,
            });

            if !vm.domains.is_empty() {
                let dom_opts: Vec<SettingsChoiceOption<ShellSettingsMessage>> = vm
                    .domains
                    .iter()
                    .map(|dom| {
                        let is_active =
                            vm.active_domain.as_deref() == Some(dom.domain_key.as_str());
                        let flag = if dom.is_cf_challenged {
                            " ⚠ CF"
                        } else if dom.has_unverified_clearance_ua {
                            " ⚠ UA"
                        } else {
                            ""
                        };
                        let lbl = format!("{} ({}){}", dom.domain_key, dom.cookie_count, flag);
                        SettingsChoiceOption::new(
                            format!("insp_dom_{}", dom.domain_key),
                            lbl,
                            is_active,
                            ShellSettingsMessage::SelectCookieInspectorDomain(
                                dom.domain_key.clone(),
                            ),
                        )
                    })
                    .collect();
                insp_controls.push(SettingsControlSpec::SegmentedChoices {
                    label: None,
                    description: None,
                    options: dom_opts,
                    trailing_badges: Vec::new(),
                    reset: None,
                });
            }

            if let (Some(pid), Some(dom)) = (&vm.active_plugin_id, &vm.active_domain) {
                let mut badges = vec![SettingsBadgeSpec::muted(dom.clone())];
                if vm.active_domain_is_cf_challenged {
                    badges.push(SettingsBadgeSpec::new("⚠ CF Challenge", SettingsTone::Danger));
                }
                if vm.active_domain_has_unverified_clearance_ua {
                    badges.push(SettingsBadgeSpec::new("⚠ Unmatched UA", SettingsTone::Warning));
                } else if vm.active_domain_has_custom_ua {
                    badges.push(SettingsBadgeSpec::new(
                        "✓ Bound User-Agent",
                        SettingsTone::Success,
                    ));
                } else {
                    badges.push(SettingsBadgeSpec::muted("Global Default User-Agent"));
                }
                insp_controls.push(SettingsControlSpec::StatusBadges { badges });

                if vm.active_domain_has_unverified_clearance_ua {
                    insp_controls.push(SettingsControlSpec::InfoCallout {
                        id: Some("scry_settings_privacy_unmatched_ua_warning".to_string()),
                        text: format!(
                            "⚠ cf_clearance is stored for {dom} without a matched browser User-Agent. Cloudflare binds cf_clearance to the exact User-Agent that solved the challenge — set this domain's User-Agent below or re-import via Copy as cURL or Import from Local Browser."
                        ),
                        tone: SettingsTone::Warning,
                        trailing_button: None,
                    });
                }

                let pid_for_ua = pid.clone();
                let dom_for_ua = dom.clone();
                let clear_ua = (vm.active_domain_has_custom_ua
                    || !vm.active_domain_user_agent_draft.is_empty())
                .then(|| {
                    SettingsButtonSpec::chip(
                        "Clear UA",
                        ShellSettingsMessage::ClearCookieDomainUserAgent {
                            plugin_id: pid.clone(),
                            domain_key: dom.clone(),
                        },
                    )
                });
                insp_controls.push(SettingsControlSpec::TextInput {
                    label: "Domain HTTP User-Agent".to_string(),
                    description: Some(
                        "Overrides the global User-Agent strictly for requests to this domain."
                            .to_string(),
                    ),
                    value: vm.active_domain_user_agent_draft,
                    placeholder: "Uses global default HTTP User-Agent".to_string(),
                    is_password: false,
                    input_width: Some(260.0),
                    on_input: Arc::new(move |user_agent| {
                        ShellSettingsMessage::SetCookieDomainUserAgent {
                            plugin_id: pid_for_ua.clone(),
                            domain_key: dom_for_ua.clone(),
                            user_agent,
                        }
                    }),
                    on_submit: None,
                    trailing_button: None,
                    reset: clear_ua,
                });

                if vm.cookies.is_empty() {
                    insp_controls.push(SettingsControlSpec::InfoCallout {
                        id: None,
                        text: format!("No cookies stored for {dom}."),
                        tone: SettingsTone::Muted,
                        trailing_button: None,
                    });
                } else {
                    for cookie in &vm.cookies {
                        let exp_txt = if cookie.is_expired {
                            "⚠ Expired"
                        } else {
                            cookie.expiry_label.as_str()
                        };
                        let desc = if cookie.path != "/" {
                            format!("{} · Path: {} · {exp_txt}", cookie.value_preview, cookie.path)
                        } else {
                            format!("{} · {exp_txt}", cookie.value_preview)
                        };
                        insp_controls.push(SettingsControlSpec::ButtonRow {
                            label: Some(cookie.name.clone()),
                            description: Some(desc),
                            buttons: vec![
                                SettingsButtonSpec::primary_active(
                                    cookie.class.label(),
                                    cookie.class == CookieClass::Access,
                                    ShellSettingsMessage::ToggleCookieClass {
                                        plugin_id: pid.clone(),
                                        domain_key: dom.clone(),
                                        cookie_name: cookie.name.clone(),
                                    },
                                )
                                .with_id(format!("scry_settings_cookie_class_{}", cookie.name)),
                                SettingsButtonSpec::chip(
                                    "✕",
                                    ShellSettingsMessage::DeleteStoredCookie {
                                        plugin_id: pid.clone(),
                                        domain_key: dom.clone(),
                                        cookie_name: cookie.name.clone(),
                                    },
                                ),
                            ],
                        });
                    }
                }

                if !vm.cookies.is_empty() || vm.active_domain_has_custom_ua {
                    insp_controls.push(SettingsControlSpec::ButtonRow {
                        label: None,
                        description: None,
                        buttons: vec![
                            SettingsButtonSpec::secondary(
                                "Clear Domain",
                                ShellSettingsMessage::ClearCookieDomain {
                                    plugin_id: pid.clone(),
                                    domain_key: dom.clone(),
                                },
                            )
                            .with_id("scry_settings_privacy_clear_domain_btn"),
                        ],
                    });
                }
            }
        }
        cards.push(
            SettingsCardSpec::new("Stored Cookies & Per-Domain User-Agent", insp_controls)
                .with_id("scry_settings_privacy_inspector_card")
                .with_subtitle(
                    "Inspect per-plugin origin jars, verify Cloudflare User-Agent bindings, and toggle cookies between Access and Account privacy classes.",
                ),
        );

        // 4. Fallback External Browser Command Card
        cards.push(
            SettingsCardSpec::new(
                "Fallback External Browser Command",
                vec![SettingsControlSpec::TextInput {
                    label: "Browser Command".to_string(),
                    description: Some(
                        "Optional explicit command (for example: firefox or chromium %u)."
                            .to_string(),
                    ),
                    value: self.fallback_browser_draft.clone(),
                    placeholder: "e.g. firefox --new-tab %u".to_string(),
                    is_password: false,
                    input_width: Some(280.0),
                    on_input: Arc::new(ShellSettingsMessage::SetFallbackBrowser),
                    on_submit: None,
                    trailing_button: None,
                    reset: None,
                }],
            )
            .with_subtitle(
                "Used when opening unclaimed links and prevents recursive OS default-browser loops when scry handles HTTP links.",
            ),
        );

        // 5. Closed Tabs & Windows History Card
        cards.push(
            SettingsCardSpec::new(
                "Closed Tabs & Windows History",
                vec![SettingsControlSpec::ButtonRow {
                    label: Some("Recently Closed History".to_string()),
                    description: Some(
                        "Clears recently closed tabs and windows from the current session."
                            .to_string(),
                    ),
                    buttons: vec![SettingsButtonSpec::secondary(
                        "Clear Closed History",
                        ShellSettingsMessage::ClearClosedHistory,
                    )],
                }],
            )
            .with_subtitle(
                "Private tabs and private windows never touch disk and automatically purge RAM caches when closed.",
            ),
        );

        SettingsSectionSpec::new(cards)
    }

    fn build_plugins_spec(
        &self,
        plugins: &[PluginSettingsSummary],
    ) -> SettingsSectionSpec<ShellSettingsMessage> {
        let mut cards = Vec::with_capacity(plugins.len() + 1);
        cards.push(
            SettingsCardSpec::new(
                "Installed Plugins & URL Routing Priority",
                vec![SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "Enabled plugins are queried from top to bottom when routing URLs. Disabling a plugin preserves its open tabs non-destructively as dormant tabs.".to_string(),
                    tone: SettingsTone::Info,
                    trailing_button: None,
                }],
            ),
        );

        for (idx, plug) in plugins.iter().enumerate() {
            let status_badge = if plug.enabled { "Enabled" } else { "Disabled" };
            let tone = if plug.enabled {
                SettingsTone::Success
            } else {
                SettingsTone::Muted
            };
            let mut action_btns = Vec::new();
            if idx > 0 {
                action_btns.push(SettingsButtonSpec::secondary(
                    "↑",
                    ShellSettingsMessage::MovePluginPriority {
                        plugin_id: plug.plugin_id.clone(),
                        up: true,
                    },
                ));
            }
            if idx + 1 < plugins.len() {
                action_btns.push(SettingsButtonSpec::secondary(
                    "↓",
                    ShellSettingsMessage::MovePluginPriority {
                        plugin_id: plug.plugin_id.clone(),
                        up: false,
                    },
                ));
            }
            if plug.enabled
                && let Some((sid, _)) = plug.sections.first()
            {
                action_btns.push(SettingsButtonSpec::secondary(
                    "Configure",
                    ShellSettingsMessage::SelectSection(format!("{}:{sid}", plug.plugin_id)),
                ));
            }
            action_btns.push(SettingsButtonSpec::secondary(
                if plug.enabled { "Disable" } else { "Enable" },
                ShellSettingsMessage::TogglePluginEnabled {
                    plugin_id: plug.plugin_id.clone(),
                    enabled: !plug.enabled,
                },
            ));

            let current_theme = self
                .settings
                .plugin_themes
                .get(&plug.plugin_id)
                .map(|o| o.theme.as_str());
            let theme_opts =
                self.build_plugin_theme_override_options(&plug.plugin_id, current_theme);
            let theme_reset = current_theme.is_some().then(|| {
                SettingsButtonSpec::chip(
                    "Reset",
                    ShellSettingsMessage::SetPluginThemeOverride {
                        plugin_id: plug.plugin_id.clone(),
                        theme: None,
                    },
                )
            });

            cards.push(
                SettingsCardSpec::new(
                    format!("#{} {}", idx + 1, plug.plugin_name),
                    vec![
                        SettingsControlSpec::StatusBadges {
                            badges: vec![SettingsBadgeSpec::new(
                                format!("({}) — {status_badge}", plug.plugin_id),
                                tone,
                            )],
                        },
                        SettingsControlSpec::ButtonRow {
                            label: Some("Routing & Status".to_string()),
                            description: None,
                            buttons: action_btns,
                        },
                        SettingsControlSpec::SegmentedChoices {
                            label: Some("Theme Override".to_string()),
                            description: Some(
                                "Per-plugin palette preference when viewing tabs owned by this plugin."
                                    .to_string(),
                            ),
                            options: theme_opts,
                            trailing_badges: Vec::new(),
                            reset: theme_reset,
                        },
                    ],
                )
                .with_subtitle(plug.description.clone()),
            );
        }

        SettingsSectionSpec::new(cards)
    }

    fn build_backup_spec(&self) -> SettingsSectionSpec<ShellSettingsMessage> {
        let default_backup_str = self
            .profile
            .default_settings_backup_path()
            .to_string_lossy()
            .into_owned();
        let show_backup_reset = self.backup_path_draft.trim() != default_backup_str;

        let mut backup_path_data = SettingsPathRowData::new(
            "Settings Bundle Backup File",
            "Path to settings-backup.json...",
            &self.backup_path_draft,
            &default_backup_str,
            ShellSettingsMessage::BackupPathChanged,
        )
        .with_on_browse(ShellSettingsMessage::BrowseSettingsBackupFile)
        .with_open_folder(ShellSettingsMessage::OpenBackupFolder)
        .with_reset(show_backup_reset.then_some(ShellSettingsMessage::ResetSettingsBackupPath));
        backup_path_data.show_active_caption = false;

        let bundle_card = SettingsCardSpec::new(
            "Export & Import Settings Bundle",
            vec![
                SettingsControlSpec::PathRow(backup_path_data),
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: vec![
                        SettingsButtonSpec::secondary(
                            "Export All Settings",
                            ShellSettingsMessage::ExportAllSettings,
                        ),
                        SettingsButtonSpec::secondary(
                            "Export to File…",
                            ShellSettingsMessage::BrowseExportSettingsFile,
                        ),
                        SettingsButtonSpec::secondary(
                            "Import All Settings",
                            ShellSettingsMessage::ImportAllSettings,
                        ),
                        SettingsButtonSpec::secondary(
                            "Import from File…",
                            ShellSettingsMessage::BrowseImportSettingsFile,
                        ),
                    ],
                },
            ],
        )
        .with_subtitle(
            "Saves or restores Browser Shell preferences and every registered plugin's configuration in a single portable JSON file. Authentication cookies, open tab sessions, and downloaded archives are never exported or overwritten.",
        );

        let default_config_str = self.profile.default_config_dir.to_string_lossy().into_owned();
        let default_data_str = self.profile.default_data_dir.to_string_lossy().into_owned();
        let default_session_str = self
            .profile
            .default_session_file_path()
            .to_string_lossy()
            .into_owned();
        let active_config_str = self.profile.config_dir.to_string_lossy().into_owned();
        let active_data_str = self.profile.data_dir.to_string_lossy().into_owned();
        let active_session_str = self
            .profile
            .session_file_path()
            .to_string_lossy()
            .into_owned();

        let is_config_custom = self.profile.config_dir != self.profile.default_config_dir;
        let is_data_custom = self.profile.data_dir != self.profile.default_data_dir;
        let is_session_custom = self.profile.custom_session_file.is_some();

        let show_config_reset =
            is_config_custom || self.profile_config_dir_draft.trim() != default_config_str;
        let show_data_reset =
            is_data_custom || self.profile_data_dir_draft.trim() != default_data_str;
        let show_session_reset =
            is_session_custom || self.profile_session_file_draft.trim() != default_session_str;

        let mut cfg_row = SettingsPathRowData::new(
            "Config Directory",
            "Path to config directory...",
            &self.profile_config_dir_draft,
            &active_config_str,
            ShellSettingsMessage::ProfileConfigDirChanged,
        )
        .with_save(ShellSettingsMessage::SaveProfileConfigDir)
        .with_on_browse(ShellSettingsMessage::BrowseProfileConfigDir)
        .with_open_folder(ShellSettingsMessage::OpenProfileConfigFolder)
        .with_reset(show_config_reset.then_some(ShellSettingsMessage::ResetProfileConfigDir));
        cfg_row.show_active_caption = is_config_custom;

        let mut data_row = SettingsPathRowData::new(
            "Data Directory",
            "Path to data directory...",
            &self.profile_data_dir_draft,
            &active_data_str,
            ShellSettingsMessage::ProfileDataDirChanged,
        )
        .with_save(ShellSettingsMessage::SaveProfileDataDir)
        .with_on_browse(ShellSettingsMessage::BrowseProfileDataDir)
        .with_open_folder(ShellSettingsMessage::OpenProfileDataFolder)
        .with_reset(show_data_reset.then_some(ShellSettingsMessage::ResetProfileDataDir));
        data_row.show_active_caption = is_data_custom;

        let mut sess_row = SettingsPathRowData::new(
            "Session File",
            "Path to tab_tree_session.json...",
            &self.profile_session_file_draft,
            &active_session_str,
            ShellSettingsMessage::ProfileSessionFileChanged,
        )
        .with_save(ShellSettingsMessage::SaveProfileSessionFile)
        .with_on_browse(ShellSettingsMessage::BrowseProfileSessionFile)
        .with_open_folder(ShellSettingsMessage::OpenProfileSessionFolder)
        .with_reset(show_session_reset.then_some(ShellSettingsMessage::ResetProfileSessionFile));
        sess_row.show_active_caption = is_session_custom;

        let profile_paths_card = SettingsCardSpec::new(
            "Active Profile Paths",
            vec![
                SettingsControlSpec::PathRow(cfg_row),
                SettingsControlSpec::PathRow(data_row),
                SettingsControlSpec::PathRow(sess_row),
            ],
        )
        .with_subtitle(
            "Configure where Browser Shell preferences, plugin data, and Tree Style Tab sessions are stored for this profile.",
        );

        let is_confirming_all =
            matches!(self.pending_reset, Some(PendingSettingsReset::AllSettings));
        let reset_controls = if is_confirming_all {
            vec![
                SettingsControlSpec::InfoCallout {
                    id: None,
                    text: "Confirm resetting all Browser Shell and plugin settings to factory defaults?"
                        .to_string(),
                    tone: SettingsTone::Danger,
                    trailing_button: None,
                },
                SettingsControlSpec::ButtonRow {
                    label: None,
                    description: None,
                    buttons: vec![
                        SettingsButtonSpec::danger(
                            "Confirm Reset All",
                            ShellSettingsMessage::ConfirmPendingReset,
                        ),
                        SettingsButtonSpec::secondary(
                            "Cancel",
                            ShellSettingsMessage::CancelPendingReset,
                        ),
                    ],
                },
            ]
        } else {
            vec![SettingsControlSpec::ButtonRow {
                label: None,
                description: None,
                buttons: vec![SettingsButtonSpec::danger(
                    "Reset All Settings to Default",
                    ShellSettingsMessage::RequestResetAllSettings,
                )],
            }]
        };
        let reset_card = SettingsCardSpec::new("Reset All Settings to Default", reset_controls)
            .with_subtitle(
                "Restores factory defaults across Browser Shell themes, keybindings, plugin routing, profile paths, and all registered plugin settings immediately. Cookies, open tabs, and local archives are preserved.",
            );

        SettingsSectionSpec::new(vec![bundle_card, profile_paths_card, reset_card])
    }
}

fn normalize_keybind_category_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "General".to_string();
    }
    let has_alpha = trimmed.chars().any(|c| c.is_ascii_alphabetic());
    let is_all_caps =
        has_alpha && !trimmed.chars().any(|c| c.is_ascii_lowercase());
    if !is_all_caps {
        return trimmed.to_string();
    }
    const PRESERVED_ACRONYMS: &[&str] = &["UI", "URL", "ID", "API", "QR"];
    const LOWER_WORDS: &[&str] = &["AND", "OR", "IN", "ON", "TO", "OF", "FOR", "BY"];
    trimmed
        .split_whitespace()
        .enumerate()
        .map(|(idx, word)| {
            if word == "&" {
                return "&".to_string();
            }
            if PRESERVED_ACRONYMS.contains(&word) {
                return word.to_string();
            }
            if idx > 0 && LOWER_WORDS.contains(&word) {
                return word.to_ascii_lowercase();
            }
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    format!(
                        "{}{}",
                        first.to_ascii_uppercase(),
                        chars.as_str().to_ascii_lowercase()
                    )
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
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
    use scry_core::{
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

        // 3. Session & Privacy spec: verifies unmatched-UA warning callout & cookie class row
        let priv_spec = ctrl.global_section_spec("privacy", &router);
        assert_eq!(priv_spec.cards.len(), 5);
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
    fn test_media_and_playback_section_split_shell_headers_and_typable_numeric_steppers() {
        let (_sandbox, mut core) = crate::ShellCore::sandboxed(
            "media_section_and_typable_steppers",
            RuntimeRouter::new(),
        );

        // 1. Ordered global Shell sections: appearance, media, screenshots, keybindings, privacy, plugins, backup
        assert_eq!(
            ordered_settings_sections(false, &[]),
            vec![
                "appearance",
                "media",
                "screenshots",
                "keybindings",
                "privacy",
                "plugins",
                "backup",
            ]
        );
        assert_eq!(
            ordered_settings_sections(true, &[]),
            vec![
                "appearance",
                "media",
                "screenshots",
                "keybindings",
                "privacy",
                "backup",
            ]
        );

        // 2. "media" section owns the 3 media/playback cards; "appearance" does not duplicate them
        let media_spec = core
            .settings()
            .global_section_spec("media", core.router());
        let media_titles: Vec<&str> = media_spec.cards.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            media_titles,
            vec![
                "External Media Playback",
                "Expanded Image Scaling",
                "Media Memory & Residency",
            ]
        );
        let app_spec = core
            .settings()
            .global_section_spec("appearance", core.router());
        for moved in [
            "Expanded Image Scaling",
            "Media Memory & Residency",
            "External Media Playback",
        ] {
            assert!(
                !app_spec.cards.iter().any(|c| c.title == moved),
                "Card '{moved}' must live in 'media', not 'appearance'"
            );
        }

        // 3. Keybindings section uses "Shell" (not "Browser Shell") for scope pill and card title
        let kb_spec = core
            .settings()
            .global_section_spec("keybindings", core.router());
        assert!(
            kb_spec.cards.iter().any(|c| c.title == "Shell"),
            "Keybindings card must be titled 'Shell'"
        );
        assert!(
            !kb_spec.cards.iter().any(|c| c.title == "Browser Shell"),
            "Legacy 'Browser Shell' card title must be replaced by 'Shell'"
        );

        // 4. "Warm Media Budget" exposes inline_input and updates MediaStore live + clamps on commit!
        let warm_has_inline = media_spec.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::Stepper {
                    label,
                    inline_input: Some(inp),
                    reset: Some(_),
                    ..
                } if label == "Warm Media Budget" && inp.value == "256" && inp.placeholder == "256"
            )
        });
        assert!(
            warm_has_inline,
            "Warm Media Budget stepper must expose inline_input initialized to '256'"
        );

        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetMediaWarmBudgetInput("512".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitMediaWarmBudgetInput,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 512);
        assert_eq!(
            core.media_store().residency_config().warm_budget_bytes,
            512 * 1024 * 1024
        );

        // Out-of-range low ("8") clamps to 32 MiB on commit; high ("9999") clamps to 2048 MiB on commit
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetMediaWarmBudgetInput("8".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitMediaWarmBudgetInput,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 32);

        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetMediaWarmBudgetInput("9999".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitMediaWarmBudgetInput,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 2048);

        // ResetMediaResidency restores 256 MiB and syncs draft back to "256"
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::ResetMediaResidency,
            false,
        )));
        assert_eq!(core.settings().shell_settings().media_warm_budget_mib, 256);

        // 5. Unified Feed "Max Card Width" exposes inline_input and commits typed pixel widths!
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetUnifiedFeedCardWidthMode(Some(scry_core::CardWidthMode::Fixed)),
            false,
        )));
        let app_fixed = core
            .settings()
            .global_section_spec("appearance", core.router());
        assert!(app_fixed.iter_controls().any(|c| {
            matches!(
                c,
                SettingsControlSpec::Stepper {
                    label,
                    inline_input: Some(inp),
                    reset: Some(_),
                    ..
                } if label == "Max Card Width" && inp.value == "860"
            )
        }));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::SetUnifiedFeedMaxCardWidthInput("1040".to_string()),
            false,
        )));
        let _ = core.dispatch(crate::ShellAction::Settings(SettingsEvent::ui(
            ShellSettingsMessage::CommitUnifiedFeedMaxCardWidthInput,
            false,
        )));
        assert_eq!(
            core.settings().shell_settings().unified_feed_max_card_width,
            1040
        );
    }
}
