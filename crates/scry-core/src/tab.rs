use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::feed::ContainerViewMode;

pub type TabId = u64;

pub const MAX_CLOSED_TABS: usize = 100;
pub const MAX_CLOSED_WINDOWS: usize = 100;
pub const MAX_ROUTE_HISTORY: usize = 64;

fn default_window_width_u32() -> u32 {
    1280
}

fn default_window_height_u32() -> u32 {
    840
}

fn default_sidebar_visible() -> bool {
    true
}

/// Normalizes a tab title onto a single whitespace-collapsed line.
pub fn sanitize_tab_title(raw: &str) -> String {
    let single_line = raw.replace("\r\n", " ").replace(['\n', '\r'], " ");
    single_line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Optional display metadata implemented by host route types `R` for sidebar icons, URL bar sync, and closed-history labels.
pub trait RouteMeta {
    fn canonical_uri(&self) -> Option<String> {
        None
    }

    fn default_title(&self) -> String {
        "Page".to_string()
    }

    fn default_icon(&self) -> &str {
        "🌐"
    }

    fn display_type(&self) -> &str {
        "Page"
    }
}

impl RouteMeta for () {}
impl RouteMeta for String {}

/// First-class browser-shell tab variants parameterized over the host route `R`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub enum ShellTabKind<R> {
    Blank,
    Container,
    View(R),
}

#[allow(clippy::derivable_impls)]
impl<R> Default for ShellTabKind<R> {
    fn default() -> Self {
        Self::Blank
    }
}

impl<R> ShellTabKind<R> {
    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Blank)
    }

    pub fn is_container(&self) -> bool {
        matches!(self, Self::Container)
    }

    pub fn as_view(&self) -> Option<&R> {
        match self {
            Self::View(r) => Some(r),
            Self::Blank | Self::Container => None,
        }
    }

    pub fn into_view(self) -> Option<R> {
        match self {
            Self::View(r) => Some(r),
            Self::Blank | Self::Container => None,
        }
    }
}

impl<R: RouteMeta> ShellTabKind<R> {
    pub fn canonical_uri(&self) -> Option<String> {
        match self {
            Self::Blank | Self::Container => None,
            Self::View(r) => r.canonical_uri(),
        }
    }

    pub fn default_icon(&self) -> &str {
        match self {
            Self::Container => "📁",
            Self::Blank => "📄",
            Self::View(r) => r.default_icon(),
        }
    }

    pub fn display_type(&self) -> &str {
        match self {
            Self::Container => "Container",
            Self::Blank => "New Tab",
            Self::View(r) => r.display_type(),
        }
    }
}

/// Domain-neutral notification/status badge projected onto a [`TabNode`] and rolled up to ancestors.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TabBadge {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub primary_count: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub highlight_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_label: Option<String>,
}

fn is_zero(v: &usize) -> bool {
    *v == 0
}

impl TabBadge {
    pub fn is_empty(&self) -> bool {
        self.primary_count == 0
            && self.highlight_count == 0
            && self.alert_label.as_deref().is_none_or(str::is_empty)
    }

    pub fn is_dead_404(&self) -> bool {
        self.alert_label.as_deref() == Some("404")
    }
}

fn default_empty_vec<T>() -> Vec<T> {
    Vec::new()
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// Single step in a tab's per-tab in-place navigation history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct RouteHistoryEntry<R> {
    pub title: String,
    pub kind: ShellTabKind<R>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub scroll_y_px: u32,
}

/// Bounded per-tab Back/Forward route stack recorded when a tab's route changes in-place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct RouteHistory<R> {
    #[serde(default = "default_empty_vec", skip_serializing_if = "Vec::is_empty")]
    pub back_stack: Vec<RouteHistoryEntry<R>>,
    #[serde(default = "default_empty_vec", skip_serializing_if = "Vec::is_empty")]
    pub forward_stack: Vec<RouteHistoryEntry<R>>,
}

impl<R> Default for RouteHistory<R> {
    fn default() -> Self {
        Self {
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
        }
    }
}

impl<R> RouteHistory<R> {
    pub fn is_empty(&self) -> bool {
        self.back_stack.is_empty() && self.forward_stack.is_empty()
    }

    pub fn can_go_back(&self) -> bool {
        !self.back_stack.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward_stack.is_empty()
    }

    pub fn push_back(&mut self, entry: RouteHistoryEntry<R>) {
        self.back_stack.push(entry);
        while self.back_stack.len() > MAX_ROUTE_HISTORY {
            self.back_stack.remove(0);
        }
        self.forward_stack.clear();
    }
}

/// Navigation intent returned by URL resolvers or view plugins to direct how the shell opens a route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavAction<R> {
    /// Opens a focused child tab under the reference tab, or replaces it in-place if it is a childless `Blank` tab.
    OpenNew { title: String, route: R },
    /// Opens an unfocused child tab in the background under the reference tab.
    OpenBackground { title: String, route: R },
    /// Focuses an existing tab in the same privacy scope matching `routes_match` (uncollapsing ancestors),
    /// or opens a new tab if none matches.
    FocusOrOpen {
        title: String,
        route: R,
        focus: bool,
    },
    /// Navigates the reference/active tab in-place, recording the prior route on its [`RouteHistory`] stack.
    ReplaceActive { title: String, route: R },
}

impl<R> NavAction<R> {
    pub fn route(&self) -> &R {
        match self {
            Self::OpenNew { route, .. }
            | Self::OpenBackground { route, .. }
            | Self::FocusOrOpen { route, .. }
            | Self::ReplaceActive { route, .. } => route,
        }
    }

    pub fn title(&self) -> &str {
        match self {
            Self::OpenNew { title, .. }
            | Self::OpenBackground { title, .. }
            | Self::FocusOrOpen { title, .. }
            | Self::ReplaceActive { title, .. } => title,
        }
    }
}

/// Result of applying a [`NavAction`] to a [`TabTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavOutcome {
    pub tab_id: TabId,
    pub was_existing: bool,
    pub replaced_in_place: bool,
    pub removed_blank_tab: Option<TabId>,
}

fn is_auto_container_mode(mode: &ContainerViewMode) -> bool {
    *mode == ContainerViewMode::Auto
}

/// Node in a hierarchical [`TabTree`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct TabNode<R> {
    pub id: TabId,
    pub parent_id: Option<TabId>,
    pub children: Vec<TabId>,
    pub title: String,
    pub kind: ShellTabKind<R>,
    pub is_collapsed: bool,
    #[serde(default, skip_serializing_if = "TabBadge::is_empty")]
    pub badge: TabBadge,
    #[serde(default)]
    pub is_private: bool,
    #[serde(
        default = "RouteHistory::default",
        skip_serializing_if = "RouteHistory::is_empty"
    )]
    pub route_history: RouteHistory<R>,
    #[serde(default, skip_serializing_if = "is_auto_container_mode")]
    pub container_view_mode: ContainerViewMode,
    #[serde(default)]
    pub watched: bool,
}

impl<R> TabNode<R> {
    pub fn new(id: TabId, parent_id: Option<TabId>, title: String, kind: ShellTabKind<R>) -> Self {
        Self {
            id,
            parent_id,
            children: Vec::new(),
            title: sanitize_tab_title(&title),
            kind,
            is_collapsed: false,
            badge: TabBadge::default(),
            is_private: false,
            route_history: RouteHistory::default(),
            container_view_mode: ContainerViewMode::Auto,
            watched: false,
        }
    }

    pub fn is_container(&self) -> bool {
        self.kind.is_container()
    }

    pub fn is_empty_container(&self) -> bool {
        self.is_container() && self.children.is_empty()
    }

    pub fn is_dead_404(&self) -> bool {
        self.badge.is_dead_404()
    }
}

/// Flattened visible row item produced by [`TabTree::flatten_visible`] for sidebar rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatTabItem<R> {
    pub id: TabId,
    pub depth: usize,
    pub title: String,
    pub kind: ShellTabKind<R>,
    pub is_collapsed: bool,
    pub has_children: bool,
    pub has_dead_in_subtree: bool,
    pub children_count: usize,
    pub is_active: bool,
    pub is_container: bool,
    pub parent_id: Option<TabId>,
    pub badge: TabBadge,
    pub total_primary_count: usize,
    pub total_highlight_count: usize,
    pub effective_highlight_label: Option<String>,
    pub is_private: bool,
    pub watched: bool,
}

/// Detached, self-contained subtree of tabs (root first, followed by descendants in pre-order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct TabSubtree<R> {
    pub root_id: TabId,
    pub nodes: Vec<TabNode<R>>,
    pub old_parent_id: Option<TabId>,
    pub old_sibling_index: usize,
}

impl<R> TabSubtree<R> {
    pub fn root_node(&self) -> Option<&TabNode<R>> {
        self.nodes.first()
    }

    pub fn title(&self) -> &str {
        self.root_node()
            .map(|n| n.title.as_str())
            .unwrap_or("Closed Tab")
    }

    pub fn descendant_count(&self) -> usize {
        self.nodes.len().saturating_sub(1)
    }

    pub fn is_private(&self) -> bool {
        self.nodes.first().is_some_and(|n| n.is_private)
    }

    /// Returns `false` for a single childless [`ShellTabKind::Blank`] tab without route history so
    /// untouched empty tabs do not clutter closed-tab history.
    pub fn should_record_in_history(&self) -> bool {
        !(self.nodes.len() == 1
            && self
                .nodes
                .first()
                .is_some_and(|n| n.kind.is_blank() && n.route_history.is_empty()))
    }
}

