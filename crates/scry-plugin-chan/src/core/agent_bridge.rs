//! Headless `AgentBridge` implementation for `ChanCore` (`PluginCore::agent_*`).

use std::path::{Path, PathBuf};

use scry_plugin_sdk::{
    AgentArchiveEntry, AgentDocument, AgentFetchOptions, AgentMediaItem,
    AgentPost, AgentSaveMediaResult, AgentSearchHit, AgentSearchOptions, CompiledTextMatcher,
    PluginContext, sanitize_saved_media_filename, sha256_hex, verify_attachment_payload,
    write_saved_media_to_path, write_saved_media_unique,
};

use crate::core::CHAN_PLUGIN_ID;
use crate::model::api::catalog::CatalogThread;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::{ChanSite, SiteId, SiteParsedTarget};
use crate::model::api::post::{Post, PostAttachment, QuoteTarget, clean_html_comment, decode_html_entities};
use crate::model::archive_store::ArchiveStore;
use crate::model::cookie_store::ChanCookieStore;
use crate::model::db::ArchivedThreadRecord;
use crate::model::repository::ChanRepository;
use crate::model::settings::AppSettings;

const ARCHIVE_QUERY_SCAN_CAP: usize = 100_000;
const SNIPPET_MAX_CHARS: usize = 240;

fn load_agent_settings(ctx: &PluginContext) -> AppSettings {
    let mut settings = if ctx.config_file.exists() {
        AppSettings::load_from(&ctx.config_file).unwrap_or_default()
    } else {
        AppSettings::default()
    };
    settings.bind_default_storage_dir(ctx.default_data_subdir("storage"));
    settings
}

fn build_archive_store(settings: &AppSettings, site_id: SiteId) -> ArchiveStore {
    ArchiveStore::with_site_and_naming(
        &settings.storage_directory,
        site_id,
        settings.archive_naming_config.clone(),
    )
    .with_rolling_cache_dir(settings.rolling_cache_dir.clone())
}

fn build_agent_repository(ctx: &PluginContext, settings: &AppSettings) -> ChanRepository {
    let cookie_path = ctx.plugin_data_dir.join("cookies.json");
    let cookies = if cookie_path.exists() {
        ChanCookieStore::load_from_path_with_registry(
            &cookie_path,
            &settings.site_registry,
            &settings.external_archives,
        )
    } else {
        let cs = ChanCookieStore::in_memory();
        cs.sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
        cs
    };
    let eff_ua = if ctx.default_user_agent.trim().is_empty() {
        scry_core::DEFAULT_SHELL_USER_AGENT.to_string()
    } else {
        ctx.default_user_agent.clone()
    };
    cookies.shared().set_default_user_agent(eff_ua);
    let repo = ChanRepository::from_settings(settings, cookies.shared().clone(), false);
    repo.set_is_sandboxed(ctx.is_sandboxed);
    if let Err(err) = repo.set_proxy_policy(&ctx.proxy_policy) {
        tracing::warn!(plugin = "chan", error = %err, "AgentBridge failed to apply proxy policy");
    }
    repo
}

fn can_fetch_live(ctx: &PluginContext, site: &ChanSite) -> bool {
    !ctx.is_sandboxed || site.is_loopback()
}

fn run_async_blocking<F, T>(fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>> + Send + 'static,
    T: Send + 'static,
{
    scry_plugin_sdk::run_agent_async_blocking(fut)?
}

fn truncate_snippet(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        truncated
    }
}

fn canonical_record_url(settings: &AppSettings, record: &ArchivedThreadRecord) -> String {
    let site = settings
        .site_registry
        .site_for_route_str(record.effective_site());
    site.canonical_thread_uri(&record.board, record.thread_no, None)
}

fn record_display_title(record: &ArchivedThreadRecord) -> String {
    if let Some(sub) = record.subject.as_deref() {
        let clean = decode_html_entities(sub);
        let trimmed = clean.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(com) = record.comment.as_deref() {
        let clean = clean_html_comment(com);
        let snip = truncate_snippet(&clean, 80);
        if !snip.is_empty() {
            return snip;
        }
    }
    format!("/{}/ #{}", record.board, record.thread_no)
}

fn record_snippet(record: &ArchivedThreadRecord) -> String {
    if let Some(com) = record.comment.as_deref() {
        let clean = clean_html_comment(com);
        let snip = truncate_snippet(&clean, SNIPPET_MAX_CHARS);
        if !snip.is_empty() {
            return snip;
        }
    }
    if let Some(sub) = record.subject.as_deref() {
        let clean = decode_html_entities(sub);
        let snip = truncate_snippet(&clean, SNIPPET_MAX_CHARS);
        if !snip.is_empty() {
            return snip;
        }
    }
    String::new()
}

fn media_kind_for_ext(ext: &str) -> &'static str {
    match ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
        "gif" => "gif",
        "webm" | "mp4" | "mov" | "mkv" => "video",
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "avif" => "image",
        _ => "other",
    }
}

