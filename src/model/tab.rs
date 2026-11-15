use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub type TabId = u64;

pub const MAX_CLOSED_TABS: usize = 100;
pub const MAX_CLOSED_WINDOWS: usize = 100;

fn default_window_width_u32() -> u32 {
    1280
}

fn default_window_height_u32() -> u32 {
    840
}

fn default_sidebar_visible() -> bool {
    true
}

/// A self-contained, detached subtree of tabs (a root tab and all of its recursive descendants).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSubtree {
    pub root_id: TabId,
    /// All nodes in the subtree (root first, followed by descendants in pre-order).
    pub nodes: Vec<TabNode>,
    /// Former parent tab ID before detachment or closure, if any.
    pub old_parent_id: Option<TabId>,
    /// Former sibling index within `parent.children` or `root_tabs`.
    pub old_sibling_index: usize,
}

impl TabSubtree {
    pub fn root_node(&self) -> Option<&TabNode> {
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

    /// Returns `false` for a single childless `TabKind::Blank` ("New Tab") so empty tabs do not
    /// clutter closed-tab history.
    pub fn should_record_in_history(&self) -> bool {
        !(self.nodes.len() == 1
            && self
                .nodes
                .first()
                .is_some_and(|n| matches!(n.kind, TabKind::Blank)))
    }
}

/// An entry in the bounded LIFO closed-tabs history stack (`Ctrl+Shift+t`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedTabEntry {
    pub subtree: TabSubtree,
}

