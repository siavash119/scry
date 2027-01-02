use std::path::{Path, PathBuf};

use scry_core::{ExternalOpenRequest, ShellSettings, ThemePreset};

/// Default toolkit identifier used before a UI frontend binds its concrete toolkit name.
pub const DEFAULT_TOOLKIT_ID: &str = "default";

fn format_socket_filename(app_id: &str, toolkit_id: &str) -> String {
    let tid = toolkit_id.trim();
    let effective_tid = if tid.is_empty() {
        DEFAULT_TOOLKIT_ID
    } else {
        tid
    };
    format!("{app_id}-{effective_tid}.sock")
}

/// Launch identity configuring a `BrowserShell` as either the multi-plugin `scry`
/// browser or a branded standalone single-plugin application (such as `scry-chan`).
#[derive(Debug, Clone)]
pub struct ShellProfile {
    pub app_id: String,
    pub app_name: String,
    pub toolkit_id: String,
    pub is_standalone: bool,
    pub is_sandboxed: bool,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub default_config_dir: PathBuf,
    pub default_data_dir: PathBuf,
    pub custom_session_file: Option<PathBuf>,
    pub runtime_socket_path: PathBuf,
    pub url_placeholder: String,
    pub ipc_enabled: bool,
    has_custom_socket_path: bool,
    has_custom_profile_dir: bool,
    has_custom_data_dir: bool,
}

/// Resolves the OS user Pictures directory, checking the `XDG_PICTURES_DIR` environment variable
/// first on non-macOS Unix (since `dirs::picture_dir()` only parses `user-dirs.dirs`).
pub fn os_user_picture_dir() -> Option<PathBuf> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(env_dir) = std::env::var_os("XDG_PICTURES_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !p.as_os_str().is_empty())
    {
        return Some(env_dir);
    }
    dirs::picture_dir()
}

/// Resolves the OS user Downloads directory, checking the `XDG_DOWNLOAD_DIR` environment variable
/// first on non-macOS Unix (since `dirs::download_dir()` only parses `user-dirs.dirs`).
pub fn os_user_download_dir() -> Option<PathBuf> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(env_dir) = std::env::var_os("XDG_DOWNLOAD_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !p.as_os_str().is_empty())
    {
        return Some(env_dir);
    }
    dirs::download_dir()
}

impl ShellProfile {
    /// Standard XDG profile for a multi-plugin browser shell (`scry`).
    pub fn multi_plugin(app_id: impl Into<String>, app_name: impl Into<String>) -> Self {
        let id = app_id.into();
        let name = app_name.into();
        let toolkit_id = DEFAULT_TOOLKIT_ID.to_string();
        let (config_dir, data_dir, cache_dir, runtime_socket_path) =
            resolve_os_dirs(&id, &toolkit_id);
        Self {
            app_id: id,
            app_name: name,
            toolkit_id,
            is_standalone: false,
            is_sandboxed: false,
            default_config_dir: config_dir.clone(),
            default_data_dir: data_dir.clone(),
            custom_session_file: None,
            config_dir,
            data_dir,
            cache_dir,
            runtime_socket_path,
            url_placeholder: "Enter URL or route...".to_string(),
            ipc_enabled: true,
            has_custom_socket_path: false,
            has_custom_profile_dir: false,
            has_custom_data_dir: false,
        }
    }

    /// Standard XDG profile for a standalone single-plugin build (`scry-chan`).
    pub fn standalone(app_id: impl Into<String>, app_name: impl Into<String>) -> Self {
        let id = app_id.into();
        let name = app_name.into();
        let toolkit_id = DEFAULT_TOOLKIT_ID.to_string();
        let (config_dir, data_dir, cache_dir, runtime_socket_path) =
            resolve_os_dirs(&id, &toolkit_id);
        Self {
            app_id: id,
            app_name: name,
            toolkit_id,
            is_standalone: true,
            is_sandboxed: false,
            default_config_dir: config_dir.clone(),
            default_data_dir: data_dir.clone(),
            custom_session_file: None,
            config_dir,
            data_dir,
            cache_dir,
            runtime_socket_path,
            url_placeholder: "Board, thread, or URL...".to_string(),
            ipc_enabled: true,
            has_custom_socket_path: false,
            has_custom_profile_dir: false,
            has_custom_data_dir: false,
        }
    }

    /// Isolated filesystem profile rooted inside `root_dir` for deterministic, side-effect-free tests.
    pub fn sandboxed(
        app_id: impl Into<String>,
        app_name: impl Into<String>,
        is_standalone: bool,
        root_dir: impl AsRef<Path>,
    ) -> Self {
        let id = app_id.into();
        let toolkit_id = DEFAULT_TOOLKIT_ID.to_string();
        let root = root_dir.as_ref();
        let config_dir = root.join("config");
        let data_dir = root.join("data");
        Self {
            url_placeholder: if is_standalone {
                "Board, thread, or URL...".to_string()
            } else {
                "Enter URL or route...".to_string()
            },
            default_config_dir: config_dir.clone(),
            default_data_dir: data_dir.clone(),
            custom_session_file: None,
            config_dir,
            data_dir,
            cache_dir: root.join("cache"),
            runtime_socket_path: root
                .join("run")
                .join(&id)
                .join(format_socket_filename(&id, &toolkit_id)),
            app_id: id,
            app_name: app_name.into(),
            toolkit_id,
            is_standalone,
            is_sandboxed: true,
            ipc_enabled: false,
            has_custom_socket_path: false,
            has_custom_profile_dir: false,
            has_custom_data_dir: false,
        }
    }

    /// Scopes the profile's single-instance IPC socket filename by `toolkit_id`
    /// (`<app_id>-<toolkit_id>.sock`) so distinct UI frontends can run side-by-side
    /// against the same configuration and archive directories.
    pub fn with_toolkit_id(mut self, toolkit_id: impl Into<String>) -> Self {
        let old_default_filename = format_socket_filename(&self.app_id, &self.toolkit_id);
        let matches_default_filename = self
            .runtime_socket_path
            .file_name()
            .and_then(|s| s.to_str())
            == Some(old_default_filename.as_str());
        let raw = toolkit_id.into();
        let trimmed = raw.trim();
        self.toolkit_id = if trimmed.is_empty() {
            DEFAULT_TOOLKIT_ID.to_string()
        } else {
            trimmed.to_string()
        };
        if !self.has_custom_socket_path
            && matches_default_filename
            && let Some(parent) = self.runtime_socket_path.parent()
        {
            self.runtime_socket_path =
                parent.join(format_socket_filename(&self.app_id, &self.toolkit_id));
        }
        self
    }

    /// Explicitly overrides `runtime_socket_path` (preserved across `with_toolkit_id` calls).
    pub fn with_socket_path(mut self, socket_path: impl Into<PathBuf>) -> Self {
        self.runtime_socket_path = socket_path.into();
        self.has_custom_socket_path = true;
        self
    }

