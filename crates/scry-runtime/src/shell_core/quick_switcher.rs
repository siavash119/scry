//! Toolkit-independent **Bookmark**, **VisitHistory**, and **QuickSwitcher** controller
//! embedded in [`ShellCore`].

use std::path::Path;

use scry_core::{
    BookmarkStore, QuickSwitcherItem, QuickSwitcherKind, ShellCommand, ShellTabKind, TabId,
    TabModifyOp, VisitHistoryStore, WorkspaceEffects, score_fuzzy_match,
};

use crate::agent_bridge::{AgentArchiveEntry, AgentArchiveListOptions};
use crate::cookies::current_unix_timestamp;
use crate::profile::persist_file_atomic_nonblocking;
use crate::route::{PluginRoute, SYSTEM_PLUGIN_ID};
use crate::router::RuntimeRouter;
use crate::settings_controller::SettingsPluginHost;
use crate::shell_core::{HostEffects, ShellCore, ShellFocusRequest};
use crate::workspace::RuntimeWindowId;

const MAX_QUICK_SWITCHER_RESULTS: usize = 60;
const QUICK_SWITCHER_PAGE_STEP: usize = 8;

/// Interactive actions emitted by both `scry-iced` and `scry-egui` `QuickSwitcher` overlays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickSwitcherAction {
    Open,
    Close,
    SetQuery(String),
    StepNext,
    StepPrev,
    PageDown,
    PageUp,
    Activate(Option<usize>),
    ToggleBookmarkActiveTab,
}

/// Persistent in-memory state of the centered `QuickSwitcher` overlay owned by [`ShellCore`].
#[derive(Debug, Clone, Default)]
pub struct QuickSwitcherState {
    pub is_open: bool,
    pub window_id: Option<RuntimeWindowId>,
    pub query: String,
    pub selected_idx: usize,
    /// Monotonically bumped whenever keyboard/query actions change `selected_idx`, so frontends
    /// scroll the selected row into view without fighting manual mouse-wheel scrolling.
    pub selection_rev: u64,
    pub items: Vec<QuickSwitcherItem>,
    pub cached_archives: Vec<AgentArchiveEntry>,
    pub archive_gen: u64,
}

pub(super) fn load_json_or_default<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<T>(&raw).ok())
        .unwrap_or_default()
}

pub(super) fn load_bookmarks_from_disk(path: &Path) -> BookmarkStore {
    load_json_or_default(path)
}

pub(super) fn load_visit_history_from_disk(path: &Path) -> VisitHistoryStore {
    load_json_or_default(path)
}

