use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::feed::ContainerViewMode;
use crate::tab::{
    ClosedTabEntry, ClosedWindowEntry, MAX_CLOSED_TABS, MAX_CLOSED_WINDOWS, NavAction,
    ShellTabKind, TabBadge, TabId, TabNode, TabSubtree, TabTree, WindowTreeSnapshot,
};

/// Toolkit-free window dimensions and sidebar visibility persisted per workspace window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub width: f32,
    pub height: f32,
    pub sidebar_visible: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 840.0,
            sidebar_visible: true,
        }
    }
}

impl WindowGeometry {
    pub fn normalized(self) -> Self {
        Self {
            width: self.width.max(320.0),
            height: self.height.max(240.0),
            sidebar_visible: self.sidebar_visible,
        }
    }
}

/// Default maximum number of entries retained in a window's [`TabJumpList`].
pub const DEFAULT_MAX_TAB_JUMP_LIST_LEN: usize = 64;

/// Bounded, per-window ephemeral back/forward focus jump list of visited [`TabId`]s.
///
/// Mirrors [`crate::virtual_stream::StreamJumpList`] at the window tab level: every active-tab
/// transition records at the cursor tip (truncating any forward tail), while `Back`/`Forward`
/// jumps move the cursor without recording new entries. Closed or moved tabs are pruned and any
/// resulting adjacent duplicates are collapsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabJumpList {
    entries: Vec<TabId>,
    cursor: usize,
    max_len: usize,
}

impl Default for TabJumpList {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_TAB_JUMP_LIST_LEN)
    }
}

impl TabJumpList {
    pub fn new(max_len: usize) -> Self {
        Self {
            entries: Vec::new(),
            cursor: 0,
            max_len: max_len.max(1),
        }
    }

    pub fn entries(&self) -> &[TabId] {
        &self.entries
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn record(&mut self, tab_id: TabId) {
        if self.entries.get(self.cursor) == Some(&tab_id) {
            return;
        }
        if !self.entries.is_empty() {
            let keep = (self.cursor + 1).min(self.entries.len());
            self.entries.truncate(keep);
        }
        self.entries.push(tab_id);
        if self.entries.len() > self.max_len {
            let excess = self.entries.len() - self.max_len;
            self.entries.drain(0..excess);
        }
        self.cursor = self.entries.len().saturating_sub(1);
    }

    pub fn jump(&mut self, direction: HistoryDirection, steps: usize) -> Option<TabId> {
        if self.entries.is_empty() || steps == 0 {
            return None;
        }
        let old_cursor = self.cursor.min(self.entries.len() - 1);
        let new_cursor = match direction {
            HistoryDirection::Back => old_cursor.saturating_sub(steps),
            HistoryDirection::Forward => old_cursor
                .saturating_add(steps)
                .min(self.entries.len() - 1),
        };
        if new_cursor == old_cursor {
            return None;
        }
        self.cursor = new_cursor;
        self.entries.get(new_cursor).copied()
    }

    pub fn prune_removed(&mut self, mut is_live: impl FnMut(TabId) -> bool) {
        if self.entries.is_empty() {
            self.cursor = 0;
            return;
        }
        let old_cursor = self.cursor.min(self.entries.len() - 1);
        let mut kept: Vec<TabId> = Vec::with_capacity(self.entries.len());
        let mut last_idx_le_cursor: Option<usize> = None;

        for (idx, &tid) in self.entries.iter().enumerate() {
            if !is_live(tid) {
                continue;
            }
            if kept.last() == Some(&tid) {
                if idx <= old_cursor {
                    last_idx_le_cursor = Some(kept.len().saturating_sub(1));
                }
                continue;
            }
            let pos = kept.len();
            kept.push(tid);
            if idx <= old_cursor {
                last_idx_le_cursor = Some(pos);
            }
        }

        if kept.is_empty() {
            self.entries.clear();
            self.cursor = 0;
            return;
        }
        self.entries = kept;
        self.cursor = last_idx_le_cursor.unwrap_or(0).min(self.entries.len() - 1);
    }
}

/// Read-only state of a single window inside a [`WindowWorkspace`].
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceWindow<R> {
    tab_tree: TabTree<R>,
    pub geometry: WindowGeometry,
    tab_jump_list: TabJumpList,
    last_active_tab: Option<TabId>,
}

impl<R> WorkspaceWindow<R> {
    pub fn new(tab_tree: TabTree<R>, geometry: WindowGeometry) -> Self {
        let mut tab_jump_list = TabJumpList::default();
        if let Some(active) = tab_tree.active_tab_id {
            tab_jump_list.record(active);
        }
        Self {
            tab_tree,
            geometry: geometry.normalized(),
            tab_jump_list,
            last_active_tab: None,
        }
    }

    pub fn tab_tree(&self) -> &TabTree<R> {
        &self.tab_tree
    }

    pub fn tab_jump_list(&self) -> &TabJumpList {
        &self.tab_jump_list
    }

    pub fn last_active_tab(&self) -> Option<TabId> {
        self.last_active_tab
    }

    fn sync_focus_history(&mut self, prev_active: Option<TabId>, record_jump: bool) {
        let nodes = &self.tab_tree.nodes;
        self.tab_jump_list.prune_removed(|id| nodes.contains_key(&id));
        if self
            .last_active_tab
            .is_some_and(|id| !nodes.contains_key(&id))
        {
            self.last_active_tab = None;
        }
        let cur_active = self.tab_tree.active_tab_id;
        if cur_active != prev_active {
            if let Some(prev) = prev_active
                && nodes.contains_key(&prev)
            {
                self.last_active_tab = Some(prev);
            }
            if record_jump && let Some(next) = cur_active {
                self.tab_jump_list.record(next);
            }
        } else if self.tab_jump_list.entries().is_empty()
            && let Some(cur) = cur_active
        {
            self.tab_jump_list.record(cur);
        }
    }

    pub fn is_private_window(&self) -> bool {
        self.tab_tree.is_private_window
    }

    pub fn active_tab_id(&self) -> Option<TabId> {
        self.tab_tree.active_tab_id
    }

    pub fn active_tab(&self) -> Option<&TabNode<R>> {
        self.tab_tree.get_active_tab()
    }

    /// Formats the OS window title for this browser window from `app_name`, `is_private_window`,
    /// and the currently active tab's title and privacy state.
    pub fn window_title(&self, app_name: &str) -> String {
        let prefix = if self.tab_tree.is_private_window {
            format!("{app_name} [Private]")
        } else {
            app_name.to_string()
        };
        if let Some(tab) = self.tab_tree.get_active_tab() {
            let t = tab.title.trim();
            if !t.is_empty() {
                if tab.is_private && !self.tab_tree.is_private_window {
                    return format!("{prefix} - [Private] {t}");
                }
                return format!("{prefix} - {t}");
            }
        }
        prefix
    }
}

/// Borrowed view of closed-tab and closed-window stacks scoped to regular or private browsing.
#[derive(Debug)]
pub struct ClosedHistorySlice<'a, R> {
    pub tabs: &'a [ClosedTabEntry<R>],
    pub windows: &'a [ClosedWindowEntry<R>],
    pub is_private_scope: bool,
}

impl<R> Clone for ClosedHistorySlice<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R> Copy for ClosedHistorySlice<'_, R> {}

/// Target position for [`WindowWorkspace::move_subtree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtreeDropPos {
    Before(TabId),
    Into(TabId),
    After(TabId),
    RootEnd,
}

/// Relative focus movement within a window's [`TabTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabStep {
    NextVisible,
    PrevVisible,
    Parent,
    FirstChild,
    PrevSibling,
    NextSibling,
}

/// Structural reordering or indentation change within a window's [`TabTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeArrange {
    MoveUp(TabId),
    MoveDown(TabId),
    IncreaseIndent(TabId),
    DecreaseIndent(TabId),
    PromoteChildren(TabId),
}

/// Direction for per-tab [`crate::tab::RouteHistory`] navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryDirection {
    Back,
    Forward,
}

/// Pruning operations on closed-tab and closed-window history stacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryPruneOp {
    DeleteClosedTab(usize),
    ClearClosedTabs,
    DeleteClosedWindow(usize),
    ClearClosedWindows,
    ClearAll,
}

/// Single-tab or intra-tree mutation dispatched through [`WindowWorkspace::modify_tab`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabModifyOp<R> {
    Select(TabId),
    Step(TabStep),
    StepTabJumpList {
        direction: HistoryDirection,
        steps: usize,
    },
    SwitchLastActiveTab,
    Arrange(TreeArrange),
    ToggleCollapse(TabId),
    SetCollapsed {
        tab_id: TabId,
        collapsed: bool,
    },
    CollapseOrSelectParent,
    ExpandOrSelectChild,
    Rename {
        tab_id: TabId,
        title: String,
    },
    SetBadge {
        tab_id: TabId,
        badge: TabBadge,
    },
    SetContainerViewMode {
        tab_id: TabId,
        mode: ContainerViewMode,
    },
    /// Toggles `tab_id` in `TabSelection` (`Ctrl/Cmd+Click` semantics).
    ToggleTabSelection(TabId),
    /// Toggles the active tab in/out of `TabSelection` (`Ctrl+Alt+Shift+Space`).
    ToggleActiveTabSelection,
    /// Selects inclusive visible range from anchor to `tab_id` (`Shift+Click`).
    SelectTabRangeTo(TabId),
    /// Steps active tab (`Next`/`Prev`) and extends `TabSelection` inclusively from anchor.
    StepExtendSelection(TabStep),
    /// Selects all currently visible sidebar tabs.
    SelectAllVisibleTabs,
    /// Clears `TabSelection` and anchor.
    ClearTabSelection,
    StepHistory {
        tab_id: TabId,
        direction: HistoryDirection,
    },
    UpdateRouteInPlace {
        tab_id: TabId,
        title: Option<String>,
        kind: ShellTabKind<R>,
        record_history: bool,
    },
    AddBlankTab {
        parent_id: Option<TabId>,
        force_private: bool,
        select: bool,
    },
    AddContainer {
        parent_id: Option<TabId>,
        title: String,
        select: bool,
    },
    AddTab {
        parent_id: Option<TabId>,
        title: String,
        kind: ShellTabKind<R>,
        force_private: bool,
        select: bool,
    },
}

/// Causal side-effect descriptor returned by every [`WindowWorkspace`] mutation so the UI shell
/// and plugin router reconcile tab lifecycles, OS windows, and session persistence in one pass.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct WorkspaceEffects<W, R> {
    pub opened_windows: Vec<(W, WindowGeometry)>,
    pub closed_windows: Vec<W>,
    pub focused_window: Option<W>,
    pub stashed_tabs: Vec<(TabId, Option<R>, bool)>,
    pub discarded_tabs: Vec<TabId>,
    pub closed_history_changed: bool,
    pub last_private_window_closed: bool,
    pub all_private_closed: bool,
    pub restored_tabs: Vec<(W, TabId, R, bool)>,
    pub session_loaded_windows: Vec<W>,
    pub activated_tabs: Vec<(W, TabId, ShellTabKind<R>, bool)>,
    pub restored_history_scrolls: Vec<(TabId, f32)>,
    pub background_opened_tabs: Vec<(W, TabId, R, bool)>,
    pub dirty_containers: Vec<(W, TabId, bool)>,
    pub matched_existing_tab: Option<TabId>,
    pub affected_tab: Option<TabId>,
    pub session_dirty: bool,
}

impl<W, R> Default for WorkspaceEffects<W, R> {
    fn default() -> Self {
        Self {
            opened_windows: Vec::new(),
            closed_windows: Vec::new(),
            focused_window: None,
            stashed_tabs: Vec::new(),
            discarded_tabs: Vec::new(),
            closed_history_changed: false,
            last_private_window_closed: false,
            all_private_closed: false,
            restored_tabs: Vec::new(),
            session_loaded_windows: Vec::new(),
            activated_tabs: Vec::new(),
            restored_history_scrolls: Vec::new(),
            background_opened_tabs: Vec::new(),
            dirty_containers: Vec::new(),
            matched_existing_tab: None,
            affected_tab: None,
            session_dirty: false,
        }
    }
}

impl<W: Copy + Eq, R> WorkspaceEffects<W, R> {
    pub fn merge(&mut self, other: Self) {
        self.opened_windows.extend(other.opened_windows);
        self.closed_windows.extend(other.closed_windows);
        if other.focused_window.is_some() {
            self.focused_window = other.focused_window;
        }
        self.stashed_tabs.extend(other.stashed_tabs);
        self.discarded_tabs.extend(other.discarded_tabs);
        self.closed_history_changed |= other.closed_history_changed;
        self.last_private_window_closed |= other.last_private_window_closed;
        self.all_private_closed |= other.all_private_closed;
        self.restored_tabs.extend(other.restored_tabs);
        for wid in other.session_loaded_windows {
            if !self.session_loaded_windows.contains(&wid) {
                self.session_loaded_windows.push(wid);
            }
        }
        self.activated_tabs.extend(other.activated_tabs);
        self.background_opened_tabs
            .extend(other.background_opened_tabs);
        for (wid, cid, is_priv) in other.dirty_containers {
            if !self
                .dirty_containers
                .iter()
                .any(|&(w, c, _)| w == wid && c == cid)
            {
                self.dirty_containers.push((wid, cid, is_priv));
            }
        }
        if other.matched_existing_tab.is_some() {
            self.matched_existing_tab = other.matched_existing_tab;
        }
        if other.affected_tab.is_some() {
            self.affected_tab = other.affected_tab;
        }
        self.session_dirty |= other.session_dirty;
    }

    pub fn rekey_window(&mut self, old_id: W, new_id: W) {
        if old_id == new_id {
            return;
        }
        for (wid, _) in &mut self.opened_windows {
            if *wid == old_id {
                *wid = new_id;
            }
        }
        for wid in &mut self.closed_windows {
            if *wid == old_id {
                *wid = new_id;
            }
        }
        if self.focused_window == Some(old_id) {
            self.focused_window = Some(new_id);
        }
        for (wid, _, _, _) in &mut self.restored_tabs {
            if *wid == old_id {
                *wid = new_id;
            }
        }
        for wid in &mut self.session_loaded_windows {
            if *wid == old_id {
                *wid = new_id;
            }
        }
        for (wid, _, _, _) in &mut self.activated_tabs {
            if *wid == old_id {
                *wid = new_id;
            }
        }
        for (wid, _, _, _) in &mut self.background_opened_tabs {
            if *wid == old_id {
                *wid = new_id;
            }
        }
        for (wid, _, _) in &mut self.dirty_containers {
            if *wid == old_id {
                *wid = new_id;
            }
        }
    }
}

fn default_empty_vec<T>() -> Vec<T> {
    Vec::new()
}

/// Top-level persisted multi-window session format (`session.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct WorkspaceSession<R> {
    pub windows: Vec<WindowTreeSnapshot<R>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused_window_index: Option<usize>,
    #[serde(default = "default_empty_vec", skip_serializing_if = "Vec::is_empty")]
    pub closed_tabs: Vec<ClosedTabEntry<R>>,
    #[serde(default = "default_empty_vec", skip_serializing_if = "Vec::is_empty")]
    pub closed_windows: Vec<ClosedWindowEntry<R>>,
}

/// Multi-window browser workspace owning window order, focus, monotonic [`TabId`] allocation,
/// regular and private closed-tab/window stacks, and clean [`WorkspaceSession`] persistence.
#[derive(Debug, Clone)]
pub struct WindowWorkspace<W: Copy + Eq + Hash, R> {
    windows: HashMap<W, WorkspaceWindow<R>>,
    window_order: Vec<W>,
    focused_id: Option<W>,
    next_tab_id: u64,
    closed_tabs: Vec<ClosedTabEntry<R>>,
    closed_windows: Vec<ClosedWindowEntry<R>>,
    private_closed_tabs: Vec<ClosedTabEntry<R>>,
    private_closed_windows: Vec<ClosedWindowEntry<R>>,
}