impl ClosedTabEntry {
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

/// A serialized snapshot of an application window's tab tree and dimensions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowTreeSnapshot {
    pub nodes: HashMap<TabId, TabNode>,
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

impl WindowTreeSnapshot {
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
                .is_some_and(|n| !matches!(n.kind, TabKind::Blank));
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

/// An entry in the bounded LIFO closed-windows history stack (`Ctrl+Shift+n`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedWindowEntry {
    pub window: WindowTreeSnapshot,
}

impl ClosedWindowEntry {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabKind {
    Container,
    Blank,
    Board {
        board_code: String,
        page: u32,
        site: String,
    },
    Thread {
        board_code: String,
        thread_no: u64,
        title: String,
        site: String,
    },
    Catalog {
        board_code: String,
        site: String,
    },
    Archive {
        board_code: Option<String>,
    },
    Custom {
        url: String,
        title: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildThreadInfo {
    pub tab_id: TabId,
    pub board_code: String,
    pub thread_no: u64,
    pub title: String,
    pub site: String,
    #[serde(default)]
    pub is_private: bool,
}

impl TabKind {
    pub fn board(board_code: impl Into<String>, site: impl Into<String>) -> Self {
        Self::Board {
            board_code: board_code.into(),
            page: 1,
            site: site.into(),
        }
    }

    pub fn thread(board_code: impl Into<String>, thread_no: u64, title: impl Into<String>, site: impl Into<String>) -> Self {
        Self::Thread {
            board_code: board_code.into(),
            thread_no,
            title: title.into(),
            site: site.into(),
        }
    }

    pub fn is_container(&self) -> bool {
        matches!(self, TabKind::Container)
    }

    pub fn default_icon(&self) -> &'static str {
        match self {
            TabKind::Container => "📁",
            TabKind::Blank => "📄",
            TabKind::Board { .. } => "📌",
            TabKind::Thread { .. } => "💬",
            TabKind::Catalog { .. } => "📋",
            TabKind::Archive { .. } => "💾",
            TabKind::Custom { .. } => "🌐",
        }
    }

    pub fn display_type(&self) -> &'static str {
        match self {
            TabKind::Container => "Container",
            TabKind::Blank => "New Tab",
            TabKind::Board { .. } => "Board",
            TabKind::Thread { .. } => "Thread",
            TabKind::Catalog { .. } => "Catalog",
            TabKind::Archive { .. } => "Archive",
            TabKind::Custom { .. } => "Custom",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabNode {
    pub id: TabId,
    pub parent_id: Option<TabId>,
    pub children: Vec<TabId>,
    pub title: String,
    pub kind: TabKind,
    pub is_collapsed: bool,
    pub unread_count: usize,
    #[serde(default)]
    pub unread_you_count: usize,
    #[serde(default)]
    pub is_dead: bool,
    #[serde(default)]
    pub is_private: bool,
}

impl TabNode {
    pub fn new(id: TabId, parent_id: Option<TabId>, title: String, kind: TabKind) -> Self {
        Self {
            id,
            parent_id,
            children: Vec::new(),
            title,
            kind,
            is_collapsed: false,
            unread_count: 0,
            unread_you_count: 0,
            is_dead: false,
            is_private: false,
        }
    }

    pub fn is_container(&self) -> bool {
        self.kind.is_container()
    }

    pub fn is_empty_container(&self) -> bool {
        self.is_container() && self.children.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatTabItem {
    pub id: TabId,
    pub depth: usize,
    pub title: String,
    pub kind: TabKind,
    pub is_collapsed: bool,
    pub has_children: bool,
    pub children_count: usize,
    pub is_active: bool,
    pub is_container: bool,
    pub parent_id: Option<TabId>,
    pub unread_count: usize,
    pub total_unread_count: usize,
    pub unread_you_count: usize,
    pub total_unread_you_count: usize,
    pub is_dead: bool,
    pub is_private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabTree {
    pub nodes: HashMap<TabId, TabNode>,
    pub root_tabs: Vec<TabId>,
    pub active_tab_id: Option<TabId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_path: Option<PathBuf>,
    next_id: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed_tabs: Vec<ClosedTabEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed_windows: Vec<ClosedWindowEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary_windows: Vec<WindowTreeSnapshot>,
    #[serde(default)]
    pub is_private_window: bool,
    #[serde(skip)]
    pub private_closed_tabs: Vec<ClosedTabEntry>,
    #[serde(skip)]
    pub private_closed_windows: Vec<ClosedWindowEntry>,
}

impl Default for TabTree {
    fn default() -> Self {
        Self::new()
    }
}

impl TabTree {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            root_tabs: Vec::new(),
            active_tab_id: None,
            session_path: None,
            next_id: 1,
            closed_tabs: Vec::new(),
            closed_windows: Vec::new(),
            secondary_windows: Vec::new(),
            is_private_window: false,
            private_closed_tabs: Vec::new(),
            private_closed_windows: Vec::new(),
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
            .chain(
                self.closed_tabs
                    .iter()
                    .chain(self.private_closed_tabs.iter())
                    .flat_map(|e| e.subtree.nodes.iter().map(|n| n.id)),
            )
            .chain(
                self.closed_windows
                    .iter()
                    .chain(self.private_closed_windows.iter())
                    .flat_map(|w| w.window.nodes.keys().copied()),
            )
            .chain(
                self.secondary_windows
                    .iter()
                    .flat_map(|w| w.nodes.keys().copied()),
            )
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

    pub fn to_window_snapshot(
        &self,
        width: u32,
        height: u32,
        sidebar_visible: bool,
    ) -> WindowTreeSnapshot {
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

    pub fn from_window_snapshot(snapshot: WindowTreeSnapshot, next_id: u64) -> Self {
        let max_node_id = snapshot.nodes.keys().copied().max().unwrap_or(0);
        Self {
            nodes: snapshot.nodes,
            root_tabs: snapshot.root_tabs,
            active_tab_id: snapshot.active_tab_id,
            session_path: None,
            next_id: next_id.max(max_node_id + 1),
            closed_tabs: Vec::new(),
            closed_windows: Vec::new(),
            secondary_windows: Vec::new(),
            is_private_window: snapshot.is_private_window,
            private_closed_tabs: Vec::new(),
            private_closed_windows: Vec::new(),
        }
    }

    /// Returns `true` if `id` is a `TabKind::Blank` ("New Tab") with no children, which should
    /// be replaced in-place when navigating rather than becoming an empty parent node.
    pub fn is_replaceable_blank_tab(&self, id: TabId) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|n| matches!(n.kind, TabKind::Blank) && n.children.is_empty())
    }

    /// Replaces the `title` and `kind` of tab `id` in-place and selects it.
    pub fn replace_tab_in_place(&mut self, id: TabId, title: String, kind: TabKind) -> bool {
        let single_line_title = title.replace("\r\n", " ").replace(['\n', '\r'], " ");
        let clean_title = single_line_title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(node) = self.nodes.get_mut(&id) {
            node.title = clean_title;
            node.kind = kind;
            node.unread_count = 0;
            node.unread_you_count = 0;
            node.is_dead = false;
            self.active_tab_id = Some(id);
            true
        } else {
            false
        }
    }

    pub fn new_with_defaults() -> Self {
        let mut tree = Self::new();

        // 1. Create a parent container tab with children
        let main_group = tree.add_container(None, "Technology Group".to_string());
        tree.add_tab(
            Some(main_group),
            "/g/ - Technology".to_string(),
            TabKind::Board {
                board_code: "g".to_string(),
                page: 1,
                site: "4chan.org".to_string(),
            },
        );
        tree.add_tab(
            Some(main_group),
            "/g/ - Catalog".to_string(),
            TabKind::Catalog {
                board_code: "g".to_string(),
                site: "4chan.org".to_string(),
            },
        );

        // 2. Create an empty container/parent tab to showcase Milestone 1 requirement
        let empty_container = tree.add_container(None, "Empty Container".to_string());

        // 3. Create a top-level board tab
        let v_tab = tree.add_tab(
            None,
            "/v/ - Video Games".to_string(),
            TabKind::Board {
                board_code: "v".to_string(),
                page: 1,
                site: "4chan.org".to_string(),
            },
        );

        // Activate the empty container tab to highlight Milestone 1 functionality
        tree.select_tab(empty_container);

        // Suppress unused warning for v_tab
        let _ = v_tab;

        tree
    }

    /// Default file path used to persist the tab tree state across app restarts: `dirs::data_local_dir()/rschan/tab_tree_session.json`.
    pub fn default_session_file_path() -> PathBuf {
        if let Ok(custom) = std::env::var("RSCHAN_SESSION_PATH")
            && !custom.trim().is_empty() {
                return PathBuf::from(custom);
            }
        if crate::model::settings::is_test_env() && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err() {
            return crate::model::settings::test_process_temp_dir().join("tab_tree_session.json");
        }
        if let Some(data_dir) = dirs::data_local_dir() {
            data_dir.join("rschan").join("tab_tree_session.json")
        } else if let Some(home) = dirs::home_dir() {
            home.join(".local").join("share").join("rschan").join("tab_tree_session.json")
        } else {
            PathBuf::from("tab_tree_session.json")
        }
    }

    pub fn session_file_path() -> PathBuf {
        Self::default_session_file_path()
    }

    /// Returns a copy of this `TabTree` stripped of all private tabs, private secondary windows,
    /// and private closed-tab/window history so private browsing state is never persisted to disk.
    pub fn sanitized_for_session_save(&self) -> Self {
        let mut copy = self.clone();
        copy.private_closed_tabs.clear();
        copy.private_closed_windows.clear();
        copy.closed_tabs.retain(|e| !e.is_private());
        copy.closed_windows.retain(|e| !e.is_private());

        if copy.is_private_window {
            copy.nodes.clear();
            copy.root_tabs.clear();
            copy.active_tab_id = None;
            copy.is_private_window = false;
        } else {
            let private_ids: Vec<TabId> = copy
                .nodes
                .iter()
                .filter_map(|(&id, node)| node.is_private.then_some(id))
                .collect();
            for id in private_ids {
                copy.remove_tab(id);
            }
        }

        let next_id = copy.next_id_value();
        copy.secondary_windows = copy
            .secondary_windows
            .into_iter()
            .filter_map(|snap| {
                if snap.is_private_window {
                    return None;
                }
                let w = snap.width;
                let h = snap.height;
                let sb = snap.sidebar_visible;
                let mut sub_tree = Self::from_window_snapshot(snap, next_id);
                let priv_ids: Vec<TabId> = sub_tree
                    .nodes
                    .iter()
                    .filter_map(|(&id, node)| node.is_private.then_some(id))
                    .collect();
                for id in priv_ids {
                    sub_tree.remove_tab(id);
                }
                if sub_tree.nodes.is_empty() {
                    None
                } else {
                    Some(sub_tree.to_window_snapshot(w, h, sb))
                }
            })
            .collect();

        copy
    }

    /// Serializes and saves tab tree state to the specified file path, stripping any private tabs/windows.
    pub fn save_session_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let sanitized = self.sanitized_for_session_save();
        let json = serde_json::to_string_pretty(&sanitized)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, json)
    }

    /// Serializes and saves tab tree state to the configured or default session file path.
    pub fn save_session(&self) -> std::io::Result<()> {
        let path = self.session_path.clone().unwrap_or_else(Self::session_file_path);
        self.save_session_to(&path)
    }

    /// Deserializes and loads tab tree state from the specified file path.
    pub fn load_session_from(path: &Path) -> Option<Self> {
        let content = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&content).ok()
    }

    /// Loads tab tree state from the default session file path, falling back to an empty tree if not found.
    pub fn load_or_default() -> Self {
        let path = Self::session_file_path();
        Self::load_session_from(&path).unwrap_or_default()
    }

    fn next_id(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Adds an empty container/parent tab at root or under a parent container.
    pub fn add_container(&mut self, parent_id: Option<TabId>, title: String) -> TabId {
        self.add_tab(parent_id, title, TabKind::Container)
    }

    /// Adds a new tab into the tree without focusing/selecting it.
    /// Automatically inherits `is_private = true` if this is a private window or if `parent_id` is a private tab.
    pub fn add_tab_unfocused(&mut self, parent_id: Option<TabId>, title: String, kind: TabKind) -> TabId {
        let single_line_title = title.replace("\r\n", " ").replace(['\n', '\r'], " ");
        let clean_title = single_line_title.split_whitespace().collect::<Vec<_>>().join(" ");
        let id = self.next_id();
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
                // Automatically uncollapse parent so the user sees the newly added tab
                parent_node.is_collapsed = false;
            }
        } else {
            self.root_tabs.push(id);
        }

        id
    }

    /// Adds a new tab into the tree and selects it.
    pub fn add_tab(&mut self, parent_id: Option<TabId>, title: String, kind: TabKind) -> TabId {
        let id = self.add_tab_unfocused(parent_id, title, kind);
        self.active_tab_id = Some(id);
        id
    }

    /// Adds an explicitly private tab (`is_private = true`) into the tree and selects it.
    pub fn add_private_tab(
        &mut self,
        parent_id: Option<TabId>,
        title: String,
        kind: TabKind,
    ) -> TabId {
        let id = self.add_tab_unfocused(parent_id, title, kind);
        if let Some(node) = self.nodes.get_mut(&id) {
            node.is_private = true;
        }
        self.active_tab_id = Some(id);
        id
    }

    /// Marks `id` and all of its recursive descendants as private (`is_private = true`).
    pub fn mark_subtree_private(&mut self, id: TabId) {
        let mut all_ids = vec![id];
        self.collect_descendants(id, &mut all_ids);
        for node_id in all_ids {
            if let Some(node) = self.nodes.get_mut(&node_id) {
                node.is_private = true;
            }
        }
    }

    pub fn get_node(&self, id: TabId) -> Option<&TabNode> {
        self.nodes.get(&id)
    }

    pub fn get_node_mut(&mut self, id: TabId) -> Option<&mut TabNode> {
        self.nodes.get_mut(&id)
    }

    pub fn select_tab(&mut self, id: TabId) {
        if self.nodes.contains_key(&id) {
            self.active_tab_id = Some(id);
        }
    }

    pub fn get_active_tab(&self) -> Option<&TabNode> {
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

    pub fn rename_tab(&mut self, id: TabId, new_title: String) {
        let single_line_title = new_title.replace("\r\n", " ").replace(['\n', '\r'], " ");
        let clean_title = single_line_title.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(node) = self.nodes.get_mut(&id) {
            node.title = clean_title;
        }
    }

    /// Checks if `target_id` is a descendant of `ancestor_id` (used to prevent circular trees).
    pub fn is_descendant(&self, ancestor_id: TabId, target_id: TabId) -> bool {
        let mut current = self.nodes.get(&target_id).and_then(|n| n.parent_id);
        let mut visited = std::collections::HashSet::new();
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

    /// Detaches a node from its current parent's children list or root_tabs without deleting it.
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

    /// Promotes all direct children of `id` to `id`'s current parent at `id`'s current sibling position,
    /// leaving `id` with no children.
    fn promote_direct_children(&mut self, id: TabId) {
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

    /// Drops `dragged_id` onto `target_parent_id`, making `dragged_id` a child of `target_parent_id`.
    /// If `target_parent_id` is a descendant of `dragged_id`, `dragged_id`'s direct children are
    /// promoted to `dragged_id`'s former parent before `dragged_id` is placed under `target_parent_id`.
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
            target.is_collapsed = false; // Automatically uncollapse so new child is visible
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

    /// Drops `dragged_id` before `target_sibling_id`, making them siblings.
    /// If `target_sibling_id` is a descendant of `dragged_id`, `dragged_id`'s direct children are
    /// promoted to `dragged_id`'s former parent first.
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

    /// Drops `dragged_id` after `target_sibling_id`, making them siblings under the same parent.
    /// If `target_sibling_id` is a descendant of `dragged_id`, `dragged_id`'s direct children are
    /// promoted to `dragged_id`'s former parent first.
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

    /// Moves a tab/container (and all its children) to the end of root_tabs.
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

    /// Counts the total number of recursive descendants for a given node.
    pub fn count_descendants(&self, id: TabId) -> usize {
        let mut desc = Vec::new();
        self.collect_descendants(id, &mut desc);
        desc.len()
    }

    /// Moves a tab/container up among its immediate siblings.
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

    /// Moves a tab/container down among its immediate siblings.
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
            if let Some(parent) = self.nodes.get(&pid) {
                parent.children.iter().position(|&c| c == id).is_some_and(|pos| pos > 0)
            } else {
                false
            }
        } else {
            self.root_tabs.iter().position(|&r| r == id).is_some_and(|pos| pos > 0)
        }
    }

    pub fn can_move_down(&self, id: TabId) -> bool {
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        if let Some(pid) = parent_id {
            if let Some(parent) = self.nodes.get(&pid) {
                parent.children.iter().position(|&c| c == id).is_some_and(|pos| pos + 1 < parent.children.len())
            } else {
                false
            }
        } else {
            self.root_tabs.iter().position(|&r| r == id).is_some_and(|pos| pos + 1 < self.root_tabs.len())
        }
    }

    /// Checks if a tab can have its indentation increased (i.e. has a preceding sibling).
    pub fn can_increase_indent(&self, id: TabId) -> bool {
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);
        if let Some(pid) = parent_id {
            if let Some(parent) = self.nodes.get(&pid) {
                parent.children.iter().position(|&c| c == id).is_some_and(|pos| pos > 0)
            } else {
                false
            }
        } else {
            self.root_tabs.iter().position(|&r| r == id).is_some_and(|pos| pos > 0)
        }
    }

    /// Checks if a tab can have its indentation decreased (i.e. has a parent).
    pub fn can_decrease_indent(&self, id: TabId) -> bool {
        self.nodes.get(&id).and_then(|n| n.parent_id).is_some()
    }

    /// Checks if a tab subtree can be detached into a new window (true unless it is already the sole root tab).
    pub fn can_move_to_new_window(&self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        self.root_tabs.len() > 1
            || self
                .nodes
                .get(&id)
                .and_then(|n| n.parent_id)
                .is_some()
    }

    /// Increases indentation of `id` by making it a child of its immediate preceding sibling.
    pub fn increase_indent(&mut self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        let parent_id = self.nodes.get(&id).and_then(|n| n.parent_id);

        let prev_sibling = if let Some(pid) = parent_id {
            if let Some(parent) = self.nodes.get(&pid) {
                let Some(pos) = parent.children.iter().position(|&c| c == id) else { return false; };
                if pos == 0 { return false; }
                parent.children[pos - 1]
            } else {
                return false;
            }
        } else {
            let Some(pos) = self.root_tabs.iter().position(|&r| r == id) else { return false; };
            if pos == 0 { return false; }
            self.root_tabs[pos - 1]
        };

        self.drop_into(id, prev_sibling)
    }

    /// Decreases indentation of `id` by moving it to become a sibling following its parent.
    pub fn decrease_indent(&mut self, id: TabId) -> bool {
        if !self.nodes.contains_key(&id) {
            return false;
        }
        let Some(parent_id) = self.nodes.get(&id).and_then(|n| n.parent_id) else {
            return false; // Already at root level
        };

        self.drop_after(id, parent_id)
    }

    /// Extracts a tab and all its recursive descendants as a [`TabSubtree`], detaching it from the tree
    /// and safely updating `active_tab_id` and `root_tabs`.
    pub fn extract_subtree(&mut self, id: TabId) -> Option<TabSubtree> {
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

        Some(TabSubtree {
            root_id: id,
            nodes,
            old_parent_id,
            old_sibling_index,
        })
    }

    /// Inserts a [`TabSubtree`] into this tree under `parent_id` (if valid in this tree, else at root)
    /// at `sibling_index` (or at the end of siblings if `None`), selecting the subtree's root tab.
    pub fn insert_subtree(
        &mut self,
        subtree: TabSubtree,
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

    /// Pushes a closed tab subtree onto the bounded LIFO `closed_tabs` (or `private_closed_tabs` for private tabs)
    /// stack (up to [`MAX_CLOSED_TABS`]). Skips childless `TabKind::Blank` tabs.
    pub fn push_closed_tab(&mut self, subtree: TabSubtree) {
        if !subtree.should_record_in_history() {
            return;
        }
        if subtree.is_private() || self.is_private_window {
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

    pub fn pop_closed_tab(&mut self) -> Option<ClosedTabEntry> {
        self.closed_tabs.pop()
    }

    pub fn pop_private_closed_tab(&mut self) -> Option<ClosedTabEntry> {
        self.private_closed_tabs.pop()
    }

    pub fn remove_closed_tab_at(&mut self, index: usize) -> Option<ClosedTabEntry> {
        if index < self.closed_tabs.len() {
            Some(self.closed_tabs.remove(index))
        } else {
            None
        }
    }

    pub fn remove_private_closed_tab_at(&mut self, index: usize) -> Option<ClosedTabEntry> {
        if index < self.private_closed_tabs.len() {
            Some(self.private_closed_tabs.remove(index))
        } else {
            None
        }
    }

    /// Restores a [`ClosedTabEntry`] into this tree (re-attaching under `old_parent_id` if present
    /// in this tree, or as a root tab otherwise) and selects it.
    pub fn restore_closed_tab_entry(&mut self, entry: ClosedTabEntry) -> Option<TabId> {
        let parent_id = entry
            .subtree
            .old_parent_id
            .filter(|pid| self.nodes.contains_key(pid));
        let sibling_idx = Some(entry.subtree.old_sibling_index);
        self.insert_subtree(entry.subtree, parent_id, sibling_idx)
    }

    pub fn reopen_last_closed_tab(&mut self) -> Option<TabId> {
        let entry = if self.is_private_window {
            self.pop_private_closed_tab()
        } else {
            self.pop_closed_tab()
        }?;
        self.restore_closed_tab_entry(entry)
    }

    pub fn reopen_closed_tab_at(&mut self, index: usize) -> Option<TabId> {
        let entry = if self.is_private_window {
            self.remove_private_closed_tab_at(index)
        } else {
            self.remove_closed_tab_at(index)
        }?;
        self.restore_closed_tab_entry(entry)
    }

    pub fn clear_closed_tabs(&mut self) {
        self.closed_tabs.clear();
    }

    pub fn clear_private_closed_tabs(&mut self) {
        self.private_closed_tabs.clear();
    }

    /// Pushes a closed window snapshot onto the bounded LIFO `closed_windows` (or `private_closed_windows`)
    /// stack (up to [`MAX_CLOSED_WINDOWS`]).
    pub fn push_closed_window(&mut self, snapshot: WindowTreeSnapshot) {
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

    pub fn pop_closed_window(&mut self) -> Option<ClosedWindowEntry> {
        self.closed_windows.pop()
    }

    pub fn pop_private_closed_window(&mut self) -> Option<ClosedWindowEntry> {
        self.private_closed_windows.pop()
    }

    pub fn remove_closed_window_at(&mut self, index: usize) -> Option<ClosedWindowEntry> {
        if index < self.closed_windows.len() {
            Some(self.closed_windows.remove(index))
        } else {
            None
        }
    }

    pub fn remove_private_closed_window_at(&mut self, index: usize) -> Option<ClosedWindowEntry> {
        if index < self.private_closed_windows.len() {
            Some(self.private_closed_windows.remove(index))
        } else {
            None
        }
    }

    pub fn clear_closed_windows(&mut self) {
        self.closed_windows.clear();
    }

    pub fn clear_private_closed_windows(&mut self) {
        self.private_closed_windows.clear();
    }

    pub fn clear_all_closed_history(&mut self) {
        self.closed_tabs.clear();
        self.closed_windows.clear();
    }

    pub fn clear_all_private_closed_history(&mut self) {
        self.private_closed_tabs.clear();
        self.private_closed_windows.clear();
    }

    /// Removes a tab and all its recursive descendants cleanly.
    /// Safely updates active_tab_id and root_tabs, returning `(removed_node, all_removed_ids)`.
    pub fn remove_tab_with_removed_ids(&mut self, id: TabId) -> Option<(TabNode, Vec<TabId>)> {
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

    /// Removes a tab and all its recursive descendants cleanly.
    /// Safely updates active_tab_id and root_tabs.
    pub fn remove_tab(&mut self, id: TabId) -> Option<TabNode> {
        self.remove_tab_with_removed_ids(id).map(|(node, _)| node)
    }

    /// Projects `unread_count`, `unread_you_count`, and `is_dead` from a `TabSession` onto its `TabNode`.
    pub fn sync_tab_badges(
        &mut self,
        tab_id: TabId,
        unread_count: usize,
        unread_you_count: usize,
        is_dead: bool,
    ) {
        if let Some(node) = self.nodes.get_mut(&tab_id) {
            if is_dead {
                node.is_dead = true;
            }
            node.unread_count = unread_count;
            node.unread_you_count = if unread_count == 0 {
                0
            } else {
                unread_you_count
            };
        }
    }

    pub fn collect_descendants(&self, id: TabId, result: &mut Vec<TabId>) {
        if let Some(node) = self.nodes.get(&id) {
            for &child_id in &node.children {
                result.push(child_id);
                self.collect_descendants(child_id, result);
            }
        }
    }

    /// Recursively collects all descendant thread tabs under `container_id`.
    pub fn collect_child_threads(&self, container_id: TabId) -> Vec<ChildThreadInfo> {
        let mut desc_ids = Vec::new();
        self.collect_descendants(container_id, &mut desc_ids);
        let container_is_private = self.is_private_window
            || self
                .nodes
                .get(&container_id)
                .is_some_and(|n| n.is_private);
        let mut threads = Vec::new();
        for id in desc_ids {
            if let Some(node) = self.nodes.get(&id)
                && let TabKind::Thread { board_code, thread_no, title, site } = &node.kind
            {
                threads.push(ChildThreadInfo {
                    tab_id: id,
                    board_code: board_code.clone(),
                    thread_no: *thread_no,
                    title: title.clone(),
                    site: site.clone(),
                    is_private: container_is_private || node.is_private,
                });
            }
        }
        threads
    }

    pub fn is_private_context(&self, parent_id: Option<TabId>) -> bool {
        self.is_private_window
            || parent_id
                .or(self.active_tab_id)
                .and_then(|pid| self.nodes.get(&pid))
                .is_some_and(|p| p.is_private)
    }

    /// Finds an existing `TabKind::Thread` tab matching `(board_code, thread_no)` (case-insensitive board code).
    pub fn find_thread_tab(&self, board_code: &str, thread_no: u64) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Thread {
                board_code: b,
                thread_no: t,
                ..
            } if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) && *t == thread_no => {
                Some(*tid)
            }
            _ => None,
        })
    }

    pub fn find_thread_tab_with_privacy(
        &self,
        board_code: &str,
        thread_no: u64,
        is_private: bool,
    ) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| {
            if (self.is_private_window || node.is_private) != is_private {
                return None;
            }
            match &node.kind {
                TabKind::Thread {
                    board_code: b,
                    thread_no: t,
                    ..
                } if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) && *t == thread_no => {
                    Some(*tid)
                }
                _ => None,
            }
        })
    }

