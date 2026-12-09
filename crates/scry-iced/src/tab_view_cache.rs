use std::collections::HashSet;
use std::sync::RwLock;

use scry_core::{TabId, TabViewCache};

/// Interior-mutable [`RwLock`] wrapper around [`TabViewCache<T>`] for `scry-iced` [`crate::PluginView`]
/// implementations whose `view(&self)` needs per-tab cache lookups or lazy initialization without
/// ever holding a lock guard across child widget construction.
#[derive(Debug)]
pub struct RwLockTabViewCache<T> {
    inner: RwLock<TabViewCache<T>>,
}

impl<T> Default for RwLockTabViewCache<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> RwLockTabViewCache<T> {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(TabViewCache::new()),
        }
    }

    /// Runs `f` on a shared reference to the live entry for `tab_id` inside a short read lock,
    /// dropping the lock before returning `Some(R)` (or `None` if absent).
    pub fn with_entry<R>(&self, tab_id: TabId, f: impl FnOnce(&T) -> R) -> Option<R> {
        let guard = self.inner.read().ok()?;
        guard.get(tab_id).map(f)
    }

    /// Runs `f` on a mutable reference to the live entry for `tab_id` inside a short write lock,
    /// dropping the lock before returning `Some(R)` (or `None` if absent).
    pub fn with_entry_mut<R>(&self, tab_id: TabId, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut guard = self.inner.write().ok()?;
        guard.get_mut(tab_id).map(f)
    }

    /// Ensures a live entry exists for `tab_id` (promoting any stashed entry or invoking `init`),
    /// updates its privacy flag, and runs `f` inside a short write lock before dropping the lock.
    pub fn with_entry_or_insert_with<R>(
        &self,
        tab_id: TabId,
        is_private: bool,
        init: impl FnOnce() -> T,
        f: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let mut guard = self.inner.write().ok()?;
        let entry = guard.get_or_insert_with(tab_id, is_private, init);
        Some(f(entry))
    }

    /// Inserts `value` as the live entry for `tab_id`, clearing any stale stashed entry and
    /// updating its privacy flag.
    pub fn insert(&self, tab_id: TabId, is_private: bool, value: T) -> Option<T> {
        self.inner
            .write()
            .ok()
            .and_then(|mut guard| guard.insert(tab_id, is_private, value))
    }

    pub fn has_live(&self, tab_id: TabId) -> bool {
        self.inner
            .read()
            .ok()
            .is_some_and(|guard| guard.has_live(tab_id))
    }

    pub fn has_stashed(&self, tab_id: TabId) -> bool {
        self.inner
            .read()
            .ok()
            .is_some_and(|guard| guard.has_stashed(tab_id))
    }

    pub fn is_private(&self, tab_id: TabId) -> bool {
        self.inner
            .read()
            .ok()
            .is_some_and(|guard| guard.is_private(tab_id))
    }

    pub fn live_len(&self) -> usize {
        self.inner.read().ok().map_or(0, |guard| guard.live_len())
    }

    pub fn stashed_len(&self) -> usize {
        self.inner
            .read()
            .ok()
            .map_or(0, |guard| guard.stashed_len())
    }

    /// Moves `tab_id` from `live` into `stashed` while recording its privacy flag.
    pub fn stash(&self, tab_id: TabId, is_private: bool) -> bool {
        self.inner
            .write()
            .ok()
            .is_some_and(|mut guard| guard.stash(tab_id, is_private))
    }

    /// Restores `tab_id` from `stashed` back into `live` (or updates privacy on an existing `live`
    /// entry), returning `true` if `tab_id` is now live.
    pub fn restore(&self, tab_id: TabId, is_private: bool) -> bool {
        self.inner
            .write()
            .ok()
            .is_some_and(|mut guard| guard.restore(tab_id, is_private).is_some())
    }

    /// Permanently removes `tab_id` from `live`, `stashed`, and private-tab tracking.
    pub fn remove(&self, tab_id: TabId) -> Option<T> {
        self.inner
            .write()
            .ok()
            .and_then(|mut guard| guard.remove(tab_id))
    }

    /// Clears the `live` entry for `tab_id` (e.g. on in-place route change).
    pub fn reset(&self, tab_id: TabId) -> Option<T> {
        self.inner
            .write()
            .ok()
            .and_then(|mut guard| guard.reset(tab_id))
    }

    /// Retains in `stashed` only tab IDs present in `keep_ids` and cleans up `private_tabs`
    /// for evicted entries.
    pub fn prune_closed(&self, keep_ids: &HashSet<TabId>) {
        if let Ok(mut guard) = self.inner.write() {
            guard.prune_closed(keep_ids);
        }
    }

    /// Purges all `PrivateTab` entries from both `live` and `stashed` while keeping public entries.
    pub fn purge_all_private(&self) -> Vec<(TabId, T)> {
        self.inner
            .write()
            .ok()
            .map(|mut guard| guard.purge_all_private())
            .unwrap_or_default()
    }

    /// Retains only `live` entries satisfying `predicate` and cleans up orphaned privacy flags.
    pub fn retain_live(&self, predicate: impl FnMut(TabId, &mut T) -> bool) {
        if let Ok(mut guard) = self.inner.write() {
            guard.retain_live(predicate);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.write() {
            guard.clear();
        }
    }
}

