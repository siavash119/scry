//! Toolkit-independent **OpenTabsSearch** (`Ctrl+Alt+f`) full-text search controller embedded in
//! [`ShellCore`]. Searches loaded post/comment bodies across open tabs (with optional local cache
//! fallback for cold tabs) while enforcing strict Private Window / Private Tab isolation.

use scry_core::{OpenTabSearchHit, ShellTabKind, TabModifyOp};

use crate::CompiledTextMatcher;
use crate::router::RuntimeRouter;
use crate::settings_controller::SettingsPluginHost;
use crate::shell_core::{ActiveModal, HostEffects, ShellCore, ShellFocusRequest};
use crate::workspace::RuntimeWindowId;

const MAX_OPEN_TAB_HITS_PER_TAB: usize = 16;
const MAX_OPEN_TAB_TOTAL_HITS: usize = 120;
const OPEN_TABS_SEARCH_PAGE_STEP: usize = 8;

/// Shared list navigation step for modal overlays (`QuickSwitcher`, `OpenTabsSearch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModalListStep {
    Next,
    Prev,
    PageDown(usize),
    PageUp(usize),
}

/// Advances a modal overlay's selected row index and bumps its monotonic `selection_rev`.
pub(super) fn step_modal_list_selection(
    selected_idx: &mut usize,
    selection_rev: &mut u64,
    len: usize,
    step: ModalListStep,
) {
    if len == 0 {
        return;
    }
    match step {
        ModalListStep::Next => {
            *selected_idx = (*selected_idx + 1) % len;
        }
        ModalListStep::Prev => {
            *selected_idx = if *selected_idx == 0 {
                len - 1
            } else {
                *selected_idx - 1
            };
        }
        ModalListStep::PageDown(page) => {
            *selected_idx = selected_idx.saturating_add(page).min(len - 1);
        }
        ModalListStep::PageUp(page) => {
            *selected_idx = selected_idx.saturating_sub(page);
        }
    }
    *selection_rev = selection_rev.wrapping_add(1);
}

/// Interactive actions emitted by both `scry-iced` and `scry-egui` `OpenTabsSearch` overlays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTabsSearchAction {
    Open,
    Close,
    SetQuery(String),
    ToggleAllWindows,
    StepNext,
    StepPrev,
    PageDown,
    PageUp,
    Activate(Option<usize>),
}

/// Persistent in-memory state of the centered `OpenTabsSearch` modal overlay owned by [`ShellCore`].
#[derive(Debug, Clone, Default)]
pub struct OpenTabsSearchState {
    pub is_open: bool,
    pub window_id: Option<RuntimeWindowId>,
    pub is_private_window: bool,
    pub query: String,
    pub all_windows: bool,
    pub selected_idx: usize,
    pub selection_rev: u64,
    pub search_gen: u64,
    pub hits: Vec<OpenTabSearchHit>,
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    pub fn open_tabs_search(&self) -> &OpenTabsSearchState {
        &self.open_tabs_search
    }

    pub(super) fn purge_private_open_tabs_search(&mut self) {
        if self.open_tabs_search.is_private_window {
            self.open_tabs_search.query.clear();
            self.open_tabs_search.hits.clear();
            self.open_tabs_search.selected_idx = 0;
            self.open_tabs_search.is_private_window = false;
            self.open_tabs_search.is_open = false;
            self.open_tabs_search.window_id = None;
            self.open_tabs_search.search_gen = self.open_tabs_search.search_gen.wrapping_add(1);
            if matches!(self.active_modal, ActiveModal::OpenTabsSearch(_)) {
                self.active_modal = ActiveModal::None;
            }
        }
    }

