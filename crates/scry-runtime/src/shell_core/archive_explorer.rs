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
use crate::plugin::{ScrollAlignMode, ScrollOp, ScrollSlot};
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
    pub focused_idx: usize,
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

    pub fn focused_url(&self) -> Option<String> {
        if self.is_body_search_active() {
            self.body_hits.get(self.focused_idx).map(|h| h.url.clone())
        } else {
            self.entries.get(self.focused_idx).map(|e| e.url.clone())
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
        Some(options[next].clone())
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
                .is_some_and(|s| s.eq_ignore_ascii_case("4chan") || s.contains("chan"))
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
                crate::agent_queries::filter_and_sort_archive_search_hits(
                    &mut hits,
                    self.archive_explorer.full_media_only,
                    self.archive_explorer.site_filter.as_deref(),
                    self.archive_explorer.sort_order,
                );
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
        let len = self.archive_explorer.active_item_count();
        let repeats = count.unwrap_or(1).max(1) as usize;
        let mut fx = HostEffects::none();
        match action {
            SharedStreamAction::Next | SharedStreamAction::ScrollDown => {
                if len > 0 {
                    self.archive_explorer.focused_idx = self
                        .archive_explorer
                        .focused_idx
                        .saturating_add(repeats)
                        .min(len - 1);
                    if let Some(item_key) =
                        self.archive_explorer.item_key_at(self.archive_explorer.focused_idx)
                    {
                        fx.archive_scroll_ops.push(ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: true },
                        });
                    }
                }
                fx
            }
            SharedStreamAction::Prev | SharedStreamAction::ScrollUp => {
                if len > 0 {
                    self.archive_explorer.focused_idx = self
                        .archive_explorer
                        .focused_idx
                        .saturating_sub(repeats);
                    if let Some(item_key) =
                        self.archive_explorer.item_key_at(self.archive_explorer.focused_idx)
                    {
                        fx.archive_scroll_ops.push(ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: false },
                        });
                    }
                }
                fx
            }
            SharedStreamAction::PageDown => {
                if len > 0 {
                    self.archive_explorer.focused_idx = self
                        .archive_explorer
                        .focused_idx
                        .saturating_add(repeats.saturating_mul(5))
                        .min(len - 1);
                    if let Some(item_key) =
                        self.archive_explorer.item_key_at(self.archive_explorer.focused_idx)
                    {
                        fx.archive_scroll_ops.push(ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: true },
                        });
                    }
                }
                fx
            }
            SharedStreamAction::PageUp => {
                if len > 0 {
                    self.archive_explorer.focused_idx = self
                        .archive_explorer
                        .focused_idx
                        .saturating_sub(repeats.saturating_mul(5));
                    if let Some(item_key) =
                        self.archive_explorer.item_key_at(self.archive_explorer.focused_idx)
                    {
                        fx.archive_scroll_ops.push(ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: false },
                        });
                    }
                }
                fx
            }
            SharedStreamAction::Top | SharedStreamAction::Bottom if count.is_some() => {
                if len > 0 {
                    let prev = self.archive_explorer.focused_idx;
                    self.archive_explorer.focused_idx = repeats.saturating_sub(1).min(len - 1);
                    if let Some(item_key) =
                        self.archive_explorer.item_key_at(self.archive_explorer.focused_idx)
                    {
                        fx.archive_scroll_ops.push(ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep {
                                is_down: self.archive_explorer.focused_idx >= prev,
                            },
                        });
                    }
                }
                fx
            }
            SharedStreamAction::Top => {
                self.archive_explorer.focused_idx = 0;
                if len > 0 {
                    fx.archive_scroll_ops.push(ScrollOp::SnapTop);
                }
                fx
            }
            SharedStreamAction::Bottom => {
                if len > 0 {
                    self.archive_explorer.focused_idx = len - 1;
                    fx.archive_scroll_ops.push(ScrollOp::SnapBottom);
                }
                fx
            }
            SharedStreamAction::AlignTop => {
                if len > 0
                    && let Some(item_key) = self
                        .archive_explorer
                        .item_key_at(self.archive_explorer.focused_idx.min(len - 1))
                {
                    fx.archive_scroll_ops.push(ScrollOp::AlignItem {
                        item_key,
                        sub_path: None,
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::AlignEdge { align_top: true },
                    });
                }
                fx
            }
            SharedStreamAction::AlignBottom => {
                if len > 0
                    && let Some(item_key) = self
                        .archive_explorer
                        .item_key_at(self.archive_explorer.focused_idx.min(len - 1))
                {
                    fx.archive_scroll_ops.push(ScrollOp::AlignItem {
                        item_key,
                        sub_path: None,
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::AlignEdge { align_top: false },
                    });
                }
                fx
            }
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
                if let Some(url) = self.archive_explorer.focused_url() {
                    fx.clipboard_writes.push(ClipboardPayload::Text(url));
                    self.archive_explorer.status_message =
                        Some("Copied URL to clipboard".to_string());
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
                        .get(self.archive_explorer.focused_idx)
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
                self.archive_explorer.focused_idx = 0;
                self.archive_explorer.pending_delete = None;
                self.archive_explorer.status_message = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetSiteFilter(site) => {
                self.archive_explorer.site_filter = site
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
                self.archive_explorer.container_filter = None;
                self.archive_explorer.available_containers.clear();
                self.archive_explorer.focused_idx = 0;
                self.archive_explorer.pending_delete = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetContainerFilter(container) => {
                self.archive_explorer.container_filter = container
                    .map(|s| s.trim().trim_matches('/').to_string())
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
                self.archive_explorer.focused_idx = 0;
                self.archive_explorer.pending_delete = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::SetSortOrder(order) => {
                self.archive_explorer.sort_order = order;
                self.archive_explorer.focused_idx = 0;
                self.archive_explorer.pending_delete = None;
                self.spawn_archive_explorer_refresh()
            }
            ArchiveExplorerAction::CycleSortOrder => {
                self.archive_explorer.sort_order = self.archive_explorer.sort_order.next();
                self.archive_explorer.focused_idx = 0;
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
}
