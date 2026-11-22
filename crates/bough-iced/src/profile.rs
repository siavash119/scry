use std::path::{Path, PathBuf};

pub use bough_runtime::{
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

/// Executes a toolkit-free [`bough_runtime::FileDialogSpec`] via `rfd::AsyncFileDialog`.
pub async fn execute_file_dialog_spec(spec: bough_runtime::FileDialogSpec) -> Option<PathBuf> {
    use bough_runtime::FileDialogKind;
    let mut dialog = rfd::AsyncFileDialog::new().set_title(spec.title);
    match spec.kind {
        FileDialogKind::PickDirectory => {
            if let Some(ref sp) = spec.initial_path
                && let Some(dir) = existing_ancestor_dir(sp)
            {
                dialog = dialog.set_directory(dir);
            } else if let Some(home) = user_home_dir() {
                dialog = dialog.set_directory(home);
            }
            dialog.pick_folder().await.map(|h| h.path().to_path_buf())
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
            dialog.pick_file().await.map(|h| h.path().to_path_buf())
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
            dialog.save_file().await.map(|h| h.path().to_path_buf())
        }
    }
}
