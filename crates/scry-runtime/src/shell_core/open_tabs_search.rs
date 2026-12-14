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
    pub hits: Vec<OpenTabSearchHit>,
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    pub fn open_tabs_search(&self) -> &OpenTabsSearchState {
        &self.open_tabs_search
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
        self.open_tabs_search.is_open = true;
        self.open_tabs_search.window_id = Some(wid);
        self.open_tabs_search.is_private_window = is_priv_win;
        if is_priv_win {
            self.open_tabs_search.all_windows = false;
        }
        self.open_tabs_search.selected_idx = 0;
        self.open_tabs_search.selection_rev = self.open_tabs_search.selection_rev.wrapping_add(1);
        self.active_modal = ActiveModal::OpenTabsSearch(wid);
        self.rebuild_open_tabs_search_hits();
        fx.focus_requests
            .push(ShellFocusRequest::OpenTabsSearchInput(wid));
        fx
    }

    pub(super) fn close_open_tabs_search_internal(&mut self) -> HostEffects {
        self.open_tabs_search.is_open = false;
        self.open_tabs_search.window_id = None;
        if matches!(self.active_modal, ActiveModal::OpenTabsSearch(_)) {
            self.active_modal = ActiveModal::None;
        }
        HostEffects::none()
    }

    pub(super) fn rebuild_open_tabs_search_hits(&mut self) {
        self.open_tabs_search.hits.clear();
        let raw_q = self.open_tabs_search.query.trim();
        if raw_q.is_empty() {
            self.open_tabs_search.selected_idx = 0;
            return;
        }
        let Some(owner_wid) = self.open_tabs_search.window_id else {
            return;
        };
        let is_priv_win = self.open_tabs_search.is_private_window;
        let search_all = self.open_tabs_search.all_windows && !is_priv_win;
        let matcher = CompiledTextMatcher::compile_search(raw_q);
        let mut hits: Vec<OpenTabSearchHit> = Vec::new();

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

        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.tab_id.cmp(&b.tab_id))
                .then_with(|| a.item_key.cmp(&b.item_key))
        });
        hits.truncate(MAX_OPEN_TAB_TOTAL_HITS);
        self.open_tabs_search.hits = hits;
        if self.open_tabs_search.hits.is_empty() {
            self.open_tabs_search.selected_idx = 0;
        } else {
            self.open_tabs_search.selected_idx = self
                .open_tabs_search
                .selected_idx
                .min(self.open_tabs_search.hits.len() - 1);
        }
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
                self.rebuild_open_tabs_search_hits();
                HostEffects::none()
            }
            OpenTabsSearchAction::ToggleAllWindows => {
                if !self.open_tabs_search.is_private_window {
                    self.open_tabs_search.all_windows = !self.open_tabs_search.all_windows;
                    self.open_tabs_search.selected_idx = 0;
                    self.open_tabs_search.selection_rev =
                        self.open_tabs_search.selection_rev.wrapping_add(1);
                    self.rebuild_open_tabs_search_hits();
                }
                HostEffects::none()
            }
            OpenTabsSearchAction::StepNext => {
                let len = self.open_tabs_search.hits.len();
                if len > 0 {
                    self.open_tabs_search.selected_idx =
                        (self.open_tabs_search.selected_idx + 1) % len;
                    self.open_tabs_search.selection_rev =
                        self.open_tabs_search.selection_rev.wrapping_add(1);
                }
                HostEffects::none()
            }
            OpenTabsSearchAction::StepPrev => {
                let len = self.open_tabs_search.hits.len();
                if len > 0 {
                    self.open_tabs_search.selected_idx = if self.open_tabs_search.selected_idx == 0
                    {
                        len - 1
                    } else {
                        self.open_tabs_search.selected_idx - 1
                    };
                    self.open_tabs_search.selection_rev =
                        self.open_tabs_search.selection_rev.wrapping_add(1);
                }
                HostEffects::none()
            }
            OpenTabsSearchAction::PageDown => {
                let len = self.open_tabs_search.hits.len();
                if len > 0 {
                    self.open_tabs_search.selected_idx = self
                        .open_tabs_search
                        .selected_idx
                        .saturating_add(OPEN_TABS_SEARCH_PAGE_STEP)
                        .min(len - 1);
                    self.open_tabs_search.selection_rev =
                        self.open_tabs_search.selection_rev.wrapping_add(1);
                }
                HostEffects::none()
            }
            OpenTabsSearchAction::PageUp => {
                let len = self.open_tabs_search.hits.len();
                if len > 0 {
                    self.open_tabs_search.selected_idx = self
                        .open_tabs_search
                        .selected_idx
                        .saturating_sub(OPEN_TABS_SEARCH_PAGE_STEP);
                    self.open_tabs_search.selection_rev =
                        self.open_tabs_search.selection_rev.wrapping_add(1);
                }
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