    /// Finds an existing `TabKind::Board` tab matching `board_code`.
    pub fn find_board_tab(&self, board_code: &str) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Board { board_code: b, .. }
                if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
            {
                Some(*tid)
            }
            _ => None,
        })
    }

    pub fn find_board_tab_with_privacy(&self, board_code: &str, is_private: bool) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| {
            if (self.is_private_window || node.is_private) != is_private {
                return None;
            }
            match &node.kind {
                TabKind::Board { board_code: b, .. }
                    if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
                {
                    Some(*tid)
                }
                _ => None,
            }
        })
    }

    /// Finds an existing `TabKind::Catalog` tab matching `board_code`.
    pub fn find_catalog_tab(&self, board_code: &str) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Catalog { board_code: b, .. }
                if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
            {
                Some(*tid)
            }
            _ => None,
        })
    }

    pub fn find_catalog_tab_with_privacy(
        &self,
        board_code: &str,
        is_private: bool,
    ) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| {
            if (self.is_private_window || node.is_private) != is_private {
                return None;
            }
            match &node.kind {
                TabKind::Catalog { board_code: b, .. }
                    if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
                {
                    Some(*tid)
                }
                _ => None,
            }
        })
    }

    /// Finds an existing `TabKind::Archive` tab matching `board_code`.
    pub fn find_archive_tab(&self, board_code: Option<&str>) -> Option<TabId> {
        let clean_board = board_code.map(|b| b.trim_matches('/').to_lowercase());
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Archive { board_code: bc } => {
                let node_clean = bc.as_deref().map(|b| b.trim_matches('/').to_lowercase());
                (node_clean == clean_board).then_some(*tid)
            }
            _ => None,
        })
    }

    pub fn find_archive_tab_with_privacy(
        &self,
        board_code: Option<&str>,
        is_private: bool,
    ) -> Option<TabId> {
        let clean_board = board_code.map(|b| b.trim_matches('/').to_lowercase());
        self.nodes.iter().find_map(|(tid, node)| {
            if (self.is_private_window || node.is_private) != is_private {
                return None;
            }
            match &node.kind {
                TabKind::Archive { board_code: bc } => {
                    let node_clean = bc.as_deref().map(|b| b.trim_matches('/').to_lowercase());
                    (node_clean == clean_board).then_some(*tid)
                }
                _ => None,
            }
        })
    }

    /// If `parent_id` is a childless `TabKind::Blank` tab, replaces it in-place with `(title, kind)`
    /// and selects it; otherwise adds a new tab under `parent_id` and selects it.
    pub fn open_or_replace_blank(
        &mut self,
        parent_id: Option<TabId>,
        title: String,
        kind: TabKind,
    ) -> TabId {
        if let Some(pid) = parent_id
            && self.is_replaceable_blank_tab(pid)
            && self.replace_tab_in_place(pid, title.clone(), kind.clone())
        {
            return pid;
        }
        self.add_tab(parent_id, title, kind)
    }

    /// Removes `parent_id` if it is a replaceable childless `TabKind::Blank` tab distinct from `existing_id`,
    /// uncollapses all ancestors of `existing_id`, and selects `existing_id`.
    fn focus_existing_tab(&mut self, parent_id: Option<TabId>, existing_id: TabId) {
        if let Some(pid) = parent_id
            && pid != existing_id
            && self.is_replaceable_blank_tab(pid)
        {
            self.remove_tab(pid);
        }
        let path = self.get_path(existing_id);
        for ancestor_id in path.into_iter().filter(|&aid| aid != existing_id) {
            if let Some(node) = self.nodes.get_mut(&ancestor_id) {
                node.is_collapsed = false;
            }
        }
        self.select_tab(existing_id);
    }

    /// Selects an existing `TabKind::Board` tab matching `board_code`, or creates and selects a new one under `parent_id`
    /// (replacing `parent_id` in-place if it is a childless `TabKind::Blank` tab).
    /// Returns `(tab_id, was_existing)`.
    pub fn open_or_select_board(
        &mut self,
        parent_id: Option<TabId>,
        board_code: &str,
        site: &str,
    ) -> (TabId, bool) {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let want_private = self.is_private_context(parent_id);
        if let Some(existing_id) = self.find_board_tab_with_privacy(&clean_board, want_private) {
            self.focus_existing_tab(parent_id, existing_id);
            (existing_id, true)
        } else {
            let tab_id = self.open_or_replace_blank(
                parent_id,
                format!("/{}/ - Board", clean_board),
                TabKind::board(clean_board, site.to_string()),
            );
            if want_private && let Some(node) = self.nodes.get_mut(&tab_id) {
                node.is_private = true;
            }
            (tab_id, false)
        }
    }

    /// Selects an existing `TabKind::Catalog` tab matching `board_code`, or creates and selects a new one under `parent_id`
    /// (replacing `parent_id` in-place if it is a childless `TabKind::Blank` tab).
    /// Returns `(tab_id, was_existing)`.
    pub fn open_or_select_catalog(
        &mut self,
        parent_id: Option<TabId>,
        board_code: &str,
        site: &str,
    ) -> (TabId, bool) {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let want_private = self.is_private_context(parent_id);
        if let Some(existing_id) = self.find_catalog_tab_with_privacy(&clean_board, want_private) {
            self.focus_existing_tab(parent_id, existing_id);
            (existing_id, true)
        } else {
            let tab_id = self.open_or_replace_blank(
                parent_id,
                format!("/{}/ - Catalog", clean_board),
                TabKind::Catalog {
                    board_code: clean_board,
                    site: site.to_string(),
                },
            );
            if want_private && let Some(node) = self.nodes.get_mut(&tab_id) {
                node.is_private = true;
            }
            (tab_id, false)
        }
    }

    /// Selects an existing `TabKind::Archive` tab matching `board_code`, or creates and selects a new one under `parent_id`
    /// (replacing `parent_id` in-place if it is a childless `TabKind::Blank` tab).
    /// Returns `(tab_id, was_existing)`.
    pub fn open_or_select_archive(
        &mut self,
        parent_id: Option<TabId>,
        board_code: Option<&str>,
    ) -> (TabId, bool) {
        let clean_board = board_code.map(|b| b.trim_matches('/').to_lowercase());
        let want_private = self.is_private_context(parent_id);
        if let Some(existing_id) =
            self.find_archive_tab_with_privacy(clean_board.as_deref(), want_private)
        {
            self.focus_existing_tab(parent_id, existing_id);
            (existing_id, true)
        } else {
            let title = if let Some(ref b) = clean_board {
                format!("/{}/ - Archive", b)
            } else {
                "Local Archive".to_string()
            };
            let tab_id = self.open_or_replace_blank(
                parent_id,
                title,
                TabKind::Archive {
                    board_code: clean_board,
                },
            );
            if want_private && let Some(node) = self.nodes.get_mut(&tab_id) {
                node.is_private = true;
            }
            (tab_id, false)
        }
    }

    /// Finds an existing `TabKind::Thread` tab matching `(board_code, thread_no)` (selecting it if `focus` is true),
    /// or creates a new one under `parent_id` (replacing `parent_id` in-place if `focus` is true and `parent_id` is a childless `Blank` tab).
    /// Returns `(tab_id, was_existing)`.
    pub fn open_or_select_thread(
        &mut self,
        parent_id: Option<TabId>,
        board_code: &str,
        thread_no: u64,
        title: String,
        site: &str,
        focus: bool,
    ) -> (TabId, bool) {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let want_private = self.is_private_context(parent_id);
        if let Some(existing_id) =
            self.find_thread_tab_with_privacy(&clean_board, thread_no, want_private)
        {
            if focus {
                self.focus_existing_tab(parent_id, existing_id);
            }
            (existing_id, true)
        } else {
            let kind = TabKind::thread(clean_board, thread_no, String::new(), site.to_string());
            let tab_id = if focus {
                self.open_or_replace_blank(parent_id, title, kind)
            } else {
                self.add_tab_unfocused(parent_id, title, kind)
            };
            if want_private && let Some(node) = self.nodes.get_mut(&tab_id) {
                node.is_private = true;
            }
            (tab_id, false)
        }
    }

    /// Returns breadcrumb trail from root to the specified tab.
    pub fn get_path(&self, id: TabId) -> Vec<TabId> {
        if !self.nodes.contains_key(&id) {
            return Vec::new();
        }

        let mut path = Vec::new();
        let mut current = Some(id);
        let mut visited = std::collections::HashSet::new();

        while let Some(curr_id) = current {
            if !visited.insert(curr_id) {
                break; // Cycle guard
            }
            path.push(curr_id);
            current = self.nodes.get(&curr_id).and_then(|n| n.parent_id);
        }

        path.reverse();
        path
    }

    /// Sums unread count for a tab and all of its descendant tabs recursively.
    pub fn total_unread_count(&self, id: TabId) -> usize {
        let mut count = self.nodes.get(&id).map(|n| n.unread_count).unwrap_or(0);
        if let Some(node) = self.nodes.get(&id) {
            for &child_id in &node.children {
                count += self.total_unread_count(child_id);
            }
        }
        count
    }

    /// Sums unread `(You)` reply count for a tab and all of its descendant tabs recursively.
    pub fn total_unread_you_count(&self, id: TabId) -> usize {
        let mut count = self.nodes.get(&id).map(|n| n.unread_you_count).unwrap_or(0);
        if let Some(node) = self.nodes.get(&id) {
            for &child_id in &node.children {
                count += self.total_unread_you_count(child_id);
            }
        }
        count
    }

    /// Flattens the visible tree for rendering in the tree-style tabs sidebar.
    /// Hidden children of collapsed nodes are excluded.
    pub fn flatten_visible(&self) -> Vec<FlatTabItem> {
        let mut list = Vec::new();
        for &root_id in &self.root_tabs {
            self.flatten_recursive(root_id, 0, &mut list);
        }
        list
    }

    fn flatten_recursive(&self, id: TabId, depth: usize, list: &mut Vec<FlatTabItem>) {
        if let Some(node) = self.nodes.get(&id) {
            let is_active = self.active_tab_id == Some(id);
            let has_children = !node.children.is_empty();
            let unread_count = node.unread_count;
            let total_unread_count = self.total_unread_count(id);
            let unread_you_count = node.unread_you_count;
            let total_unread_you_count = self.total_unread_you_count(id);
            let is_dead = node.is_dead;
            let is_private = self.is_private_window || node.is_private;

            list.push(FlatTabItem {
                id: node.id,
                depth,
                title: node.title.clone(),
                kind: node.kind.clone(),
                is_collapsed: node.is_collapsed,
                has_children,
                children_count: node.children.len(),
                is_active,
                is_container: node.is_container(),
                parent_id: node.parent_id,
                unread_count,
                total_unread_count,
                unread_you_count,
                total_unread_you_count,
                is_dead,
                is_private,
            });

            // If not collapsed, recursively add children
            if !node.is_collapsed {
                for &child_id in &node.children {
                    self.flatten_recursive(child_id, depth + 1, list);
                }
            }
        }
    }

    /// Moves selection to the next visible tab in the sidebar tree.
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

    /// Moves selection to the previous visible tab in the sidebar tree.
    pub fn select_prev(&mut self) {
        let visible = self.flatten_visible();
        if visible.is_empty() {
            return;
        }

        if let Some(active) = self.active_tab_id
            && let Some(idx) = visible.iter().position(|item| item.id == active)
        {
            let prev_idx = if idx == 0 { visible.len() - 1 } else { idx - 1 };
            self.active_tab_id = Some(visible[prev_idx].id);
            return;
        }
        self.active_tab_id = Some(visible[0].id);
    }

    /// Selects the direct parent tab of the currently active tab.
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

    /// Selects the first child tab of the currently active tab, expanding the branch if collapsed.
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

    /// Loops selection forward to the next sibling tab among tabs with the same parent (or root).
    pub fn select_next_sibling(&mut self) -> bool {
        let Some(active) = self.active_tab_id else { return false; };
        let siblings = if let Some(parent_id) = self.nodes.get(&active).and_then(|n| n.parent_id) {
            self.nodes.get(&parent_id).map(|p| p.children.clone()).unwrap_or_default()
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

    /// Loops selection backward to the previous sibling tab among tabs with the same parent (or root).
    pub fn select_prev_sibling(&mut self) -> bool {
        let Some(active) = self.active_tab_id else { return false; };
        let siblings = if let Some(parent_id) = self.nodes.get(&active).and_then(|n| n.parent_id) {
            self.nodes.get(&parent_id).map(|p| p.children.clone()).unwrap_or_default()
        } else {
            self.root_tabs.clone()
        };

        if siblings.is_empty() {
            return false;
        }

        if let Some(idx) = siblings.iter().position(|&id| id == active) {
            let prev_idx = if idx == 0 { siblings.len() - 1 } else { idx - 1 };
            self.active_tab_id = Some(siblings[prev_idx]);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_empty_container() {
        let mut tree = TabTree::new();
        let container_id = tree.add_container(None, "Empty Group".to_string());

        let node = tree.get_node(container_id).expect("Node should exist");
        assert_eq!(node.title, "Empty Group");
        assert!(node.is_container());
        assert!(node.is_empty_container());
        assert_eq!(tree.active_tab_id, Some(container_id));
        assert_eq!(tree.root_tabs.len(), 1);
    }

    #[test]
    fn test_add_children_to_container() {
        let mut tree = TabTree::new();
        let container_id = tree.add_container(None, "My Container".to_string());

        let child1 = tree.add_tab(
            Some(container_id),
            "Child Tab 1".to_string(),
            TabKind::board("g", "4chan.org"),
        );

        let child2 = tree.add_tab(
            Some(container_id),
            "Child Tab 2".to_string(),
            TabKind::Catalog {
                board_code: "g".to_string(),
                site: "4chan.org".to_string(),
            },
        );

        let container_node = tree.get_node(container_id).unwrap();
        assert!(!container_node.is_empty_container());
        assert_eq!(container_node.children.len(), 2);
        assert_eq!(container_node.children, vec![child1, child2]);

        let child1_node = tree.get_node(child1).unwrap();
        assert_eq!(child1_node.parent_id, Some(container_id));
    }

    #[test]
    fn test_collapse_and_flatten_visible() {
        let mut tree = TabTree::new();
        let container_id = tree.add_container(None, "Tech".to_string());
        let child1 = tree.add_tab(
            Some(container_id),
            "Sub 1".to_string(),
            TabKind::board("g", "4chan.org"),
        );

        let visible = tree.flatten_visible();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].id, container_id);
        assert_eq!(visible[0].depth, 0);
        assert_eq!(visible[1].id, child1);
        assert_eq!(visible[1].depth, 1);

        // Collapse container
        tree.toggle_collapse(container_id);
        let visible_collapsed = tree.flatten_visible();
        assert_eq!(visible_collapsed.len(), 1);
        assert_eq!(visible_collapsed[0].id, container_id);
        assert!(visible_collapsed[0].is_collapsed);
    }

    #[test]
    fn test_remove_container_and_descendants() {
        let mut tree = TabTree::new();
        let c1 = tree.add_container(None, "C1".to_string());
        let child1 = tree.add_tab(
            Some(c1),
            "Child 1".to_string(),
            TabKind::board("g", "4chan.org"),
        );
        let c2 = tree.add_container(None, "C2".to_string());

        assert_eq!(tree.nodes.len(), 3);
        assert_eq!(tree.active_tab_id, Some(c2));

        // Delete C1
        tree.remove_tab(c1);

        assert_eq!(tree.nodes.len(), 1);
        assert!(!tree.nodes.contains_key(&c1));
        assert!(!tree.nodes.contains_key(&child1));
        assert!(tree.nodes.contains_key(&c2));
        assert_eq!(tree.root_tabs, vec![c2]);

        // Closing active child tab selects next sibling; when no siblings remain, selects parent
        let k1 = tree.add_tab(Some(c2), "K1".to_string(), TabKind::Blank);
        let k2 = tree.add_tab(Some(c2), "K2".to_string(), TabKind::Blank);
        let k3 = tree.add_tab(Some(c2), "K3".to_string(), TabKind::Blank);
        tree.select_tab(k1);
        tree.remove_tab(k1);
        assert_eq!(tree.active_tab_id, Some(k2), "Closing k1 should select next sibling k2");
        tree.remove_tab(k2);
        assert_eq!(tree.active_tab_id, Some(k3), "Closing k2 should select next sibling k3");
        tree.remove_tab(k3);
        assert_eq!(tree.active_tab_id, Some(c2), "Closing last sibling k3 should select parent c2");
    }

    #[test]
    fn test_remove_nonexistent_tab_never_crashes() {
        let mut tree = TabTree::new();
        let res = tree.remove_tab(9999);
        assert!(res.is_none());
    }

    #[test]
    fn test_select_next_prev() {
        let mut tree = TabTree::new();
        let t1 = tree.add_container(None, "T1".to_string());
        let t2 = tree.add_container(None, "T2".to_string());
        let t3 = tree.add_container(None, "T3".to_string());

        tree.select_tab(t1);
        assert_eq!(tree.active_tab_id, Some(t1));

        tree.select_next();
        assert_eq!(tree.active_tab_id, Some(t2));

        tree.select_next();
        assert_eq!(tree.active_tab_id, Some(t3));

        tree.select_next();
        assert_eq!(tree.active_tab_id, Some(t1));

        tree.select_prev();
        assert_eq!(tree.active_tab_id, Some(t3));
    }

    #[test]
    fn test_rename_tab() {
        let mut tree = TabTree::new();
        let id = tree.add_container(None, "Old Name".to_string());
        tree.rename_tab(id, "New Name".to_string());
        assert_eq!(tree.get_node(id).unwrap().title, "New Name");
    }

    #[test]
    fn test_get_path_breadcrumbs() {
        let mut tree = TabTree::new();
        let c1 = tree.add_container(None, "Root Container".to_string());
        let c2 = tree.add_container(Some(c1), "Nested Container".to_string());
        let tab = tree.add_tab(
            Some(c2),
            "Leaf Tab".to_string(),
            TabKind::board("g", "4chan.org"),
        );

        let path = tree.get_path(tab);
        assert_eq!(path, vec![c1, c2, tab]);
    }

    #[test]
    fn test_empty_tree_operations_never_crash() {
        let mut tree = TabTree::new();
        tree.select_next();
        tree.select_prev();
        tree.toggle_collapse(42);
        tree.set_collapsed(42, true);
        tree.rename_tab(42, "Nope".to_string());
        assert!(tree.remove_tab(42).is_none());
        assert_eq!(tree.flatten_visible().len(), 0);
        assert!(tree.get_active_tab().is_none());
        assert_eq!(tree.get_path(42), Vec::<TabId>::new());
    }

    #[test]
    fn test_deeply_nested_containers_and_flatten() {
        let mut tree = TabTree::new();
        let c1 = tree.add_container(None, "Level 0".to_string());
        let c2 = tree.add_container(Some(c1), "Level 1".to_string());
        let c3 = tree.add_container(Some(c2), "Level 2".to_string());
        let leaf = tree.add_tab(
            Some(c3),
            "Leaf Tab".to_string(),
            TabKind::board("g", "4chan.org"),
        );

        let visible = tree.flatten_visible();
        assert_eq!(visible.len(), 4);
        assert_eq!(visible[0].depth, 0);
        assert_eq!(visible[1].depth, 1);
        assert_eq!(visible[2].depth, 2);
        assert_eq!(visible[3].depth, 3);
        assert_eq!(visible[3].id, leaf);

        // Collapse Level 1 (c2): c3 and leaf should become hidden, c1 and c2 remain visible
        tree.set_collapsed(c2, true);
        let visible_after = tree.flatten_visible();
        assert_eq!(visible_after.len(), 2);
        assert_eq!(visible_after[0].id, c1);
        assert_eq!(visible_after[1].id, c2);
        assert!(visible_after[1].is_collapsed);
    }

    #[test]
    fn test_adding_child_uncollapses_parent() {
        let mut tree = TabTree::new();
        let c1 = tree.add_container(None, "Parent".to_string());
        tree.set_collapsed(c1, true);
        assert!(tree.get_node(c1).unwrap().is_collapsed);

        // Adding child to c1 should automatically uncollapse it
        let child = tree.add_tab(
            Some(c1),
            "New Child".to_string(),
            TabKind::board("v", "4chan.org"),
        );

        assert!(!tree.get_node(c1).unwrap().is_collapsed);
        let visible = tree.flatten_visible();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[1].id, child);
    }

    #[test]
    fn test_empty_container_flag_and_removal() {
        let mut tree = TabTree::new();
        let c = tree.add_container(None, "Dynamic Container".to_string());
        assert!(tree.get_node(c).unwrap().is_empty_container());

        let t = tree.add_tab(
            Some(c),
            "Child".to_string(),
            TabKind::Catalog {
                board_code: "g".to_string(),
                site: "4chan.org".to_string(),
            },
        );
        assert!(!tree.get_node(c).unwrap().is_empty_container());

        // Remove child, container becomes empty again
        tree.remove_tab(t);
        assert!(tree.get_node(c).unwrap().is_empty_container());
    }

    #[test]
    fn test_new_with_defaults_includes_empty_container() {
        let tree = TabTree::new_with_defaults();
        assert!(!tree.root_tabs.is_empty());

        let has_empty_container = tree
            .nodes
            .values()
            .any(|n| n.is_container() && n.is_empty_container());
        assert!(
            has_empty_container,
            "Default tree should include an empty container tab showcasing Milestone 1"
        );

        // Active tab should be set and valid
        let active = tree.get_active_tab();
        assert!(active.is_some());
    }

    #[test]
    fn test_create_new_tab_and_new_container_defaults() {
        let mut tree = TabTree::new();
        let container_id = tree.add_container(None, "New container".to_string());
        assert_eq!(tree.get_node(container_id).unwrap().title, "New container");
        assert!(tree.get_node(container_id).unwrap().is_empty_container());

        let tab_id = tree.add_tab(Some(container_id), "New tab".to_string(), TabKind::Blank);
        assert_eq!(tree.get_node(tab_id).unwrap().title, "New tab");
        assert_eq!(tree.get_node(tab_id).unwrap().kind, TabKind::Blank);
        assert_eq!(tree.active_tab_id, Some(tab_id));
        assert_eq!(tree.get_node(container_id).unwrap().children, vec![tab_id]);
    }

    #[test]
    fn test_drop_into_makes_child_and_uncollapses() {
        let mut tree = TabTree::new();
        let a = tree.add_container(None, "A".to_string());
        let b = tree.add_tab(None, "B".to_string(), TabKind::Blank);
        tree.set_collapsed(a, true);

        assert_eq!(tree.root_tabs, vec![a, b]);
        assert!(tree.get_node(a).unwrap().is_collapsed);

        let success = tree.drop_into(b, a);
        assert!(success);
        assert_eq!(tree.root_tabs, vec![a]);
        assert_eq!(tree.get_node(a).unwrap().children, vec![b]);
        assert_eq!(tree.get_node(b).unwrap().parent_id, Some(a));
        assert!(!tree.get_node(a).unwrap().is_collapsed);
    }

    #[test]
    fn test_drop_into_cycle_prevention() {
        let mut tree = TabTree::new();
        let a = tree.add_container(None, "A".to_string());
        let b = tree.add_container(Some(a), "B".to_string());
        let c = tree.add_tab(Some(b), "C".to_string(), TabKind::Blank);

        // Cannot drop A into itself
        assert!(!tree.drop_into(a, a));

        // Dropping A into its child B promotes B to A's former parent (root) and places A inside B
        assert!(tree.drop_into(a, b));
        assert_eq!(tree.root_tabs, vec![b]);
        assert_eq!(tree.get_node(b).unwrap().parent_id, None);
        assert_eq!(tree.get_node(b).unwrap().children, vec![c, a]);
        assert_eq!(tree.get_node(a).unwrap().parent_id, Some(b));
        assert!(tree.get_node(a).unwrap().children.is_empty());

        // Dropping B into its child C promotes B's direct children [C, A] to root and places B inside C
        assert!(tree.drop_into(b, c));
        assert_eq!(tree.root_tabs, vec![c, a]);
        assert_eq!(tree.get_node(c).unwrap().parent_id, None);
        assert_eq!(tree.get_node(a).unwrap().parent_id, None);
        assert_eq!(tree.get_node(c).unwrap().children, vec![b]);
        assert_eq!(tree.get_node(b).unwrap().parent_id, Some(c));
        assert!(tree.get_node(b).unwrap().children.is_empty());

        // Dropping C (which has child B) into non-descendant A takes B along with C
        assert!(tree.drop_into(c, a));
        assert_eq!(tree.root_tabs, vec![a]);
        assert_eq!(tree.get_node(a).unwrap().children, vec![c]);
        assert_eq!(tree.get_node(c).unwrap().children, vec![b]);
    }

    #[test]
    fn test_drop_between_makes_siblings() {
        let mut tree = TabTree::new();
        let a = tree.add_container(None, "A".to_string());
        let c = tree.add_container(None, "C".to_string());
        let b = tree.add_tab(None, "B".to_string(), TabKind::Blank);

        assert_eq!(tree.root_tabs, vec![a, c, b]);

        // Drop B before C: should place B between A and C
        let success = tree.drop_before(b, c);
        assert!(success);
        assert_eq!(tree.root_tabs, vec![a, b, c]);
        assert_eq!(tree.get_node(b).unwrap().parent_id, None);

        // Drop A after B: root becomes [B, A, C]
        let success2 = tree.drop_after(a, b);
        assert!(success2);
        assert_eq!(tree.root_tabs, vec![b, a, c]);

        // Nested sibling dropping
        let p = tree.add_container(None, "P".to_string());
        let c1 = tree.add_tab(Some(p), "C1".to_string(), TabKind::Blank);
        let c3 = tree.add_tab(Some(p), "C3".to_string(), TabKind::Blank);
        let s = tree.add_tab(None, "S".to_string(), TabKind::Blank);

        // Drop S before C3: P's children become [C1, S, C3]
        assert!(tree.drop_before(s, c3));
        assert_eq!(tree.get_node(p).unwrap().children, vec![c1, s, c3]);
        assert_eq!(tree.get_node(s).unwrap().parent_id, Some(p));
    }

    #[test]
    fn test_increase_and_decrease_indent() {
        let mut tree = TabTree::new();
        let a = tree.add_container(None, "A".to_string());
        let b = tree.add_container(None, "B".to_string());
        let c = tree.add_tab(None, "C".to_string(), TabKind::Blank);

        // A cannot increase indent (it is the first sibling)
        assert!(!tree.can_increase_indent(a));
        assert!(!tree.increase_indent(a));

        // B has previous sibling A -> can increase indent
        assert!(tree.can_increase_indent(b));
        assert!(tree.increase_indent(b));
        assert_eq!(tree.root_tabs, vec![a, c]);
        assert_eq!(tree.get_node(a).unwrap().children, vec![b]);
        assert_eq!(tree.get_node(b).unwrap().parent_id, Some(a));

        // B cannot increase indent again because it is the only child of A
        assert!(!tree.can_increase_indent(b));
        assert!(!tree.increase_indent(b));

        // C has previous sibling A at root -> can increase indent into A
        assert!(tree.can_increase_indent(c));
        assert!(tree.increase_indent(c));
        assert_eq!(tree.root_tabs, vec![a]);
        assert_eq!(tree.get_node(a).unwrap().children, vec![b, c]);

        // C is now second child in A, so it has previous sibling B -> can indent into B!
        assert!(tree.can_increase_indent(c));
        assert!(tree.increase_indent(c));
        assert_eq!(tree.get_node(a).unwrap().children, vec![b]);
        assert_eq!(tree.get_node(b).unwrap().children, vec![c]);
        assert_eq!(tree.get_node(c).unwrap().parent_id, Some(b));

        // Now test decreasing indent:
        // C is inside B -> decrease indent makes C a sibling of B under A
        assert!(tree.can_decrease_indent(c));
        assert!(tree.decrease_indent(c));
        assert_eq!(tree.get_node(a).unwrap().children, vec![b, c]);
        assert_eq!(tree.get_node(c).unwrap().parent_id, Some(a));

        // C decreases indent again -> becomes sibling after A at root
        assert!(tree.can_decrease_indent(c));
        assert!(tree.decrease_indent(c));
        assert_eq!(tree.root_tabs, vec![a, c]);
        assert_eq!(tree.get_node(c).unwrap().parent_id, None);

        // C is now at root -> cannot decrease indent further
        assert!(!tree.can_decrease_indent(c));
        assert!(!tree.decrease_indent(c));
    }

    #[test]
    fn test_drag_parent_moves_all_descendants_together() {
        let mut tree = TabTree::new();

        // Build a hierarchy:
        // P (parent)
        //   ├── C1 (child 1)
        //   └── C2 (child 2)
        //         └── GC1 (grandchild)
        let p = tree.add_container(None, "Parent P".to_string());
        let c1 = tree.add_tab(Some(p), "Child 1".to_string(), TabKind::Blank);
        let c2 = tree.add_container(Some(p), "Child 2".to_string());
        let gc1 = tree.add_tab(Some(c2), "Grandchild 1".to_string(), TabKind::Blank);

        // Another target container T at root
        let t = tree.add_container(None, "Target T".to_string());

        assert_eq!(tree.count_descendants(p), 3);
        assert_eq!(tree.root_tabs, vec![p, t]);

        // 1. Move P into Target T: P and all 3 descendants move into T
        assert!(tree.drop_into(p, t));

        // Check structure
        assert_eq!(tree.root_tabs, vec![t]);
        assert_eq!(tree.get_node(t).unwrap().children, vec![p]);
        assert_eq!(tree.get_node(p).unwrap().parent_id, Some(t));
        assert_eq!(tree.get_node(p).unwrap().children, vec![c1, c2]);
        assert_eq!(tree.get_node(c1).unwrap().parent_id, Some(p));
        assert_eq!(tree.get_node(c2).unwrap().parent_id, Some(p));
        assert_eq!(tree.get_node(c2).unwrap().children, vec![gc1]);
        assert_eq!(tree.get_node(gc1).unwrap().parent_id, Some(c2));

        // Verify full visible tree order and nesting depths
        let visible = tree.flatten_visible();
        assert_eq!(visible.len(), 5);
        assert_eq!(visible[0].id, t);
        assert_eq!(visible[0].depth, 0);
        assert_eq!(visible[1].id, p);
        assert_eq!(visible[1].depth, 1);
        assert_eq!(visible[2].id, c1);
        assert_eq!(visible[2].depth, 2);
        assert_eq!(visible[3].id, c2);
        assert_eq!(visible[3].depth, 2);
        assert_eq!(visible[4].id, gc1);
        assert_eq!(visible[4].depth, 3);

        // 2. Outdent P: P moves out to become a sibling after T at root
        // All of P's descendants must move with P!
        assert!(tree.decrease_indent(p));
        assert_eq!(tree.root_tabs, vec![t, p]);
        assert_eq!(tree.get_node(p).unwrap().parent_id, None);
        assert_eq!(tree.get_node(p).unwrap().children, vec![c1, c2]);
        assert_eq!(tree.get_node(c2).unwrap().children, vec![gc1]);

        let visible2 = tree.flatten_visible();
        assert_eq!(visible2[0].id, t);
        assert_eq!(visible2[0].depth, 0);
        assert_eq!(visible2[1].id, p);
        assert_eq!(visible2[1].depth, 0); // P is at root
        assert_eq!(visible2[2].id, c1);
        assert_eq!(visible2[2].depth, 1); // C1 still inside P
        assert_eq!(visible2[3].id, c2);
        assert_eq!(visible2[3].depth, 1); // C2 still inside P
        assert_eq!(visible2[4].id, gc1);
        assert_eq!(visible2[4].depth, 2); // GC1 still inside C2
    }

    #[test]
    fn test_collect_child_threads_recursively() {
        let mut tree = TabTree::new();
        let root_container = tree.add_container(None, "Main Group".to_string());
        let board_tab = tree.add_tab(Some(root_container), "/g/".to_string(), TabKind::board("g", "4chan.org"));
        let thread1 = tree.add_tab(Some(root_container), "Thread 1".to_string(), TabKind::thread("g", 110001, "T1", "4chan.org"));

        let sub_container = tree.add_container(Some(root_container), "Sub Group".to_string());
        let thread2 = tree.add_tab(Some(sub_container), "Thread 2".to_string(), TabKind::thread("g", 110002, "T2", "4chan.org"));

        let child_threads = tree.collect_child_threads(root_container);
        assert_eq!(child_threads.len(), 2);
        assert_eq!(child_threads[0].thread_no, 110001);
        assert_eq!(child_threads[0].tab_id, thread1);
        assert_eq!(child_threads[1].thread_no, 110002);
        assert_eq!(child_threads[1].tab_id, thread2);

        // Sub container has only thread 2
        let sub_threads = tree.collect_child_threads(sub_container);
        assert_eq!(sub_threads.len(), 1);
        assert_eq!(sub_threads[0].thread_no, 110002);

        // Board tab has no child threads
        let board_child_threads = tree.collect_child_threads(board_tab);
        assert!(board_child_threads.is_empty());
    }

    #[test]
    fn test_tab_tree_session_save_and_reload() {
        let mut tree = TabTree::new();
        let c1 = tree.add_container(None, "Group A".to_string());
        let t1 = tree.add_tab(Some(c1), "Tab 1".to_string(), TabKind::board("g", "4chan.org"));
        let t2 = tree.add_tab(Some(c1), "Tab 2".to_string(), TabKind::thread("g", 110111460, "VCG", "4chan.org"));
        let c2 = tree.add_container(None, "Empty Group".to_string());
        tree.select_tab(t2);

        // Save to temporary session file
        let temp_dir = crate::model::settings::TestSandbox::new("session");
        let temp_file = temp_dir.join("session.json");

        assert!(tree.save_session_to(&temp_file).is_ok());
        assert!(temp_file.exists());

        // Reload from session file
        let restored = TabTree::load_session_from(&temp_file).expect("Should load valid session");
        assert_eq!(restored.active_tab_id, Some(t2));
        assert_eq!(restored.root_tabs, vec![c1, c2]);
        assert_eq!(restored.nodes.len(), 4);
        assert_eq!(restored.get_node(c1).unwrap().children, vec![t1, t2]);
        assert_eq!(restored.get_node(t2).unwrap().title, "Tab 2");
    }

    #[test]
    fn test_tab_tree_hierarchy_navigation_and_sibling_looping() {
        let mut tree = TabTree::new();
        // Create tree:
        // Root: r1, r2
        // Under r1: c1, c2, c3
        // Under c2: g1
        let r1 = tree.add_container(None, "Root 1".to_string());
        let r2 = tree.add_container(None, "Root 2".to_string());

        let c1 = tree.add_tab(Some(r1), "Child 1".to_string(), TabKind::Blank);
        let c2 = tree.add_tab(Some(r1), "Child 2".to_string(), TabKind::Blank);
        let c3 = tree.add_tab(Some(r1), "Child 3".to_string(), TabKind::Blank);

        let g1 = tree.add_tab(Some(c2), "Grandchild 1".to_string(), TabKind::Blank);

        // 1. Sibling navigation at root level (loops)
        tree.select_tab(r1);
        assert_eq!(tree.active_tab_id, Some(r1));

        // Next sibling of r1 -> r2
        assert!(tree.select_next_sibling());
        assert_eq!(tree.active_tab_id, Some(r2));

        // Next sibling of r2 -> loops back to r1!
        assert!(tree.select_next_sibling());
        assert_eq!(tree.active_tab_id, Some(r1));

        // Previous sibling of r1 -> loops to r2!
        assert!(tree.select_prev_sibling());
        assert_eq!(tree.active_tab_id, Some(r2));

        // Previous sibling of r2 -> r1
        assert!(tree.select_prev_sibling());
        assert_eq!(tree.active_tab_id, Some(r1));

        // 2. Select child from r1 -> c1 (first child)
        assert!(tree.select_child());
        assert_eq!(tree.active_tab_id, Some(c1));

        // Parent has no parent from r1:
        tree.select_tab(r1);
        assert!(!tree.select_parent());
        assert_eq!(tree.active_tab_id, Some(r1));

        // 3. From c1, switch to parent -> r1
        tree.select_tab(c1);
        assert!(tree.select_parent());
        assert_eq!(tree.active_tab_id, Some(r1));

        // 4. Sibling navigation under parent (loops among c1, c2, c3)
        tree.select_tab(c1);

        // Next sibling: c1 -> c2
        assert!(tree.select_next_sibling());
        assert_eq!(tree.active_tab_id, Some(c2));

        // Next sibling: c2 -> c3
        assert!(tree.select_next_sibling());
        assert_eq!(tree.active_tab_id, Some(c3));

        // Next sibling: c3 -> loops back to c1!
        assert!(tree.select_next_sibling());
        assert_eq!(tree.active_tab_id, Some(c1));

        // Prev sibling: c1 -> loops to c3!
        assert!(tree.select_prev_sibling());
        assert_eq!(tree.active_tab_id, Some(c3));

        // Prev sibling: c3 -> c2
        assert!(tree.select_prev_sibling());
        assert_eq!(tree.active_tab_id, Some(c2));

        // 5. Select child from c2 -> g1
        // Also test uncollapse on select_child:
        tree.get_node_mut(c2).unwrap().is_collapsed = true;
        assert!(tree.select_child());
        assert_eq!(tree.active_tab_id, Some(g1));
        assert!(!tree.get_node(c2).unwrap().is_collapsed, "Parent node must be uncollapsed on select_child");

        // g1 has no children:
        assert!(!tree.select_child());
        assert_eq!(tree.active_tab_id, Some(g1));

        // g1 is single child: next sibling loops to self
        assert!(tree.select_next_sibling());
        assert_eq!(tree.active_tab_id, Some(g1));
        assert!(tree.select_prev_sibling());
        assert_eq!(tree.active_tab_id, Some(g1));

        // From g1, select parent -> c2
        assert!(tree.select_parent());
        assert_eq!(tree.active_tab_id, Some(c2));
    }

    #[test]
    fn test_session_file_path() {
        let path = TabTree::session_file_path();
        assert!(path.ends_with(std::path::Path::new("rschan").join("tab_tree_session.json")));
    }

    #[test]
    fn test_session_file_path_env_var() {
        let test_custom_session = "/tmp/test_custom_session_rschan.json";
        unsafe {
            std::env::set_var("RSCHAN_SESSION_PATH", test_custom_session);
        }
        assert_eq!(TabTree::session_file_path(), PathBuf::from(test_custom_session));
        unsafe {
            std::env::remove_var("RSCHAN_SESSION_PATH");
        }
    }

    #[test]
    fn test_tab_deduplication_find_helpers() {
        let mut tree = TabTree::new();
        let b_id = tree.add_tab(None, "/g/ - Board".to_string(), TabKind::board("G", "4chan"));
        let c_id = tree.add_tab(
            None,
            "/g/ - Catalog".to_string(),
            TabKind::Catalog {
                board_code: "/g/".to_string(),
                site: "4chan".to_string(),
            },
        );
        let t_id = tree.add_tab(
            Some(b_id),
            "/g/ - #12345".to_string(),
            TabKind::thread("g", 12345, "Title", "4chan"),
        );
        let a_all_id = tree.add_tab(
            None,
            "Local Archive".to_string(),
            TabKind::Archive { board_code: None },
        );
        let a_g_id = tree.add_tab(
            None,
            "/g/ - Archive".to_string(),
            TabKind::Archive {
                board_code: Some("g".to_string()),
            },
        );

        assert_eq!(tree.find_board_tab("/g/"), Some(b_id));
        assert_eq!(tree.find_board_tab("G"), Some(b_id));
        assert_eq!(tree.find_board_tab("v"), None);

        assert_eq!(tree.find_catalog_tab("g"), Some(c_id));
        assert_eq!(tree.find_catalog_tab("/G/"), Some(c_id));
        assert_eq!(tree.find_catalog_tab("v"), None);

        assert_eq!(tree.find_thread_tab("/G/", 12345), Some(t_id));
        assert_eq!(tree.find_thread_tab("g", 99999), None);

        assert_eq!(tree.find_archive_tab(None), Some(a_all_id));
        assert_eq!(tree.find_archive_tab(Some("/G/")), Some(a_g_id));
        assert_eq!(tree.find_archive_tab(Some("v")), None);

        // open_or_select_* reuses existing tab IDs without duplicating nodes
        assert_eq!(tree.open_or_select_board(None, "/G/", "4chan"), (b_id, true));
        assert_eq!(tree.open_or_select_catalog(None, "g", "4chan"), (c_id, true));
        assert_eq!(tree.open_or_select_archive(None, Some("g")), (a_g_id, true));
        assert_eq!(
            tree.open_or_select_thread(Some(b_id), "g", 12345, "Title".to_string(), "4chan", true),
            (t_id, true)
        );

        // sync_tab_badges and remove_tab_with_removed_ids
        tree.sync_tab_badges(t_id, 5, 2, true);
        let node = tree.get_node(t_id).unwrap();
        assert_eq!(node.unread_count, 5);
        assert_eq!(node.unread_you_count, 2);
        assert!(node.is_dead);
        tree.sync_tab_badges(t_id, 0, 2, false);
        assert_eq!(tree.get_node(t_id).unwrap().unread_you_count, 0);

        let (_, removed_ids) = tree.remove_tab_with_removed_ids(b_id).unwrap();
        assert!(removed_ids.contains(&b_id));
        assert!(removed_ids.contains(&t_id));
    }

    #[test]
    fn test_blank_tab_in_place_replacement_and_closed_history_limits() {
        let mut tree = TabTree::new();

        // 1. Childless Blank tab is replaced in-place by open_or_replace_blank and open_or_select_*
        let blank_id = tree.add_tab(None, "New Tab".to_string(), TabKind::Blank);
        assert!(tree.is_replaceable_blank_tab(blank_id));
        let (board_id, was_existing) = tree.open_or_select_board(Some(blank_id), "g", "4chan");
        assert!(!was_existing);
        assert_eq!(board_id, blank_id, "Blank tab must be replaced in-place");
        assert_eq!(tree.nodes.len(), 1);
        assert_eq!(tree.get_node(board_id).unwrap().title, "/g/ - Board");

        // 2. Childless Blank tab is NOT recorded in closed_tabs when extracted
        let blank2 = tree.add_tab(None, "New Tab".to_string(), TabKind::Blank);
        let blank_sub = tree.extract_subtree(blank2).unwrap();
        tree.push_closed_tab(blank_sub);
        assert!(
            tree.closed_tabs.is_empty(),
            "Childless Blank tabs must not clutter closed tab history"
        );

        // 3. Closed tabs cap at MAX_CLOSED_TABS (100) and preserve subtree hierarchy on restore
        for i in 1..=105 {
            let parent = tree.add_tab(
                None,
                format!("/g/ - #{}", i),
                TabKind::thread("g", i, format!("Thread {}", i), "4chan"),
            );
            let _child = tree.add_tab(
                Some(parent),
                format!("/g/ - #{}", i * 1000),
                TabKind::thread("g", i * 1000, "Child", "4chan"),
            );
            let subtree = tree.extract_subtree(parent).unwrap();
            tree.push_closed_tab(subtree);
        }
        assert_eq!(tree.closed_tabs.len(), MAX_CLOSED_TABS);
        assert_eq!(tree.closed_tabs.first().unwrap().title(), "/g/ - #6");
        assert_eq!(tree.closed_tabs.last().unwrap().title(), "/g/ - #105");
        assert_eq!(tree.closed_tabs.last().unwrap().descendant_count(), 1);

        let reopened_root = tree.reopen_last_closed_tab().unwrap();
        assert_eq!(tree.closed_tabs.len(), 99);
        assert_eq!(tree.get_node(reopened_root).unwrap().title, "/g/ - #105");
        assert_eq!(tree.get_node(reopened_root).unwrap().children.len(), 1);

        // 4. Closed windows cap at MAX_CLOSED_WINDOWS (100)
        for i in 1..=105 {
            let mut win_tree = TabTree::new();
            win_tree.add_tab(
                None,
                format!("Win {}", i),
                TabKind::board("v", "4chan"),
            );
            tree.push_closed_window(win_tree.to_window_snapshot(1280, 840, true));
        }
        assert_eq!(tree.closed_windows.len(), MAX_CLOSED_WINDOWS);
        assert_eq!(tree.closed_windows.first().unwrap().display_title(), "Win 6");
        assert_eq!(
            tree.closed_windows.last().unwrap().display_title(),
            "Win 105"
        );

        let popped_win = tree.pop_closed_window().unwrap();
        assert_eq!(popped_win.display_title(), "Win 105");
        assert_eq!(tree.closed_windows.len(), 99);

        tree.clear_all_closed_history();
        assert!(tree.closed_tabs.is_empty());
        assert!(tree.closed_windows.is_empty());
    }

    #[test]
    fn test_private_tabs_and_private_windows_inheritance_history_and_session_sanitization() {
        let sandbox = crate::model::settings::TestSandbox::new("private_tabs_session");
        let session_file = sandbox.join("tab_tree_session.json");

        let mut tree = TabTree::new();
        tree.session_path = Some(session_file.clone());

        // 1. Add regular tab and private tab
        let reg_id = tree.add_tab(None, "/g/ - Regular".to_string(), TabKind::board("g", "4chan"));
        let priv_id = tree.add_private_tab(
            None,
            "/v/ - Private".to_string(),
            TabKind::board("v", "4chan"),
        );
        assert!(!tree.get_node(reg_id).unwrap().is_private);
        assert!(tree.get_node(priv_id).unwrap().is_private);

        // 2. Child of private tab automatically inherits is_private = true
        let child_of_priv = tree.add_tab(
            Some(priv_id),
            "/v/ - #123".to_string(),
            TabKind::thread("v", 123, "Sub", "4chan"),
        );
        assert!(tree.get_node(child_of_priv).unwrap().is_private);

        // 3. Dropping a regular tab into a private tab marks it private
        let reg_thread = tree.add_tab(
            Some(reg_id),
            "/g/ - #456".to_string(),
            TabKind::thread("g", 456, "RegChild", "4chan"),
        );
        assert!(!tree.get_node(reg_thread).unwrap().is_private);
        assert!(tree.drop_into(reg_thread, priv_id));
        assert!(tree.get_node(reg_thread).unwrap().is_private);

        // 4. Closing a private tab records in private_closed_tabs, NOT closed_tabs
        let priv_sub = tree.extract_subtree(priv_id).unwrap();
        tree.push_closed_tab(priv_sub);
        assert!(tree.closed_tabs.is_empty());
        assert_eq!(tree.private_closed_tabs.len(), 1);

        // 5. Closing a private window records in private_closed_windows, NOT closed_windows
        let mut priv_win = TabTree::new_private_window();
        priv_win.add_tab(None, "/a/ - Anime".to_string(), TabKind::board("a", "4chan"));
        let priv_snap = priv_win.to_window_snapshot(1280, 840, true);
        assert!(priv_snap.is_private_window);
        tree.push_closed_window(priv_snap.clone());
        assert!(tree.closed_windows.is_empty());
        assert_eq!(tree.private_closed_windows.len(), 1);

        // 6. Session save excludes private tabs, private windows, and private history
        let popped_priv = tree.pop_private_closed_tab().unwrap();
        let _reopened_priv = tree.restore_closed_tab_entry(popped_priv);
        tree.secondary_windows.push(priv_snap);
        tree.save_session_to(&session_file).unwrap();

        let loaded = TabTree::load_session_from(&session_file).unwrap();
        assert_eq!(loaded.nodes.len(), 1);
        assert!(loaded.nodes.contains_key(&reg_id));
        assert!(loaded.nodes.values().all(|n| !n.is_private));
        assert!(loaded.secondary_windows.is_empty());
        assert!(loaded.private_closed_tabs.is_empty());
        assert!(loaded.private_closed_windows.is_empty());
    }
}
