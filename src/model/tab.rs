use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use bough_core::{
     MAX_CLOSED_TABS, MAX_CLOSED_WINDOWS, MAX_ROUTE_HISTORY, NavAction, NavOutcome, RouteHistory,
    RouteHistoryEntry, RouteMeta, ShellTabKind, TabBadge, TabId, sanitize_tab_title,
};

/// Imageboard-specific route variants hosted inside [`bough_core::ShellTabKind::View`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChanRoute {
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

impl RouteMeta for ChanRoute {
    fn canonical_uri(&self) -> Option<String> {
        match self {
            Self::Board {
                board_code, page, ..
            } => {
                if *page <= 1 {
                    Some(format!("/{}/", board_code))
                } else {
                    Some(format!("/{}/{}", board_code, page))
                }
            }
            Self::Thread {
                board_code,
                thread_no,
                ..
            } => Some(format!("/{}/thread/{}", board_code, thread_no)),
            Self::Catalog { board_code, .. } => Some(format!("/{}/catalog", board_code)),
            Self::Archive {
                board_code: Some(b),
            } => Some(format!("/{}/archive", b)),
            Self::Archive { board_code: None } => Some("archive".to_string()),
            Self::Custom { url, .. } => Some(url.clone()),
        }
    }

    fn default_title(&self) -> String {
        match self {
            Self::Board { board_code, .. } => format!("/{}/ - Board", board_code),
            Self::Thread {
                board_code,
                thread_no,
                title,
                ..
            } => {
                if title.trim().is_empty() {
                    format!("/{}/ - #{}", board_code, thread_no)
                } else {
                    format!("/{}/ - {} (#{})", board_code, title, thread_no)
                }
            }
            Self::Catalog { board_code, .. } => format!("/{}/ - Catalog", board_code),
            Self::Archive {
                board_code: Some(b),
            } => format!("/{}/ - Archive", b),
            Self::Archive { board_code: None } => "Local Archive".to_string(),
            Self::Custom { url, title } => {
                if title.trim().is_empty() {
                    url.clone()
                } else {
                    title.clone()
                }
            }
        }
    }

    fn default_icon(&self) -> &'static str {
        match self {
            Self::Board { .. } => "📌",
            Self::Thread { .. } => "💬",
            Self::Catalog { .. } => "📋",
            Self::Archive { .. } => "💾",
            Self::Custom { .. } => "🌐",
        }
    }

    fn display_type(&self) -> &'static str {
        match self {
            Self::Board { .. } => "Board",
            Self::Thread { .. } => "Thread",
            Self::Catalog { .. } => "Catalog",
            Self::Archive { .. } => "Archive",
            Self::Custom { .. } => "Custom",
        }
    }
}

pub type TabKind = ShellTabKind<ChanRoute>;
pub type TabNode = bough_core::TabNode<ChanRoute>;
pub type FlatTabItem = bough_core::FlatTabItem<ChanRoute>;
pub type TabSubtree = bough_core::TabSubtree<ChanRoute>;
pub type ClosedTabEntry = bough_core::ClosedTabEntry<ChanRoute>;
pub type WindowTreeSnapshot = bough_core::WindowTreeSnapshot<ChanRoute>;
pub type ClosedWindowEntry = bough_core::ClosedWindowEntry<ChanRoute>;
pub type TabTree = bough_core::TabTree<ChanRoute>;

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

/// Convenience constructors on [`TabKind`] (`ShellTabKind<ChanRoute>`).
pub trait ChanTabKindExt {
    fn board(board_code: impl Into<String>, site: impl Into<String>) -> Self;
    fn board_page(board_code: impl Into<String>, page: u32, site: impl Into<String>) -> Self;
    fn thread(
        board_code: impl Into<String>,
        thread_no: u64,
        title: impl Into<String>,
        site: impl Into<String>,
    ) -> Self;
    fn catalog(board_code: impl Into<String>, site: impl Into<String>) -> Self;
    fn archive(board_code: Option<String>) -> Self;
    fn custom(url: impl Into<String>, title: impl Into<String>) -> Self;
}

impl ChanTabKindExt for TabKind {
    fn board(board_code: impl Into<String>, site: impl Into<String>) -> Self {
        Self::View(ChanRoute::Board {
            board_code: board_code.into(),
            page: 1,
            site: site.into(),
        })
    }

