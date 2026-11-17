use std::path::{Path, PathBuf};

/// Launch identity configuring [`crate::shell::BrowserShell`] as either the multi-plugin `bough`
/// browser or a branded standalone single-plugin application (such as `rschan`).
#[derive(Debug, Clone)]
pub struct ShellProfile {
    pub app_id: String,
    pub app_name: String,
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
}

impl ShellProfile {
    /// Standard XDG profile for a multi-plugin browser shell (`bough`).
    pub fn multi_plugin(app_id: impl Into<String>, app_name: impl Into<String>) -> Self {
        let id = app_id.into();
        let name = app_name.into();
        let (config_dir, data_dir, cache_dir, runtime_socket_path) = resolve_os_dirs(&id);
        Self {
            app_id: id,
            app_name: name,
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
        }
    }

    /// Standard XDG profile for a standalone single-plugin build (`rschan`).
    pub fn standalone(app_id: impl Into<String>, app_name: impl Into<String>) -> Self {
        let id = app_id.into();
        let name = app_name.into();
        let (config_dir, data_dir, cache_dir, runtime_socket_path) = resolve_os_dirs(&id);
        Self {
            app_id: id,
            app_name: name,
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
            runtime_socket_path: root.join("run").join(&id).join("ipc.sock"),
            app_id: id,
            app_name: app_name.into(),
            is_standalone,
            is_sandboxed: true,
            ipc_enabled: false,
        }
    }

    /// Overrides the profile's config, data, cache, and single-instance IPC socket directories
    /// to live inside `root_dir` (`--profile-dir <DIR>`).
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
        self.runtime_socket_path = root.join("run").join(&self.app_id).join("ipc.sock");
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

    /// Applies any persisted user profile path overrides from [`bough_core::ShellSettings`].
    pub fn apply_shell_path_overrides(&mut self, settings: &bough_core::ShellSettings) {
        self.config_dir = settings
            .custom_config_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| self.default_config_dir.clone());
        self.data_dir = settings
            .custom_data_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| self.default_data_dir.clone());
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

    pub fn session_file_path(&self) -> PathBuf {
        self.custom_session_file
            .clone()
            .unwrap_or_else(|| self.default_session_file_path())
    }

    pub fn plugin_context(&self, plugin_id: &str) -> PluginContext {
        self.build_plugin_context(plugin_id, bough_core::ThemePreset::Dark.colors())
    }

    pub fn plugin_context_for(
        &self,
        plugin_id: &str,
        shell_settings: &bough_core::ShellSettings,
    ) -> PluginContext {
        self.build_plugin_context(plugin_id, shell_settings.resolve_plugin_theme(plugin_id))
    }

    /// Loads `shell.json` (including relocated custom config/data directory overrides) and resolves
    /// `plugin_id`'s effective [`bough_core::ShellSettings`] / [`bough_core::PluginThemeOverride`] palette.
    pub fn load_resolved_plugin_context(&self, plugin_id: &str) -> PluginContext {
        let settings = crate::settings_controller::SettingsController::load(self.clone());
        settings.profile().plugin_context_for(plugin_id, &settings)
    }

    fn build_plugin_context(
        &self,
        plugin_id: &str,
        effective_theme: bough_core::CustomColors,
    ) -> PluginContext {
        PluginContext {
            plugin_id: plugin_id.to_string(),
            app_id: self.app_id.clone(),
            is_standalone: self.is_standalone,
            is_sandboxed: self.is_sandboxed,
            config_file: self
                .config_dir
                .join("plugins")
                .join(format!("{plugin_id}.json")),
            plugin_config_dir: self.config_dir.join("plugins").join(plugin_id),
            plugin_data_dir: self.data_dir.join("plugins").join(plugin_id),
            plugin_cache_dir: self.cache_dir.join("plugins").join(plugin_id),
            effective_theme,
        }
    }
}

/// Isolated directory and launch metadata supplied by [`crate::shell::BrowserShell`] to each [`crate::plugin::ViewPlugin`].
#[derive(Debug, Clone)]
pub struct PluginContext {
    pub plugin_id: String,
    pub app_id: String,
    pub is_standalone: bool,
    pub is_sandboxed: bool,
    pub config_file: PathBuf,
    pub plugin_config_dir: PathBuf,
    pub plugin_data_dir: PathBuf,
    pub plugin_cache_dir: PathBuf,
    pub effective_theme: bough_core::CustomColors,
}

