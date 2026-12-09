//! Toolkit-free CLI subcommands (`import-cookies`, `download`, `screenshot`) for `RedditPlugin`.

use std::path::PathBuf;

use scry_core::{
    ArchiveSettings, CardWidthMode, MediaExpansionMode, PluginCliSubcommand,
    ScreenshotCaptureScope, ScreenshotFilenameContext, ScreenshotStorageMode, TimestampDisplayMode,
};
use scry_runtime::cookies::SharedCookieStore;
use scry_runtime::{
    CookieCliTarget, IMPORT_COOKIES_SYNOPSIS, MediaStore, PluginContext, SharedPrivateBytes,
    UnifiedImportCookiesArgs, execute_import_cookies_cli_on_targets, parse_import_cookies_cli_args,
};

use crate::client::{DEFAULT_REDDIT_BASE_URL, RedditClient, reddit_cookie_domain_specs};
use crate::core::{
    REDDIT_PLUGIN_ID, RedditCore, RedditScreenshotJob, RedditTabSession,
    reddit_card_filename_item_id, reddit_media_key,
};
use crate::model::route::RedditRoute;
use crate::model::settings::{DEFAULT_REDDIT_USER_AGENT, RedditSettings, RedditThreadViewMode};
use crate::store::RedditStore;

pub const REDDIT_CLI_SUBCOMMAND_SPECS: &[PluginCliSubcommand] = &[
    PluginCliSubcommand {
        name: "import-cookies",
        args_synopsis: IMPORT_COOKIES_SYNOPSIS,
        summary: "Import .reddit.com browser session cookies into RedditPlugin's isolated cookies.json",
    },
    PluginCliSubcommand {
        name: "download",
        args_synopsis: "<URL>",
        summary: "Archive a Reddit thread plus verified full-resolution media into RedditStore",
    },
    PluginCliSubcommand {
        name: "screenshot",
        args_synopsis: "<URL> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]",
        summary: "Render a Reddit thread, subreddit, user profile, or search stream to a chrome-free PNG screenshot",
    },
];

pub type ImportCookiesCliArgs = UnifiedImportCookiesArgs;

pub fn reddit_cli_invocation_prefix(ctx: &PluginContext) -> String {
    if ctx.is_standalone {
        ctx.app_id.clone()
    } else {
        format!("{} {}", ctx.app_id, ctx.plugin_id)
    }
}

pub fn parse_import_cookies_args(args: &[String]) -> Result<ImportCookiesCliArgs, String> {
    parse_import_cookies_args_with_prefix(args, None)
}

fn parse_import_cookies_args_with_prefix(
    args: &[String],
    cli_prefix: Option<&str>,
) -> Result<ImportCookiesCliArgs, String> {
    let parsed = parse_import_cookies_cli_args(args, true)?;
    if parsed.help_requested {
        return Err(match cli_prefix {
            Some(prefix) => format!("Usage: {prefix} import-cookies {IMPORT_COOKIES_SYNOPSIS}"),
            None => format!("Usage: scry reddit import-cookies {IMPORT_COOKIES_SYNOPSIS}"),
        });
    }
    Ok(parsed)
}

pub fn execute_reddit_cli(ctx: &PluginContext, subcommand: &str, args: &[String]) -> Result<(), i32> {
    execute_reddit_cli_with_base_url(ctx, DEFAULT_REDDIT_BASE_URL, subcommand, args)
}

pub fn execute_reddit_cli_with_base_url(
    ctx: &PluginContext,
    base_url: &str,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    match subcommand {
        "import-cookies" => execute_import_cookies(ctx, args),
        "download" => execute_download(ctx, base_url, args),
        "screenshot" => crate::execute_reddit_cli_screenshot_only(ctx, base_url, args),
        _ => {
            eprintln!("Unknown Reddit CLI subcommand: {subcommand}");
            Err(1)
        }
    }
}

fn load_reddit_settings(ctx: &PluginContext) -> RedditSettings {
    std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<RedditSettings>(&raw).ok())
        .unwrap_or_default()
}

fn effective_reddit_user_agent(settings: &RedditSettings, ctx: &PluginContext) -> String {
    let trimmed = settings.user_agent.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else if !ctx.default_user_agent.trim().is_empty() {
        ctx.default_user_agent.trim().to_string()
    } else {
        DEFAULT_REDDIT_USER_AGENT.to_string()
    }
}

