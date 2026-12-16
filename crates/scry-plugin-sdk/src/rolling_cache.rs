//! Shared app-wide `RollingCache` prune planner, 30-second throttle, and disk-usage inspector
//! reused across all content plugins (keeping physical `ThreadArchive` storage layouts distinct
//! per ADR 0017).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};

/// Default minimum interval in seconds between automatic `RollingCache` prune sweeps.
pub const DEFAULT_ROLLING_PRUNE_THROTTLE_SECS: i64 = 30;

/// Single eviction-eligible entry in a plugin's `RollingCache`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollingPruneItem {
    pub key: String,
    pub cached_at_unix: i64,
    pub byte_len: u64,
}

/// Pure eviction planner for `RollingCache` entries.
///
/// Returns the indices into `items` that should be evicted to satisfy:
/// 1. `max_age_days > 0`: any item with `cached_at_unix < now_unix - max_age_days * 86_400`.
/// 2. `max_size_bytes > 0`: oldest remaining items (`cached_at_unix ASC`, tie-broken by `key ASC`)
///    until total remaining `byte_len <= max_size_bytes`.
///
/// `0` means unlimited for either dimension.
pub fn plan_rolling_evictions(
    items: &[RollingPruneItem],
    max_age_days: u32,
    max_size_bytes: u64,
    now_unix: i64,
) -> Vec<usize> {
    if items.is_empty() || (max_age_days == 0 && max_size_bytes == 0) {
        return Vec::new();
    }

    let cutoff = if max_age_days > 0 {
        Some(now_unix.saturating_sub(i64::from(max_age_days).saturating_mul(86_400)))
    } else {
        None
    };

    let mut evicted = Vec::new();
    let mut survivors: Vec<(usize, &RollingPruneItem)> = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        if let Some(cut) = cutoff
            && item.cached_at_unix < cut
        {
            evicted.push(idx);
        } else {
            survivors.push((idx, item));
        }
    }

    if max_size_bytes > 0 {
        let mut total_bytes: u64 = survivors
            .iter()
            .fold(0u64, |acc, (_, item)| acc.saturating_add(item.byte_len));
        if total_bytes > max_size_bytes {
            survivors.sort_by(|(_, a), (_, b)| {
                a.cached_at_unix
                    .cmp(&b.cached_at_unix)
                    .then_with(|| a.key.cmp(&b.key))
            });
            for (idx, item) in survivors {
                if total_bytes <= max_size_bytes {
                    break;
                }
                evicted.push(idx);
                total_bytes = total_bytes.saturating_sub(item.byte_len);
            }
        }
    }

    evicted
}

/// Lock-free atomic throttle preventing redundant `RollingCache` prune sweeps during bursts.
#[derive(Debug, Default)]
pub struct RollingPruneThrottle {
    last_prune_unix: AtomicI64,
}

impl RollingPruneThrottle {
    pub const fn new() -> Self {
        Self {
            last_prune_unix: AtomicI64::new(0),
        }
    }

    /// Returns `true` and records `now_unix` if at least `min_interval_secs` have elapsed since
    /// the last prune sweep.
    pub fn should_run(&self, now_unix: i64, min_interval_secs: i64) -> bool {
        let prev = self.last_prune_unix.load(Ordering::Relaxed);
        if prev != 0 && now_unix.saturating_sub(prev) < min_interval_secs {
            return false;
        }
        self.last_prune_unix
            .compare_exchange(prev, now_unix, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
    }

    pub fn should_run_default(&self, now_unix: i64) -> bool {
        self.should_run(now_unix, DEFAULT_ROLLING_PRUNE_THROTTLE_SECS)
    }

    pub fn reset(&self) {
        self.last_prune_unix.store(0, Ordering::Release);
    }
}

/// Live disk usage breakdown across the shared app-wide `RollingCache` directory
/// (`<rolling_cache_root>/<plugin_id>/`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppRollingCacheStats {
    pub by_plugin: BTreeMap<String, u64>,
    pub other_bytes: u64,
}

