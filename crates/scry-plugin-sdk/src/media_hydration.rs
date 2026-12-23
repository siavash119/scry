//! Shared cached-view media hydration, rolling-cache eviction pruning, and `PrivateTab`
//! `MediaKey` isolation helpers for all plugins.
//!
//! Consolidates the per-plugin boilerplate for:
//! - Enforcing `MediaKey::Ephemeral` (RAM-only) whenever `is_private == true` so private tabs can
//!   never leak `MediaKey::Disk` paths or touch on-disk caches.
//! - Seeding resident permanent/rolling on-disk media paths into a tab session's lookup map.
//! - Pruning evicted rolling-cache or evicted private-media keys before planning downloads.
//! - Planning deduplicated missing-media URL batches on cold start and tab revisit.
//! - Batching cached-view missing-media hydration alongside stale-while-revalidate refreshes.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hash};
use std::path::PathBuf;

use scry_core::MediaKey;

use crate::media::MediaStore;
use crate::plugin::PluginTask;

/// Resolves a [`MediaKey`] with strict `PrivateTab` enforcement.
///
/// When `is_private` is `true`, always returns [`MediaKey::Ephemeral`] and never invokes
/// `disk_path`. When `is_private` is `false`, returns [`MediaKey::Disk`] using `disk_path()`.
pub fn resolve_media_key(
    is_private: bool,
    ephemeral_id: impl Into<String>,
    disk_path: impl FnOnce() -> PathBuf,
) -> MediaKey {
    if is_private {
        MediaKey::Ephemeral(ephemeral_id.into())
    } else {
        MediaKey::Disk(disk_path())
    }
}

/// Removes any entries from `map` whose [`MediaKey`] is no longer resident in `media`
/// (either evicted from disk for [`MediaKey::Disk`] or evicted from RAM for
/// [`MediaKey::Ephemeral`]).
pub fn prune_evicted_media_keys<K, S>(map: &mut HashMap<K, MediaKey, S>, media: &MediaStore)
where
    K: Eq + Hash,
    S: BuildHasher,
{
    map.retain(|_, key| media.is_key_resident(key));
}

/// Removes any [`MediaKey::Ephemeral`] entries from `map` whose bytes were evicted from RAM in
/// `media`, while leaving [`MediaKey::Disk`] entries untouched so the UI thread never performs
/// synchronous filesystem `stat()` syscalls.
pub fn prune_evicted_ephemeral_media_keys<K, S>(
    map: &mut HashMap<K, MediaKey, S>,
    media: &MediaStore,
) where
    K: Eq + Hash,
    S: BuildHasher,
{
    map.retain(|_, key| match key {
        MediaKey::Ephemeral(_) => media.has_private_bytes(key),
        MediaKey::Disk(_) => true,
    });
}

/// Collects `(key, path)` pairs for all [`MediaKey::Disk`] entries in `map` so callers can verify
/// file existence off the UI thread (e.g., inside `tokio::task::spawn_blocking`).
pub fn collect_disk_media_entries<K, S>(map: &HashMap<K, MediaKey, S>) -> Vec<(K, PathBuf)>
where
    K: Clone,
{
    map.iter()
        .filter_map(|(k, v)| match v {
            MediaKey::Disk(path) => Some((k.clone(), path.clone())),
            MediaKey::Ephemeral(_) => None,
        })
        .collect()
}

/// Filters `entries` down to those whose backing file no longer exists on disk (`!path.is_file()`).
/// Intended to be invoked off the UI thread (inside `tokio::task::spawn_blocking`).
pub fn find_missing_disk_media_entries<K>(entries: Vec<(K, PathBuf)>) -> Vec<(K, PathBuf)> {
    entries
        .into_iter()
        .filter(|(_, path)| !path.is_file())
        .collect()
}