/// Entry in the bounded LIFO closed-tabs history stack (`Ctrl+Shift+T`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct ClosedTabEntry<R> {
    pub subtree: TabSubtree<R>,
}

impl<R> ClosedTabEntry<R> {
    pub fn title(&self) -> &str {
        self.subtree.title()
    }

    pub fn descendant_count(&self) -> usize {
        self.subtree.descendant_count()
    }

    pub fn is_private(&self) -> bool {
        self.subtree.is_private()
    }
}

/// Serialized snapshot of an application window's tab tree and dimensions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct WindowTreeSnapshot<R> {
    pub nodes: HashMap<TabId, TabNode<R>>,
    pub root_tabs: Vec<TabId>,
    pub active_tab_id: Option<TabId>,
    #[serde(default = "default_window_width_u32")]
    pub width: u32,
    #[serde(default = "default_window_height_u32")]
    pub height: u32,
    #[serde(default = "default_sidebar_visible")]
    pub sidebar_visible: bool,
    #[serde(default)]
    pub is_private_window: bool,
}

impl<R> WindowTreeSnapshot<R> {
    pub fn is_private(&self) -> bool {
        self.is_private_window || self.nodes.values().any(|n| n.is_private)
    }

    pub fn has_meaningful_tabs(&self) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        if self.nodes.len() == 1 {
            return self
                .nodes
                .values()
                .next()
                .is_some_and(|n| !n.kind.is_blank() || !n.route_history.is_empty());
        }
        true
    }

    pub fn display_title(&self) -> String {
        let primary_title = self
            .active_tab_id
            .and_then(|id| self.nodes.get(&id))
            .or_else(|| self.root_tabs.first().and_then(|id| self.nodes.get(id)))
            .map(|n| n.title.as_str())
            .unwrap_or("Window");
        let extra = self.nodes.len().saturating_sub(1);
        if extra > 0 {
            format!("{} (+{} tabs)", primary_title, extra)
        } else {
            primary_title.to_string()
        }
    }
}

/// Entry in the bounded LIFO closed-windows history stack (`Ctrl+Shift+N`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct ClosedWindowEntry<R> {
    pub window: WindowTreeSnapshot<R>,
}

impl<R> ClosedWindowEntry<R> {
    pub fn tab_count(&self) -> usize {
        self.window.nodes.len()
    }

    pub fn display_title(&self) -> String {
        self.window.display_title()
    }

    pub fn is_private(&self) -> bool {
        self.window.is_private()
    }
}

/// Hierarchical Tree Style Tab state machine for a single browser window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: DeserializeOwned"))]
pub struct TabTree<R> {
    pub nodes: HashMap<TabId, TabNode<R>>,
    pub root_tabs: Vec<TabId>,
    pub active_tab_id: Option<TabId>,
    next_id: u64,
    #[serde(default)]
    pub is_private_window: bool,
    /// Transient per-window multi-tab selection (`TabSelection`); never persisted to disk.
    #[serde(skip)]
    pub selected_tabs: HashSet<TabId>,
    /// Inclusive range anchor for `Shift+Click` / keyboard extend selection; never persisted.
    #[serde(skip)]
    pub selection_anchor: Option<TabId>,
}