impl AppRollingCacheStats {
    /// Returns the cached byte count for a specific plugin ID, or `0` if absent.
    pub fn plugin_bytes(&self, plugin_id: &str) -> u64 {
        self.by_plugin.get(plugin_id).copied().unwrap_or(0)
    }

    pub fn total_bytes(&self) -> u64 {
        self.by_plugin
            .values()
            .fold(self.other_bytes, |acc, &bytes| acc.saturating_add(bytes))
    }

    pub fn summary_line(&self, max_size_mib: u32) -> String {
        let total = format_bytes_human(self.total_bytes());
        let budget = if max_size_mib == 0 {
            "Unlimited".to_string()
        } else {
            format!("{max_size_mib} MiB")
        };
        let mut parts: Vec<String> = self
            .by_plugin
            .iter()
            .map(|(plugin_id, &bytes)| {
                format!(
                    "{}: {}",
                    format_plugin_display_name(plugin_id),
                    format_bytes_human(bytes)
                )
            })
            .collect();
        if self.other_bytes > 0 {
            parts.push(format!("Other: {}", format_bytes_human(self.other_bytes)));
        }
        if parts.is_empty() {
            format!("Total: {total} / {budget}")
        } else {
            format!("Total: {total} / {budget} ({})", parts.join(" · "))
        }
    }
}

fn format_plugin_display_name(plugin_id: &str) -> String {
    match plugin_id {
        "chan" => "Chan".to_string(),
        "x" => "X".to_string(),
        "reddit" => "Reddit".to_string(),
        "rss" => "RSS".to_string(),
        "hn" => "HN".to_string(),
        other => {
            let words: Vec<String> = other
                .split(['_', '-'])
                .filter(|part| !part.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => {
                            let mut titled = first.to_uppercase().to_string();
                            titled.push_str(chars.as_str());
                            titled
                        }
                        None => String::new(),
                    }
                })
                .collect();
            if words.is_empty() {
                other.to_string()
            } else {
                words.join(" ")
            }
        }
    }
}

/// Recursively sums file sizes under `root`, returning `0` when missing or unreadable.
pub fn dir_size_bytes(root: &Path) -> u64 {
    if !root.exists() {
        return 0;
    }
    if root.is_file() {
        return std::fs::metadata(root).map(|m| m.len()).unwrap_or(0);
    }
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

/// Computes per-plugin disk usage under the shared app-wide `rolling_cache_root`.
pub fn inspect_app_rolling_cache(rolling_cache_root: &Path) -> AppRollingCacheStats {
    let mut stats = AppRollingCacheStats::default();
    let Ok(entries) = std::fs::read_dir(rolling_cache_root) else {
        return stats;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            let plugin_id = entry.file_name().to_string_lossy().into_owned();
            let bytes = dir_size_bytes(&path);
            let slot = stats.by_plugin.entry(plugin_id).or_insert(0);
            *slot = slot.saturating_add(bytes);
        } else if meta.is_file() {
            stats.other_bytes = stats.other_bytes.saturating_add(meta.len());
        }
    }
    stats
}

/// Deletes all ephemeral files and subdirectories inside `rolling_cache_root` without ever
/// touching permanent `ThreadArchive` directories. Returns approximate bytes reclaimed.
pub fn clear_app_rolling_cache(rolling_cache_root: &Path) -> Result<u64, String> {
    if !rolling_cache_root.exists() {
        return Ok(0);
    }
    let before = inspect_app_rolling_cache(rolling_cache_root).total_bytes();
    let entries = std::fs::read_dir(rolling_cache_root).map_err(|e| {
        format!(
            "Failed to read rolling cache directory {}: {e}",
            rolling_cache_root.display()
        )
    })?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    Ok(before)
}