    fn board_page(board_code: impl Into<String>, page: u32, site: impl Into<String>) -> Self {
        Self::View(ChanRoute::Board {
            board_code: board_code.into(),
            page,
            site: site.into(),
        })
    }

    fn thread(
        board_code: impl Into<String>,
        thread_no: u64,
        title: impl Into<String>,
        site: impl Into<String>,
    ) -> Self {
        Self::View(ChanRoute::Thread {
            board_code: board_code.into(),
            thread_no,
            title: title.into(),
            site: site.into(),
        })
    }

    fn catalog(board_code: impl Into<String>, site: impl Into<String>) -> Self {
        Self::View(ChanRoute::Catalog {
            board_code: board_code.into(),
            site: site.into(),
        })
    }

    fn archive(board_code: Option<String>) -> Self {
        Self::View(ChanRoute::Archive { board_code })
    }

    fn custom(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self::View(ChanRoute::Custom {
            url: url.into(),
            title: title.into(),
        })
    }
}

/// Imageboard badge helpers projecting unread counts, `(You)` replies, and `404` status onto [`TabBadge`].
pub trait ChanTabNodeExt {
    fn unread_count(&self) -> usize;
    fn set_unread_count(&mut self, count: usize);
    fn unread_you_count(&self) -> usize;
    fn set_unread_you_count(&mut self, count: usize);
    fn is_dead(&self) -> bool;
    fn set_dead(&mut self, dead: bool);
}

impl ChanTabNodeExt for TabNode {
    fn unread_count(&self) -> usize {
        self.badge.primary_count
    }

    fn set_unread_count(&mut self, count: usize) {
        self.badge.primary_count = count;
        if count == 0 {
            self.badge.highlight_count = 0;
            self.badge.highlight_label = None;
        }
    }

    fn unread_you_count(&self) -> usize {
        self.badge.highlight_count
    }

    fn set_unread_you_count(&mut self, count: usize) {
        self.badge.highlight_count = count;
        self.badge.highlight_label = (count > 0).then(|| "(You)".to_string());
    }

    fn is_dead(&self) -> bool {
        self.badge.alert_label.as_deref() == Some("404")
    }

    fn set_dead(&mut self, dead: bool) {
        self.badge.alert_label = dead.then(|| "404".to_string());
    }
}

/// Imageboard badge helpers on flattened sidebar items.
pub trait ChanFlatTabItemExt {
    fn unread_count(&self) -> usize;
    fn unread_you_count(&self) -> usize;
    fn total_unread_count(&self) -> usize;
    fn total_unread_you_count(&self) -> usize;
    fn is_dead(&self) -> bool;
}

impl ChanFlatTabItemExt for FlatTabItem {
    fn unread_count(&self) -> usize {
        self.badge.primary_count
    }

    fn unread_you_count(&self) -> usize {
        self.badge.highlight_count
    }

    fn total_unread_count(&self) -> usize {
        self.total_primary_count
    }

    fn total_unread_you_count(&self) -> usize {
        self.total_highlight_count
    }

    fn is_dead(&self) -> bool {
        self.badge.alert_label.as_deref() == Some("404")
    }
}

/// `rschan`-specific session persistence, badge projection, and route deduplication helpers on [`TabTree`].
pub trait ChanTabTreeExt {
    fn new_with_defaults() -> Self;
    fn default_session_file_path() -> PathBuf;
    fn session_file_path() -> PathBuf;
    fn save_session(&self) -> std::io::Result<()>;
    fn load_or_default() -> Self;
    fn sync_tab_badges(
        &mut self,
        tab_id: TabId,
        unread_count: usize,
        unread_you_count: usize,
        is_dead: bool,
    );
    fn total_unread_count(&self, id: TabId) -> usize;
    fn total_unread_you_count(&self, id: TabId) -> usize;
    fn collect_child_threads(&self, container_id: TabId) -> Vec<ChildThreadInfo>;
    fn find_thread_tab(&self, board_code: &str, thread_no: u64) -> Option<TabId>;
    fn find_thread_tab_with_privacy(
        &self,
        board_code: &str,
        thread_no: u64,
        is_private: bool,
    ) -> Option<TabId>;
    fn find_board_tab(&self, board_code: &str) -> Option<TabId>;
    fn find_board_tab_with_privacy(&self, board_code: &str, is_private: bool) -> Option<TabId>;
    fn find_catalog_tab(&self, board_code: &str) -> Option<TabId>;
    fn find_catalog_tab_with_privacy(&self, board_code: &str, is_private: bool) -> Option<TabId>;
    fn find_archive_tab(&self, board_code: Option<&str>) -> Option<TabId>;
    fn find_archive_tab_with_privacy(
        &self,
        board_code: Option<&str>,
        is_private: bool,
    ) -> Option<TabId>;
    fn open_or_select_board(
        &mut self,
        parent_id: Option<TabId>,
        board_code: &str,
        site: &str,
    ) -> (TabId, bool);
    fn open_or_select_catalog(
        &mut self,
        parent_id: Option<TabId>,
        board_code: &str,
        site: &str,
    ) -> (TabId, bool);
    fn open_or_select_archive(
        &mut self,
        parent_id: Option<TabId>,
        board_code: Option<&str>,
    ) -> (TabId, bool);
    fn open_or_select_thread(
        &mut self,
        parent_id: Option<TabId>,
        board_code: &str,
        thread_no: u64,
        title: String,
        site: &str,
        focus: bool,
    ) -> (TabId, bool);
}