impl<R> Default for TabTree<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R> TabTree<R> {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            root_tabs: Vec::new(),
            active_tab_id: None,
            next_id: 1,
            is_private_window: false,
            selected_tabs: HashSet::new(),
            selection_anchor: None,
        }
    }

    pub fn new_private_window() -> Self {
        let mut tree = Self::new();
        tree.is_private_window = true;
        tree
    }

    pub fn next_id_value(&self) -> u64 {
        let max_existing = self
            .nodes
            .keys()
            .copied()
            .max()
            .map(|m| m + 1)
            .unwrap_or(1);
        self.next_id.max(max_existing)
    }

    pub fn bump_next_id(&mut self, min_next_id: u64) {
        if min_next_id > self.next_id {
            self.next_id = min_next_id;
        }
    }

    /// Remaps any node IDs in this tree that collide with `reserved_ids`, updating `root_tabs`,
    /// `active_tab_id`, `parent_id`, and `children` links in-place so cross-window ID collisions
    /// can never occur.
    pub fn remap_colliding_ids(&mut self, reserved_ids: &HashSet<TabId>, next_id: &mut u64) {
        let mut sorted_ids: Vec<TabId> = self.nodes.keys().copied().collect();
        sorted_ids.sort_unstable();
        for &id in &sorted_ids {
            if id >= *next_id {
                *next_id = id + 1;
            }
        }
        let mut remap: HashMap<TabId, TabId> = HashMap::new();
        for id in sorted_ids {
            if reserved_ids.contains(&id) {
                while reserved_ids.contains(next_id) || self.nodes.contains_key(next_id) {
                    *next_id += 1;
                }
                let fresh = *next_id;
                *next_id += 1;
                remap.insert(id, fresh);
            }
        }
        if remap.is_empty() {
            self.bump_next_id(*next_id);
            return;
        }

        let old_nodes = std::mem::take(&mut self.nodes);
        for (old_id, mut node) in old_nodes {
            let new_id = remap.get(&old_id).copied().unwrap_or(old_id);
            node.id = new_id;
            node.parent_id = node
                .parent_id
                .map(|pid| remap.get(&pid).copied().unwrap_or(pid));
            for child_id in &mut node.children {
                if let Some(&mapped) = remap.get(child_id) {
                    *child_id = mapped;
                }
            }
            self.nodes.insert(new_id, node);
        }
        for root_id in &mut self.root_tabs {
            if let Some(&mapped) = remap.get(root_id) {
                *root_id = mapped;
            }
        }
        if let Some(active) = self.active_tab_id
            && let Some(&mapped) = remap.get(&active)
        {
            self.active_tab_id = Some(mapped);
        }
        self.bump_next_id(*next_id);
    }

    fn alloc_id(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn is_replaceable_blank_tab(&self, id: TabId) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|n| n.kind.is_blank() && n.children.is_empty())
    }

    /// Resolves `(target_parent_id, force_private)` when submitting a URL from the address bar:
    /// - Replaceable `Blank` tabs return `Some(active_id)` so they navigate in-place.
    /// - `Container` tabs return `Some(active_id)` so URLs submitted on a folder open inside it.
    /// - Regular `View` tabs (and non-replaceable `Blank` tabs with children) return
    ///   `active_node.parent_id` so the new tab opens as a **sibling** to the current tab,
    ///   preserving private context even when the active tab is a root `PrivateTab`.
    pub fn url_bar_nav_target(&self) -> (Option<TabId>, bool) {
        let active_id = self.active_tab_id;
        let is_priv = self.is_private_context(active_id);
        let target_parent = match active_id {
            Some(aid) if self.is_replaceable_blank_tab(aid) => Some(aid),
            Some(aid) => match self.nodes.get(&aid) {
                Some(node) if node.is_container() => Some(aid),
                Some(node) => node.parent_id,
                None => None,
            },
            None => None,
        };
        (target_parent, is_priv)
    }

    pub fn can_go_back(&self, id: TabId) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|n| n.route_history.can_go_back())
    }

    pub fn can_go_forward(&self, id: TabId) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|n| n.route_history.can_go_forward())
    }

    /// Updates a tab's `title` and `kind` without pushing to `route_history` (e.g. when hydrating metadata).
    pub fn set_tab_kind_without_history(
        &mut self,
        id: TabId,
        title: Option<String>,
        kind: ShellTabKind<R>,
    ) -> bool {
        if let Some(node) = self.nodes.get_mut(&id) {
            if let Some(t) = title {
                node.title = sanitize_tab_title(&t);
            }
            node.kind = kind;
            true
        } else {
            false
        }
    }

    pub fn add_container(&mut self, parent_id: Option<TabId>, title: String) -> TabId {
        self.add_tab(parent_id, title, ShellTabKind::Container)
    }

    /// Adds a new tab into the tree without focusing/selecting it.
    /// Automatically inherits `is_private = true` if this is a private window or if `parent_id` is private.
    pub fn add_tab_unfocused(
        &mut self,
        parent_id: Option<TabId>,
        title: String,
        kind: ShellTabKind<R>,
    ) -> TabId {
        let clean_title = sanitize_tab_title(&title);
        let id = self.alloc_id();
        let valid_parent = parent_id.filter(|pid| self.nodes.contains_key(pid));
        let inherit_private = self.is_private_window
            || valid_parent
                .and_then(|pid| self.nodes.get(&pid))
                .is_some_and(|p| p.is_private);

        let mut node = TabNode::new(id, valid_parent, clean_title, kind);
        node.is_private = inherit_private;
        self.nodes.insert(id, node);

        if let Some(pid) = valid_parent {
            if let Some(parent_node) = self.nodes.get_mut(&pid) {
                parent_node.children.push(id);
                parent_node.is_collapsed = false;
            }
        } else {
            self.root_tabs.push(id);
        }

        id
    }

    /// Adds a new tab into the tree and selects it.
    pub fn add_tab(
        &mut self,
        parent_id: Option<TabId>,
        title: String,
        kind: ShellTabKind<R>,
    ) -> TabId {
        let id = self.add_tab_unfocused(parent_id, title, kind);
        self.active_tab_id = Some(id);
        id
    }

    /// Adds an explicitly private tab (`is_private = true`) into the tree and selects it.
    pub fn add_private_tab(
        &mut self,
        parent_id: Option<TabId>,
        title: String,
        kind: ShellTabKind<R>,
    ) -> TabId {
        let id = self.add_tab_unfocused(parent_id, title, kind);
        if let Some(node) = self.nodes.get_mut(&id) {
            node.is_private = true;
        }
        self.active_tab_id = Some(id);
        id
    }

    pub fn mark_subtree_private(&mut self, id: TabId) {
        let mut all_ids = vec![id];
        self.collect_descendants(id, &mut all_ids);
        for node_id in all_ids {
            if let Some(node) = self.nodes.get_mut(&node_id) {
                node.is_private = true;
            }
        }
    }

    pub fn get_node(&self, id: TabId) -> Option<&TabNode<R>> {
        self.nodes.get(&id)
    }

    pub fn get_node_mut(&mut self, id: TabId) -> Option<&mut TabNode<R>> {
        self.nodes.get_mut(&id)
    }

    pub fn select_tab(&mut self, id: TabId) {
        if self.nodes.contains_key(&id) {
            self.active_tab_id = Some(id);
        }
    }

    pub fn get_active_tab(&self) -> Option<&TabNode<R>> {
        self.active_tab_id.and_then(|id| self.nodes.get(&id))
    }

    pub fn toggle_collapse(&mut self, id: TabId) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.is_collapsed = !node.is_collapsed;
        }
    }

    pub fn set_collapsed(&mut self, id: TabId, collapsed: bool) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.is_collapsed = collapsed;
        }
    }

    /// Expands every collapsed ancestor of `id` so the tab is visible in the sidebar tree.
    pub fn expand_ancestors(&mut self, id: TabId) {
        let mut cur = self.nodes.get(&id).and_then(|n| n.parent_id);
        let mut steps = 0usize;
        let max_steps = self.nodes.len();
        while let Some(pid) = cur {
            if steps >= max_steps {
                break;
            }
            steps += 1;
            if let Some(parent) = self.nodes.get_mut(&pid) {
                parent.is_collapsed = false;
                cur = parent.parent_id;
            } else {
                break;
            }
        }
    }

    pub fn rename_tab(&mut self, id: TabId, new_title: String) {
        let clean_title = sanitize_tab_title(&new_title);
        if let Some(node) = self.nodes.get_mut(&id) {
            node.title = clean_title;
        }
    }

    pub fn set_tab_badge(&mut self, id: TabId, badge: TabBadge) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.badge = badge;
        }
    }

    pub fn is_descendant(&self, ancestor_id: TabId, target_id: TabId) -> bool {
        let mut current = self.nodes.get(&target_id).and_then(|n| n.parent_id);
        let mut visited = HashSet::new();
        while let Some(pid) = current {
            if pid == ancestor_id {
                return true;
            }
            if !visited.insert(pid) {
                break;
            }
            current = self.nodes.get(&pid).and_then(|n| n.parent_id);
        }
        false
    }

    fn detach_from_parent(&mut self, id: TabId) {
        let old_parent = self.nodes.get(&id).and_then(|n| n.parent_id);
        if let Some(pid) = old_parent {
            if let Some(parent) = self.nodes.get_mut(&pid) {
                parent.children.retain(|&c| c != id);
            }
        } else {
            self.root_tabs.retain(|&r| r != id);
        }
    }

    pub fn has_children(&self, id: TabId) -> bool {
        self.nodes.get(&id).is_some_and(|n| !n.children.is_empty())
    }

    pub fn has_any_dead_tabs(&self) -> bool {
        self.nodes.values().any(TabNode::is_dead_404)
    }

    pub fn has_dead_tabs_in_subtree(&self, id: TabId) -> bool {
        let mut stack = vec![id];
        let mut visited = HashSet::new();
        while let Some(cur) = stack.pop() {
            if !visited.insert(cur) {
                continue;
            }
            if let Some(node) = self.nodes.get(&cur) {
                if node.is_dead_404() {
                    return true;
                }
                stack.extend(node.children.iter().copied());
            }
        }
        false
    }

    /// Collects all 404'd (`badge.alert_label == "404"`) tab IDs in `root_id`'s subtree
    /// (including `root_id` itself if 404'd) in reverse-sibling post-order so closing them
    /// after [`Self::promote_direct_children`] preserves live descendants and closed-tab order.
    pub fn dead_tabs_post_order_in_subtree(&self, root_id: TabId) -> Vec<TabId> {
        let mut out = Vec::new();
        let mut visited = HashSet::new();
        self.collect_dead_post_order(root_id, &mut visited, &mut out);
        out
    }

    /// Collects all 404'd (`badge.alert_label == "404"`) tab IDs across the entire tree
    /// in reverse-sibling post-order.
    pub fn dead_tabs_post_order_in_tree(&self) -> Vec<TabId> {
        let mut out = Vec::new();
        let mut visited = HashSet::new();
        for &root_id in self.root_tabs.iter().rev() {
            self.collect_dead_post_order(root_id, &mut visited, &mut out);
        }
        out
    }

    fn collect_dead_post_order(
        &self,
        id: TabId,
        visited: &mut HashSet<TabId>,
        out: &mut Vec<TabId>,
    ) {
        if !visited.insert(id) {
            return;
        }
        if let Some(node) = self.nodes.get(&id) {
            for &child_id in node.children.iter().rev() {
                self.collect_dead_post_order(child_id, visited, out);
            }
            if node.is_dead_404() {
                out.push(id);
            }
        }
    }

    pub fn promote_direct_children(&mut self, id: TabId) {
        let Some(old_parent) = self.nodes.get(&id).map(|n| n.parent_id) else {
            return;
        };
        let direct_children = self
            .nodes
            .get_mut(&id)
            .map(|n| std::mem::take(&mut n.children))
            .unwrap_or_default();
        if direct_children.is_empty() {
            return;
        }
        for &child_id in &direct_children {
            if let Some(child_node) = self.nodes.get_mut(&child_id) {
                child_node.parent_id = old_parent;
            }
        }
        if let Some(pid) = old_parent {
            if let Some(parent) = self.nodes.get_mut(&pid) {
                let insert_pos = parent
                    .children
                    .iter()
                    .position(|&c| c == id)
                    .map(|p| p + 1)
                    .unwrap_or(parent.children.len());
                for (offset, child_id) in direct_children.into_iter().enumerate() {
                    parent.children.insert(insert_pos + offset, child_id);
                }
            }
        } else {
            let insert_pos = self
                .root_tabs
                .iter()
                .position(|&r| r == id)
                .map(|p| p + 1)
                .unwrap_or(self.root_tabs.len());
            for (offset, child_id) in direct_children.into_iter().enumerate() {
                self.root_tabs.insert(insert_pos + offset, child_id);
            }
        }
    }

    pub fn drop_into(&mut self, dragged_id: TabId, target_parent_id: TabId) -> bool {
        if dragged_id == target_parent_id {
            return false;
        }
        if !self.nodes.contains_key(&dragged_id) || !self.nodes.contains_key(&target_parent_id) {
            return false;
        }
        if self.is_descendant(dragged_id, target_parent_id) {
            self.promote_direct_children(dragged_id);
        }

        self.detach_from_parent(dragged_id);

        if let Some(node) = self.nodes.get_mut(&dragged_id) {
            node.parent_id = Some(target_parent_id);
        }
        if let Some(target) = self.nodes.get_mut(&target_parent_id) {
            target.children.retain(|&c| c != dragged_id);
            target.children.push(dragged_id);
            target.is_collapsed = false;
        }
        if self.is_private_window
            || self
                .nodes
                .get(&target_parent_id)
                .is_some_and(|p| p.is_private)
        {
            self.mark_subtree_private(dragged_id);
        }
        true
    }

    pub fn drop_before(&mut self, dragged_id: TabId, target_sibling_id: TabId) -> bool {
        if dragged_id == target_sibling_id {
            return false;
        }
        if !self.nodes.contains_key(&dragged_id) || !self.nodes.contains_key(&target_sibling_id) {
            return false;
        }
        if self.is_descendant(dragged_id, target_sibling_id) {
            self.promote_direct_children(dragged_id);
        }

        let target_parent = self.nodes.get(&target_sibling_id).and_then(|n| n.parent_id);
        self.detach_from_parent(dragged_id);

        if let Some(node) = self.nodes.get_mut(&dragged_id) {
            node.parent_id = target_parent;
        }

        if let Some(pid) = target_parent {
            if let Some(parent) = self.nodes.get_mut(&pid) {
                if let Some(pos) = parent.children.iter().position(|&c| c == target_sibling_id) {
                    parent.children.insert(pos, dragged_id);
                } else {
                    parent.children.push(dragged_id);
                }
            }
        } else if let Some(pos) = self.root_tabs.iter().position(|&r| r == target_sibling_id) {
            self.root_tabs.insert(pos, dragged_id);
        } else {
            self.root_tabs.push(dragged_id);
        }
        if self.is_private_window
            || target_parent
                .and_then(|pid| self.nodes.get(&pid))
                .is_some_and(|p| p.is_private)
        {
            self.mark_subtree_private(dragged_id);
        }
        true
    }

    pub fn drop_after(&mut self, dragged_id: TabId, target_sibling_id: TabId) -> bool {
        if dragged_id == target_sibling_id {
            return false;
        }
        if !self.nodes.contains_key(&dragged_id) || !self.nodes.contains_key(&target_sibling_id) {
            return false;
        }
        if self.is_descendant(dragged_id, target_sibling_id) {
            self.promote_direct_children(dragged_id);
        }

        let target_parent = self.nodes.get(&target_sibling_id).and_then(|n| n.parent_id);
        self.detach_from_parent(dragged_id);

        if let Some(node) = self.nodes.get_mut(&dragged_id) {
            node.parent_id = target_parent;
        }

        if let Some(pid) = target_parent {
            if let Some(parent) = self.nodes.get_mut(&pid) {
                if let Some(pos) = parent.children.iter().position(|&c| c == target_sibling_id) {
                    parent.children.insert(pos + 1, dragged_id);
                } else {
                    parent.children.push(dragged_id);
                }
            }
        } else if let Some(pos) = self.root_tabs.iter().position(|&r| r == target_sibling_id) {
            self.root_tabs.insert(pos + 1, dragged_id);
        } else {
            self.root_tabs.push(dragged_id);
        }
        if self.is_private_window
            || target_parent
                .and_then(|pid| self.nodes.get(&pid))
                .is_some_and(|p| p.is_private)
        {
            self.mark_subtree_private(dragged_id);
        }
        true
    }

    pub fn move_to_root_end(&mut self, dragged_id: TabId) -> bool {
        if !self.nodes.contains_key(&dragged_id) {
            return false;
        }
        self.detach_from_parent(dragged_id);
        if let Some(node) = self.nodes.get_mut(&dragged_id) {
            node.parent_id = None;
        }
        self.root_tabs.push(dragged_id);
        true
    }

    pub fn count_descendants(&self, id: TabId) -> usize {
        let mut desc = Vec::new();
        self.collect_descendants(id, &mut desc);
        desc.len()
    }

    pub fn move_up(&mut self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        if let Some(pid) = parent_id {
            if let Some(parent) = self.nodes.get_mut(&pid)
                && let Some(pos) = parent.children.iter().position(|&c| c == id)
                && pos > 0
            {
                parent.children.swap(pos, pos - 1);
                return true;
            }
        } else if let Some(pos) = self.root_tabs.iter().position(|&r| r == id)
            && pos > 0
        {
            self.root_tabs.swap(pos, pos - 1);
            return true;
        }
        false
    }

    pub fn move_down(&mut self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        if let Some(pid) = parent_id {
            if let Some(parent) = self.nodes.get_mut(&pid)
                && let Some(pos) = parent.children.iter().position(|&c| c == id)
                && pos + 1 < parent.children.len()
            {
                parent.children.swap(pos, pos + 1);
                return true;
            }
        } else if let Some(pos) = self.root_tabs.iter().position(|&r| r == id)
            && pos + 1 < self.root_tabs.len()
        {
            self.root_tabs.swap(pos, pos + 1);
            return true;
        }
        false
    }

    pub fn can_move_up(&self, id: TabId) -> bool {
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        if let Some(pid) = parent_id {
            self.nodes
                .get(&pid)
                .and_then(|p| p.children.iter().position(|&c| c == id))
                .is_some_and(|pos| pos > 0)
        } else {
            self.root_tabs
                .iter()
                .position(|&r| r == id)
                .is_some_and(|pos| pos > 0)
        }
    }

    pub fn can_move_down(&self, id: TabId) -> bool {
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        if let Some(pid) = parent_id {
            self.nodes.get(&pid).is_some_and(|p| {
                p.children
                    .iter()
                    .position(|&c| c == id)
                    .is_some_and(|pos| pos + 1 < p.children.len())
            })
        } else {
            self.root_tabs
                .iter()
                .position(|&r| r == id)
                .is_some_and(|pos| pos + 1 < self.root_tabs.len())
        }
    }

    pub fn can_increase_indent(&self, id: TabId) -> bool {
        self.can_move_up(id)
    }

    pub fn can_decrease_indent(&self, id: TabId) -> bool {
        self.nodes.get(&id).and_then(|n| n.parent_id).is_some()
    }

    pub fn can_move_to_new_window(&self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        self.root_tabs.len() > 1 || self.nodes.get(&id).and_then(|n| n.parent_id).is_some()
    }

    pub fn increase_indent(&mut self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        let prev_sibling = if let Some(pid) = parent_id {
            let Some(parent) = self.nodes.get(&pid) else {
                return false;
            };
            let Some(pos) = parent.children.iter().position(|&c| c == id) else {
                return false;
            };
            if pos == 0 {
                return false;
            }
            parent.children[pos - 1]
        } else {
            let Some(pos) = self.root_tabs.iter().position(|&r| r == id) else {
                return false;
            };
            if pos == 0 {
                return false;
            }
            self.root_tabs[pos - 1]
        };

        self.drop_into(id, prev_sibling)
    }

    pub fn decrease_indent(&mut self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        let Some(parent_id) = self.nodes.get(&id).and_then(|n| n.parent_id) else {
            return false;
        };
        self.drop_after(id, parent_id)
    }

    // -------------------------------------------------------------------------
    // TabSelection (Multi-Tab Selection) & Batch Tree Operations
    // -------------------------------------------------------------------------

    pub fn is_tab_selected(&self, id: TabId) -> bool {
        self.selected_tabs.contains(&id)
    }

    pub fn selected_tab_count(&self) -> usize {
        self.selected_tabs.len()
    }

    pub fn has_tab_selection(&self) -> bool {
        !self.selected_tabs.is_empty()
    }

    pub fn clear_tab_selection(&mut self) {
        self.selected_tabs.clear();
        self.selection_anchor = None;
    }

    /// Removes any tab IDs from `selected_tabs` / `selection_anchor` that are no longer live.
    pub fn prune_tab_selection(&mut self) {
        self.selected_tabs.retain(|id| self.nodes.contains_key(id));
        if self.selected_tabs.is_empty() {
            self.selection_anchor = None;
        } else if let Some(anchor) = self.selection_anchor
            && !self.nodes.contains_key(&anchor)
        {
            self.selection_anchor = self.active_tab_id;
        }
    }

    /// Toggles `id` in `TabSelection` (`Ctrl/Cmd+Click` file-explorer semantics):
    /// if `selected_tabs` was empty and `active_tab_id` differs from `id`, seeds `{active, id}`
    /// before updating the range anchor to `id`.
    pub fn toggle_tab_selected(&mut self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        if self.selected_tabs.is_empty()
            && let Some(active) = self.active_tab_id
            && active != id
            && self.nodes.contains_key(&active)
        {
            self.selected_tabs.insert(active);
            self.selected_tabs.insert(id);
            self.selection_anchor = Some(id);
            return true;
        }
        if !self.selected_tabs.remove(&id) {
            self.selected_tabs.insert(id);
        }
        self.selection_anchor = if self.selected_tabs.is_empty() {
            None
        } else {
            Some(id)
        };
        true
    }

    /// Toggles the active tab in/out of `TabSelection` (`Ctrl+Alt+Shift+Space`).
    pub fn toggle_active_tab_selected(&mut self) -> bool {
        let Some(active) = self.active_tab_id else {
            return false;
        };
        if !self.nodes.contains_key(&active) {
            return false;
        }
        if !self.selected_tabs.remove(&active) {
            self.selected_tabs.insert(active);
        }
        self.selection_anchor = if self.selected_tabs.is_empty() {
            None
        } else {
            Some(active)
        };
        true
    }

    /// Returns the flat DFS order of all currently visible sidebar tab IDs (skipping hidden
    /// descendants inside collapsed branches).
    pub fn visible_tab_ids(&self) -> Vec<TabId> {
        let mut out = Vec::with_capacity(self.nodes.len());
        for &root_id in &self.root_tabs {
            self.collect_visible_ids_dfs(root_id, &mut out);
        }
        out
    }

    fn collect_visible_ids_dfs(&self, id: TabId, out: &mut Vec<TabId>) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        out.push(id);
        if !node.is_collapsed {
            for &child in &node.children {
                self.collect_visible_ids_dfs(child, out);
            }
        }
    }

    /// Returns the full DFS order of every live tab ID (including collapsed descendants).
    pub fn all_tab_ids_dfs(&self) -> Vec<TabId> {
        let mut out = Vec::with_capacity(self.nodes.len());
        for &root_id in &self.root_tabs {
            self.collect_all_ids_dfs(root_id, &mut out);
        }
        out
    }

    fn collect_all_ids_dfs(&self, id: TabId, out: &mut Vec<TabId>) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        out.push(id);
        for &child in &node.children {
            self.collect_all_ids_dfs(child, out);
        }
    }

    /// Selects the inclusive contiguous range of visible sidebar tabs between `selection_anchor`
    /// (falling back to `active_tab_id` or `target`) and `target` (`Shift+Click` / keyboard extend).
    pub fn select_tab_range_to(&mut self, target: TabId) -> bool {
        if !self.nodes.contains_key(&target) {
            return false;
        }
        let visible = self.visible_tab_ids();
        let Some(target_pos) = visible.iter().position(|&id| id == target) else {
            return false;
        };
        let anchor = self
            .selection_anchor
            .filter(|a| visible.contains(a))
            .or_else(|| self.active_tab_id.filter(|a| visible.contains(a)))
            .unwrap_or(target);
        let Some(anchor_pos) = visible.iter().position(|&id| id == anchor) else {
            return false;
        };
        let (lo, hi) = if anchor_pos <= target_pos {
            (anchor_pos, target_pos)
        } else {
            (target_pos, anchor_pos)
        };
        self.selected_tabs.clear();
        for &id in &visible[lo..=hi] {
            self.selected_tabs.insert(id);
        }
        self.selection_anchor = Some(anchor);
        true
    }

    /// Selects all currently visible sidebar tabs.
    pub fn select_all_visible_tabs(&mut self) -> bool {
        let visible = self.visible_tab_ids();
        if visible.is_empty() {
            return false;
        }
        self.selected_tabs.clear();
        for id in visible {
            self.selected_tabs.insert(id);
        }
        self.selection_anchor = self.active_tab_id;
        true
    }

    /// Returns true if any ancestor of `id` is in `set`.
    fn has_ancestor_in(&self, id: TabId, set: &HashSet<TabId>) -> bool {
        let mut cursor = self.nodes.get(&id).and_then(|n| n.parent_id);
        let mut hops = 0usize;
        while let Some(pid) = cursor {
            if set.contains(&pid) {
                return true;
            }
            hops += 1;
            if hops > self.nodes.len() {
                break;
            }
            cursor = self.nodes.get(&pid).and_then(|n| n.parent_id);
        }
        false
    }

    /// Deduplicates `selected_tabs` to **maximal selected roots** (dropping any tab whose
    /// ancestor is also selected) in top-to-bottom DFS tree order.
    pub fn maximal_selected_roots(&self) -> Vec<TabId> {
        if self.selected_tabs.is_empty() {
            return Vec::new();
        }
        let ordered = self.all_tab_ids_dfs();
        let mut roots = Vec::new();
        for id in ordered {
            if self.selected_tabs.contains(&id) && !self.has_ancestor_in(id, &self.selected_tabs) {
                roots.push(id);
            }
        }
        roots
    }

    /// Deduplicates an arbitrary list of tab IDs to maximal roots in top-to-bottom DFS tree order.
    pub fn maximal_roots_from(&self, ids: &[TabId]) -> Vec<TabId> {
        let set: HashSet<TabId> = ids
            .iter()
            .copied()
            .filter(|id| self.nodes.contains_key(id))
            .collect();
        if set.is_empty() {
            return Vec::new();
        }
        let ordered = self.all_tab_ids_dfs();
        let mut roots = Vec::new();
        for id in ordered {
            if set.contains(&id) && !self.has_ancestor_in(id, &set) {
                roots.push(id);
            }
        }
        roots
    }

    /// Returns the effective maximal target roots for an operation invoked on `fallback`:
    /// uses `maximal_selected_roots()` when `selected_tabs` has 2+ items (or contains `fallback`),
    /// otherwise `vec![fallback]`.
    pub fn effective_target_tabs(&self, fallback: TabId) -> Vec<TabId> {
        if self.selected_tabs.len() >= 2
            || (!self.selected_tabs.is_empty() && self.selected_tabs.contains(&fallback))
        {
            let roots = self.maximal_selected_roots();
            if !roots.is_empty() {
                return roots;
            }
        }
        if self.nodes.contains_key(&fallback) {
            vec![fallback]
        } else {
            Vec::new()
        }
    }

    /// Returns the effective maximal target roots for a **row-targeted pointer action**
    /// (drag, row close `×`, middle-click, row context menu) on `row_id`:
    /// expands to `maximal_selected_roots()` ONLY when `row_id` is part of a multi-selection
    /// (`selected_tabs.len() >= 2 && selected_tabs.contains(&row_id)`); otherwise targets `[row_id]`
    /// so acting on an unselected row never hijacks the current `TabSelection`.
    pub fn effective_row_target_tabs(&self, row_id: TabId) -> Vec<TabId> {
        if self.selected_tabs.len() >= 2 && self.selected_tabs.contains(&row_id) {
            let roots = self.maximal_selected_roots();
            if !roots.is_empty() {
                return roots;
            }
        }
        if self.nodes.contains_key(&row_id) {
            vec![row_id]
        } else {
            Vec::new()
        }
    }

    /// Returns `true` if `parent_id` has at least one direct child that can be promoted.
    pub fn can_promote_children(&self, parent_id: TabId) -> bool {
        self.nodes
            .get(&parent_id)
            .is_some_and(|n| !n.children.is_empty())
    }

    /// Outdents every direct child `[C1, C2, ..., Cn]` of `parent_id` by 1 level so they become
    /// siblings immediately following `parent_id` under `parent_id`'s parent, preserving their
    /// order `[C1..Cn]` and each child's own grandchildren intact.
    pub fn promote_children(&mut self, parent_id: TabId) -> bool {
        let children: Vec<TabId> = match self.nodes.get(&parent_id) {
            Some(node) if !node.children.is_empty() => node.children.clone(),
            _ => return false,
        };
        let mut changed = false;
        // Iterate in reverse so each `drop_after(child, parent_id)` inserts right after
        // `parent_id`, yielding `[parent_id, C1, C2, ..., Cn]`.
        for child_id in children.into_iter().rev() {
            if self.drop_after(child_id, parent_id) {
                changed = true;
            }
        }
        changed
    }

    /// Runs [`Self::promote_children`] across multiple maximal target tabs in bottom-to-top order.
    pub fn promote_children_batch(&mut self, targets: &[TabId]) -> bool {
        let roots = self.maximal_roots_from(targets);
        let mut changed = false;
        for tid in roots.into_iter().rev() {
            if self.promote_children(tid) {
                changed = true;
            }
        }
        changed
    }

    /// Batch **Indent**: moves all maximal `targets` (contiguous or non-contiguous) to become
    /// direct children of the preceding sibling immediately above `targets[0]` in their original
    /// top-to-bottom order. Returns `false` if `targets[0]` has no preceding sibling.
    pub fn increase_indent_tabs(&mut self, targets: &[TabId]) -> bool {
        let roots = self.maximal_roots_from(targets);
        let Some(&first) = roots.first() else {
            return false;
        };
        let parent_id = self.nodes.get(&first).and_then(|n| n.parent_id);
        let prev_sibling = if let Some(pid) = parent_id {
            let Some(parent) = self.nodes.get(&pid) else {
                return false;
            };
            let Some(pos) = parent.children.iter().position(|&c| c == first) else {
                return false;
            };
            if pos == 0 {
                return false;
            }
            parent.children[pos - 1]
        } else {
            let Some(pos) = self.root_tabs.iter().position(|&r| r == first) else {
                return false;
            };
            if pos == 0 {
                return false;
            }
            self.root_tabs[pos - 1]
        };

        // Guard against dropping into a target itself or a descendant of any target.
        let root_set: HashSet<TabId> = roots.iter().copied().collect();
        if root_set.contains(&prev_sibling) || self.has_ancestor_in(prev_sibling, &root_set) {
            return false;
        }

        let mut changed = false;
        for tid in roots {
            if self.drop_into(tid, prev_sibling) {
                changed = true;
            }
        }
        changed
    }

    /// Batch **Outdent (Promote)**: outdents all maximal `targets` by 1 level in bottom-to-top
    /// order so contiguous selected children `[C1, C2]` of parent `P` land immediately after `P`
    /// in their original order `[P, C1, C2]`.
    pub fn decrease_indent_tabs(&mut self, targets: &[TabId]) -> bool {
        let roots = self.maximal_roots_from(targets);
        let mut changed = false;
        for tid in roots.into_iter().rev() {
            if self.decrease_indent(tid) {
                changed = true;
            }
        }
        changed
    }

    /// Returns `true` if `move_tabs_up(targets)` would move at least one sibling group.
    pub fn can_move_tabs_up(&self, targets: &[TabId]) -> bool {
        let roots = self.maximal_roots_from(targets);
        let root_set: HashSet<TabId> = roots.iter().copied().collect();
        let mut parents_seen: Vec<Option<TabId>> = Vec::new();
        for &tid in &roots {
            let pid = self.nodes.get(&tid).and_then(|n| n.parent_id);
            if !parents_seen.contains(&pid) {
                parents_seen.push(pid);
            }
        }
        for pid in parents_seen {
            let siblings: &[TabId] = if let Some(p) = pid {
                self.nodes.get(&p).map_or(&[], |n| n.children.as_slice())
            } else {
                self.root_tabs.as_slice()
            };
            if let Some(first_pos) = siblings.iter().position(|id| root_set.contains(id))
                && first_pos > 0
            {
                return true;
            }
        }
        false
    }

    /// Returns `true` if `move_tabs_down(targets)` would move at least one sibling group.
    pub fn can_move_tabs_down(&self, targets: &[TabId]) -> bool {
        let roots = self.maximal_roots_from(targets);
        let root_set: HashSet<TabId> = roots.iter().copied().collect();
        let mut parents_seen: Vec<Option<TabId>> = Vec::new();
        for &tid in &roots {
            let pid = self.nodes.get(&tid).and_then(|n| n.parent_id);
            if !parents_seen.contains(&pid) {
                parents_seen.push(pid);
            }
        }
        for pid in parents_seen {
            let siblings: &[TabId] = if let Some(p) = pid {
                self.nodes.get(&p).map_or(&[], |n| n.children.as_slice())
            } else {
                self.root_tabs.as_slice()
            };
            if let Some(last_pos) = siblings.iter().rposition(|id| root_set.contains(id))
                && last_pos + 1 < siblings.len()
            {
                return true;
            }
        }
        false
    }

    /// Batch **Move Up**: moves each parent's selected children up by 1 without scrambling
    /// relative order when the top selected sibling in a group is already at index 0.
    pub fn move_tabs_up(&mut self, targets: &[TabId]) -> bool {
        let roots = self.maximal_roots_from(targets);
        let root_set: HashSet<TabId> = roots.iter().copied().collect();
        let mut parents_seen: Vec<Option<TabId>> = Vec::new();
        for &tid in &roots {
            let pid = self.nodes.get(&tid).and_then(|n| n.parent_id);
            if !parents_seen.contains(&pid) {
                parents_seen.push(pid);
            }
        }
        let mut changed = false;
        for pid in parents_seen {
            let siblings = if let Some(p) = pid {
                self.nodes
                    .get(&p)
                    .map(|n| n.children.clone())
                    .unwrap_or_default()
            } else {
                self.root_tabs.clone()
            };
            let positions: Vec<usize> = siblings
                .iter()
                .enumerate()
                .filter_map(|(idx, id)| root_set.contains(id).then_some(idx))
                .collect();
            if positions.first().copied().unwrap_or(0) == 0 {
                continue;
            }
            for idx in positions {
                if let Some(&tid) = siblings.get(idx)
                    && self.move_up(tid)
                {
                    changed = true;
                }
            }
        }
        changed
    }

    /// Batch **Move Down**: moves each parent's selected children down by 1 without scrambling
    /// relative order when the bottom selected sibling in a group is already last.
    pub fn move_tabs_down(&mut self, targets: &[TabId]) -> bool {
        let roots = self.maximal_roots_from(targets);
        let root_set: HashSet<TabId> = roots.iter().copied().collect();
        let mut parents_seen: Vec<Option<TabId>> = Vec::new();
        for &tid in &roots {
            let pid = self.nodes.get(&tid).and_then(|n| n.parent_id);
            if !parents_seen.contains(&pid) {
                parents_seen.push(pid);
            }
        }
        let mut changed = false;
        for pid in parents_seen {
            let siblings = if let Some(p) = pid {
                self.nodes
                    .get(&p)
                    .map(|n| n.children.clone())
                    .unwrap_or_default()
            } else {
                self.root_tabs.clone()
            };
            let positions: Vec<usize> = siblings
                .iter()
                .enumerate()
                .filter_map(|(idx, id)| root_set.contains(id).then_some(idx))
                .collect();
            if positions
                .last()
                .is_none_or(|&last| last + 1 >= siblings.len())
            {
                continue;
            }
            for idx in positions.into_iter().rev() {
                if let Some(&tid) = siblings.get(idx)
                    && self.move_down(tid)
                {
                    changed = true;
                }
            }
        }
        changed
    }

    /// Returns `true` if `target_id` is either in `dragged` or a descendant of any tab in `dragged`.
    pub fn is_target_within_subtrees(&self, dragged: &[TabId], target_id: TabId) -> bool {
        let set: HashSet<TabId> = dragged.iter().copied().collect();
        set.contains(&target_id) || self.has_ancestor_in(target_id, &set)
    }

    pub fn extract_subtree(&mut self, id: TabId) -> Option<TabSubtree<R>> {
        if !self.nodes.contains_key(&id) {
            return None;
        }

        let mut desc_ids = Vec::new();
        self.collect_descendants(id, &mut desc_ids);
        let mut all_ids = Vec::with_capacity(1 + desc_ids.len());
        all_ids.push(id);
        all_ids.extend(desc_ids);

        let is_active_being_removed = self
            .active_tab_id
            .is_some_and(|active| all_ids.contains(&active));

        let old_parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        let old_sibling_index = if let Some(pid) = old_parent_id {
            self.nodes
                .get(&pid)
                .and_then(|p| p.children.iter().position(|&c| c == id))
                .unwrap_or(0)
        } else {
            self.root_tabs.iter().position(|&r| r == id).unwrap_or(0)
        };

        if let Some(pid) = old_parent_id {
            if let Some(parent) = self.nodes.get_mut(&pid) {
                parent.children.retain(|&child_id| child_id != id);
            }
        } else {
            self.root_tabs.retain(|&root_id| root_id != id);
        }

        let mut nodes = Vec::with_capacity(all_ids.len());
        for (i, &node_id) in all_ids.iter().enumerate() {
            if let Some(mut node) = self.nodes.remove(&node_id) {
                if i == 0 {
                    node.parent_id = None;
                }
                nodes.push(node);
            }
        }

        if is_active_being_removed {
            let next_sibling = if let Some(pid) = old_parent_id {
                self.nodes.get(&pid).and_then(|parent| {
                    parent
                        .children
                        .get(old_sibling_index)
                        .or_else(|| {
                            old_sibling_index
                                .checked_sub(1)
                                .and_then(|prev_idx| parent.children.get(prev_idx))
                        })
                        .copied()
                })
            } else {
                self.root_tabs
                    .get(old_sibling_index)
                    .or_else(|| {
                        old_sibling_index
                            .checked_sub(1)
                            .and_then(|prev_idx| self.root_tabs.get(prev_idx))
                    })
                    .copied()
            };

            self.active_tab_id = next_sibling.or_else(|| {
                old_parent_id
                    .filter(|pid| self.nodes.contains_key(pid))
                    .or_else(|| self.root_tabs.first().copied())
            });
        }

        self.prune_tab_selection();

        Some(TabSubtree {
            root_id: id,
            nodes,
            old_parent_id,
            old_sibling_index,
        })
    }

    pub fn insert_subtree(
        &mut self,
        subtree: TabSubtree<R>,
        parent_id: Option<TabId>,
        sibling_index: Option<usize>,
    ) -> Option<TabId> {
        if subtree.nodes.is_empty() {
            return None;
        }
        let root_id = subtree.root_id;
        for node in &subtree.nodes {
            if node.id >= self.next_id {
                self.next_id = node.id + 1;
            }
        }

        let valid_parent = parent_id.filter(|pid| self.nodes.contains_key(pid));
        let force_private = self.is_private_window
            || valid_parent
                .and_then(|pid| self.nodes.get(&pid))
                .is_some_and(|p| p.is_private)
            || subtree.is_private();

        for mut node in subtree.nodes {
            if node.id == root_id {
                node.parent_id = valid_parent;
            }
            if force_private {
                node.is_private = true;
            }
            self.nodes.insert(node.id, node);
        }

        if let Some(pid) = valid_parent {
            if let Some(parent) = self.nodes.get_mut(&pid) {
                parent.children.retain(|&c| c != root_id);
                let idx = sibling_index
                    .unwrap_or(parent.children.len())
                    .min(parent.children.len());
                parent.children.insert(idx, root_id);
                parent.is_collapsed = false;
            }
        } else {
            self.root_tabs.retain(|&r| r != root_id);
            let idx = sibling_index
                .unwrap_or(self.root_tabs.len())
                .min(self.root_tabs.len());
            self.root_tabs.insert(idx, root_id);
        }

        self.active_tab_id = Some(root_id);
        Some(root_id)
    }

    pub fn restore_closed_tab_entry(&mut self, entry: ClosedTabEntry<R>) -> Option<TabId> {
        let parent_id = entry
            .subtree
            .old_parent_id
            .filter(|pid| self.nodes.contains_key(pid));
        let sibling_idx = Some(entry.subtree.old_sibling_index);
        self.insert_subtree(entry.subtree, parent_id, sibling_idx)
    }

    pub fn remove_tab_with_removed_ids(&mut self, id: TabId) -> Option<(TabNode<R>, Vec<TabId>)> {
        let mut subtree = self.extract_subtree(id)?;
        let all_ids: Vec<TabId> = subtree
            .nodes
            .iter()
            .skip(1)
            .map(|n| n.id)
            .chain(std::iter::once(id))
            .collect();
        let mut target_node = subtree.nodes.remove(0);
        target_node.parent_id = subtree.old_parent_id;
        Some((target_node, all_ids))
    }

    pub fn remove_tab(&mut self, id: TabId) -> Option<TabNode<R>> {
        self.remove_tab_with_removed_ids(id).map(|(node, _)| node)
    }

    pub fn collect_descendants(&self, id: TabId, result: &mut Vec<TabId>) {
        if let Some(node) = self.nodes.get(&id) {
            for &child_id in &node.children {
                result.push(child_id);
                self.collect_descendants(child_id, result);
            }
        }
    }

    pub fn is_private_context(&self, parent_id: Option<TabId>) -> bool {
        self.is_private_window
            || parent_id
                .or(self.active_tab_id)
                .and_then(|pid| self.nodes.get(&pid))
                .is_some_and(|p| p.is_private)
    }

    pub fn has_any_private_tabs(&self) -> bool {
        self.is_private_window || self.nodes.values().any(|n| n.is_private)
    }

    pub fn find_tab_by(&self, mut predicate: impl FnMut(TabId, &TabNode<R>) -> bool) -> Option<TabId> {
        self.nodes
            .iter()
            .find_map(|(&tid, node)| predicate(tid, node).then_some(tid))
    }

    pub fn focus_existing_tab(
        &mut self,
        parent_id: Option<TabId>,
        existing_id: TabId,
    ) -> Option<TabId> {
        let mut removed_blank = None;
        if let Some(pid) = parent_id
            && pid != existing_id
            && self.is_replaceable_blank_tab(pid)
        {
            self.remove_tab(pid);
            removed_blank = Some(pid);
        }
        let path = self.get_path(existing_id);
        for ancestor_id in path.into_iter().filter(|&aid| aid != existing_id) {
            if let Some(node) = self.nodes.get_mut(&ancestor_id) {
                node.is_collapsed = false;
            }
        }
        self.select_tab(existing_id);
        removed_blank
    }

    pub fn get_path(&self, id: TabId) -> Vec<TabId> {
        if !self.nodes.contains_key(&id) {
            return Vec::new();
        }
        let mut path = Vec::new();
        let mut current = Some(id);
        let mut visited = HashSet::new();
        while let Some(curr_id) = current {
            if !visited.insert(curr_id) {
                break;
            }
            path.push(curr_id);
            current = self.nodes.get(&curr_id).and_then(|n| n.parent_id);
        }
        path.reverse();
        path
    }

    pub fn total_primary_count(&self, id: TabId) -> usize {
        let mut count = self.nodes.get(&id).map(|n| n.badge.primary_count).unwrap_or(0);
        if let Some(node) = self.nodes.get(&id) {
            for &child_id in &node.children {
                count += self.total_primary_count(child_id);
            }
        }
        count
    }

    pub fn total_highlight_count(&self, id: TabId) -> usize {
        let mut count = self
            .nodes
            .get(&id)
            .map(|n| n.badge.highlight_count)
            .unwrap_or(0);
        if let Some(node) = self.nodes.get(&id) {
            for &child_id in &node.children {
                count += self.total_highlight_count(child_id);
            }
        }
        count
    }

    pub fn effective_highlight_label(&self, id: TabId) -> Option<String> {
        let node = self.nodes.get(&id)?;
        if let Some(lbl) = &node.badge.highlight_label
            && !lbl.is_empty()
        {
            return Some(lbl.clone());
        }
        for &child_id in &node.children {
            if let Some(lbl) = self.effective_highlight_label(child_id) {
                return Some(lbl);
            }
        }
        None
    }

    pub fn select_parent(&mut self) -> bool {
        if let Some(active) = self.active_tab_id
            && let Some(node) = self.nodes.get(&active)
            && let Some(parent_id) = node.parent_id
        {
            self.active_tab_id = Some(parent_id);
            return true;
        }
        false
    }

    pub fn select_child(&mut self) -> bool {
        if let Some(active) = self.active_tab_id
            && let Some(node) = self.nodes.get_mut(&active)
            && let Some(&child_id) = node.children.first()
        {
            node.is_collapsed = false;
            self.active_tab_id = Some(child_id);
            return true;
        }
        false
    }

    pub fn select_next_sibling(&mut self) -> bool {
        let Some(active) = self.active_tab_id else {
            return false;
        };
        let siblings = if let Some(parent_id) = self.nodes.get(&active).and_then(|n| n.parent_id) {
            self.nodes
                .get(&parent_id)
                .map(|p| p.children.clone())
                .unwrap_or_default()
        } else {
            self.root_tabs.clone()
        };
        if siblings.is_empty() {
            return false;
        }
        if let Some(idx) = siblings.iter().position(|&id| id == active) {
            let next_idx = (idx + 1) % siblings.len();
            self.active_tab_id = Some(siblings[next_idx]);
            return true;
        }
        false
    }

    pub fn select_prev_sibling(&mut self) -> bool {
        let Some(active) = self.active_tab_id else {
            return false;
        };
        let siblings = if let Some(parent_id) = self.nodes.get(&active).and_then(|n| n.parent_id) {
            self.nodes
                .get(&parent_id)
                .map(|p| p.children.clone())
                .unwrap_or_default()
        } else {
            self.root_tabs.clone()
        };
        if siblings.is_empty() {
            return false;
        }
        if let Some(idx) = siblings.iter().position(|&id| id == active) {
            let prev_idx = if idx == 0 {
                siblings.len() - 1
            } else {
                idx - 1
            };
            self.active_tab_id = Some(siblings[prev_idx]);
            return true;
        }
        false
    }
}

