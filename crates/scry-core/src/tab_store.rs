use std::collections::{HashMap, HashSet};

use crate::tab::TabId;

/// Per-plugin tab session state container managing live tab states, closed-tab undo stashes,
/// and private-browsing tab isolation invariants.
#[derive(Debug, Clone)]
pub struct PluginTabStore<S> {
    live: HashMap<TabId, S>,
    stashed: HashMap<TabId, S>,
    private_tabs: HashSet<TabId>,
    mutated_tabs: HashSet<TabId>,
}

impl<S: PartialEq> PartialEq for PluginTabStore<S> {
    fn eq(&self, other: &Self) -> bool {
        self.live == other.live
            && self.stashed == other.stashed
            && self.private_tabs == other.private_tabs
    }
}

impl<S: Eq> Eq for PluginTabStore<S> {}

impl<S> Default for PluginTabStore<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> PluginTabStore<S> {
    pub fn new() -> Self {
        Self {
            live: HashMap::new(),
            stashed: HashMap::new(),
            private_tabs: HashSet::new(),
            mutated_tabs: HashSet::new(),
        }
    }

    /// Drains and returns the set of tab IDs whose state was mutably accessed or modified since
    /// the previous drain.
    pub fn take_mutated_tabs(&mut self) -> HashSet<TabId> {
        std::mem::take(&mut self.mutated_tabs)
    }

    fn set_privacy(&mut self, tab_id: TabId, is_private: bool) {
        if is_private {
            self.private_tabs.insert(tab_id);
        } else {
            self.private_tabs.remove(&tab_id);
        }
    }

    pub fn get(&self, tab_id: TabId) -> Option<&S> {
        self.live.get(&tab_id)
    }

    pub fn get_mut(&mut self, tab_id: TabId) -> Option<&mut S> {
        if self.live.contains_key(&tab_id) {
            self.mutated_tabs.insert(tab_id);
        }
        self.live.get_mut(&tab_id)
    }

    pub fn insert(&mut self, tab_id: TabId, state: S, is_private: bool) {
        self.stashed.remove(&tab_id);
        self.set_privacy(tab_id, is_private);
        self.mutated_tabs.insert(tab_id);
        self.live.insert(tab_id, state);
    }

    pub fn remove(&mut self, tab_id: TabId) -> Option<S> {
        self.private_tabs.remove(&tab_id);
        let stashed = self.stashed.remove(&tab_id);
        let removed = self.live.remove(&tab_id).or(stashed);
        if removed.is_some() {
            self.mutated_tabs.insert(tab_id);
        }
        removed
    }

    pub fn contains_live(&self, tab_id: TabId) -> bool {
        self.live.contains_key(&tab_id)
    }

    pub fn contains_stashed(&self, tab_id: TabId) -> bool {
        self.stashed.contains_key(&tab_id)
    }

    pub fn is_tab_private(&self, tab_id: TabId) -> bool {
        self.private_tabs.contains(&tab_id)
    }

    pub fn live_len(&self) -> usize {
        self.live.len()
    }

    pub fn stashed_len(&self) -> usize {
        self.stashed.len()
    }

    pub fn iter_live(&self) -> impl Iterator<Item = (TabId, &S)> {
        self.live.iter().map(|(&id, state)| (id, state))
    }

    pub fn iter_live_mut(&mut self) -> impl Iterator<Item = (TabId, &mut S)> {
        self.mutated_tabs.extend(self.live.keys().copied());
        self.live.iter_mut().map(|(&id, state)| (id, state))
    }

    pub fn live_ids(&self) -> Vec<TabId> {
        self.live.keys().copied().collect()
    }

    /// Moves `tab_id` from `live` into `stashed` while updating its privacy flag so closed-tab
    /// undo works (including inside an open `PrivateWindow`) until [`Self::purge_all_private`] runs.
    pub fn stash_tab(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(state) = self.live.remove(&tab_id) {
            self.stashed.insert(tab_id, state);
            self.set_privacy(tab_id, is_private);
            self.mutated_tabs.insert(tab_id);
        } else if self.stashed.contains_key(&tab_id) {
            self.set_privacy(tab_id, is_private);
        }
    }

    /// Retains in `stashed` only tab IDs present in `retained_closed_ids` and cleans up
    /// `private_tabs` for any dropped ID not present in `live`.
    pub fn prune_closed(&mut self, retained_closed_ids: &HashSet<TabId>) {
        self.stashed
            .retain(|id, _| retained_closed_ids.contains(id));
        self.private_tabs
            .retain(|id| self.live.contains_key(id) || self.stashed.contains_key(id));
    }