impl ChanTabTreeExt for TabTree {
    fn new_with_defaults() -> Self {
        let mut tree = Self::new();

        let main_group = tree.add_container(None, "Technology Group".to_string());
        tree.add_tab(
            Some(main_group),
            "/g/ - Technology".to_string(),
            TabKind::board("g", "4chan.org"),
        );
        tree.add_tab(
            Some(main_group),
            "/g/ - Catalog".to_string(),
            TabKind::catalog("g", "4chan.org"),
        );

        let empty_container = tree.add_container(None, "Empty Container".to_string());

        let v_tab = tree.add_tab(
            None,
            "/v/ - Video Games".to_string(),
            TabKind::board("v", "4chan.org"),
        );
        let _ = v_tab;

        tree.select_tab(empty_container);
        tree
    }

    fn default_session_file_path() -> PathBuf {
        if let Ok(custom) = std::env::var("RSCHAN_SESSION_PATH")
            && !custom.trim().is_empty()
        {
            return PathBuf::from(custom);
        }
        if crate::model::settings::is_test_env()
            && std::env::var("RSCHAN_ALLOW_REAL_CONFIG_IN_TEST").is_err()
        {
            return crate::model::settings::test_process_temp_dir().join("tab_tree_session.json");
        }
        if let Some(data_dir) = dirs::data_local_dir() {
            data_dir.join("rschan").join("tab_tree_session.json")
        } else if let Some(home) = dirs::home_dir() {
            home.join(".local")
                .join("share")
                .join("rschan")
                .join("tab_tree_session.json")
        } else {
            PathBuf::from("tab_tree_session.json")
        }
    }

    fn session_file_path() -> PathBuf {
        Self::default_session_file_path()
    }

    fn save_session(&self) -> std::io::Result<()> {
        let path = self
            .session_path
            .clone()
            .unwrap_or_else(Self::session_file_path);
        self.save_session_to(&path)
    }

    fn load_or_default() -> Self {
        let path = Self::session_file_path();
        Self::load_session_from(&path).unwrap_or_default()
    }

    fn sync_tab_badges(
        &mut self,
        tab_id: TabId,
        unread_count: usize,
        unread_you_count: usize,
        is_dead: bool,
    ) {
        if let Some(node) = self.nodes.get_mut(&tab_id) {
            let effective_dead = node.is_dead() || is_dead;
            let effective_you = if unread_count == 0 {
                0
            } else {
                unread_you_count
            };
            node.badge = TabBadge {
                primary_count: unread_count,
                highlight_count: effective_you,
                highlight_label: (effective_you > 0).then(|| "(You)".to_string()),
                alert_label: effective_dead.then(|| "404".to_string()),
            };
        }
    }

    fn total_unread_count(&self, id: TabId) -> usize {
        self.total_primary_count(id)
    }

    fn total_unread_you_count(&self, id: TabId) -> usize {
        self.total_highlight_count(id)
    }