/// Formats a byte count in human-readable units (`B`, `KiB`, `MiB`, `GiB`).
pub fn format_bytes_human(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Sanitizes a user-exported `SavedMedia` filename, stripping path separators and control chars.
pub fn sanitize_saved_media_filename(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("media")
        .trim();
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    if trimmed.is_empty() {
        "media.bin".to_string()
    } else {
        trimmed.chars().take(180).collect()
    }
}

/// Resolves a non-colliding destination path inside `dir` for `filename`, appending `(1)`, `(2)`,
/// etc. before the file extension so Quick-Save never overwrites an existing `SavedMedia` file.
pub fn resolve_unique_saved_media_path(dir: &Path, filename: &str) -> std::path::PathBuf {
    let safe = sanitize_saved_media_filename(filename);
    let candidate = dir.join(&safe);
    if !candidate.exists() {
        return candidate;
    }
    let path_obj = Path::new(&safe);
    let stem = path_obj
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("media");
    let ext = path_obj.extension().and_then(|e| e.to_str());
    for n in 1u32..=9999 {
        let numbered = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let next = dir.join(numbered);
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}_export"))
}

/// Reconciles a suggested filename's extension with the actual sniffed format of `bytes`
/// (e.g. replacing `.jpeg` with `.webp` for Reddit `?auto=webp` responses while preserving
/// `.jpg`/`.jpeg` equivalence).
fn reconcile_filename_with_sniffed_bytes(suggested_filename: &str, bytes: &[u8]) -> String {
    let Some(fmt) = crate::verified_io::sniff_media_format(bytes) else {
        return suggested_filename.to_string();
    };
    let sniffed_dot = fmt.dot_extension();
    let p = Path::new(suggested_filename);
    let cur_ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    let matches_cur = match (fmt, cur_ext.as_deref()) {
        (crate::verified_io::SniffedMediaFormat::Jpeg, Some("jpg" | "jpeg")) => true,
        (_, Some(cur)) => format!(".{cur}") == sniffed_dot,
        (_, None) => false,
    };
    if matches_cur {
        return suggested_filename.to_string();
    }
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("media");
    format!("{stem}{sniffed_dot}")
}

/// Atomically writes `bytes` into `dir` using a collision-safe filename (for Quick-Save `SavedMedia`).
pub fn write_saved_media_unique(
    dir: &Path,
    suggested_filename: &str,
    bytes: &[u8],
) -> Result<std::path::PathBuf, String> {
    if bytes.is_empty() {
        return Err("Cannot save empty media payload".to_string());
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create saved media directory {}: {e}", dir.display()))?;
    let reconciled = reconcile_filename_with_sniffed_bytes(suggested_filename, bytes);
    let dest = resolve_unique_saved_media_path(dir, &reconciled);
    crate::verified_io::write_atomic_0600(&dest, bytes)?;
    Ok(dest)
}

/// Atomically writes `bytes` to an explicit user-chosen `dest` path (for Save Media As…).
pub fn write_saved_media_to_path(dest: &Path, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    if bytes.is_empty() {
        return Err("Cannot save empty media payload".to_string());
    }
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!("Failed to create destination directory {}: {e}", parent.display())
        })?;
    }
    crate::verified_io::write_atomic_0600(dest, bytes)?;
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::TestSandbox;

    #[test]
    fn plan_rolling_evictions_enforces_age_cutoff_and_oldest_first_size_budget() {
        let now = 10_000_000i64;
        let items = vec![
            RollingPruneItem {
                key: "expired".into(),
                cached_at_unix: now - 35 * 86_400,
                byte_len: 100,
            },
            RollingPruneItem {
                key: "old_survivor".into(),
                cached_at_unix: now - 5 * 86_400,
                byte_len: 600,
            },
            RollingPruneItem {
                key: "mid_survivor".into(),
                cached_at_unix: now - 2 * 86_400,
                byte_len: 500,
            },
            RollingPruneItem {
                key: "newest".into(),
                cached_at_unix: now - 10,
                byte_len: 400,
            },
        ];

        // Age 30d evicts "expired" (idx 0); remaining = 1500 bytes > 1000 budget -> evicts "old_survivor" (idx 1) leaving 900 bytes
        let evicted = plan_rolling_evictions(&items, 30, 1000, now);
        assert_eq!(evicted, vec![0, 1]);

        // Unlimited (0, 0) evicts nothing
        assert!(plan_rolling_evictions(&items, 0, 0, now).is_empty());
    }

    #[test]
    fn throttle_and_app_rolling_cache_inspect_and_clear() {
        let throttle = RollingPruneThrottle::new();
        assert!(throttle.should_run(1_000, 30));
        assert!(!throttle.should_run(1_010, 30));
        assert!(throttle.should_run(1_030, 30));

        let sb = TestSandbox::new("app_rolling_cache_inspect_clear");
        let root = sb.root().join("rolling_cache");
        std::fs::create_dir_all(root.join("chan/4chan/g")).unwrap();
        std::fs::create_dir_all(root.join("x/media")).unwrap();
        std::fs::create_dir_all(root.join("reddit")).unwrap();
        std::fs::create_dir_all(root.join("rss/feeds")).unwrap();
        std::fs::create_dir_all(root.join("mastodon/cache")).unwrap();
        std::fs::write(root.join("chan/4chan/g/t.json"), vec![0u8; 500]).unwrap();
        std::fs::write(root.join("x/media/a.jpg"), vec![0u8; 300]).unwrap();
        std::fs::write(root.join("reddit/r.bin"), vec![0u8; 200]).unwrap();
        std::fs::write(root.join("rss/feeds/item.xml"), vec![0u8; 400]).unwrap();
        std::fs::write(root.join("mastodon/cache/m.json"), vec![0u8; 150]).unwrap();
        std::fs::write(root.join("stray.tmp"), vec![0u8; 50]).unwrap();

        let stats = inspect_app_rolling_cache(&root);
        assert_eq!(stats.plugin_bytes("chan"), 500);
        assert_eq!(stats.plugin_bytes("x"), 300);
        assert_eq!(stats.plugin_bytes("reddit"), 200);
        assert_eq!(stats.plugin_bytes("rss"), 400);
        assert_eq!(stats.plugin_bytes("mastodon"), 150);
        assert_eq!(stats.plugin_bytes("missing"), 0);
        assert_eq!(stats.other_bytes, 50);
        assert_eq!(
            stats.by_plugin.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["chan", "mastodon", "reddit", "rss", "x"]
        );
        assert_eq!(stats.total_bytes(), 1600);

        let cleared = clear_app_rolling_cache(&root).unwrap();
        assert_eq!(cleared, 1600);
        let after = inspect_app_rolling_cache(&root);
        assert_eq!(after.total_bytes(), 0);
        assert!(after.by_plugin.is_empty());
        assert_eq!(after.other_bytes, 0);
    }

    #[test]
    fn summary_line_formats_builtin_unknown_and_other_buckets_dynamically() {
        let empty = AppRollingCacheStats::default();
        assert_eq!(empty.summary_line(512), "Total: 0 B / 512 MiB");
        assert_eq!(empty.summary_line(0), "Total: 0 B / Unlimited");

        let mut stats = AppRollingCacheStats::default();
        stats.by_plugin.insert("chan".to_string(), 2 * 1024);
        stats.by_plugin.insert("x".to_string(), 1024);
        stats.by_plugin.insert("reddit".to_string(), 512);
        stats.by_plugin.insert("rss".to_string(), 3 * 1024);
        stats.by_plugin.insert("hacker_news".to_string(), 256);
        stats.by_plugin.insert("lemmy-fed".to_string(), 128);
        assert_eq!(
            stats.summary_line(256),
            "Total: 7 KiB / 256 MiB (Chan: 2 KiB · Hacker News: 256 B · Lemmy Fed: 128 B · Reddit: 512 B · RSS: 3 KiB · X: 1 KiB)"
        );

        stats.other_bytes = 64;
        assert_eq!(
            stats.summary_line(0),
            "Total: 7 KiB / Unlimited (Chan: 2 KiB · Hacker News: 256 B · Lemmy Fed: 128 B · Reddit: 512 B · RSS: 3 KiB · X: 1 KiB · Other: 64 B)"
        );

        let only_other = AppRollingCacheStats {
            by_plugin: BTreeMap::new(),
            other_bytes: 128,
        };
        assert_eq!(
            only_other.summary_line(100),
            "Total: 128 B / 100 MiB (Other: 128 B)"
        );
    }
}
