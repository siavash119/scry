//! Unified query planning and blocking execution helpers for `AgentBridge` and
//! `ArchiveExplorer` operations behind [`crate::router::RuntimeRouter`].
//!
//! Keeps sync (`agent_fetch`, `agent_search`, `agent_list_archives`, `agent_save_media`,
//! `agent_archive_thread`, `delete_archive_entry`, `rescan_plugin_archive`) and async
//! (`spawn_list_archives_task`, `spawn_search_archives_task`, `spawn_export_archive_task`,
//! `spawn_delete_archive_task`, `spawn_rescan_archive_task`) behavior locked to a single
//! candidate-planning and execution implementation.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use scry_core::ShellSettings;

use crate::agent_bridge::{
    AgentArchiveEntry, AgentArchiveListOptions, AgentDocument, AgentFetchOptions, AgentSearchHit,
    AgentSearchOptions, ArchiveExportFormat, format_agent_document_export,
};
use crate::plugin::PluginAgentOps;
use crate::profile::{PluginContext, ShellProfile};
use crate::router::RuntimeRouter;

/// Resolved plugin identity, isolated [`PluginContext`], and stateless [`PluginAgentOps`] handle
/// ready for synchronous or off-thread execution.
pub(crate) struct PlannedPluginOps {
    #[cfg_attr(not(test), allow(dead_code))]
    pub plugin_id: String,
    pub ctx: PluginContext,
    pub ops: Arc<dyn PluginAgentOps>,
}

/// Runs a blocking SQLite/disk/network closure inside `tokio::task::spawn_blocking` when a Tokio
/// runtime is active, falling back to inline execution in plain synchronous contexts.
pub(crate) async fn run_blocking_query<T, F>(task_label: &'static str, job: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => handle
            .spawn_blocking(job)
            .await
            .map_err(|e| format!("{task_label} failed: {e}"))?,
        Err(_) => job(),
    }
}

/// Plans all enabled plugins (respecting effective plugin order and an optional single-plugin
/// filter) that expose [`PluginAgentOps`].
pub(crate) fn plan_enabled_agent_ops(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    filter_plugin: Option<&str>,
) -> Vec<PlannedPluginOps> {
    let reg_ids = router.registered_ids();
    let ordered = shell_settings.effective_plugin_order(&reg_ids);
    let is_standalone = profile.is_standalone;
    let mut planned = Vec::new();
    for pid in ordered {
        if !router.is_plugin_enabled(&pid, shell_settings, is_standalone) {
            continue;
        }
        if let Some(wanted) = filter_plugin
            && wanted != pid
        {
            continue;
        }
        let Some(ops) = router.plugin_agent_ops(&pid) else {
            continue;
        };
        let ctx = profile.plugin_context_for(&pid, shell_settings);
        planned.push(PlannedPluginOps {
            plugin_id: pid,
            ctx,
            ops,
        });
    }
    planned
}

/// Planned URL fetch/export resolution produced by [`plan_url_fetch_candidates`].
pub(crate) struct PlannedUrlFetch {
    pub expanded_url: String,
    pub claimed: bool,
    pub candidates: Vec<PlannedPluginOps>,
}

/// Expands short protocols on `url` and resolves fetch/export candidates:
/// - If an enabled plugin explicitly claims the expanded URL and exposes `agent_ops()`, returns
///   only that plugin (`claimed = true`).
/// - If an enabled plugin explicitly claims the expanded URL but lacks `agent_ops()`, returns an
///   explicit error naming `action_label`.
/// - Otherwise returns all enabled plugins with `agent_ops()` in effective plugin order as
///   fallback candidates (`claimed = false`).
pub(crate) fn plan_url_fetch_candidates(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    url: &str,
    action_label: &str,
) -> Result<PlannedUrlFetch, String> {
    let expanded = shell_settings
        .expand_short_protocol(url)
        .unwrap_or_else(|| url.to_string());
    let reg_ids = router.registered_ids();
    let ordered = shell_settings.effective_plugin_order(&reg_ids);
    let is_standalone = profile.is_standalone;
    let mut fallback_candidates = Vec::new();
    for pid in ordered {
        if !router.is_plugin_enabled(&pid, shell_settings, is_standalone) {
            continue;
        }
        let ctx = profile.plugin_context_for(&pid, shell_settings);
        if router.plugin_claims_cli_url(&pid, &ctx, &expanded) {
            return match router.plugin_agent_ops(&pid) {
                Some(ops) => Ok(PlannedUrlFetch {
                    expanded_url: expanded,
                    claimed: true,
                    candidates: vec![PlannedPluginOps {
                        plugin_id: pid,
                        ctx,
                        ops,
                    }],
                }),
                None => Err(format!(
                    "Plugin '{pid}' does not support agent {action_label}"
                )),
            };
        }
        if let Some(ops) = router.plugin_agent_ops(&pid) {
            fallback_candidates.push(PlannedPluginOps {
                plugin_id: pid,
                ctx,
                ops,
            });
        }
    }
    Ok(PlannedUrlFetch {
        expanded_url: expanded,
        claimed: false,
        candidates: fallback_candidates,
    })
}

