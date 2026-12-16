//! Toolkit-independent state & actions for the unified cross-plugin Archive Explorer (`scry://archive`).

use std::path::PathBuf;

use crate::ClipboardPayload;
use crate::agent_bridge::{
    AgentArchiveEntry, AgentArchiveListOptions, AgentSearchHit, AgentSearchOptions,
    AgentSearchScope, ArchiveExportFormat, ArchiveSortOrder,
};
use crate::profile::open_local_folder;
use crate::route::PluginRoute;
use crate::router::RuntimeRouter;
use crate::settings_controller::{SettingsPickerKind, SettingsPluginHost};
use crate::shell_core::{HostEffects, ShellCore, ShellFocusRequest};
use crate::workspace::RuntimeWindowId;
use scry_core::NavAction;

/// Enabled plugin metadata shown in the `scry://archive` filter bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivePluginEntry {
    pub id: String,
    pub display_name: String,
    pub can_rescan: bool,
}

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
    SetSiteFilter(Option<String>),
    SetContainerFilter(Option<String>),
    SetSortOrder(ArchiveSortOrder),
    CycleSortOrder,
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
    pub site_filter: Option<String>,
    pub container_filter: Option<String>,
    pub sort_order: ArchiveSortOrder,
    pub query: String,
    pub full_media_only: bool,
    pub search_bodies: bool,
    pub entries: Vec<AgentArchiveEntry>,
    pub body_hits: Vec<AgentSearchHit>,
    pub stream: scry_core::VirtualStream<()>,
    pub available_plugins: Vec<ArchivePluginEntry>,
    pub available_sites: Vec<String>,
    pub available_containers: Vec<String>,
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

    pub fn active_item_count(&self) -> usize {
        if self.is_body_search_active() {
            self.body_hits.len()
        } else {
            self.entries.len()
        }
    }

    /// Shared estimated card height in logical pixels for virtualized archive lists.
    pub fn estimated_card_height(&self, idx: usize) -> f32 {
        if self.is_body_search_active() {
            140.0
        } else if self
            .entries
            .get(idx)
            .is_some_and(|e| e.thumbnail_path.is_some())
        {
            116.0
        } else {
            104.0
        }
    }

    /// Stable hash of the current list shape/ordering for virtual-stream layout caches.
    pub fn stream_geometry_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.request_gen.hash(&mut h);
        self.is_body_search_active().hash(&mut h);
        self.active_item_count().hash(&mut h);
        self.sort_order.label().hash(&mut h);
        h.finish()
    }

    pub fn item_key_at(&self, idx: usize) -> Option<u64> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        if self.is_body_search_active() {
            let hit = self.body_hits.get(idx)?;
            "hit".hash(&mut h);
            hit.plugin_id.hash(&mut h);
            hit.source.hash(&mut h);
            hit.url.hash(&mut h);
        } else {
            let entry = self.entries.get(idx)?;
            "entry".hash(&mut h);
            entry.plugin_id.hash(&mut h);
            entry.site.hash(&mut h);
            entry.container.hash(&mut h);
            entry.thread_id.hash(&mut h);
        }
        Some(scry_core::clamp_stream_item_key(h.finish()))
    }

    pub fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }

    pub fn set_focused_idx(&mut self, idx: usize) {
        self.stream.focused_idx = idx;
    }

    /// Mirrors toolkit-measured scroll position, viewport height, and scroll-clamped focus back
    /// into `ArchiveExplorerState::stream` so `PageUp`/`PageDown` and `JumpBack` (`Ctrl+O`) use
    /// real viewport geometry.
    pub fn sync_viewport_from_toolkit(&mut self, focused_idx: usize, scroll_y: f32, viewport_height: f32) {
        self.stream.focused_idx = focused_idx;
        if scroll_y.is_finite() {
            self.stream.scroll_y = scroll_y.max(0.0);
        }
        if viewport_height.is_finite() && viewport_height > 0.0 {
            self.stream.viewport_height = viewport_height;
        }
    }

    pub fn active_item_keys(&self) -> Vec<u64> {
        (0..self.active_item_count())
            .filter_map(|idx| self.item_key_at(idx))
            .collect()
    }

    pub fn focused_url(&self) -> Option<String> {
        let idx = self.focused_idx();
        if self.is_body_search_active() {
            self.body_hits.get(idx).map(|h| h.url.clone())
        } else {
            self.entries.get(idx).map(|e| e.url.clone())
        }
    }

    pub fn has_active_filters(&self) -> bool {
        self.plugin_filter.is_some()
            || self.site_filter.is_some()
            || self.container_filter.is_some()
            || !self.query.trim().is_empty()
            || self.full_media_only
    }

    pub fn active_rescan_plugin(&self) -> Option<&str> {
        if let Some(ref pid) = self.plugin_filter {
            self.available_plugins
                .iter()
                .find(|p| p.id == *pid && p.can_rescan)
                .map(|p| p.id.as_str())
        } else {
            self.available_plugins
                .iter()
                .find(|p| p.can_rescan)
                .map(|p| p.id.as_str())
        }
    }

    pub fn rescan_target_plugins(&self) -> Vec<String> {
        if let Some(pid) = self.plugin_filter.as_deref() {
            self.available_plugins
                .iter()
                .filter(|p| p.id == pid && p.can_rescan)
                .map(|p| p.id.clone())
                .collect()
        } else {
            self.available_plugins
                .iter()
                .filter(|p| p.can_rescan)
                .map(|p| p.id.clone())
                .collect()
        }
    }

    fn cycle_optional_facet(
        values: &[String],
        current: Option<&str>,
        forward: bool,
    ) -> Option<Option<String>> {
        if values.is_empty() {
            return None;
        }
        let mut options: Vec<Option<String>> = Vec::with_capacity(values.len() + 1);
        options.push(None);
        for v in values {
            options.push(Some(v.clone()));
        }
        let cur = options
            .iter()
            .position(|opt| match (opt.as_deref(), current) {
                (None, None) => true,
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            })
            .unwrap_or(0);
        let next = if forward {
            (cur + 1) % options.len()
        } else {
            (cur + options.len() - 1) % options.len()
        };
        options.into_iter().nth(next)
    }

    pub fn cycle_plugin_filter(&self, forward: bool) -> Option<Option<String>> {
        let ids: Vec<String> = self
            .available_plugins
            .iter()
            .map(|p| p.id.clone())
            .collect();
        Self::cycle_optional_facet(&ids, self.plugin_filter.as_deref(), forward)
    }

    pub fn cycle_site_filter(&self, forward: bool) -> Option<Option<String>> {
        Self::cycle_optional_facet(
            &self.available_sites,
            self.site_filter.as_deref(),
            forward,
        )
    }

    pub fn cycle_container_filter(&self, forward: bool) -> Option<Option<String>> {
        Self::cycle_optional_facet(
            &self.available_containers,
            self.container_filter.as_deref(),
            forward,
        )
    }

    pub fn show_site_facets(&self) -> bool {
        self.available_sites.len() > 1 || self.site_filter.is_some()
    }

    pub fn show_container_facets(&self) -> bool {
        self.available_containers.len() > 1 || self.container_filter.is_some()
    }

    pub fn is_chan_board_context(&self) -> bool {
        self.plugin_filter.as_deref() == Some("chan")
            || self
                .site_filter
                .as_deref()
                .is_some_and(|s| s.to_ascii_lowercase().contains("chan"))
    }

    pub fn container_facet_label(&self) -> &'static str {
        if self.is_chan_board_context() {
            "Board:"
        } else {
            "Board / Container:"
        }
    }

    pub fn format_container_pill_label(&self, container: &str) -> String {
        if !container.contains('/') && !container.starts_with('@') {
            format!("/{container}/")
        } else {
            container.to_string()
        }
    }

    pub fn count_pill_label(&self) -> String {
        if self.is_body_search_active() {
            format!("{} matches", self.body_hits.len())
        } else {
            format!("{} archived", self.entries.len())
        }
    }

    pub fn search_placeholder(&self) -> &'static str {
        if self.search_bodies {
            "Search post bodies across archived threads…"
        } else {
            "Search archived titles, URLs, containers…"
        }
    }

    pub fn delete_confirmation_prompt(&self) -> Option<String> {
        let pending = self.pending_delete.as_ref()?;
        let label_title = if pending.title.trim().is_empty() {
            pending.thread_id.as_str()
        } else {
            pending.title.as_str()
        };
        Some(format!(
            "Delete archived thread \"{label_title}\" ({}/{})?",
            pending.site, pending.container,
        ))
    }

    pub fn body_hit_display_title(hit: &AgentSearchHit) -> &str {
        let title = hit.title.trim();
        if !title.is_empty() {
            return title;
        }
        hit.url.trim()
    }

    pub fn body_hit_source_pill(hit: &AgentSearchHit) -> String {
        if hit.source.trim().is_empty() {
            hit.plugin_id.clone()
        } else {
            format!("{} · {}", hit.plugin_id, hit.source.trim())
        }
    }

    fn update_facets_from_entries(&mut self) {
        if self.site_filter.is_none() {
            let mut sites: Vec<String> = self
                .entries
                .iter()
                .map(|e| e.site.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            sites.sort_by_key(|a| a.to_ascii_lowercase());
            sites.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            self.available_sites = sites;
        } else if let Some(ref active) = self.site_filter
            && !self
                .available_sites
                .iter()
                .any(|s| s.eq_ignore_ascii_case(active))
        {
            self.available_sites.push(active.clone());
            self.available_sites
                .sort_by_key(|a| a.to_ascii_lowercase());
        }

        if self.container_filter.is_none() {
            let mut containers: Vec<String> = self
                .entries
                .iter()
                .map(|e| e.container.trim().trim_matches('/').to_string())
                .filter(|c| !c.is_empty())
                .collect();
            containers.sort_by_key(|a| a.to_ascii_lowercase());
            containers.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            self.available_containers = containers;
        } else if let Some(ref active) = self.container_filter
            && !self
                .available_containers
                .iter()
                .any(|c| c.eq_ignore_ascii_case(active))
        {
            self.available_containers.push(active.clone());
            self.available_containers
                .sort_by_key(|a| a.to_ascii_lowercase());
        }
    }
}