impl PluginContext {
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

fn resolve_os_dirs(app_id: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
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
    let runtime_dir = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
    let socket_path = runtime_dir.join(app_id).join("ipc.sock");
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

/// Persists `content` to `path` off the GUI thread via a FIFO background writer thread in
/// production (`!is_sandboxed`), or synchronously inside `ShellProfile::sandboxed` test profiles
/// so unit tests observe deterministic immediate filesystem state.
pub fn persist_file_nonblocking(path: PathBuf, content: String, is_sandboxed: bool) {
    if is_sandboxed {
        write_file_sync(&path, &content);
        return;
    }
    static BG_WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<(PathBuf, String)>> =
        std::sync::OnceLock::new();
    let tx = BG_WRITER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(PathBuf, String)>();
        let _ = std::thread::Builder::new()
            .name("bough-bg-writer".to_string())
            .spawn(move || {
                while let Ok((p, c)) = rx.recv() {
                    write_file_sync(&p, &c);
                }
            });
        tx
    });
    if tx.send((path.clone(), content.clone())).is_err() {
        write_file_sync(&path, &content);
    }
}

/// Opens `url` in an external web browser. When `explicit_browser_cmd` is set (e.g. `"firefox"`
/// or `"firefox --new-tab %u"`), invokes that binary directly rather than the OS default URL
/// handler, preventing recursive launch loops if Bough itself is registered as the OS handler.
pub fn launch_external_url(url: &str, explicit_browser_cmd: Option<&str>) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }

    if let Some(cmd_raw) = explicit_browser_cmd.map(str::trim).filter(|s| !s.is_empty()) {
        let parts: Vec<&str> = cmd_raw.split_whitespace().collect();
        if let Some((program, rest)) = parts.split_first() {
            let mut command = std::process::Command::new(program);
            let mut replaced_placeholder = false;
            for &arg in rest {
                if arg == "%u" || arg == "%U" {
                    command.arg(trimmed);
                    replaced_placeholder = true;
                } else {
                    command.arg(arg);
                }
            }
            if !replaced_placeholder {
                command.arg(trimmed);
            }
            command
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            return command.spawn().is_ok();
        }
    }

    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(trimmed);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(trimmed);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", trimmed]);
        c
    };

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn().is_ok()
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

fn existing_ancestor_dir(path: &Path) -> Option<PathBuf> {
    for anc in path.ancestors() {
        if !anc.as_os_str().is_empty() && anc.is_dir() {
            return Some(anc.to_path_buf());
        }
    }
    dirs::home_dir()
}

/// Opens a native desktop file-save dialog via `rfd`.
pub async fn pick_save_file(
    title: impl Into<String>,
    default_path: PathBuf,
    filter_name: &'static str,
    extensions: &'static [&'static str],
) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title.into());
    if !extensions.is_empty() {
        dialog = dialog.add_filter(filter_name, extensions);
    }
    if let Some(dir) = default_path.parent().and_then(existing_ancestor_dir) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(fname) = default_path.file_name().and_then(|s| s.to_str())
        && !fname.is_empty()
    {
        dialog = dialog.set_file_name(fname);
    }
    dialog.save_file().await.map(|h| h.path().to_path_buf())
}

/// Opens a native desktop file-open dialog via `rfd`.
pub async fn pick_open_file(
    title: impl Into<String>,
    start_path: Option<PathBuf>,
    filter_name: &'static str,
    extensions: &'static [&'static str],
) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title.into());
    if !extensions.is_empty() {
        dialog = dialog.add_filter(filter_name, extensions);
    }
    if let Some(ref sp) = start_path {
        let candidate = if sp.is_dir() {
            existing_ancestor_dir(sp)
        } else {
            sp.parent().and_then(existing_ancestor_dir)
        };
        if let Some(dir) = candidate {
            dialog = dialog.set_directory(dir);
        }
    } else if let Some(home) = dirs::home_dir() {
        dialog = dialog.set_directory(home);
    }
    dialog.pick_file().await.map(|h| h.path().to_path_buf())
}

/// Opens a native desktop folder-picker dialog via `rfd`.
pub async fn pick_directory(title: impl Into<String>, start_dir: PathBuf) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title.into());
    if let Some(dir) = existing_ancestor_dir(&start_dir) {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder().await.map(|h| h.path().to_path_buf())
}

/// Opens a native desktop file-save dialog for exporting a JSON [`bough_core::SettingsBundle`].
pub async fn pick_save_settings_file(default_path: PathBuf) -> Option<PathBuf> {
    pick_save_file(
        "Export Settings Bundle",
        default_path,
        "JSON Files",
        &["json"],
    )
    .await
}

/// Opens a native desktop file-open dialog for importing a JSON [`bough_core::SettingsBundle`].
pub async fn pick_open_settings_file(default_path: PathBuf) -> Option<PathBuf> {
    pick_open_file(
        "Import Settings Bundle",
        Some(default_path),
        "JSON Files",
        &["json"],
    )
    .await
}