fn attachment_display_filename(att: &PostAttachment) -> String {
    let raw_name = att.filename.trim();
    if raw_name.is_empty() {
        return att.original_filename();
    }
    let clean_ext = if att.ext.trim().is_empty() {
        String::new()
    } else if att.ext.starts_with('.') {
        att.ext.trim().to_ascii_lowercase()
    } else {
        format!(".{}", att.ext.trim().to_ascii_lowercase())
    };
    if !clean_ext.is_empty() && !raw_name.to_ascii_lowercase().ends_with(&clean_ext) {
        format!("{raw_name}{clean_ext}")
    } else {
        raw_name.to_string()
    }
}

fn post_reply_to_ids(post: &Post) -> Vec<String> {
    let mut ids = Vec::new();
    for target in post.extract_quote_targets() {
        let quoted_no = match target {
            QuoteTarget::Local(no) => Some(no),
            QuoteTarget::CrossThread {
                post_no: Some(no), ..
            } => Some(no),
            QuoteTarget::CrossThread { post_no: None, .. }
            | QuoteTarget::CrossBoard(_)
            | QuoteTarget::Url(_) => None,
        };
        if let Some(no) = quoted_no {
            let s = no.to_string();
            if !ids.contains(&s) {
                ids.push(s);
            }
        }
    }
    ids
}

fn post_to_agent_post(
    post: &Post,
    site: &ChanSite,
    board: &str,
    thread_no: u64,
    store: Option<&ArchiveStore>,
    include_raw_html: bool,
) -> AgentPost {
    let eff_board = post.effective_board(board);
    let media: Vec<AgentMediaItem> = post
        .effective_attachments()
        .iter()
        .map(|att| {
            let local_path = store.and_then(|s| {
                s.get_existing_attachment_media_for_post(
                    eff_board, thread_no, post.time, post.no, att,
                )
            });
            AgentMediaItem {
                url: att.resolved_original_url(site, eff_board),
                filename: attachment_display_filename(att),
                kind: media_kind_for_ext(&att.ext).to_string(),
                width: att.w,
                height: att.h,
                local_path,
            }
        })
        .collect();

    AgentPost {
        id: post.no.to_string(),
        parent_id: (post.resto > 0).then(|| post.resto.to_string()),
        reply_to_ids: post_reply_to_ids(post),
        author: post.clean_name(),
        subject: post.clean_sub().filter(|s| !s.trim().is_empty()),
        text: post.clean_com().unwrap_or_default(),
        raw_html: include_raw_html.then(|| post.com.clone()).flatten(),
        timestamp_unix: post.time as i64,
        url: Some(site.canonical_thread_uri(eff_board, thread_no, Some(post.no))),
        media,
        is_op: post.no == thread_no || post.resto == 0,
        score: None,
    }
}

fn catalog_thread_to_agent_post(
    ct: &CatalogThread,
    site: &ChanSite,
    board: &str,
    include_raw_html: bool,
) -> AgentPost {
    let eff_board = ct.effective_board(board);
    let mut media = Vec::new();
    if ct.has_file()
        && let Some(img_url) = ct.image_url(site, eff_board)
    {
        let ext = ct.ext.as_deref().unwrap_or(".jpg");
        let filename = match ct.filename.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(name) => {
                let dot_ext = if ext.starts_with('.') {
                    ext.to_ascii_lowercase()
                } else {
                    format!(".{}", ext.to_ascii_lowercase())
                };
                if name.to_ascii_lowercase().ends_with(&dot_ext) {
                    name.to_string()
                } else {
                    format!("{name}{dot_ext}")
                }
            }
            None => format!("{}{}", ct.tim.unwrap_or(ct.no), ext),
        };
        media.push(AgentMediaItem {
            url: img_url,
            filename,
            kind: media_kind_for_ext(ext).to_string(),
            width: ct.w,
            height: ct.h,
            local_path: None,
        });
    }

    let clean_sub = ct.clean_sub().trim();
    AgentPost {
        id: ct.no.to_string(),
        parent_id: None,
        reply_to_ids: Vec::new(),
        author: ct.name.clone(),
        subject: (!clean_sub.is_empty()).then(|| clean_sub.to_string()),
        text: ct.clean_com().to_string(),
        raw_html: include_raw_html.then(|| ct.com.clone()).flatten(),
        timestamp_unix: ct.time as i64,
        url: Some(site.canonical_thread_uri(eff_board, ct.no, None)),
        media,
        is_op: true,
        score: None,
    }
}