    /// Overrides the profile's config, data, cache, and single-instance IPC socket directories
    /// to live inside `root_dir` (`--profile-dir <DIR>`), preserving `toolkit_id`.
    pub fn with_profile_dir(mut self, root_dir: impl AsRef<Path>) -> Self {
        let root = root_dir.as_ref();
        let config_dir = root.join("config");
        let data_dir = root.join("data");
        self.default_config_dir = config_dir.clone();
        self.default_data_dir = data_dir.clone();
        self.custom_session_file = None;
        self.config_dir = config_dir;
        self.data_dir = data_dir;
        self.cache_dir = root.join("cache");
        self.runtime_socket_path = root
            .join("run")
            .join(&self.app_id)
            .join(format_socket_filename(&self.app_id, &self.toolkit_id));
        self.has_custom_socket_path = false;
        self.has_custom_profile_dir = true;
        self.has_custom_data_dir = false;
        self
    }

    pub fn with_url_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.url_placeholder = placeholder.into();
        self
    }

    pub fn with_ipc_enabled(mut self, enabled: bool) -> Self {
        self.ipc_enabled = enabled;
        self
    }

    /// Applies CLI flags from `request` (such as `--profile-dir`) onto this profile.
    pub fn apply_cli_open_request(&mut self, request: &ExternalOpenRequest) {
        if let Some(ref dir) = request.profile_dir {
            *self = self.clone().with_profile_dir(dir);
        }
    }

    /// Applies any persisted user profile path overrides from [`ShellSettings`].
    pub fn apply_shell_path_overrides(&mut self, settings: &ShellSettings) {
        self.config_dir = settings
            .custom_config_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| self.default_config_dir.clone());
        let custom_data = settings
            .custom_data_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty());
        self.has_custom_data_dir = custom_data.is_some();
        self.data_dir = custom_data.unwrap_or_else(|| self.default_data_dir.clone());
        self.custom_session_file = settings
            .custom_session_file
            .clone()
            .filter(|p| !p.as_os_str().is_empty());
    }

    pub fn shell_settings_path(&self) -> PathBuf {
        self.config_dir.join("shell.json")
    }

    pub fn bootstrap_shell_settings_path(&self) -> PathBuf {
        self.default_config_dir.join("shell.json")
    }

    pub fn default_settings_backup_path(&self) -> PathBuf {
        self.config_dir
            .join(format!("{}-settings-backup.json", self.app_id))
    }

    pub fn default_session_file_path(&self) -> PathBuf {
        self.data_dir.join("tab_tree_session.json")
    }

    pub fn bookmarks_file_path(&self) -> PathBuf {
        self.data_dir.join("bookmarks.json")
    }

    pub fn visit_history_file_path(&self) -> PathBuf {
        self.data_dir.join("visit_history.json")
    }

    pub fn session_file_path(&self) -> PathBuf {
        self.custom_session_file
            .clone()
            .unwrap_or_else(|| self.default_session_file_path())
    }

    fn uses_local_media_defaults(&self) -> bool {
        self.is_sandboxed
            || self.has_custom_profile_dir
            || self.has_custom_data_dir
            || self.data_dir != self.default_data_dir
    }

    fn resolve_default_user_media_dir(
        &self,
        os_user_dir: Option<&Path>,
        fallback_subdir: &str,
    ) -> PathBuf {
        if self.uses_local_media_defaults() {
            return self.data_dir.join(fallback_subdir);
        }
        os_user_dir
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join(&self.app_id))
            .unwrap_or_else(|| self.data_dir.join(fallback_subdir))
    }

    fn resolve_effective_user_media_dir(
        &self,
        explicit_override: Option<&Path>,
        custom_data_dir: Option<&Path>,
        os_user_dir: Option<&Path>,
        fallback_subdir: &str,
    ) -> PathBuf {
        if let Some(ov) = explicit_override.filter(|p| !p.as_os_str().is_empty()) {
            return ov.to_path_buf();
        }
        if let Some(custom_data) = custom_data_dir.filter(|p| !p.as_os_str().is_empty()) {
            return custom_data.join(fallback_subdir);
        }
        self.resolve_default_user_media_dir(os_user_dir, fallback_subdir)
    }

    /// Resolves the default `HardPath` screenshots directory given an optional OS Pictures directory.
    ///
    /// - Sandboxed (`TestSandbox`), `--profile-dir`, or `custom_data_dir` (portable) profiles always
    ///   resolve to `<data_dir>/screenshots` so they remain self-contained and never touch host user folders.
    /// - Standard OS-default profiles resolve to `<os_picture_dir>/<app_id>` when available, falling
    ///   back to `<data_dir>/screenshots` when the OS reports no Pictures directory.
    pub fn resolve_default_screenshots_dir(&self, os_picture_dir: Option<&Path>) -> PathBuf {
        self.resolve_default_user_media_dir(os_picture_dir, "screenshots")
    }

    /// Default directory for `HardPath` screenshots: `<Pictures>/<app_id>/` on standard OS profiles,
    /// falling back to `<data_dir>/screenshots/` when unavailable or when sandboxed / portable mode is active.
    pub fn default_screenshots_dir(&self) -> PathBuf {
        let os_pic = os_user_picture_dir();
        self.resolve_default_screenshots_dir(os_pic.as_deref())
    }

    /// Pure, testable variant of [`Self::effective_screenshots_dir`] taking an explicit OS Pictures dir.
    pub fn resolve_effective_screenshots_dir(
        &self,
        settings: &ShellSettings,
        os_picture_dir: Option<&Path>,
    ) -> PathBuf {
        self.resolve_effective_user_media_dir(
            settings.screenshots_directory_override.as_deref(),
            settings.custom_data_dir.as_deref(),
            os_picture_dir,
            "screenshots",
        )
    }

    /// Effective directory for `HardPath` screenshots, honoring `screenshots_directory_override`
    /// and portable `custom_data_dir`.
    pub fn effective_screenshots_dir(&self, settings: &ShellSettings) -> PathBuf {
        let os_pic = os_user_picture_dir();
        self.resolve_effective_screenshots_dir(settings, os_pic.as_deref())
    }

    /// Default shared app-wide `RollingCache` root (`<cache_dir>/rolling_cache/`).
    pub fn default_rolling_cache_root(&self) -> PathBuf {
        self.cache_dir.join("rolling_cache")
    }

    /// Effective shared app-wide `RollingCache` root, honoring `rolling_cache_dir_override`.
    pub fn effective_rolling_cache_root(&self, settings: &ShellSettings) -> PathBuf {
        settings
            .rolling_cache_dir_override
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| self.default_rolling_cache_root())
    }

    /// Per-plugin subdirectory under the shared app-wide `RollingCache` root
    /// (`<effective_rolling_cache_root>/<plugin_id>`).
    pub fn plugin_rolling_cache_dir(
        &self,
        settings: &ShellSettings,
        plugin_id: &str,
    ) -> PathBuf {
        self.effective_rolling_cache_root(settings).join(plugin_id)
    }

    /// Resolves the default `SavedMedia` directory given an optional OS Downloads directory.
    ///
    /// - Sandboxed (`TestSandbox`), `--profile-dir`, or `custom_data_dir` (portable) profiles always
    ///   resolve to `<data_dir>/saved_media` so they remain self-contained and never touch host user folders.
    /// - Standard OS-default profiles resolve to `<os_download_dir>/<app_id>` when available, falling
    ///   back to `<data_dir>/saved_media` when the OS reports no Downloads directory.
    pub fn resolve_default_saved_media_dir(&self, os_download_dir: Option<&Path>) -> PathBuf {
        self.resolve_default_user_media_dir(os_download_dir, "saved_media")
    }

    /// Default directory for user-exported `SavedMedia`: `<Downloads>/<app_id>/` on standard OS profiles,
    /// falling back to `<data_dir>/saved_media/` when unavailable or when sandboxed / portable mode is active.
    pub fn default_saved_media_dir(&self) -> PathBuf {
        let os_dl = os_user_download_dir();
        self.resolve_default_saved_media_dir(os_dl.as_deref())
    }

    /// Pure, testable variant of [`Self::effective_saved_media_dir`] taking an explicit OS Downloads dir.
    pub fn resolve_effective_saved_media_dir(
        &self,
        settings: &ShellSettings,
        os_download_dir: Option<&Path>,
    ) -> PathBuf {
        self.resolve_effective_user_media_dir(
            settings.saved_media_dir_override.as_deref(),
            settings.custom_data_dir.as_deref(),
            os_download_dir,
            "saved_media",
        )
    }

    /// Effective directory for user-exported `SavedMedia`, honoring `saved_media_dir_override`
    /// and portable `custom_data_dir`.
    pub fn effective_saved_media_dir(&self, settings: &ShellSettings) -> PathBuf {
        let os_dl = os_user_download_dir();
        self.resolve_effective_saved_media_dir(settings, os_dl.as_deref())
    }

    pub fn plugin_context(&self, plugin_id: &str) -> PluginContext {
        let default_settings = ShellSettings::default();
        self.build_plugin_context(
            plugin_id,
            ThemePreset::Dark.colors(),
            scry_core::DEFAULT_SHELL_USER_AGENT.to_string(),
            false,
            &default_settings,
        )
    }

    pub fn plugin_context_for(
        &self,
        plugin_id: &str,
        shell_settings: &ShellSettings,
    ) -> PluginContext {
        self.build_plugin_context(
            plugin_id,
            shell_settings.resolve_plugin_theme(plugin_id),
            shell_settings.default_user_agent.clone(),
            shell_settings.use_account_cookies_in_private_tabs,
            shell_settings,
        )
    }

    /// Loads `shell.json` (including relocated custom config/data directory overrides) and resolves
    /// `plugin_id`'s effective [`ShellSettings`] / [`scry_core::PluginThemeOverride`] palette.
    pub fn load_resolved_plugin_context(&self, plugin_id: &str) -> PluginContext {
        let mut resolved = self.clone();
        let mut settings = std::fs::read_to_string(resolved.bootstrap_shell_settings_path())
            .ok()
            .and_then(|raw| serde_json::from_str::<ShellSettings>(&raw).ok())
            .unwrap_or_default();
        resolved.apply_shell_path_overrides(&settings);
        let relocated = resolved.shell_settings_path();
        if relocated != resolved.bootstrap_shell_settings_path()
            && let Ok(raw) = std::fs::read_to_string(&relocated)
            && let Ok(rel_settings) = serde_json::from_str::<ShellSettings>(&raw)
        {
            settings = rel_settings;
            resolved.apply_shell_path_overrides(&settings);
        }
        resolved.plugin_context_for(plugin_id, &settings)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_plugin_context(
        &self,
        plugin_id: &str,
        effective_theme: scry_core::CustomColors,
        default_user_agent: String,
        use_account_cookies_in_private_tabs: bool,
        shell_settings: &ShellSettings,
    ) -> PluginContext {
        PluginContext {
            plugin_id: plugin_id.to_string(),
            app_id: self.app_id.clone(),
            toolkit_id: self.toolkit_id.clone(),
            is_standalone: self.is_standalone,
            is_sandboxed: self.is_sandboxed,
            config_file: self
                .config_dir
                .join("plugins")
                .join(format!("{plugin_id}.json")),
            plugin_config_dir: self.config_dir.join("plugins").join(plugin_id),
            plugin_data_dir: self.data_dir.join("plugins").join(plugin_id),
            plugin_cache_dir: self.cache_dir.join("plugins").join(plugin_id),
            rolling_cache_dir: self.plugin_rolling_cache_dir(shell_settings, plugin_id),
            saved_media_dir: self.effective_saved_media_dir(shell_settings),
            effective_theme,
            default_user_agent,
            use_account_cookies_in_private_tabs,
            cookie_import_source: shell_settings.cookie_import_source.clone(),
            external_player_command: shell_settings.external_player_command.clone(),
            yt_dlp_command: shell_settings.yt_dlp_command.clone(),
            proxy_policy: shell_settings
                .network_proxy
                .resolve_for_plugin(plugin_id)
                .clone(),
            screenshots_directory: self.effective_screenshots_dir(shell_settings),
            screenshot_storage_mode: shell_settings.screenshot_storage_mode,
            screenshot_render_width: shell_settings.screenshot_render_width,
            screenshot_filename_config: shell_settings.screenshot_filename_config.clone(),
            screenshot_save_to_disk: shell_settings.screenshot_save_to_disk,
            screenshot_copy_to_clipboard: shell_settings.screenshot_copy_to_clipboard,
            post_font_size: shell_settings.post_font_size,
            timestamp_display_mode: shell_settings.timestamp_display_mode,
            card_layout: shell_settings.card_layout,
            embed_cache_dir: self.data_dir.join("embed_cache"),
            link_embed_mode: shell_settings.link_embed_mode,
        }
    }
}