impl<W: Copy + Eq + Hash, R> Default for WindowWorkspace<W, R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W: Copy + Eq + Hash, R> WindowWorkspace<W, R> {
    pub fn new() -> Self {
        Self {
            windows: HashMap::new(),
            window_order: Vec::new(),
            focused_id: None,
            next_tab_id: 1,
            closed_tabs: Vec::new(),
            closed_windows: Vec::new(),
            private_closed_tabs: Vec::new(),
            private_closed_windows: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    pub fn contains_window(&self, id: W) -> bool {
        self.windows.contains_key(&id)
    }

    pub fn window(&self, id: W) -> Option<&WorkspaceWindow<R>> {
        self.windows.get(&id)
    }

    pub fn focused_id(&self) -> Option<W> {
        self.focused_id
    }

    pub fn focused_window(&self) -> Option<&WorkspaceWindow<R>> {
        self.focused_id.and_then(|id| self.windows.get(&id))
    }

    pub fn primary_id(&self) -> Option<W> {
        self.window_order.first().copied()
    }

    pub fn window_ids(&self) -> &[W] {
        &self.window_order
    }

    pub fn next_tab_id(&self) -> u64 {
        self.next_tab_id
    }

    pub fn iter_windows(&self) -> impl Iterator<Item = (W, &WorkspaceWindow<R>)> {
        self.window_order
            .iter()
            .filter_map(|&wid| self.windows.get(&wid).map(|w| (wid, w)))
    }

    pub fn window_containing_tab(&self, tab_id: TabId) -> Option<W> {
        self.window_order.iter().copied().find(|wid| {
            self.windows
                .get(wid)
                .is_some_and(|w| w.tab_tree.nodes.contains_key(&tab_id))
        })
    }

    pub fn get_tab(&self, tab_id: TabId) -> Option<&TabNode<R>> {
        for wid in &self.window_order {
            if let Some(win) = self.windows.get(wid)
                && let Some(node) = win.tab_tree.nodes.get(&tab_id)
            {
                return Some(node);
            }
        }
        None
    }

    pub fn get_tab_with_window(&self, tab_id: TabId) -> Option<(W, &TabNode<R>, bool)> {
        for &wid in &self.window_order {
            if let Some(win) = self.windows.get(&wid)
                && let Some(node) = win.tab_tree.nodes.get(&tab_id)
            {
                let is_priv = win.tab_tree.is_private_window || node.is_private;
                return Some((wid, node, is_priv));
            }
        }
        None
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.get_tab_with_window(tab_id)
            .is_some_and(|(_, _, is_priv)| is_priv)
    }

    pub fn is_tab_active_in_window(&self, tab_id: TabId) -> bool {
        self.get_tab_with_window(tab_id).is_some_and(|(wid, _, _)| {
            self.windows
                .get(&wid)
                .is_some_and(|w| w.tab_tree.active_tab_id == Some(tab_id))
        })
    }

    /// Toggles the persisted `watched` flag on `tab_id`, returning its new state if found.
    pub fn toggle_tab_watched(&mut self, tab_id: TabId) -> Option<bool> {
        let wid = self.window_containing_tab(tab_id)?;
        self.windows
            .get_mut(&wid)?
            .tab_tree
            .toggle_tab_watched(tab_id)
    }

    /// Sets the persisted `watched` flag on `tab_id`, returning `true` if the value changed.
    pub fn set_tab_watched(&mut self, tab_id: TabId, watched: bool) -> bool {
        let Some(wid) = self.window_containing_tab(tab_id) else {
            return false;
        };
        self.windows
            .get_mut(&wid)
            .is_some_and(|w| w.tab_tree.set_tab_watched(tab_id, watched))
    }

    /// Returns `true` if `tab_id` itself is watched or any ancestor Container is watched.
    pub fn is_tab_effectively_watched(&self, tab_id: TabId) -> bool {
        let Some(wid) = self.window_containing_tab(tab_id) else {
            return false;
        };
        self.windows
            .get(&wid)
            .is_some_and(|w| w.tab_tree.is_tab_effectively_watched(tab_id))
    }

    pub fn container_descendants(&self, container_id: TabId) -> Vec<(TabId, &R, &str, bool)> {
        let Some(wid) = self.window_containing_tab(container_id) else {
            return Vec::new();
        };
        let Some(win) = self.windows.get(&wid) else {
            return Vec::new();
        };
        let mut ids = Vec::new();
        win.tab_tree.collect_descendants(container_id, &mut ids);
        ids.into_iter()
            .filter_map(|cid| {
                let node = win.tab_tree.nodes.get(&cid)?;
                let route = node.kind.as_view()?;
                let is_priv = win.tab_tree.is_private_window || node.is_private;
                Some((cid, route, node.title.as_str(), is_priv))
            })
            .collect()
    }

    pub fn closed_history(&self, wid: Option<W>) -> ClosedHistorySlice<'_, R> {
        let is_private_scope = wid
            .or(self.focused_id)
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|w| w.tab_tree.is_private_context(None));
        if is_private_scope {
            ClosedHistorySlice {
                tabs: &self.private_closed_tabs,
                windows: &self.private_closed_windows,
                is_private_scope: true,
            }
        } else {
            ClosedHistorySlice {
                tabs: &self.closed_tabs,
                windows: &self.closed_windows,
                is_private_scope: false,
            }
        }
    }

    pub fn closed_tabs(&self) -> &[ClosedTabEntry<R>] {
        &self.closed_tabs
    }

    /// Updates the `scroll_y_px` recorded on the most recent back or forward `RouteHistoryEntry`
    /// for `tab_id` inside window `wid`.
    pub fn set_latest_history_scroll_y(
        &mut self,
        wid: W,
        tab_id: TabId,
        forward_stack: bool,
        scroll_y: f32,
    ) where
        R: Clone,
    {
        if let Some(win) = self.windows.get_mut(&wid) {
            win.tab_tree
                .set_latest_history_scroll_y(tab_id, forward_stack, scroll_y);
        }
    }

    pub fn closed_windows(&self) -> &[ClosedWindowEntry<R>] {
        &self.closed_windows
    }

    pub fn private_closed_tabs(&self) -> &[ClosedTabEntry<R>] {
        &self.private_closed_tabs
    }

    pub fn private_closed_windows(&self) -> &[ClosedWindowEntry<R>] {
        &self.private_closed_windows
    }

    pub fn retained_closed_tab_ids(&self) -> HashSet<TabId> {
        let mut retained = HashSet::new();
        for entry in self
            .closed_tabs
            .iter()
            .chain(self.private_closed_tabs.iter())
        {
            for node in &entry.subtree.nodes {
                retained.insert(node.id);
            }
        }
        for win_entry in self
            .closed_windows
            .iter()
            .chain(self.private_closed_windows.iter())
        {
            for &id in win_entry.window.nodes.keys() {
                retained.insert(id);
            }
        }
        retained
    }

    pub fn all_live_tab_ids(&self) -> HashSet<TabId> {
        let mut ids = HashSet::new();
        for win in self.windows.values() {
            ids.extend(win.tab_tree.nodes.keys().copied());
        }
        ids
    }

    pub fn all_private_live_tab_ids(&self) -> HashSet<TabId> {
        let mut ids = HashSet::new();
        for win in self.windows.values() {
            for (&tid, node) in &win.tab_tree.nodes {
                if win.tab_tree.is_private_window || node.is_private {
                    ids.insert(tid);
                }
            }
        }
        ids
    }

    pub fn has_any_open_private_window(&self) -> bool {
        self.windows.values().any(|w| w.tab_tree.is_private_window)
    }

    pub fn has_any_private_context(&self) -> bool {
        self.windows
            .values()
            .any(|w| w.tab_tree.has_any_private_tabs())
    }

    fn sync_next_tab_id(&mut self) {
        let mut max_next = self.next_tab_id;
        for win in self.windows.values() {
            max_next = max_next.max(win.tab_tree.next_id_value());
        }
        for entry in self
            .closed_tabs
            .iter()
            .chain(self.private_closed_tabs.iter())
        {
            for node in &entry.subtree.nodes {
                max_next = max_next.max(node.id + 1);
            }
        }
        for win_entry in self
            .closed_windows
            .iter()
            .chain(self.private_closed_windows.iter())
        {
            for &id in win_entry.window.nodes.keys() {
                max_next = max_next.max(id + 1);
            }
        }
        self.next_tab_id = max_next;
        for win in self.windows.values_mut() {
            win.tab_tree.bump_next_id(self.next_tab_id);
        }
    }

    pub fn rekey_window(&mut self, old_id: W, new_id: W) -> bool {
        if old_id == new_id {
            return self.windows.contains_key(&old_id);
        }
        let Some(state) = self.windows.remove(&old_id) else {
            return false;
        };
        if let Some(pos) = self.window_order.iter().position(|&id| id == old_id) {
            self.window_order[pos] = new_id;
        } else {
            self.window_order.push(new_id);
        }
        if self.focused_id == Some(old_id) {
            self.focused_id = Some(new_id);
        }
        self.windows.insert(new_id, state);
        true
    }

    pub fn focus_window(&mut self, wid: W) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        if self.windows.contains_key(&wid) {
            let changed = self.focused_id != Some(wid);
            self.focused_id = Some(wid);
            if changed {
                fx.focused_window = Some(wid);
            }
        }
        fx
    }

    pub fn set_window_geometry(
        &mut self,
        wid: W,
        geometry: WindowGeometry,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        if let Some(win) = self.windows.get_mut(&wid) {
            let norm = geometry.normalized();
            if win.geometry != norm {
                win.geometry = norm;
                if !win.is_private_window() {
                    fx.session_dirty = true;
                }
            }
        }
        fx
    }

    pub fn toggle_sidebar(&mut self, wid: W) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        if let Some(win) = self.windows.get_mut(&wid) {
            win.geometry.sidebar_visible = !win.geometry.sidebar_visible;
            if !win.is_private_window() {
                fx.session_dirty = true;
            }
        }
        fx
    }

    pub fn ensure_sidebar_visible(&mut self, wid: W) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        if let Some(win) = self.windows.get_mut(&wid)
            && !win.geometry.sidebar_visible
        {
            win.geometry.sidebar_visible = true;
            if !win.is_private_window() {
                fx.session_dirty = true;
            }
        }
        fx
    }

    pub fn prune_closed_history(
        &mut self,
        in_scope_of: Option<W>,
        op: HistoryPruneOp,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let is_priv = in_scope_of
            .or(self.focused_id)
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|w| w.tab_tree.is_private_context(None));

        match op {
            HistoryPruneOp::DeleteClosedTab(idx) => {
                let stack = if is_priv {
                    &mut self.private_closed_tabs
                } else {
                    &mut self.closed_tabs
                };
                if idx < stack.len() {
                    stack.remove(idx);
                    fx.closed_history_changed = true;
                    if !is_priv {
                        fx.session_dirty = true;
                    }
                }
            }
            HistoryPruneOp::ClearClosedTabs => {
                let stack = if is_priv {
                    &mut self.private_closed_tabs
                } else {
                    &mut self.closed_tabs
                };
                if !stack.is_empty() {
                    stack.clear();
                    fx.closed_history_changed = true;
                    if !is_priv {
                        fx.session_dirty = true;
                    }
                }
            }
            HistoryPruneOp::DeleteClosedWindow(idx) => {
                let stack = if is_priv {
                    &mut self.private_closed_windows
                } else {
                    &mut self.closed_windows
                };
                if idx < stack.len() {
                    stack.remove(idx);
                    fx.closed_history_changed = true;
                    if !is_priv {
                        fx.session_dirty = true;
                    }
                }
            }
            HistoryPruneOp::ClearClosedWindows => {
                let stack = if is_priv {
                    &mut self.private_closed_windows
                } else {
                    &mut self.closed_windows
                };
                if !stack.is_empty() {
                    stack.clear();
                    fx.closed_history_changed = true;
                    if !is_priv {
                        fx.session_dirty = true;
                    }
                }
            }
            HistoryPruneOp::ClearAll => {
                if is_priv {
                    if !self.private_closed_tabs.is_empty()
                        || !self.private_closed_windows.is_empty()
                    {
                        self.private_closed_tabs.clear();
                        self.private_closed_windows.clear();
                        fx.closed_history_changed = true;
                    }
                } else if !self.closed_tabs.is_empty() || !self.closed_windows.is_empty() {
                    self.closed_tabs.clear();
                    self.closed_windows.clear();
                    fx.closed_history_changed = true;
                    fx.session_dirty = true;
                }
            }
        }
        fx
    }

    pub fn clear_all_closed_history_both_scopes(&mut self) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let had_regular = !self.closed_tabs.is_empty() || !self.closed_windows.is_empty();
        let had_private =
            !self.private_closed_tabs.is_empty() || !self.private_closed_windows.is_empty();
        self.closed_tabs.clear();
        self.closed_windows.clear();
        self.private_closed_tabs.clear();
        self.private_closed_windows.clear();
        if had_regular || had_private {
            fx.closed_history_changed = true;
        }
        if had_regular {
            fx.session_dirty = true;
        }
        fx
    }

    pub fn purge_all_private_state(&mut self) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        if !self.private_closed_tabs.is_empty() || !self.private_closed_windows.is_empty() {
            self.private_closed_tabs.clear();
            self.private_closed_windows.clear();
        }
        fx.closed_history_changed = true;
        fx.all_private_closed = true;
        fx
    }

    fn push_closed_tab_internal(&mut self, subtree: TabSubtree<R>, is_private_window: bool) {
        if !subtree.should_record_in_history() {
            return;
        }
        if subtree.is_private() || is_private_window {
            let mut priv_subtree = subtree;
            for node in &mut priv_subtree.nodes {
                node.is_private = true;
            }
            self.private_closed_tabs
                .retain(|entry| entry.subtree.root_id != priv_subtree.root_id);
            self.private_closed_tabs.push(ClosedTabEntry {
                subtree: priv_subtree,
            });
            while self.private_closed_tabs.len() > MAX_CLOSED_TABS {
                self.private_closed_tabs.remove(0);
            }
        } else {
            self.closed_tabs
                .retain(|entry| entry.subtree.root_id != subtree.root_id);
            self.closed_tabs.push(ClosedTabEntry { subtree });
            while self.closed_tabs.len() > MAX_CLOSED_TABS {
                self.closed_tabs.remove(0);
            }
        }
    }

    fn push_closed_window_internal(&mut self, snapshot: WindowTreeSnapshot<R>) {
        if !snapshot.has_meaningful_tabs() {
            return;
        }
        if snapshot.is_private() {
            self.private_closed_windows
                .push(ClosedWindowEntry { window: snapshot });
            while self.private_closed_windows.len() > MAX_CLOSED_WINDOWS {
                self.private_closed_windows.remove(0);
            }
        } else {
            self.closed_windows
                .push(ClosedWindowEntry { window: snapshot });
            while self.closed_windows.len() > MAX_CLOSED_WINDOWS {
                self.closed_windows.remove(0);
            }
        }
    }
}

impl<W: Copy + Eq + Hash, R: Clone> WindowWorkspace<W, R> {
    pub fn from_single_tree(
        wid: W,
        mut tree: TabTree<R>,
        geometry: WindowGeometry,
    ) -> (Self, WorkspaceEffects<W, R>) {
        let mut ws = Self::new();
        let next = tree.next_id_value().max(1);
        tree.bump_next_id(next);
        ws.next_tab_id = next;
        let geom = geometry.normalized();
        let is_priv_win = tree.is_private_window;
        let active_info = tree
            .get_active_tab()
            .map(|n| (n.id, n.kind.clone(), is_priv_win || n.is_private));

        ws.windows.insert(wid, WorkspaceWindow::new(tree, geom));
        ws.window_order.push(wid);
        ws.focused_id = Some(wid);

        let mut fx = WorkspaceEffects::default();
        fx.opened_windows.push((wid, geom));
        fx.focused_window = Some(wid);
        fx.session_loaded_windows.push(wid);
        if let Some((tid, kind, is_priv)) = active_info {
            fx.activated_tabs.push((wid, tid, kind, is_priv));
            fx.affected_tab = Some(tid);
        }
        (ws, fx)
    }

    pub fn open_window(
        &mut self,
        wid: W,
        mut tree: TabTree<R>,
        geometry: WindowGeometry,
        focus: bool,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let geom = geometry.normalized();
        let mut reserved = self.all_live_tab_ids();
        reserved.extend(self.retained_closed_tab_ids());
        let mut next = self.next_tab_id.max(tree.next_id_value());
        tree.remap_colliding_ids(&reserved, &mut next);
        self.next_tab_id = next;

        let is_priv_win = tree.is_private_window;
        let active_info = tree
            .get_active_tab()
            .map(|n| (n.id, n.kind.clone(), is_priv_win || n.is_private));

        if !self.window_order.contains(&wid) {
            self.window_order.push(wid);
        }
        self.windows.insert(wid, WorkspaceWindow::new(tree, geom));
        self.sync_next_tab_id();

        fx.opened_windows.push((wid, geom));
        if focus || self.focused_id.is_none() {
            self.focused_id = Some(wid);
            fx.focused_window = Some(wid);
        }
        if let Some((tid, kind, is_priv)) = active_info {
            fx.activated_tabs.push((wid, tid, kind, is_priv));
            fx.affected_tab = Some(tid);
        }
        if !is_priv_win {
            fx.session_dirty = true;
        }
        fx
    }