    pub(super) fn open_tabs_search_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
    ) -> HostEffects {
        let Some(wid) = window_id.or_else(|| self.workspace.focused_id()) else {
            return HostEffects::none();
        };
        let mut fx = self.close_active_modal_internal();
        let is_priv_win = self
            .workspace
            .window(wid)
            .is_some_and(|w| w.tab_tree().is_private_window);
        // Never carry a query across private/normal boundaries or between distinct private windows.
        if is_priv_win || self.open_tabs_search.is_private_window {
            self.open_tabs_search.query.clear();
            self.open_tabs_search.hits.clear();
        }
        self.open_tabs_search.is_open = true;
        self.open_tabs_search.window_id = Some(wid);
        self.open_tabs_search.is_private_window = is_priv_win;
        if is_priv_win {
            self.open_tabs_search.all_windows = false;
        }
        self.open_tabs_search.selected_idx = 0;
        self.open_tabs_search.selection_rev = self.open_tabs_search.selection_rev.wrapping_add(1);
        self.active_modal = ActiveModal::OpenTabsSearch(wid);
        fx.merge(self.rebuild_open_tabs_search_hits());
        fx.focus_requests
            .push(ShellFocusRequest::OpenTabsSearchInput(wid));
        fx
    }

    pub(super) fn close_open_tabs_search_internal(&mut self) -> HostEffects {
        self.open_tabs_search.is_open = false;
        self.open_tabs_search.window_id = None;
        self.open_tabs_search.search_gen = self.open_tabs_search.search_gen.wrapping_add(1);
        if self.open_tabs_search.is_private_window {
            self.open_tabs_search.query.clear();
            self.open_tabs_search.hits.clear();
            self.open_tabs_search.is_private_window = false;
        }
        if matches!(self.active_modal, ActiveModal::OpenTabsSearch(_)) {
            self.active_modal = ActiveModal::None;
        }
        HostEffects::none()
    }

    pub(super) fn rebuild_open_tabs_search_hits(&mut self) -> HostEffects {
        self.open_tabs_search.hits.clear();
        self.open_tabs_search.search_gen = self.open_tabs_search.search_gen.wrapping_add(1);
        let request_gen = self.open_tabs_search.search_gen;
        let raw_q = self.open_tabs_search.query.trim().to_string();
        if raw_q.is_empty() {
            self.open_tabs_search.selected_idx = 0;
            return HostEffects::none();
        }
        let Some(owner_wid) = self.open_tabs_search.window_id else {
            return HostEffects::none();
        };
        let is_priv_win = self.open_tabs_search.is_private_window;
        let search_all = self.open_tabs_search.all_windows && !is_priv_win;
        let matcher = CompiledTextMatcher::compile_search(&raw_q);
        let mut hits: Vec<OpenTabSearchHit> = Vec::new();
        struct ColdOpenTabSearchTask {
            window_id: u64,
            tab_id: scry_core::TabId,
            plugin_id: String,
            tab_title: String,
            future: std::pin::Pin<
                Box<dyn std::future::Future<Output = Vec<crate::plugin::OpenTabMatch>> + Send>,
            >,
        }
        let mut cold_tasks: Vec<ColdOpenTabSearchTask> = Vec::new();

        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            if !search_all && wid != owner_wid {
                continue;
            }
            let win_is_priv = win.tab_tree().is_private_window;
            // Strict privacy boundary: normal windows never inspect private windows, and a
            // private window never inspects any other window.
            if is_priv_win {
                if wid != owner_wid {
                    continue;
                }
            } else if win_is_priv {
                continue;
            }

            let tree = win.tab_tree();
            let mut stack: Vec<scry_core::TabId> = tree.root_tabs.iter().rev().copied().collect();
            while let Some(tid) = stack.pop() {
                let Some(node) = tree.nodes.get(&tid) else {
                    continue;
                };
                for &cid in node.children.iter().rev() {
                    stack.push(cid);
                }
                // Normal windows never include PrivateTabs.
                if !is_priv_win && node.is_private {
                    continue;
                }
                let ShellTabKind::View(ref route) = node.kind else {
                    continue;
                };
                let matches = self.router.as_ref().search_open_tab(
                    &self.workspace,
                    tid,
                    route,
                    node.is_private,
                    &matcher,
                    &self.media,
                );
                if matches.is_empty()
                    && !node.is_private
                    && let Some(fut) = self.router.as_ref().spawn_cold_open_tab_search_task(
                        &self.workspace,
                        tid,
                        route,
                        node.is_private,
                        raw_q.clone(),
                        &self.media,
                    )
                {
                    cold_tasks.push(ColdOpenTabSearchTask {
                        window_id: wid.0,
                        tab_id: tid,
                        plugin_id: route.plugin_id.clone(),
                        tab_title: node.title.clone(),
                        future: fut,
                    });
                    continue;
                }
                for m in matches.into_iter().take(MAX_OPEN_TAB_HITS_PER_TAB) {
                    hits.push(OpenTabSearchHit {
                        window_id: wid.0,
                        tab_id: tid,
                        plugin_id: route.plugin_id.clone(),
                        tab_title: node.title.clone(),
                        item_key: m.item_key,
                        author: m.author,
                        snippet: m.snippet,
                        score: m.score,
                    });
                }
            }
        }

        Self::sort_and_truncate_open_tab_hits(&mut hits);
        self.open_tabs_search.hits = hits;
        self.clamp_open_tabs_search_selection();

        let mut fx = HostEffects::none();
        if !cold_tasks.is_empty() {
            fx.shell_tasks.push(Box::pin(async move {
                let mut cold_hits = Vec::new();
                for task in cold_tasks {
                    for m in task
                        .future
                        .await
                        .into_iter()
                        .take(MAX_OPEN_TAB_HITS_PER_TAB)
                    {
                        cold_hits.push(OpenTabSearchHit {
                            window_id: task.window_id,
                            tab_id: task.tab_id,
                            plugin_id: task.plugin_id.clone(),
                            tab_title: task.tab_title.clone(),
                            item_key: m.item_key,
                            author: m.author,
                            snippet: m.snippet,
                            score: m.score,
                        });
                    }
                }
                crate::shell_core::ShellAction::OpenTabsSearchColdHitsLoaded {
                    request_gen,
                    hits: cold_hits,
                }
            }));
        }
        fx
    }

    fn sort_and_truncate_open_tab_hits(hits: &mut Vec<OpenTabSearchHit>) {
        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.tab_id.cmp(&b.tab_id))
                .then_with(|| a.item_key.cmp(&b.item_key))
        });
        hits.truncate(MAX_OPEN_TAB_TOTAL_HITS);
    }

    fn clamp_open_tabs_search_selection(&mut self) {
        if self.open_tabs_search.hits.is_empty() {
            self.open_tabs_search.selected_idx = 0;
        } else {
            self.open_tabs_search.selected_idx = self
                .open_tabs_search
                .selected_idx
                .min(self.open_tabs_search.hits.len() - 1);
        }
    }

    pub(super) fn handle_open_tabs_search_cold_hits_loaded(
        &mut self,
        request_gen: u64,
        cold_hits: Vec<OpenTabSearchHit>,
    ) -> HostEffects {
        if request_gen != self.open_tabs_search.search_gen
            || !self.open_tabs_search.is_open
            || cold_hits.is_empty()
        {
            return HostEffects::none();
        }
        for hit in cold_hits {
            if !self.open_tabs_search.hits.iter().any(|existing| {
                existing.window_id == hit.window_id
                    && existing.tab_id == hit.tab_id
                    && existing.item_key == hit.item_key
            }) {
                self.open_tabs_search.hits.push(hit);
            }
        }
        Self::sort_and_truncate_open_tab_hits(&mut self.open_tabs_search.hits);
        self.clamp_open_tabs_search_selection();
        HostEffects::none()
    }

    pub(super) fn handle_open_tabs_search_action(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        action: OpenTabsSearchAction,
    ) -> HostEffects {
        match action {
            OpenTabsSearchAction::Open => self.open_tabs_search_internal(window_id),
            OpenTabsSearchAction::Close => self.close_open_tabs_search_internal(),
            OpenTabsSearchAction::SetQuery(q) => {
                self.open_tabs_search.query = q;
                self.open_tabs_search.selected_idx = 0;
                self.open_tabs_search.selection_rev =
                    self.open_tabs_search.selection_rev.wrapping_add(1);
                self.rebuild_open_tabs_search_hits()
            }
            OpenTabsSearchAction::ToggleAllWindows => {
                if !self.open_tabs_search.is_private_window {
                    self.open_tabs_search.all_windows = !self.open_tabs_search.all_windows;
                    self.open_tabs_search.selected_idx = 0;
                    self.open_tabs_search.selection_rev =
                        self.open_tabs_search.selection_rev.wrapping_add(1);
                    return self.rebuild_open_tabs_search_hits();
                }
                HostEffects::none()
            }
            OpenTabsSearchAction::StepNext => {
                let len = self.open_tabs_search.hits.len();
                step_modal_list_selection(
                    &mut self.open_tabs_search.selected_idx,
                    &mut self.open_tabs_search.selection_rev,
                    len,
                    ModalListStep::Next,
                );
                HostEffects::none()
            }
            OpenTabsSearchAction::StepPrev => {
                let len = self.open_tabs_search.hits.len();
                step_modal_list_selection(
                    &mut self.open_tabs_search.selected_idx,
                    &mut self.open_tabs_search.selection_rev,
                    len,
                    ModalListStep::Prev,
                );
                HostEffects::none()
            }
            OpenTabsSearchAction::PageDown => {
                let len = self.open_tabs_search.hits.len();
                step_modal_list_selection(
                    &mut self.open_tabs_search.selected_idx,
                    &mut self.open_tabs_search.selection_rev,
                    len,
                    ModalListStep::PageDown(OPEN_TABS_SEARCH_PAGE_STEP),
                );
                HostEffects::none()
            }
            OpenTabsSearchAction::PageUp => {
                let len = self.open_tabs_search.hits.len();
                step_modal_list_selection(
                    &mut self.open_tabs_search.selected_idx,
                    &mut self.open_tabs_search.selection_rev,
                    len,
                    ModalListStep::PageUp(OPEN_TABS_SEARCH_PAGE_STEP),
                );
                HostEffects::none()
            }
            OpenTabsSearchAction::Activate(explicit_idx) => {
                let idx = explicit_idx.unwrap_or(self.open_tabs_search.selected_idx);
                let Some(hit) = self.open_tabs_search.hits.get(idx).cloned() else {
                    return self.close_open_tabs_search_internal();
                };
                let mut fx = self.close_open_tabs_search_internal();
                let target_wid = RuntimeWindowId(hit.window_id);
                let ws_fx = self.workspace.focus_window(target_wid);
                fx.merge(self.commit_workspace(ws_fx));
                let sel_fx = self
                    .workspace
                    .modify_tab(target_wid, TabModifyOp::Select(hit.tab_id));
                fx.merge(self.commit_workspace(sel_fx));

                let route_opt = self
                    .workspace
                    .window(target_wid)
                    .and_then(|w| w.tab_tree().nodes.get(&hit.tab_id))
                    .and_then(|n| match &n.kind {
                        ShellTabKind::View(r) => Some(r.clone()),
                        _ => None,
                    });
                if let Some(route) = route_opt {
                    let outcome = self.router.as_mut().focus_item_in_tab(
                        &self.workspace,
                        hit.tab_id,
                        &route,
                        hit.item_key,
                        &mut self.media,
                    );
                    fx.merge(self.apply_plugin_outcome(Some(&route.plugin_id), outcome));
                }
                fx
            }
        }
    }
}