/// Isolated directory and launch metadata supplied by a scry shell to each plugin.
#[derive(Debug, Clone)]
pub struct PluginContext {
    pub plugin_id: String,
    pub app_id: String,
    pub toolkit_id: String,
    pub is_standalone: bool,
    pub is_sandboxed: bool,
    pub config_file: PathBuf,
    pub plugin_config_dir: PathBuf,
    pub plugin_data_dir: PathBuf,
    pub plugin_cache_dir: PathBuf,
    /// Plugin-scoped subdirectory inside the shared app-wide `RollingCache` root
    /// (`<rolling_cache_root>/<plugin_id>`).
    pub rolling_cache_dir: PathBuf,
    /// Shared app-wide directory for user-exported `SavedMedia`
    /// (`<Downloads>/<app_id>/` by default on standard OS profiles, or `<data_dir>/saved_media/`
    /// when sandboxed, portable, or no OS Downloads dir is available).
    pub saved_media_dir: PathBuf,
    pub effective_theme: scry_core::CustomColors,
    pub default_user_agent: String,
    pub use_account_cookies_in_private_tabs: bool,
    pub cookie_import_source: scry_core::CookieImportSource,
    pub external_player_command: String,
    pub yt_dlp_command: String,
    pub proxy_policy: scry_core::ProxyPolicy,
    pub screenshots_directory: PathBuf,
    pub screenshot_storage_mode: scry_core::ScreenshotStorageMode,
    pub screenshot_render_width: Option<u32>,
    pub screenshot_filename_config: scry_core::ScreenshotFilenameConfig,
    pub screenshot_save_to_disk: bool,
    pub screenshot_copy_to_clipboard: bool,
    pub post_font_size: u16,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub card_layout: scry_core::CardLayoutSettings,
    /// Shared app-wide rolling cache directory for `LinkEmbed` metadata and thumbnails
    /// (`<data_dir>/embed_cache/`).
    pub embed_cache_dir: PathBuf,
    /// Global `LinkEmbed` loading policy from `ShellSettings` (`Off` / `ClickToLoad` / `AutoLoad`).
    pub link_embed_mode: scry_core::LinkEmbedMode,
}