    pub fn close_window(&mut self, wid: W) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let had_private_win_before = self.has_any_open_private_window();
        let had_private_ctx_before = self.has_any_private_context();

        let Some(closed_win) = self.windows.remove(&wid) else {
            return fx;
        };
        self.window_order.retain(|&id| id != wid);
        if self.focused_id == Some(wid) {
            self.focused_id = self.window_order.last().copied();
            fx.focused_window = self.focused_id;
        }

        fx.closed_windows.push(wid);
        let is_priv_win = closed_win.tab_tree.is_private_window;
        let mut sorted_ids: Vec<TabId> = closed_win.tab_tree.nodes.keys().copied().collect();
        sorted_ids.sort_unstable();
        for tid in sorted_ids {
            if let Some(node) = closed_win.tab_tree.nodes.get(&tid) {
                let is_priv = is_priv_win || node.is_private;
                fx.stashed_tabs
                    .push((tid, node.kind.as_view().cloned(), is_priv));
            }
        }

        let snap = closed_win.tab_tree.to_window_snapshot(
            closed_win.geometry.width.round().max(320.0) as u32,
            closed_win.geometry.height.round().max(240.0) as u32,
            closed_win.geometry.sidebar_visible,
        );
        self.push_closed_window_internal(snap);
        fx.closed_history_changed = true;
        self.sync_next_tab_id();

        let last_private_win = had_private_win_before && !self.has_any_open_private_window();
        let last_private_ctx = had_private_ctx_before && !self.has_any_private_context();
        if last_private_win {
            self.private_closed_tabs.clear();
            self.private_closed_windows.clear();
            fx.last_private_window_closed = true;
            fx.closed_history_changed = true;
        }
        if (last_private_win || last_private_ctx) && !self.has_any_private_context() {
            self.private_closed_tabs.clear();
            self.private_closed_windows.clear();
            fx.all_private_closed = true;
            fx.closed_history_changed = true;
        }
        if !is_priv_win {
            fx.session_dirty = true;
        }
        fx
    }

    pub fn close_tab(&mut self, tab_id: TabId) -> WorkspaceEffects<W, R> {
        let fx = self.close_tab_internal(tab_id);
        for win in self.windows.values_mut() {
            win.tab_tree.prune_tab_selection();
        }
        fx
    }

    /// Closes multiple tabs (deduplicated to maximal roots in reverse order so `Ctrl+Shift+t`
    /// restores them in top-to-bottom order) and clears `TabSelection`.
    pub fn close_tabs(&mut self, ids: &[TabId]) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some(&first) = ids.first() else {
            return fx;
        };
        let Some(src_wid) = self.window_containing_tab(first) else {
            return fx;
        };
        let (prev_active, roots) = match self.windows.get(&src_wid) {
            Some(w) => (w.tab_tree.active_tab_id, w.tab_tree.maximal_roots_from(ids)),
            None => return fx,
        };
        if roots.is_empty() {
            return fx;
        }
        if let Some(win) = self.windows.get_mut(&src_wid) {
            win.tab_tree.clear_tab_selection();
        }
        for tid in roots.into_iter().rev() {
            fx.merge(self.close_tab_internal(tid));
        }
        self.finalize_batch_close_effects(src_wid, prev_active, None, &mut fx);
        for win in self.windows.values_mut() {
            win.tab_tree.prune_tab_selection();
        }
        fx
    }

    fn close_tab_internal(&mut self, tab_id: TabId) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some(wid) = self.window_containing_tab(tab_id) else {
            return fx;
        };

        let (subtree_opt, prev_active, is_priv_win, is_win_empty) =
            if let Some(win) = self.windows.get_mut(&wid) {
                let prev = win.tab_tree.active_tab_id;
                let sub = win.tab_tree.extract_subtree(tab_id);
                let priv_w = win.tab_tree.is_private_window;
                let empty = win.tab_tree.nodes.is_empty();
                (sub, prev, priv_w, empty)
            } else {
                return fx;
            };

        let Some(subtree) = subtree_opt else {
            return fx;
        };

        let is_priv_subtree = is_priv_win || subtree.is_private();
        let will_record = subtree.should_record_in_history();
        for node in &subtree.nodes {
            let is_priv = is_priv_subtree || node.is_private;
            fx.stashed_tabs
                .push((node.id, node.kind.as_view().cloned(), is_priv));
            if !will_record {
                fx.discarded_tabs.push(node.id);
            }
        }
        self.push_closed_tab_internal(subtree, is_priv_win);
        fx.closed_history_changed = true;

        if is_win_empty && self.windows.len() > 1 {
            let close_win_fx = self.close_window(wid);
            fx.merge(close_win_fx);
            return fx;
        }

        if is_win_empty {
            self.sync_next_tab_id();
            if let Some(win) = self.windows.get_mut(&wid) {
                win.tab_tree.bump_next_id(self.next_tab_id);
                let blank_id = if win.tab_tree.is_private_window {
                    win.tab_tree
                        .add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank)
                } else {
                    win.tab_tree
                        .add_tab(None, "New Tab".to_string(), ShellTabKind::Blank)
                };
                win.sync_focus_history(prev_active, true);
                fx.affected_tab = Some(blank_id);
            }
            self.sync_next_tab_id();
        } else if let Some(win) = self.windows.get_mut(&wid) {
            win.sync_focus_history(prev_active, true);
            if let Some(act_node) = win.tab_tree.get_active_tab() {
                let act_priv = win.tab_tree.is_private_window || act_node.is_private;
                if Some(act_node.id) != prev_active {
                    fx.activated_tabs
                        .push((wid, act_node.id, act_node.kind.clone(), act_priv));
                } else if act_node.is_container() {
                    fx.dirty_containers.push((wid, act_node.id, act_priv));
                }
            }
        }

        if !is_priv_win {
            fx.session_dirty = true;
        }
        self.sync_next_tab_id();
        fx
    }

    /// Closes all direct child subtrees under `parent_id` while keeping `parent_id` itself open.
    /// Direct children are closed in reverse sibling order so repeated `ReopenClosedTab` restores
    /// them in their original order.
    pub fn close_child_tabs(&mut self, parent_id: TabId) -> WorkspaceEffects<W, R> {
        let Some(wid) = self.window_containing_tab(parent_id) else {
            return WorkspaceEffects::default();
        };
        let (prev_active, child_ids) = match self.windows.get(&wid) {
            Some(win) => {
                let children: Vec<TabId> = win
                    .tab_tree
                    .nodes
                    .get(&parent_id)
                    .map(|n| n.children.iter().copied().rev().collect())
                    .unwrap_or_default();
                (win.tab_tree.active_tab_id, children)
            }
            None => return WorkspaceEffects::default(),
        };
        if child_ids.is_empty() {
            return WorkspaceEffects::default();
        }

        let mut fx = WorkspaceEffects::default();
        for child_id in child_ids {
            if self.window_containing_tab(child_id) == Some(wid) {
                let child_fx = self.close_tab(child_id);
                fx.merge(child_fx);
            }
        }
        self.finalize_batch_close_effects(wid, prev_active, Some(parent_id), &mut fx);
        fx
    }

    /// Closes all 404'd (`badge.alert_label == "404"`) tabs within `root_id`'s subtree (including
    /// `root_id` itself if 404'd), promoting any live (non-404) child tabs up one level so live
    /// descendants stay open.
    pub fn close_subtree_dead_tabs(&mut self, root_id: TabId) -> WorkspaceEffects<W, R> {
        let Some(wid) = self.window_containing_tab(root_id) else {
            return WorkspaceEffects::default();
        };
        let (prev_active, dead_ids) = match self.windows.get(&wid) {
            Some(win) => (
                win.tab_tree.active_tab_id,
                win.tab_tree.dead_tabs_post_order_in_subtree(root_id),
            ),
            None => return WorkspaceEffects::default(),
        };
        self.close_dead_tab_ids_in_window(wid, prev_active, Some(root_id), &dead_ids)
    }

    /// Closes all 404'd (`badge.alert_label == "404"`) tabs across `wid`, promoting any live
    /// (non-404) child tabs up one level so live descendants stay open.
    pub fn close_window_dead_tabs(&mut self, wid: W) -> WorkspaceEffects<W, R> {
        let (prev_active, dead_ids) = match self.windows.get(&wid) {
            Some(win) => (
                win.tab_tree.active_tab_id,
                win.tab_tree.dead_tabs_post_order_in_tree(),
            ),
            None => return WorkspaceEffects::default(),
        };
        self.close_dead_tab_ids_in_window(wid, prev_active, None, &dead_ids)
    }

    fn close_dead_tab_ids_in_window(
        &mut self,
        wid: W,
        prev_active: Option<TabId>,
        scope_root: Option<TabId>,
        dead_ids: &[TabId],
    ) -> WorkspaceEffects<W, R> {
        if dead_ids.is_empty() {
            return WorkspaceEffects::default();
        }
        let mut fx = WorkspaceEffects::default();
        for &dead_id in dead_ids {
            if self.window_containing_tab(dead_id) != Some(wid) {
                continue;
            }
            if let Some(win) = self.windows.get_mut(&wid) {
                win.tab_tree.promote_direct_children(dead_id);
            }
            let step_fx = self.close_tab(dead_id);
            fx.merge(step_fx);
        }
        self.finalize_batch_close_effects(wid, prev_active, scope_root, &mut fx);
        fx
    }

    fn finalize_batch_close_effects(
        &self,
        wid: W,
        prev_active: Option<TabId>,
        scope_root: Option<TabId>,
        fx: &mut WorkspaceEffects<W, R>,
    ) {
        fx.activated_tabs
            .retain(|&(w, tid, _, _)| self.window_containing_tab(tid) == Some(w));
        fx.dirty_containers
            .retain(|&(w, cid, _)| self.window_containing_tab(cid) == Some(w));

        if let Some(win) = self.windows.get(&wid) {
            if let Some(act_node) = win.tab_tree.get_active_tab() {
                let act_priv = win.tab_tree.is_private_window || act_node.is_private;
                if Some(act_node.id) != prev_active {
                    fx.activated_tabs
                        .retain(|&(w, tid, _, _)| w != wid || tid == act_node.id);
                    if !fx
                        .activated_tabs
                        .iter()
                        .any(|&(w, tid, _, _)| w == wid && tid == act_node.id)
                    {
                        fx.activated_tabs.push((
                            wid,
                            act_node.id,
                            act_node.kind.clone(),
                            act_priv,
                        ));
                    }
                    fx.affected_tab = Some(act_node.id);
                } else {
                    fx.activated_tabs.retain(|&(w, _, _, _)| w != wid);
                    if act_node.is_container()
                        && !fx
                            .dirty_containers
                            .iter()
                            .any(|&(w, cid, _)| w == wid && cid == act_node.id)
                    {
                        fx.dirty_containers.push((wid, act_node.id, act_priv));
                    }
                }
            }
            if let Some(root_id) = scope_root
                && let Some(root_node) = win.tab_tree.nodes.get(&root_id)
                && root_node.is_container()
                && !fx
                    .dirty_containers
                    .iter()
                    .any(|&(w, cid, _)| w == wid && cid == root_id)
            {
                let root_priv = win.tab_tree.is_private_window || root_node.is_private;
                fx.dirty_containers.push((wid, root_id, root_priv));
            }
        }
    }

    pub fn reopen_closed_tab(
        &mut self,
        wid: W,
        index: Option<usize>,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some((is_priv_win, is_priv_ctx)) = self
            .windows
            .get(&wid)
            .map(|w| (w.tab_tree.is_private_window, w.tab_tree.is_private_context(None)))
        else {
            return fx;
        };

        let entry_opt = if is_priv_ctx {
            match index {
                Some(idx) if idx < self.private_closed_tabs.len() => {
                    Some(self.private_closed_tabs.remove(idx))
                }
                None => self
                    .private_closed_tabs
                    .pop()
                    .or_else(|| (!is_priv_win).then(|| self.closed_tabs.pop()).flatten()),
                _ => None,
            }
        } else {
            match index {
                Some(idx) if idx < self.closed_tabs.len() => Some(self.closed_tabs.remove(idx)),
                None => self.closed_tabs.pop(),
                _ => None,
            }
        };
        let Some(entry) = entry_opt else {
            return fx;
        };
        fx.closed_history_changed = true;

        let restored_ids: Vec<TabId> = entry.subtree.nodes.iter().map(|n| n.id).collect();
        let mut root_restored = None;
        if let Some(win) = self.windows.get_mut(&wid) {
            let prev_active = win.tab_tree.active_tab_id;
            win.tab_tree.bump_next_id(self.next_tab_id);
            root_restored = win.tab_tree.restore_closed_tab_entry(entry);
            win.sync_focus_history(prev_active, true);
        }
        self.sync_next_tab_id();

        if let Some(win) = self.windows.get(&wid) {
            let is_priv_win = win.tab_tree.is_private_window;
            for tid in restored_ids {
                if let Some(node) = win.tab_tree.nodes.get(&tid)
                    && let ShellTabKind::View(r) = &node.kind
                {
                    fx.restored_tabs
                        .push((wid, tid, r.clone(), is_priv_win || node.is_private));
                }
            }
            if let Some(root_id) = root_restored
                && let Some(act_node) = win.tab_tree.nodes.get(&root_id)
            {
                let act_priv = is_priv_win || act_node.is_private;
                fx.activated_tabs
                    .push((wid, root_id, act_node.kind.clone(), act_priv));
                fx.affected_tab = Some(root_id);
            }
            if !is_priv_win {
                fx.session_dirty = true;
            }
        }
        fx
    }

    pub fn reopen_closed_window(
        &mut self,
        in_scope_of: Option<W>,
        index: Option<usize>,
        alloc_win_id: impl FnOnce() -> W,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let is_priv_ctx = in_scope_of
            .or(self.focused_id)
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|w| w.tab_tree.is_private_context(None));

        let entry_opt = if is_priv_ctx {
            match index {
                Some(idx) if idx < self.private_closed_windows.len() => {
                    Some(self.private_closed_windows.remove(idx))
                }
                None => self.private_closed_windows.pop(),
                _ => None,
            }
        } else {
            match index {
                Some(idx) if idx < self.closed_windows.len() => {
                    Some(self.closed_windows.remove(idx))
                }
                None => self.closed_windows.pop(),
                _ => None,
            }
        };
        let Some(entry) = entry_opt else {
            return fx;
        };
        fx.closed_history_changed = true;

        let new_wid = alloc_win_id();
        let geom = WindowGeometry {
            width: (entry.window.width as f32).max(480.0),
            height: (entry.window.height as f32).max(360.0),
            sidebar_visible: entry.window.sidebar_visible,
        };
        let tree = TabTree::from_window_snapshot(entry.window, self.next_tab_id);
        let is_priv_win = tree.is_private_window;

        let mut sorted_ids: Vec<TabId> = tree.nodes.keys().copied().collect();
        sorted_ids.sort_unstable();
        for tid in sorted_ids {
            if let Some(node) = tree.nodes.get(&tid)
                && let ShellTabKind::View(r) = &node.kind
            {
                fx.restored_tabs
                    .push((new_wid, tid, r.clone(), is_priv_win || node.is_private));
            }
        }

        let open_fx = self.open_window(new_wid, tree, geom, true);
        fx.merge(open_fx);
        if !is_priv_ctx {
            fx.session_dirty = true;
        }
        fx
    }

    pub fn place_sibling_after(&mut self, wid: W, tab_id: TabId, sibling_id: TabId) -> bool {
        self.windows
            .get_mut(&wid)
            .is_some_and(|win| win.tab_tree.drop_after(tab_id, sibling_id))
    }

    pub fn move_subtree(
        &mut self,
        dragged_id: TabId,
        target_win: W,
        pos: SubtreeDropPos,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some(src_wid) = self.window_containing_tab(dragged_id) else {
            return fx;
        };
        if !self.windows.contains_key(&target_win) {
            return fx;
        }

        let focus_fx = self.focus_window(target_win);
        fx.merge(focus_fx);

        if src_wid == target_win {
            if let Some(win) = self.windows.get_mut(&target_win) {
                let moved = match pos {
                    SubtreeDropPos::Before(sib) => win.tab_tree.drop_before(dragged_id, sib),
                    SubtreeDropPos::Into(parent) => win.tab_tree.drop_into(dragged_id, parent),
                    SubtreeDropPos::After(sib) => win.tab_tree.drop_after(dragged_id, sib),
                    SubtreeDropPos::RootEnd => win.tab_tree.move_to_root_end(dragged_id),
                };
                if moved {
                    if let Some(act) = win.tab_tree.get_active_tab()
                        && act.is_container()
                    {
                        fx.dirty_containers.push((
                            target_win,
                            act.id,
                            win.tab_tree.is_private_window || act.is_private,
                        ));
                    }
                    if !win.is_private_window() {
                        fx.session_dirty = true;
                    }
                }
            }
            return fx;
        }

        // Cross-window subtree transfer
        let (subtree_opt, src_empty) = if let Some(src_win) = self.windows.get_mut(&src_wid) {
            let src_prev = src_win.tab_tree.active_tab_id;
            let sub = src_win.tab_tree.extract_subtree(dragged_id);
            let empty = src_win.tab_tree.nodes.is_empty();
            src_win.sync_focus_history(src_prev, true);
            (sub, empty)
        } else {
            (None, false)
        };
        let Some(subtree) = subtree_opt else {
            return fx;
        };

        if let Some(dst_win) = self.windows.get_mut(&target_win) {
            let dst_prev = dst_win.tab_tree.active_tab_id;
            dst_win.tab_tree.bump_next_id(self.next_tab_id);
            dst_win.tab_tree.insert_subtree(subtree, None, None);
            match pos {
                SubtreeDropPos::Before(sib) => {
                    dst_win.tab_tree.drop_before(dragged_id, sib);
                }
                SubtreeDropPos::Into(parent) => {
                    dst_win.tab_tree.drop_into(dragged_id, parent);
                }
                SubtreeDropPos::After(sib) => {
                    dst_win.tab_tree.drop_after(dragged_id, sib);
                }
                SubtreeDropPos::RootEnd => {
                    dst_win.tab_tree.move_to_root_end(dragged_id);
                }
            }
            dst_win.tab_tree.select_tab(dragged_id);
            dst_win.sync_focus_history(dst_prev, true);
            if let Some(node) = dst_win.tab_tree.nodes.get(&dragged_id) {
                let is_priv = dst_win.tab_tree.is_private_window || node.is_private;
                fx.activated_tabs
                    .push((target_win, dragged_id, node.kind.clone(), is_priv));
                fx.affected_tab = Some(dragged_id);
            }
        }
        self.sync_next_tab_id();

        if src_empty && self.windows.len() > 1 {
            let close_fx = self.close_window(src_wid);
            fx.merge(close_fx);
            if self.windows.contains_key(&target_win) {
                self.focused_id = Some(target_win);
                fx.focused_window = Some(target_win);
            }
        }
        fx.session_dirty = true;
        fx
    }

    pub fn tear_off_subtree(
        &mut self,
        id: TabId,
        alloc_win_id: impl FnOnce() -> W,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some(src_wid) = self.window_containing_tab(id) else {
            return fx;
        };
        let can_tear_off = self
            .windows
            .get(&src_wid)
            .is_some_and(|w| w.tab_tree.can_move_to_new_window(id));
        if !can_tear_off {
            return fx;
        }

        let (subtree_opt, geom, src_priv_win) =
            if let Some(src_win) = self.windows.get_mut(&src_wid) {
                let src_prev = src_win.tab_tree.active_tab_id;
                let g = src_win.geometry;
                let pw = src_win.tab_tree.is_private_window;
                let sub = src_win.tab_tree.extract_subtree(id);
                src_win.sync_focus_history(src_prev, true);
                (sub, g, pw)
            } else {
                return fx;
            };
        let Some(subtree) = subtree_opt else {
            return fx;
        };

        let make_private_win = src_priv_win || subtree.is_private();
        let mut new_tree = if make_private_win {
            TabTree::new_private_window()
        } else {
            TabTree::new()
        };
        new_tree.bump_next_id(self.next_tab_id);
        new_tree.insert_subtree(subtree, None, None);
        new_tree.select_tab(id);

        let new_wid = alloc_win_id();
        let open_fx = self.open_window(new_wid, new_tree, geom, true);
        fx.merge(open_fx);
        if !src_priv_win {
            fx.session_dirty = true;
        }
        fx
    }

    /// Moves one or more maximal selected subtrees (in visible tree order) to `(target_win, pos)`.
    /// Rejects cycle drops where `pos` targets any dragged tab or its descendants.
    pub fn move_subtrees(
        &mut self,
        dragged_ids: &[TabId],
        target_win: W,
        pos: SubtreeDropPos,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some(&first_id) = dragged_ids.first() else {
            return fx;
        };
        let Some(src_wid) = self.window_containing_tab(first_id) else {
            return fx;
        };
        if !self.windows.contains_key(&target_win) {
            return fx;
        }
        let roots = self
            .windows
            .get(&src_wid)
            .map(|w| w.tab_tree.maximal_roots_from(dragged_ids))
            .unwrap_or_default();
        if roots.is_empty() {
            return fx;
        }
        if roots.len() == 1 {
            return self.move_subtree(roots[0], target_win, pos);
        }

        // Cycle guard for same-window drops.
        if src_wid == target_win
            && let Some(target_tab) = match pos {
                SubtreeDropPos::Before(t)
                | SubtreeDropPos::Into(t)
                | SubtreeDropPos::After(t) => Some(t),
                SubtreeDropPos::RootEnd => None,
            }
            && self
                .windows
                .get(&src_wid)
                .is_some_and(|w| w.tab_tree.is_target_within_subtrees(&roots, target_tab))
        {
            return fx;
        }

        let focus_fx = self.focus_window(target_win);
        fx.merge(focus_fx);

        if src_wid == target_win {
            if let Some(win) = self.windows.get_mut(&target_win) {
                let mut any_moved = false;
                match pos {
                    SubtreeDropPos::Before(sib) => {
                        for &rid in &roots {
                            if win.tab_tree.drop_before(rid, sib) {
                                any_moved = true;
                            }
                        }
                    }
                    SubtreeDropPos::Into(parent) => {
                        for &rid in &roots {
                            if win.tab_tree.drop_into(rid, parent) {
                                any_moved = true;
                            }
                        }
                    }
                    SubtreeDropPos::After(sib) => {
                        for &rid in roots.iter().rev() {
                            if win.tab_tree.drop_after(rid, sib) {
                                any_moved = true;
                            }
                        }
                    }
                    SubtreeDropPos::RootEnd => {
                        for &rid in &roots {
                            if win.tab_tree.move_to_root_end(rid) {
                                any_moved = true;
                            }
                        }
                    }
                }
                if any_moved {
                    if let Some(act) = win.tab_tree.get_active_tab()
                        && act.is_container()
                    {
                        fx.dirty_containers.push((
                            target_win,
                            act.id,
                            win.tab_tree.is_private_window || act.is_private,
                        ));
                    }
                    if !win.is_private_window() {
                        fx.session_dirty = true;
                    }
                }
            }
            return fx;
        }

        // Cross-window multi-subtree transfer
        let (subtrees, src_empty) = if let Some(src_win) = self.windows.get_mut(&src_wid) {
            let src_prev = src_win.tab_tree.active_tab_id;
            src_win.tab_tree.clear_tab_selection();
            let mut extracted = Vec::with_capacity(roots.len());
            for &rid in &roots {
                if let Some(sub) = src_win.tab_tree.extract_subtree(rid) {
                    extracted.push((rid, sub));
                }
            }
            let empty = src_win.tab_tree.nodes.is_empty();
            src_win.sync_focus_history(src_prev, true);
            (extracted, empty)
        } else {
            (Vec::new(), false)
        };
        if subtrees.is_empty() {
            return fx;
        }

        let first_moved = subtrees[0].0;
        let moved_ids: Vec<TabId> = subtrees.iter().map(|(id, _)| *id).collect();
        if let Some(dst_win) = self.windows.get_mut(&target_win) {
            let dst_prev = dst_win.tab_tree.active_tab_id;
            dst_win.tab_tree.bump_next_id(self.next_tab_id);
            for (_, sub) in subtrees {
                dst_win.tab_tree.insert_subtree(sub, None, None);
            }
            match pos {
                SubtreeDropPos::Before(sib) => {
                    for &rid in &moved_ids {
                        dst_win.tab_tree.drop_before(rid, sib);
                    }
                }
                SubtreeDropPos::Into(parent) => {
                    for &rid in &moved_ids {
                        dst_win.tab_tree.drop_into(rid, parent);
                    }
                }
                SubtreeDropPos::After(sib) => {
                    for &rid in moved_ids.iter().rev() {
                        dst_win.tab_tree.drop_after(rid, sib);
                    }
                }
                SubtreeDropPos::RootEnd => {
                    for &rid in &moved_ids {
                        dst_win.tab_tree.move_to_root_end(rid);
                    }
                }
            }
            dst_win.tab_tree.select_tab(first_moved);
            dst_win.sync_focus_history(dst_prev, true);
            if let Some(node) = dst_win.tab_tree.nodes.get(&first_moved) {
                let is_priv = dst_win.tab_tree.is_private_window || node.is_private;
                fx.activated_tabs
                    .push((target_win, first_moved, node.kind.clone(), is_priv));
                fx.affected_tab = Some(first_moved);
            }
        }
        self.sync_next_tab_id();

        if src_empty && self.windows.len() > 1 {
            let close_fx = self.close_window(src_wid);
            fx.merge(close_fx);
            if self.windows.contains_key(&target_win) {
                self.focused_id = Some(target_win);
                fx.focused_window = Some(target_win);
            }
        }
        fx.session_dirty = true;
        fx
    }

    /// Tears off one or more maximal selected subtrees into a single new window in visible order.
    /// Opens a `PrivateWindow` if the source window is private or every moved subtree is private;
    /// otherwise opens a normal window preserving per-tab `is_private` flags.
    pub fn tear_off_subtrees(
        &mut self,
        ids: &[TabId],
        alloc_win_id: impl FnOnce() -> W,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some(&first) = ids.first() else {
            return fx;
        };
        let Some(src_wid) = self.window_containing_tab(first) else {
            return fx;
        };
        let roots = self
            .windows
            .get(&src_wid)
            .map(|w| w.tab_tree.maximal_roots_from(ids))
            .unwrap_or_default();
        if roots.is_empty() {
            return fx;
        }
        if roots.len() == 1 {
            return self.tear_off_subtree(roots[0], alloc_win_id);
        }

        // Prevent tearing off every single root tab if nothing would remain in the source window.
        let leaves_remaining = self.windows.get(&src_wid).is_some_and(|w| {
            let root_set: std::collections::HashSet<TabId> = roots.iter().copied().collect();
            w.tab_tree
                .root_tabs
                .iter()
                .any(|r| !root_set.contains(r))
        });
        if !leaves_remaining {
            return fx;
        }

        let (subtrees, geom, src_priv_win) =
            if let Some(src_win) = self.windows.get_mut(&src_wid) {
                let src_prev = src_win.tab_tree.active_tab_id;
                let g = src_win.geometry;
                let pw = src_win.tab_tree.is_private_window;
                src_win.tab_tree.clear_tab_selection();
                let mut extracted = Vec::with_capacity(roots.len());
                for &rid in &roots {
                    if let Some(sub) = src_win.tab_tree.extract_subtree(rid) {
                        extracted.push((rid, sub));
                    }
                }
                src_win.sync_focus_history(src_prev, true);
                (extracted, g, pw)
            } else {
                return fx;
            };
        if subtrees.is_empty() {
            return fx;
        }

        let all_private = subtrees.iter().all(|(_, s)| s.is_private());
        let make_private_win = src_priv_win || all_private;
        let mut new_tree = if make_private_win {
            TabTree::new_private_window()
        } else {
            TabTree::new()
        };
        new_tree.bump_next_id(self.next_tab_id);
        let first_id = subtrees[0].0;
        for (_, sub) in subtrees {
            new_tree.insert_subtree(sub, None, None);
        }
        new_tree.select_tab(first_id);

        let new_wid = alloc_win_id();
        let open_fx = self.open_window(new_wid, new_tree, geom, true);
        fx.merge(open_fx);
        if !src_priv_win {
            fx.session_dirty = true;
        }
        fx
    }
}