/// Removes any [`MediaKey::Disk`] entries from `map` whose backing file no longer exists on disk,
/// while preserving [`MediaKey::Ephemeral`] keys.
pub fn prune_missing_disk_media_keys<K, S>(map: &mut HashMap<K, MediaKey, S>)
where
    K: Eq + Hash,
    S: BuildHasher,
{
    map.retain(|_, key| match key {
        MediaKey::Disk(path) => path.is_file(),
        MediaKey::Ephemeral(_) => true,
    });
}

/// Seeds already-persisted permanent or rolling-cache media files for `urls` into
/// `downloaded_media` (and records permanent hits in `archived_media_urls`).
///
/// Strictly a no-op when `is_private` is `true` so private tabs never attach on-disk paths.
pub fn seed_persisted_disk_media_urls<'a, I, FP, FR>(
    is_private: bool,
    urls: I,
    permanent_path: FP,
    rolling_path: FR,
    downloaded_media: &mut HashMap<String, MediaKey>,
    archived_media_urls: &mut HashSet<String>,
) where
    I: IntoIterator<Item = &'a str>,
    FP: Fn(&str) -> PathBuf,
    FR: Fn(&str) -> PathBuf,
{
    if is_private {
        return;
    }
    for url in urls {
        if url.is_empty() {
            continue;
        }
        let perm = permanent_path(url);
        if perm.is_file() {
            archived_media_urls.insert(url.to_string());
            // Permanent archive paths always supersede any previously seeded rolling-cache path.
            downloaded_media.insert(url.to_string(), MediaKey::Disk(perm));
        } else {
            let rolling = rolling_path(url);
            if rolling.is_file() {
                downloaded_media
                    .entry(url.to_string())
                    .or_insert_with(|| MediaKey::Disk(rolling));
            }
        }
    }
}

/// Plans a deduplicated, order-preserving list of media URLs that are missing or evicted and
/// not currently in flight.
pub fn plan_missing_media_urls<I, S>(
    urls: I,
    downloaded_media: &HashMap<String, MediaKey>,
    in_flight: Option<&HashSet<String>>,
    media: Option<&MediaStore>,
) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut seen = HashSet::new();
    let mut missing = Vec::new();
    for raw in urls {
        let url = raw.into();
        if url.is_empty() || !seen.insert(url.clone()) {
            continue;
        }
        if in_flight.is_some_and(|set| set.contains(&url)) {
            continue;
        }
        let resident = downloaded_media.get(&url).is_some_and(|key| match media {
            Some(store) => store.is_key_resident(key),
            None => match key {
                MediaKey::Disk(path) => path.is_file(),
                MediaKey::Ephemeral(_) => true,
            },
        });
        if !resident {
            missing.push(url);
        }
    }
    missing
}