impl PluginContext {
    pub fn effective_post_font_scale(&self) -> f32 {
        scry_core::post_font_scale(self.post_font_size)
    }
    pub fn default_data_subdir(&self, subdir: &str) -> PathBuf {
        self.plugin_data_dir.join(subdir)
    }

    pub fn resolve_data_subdir(&self, custom_override: Option<&Path>, subdir: &str) -> PathBuf {
        if let Some(p) = custom_override
            && !p.as_os_str().is_empty()
        {
            p.to_path_buf()
        } else {
            self.default_data_subdir(subdir)
        }
    }

    pub fn normalize_data_subdir_override(&self, candidate: &Path, subdir: &str) -> Option<PathBuf> {
        if candidate.as_os_str().is_empty() || candidate == self.default_data_subdir(subdir) {
            None
        } else {
            Some(candidate.to_path_buf())
        }
    }
}

/// Returns the OS-resolved user home directory (`dirs::home_dir()`).
pub fn user_home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

/// Maximum safe Unix domain socket path length (leaving headroom under macOS `SUN_LEN = 104`).
const MAX_UNIX_SOCKET_PATH_BYTES: usize = 96;

fn resolve_runtime_socket_path(
    runtime_dir: Option<&Path>,
    data_dir: &Path,
    cache_dir: &Path,
    app_id: &str,
    toolkit_id: &str,
) -> PathBuf {
    let filename = format_socket_filename(app_id, toolkit_id);
    if let Some(rt) = runtime_dir {
        return rt.join(app_id).join(filename);
    }
    let primary = data_dir.join("run").join(&filename);
    if primary.as_os_str().len() <= MAX_UNIX_SOCKET_PATH_BYTES {
        return primary;
    }
    let compact_cache = cache_dir.join("r").join(&filename);
    if compact_cache.as_os_str().len() <= MAX_UNIX_SOCKET_PATH_BYTES {
        return compact_cache;
    }
    let short_name = {
        let tid = toolkit_id.trim();
        let eff = if tid.is_empty() { DEFAULT_TOOLKIT_ID } else { tid };
        let short_tid: String = eff.chars().take(6).collect();
        format!("{short_tid}.sock")
    };
    let short_cache = cache_dir.join("r").join(&short_name);
    if short_cache.as_os_str().len() <= MAX_UNIX_SOCKET_PATH_BYTES {
        return short_cache;
    }
    std::env::temp_dir().join(format!("{app_id}-{short_name}"))
}

fn resolve_os_dirs(app_id: &str, toolkit_id: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let fallback_base = std::env::temp_dir().join(format!("{app_id}-fallback"));
    let config_dir = dirs::config_dir()
        .unwrap_or_else(|| fallback_base.join("config"))
        .join(app_id);
    let data_dir = dirs::data_local_dir()
        .unwrap_or_else(|| fallback_base.join("data"))
        .join(app_id);
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| fallback_base.join("cache"))
        .join(app_id);
    let runtime_dir = dirs::runtime_dir();
    let socket_path = resolve_runtime_socket_path(
        runtime_dir.as_deref(),
        &data_dir,
        &cache_dir,
        app_id,
        toolkit_id,
    );
    (config_dir, data_dir, cache_dir, socket_path)
}

fn write_file_sync(path: &Path, content: &str) {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, content);
}

fn spawn_coalescing_writer_thread(
    name: &str,
    write_fn: fn(&Path, &str),
) -> std::sync::mpsc::Sender<(PathBuf, String)> {
    let (tx, rx) = std::sync::mpsc::channel::<(PathBuf, String)>();
    let _ = std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            while let Ok((first_path, first_content)) = rx.recv() {
                // Drain any already-queued writes and coalesce duplicate paths to their latest
                // snapshot so rapid tab switches never queue redundant disk writes.
                let mut latest: std::collections::BTreeMap<PathBuf, String> =
                    std::collections::BTreeMap::new();
                latest.insert(first_path, first_content);
                while let Ok((p, c)) = rx.try_recv() {
                    latest.insert(p, c);
                }
                for (p, c) in latest {
                    write_fn(&p, &c);
                }
            }
        });
    tx
}

fn write_atomic_0600_str(path: &Path, content: &str) {
    let _ = crate::verified_io::write_atomic_0600(path, content.as_bytes());
}

/// Persists `content` atomically with `0600` permissions (via `verified_io::write_atomic_0600`),
/// synchronously when `is_sandboxed` is `true` and on a coalescing background writer thread in
/// production.
pub fn persist_file_atomic_nonblocking(path: PathBuf, content: String, is_sandboxed: bool) {
    if is_sandboxed {
        write_atomic_0600_str(&path, &content);
        return;
    }
    static ATOMIC_BG_WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<(PathBuf, String)>> =
        std::sync::OnceLock::new();
    let tx = ATOMIC_BG_WRITER
        .get_or_init(|| spawn_coalescing_writer_thread("scry-atomic-writer", write_atomic_0600_str));
    if let Err(std::sync::mpsc::SendError((p, c))) = tx.send((path, content)) {
        write_atomic_0600_str(&p, &c);
    }
}

/// Persists `content` to `path` off the GUI thread via a coalescing background writer thread in
/// production (`!is_sandboxed`), or synchronously inside `ShellProfile::sandboxed` test profiles
/// so unit tests observe deterministic immediate filesystem state.
pub fn persist_file_nonblocking(path: PathBuf, content: String, is_sandboxed: bool) {
    if is_sandboxed {
        write_file_sync(&path, &content);
        return;
    }
    static BG_WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<(PathBuf, String)>> =
        std::sync::OnceLock::new();
    let tx = BG_WRITER
        .get_or_init(|| spawn_coalescing_writer_thread("scry-bg-writer", write_file_sync));
    if let Err(std::sync::mpsc::SendError((p, c))) = tx.send((path, content)) {
        write_file_sync(&p, &c);
    }
}

/// Validates that `raw` is a syntactically valid external `http://` or `https://` URL with a
/// host and no ASCII/Unicode control characters (`\0`, `\r`, `\n`, etc.), returning the
/// canonicalized URL string.
pub fn validate_external_http_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("External URL must not be empty".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("External URL contains illegal control characters".to_string());
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid external URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!(
            "External URL scheme '{}' is not allowed (only http/https)",
            parsed.scheme()
        ));
    }
    if parsed.host_str().is_none() {
        return Err("External URL must include a host".to_string());
    }
    Ok(parsed.as_str().to_string())
}

#[cfg(target_os = "windows")]
pub(crate) fn win32_shell_execute_open(target: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let op: Vec<u16> = OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let file: Vec<u16> = OsStr::new(target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `op` and `file` are valid NUL-terminated UTF-16 buffers that outlive the call.
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if res > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed with code {res}"))
    }
}