impl<T: Clone> RwLockTabViewCache<T> {
    /// Clones and returns the live entry for `tab_id` inside a short read lock, if present.
    pub fn get_cloned(&self, tab_id: TabId) -> Option<T> {
        self.inner
            .read()
            .ok()
            .and_then(|guard| guard.get(tab_id).cloned())
    }

    /// Returns a cloned handle to `tab_id`'s live entry (for example `Arc<RwLock<MeasuredLayoutCache>>`),
    /// using a fast read-lock path when already live with matching privacy and falling back to a short
    /// write lock that promotes any stashed entry or initializes via `f`. Always drops all locks before
    /// returning so `PluginView::view(&self)` never holds locks across widget construction.
    pub fn get_cloned_or_insert_with(&self, tab_id: TabId, is_private: bool, f: impl FnOnce() -> T) -> T {
        if let Ok(guard) = self.inner.read()
            && guard.is_private(tab_id) == is_private
            && let Some(val) = guard.get(tab_id)
        {
            return val.clone();
        }
        if let Ok(mut guard) = self.inner.write() {
            return guard.get_or_insert_with(tab_id, is_private, f).clone();
        }
        f()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::MeasuredLayoutCache;

    #[test]
    fn test_rwlock_tab_view_cache_get_cloned_or_insert_with_and_short_lock_scope() {
        let cache = RwLockTabViewCache::<Arc<RwLock<MeasuredLayoutCache>>>::new();
        assert_eq!(cache.live_len(), 0);
        assert!(cache.get_cloned(1).is_none());

        let mut init_calls = 0usize;
        let handle_a = cache.get_cloned_or_insert_with(1, false, || {
            init_calls += 1;
            Arc::new(RwLock::new(MeasuredLayoutCache::default()))
        });
        assert_eq!(init_calls, 1);
        assert!(cache.has_live(1));
        assert!(!cache.is_private(1));

        // Second lookup hits read-lock fast path and returns the same Arc without re-initializing
        let handle_b = cache.get_cloned_or_insert_with(1, false, || {
            init_calls += 1;
            Arc::new(RwLock::new(MeasuredLayoutCache::default()))
        });
        assert_eq!(init_calls, 1);
        assert!(Arc::ptr_eq(&handle_a, &handle_b));

        // Holding `handle_a` must not block mutations on `cache` (lock was dropped before return)
        assert!(cache.stash(1, false));
        assert!(!cache.has_live(1));
        assert!(cache.has_stashed(1));

        // get_cloned_or_insert_with promotes the stashed Arc back to live without calling init
        let handle_c = cache.get_cloned_or_insert_with(1, false, || {
            init_calls += 1;
            Arc::new(RwLock::new(MeasuredLayoutCache::default()))
        });
        assert_eq!(init_calls, 1);
        assert!(Arc::ptr_eq(&handle_a, &handle_c));
        assert!(cache.has_live(1));
        assert!(!cache.has_stashed(1));
    }

    #[test]
    fn test_rwlock_tab_view_cache_lifecycle_stash_restore_reset_prune_and_purge_private() {
        let cache = RwLockTabViewCache::<String>::default();
        cache.insert(1, false, "pub-live".to_string());
        cache.insert(2, false, "pub-stashed".to_string());
        cache.insert(3, true, "priv-live".to_string());
        cache.insert(4, true, "priv-stashed-keep".to_string());
        cache.insert(5, true, "priv-stashed-evict".to_string());

        assert_eq!(
            cache.with_entry(1, |s| s.len()),
            Some("pub-live".len())
        );
        assert_eq!(
            cache.with_entry_mut(1, |s| {
                s.push_str("-v2");
                s.clone()
            }),
            Some("pub-live-v2".to_string())
        );

        assert!(cache.stash(2, false));
        assert!(cache.stash(4, true));
        assert!(cache.stash(5, true));

        // Prune evicts tab 5 while keeping live tabs (1, 3) and retained stashed tabs (2, 4)
        let keep: HashSet<TabId> = [2, 4].into_iter().collect();
        cache.prune_closed(&keep);
        assert!(cache.has_stashed(2));
        assert!(cache.has_stashed(4));
        assert!(cache.is_private(4));
        assert!(!cache.has_stashed(5));
        assert!(!cache.is_private(5));

        // Purge wipes both live (3) and stashed (4) private tabs while keeping public tabs (1, 2)
        let mut purged = cache.purge_all_private();
        purged.sort_by_key(|(id, _)| *id);
        assert_eq!(purged.len(), 2);
        assert_eq!(purged[0].0, 3);
        assert_eq!(purged[1].0, 4);
        assert!(!cache.has_live(3));
        assert!(!cache.has_stashed(4));
        assert!(!cache.is_private(3));
        assert!(!cache.is_private(4));

        // Restore public stashed tab 2
        assert!(cache.restore(2, false));
        assert_eq!(cache.get_cloned(2).as_deref(), Some("pub-stashed"));

        // Reset clears live entry for tab 1; remove clears tab 2 completely
        assert_eq!(cache.reset(1).as_deref(), Some("pub-live-v2"));
        assert!(!cache.has_live(1));
        assert_eq!(cache.remove(2).as_deref(), Some("pub-stashed"));
        assert_eq!(cache.live_len(), 0);
        assert_eq!(cache.stashed_len(), 0);
    }
}