/// Implements `PluginAgentOps::agent_list_archives` for `ChanCore`.
pub(crate) fn agent_list_archives(
    ctx: &PluginContext,
    opts: &scry_plugin_sdk::PluginArchiveScanOptions,
) -> Result<Vec<AgentArchiveEntry>, String> {
    let settings = load_agent_settings(ctx);
    let store = build_archive_store(&settings, settings.site_registry.default_site.clone());
    if !store.has_archive_db() {
        return Ok(Vec::new());
    }
    let db = store
        .open_db()
        .map_err(|e| format!("Failed to open Chan archive database: {e}"))?;

    let query = opts
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty());
    let site_filter = opts
        .site_hint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let board_filter = opts
        .container_hint
        .as_deref()
        .map(|b| b.trim().trim_matches('/'))
        .filter(|b| !b.is_empty());

    let records = if let Some(q) = query {
        db.search_threads(q, board_filter, Some(ARCHIVE_QUERY_SCAN_CAP))
            .map_err(|e| format!("Failed to search Chan archive database: {e}"))?
    } else if opts.full_media_only {
        db.list_threads_filtered(
            site_filter,
            board_filter,
            Some(ARCHIVE_QUERY_SCAN_CAP),
            Some(0),
        )
        .map_err(|e| format!("Failed to list Chan archive database: {e}"))?
    } else {
        db.list_threads_filtered(site_filter, board_filter, Some(opts.max_rows), Some(0))
            .map_err(|e| format!("Failed to list Chan archive database: {e}"))?
    };

    let sliced: Vec<ArchivedThreadRecord> = records
        .into_iter()
        .filter(|rec| {
            (!opts.full_media_only || rec.is_fully_archived)
                && site_filter
                    .is_none_or(|want| rec.effective_site().eq_ignore_ascii_case(want))
                && board_filter.is_none_or(|want| {
                    rec.board
                        .trim_matches('/')
                        .eq_ignore_ascii_case(want)
                })
        })
        .take(opts.max_rows)
        .collect();

    let entries = sliced
        .into_iter()
        .map(|rec| {
            let folder_path = (!rec.folder_path.trim().is_empty()).then(|| {
                let p = PathBuf::from(rec.folder_path.trim());
                if p.is_absolute() {
                    p
                } else {
                    settings.storage_directory.join(p)
                }
            });
            let thumbnail_path = if rec.op_media_tim.is_some() || rec.has_thumbnail {
                let site_id = SiteId::parse(rec.effective_site())
                    .unwrap_or_else(|| settings.site_registry.default_site.clone());
                let site_store = build_archive_store(&settings, site_id);
                let op_post = rec.to_op_post();
                site_store.resolve_thread_thumbnail(&rec.board, rec.thread_no, &op_post)
            } else {
                None
            };
            AgentArchiveEntry {
                plugin_id: CHAN_PLUGIN_ID.to_string(),
                site: rec.effective_site().to_string(),
                container: rec.board.clone(),
                thread_id: rec.thread_no.to_string(),
                url: canonical_record_url(&settings, &rec),
                title: record_display_title(&rec),
                author: rec.author.clone(),
                timestamp_unix: rec.op_time as i64,
                replies_count: u64::from(rec.replies_count),
                is_full_media_archived: rec.is_fully_archived,
                folder_path,
                thumbnail_path,
            }
        })
        .collect();

    Ok(entries)
}

/// Implements `PluginCore::agent_search` for `ChanCore`.
pub(crate) fn agent_search(
    ctx: &PluginContext,
    opts: &AgentSearchOptions,
) -> Result<Vec<AgentSearchHit>, String> {
    let query = opts.query.trim();
    if query.is_empty() || opts.limit == 0 {
        return Ok(Vec::new());
    }

    let settings = load_agent_settings(ctx);
    let mut hits = Vec::new();

    if opts.scope.includes_archive() {
        let store = build_archive_store(&settings, settings.site_registry.default_site.clone());
        if store.has_archive_db() {
            let db = store
                .open_db()
                .map_err(|e| format!("Failed to open Chan archive database: {e}"))?;
            let board_filter = opts
                .target
                .as_deref()
                .map(ArchiveStore::clean_board)
                .filter(|b| !b.is_empty());
            let records = db
                .search_threads(query, board_filter.as_deref(), Some(opts.limit))
                .map_err(|e| format!("Failed to search Chan archive database: {e}"))?;
            for rec in records {
                hits.push(AgentSearchHit {
                    plugin_id: CHAN_PLUGIN_ID.to_string(),
                    source: "archive".to_string(),
                    url: canonical_record_url(&settings, &rec),
                    title: record_display_title(&rec),
                    snippet: record_snippet(&rec),
                    author: rec.author.clone(),
                    timestamp_unix: rec.op_time as i64,
                    replies_count: Some(u64::from(rec.replies_count)),
                    is_archived: true,
                    is_full_media_archived: rec.is_fully_archived,
                });
            }
        }
    }

    if opts.scope.includes_live()
        && let Some(raw_target) = opts.target.as_deref()
    {
        let clean_board = ArchiveStore::clean_board(raw_target);
        if !clean_board.is_empty() {
            let site = settings.default_site_config().clone();
            if can_fetch_live(ctx, &site) {
                let repo = build_agent_repository(ctx, &settings).for_site(&site.id);
                let board_for_task = clean_board.clone();
                let catalog = run_async_blocking(async move {
                    repo.client()
                        .fetch_catalog(&board_for_task, None)
                        .await
                        .map_err(|e| format!("Failed to fetch /{board_for_task}/ catalog: {e}"))
                })?;

                let matcher = CompiledTextMatcher::literal_case_insensitive(query);
                let store = build_archive_store(&settings, site.id.clone());
                for page in catalog {
                    for ct in page.threads {
                        if hits.len() >= opts.limit {
                            break;
                        }
                        let sub = ct.clean_sub();
                        let com = ct.clean_com();
                        let fname = ct.filename.as_deref().unwrap_or("");
                        if !matcher.matches_any(&[sub, com, fname]) {
                            continue;
                        }
                        let eff_board = ct.effective_board(&clean_board);
                        let title = if !sub.trim().is_empty() {
                            sub.trim().to_string()
                        } else {
                            let snip = truncate_snippet(com, 80);
                            if snip.is_empty() {
                                format!("/{eff_board}/ #{}", ct.no)
                            } else {
                                snip
                            }
                        };
                        let snippet = if !com.trim().is_empty() {
                            truncate_snippet(com, SNIPPET_MAX_CHARS)
                        } else {
                            truncate_snippet(sub, SNIPPET_MAX_CHARS)
                        };
                        let is_archived = store.find_thread_dir(eff_board, ct.no).is_some();
                        let is_full_media_archived =
                            is_archived && store.is_thread_fully_archived(eff_board, ct.no);
                        hits.push(AgentSearchHit {
                            plugin_id: CHAN_PLUGIN_ID.to_string(),
                            source: "live".to_string(),
                            url: site.canonical_thread_uri(eff_board, ct.no, None),
                            title,
                            snippet,
                            author: (!ct.name.trim().is_empty())
                                .then(|| ct.name.trim().to_string()),
                            timestamp_unix: ct.time as i64,
                            replies_count: ct.replies.map(u64::from),
                            is_archived,
                            is_full_media_archived,
                        });
                    }
                    if hits.len() >= opts.limit {
                        break;
                    }
                }
            }
        }
    }

    hits.truncate(opts.limit);
    Ok(hits)
}