impl<R: Clone> TabTree<R> {
    pub fn to_window_snapshot(
        &self,
        width: u32,
        height: u32,
        sidebar_visible: bool,
    ) -> WindowTreeSnapshot<R> {
        WindowTreeSnapshot {
            nodes: self.nodes.clone(),
            root_tabs: self.root_tabs.clone(),
            active_tab_id: self.active_tab_id,
            width: width.max(320),
            height: height.max(240),
            sidebar_visible,
            is_private_window: self.is_private_window,
        }
    }

    pub fn from_window_snapshot(snapshot: WindowTreeSnapshot<R>, next_id: u64) -> Self {
        let max_node_id = snapshot.nodes.keys().copied().max().unwrap_or(0);
        Self {
            nodes: snapshot.nodes,
            root_tabs: snapshot.root_tabs,
            active_tab_id: snapshot.active_tab_id,
            next_id: next_id.max(max_node_id + 1),
            is_private_window: snapshot.is_private_window,
            selected_tabs: HashSet::new(),
            selection_anchor: None,
        }
    }

    /// Returns `(sanitized_tree, had_private_removed)` stripped of all private tabs
    /// so private browsing state is never persisted to disk.
    pub fn sanitized_for_window_session(&self) -> (Self, bool) {
        let mut copy = self.clone();
        if copy.is_private_window {
            let had = true;
            copy.nodes.clear();
            copy.root_tabs.clear();
            copy.active_tab_id = None;
            copy.is_private_window = false;
            return (copy, had);
        }

        let private_ids: Vec<TabId> = copy
            .nodes
            .iter()
            .filter_map(|(&id, node)| node.is_private.then_some(id))
            .collect();
        let had_private = !private_ids.is_empty();
        for id in private_ids {
            copy.remove_tab(id);
        }
        (copy, had_private)
    }