/// Combines cached-view missing-media hydration with an optional stale-while-revalidate remote
/// refresh task so cold-start stale views never drop thumbnail hydration.
pub fn batch_cached_hydration_with_refresh<M>(
    hydration_task: PluginTask<M>,
    stale_refresh_task: Option<PluginTask<M>>,
) -> PluginTask<M> {
    match stale_refresh_task {
        Some(refresh) => PluginTask::batch(vec![hydration_task, refresh]),
        None => hydration_task,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::TestSandbox;

    #[test]
    fn resolve_media_key_enforces_ephemeral_for_private_tabs_without_touching_disk_path() {
        let mut called = false;
        let key = resolve_media_key(true, "priv:thumb:1", || {
            called = true;
            PathBuf::from("/should/not/be/called.png")
        });
        assert!(!called, "PrivateTab must never invoke disk_path closure");
        assert_eq!(key, MediaKey::Ephemeral("priv:thumb:1".to_string()));

        let disk_key = resolve_media_key(false, "ignored", || PathBuf::from("/tmp/a.png"));
        assert_eq!(disk_key, MediaKey::Disk(PathBuf::from("/tmp/a.png")));
    }

    #[test]
    fn seed_persisted_disk_media_urls_respects_private_mode_and_permanent_priority() {
        let sb = TestSandbox::new("media_hydration_seed");
        let perm_file = sb.path().join("perm.png");
        let roll_file = sb.path().join("roll.png");
        std::fs::write(&perm_file, b"png").expect("write perm");
        std::fs::write(&roll_file, b"png").expect("write roll");

        let mut downloaded = HashMap::new();
        let mut archived = HashSet::new();

        // Private mode: strict no-op, zero disk keys seeded.
        seed_persisted_disk_media_urls(
            true,
            ["https://example.test/a.png"],
            |_| perm_file.clone(),
            |_| roll_file.clone(),
            &mut downloaded,
            &mut archived,
        );
        assert!(downloaded.is_empty());
        assert!(archived.is_empty());

        // Non-private mode: permanent wins over rolling; rolling fills when permanent is absent.
        seed_persisted_disk_media_urls(
            false,
            ["https://example.test/a.png", "https://example.test/b.png"],
            |u| {
                if u.ends_with("a.png") {
                    perm_file.clone()
                } else {
                    sb.path().join("missing_perm.png")
                }
            },
            |_| roll_file.clone(),
            &mut downloaded,
            &mut archived,
        );
        assert_eq!(
            downloaded.get("https://example.test/a.png"),
            Some(&MediaKey::Disk(perm_file.clone()))
        );
        assert!(archived.contains("https://example.test/a.png"));
        assert_eq!(
            downloaded.get("https://example.test/b.png"),
            Some(&MediaKey::Disk(roll_file.clone()))
        );
        assert!(!archived.contains("https://example.test/b.png"));

        // Permanent archive promotion must upgrade an existing rolling-cache entry.
        seed_persisted_disk_media_urls(
            false,
            ["https://example.test/b.png"],
            |_| perm_file.clone(),
            |_| roll_file.clone(),
            &mut downloaded,
            &mut archived,
        );
        assert_eq!(
            downloaded.get("https://example.test/b.png"),
            Some(&MediaKey::Disk(perm_file))
        );
        assert!(archived.contains("https://example.test/b.png"));
    }

    #[test]
    fn batch_cached_hydration_with_refresh_combines_or_passes_through() {
        let single: PluginTask<u8> = batch_cached_hydration_with_refresh(PluginTask::none(), None);
        assert!(single.is_empty());
        let batched: PluginTask<u8> =
            batch_cached_hydration_with_refresh(PluginTask::done(1), Some(PluginTask::done(2)));
        assert!(!batched.is_empty());
    }

    #[test]
    fn plan_missing_and_prune_evicted_handles_evictions_in_flight_and_dedup() {
        let sb = TestSandbox::new("media_hydration_plan");
        let live_file = sb.path().join("live.png");
        let evicted_file = sb.path().join("evicted.png");
        std::fs::write(&live_file, b"png").expect("write live");

        let media = MediaStore::new();
        let mut downloaded = HashMap::new();
        downloaded.insert("https://a.test/live.png".to_string(), MediaKey::Disk(live_file));
        downloaded.insert(
            "https://a.test/evicted.png".to_string(),
            MediaKey::Disk(evicted_file),
        );
        let mut in_flight = HashSet::new();
        in_flight.insert("https://a.test/inflight.png".to_string());

        let planned = plan_missing_media_urls(
            [
                "",
                "https://a.test/live.png",
                "https://a.test/evicted.png",
                "https://a.test/inflight.png",
                "https://a.test/new.png",
                "https://a.test/new.png",
            ],
            &downloaded,
            Some(&in_flight),
            Some(&media),
        );
        assert_eq!(
            planned,
            vec![
                "https://a.test/evicted.png".to_string(),
                "https://a.test/new.png".to_string(),
            ]
        );

        prune_evicted_media_keys(&mut downloaded, &media);
        assert!(downloaded.contains_key("https://a.test/live.png"));
        assert!(!downloaded.contains_key("https://a.test/evicted.png"));
    }
}
