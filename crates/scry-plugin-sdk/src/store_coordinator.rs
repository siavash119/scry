//! Non-blocking persistence coordinator (`StoreCoordinator`) and optimistic archive-mutation
//! state machine (`ArchiveMutationState`) shared across SQLite-backed `PluginCore`s.
//!
//! Keeps all SQLite reads, writes, and stats refreshes off the GUI thread via
//! `tokio::task::spawn_blocking`, while guarding against out-of-order completions with
//! monotonic generation tokens.

use scry_core::TabToast;

use crate::plugin::PluginTask;

/// Non-blocking persistence coordinator owned by a `PluginCore`.
///
/// Wraps any `Clone + Send + Sync + 'static` store handle `S` (such as [`crate::DocumentStore`]
/// or a plugin-specific SQLite store) and tracks a monotonic `stats_gen` token so stale
/// background `StoreStatsLoaded` completions never overwrite newer store statistics.
#[derive(Debug, Clone)]
pub struct StoreCoordinator<S> {
    store: S,
    stats_gen: u64,
}

impl<S> StoreCoordinator<S> {
    /// Creates a new coordinator wrapping `store`.
    pub fn new(store: S) -> Self {
        Self {
            store,
            stats_gen: 0,
        }
    }

    /// Returns a shared reference to the underlying store handle.
    pub fn store(&self) -> &S {
        &self.store
    }

    /// Replaces the underlying store handle (for example after changing a custom data directory)
    /// and invalidates any in-flight statistics refreshes from the previous store.
    pub fn replace_store(&mut self, store: S) -> u64 {
        self.store = store;
        self.invalidate_stats()
    }

    /// Advances and returns the monotonic statistics generation token.
    pub fn invalidate_stats(&mut self) -> u64 {
        self.stats_gen = self.stats_gen.wrapping_add(1);
        self.stats_gen
    }

    /// Returns the currently active statistics generation token.
    pub fn current_stats_gen(&self) -> u64 {
        self.stats_gen
    }

    /// Applies `stats` to `target` only when `stats_gen` matches the latest generation.
    /// Returns `true` if `target` was updated, or `false` if the completion was stale.
    pub fn accept_stats<T>(&self, stats_gen: u64, stats: T, target: &mut T) -> bool {
        if stats_gen == self.stats_gen {
            *target = stats;
            true
        } else {
            false
        }
    }
}

impl<S: Clone + Send + Sync + 'static> StoreCoordinator<S> {
    /// Runs a read-only closure against a clone of the store on Tokio's blocking pool and maps
    /// its result into a plugin message.
    pub fn spawn_read<T, M, F, Map>(&self, f: F, map: Map) -> PluginTask<M>
    where
        T: Default + Send + 'static,
        M: Send + 'static,
        F: FnOnce(S) -> T + Send + 'static,
        Map: FnOnce(T) -> M + Send + 'static,
    {
        let store = self.store.clone();
        PluginTask::future(async move {
            let value = tokio::task::spawn_blocking(move || f(store))
                .await
                .unwrap_or_default();
            map(value)
        })
    }

    /// Advances `stats_gen`, computes store statistics on Tokio's blocking pool, and maps
    /// `(stats_gen, stats)` into a plugin message.
    pub fn spawn_stats<Stats, M, F, Map>(&mut self, f: F, map: Map) -> PluginTask<M>
    where
        Stats: Default + Send + 'static,
        M: Send + 'static,
        F: FnOnce(S) -> Stats + Send + 'static,
        Map: FnOnce(u64, Stats) -> M + Send + 'static,
    {
        let store = self.store.clone();
        let stats_gen = self.invalidate_stats();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || f(store))
                .await
                .unwrap_or_default();
            map(stats_gen, stats)
        })
    }

    /// Advances `stats_gen`, runs a write + stats closure on Tokio's blocking pool, and maps
    /// `(stats_gen, output, stats)` into a plugin message.
    pub fn spawn_write_and_stats<Out, Stats, M, F, Map>(
        &mut self,
        f: F,
        map: Map,
    ) -> PluginTask<M>
    where
        Out: Send + 'static,
        Stats: Default + Send + 'static,
        M: Send + 'static,
        F: FnOnce(S) -> (Result<Out, String>, Stats) + Send + 'static,
        Map: FnOnce(u64, Result<Out, String>, Stats) -> M + Send + 'static,
    {
        let store = self.store.clone();
        let stats_gen = self.invalidate_stats();
        PluginTask::future(async move {
            let (result, stats) = tokio::task::spawn_blocking(move || f(store))
                .await
                .unwrap_or_else(|e| (Err(e.to_string()), Stats::default()));
            map(stats_gen, result, stats)
        })
    }
}