const QUICK_SWITCHER_COMMANDS: &[ShellCommand] = &[
    ShellCommand::OpenArchive,
    ShellCommand::OpenSettings,
    ShellCommand::NewTab,
    ShellCommand::NewPrivateTab,
    ShellCommand::NewContainer,
    ShellCommand::ToggleBookmark,
    ShellCommand::ToggleWatchTab,
    ShellCommand::NextUnreadTab,
    ShellCommand::ToggleSidebar,
    ShellCommand::ToggleContextSidebar,
    ShellCommand::ToggleMinimap,
    ShellCommand::OpenSearch,
    ShellCommand::SearchOpenTabs,
    ShellCommand::EnterHintMode,
    ShellCommand::ReopenClosedTab,
    ShellCommand::QuitApplication,
];

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    pub fn bookmarks(&self) -> &BookmarkStore {
        &self.bookmarks
    }

    pub fn visit_history(&self) -> &VisitHistoryStore {
        &self.visit_history
    }

    pub fn quick_switcher(&self) -> &QuickSwitcherState {
        &self.quick_switcher
    }

    /// Returns `true` when `QuoteHoverPreview` is enabled in `ShellSettings` and no window-scoped
    /// shell modal (`QuickSwitcher`, `OpenTabsSearch`, `KeybindHelp`, `MediaLightbox`) is open
    /// on `window_id`.
    pub fn quote_hover_preview_enabled_for_window(
        &self,
        window_id: Option<crate::workspace::RuntimeWindowId>,
    ) -> bool {
        self.settings.shell_settings().quote_hover_preview
            && !(self.quick_switcher.is_open && self.quick_switcher.window_id == window_id)
            && !(self.open_tabs_search.is_open && self.open_tabs_search.window_id == window_id)
            && !(self.keybind_help.is_open && self.keybind_help.window_id == window_id)
            && !(self.media_lightbox.is_open && self.media_lightbox.window_id == window_id)
    }

    pub fn is_url_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.contains_url(url)
    }

    fn persist_bookmarks(&self) {
        let path = self.settings.profile().bookmarks_file_path();
        if let Ok(json) = serde_json::to_string_pretty(&self.bookmarks) {
            persist_file_atomic_nonblocking(path, json, self.settings.profile().is_sandboxed);
        }
    }

    fn persist_visit_history(&self) {
        let path = self.settings.profile().visit_history_file_path();
        if let Ok(json) = serde_json::to_string_pretty(&self.visit_history) {
            persist_file_atomic_nonblocking(path, json, self.settings.profile().is_sandboxed);
        }
    }

    /// Records a non-private route visit in [`VisitHistoryStore`].
    /// Strictly skips `PrivateTab`s, `PrivateWindow`s, blank tabs, and `SYSTEM_PLUGIN_ID` routes.
    pub(super) fn record_visit_history_for_route(
        &mut self,
        route: &PluginRoute,
        title: &str,
        is_private: bool,
    ) {
        if is_private || route.plugin_id == SYSTEM_PLUGIN_ID || route.uri.trim().is_empty() {
            return;
        }
        let now = current_unix_timestamp() as i64;
        self.visit_history.record_visit(
            &route.uri,
            title,
            Some(route.plugin_id.clone()),
            now,
        );
        self.persist_visit_history();
    }

    /// Toggles a bookmark for the active tab's route in `window_id`.
    pub(super) fn toggle_bookmark_active_tab_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
    ) -> HostEffects {
        let wid = window_id
            .or_else(|| self.workspace.focused_id())
            .or_else(|| self.workspace.window_ids().first().copied());
        let Some(wid) = wid else {
            return HostEffects::none();
        };
        let Some(win) = self.workspace.window(wid) else {
            return HostEffects::none();
        };
        let Some(node) = win.active_tab() else {
            return HostEffects::none();
        };
        let ShellTabKind::View(ref route) = node.kind else {
            return HostEffects::none();
        };
        if route.plugin_id == SYSTEM_PLUGIN_ID || route.uri.trim().is_empty() {
            return HostEffects::none();
        }
        let tab_id = node.id;
        let now = current_unix_timestamp() as i64;
        let added = self.bookmarks.toggle(
            route.uri.clone(),
            node.title.clone(),
            Some(route.plugin_id.clone()),
            now,
        );
        self.persist_bookmarks();
        self.push_tab_toast(
            tab_id,
            if added {
                scry_core::TabToast::success("Bookmarked tab")
            } else {
                scry_core::TabToast::info("Removed bookmark")
            },
            Some(std::time::Duration::from_secs(2)),
        );
        if self.quick_switcher.is_open {
            self.rebuild_quick_switcher_items();
        }
        HostEffects::none()
    }

    pub(super) fn open_quick_switcher_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
    ) -> HostEffects {
        let wid = window_id
            .or_else(|| self.workspace.focused_id())
            .or_else(|| self.workspace.window_ids().first().copied());
        let Some(wid) = wid else {
            return HostEffects::none();
        };
        // Close any active exclusive modal (e.g., MediaLightbox) so modals never stack.
        let mut fx = self.close_active_modal_internal();

        // Snapshot local archives off the GUI thread via HostEffects::shell_tasks so Ctrl+Shift+k
        // opens instantaneously with tabs, bookmarks, visit history, and commands.
        let profile = self.settings.profile().clone();
        let shell_settings = (*self.settings).clone();
        let opts = AgentArchiveListOptions {
            limit: 150,
            ..Default::default()
        };
        self.quick_switcher.archive_gen = self.quick_switcher.archive_gen.wrapping_add(1);
        let request_gen = self.quick_switcher.archive_gen;
        let fut = self
            .router
            .as_ref()
            .spawn_list_archives_task(&profile, &shell_settings, opts);

        self.active_modal = crate::shell_core::ActiveModal::QuickSwitcher(wid);
        self.quick_switcher.is_open = true;
        self.quick_switcher.window_id = Some(wid);
        self.quick_switcher.query.clear();
        self.quick_switcher.selected_idx = 0;
        self.rebuild_quick_switcher_items();

        fx.focus_requests
            .push(ShellFocusRequest::QuickSwitcherInput(wid));
        fx.shell_tasks.push(Box::pin(async move {
            crate::shell_core::ShellAction::QuickSwitcherArchivesLoaded {
                request_gen,
                entries: fut.await.unwrap_or_default(),
            }
        }));
        fx
    }

    pub(super) fn handle_quick_switcher_archives_loaded(
        &mut self,
        request_gen: u64,
        entries: Vec<AgentArchiveEntry>,
    ) -> HostEffects {
        if request_gen != self.quick_switcher.archive_gen || !self.quick_switcher.is_open {
            return HostEffects::none();
        }
        self.quick_switcher.cached_archives = entries;
        self.rebuild_quick_switcher_items();
        HostEffects::none()
    }

    pub(super) fn close_quick_switcher_internal(&mut self) -> HostEffects {
        if matches!(self.active_modal, crate::shell_core::ActiveModal::QuickSwitcher(_)) {
            self.active_modal = crate::shell_core::ActiveModal::None;
        }
        self.quick_switcher.is_open = false;
        self.quick_switcher.window_id = None;
        self.quick_switcher.query.clear();
        self.quick_switcher.selected_idx = 0;
        self.quick_switcher.items.clear();
        let mut fx = HostEffects::none();
        fx.focus_requests.push(ShellFocusRequest::Unfocus);
        fx
    }

    pub(super) fn rebuild_quick_switcher_items(&mut self) {
        let query = self.quick_switcher.query.trim().to_string();
        let active_wid = self
            .quick_switcher
            .window_id
            .or_else(|| self.workspace.focused_id());
        let active_win_is_private = active_wid
            .and_then(|w| self.workspace.window(w))
            .is_some_and(|w| w.is_private_window());

        let mut candidates: Vec<QuickSwitcherItem> = Vec::new();

        // 1. Open tabs across windows (strictly excluding private windows/tabs from non-private windows).
        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            if win.is_private_window() && (!active_win_is_private || active_wid != Some(wid)) {
                continue;
            }
            let tree = win.tab_tree();
            let mut stack: Vec<TabId> = tree.root_tabs.iter().rev().copied().collect();
            while let Some(tid) = stack.pop() {
                let Some(node) = tree.nodes.get(&tid) else {
                    continue;
                };
                if node.is_private && !win.is_private_window() && active_wid != Some(wid) {
                    continue;
                }
                for &cid in node.children.iter().rev() {
                    stack.push(cid);
                }
                let (url, subtitle) = match &node.kind {
                    ShellTabKind::View(r) => (Some(r.uri.clone()), r.uri.clone()),
                    ShellTabKind::Container => (None, "Container folder".to_string()),
                    ShellTabKind::Blank => continue,
                };
                let haystack = format!("{} {}", node.title, subtitle);
                if let Some(m) = score_fuzzy_match(&query, &haystack) {
                    let kind = QuickSwitcherKind::OpenTab {
                        window_id: wid.as_u64(),
                        tab_id: tid,
                    };
                    let score = m + kind.base_rank();
                    candidates.push(QuickSwitcherItem {
                        kind,
                        title: node.title.clone(),
                        subtitle,
                        url,
                        score,
                    });
                }
            }
        }

        // 2. Local Bookmarks.
        for (bm, m) in self.bookmarks.search(&query) {
            let kind = QuickSwitcherKind::Bookmark;
            let score = m + kind.base_rank();
            candidates.push(QuickSwitcherItem {
                kind,
                title: bm.title.clone(),
                subtitle: bm.url.clone(),
                url: Some(bm.url.clone()),
                score,
            });
        }

        // 3. Recent VisitHistory (non-private).
        for (h, m) in self.visit_history.search(&query) {
            let kind = QuickSwitcherKind::History;
            let score = m + kind.base_rank();
            candidates.push(QuickSwitcherItem {
                kind,
                title: h.title.clone(),
                subtitle: h.url.clone(),
                url: Some(h.url.clone()),
                score,
            });
        }

        // 4. Cached ThreadArchives.
        for arch in &self.quick_switcher.cached_archives {
            let haystack = format!(
                "{} {} {} {}",
                arch.title, arch.container, arch.plugin_id, arch.url
            );
            if let Some(m) = score_fuzzy_match(&query, &haystack) {
                let kind = QuickSwitcherKind::Archive;
                let score = m + kind.base_rank();
                candidates.push(QuickSwitcherItem {
                    kind,
                    title: if arch.title.trim().is_empty() {
                        arch.url.clone()
                    } else {
                        arch.title.clone()
                    },
                    subtitle: format!("{} / {}", arch.plugin_id, arch.container),
                    url: Some(arch.url.clone()),
                    score,
                });
            }
        }

        // 5. Built-in Shell Commands (typed `ShellCommand` — zero string-name drift).
        for &command in QUICK_SWITCHER_COMMANDS {
            let label = command.description();
            let haystack = format!("{label} {}", command.action_name());
            if let Some(m) = score_fuzzy_match(&query, &haystack) {
                let kind = QuickSwitcherKind::Command { command };
                let score = m + kind.base_rank();
                candidates.push(QuickSwitcherItem {
                    kind,
                    title: label.to_string(),
                    subtitle: "Shell command".to_string(),
                    url: None,
                    score,
                });
            }
        }
        {
            let label = "Hide to System Tray";
            let haystack = format!("{label} hide_to_tray system_tray");
            if let Some(m) = score_fuzzy_match(&query, &haystack) {
                let kind = QuickSwitcherKind::HideToTray;
                let score = m + kind.base_rank();
                candidates.push(QuickSwitcherItem {
                    kind,
                    title: label.to_string(),
                    subtitle: "Shell command".to_string(),
                    url: None,
                    score,
                });
            }
        }

        candidates.sort_by_key(|item| std::cmp::Reverse(item.score));
        candidates.truncate(MAX_QUICK_SWITCHER_RESULTS);
        self.quick_switcher.items = candidates;
        if self.quick_switcher.items.is_empty() {
            self.quick_switcher.selected_idx = 0;
        } else {
            self.quick_switcher.selected_idx = self
                .quick_switcher
                .selected_idx
                .min(self.quick_switcher.items.len() - 1);
        }
    }

    pub(super) fn handle_quick_switcher_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        action: QuickSwitcherAction,
    ) -> HostEffects {
        match action {
            QuickSwitcherAction::Open => self.open_quick_switcher_internal(window_id),
            QuickSwitcherAction::Close => self.close_quick_switcher_internal(),
            QuickSwitcherAction::SetQuery(q) => {
                self.quick_switcher.query = q;
                self.quick_switcher.selected_idx = 0;
                self.quick_switcher.selection_rev =
                    self.quick_switcher.selection_rev.wrapping_add(1);
                self.rebuild_quick_switcher_items();
                HostEffects::none()
            }
            QuickSwitcherAction::StepNext => {
                let len = self.quick_switcher.items.len();
                super::open_tabs_search::step_modal_list_selection(
                    &mut self.quick_switcher.selected_idx,
                    &mut self.quick_switcher.selection_rev,
                    len,
                    super::open_tabs_search::ModalListStep::Next,
                );
                HostEffects::none()
            }
            QuickSwitcherAction::StepPrev => {
                let len = self.quick_switcher.items.len();
                super::open_tabs_search::step_modal_list_selection(
                    &mut self.quick_switcher.selected_idx,
                    &mut self.quick_switcher.selection_rev,
                    len,
                    super::open_tabs_search::ModalListStep::Prev,
                );
                HostEffects::none()
            }
            QuickSwitcherAction::PageDown => {
                let len = self.quick_switcher.items.len();
                super::open_tabs_search::step_modal_list_selection(
                    &mut self.quick_switcher.selected_idx,
                    &mut self.quick_switcher.selection_rev,
                    len,
                    super::open_tabs_search::ModalListStep::PageDown(QUICK_SWITCHER_PAGE_STEP),
                );
                HostEffects::none()
            }
            QuickSwitcherAction::PageUp => {
                let len = self.quick_switcher.items.len();
                super::open_tabs_search::step_modal_list_selection(
                    &mut self.quick_switcher.selected_idx,
                    &mut self.quick_switcher.selection_rev,
                    len,
                    super::open_tabs_search::ModalListStep::PageUp(QUICK_SWITCHER_PAGE_STEP),
                );
                HostEffects::none()
            }
            QuickSwitcherAction::ToggleBookmarkActiveTab => {
                self.toggle_bookmark_active_tab_internal(window_id)
            }
            QuickSwitcherAction::Activate(explicit_idx) => {
                let idx = explicit_idx.unwrap_or(self.quick_switcher.selected_idx);
                let Some(item) = self.quick_switcher.items.get(idx).cloned() else {
                    return self.close_quick_switcher_internal();
                };
                let target_wid = window_id
                    .or(self.quick_switcher.window_id)
                    .or_else(|| self.workspace.focused_id());
                let mut fx = self.close_quick_switcher_internal();
                match item.kind {
                    QuickSwitcherKind::OpenTab { window_id, tab_id } => {
                        let mut ws_fx = WorkspaceEffects::default();
                        if let Some(wid) = self
                            .workspace
                            .window_ids()
                            .iter()
                            .copied()
                            .find(|w| w.as_u64() == window_id)
                        {
                            ws_fx.merge(self.workspace.focus_window(wid));
                            ws_fx.merge(self.workspace.modify_tab(wid, TabModifyOp::Select(tab_id)));
                        }
                        fx.merge(self.commit_workspace_effects(ws_fx));
                    }
                    QuickSwitcherKind::Bookmark
                    | QuickSwitcherKind::History
                    | QuickSwitcherKind::Archive => {
                        if let Some(url) = item.url
                            && let Some(wid) = target_wid
                        {
                            let mut ws_fx = WorkspaceEffects::default();
                            let active_id = self
                                .workspace
                                .window(wid)
                                .and_then(|w| w.tab_tree().active_tab_id);
                            let is_priv_win = self
                                .workspace
                                .window(wid)
                                .is_some_and(|w| w.is_private_window());
                            if let Some(parsed_nav) =
                                self.resolve_url_to_nav(&url, None, is_priv_win, false, &mut fx)
                            {
                                let nav = Self::with_nav_focus(parsed_nav, true);
                                ws_fx.merge(self.exec_nav_in_window(wid, active_id, nav));
                            }
                            fx.merge(self.commit_workspace_effects(ws_fx));
                        }
                    }
                    QuickSwitcherKind::Command { command } => {
                        fx.merge(self.execute_shell_command_internal(target_wid, command));
                    }
                    QuickSwitcherKind::HideToTray => {
                        fx.merge(self.hide_to_tray_internal());
                    }
                }
                fx
            }
        }
    }
}