fn execute_import_cookies(ctx: &PluginContext, args: &[String]) -> Result<(), i32> {
    let cli_prefix = reddit_cli_invocation_prefix(ctx);
    let parsed = match parse_import_cookies_args_with_prefix(args, Some(&cli_prefix)) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{msg}");
            return Err(1);
        }
    };

    let cookie_path = ctx.plugin_data_dir.join("cookies.json");
    let store = SharedCookieStore::load_from_path(
        &cookie_path,
        "reddit.com",
        &reddit_cookie_domain_specs(),
    );
    let target = CookieCliTarget {
        plugin_id: ctx.plugin_id.clone(),
        store: store.clone(),
        domain_specs: store.domain_specs(),
    };
    let summary = match execute_import_cookies_cli_on_targets(
        &parsed,
        &ctx.cookie_import_source,
        ctx.is_sandboxed,
        false,
        &[target],
    ) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("{err}");
            return Err(1);
        }
    };
    for diag in &summary.diagnostics {
        eprintln!("Note: {diag}");
    }
    if summary.imported_count == 0 {
        eprintln!("No valid .reddit.com session cookies found to import.");
        return Err(1);
    }

    tracing::info!(
        imported_count = summary.imported_count,
        path = %cookie_path.display(),
        "imported .reddit.com session cookies"
    );
    println!(
        "Imported {} .reddit.com session cookie(s) into {}",
        summary.imported_count,
        cookie_path.display()
    );
    Ok(())
}

fn parse_download_route_arg(cli_prefix: &str, args: &[String]) -> Result<RedditRoute, String> {
    if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        return Err(format!("Usage: {cli_prefix} download <URL>"));
    }
    let Some(raw_url) = args
        .iter()
        .find(|a| !a.starts_with('-'))
        .map(String::as_str)
    else {
        return Err(format!(
            "Missing <URL> argument. Usage: {cli_prefix} download <URL>"
        ));
    };
    match RedditRoute::parse(raw_url) {
        Some(route @ RedditRoute::Thread { .. }) => Ok(route),
        Some(_) => Err(format!(
            "Expected a Reddit thread URL (e.g. https://www.reddit.com/r/<sub\u{003e}/comments/<id>/), got: {raw_url}"
        )),
        None => Err(format!("Unrecognized Reddit URL: {raw_url}")),
    }
}