    /// Synchronizes live shell-level private tab IDs (including `Blank` and `Container` tabs)
    /// while preserving stashed private tab flags.
    pub fn sync_live_private_tabs(&mut self, live_private_ids: &HashSet<TabId>) {
        self.private_tabs
            .retain(|id| self.stashed.contains_key(id) || live_private_ids.contains(id));
        self.private_tabs.extend(live_private_ids.iter().copied());
    }

    /// Purges all private tab states from both `live` and `stashed`, then clears `private_tabs`.
    pub fn purge_all_private(&mut self) {
        for id in self.private_tabs.drain() {
            if self.live.remove(&id).is_some() {
                self.mutated_tabs.insert(id);
            }
            self.stashed.remove(&id);
        }
    }
}

impl<S: Default> PluginTabStore<S> {
    pub fn entry_or_default(&mut self, tab_id: TabId, is_private: bool) -> &mut S {
        self.set_privacy(tab_id, is_private);
        self.mutated_tabs.insert(tab_id);
        self.live.entry(tab_id).or_default()
    }

    /// Activates or opens `tab_id` in `live`, resetting to `S::default()` when
    /// `reset_for_route_change` is `true`, restoring from `stashed` when present and matching,
    /// or initializing with `S::default()` if absent, while updating `private_tabs`.
    pub fn activate_or_open(
        &mut self,
        tab_id: TabId,
        is_private: bool,
        reset_for_route_change: bool,
    ) -> &mut S {
        let stashed = self.stashed.remove(&tab_id);
        self.set_privacy(tab_id, is_private);
        self.mutated_tabs.insert(tab_id);
        if reset_for_route_change {
            self.live.insert(tab_id, S::default());
        } else if let Some(restored) = stashed {
            self.live.entry(tab_id).or_insert(restored);
        }
        self.live.entry(tab_id).or_default()
    }