/// Implements `PluginCore::agent_fetch` for `ChanCore`.
pub(crate) fn agent_fetch(
    ctx: &PluginContext,
    url: &str,
    opts: &AgentFetchOptions,
) -> Result<AgentDocument, String> {
    let settings = load_agent_settings(ctx);
    let (target, fragment_post) = settings
        .site_registry
        .parse_target_url_with_post(url, &settings.external_archives)
        .ok_or_else(|| format!("Unsupported or invalid Chan URL: '{url}'"))?;

    match target {
        SiteParsedTarget::Thread(tk) => {
            let site = settings
                .site_registry
                .site_for_route_str(tk.site.as_str())
                .clone();
            let board = ArchiveStore::clean_board(tk.board.as_str());
            let thread_no = tk.thread_no;
            let store = build_archive_store(&settings, site.id.clone());

            let local_thread = store.load_thread(&board, thread_no);
            let is_archived = local_thread.is_some();
            let is_full_media_archived =
                is_archived && store.is_thread_fully_archived(&board, thread_no);

            let thread = if let Some(t) = local_thread {
                t
            } else if can_fetch_live(ctx, &site) {
                let repo = build_agent_repository(ctx, &settings).for_site(&site.id);
                let board_for_task = board.clone();
                run_async_blocking(async move {
                    repo.client()
                        .fetch_thread(&board_for_task, thread_no, None)
                        .await
                        .map_err(|e| {
                            format!("Failed to fetch /{board_for_task}/thread/{thread_no}: {e}")
                        })
                })?
            } else {
                return Err(format!(
                    "Thread /{board}/{thread_no} is not in the local archive and live network access is disabled in sandboxed mode"
                ));
            };

            let title = thread.default_tab_title(&board, thread_no);
            let posts: Vec<AgentPost> = thread
                .posts
                .iter()
                .map(|p| {
                    post_to_agent_post(
                        p,
                        &site,
                        &board,
                        thread_no,
                        Some(&store),
                        opts.include_raw_html,
                    )
                })
                .collect();
            let (total_items, items) = opts.apply_to_posts(posts);

            Ok(AgentDocument {
                plugin_id: CHAN_PLUGIN_ID.to_string(),
                route_kind: "thread".to_string(),
                url: site.canonical_thread_uri(&board, thread_no, fragment_post),
                title,
                total_items,
                offset: opts.offset,
                limit: opts.limit,
                items,
                is_archived,
                is_full_media_archived,
            })
        }
        SiteParsedTarget::Catalog(bt) => {
            let site = settings
                .site_registry
                .site_for_route_str(bt.site.as_str())
                .clone();
            let board = ArchiveStore::clean_board(&bt.spec.as_route_code());
            if !can_fetch_live(ctx, &site) {
                return Err(format!(
                    "Live catalog fetch for /{board}/ is disabled in sandboxed mode"
                ));
            }
            let repo = build_agent_repository(ctx, &settings).for_site(&site.id);
            let board_for_task = board.clone();
            let catalog = run_async_blocking(async move {
                repo.client()
                    .fetch_catalog(&board_for_task, None)
                    .await
                    .map_err(|e| format!("Failed to fetch /{board_for_task}/ catalog: {e}"))
            })?;

            let posts: Vec<AgentPost> = catalog
                .iter()
                .flat_map(|page| page.threads.iter())
                .map(|ct| catalog_thread_to_agent_post(ct, &site, &board, opts.include_raw_html))
                .collect();
            let (total_items, items) = opts.apply_to_posts(posts);

            Ok(AgentDocument {
                plugin_id: CHAN_PLUGIN_ID.to_string(),
                route_kind: "catalog".to_string(),
                url: site.canonical_catalog_uri(&board),
                title: format!("/{board}/ - Catalog"),
                total_items,
                offset: opts.offset,
                limit: opts.limit,
                items,
                is_archived: false,
                is_full_media_archived: false,
            })
        }
        SiteParsedTarget::Board { target: bt, page } => {
            let site = settings
                .site_registry
                .site_for_route_str(bt.site.as_str())
                .clone();
            let board = ArchiveStore::clean_board(&bt.spec.as_route_code());
            if !can_fetch_live(ctx, &site) {
                return Err(format!(
                    "Live board index fetch for /{board}/ page {page} is disabled in sandboxed mode"
                ));
            }
            let repo = build_agent_repository(ctx, &settings).for_site(&site.id);
            let board_for_task = board.clone();
            let index = run_async_blocking(async move {
                repo.client()
                    .fetch_index_page(&board_for_task, page, None)
                    .await
                    .map_err(|e| format!("Failed to fetch /{board_for_task}/ page {page}: {e}"))
            })?;

            let posts: Vec<AgentPost> = index
                .threads
                .iter()
                .filter_map(|pt| pt.op())
                .map(|op| {
                    post_to_agent_post(op, &site, &board, op.no, None, opts.include_raw_html)
                })
                .collect();
            let (total_items, items) = opts.apply_to_posts(posts);

            let title = if page <= 1 {
                format!("/{board}/ - Board")
            } else {
                format!("/{board}/ - Page {page}")
            };
            Ok(AgentDocument {
                plugin_id: CHAN_PLUGIN_ID.to_string(),
                route_kind: "board".to_string(),
                url: site.canonical_board_uri(&board, page),
                title,
                total_items,
                offset: opts.offset,
                limit: opts.limit,
                items,
                is_archived: false,
                is_full_media_archived: false,
            })
        }
        SiteParsedTarget::ArchivePost {
            site: site_id,
            board,
            post_no,
        } => {
            let clean_board = ArchiveStore::clean_board(board.as_str());
            let store = build_archive_store(&settings, site_id.clone());
            let local_thread_no = store.lookup_thread_no_for_post(&clean_board, post_no);
            let site = settings
                .site_registry
                .site_for_route_str(site_id.as_str())
                .clone();
            if let Some(resolved_thread_no) = local_thread_no {
                let canonical =
                    site.canonical_thread_uri(&clean_board, resolved_thread_no, Some(post_no));
                return agent_fetch(ctx, &canonical, opts);
            }
            Err(format!(
                "Archive post /{clean_board}/{post_no} could not be resolved to a local thread"
            ))
        }
        SiteParsedTarget::Archive { .. } => Err(
            "Use archive listing (`agent_list_archives`) to enumerate local Chan archives"
                .to_string(),
        ),
    }
}

