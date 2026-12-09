use std::collections::{HashMap, HashSet};

use crate::tab::TabId;

/// Per-tab transient UI cache inside a `PluginView` mirroring [`crate::PluginTabStore`]'s live,
/// stashed, reset, pruned, and `PrivateTab`-purge lifecycle invariants without GUI dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabViewCache<T> {
    live: HashMap<TabId, T>,
    stashed: HashMap<TabId, T>,
    private_tabs: HashSet<TabId>,
}

impl<T> Default for TabViewCache<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> TabViewCache<T> {
    pub fn new() -> Self {
        Self {
            live: HashMap::new(),
            stashed: HashMap::new(),
            private_tabs: HashSet::new(),
        }
    }

    fn set_privacy(&mut self, tab_id: TabId, is_private: bool) {
        if is_private {
            self.private_tabs.insert(tab_id);
        } else {
            self.private_tabs.remove(&tab_id);
        }
    }

    /// Returns a shared reference to the live cache entry for `tab_id`, if present.
    pub fn get(&self, tab_id: TabId) -> Option<&T> {
        self.live.get(&tab_id)
    }

    /// Returns a mutable reference to the live cache entry for `tab_id`, if present.
    pub fn get_mut(&mut self, tab_id: TabId) -> Option<&mut T> {
        self.live.get_mut(&tab_id)
    }

    /// Returns the live cache entry for `tab_id`, transparently promoting a previously stashed
    /// entry back into `live` if present or initializing a fresh entry via `f`, while updating
    /// the tab's privacy flag.
    pub fn get_or_insert_with<F>(&mut self, tab_id: TabId, is_private: bool, f: F) -> &mut T
    where
        F: FnOnce() -> T,
    {
        self.set_privacy(tab_id, is_private);
        let stashed = self.stashed.remove(&tab_id);
        self.live
            .entry(tab_id)
            .or_insert_with(|| stashed.unwrap_or_else(f))
    }

    /// Inserts `value` as the live cache entry for `tab_id`, clearing any stale stashed entry
    /// and updating its privacy flag.
    pub fn insert(&mut self, tab_id: TabId, is_private: bool, value: T) -> Option<T> {
        self.stashed.remove(&tab_id);
        self.set_privacy(tab_id, is_private);
        self.live.insert(tab_id, value)
    }

    pub fn has_live(&self, tab_id: TabId) -> bool {
        self.live.contains_key(&tab_id)
    }

    pub fn has_stashed(&self, tab_id: TabId) -> bool {
        self.stashed.contains_key(&tab_id)
    }

    pub fn is_private(&self, tab_id: TabId) -> bool {
        self.private_tabs.contains(&tab_id)
    }

    pub fn live_len(&self) -> usize {
        self.live.len()
    }

    pub fn stashed_len(&self) -> usize {
        self.stashed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty() && self.stashed.is_empty()
    }

    /// Moves `tab_id` from `live` into `stashed` while recording its privacy flag so closed-tab
    /// undo preserves cached view state (including inside an open `PrivateWindow`) until
    /// [`Self::purge_all_private`] or [`Self::prune_closed`] evicts it.
    pub fn stash(&mut self, tab_id: TabId, is_private: bool) -> bool {
        if let Some(entry) = self.live.remove(&tab_id) {
            self.stashed.insert(tab_id, entry);
            self.set_privacy(tab_id, is_private);
            true
        } else if self.stashed.contains_key(&tab_id) {
            self.set_privacy(tab_id, is_private);
            true
        } else {
            false
        }
    }

    /// Restores `tab_id` from `stashed` back into `live` (or returns an existing `live` entry)
    /// while updating its privacy flag. Returns `None` if `tab_id` is in neither map.
    pub fn restore(&mut self, tab_id: TabId, is_private: bool) -> Option<&mut T> {
        if let Some(entry) = self.stashed.remove(&tab_id) {
            self.set_privacy(tab_id, is_private);
            self.live.insert(tab_id, entry);
            self.live.get_mut(&tab_id)
        } else if self.live.contains_key(&tab_id) {
            self.set_privacy(tab_id, is_private);
            self.live.get_mut(&tab_id)
        } else {
            None
        }
    }

    /// Permanently removes `tab_id` from `live`, `stashed`, and private-tab tracking.
    pub fn remove(&mut self, tab_id: TabId) -> Option<T> {
        self.private_tabs.remove(&tab_id);
        let stashed = self.stashed.remove(&tab_id);
        self.live.remove(&tab_id).or(stashed)
    }