    /// Flattens the visible tree for rendering in the Tree Style Tabs sidebar.
    pub fn flatten_visible(&self) -> Vec<FlatTabItem<R>> {
        let mut list = Vec::new();
        for &root_id in &self.root_tabs {
            self.flatten_recursive(root_id, 0, &mut list);
        }
        list
    }

    fn flatten_recursive(&self, id: TabId, depth: usize, list: &mut Vec<FlatTabItem<R>>) {
        if let Some(node) = self.nodes.get(&id) {
            let is_active = self.active_tab_id == Some(id);
            let has_children = !node.children.is_empty();
            let has_dead_in_subtree = self.has_dead_tabs_in_subtree(id);
            let total_primary_count = self.total_primary_count(id);
            let total_highlight_count = self.total_highlight_count(id);
            let effective_highlight_label = self.effective_highlight_label(id);
            let is_private = self.is_private_window || node.is_private;

            list.push(FlatTabItem {
                id: node.id,
                depth,
                title: node.title.clone(),
                kind: node.kind.clone(),
                is_collapsed: node.is_collapsed,
                has_children,
                has_dead_in_subtree,
                children_count: node.children.len(),
                is_active,
                is_container: node.is_container(),
                parent_id: node.parent_id,
                badge: node.badge.clone(),
                total_primary_count,
                total_highlight_count,
                effective_highlight_label,
                is_private,
                watched: node.watched,
            });

            if !node.is_collapsed {
                for &child_id in &node.children {
                    self.flatten_recursive(child_id, depth + 1, list);
                }
            }
        }
    }

