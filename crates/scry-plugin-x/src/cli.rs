use std::collections::HashSet;
use std::path::PathBuf;

use scry_core::{
    CardWidthMode, MediaExpansionMode, MediaKey, PluginCliSubcommand, ScreenshotCaptureScope,
    ScreenshotFilenameContext, ScreenshotStorageMode,
};
use scry_plugin_sdk::{
    CliScreenshotArgs, CliScreenshotCapabilities, CookieCliTarget, EndpointRateLimiter,
    IMPORT_COOKIES_SYNOPSIS, MediaStore, PluginContext, RequestPriority, SharedPrivateBytes,
    UnifiedImportCookiesArgs, clamp_cli_screenshot_width, cli_invocation_prefix,
    cli_screenshot_args_specify_width, execute_import_cookies_cli_on_targets,
    parse_cli_screenshot_args, parse_import_cookies_cli_args,
};

use crate::client::conversation::fetch_conversation_thread_with_priority;
use crate::client::graphql_ops::GraphQlOpsRegistry;
use crate::client::publish::publish_draft;
use crate::client::timelines::{
    fetch_bookmarks_timeline_with_priority, fetch_home_timeline_with_priority,
    fetch_list_timeline_with_priority, fetch_search_timeline_with_priority,
    fetch_user_profile_and_timeline_with_priority,
};
use crate::client::trends::{
    execute_trends_cli_command, fetch_explore_category_timeline_with_priority,
    fetch_regional_trends_with_locations_with_priority,
};
use crate::client::{XClient, XEndpoints};
use crate::core::{X_PLUGIN_ID, XScreenshotJob, XTabSession};
use crate::model::cookie_store::XCookieStore;
use crate::model::draft::{
    XDraft, XDraftAttachment, XDraftTarget, validate_draft_for_submission,
};
use crate::model::post::{ConversationDisplayMode, XMediaKind, XPost, XStreamItem, XSubKey};
use crate::model::route::{HomeTimelineMode, SearchTab, UserProfileTab, XRoute};
use crate::model::settings::XSettings;
use crate::model::store::{
    XStore, archive_thread_and_all_media, fetch_verified_image_bytes, now_unix_secs,
};
use crate::model::timeline::{TimelineData, TimelinePage, XUserProfile};

pub const X_CLI_SUBCOMMAND_SPECS: &[PluginCliSubcommand] = &[
    PluginCliSubcommand {
        name: "import-cookies",
        args_synopsis: IMPORT_COOKIES_SYNOPSIS,
        summary: "Import personal .x.com browser session cookies into XPlugin's isolated cookies.json",
    },
    PluginCliSubcommand {
        name: "download",
        args_synopsis: "<URL>",
        summary: "Archive an X ConversationThread plus verified :orig images and highest-bitrate .mp4 videos into PinnedArchive",
    },
    PluginCliSubcommand {
        name: "post",
        args_synopsis: "[--reply-to <URL|ID>] [--quote <URL|ID>] [--media <FILE>...] [--alt <TEXT>...] [--long-form] [<TEXT>]",
        summary: "Publish a new X post, reply, or quote post with optional chunked media uploads",
    },
    PluginCliSubcommand {
        name: "trends",
        args_synopsis: "[<LOCATION_OR_WOEID>]",
        summary: "Fetch regional trending topics across X's 467 WOEID TrendLocations",
    },
    PluginCliSubcommand {
        name: "screenshot",
        args_synopsis: "<URL_OR_ID> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]",
        summary: "Render an X post, thread, or timeline stream to a chrome-free PNG screenshot",
    },
];

pub type ImportCookiesCliArgs = UnifiedImportCookiesArgs;

pub const X_CLI_SCREENSHOT_TARGET_PLACEHOLDER: &str = "<URL_OR_ID>";

pub const X_CLI_SCREENSHOT_CAPABILITIES: CliScreenshotCapabilities = CliScreenshotCapabilities {
    supports_expand_images: true,
    supports_mode: false,
};

pub fn x_cli_invocation_prefix(ctx: &PluginContext) -> String {
    cli_invocation_prefix(ctx)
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
            None => format!(
                "Usage: scry x import-cookies {IMPORT_COOKIES_SYNOPSIS} (or: scry-x import-cookies {IMPORT_COOKIES_SYNOPSIS})"
            ),
        });
    }
    Ok(parsed)
}

pub fn execute_x_cli(ctx: &PluginContext, subcommand: &str, args: &[String]) -> Result<(), i32> {
    let default_endpoints = XEndpoints::default();
    execute_x_cli_with_endpoints(ctx, &default_endpoints, subcommand, args)
}

pub fn execute_x_cli_with_endpoints(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    execute_x_cli_with_endpoints_and_woeid(ctx, endpoints, 1, subcommand, args)
}