impl<W: Copy + Eq + Hash, R: Clone + PartialEq> WindowWorkspace<W, R> {
    pub fn navigate_in_window(
        &mut self,
        wid: W,
        source_tab: Option<TabId>,
        action: NavAction<R>,
        routes_match: impl Fn(&R, &R) -> bool,
        update_matched_in_place: bool,
    ) -> WorkspaceEffects<W, R> {
        self.navigate_in_window_with_privacy(
            wid,
            source_tab,
            false,
            action,
            routes_match,
            update_matched_in_place,
        )
    }

    pub fn navigate_in_window_with_privacy(
        &mut self,
        wid: W,
        source_tab: Option<TabId>,
        force_private: bool,
        action: NavAction<R>,
        routes_match: impl Fn(&R, &R) -> bool,
        update_matched_in_place: bool,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        if !self.windows.contains_key(&wid) {
            return fx;
        }

        let is_focus_action = !matches!(
            &action,
            NavAction::OpenBackground { .. } | NavAction::FocusOrOpen { focus: false, .. }
        );
        let target_title_and_route = match &action {
            NavAction::OpenNew { title, route }
            | NavAction::OpenBackground { title, route }
            | NavAction::FocusOrOpen { title, route, .. }
            | NavAction::ReplaceActive { title, route } => (title.clone(), route.clone()),
        };

        if let Some(win) = self.windows.get_mut(&wid) {
            let prev_active = win.tab_tree.active_tab_id;
            win.tab_tree.bump_next_id(self.next_tab_id);
            let eff_src = source_tab.or_else(|| {
                win.tab_tree
                    .active_tab_id
                    .filter(|&id| win.tab_tree.is_replaceable_blank_tab(id))
            });

            let nav_out = if let Some(active_blank) =
                eff_src.filter(|&tid| win.tab_tree.is_replaceable_blank_tab(tid))
                && !matches!(action, NavAction::FocusOrOpen { .. })
            {
                let want_priv = force_private || win.tab_tree.is_private_context(Some(active_blank));
                let tid = win.tab_tree.open_or_replace_blank(
                    Some(active_blank),
                    target_title_and_route.0.clone(),
                    ShellTabKind::View(target_title_and_route.1.clone()),
                );
                if want_priv
                    && let Some(node) = win.tab_tree.nodes.get_mut(&tid)
                {
                    node.is_private = true;
                }
                crate::tab::NavOutcome {
                    tab_id: tid,
                    was_existing: false,
                    replaced_in_place: tid == active_blank,
                    removed_blank_tab: None,
                }
            } else {
                win.tab_tree.apply_nav_action_with_privacy(
                    eff_src,
                    force_private,
                    action,
                    routes_match,
                )
            };

            if let Some(discarded) = nav_out.removed_blank_tab {
                fx.discarded_tabs.push(discarded);
            }

            if nav_out.was_existing && update_matched_in_place {
                if is_focus_action {
                    win.tab_tree.replace_tab_in_place(
                        nav_out.tab_id,
                        target_title_and_route.0,
                        ShellTabKind::View(target_title_and_route.1),
                    );
                } else if let Some(node) = win.tab_tree.nodes.get_mut(&nav_out.tab_id) {
                    let kind = ShellTabKind::View(target_title_and_route.1);
                    if node.kind != kind {
                        node.route_history.push_back(crate::tab::RouteHistoryEntry {
                            title: node.title.clone(),
                            kind: node.kind.clone(),
                            scroll_y_px: 0,
                        });
                    }
                    node.title = crate::tab::sanitize_tab_title(&target_title_and_route.0);
                    node.kind = kind;
                }
            }

            win.sync_focus_history(prev_active, true);
            if let Some(node) = win.tab_tree.nodes.get(&nav_out.tab_id) {
                let is_priv = win.tab_tree.is_private_window || node.is_private;
                let is_now_active = win.tab_tree.active_tab_id == Some(nav_out.tab_id);
                fx.affected_tab = Some(nav_out.tab_id);
                if nav_out.was_existing {
                    fx.matched_existing_tab = Some(nav_out.tab_id);
                }
                if is_focus_action || (is_now_active && (!nav_out.was_existing || update_matched_in_place))
                {
                    fx.activated_tabs
                        .push((wid, nav_out.tab_id, node.kind.clone(), is_priv));
                } else if !nav_out.was_existing
                    && let ShellTabKind::View(r) = &node.kind
                {
                    fx.background_opened_tabs
                        .push((wid, nav_out.tab_id, r.clone(), is_priv));
                }
                if !win.tab_tree.is_private_window {
                    fx.session_dirty = true;
                }
            }
        }
        self.sync_next_tab_id();
        fx
    }