    /// Clears the `live` cache entry for `tab_id` (for example on in-place route replacement),
    /// removing its privacy tracking if no stashed entry remains.
    pub fn reset(&mut self, tab_id: TabId) -> Option<T> {
        let removed = self.live.remove(&tab_id);
        if !self.stashed.contains_key(&tab_id) {
            self.private_tabs.remove(&tab_id);
        }
        removed
    }

    /// Retains in `stashed` only tab IDs present in `keep_ids` and cleans up `private_tabs`
    /// for any evicted ID no longer present in `live` or `stashed`.
    pub fn prune_closed(&mut self, keep_ids: &HashSet<TabId>) {
        self.stashed.retain(|id, _| keep_ids.contains(id));
        self.private_tabs
            .retain(|id| self.live.contains_key(id) || self.stashed.contains_key(id));
    }

    /// Purges all `PrivateTab` entries from both `live` and `stashed`, clears `private_tabs`,
    /// and returns the removed `(TabId, T)` pairs while keeping all non-private entries intact.
    pub fn purge_all_private(&mut self) -> Vec<(TabId, T)> {
        let mut purged = Vec::new();
        for id in self.private_tabs.drain() {
            if let Some(val) = self.live.remove(&id) {
                purged.push((id, val));
            }
            if let Some(val) = self.stashed.remove(&id) {
                purged.push((id, val));
            }
        }
        purged
    }

    /// Retains only `live` entries satisfying `predicate` and cleans up `private_tabs` for
    /// any dropped ID not present in `stashed`.
    pub fn retain_live<F>(&mut self, mut predicate: F)
    where
        F: FnMut(TabId, &mut T) -> bool,
    {
        self.live.retain(|&id, val| predicate(id, val));
        self.private_tabs
            .retain(|id| self.live.contains_key(id) || self.stashed.contains_key(id));
    }

    pub fn clear(&mut self) {
        self.live.clear();
        self.stashed.clear();
        self.private_tabs.clear();
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.live.values()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.live.values_mut()
    }