    pub fn select_next(&mut self) {
        let visible = self.flatten_visible();
        if visible.is_empty() {
            return;
        }
        if let Some(active) = self.active_tab_id
            && let Some(idx) = visible.iter().position(|item| item.id == active)
        {
            let next_idx = (idx + 1) % visible.len();
            self.active_tab_id = Some(visible[next_idx].id);
            return;
        }
        self.active_tab_id = Some(visible[0].id);
    }

    pub fn select_prev(&mut self) {
        let visible = self.flatten_visible();
        if visible.is_empty() {
            return;
        }
        if let Some(active) = self.active_tab_id
            && let Some(idx) = visible.iter().position(|item| item.id == active)
        {
            let prev_idx = if idx == 0 {
                visible.len() - 1
            } else {
                idx - 1
            };
            self.active_tab_id = Some(visible[prev_idx].id);
            return;
        }
        self.active_tab_id = Some(visible[0].id);
    }

    /// Stamps the most recently pushed `back_stack` or `forward_stack` entry on tab `id`
    /// with the tab's saved scroll offset (`scroll_y_px`) so Back/Forward restores scroll position.
    pub fn set_latest_history_scroll_y(&mut self, id: TabId, forward_stack: bool, scroll_y: f32) {
        if !scroll_y.is_finite() || scroll_y <= 0.0 {
            return;
        }
        let px = scroll_y.round().clamp(0.0, u32::MAX as f32) as u32;
        if let Some(node) = self.nodes.get_mut(&id) {
            let stack = if forward_stack {
                &mut node.route_history.forward_stack
            } else {
                &mut node.route_history.back_stack
            };
            if let Some(last) = stack.last_mut() {
                last.scroll_y_px = px;
            }
        }
    }