fn execute_download(ctx: &PluginContext, base_url: &str, args: &[String]) -> Result<(), i32> {
    let cli_prefix = reddit_cli_invocation_prefix(ctx);
    let route = match parse_download_route_arg(&cli_prefix, args) {
        Ok(r) => r,
        Err(msg) => {
            eprintln!("{msg}");
            return Err(1);
        }
    };

    let settings = load_reddit_settings(ctx);
    let ua = effective_reddit_user_agent(&settings, ctx);
    let data_dir = settings
        .custom_data_dir
        .clone()
        .unwrap_or_else(|| ctx.plugin_data_dir.clone());
    let rolling_dir = ctx.rolling_cache_dir.clone();
    let cookie_path = ctx.plugin_data_dir.join("cookies.json");
    let is_sandboxed = ctx.is_sandboxed;
    let base_url_owned = base_url.to_string();

    let join_res = std::thread::spawn(move || -> Result<(String, usize, PathBuf), String> {
        let cookies = SharedCookieStore::load_from_path(
            &cookie_path,
            "reddit.com",
            &reddit_cookie_domain_specs(),
        );
        let client = RedditClient::with_base_url(
            base_url_owned,
            cookies,
            settings.request_interval_ms,
            settings.enforce_rate_limits,
        );
        client.set_sandboxed(is_sandboxed);
        let store = RedditStore::new_with_rolling_dir(data_dir, rolling_dir);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to build Tokio runtime: {e}"))?;

        let tree = rt
            .block_on(client.fetch_thread(&route, &ua, false, false))
            .map_err(|e| e.to_string())?;

        let now = chrono::Utc::now().timestamp();
        let media_urls = RedditCore::collect_full_media_urls_for_tree(&tree);
        let mut all_media_ok = true;
        for url in &media_urls {
            if store.has_persisted_media(url) {
                continue;
            }
            match rt.block_on(client.fetch_media_bytes(url, &ua)) {
                Ok(bytes) => {
                    if let Err(err) = store.persist_verified_image_for_submission(
                        Some(&tree.submission.id),
                        url,
                        &bytes,
                        now,
                    ) {
                        tracing::warn!(target: "scry::reddit", "Failed to archive media {url}: {err}");
                        all_media_ok = false;
                    }
                }
                Err(err) => {
                    tracing::warn!(target: "scry::reddit", "Failed to download media {url}: {err}");
                    all_media_ok = false;
                }
            }
        }

        let archive = settings.effective_archive(ArchiveSettings::default());
        store.save_thread(&tree, archive, true, all_media_ok, now)?;

        let comment_count = tree.flatten_chronological().len();
        Ok((
            tree.submission.id.clone(),
            comment_count,
            store.root_dir().to_path_buf(),
        ))
    })
    .join();

    match join_res {
        Ok(Ok((submission_id, comment_count, root_dir))) => {
            tracing::info!(
                submission_id = %submission_id,
                comment_count,
                dir = %root_dir.display(),
                "archived Reddit thread via CLI"
            );
            println!(
                "Archived Reddit thread {submission_id} ({comment_count} comment(s)) into {}",
                root_dir.display()
            );
            Ok(())
        }
        Ok(Err(msg)) => {
            tracing::error!(error = %msg, "Reddit thread CLI download failed");
            eprintln!("{msg}");
            Err(1)
        }
        Err(_) => {
            tracing::error!("Reddit thread CLI download worker panicked");
            eprintln!("Download worker thread terminated unexpectedly");
            Err(1)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenshotCliArgs {
    pub target: String,
    pub post_ids: Vec<String>,
    pub width: Option<u32>,
    pub expand_images: bool,
    pub output: Option<PathBuf>,
    pub clipboard: bool,
}

#[derive(Debug)]
pub struct PreparedRedditCliScreenshot {
    pub job: RedditScreenshotJob,
    pub private_bytes: SharedPrivateBytes,
    pub output_path: PathBuf,
    pub copy_to_clipboard: bool,
    pub card_count: usize,
}

pub fn parse_screenshot_cli_args(args: &[String]) -> Result<ScreenshotCliArgs, String> {
    parse_screenshot_cli_args_with_prefix(args, None)
}

fn parse_screenshot_cli_args_with_prefix(
    args: &[String],
    cli_prefix: Option<&str>,
) -> Result<ScreenshotCliArgs, String> {
    let synopsis =
        "<URL> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]";
    let usage_msg = || match cli_prefix {
        Some(prefix) => format!("Usage: {prefix} screenshot {synopsis}"),
        None => format!("Usage: scry reddit screenshot {synopsis}"),
    };

    let mut parsed = ScreenshotCliArgs::default();
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--posts" | "-p" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing post/comment IDs after --posts".to_string());
                };
                for part in next.split(',') {
                    let trimmed = part.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let id = trimmed.to_string();
                    if !parsed.post_ids.contains(&id) {
                        parsed.post_ids.push(id);
                    }
                }
                i += 1;
            }
            "--width" | "-w" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing pixel width after --width".to_string());
                };
                let w = next
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --width '{next}' (expected pixel integer)"))?;
                if !(240..=4096).contains(&w) {
                    return Err(format!("--width must be between 240 and 4096 (got {w})"));
                }
                parsed.width = Some(w);
                i += 1;
            }
            "--expand-images" => {
                parsed.expand_images = true;
            }
            "--output" | "-o" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing destination file path after -o/--output".to_string());
                };
                parsed.output = Some(PathBuf::from(next));
                i += 1;
            }
            "--clipboard" => {
                parsed.clipboard = true;
            }
            "-h" | "--help" => {
                return Err(usage_msg());
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for screenshot: {other}"));
            }
            pos => {
                if parsed.target.is_empty() {
                    parsed.target = pos.to_string();
                } else {
                    return Err(format!("Unexpected extra argument '{pos}'. {}", usage_msg()));
                }
            }
        }
        i += 1;
    }

    if parsed.target.trim().is_empty() {
        return Err(format!("Missing <URL> argument. {}", usage_msg()));
    }
    Ok(parsed)
}