/// Implements `PluginCore::agent_save_media` for `ChanCore`.
pub(crate) fn agent_save_media(
    ctx: &PluginContext,
    url: &str,
    post_id: Option<&str>,
    attachment_idx: usize,
    output: Option<&Path>,
) -> Result<AgentSaveMediaResult, String> {
    let settings = load_agent_settings(ctx);
    let (target, fragment_post) = settings
        .site_registry
        .parse_target_url_with_post(url, &settings.external_archives)
        .ok_or_else(|| format!("Unsupported or invalid Chan URL: '{url}'"))?;

    let tk = match target {
        SiteParsedTarget::Thread(tk) => tk,
        _ => {
            return Err(format!(
                "Expected a Chan thread or post URL for media export, got '{url}'"
            ));
        }
    };

    let site = settings
        .site_registry
        .site_for_route_str(tk.site.as_str())
        .clone();
    let board = ArchiveStore::clean_board(tk.board.as_str());
    let thread_no = tk.thread_no;
    let store = build_archive_store(&settings, site.id.clone());

    let explicit_post_no = match post_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let digits = raw.trim_start_matches('#').trim_start_matches('p');
            Some(
                digits
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid post_id '{raw}'"))?,
            )
        }
        None => fragment_post,
    };

    let thread = if let Some(t) = store.load_thread(&board, thread_no) {
        t
    } else if can_fetch_live(ctx, &site) {
        let repo = build_agent_repository(ctx, &settings).for_site(&site.id);
        let board_for_task = board.clone();
        run_async_blocking(async move {
            repo.client()
                .fetch_thread(&board_for_task, thread_no, None)
                .await
                .map_err(|e| format!("Failed to fetch /{board_for_task}/thread/{thread_no}: {e}"))
        })?
    } else {
        return Err(format!(
            "Thread /{board}/{thread_no} is not in the local archive and live network access is disabled in sandboxed mode"
        ));
    };

    let post = match explicit_post_no {
        Some(target_no) => thread
            .posts
            .iter()
            .find(|p| p.no == target_no)
            .ok_or_else(|| format!("Post #{target_no} not found in /{board}/{thread_no}"))?,
        None => thread
            .posts
            .iter()
            .find(|p| p.no == thread_no)
            .or_else(|| thread.posts.first())
            .ok_or_else(|| format!("Thread /{board}/{thread_no} contains no posts"))?,
    };

    let attachments = post.effective_attachments();
    let att = attachments.get(attachment_idx).ok_or_else(|| {
        format!(
            "Post #{} has {} attachment(s); attachment index {} is out of range",
            post.no,
            attachments.len(),
            attachment_idx
        )
    })?;

    let eff_board = post.effective_board(&board);
    let source_url = att.resolved_original_url(&site, eff_board);
    let expected_digest = ChanClient::expected_original_digest_for_attachment(att);
    let declared_ext = Some(att.ext.as_str()).filter(|e| !e.trim().is_empty());

    let bytes = if let Some(local_path) = store.get_existing_attachment_media_for_post(
        eff_board, thread_no, post.time, post.no, att,
    ) {
        std::fs::read(&local_path).map_err(|e| {
            format!(
                "Failed to read archived media file {}: {e}",
                local_path.display()
            )
        })?
    } else if can_fetch_live(ctx, &site) {
        let repo = build_agent_repository(ctx, &settings).for_site(&site.id);
        let url_for_task = source_url.clone();
        let ext_owned = declared_ext.map(str::to_string);
        let archive_domain = post.archive_source_domain.clone();
        let digest_owned = expected_digest.clone();
        run_async_blocking(async move {
            repo.client()
                .fetch_verified_original_bytes(
                    &url_for_task,
                    ext_owned.as_deref(),
                    archive_domain.as_deref(),
                    digest_owned.as_ref(),
                )
                .await
                .map_err(|e| format!("Failed to fetch original media from {url_for_task}: {e}"))
        })?
    } else {
        return Err(format!(
            "Attachment {} for post #{} is not cached locally and live network access is disabled in sandboxed mode",
            attachment_idx, post.no
        ));
    };

    verify_attachment_payload(&bytes, declared_ext, expected_digest.as_ref())
        .map_err(|e| format!("Media payload verification failed: {e}"))?;

    let suggested_name = sanitize_saved_media_filename(&attachment_display_filename(att));
    let saved_path = match output {
        Some(dest) => write_saved_media_to_path(dest, &bytes)?,
        None => write_saved_media_unique(&ctx.saved_media_dir, &suggested_name, &bytes)?,
    };

    Ok(AgentSaveMediaResult {
        plugin_id: CHAN_PLUGIN_ID.to_string(),
        source_url,
        saved_path,
        bytes: bytes.len(),
        sha256: sha256_hex(&bytes),
    })
}