    /// Steps backward one entry in `id`'s per-tab [`RouteHistory`], moving the current `(title, kind)`
    /// onto `forward_stack` and activating `id`.
    pub fn go_back(&mut self, id: TabId) -> Option<RouteHistoryEntry<R>> {
        let prev = {
            let node = self.nodes.get_mut(&id)?;
            let prev = node.route_history.back_stack.pop()?;
            node.route_history.forward_stack.push(RouteHistoryEntry {
                title: node.title.clone(),
                kind: node.kind.clone(),
                scroll_y_px: 0,
            });
            while node.route_history.forward_stack.len() > MAX_ROUTE_HISTORY {
                node.route_history.forward_stack.remove(0);
            }
            node.title = prev.title.clone();
            node.kind = prev.kind.clone();
            node.badge = TabBadge::default();
            prev
        };
        self.active_tab_id = Some(id);
        Some(prev)
    }

    /// Steps forward one entry in `id`'s per-tab [`RouteHistory`], moving the current `(title, kind)`
    /// onto `back_stack` and activating `id`.
    pub fn go_forward(&mut self, id: TabId) -> Option<RouteHistoryEntry<R>> {
        let next = {
            let node = self.nodes.get_mut(&id)?;
            let next = node.route_history.forward_stack.pop()?;
            node.route_history.back_stack.push(RouteHistoryEntry {
                title: node.title.clone(),
                kind: node.kind.clone(),
                scroll_y_px: 0,
            });
            while node.route_history.back_stack.len() > MAX_ROUTE_HISTORY {
                node.route_history.back_stack.remove(0);
            }
            node.title = next.title.clone();
            node.kind = next.kind.clone();
            node.badge = TabBadge::default();
            next
        };
        self.active_tab_id = Some(id);
        Some(next)
    }
}