impl<S: Clone + Send + Sync + 'static> StoreCoordinator<Option<S>> {
    /// Returns a reference to the inner store when initialized.
    pub fn as_ref(&self) -> Option<&S> {
        self.store.as_ref()
    }

    /// If a store is initialized, advances `stats_gen`, runs `f(store)` on Tokio's blocking pool,
    /// and maps `(stats_gen, stats)` into a plugin message; otherwise returns `PluginTask::none()`.
    pub fn spawn_stats_if_some<Stats, M, F, Map>(&mut self, f: F, map: Map) -> PluginTask<M>
    where
        Stats: Default + Send + 'static,
        M: Send + 'static,
        F: FnOnce(S) -> Stats + Send + 'static,
        Map: FnOnce(u64, Stats) -> M + Send + 'static,
    {
        let Some(store) = self.store.clone() else {
            return PluginTask::none();
        };
        let stats_gen = self.invalidate_stats();
        PluginTask::future(async move {
            let stats = tokio::task::spawn_blocking(move || f(store))
                .await
                .unwrap_or_default();
            map(stats_gen, stats)
        })
    }

    /// If a store is initialized, advances `stats_gen`, runs `f(store) -> Payload` on Tokio's
    /// blocking pool, and maps `(stats_gen, Result<Payload, String>)` into a plugin message.
    pub fn spawn_with_stats_if_some<Payload, M, F, Map>(
        &mut self,
        f: F,
        map: Map,
    ) -> Option<PluginTask<M>>
    where
        Payload: Send + 'static,
        M: Send + 'static,
        F: FnOnce(S) -> Payload + Send + 'static,
        Map: FnOnce(u64, Result<Payload, String>) -> M + Send + 'static,
    {
        let store = self.store.clone()?;
        let stats_gen = self.invalidate_stats();
        Some(PluginTask::future(async move {
            let payload = tokio::task::spawn_blocking(move || f(store))
                .await
                .map_err(|e| e.to_string());
            map(stats_gen, payload)
        }))
    }
}

/// Token captured when starting an off-thread thread-persistence or archive-toggle write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveMutationToken {
    /// Generation snapshot that must still match [`ArchiveMutationState`] when the write finishes.
    pub generation: u64,
    /// Prior `is_archived` value to restore if an optimistic mutation fails to persist.
    pub rollback_archived: Option<bool>,
}

/// Outcome of reconciling an off-thread archive persistence result against a tab's live state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveReconcileOutcome {
    /// `true` when `token.generation` matched and the result was applied (or rolled back).
    pub applied: bool,
    /// Optional error toast to surface when an optimistic mutation failed and was rolled back.
    pub error_toast: Option<TabToast>,
}

/// Per-tab monotonic generation tracker for optimistic archive toggles and background saves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ArchiveMutationState {
    generation: u64,
}