/// Implements silent `PluginCore::agent_archive_thread` for `ChanCore` (never writes to stdout).
pub(crate) fn agent_archive_thread(
    ctx: &PluginContext,
    url: &str,
) -> Result<AgentArchiveEntry, String> {
    let settings = load_agent_settings(ctx);
    let url_owned = url.to_string();
    let is_sandboxed = ctx.is_sandboxed;
    let default_ua = ctx.default_user_agent.clone();
    let cookie_file = ctx.plugin_data_dir.join("cookies.json");
    let summary = run_async_blocking(async move {
        crate::cli::run_cli_download_with_options(
            crate::cli::CliArgs {
                command: Some(crate::cli::CliCommand::Download { target: url_owned }),
                config_file: None,
                directory: None,
                private: false,
            },
            Some(settings),
            &crate::cli::CliExecutionOptions {
                cookie_file: Some(cookie_file),
                shell_default_user_agent: Some(default_ua),
                is_sandboxed,
                ..Default::default()
            },
        )
        .await
    })?;
    Ok(AgentArchiveEntry {
        plugin_id: CHAN_PLUGIN_ID.to_string(),
        site: "4chan".to_string(),
        container: summary.board.clone(),
        thread_id: summary.thread_no.to_string(),
        url: url.to_string(),
        title: format!("/{}/{}", summary.board, summary.thread_no),
        author: None,
        timestamp_unix: scry_plugin_sdk::current_unix_timestamp() as i64,
        replies_count: summary.post_count.saturating_sub(1) as u64,
        is_full_media_archived: true,
        folder_path: Some(summary.archive_dir),
        thumbnail_path: None,
    })
}

/// Implements `PluginCore::delete_archive_entry` for `ChanCore`.
pub(crate) fn delete_archive_entry(
    ctx: &PluginContext,
    site: &str,
    container: &str,
    thread_id: &str,
) -> Result<(), String> {
    let thread_no = thread_id
        .trim()
        .parse::<u64>()
        .map_err(|_| format!("Invalid Chan thread ID '{thread_id}'"))?;
    let settings = load_agent_settings(ctx);
    let site_id = SiteId::parse(site).unwrap_or_else(SiteId::four_chan);
    let store = build_archive_store(&settings, site_id);
    store.delete_thread_for_site(site, container, thread_no);
    Ok(())
}

/// Implements `PluginCore::rescan_archive` for `ChanCore`.
pub(crate) fn rescan_archive(ctx: &PluginContext, clean_rebuild: bool) -> Result<String, String> {
    let settings = load_agent_settings(ctx);
    let store = build_archive_store(&settings, settings.site_registry.default_site.clone());
    let report = store.rescan_archive(clean_rebuild)?;
    let verb = if clean_rebuild {
        "Rebuilt archive DB"
    } else {
        "Rescanned archive"
    };
    Ok(format!(
        "{verb}: {} thread(s) indexed ({} inserted, {} updated)",
        report.threads_found, report.threads_inserted, report.threads_updated
    ))
}

#[cfg(test)]
mod tests {
    use scry_core::TestSandbox;
    use scry_plugin_sdk::{
        AgentFetchOptions, AgentSearchOptions, AgentSearchScope,
        PluginCore, ShellProfile,
    };

    use crate::core::ChanCore;
    use crate::model::archive_store::ArchiveStore;

