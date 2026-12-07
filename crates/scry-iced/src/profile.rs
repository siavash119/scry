use std::path::{Path, PathBuf};

pub use scry_runtime::{
    DEFAULT_TOOLKIT_ID, PluginContext, ShellProfile, launch_external_url, open_local_folder,
    persist_file_nonblocking, user_home_dir,
};

fn existing_ancestor_dir(path: &Path) -> Option<PathBuf> {
    for anc in path.ancestors() {
        if !anc.as_os_str().is_empty() && anc.is_dir() {
            return Some(anc.to_path_buf());
        }
    }
    user_home_dir()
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
    } else if let Some(home) = user_home_dir() {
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

/// Opens a native desktop file-save dialog for exporting a JSON [`scry_core::SettingsBundle`].
pub async fn pick_save_settings_file(default_path: PathBuf) -> Option<PathBuf> {
    pick_save_file(
        "Export Settings Bundle",
        default_path,
        "JSON Files",
        &["json"],
    )
    .await
}

/// Opens a native desktop file-open dialog for importing a JSON [`scry_core::SettingsBundle`].
pub async fn pick_open_settings_file(default_path: PathBuf) -> Option<PathBuf> {
    pick_open_file(
        "Import Settings Bundle",
        Some(default_path),
        "JSON Files",
        &["json"],
    )
    .await
}

/// Opens a native desktop file-open dialog for importing cookie files (`cookies.txt`, JSON, cURL, or SQLite).
pub async fn pick_open_cookie_import_file(start_dir: PathBuf) -> Option<PathBuf> {
    pick_open_file(
        "Import Cookies",
        Some(start_dir),
        "Cookie & Browser Files",
        &["txt", "json", "curl", "sqlite", "sqlite3", "db"],
    )
    .await
}

/// Builds an [`rfd::AsyncFileDialog`] from a toolkit-free [`scry_runtime::FileDialogSpec`],
/// applying an ASCII `app_name`-prefixed title (for Sway / tiling WM rules) and an optional
/// parent window handle (for Wayland `xdg_foreign` / X11 / Windows / macOS modal transience).
pub fn build_async_file_dialog(
    spec: &scry_runtime::FileDialogSpec,
    app_name: &str,
    parent: Option<&dyn iced::window::Window>,
) -> rfd::AsyncFileDialog {
    use scry_runtime::FileDialogKind;
    let title = spec.formatted_window_title(app_name);
    let mut dialog = rfd::AsyncFileDialog::new().set_title(title);
    if let Some(win) = parent {
        dialog = dialog.set_parent(win);
    }
    match &spec.kind {
        FileDialogKind::PickDirectory => {
            if let Some(ref sp) = spec.initial_path
                && let Some(dir) = existing_ancestor_dir(sp)
            {
                dialog = dialog.set_directory(dir);
            } else if let Some(home) = user_home_dir() {
                dialog = dialog.set_directory(home);
            }
        }
        FileDialogKind::PickFile {
            filter_name,
            extensions,
        } => {
            let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
            if !ext_refs.is_empty() {
                dialog = dialog.add_filter(filter_name, &ext_refs);
            }
            if let Some(ref sp) = spec.initial_path {
                let candidate = if sp.is_dir() {
                    existing_ancestor_dir(sp)
                } else {
                    sp.parent().and_then(existing_ancestor_dir)
                };
                if let Some(dir) = candidate {
                    dialog = dialog.set_directory(dir);
                }
            } else if let Some(home) = user_home_dir() {
                dialog = dialog.set_directory(home);
            }
        }
        FileDialogKind::PickSaveFile {
            filter_name,
            extensions,
        } => {
            let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
            if !ext_refs.is_empty() {
                dialog = dialog.add_filter(filter_name, &ext_refs);
            }
            if let Some(ref sp) = spec.initial_path {
                if let Some(dir) = sp.parent().and_then(existing_ancestor_dir) {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(fname) = sp.file_name().and_then(|s| s.to_str())
                    && !fname.is_empty()
                {
                    dialog = dialog.set_file_name(fname);
                }
            } else if let Some(home) = user_home_dir() {
                dialog = dialog.set_directory(home);
            }
        }
    }
    dialog
}

/// Runs a pre-built [`rfd::AsyncFileDialog`] according to [`scry_runtime::FileDialogKind`].
pub async fn run_async_file_dialog(
    dialog: rfd::AsyncFileDialog,
    kind: scry_runtime::FileDialogKind,
) -> Option<PathBuf> {
    use scry_runtime::FileDialogKind;
    match kind {
        FileDialogKind::PickDirectory => dialog.pick_folder().await.map(|h| h.path().to_path_buf()),
        FileDialogKind::PickFile { .. } => dialog.pick_file().await.map(|h| h.path().to_path_buf()),
        FileDialogKind::PickSaveFile { .. } => {
            dialog.save_file().await.map(|h| h.path().to_path_buf())
        }
    }
}

/// Builds an [`iced::Task`] that opens a native file dialog with `app_name`-prefixed title and,
/// when `parent_window` is `Some`, attaches it as a transient child via `iced::window::run`.
pub fn os_file_dialog_task<M: Send + 'static>(
    spec: scry_runtime::FileDialogSpec,
    app_name: String,
    parent_window: Option<iced::window::Id>,
    map_result: impl FnOnce(Option<PathBuf>) -> M + Send + 'static,
) -> iced::Task<M> {
    let kind = spec.kind.clone();
    let map_result = std::sync::Arc::new(std::sync::Mutex::new(Some(map_result)));
    let finish = move |picked: Option<PathBuf>| -> Option<M> {
        map_result
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
            .map(|cb| cb(picked))
    };
    if let Some(wid) = parent_window {
        iced::window::run(wid, move |window| {
            build_async_file_dialog(&spec, &app_name, Some(window))
        })
        .then(move |dialog| {
            let kind = kind.clone();
            let finish = finish.clone();
            iced::Task::perform(run_async_file_dialog(dialog, kind), move |picked| {
                finish(picked)
            })
            .then(|opt| opt.map(iced::Task::done).unwrap_or_else(iced::Task::none))
        })
    } else {
        let dialog = build_async_file_dialog(&spec, &app_name, None);
        iced::Task::perform(run_async_file_dialog(dialog, kind), move |picked| {
            finish(picked)
        })
        .then(|opt| opt.map(iced::Task::done).unwrap_or_else(iced::Task::none))
    }
}

/// Executes a toolkit-free [`scry_runtime::FileDialogSpec`] via `rfd::AsyncFileDialog`.
pub async fn execute_file_dialog_spec(spec: scry_runtime::FileDialogSpec) -> Option<PathBuf> {
    let dialog = build_async_file_dialog(&spec, "", None);
    run_async_file_dialog(dialog, spec.kind).await
}