impl ArchiveMutationState {
    /// Invalidates any in-flight archive writes when a tab navigates to a different route.
    pub fn on_route_changed(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Captures a non-optimistic token for background persistence (such as `ThreadFetched`).
    /// If the user toggles archive state while this write is in flight, the background completion
    /// is ignored so the user's explicit toggle always wins.
    pub fn begin_background_persist(&self) -> ArchiveMutationToken {
        ArchiveMutationToken {
            generation: self.generation,
            rollback_archived: None,
        }
    }

    /// Optimistically flips `*is_archived`, advances the generation counter, and returns
    /// `(token, new_archived, feedback_toast)`.
    pub fn begin_optimistic_toggle(
        &mut self,
        is_archived: &mut bool,
    ) -> (ArchiveMutationToken, bool, TabToast) {
        let prior = *is_archived;
        let new_archived = !prior;
        *is_archived = new_archived;
        self.generation = self.generation.wrapping_add(1);
        let toast = if new_archived {
            TabToast::success("Archived thread")
        } else {
            TabToast::info("Unarchived thread")
        };
        (
            ArchiveMutationToken {
                generation: self.generation,
                rollback_archived: Some(prior),
            },
            new_archived,
            toast,
        )
    }

    /// Optimistically marks `*is_archived = true`, advances the generation counter, and returns a
    /// rollback-capable token (used by multi-page archive actions such as `ArchiveAllPages`).
    pub fn begin_optimistic_archive(&mut self, is_archived: &mut bool) -> ArchiveMutationToken {
        let prior = *is_archived;
        *is_archived = true;
        self.generation = self.generation.wrapping_add(1);
        ArchiveMutationToken {
            generation: self.generation,
            rollback_archived: Some(prior),
        }
    }

    /// Reconciles an off-thread persistence `result` against `is_archived`.
    ///
    /// Stale completions (where `token.generation != self.generation`) are ignored cleanly.
    /// On `Err(err)`, optimistic writes roll back `*is_archived` to `prior` and return an error
    /// [`TabToast`].
    pub fn reconcile(
        &self,
        token: ArchiveMutationToken,
        result: Result<bool, String>,
        is_archived: &mut bool,
    ) -> ArchiveReconcileOutcome {
        if token.generation != self.generation {
            return ArchiveReconcileOutcome {
                applied: false,
                error_toast: None,
            };
        }
        match result {
            Ok(archived) => {
                *is_archived = archived;
                ArchiveReconcileOutcome {
                    applied: true,
                    error_toast: None,
                }
            }
            Err(err) => {
                if let Some(prior) = token.rollback_archived {
                    *is_archived = prior;
                    ArchiveReconcileOutcome {
                        applied: true,
                        error_toast: Some(TabToast::error(format!(
                            "Failed to update archive: {err}"
                        ))),
                    }
                } else {
                    ArchiveReconcileOutcome {
                        applied: true,
                        error_toast: None,
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_coordinator_rejects_stale_stats_after_replace_or_invalidate() {
        let mut coord = StoreCoordinator::new("store_a".to_string());
        let g1 = coord.invalidate_stats();
        let g2 = coord.replace_store("store_b".to_string());
        assert_ne!(g1, g2);
        assert_eq!(coord.store(), "store_b");

        let mut cached = 0usize;
        assert!(!coord.accept_stats(g1, 42, &mut cached));
        assert_eq!(cached, 0);
        assert!(coord.accept_stats(g2, 99, &mut cached));
        assert_eq!(cached, 99);
    }

    #[test]
    fn archive_mutation_state_rolls_back_on_error_and_ignores_stale_completions() {
        let mut state = ArchiveMutationState::default();
        let mut is_archived = false;

        let bg_token = state.begin_background_persist();
        let (toggle_token, new_val, toast) = state.begin_optimistic_toggle(&mut is_archived);
        assert!(new_val);
        assert!(is_archived);
        assert_eq!(toast.message, "Archived thread");

        // Stale background persist finishing after user toggle must NOT clobber is_archived.
        let stale = state.reconcile(bg_token, Ok(false), &mut is_archived);
        assert!(!stale.applied);
        assert!(is_archived);

        // Failing optimistic toggle must roll back and emit an error toast.
        let failed = state.reconcile(
            toggle_token,
            Err("disk full".to_string()),
            &mut is_archived,
        );
        assert!(failed.applied);
        assert!(!is_archived);
        assert!(
            failed
                .error_toast
                .as_ref()
                .is_some_and(|t| t.message.contains("disk full"))
        );

        // Route change invalidates any earlier in-flight toggle.
        let (t2, _, _) = state.begin_optimistic_toggle(&mut is_archived);
        state.on_route_changed();
        is_archived = false;
        let after_nav = state.reconcile(t2, Ok(true), &mut is_archived);
        assert!(!after_nav.applied);
        assert!(!is_archived);
    }

    #[tokio::test]
    async fn store_coordinator_spawn_stats_and_write_run_off_thread_with_generation() {
        let mut coord = StoreCoordinator::new(10u32);
        let task = coord.spawn_write_and_stats(
            |base| (Ok(base + 5), base * 2),
            |stats_gen, res, stats| (stats_gen, res, stats),
        );
        let msgs = task.collect_all().await;
        assert_eq!(msgs.len(), 1);
        let (g, res, stats) = &msgs[0];
        assert_eq!(*g, coord.current_stats_gen());
        assert_eq!(*res, Ok(15));
        assert_eq!(*stats, 20);
    }
}