    fn collect_child_threads(&self, container_id: TabId) -> Vec<ChildThreadInfo> {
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
                && let ShellTabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    title,
                    site,
                }) = &node.kind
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

    fn find_thread_tab(&self, board_code: &str, thread_no: u64) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            ShellTabKind::View(ChanRoute::Thread {
                board_code: b,
                thread_no: t,
                ..
            }) if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) && *t == thread_no => {
                Some(*tid)
            }
            _ => None,
        })
    }

    fn find_thread_tab_with_privacy(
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
                ShellTabKind::View(ChanRoute::Thread {
                    board_code: b,
                    thread_no: t,
                    ..
                }) if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) && *t == thread_no => {
                    Some(*tid)
                }
                _ => None,
            }
        })
    }

    fn find_board_tab(&self, board_code: &str) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            ShellTabKind::View(ChanRoute::Board { board_code: b, .. })
                if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
            {
                Some(*tid)
            }
            _ => None,
        })
    }

    fn find_board_tab_with_privacy(&self, board_code: &str, is_private: bool) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| {
            if (self.is_private_window || node.is_private) != is_private {
                return None;
            }
            match &node.kind {
                ShellTabKind::View(ChanRoute::Board { board_code: b, .. })
                    if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
                {
                    Some(*tid)
                }
                _ => None,
            }
        })
    }

    fn find_catalog_tab(&self, board_code: &str) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            ShellTabKind::View(ChanRoute::Catalog { board_code: b, .. })
                if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
            {
                Some(*tid)
            }
            _ => None,
        })
    }

    fn find_catalog_tab_with_privacy(&self, board_code: &str, is_private: bool) -> Option<TabId> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        self.nodes.iter().find_map(|(tid, node)| {
            if (self.is_private_window || node.is_private) != is_private {
                return None;
            }
            match &node.kind {
                ShellTabKind::View(ChanRoute::Catalog { board_code: b, .. })
                    if b.trim_matches('/').eq_ignore_ascii_case(&clean_board) =>
                {
                    Some(*tid)
                }
                _ => None,
            }
        })
    }

    fn find_archive_tab(&self, board_code: Option<&str>) -> Option<TabId> {
        let clean_board = board_code.map(|b| b.trim_matches('/').to_lowercase());
        self.nodes.iter().find_map(|(tid, node)| match &node.kind {
            ShellTabKind::View(ChanRoute::Archive { board_code: bc }) => {
                let node_clean = bc.as_deref().map(|b| b.trim_matches('/').to_lowercase());
                (node_clean == clean_board).then_some(*tid)
            }
            _ => None,
        })
    }

    fn find_archive_tab_with_privacy(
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
                ShellTabKind::View(ChanRoute::Archive { board_code: bc }) => {
                    let node_clean = bc.as_deref().map(|b| b.trim_matches('/').to_lowercase());
                    (node_clean == clean_board).then_some(*tid)
                }
                _ => None,
            }
        })
    }

    fn open_or_select_board(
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
            if want_private
                && let Some(node) = self.nodes.get_mut(&tab_id)
            {
                node.is_private = true;
            }
            (tab_id, false)
        }
    }

    fn open_or_select_catalog(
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
                TabKind::catalog(clean_board, site.to_string()),
            );
            if want_private
                && let Some(node) = self.nodes.get_mut(&tab_id)
            {
                node.is_private = true;
            }
            (tab_id, false)
        }
    }

    fn open_or_select_archive(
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
            let tab_id =
                self.open_or_replace_blank(parent_id, title, TabKind::archive(clean_board));
            if want_private
                && let Some(node) = self.nodes.get_mut(&tab_id)
            {
                node.is_private = true;
            }
            (tab_id, false)
        }
    }

    fn open_or_select_thread(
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
            if want_private
                && let Some(node) = self.nodes.get_mut(&tab_id)
            {
                node.is_private = true;
            }
            (tab_id, false)
        }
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
            TabKind::catalog("g", "4chan.org"),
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

        tree.remove_tab(c1);

        assert_eq!(tree.nodes.len(), 1);
        assert!(!tree.nodes.contains_key(&c1));
        assert!(!tree.nodes.contains_key(&child1));
        assert!(tree.nodes.contains_key(&c2));
        assert_eq!(tree.root_tabs, vec![c2]);

        let k1 = tree.add_tab(Some(c2), "K1".to_string(), TabKind::Blank);
        let k2 = tree.add_tab(Some(c2), "K2".to_string(), TabKind::Blank);
        let k3 = tree.add_tab(Some(c2), "K3".to_string(), TabKind::Blank);
        tree.select_tab(k1);
        tree.remove_tab(k1);
        assert_eq!(tree.active_tab_id, Some(k2));
        tree.remove_tab(k2);
        assert_eq!(tree.active_tab_id, Some(k3));
        tree.remove_tab(k3);
        assert_eq!(tree.active_tab_id, Some(c2));
    }

    #[test]
    fn test_new_with_defaults_includes_empty_container() {
        let tree = TabTree::new_with_defaults();
        assert!(!tree.root_tabs.is_empty());

        let has_empty_container = tree
            .nodes
            .values()
            .any(|n| n.is_container() && n.is_empty_container());
        assert!(has_empty_container);
        assert!(tree.get_active_tab().is_some());
    }

    #[test]
    fn test_collect_child_threads_recursively() {
        let mut tree = TabTree::new();
        let root_container = tree.add_container(None, "Main Group".to_string());
        let board_tab = tree.add_tab(
            Some(root_container),
            "/g/".to_string(),
            TabKind::board("g", "4chan.org"),
        );
        let thread1 = tree.add_tab(
            Some(root_container),
            "Thread 1".to_string(),
            TabKind::thread("g", 110001, "T1", "4chan.org"),
        );

        let sub_container = tree.add_container(Some(root_container), "Sub Group".to_string());
        let thread2 = tree.add_tab(
            Some(sub_container),
            "Thread 2".to_string(),
            TabKind::thread("g", 110002, "T2", "4chan.org"),
        );

        let child_threads = tree.collect_child_threads(root_container);
        assert_eq!(child_threads.len(), 2);
        assert_eq!(child_threads[0].thread_no, 110001);
        assert_eq!(child_threads[0].tab_id, thread1);
        assert_eq!(child_threads[1].thread_no, 110002);
        assert_eq!(child_threads[1].tab_id, thread2);

        let sub_threads = tree.collect_child_threads(sub_container);
        assert_eq!(sub_threads.len(), 1);
        assert_eq!(sub_threads[0].thread_no, 110002);

        let board_child_threads = tree.collect_child_threads(board_tab);
        assert!(board_child_threads.is_empty());
    }

    #[test]
    fn test_tab_tree_session_save_and_reload() {
        let mut tree = TabTree::new();
        let c1 = tree.add_container(None, "Group A".to_string());
        let t1 = tree.add_tab(
            Some(c1),
            "Tab 1".to_string(),
            TabKind::board("g", "4chan.org"),
        );
        let t2 = tree.add_tab(
            Some(c1),
            "Tab 2".to_string(),
            TabKind::thread("g", 110111460, "VCG", "4chan.org"),
        );
        let c2 = tree.add_container(None, "Empty Group".to_string());
        tree.select_tab(t2);

        let temp_dir = crate::model::settings::TestSandbox::new("session");
        let temp_file = temp_dir.join("session.json");

        assert!(tree.save_session_to(&temp_file).is_ok());
        assert!(temp_file.exists());

        let restored = TabTree::load_session_from(&temp_file).expect("Should load valid session");
        assert_eq!(restored.active_tab_id, Some(t2));
        assert_eq!(restored.root_tabs, vec![c1, c2]);
        assert_eq!(restored.nodes.len(), 4);
        assert_eq!(restored.get_node(c1).unwrap().children, vec![t1, t2]);
        assert_eq!(restored.get_node(t2).unwrap().title, "Tab 2");
    }

    #[test]
    fn test_session_file_path_env_var() {
        let test_custom_session = "/tmp/test_custom_session_rschan.json";
        unsafe {
            std::env::set_var("RSCHAN_SESSION_PATH", test_custom_session);
        }
        assert_eq!(
            TabTree::session_file_path(),
            PathBuf::from(test_custom_session)
        );
        unsafe {
            std::env::remove_var("RSCHAN_SESSION_PATH");
        }
    }

    #[test]
    fn test_tab_deduplication_find_helpers_and_badges() {
        let mut tree = TabTree::new();
        let b_id = tree.add_tab(None, "/g/ - Board".to_string(), TabKind::board("G", "4chan"));
        let c_id = tree.add_tab(
            None,
            "/g/ - Catalog".to_string(),
            TabKind::catalog("/g/", "4chan"),
        );
        let t_id = tree.add_tab(
            Some(b_id),
            "/g/ - #12345".to_string(),
            TabKind::thread("g", 12345, "Title", "4chan"),
        );
        let a_all_id = tree.add_tab(None, "Local Archive".to_string(), TabKind::archive(None));
        let a_g_id = tree.add_tab(
            None,
            "/g/ - Archive".to_string(),
            TabKind::archive(Some("g".to_string())),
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

        assert_eq!(
            tree.open_or_select_board(None, "/G/", "4chan"),
            (b_id, true)
        );
        assert_eq!(
            tree.open_or_select_catalog(None, "g", "4chan"),
            (c_id, true)
        );
        assert_eq!(
            tree.open_or_select_archive(None, Some("g")),
            (a_g_id, true)
        );
        assert_eq!(
            tree.open_or_select_thread(Some(b_id), "g", 12345, "Title".to_string(), "4chan", true),
            (t_id, true)
        );

        tree.sync_tab_badges(t_id, 5, 2, true);
        let node = tree.get_node(t_id).unwrap();
        assert_eq!(node.unread_count(), 5);
        assert_eq!(node.unread_you_count(), 2);
        assert!(node.is_dead());
        tree.sync_tab_badges(t_id, 0, 2, false);
        assert_eq!(tree.get_node(t_id).unwrap().unread_you_count(), 0);
        assert!(tree.get_node(t_id).unwrap().is_dead());

        let (_, removed_ids) = tree.remove_tab_with_removed_ids(b_id).unwrap();
        assert!(removed_ids.contains(&b_id));
        assert!(removed_ids.contains(&t_id));
    }

    #[test]
    fn test_chan_route_history_and_blank_replacement() {
        let mut tree = TabTree::new();
        let blank_id = tree.add_tab(None, "New Tab".to_string(), TabKind::Blank);
        assert!(tree.is_replaceable_blank_tab(blank_id));

        let (board_id, was_existing) = tree.open_or_select_board(Some(blank_id), "g", "4chan");
        assert!(!was_existing);
        assert_eq!(board_id, blank_id);
        assert!(tree.can_go_back(board_id));
        assert!(!tree.can_go_forward(board_id));

        // Navigate in-place to page 2 -> pushes page 1 onto back_stack
        tree.navigate_tab_in_place(
            board_id,
            "/g/ - Page 2".to_string(),
            TabKind::board_page("g", 2, "4chan"),
        );
        assert_eq!(
            tree.get_node(board_id).unwrap().kind.canonical_uri().as_deref(),
            Some("/g/2")
        );

        // Step back -> page 1
        let prev = tree.go_back(board_id).expect("go back to page 1");
        assert_eq!(prev.kind, TabKind::board("g", "4chan"));
        assert!(tree.can_go_back(board_id));
        assert!(tree.can_go_forward(board_id));

        // Step back again -> Blank
        let prev_blank = tree.go_back(board_id).expect("go back to Blank");
        assert_eq!(prev_blank.kind, TabKind::Blank);
        assert!(!tree.can_go_back(board_id));
        assert!(tree.can_go_forward(board_id));

        // Step forward -> page 1
        let fwd = tree.go_forward(board_id).expect("go forward to page 1");
        assert_eq!(fwd.kind, TabKind::board("g", "4chan"));
    }

    #[test]
    fn test_private_tabs_and_private_windows_sanitization() {
        let sandbox = crate::model::settings::TestSandbox::new("private_tabs_session");
        let session_file = sandbox.join("tab_tree_session.json");

        let mut tree = TabTree::new();
        tree.session_path = Some(session_file.clone());

        let reg_id = tree.add_tab(None, "/g/ - Regular".to_string(), TabKind::board("g", "4chan"));
        let priv_id = tree.add_private_tab(
            None,
            "/v/ - Private".to_string(),
            TabKind::board("v", "4chan"),
        );
        let child_of_priv = tree.add_tab(
            Some(priv_id),
            "/v/ - #123".to_string(),
            TabKind::thread("v", 123, "Sub", "4chan"),
        );
        assert!(tree.get_node(child_of_priv).unwrap().is_private);

        let priv_sub = tree.extract_subtree(priv_id).unwrap();
        tree.push_closed_tab(priv_sub);
        assert!(tree.closed_tabs.is_empty());
        assert_eq!(tree.private_closed_tabs.len(), 1);

        let mut priv_win = TabTree::new_private_window();
        priv_win.add_tab(None, "/a/ - Anime".to_string(), TabKind::board("a", "4chan"));
        let priv_snap = priv_win.to_window_snapshot(1280, 840, true);
        tree.push_closed_window(priv_snap.clone());
        assert!(tree.closed_windows.is_empty());
        assert_eq!(tree.private_closed_windows.len(), 1);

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
