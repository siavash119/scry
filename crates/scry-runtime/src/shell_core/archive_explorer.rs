//! Toolkit-independent state & actions for the unified cross-plugin Archive Explorer (`scry://archive`).

use std::path::PathBuf;

use crate::agent_bridge::{AgentArchiveEntry, AgentArchiveListOptions};
use crate::profile::open_local_folder;
use crate::route::PluginRoute;
use crate::router::RuntimeRouter;
use crate::settings_controller::SettingsPluginHost;
use crate::shell_core::{HostEffects, ShellCore};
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
    OpenEntry {
        url: String,
        background: bool,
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
    pub entries: Vec<AgentArchiveEntry>,
    pub focused_idx: usize,
    pub available_plugins: Vec<(String, String, bool)>,
    pub pending_delete: Option<PendingArchiveDelete>,
    pub status_message: Option<String>,
    pub loaded_once: bool,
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

impl ArchiveExplorerState {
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
        self.refresh_archive_explorer_entries();
        self.commit_workspace_effects(ws_fx)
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
    /// when the active tab is `scry://archive`.
    pub(super) fn handle_archive_explorer_stream_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        action_id: &str,
    ) -> HostEffects {
        use scry_core::{
            STREAM_ACTION_ACTIVATE, STREAM_ACTION_BOTTOM, STREAM_ACTION_DELETE_POST,
            STREAM_ACTION_NEXT, STREAM_ACTION_OPEN_BACKGROUND, STREAM_ACTION_PREV,
            STREAM_ACTION_REFRESH, STREAM_ACTION_TOP,
        };
        let len = self.archive_explorer.entries.len();
        match action_id {
            STREAM_ACTION_NEXT => {
                if len > 0 {
                    self.archive_explorer.focused_idx =
                        (self.archive_explorer.focused_idx + 1).min(len - 1);
                }
                HostEffects::none()
            }
            STREAM_ACTION_PREV => {
                self.archive_explorer.focused_idx =
                    self.archive_explorer.focused_idx.saturating_sub(1);
                HostEffects::none()
            }
            STREAM_ACTION_TOP => {
                self.archive_explorer.focused_idx = 0;
                HostEffects::none()
            }
            STREAM_ACTION_BOTTOM => {
                if len > 0 {
                    self.archive_explorer.focused_idx = len - 1;
                }
                HostEffects::none()
            }
            STREAM_ACTION_ACTIVATE | STREAM_ACTION_OPEN_BACKGROUND => {
                if let Some(entry) = self
                    .archive_explorer
                    .entries
                    .get(self.archive_explorer.focused_idx)
                    .cloned()
                {
                    self.handle_archive_explorer_action(
                        window_id,
                        ArchiveExplorerAction::OpenEntry {
                            url: entry.url,
                            background: action_id == STREAM_ACTION_OPEN_BACKGROUND,
                        },
                    )
                } else {
                    HostEffects::none()
                }
            }
            STREAM_ACTION_DELETE_POST => {
                if let Some(entry) = self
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
            STREAM_ACTION_REFRESH => {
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
                self.refresh_archive_explorer_entries();
                HostEffects::none()
            }
            ArchiveExplorerAction::SetPluginFilter(filter) => {
                self.archive_explorer.plugin_filter = filter
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty() && s != "all");
                self.archive_explorer.pending_delete = None;
                self.archive_explorer.status_message = None;
                self.refresh_archive_explorer_entries();
                HostEffects::none()
            }
            ArchiveExplorerAction::SetQuery(q) => {
                self.archive_explorer.query = q;
                self.archive_explorer.pending_delete = None;
                self.refresh_archive_explorer_entries();
                HostEffects::none()
            }
            ArchiveExplorerAction::ToggleFullMediaOnly => {
                self.archive_explorer.full_media_only = !self.archive_explorer.full_media_only;
                self.archive_explorer.pending_delete = None;
                self.refresh_archive_explorer_entries();
                HostEffects::none()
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
                match self.router.as_ref().delete_archive_entry(
                    &profile,
                    &shell_settings,
                    &target.plugin_id,
                    &target.site,
                    &target.container,
                    &target.thread_id,
                ) {
                    Ok(()) => {
                        self.archive_explorer.status_message =
                            Some(format!("Deleted archived entry '{}'", target.title));
                        self.refresh_archive_explorer_entries();
                    }
                    Err(err) => {
                        self.archive_explorer.status_message =
                            Some(format!("Delete failed: {err}"));
                    }
                }
                HostEffects::none()
            }
            ArchiveExplorerAction::RescanPlugin {
                plugin_id,
                clean_rebuild,
            } => {
                let profile = self.settings.profile().clone();
                let shell_settings = (*self.settings).clone();
                match self.router.as_ref().rescan_plugin_archive(
                    &profile,
                    &shell_settings,
                    &plugin_id,
                    clean_rebuild,
                ) {
                    Ok(summary) => {
                        self.archive_explorer.status_message = Some(summary);
                        self.refresh_archive_explorer_entries();
                    }
                    Err(err) => {
                        self.archive_explorer.status_message =
                            Some(format!("Archive rescan failed: {err}"));
                    }
                }
                HostEffects::none()
            }
        }
    }
}