/// Opens `url` in an external web browser. Only `http://` and `https://` URLs without control
/// characters are accepted. When `explicit_browser_cmd` is set (e.g. `"firefox"` or
/// `"firefox --new-tab %u"`), invokes that binary directly rather than the OS default URL
/// handler, preventing recursive launch loops if scry itself is registered as the OS handler.
pub fn launch_external_url(url: &str, explicit_browser_cmd: Option<&str>) -> bool {
    let Ok(validated) = validate_external_http_url(url) else {
        return false;
    };

    if let Some(cmd_raw) = explicit_browser_cmd.map(str::trim).filter(|s| !s.is_empty()) {
        let parts: Vec<&str> = cmd_raw.split_whitespace().collect();
        if let Some((program, rest)) = parts.split_first() {
            let mut command = std::process::Command::new(program);
            let mut replaced_placeholder = false;
            for &arg in rest {
                if arg == "%u" || arg == "%U" {
                    command.arg(&validated);
                    replaced_placeholder = true;
                } else {
                    command.arg(arg);
                }
            }
            if !replaced_placeholder {
                command.arg(&validated);
            }
            command
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            return command.spawn().is_ok();
        }
    }

    #[cfg(target_os = "windows")]
    {
        return win32_shell_execute_open(&validated).is_ok();
    }

    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(target_os = "linux")]
        let mut cmd = {
            let mut c = std::process::Command::new("xdg-open");
            c.arg(&validated);
            c
        };
        #[cfg(target_os = "macos")]
        let mut cmd = {
            let mut c = std::process::Command::new("open");
            c.arg(&validated);
            c
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let mut cmd = {
            let mut c = std::process::Command::new("xdg-open");
            c.arg(&validated);
            c
        };

        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        cmd.spawn().is_ok()
    }
}

/// Searches `search_dirs` for the first executable binary matching `kind.candidate_binaries()`.
pub fn resolve_browser_binary_in_dirs(
    kind: scry_core::BrowserKind,
    search_dirs: &[PathBuf],
) -> Option<&'static str> {
    for &bin in kind.candidate_binaries() {
        for dir in search_dirs {
            let candidate = dir.join(bin);
            if is_executable_file(&candidate) {
                return Some(bin);
            }
            #[cfg(windows)]
            {
                let exe_candidate = dir.join(format!("{bin}.exe"));
                if is_executable_file(&exe_candidate) {
                    return Some(bin);
                }
            }
        }
    }
    None
}

/// Resolves the preferred executable name for `kind` on the current process `$PATH`.
pub fn resolve_browser_binary_on_path(kind: scry_core::BrowserKind) -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    if kind == scry_core::BrowserKind::Safari {
        return Some("open -a Safari %u");
    }
    let path_var = std::env::var_os("PATH")?;
    let dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
    resolve_browser_binary_in_dirs(kind, &dirs)
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Escapes XML special characters (`&`, `<`, `>`, `"`, `'`) and strips illegal XML 1.0 control
/// characters (`0x00..=0x08`, `0x0B`, `0x0C`, `0x0E..=0x1F`) for safe embedding in XML text nodes.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if (ch as u32) < 0x20 && !matches!(ch, '\t' | '\n' | '\r') {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Encodes a local filesystem path as a valid `file://` URI for Windows WinRT toast XML,
/// stripping extended `\\?\` prefixes, preserving UNC `\\server\share` authority, and
/// percent-encoding spaces and URI-reserved characters (`%`, `#`, `?`, etc.).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn encode_windows_file_uri(raw: &str) -> String {
    let trimmed = raw
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| raw.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or_else(|| raw.to_string());
    let normalized = trimmed.replace('\\', "/");
    let (prefix, body) = if let Some(unc) = normalized.strip_prefix("//") {
        ("file://", unc)
    } else if normalized.starts_with('/') {
        ("file://", normalized.as_str())
    } else {
        ("file:///", normalized.as_str())
    };
    let mut uri = String::with_capacity(prefix.len() + body.len());
    uri.push_str(prefix);
    for b in body.bytes() {
        let keep = b.is_ascii_alphanumeric()
            || matches!(b, b'/' | b':' | b'-' | b'_' | b'.' | b'~');
        if keep {
            uri.push(char::from(b));
        } else {
            let _ = std::fmt::Write::write_fmt(&mut uri, format_args!("%{b:02X}"));
        }
    }
    uri
}

/// Builds the escaped WinRT `ToastGeneric` XML payload for Windows desktop notifications,
/// optionally embedding a local `appLogoOverride` image URI when `icon_path` is provided.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn build_windows_toast_xml(
    title: &str,
    body: &str,
    icon_path: Option<&Path>,
) -> String {
    let xml_title = escape_xml_text(title);
    let xml_body = escape_xml_text(body);
    let image_tag = icon_path
        .and_then(|p| p.to_str())
        .filter(|s| !s.is_empty())
        .map(|raw| {
            let uri = encode_windows_file_uri(raw);
            format!(
                "<image placement=\"appLogoOverride\" src=\"{}\"/>",
                escape_xml_text(&uri)
            )
        })
        .unwrap_or_default();
    format!(
        "<toast><visual><binding template=\"ToastGeneric\">{image_tag}<text>{xml_title}</text><text>{xml_body}</text></binding></visual></toast>"
    )
}

type CachedIconRgba = std::sync::OnceLock<Option<(Vec<u8>, u32, u32)>>;

fn decode_cached_icon_rgba(
    dark_cell: &'static CachedIconRgba,
    light_cell: &'static CachedIconRgba,
    variant: scry_core::AppIconVariant,
    png_bytes: &'static [u8],
    label: &'static str,
) -> Option<(&'static [u8], u32, u32)> {
    let cell = match variant {
        scry_core::AppIconVariant::Dark => dark_cell,
        scry_core::AppIconVariant::Light => light_cell,
    };
    let decoded = cell.get_or_init(|| match image::load_from_memory(png_bytes) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            Some((rgba.into_raw(), w, h))
        }
        Err(err) => {
            tracing::warn!(%err, variant = variant.slug(), label, "failed to decode embedded icon PNG");
            None
        }
    });
    decoded
        .as_ref()
        .map(|(bytes, w, h)| (bytes.as_slice(), *w, *h))
}

/// Decoded RGBA8 application icon pixels cached for the process lifetime.
pub fn load_app_icon_rgba(variant: scry_core::AppIconVariant) -> Option<(&'static [u8], u32, u32)> {
    static DARK_ICON: CachedIconRgba = std::sync::OnceLock::new();
    static LIGHT_ICON: CachedIconRgba = std::sync::OnceLock::new();
    decode_cached_icon_rgba(&DARK_ICON, &LIGHT_ICON, variant, variant.png_256_bytes(), "app-256")
}

/// Decoded RGBA8 full-bleed bold system-tray icon pixels (64×64) cached for the process lifetime.
pub fn load_tray_icon_rgba(variant: scry_core::AppIconVariant) -> Option<(&'static [u8], u32, u32)> {
    static DARK_TRAY: CachedIconRgba = std::sync::OnceLock::new();
    static LIGHT_TRAY: CachedIconRgba = std::sync::OnceLock::new();
    decode_cached_icon_rgba(
        &DARK_TRAY,
        &LIGHT_TRAY,
        variant,
        variant.tray_png_64_bytes(),
        "tray-64",
    )
}

/// Decoded RGBA8 full-bleed bold system-tray icon pixels (32×32) cached for the process lifetime.
pub fn load_tray_icon_32_rgba(
    variant: scry_core::AppIconVariant,
) -> Option<(&'static [u8], u32, u32)> {
    static DARK_TRAY_32: CachedIconRgba = std::sync::OnceLock::new();
    static LIGHT_TRAY_32: CachedIconRgba = std::sync::OnceLock::new();
    decode_cached_icon_rgba(
        &DARK_TRAY_32,
        &LIGHT_TRAY_32,
        variant,
        variant.tray_png_32_bytes(),
        "tray-32",
    )
}

