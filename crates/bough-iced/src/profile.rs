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
        Self {
            url_placeholder: if is_standalone {
                "Board, thread, or URL...".to_string()
            } else {
                "Enter URL or route...".to_string()
            },
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
            runtime_socket_path: root.join(format!("{id}.sock")),
            app_id: id,
            app_name: app_name.into(),
            is_standalone,
            is_sandboxed: true,
            ipc_enabled: false,
        }
    }

    pub fn with_url_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.url_placeholder = placeholder.into();
        self
    }

    pub fn with_ipc_enabled(mut self, enabled: bool) -> Self {
        self.ipc_enabled = enabled;
        self
    }

    pub fn shell_settings_path(&self) -> PathBuf {
        self.config_dir.join("shell.json")
    }

    pub fn default_settings_backup_path(&self) -> PathBuf {
        self.config_dir
            .join(format!("{}-settings-backup.json", self.app_id))
    }

    pub fn session_file_path(&self) -> PathBuf {
        self.data_dir.join("tab_tree_session.json")
    }

    pub fn plugin_context(&self, plugin_id: &str) -> PluginContext {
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
    let socket_path = runtime_dir.join(format!("{app_id}.sock"));
    (config_dir, data_dir, cache_dir, socket_path)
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

/// Opens a native desktop file-save dialog for exporting a JSON [`bough_core::SettingsBundle`].
pub async fn pick_save_settings_file(default_path: PathBuf) -> Option<PathBuf> {
    tokio::task::spawn_blocking(move || pick_json_file_blocking(&default_path, true))
        .await
        .ok()
        .flatten()
}

/// Opens a native desktop file-open dialog for importing a JSON [`bough_core::SettingsBundle`].
pub async fn pick_open_settings_file(default_path: PathBuf) -> Option<PathBuf> {
    tokio::task::spawn_blocking(move || pick_json_file_blocking(&default_path, false))
        .await
        .ok()
        .flatten()
}

fn pick_json_file_blocking(default_path: &Path, save: bool) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let default_str = default_path.to_string_lossy().to_string();
        let mut zenity = std::process::Command::new("zenity");
        zenity.arg("--file-selection");
        if save {
            zenity
                .arg("--save")
                .arg("--confirm-overwrite")
                .arg("--title=Export Settings Bundle");
        } else {
            zenity.arg("--title=Import Settings Bundle");
        }
        zenity
            .arg(format!("--filename={default_str}"))
            .arg("--file-filter=JSON files (*.json) | *.json");
        if let Ok(out) = zenity.output()
            && out.status.success()
        {
            let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !chosen.is_empty() {
                return Some(PathBuf::from(chosen));
            }
        }

        let start_dir = default_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy()
            .to_string();
        let kdialog_mode = if save {
            "--getsavefilename"
        } else {
            "--getopenfilename"
        };
        if let Ok(out) = std::process::Command::new("kdialog")
            .args([kdialog_mode, &start_dir, "*.json"])
            .output()
            && out.status.success()
        {
            let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !chosen.is_empty() {
                return Some(PathBuf::from(chosen));
            }
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        let script = if save {
            "POSIX path of (choose file name with prompt \"Export Settings Bundle\" default name \"settings-backup.json\")"
        } else {
            "POSIX path of (choose file with prompt \"Import Settings Bundle\" of type {\"json\"})"
        };
        let _ = default_path;
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", script])
            .output()
            && out.status.success()
        {
            let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !chosen.is_empty() {
                return Some(PathBuf::from(chosen));
            }
        }
        None
    }

    #[cfg(target_os = "windows")]
    {
        let dialog_class = if save {
            "System.Windows.Forms.SaveFileDialog"
        } else {
            "System.Windows.Forms.OpenFileDialog"
        };
        let _ = default_path;
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object {dialog_class}; $f.Filter = 'JSON Files (*.json)|*.json|All Files (*.*)|*.*'; if ($f.ShowDialog() -eq 'OK') {{ Write-Output $f.FileName }}"
        );
        if let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .output()
            && out.status.success()
        {
            let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !chosen.is_empty() {
                return Some(PathBuf::from(chosen));
            }
        }
        None
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (default_path, save);
        None
    }
}