pub fn execute_x_cli_with_endpoints_and_woeid(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    default_woeid: u32,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    match subcommand {
        "import-cookies" => execute_import_cookies(ctx, args),
        "download" => execute_download(ctx, endpoints, args),
        "post" => execute_post(ctx, endpoints, args),
        "trends" => match execute_trends_cli_command(ctx, endpoints, default_woeid, args) {
            Ok(output) => {
                print!("{output}");
                Ok(())
            }
            Err(msg) => {
                eprintln!("{msg}");
                Err(1)
            }
        },
        "screenshot" => {
            crate::execute_x_cli_screenshot_only(ctx, endpoints, default_woeid, args)
        }
        _ => {
            eprintln!("Unknown X CLI subcommand: {subcommand}");
            Err(1)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostCliArgs {
    pub text: String,
    pub reply_to: Option<(u64, String)>,
    pub quote: Option<(u64, String)>,
    pub media_files: Vec<PathBuf>,
    pub alt_texts: Vec<String>,
    pub long_form: bool,
}

fn parse_status_ref(raw: &str) -> Result<(u64, String), String> {
    let trimmed = raw.trim();
    if let Ok(id) = trimmed.parse::<u64>() {
        return Ok((id, String::new()));
    }
    if let Some(XRoute::ConversationThread {
        status_id,
        author_hint,
    }) = XRoute::parse_claimed_url(trimmed)
    {
        return Ok((status_id, author_hint.unwrap_or_default()));
    }
    Err(format!(
        "Invalid status reference '{trimmed}' (expected numeric status ID or X post URL)"
    ))
}

pub fn parse_post_cli_args(args: &[String]) -> Result<PostCliArgs, String> {
    parse_post_cli_args_with_prefix(args, None)
}

fn parse_post_cli_args_with_prefix(
    args: &[String],
    cli_prefix: Option<&str>,
) -> Result<PostCliArgs, String> {
    let mut parsed = PostCliArgs::default();
    let mut text_parts: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--reply-to" | "-r" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing status URL or ID after --reply-to".to_string());
                };
                parsed.reply_to = Some(parse_status_ref(next)?);
                i += 1;
            }
            "--quote" | "-q" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing status URL or ID after --quote".to_string());
                };
                parsed.quote = Some(parse_status_ref(next)?);
                i += 1;
            }
            "--media" | "-m" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing file path after --media".to_string());
                };
                parsed.media_files.push(PathBuf::from(next));
                i += 1;
            }
            "--alt" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing alt-text string after --alt".to_string());
                };
                parsed.alt_texts.push(next.clone());
                i += 1;
            }
            "--text" | "-t" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing post text after --text".to_string());
                };
                text_parts.push(next.clone());
                i += 1;
            }
            "--long-form" => {
                parsed.long_form = true;
            }
            "-h" | "--help" => {
                let synopsis =
                    "[--reply-to <URL|ID>] [--quote <URL|ID>] [--media <FILE>...] [--alt <TEXT>...] [--long-form] [<TEXT>]";
                return Err(match cli_prefix {
                    Some(prefix) => format!("Usage: {prefix} post {synopsis}"),
                    None => format!("Usage: scry x post {synopsis} (or: scry-x post {synopsis})"),
                });
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for post: {other}"));
            }
            positional => {
                text_parts.push(positional.to_string());
            }
        }
        i += 1;
    }

    if parsed.reply_to.is_some() && parsed.quote.is_some() {
        return Err("Cannot combine --reply-to and --quote in the same command".to_string());
    }
    parsed.text = text_parts.join(" ");
    Ok(parsed)
}

