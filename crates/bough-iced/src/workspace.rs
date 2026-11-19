use std::collections::HashMap;

use bough_core::{TabId, TabTree};

use crate::plugin::PluginRoute;

pub use bough_runtime::{RuntimeWindowId, ShellWorkspace};

/// Bijective mapping between toolkit-free [`RuntimeWindowId`]s inside [`ShellWorkspace`] and
/// native [`iced::window::Id`] handles inside [`crate::shell::BrowserShell`].
#[derive(Debug, Clone, Default)]
pub(crate) struct WindowIdBijection {
    runtime_to_iced: HashMap<RuntimeWindowId, iced::window::Id>,
    iced_to_runtime: HashMap<iced::window::Id, RuntimeWindowId>,
    ordered_iced_ids: Vec<iced::window::Id>,
}

impl WindowIdBijection {
    pub fn sync_from_workspace(&mut self, workspace: &ShellWorkspace) {
        let rids = workspace.window_ids();
        self.runtime_to_iced.retain(|rid, iid| {
            let keep = rids.contains(rid);
            if !keep {
                self.iced_to_runtime.remove(iid);
            }
            keep
        });
        self.ordered_iced_ids.clear();
        self.ordered_iced_ids.reserve(rids.len());
        for &rid in rids {
            let iid = if let Some(&existing) = self.runtime_to_iced.get(&rid) {
                existing
            } else {
                let fresh = iced::window::Id::unique();
                self.runtime_to_iced.insert(rid, fresh);
                self.iced_to_runtime.insert(fresh, rid);
                fresh
            };
            self.ordered_iced_ids.push(iid);
        }
    }

    pub fn bind_os_window(
        &mut self,
        rid: RuntimeWindowId,
        new_iced_id: iced::window::Id,
    ) -> Option<iced::window::Id> {
        let prev = self.runtime_to_iced.insert(rid, new_iced_id);
        if let Some(old_iid) = prev
            && old_iid != new_iced_id
        {
            self.iced_to_runtime.remove(&old_iid);
        }
        self.iced_to_runtime.insert(new_iced_id, rid);
        for slot in &mut self.ordered_iced_ids {
            if prev == Some(*slot) {
                *slot = new_iced_id;
            }
        }
        prev
    }

    pub fn to_runtime(&self, iid: iced::window::Id) -> Option<RuntimeWindowId> {
        self.iced_to_runtime.get(&iid).copied()
    }

    pub fn to_iced(&self, rid: RuntimeWindowId) -> Option<iced::window::Id> {
        self.runtime_to_iced.get(&rid).copied()
    }

    pub fn ordered_iced_ids(&self) -> &[iced::window::Id] {
        &self.ordered_iced_ids
    }
}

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