    pub fn navigate_workspace(
        &mut self,
        action: NavAction<R>,
        is_private: bool,
        default_geometry: WindowGeometry,
        routes_match: impl Fn(&R, &R) -> bool,
        update_matched_in_place: bool,
        alloc_win_id: impl FnOnce() -> W,
    ) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let focus = match &action {
            NavAction::OpenNew { .. } | NavAction::ReplaceActive { .. } => true,
            NavAction::OpenBackground { .. } => false,
            NavAction::FocusOrOpen { focus, .. } => *focus,
        };
        let is_focus_or_open = matches!(&action, NavAction::FocusOrOpen { .. });
        let (title, route) = match action {
            NavAction::OpenNew { title, route }
            | NavAction::OpenBackground { title, route }
            | NavAction::FocusOrOpen { title, route, .. }
            | NavAction::ReplaceActive { title, route } => (title, route),
        };

        // 1. Workspace-wide deduplication across all open windows matching `is_private` scope
        if is_focus_or_open {
            let mut search_order: Vec<W> = Vec::with_capacity(self.window_order.len());
            if let Some(fid) = self.focused_id {
                search_order.push(fid);
            }
            for &wid in self.window_order.iter().rev() {
                if !search_order.contains(&wid) {
                    search_order.push(wid);
                }
            }

            let mut matched: Option<(W, TabId)> = None;
            for wid in search_order {
                if let Some(win) = self.windows.get(&wid) {
                    let mut ids: Vec<TabId> = win.tab_tree.nodes.keys().copied().collect();
                    ids.sort_unstable();
                    for tid in ids {
                        if let Some(node) = win.tab_tree.nodes.get(&tid) {
                            let node_priv = win.tab_tree.is_private_window || node.is_private;
                            if node_priv == is_private
                                && let ShellTabKind::View(existing_r) = &node.kind
                                && routes_match(existing_r, &route)
                            {
                                matched = Some((wid, tid));
                                break;
                            }
                        }
                    }
                    if matched.is_some() {
                        break;
                    }
                }
            }

            if let Some((match_wid, match_tid)) = matched {
                if focus {
                    if let Some(win) = self.windows.get_mut(&match_wid) {
                        let prev_active = win.tab_tree.active_tab_id;
                        let candidate_blank = win.tab_tree.active_tab_id.filter(|&aid| {
                            aid != match_tid
                                && win.tab_tree.is_replaceable_blank_tab(aid)
                                && (win.tab_tree.is_private_window
                                    || win
                                        .tab_tree
                                        .nodes
                                        .get(&aid)
                                        .is_some_and(|n| n.is_private))
                                    == is_private
                        });
                        if let Some(discarded) =
                            win.tab_tree.focus_existing_tab(candidate_blank, match_tid)
                        {
                            fx.discarded_tabs.push(discarded);
                        }
                        if update_matched_in_place {
                            win.tab_tree.replace_tab_in_place(
                                match_tid,
                                title,
                                ShellTabKind::View(route.clone()),
                            );
                        }
                        win.sync_focus_history(prev_active, true);
                    }
                    self.focused_id = Some(match_wid);
                    fx.focused_window = Some(match_wid);
                    fx.matched_existing_tab = Some(match_tid);
                    fx.affected_tab = Some(match_tid);
                    if let Some(win) = self.windows.get(&match_wid)
                        && let Some(node) = win.tab_tree.nodes.get(&match_tid)
                    {
                        fx.activated_tabs
                            .push((match_wid, match_tid, node.kind.clone(), is_private));
                        if !win.is_private_window() {
                            fx.session_dirty = true;
                        }
                    }
                } else {
                    if update_matched_in_place
                        && let Some(win) = self.windows.get_mut(&match_wid)
                        && let Some(node) = win.tab_tree.nodes.get_mut(&match_tid)
                    {
                        let kind = ShellTabKind::View(route);
                        if node.kind != kind {
                            node.route_history.push_back(crate::tab::RouteHistoryEntry {
                                title: node.title.clone(),
                                kind: node.kind.clone(),
                                scroll_y_px: 0,
                            });
                        }
                        node.title = crate::tab::sanitize_tab_title(&title);
                        node.kind = kind.clone();
                        if win.tab_tree.active_tab_id == Some(match_tid) {
                            fx.activated_tabs
                                .push((match_wid, match_tid, kind, is_private));
                        }
                        if !win.is_private_window() {
                            fx.session_dirty = true;
                        }
                    }
                    fx.matched_existing_tab = Some(match_tid);
                    fx.affected_tab = Some(match_tid);
                }
                self.sync_next_tab_id();
                return fx;
            }
        }

        // 2. Resolve or spawn target window matching privacy scope
        let target_wid = if !is_private {
            if let Some(fid) = self.focused_id
                && self.windows.get(&fid).is_some_and(|w| !w.is_private_window())
            {
                fid
            } else if let Some(reg_wid) = self
                .window_order
                .iter()
                .rev()
                .copied()
                .find(|&wid| self.windows.get(&wid).is_some_and(|w| !w.is_private_window()))
            {
                if focus {
                    self.focused_id = Some(reg_wid);
                    fx.focused_window = Some(reg_wid);
                }
                reg_wid
            } else {
                let new_wid = alloc_win_id();
                let open_fx =
                    self.open_window(new_wid, TabTree::new(), default_geometry, focus);
                fx.merge(open_fx);
                new_wid
            }
        } else if let Some(fid) = self.focused_id {
            fid
        } else if let Some(&last_wid) = self.window_order.last() {
            last_wid
        } else {
            let new_wid = alloc_win_id();
            let open_fx = self.open_window(
                new_wid,
                TabTree::new_private_window(),
                default_geometry,
                focus,
            );
            fx.merge(open_fx);
            new_wid
        };