/// Expands short protocols on `url` and resolves the single enabled plugin that explicitly claims
/// it. Used by mutating operations (`agent_save_media`, `agent_archive_thread`) that must never
/// fall back to non-claiming plugins.
pub(crate) fn plan_strict_url_owner(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    url: &str,
    action_label: &str,
) -> Result<(String, PlannedPluginOps), String> {
    let expanded = shell_settings
        .expand_short_protocol(url)
        .unwrap_or_else(|| url.to_string());
    let reg_ids = router.registered_ids();
    let ordered = shell_settings.effective_plugin_order(&reg_ids);
    let is_standalone = profile.is_standalone;
    for pid in ordered {
        if !router.is_plugin_enabled(&pid, shell_settings, is_standalone) {
            continue;
        }
        let ctx = profile.plugin_context_for(&pid, shell_settings);
        if router.plugin_claims_cli_url(&pid, &ctx, &expanded) {
            return match router.plugin_agent_ops(&pid) {
                Some(ops) => Ok((
                    expanded,
                    PlannedPluginOps {
                        plugin_id: pid,
                        ctx,
                        ops,
                    },
                )),
                None => Err(format!(
                    "Plugin '{pid}' does not support agent {action_label}"
                )),
            };
        }
    }
    Err(format!(
        "No enabled plugin claims URL '{url}' for {action_label}"
    ))
}

/// Resolves a single registered plugin by exact ID for direct archive management operations
/// (`delete_archive_entry`, `rescan_plugin_archive`, and their async counterparts).
pub(crate) fn plan_plugin_ops_by_id(
    router: &RuntimeRouter,
    profile: &ShellProfile,
    shell_settings: &ShellSettings,
    plugin_id: &str,
    action_label: &str,
) -> Result<PlannedPluginOps, String> {
    if !router.has_plugin(plugin_id) {
        return Err(format!("Unknown plugin '{plugin_id}'"));
    }
    let Some(ops) = router.plugin_agent_ops(plugin_id) else {
        return Err(format!(
            "Plugin '{plugin_id}' does not support {action_label}"
        ));
    };
    let ctx = profile.plugin_context_for(plugin_id, shell_settings);
    Ok(PlannedPluginOps {
        plugin_id: plugin_id.to_string(),
        ctx,
        ops,
    })
}