    const MINIMAL_VALID_PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, b'I', b'D', b'A', b'T', 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, b'I',
        b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ];

    fn seed_archived_chan_sandbox(name: &str) -> (TestSandbox, scry_plugin_sdk::PluginContext) {
        let sandbox = TestSandbox::new(name);
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
        let ctx = profile.plugin_context("chan");
        let storage_dir = ctx.default_data_subdir("storage");

        // Thread 1: /g/5005 with valid PNG media on OP (fully archived) + 2 replies
        let t1_dir = storage_dir
            .join("4chan")
            .join("g")
            .join("2024-03")
            .join("5005");
        std::fs::create_dir_all(t1_dir.join("thumbnails")).expect("create t1 dirs");
        let t1_json = r##"{
            "posts": [
                {
                    "no": 5005,
                    "resto": 0,
                    "time": 1710000000,
                    "name": "RustDev",
                    "sub": "Rust Systems Thread",
                    "com": "Check out this &gt;benchmark<br>for async runtime",
                    "tim": 1710000000123,
                    "ext": ".png",
                    "filename": "bench_chart",
                    "w": 1,
                    "h": 1,
                    "fsize": 67
                },
                {
                    "no": 5006,
                    "resto": 5005,
                    "time": 1710000100,
                    "name": "Anonymous",
                    "com": "<a href=\"#p5005\" class=\"quotelink\">&gt;&gt;5005</a><br>Nice numbers!"
                },
                {
                    "no": 5007,
                    "resto": 5005,
                    "time": 1710000200,
                    "name": "Anonymous",
                    "com": "<a href=\"#p5006\" class=\"quotelink\">&gt;&gt;5006</a><br>Agreed, very fast."
                }
            ]
        }"##;
        std::fs::write(t1_dir.join("thread.json"), t1_json).expect("write t1 thread.json");
        std::fs::write(t1_dir.join("1710000000123.png"), MINIMAL_VALID_PNG)
            .expect("write t1 original png");
        std::fs::write(
            t1_dir.join("thumbnails").join("1710000000123s.jpg"),
            MINIMAL_VALID_PNG,
        )
        .expect("write t1 thumb");

        // Thread 2: /v/7001 without original media (not fully archived)
        let t2_dir = storage_dir
            .join("4chan")
            .join("v")
            .join("2024-03")
            .join("7001");
        std::fs::create_dir_all(t2_dir.join("thumbnails")).expect("create t2 dirs");
        let t2_json = r#"{
            "posts": [
                {
                    "no": 7001,
                    "resto": 0,
                    "time": 1710001000,
                    "name": "Anon",
                    "sub": "Retro Gaming General",
                    "com": "Favorite handheld console?",
                    "tim": 1710001000999,
                    "ext": ".png",
                    "filename": "handheld",
                    "w": 640,
                    "h": 480,
                    "fsize": 12345
                }
            ]
        }"#;
        std::fs::write(t2_dir.join("thread.json"), t2_json).expect("write t2 thread.json");

        // Index both threads into archive.db via ArchiveStore rescan
        let store = ArchiveStore::new(&storage_dir);
        let report = store.rescan_archive(false).expect("scan archive");
        assert_eq!(report.threads_found, 2);
        assert!(store.is_thread_fully_archived("g", 5005));
        assert!(!store.is_thread_fully_archived("v", 7001));

        (sandbox, ctx)
    }

    #[test]
    fn test_agent_list_archives_filters_paginates_and_builds_canonical_urls() {
        let (_sandbox, ctx) = seed_archived_chan_sandbox("chan_agent_list_archives");
        let core = ChanCore::new();
        let ops = core.agent_ops().expect("chan agent_ops");

        // All archives
        let all = ops
            .agent_list_archives(&ctx, &scry_plugin_sdk::PluginArchiveScanOptions::default())
            .expect("list all archives");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].plugin_id, "chan");
        assert!(all.iter().any(|e| {
            e.container == "g"
                && e.thread_id == "5005"
                && e.url == "https://boards.4chan.org/g/thread/5005"
                && e.title == "Rust Systems Thread"
                && e.is_full_media_archived
                && e.replies_count == 2
        }));

        // full_media_only filter
        let full_only = ops
            .agent_list_archives(
                &ctx,
                &scry_plugin_sdk::PluginArchiveScanOptions {
                    full_media_only: true,
                    ..Default::default()
                },
            )
            .expect("list full media archives");
        assert_eq!(full_only.len(), 1);
        assert_eq!(full_only[0].thread_id, "5005");

        // query filter
        let queried = ops
            .agent_list_archives(
                &ctx,
                &scry_plugin_sdk::PluginArchiveScanOptions {
                    query: Some("handheld".to_string()),
                    ..Default::default()
                },
            )
            .expect("query archives");
        assert_eq!(queried.len(), 1);
        assert_eq!(queried[0].container, "v");
        assert_eq!(queried[0].thread_id, "7001");

        // max_rows cap
        let capped = ops
            .agent_list_archives(
                &ctx,
                &scry_plugin_sdk::PluginArchiveScanOptions {
                    max_rows: 1,
                    ..Default::default()
                },
            )
            .expect("capped archives");
        assert_eq!(capped.len(), 1);
    }

    #[test]
    fn test_agent_search_archive_scope_and_board_target_filter() {
        let (_sandbox, ctx) = seed_archived_chan_sandbox("chan_agent_search");
        let core = ChanCore::new();
        let ops = core.agent_ops().expect("chan agent_ops");

        let hits = ops
            .agent_search(
                &ctx,
                &AgentSearchOptions {
                    query: "Rust".to_string(),
                    scope: AgentSearchScope::Archive,
                    plugin: Some("chan".to_string()),
                    target: Some("g".to_string()),
                    limit: 10,
                },
            )
            .expect("search archive");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].plugin_id, "chan");
        assert_eq!(hits[0].source, "archive");
        assert_eq!(hits[0].url, "https://boards.4chan.org/g/thread/5005");
        assert_eq!(hits[0].title, "Rust Systems Thread");
        assert!(hits[0].is_archived);
        assert!(hits[0].is_full_media_archived);

        // Wrong board target returns empty
        let wrong_board = ops
            .agent_search(
                &ctx,
                &AgentSearchOptions {
                    query: "Rust".to_string(),
                    scope: AgentSearchScope::Archive,
                    plugin: Some("chan".to_string()),
                    target: Some("v".to_string()),
                    limit: 10,
                },
            )
            .expect("search wrong board");
        assert!(wrong_board.is_empty());
    }

    #[test]
    fn test_agent_fetch_local_archived_thread_with_pagination_and_media_only() {
        let (_sandbox, ctx) = seed_archived_chan_sandbox("chan_agent_fetch");
        let core = ChanCore::new();
        let ops = core.agent_ops().expect("chan agent_ops");

        // Full fetch
        let doc = ops
            .agent_fetch(
                &ctx,
                "https://boards.4chan.org/g/thread/5005",
                &AgentFetchOptions::default(),
            )
            .expect("fetch archived thread");
        assert_eq!(doc.plugin_id, "chan");
        assert_eq!(doc.route_kind, "thread");
        assert_eq!(doc.url, "https://boards.4chan.org/g/thread/5005");
        assert!(doc.is_archived);
        assert!(doc.is_full_media_archived);
        assert_eq!(doc.total_items, 3);
        assert_eq!(doc.items.len(), 3);

        // OP checks
        let op = &doc.items[0];
        assert_eq!(op.id, "5005");
        assert!(op.is_op);
        assert_eq!(op.author, "RustDev");
        assert_eq!(op.subject.as_deref(), Some("Rust Systems Thread"));
        assert!(op.text.contains(">benchmark"));
        assert!(op.raw_html.is_none());
        assert_eq!(op.media.len(), 1);
        assert_eq!(op.media[0].kind, "image");
        assert_eq!(op.media[0].filename, "bench_chart.png");
        assert!(
            op.media[0]
                .local_path
                .as_ref()
                .is_some_and(|p| p.ends_with("1710000000123.png")),
            "expected local_path to resolve archived original media"
        );

        // Reply quote extraction
        assert_eq!(doc.items[1].id, "5006");
        assert_eq!(doc.items[1].parent_id.as_deref(), Some("5005"));
        assert_eq!(doc.items[1].reply_to_ids, vec!["5005".to_string()]);
        assert_eq!(doc.items[2].reply_to_ids, vec!["5006".to_string()]);

        // Limit + offset pagination
        let sliced = ops
            .agent_fetch(
                &ctx,
                "/g/5005",
                &AgentFetchOptions {
                    limit: Some(1),
                    offset: 1,
                    ..Default::default()
                },
            )
            .expect("fetch paged");
        assert_eq!(sliced.total_items, 3);
        assert_eq!(sliced.offset, 1);
        assert_eq!(sliced.limit, Some(1));
        assert_eq!(sliced.items.len(), 1);
        assert_eq!(sliced.items[0].id, "5006");

        // media_only filter
        let media_only = ops
            .agent_fetch(
                &ctx,
                "/g/5005",
                &AgentFetchOptions {
                    media_only: true,
                    ..Default::default()
                },
            )
            .expect("fetch media_only");
        assert_eq!(media_only.total_items, 1);
        assert_eq!(media_only.items.len(), 1);
        assert_eq!(media_only.items[0].id, "5005");
    }

    #[test]
    fn test_agent_save_media_from_local_archive_into_saved_media() {
        let (_sandbox, ctx) = seed_archived_chan_sandbox("chan_agent_save_media");
        let core = ChanCore::new();
        let ops = core.agent_ops().expect("chan agent_ops");

        let res = ops
            .agent_save_media(
                &ctx,
                "https://boards.4chan.org/g/thread/5005",
                Some("5005"),
                0,
                None,
            )
            .expect("save archived media");
        assert_eq!(res.plugin_id, "chan");
        assert!(res.source_url.ends_with("/g/1710000000123.png"));
        assert!(res.saved_path.starts_with(&ctx.saved_media_dir));
        assert!(res.saved_path.exists());
        assert_eq!(res.bytes, MINIMAL_VALID_PNG.len());
        assert_eq!(res.sha256, scry_plugin_sdk::sha256_hex(MINIMAL_VALID_PNG));
        assert_eq!(
            std::fs::read(&res.saved_path).expect("read saved media"),
            MINIMAL_VALID_PNG
        );
    }
}
