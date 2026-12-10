//! Toolkit-independent state & actions for the unified cross-plugin Archive Explorer (`scry://archive`).

use std::path::PathBuf;

use crate::ClipboardPayload;
use crate::agent_bridge::{
    AgentArchiveEntry, AgentArchiveListOptions, AgentSearchHit, AgentSearchOptions,
    AgentSearchScope, ArchiveExportFormat,
};
use crate::profile::open_local_folder;
use crate::route::PluginRoute;
use crate::router::RuntimeRouter;
use crate::settings_controller::{SettingsPickerKind, SettingsPluginHost};
use crate::shell_core::{HostEffects, ShellCore, ShellFocusRequest};
use crate::workspace::RuntimeWindowId;
use scry_core::NavAction;

/// Pending two-step deletion confirmation target inside `scry://archive`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingArchiveDelete {
    pub plugin_id: String,
    pub site: String,
    pub container: String,
    pub thread_id: String,
    pub title: String,
}

/// Interactive actions emitted by both `scry-iced` and `scry-egui` `scry://archive` views.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveExplorerAction {
    Refresh,
    SetPluginFilter(Option<String>),
    SetQuery(String),
    ToggleFullMediaOnly,
    ToggleSearchBodies,
    OpenEntry {
        url: String,
        background: bool,
    },
    ExportEntry {
        url: String,
        title: String,
        format: ArchiveExportFormat,
    },
    OpenFolder(PathBuf),
    RequestDelete {
        plugin_id: String,
        site: String,
        container: String,
        thread_id: String,
        title: String,
    },
    ConfirmDelete,
    CancelDelete,
    RescanPlugin {
        plugin_id: String,
        clean_rebuild: bool,
    },
}

/// Persistent in-memory state of the unified `scry://archive` tab owned by [`ShellCore`].
#[derive(Debug, Clone, Default)]
pub struct ArchiveExplorerState {
    pub plugin_filter: Option<String>,
    pub query: String,
    pub full_media_only: bool,
    pub search_bodies: bool,
    pub entries: Vec<AgentArchiveEntry>,
    pub body_hits: Vec<AgentSearchHit>,
    pub focused_idx: usize,
    pub available_plugins: Vec<(String, String, bool)>,
    pub pending_delete: Option<PendingArchiveDelete>,
    pub status_message: Option<String>,
    pub loaded_once: bool,
    pub is_loading: bool,
    pub request_gen: u64,
}

/// Canonical scope pill label shared by `scry-iced` and `scry-egui` `scry://archive` cards.
pub fn format_archive_entry_scope(entry: &AgentArchiveEntry) -> String {
    let site = entry.site.trim();
    let container = entry.container.trim();
    let base = if site.is_empty() || site.eq_ignore_ascii_case(&entry.plugin_id) {
        entry.plugin_id.as_str()
    } else {
        site
    };
    if container.is_empty() {
        base.to_string()
    } else {
        format!("{base} / {container}")
    }
}

/// Canonical metadata line shared by `scry-iced` and `scry-egui` `scry://archive` cards.
pub fn format_archive_entry_metadata(entry: &AgentArchiveEntry) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(ref author) = entry.author {
        let trimmed = author.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_string());
        }
    }
    let reply_word = if entry.replies_count == 1 {
        "reply"
    } else {
        "replies"
    };
    parts.push(format!("{} {reply_word}", entry.replies_count));
    if !entry.thread_id.trim().is_empty() {
        parts.push(format!("#{}", entry.thread_id.trim()));
    }
    parts.join("  •  ")
}

fn sanitize_archive_export_stem(title: &str, url: &str) -> String {
    let raw = if title.trim().is_empty() {
        url.trim()
    } else {
        title.trim()
    };
    let mut out = String::new();
    let mut last_sep = false;
    for ch in raw.chars() {
        if out.len() >= 64 {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_sep = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace() || ch == '/')
            && !out.is_empty()
            && !last_sep
        {
            out.push('_');
            last_sep = true;
        }
    }
    let trimmed = out.trim_matches(|c| c == '_' || c == '-').to_string();
    if trimmed.is_empty() {
        "archive_export".to_string()
    } else {
        trimmed
    }
}

impl ArchiveExplorerState {
    pub fn is_body_search_active(&self) -> bool {
        self.search_bodies && !self.query.trim().is_empty()
    }