/// Canonical display title fallback (`title -> url -> thread_id`) shared by Iced and egui.
pub fn archive_entry_display_title(entry: &AgentArchiveEntry) -> &str {
    let title = entry.title.trim();
    if !title.is_empty() {
        return title;
    }
    let url = entry.url.trim();
    if !url.is_empty() {
        return url;
    }
    entry.thread_id.as_str()
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    fn resolve_archive_target_window_and_tab(
        &self,
        window_id: Option<RuntimeWindowId>,
    ) -> Option<(RuntimeWindowId, Option<scry_core::TabId>)> {
        let wid = window_id
            .or_else(|| self.workspace.focused_id())
            .or_else(|| self.workspace.window_ids().first().copied())?;
        let active_id = self
            .workspace
            .window(wid)
            .and_then(|w| w.tab_tree().active_tab_id);
        Some((wid, active_id))
    }

    /// Opens or focuses the unified `scry://archive` system tab and refreshes its listing.
    pub(super) fn open_archive_tab_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        plugin_filter: Option<String>,
    ) -> HostEffects {
        if let Some(ref plug) = plugin_filter {
            let clean = plug.trim().to_ascii_lowercase();
            let next = (!clean.is_empty() && clean != "all").then_some(clean);
            if next != self.archive_explorer.plugin_filter {
                self.archive_explorer.plugin_filter = next;
                self.archive_explorer.site_filter = None;
                self.archive_explorer.container_filter = None;
                self.archive_explorer.available_sites.clear();
                self.archive_explorer.available_containers.clear();
            }
        }
        let route = PluginRoute::archive(self.archive_explorer.plugin_filter.as_deref());
        let Some((wid, active_id)) = self.resolve_archive_target_window_and_tab(window_id) else {
            return HostEffects::none();
        };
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

    /// Spawns an initial archive refresh when an active window displays `scry://archive` and
    /// no load has completed or is in flight yet.
    pub fn ensure_archive_explorer_loaded(&mut self) -> HostEffects {
        if self.archive_explorer.loaded_once || self.archive_explorer.is_loading {
            return HostEffects::none();
        }
        let has_active_archive = self.workspace.window_ids().iter().any(|wid| {
            self.workspace
                .window(*wid)
                .and_then(|w| w.active_tab())
                .is_some_and(|t| matches!(&t.kind, scry_core::ShellTabKind::View(r) if r.is_archive()))
        });
        if has_active_archive {
            self.spawn_archive_explorer_refresh()
        } else {
            HostEffects::none()
        }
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
                target: self.archive_explorer.container_filter.clone(),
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
            site: self.archive_explorer.site_filter.clone(),
            container: self.archive_explorer.container_filter.clone(),
            query: (!query.is_empty()).then(|| query.to_string()),
            full_media_only: self.archive_explorer.full_media_only,
            sort: self.archive_explorer.sort_order,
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
                self.archive_explorer.update_facets_from_entries();
                let len = self.archive_explorer.entries.len();
                self.archive_explorer.stream.clamp_focus_index(len);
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
                crate::agent_queries::filter_and_sort_archive_search_hits(
                    &mut hits,
                    self.archive_explorer.full_media_only,
                    self.archive_explorer.site_filter.as_deref(),
                    self.archive_explorer.sort_order,
                );
                self.archive_explorer.body_hits = hits;
                let len = self.archive_explorer.body_hits.len();
                self.archive_explorer.stream.clamp_focus_index(len);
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
        let active_tid = self
            .workspace
            .focused_window()
            .and_then(|w| w.active_tab_id());
        match result {
            Ok(path) => {
                let msg = format!("Exported to {}", path.display());
                self.archive_explorer.status_message = Some(msg.clone());
                if let Some(tid) = active_tid {
                    self.push_tab_toast(
                        tid,
                        scry_core::TabToast::success(msg),
                        Some(std::time::Duration::from_secs(3)),
                    );
                }
            }
            Err(err) => {
                let msg = format!("Export failed: {err}");
                self.archive_explorer.status_message = Some(msg.clone());
                if let Some(tid) = active_tid {
                    self.push_tab_toast(
                        tid,
                        scry_core::TabToast::error(msg),
                        Some(std::time::Duration::from_secs(3)),
                    );
                }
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

    /// Handles `SharedKeybind` stream actions (`j`/`k`/`g`/`G`/`t`/`b`/`Enter`/`o`/`Alt+o`/`D`/`r`)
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
        let mut fx = HostEffects::none();
        if let Some(stream_cmd) = action.as_stream_command() {
            let item_keys = self.archive_explorer.active_item_keys();
            if !item_keys.is_empty() {
                let res = self.archive_explorer.stream.execute_command_with_count(
                    stream_cmd,
                    count,
                    &item_keys,
                    80.0,
                );
                if let Some(op) = super::stream_command_result_to_scroll_op(&res, &item_keys) {
                    fx.archive_scroll_ops.push(op);
                }
            }
            return fx;
        }
        match action {
            SharedStreamAction::FocusFilter => {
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
                        .get(self.archive_explorer.focused_idx())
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
                if let Some(url) = self.archive_explorer.focused_url() {
                    fx.clipboard_writes.push(ClipboardPayload::Text(url));
                    self.archive_explorer.status_message =
                        Some("Copied URL to clipboard".to_string());
                    if let Some(tid) = window_id
                        .and_then(|wid| self.workspace.window(wid))
                        .or_else(|| self.workspace.focused_window())
                        .and_then(|w| w.active_tab_id())
                    {
                        self.push_tab_toast(
                            tid,
                            scry_core::TabToast::success("Copied URL"),
                            Some(std::time::Duration::from_secs(2)),
                        );
                    }
                }
                fx
            }
            SharedStreamAction::OpenInBrowser => {
                if let Some(url) = self.archive_explorer.focused_url()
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
                if let Some(url) = self.archive_explorer.focused_url() {
                    match action {
                        SharedStreamAction::OpenPrivate
                        | SharedStreamAction::OpenPrivateBackground => {
                            let bg = action == SharedStreamAction::OpenPrivateBackground;
                            let mut ws_fx = scry_core::WorkspaceEffects::default();
                            let Some((wid, active_id)) =
                                self.resolve_archive_target_window_and_tab(window_id)
                            else {
                                return fx;
                            };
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
                        .get(self.archive_explorer.focused_idx())
                        .cloned()
                {
                    let title = archive_entry_display_title(&entry).to_string();
                    self.handle_archive_explorer_action(
                        window_id,
                        ArchiveExplorerAction::RequestDelete {
                            plugin_id: entry.plugin_id,
                            site: entry.site,
                            container: entry.container,
                            thread_id: entry.thread_id,
                            title,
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
                self.archive_explorer.site_filter = None;
                self.archive_explorer.container_filter = None;
                self.archive_explorer.available_sites.clear();
                self.archive_explorer.available_containers.clear();
                self.archive_explorer.set_focused_idx(0);
                self.archive_explorer.pending_delete = None;
                self.archive_explorer.status_message = None;
                self.sync_active_archive_tab_route(window_id);
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetSiteFilter(site) => {
                self.archive_explorer.site_filter = site
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
                self.archive_explorer.container_filter = None;
                self.archive_explorer.available_containers.clear();
                self.archive_explorer.set_focused_idx(0);
                self.archive_explorer.pending_delete = None;
                self.sync_active_archive_tab_route(window_id);
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetContainerFilter(container) => {
                self.archive_explorer.container_filter = container
                    .map(|s| s.trim().trim_matches('/').to_string())
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
                self.archive_explorer.set_focused_idx(0);
                self.archive_explorer.pending_delete = None;
                self.sync_active_archive_tab_route(window_id);
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetSortOrder(order) => {
                self.archive_explorer.sort_order = order;
                self.archive_explorer.set_focused_idx(0);
                self.archive_explorer.pending_delete = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::CycleSortOrder => {
                self.archive_explorer.sort_order = self.archive_explorer.sort_order.next();
                self.archive_explorer.set_focused_idx(0);
                self.archive_explorer.pending_delete = None;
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
                self.archive_explorer.set_focused_idx(0);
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
                let Some((wid, active_id)) = self.resolve_archive_target_window_and_tab(window_id)
                else {
                    return fx;
                };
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

    fn sync_active_archive_tab_route(&mut self, window_id: Option<RuntimeWindowId>) {
        let Some((wid, Some(tid))) = self.resolve_archive_target_window_and_tab(window_id) else {
            return;
        };
        let is_archive_tab = self
            .workspace
            .get_tab(tid)
            .is_some_and(|n| matches!(&n.kind, scry_core::ShellTabKind::View(r) if r.is_archive()));
        if !is_archive_tab {
            return;
        }
        let new_route = PluginRoute::archive_filtered(
            self.archive_explorer.plugin_filter.as_deref(),
            self.archive_explorer.site_filter.as_deref(),
            self.archive_explorer.container_filter.as_deref(),
        );
        let _ = self.workspace.modify_tab(
            wid,
            scry_core::TabModifyOp::UpdateRouteInPlace {
                tab_id: tid,
                title: None,
                kind: scry_core::ShellTabKind::View(new_route),
                record_history: false,
            },
        );
        if let Some(win) = self.workspace.window(wid) {
            self.chrome
                .entry(wid)
                .or_default()
                .sync_url_from_tree(win.tab_tree());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_system_archive_url_handles_full_http_and_shorthands() {
        let r = RuntimeRouter::parse_system_archive_url("scry://archive/chan?site=4chan&container=g")
            .expect("filtered scry://archive URL");
        assert!(r.is_archive());
        assert_eq!(r.archive_plugin_filter(), Some("chan"));
        assert_eq!(r.archive_site_filter(), Some("4chan"));
        assert_eq!(r.archive_container_filter(), Some("g"));

        let r_http_4 =
            RuntimeRouter::parse_system_archive_url("https://boards.4chan.org/pol/archive")
                .expect("4chan HTTPS archive URL");
        assert_eq!(r_http_4.archive_plugin_filter(), Some("chan"));
        assert_eq!(r_http_4.archive_site_filter(), Some("4chan"));
        assert_eq!(r_http_4.archive_container_filter(), Some("pol"));

        let r_http_8 = RuntimeRouter::parse_system_archive_url("https://8chan.moe/v/archive")
            .expect("8chan.moe HTTPS archive URL");
        assert_eq!(r_http_8.archive_plugin_filter(), Some("chan"));
        assert_eq!(r_http_8.archive_site_filter(), Some("8chan.moe"));
        assert_eq!(r_http_8.archive_container_filter(), Some("v"));

        let r_mixed = RuntimeRouter::parse_system_archive_url("Chan://g/archives")
            .expect("mixed-case plural chan:// archive shorthand");
        assert_eq!(r_mixed.archive_plugin_filter(), Some("chan"));
        assert_eq!(r_mixed.archive_container_filter(), Some("g"));

        let r_bare = RuntimeRouter::parse_system_archive_url("/g/archives")
            .expect("bare plural board archive shorthand");
        assert_eq!(r_bare.archive_plugin_filter(), Some("chan"));
        assert_eq!(r_bare.archive_container_filter(), Some("g"));
    }

    #[test]
    fn facet_cycling_rescan_targets_and_viewport_sync_helpers() {
        let mut st = ArchiveExplorerState {
            available_plugins: vec![
                ArchivePluginEntry {
                    id: "chan".to_string(),
                    display_name: "Chan".to_string(),
                    can_rescan: true,
                },
                ArchivePluginEntry {
                    id: "notes".to_string(),
                    display_name: "Notes".to_string(),
                    can_rescan: false,
                },
            ],
            available_sites: vec!["4chan".to_string(), "8chan.moe".to_string()],
            available_containers: vec!["g".to_string(), "v".to_string()],
            ..Default::default()
        };

        assert_eq!(st.cycle_plugin_filter(true), Some(Some("chan".to_string())));
        st.plugin_filter = Some("chan".to_string());
        assert_eq!(
            st.cycle_plugin_filter(true),
            Some(Some("notes".to_string()))
        );
        assert_eq!(st.cycle_plugin_filter(false), Some(None));
        assert_eq!(st.rescan_target_plugins(), vec!["chan".to_string()]);
        st.plugin_filter = Some("notes".to_string());
        assert!(st.rescan_target_plugins().is_empty());

        st.plugin_filter = None;
        st.site_filter = Some("8CHAN.MOE".to_string());
        assert!(st.is_chan_board_context());
        assert_eq!(st.container_facet_label(), "Board:");
        assert_eq!(st.format_container_pill_label("g"), "/g/");

        assert_eq!(
            st.cycle_site_filter(true),
            Some(None)
        );
        assert_eq!(
            st.cycle_container_filter(true),
            Some(Some("g".to_string()))
        );

        st.sync_viewport_from_toolkit(3, 420.0, 900.0);
        assert_eq!(st.focused_idx(), 3);
        assert!((st.stream.scroll_y - 420.0).abs() < 0.01);
        assert!((st.stream.viewport_height - 900.0).abs() < 0.01);
    }
}