    /// Restores `tab_id` from `stashed` back into `live` (or initializes `S::default()` if absent)
    /// and updates `private_tabs`.
    pub fn restore_tab(&mut self, tab_id: TabId, is_private: bool) -> &mut S {
        self.set_privacy(tab_id, is_private);
        self.mutated_tabs.insert(tab_id);
        if let Some(restored) = self.stashed.remove(&tab_id) {
            self.live.insert(tab_id, restored);
        }
        self.live.entry(tab_id).or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    struct MockSession {
        scroll_y: u32,
        draft: String,
    }

    #[test]
    fn test_live_insert_lookup_iteration_and_remove() {
        let mut store = PluginTabStore::<MockSession>::new();
        assert_eq!(store.live_len(), 0);
        assert_eq!(store.stashed_len(), 0);

        store.insert(
            1,
            MockSession {
                scroll_y: 120,
                draft: "hello".to_string(),
            },
            false,
        );
        store.insert(
            2,
            MockSession {
                scroll_y: 450,
                draft: "secret".to_string(),
            },
            true,
        );

        assert_eq!(store.live_len(), 2);
        assert!(store.contains_live(1));
        assert!(store.contains_live(2));
        assert!(!store.is_tab_private(1));
        assert!(store.is_tab_private(2));
        assert_eq!(store.get(1).unwrap().scroll_y, 120);

        if let Some(s) = store.get_mut(1) {
            s.scroll_y = 240;
        }
        assert_eq!(store.get(1).unwrap().scroll_y, 240);

        for (_id, state) in store.iter_live_mut() {
            state.scroll_y += 10;
        }
        assert_eq!(store.get(1).unwrap().scroll_y, 250);
        assert_eq!(store.get(2).unwrap().scroll_y, 460);

        let mut ids = store.live_ids();
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(store.iter_live().count(), 2);

        let removed = store.remove(2).expect("remove tab 2");
        assert_eq!(removed.draft, "secret");
        assert!(!store.contains_live(2));
        assert!(!store.is_tab_private(2));
        assert_eq!(store.live_len(), 1);
    }

    #[test]
    fn test_activate_or_open_route_change_reset_vs_same_route_preservation() {
        let mut store = PluginTabStore::<MockSession>::default();

        {
            let s = store.activate_or_open(10, false, false);
            s.scroll_y = 800;
            s.draft = "in-progress".to_string();
        }

        // Same-route activation preserves scroll & draft state
        {
            let s = store.activate_or_open(10, false, false);
            assert_eq!(s.scroll_y, 800);
            assert_eq!(s.draft, "in-progress");
        }

        // In-place route change resets session to Default while updating privacy if needed
        {
            let s = store.activate_or_open(10, true, true);
            assert_eq!(s.scroll_y, 0);
            assert!(s.draft.is_empty());
        }
        assert!(store.is_tab_private(10));

        // Stale stashed entry is cleared if tab_id is re-opened via activate_or_open
        store.stash_tab(10, true);
        assert!(store.contains_stashed(10));
        let _ = store.activate_or_open(10, false, false);
        assert!(!store.contains_stashed(10));
        assert!(store.contains_live(10));
        assert!(!store.is_tab_private(10));
    }

    #[test]
    fn test_stash_and_restore_preserves_state_including_private_tabs() {
        let mut store = PluginTabStore::<MockSession>::new();
        {
            let pub_s = store.entry_or_default(1, false);
            pub_s.scroll_y = 320;
            pub_s.draft = "pub-note".to_string();
        }
        {
            let priv_s = store.entry_or_default(2, true);
            priv_s.scroll_y = 640;
            priv_s.draft = "priv-note".to_string();
        }

        store.stash_tab(1, false);
        store.stash_tab(2, true);
        assert_eq!(store.live_len(), 0);
        assert_eq!(store.stashed_len(), 2);
        assert!(store.contains_stashed(1));
        assert!(store.contains_stashed(2));
        assert!(!store.is_tab_private(1));
        assert!(store.is_tab_private(2));

        // Restoring private tab inside an open PrivateWindow recovers its full state
        let restored_priv = store.restore_tab(2, true);
        assert_eq!(restored_priv.scroll_y, 640);
        assert_eq!(restored_priv.draft, "priv-note");
        assert!(store.contains_live(2));
        assert!(!store.contains_stashed(2));
        assert!(store.is_tab_private(2));

        // Restoring an uncached tab ID initializes S::default() cleanly
        let fresh = store.restore_tab(99, false);
        assert_eq!(*fresh, MockSession::default());
        assert!(store.contains_live(99));
    }

    #[test]
    fn test_prune_closed_drops_evicted_stashes_and_cleans_privacy_set() {
        let mut store = PluginTabStore::<MockSession>::new();
        store.insert(1, MockSession { scroll_y: 10, draft: String::new() }, true);
        store.insert(2, MockSession { scroll_y: 20, draft: String::new() }, true);
        store.insert(3, MockSession { scroll_y: 30, draft: String::new() }, false);
        store.insert(4, MockSession { scroll_y: 40, draft: String::new() }, true);

        // Keep 1 live (private); stash 2 (private), 3 (public), and 4 (private)
        store.stash_tab(2, true);
        store.stash_tab(3, false);
        store.stash_tab(4, true);

        let retained: HashSet<TabId> = [2, 3].into_iter().collect();
        store.prune_closed(&retained);

        // Tab 4 was evicted from closed-tab history -> removed from stashed & private_tabs
        assert!(store.contains_live(1));
        assert!(store.is_tab_private(1));
        assert!(store.contains_stashed(2));
        assert!(store.is_tab_private(2));
        assert!(store.contains_stashed(3));
        assert!(!store.is_tab_private(3));
        assert!(!store.contains_stashed(4));
        assert!(!store.is_tab_private(4));
    }

    #[test]
    fn test_purge_all_private_wipes_live_and_stashed_private_while_keeping_public() {
        let mut store = PluginTabStore::<MockSession>::new();
        store.insert(
            1,
            MockSession {
                scroll_y: 111,
                draft: "public-live".to_string(),
            },
            false,
        );
        store.insert(
            2,
            MockSession {
                scroll_y: 222,
                draft: "public-stashed".to_string(),
            },
            false,
        );
        store.insert(
            3,
            MockSession {
                scroll_y: 333,
                draft: "private-live".to_string(),
            },
            true,
        );
        store.insert(
            4,
            MockSession {
                scroll_y: 444,
                draft: "private-stashed".to_string(),
            },
            true,
        );

        store.stash_tab(2, false);
        store.stash_tab(4, true);

        store.purge_all_private();

        // Both live and stashed private tabs are completely wiped
        assert!(!store.contains_live(3));
        assert!(!store.contains_stashed(3));
        assert!(!store.is_tab_private(3));
        assert!(!store.contains_live(4));
        assert!(!store.contains_stashed(4));
        assert!(!store.is_tab_private(4));

        // Both live and stashed non-private tabs survive intact
        assert_eq!(store.live_len(), 1);
        assert_eq!(store.stashed_len(), 1);
        assert_eq!(store.get(1).unwrap().draft, "public-live");
        let restored_pub = store.restore_tab(2, false);
        assert_eq!(restored_pub.draft, "public-stashed");
    }
}