fn execute_post(ctx: &PluginContext, endpoints: &XEndpoints, args: &[String]) -> Result<(), i32> {
    let cli_prefix = x_cli_invocation_prefix(ctx);
    let parsed = match parse_post_cli_args_with_prefix(args, Some(&cli_prefix)) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{msg}");
            return Err(1);
        }
    };

    let target = if let Some((status_id, author_handle)) = parsed.reply_to {
        XDraftTarget::Reply {
            status_id,
            author_handle,
        }
    } else if let Some((status_id, author_handle)) = parsed.quote {
        XDraftTarget::QuotePost {
            status_id,
            author_handle,
        }
    } else {
        XDraftTarget::NewPost
    };

    let mut attachments = Vec::with_capacity(parsed.media_files.len());
    for (idx, path) in parsed.media_files.iter().enumerate() {
        let mut att = match XDraftAttachment::from_file(path) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("{e}");
                return Err(1);
            }
        };
        if let Some(alt) = parsed.alt_texts.get(idx) {
            att.alt_text = alt.clone();
        }
        attachments.push(att);
    }

    let draft = XDraft {
        target,
        text: parsed.text,
        long_form: parsed.long_form,
        attachments,
    };

    if let Err(e) = validate_draft_for_submission(&draft) {
        eprintln!("Validation error: {e}");
        return Err(1);
    }

    let cookie_path = ctx.plugin_data_dir.join("cookies.json");
    let store = XCookieStore::load_from_path(&cookie_path);
    store
        .shared()
        .set_default_user_agent(ctx.default_user_agent.clone());
    if !store.has_authenticated_session(false) {
        eprintln!(
            "No active .x.com session cookies found in {}. Run `{cli_prefix} import-cookies --from-browser` first.",
            cookie_path.display()
        );
        return Err(1);
    }

    let ops =
        GraphQlOpsRegistry::load_or_default(Some(ctx.plugin_data_dir.join("graphql_ops_cache.json")));
    let client = XClient::new(
        endpoints.clone(),
        store,
        ops,
        EndpointRateLimiter::default(),
    );
    let is_sandboxed = ctx.is_sandboxed;
    client.set_sandboxed(is_sandboxed);
    let _ = client.set_proxy_policy(&ctx.proxy_policy);

    let run_res = if let Ok(handle) = tokio::runtime::Handle::try_current() {
        tokio::task::block_in_place(|| {
            handle.block_on(publish_draft(&client, &draft, false, is_sandboxed))
        })
    } else {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Failed to initialize async runtime: {e}");
                return Err(1);
            }
        };
        rt.block_on(publish_draft(&client, &draft, false, is_sandboxed))
    };

    match run_res {
        Ok(post) => {
            let url = endpoints.user_status_url(&post.author.handle, post.status_id);
            tracing::info!(status_id = post.status_id, url = %url, "published X post via CLI");
            println!("Published X post: {url}");
            Ok(())
        }
        Err(err) => {
            tracing::error!(error = ?err, "failed to publish X post via CLI");
            eprintln!("Failed to publish X post: {err:?}");
            Err(1)
        }
    }
}

fn parse_download_url_arg(
    cli_prefix: &str,
    endpoints: &XEndpoints,
    args: &[String],
) -> Result<u64, String> {
    let mut url_arg: Option<&str> = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                return Err(format!("Usage: {cli_prefix} download <URL>"));
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for download: {other}"));
            }
            pos => {
                if url_arg.is_none() {
                    url_arg = Some(pos);
                }
            }
        }
    }
    let Some(raw_url) = url_arg else {
        return Err(format!(
            "Missing <URL> argument. Usage: {cli_prefix} download <URL>"
        ));
    };
    match XRoute::parse_claimed_url_with_web_origin(raw_url, &endpoints.web_origin) {
        Some(XRoute::ConversationThread { status_id, .. }) => Ok(status_id),
        Some(_) => Err(format!(
            "Expected an X status/thread URL (e.g. {}/<user>/status/<id>), got: {raw_url}",
            endpoints.web_origin.trim_end_matches('/')
        )),
        None => Err(format!("Unrecognized X URL: {raw_url}")),
    }
}

fn execute_download(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    args: &[String],
) -> Result<(), i32> {
    let cli_prefix = x_cli_invocation_prefix(ctx);
    let status_id = match parse_download_url_arg(&cli_prefix, endpoints, args) {
        Ok(id) => id,
        Err(msg) => {
            eprintln!("{msg}");
            return Err(1);
        }
    };

    let settings: XSettings = std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<XSettings>(&raw).ok())
        .unwrap_or_default();
    let data_dir = ctx.plugin_data_dir.clone();
    let default_ua = ctx.default_user_agent.clone();
    let is_sandboxed = ctx.is_sandboxed;
    let proxy_policy = ctx.proxy_policy.clone();
    let endpoints_cloned = endpoints.clone();
    let settings_cloned = settings.clone();

    let join_res = std::thread::spawn(move || -> Result<(usize, PathBuf), String> {
        let cookies = XCookieStore::load_from_path(data_dir.join("cookies.json"));
        cookies.shared().set_default_user_agent(default_ua);
        let ops = GraphQlOpsRegistry::load_or_default(Some(data_dir.join("graphql_ops_cache.json")));
        let limiter = EndpointRateLimiter::default();
        let client = XClient::new(endpoints_cloned, cookies, ops, limiter);
        client.set_sandboxed(is_sandboxed);
        let _ = client.set_proxy_policy(&proxy_policy);
        let store = XStore::from_settings(&data_dir, &settings_cloned);
        let db_path = store.db_path().to_path_buf();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to build Tokio runtime: {e}"))?;
        let archived = rt.block_on(archive_thread_and_all_media(
            &store,
            &client,
            status_id,
            true,
            is_sandboxed,
        ))?;
        let post_count = archived.thread.ancestors.len()
            + usize::from(archived.thread.focal_post.is_some())
            + archived.thread.replies.len();
        Ok((post_count, db_path))
    })
    .join();

    match join_res {
        Ok(Ok((post_count, db_path))) => {
            tracing::info!(status_id, post_count, db = %db_path.display(), "archived X thread via CLI");
            println!(
                "Archived X thread #{status_id} ({post_count} post(s)) into {}",
                db_path.display()
            );
            Ok(())
        }
        Ok(Err(msg)) => {
            tracing::error!(status_id, error = %msg, "X thread CLI download failed");
            eprintln!("{msg}");
            Err(1)
        }
        Err(_) => {
            tracing::error!(status_id, "X thread CLI download worker panicked");
            eprintln!("Download worker thread terminated unexpectedly");
            Err(1)
        }
    }
}