/// Lazily materializes the embedded 64×64 PNG fallback app icon at
/// `<cache_dir>/scry-notification-icon-<dark|light>.png` for OS desktop notifications
/// when a post has no locally cached thumbnail. Memoizes materialized paths per
/// `(cache_dir, variant)` so steady-state calls avoid repeated disk reads and `fsync`s.
pub fn ensure_default_notification_icon_for_variant(
    cache_dir: &Path,
    variant: scry_core::AppIconVariant,
) -> Option<PathBuf> {
    type CacheKey = (PathBuf, scry_core::AppIconVariant);
    static MATERIALIZED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<CacheKey, PathBuf>>> =
        std::sync::OnceLock::new();

    let key = (cache_dir.to_path_buf(), variant);
    let cache = MATERIALIZED.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(cached) = guard.get(&key)
        && cached.is_file()
    {
        return Some(cached.clone());
    }

    let icon_path = cache_dir.join(format!("scry-notification-icon-{}.png", variant.slug()));
    let png_bytes = variant.png_64_bytes();
    if std::fs::read(&icon_path).ok().as_deref() != Some(png_bytes)
        && let Err(err) = crate::write_atomic_0600(&icon_path, png_bytes)
    {
        tracing::warn!(%err, path = %icon_path.display(), "failed to write default notification icon PNG");
        return None;
    }
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, icon_path.clone());
    }
    Some(icon_path)
}

/// Static PowerShell script for Windows WinRT toast delivery. Reads `SCRY_TOAST_XML` and
/// `SCRY_TOAST_APP` exclusively from child process environment variables so untrusted titles
/// (including ASCII quotes, Unicode smart quotes `U+2018..=U+201B`, `$`, backticks, or newlines)
/// are never parsed by PowerShell's lexer.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const WINDOWS_TOAST_POWERSHELL_SCRIPT: &str = "\
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; \
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument; \
$xml.LoadXml($env:SCRY_TOAST_XML); \
$toast = New-Object Windows.UI.Notifications.ToastNotification $xml; \
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($env:SCRY_TOAST_APP).Show($toast)";

/// Sends a non-blocking OS desktop notification (`notify-send` on Linux, `osascript` on macOS,
/// hidden PowerShell WinRT toast on Windows), returning `Err` if spawning the OS helper fails.
/// Callers MUST skip this when `ShellProfile::is_sandboxed` is `true` or for `PrivateTab`s.
pub fn try_send_desktop_notification(
    app_name: &str,
    title: &str,
    body: &str,
    icon_path: Option<&Path>,
) -> Result<(), String> {
    let canonical_icon = icon_path
        .filter(|p| p.is_file())
        .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
    #[cfg(target_os = "linux")]
    {
        let _ = app_name;
        // Omit `-a`: `tinynotify-send` interprets `-a` as `--action DESC:CMD` instead of `--app-name`.
        // `-i <icon>` is supported by both `libnotify` and `tinynotify-send`.
        let mut cmd = std::process::Command::new("notify-send");
        if let Some(icon) = canonical_icon.as_deref() {
            cmd.arg("-i").arg(icon);
        }
        cmd.args(["--", title, body])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("failed to launch notify-send: {err}"))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (app_name, canonical_icon);
        let escaped_title = title.replace('\\', "\\\\").replace('"', "\\\"");
        let escaped_body = body.replace('\\', "\\\\").replace('"', "\\\"");
        let script =
            format!("display notification \"{escaped_body}\" with title \"{escaped_title}\"");
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("failed to launch osascript: {err}"))
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let toast_xml = build_windows_toast_xml(title, body, canonical_icon.as_deref());
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                WINDOWS_TOAST_POWERSHELL_SCRIPT,
            ])
            .env("SCRY_TOAST_XML", toast_xml)
            .env("SCRY_TOAST_APP", app_name)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("failed to launch powershell.exe: {err}"))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (app_name, title, body, canonical_icon);
        Err("desktop notifications are unsupported on this platform".to_string())
    }
}

/// Fire-and-forget wrapper around [`try_send_desktop_notification`] that logs spawn failures.
pub fn send_desktop_notification(
    app_name: &str,
    title: &str,
    body: &str,
    icon_path: Option<&Path>,
) {
    if let Err(err) = try_send_desktop_notification(app_name, title, body, icon_path) {
        tracing::warn!(%err, "desktop notification dispatch failed");
    }
}

/// Ensures `path` exists on disk and opens it in the host OS file manager.
pub fn open_local_folder(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    let _ = std::fs::create_dir_all(path);

    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn().is_ok()
}

static LAST_SANDBOXED_CLIPBOARD_PNG: std::sync::Mutex<Option<Vec<u8>>> =
    std::sync::Mutex::new(None);

/// Takes the most recently recorded PNG payload from a sandboxed [`copy_png_to_system_clipboard`]
/// invocation (used by integration tests to verify CLI `--clipboard` capture hermetically).
pub fn take_sandboxed_clipboard_png() -> Option<Vec<u8>> {
    LAST_SANDBOXED_CLIPBOARD_PNG
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
}