/// Fetches `plan.expanded_url` across planned candidates, returning the first successful document.
/// When `plan.claimed` is `true`, returns the claiming plugin's error on failure; when `false`
/// (unclaimed fallback), returns `"No enabled plugin claims URL '{raw_url}' for {action_label}"`
/// if no fallback candidate succeeds.
pub(crate) fn execute_fetch_candidates(
    plan: &PlannedUrlFetch,
    raw_url: &str,
    action_label: &str,
    opts: &AgentFetchOptions,
) -> Result<AgentDocument, String> {
    if plan.candidates.is_empty() {
        return Err(format!(
            "No enabled plugin claims URL '{raw_url}' for {action_label}"
        ));
    }
    let mut first_err: Option<String> = None;
    for candidate in &plan.candidates {
        match candidate
            .ops
            .agent_fetch(&candidate.ctx, &plan.expanded_url, opts)
        {
            Ok(doc) => return Ok(doc),
            Err(err) => {
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }
    if !plan.claimed {
        return Err(format!(
            "No enabled plugin claims URL '{raw_url}' for {action_label}"
        ));
    }
    Err(first_err.unwrap_or_else(|| format!("Failed to load document for '{raw_url}'")))
}

/// Searches across planned candidates, propagating errors immediately when a specific plugin was
/// targeted or returning the first error only when no hits were collected across all plugins.
/// Results are sorted newest-first and truncated to `opts.limit`.
pub(crate) fn execute_search_candidates(
    candidates: &[PlannedPluginOps],
    opts: &AgentSearchOptions,
) -> Result<Vec<AgentSearchHit>, String> {
    let mut all_hits = Vec::new();
    let mut first_err: Option<String> = None;
    for candidate in candidates {
        match candidate.ops.agent_search(&candidate.ctx, opts) {
            Ok(hits) => all_hits.extend(hits),
            Err(err) => {
                if opts.plugin.is_some() {
                    return Err(err);
                }
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }
    all_hits.sort_by_key(|h| std::cmp::Reverse(h.timestamp_unix));
    all_hits.truncate(opts.limit);
    if all_hits.is_empty()
        && let Some(err) = first_err
    {
        return Err(err);
    }
    Ok(all_hits)
}

/// Normalizes a container token (`pol`, `/pol/`, `r/rust`, `rust`) for case-insensitive matching.
fn normalize_container_token(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    let stripped = trimmed
        .strip_prefix("r/")
        .or_else(|| trimmed.strip_prefix("R/"))
        .unwrap_or(trimmed)
        .trim_matches('/');
    stripped.to_ascii_lowercase()
}

/// Unified 4-way [`ArchiveSortOrder`] comparator shared by archive listing and archive body search.
pub(crate) fn sort_by_archive_order<T>(
    items: &mut [T],
    sort: crate::agent_bridge::ArchiveSortOrder,
    key: impl Fn(&T) -> (i64, u64, &str),
) {
    match sort {
        crate::agent_bridge::ArchiveSortOrder::Newest => {
            items.sort_by_key(|item| std::cmp::Reverse(key(item).0));
        }
        crate::agent_bridge::ArchiveSortOrder::Oldest => {
            items.sort_by_key(|item| key(item).0);
        }
        crate::agent_bridge::ArchiveSortOrder::MostReplies => {
            items.sort_by_key(|item| {
                let (ts, replies, _) = key(item);
                (std::cmp::Reverse(replies), std::cmp::Reverse(ts))
            });
        }
        crate::agent_bridge::ArchiveSortOrder::TitleAsc => {
            items.sort_by(|a, b| {
                let (ts_a, _, title_a) = key(a);
                let (ts_b, _, title_b) = key(b);
                title_a
                    .to_ascii_lowercase()
                    .cmp(&title_b.to_ascii_lowercase())
                    .then_with(|| ts_b.cmp(&ts_a))
            });
        }
    }
}

/// Applies `full_media_only`, `site_filter`, and unified 4-way [`ArchiveSortOrder`] sorting to
/// archive body-search hits so `scry://archive`, CLI, and MCP share one filtering/sorting path.
pub(crate) fn filter_and_sort_archive_search_hits(
    hits: &mut Vec<AgentSearchHit>,
    full_media_only: bool,
    site_filter: Option<&str>,
    sort: crate::agent_bridge::ArchiveSortOrder,
) {
    if full_media_only {
        hits.retain(|h| h.is_full_media_archived);
    }
    if let Some(needle) = site_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
    {
        hits.retain(|h| {
            h.url.to_ascii_lowercase().contains(&needle)
                || h.source.to_ascii_lowercase().contains(&needle)
                || h.plugin_id.eq_ignore_ascii_case(&needle)
        });
    }
    sort_by_archive_order(hits, sort, |h| {
        (h.timestamp_unix, h.replies_count.unwrap_or(0), h.title.as_str())
    });
}

/// Aggregates archived entries across planned candidates, applying optional `site`/`container`
/// filtering, sorting by `opts.sort`, and applying `opts.offset` / `opts.limit` slicing after
/// cross-plugin merge.
pub(crate) fn execute_list_archives_candidates(
    candidates: &[PlannedPluginOps],
    opts: &AgentArchiveListOptions,
) -> Vec<AgentArchiveEntry> {
    let site_filter = opts
        .site
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let container_filter = opts
        .container
        .as_deref()
        .map(normalize_container_token)
        .filter(|s| !s.is_empty());
    let needs_full_scan = site_filter.is_some()
        || container_filter.is_some()
        || opts.sort != crate::agent_bridge::ArchiveSortOrder::Newest;

    let mut all_entries = Vec::new();
    let base_limit = opts.offset.saturating_add(opts.limit);
    let per_plugin_limit = if needs_full_scan {
        base_limit.max(2_000)
    } else {
        base_limit
    };
    for candidate in candidates {
        let scan_opts = crate::agent_bridge::PluginArchiveScanOptions {
            query: opts.query.clone(),
            full_media_only: opts.full_media_only,
            site_hint: opts.site.clone(),
            container_hint: opts.container.clone(),
            max_rows: per_plugin_limit,
        };
        if let Ok(entries) = candidate
            .ops
            .agent_list_archives(&candidate.ctx, &scan_opts)
        {
            all_entries.extend(entries);
        }
    }
    if let Some(ref want_site) = site_filter {
        all_entries.retain(|e| e.site.trim().eq_ignore_ascii_case(want_site));
    }
    if let Some(ref want_container) = container_filter {
        all_entries.retain(|e| normalize_container_token(&e.container) == *want_container);
    }
    sort_by_archive_order(&mut all_entries, opts.sort, |e| {
        (e.timestamp_unix, e.replies_count, e.title.as_str())
    });
    all_entries
        .into_iter()
        .skip(opts.offset)
        .take(opts.limit)
        .collect()
}

/// Fetches a document via [`execute_fetch_candidates`], formats it as Markdown or JSON, and writes
/// it atomically with `0600` permissions via [`crate::verified_io::write_atomic_0600`].
pub(crate) fn execute_export_archive(
    plan: &PlannedUrlFetch,
    raw_url: &str,
    format: ArchiveExportFormat,
    dest_path: &Path,
) -> Result<PathBuf, String> {
    let fetch_opts = AgentFetchOptions::default();
    let doc = execute_fetch_candidates(plan, raw_url, "export", &fetch_opts)?;
    let content = format_agent_document_export(&doc, format)?;
    crate::verified_io::write_atomic_0600(dest_path, content.as_bytes())
        .map_err(|e| format!("Failed to write export file '{}': {e}", dest_path.display()))?;
    Ok(dest_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    use scry_core::TestSandbox;

    use crate::agent_bridge::{AgentPost, AgentSearchScope};

    struct StubAgentOps {
        plugin_id: &'static str,
        fetch_result: Option<Result<AgentDocument, String>>,
        search_result: Result<Vec<AgentSearchHit>, String>,
        archive_entries: Vec<AgentArchiveEntry>,
        last_list_limit: Arc<AtomicUsize>,
    }

    impl StubAgentOps {
        fn new(plugin_id: &'static str) -> Self {
            Self {
                plugin_id,
                fetch_result: None,
                search_result: Ok(Vec::new()),
                archive_entries: Vec::new(),
                last_list_limit: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl PluginAgentOps for StubAgentOps {
        fn agent_fetch(
            &self,
            _ctx: &PluginContext,
            _url: &str,
            _opts: &AgentFetchOptions,
        ) -> Result<AgentDocument, String> {
            match &self.fetch_result {
                Some(res) => res.clone(),
                None => Err(format!("{} cannot fetch", self.plugin_id)),
            }
        }

        fn agent_search(
            &self,
            _ctx: &PluginContext,
            _opts: &AgentSearchOptions,
        ) -> Result<Vec<AgentSearchHit>, String> {
            self.search_result.clone()
        }

        fn agent_list_archives(
            &self,
            _ctx: &PluginContext,
            opts: &crate::agent_bridge::PluginArchiveScanOptions,
        ) -> Result<Vec<AgentArchiveEntry>, String> {
            self.last_list_limit.store(opts.max_rows, Ordering::SeqCst);
            Ok(self.archive_entries.clone())
        }
    }

    fn planned(sandbox: &TestSandbox, ops: StubAgentOps) -> PlannedPluginOps {
        let pid = ops.plugin_id.to_string();
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let ctx = profile.plugin_context_for(&pid, &ShellSettings::default());
        PlannedPluginOps {
            plugin_id: pid,
            ctx,
            ops: Arc::new(ops),
        }
    }

    fn sample_doc(plugin_id: &str, title: &str) -> AgentDocument {
        AgentDocument {
            plugin_id: plugin_id.to_string(),
            route_kind: "thread".to_string(),
            url: "https://example.test/t/1".to_string(),
            title: title.to_string(),
            total_items: 1,
            offset: 0,
            limit: None,
            items: vec![AgentPost {
                id: "1".to_string(),
                parent_id: None,
                reply_to_ids: Vec::new(),
                author: "alice".to_string(),
                subject: None,
                text: "hello world".to_string(),
                raw_html: None,
                timestamp_unix: 1_700_000_000,
                url: None,
                media: Vec::new(),
                is_op: true,
                score: None,
            }],
            is_archived: true,
            is_full_media_archived: false,
        }
    }

    fn sample_hit(plugin_id: &str, title: &str, ts: i64) -> AgentSearchHit {
        AgentSearchHit {
            plugin_id: plugin_id.to_string(),
            source: "archive".to_string(),
            url: format!("https://example.test/{plugin_id}/{ts}"),
            title: title.to_string(),
            snippet: "snippet".to_string(),
            author: None,
            timestamp_unix: ts,
            replies_count: None,
            is_archived: true,
            is_full_media_archived: false,
        }
    }

    fn sample_archive_entry(plugin_id: &str, id: &str, ts: i64) -> AgentArchiveEntry {
        AgentArchiveEntry {
            plugin_id: plugin_id.to_string(),
            site: "example".to_string(),
            container: "g".to_string(),
            thread_id: id.to_string(),
            url: format!("https://example.test/{plugin_id}/{id}"),
            title: format!("Thread {id}"),
            author: None,
            timestamp_unix: ts,
            replies_count: 1,
            is_full_media_archived: false,
            folder_path: None,
            thumbnail_path: None,
        }
    }

    #[test]
    fn execute_fetch_candidates_falls_back_when_first_fails_and_returns_claiming_success() {
        let sandbox = TestSandbox::new("agent_queries_fetch_fallback");
        let opts = AgentFetchOptions::default();

        // Empty candidates -> explicit error
        let empty_plan = PlannedUrlFetch {
            expanded_url: "https://example.test/1".to_string(),
            claimed: false,
            candidates: Vec::new(),
        };
        let empty_err = execute_fetch_candidates(&empty_plan, "raw", "fetch", &opts)
            .expect_err("empty candidates must fail");
        assert!(empty_err.contains("No enabled plugin claims URL 'raw' for fetch"));

        // First fails, second succeeds -> returns second document
        let mut first = StubAgentOps::new("alpha");
        first.fetch_result = Some(Err("alpha miss".to_string()));
        let mut second = StubAgentOps::new("beta");
        second.fetch_result = Some(Ok(sample_doc("beta", "Recovered Doc")));
        let fallback_plan = PlannedUrlFetch {
            expanded_url: "https://example.test/t/1".to_string(),
            claimed: false,
            candidates: vec![planned(&sandbox, first), planned(&sandbox, second)],
        };
        let doc = execute_fetch_candidates(
            &fallback_plan,
            "https://example.test/t/1",
            "fetch",
            &opts,
        )
        .expect("fallback candidate should succeed");
        assert_eq!(doc.plugin_id, "beta");
        assert_eq!(doc.title, "Recovered Doc");

        // All fail when claimed -> returns claiming plugin's error
        let mut err_a = StubAgentOps::new("alpha");
        err_a.fetch_result = Some(Err("first failure".to_string()));
        let mut err_b = StubAgentOps::new("beta");
        err_b.fetch_result = Some(Err("second failure".to_string()));
        let claimed_plan = PlannedUrlFetch {
            expanded_url: "https://example.test/x".to_string(),
            claimed: true,
            candidates: vec![planned(&sandbox, err_a), planned(&sandbox, err_b)],
        };
        let err = execute_fetch_candidates(&claimed_plan, "x", "fetch", &opts)
            .expect_err("all failing claimed candidates must return error");
        assert_eq!(err, "first failure");

        // All fail when unclaimed fallback -> returns "No enabled plugin claims URL"
        let mut err_c = StubAgentOps::new("alpha");
        err_c.fetch_result = Some(Err("alpha miss".to_string()));
        let unclaimed_fail_plan = PlannedUrlFetch {
            expanded_url: "https://unknown.example/z".to_string(),
            claimed: false,
            candidates: vec![planned(&sandbox, err_c)],
        };
        let unclaimed_err = execute_fetch_candidates(
            &unclaimed_fail_plan,
            "https://unknown.example/z",
            "fetch",
            &opts,
        )
        .expect_err("all failing unclaimed fallback candidates must report unclaimed URL");
        assert!(unclaimed_err.contains("No enabled plugin claims URL 'https://unknown.example/z' for fetch"));
    }

    #[test]
    fn execute_search_candidates_aggregates_errors_sorts_newest_first_and_truncates() {
        let sandbox = TestSandbox::new("agent_queries_search_aggregation");

        // Cross-plugin search: one plugin errors, another returns hits -> hits win, sorted + truncated
        let mut failing = StubAgentOps::new("alpha");
        failing.search_result = Err("alpha db error".to_string());
        let mut working = StubAgentOps::new("beta");
        working.search_result = Ok(vec![
            sample_hit("beta", "oldest", 100),
            sample_hit("beta", "newest", 300),
            sample_hit("beta", "middle", 200),
        ]);
        let candidates = vec![planned(&sandbox, failing), planned(&sandbox, working)];
        let opts = AgentSearchOptions {
            query: "test".to_string(),
            scope: AgentSearchScope::Archive,
            plugin: None,
            target: None,
            limit: 2,
        };
        let hits = execute_search_candidates(&candidates, &opts)
            .expect("cross-plugin search with hits should succeed despite partial error");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "newest");
        assert_eq!(hits[1].title, "middle");

        // Cross-plugin search: all plugins fail / produce zero hits -> first_err returned
        let mut fail_a = StubAgentOps::new("alpha");
        fail_a.search_result = Err("first search err".to_string());
        let mut fail_b = StubAgentOps::new("beta");
        fail_b.search_result = Err("second search err".to_string());
        let all_fail = vec![planned(&sandbox, fail_a), planned(&sandbox, fail_b)];
        let err = execute_search_candidates(&all_fail, &opts)
            .expect_err("all failing cross-plugin search must propagate first_err");
        assert_eq!(err, "first search err");

        // Explicit single-plugin filter -> error propagated immediately even if another candidate existed
        let mut targeted_fail = StubAgentOps::new("alpha");
        targeted_fail.search_result = Err("explicit plugin failure".to_string());
        let mut other_ok = StubAgentOps::new("beta");
        other_ok.search_result = Ok(vec![sample_hit("beta", "should not mask", 999)]);
        let targeted_candidates = vec![planned(&sandbox, targeted_fail), planned(&sandbox, other_ok)];
        let targeted_opts = AgentSearchOptions {
            plugin: Some("alpha".to_string()),
            ..opts
        };
        let err = execute_search_candidates(&targeted_candidates, &targeted_opts)
            .expect_err("explicit single-plugin search must return error immediately");
        assert_eq!(err, "explicit plugin failure");
    }

    #[test]
    fn execute_list_archives_candidates_sorts_newest_first_and_slices_offset_limit() {
        let sandbox = TestSandbox::new("agent_queries_list_archives");

        let mut p1 = StubAgentOps::new("chan");
        let p1_limit = Arc::clone(&p1.last_list_limit);
        p1.archive_entries = vec![
            sample_archive_entry("chan", "t1", 100),
            sample_archive_entry("chan", "t3", 300),
        ];

        let mut p2 = StubAgentOps::new("x");
        let p2_limit = Arc::clone(&p2.last_list_limit);
        p2.archive_entries = vec![
            sample_archive_entry("x", "t2", 200),
            sample_archive_entry("x", "t4", 400),
        ];

        let candidates = vec![planned(&sandbox, p1), planned(&sandbox, p2)];
        let opts = AgentArchiveListOptions {
            plugin: None,
            query: None,
            full_media_only: false,
            limit: 2,
            offset: 1,
            ..Default::default()
        };
        let entries = execute_list_archives_candidates(&candidates, &opts);

        // Per-plugin query must request offset + limit = 3
        assert_eq!(p1_limit.load(Ordering::SeqCst), 3);
        assert_eq!(p2_limit.load(Ordering::SeqCst), 3);

        // Merged order is [400, 300, 200, 100]; skip(1).take(2) -> [300, 200]
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].thread_id, "t3");
        assert_eq!(entries[0].timestamp_unix, 300);
        assert_eq!(entries[1].thread_id, "t2");
        assert_eq!(entries[1].timestamp_unix, 200);
    }

    #[test]
    fn execute_export_archive_writes_formatted_document_atomically() {
        let sandbox = TestSandbox::new("agent_queries_export_archive");
        let mut ops = StubAgentOps::new("chan");
        ops.fetch_result = Some(Ok(sample_doc("chan", "Exported Thread")));
        let plan = PlannedUrlFetch {
            expanded_url: "https://example.test/t/1".to_string(),
            claimed: true,
            candidates: vec![planned(&sandbox, ops)],
        };
        let dest = sandbox.path().join("exported.md");

        let written = execute_export_archive(
            &plan,
            "https://example.test/t/1",
            ArchiveExportFormat::Markdown,
            &dest,
        )
        .expect("export should succeed");
        assert_eq!(written, dest);
        let text = std::fs::read_to_string(&dest).expect("exported file should exist");
        assert!(text.contains("# Exported Thread"));
        assert!(text.contains("hello world"));
    }

    #[test]
    fn run_blocking_query_works_outside_and_inside_tokio_runtime() {
        // 1. Outside a Tokio runtime: executes inline on the calling thread.
        let caller_tid = std::thread::current().id();
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        let mut inline_fut = Box::pin(run_blocking_query("Inline test task", move || {
            Ok::<_, String>(std::thread::current().id())
        }));
        match inline_fut.as_mut().poll(&mut cx) {
            Poll::Ready(Ok(ran_tid)) => assert_eq!(ran_tid, caller_tid),
            other => panic!("expected Ready(Ok(caller_tid)), got {other:?}"),
        }

        // 2. Inside a Tokio runtime: executes via spawn_blocking on a worker thread.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("current_thread runtime should build");
        let ran_tid = rt
            .block_on(async {
                run_blocking_query("Tokio test task", || {
                    Ok::<_, String>(std::thread::current().id())
                })
                .await
            })
            .expect("blocking query inside tokio runtime should succeed");
        assert_ne!(
            ran_tid, caller_tid,
            "spawn_blocking should offload work off the runtime thread"
        );
    }

    struct MockRouterPlugin {
        id: &'static str,
        claim_prefix: Option<&'static str>,
        ops: Option<Arc<dyn PluginAgentOps>>,
    }

    impl crate::plugin::PluginCore for MockRouterPlugin {
        type Route = String;
        type Settings = ();
        type Message = ();
        type TabState = ();

        fn id(&self) -> &'static str {
            self.id
        }

        fn name(&self) -> &'static str {
            self.id
        }

        fn init(
            &mut self,
            _ctx: &PluginContext,
            _settings: Self::Settings,
            _tabs: &mut scry_core::PluginTabStore<Self::TabState>,
        ) -> crate::plugin::PluginTask<Self::Message> {
            crate::plugin::PluginTask::none()
        }

        fn route_meta(&self, route: &Self::Route) -> crate::route::PluginRouteMeta {
            crate::route::PluginRouteMeta {
                canonical_uri: Some(route.clone()),
                default_title: route.clone(),
                icon: String::new(),
                display_type: String::new(),
            }
        }

        fn parse_url(
            &mut self,
            _input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(scry_core::NavAction<Self::Route>, crate::plugin::PluginTask<Self::Message>)> {
            None
        }

        fn update(
            &mut self,
            _ctx: crate::plugin::PluginUpdateContext,
            _state: crate::plugin::PluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> crate::plugin::PluginOutcome<Self::Route, Self::Message> {
            crate::plugin::PluginOutcome::none()
        }

        fn claims_cli_url(&self, _ctx: &PluginContext, raw: &str) -> bool {
            self.claim_prefix
                .is_some_and(|prefix| raw.starts_with(prefix))
        }

        fn agent_ops(&self) -> Option<Arc<dyn PluginAgentOps>> {
            self.ops.clone()
        }
    }

    #[test]
    fn router_planners_and_sync_async_parity_match_for_claimed_unclaimed_and_no_ops() {
        let sandbox = TestSandbox::new("agent_queries_router_parity");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let shell_settings = ShellSettings::default();

        struct AlphaOnlyOps;
        impl PluginAgentOps for AlphaOnlyOps {
            fn agent_fetch(
                &self,
                _ctx: &PluginContext,
                url: &str,
                _opts: &AgentFetchOptions,
            ) -> Result<AgentDocument, String> {
                if url.starts_with("alpha://") {
                    Ok(sample_doc("alpha", "Alpha Claimed"))
                } else {
                    Err("alpha miss".to_string())
                }
            }

            fn agent_search(
                &self,
                _ctx: &PluginContext,
                _opts: &AgentSearchOptions,
            ) -> Result<Vec<AgentSearchHit>, String> {
                Ok(vec![sample_hit("alpha", "Alpha Hit", 100)])
            }

            fn agent_list_archives(
                &self,
                _ctx: &PluginContext,
                _opts: &crate::agent_bridge::PluginArchiveScanOptions,
            ) -> Result<Vec<AgentArchiveEntry>, String> {
                Ok(vec![sample_archive_entry("alpha", "a1", 100)])
            }
        }

        struct UnclaimedOnlyOps;
        impl PluginAgentOps for UnclaimedOnlyOps {
            fn agent_fetch(
                &self,
                _ctx: &PluginContext,
                url: &str,
                _opts: &AgentFetchOptions,
            ) -> Result<AgentDocument, String> {
                if url == "unclaimed://doc" {
                    Ok(sample_doc("beta", "Fallback Doc"))
                } else {
                    Err("beta miss".to_string())
                }
            }

            fn agent_search(
                &self,
                _ctx: &PluginContext,
                _opts: &AgentSearchOptions,
            ) -> Result<Vec<AgentSearchHit>, String> {
                Ok(vec![sample_hit("beta", "Beta Hit", 200)])
            }

            fn agent_list_archives(
                &self,
                _ctx: &PluginContext,
                _opts: &crate::agent_bridge::PluginArchiveScanOptions,
            ) -> Result<Vec<AgentArchiveEntry>, String> {
                Ok(vec![sample_archive_entry("beta", "b1", 200)])
            }
        }

        let mut router = RuntimeRouter::new();
        router.register_plugin(MockRouterPlugin {
            id: "alpha",
            claim_prefix: Some("alpha://"),
            ops: Some(Arc::new(AlphaOnlyOps)),
        });
        router.register_plugin(MockRouterPlugin {
            id: "beta",
            claim_prefix: None,
            ops: Some(Arc::new(UnclaimedOnlyOps)),
        });
        router.register_plugin(MockRouterPlugin {
            id: "no_ops",
            claim_prefix: Some("noops://"),
            ops: None,
        });

        // 1. Planners: claimed, claimed-without-ops, unclaimed fallback, strict owner
        let claimed_plan = plan_url_fetch_candidates(
            &router,
            &profile,
            &shell_settings,
            "alpha://1",
            "fetch",
        )
        .expect("claimed plan should succeed");
        assert!(claimed_plan.claimed);
        assert_eq!(claimed_plan.candidates.len(), 1);
        assert_eq!(claimed_plan.candidates[0].plugin_id, "alpha");

        let no_ops_err = plan_url_fetch_candidates(
            &router,
            &profile,
            &shell_settings,
            "noops://1",
            "export",
        )
        .err()
        .expect("claiming plugin without agent_ops must fail");
        assert!(no_ops_err.contains("does not support agent export"));

        let strict_err = plan_strict_url_owner(
            &router,
            &profile,
            &shell_settings,
            "unclaimed://doc",
            "archive",
        )
        .err()
        .expect("strict owner must reject unclaimed URL");
        assert!(strict_err.contains("No enabled plugin claims URL 'unclaimed://doc' for archive"));

        // 2. Sync vs async parity for list_archives, search, and fetch/export
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime should build");

        let list_opts = AgentArchiveListOptions {
            plugin: None,
            query: None,
            full_media_only: false,
            limit: 10,
            offset: 0,
            ..Default::default()
        };
        let sync_list = router
            .agent_list_archives(&profile, &shell_settings, &list_opts)
            .expect("sync list");
        let async_list = rt
            .block_on(router.spawn_list_archives_task(&profile, &shell_settings, list_opts))
            .expect("async list");
        assert_eq!(sync_list, async_list);
        assert_eq!(sync_list.len(), 2);
        assert_eq!(sync_list[0].plugin_id, "beta");

        let search_opts = AgentSearchOptions {
            query: "hit".to_string(),
            scope: AgentSearchScope::Archive,
            plugin: None,
            target: None,
            limit: 10,
        };
        let sync_search = router
            .agent_search(&profile, &shell_settings, &search_opts)
            .expect("sync search");
        let async_search = rt
            .block_on(router.spawn_search_archives_task(&profile, &shell_settings, search_opts))
            .expect("async search");
        assert_eq!(sync_search, async_search);
        assert_eq!(sync_search[0].plugin_id, "beta");

        // Unclaimed URL succeeds via fallback in both sync agent_fetch and async spawn_export_archive_task
        let fallback_doc = router
            .agent_fetch(
                &profile,
                &shell_settings,
                "unclaimed://doc",
                &AgentFetchOptions::default(),
            )
            .expect("sync fetch fallback should succeed");
        assert_eq!(fallback_doc.title, "Fallback Doc");

        let export_path = sandbox.path().join("fallback.md");
        let exported = rt
            .block_on(router.spawn_export_archive_task(
                &profile,
                &shell_settings,
                "unclaimed://doc".to_string(),
                ArchiveExportFormat::Markdown,
                export_path.clone(),
            ))
            .expect("async export fallback should succeed");
        assert_eq!(exported, export_path);

        // Truly unknown URL fails cleanly in both sync and async with "No enabled plugin claims URL"
        let unknown_sync = router
            .agent_fetch(
                &profile,
                &shell_settings,
                "https://unknown.example/nope",
                &AgentFetchOptions::default(),
            )
            .expect_err("unknown URL should fail sync");
        assert!(unknown_sync.contains("No enabled plugin claims URL"));
        let unknown_async = rt
            .block_on(router.spawn_export_archive_task(
                &profile,
                &shell_settings,
                "https://unknown.example/nope".to_string(),
                ArchiveExportFormat::Markdown,
                sandbox.path().join("nope.md"),
            ))
            .expect_err("unknown URL should fail async");
        assert!(unknown_async.contains("No enabled plugin claims URL"));
    }
}