fn execute_import_cookies(ctx: &PluginContext, args: &[String]) -> Result<(), i32> {
    let cli_prefix = x_cli_invocation_prefix(ctx);
    let parsed = match parse_import_cookies_args_with_prefix(args, Some(&cli_prefix)) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{msg}");
            return Err(1);
        }
    };

    let cookie_path = ctx.plugin_data_dir.join("cookies.json");
    let store = XCookieStore::load_from_path(&cookie_path);
    let target = CookieCliTarget {
        plugin_id: ctx.plugin_id.clone(),
        store: store.shared().clone(),
        domain_specs: store.shared().domain_specs(),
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
        eprintln!("No valid .x.com session cookies found to import.");
        return Err(1);
    }

    tracing::info!(
        imported_count = summary.imported_count,
        path = %cookie_path.display(),
        "imported .x.com session cookies"
    );
    println!(
        "Imported {} .x.com session cookie(s) into {}",
        summary.imported_count,
        cookie_path.display()
    );
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenshotCliArgs {
    pub target: String,
    pub post_ids: Vec<u64>,
    pub width: Option<u32>,
    pub expand_images: bool,
    pub output: Option<PathBuf>,
    pub clipboard: bool,
}

#[derive(Debug)]
pub struct PreparedXCliScreenshot {
    pub job: XScreenshotJob,
    pub private_bytes: SharedPrivateBytes,
    pub output_path: PathBuf,
    pub copy_to_clipboard: bool,
    pub post_count: usize,
}

fn parse_x_post_ids(raw_posts: &[String]) -> Result<Vec<u64>, String> {
    let mut post_ids = Vec::with_capacity(raw_posts.len());
    for raw in raw_posts {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let id = trimmed
            .parse::<u64>()
            .map_err(|_| format!("Invalid post status ID '{trimmed}' in --posts"))?;
        if !post_ids.contains(&id) {
            post_ids.push(id);
        }
    }
    Ok(post_ids)
}

pub fn parse_screenshot_cli_args(args: &[String]) -> Result<ScreenshotCliArgs, String> {
    parse_screenshot_cli_args_with_prefix(args, None)
}

fn parse_screenshot_cli_args_with_prefix(
    args: &[String],
    cli_prefix: Option<&str>,
) -> Result<ScreenshotCliArgs, String> {
    let prefix = cli_prefix.unwrap_or("scry x");
    let parsed = parse_cli_screenshot_args(
        args,
        prefix,
        X_CLI_SCREENSHOT_TARGET_PLACEHOLDER,
        X_CLI_SCREENSHOT_CAPABILITIES,
    )?;
    let post_ids = parse_x_post_ids(&parsed.posts)?;
    Ok(ScreenshotCliArgs {
        target: parsed.target,
        post_ids,
        width: cli_screenshot_args_specify_width(args).then_some(parsed.width),
        expand_images: parsed.expand_images,
        output: parsed.output,
        clipboard: parsed.clipboard,
    })
}

fn parse_cli_screenshot_route(raw: &str, default_woeid: u32) -> Result<XRoute, String> {
    let trimmed = raw.trim();
    if let Ok(status_id) = trimmed.parse::<u64>() {
        return Ok(XRoute::ConversationThread {
            status_id,
            author_hint: None,
        });
    }
    if let Some(handle) = trimmed.strip_prefix('@')
        && !handle.is_empty()
        && handle.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Ok(XRoute::UserProfile {
            handle: handle.to_string(),
            tab: UserProfileTab::Posts,
        });
    }
    if let Some(mut route) = XRoute::parse_claimed_url(trimmed) {
        if let XRoute::Trends {
            ref mut woeid,
            explore_tab: None,
        } = route
            && *woeid == 1
            && !XRoute::url_has_explicit_woeid(trimmed)
            && default_woeid > 0
        {
            *woeid = default_woeid;
        }
        return Ok(route);
    }
    Err(format!(
        "Unrecognized X target '{trimmed}' (expected X post/timeline URL, @handle, or numeric status ID)"
    ))
}