/// Copies encoded PNG bytes to the host OS clipboard from headless CLI (`wl-copy` / `xclip` on
/// Linux, `arboard` on Windows and macOS), suppressing host clipboard access when `is_sandboxed`
/// is `true`.
pub fn copy_png_to_system_clipboard(png_bytes: &[u8], is_sandboxed: bool) -> Result<(), String> {
    if is_sandboxed {
        if let Ok(mut guard) = LAST_SANDBOXED_CLIPBOARD_PNG.lock() {
            *guard = Some(png_bytes.to_vec());
        }
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let candidates: &[(&str, &[&str])] = &[
            ("wl-copy", &["--type", "image/png"]),
            ("xclip", &["-selection", "clipboard", "-t", "image/png", "-i"]),
        ];

        for (bin, args) in candidates {
            if let Ok(mut child) = Command::new(bin)
                .args(*args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(png_bytes);
                }
                if let Ok(status) = child.wait()
                    && status.success()
                {
                    return Ok(());
                }
            }
        }
        Err("No compatible clipboard utility (wl-copy or xclip) succeeded".to_string())
    }

    #[cfg(not(target_os = "linux"))]
    {
        let rgba = image::load_from_memory(png_bytes)
            .map_err(|e| format!("Failed to decode PNG for clipboard: {e}"))?
            .to_rgba8();
        let (width, height) = rgba.dimensions();
        let mut clipboard = arboard::Clipboard::new()
            .map_err(|e| format!("Failed to access system clipboard: {e}"))?;
        clipboard
            .set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: std::borrow::Cow::Owned(rgba.into_raw()),
            })
            .map_err(|e| format!("Failed to write image to system clipboard: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::TestSandbox;

    #[test]
    fn standard_profiles_default_to_os_pictures_and_downloads_scoped_by_app_id() {
        let pictures = PathBuf::from("/mock/home/Pictures");
        let downloads = PathBuf::from("/mock/home/Downloads");
        let settings = ShellSettings::default();

        for (profile, expected_slug) in [
            (ShellProfile::multi_plugin("scry", "scry"), "scry"),
            (ShellProfile::standalone("scry-chan", "scry-chan"), "scry-chan"),
            (ShellProfile::standalone("scry-x", "scry-x"), "scry-x"),
        ] {
            assert_eq!(
                profile.resolve_default_screenshots_dir(Some(&pictures)),
                pictures.join(expected_slug)
            );
            assert_eq!(
                profile.resolve_effective_screenshots_dir(&settings, Some(&pictures)),
                pictures.join(expected_slug)
            );
            assert_eq!(
                profile.resolve_default_saved_media_dir(Some(&downloads)),
                downloads.join(expected_slug)
            );
            assert_eq!(
                profile.resolve_effective_saved_media_dir(&settings, Some(&downloads)),
                downloads.join(expected_slug)
            );
        }
    }

    #[test]
    fn missing_os_user_dirs_fall_back_to_data_dir_subdirs() {
        let settings = ShellSettings::default();
        let profile = ShellProfile::multi_plugin("scry", "scry");

        assert_eq!(
            profile.resolve_default_screenshots_dir(None),
            profile.data_dir.join("screenshots")
        );
        assert_eq!(
            profile.resolve_effective_screenshots_dir(&settings, None),
            profile.data_dir.join("screenshots")
        );
        assert_eq!(
            profile.resolve_default_saved_media_dir(None),
            profile.data_dir.join("saved_media")
        );
        assert_eq!(
            profile.resolve_effective_saved_media_dir(&settings, None),
            profile.data_dir.join("saved_media")
        );

        // Empty OS path also falls back cleanly
        let empty = Path::new("");
        assert_eq!(
            profile.resolve_default_screenshots_dir(Some(empty)),
            profile.data_dir.join("screenshots")
        );
        assert_eq!(
            profile.resolve_default_saved_media_dir(Some(empty)),
            profile.data_dir.join("saved_media")
        );
    }

    #[test]
    fn portable_custom_data_dir_and_profile_dir_stay_self_contained() {
        let pictures = PathBuf::from("/mock/home/Pictures");
        let downloads = PathBuf::from("/mock/home/Downloads");
        let custom_data = PathBuf::from("/portable/usb/scry-data");

        let settings = ShellSettings {
            custom_data_dir: Some(custom_data.clone()),
            ..ShellSettings::default()
        };

        // Even before apply_shell_path_overrides, effective_* honors custom_data_dir
        let mut profile = ShellProfile::multi_plugin("scry", "scry");
        assert_eq!(
            profile.resolve_effective_screenshots_dir(&settings, Some(&pictures)),
            custom_data.join("screenshots")
        );
        assert_eq!(
            profile.resolve_effective_saved_media_dir(&settings, Some(&downloads)),
            custom_data.join("saved_media")
        );

        // After apply_shell_path_overrides, default_* also stays inside custom_data_dir
        profile.apply_shell_path_overrides(&settings);
        assert_eq!(
            profile.resolve_default_screenshots_dir(Some(&pictures)),
            custom_data.join("screenshots")
        );
        assert_eq!(
            profile.resolve_default_saved_media_dir(Some(&downloads)),
            custom_data.join("saved_media")
        );

        // Clearing custom_data_dir restores OS Pictures / Downloads defaults
        let reset_settings = ShellSettings::default();
        profile.apply_shell_path_overrides(&reset_settings);
        assert_eq!(
            profile.resolve_default_screenshots_dir(Some(&pictures)),
            pictures.join("scry")
        );
        assert_eq!(
            profile.resolve_default_saved_media_dir(Some(&downloads)),
            downloads.join("scry")
        );

        // `--profile-dir` portable profiles also stay self-contained
        let portable_root = PathBuf::from("/portable/usb/profile-root");
        let cli_portable = ShellProfile::multi_plugin("scry", "scry").with_profile_dir(&portable_root);
        assert_eq!(
            cli_portable.resolve_default_screenshots_dir(Some(&pictures)),
            portable_root.join("data").join("screenshots")
        );
        assert_eq!(
            cli_portable.resolve_default_saved_media_dir(Some(&downloads)),
            portable_root.join("data").join("saved_media")
        );
    }

    #[test]
    fn sandboxed_profile_never_resolves_host_pictures_or_downloads() {
        let sandbox = TestSandbox::new("sandbox_media_dirs");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let pictures = PathBuf::from("/mock/home/Pictures");
        let downloads = PathBuf::from("/mock/home/Downloads");
        let settings = ShellSettings::default();

        assert_eq!(
            profile.resolve_default_screenshots_dir(Some(&pictures)),
            profile.data_dir.join("screenshots")
        );
        assert_eq!(
            profile.resolve_default_saved_media_dir(Some(&downloads)),
            profile.data_dir.join("saved_media")
        );
        assert_eq!(
            profile.default_screenshots_dir(),
            profile.data_dir.join("screenshots")
        );
        assert_eq!(
            profile.default_saved_media_dir(),
            profile.data_dir.join("saved_media")
        );
        assert_eq!(
            profile.effective_screenshots_dir(&settings),
            profile.data_dir.join("screenshots")
        );
        assert_eq!(
            profile.effective_saved_media_dir(&settings),
            profile.data_dir.join("saved_media")
        );
    }

    #[test]
    fn explicit_overrides_always_take_precedence() {
        let pictures = PathBuf::from("/mock/home/Pictures");
        let downloads = PathBuf::from("/mock/home/Downloads");
        let custom_shots = PathBuf::from("/custom/my-shots");
        let custom_saved = PathBuf::from("/custom/my-saved");
        let custom_data = PathBuf::from("/portable/data");

        let settings = ShellSettings {
            screenshots_directory_override: Some(custom_shots.clone()),
            saved_media_dir_override: Some(custom_saved.clone()),
            custom_data_dir: Some(custom_data),
            ..ShellSettings::default()
        };

        let standard = ShellProfile::multi_plugin("scry", "scry");
        assert_eq!(
            standard.resolve_effective_screenshots_dir(&settings, Some(&pictures)),
            custom_shots
        );
        assert_eq!(
            standard.resolve_effective_saved_media_dir(&settings, Some(&downloads)),
            custom_saved
        );

        let sandbox = TestSandbox::new("override_media_dirs");
        let sandboxed = ShellProfile::sandboxed("scry-chan", "scry-chan", true, sandbox.path());
        assert_eq!(
            sandboxed.effective_screenshots_dir(&settings),
            custom_shots
        );
        assert_eq!(
            sandboxed.effective_saved_media_dir(&settings),
            custom_saved
        );
    }

    #[test]
    fn windows_toast_xml_escaping_and_static_powershell_script() {
        assert_eq!(
            escape_xml_text("A & B <tag> \"quoted\" 'single'\x00\x07\x1F\t\n"),
            "A &amp; B &lt;tag&gt; &quot;quoted&quot; &apos;single&apos;\t\n"
        );

        let xml = build_windows_toast_xml(
            "What\u{2019}s new <script> & \"quotes\"",
            "+5 new items (1 (You)) 'here' $env:PATH\x00",
            Some(Path::new(r"C:\Users\Jane Doe\thumb #1&%20.jpg")),
        );
        assert!(
            xml.contains(
                "<image placement=\"appLogoOverride\" src=\"file:///C:/Users/Jane%20Doe/thumb%20%231%26%2520.jpg\"/>"
            ),
            "icon_path must be URI percent-encoded into appLogoOverride image tag: {xml}"
        );
        assert_eq!(
            encode_windows_file_uri(r"\\server\share\dir\pic.png"),
            "file://server/share/dir/pic.png"
        );
        assert_eq!(
            encode_windows_file_uri(r"\\?\C:\Users\Jane Doe\pic.png"),
            "file:///C:/Users/Jane%20Doe/pic.png"
        );
        assert!(
            xml.contains("<text>What\u{2019}s new &lt;script&gt; &amp; &quot;quotes&quot;</text>"),
            "title must be XML-escaped and preserve Unicode smart quotes safely: {xml}"
        );
        assert!(
            xml.contains("<text>+5 new items (1 (You)) &apos;here&apos; $env:PATH</text>"),
            "body must be XML-escaped with NUL stripped: {xml}"
        );
        assert!(WINDOWS_TOAST_POWERSHELL_SCRIPT.contains("$xml.LoadXml($env:SCRY_TOAST_XML)"));
        assert!(
            WINDOWS_TOAST_POWERSHELL_SCRIPT
                .contains("CreateToastNotifier($env:SCRY_TOAST_APP).Show($toast)")
        );

        let sandbox = TestSandbox::new("default_notif_icon");
        for variant in [
            scry_core::AppIconVariant::Dark,
            scry_core::AppIconVariant::Light,
        ] {
            let (rgba, w, h) = load_app_icon_rgba(variant).expect("embedded app icon rgba");
            assert_eq!((w, h), (256, 256));
            assert_eq!(rgba.len(), (w * h * 4) as usize);

            let icon = ensure_default_notification_icon_for_variant(sandbox.path(), variant)
                .expect("default icon png");
            assert!(icon.is_file());
            let bytes = std::fs::read(&icon).expect("read png");
            assert_eq!(bytes.as_slice(), variant.png_64_bytes());
        }
    }

    #[test]
    fn coalescing_writer_thread_coalesces_duplicate_paths_and_preserves_distinct_files() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Condvar, Mutex, OnceLock};

        static GATE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();
        static FIRST_ENTERED: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();
        static WRITE_COUNT_A: AtomicUsize = AtomicUsize::new(0);
        static TARGET_A_NAME: &str = "session_coalesce.json";

        fn gated_write(path: &Path, content: &str) {
            if path.file_name().and_then(|n| n.to_str()) == Some(TARGET_A_NAME) {
                let prev = WRITE_COUNT_A.fetch_add(1, Ordering::SeqCst);
                if prev == 0 {
                    // Signal that the first write started, then pause until the burst is queued.
                    let (em, ec) = FIRST_ENTERED
                        .get_or_init(|| (Mutex::new(false), Condvar::new()));
                    if let Ok(mut started) = em.lock() {
                        *started = true;
                        ec.notify_all();
                    }
                    let (gm, gc) = GATE.get_or_init(|| (Mutex::new(false), Condvar::new()));
                    if let Ok(mut open) = gm.lock() {
                        while !*open {
                            open = match gc.wait(open) {
                                Ok(g) => g,
                                Err(e) => e.into_inner(),
                            };
                        }
                    }
                }
            }
            write_atomic_0600_str(path, content);
        }

        let sandbox = TestSandbox::new("coalescing_writer_thread");
        let p_a = sandbox.join(TARGET_A_NAME);
        let p_b = sandbox.join("settings_coalesce.json");

        let tx = spawn_coalescing_writer_thread("test-coalescing-writer", gated_write);
        // Trigger the first write and wait until the worker thread is paused inside `gated_write`.
        tx.send((p_a.clone(), "{\"rev\":0}".to_string())).expect("send initial");
        {
            let (em, ec) = FIRST_ENTERED.get_or_init(|| (Mutex::new(false), Condvar::new()));
            let mut started = em.lock().expect("lock entered");
            while !*started {
                started = ec.wait(started).expect("wait entered");
            }
        }

        // Queue 24 more writes to `p_a` + 1 write to `p_b` while the worker is blocked.
        for i in 1..25 {
            tx.send((p_a.clone(), format!("{{\"rev\":{i}}}"))).expect("send a");
            if i == 10 {
                tx.send((p_b.clone(), "{\"theme\":\"dark\"}".to_string())).expect("send b");
            }
        }
        // Release the gate and drop `tx` so the worker drains all queued writes in one coalesced batch.
        {
            let (gm, gc) = GATE.get_or_init(|| (Mutex::new(false), Condvar::new()));
            let mut open = gm.lock().expect("lock gate");
            *open = true;
            gc.notify_all();
        }
        drop(tx);

        for _ in 0..100 {
            let a_ok = std::fs::read_to_string(&p_a).ok().as_deref() == Some("{\"rev\":24}");
            let b_ok = std::fs::read_to_string(&p_b).ok().as_deref() == Some("{\"theme\":\"dark\"}");
            if a_ok && b_ok {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            std::fs::read_to_string(&p_a).ok().as_deref(),
            Some("{\"rev\":24}"),
            "burst writes to same path must settle on latest snapshot"
        );
        assert_eq!(
            std::fs::read_to_string(&p_b).ok().as_deref(),
            Some("{\"theme\":\"dark\"}"),
            "distinct paths in same burst must both be written"
        );
        let writes_a = WRITE_COUNT_A.load(Ordering::SeqCst);
        assert!(
            writes_a <= 2,
            "expected 25 queued writes to coalesce to <=2 disk writes, got {writes_a}"
        );
    }

    #[test]
    fn validate_external_http_url_accepts_http_https_and_rejects_dangerous_inputs() {
        assert_eq!(
            validate_external_http_url("  https://example.com/path?a=1#frag  ").as_deref(),
            Ok("https://example.com/path?a=1#frag")
        );
        assert_eq!(
            validate_external_http_url("http://127.0.0.1:8080/test").as_deref(),
            Ok("http://127.0.0.1:8080/test")
        );
        assert_eq!(
            validate_external_http_url("HTTPS://Example.COM/hello world").as_deref(),
            Ok("https://example.com/hello%20world")
        );
        assert_eq!(
            validate_external_http_url("http:example.com/foo").as_deref(),
            Ok("http://example.com/foo")
        );
        assert_eq!(
            validate_external_http_url("https://example.com").as_deref(),
            Ok("https://example.com/")
        );

        for bad in [
            "",
            "   ",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "smb://attacker/share",
            "scry://settings",
            "-flag",
            "--option=evil",
            "https://example.com/a\nb",
            "https://example.com/a\rb",
            "https://example.com/a\0b",
            "ftp://example.com/file",
        ] {
            assert!(
                validate_external_http_url(bad).is_err(),
                "expected validate_external_http_url to reject {bad:?}"
            );
            assert!(
                !launch_external_url(bad, None),
                "expected launch_external_url to reject {bad:?}"
            );
        }
    }

    #[test]
    fn resolve_runtime_socket_path_guards_macos_sun_len_when_runtime_dir_missing() {
        let long_data_dir =
            PathBuf::from("/Users/very-long-macos-username/Library/Application Support/scry-chan");
        let cache_dir = PathBuf::from("/Users/very-long-macos-username/Library/Caches/scry-chan");
        let sock = resolve_runtime_socket_path(None, &long_data_dir, &cache_dir, "scry-chan", "iced");
        assert!(
            sock.as_os_str().len() <= MAX_UNIX_SOCKET_PATH_BYTES,
            "fallback socket path must stay <= {MAX_UNIX_SOCKET_PATH_BYTES} bytes for macOS SUN_LEN, got {} ({})",
            sock.as_os_str().len(),
            sock.display()
        );
    }
}
