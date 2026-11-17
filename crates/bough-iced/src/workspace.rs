use bough_core::{TabId, TabTree};

use crate::plugin::PluginRoute;

/// Concrete [`bough_core::WindowWorkspace`] specialization keyed by `iced::window::Id`.
pub type ShellWorkspace = bough_core::WindowWorkspace<iced::window::Id, PluginRoute>;

/// Disjoint per-window ephemeral UI state stored in a sibling map alongside [`ShellWorkspace`]
/// so `&self.workspace`, `&mut self.chrome`, `&mut self.router`, `&mut self.settings`, and
/// `&mut self.media_cache` split-borrow cleanly without cloning tab trees or open-tab vectors.
#[derive(Debug, Clone, Default)]
pub struct WindowChrome {
    pub sidebar_url_input: String,
    pub is_search_open: bool,
    pub is_history_open: bool,
    pub context_menu_tab: Option<TabId>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub screen_position: Option<iced::Point>,
}

impl WindowChrome {
    pub fn for_tree(tree: &TabTree<PluginRoute>) -> Self {
        let mut chrome = Self::default();
        chrome.sync_url_from_tree(tree);
        chrome
    }

    pub fn sync_url_from_tree(&mut self, tree: &TabTree<PluginRoute>) {
        self.sidebar_url_input = tree
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri())
            .unwrap_or_default();
    }

    pub fn clear_tab_ephemeral(&mut self, tab_id: TabId) {
        if self.context_menu_tab == Some(tab_id) {
            self.context_menu_tab = None;
        }
        if self.renaming_tab == Some(tab_id) {
            self.renaming_tab = None;
            self.renaming_title.clear();
        }
    }
}