fn apply_cli_feed_result<E: std::fmt::Debug>(
    store: &XStore,
    tab_state: &mut XTabSession,
    cached: Option<crate::model::store::CachedFeedRecord>,
    fetched: Result<(TimelinePage, Option<XUserProfile>), E>,
    collect_media: bool,
    err_label: &str,
) -> Result<(), String> {
    match fetched {
        Ok((page, profile_opt)) => {
            if collect_media
                && let Ok((ct, co, pins)) = store.collect_media_and_pins_for_posts(&page.posts, None)
            {
                tab_state.media_thumbs.extend(ct);
                tab_state.media_origs.extend(co);
                tab_state.pinned_post_ids.extend(pins);
            }
            if let Some(prof) = profile_opt {
                tab_state.user_profile = Some(prof);
            }
            tab_state.set_timeline(Some(TimelineData::from_page(page)));
            Ok(())
        }
        Err(err) => {
            if let Some(rec) = cached {
                if rec.profile.is_some() {
                    tab_state.user_profile = rec.profile;
                }
                if collect_media {
                    tab_state.media_thumbs.extend(rec.media_thumbs);
                    tab_state.media_origs.extend(rec.media_origs);
                    tab_state.pinned_post_ids.extend(rec.pinned_post_ids);
                }
                tab_state.set_timeline(Some(TimelineData::from_page(rec.page)));
                Ok(())
            } else {
                Err(format!("Failed to load {err_label}: {err:?}"))
            }
        }
    }
}

pub fn prepare_x_cli_screenshot(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    default_woeid: u32,
    args: &[String],
) -> Result<PreparedXCliScreenshot, String> {
    let cli_prefix = x_cli_invocation_prefix(ctx);
    let mut parsed = parse_cli_screenshot_args(
        args,
        &cli_prefix,
        X_CLI_SCREENSHOT_TARGET_PLACEHOLDER,
        X_CLI_SCREENSHOT_CAPABILITIES,
    )?;
    if !cli_screenshot_args_specify_width(args)
        && let Some(ctx_width) = ctx.screenshot_render_width
    {
        parsed.width = clamp_cli_screenshot_width(ctx_width);
    }
    prepare_x_cli_screenshot_from_parsed(ctx, endpoints, default_woeid, &parsed)
}