pub fn prepare_reddit_cli_screenshot(
    ctx: &PluginContext,
    base_url: &str,
    args: &[String],
) -> Result<PreparedRedditCliScreenshot, String> {
    let cli_prefix = reddit_cli_invocation_prefix(ctx);
    let parsed = parse_screenshot_cli_args_with_prefix(args, Some(&cli_prefix))?;
    let route = RedditRoute::parse(&parsed.target)
        .ok_or_else(|| format!("Unrecognized Reddit URL: {}", parsed.target))?;

    let settings = load_reddit_settings(ctx);
    let ua = effective_reddit_user_agent(&settings, ctx);
    let data_dir = settings
        .custom_data_dir
        .clone()
        .unwrap_or_else(|| ctx.plugin_data_dir.clone());
    let rolling_dir = ctx.rolling_cache_dir.clone();
    let cookie_path = ctx.plugin_data_dir.join("cookies.json");
    let is_sandboxed = ctx.is_sandboxed;
    let base_url_owned = base_url.to_string();
    let route_cloned = route.clone();
    let settings_cloned = settings.clone();
    let expand_images = parsed.expand_images;
    let post_ids = parsed.post_ids.clone();

    struct PreparedWorkerPayload {
        tab_state: RedditTabSession,
        captured_cards: Vec<(String, crate::core::card_spec::RedditCardSpec)>,
        private_bytes: SharedPrivateBytes,
        archived_shots_dir: Option<PathBuf>,
    }

    let PreparedWorkerPayload {
        tab_state,
        captured_cards,
        private_bytes,
        archived_shots_dir,
    } = std::thread::spawn(move || -> Result<PreparedWorkerPayload, String> {
            let cookies = SharedCookieStore::load_from_path(
                &cookie_path,
                "reddit.com",
                &reddit_cookie_domain_specs(),
            );
            let client = RedditClient::with_base_url(
                base_url_owned,
                cookies,
                settings_cloned.request_interval_ms,
                settings_cloned.enforce_rate_limits,
            );
            client.set_sandboxed(is_sandboxed);
            let store = RedditStore::new_with_rolling_dir(data_dir, rolling_dir);

            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("Failed to build Tokio runtime: {e}"))?;

            let mut sess = RedditTabSession::new(route_cloned.clone());
            let mut archived_dir: Option<PathBuf> = None;

            match &route_cloned {
                RedditRoute::Thread { submission_id, .. } => {
                    let tree = if let Ok(Some(cached)) = store.load_thread(submission_id) {
                        if cached.archived {
                            archived_dir = Some(store.thread_screenshots_dir(submission_id));
                        }
                        cached.tree
                    } else {
                        rt.block_on(client.fetch_thread(&route_cloned, &ua, false, false))
                            .map_err(|e| e.to_string())?
                    };
                    sess.thread = Some(tree);
                }
                RedditRoute::Subreddit { .. }
                | RedditRoute::User { .. }
                | RedditRoute::Search { .. } => {
                    let cache_key = route_cloned.cache_key();
                    let page = if let Ok(Some(cached)) = store.load_listing(&cache_key) {
                        cached.page
                    } else {
                        rt.block_on(client.fetch_listing(&route_cloned, None, &ua, false, false))
                            .map_err(|e| e.to_string())?
                    };
                    sess.listing = Some(page);
                }
            }

            let all_cards = sess.project_cards_unfiltered_by_selection(
                &settings_cloned,
                TimestampDisplayMode::SystemTime,
            );

            let mut captured: Vec<(String, crate::core::card_spec::RedditCardSpec)> =
                if post_ids.is_empty() {
                    all_cards
                        .into_iter()
                        .filter(|(k, _)| !k.starts_with("more:"))
                        .collect()
                } else {
                    all_cards
                        .into_iter()
                        .filter(|(k, _)| {
                            let bare = k
                                .strip_prefix("sub:")
                                .or_else(|| k.strip_prefix("c:"))
                                .unwrap_or(k.as_str());
                            post_ids.iter().any(|wanted| {
                                wanted.eq_ignore_ascii_case(k)
                                    || wanted.eq_ignore_ascii_case(bare)
                            })
                        })
                        .collect()
                };

            if captured.is_empty() {
                return Err("No matching Reddit posts or comments found to screenshot".to_string());
            }

            let private_bytes = SharedPrivateBytes::default();
            let media_store = MediaStore::with_shared_private_bytes(private_bytes.clone());
            let single_card = captured.len() == 1;

            for (idx, (_, spec)) in captured.iter_mut().enumerate() {
                spec.is_focused = false;
                spec.is_selected = false;
                if single_card {
                    spec.nesting_depth = 0;
                }
                if let Some(grid) = spec.media_grid.as_mut() {
                    if expand_images {
                        grid.expansion_mode = MediaExpansionMode::Fit;
                        sess.stream
                            .set_media_expansion_mode(idx as u64, None, MediaExpansionMode::Fit);
                    }
                    for tile in &grid.tiles {
                        let target_url = if expand_images {
                            tile.full_key
                                .as_deref()
                                .unwrap_or(tile.thumb_key.as_str())
                        } else {
                            tile.thumb_key.as_str()
                        };
                        if target_url.is_empty() || sess.downloaded_media.contains_key(target_url) {
                            continue;
                        }
                        let persisted = [
                            store.media_path_for_url(target_url),
                            store.rolling_media_path_for_url(target_url),
                        ]
                        .into_iter()
                        .find_map(|p| std::fs::read(&p).ok());
                        let bytes_opt = persisted.or_else(|| {
                            rt.block_on(client.fetch_media_bytes(target_url, &ua)).ok()
                        });
                        if let Some(bytes) = bytes_opt
                            && !bytes.is_empty()
                        {
                            let key = reddit_media_key(0, expand_images, target_url);
                            media_store.store_ephemeral_bytes(
                                0,
                                if expand_images {
                                    scry_core::EphemeralMediaRole::FullOriginal
                                } else {
                                    scry_core::EphemeralMediaRole::Thumbnail
                                },
                                true,
                                &key,
                                bytes,
                            );
                            sess.downloaded_media.insert(target_url.to_string(), key);
                        }
                    }
                }
            }

            Ok(PreparedWorkerPayload {
                tab_state: sess,
                captured_cards: captured,
                private_bytes,
                archived_shots_dir: archived_dir,
            })
        },
    )
    .join()
    .map_err(|_| "Screenshot preparation worker thread terminated unexpectedly".to_string())??;

    let render_width = parsed
        .width
        .or(ctx.screenshot_render_width)
        .map(|w| (w as f32).clamp(240.0, 4096.0))
        .unwrap_or(960.0);
    let render_height = 720.0;

    let scope = if parsed.post_ids.is_empty() {
        ScreenshotCaptureScope::FullStream
    } else {
        ScreenshotCaptureScope::SelectedOrFocused
    };

    let item_ids: Vec<u64> = captured_cards
        .iter()
        .map(|(k, _)| reddit_card_filename_item_id(k))
        .collect();

    let author = tab_state
        .thread
        .as_ref()
        .map(|t| t.submission.author.clone())
        .or_else(|| {
            tab_state
                .listing
                .as_ref()
                .and_then(|p| p.submissions.first().map(|s| s.author.clone()))
        })
        .unwrap_or_default();

    let (collection, stream_slug) = match &route {
        RedditRoute::Subreddit { subreddit, sort, .. } => {
            (subreddit.clone(), sort.slug().to_string())
        }
        RedditRoute::Thread {
            subreddit,
            submission_id,
            ..
        } => (subreddit.clone(), submission_id.clone()),
        RedditRoute::User { username, tab, .. } => {
            ("user".to_string(), format!("{username}_{}", tab.slug()))
        }
        RedditRoute::Search {
            query, subreddit, ..
        } => (
            subreddit.clone().unwrap_or_else(|| "search".to_string()),
            scry_core::sanitize_filename_slug(query),
        ),
    };

    let mode_slug = if tab_state.thread.is_some() {
        match tab_state.effective_thread_view_mode(&settings) {
            RedditThreadViewMode::Threaded => "threaded",
            RedditThreadViewMode::Flat => "flat",
        }
    } else {
        "listing"
    };

    let fn_ctx = ScreenshotFilenameContext {
        plugin: REDDIT_PLUGIN_ID.to_string(),
        site: "reddit".to_string(),
        collection,
        stream: stream_slug,
        author,
        title: route.default_title(),
        mode: mode_slug.to_string(),
        scope,
        item_ids,
        is_container: false,
    };

    let output_path = if let Some(explicit) = parsed.output {
        explicit
    } else {
        let base_dir = if ctx.screenshot_storage_mode == ScreenshotStorageMode::RelativeToArchive
            && let Some(arch_dir) = archived_shots_dir
        {
            arch_dir
        } else {
            ctx.screenshots_directory.clone()
        };
        let filename = ctx.screenshot_filename_config.format_filename_now(&fn_ctx);
        base_dir.join(filename)
    };

    let card_count = captured_cards.len();
    let crop_to_content_width = settings.card_width_mode != CardWidthMode::Expand;

    let job = RedditScreenshotJob {
        tab_id: 0,
        tab_state,
        captured_cards,
        settings,
        is_private: false,
        render_width,
        render_height,
        font_scale: 1.0,
        crop_to_content_width,
        effective_theme: ctx.effective_theme.clone(),
    };

    Ok(PreparedRedditCliScreenshot {
        job,
        private_bytes,
        output_path,
        copy_to_clipboard: parsed.clipboard,
        card_count,
    })
}
