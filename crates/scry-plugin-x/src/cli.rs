use std::path::PathBuf;

use scry_core::PluginCliSubcommand;
use scry_runtime::{EndpointRateLimiter, PluginContext};

use crate::client::graphql_ops::GraphQlOpsRegistry;
use crate::client::publish::publish_draft;
use crate::client::trends::execute_trends_cli_command;
use crate::client::{XClient, XEndpoints};
use crate::model::cookie_store::XCookieStore;
use crate::model::draft::{
    XDraft, XDraftAttachment, XDraftTarget, validate_draft_for_submission,
};
use crate::model::route::XRoute;
use crate::model::store::{XStore, archive_thread_and_all_media};

pub const X_CLI_SUBCOMMAND_SPECS: &[PluginCliSubcommand] = &[
    PluginCliSubcommand {
        name: "import-cookies",
        args_synopsis: "[--from-browser [DIR]] [--file <FILE>] [--raw <INPUT>] [<INPUT>]",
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
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportCookiesCliArgs {
    pub from_browser: Option<Option<PathBuf>>,
    pub file: Option<PathBuf>,
    pub raw_input: Option<String>,
}

pub fn x_cli_invocation_prefix(ctx: &PluginContext) -> String {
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
    let mut parsed = ImportCookiesCliArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--from-browser" => {
                let maybe_dir = args
                    .get(i + 1)
                    .filter(|next| !next.starts_with('-'))
                    .map(PathBuf::from);
                if maybe_dir.is_some() {
                    i += 1;
                }
                parsed.from_browser = Some(maybe_dir);
            }
            "--file" | "-f" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing file path after --file".to_string());
                };
                parsed.file = Some(PathBuf::from(next));
                i += 1;
            }
            "--raw" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing cookie string after --raw".to_string());
                };
                parsed.raw_input = Some(next.clone());
                i += 1;
            }
            "-h" | "--help" => {
                let synopsis = "[--from-browser [DIR]] [--file <FILE>] [--raw <INPUT>] [<INPUT>]";
                return Err(match cli_prefix {
                    Some(prefix) => format!("Usage: {prefix} import-cookies {synopsis}"),
                    None => format!(
                        "Usage: scry x import-cookies {synopsis} (or: scry-x import-cookies {synopsis})"
                    ),
                });
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for import-cookies: {other}"));
            }
            positional => {
                if parsed.raw_input.is_none() && parsed.file.is_none() {
                    let candidate_path = PathBuf::from(positional);
                    if candidate_path.is_file() {
                        parsed.file = Some(candidate_path);
                    } else {
                        parsed.raw_input = Some(positional.to_string());
                    }
                }
            }
        }
        i += 1;
    }

    if parsed.from_browser.is_none() && parsed.file.is_none() && parsed.raw_input.is_none() {
        parsed.from_browser = Some(None);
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
    match XRoute::parse_claimed_url(raw_url) {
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

    let data_dir = ctx.plugin_data_dir.clone();
    let default_ua = ctx.default_user_agent.clone();
    let is_sandboxed = ctx.is_sandboxed;
    let endpoints_cloned = endpoints.clone();

    let join_res = std::thread::spawn(move || -> Result<usize, String> {
        let cookies = XCookieStore::load_from_path(data_dir.join("cookies.json"));
        cookies.shared().set_default_user_agent(default_ua);
        let ops = GraphQlOpsRegistry::load_or_default(Some(data_dir.join("graphql_ops_cache.json")));
        let limiter = EndpointRateLimiter::default();
        let client = XClient::new(endpoints_cloned, cookies, ops, limiter);
        let store = XStore::new(&data_dir);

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
        Ok(post_count)
    })
    .join();

    match join_res {
        Ok(Ok(post_count)) => {
            let db_path = ctx.plugin_data_dir.join("x_store.db");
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

    let mut imported_count = 0usize;
    if let Some(browser_opt) = parsed.from_browser {
        let report = match browser_opt {
            Some(dir) => store.import_from_browser_dirs(&[dir], false),
            None => store.import_from_local_browsers(ctx.is_sandboxed, false),
        };
        imported_count = imported_count.max(report.imported_count);
        for diag in &report.diagnostics {
            eprintln!("Note: {diag}");
        }
    }

    if let Some(ref file_path) = parsed.file {
        let raw = match std::fs::read_to_string(file_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to read cookie file {}: {e}", file_path.display());
                return Err(1);
            }
        };
        let (cnt, _) = store.import_from_raw_str(&raw, false);
        imported_count = imported_count.max(cnt);
    }

    if let Some(ref raw_str) = parsed.raw_input {
        let (cnt, _) = store.import_from_raw_str(raw_str, false);
        imported_count = imported_count.max(cnt);
    }

    if imported_count == 0 {
        eprintln!("No valid .x.com session cookies found to import.");
        return Err(1);
    }

    if let Err(e) = store.save() {
        eprintln!("Failed to save {}: {e}", cookie_path.display());
        return Err(1);
    }

    tracing::info!(
        imported_count,
        path = %cookie_path.display(),
        "imported .x.com session cookies"
    );
    println!(
        "Imported {} .x.com session cookie(s) into {}",
        imported_count,
        cookie_path.display()
    );
    Ok(())
}
