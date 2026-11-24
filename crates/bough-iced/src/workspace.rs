use std::collections::HashMap;

pub use bough_runtime::{RuntimeWindowChrome as WindowChrome, RuntimeWindowId, ShellWorkspace};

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