pub fn prepare_x_cli_screenshot_from_parsed(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    default_woeid: u32,
    parsed: &CliScreenshotArgs,
) -> Result<PreparedXCliScreenshot, String> {
    let post_ids = parse_x_post_ids(&parsed.posts)?;
    let settings: XSettings = std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<XSettings>(&raw).ok())
        .unwrap_or_default();
    let eff_woeid = if default_woeid > 0 {
        default_woeid
    } else {
        settings.default_trend_woeid
    };
    let route = parse_cli_screenshot_route(&parsed.target, eff_woeid)?;

    let data_dir = ctx.plugin_data_dir.clone();
    let default_ua = ctx.default_user_agent.clone();
    let is_sandboxed = ctx.is_sandboxed;
    let proxy_policy = ctx.proxy_policy.clone();
    let endpoints_cloned = endpoints.clone();
    let route_cloned = route.clone();
    let settings_cloned = settings.clone();
    let post_ids_cloned = post_ids.clone();
    let expand_images = parsed.expand_images;

    let worker_res = std::thread::spawn(
        move || -> Result<(XTabSession, Vec<XStreamItem>, SharedPrivateBytes, HashSet<String>), String> {
            let cookies = XCookieStore::load_from_path(data_dir.join("cookies.json"));
            cookies.shared().set_default_user_agent(default_ua);
            let mut own_author_ids = HashSet::new();
            if let Some(twid) = cookies.logged_in_twid(false) {
                own_author_ids.insert(twid);
            }
            let ops =
                GraphQlOpsRegistry::load_or_default(Some(data_dir.join("graphql_ops_cache.json")));
            let client = XClient::new(
                endpoints_cloned,
                cookies,
                ops,
                EndpointRateLimiter::default(),
            );
            client.set_sandboxed(is_sandboxed);
            let _ = client.set_proxy_policy(&proxy_policy);
            let store = XStore::from_settings(&data_dir, &settings_cloned);
            let private_bytes = SharedPrivateBytes::default();
            let private_media_store = MediaStore::with_shared_private_bytes(private_bytes.clone());

            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("Failed to initialize async runtime: {e}"))?;

            let mut tab_state = XTabSession::default();
            tab_state.set_display_mode(settings_cloned.default_conversation_mode);

            rt.block_on(async {
                match &route_cloned {
                    XRoute::ConversationThread { status_id, .. } => {
                        let cached = store.load_thread(*status_id).ok().flatten();
                        match fetch_conversation_thread_with_priority(
                            &client,
                            *status_id,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        {
                            Ok(outcome) => {
                                let now = now_unix_secs();
                                let eff_archive = settings_cloned
                                    .effective_archive_settings(scry_core::ArchiveSettings::default());
                                let eff_thread = store
                                    .ingest_thread(
                                        &outcome.thread,
                                        eff_archive.retention_policy,
                                        eff_archive.retention_policy.archives_all_visited(),
                                        now,
                                    )
                                    .unwrap_or(outcome.thread);
                                tab_state.archive_state.is_archived =
                                    store.is_thread_pinned(*status_id).unwrap_or(false);
                                if let Ok(Some(rec)) = store.load_thread(*status_id) {
                                    tab_state.archive_state.is_full_media_archived =
                                        rec.full_media_archived;
                                    tab_state.media_thumbs.extend(rec.media_thumbs);
                                    tab_state.media_origs.extend(rec.media_origs);
                                }
                                tab_state.set_thread(Some(eff_thread));
                            }
                            Err(err) => {
                                if let Some(rec) = cached {
                                    tab_state.archive_state.is_archived = rec.pinned;
                                    tab_state.archive_state.is_full_media_archived =
                                        rec.full_media_archived;
                                    tab_state.media_thumbs.extend(rec.media_thumbs);
                                    tab_state.media_origs.extend(rec.media_origs);
                                    tab_state.set_thread(Some(rec.thread));
                                } else {
                                    return Err(format!(
                                        "Failed to load X conversation #{status_id}: {err:?}"
                                    ));
                                }
                            }
                        }
                    }
                    XRoute::HomeTimeline { mode } => {
                        let cached = store.load_feed_view(&route_cloned.canonical_url()).ok().flatten();
                        let res = fetch_home_timeline_with_priority(
                            &client,
                            *mode,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map(|page| (page, None));
                        apply_cli_feed_result(
                            &store,
                            &mut tab_state,
                            cached,
                            res,
                            true,
                            "X home timeline",
                        )?;
                    }
                    XRoute::UserProfile { handle, tab: ptab } => {
                        let cached = store.load_feed_view(&route_cloned.canonical_url()).ok().flatten();
                        let res = fetch_user_profile_and_timeline_with_priority(
                            &client,
                            handle,
                            *ptab,
                            None,
                            cached.as_ref().and_then(|c| c.profile.clone()),
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map(|out| (out.page, Some(out.profile)));
                        apply_cli_feed_result(
                            &store,
                            &mut tab_state,
                            cached,
                            res,
                            true,
                            &format!("X profile @{handle}"),
                        )?;
                    }
                    XRoute::Search { query, tab: stab } => {
                        let cached = store.load_feed_view(&route_cloned.canonical_url()).ok().flatten();
                        let res = fetch_search_timeline_with_priority(
                            &client,
                            query,
                            *stab,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map(|page| (page, None));
                        apply_cli_feed_result(
                            &store,
                            &mut tab_state,
                            cached,
                            res,
                            true,
                            &format!("X search '{query}'"),
                        )?;
                    }
                    XRoute::Bookmarks => {
                        let cached = store.load_feed_view(&route_cloned.canonical_url()).ok().flatten();
                        let res = fetch_bookmarks_timeline_with_priority(
                            &client,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map(|page| (page, None));
                        apply_cli_feed_result(
                            &store,
                            &mut tab_state,
                            cached,
                            res,
                            true,
                            "X bookmarks",
                        )?;
                    }
                    XRoute::List { list_id } => {
                        let cached = store.load_feed_view(&route_cloned.canonical_url()).ok().flatten();
                        let res = fetch_list_timeline_with_priority(
                            &client,
                            *list_id,
                            None,
                            RequestPriority::Interactive,
                            false,
                            is_sandboxed,
                        )
                        .await
                        .map(|page| (page, None));
                        apply_cli_feed_result(
                            &store,
                            &mut tab_state,
                            cached,
                            res,
                            true,
                            &format!("X list #{list_id}"),
                        )?;
                    }
                    XRoute::Trends { woeid, explore_tab } => {
                        if let Some(cat) = explore_tab {
                            let cached =
                                store.load_feed_view(&route_cloned.canonical_url()).ok().flatten();
                            let res = fetch_explore_category_timeline_with_priority(
                                &client,
                                *cat,
                                None,
                                RequestPriority::Interactive,
                                false,
                                is_sandboxed,
                            )
                            .await
                            .map(|page| (page, None));
                            apply_cli_feed_result(
                                &store,
                                &mut tab_state,
                                cached,
                                res,
                                false,
                                &format!("X explore {}", cat.label()),
                            )?;
                        } else {
                            let outcome = fetch_regional_trends_with_locations_with_priority(
                                &client,
                                *woeid,
                                Some(data_dir.as_path()),
                                RequestPriority::Interactive,
                                false,
                            )
                            .await
                            .map_err(|err| format!("Failed to load X trends: {err:?}"))?;
                            tab_state.set_timeline(Some(TimelineData::from_page(outcome.page)));
                        }
                    }
                }

                if tab_state.thread().is_some() {
                    crate::core::nested_replies::sync_threaded_auto_nested_replies(
                        &mut tab_state,
                        settings_cloned.hide_posts_before_op,
                    );
                }

                let captured_items: Vec<XStreamItem> = if !post_ids_cloned.is_empty() {
                    let wanted: HashSet<u64> = post_ids_cloned.iter().copied().collect();
                    let focal_sid = tab_state.thread().map(|t| t.focal_status_id);
                    let anc_ids: HashSet<u64> = tab_state
                        .thread()
                        .map(|t| t.ancestors.iter().map(|a| a.status_id).collect())
                        .unwrap_or_default();
                    let all_posts = tab_state.collect_all_posts();
                    let mut selected = Vec::new();
                    for p in all_posts {
                        if wanted.contains(&p.status_id) {
                            selected.push(XStreamItem::Post {
                                is_focal: focal_sid == Some(p.status_id),
                                is_ancestor: anc_ids.contains(&p.status_id),
                                post: Box::new(p),
                                depth: 0,
                            });
                        }
                    }
                    selected
                } else {
                    tab_state
                        .projected_items_unfiltered_by_selection(&settings_cloned)
                        .into_iter()
                        .filter(|it| matches!(it, XStreamItem::Post { .. } | XStreamItem::Trend { .. }))
                        .collect()
                };

                if captured_items.is_empty() {
                    return Err("No matching X posts or cards found to screenshot".to_string());
                }

                // Preload thumbnails (and :orig images when --expand-images is set) for captured posts
                let mut posts_to_preload: Vec<XPost> = Vec::new();
                for it in &captured_items {
                    if let XStreamItem::Post { post, .. } = it {
                        posts_to_preload.push((**post).clone());
                    }
                }
                for post in &posts_to_preload {
                    for (t_idx, att) in post.media.iter().take(4).enumerate() {
                        if !tab_state.media_thumbs.contains_key(&att.media_id)
                            && !att.thumb_url.trim().is_empty()
                            && let Some((bytes, _)) = fetch_verified_image_bytes(
                                &client,
                                std::slice::from_ref(&att.thumb_url),
                                RequestPriority::Interactive,
                            )
                            .await
                        {
                            let key = MediaKey::ephemeral(format!("x_cli_thumb_{}", att.media_id));
                            private_media_store.store_private_bytes(&key, bytes);
                            tab_state.media_thumbs.insert(att.media_id.clone(), key);
                        }
                        if expand_images && matches!(att.kind, XMediaKind::Image) {
                            if !tab_state.media_origs.contains_key(&att.media_id)
                                && !att.full_urls.is_empty()
                                && let Some((bytes, _)) = fetch_verified_image_bytes(
                                    &client,
                                    &att.full_urls,
                                    RequestPriority::Interactive,
                                )
                                .await
                            {
                                let key =
                                    MediaKey::ephemeral(format!("x_cli_orig_{}", att.media_id));
                                private_media_store.store_private_bytes(&key, bytes);
                                tab_state.media_origs.insert(att.media_id.clone(), key);
                            }
                            tab_state.stream.set_media_expansion_mode(
                                scry_core::clamp_stream_item_key(post.status_id),
                                Some(XSubKey::MediaTile(t_idx as u8)),
                                MediaExpansionMode::Fit,
                            );
                        }
                    }
                    if let Some(ref qp) = post.quoted_post {
                        for att in qp.media.iter().take(4) {
                            if !tab_state.media_thumbs.contains_key(&att.media_id)
                                && !att.thumb_url.trim().is_empty()
                                && let Some((bytes, _)) = fetch_verified_image_bytes(
                                    &client,
                                    std::slice::from_ref(&att.thumb_url),
                                    RequestPriority::Interactive,
                                )
                                .await
                            {
                                let key =
                                    MediaKey::ephemeral(format!("x_cli_qthumb_{}", att.media_id));
                                private_media_store.store_private_bytes(&key, bytes);
                                tab_state.media_thumbs.insert(att.media_id.clone(), key);
                            }
                        }
                    }
                }

                Ok((tab_state, captured_items, private_bytes, own_author_ids))
            })
        },
    )
    .join()
    .map_err(|_| "Screenshot preparation worker thread terminated unexpectedly".to_string())??;

    let (mut tab_state, captured_items, private_bytes, own_author_ids) = worker_res;
    let render_width = clamp_cli_screenshot_width(parsed.width) as f32;
    let render_height = 720.0_f32;
    tab_state.stream.viewport_width = render_width;
    tab_state.stream.viewport_height = render_height;

    let item_ids: Vec<u64> = captured_items
        .iter()
        .map(|it| match it {
            XStreamItem::Post { post, .. } => post.status_id,
            XStreamItem::Trend { trend } => trend.rank as u64,
            _ => it.stream_key(),
        })
        .collect();
    let post_count = item_ids.len();

    let scope = if post_ids.is_empty() {
        ScreenshotCaptureScope::FullStream
    } else {
        ScreenshotCaptureScope::SelectedOrFocused
    };

    let author = captured_items
        .iter()
        .find_map(|it| match it {
            XStreamItem::Post { post, .. } => Some(post.author.handle.clone()),
            _ => None,
        })
        .unwrap_or_default();

    let (collection, stream_slug) = match &route {
        XRoute::ConversationThread {
            status_id,
            author_hint,
        } => (
            author_hint
                .clone()
                .or_else(|| {
                    tab_state
                        .thread()
                        .and_then(|t| t.focal_post.as_ref().map(|fp| fp.author.handle.clone()))
                })
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| "thread".to_string()),
            status_id.to_string(),
        ),
        XRoute::UserProfile { handle, tab: ptab } => {
            let sub = match ptab {
                UserProfileTab::Posts => "posts",
                UserProfileTab::Replies => "replies",
                UserProfileTab::Media => "media",
            };
            ("profile".to_string(), format!("{handle}_{sub}"))
        }
        XRoute::HomeTimeline { mode } => (
            "home".to_string(),
            match mode {
                HomeTimelineMode::Following => "following".to_string(),
                HomeTimelineMode::ForYou => "for_you".to_string(),
            },
        ),
        XRoute::Search { query, tab: stab } => {
            let _ = match stab {
                SearchTab::Top => "top",
                SearchTab::Latest => "latest",
                SearchTab::Media => "media",
            };
            ("search".to_string(), scry_core::sanitize_filename_slug(query))
        }
        XRoute::Bookmarks => ("bookmarks".to_string(), "saved".to_string()),
        XRoute::List { list_id } => ("list".to_string(), list_id.to_string()),
        XRoute::Trends { woeid, explore_tab } => (
            "trends".to_string(),
            explore_tab
                .map(|c| c.canonical_slug().to_string())
                .unwrap_or_else(|| woeid.to_string()),
        ),
    };

    let mode_slug = match tab_state.display_mode() {
        ConversationDisplayMode::ThreadedTree => "nested",
        ConversationDisplayMode::FlatChronological => "flat",
    };

    let fn_ctx = ScreenshotFilenameContext {
        plugin: X_PLUGIN_ID.to_string(),
        site: "x".to_string(),
        collection,
        stream: stream_slug,
        author,
        title: route.default_title(),
        mode: mode_slug.to_string(),
        scope,
        item_ids,
        is_container: false,
    };

    let output_path = if let Some(ref explicit_out) = parsed.output {
        explicit_out.clone()
    } else {
        let store = XStore::from_settings(&ctx.plugin_data_dir, &settings);
        let base_dir = if ctx.screenshot_storage_mode == ScreenshotStorageMode::RelativeToArchive
            && let XRoute::ConversationThread { status_id, .. } = &route
            && let Some(arch_dir) = store.pinned_thread_screenshots_dir(*status_id)
        {
            arch_dir
        } else {
            ctx.screenshots_directory.clone()
        };
        let filename = ctx
            .screenshot_filename_config
            .format_filename_utc(&fn_ctx, now_unix_secs());
        base_dir.join(filename)
    };

    let crop_to_content_width =
        settings.card_width_mode != CardWidthMode::Expand && !parsed.width_explicit;
    let job = XScreenshotJob {
        tab_id: 1,
        tab_state,
        captured_items,
        settings,
        own_author_ids,
        is_private: false,
        render_width,
        render_height,
        font_scale: ctx.effective_post_font_scale(),
        timestamp_display_mode: ctx.timestamp_display_mode,
        crop_to_content_width,
        effective_theme: ctx.effective_theme.clone(),
    };

    Ok(PreparedXCliScreenshot {
        job,
        private_bytes,
        output_path,
        copy_to_clipboard: parsed.clipboard,
        post_count,
    })
}