    pub fn active_rescan_plugin(&self) -> Option<&str> {
        if let Some(ref pid) = self.plugin_filter {
            self.available_plugins
                .iter()
                .find(|(id, _, can)| id == pid && *can)
                .map(|(id, _, _)| id.as_str())
        } else {
            self.available_plugins
                .iter()
                .find(|(_, _, can)| *can)
                .map(|(id, _, _)| id.as_str())
        }
    }
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    /// Opens or focuses the unified `scry://archive` system tab and refreshes its listing.
    pub(super) fn open_archive_tab_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        plugin_filter: Option<String>,
    ) -> HostEffects {
        if let Some(ref plug) = plugin_filter {
            let clean = plug.trim().to_ascii_lowercase();
            self.archive_explorer.plugin_filter =
                (!clean.is_empty() && clean != "all").then_some(clean);
        }
        let route = PluginRoute::archive(self.archive_explorer.plugin_filter.as_deref());
        let wid = window_id
            .or_else(|| self.workspace.focused_id())
            .or_else(|| self.workspace.window_ids().first().copied());
        let Some(wid) = wid else {
            return HostEffects::none();
        };
        let active_id = self
            .workspace
            .window(wid)
            .and_then(|w| w.tab_tree().active_tab_id);
        let ws_fx = self.exec_nav_in_window(
            wid,
            active_id,
            NavAction::FocusOrOpen {
                route,
                title: "Archives".to_string(),
                focus: true,
            },
        );
        let mut fx = self.commit_workspace_effects(ws_fx);
        fx.merge(self.spawn_archive_explorer_refresh());
        fx
    }

    /// Spawns a non-blocking off-thread refresh of `ArchiveExplorerState` via `HostEffects::shell_tasks`,
    /// guarded by a monotonic `request_gen` counter so stale results from rapid typing are dropped
    /// while keeping previous rows visible to prevent flicker.
    pub(super) fn spawn_archive_explorer_refresh(&mut self) -> HostEffects {
        let profile = self.settings.profile().clone();
        let shell_settings = (*self.settings).clone();
        self.archive_explorer.available_plugins = self
            .router
            .as_ref()
            .archive_explorer_plugins(&profile, &shell_settings);
        self.archive_explorer.request_gen = self.archive_explorer.request_gen.wrapping_add(1);
        let request_gen = self.archive_explorer.request_gen;
        self.archive_explorer.is_loading = true;

        let mut fx = HostEffects::none();
        if self.archive_explorer.is_body_search_active() {
            let search_opts = AgentSearchOptions {
                query: self.archive_explorer.query.trim().to_string(),
                scope: AgentSearchScope::Archive,
                plugin: self.archive_explorer.plugin_filter.clone(),
                target: None,
                limit: 200,
            };
            let fut = self.router.as_ref().spawn_search_archives_task(
                &profile,
                &shell_settings,
                search_opts,
            );
            fx.shell_tasks.push(Box::pin(async move {
                crate::shell_core::ShellAction::ArchiveExplorerBodySearchLoaded {
                    request_gen,
                    result: fut.await,
                }
            }));
            return fx;
        }

        self.archive_explorer.body_hits.clear();
        let query = self.archive_explorer.query.trim();
        let opts = AgentArchiveListOptions {
            plugin: self.archive_explorer.plugin_filter.clone(),
            query: (!query.is_empty()).then(|| query.to_string()),
            full_media_only: self.archive_explorer.full_media_only,
            limit: 500,
            offset: 0,
        };
        let fut = self
            .router
            .as_ref()
            .spawn_list_archives_task(&profile, &shell_settings, opts);
        fx.shell_tasks.push(Box::pin(async move {
            crate::shell_core::ShellAction::ArchiveExplorerLoaded {
                request_gen,
                result: fut.await,
            }
        }));
        fx
    }

    /// Applies an off-thread `ArchiveExplorerLoaded` completion if its generation is still current.
    pub(super) fn handle_archive_explorer_loaded(
        &mut self,
        request_gen: u64,
        result: Result<Vec<AgentArchiveEntry>, String>,
    ) -> HostEffects {
        if request_gen != self.archive_explorer.request_gen {
            return HostEffects::none();
        }
        self.archive_explorer.is_loading = false;
        match result {
            Ok(entries) => {
                self.archive_explorer.entries = entries;
                if self.archive_explorer.entries.is_empty() {
                    self.archive_explorer.focused_idx = 0;
                } else {
                    self.archive_explorer.focused_idx = self
                        .archive_explorer
                        .focused_idx
                        .min(self.archive_explorer.entries.len() - 1);
                }
                self.archive_explorer.loaded_once = true;
            }
            Err(err) => {
                self.archive_explorer.status_message = Some(err);
                self.archive_explorer.loaded_once = true;
            }
        }
        HostEffects::none()
    }

    /// Applies an off-thread `ArchiveExplorerBodySearchLoaded` completion if its generation is still current.
    pub(super) fn handle_archive_explorer_body_search_loaded(
        &mut self,
        request_gen: u64,
        result: Result<Vec<AgentSearchHit>, String>,
    ) -> HostEffects {
        if request_gen != self.archive_explorer.request_gen {
            return HostEffects::none();
        }
        self.archive_explorer.is_loading = false;
        match result {
            Ok(mut hits) => {
                if self.archive_explorer.full_media_only {
                    hits.retain(|h| h.is_full_media_archived);
                }
                self.archive_explorer.body_hits = hits;
                self.archive_explorer.focused_idx = if self.archive_explorer.body_hits.is_empty() {
                    0
                } else {
                    self.archive_explorer
                        .focused_idx
                        .min(self.archive_explorer.body_hits.len().saturating_sub(1))
                };
                self.archive_explorer.loaded_once = true;
            }
            Err(err) => {
                self.archive_explorer.status_message = Some(err);
                self.archive_explorer.loaded_once = true;
            }
        }
        HostEffects::none()
    }

    /// Starts the off-thread export task once the destination path has been picked (or resolved in sandbox mode).
    pub(super) fn handle_archive_export_picked(
        &mut self,
        url: String,
        format: ArchiveExportFormat,
        path: Option<PathBuf>,
    ) -> HostEffects {
        let Some(dest_path) = path else {
            return HostEffects::none();
        };
        let profile = self.settings.profile().clone();
        let shell_settings = (*self.settings).clone();
        self.archive_explorer.status_message = Some(format!("Exporting {}…", format.label()));
        let fut = self.router.as_ref().spawn_export_archive_task(
            &profile,
            &shell_settings,
            url,
            format,
            dest_path,
        );
        let mut fx = HostEffects::none();
        fx.shell_tasks.push(Box::pin(async move {
            crate::shell_core::ShellAction::ArchiveExportCompleted { result: fut.await }
        }));
        fx
    }

    /// Records the completion status of an off-thread archive export.
    pub(super) fn handle_archive_export_completed(
        &mut self,
        result: Result<PathBuf, String>,
    ) -> HostEffects {
        match result {
            Ok(path) => {
                self.archive_explorer.status_message =
                    Some(format!("Exported to {}", path.display()));
            }
            Err(err) => {
                self.archive_explorer.status_message = Some(format!("Export failed: {err}"));
            }
        }
        HostEffects::none()
    }

    pub(super) fn handle_archive_explorer_deleted(
        &mut self,
        result: Result<(), String>,
    ) -> HostEffects {
        match result {
            Ok(()) => {
                self.archive_explorer.status_message =
                    Some("Deleted archived entry".to_string());
                self.spawn_archive_explorer_refresh()
            }
            Err(err) => {
                self.archive_explorer.status_message = Some(format!("Delete failed: {err}"));
                HostEffects::none()
            }
        }
    }

    pub(super) fn handle_archive_explorer_rescanned(
        &mut self,
        result: Result<String, String>,
    ) -> HostEffects {
        match result {
            Ok(summary) => {
                self.archive_explorer.status_message = Some(summary);
                self.spawn_archive_explorer_refresh()
            }
            Err(err) => {
                self.archive_explorer.status_message =
                    Some(format!("Archive rescan failed: {err}"));
                HostEffects::none()
            }
        }
    }

    /// Synchronously refreshes the `ArchiveExplorerState` entries from all enabled plugins'
    /// local SQLite/disk archives via `RuntimeRouter::agent_list_archives`.
    pub fn refresh_archive_explorer_entries(&mut self) {
        let profile = self.settings.profile().clone();
        let shell_settings = (*self.settings).clone();
        self.archive_explorer.available_plugins = self
            .router
            .as_ref()
            .archive_explorer_plugins(&profile, &shell_settings);
        let query = self.archive_explorer.query.trim();
        let opts = AgentArchiveListOptions {
            plugin: self.archive_explorer.plugin_filter.clone(),
            query: (!query.is_empty()).then(|| query.to_string()),
            full_media_only: self.archive_explorer.full_media_only,
            limit: 500,
            offset: 0,
        };
        match self
            .router
            .as_ref()
            .agent_list_archives(&profile, &shell_settings, &opts)
        {
            Ok(entries) => {
                self.archive_explorer.entries = entries;
                if self.archive_explorer.entries.is_empty() {
                    self.archive_explorer.focused_idx = 0;
                } else {
                    self.archive_explorer.focused_idx = self
                        .archive_explorer
                        .focused_idx
                        .min(self.archive_explorer.entries.len() - 1);
                }
                self.archive_explorer.loaded_once = true;
            }
            Err(err) => {
                self.archive_explorer.status_message = Some(err);
                self.archive_explorer.loaded_once = true;
            }
        }
    }

    /// Handles `SharedKeybind` stream actions (`j`/`k`/`g`/`G`/`Enter`/`o`/`Alt+o`/`D`/`r`)
    /// with an optional Vim-style `CountPrefix` when the active tab is `scry://archive`.
    pub(super) fn handle_archive_explorer_stream_action_with_count(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        action_id: &str,
        count: Option<u32>,
    ) -> HostEffects {
        use scry_core::SharedStreamAction;
        let Some(action) = SharedStreamAction::from_action_id(action_id) else {
            return HostEffects::none();
        };
        let body_active = self.archive_explorer.is_body_search_active();
        let len = if body_active {
            self.archive_explorer.body_hits.len()
        } else {
            self.archive_explorer.entries.len()
        };
        let repeats = count.unwrap_or(1).max(1) as usize;
        match action {
            SharedStreamAction::Next | SharedStreamAction::ScrollDown => {
                if len > 0 {
                    self.archive_explorer.focused_idx =
                        self.archive_explorer.focused_idx.saturating_add(repeats).min(len - 1);
                }
                HostEffects::none()
            }
            SharedStreamAction::Prev | SharedStreamAction::ScrollUp => {
                self.archive_explorer.focused_idx =
                    self.archive_explorer.focused_idx.saturating_sub(repeats);
                HostEffects::none()
            }
            SharedStreamAction::PageDown => {
                if len > 0 {
                    self.archive_explorer.focused_idx = self
                        .archive_explorer
                        .focused_idx
                        .saturating_add(repeats.saturating_mul(5))
                        .min(len - 1);
                }
                HostEffects::none()
            }
            SharedStreamAction::PageUp => {
                self.archive_explorer.focused_idx = self
                    .archive_explorer
                    .focused_idx
                    .saturating_sub(repeats.saturating_mul(5));
                HostEffects::none()
            }
            SharedStreamAction::Top | SharedStreamAction::Bottom if count.is_some() => {
                if len > 0 {
                    self.archive_explorer.focused_idx =
                        repeats.saturating_sub(1).min(len - 1);
                }
                HostEffects::none()
            }
            SharedStreamAction::Top => {
                self.archive_explorer.focused_idx = 0;
                HostEffects::none()
            }
            SharedStreamAction::Bottom => {
                if len > 0 {
                    self.archive_explorer.focused_idx = len - 1;
                }
                HostEffects::none()
            }
            SharedStreamAction::FocusFilter => {
                let mut fx = HostEffects::none();
                fx.focus_requests.push(ShellFocusRequest::ArchiveSearchInput);
                fx
            }
            SharedStreamAction::ToggleMediaOnly => self.handle_archive_explorer_action(
                window_id,
                ArchiveExplorerAction::ToggleFullMediaOnly,
            ),
            SharedStreamAction::OpenFileExplorer => {
                if !body_active
                    && let Some(entry) = self
                        .archive_explorer
                        .entries
                        .get(self.archive_explorer.focused_idx)
                        .cloned()
                    && let Some(path) = entry.folder_path
                {
                    self.handle_archive_explorer_action(
                        window_id,
                        ArchiveExplorerAction::OpenFolder(path),
                    )
                } else {
                    HostEffects::none()
                }
            }
            SharedStreamAction::CopyUrl => {
                let target_url = if body_active {
                    self.archive_explorer
                        .body_hits
                        .get(self.archive_explorer.focused_idx)
                        .map(|h| h.url.clone())
                } else {
                    self.archive_explorer
                        .entries
                        .get(self.archive_explorer.focused_idx)
                        .map(|e| e.url.clone())
                };
                if let Some(url) = target_url {
                    let mut fx = HostEffects::none();
                    fx.clipboard_writes.push(ClipboardPayload::Text(url));
                    self.archive_explorer.status_message = Some("Copied URL to clipboard".to_string());
                    fx
                } else {
                    HostEffects::none()
                }
            }
            SharedStreamAction::OpenInBrowser => {
                let target_url = if body_active {
                    self.archive_explorer
                        .body_hits
                        .get(self.archive_explorer.focused_idx)
                        .map(|h| h.url.clone())
                } else {
                    self.archive_explorer
                        .entries
                        .get(self.archive_explorer.focused_idx)
                        .map(|e| e.url.clone())
                };
                if let Some(url) = target_url
                    && !self.settings.profile().is_sandboxed
                {
                    let _ = crate::launch_external_url(
                        &url,
                        self.settings.shell_settings().fallback_browser_command.as_deref(),
                    );
                }
                HostEffects::none()
            }
            SharedStreamAction::Activate
            | SharedStreamAction::OpenBackground
            | SharedStreamAction::OpenPrivate
            | SharedStreamAction::OpenPrivateBackground => {
                if action == SharedStreamAction::Activate
                    && self.archive_explorer.pending_delete.is_some()
                {
                    return self.handle_archive_explorer_action(
                        window_id,
                        ArchiveExplorerAction::ConfirmDelete,
                    );
                }
                let target_url = if body_active {
                    self.archive_explorer
                        .body_hits
                        .get(self.archive_explorer.focused_idx)
                        .map(|h| h.url.clone())
                } else {
                    self.archive_explorer
                        .entries
                        .get(self.archive_explorer.focused_idx)
                        .map(|e| e.url.clone())
                };
                if let Some(url) = target_url {
                    match action {
                        SharedStreamAction::OpenPrivate
                        | SharedStreamAction::OpenPrivateBackground => {
                            let bg = action == SharedStreamAction::OpenPrivateBackground;
                            let mut fx = HostEffects::none();
                            let mut ws_fx = scry_core::WorkspaceEffects::default();
                            let target_wid = window_id
                                .or_else(|| self.workspace.focused_id())
                                .or_else(|| self.workspace.window_ids().first().copied());
                            let Some(wid) = target_wid else {
                                return fx;
                            };
                            let active_id = self
                                .workspace
                                .window(wid)
                                .and_then(|w| w.tab_tree().active_tab_id);
                            if let Some(parsed_nav) =
                                self.resolve_url_to_nav(&url, None, true, false, &mut fx)
                            {
                                let nav = Self::with_nav_focus(parsed_nav, !bg);
                                ws_fx.merge(self.exec_nav_in_window(wid, active_id, nav));
                            }
                            fx.merge(self.commit_workspace_effects(ws_fx));
                            fx
                        }
                        _ => self.handle_archive_explorer_action(
                            window_id,
                            ArchiveExplorerAction::OpenEntry {
                                url,
                                background: action == SharedStreamAction::OpenBackground,
                            },
                        ),
                    }
                } else {
                    HostEffects::none()
                }
            }
            SharedStreamAction::DeletePost => {
                if !body_active
                    && let Some(entry) = self
                        .archive_explorer
                        .entries
                        .get(self.archive_explorer.focused_idx)
                        .cloned()
                {
                    self.handle_archive_explorer_action(
                        window_id,
                        ArchiveExplorerAction::RequestDelete {
                            plugin_id: entry.plugin_id,
                            site: entry.site,
                            container: entry.container,
                            thread_id: entry.thread_id,
                            title: entry.title,
                        },
                    )
                } else {
                    HostEffects::none()
                }
            }
            SharedStreamAction::Refresh => {
                self.handle_archive_explorer_action(window_id, ArchiveExplorerAction::Refresh)
            }
            _ => HostEffects::none(),
        }
    }

    /// Handles an interactive [`ArchiveExplorerAction`] from either Iced or egui `scry://archive`.
    pub(super) fn handle_archive_explorer_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        action: ArchiveExplorerAction,
    ) -> HostEffects {
        match action {
            ArchiveExplorerAction::Refresh => {
                self.archive_explorer.pending_delete = None;
                self.archive_explorer.status_message = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetPluginFilter(filter) => {
                self.archive_explorer.plugin_filter = filter
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty() && s != "all");
                self.archive_explorer.pending_delete = None;
                self.archive_explorer.status_message = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetQuery(q) => {
                self.archive_explorer.query = q;
                self.archive_explorer.pending_delete = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::ToggleFullMediaOnly => {
                self.archive_explorer.full_media_only = !self.archive_explorer.full_media_only;
                self.archive_explorer.pending_delete = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::ToggleSearchBodies => {
                self.archive_explorer.search_bodies = !self.archive_explorer.search_bodies;
                self.archive_explorer.pending_delete = None;
                self.archive_explorer.focused_idx = 0;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::ExportEntry { url, title, format } => {
                let stem = sanitize_archive_export_stem(&title, &url);
                let filename = format!("{stem}.{}", format.extension());
                let default_path = self
                    .settings
                    .profile()
                    .data_dir
                    .join("exports")
                    .join(filename);
                if self.settings.profile().is_sandboxed || !self.capabilities.native_file_dialogs {
                    return self.handle_archive_export_picked(url, format, Some(default_path));
                }
                let mut fx = HostEffects::none();
                fx.settings_pickers.push(SettingsPickerKind::ExportArchiveAs {
                    url,
                    format,
                    default_path,
                });
                fx
            }
            ArchiveExplorerAction::OpenEntry { url, background } => {
                let mut fx = HostEffects::none();
                let mut ws_fx = scry_core::WorkspaceEffects::default();
                let target_wid = window_id
                    .or_else(|| self.workspace.focused_id())
                    .or_else(|| self.workspace.window_ids().first().copied());
                let Some(wid) = target_wid else {
                    return fx;
                };
                let active_id = self
                    .workspace
                    .window(wid)
                    .and_then(|w| w.tab_tree().active_tab_id);
                if let Some(parsed_nav) =
                    self.resolve_url_to_nav(&url, None, false, false, &mut fx)
                {
                    let nav = Self::with_nav_focus(parsed_nav, !background);
                    ws_fx.merge(self.exec_nav_in_window(wid, active_id, nav));
                }
                fx.merge(self.commit_workspace_effects(ws_fx));
                fx
            }
            ArchiveExplorerAction::OpenFolder(path) => {
                if !self.settings.profile().is_sandboxed && path.exists() {
                    let _ = open_local_folder(&path);
                } else if self.settings.profile().is_sandboxed {
                    self.archive_explorer.status_message =
                        Some(format!("Folder: {}", path.display()));
                } else {
                    self.archive_explorer.status_message =
                        Some(format!("Folder does not exist: {}", path.display()));
                }
                HostEffects::none()
            }
            ArchiveExplorerAction::RequestDelete {
                plugin_id,
                site,
                container,
                thread_id,
                title,
            } => {
                self.archive_explorer.pending_delete = Some(PendingArchiveDelete {
                    plugin_id,
                    site,
                    container,
                    thread_id,
                    title,
                });
                HostEffects::none()
            }
            ArchiveExplorerAction::CancelDelete => {
                self.archive_explorer.pending_delete = None;
                HostEffects::none()
            }
            ArchiveExplorerAction::ConfirmDelete => {
                let Some(target) = self.archive_explorer.pending_delete.take() else {
                    return HostEffects::none();
                };
                let profile = self.settings.profile().clone();
                let shell_settings = (*self.settings).clone();
                self.archive_explorer.status_message =
                    Some(format!("Deleting '{}'…", target.title));
                let fut = self.router.as_ref().spawn_delete_archive_task(
                    &profile,
                    &shell_settings,
                    &target.plugin_id,
                    target.site,
                    target.container,
                    target.thread_id,
                );
                let mut fx = HostEffects::none();
                fx.shell_tasks.push(Box::pin(async move {
                    crate::shell_core::ShellAction::ArchiveExplorerDeleted { result: fut.await }
                }));
                fx
            }
            ArchiveExplorerAction::RescanPlugin {
                plugin_id,
                clean_rebuild,
            } => {
                let profile = self.settings.profile().clone();
                let shell_settings = (*self.settings).clone();
                self.archive_explorer.status_message = Some(if clean_rebuild {
                    "Rebuilding archive DB…".to_string()
                } else {
                    "Rescanning archive…".to_string()
                });
                let fut = self.router.as_ref().spawn_rescan_archive_task(
                    &profile,
                    &shell_settings,
                    &plugin_id,
                    clean_rebuild,
                );
                let mut fx = HostEffects::none();
                fx.shell_tasks.push(Box::pin(async move {
                    crate::shell_core::ShellAction::ArchiveExplorerRescanned { result: fut.await }
                }));
                fx
            }
        }
    }
}