impl<R: Clone + PartialEq> TabTree<R> {
    /// Navigates tab `id` in-place to `(title, kind)`, recording the prior `(title, kind)` on
    /// `route_history.back_stack` (when `kind` changes) and clearing `forward_stack`.
    pub fn navigate_tab_in_place(
        &mut self,
        id: TabId,
        title: String,
        kind: ShellTabKind<R>,
    ) -> bool {
        let clean_title = sanitize_tab_title(&title);
        if let Some(node) = self.nodes.get_mut(&id) {
            if node.kind != kind {
                node.route_history.push_back(RouteHistoryEntry {
                    title: node.title.clone(),
                    kind: node.kind.clone(),
                    scroll_y_px: 0,
                });
            }
            node.title = clean_title;
            node.kind = kind;
            node.badge = TabBadge::default();
            self.active_tab_id = Some(id);
            true
        } else {
            false
        }
    }

    /// Alias for [`Self::navigate_tab_in_place`]: replaces `id`'s `(title, kind)` in-place and selects it,
    /// recording the replaced route on `id`'s per-tab [`RouteHistory`].
    pub fn replace_tab_in_place(
        &mut self,
        id: TabId,
        title: String,
        kind: ShellTabKind<R>,
    ) -> bool {
        self.navigate_tab_in_place(id, title, kind)
    }

    /// If `parent_id` is a childless `Blank` tab, replaces it in-place with `(title, kind)` and selects it;
    /// otherwise adds a new child tab under `parent_id` and selects it.
    pub fn open_or_replace_blank(
        &mut self,
        parent_id: Option<TabId>,
        title: String,
        kind: ShellTabKind<R>,
    ) -> TabId {
        if let Some(pid) = parent_id
            && self.is_replaceable_blank_tab(pid)
            && self.navigate_tab_in_place(pid, title.clone(), kind.clone())
        {
            return pid;
        }
        self.add_tab(parent_id, title, kind)
    }

    /// Executes a [`NavAction`] relative to `parent_id` using `routes_match` to deduplicate
    /// [`NavAction::FocusOrOpen`] targets within the same privacy scope.
    pub fn apply_nav_action(
        &mut self,
        parent_id: Option<TabId>,
        action: NavAction<R>,
        routes_match: impl Fn(&R, &R) -> bool,
    ) -> NavOutcome {
        self.apply_nav_action_with_privacy(parent_id, false, action, routes_match)
    }

    pub fn apply_nav_action_with_privacy(
        &mut self,
        parent_id: Option<TabId>,
        force_private: bool,
        action: NavAction<R>,
        routes_match: impl Fn(&R, &R) -> bool,
    ) -> NavOutcome {
        let want_private = force_private || self.is_private_context(parent_id);
        match action {
            NavAction::OpenNew { title, route } => {
                let kind = ShellTabKind::View(route);
                if let Some(pid) = parent_id
                    && self.is_replaceable_blank_tab(pid)
                    && self.navigate_tab_in_place(pid, title.clone(), kind.clone())
                {
                    if want_private
                        && let Some(node) = self.nodes.get_mut(&pid)
                    {
                        node.is_private = true;
                    }
                    return NavOutcome {
                        tab_id: pid,
                        was_existing: false,
                        replaced_in_place: true,
                        removed_blank_tab: None,
                    };
                }
                let tab_id = self.add_tab(parent_id, title, kind);
                if want_private
                    && let Some(node) = self.nodes.get_mut(&tab_id)
                {
                    node.is_private = true;
                }
                NavOutcome {
                    tab_id,
                    was_existing: false,
                    replaced_in_place: false,
                    removed_blank_tab: None,
                }
            }
            NavAction::OpenBackground { title, route } => {
                let tab_id = self.add_tab_unfocused(parent_id, title, ShellTabKind::View(route));
                if want_private
                    && let Some(node) = self.nodes.get_mut(&tab_id)
                {
                    node.is_private = true;
                }
                NavOutcome {
                    tab_id,
                    was_existing: false,
                    replaced_in_place: false,
                    removed_blank_tab: None,
                }
            }
            NavAction::FocusOrOpen {
                title,
                route,
                focus,
            } => {
                let existing = self.nodes.iter().find_map(|(&tid, node)| {
                    if (self.is_private_window || node.is_private) != want_private {
                        return None;
                    }
                    match &node.kind {
                        ShellTabKind::View(existing_route)
                            if routes_match(existing_route, &route) =>
                        {
                            Some(tid)
                        }
                        _ => None,
                    }
                });
                if let Some(existing_id) = existing {
                    let removed_blank_tab = if focus {
                        self.focus_existing_tab(parent_id, existing_id)
                    } else {
                        None
                    };
                    NavOutcome {
                        tab_id: existing_id,
                        was_existing: true,
                        replaced_in_place: false,
                        removed_blank_tab,
                    }
                } else if focus {
                    self.apply_nav_action_with_privacy(
                        parent_id,
                        want_private,
                        NavAction::OpenNew { title, route },
                        routes_match,
                    )
                } else {
                    self.apply_nav_action_with_privacy(
                        parent_id,
                        want_private,
                        NavAction::OpenBackground { title, route },
                        routes_match,
                    )
                }
            }
            NavAction::ReplaceActive { title, route } => {
                let target = parent_id.or(self.active_tab_id);
                let kind = ShellTabKind::View(route);
                if let Some(tid) = target
                    && self.navigate_tab_in_place(tid, title.clone(), kind.clone())
                {
                    if want_private
                        && let Some(node) = self.nodes.get_mut(&tid)
                    {
                        node.is_private = true;
                    }
                    NavOutcome {
                        tab_id: tid,
                        was_existing: false,
                        replaced_in_place: true,
                        removed_blank_tab: None,
                    }
                } else {
                    let tab_id = self.add_tab(None, title, kind);
                    if want_private
                        && let Some(node) = self.nodes.get_mut(&tab_id)
                    {
                        node.is_private = true;
                    }
                    NavOutcome {
                        tab_id,
                        was_existing: false,
                        replaced_in_place: false,
                        removed_blank_tab: None,
                    }
                }
            }
        }
    }

    pub fn container_view_mode(&self, tab_id: TabId) -> ContainerViewMode {
        self.nodes
            .get(&tab_id)
            .map(|n| n.container_view_mode)
            .unwrap_or(ContainerViewMode::Auto)
    }

    pub fn set_container_view_mode(&mut self, tab_id: TabId, mode: ContainerViewMode) -> bool {
        if let Some(node) = self.nodes.get_mut(&tab_id)
            && node.container_view_mode != mode
        {
            node.container_view_mode = mode;
            return true;
        }
        false
    }
}

impl<R> TabTree<R> {
    /// Toggles the persisted `watched` flag on tab `id`, returning the new state if the tab exists.
    pub fn toggle_tab_watched(&mut self, id: TabId) -> Option<bool> {
        let node = self.nodes.get_mut(&id)?;
        node.watched = !node.watched;
        Some(node.watched)
    }

    /// Sets the persisted `watched` flag on tab `id`, returning `true` if the value changed.
    pub fn set_tab_watched(&mut self, id: TabId, watched: bool) -> bool {
        if let Some(node) = self.nodes.get_mut(&id)
            && node.watched != watched
        {
            node.watched = watched;
            return true;
        }
        false
    }

    /// Returns `true` if tab `id` itself is watched OR any ancestor [`ShellTabKind::Container`]
    /// node is watched (cycle-guarded). Non-Container parent tabs do not propagate `watched`.
    pub fn is_tab_effectively_watched(&self, id: TabId) -> bool {
        let Some(node) = self.nodes.get(&id) else {
            return false;
        };
        if node.watched {
            return true;
        }
        let mut visited = HashSet::new();
        visited.insert(id);
        let mut cur = node.parent_id;
        while let Some(pid) = cur {
            if !visited.insert(pid) {
                break;
            }
            let Some(parent) = self.nodes.get(&pid) else {
                break;
            };
            if parent.is_container() && parent.watched {
                return true;
            }
            cur = parent.parent_id;
        }
        false
    }
}