        // 3. Open tab in target_wid, replacing any active replaceable Blank tab of matching privacy
        if let Some(win) = self.windows.get_mut(&target_wid) {
            win.tab_tree.bump_next_id(self.next_tab_id);
            let prev_active = win.tab_tree.active_tab_id;
            let replaceable_active = win.tab_tree.active_tab_id.filter(|&aid| {
                win.tab_tree.is_replaceable_blank_tab(aid)
                    && (win.tab_tree.is_private_window
                        || win
                            .tab_tree
                            .nodes
                            .get(&aid)
                            .is_some_and(|n| n.is_private))
                        == is_private
                    && (focus || win.tab_tree.nodes.len() == 1)
            });

            let tab_id = if let Some(blank_id) = replaceable_active {
                win.tab_tree.replace_tab_in_place(
                    blank_id,
                    title,
                    ShellTabKind::View(route.clone()),
                );
                if is_private
                    && let Some(node) = win.tab_tree.nodes.get_mut(&blank_id)
                {
                    node.is_private = true;
                }
                blank_id
            } else if focus {
                if is_private {
                    win.tab_tree
                        .add_private_tab(None, title, ShellTabKind::View(route.clone()))
                } else {
                    win.tab_tree
                        .add_tab(None, title, ShellTabKind::View(route.clone()))
                }
            } else {
                let tid = win
                    .tab_tree
                    .add_tab_unfocused(None, title, ShellTabKind::View(route.clone()));
                if is_private
                    && let Some(node) = win.tab_tree.nodes.get_mut(&tid)
                {
                    node.is_private = true;
                }
                if win.tab_tree.active_tab_id.is_none() {
                    win.tab_tree.active_tab_id = Some(tid);
                }
                tid
            };

            win.sync_focus_history(prev_active, true);
            fx.affected_tab = Some(tab_id);
            if focus {
                self.focused_id = Some(target_wid);
                fx.focused_window = Some(target_wid);
                fx.activated_tabs
                    .push((target_wid, tab_id, ShellTabKind::View(route), is_private));
            } else {
                fx.background_opened_tabs
                    .push((target_wid, tab_id, route, is_private));
            }
            if !win.is_private_window() {
                fx.session_dirty = true;
            }
        }
        self.sync_next_tab_id();
        fx
    }

    pub fn modify_tab_by_id(
        &mut self,
        tab_id: TabId,
        op: TabModifyOp<R>,
    ) -> WorkspaceEffects<W, R> {
        let Some(wid) = self.window_containing_tab(tab_id) else {
            return WorkspaceEffects::default();
        };
        self.modify_tab(wid, op)
    }

    pub fn modify_tab(&mut self, wid: W, op: TabModifyOp<R>) -> WorkspaceEffects<W, R> {
        let mut fx = WorkspaceEffects::default();
        let Some(win) = self.windows.get_mut(&wid) else {
            return fx;
        };
        win.tab_tree.bump_next_id(self.next_tab_id);
        let is_priv_win = win.tab_tree.is_private_window;
        let prev_active = win.tab_tree.active_tab_id;
        let mut record_jump = true;

        let activate_tab =
            |win: &mut WorkspaceWindow<R>, fx: &mut WorkspaceEffects<W, R>, target_tid: TabId| {
                if win.tab_tree.nodes.contains_key(&target_tid) {
                    win.tab_tree.expand_ancestors(target_tid);
                    win.tab_tree.select_tab(target_tid);
                    if let Some(node) = win.tab_tree.nodes.get(&target_tid) {
                        fx.activated_tabs.push((
                            wid,
                            target_tid,
                            node.kind.clone(),
                            is_priv_win || node.is_private,
                        ));
                        fx.affected_tab = Some(target_tid);
                    }
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            };

        match op {
            TabModifyOp::Select(tid) => {
                win.tab_tree.clear_tab_selection();
                activate_tab(win, &mut fx, tid);
            }
            TabModifyOp::StepTabJumpList { direction, steps } => {
                record_jump = false;
                win.tab_jump_list
                    .prune_removed(|id| win.tab_tree.nodes.contains_key(&id));
                if let Some(target_tid) = win.tab_jump_list.jump(direction, steps.max(1)) {
                    activate_tab(win, &mut fx, target_tid);
                }
            }
            TabModifyOp::SwitchLastActiveTab => {
                if let Some(target_tid) = win.last_active_tab
                    && prev_active != Some(target_tid)
                {
                    activate_tab(win, &mut fx, target_tid);
                }
            }
            TabModifyOp::Step(step) => {
                let moved = match step {
                    TabStep::NextVisible => {
                        win.tab_tree.select_next();
                        win.tab_tree.active_tab_id != prev_active
                            || win.tab_tree.active_tab_id.is_some()
                    }
                    TabStep::PrevVisible => {
                        win.tab_tree.select_prev();
                        win.tab_tree.active_tab_id != prev_active
                            || win.tab_tree.active_tab_id.is_some()
                    }
                    TabStep::Parent => win.tab_tree.select_parent(),
                    TabStep::FirstChild => win.tab_tree.select_child(),
                    TabStep::PrevSibling => win.tab_tree.select_prev_sibling(),
                    TabStep::NextSibling => win.tab_tree.select_next_sibling(),
                };
                if moved
                    && let Some(act) = win.tab_tree.get_active_tab()
                {
                    fx.activated_tabs.push((
                        wid,
                        act.id,
                        act.kind.clone(),
                        is_priv_win || act.is_private,
                    ));
                    fx.affected_tab = Some(act.id);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::Arrange(arr) => {
                let (changed, indent_changed) = match arr {
                    TreeArrange::MoveUp(tid) => {
                        let targets = win.tab_tree.effective_target_tabs(tid);
                        if targets.len() > 1 {
                            (win.tab_tree.move_tabs_up(&targets), false)
                        } else {
                            let target = targets.first().copied().unwrap_or(tid);
                            (win.tab_tree.move_up(target), false)
                        }
                    }
                    TreeArrange::MoveDown(tid) => {
                        let targets = win.tab_tree.effective_target_tabs(tid);
                        if targets.len() > 1 {
                            (win.tab_tree.move_tabs_down(&targets), false)
                        } else {
                            let target = targets.first().copied().unwrap_or(tid);
                            (win.tab_tree.move_down(target), false)
                        }
                    }
                    TreeArrange::IncreaseIndent(tid) => {
                        let targets = win.tab_tree.effective_target_tabs(tid);
                        if targets.len() > 1 {
                            (win.tab_tree.increase_indent_tabs(&targets), true)
                        } else {
                            let target = targets.first().copied().unwrap_or(tid);
                            (win.tab_tree.increase_indent(target), true)
                        }
                    }
                    TreeArrange::DecreaseIndent(tid) => {
                        let targets = win.tab_tree.effective_target_tabs(tid);
                        if targets.len() > 1 {
                            (win.tab_tree.decrease_indent_tabs(&targets), true)
                        } else {
                            let target = targets.first().copied().unwrap_or(tid);
                            (win.tab_tree.decrease_indent(target), true)
                        }
                    }
                    TreeArrange::PromoteChildren(tid) => {
                        let targets = win.tab_tree.effective_target_tabs(tid);
                        if targets.len() > 1 {
                            (win.tab_tree.promote_children_batch(&targets), true)
                        } else {
                            let target = targets.first().copied().unwrap_or(tid);
                            (win.tab_tree.promote_children(target), true)
                        }
                    }
                };
                if changed {
                    if indent_changed
                        && let Some(act) = win.tab_tree.get_active_tab()
                        && act.is_container()
                    {
                        fx.dirty_containers
                            .push((wid, act.id, is_priv_win || act.is_private));
                    }
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::ToggleCollapse(tid) => {
                if win.tab_tree.nodes.contains_key(&tid) {
                    win.tab_tree.toggle_collapse(tid);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::SetCollapsed { tab_id, collapsed } => {
                if win.tab_tree.nodes.contains_key(&tab_id) {
                    win.tab_tree.set_collapsed(tab_id, collapsed);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::CollapseOrSelectParent => {
                if win.tab_tree.selected_tabs.len() >= 2 {
                    let roots = win.tab_tree.maximal_selected_roots();
                    let mut changed = false;
                    for tid in roots {
                        if win
                            .tab_tree
                            .nodes
                            .get(&tid)
                            .is_some_and(|n| !n.children.is_empty() && !n.is_collapsed)
                        {
                            win.tab_tree.set_collapsed(tid, true);
                            changed = true;
                        }
                    }
                    if changed && !is_priv_win {
                        fx.session_dirty = true;
                    }
                } else if let Some(id) = win.tab_tree.active_tab_id {
                    let can_collapse = win
                        .tab_tree
                        .nodes
                        .get(&id)
                        .is_some_and(|n| !n.children.is_empty() && !n.is_collapsed);
                    if can_collapse {
                        win.tab_tree.set_collapsed(id, true);
                        if !is_priv_win {
                            fx.session_dirty = true;
                        }
                    } else if win.tab_tree.select_parent()
                        && let Some(act) = win.tab_tree.get_active_tab()
                    {
                        fx.activated_tabs.push((
                            wid,
                            act.id,
                            act.kind.clone(),
                            is_priv_win || act.is_private,
                        ));
                        fx.affected_tab = Some(act.id);
                        if !is_priv_win {
                            fx.session_dirty = true;
                        }
                    }
                }
            }
            TabModifyOp::ExpandOrSelectChild => {
                if win.tab_tree.selected_tabs.len() >= 2 {
                    let roots = win.tab_tree.maximal_selected_roots();
                    let mut changed = false;
                    for tid in roots {
                        if win
                            .tab_tree
                            .nodes
                            .get(&tid)
                            .is_some_and(|n| !n.children.is_empty() && n.is_collapsed)
                        {
                            win.tab_tree.set_collapsed(tid, false);
                            changed = true;
                        }
                    }
                    if changed && !is_priv_win {
                        fx.session_dirty = true;
                    }
                } else if let Some(id) = win.tab_tree.active_tab_id
                    && let Some(is_collapsed) = win
                        .tab_tree
                        .nodes
                        .get(&id)
                        .and_then(|n| (!n.children.is_empty()).then_some(n.is_collapsed))
                {
                    if is_collapsed {
                        win.tab_tree.set_collapsed(id, false);
                        if !is_priv_win {
                            fx.session_dirty = true;
                        }
                    } else if win.tab_tree.select_child()
                        && let Some(act) = win.tab_tree.get_active_tab()
                    {
                        fx.activated_tabs.push((
                            wid,
                            act.id,
                            act.kind.clone(),
                            is_priv_win || act.is_private,
                        ));
                        fx.affected_tab = Some(act.id);
                        if !is_priv_win {
                            fx.session_dirty = true;
                        }
                    }
                }
            }
            TabModifyOp::Rename { tab_id, title } => {
                if win.tab_tree.nodes.contains_key(&tab_id) {
                    win.tab_tree.rename_tab(tab_id, title);
                    fx.affected_tab = Some(tab_id);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::SetBadge { tab_id, badge } => {
                if win.tab_tree.nodes.contains_key(&tab_id) {
                    win.tab_tree.set_tab_badge(tab_id, badge);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::SetContainerViewMode { tab_id, mode } => {
                if win.tab_tree.set_container_view_mode(tab_id, mode) {
                    fx.affected_tab = Some(tab_id);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                    if matches!(
                        mode,
                        ContainerViewMode::Auto
                            | ContainerViewMode::PluginMerged
                            | ContainerViewMode::UnifiedFeed
                    ) && win.tab_tree.active_tab_id == Some(tab_id)
                        && let Some(act) = win.tab_tree.nodes.get(&tab_id)
                    {
                        fx.activated_tabs.push((
                            wid,
                            tab_id,
                            act.kind.clone(),
                            is_priv_win || act.is_private,
                        ));
                    }
                }
            }
            TabModifyOp::ToggleTabSelection(tid) => {
                win.tab_tree.toggle_tab_selected(tid);
            }
            TabModifyOp::ToggleActiveTabSelection => {
                win.tab_tree.toggle_active_tab_selected();
            }
            TabModifyOp::SelectTabRangeTo(tid) => {
                win.tab_tree.select_tab_range_to(tid);
            }
            TabModifyOp::StepExtendSelection(step) => {
                // Seed anchor on current active tab if no selection/anchor yet.
                if win.tab_tree.selected_tabs.is_empty() || win.tab_tree.selection_anchor.is_none()
                {
                    win.tab_tree.selection_anchor = prev_active;
                }
                let moved = match step {
                    TabStep::NextVisible => {
                        win.tab_tree.select_next();
                        win.tab_tree.active_tab_id.is_some()
                    }
                    TabStep::PrevVisible => {
                        win.tab_tree.select_prev();
                        win.tab_tree.active_tab_id.is_some()
                    }
                    TabStep::NextSibling => win.tab_tree.select_next_sibling(),
                    TabStep::PrevSibling => win.tab_tree.select_prev_sibling(),
                    TabStep::Parent => win.tab_tree.select_parent(),
                    TabStep::FirstChild => win.tab_tree.select_child(),
                };
                if moved && let Some(act_id) = win.tab_tree.active_tab_id {
                    win.tab_tree.select_tab_range_to(act_id);
                    if let Some(act) = win.tab_tree.nodes.get(&act_id) {
                        fx.activated_tabs.push((
                            wid,
                            act.id,
                            act.kind.clone(),
                            is_priv_win || act.is_private,
                        ));
                        fx.affected_tab = Some(act.id);
                    }
                }
            }
            TabModifyOp::SelectAllVisibleTabs => {
                win.tab_tree.select_all_visible_tabs();
            }
            TabModifyOp::ClearTabSelection => {
                win.tab_tree.clear_tab_selection();
            }
            TabModifyOp::StepHistory { tab_id, direction } => {
                let stepped = match direction {
                    HistoryDirection::Back => win.tab_tree.go_back(tab_id),
                    HistoryDirection::Forward => win.tab_tree.go_forward(tab_id),
                };
                if let Some(entry) = stepped
                    && let Some(node) = win.tab_tree.nodes.get(&tab_id)
                {
                    fx.activated_tabs.push((
                        wid,
                        tab_id,
                        node.kind.clone(),
                        is_priv_win || node.is_private,
                    ));
                    if entry.scroll_y_px > 0 {
                        fx.restored_history_scrolls
                            .push((tab_id, entry.scroll_y_px as f32));
                    }
                    fx.affected_tab = Some(tab_id);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::UpdateRouteInPlace {
                tab_id,
                title,
                kind,
                record_history,
            } => {
                let kind_changed = win
                    .tab_tree
                    .nodes
                    .get(&tab_id)
                    .is_some_and(|n| n.kind != kind);
                let updated = if record_history {
                    let t = title.unwrap_or_else(|| {
                        win.tab_tree
                            .nodes
                            .get(&tab_id)
                            .map(|n| n.title.clone())
                            .unwrap_or_default()
                    });
                    win.tab_tree.navigate_tab_in_place(tab_id, t, kind)
                } else {
                    win.tab_tree
                        .set_tab_kind_without_history(tab_id, title, kind)
                };
                if updated {
                    if kind_changed
                        && let Some(node) = win.tab_tree.nodes.get(&tab_id)
                    {
                        let is_priv = is_priv_win || node.is_private;
                        if win.tab_tree.active_tab_id == Some(tab_id) {
                            fx.activated_tabs
                                .push((wid, tab_id, node.kind.clone(), is_priv));
                        } else {
                            match &node.kind {
                                ShellTabKind::View(r) => {
                                    fx.background_opened_tabs
                                        .push((wid, tab_id, r.clone(), is_priv));
                                }
                                ShellTabKind::Blank | ShellTabKind::Container => {
                                    fx.discarded_tabs.push(tab_id);
                                }
                            }
                        }
                        if let Some(act) = win.tab_tree.get_active_tab()
                            && act.is_container()
                            && act.id != tab_id
                        {
                            fx.dirty_containers
                                .push((wid, act.id, is_priv_win || act.is_private));
                        }
                    }
                    fx.affected_tab = Some(tab_id);
                    if !is_priv_win {
                        fx.session_dirty = true;
                    }
                }
            }
            TabModifyOp::AddBlankTab {
                parent_id,
                force_private,
                select,
            } => {
                let id = win.tab_tree.add_tab_unfocused(
                    parent_id,
                    "New Tab".to_string(),
                    ShellTabKind::Blank,
                );
                if (force_private || is_priv_win)
                    && let Some(node) = win.tab_tree.nodes.get_mut(&id)
                {
                    node.is_private = true;
                }
                if select {
                    win.tab_tree.select_tab(id);
                }
                fx.affected_tab = Some(id);
                if !is_priv_win && !force_private {
                    fx.session_dirty = true;
                }
            }
            TabModifyOp::AddContainer {
                parent_id,
                title,
                select,
            } => {
                let id = win
                    .tab_tree
                    .add_tab_unfocused(parent_id, title, ShellTabKind::Container);
                if select {
                    win.tab_tree.select_tab(id);
                    if let Some(node) = win.tab_tree.nodes.get(&id) {
                        fx.activated_tabs.push((
                            wid,
                            id,
                            ShellTabKind::Container,
                            is_priv_win || node.is_private,
                        ));
                    }
                }
                fx.affected_tab = Some(id);
                if !is_priv_win {
                    fx.session_dirty = true;
                }
            }
            TabModifyOp::AddTab {
                parent_id,
                title,
                kind,
                force_private,
                select,
            } => {
                let id = win
                    .tab_tree
                    .add_tab_unfocused(parent_id, title, kind.clone());
                if (force_private || is_priv_win)
                    && let Some(node) = win.tab_tree.nodes.get_mut(&id)
                {
                    node.is_private = true;
                }
                let is_priv = is_priv_win
                    || win
                        .tab_tree
                        .nodes
                        .get(&id)
                        .is_some_and(|n| n.is_private);
                if select {
                    win.tab_tree.select_tab(id);
                    fx.activated_tabs.push((wid, id, kind, is_priv));
                } else if let ShellTabKind::View(r) = kind {
                    fx.background_opened_tabs.push((wid, id, r, is_priv));
                }
                fx.affected_tab = Some(id);
                if !is_priv_win && !is_priv {
                    fx.session_dirty = true;
                }
            }
        }
        win.sync_focus_history(prev_active, record_jump);
        self.sync_next_tab_id();
        fx
    }
}

impl<W: Copy + Eq + Hash, R: Clone + Serialize + DeserializeOwned> WindowWorkspace<W, R> {
    /// Builds a sanitized [`WorkspaceSession`] omitting all private windows, private tabs,
    /// and private closed-history stacks. Returns `None` if only private windows exist.
    pub fn to_session_snapshot(&self) -> Option<WorkspaceSession<R>> {
        let mut regular_candidates: Vec<(W, WindowGeometry, TabTree<R>, bool)> = Vec::new();
        for &wid in &self.window_order {
            if let Some(win) = self.windows.get(&wid)
                && !win.is_private_window()
            {
                let (sanitized, had_private_removed) = win.tab_tree.sanitized_for_window_session();
                regular_candidates.push((wid, win.geometry, sanitized, had_private_removed));
            }
        }
        if regular_candidates.is_empty() {
            return None;
        }

        let mut kept: Vec<(W, WindowTreeSnapshot<R>)> = Vec::new();
        let multi = regular_candidates.len() > 1;
        for (wid, geom, tree, had_private_removed) in &regular_candidates {
            if multi && *had_private_removed && tree.nodes.is_empty() {
                continue;
            }
            let mut final_tree = tree.clone();
            if *had_private_removed && final_tree.nodes.is_empty() {
                final_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            }
            kept.push((
                *wid,
                final_tree.to_window_snapshot(
                    geom.width.round().max(320.0) as u32,
                    geom.height.round().max(240.0) as u32,
                    geom.sidebar_visible,
                ),
            ));
        }

        if kept.is_empty()
            && let Some((wid, geom, _, _)) = regular_candidates.first()
        {
            let mut fallback_tree = TabTree::new();
            fallback_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
            kept.push((
                *wid,
                fallback_tree.to_window_snapshot(
                    geom.width.round().max(320.0) as u32,
                    geom.height.round().max(240.0) as u32,
                    geom.sidebar_visible,
                ),
            ));
        }

        let focused_window_index = self
            .focused_id
            .and_then(|fid| kept.iter().position(|(wid, _)| *wid == fid))
            .or_else(|| (!kept.is_empty()).then_some(kept.len().saturating_sub(1)));

        let windows: Vec<WindowTreeSnapshot<R>> = kept.into_iter().map(|(_, s)| s).collect();
        let closed_tabs: Vec<ClosedTabEntry<R>> = self
            .closed_tabs
            .iter()
            .filter(|e| !e.is_private())
            .cloned()
            .collect();
        let closed_windows: Vec<ClosedWindowEntry<R>> = self
            .closed_windows
            .iter()
            .filter(|e| !e.is_private())
            .cloned()
            .collect();

        Some(WorkspaceSession {
            windows,
            focused_window_index,
            closed_tabs,
            closed_windows,
        })
    }

    /// Serializes non-private workspace state as pretty JSON for `session.json`.
    /// Returns `None` if only private windows are open.
    pub fn to_session_json(&self) -> Option<String> {
        let session = self.to_session_snapshot()?;
        serde_json::to_string_pretty(&session).ok()
    }

    /// Reconstructs a [`WindowWorkspace`] and startup [`WorkspaceEffects`] from a `session.json` string.
    pub fn from_session_json(
        json: &str,
        mut alloc_win_id: impl FnMut() -> W,
    ) -> Result<(Self, WorkspaceEffects<W, R>), serde_json::Error> {
        let session: WorkspaceSession<R> = serde_json::from_str(json)?;
        let mut ws = Self::new();
        ws.closed_tabs = session
            .closed_tabs
            .into_iter()
            .filter(|e| !e.is_private())
            .collect();
        ws.closed_windows = session
            .closed_windows
            .into_iter()
            .filter(|e| !e.is_private())
            .collect();
        ws.sync_next_tab_id();

        let mut fx = WorkspaceEffects::default();
        if session.windows.is_empty() {
            let wid = alloc_win_id();
            let geom = WindowGeometry::default();
            ws.windows
                .insert(wid, WorkspaceWindow::new(TabTree::new(), geom));
            ws.window_order.push(wid);
            ws.focused_id = Some(wid);
            fx.opened_windows.push((wid, geom));
            fx.session_loaded_windows.push(wid);
            fx.focused_window = Some(wid);
            ws.sync_next_tab_id();
            return Ok((ws, fx));
        }

        for mut snap in session.windows {
            snap.is_private_window = false;
            let wid = alloc_win_id();
            let geom = WindowGeometry {
                width: (snap.width as f32).max(480.0),
                height: (snap.height as f32).max(360.0),
                sidebar_visible: snap.sidebar_visible,
            };
            let mut tree = TabTree::from_window_snapshot(snap, ws.next_tab_id);
            let priv_ids: Vec<TabId> = tree
                .nodes
                .iter()
                .filter_map(|(&id, n)| n.is_private.then_some(id))
                .collect();
            for pid in priv_ids {
                tree.remove_tab(pid);
            }
            ws.next_tab_id = ws.next_tab_id.max(tree.next_id_value());
            ws.windows.insert(wid, WorkspaceWindow::new(tree, geom));
            ws.window_order.push(wid);
            fx.opened_windows.push((wid, geom));
            fx.session_loaded_windows.push(wid);
        }
        ws.sync_next_tab_id();

        let focus_idx = session
            .focused_window_index
            .unwrap_or(0)
            .min(ws.window_order.len().saturating_sub(1));
        let focused = ws.window_order.get(focus_idx).copied();
        ws.focused_id = focused;
        fx.focused_window = focused;

        // Activate secondary windows first and the focused window LAST so plugins tracking
        // the most recently activated tab settle on the focused window's active tab.
        for &wid in &ws.window_order {
            if Some(wid) == focused {
                continue;
            }
            if let Some(win) = ws.windows.get(&wid)
                && let Some(act) = win.tab_tree.get_active_tab()
            {
                fx.activated_tabs
                    .push((wid, act.id, act.kind.clone(), act.is_private));
            }
        }
        if let Some(fid) = focused
            && let Some(win) = ws.windows.get(&fid)
            && let Some(act) = win.tab_tree.get_active_tab()
        {
            fx.activated_tabs
                .push((fid, act.id, act.kind.clone(), act.is_private));
            fx.affected_tab = Some(act.id);
        }

        Ok((ws, fx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    enum WsTestRoute {
        Thread(u64),
        Board(String),
        Settings(Option<String>),
    }

    fn routes_eq(a: &WsTestRoute, b: &WsTestRoute) -> bool {
        match (a, b) {
            (WsTestRoute::Settings(_), WsTestRoute::Settings(_)) => true,
            _ => a == b,
        }
    }

    #[test]
    fn test_navigate_workspace_deduplicates_across_multiple_regular_windows() {
        let mut tree1 = TabTree::new();
        let t_board = tree1.add_tab(
            None,
            "/g/".to_string(),
            ShellTabKind::View(WsTestRoute::Board("g".to_string())),
        );
        let (mut ws, _) =
            WindowWorkspace::from_single_tree(1u64, tree1, WindowGeometry::default());

        let mut tree2 = TabTree::new();
        tree2.add_tab(
            None,
            "Thread 42".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(42)),
        );
        let open2_fx = ws.open_window(2u64, tree2, WindowGeometry::default(), false);
        let t_thread = open2_fx.affected_tab.expect("remapped non-colliding tab id");
        assert_ne!(t_board, t_thread);
        assert_eq!(ws.focused_id(), Some(1));
        assert_eq!(ws.window(1).unwrap().active_tab_id(), Some(t_board));

        // Navigating workspace-wide to Thread(42) while window 1 is focused must focus window 2's
        // existing tab instead of opening a duplicate tab in window 1!
        let mut next_win = 10u64;
        let fx = ws.navigate_workspace(
            NavAction::FocusOrOpen {
                title: "Thread 42".to_string(),
                route: WsTestRoute::Thread(42),
                focus: true,
            },
            false,
            WindowGeometry::default(),
            routes_eq,
            false,
            || {
                next_win += 1;
                next_win
            },
        );
        assert_eq!(ws.focused_id(), Some(2));
        assert_eq!(fx.focused_window, Some(2));
        assert_eq!(fx.matched_existing_tab, Some(t_thread));
        assert_eq!(fx.affected_tab, Some(t_thread));
        assert_eq!(ws.window(1).unwrap().tab_tree().nodes.len(), 1);
        assert_eq!(ws.window(2).unwrap().tab_tree().nodes.len(), 1);
    }

    #[test]
    fn test_navigate_workspace_replaces_child_and_sibling_blank_tabs() {
        let mut tree = TabTree::new();
        let root_tab = tree.add_tab(
            None,
            "/g/".to_string(),
            ShellTabKind::View(WsTestRoute::Board("g".to_string())),
        );
        let child_blank = tree.add_tab(Some(root_tab), "New Tab".to_string(), ShellTabKind::Blank);
        assert_eq!(tree.nodes.len(), 2);

        let (mut ws, _) =
            WindowWorkspace::from_single_tree(1u64, tree, WindowGeometry::default());
        let fx = ws.navigate_workspace(
            NavAction::FocusOrOpen {
                title: "Thread 99".to_string(),
                route: WsTestRoute::Thread(99),
                focus: true,
            },
            false,
            WindowGeometry::default(),
            routes_eq,
            false,
            || 2u64,
        );
        assert_eq!(fx.affected_tab, Some(child_blank));
        assert_eq!(ws.window(1).unwrap().tab_tree().nodes.len(), 2);
        let replaced = ws.get_tab(child_blank).unwrap();
        assert_eq!(replaced.parent_id, Some(root_tab));
        assert_eq!(
            replaced.kind,
            ShellTabKind::View(WsTestRoute::Thread(99))
        );
    }

    #[test]
    fn test_cross_window_move_subtree_privacy_contagion_and_empty_source_close() {
        let mut reg_tree = TabTree::new();
        let pub_parent = reg_tree.add_tab(
            None,
            "Parent".to_string(),
            ShellTabKind::View(WsTestRoute::Board("a".to_string())),
        );
        let pub_child = reg_tree.add_tab(
            Some(pub_parent),
            "Child".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(1)),
        );
        let (mut ws, _) =
            WindowWorkspace::from_single_tree(1u64, reg_tree, WindowGeometry::default());

        let mut priv_tree = TabTree::new_private_window();
        let _priv_blank =
            priv_tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
        let _ = ws.open_window(2u64, priv_tree, WindowGeometry::default(), false);

        // Moving entire subtree from regular window 1 into private window 2 marks all nodes private
        // and closes now-empty window 1!
        let fx = ws.move_subtree(pub_parent, 2u64, SubtreeDropPos::RootEnd);
        assert_eq!(fx.closed_windows, vec![1u64]);
        assert!(!ws.contains_window(1));
        assert_eq!(ws.focused_id(), Some(2));
        assert!(ws.is_tab_private(pub_parent));
        assert!(ws.is_tab_private(pub_child));

        // Closing the last private window purges all private closed history and signals all_private_closed
        let close_child_fx = ws.close_tab(pub_child);
        assert_eq!(ws.private_closed_tabs().len(), 1);
        assert!(!close_child_fx.all_private_closed);

        let close_priv_win_fx = ws.close_window(2u64);
        assert!(close_priv_win_fx.last_private_window_closed);
        assert!(close_priv_win_fx.all_private_closed);
        assert!(ws.private_closed_tabs().is_empty());
        assert!(ws.private_closed_windows().is_empty());
    }

    #[test]
    fn test_secondary_window_empty_close_vs_last_window_blank_spawn() {
        let mut t1 = TabTree::new();
        let tab1 = t1.add_tab(
            None,
            "One".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(1)),
        );
        let (mut ws, _) = WindowWorkspace::from_single_tree(1u64, t1, WindowGeometry::default());

        let mut t2 = TabTree::new();
        t2.add_tab(
            None,
            "Two".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(2)),
        );
        let open2_fx = ws.open_window(2u64, t2, WindowGeometry::default(), true);
        let tab2 = open2_fx.affected_tab.expect("remapped non-colliding tab id");
        assert_ne!(tab1, tab2);
        assert_eq!(ws.len(), 2);

        // Closing only tab in window 2 closes window 2
        let fx2 = ws.close_tab(tab2);
        assert_eq!(fx2.closed_windows, vec![2u64]);
        assert_eq!(ws.len(), 1);
        assert_eq!(ws.closed_tabs().len(), 1);
        assert!(
            ws.closed_windows().is_empty(),
            "empty secondary window should not push duplicate closed window entry"
        );

        // Closing only tab in the last remaining window 1 spawns a fresh Blank tab instead of closing window 1
        let fx1 = ws.close_tab(tab1);
        assert!(fx1.closed_windows.is_empty());
        assert_eq!(ws.len(), 1);
        let win1 = ws.window(1).unwrap();
        assert_eq!(win1.tab_tree().nodes.len(), 1);
        assert!(win1.active_tab().unwrap().kind.is_blank());
    }

    #[test]
    fn test_workspace_session_json_roundtrip_strips_private_state_without_legacy_fields() {
        let mut t1 = TabTree::new();
        let pub_id = t1.add_tab(
            None,
            "Public".to_string(),
            ShellTabKind::View(WsTestRoute::Board("g".to_string())),
        );
        let _priv_tab = t1.add_private_tab(
            None,
            "Secret".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(777)),
        );
        let (mut ws, _) = WindowWorkspace::from_single_tree(
            1u64,
            t1,
            WindowGeometry {
                width: 1400.0,
                height: 900.0,
                sidebar_visible: true,
            },
        );

        let mut t2 = TabTree::new();
        t2.add_tab(
            None,
            "Secondary".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(88)),
        );
        let open2_fx = ws.open_window(
            2u64,
            t2,
            WindowGeometry {
                width: 1000.0,
                height: 700.0,
                sidebar_visible: false,
            },
            true,
        );
        let sec_pub = open2_fx.affected_tab.expect("remapped secondary tab id");
        assert_ne!(pub_id, sec_pub);

        let mut t3_priv = TabTree::new_private_window();
        t3_priv.add_private_tab(
            None,
            "Private Win".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(999)),
        );
        let _ = ws.open_window(3u64, t3_priv, WindowGeometry::default(), false);

        let json = ws.to_session_json().expect("serialize session");
        assert!(!json.contains("secondary_windows"));
        assert!(!json.contains("777"));
        assert!(!json.contains("999"));

        let mut next_wid = 100u64;
        let (restored, fx) = WindowWorkspace::<u64, WsTestRoute>::from_session_json(&json, || {
            next_wid += 1;
            next_wid
        })
        .expect("deserialize session");

        assert_eq!(restored.len(), 2);
        assert_eq!(restored.focused_id(), Some(102));
        assert_eq!(fx.focused_window, Some(102));
        assert_eq!(fx.opened_windows.len(), 2);
        assert!(restored.get_tab(pub_id).is_some());
        assert!(restored.get_tab(sec_pub).is_some());
        assert!(!restored.window(102).unwrap().geometry.sidebar_visible);
        assert_eq!(
            fx.activated_tabs.last().map(|(w, t, _, _)| (*w, *t)),
            Some((102, sec_pub))
        );
    }

    #[test]
    fn test_close_child_tabs_and_close_dead_404_tabs_promotes_live_children_and_preserves_reopen_order() {
        let mut tree = TabTree::new();
        let container = tree.add_tab(None, "Tech Container".to_string(), ShellTabKind::Container);
        let c1 = tree.add_tab(
            Some(container),
            "Child 1".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(1)),
        );
        let g1 = tree.add_tab(
            Some(c1),
            "Grandchild 1".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(11)),
        );
        let c2 = tree.add_tab(
            Some(container),
            "Child 2".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(2)),
        );
        let c3 = tree.add_tab(
            Some(container),
            "Child 3".to_string(),
            ShellTabKind::View(WsTestRoute::Thread(3)),
        );
        tree.select_tab(g1);

        let (mut ws, _) = WindowWorkspace::from_single_tree(1u64, tree, WindowGeometry::default());

        // 1. close_child_tabs closes all direct child subtrees while keeping `container` open & active,
        //    and marks `container` in `dirty_containers`.
        let close_children_fx = ws.close_child_tabs(container);
        assert_eq!(
            ws.window(1).unwrap().active_tab_id(),
            Some(container),
            "Closing child tabs while a grandchild was active must fall back to the parent tab"
        );
        assert!(
            !ws.window(1).unwrap().tab_tree().has_children(container),
            "All children under container must be closed"
        );
        assert!(
            close_children_fx
                .dirty_containers
                .iter()
                .any(|&(w, cid, _)| w == 1 && cid == container),
            "Container whose children were closed must be marked dirty"
        );

        // Reopening 3 times via ReopenClosedTab restores [c1 (with g1), c2, c3] in exact original order!
        let _ = ws.reopen_closed_tab(1, None);
        let _ = ws.reopen_closed_tab(1, None);
        let _ = ws.reopen_closed_tab(1, None);
        assert_eq!(
            ws.get_tab(container).unwrap().children,
            vec![c1, c2, c3],
            "Reopening closed child tabs must restore original sibling order"
        );
        assert_eq!(ws.get_tab(c1).unwrap().children, vec![g1]);

        // 2. Mark c1, g1, and c3 as 404'd, add a live grandchild g2 under c1, plus an unrelated root 404 tab!
        let g2_live = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(c1),
                    title: "Grandchild 2 Live".to_string(),
                    kind: ShellTabKind::View(WsTestRoute::Thread(12)),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let other_root_dead = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "Other Root Dead".to_string(),
                    kind: ShellTabKind::View(WsTestRoute::Thread(99)),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();

        let dead_badge = crate::tab::TabBadge {
            alert_label: Some("404".to_string()),
            ..Default::default()
        };
        for tid in [c1, g1, c3, other_root_dead] {
            let _ = ws.modify_tab(
                1,
                TabModifyOp::SetBadge {
                    tab_id: tid,
                    badge: dead_badge.clone(),
                },
            );
        }

        // Subtree dead sweep on `container`: closes g1, c1, and c3, promotes g2_live under `container`,
        // and leaves `other_root_dead` untouched!
        let sub_fx = ws.close_subtree_dead_tabs(container);
        assert!(!sub_fx.stashed_tabs.is_empty());
        assert!(ws.get_tab(c1).is_none());
        assert!(ws.get_tab(g1).is_none());
        assert!(ws.get_tab(c3).is_none());
        assert_eq!(
            ws.get_tab(container).unwrap().children,
            vec![g2_live, c2],
            "Live grandchild g2_live must be promoted up one level into container ahead of c2"
        );
        assert_eq!(ws.get_tab(g2_live).unwrap().parent_id, Some(container));
        assert!(
            ws.get_tab(other_root_dead).is_some(),
            "Subtree dead sweep on `container` must not close unrelated root 404 tabs"
        );

        // 3. Window dead sweep closes `other_root_dead` across the whole window!
        let win_fx = ws.close_window_dead_tabs(1);
        assert!(!win_fx.stashed_tabs.is_empty());
        assert!(ws.get_tab(other_root_dead).is_none());
        assert!(!ws.window(1).unwrap().tab_tree().has_any_dead_tabs());
    }

    #[test]
    fn test_tab_jump_list_back_forward_count_cap_prune_and_last_active_ping_pong() {
        let mut ws: WindowWorkspace<u64, String> = WindowWorkspace::new();
        let mut tree = TabTree::new();
        let tab_a = tree.add_tab(None, "Catalog".into(), ShellTabKind::View("cat".into()));
        let _ = ws.open_window(1, tree, WindowGeometry::default(), true);
        let tab_b = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(tab_a),
                    title: "Thread B".into(),
                    kind: ShellTabKind::View("b".into()),
                    force_private: false,
                    select: true,
                },
            )
            .affected_tab
            .unwrap();
        // Background open must NOT record into TabJumpList or last_active_tab
        let tab_bg = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(tab_a),
                    title: "Bg".into(),
                    kind: ShellTabKind::View("bg".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        assert_eq!(ws.window(1).unwrap().active_tab_id(), Some(tab_b));
        assert_eq!(ws.window(1).unwrap().tab_jump_list().entries(), &[tab_a, tab_b]);
        assert_eq!(ws.window(1).unwrap().last_active_tab(), Some(tab_a));

        // Select bg tab, then revisit tab_a -> [A, B, BG, A]
        let _ = ws.modify_tab(1, TabModifyOp::Select(tab_bg));
        let _ = ws.modify_tab(1, TabModifyOp::Select(tab_a));
        // Consecutive duplicate suppressed
        let _ = ws.modify_tab(1, TabModifyOp::Select(tab_a));
        assert_eq!(
            ws.window(1).unwrap().tab_jump_list().entries(),
            &[tab_a, tab_b, tab_bg, tab_a]
        );

        // Collapse tab_a so tab_b is hidden; stepping back 2 lands on tab_b and auto-expands tab_a!
        let _ = ws.modify_tab(
            1,
            TabModifyOp::SetCollapsed {
                tab_id: tab_a,
                collapsed: true,
            },
        );
        assert!(ws.get_tab(tab_a).unwrap().is_collapsed);
        let back_fx = ws.modify_tab(
            1,
            TabModifyOp::StepTabJumpList {
                direction: HistoryDirection::Back,
                steps: 2,
            },
        );
        assert_eq!(back_fx.affected_tab, Some(tab_b));
        assert_eq!(ws.window(1).unwrap().active_tab_id(), Some(tab_b));
        assert!(
            !ws.get_tab(tab_a).unwrap().is_collapsed,
            "Jumping to hidden child tab_b must auto-expand collapsed ancestor tab_a"
        );
        assert_eq!(
            ws.window(1).unwrap().last_active_tab(),
            Some(tab_a),
            "Count-prefix jump back must set last_active_tab to origin tab_a (not skipped tab_bg)"
        );

        // Forward 1 -> tab_bg
        let _ = ws.modify_tab(
            1,
            TabModifyOp::StepTabJumpList {
                direction: HistoryDirection::Forward,
                steps: 1,
            },
        );
        assert_eq!(ws.window(1).unwrap().active_tab_id(), Some(tab_bg));

        // SwitchLastActiveTab ping-pongs tab_bg <-> tab_b and truncates forward tail
        let _ = ws.modify_tab(1, TabModifyOp::SwitchLastActiveTab);
        assert_eq!(ws.window(1).unwrap().active_tab_id(), Some(tab_b));
        let _ = ws.modify_tab(1, TabModifyOp::SwitchLastActiveTab);
        assert_eq!(ws.window(1).unwrap().active_tab_id(), Some(tab_bg));

        // Closing tab_b prunes it and collapses any adjacent duplicates
        let _ = ws.close_tab(tab_b);
        assert!(!ws.window(1).unwrap().tab_jump_list().entries().contains(&tab_b));
        assert_ne!(ws.window(1).unwrap().last_active_tab(), Some(tab_b));

        // 64-entry cap on TabJumpList
        let mut jl = TabJumpList::default();
        for i in 1..=100u64 {
            jl.record(i);
        }
        assert_eq!(jl.entries().len(), DEFAULT_MAX_TAB_JUMP_LIST_LEN);
        assert_eq!(jl.entries().first(), Some(&37));
        assert_eq!(jl.entries().last(), Some(&100));
    }

    #[test]
    fn tab_selection_toggle_range_maximal_roots_and_session_ephemerality() {
        let mut ws: WindowWorkspace<u64, String> = WindowWorkspace::new();
        let mut tree = TabTree::new();
        let t1 = tree.add_tab(None, "T1".into(), ShellTabKind::View("t1".into()));
        let _ = ws.open_window(1, tree, WindowGeometry::default(), true);
        let t2 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T2".into(),
                    kind: ShellTabKind::View("t2".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t2a = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(t2),
                    title: "T2a".into(),
                    kind: ShellTabKind::View("t2a".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t3 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T3".into(),
                    kind: ShellTabKind::View("t3".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t4 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T4".into(),
                    kind: ShellTabKind::View("t4".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();

        // Active is t1. Ctrl+Click t3 seeds {t1, t3}.
        let _ = ws.modify_tab(1, TabModifyOp::ToggleTabSelection(t3));
        {
            let tree = &ws.window(1).unwrap().tab_tree;
            assert!(tree.is_tab_selected(t1));
            assert!(tree.is_tab_selected(t3));
            assert_eq!(tree.selected_tab_count(), 2);
            assert_eq!(tree.maximal_selected_roots(), vec![t1, t3]);
        }

        // Ctrl+Click t2 and t2a -> maximal_selected_roots drops t2a because t2 is selected.
        let _ = ws.modify_tab(1, TabModifyOp::ToggleTabSelection(t2));
        let _ = ws.modify_tab(1, TabModifyOp::ToggleTabSelection(t2a));
        assert_eq!(
            ws.window(1).unwrap().tab_tree.maximal_selected_roots(),
            vec![t1, t2, t3]
        );

        // Collapse t2, then Shift+Click from t1 to t4 must skip hidden child t2a.
        let _ = ws.modify_tab(1, TabModifyOp::Select(t1));
        assert!(!ws.window(1).unwrap().tab_tree.has_tab_selection());
        let _ = ws.modify_tab(
            1,
            TabModifyOp::SetCollapsed {
                tab_id: t2,
                collapsed: true,
            },
        );
        let _ = ws.modify_tab(1, TabModifyOp::SelectTabRangeTo(t4));
        {
            let tree = &ws.window(1).unwrap().tab_tree;
            assert!(tree.is_tab_selected(t1));
            assert!(tree.is_tab_selected(t2));
            assert!(!tree.is_tab_selected(t2a), "Collapsed descendant must be skipped");
            assert!(tree.is_tab_selected(t3));
            assert!(tree.is_tab_selected(t4));
            assert_eq!(tree.active_tab_id, Some(t1));
            assert_eq!(tree.selection_anchor, Some(t1));
        }

        // Session snapshot round-trip must never persist TabSelection.
        let snap = ws
            .window(1)
            .unwrap()
            .tab_tree
            .to_window_snapshot(1280, 840, true);
        let restored: TabTree<String> = TabTree::from_window_snapshot(snap, 100);
        assert!(!restored.has_tab_selection());
        assert_eq!(restored.selection_anchor, None);
    }

    #[test]
    fn promote_children_preserves_order_grandchildren_container_and_batch() {
        let mut ws: WindowWorkspace<u64, String> = WindowWorkspace::new();
        let mut tree = TabTree::new();
        let _initial = tree.add_tab(None, "Init".into(), ShellTabKind::View("init".into()));
        let _ = ws.open_window(1, tree, WindowGeometry::default(), true);
        let folder = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "Folder".into(),
                    kind: ShellTabKind::Container,
                    force_private: false,
                    select: true,
                },
            )
            .affected_tab
            .unwrap();
        let c1 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(folder),
                    title: "C1".into(),
                    kind: ShellTabKind::View("c1".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let gc1 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(c1),
                    title: "GC1".into(),
                    kind: ShellTabKind::View("gc1".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let c2 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(folder),
                    title: "C2".into(),
                    kind: ShellTabKind::View("c2".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let tail = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "Tail".into(),
                    kind: ShellTabKind::View("tail".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();

        assert!(ws.window(1).unwrap().tab_tree.can_promote_children(folder));
        assert!(!ws.window(1).unwrap().tab_tree.can_promote_children(c2));

        let fx = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::PromoteChildren(folder)));
        assert!(fx.session_dirty);

        let tree = &ws.window(1).unwrap().tab_tree;
        assert!(tree.nodes[&folder].children.is_empty());
        assert_eq!(tree.nodes[&c1].parent_id, None);
        assert_eq!(tree.nodes[&c2].parent_id, None);
        assert_eq!(tree.nodes[&gc1].parent_id, Some(c1));
        // Order: [initial, folder, c1, c2, tail]
        let pos_folder = tree.root_tabs.iter().position(|&id| id == folder).unwrap();
        assert_eq!(tree.root_tabs[pos_folder + 1], c1);
        assert_eq!(tree.root_tabs[pos_folder + 2], c2);
        assert_eq!(tree.root_tabs[pos_folder + 3], tail);
    }

    #[test]
    fn batch_indent_outdent_move_up_down_and_non_contiguous_indent() {
        let mut ws: WindowWorkspace<u64, String> = WindowWorkspace::new();
        let mut tree = TabTree::new();
        let t1 = tree.add_tab(None, "T1".into(), ShellTabKind::View("t1".into()));
        let _ = ws.open_window(1, tree, WindowGeometry::default(), true);
        let t2 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T2".into(),
                    kind: ShellTabKind::View("t2".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t3 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T3".into(),
                    kind: ShellTabKind::View("t3".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t4 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T4".into(),
                    kind: ShellTabKind::View("t4".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();

        // Select non-contiguous {t2, t4}: indent puts BOTH as children of t1 (preceding sibling of top target t2).
        let _ = ws.modify_tab(1, TabModifyOp::Select(t2));
        let _ = ws.modify_tab(1, TabModifyOp::ToggleTabSelection(t4));
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::IncreaseIndent(t2)));
        {
            let tree = &ws.window(1).unwrap().tab_tree;
            assert_eq!(tree.nodes[&t1].children, vec![t2, t4]);
            assert_eq!(tree.root_tabs, vec![t1, t3]);
            // TabSelection stays active across repeated arrange commands.
            assert!(tree.is_tab_selected(t2) && tree.is_tab_selected(t4));
        }

        // Repeating IncreaseIndent when top selected (t2) has no preceding sibling under t1 is a safe no-op.
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::IncreaseIndent(t2)));
        assert_eq!(ws.window(1).unwrap().tab_tree.nodes[&t1].children, vec![t2, t4]);

        // Outdent promotes {t2, t4} back to root right after t1 in original order [t1, t2, t4, t3].
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::DecreaseIndent(t2)));
        assert_eq!(
            ws.window(1).unwrap().tab_tree.root_tabs,
            vec![t1, t2, t4, t3]
        );

        // Move Up moves {t2, t4} to [t2, t4, t1, t3]; Move Up again at top edge must not scramble!
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::MoveUp(t2)));
        assert_eq!(
            ws.window(1).unwrap().tab_tree.root_tabs,
            vec![t2, t4, t1, t3]
        );
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::MoveUp(t2)));
        assert_eq!(
            ws.window(1).unwrap().tab_tree.root_tabs,
            vec![t2, t4, t1, t3]
        );

        // Move Down moves {t2, t4} down to [t1, t2, t4, t3], then [t1, t3, t2, t4], then clamps.
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::MoveDown(t2)));
        assert_eq!(
            ws.window(1).unwrap().tab_tree.root_tabs,
            vec![t1, t2, t4, t3]
        );
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::MoveDown(t2)));
        assert_eq!(
            ws.window(1).unwrap().tab_tree.root_tabs,
            vec![t1, t3, t2, t4]
        );
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::MoveDown(t2)));
        assert_eq!(
            ws.window(1).unwrap().tab_tree.root_tabs,
            vec![t1, t3, t2, t4]
        );
    }

    #[test]
    fn batch_close_move_subtrees_cycle_guard_and_tear_off_privacy() {
        let mut ws: WindowWorkspace<u64, String> = WindowWorkspace::new();
        let mut tree = TabTree::new();
        let t1 = tree.add_tab(None, "T1".into(), ShellTabKind::View("t1".into()));
        let _ = ws.open_window(1, tree, WindowGeometry::default(), true);
        let t2 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T2".into(),
                    kind: ShellTabKind::View("t2".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t2c = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(t2),
                    title: "T2c".into(),
                    kind: ShellTabKind::View("t2c".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t3 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T3".into(),
                    kind: ShellTabKind::View("t3".into()),
                    force_private: true,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let t4 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "T4".into(),
                    kind: ShellTabKind::View("t4".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();

        // Cycle guard: moving [t2, t4] inside t2c must be rejected cleanly.
        let cycle_fx = ws.move_subtrees(&[t2, t4], 1, SubtreeDropPos::Into(t2c));
        assert!(!cycle_fx.session_dirty);
        assert_eq!(ws.window(1).unwrap().tab_tree.nodes[&t2].parent_id, None);

        // Valid batch move: move [t2, t4] inside t1.
        let move_fx = ws.move_subtrees(&[t2, t4], 1, SubtreeDropPos::Into(t1));
        assert!(move_fx.session_dirty);
        assert_eq!(ws.window(1).unwrap().tab_tree.nodes[&t1].children, vec![t2, t4]);
        assert_eq!(ws.window(1).unwrap().tab_tree.nodes[&t2c].parent_id, Some(t2));

        // Tear off mixed private + normal [t3 (private), t4 (normal)] -> new window is normal, t3 stays private!
        let tear_fx = ws.tear_off_subtrees(&[t3, t4], || 2);
        assert!(!tear_fx.opened_windows.is_empty());
        assert!(!ws.window(2).unwrap().is_private_window());
        assert!(ws.window(2).unwrap().tab_tree.nodes[&t3].is_private);
        assert!(!ws.window(2).unwrap().tab_tree.nodes[&t4].is_private);

        // Tear off all-private [t3] -> new window inherits PrivateWindow = true!
        let priv_tear_fx = ws.tear_off_subtrees(&[t3], || 3);
        assert!(!priv_tear_fx.opened_windows.is_empty());
        assert!(ws.window(3).unwrap().is_private_window());

        // Batch close [t2, t2c] on window 1
        let close_fx = ws.close_tabs(&[t2, t2c]);
        assert!(close_fx.stashed_tabs.iter().any(|(id, _, _)| *id == t2));
        assert!(close_fx.stashed_tabs.iter().any(|(id, _, _)| *id == t2c));
        assert!(ws.get_tab(t2).is_none());
        // Undo restores t2 + t2c subtree
        let reopen_fx = ws.reopen_closed_tab(1, None);
        assert!(reopen_fx.affected_tab.is_some());
        assert!(ws.get_tab(t2).is_some());
        assert!(ws.get_tab(t2c).is_some());
    }

    #[test]
    fn tab_selection_single_root_dedup_row_targeting_edge_clamping_and_anchor_reset() {
        let mut ws: WindowWorkspace<u64, String> = WindowWorkspace::new();
        let mut tree = TabTree::new();
        let p1 = tree.add_tab(None, "P1".into(), ShellTabKind::View("p1".into()));
        let _ = ws.open_window(1, tree, WindowGeometry::default(), true);
        let p2 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "P2".into(),
                    kind: ShellTabKind::View("p2".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let c1 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(p2),
                    title: "C1".into(),
                    kind: ShellTabKind::View("c1".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let p3 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: None,
                    title: "P3".into(),
                    kind: ShellTabKind::View("p3".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();

        // Select {p2, c1} with active tab on c1 -> maximal root is [p2] (len == 1).
        let _ = ws.modify_tab(1, TabModifyOp::Select(p2));
        let _ = ws.modify_tab(1, TabModifyOp::StepExtendSelection(TabStep::NextVisible));
        {
            let t = &ws.window(1).unwrap().tab_tree;
            assert_eq!(t.active_tab_id, Some(c1));
            assert!(t.is_tab_selected(p2) && t.is_tab_selected(c1));
            assert_eq!(t.effective_target_tabs(c1), vec![p2]);
            // Row-targeted action on unselected p3 must target ONLY [p3], never hijack {p2, c1}.
            assert_eq!(t.effective_row_target_tabs(p3), vec![p3]);
            // Row-targeted action on selected c1 expands to maximal root [p2].
            assert_eq!(t.effective_row_target_tabs(c1), vec![p2]);
        }

        // Arrange MoveUp(c1) must move maximal root p2 up before p1 (not no-op on c1!).
        let _ = ws.modify_tab(1, TabModifyOp::Arrange(TreeArrange::MoveUp(c1)));
        assert_eq!(ws.window(1).unwrap().tab_tree.root_tabs, vec![p2, p1, p3]);

        // can_move_tabs_up / can_move_tabs_down respect sibling-group edge clamping.
        {
            let t = &ws.window(1).unwrap().tab_tree;
            assert!(!t.can_move_tabs_up(&[p2, p1]));
            assert!(t.can_move_tabs_down(&[p2, p1]));
            assert!(!t.can_move_tabs_down(&[p1, p3]));
            assert!(t.can_move_tabs_up(&[p1, p3]));
        }

        // extract_subtree / tear_off_subtree prunes moved tabs from source TabSelection.
        let _ = ws.tear_off_subtrees(&[p2], || 2);
        assert!(
            !ws.window(1).unwrap().tab_tree.has_tab_selection(),
            "Source window TabSelection must be pruned after single-root tear-off"
        );

        // Select(p1) -> Step(NextVisible) to p3 -> StepExtendSelection(PrevVisible) anchors at p3, not stale p1.
        let _ = ws.modify_tab(1, TabModifyOp::Select(p1));
        let _ = ws.modify_tab(1, TabModifyOp::Step(TabStep::NextVisible));
        assert_eq!(ws.window(1).unwrap().tab_tree.active_tab_id, Some(p3));
        assert_eq!(ws.window(1).unwrap().tab_tree.selection_anchor, None);
        let _ = ws.modify_tab(1, TabModifyOp::StepExtendSelection(TabStep::PrevVisible));
        {
            let t = &ws.window(1).unwrap().tab_tree;
            assert!(t.is_tab_selected(p3) && t.is_tab_selected(p1));
            assert_eq!(t.selection_anchor, Some(p3));
        }

        // Batch Collapse / Expand across multiple selected parent branches.
        let _c_p1 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(p1),
                    title: "C-P1".into(),
                    kind: ShellTabKind::View("cp1".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let _c_p3 = ws
            .modify_tab(
                1,
                TabModifyOp::AddTab {
                    parent_id: Some(p3),
                    title: "C-P3".into(),
                    kind: ShellTabKind::View("cp3".into()),
                    force_private: false,
                    select: false,
                },
            )
            .affected_tab
            .unwrap();
        let _ = ws.modify_tab(1, TabModifyOp::Select(p1));
        let _ = ws.modify_tab(1, TabModifyOp::ToggleTabSelection(p3));
        let _ = ws.modify_tab(1, TabModifyOp::CollapseOrSelectParent);
        assert!(ws.get_tab(p1).unwrap().is_collapsed);
        assert!(ws.get_tab(p3).unwrap().is_collapsed);
        let _ = ws.modify_tab(1, TabModifyOp::ExpandOrSelectChild);
        assert!(!ws.get_tab(p1).unwrap().is_collapsed);
        assert!(!ws.get_tab(p3).unwrap().is_collapsed);
    }

    #[test]
    fn step_history_preserves_and_restores_scroll_y_px() {
        let mut ws: WindowWorkspace<u32, String> = WindowWorkspace::new();
        let mut tree = TabTree::new();
        let t1 = tree.add_tab(None, "Page 1".into(), ShellTabKind::View("route-1".into()));
        let _ = ws.open_window(1, tree, WindowGeometry::default(), true);

        // Navigate in place to route-2, then stamp route-1's back-stack scroll offset.
        let _ = ws.modify_tab(
            1,
            TabModifyOp::UpdateRouteInPlace {
                tab_id: t1,
                title: Some("Page 2".into()),
                kind: ShellTabKind::View("route-2".into()),
                record_history: true,
            },
        );
        ws.set_latest_history_scroll_y(1, t1, false, 640.0);

        // Step Back: must emit restored_history_scrolls = [(t1, 640.0)].
        let fx_back = ws.modify_tab(
            1,
            TabModifyOp::StepHistory {
                tab_id: t1,
                direction: HistoryDirection::Back,
            },
        );
        assert_eq!(fx_back.restored_history_scrolls, vec![(t1, 640.0)]);
        assert_eq!(
            ws.get_tab(t1).and_then(|n| n.kind.as_view()),
            Some(&"route-1".to_string())
        );

        // Stamp route-2's forward-stack scroll offset before stepping Forward.
        ws.set_latest_history_scroll_y(1, t1, true, 1280.0);
        let fx_fwd = ws.modify_tab(
            1,
            TabModifyOp::StepHistory {
                tab_id: t1,
                direction: HistoryDirection::Forward,
            },
        );
        assert_eq!(fx_fwd.restored_history_scrolls, vec![(t1, 1280.0)]);
        assert_eq!(
            ws.get_tab(t1).and_then(|n| n.kind.as_view()),
            Some(&"route-2".to_string())
        );
    }
}