    pub fn iter(&self) -> impl Iterator<Item = (TabId, &T)> {
        self.live.iter().map(|(&id, val)| (id, val))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (TabId, &mut T)> {
        self.live.iter_mut().map(|(&id, val)| (id, val))
    }
}

impl<T: Default> TabViewCache<T> {
    /// Convenience wrapper around [`Self::get_or_insert_with`] using `T::default()`.
    pub fn get_or_default(&mut self, tab_id: TabId, is_private: bool) -> &mut T {
        self.get_or_insert_with(tab_id, is_private, T::default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    struct MockViewCache {
        revision: u32,
        label: String,
    }

    #[test]
    fn test_live_insert_lookup_iteration_retain_and_remove() {
        let mut cache = TabViewCache::<MockViewCache>::new();
        assert!(cache.is_empty());
        assert_eq!(cache.live_len(), 0);
        assert_eq!(cache.stashed_len(), 0);

        cache.insert(
            1,
            false,
            MockViewCache {
                revision: 1,
                label: "pub".to_string(),
            },
        );
        cache.insert(
            2,
            true,
            MockViewCache {
                revision: 2,
                label: "priv".to_string(),
            },
        );

        assert!(!cache.is_empty());
        assert_eq!(cache.live_len(), 2);
        assert!(cache.has_live(1));
        assert!(cache.has_live(2));
        assert!(!cache.has_stashed(1));
        assert!(!cache.is_private(1));
        assert!(cache.is_private(2));
        assert_eq!(cache.get(1).unwrap().revision, 1);

        if let Some(entry) = cache.get_mut(1) {
            entry.revision = 10;
        }
        assert_eq!(cache.get(1).unwrap().revision, 10);

        for val in cache.values_mut() {
            val.revision += 1;
        }
        assert_eq!(cache.values().map(|v| v.revision).sum::<u32>(), 14);

        let mut pairs: Vec<(TabId, u32)> = cache.iter().map(|(id, v)| (id, v.revision)).collect();
        pairs.sort_unstable();
        assert_eq!(pairs, vec![(1, 11), (2, 3)]);

        for (id, val) in cache.iter_mut() {
            if id == 2 {
                val.label.push_str("-updated");
            }
        }
        assert_eq!(cache.get(2).unwrap().label, "priv-updated");

        cache.retain_live(|id, _| id == 1);
        assert!(cache.has_live(1));
        assert!(!cache.has_live(2));
        assert!(!cache.is_private(2));

        let removed = cache.remove(1).expect("remove tab 1");
        assert_eq!(removed.revision, 11);
        assert!(cache.is_empty());
    }

    #[test]
    fn test_stash_restore_and_transparent_rehydrate_on_get_or_insert() {
        let mut cache = TabViewCache::<MockViewCache>::default();
        cache.insert(
            10,
            false,
            MockViewCache {
                revision: 7,
                label: "public".to_string(),
            },
        );
        cache.insert(
            20,
            true,
            MockViewCache {
                revision: 9,
                label: "private".to_string(),
            },
        );

        assert!(cache.stash(10, false));
        assert!(cache.stash(20, true));
        assert!(!cache.stash(999, false));
        assert_eq!(cache.live_len(), 0);
        assert_eq!(cache.stashed_len(), 2);
        assert!(cache.has_stashed(10));
        assert!(cache.has_stashed(20));
        assert!(!cache.is_private(10));
        assert!(cache.is_private(20));

        // Explicit restore promotes stashed entry back into live
        let restored = cache.restore(20, true).expect("restore tab 20");
        assert_eq!(restored.revision, 9);
        assert_eq!(restored.label, "private");
        assert!(cache.has_live(20));
        assert!(!cache.has_stashed(20));
        assert!(cache.is_private(20));
        assert!(cache.restore(404, false).is_none());

        // get_or_insert_with transparently promotes stashed tab 10 without invoking fallback
        let mut called = false;
        let promoted = cache.get_or_insert_with(10, false, || {
            called = true;
            MockViewCache::default()
        });
        assert!(!called, "stashed entry must be promoted instead of calling init");
        assert_eq!(promoted.revision, 7);
        assert!(cache.has_live(10));
        assert!(!cache.has_stashed(10));
    }

    #[test]
    fn test_reset_clears_live_only_and_cleans_unreferenced_privacy() {
        let mut cache = TabViewCache::<MockViewCache>::new();
        cache.insert(
            5,
            true,
            MockViewCache {
                revision: 42,
                label: "old-route".to_string(),
            },
        );
        let old = cache.reset(5).expect("reset live tab 5");
        assert_eq!(old.revision, 42);
        assert!(!cache.has_live(5));
        assert!(!cache.is_private(5));

        let fresh = cache.get_or_default(5, true);
        assert_eq!(*fresh, MockViewCache::default());
        assert!(cache.is_private(5));
    }

    #[test]
    fn test_prune_closed_drops_evicted_stashes_and_preserves_live_and_retained_privacy() {
        let mut cache = TabViewCache::<MockViewCache>::new();
        cache.insert(1, true, MockViewCache { revision: 1, label: "priv-live".into() });
        cache.insert(2, true, MockViewCache { revision: 2, label: "priv-stashed-keep".into() });
        cache.insert(3, false, MockViewCache { revision: 3, label: "pub-stashed-keep".into() });
        cache.insert(4, true, MockViewCache { revision: 4, label: "priv-stashed-evict".into() });
        cache.insert(5, false, MockViewCache { revision: 5, label: "pub-stashed-evict".into() });

        cache.stash(2, true);
        cache.stash(3, false);
        cache.stash(4, true);
        cache.stash(5, false);

        let keep: HashSet<TabId> = [2, 3].into_iter().collect();
        cache.prune_closed(&keep);

        assert!(cache.has_live(1));
        assert!(cache.is_private(1));
        assert!(cache.has_stashed(2));
        assert!(cache.is_private(2));
        assert!(cache.has_stashed(3));
        assert!(!cache.is_private(3));
        assert!(!cache.has_stashed(4));
        assert!(!cache.is_private(4));
        assert!(!cache.has_stashed(5));
        assert!(!cache.is_private(5));
    }

    #[test]
    fn test_purge_all_private_wipes_live_and_stashed_private_while_keeping_public() {
        let mut cache = TabViewCache::<MockViewCache>::new();
        cache.insert(1, false, MockViewCache { revision: 1, label: "pub-live".into() });
        cache.insert(2, false, MockViewCache { revision: 2, label: "pub-stashed".into() });
        cache.insert(3, true, MockViewCache { revision: 3, label: "priv-live".into() });
        cache.insert(4, true, MockViewCache { revision: 4, label: "priv-stashed".into() });

        cache.stash(2, false);
        cache.stash(4, true);

        let mut purged = cache.purge_all_private();
        purged.sort_by_key(|(id, _)| *id);
        assert_eq!(purged.len(), 2);
        assert_eq!(purged[0].0, 3);
        assert_eq!(purged[1].0, 4);

        assert!(!cache.has_live(3));
        assert!(!cache.has_stashed(3));
        assert!(!cache.is_private(3));
        assert!(!cache.has_live(4));
        assert!(!cache.has_stashed(4));
        assert!(!cache.is_private(4));

        assert_eq!(cache.live_len(), 1);
        assert_eq!(cache.stashed_len(), 1);
        assert_eq!(cache.get(1).unwrap().label, "pub-live");
        assert_eq!(cache.restore(2, false).unwrap().label, "pub-stashed");
    }
}
