use std::path::PathBuf;
use crate::model::api::endpoint::SiteParsedTarget;
use crate::model::archive_store::ArchiveStore;
use crate::model::cookie_store::ChanCookieStore;
use crate::model::repository::ChanRepository;
use crate::model::session::ThreadViewMode;
use crate::model::settings::AppSettings;

pub const CHAN_CLI_SUBCOMMANDS: &[&str] = &[
    "download",
    "screenshot",
    "import-cookies",
    "rescan",
    "rebuild-db",
];

pub const CHAN_CLI_SUBCOMMAND_SPECS: &[scry_core::PluginCliSubcommand] = &[
    scry_core::PluginCliSubcommand {
        name: "download",
        args_synopsis: "<TARGET> [-d <DIR>] [-c <FILE>]",
        summary: "Download a thread, all thumbnails, and original media into the local archive",
    },
    scry_core::PluginCliSubcommand {
        name: "screenshot",
        args_synopsis: "<TARGET> [--posts <CSV>] [--mode <MODE>] [--width <PX>] [-o <FILE>]",
        summary: "Render a PNG screenshot of a thread or selected posts",
    },
    scry_core::PluginCliSubcommand {
        name: "import-cookies",
        args_synopsis: "[--from-browser [DIR]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]",
        summary: "Import Cloudflare clearance or account cookies into cookies.json",
    },
    scry_core::PluginCliSubcommand {
        name: "rescan",
        args_synopsis: "[-d <DIR>] [--rebuild]",
        summary: "Scan the local archive directory and update archive.db",
    },
    scry_core::PluginCliSubcommand {
        name: "rebuild-db",
        args_synopsis: "[-d <DIR>]",
        summary: "Wipe and rebuild the local archive SQLite database from disk",
    },
];

#[derive(Debug, Clone, Default)]
pub struct CliExecutionOptions {
    pub cookie_file: Option<PathBuf>,
    pub shell_default_user_agent: Option<String>,
    pub is_sandboxed: bool,
}

#[derive(Debug, Clone)]
pub struct CookieImportSummary {
    pub imported_count: usize,
    pub cookie_file: PathBuf,
    pub domains: Vec<String>,
    pub bound_user_agents: Vec<(String, String)>,
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliArgs {
    pub command: Option<CliCommand>,
    pub config_file: Option<PathBuf>,
    pub directory: Option<PathBuf>,
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Download { target: String },
    Screenshot {
        target: String,
        posts: Vec<u64>,
        mode: ThreadViewMode,
        expand_images: bool,
        width: u32,
        output: Option<PathBuf>,
        clipboard: bool,
    },
    ImportCookies {
        from_browser: Option<Option<PathBuf>>,
        file: Option<PathBuf>,
        domain: Option<String>,
        raw_input: Option<String>,
    },
    Rescan { rebuild: bool },
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadSummary {
    pub board: String,
    pub thread_no: u64,
    pub post_count: usize,
    pub thumbnails_downloaded: usize,
    pub originals_downloaded: usize,
    pub archive_dir: PathBuf,
}

#[derive(Debug)]
pub struct EphemeralScreenshotDir(PathBuf);

impl EphemeralScreenshotDir {
    fn create() -> Result<Self, String> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("scry-chan-ephemeral-shot-{pid}-{nanos}-{seq}"));
        std::fs::create_dir_all(&path).map_err(|e| {
            format!(
                "Failed to create temporary screenshot directory {}: {}",
                path.display(),
                e
            )
        })?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for EphemeralScreenshotDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone)]
pub struct PreparedScreenshotInput {
    pub repo: ChanRepository,
    pub storage_dir: PathBuf,
    pub ephemeral_dir: Option<std::sync::Arc<EphemeralScreenshotDir>>,
    pub settings: AppSettings,
    pub effective_theme: scry_core::CustomColors,
    pub board: String,
    pub thread_no: u64,
    pub thread: crate::model::api::Thread,
    pub posts: Vec<u64>,
    pub mode: ThreadViewMode,
    pub expand_images: bool,
    pub width: u32,
    pub output: Option<PathBuf>,
    pub clipboard: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotSummary {
    pub board: String,
    pub thread_no: u64,
    pub post_count: usize,
    pub width: u32,
    pub height: u32,
    pub output_path: PathBuf,
}

impl CliArgs {
    /// Parses command line arguments using default standalone command prefix in error examples.
    pub fn parse<I, T>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = T>,
        T: Into<String>,
    {
        Self::parse_with_prefix(args, "./scry-chan")
    }

    /// Parses command line arguments using `cmd_prefix` (e.g. `scry-chan` or `scry chan`) in error hints.
    pub fn parse_with_prefix<I, T>(args: I, cmd_prefix: &str) -> Result<Self, String>
    where
        I: IntoIterator<Item = T>,
        T: Into<String>,
    {
        let raw_args: Vec<String> = args.into_iter().map(Into::into).collect();
        // If first argument is the program name/binary path, skip it
        let slice = if !raw_args.is_empty()
            && (raw_args[0].ends_with("scry-chan")
                || raw_args[0].ends_with("scry-chan.exe")
                || raw_args[0].contains('/'))
        {
            &raw_args[1..]
        } else {
            &raw_args[..]
        };

        let mut config_file = None;
        let mut directory = None;
        let mut command = None;
        let mut private = false;
        let mut rebuild = false;
        let mut posts: Vec<u64> = Vec::new();
        let mut mode = ThreadViewMode::All;
        let mut expand_images = false;
        let mut width: u32 = 960;
        let mut output: Option<PathBuf> = None;
        let mut clipboard = false;
        let mut from_browser: Option<Option<PathBuf>> = None;
        let mut cookie_import_file: Option<PathBuf> = None;
        let mut cookie_domain: Option<String> = None;
        let mut cookie_raw_flag: Option<String> = None;
        let mut positional = Vec::new();

        let parse_posts_csv = |s: &str| -> Result<Vec<u64>, String> {
            let mut out = Vec::new();
            for part in s.split(',') {
                let trimmed = part.trim().trim_start_matches('#');
                if trimmed.is_empty() {
                    continue;
                }
                let no = trimmed
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid post number '{}' in --posts", trimmed))?;
                out.push(no);
            }
            Ok(out)
        };

        let parse_mode_str = |s: &str| -> Result<ThreadViewMode, String> {
            match s.trim().to_ascii_lowercase().as_str() {
                "all" | "all-posts" => Ok(ThreadViewMode::All),
                "images" | "images-only" | "images_only" => Ok(ThreadViewMode::ImagesOnly),
                "gallery" => Ok(ThreadViewMode::Gallery),
                "selected" | "selected-only" | "selected_only" => Ok(ThreadViewMode::SelectedOnly),
                other => Err(format!(
                    "Invalid --mode '{}'. Expected 'all', 'images', 'gallery', or 'selected'",
                    other
                )),
            }
        };

        let mut iter = slice.iter().peekable();
        while let Some(arg) = iter.next() {
            if arg == "-h" || arg == "--help" || arg == "help" {
                return Ok(CliArgs {
                    command: Some(CliCommand::Help),
                    config_file,
                    directory,
                    private,
                });
            } else if arg == "-p" || arg == "--private" || arg == "--private-window" {
                private = true;
            } else if arg == "--rebuild" {
                rebuild = true;
            } else if arg == "--expand-images" {
                expand_images = true;
            } else if arg == "--clipboard" {
                clipboard = true;
            } else if arg == "--from-browser" {
                let take_dir = iter
                    .peek()
                    .is_some_and(|next| !next.starts_with('-') && next.as_str() != "import-cookies");
                if take_dir {
                    from_browser = Some(iter.next().map(PathBuf::from));
                } else {
                    from_browser = Some(None);
                }
            } else if let Some(val) = arg.strip_prefix("--from-browser=") {
                let trimmed = val.trim();
                from_browser = Some((!trimmed.is_empty()).then(|| PathBuf::from(trimmed)));
            } else if arg == "-f" || arg == "--file" {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --file argument".to_string())?;
                cookie_import_file = Some(PathBuf::from(val));
            } else if let Some(val) = arg.strip_prefix("--file=") {
                cookie_import_file = Some(PathBuf::from(val));
            } else if arg == "--domain" {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --domain argument".to_string())?;
                cookie_domain = Some(val.trim().to_string());
            } else if let Some(val) = arg.strip_prefix("--domain=") {
                cookie_domain = Some(val.trim().to_string());
            } else if arg == "--raw" {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --raw argument".to_string())?;
                cookie_raw_flag = Some(val.clone());
            } else if let Some(val) = arg.strip_prefix("--raw=") {
                cookie_raw_flag = Some(val.to_string());
            } else if arg == "--posts" {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --posts argument".to_string())?;
                posts.extend(parse_posts_csv(val)?);
            } else if let Some(val) = arg.strip_prefix("--posts=") {
                posts.extend(parse_posts_csv(val)?);
            } else if arg == "--mode" {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --mode argument".to_string())?;
                mode = parse_mode_str(val)?;
            } else if let Some(val) = arg.strip_prefix("--mode=") {
                mode = parse_mode_str(val)?;
            } else if arg == "--width" {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --width argument".to_string())?;
                width = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --width value '{}'", val))?;
            } else if let Some(val) = arg.strip_prefix("--width=") {
                width = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --width value '{}'", val))?;
            } else if arg == "-o" || arg == "--output" {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --output argument".to_string())?;
                output = Some(PathBuf::from(val));
            } else if let Some(val) = arg.strip_prefix("--output=") {
                output = Some(PathBuf::from(val));
            } else if arg == "-c" || arg == "--config" {
                if let Some(val) = iter.next() {
                    config_file = Some(PathBuf::from(val));
                } else {
                    return Err("Missing value for --config argument".to_string());
                }
            } else if let Some(val) = arg.strip_prefix("--config=") {
                config_file = Some(PathBuf::from(val));
            } else if arg == "-d" || arg == "--directory" {
                if let Some(val) = iter.next() {
                    directory = Some(PathBuf::from(val));
                } else {
                    return Err("Missing value for --directory argument".to_string());
                }
            } else if let Some(val) = arg.strip_prefix("--directory=") {
                directory = Some(PathBuf::from(val));
            } else {
                positional.push(arg.clone());
            }
        }

        if !positional.is_empty() {
            match positional[0].as_str() {
                "download" => {
                    if positional.len() > 1 {
                        command = Some(CliCommand::Download {
                            target: positional[1].clone(),
                        });
                    } else {
                        return Err(format!(
                            "Missing thread target for 'download' command. Example: {cmd_prefix} download https://boards.4chan.org/g/thread/110203754"
                        ));
                    }
                }
                "screenshot" => {
                    if positional.len() > 1 {
                        command = Some(CliCommand::Screenshot {
                            target: positional[1].clone(),
                            posts,
                            mode,
                            expand_images,
                            width,
                            output,
                            clipboard,
                        });
                    } else {
                        return Err(format!(
                            "Missing thread target for 'screenshot' command. Example: {cmd_prefix} screenshot /g/110203754"
                        ));
                    }
                }
                "import-cookies" => {
                    let raw_input = cookie_raw_flag
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| {
                            (positional.len() > 1)
                                .then(|| positional[1..].join(" "))
                                .filter(|s| !s.trim().is_empty())
                        });
                    if from_browser.is_none() && cookie_import_file.is_none() && raw_input.is_none()
                    {
                        return Err(format!(
                            "Missing input for 'import-cookies'. Example: {cmd_prefix} import-cookies --from-browser  OR  {cmd_prefix} import-cookies --file cookies.txt  OR  {cmd_prefix} import-cookies --raw \"Cookie: cf_clearance=...\""
                        ));
                    }
                    command = Some(CliCommand::ImportCookies {
                        from_browser,
                        file: cookie_import_file,
                        domain: cookie_domain,
                        raw_input,
                    });
                }
                "rescan" | "rebuild-db" | "scan" => {
                    let is_rebuild = rebuild || positional.iter().any(|p| p == "--rebuild" || p == "rebuild") || positional[0] == "rebuild-db";
                    command = Some(CliCommand::Rescan {
                        rebuild: is_rebuild,
                    });
                }
                cmd => {
                    return Err(format!("Unknown command '{}'. Supported commands: 'download', 'screenshot', 'import-cookies', 'rescan', 'rebuild-db', '--help'", cmd));
                }
            }
        } else if rebuild {
            command = Some(CliCommand::Rescan { rebuild: true });
        }

        Ok(CliArgs {
            command,
            config_file,
            directory,
            private,
        })
    }
}

/// Formats the CLI help string dynamically for standalone (`scry-chan`) or multi-plugin (`scry chan`) dispatch.
pub fn format_help_for(cmd_prefix: &str, is_standalone: bool) -> String {
    let header = if is_standalone {
        format!("{cmd_prefix} - High-performance desktop imageboard client & archiver")
    } else {
        format!("{cmd_prefix} - Imageboard client & archiver plugin CLI")
    };
    let standalone_usage = if is_standalone {
        format!("    {cmd_prefix} [OPTIONS]\n")
    } else {
        String::new()
    };
    let standalone_opts = if is_standalone {
        "    -n, --new-window          Open URLs (or a blank tab) in a new browser window\n\
    -p, --private             Launch the GUI directly in a Private Window (no local files or archive saved)\n\
    --profile-dir <DIR>       Use <DIR> for config, data, cache, and single-instance IPC socket\n"
    } else {
        ""
    };
    format!(
        "{header}\n\n\
USAGE:\n\
{standalone_usage}\
    {cmd_prefix} download <TARGET> [OPTIONS]\n\
    {cmd_prefix} screenshot <TARGET> [OPTIONS]\n\
    {cmd_prefix} import-cookies [--from-browser [DIR]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]\n\
    {cmd_prefix} rescan [OPTIONS]\n\
    {cmd_prefix} rebuild-db [OPTIONS]\n\n\
COMMANDS:\n\
    download <TARGET>    Download a thread, all its thumbnails, and all original media\n\
                         into the local archive. TARGET can be a full 4chan URL or shorthand:\n\
                           - https://boards.4chan.org/g/thread/110203754\n\
                           - /g/110203754 or g/110203754\n\
                           - /g/thread/110203754\n\
    screenshot <TARGET>  Render a PNG screenshot of a thread or selected posts.\n\
    import-cookies       Import Cloudflare clearance (cf_clearance + User-Agent) or account\n\
                         cookies from a local browser profile, cookies.txt/JSON file, or cURL.\n\
    rescan, rebuild-db   Scan the local archive directory and build/update the local SQLite database.\n\
    help, -h, --help     Print this help message\n\n\
OPTIONS:\n\
{standalone_opts}\
    --from-browser [DIR]      Import matching cookies from local Firefox/LibreWolf/Zen/Chromium\n\
    -f, --file <FILE>         Import cookies from a Netscape cookies.txt, JSON, cURL, or SQLite file\n\
    --raw <INPUT>             Import cookies from a raw cURL command, HTTP headers, or Cookie string\n\
    --domain <DOMAIN>         Target/fallback cookie domain for hostless pastes or domain-filtered imports\n\
    --posts <P1,P2,...>       Comma-separated post numbers to include in screenshot\n\
    --mode <all|images|gallery> View mode for screenshot rendering (default: all)\n\
    --expand-images           Expand full-size images inline when rendering screenshot\n\
    --width <PX>              Screenshot viewport width in pixels (default: 960)\n\
    -o, --output <FILE>       Explicit PNG output path for screenshot\n\
    --clipboard               Copy rendered screenshot PNG to system clipboard\n\
    --rebuild                 Wipe existing database records and perform a complete clean rebuild\n\
    -c, --config <FILE>       Load settings from a specific config file instead of default\n\
    -d, --directory <DIR>     Override the local archive storage directory\n"
    )
}

pub fn print_help_for(cmd_prefix: &str, is_standalone: bool) {
    print!("{}", format_help_for(cmd_prefix, is_standalone));
}

pub fn print_help() {
    print_help_for("scry-chan", true);
}

/// Executes the CLI rescan / rebuild-db command to scan local archives and update the SQLite database.
pub fn run_cli_rescan(args: CliArgs) -> Result<crate::model::db::ScanReport, String> {
    run_cli_rescan_with_fallback(args, None)
}

/// Executes the CLI rescan / rebuild-db command using `fallback_settings` when no `--config` file is passed.
pub fn run_cli_rescan_with_fallback(
    args: CliArgs,
    fallback_settings: Option<AppSettings>,
) -> Result<crate::model::db::ScanReport, String> {
    let rebuild = match args.command {
        Some(CliCommand::Rescan { rebuild }) => rebuild,
        _ => false,
    };

    let mut settings = if let Some(ref config_path) = args.config_file {
        AppSettings::load_from(config_path)
            .ok_or_else(|| format!("Failed to load configuration from {}", config_path.display()))?
    } else {
        fallback_settings.unwrap_or_default()
    };

    if let Some(dir) = args.directory {
        settings.storage_directory = dir;
    }
    let repo = build_cli_repository(&settings, &CliExecutionOptions::default());
    repo.maintenance().rescan_archive(rebuild)
}

fn build_cli_repository(settings: &AppSettings, opts: &CliExecutionOptions) -> ChanRepository {
    let cookies = match &opts.cookie_file {
        Some(path) => ChanCookieStore::load_from_path_with_registry(
            path,
            &settings.site_registry,
            &settings.external_archives,
        ),
        None => {
            let cs = ChanCookieStore::in_memory();
            cs.sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
            cs
        }
    };
    let eff_ua = opts
        .shell_default_user_agent
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(scry_core::DEFAULT_SHELL_USER_AGENT)
        .to_string();
    cookies.shared().set_default_user_agent(eff_ua);
    let repo = ChanRepository::from_settings(settings, cookies.shared().clone(), false);
    repo.set_is_sandboxed(opts.is_sandboxed);
    repo
}

/// Executes the CLI `import-cookies` command and atomically persists `cookies.json` (`0600`).
pub fn run_cli_import_cookies(
    args: CliArgs,
    fallback_settings: Option<AppSettings>,
    opts: &CliExecutionOptions,
) -> Result<CookieImportSummary, String> {
    let (from_browser, file, domain, raw_input) = match args.command {
        Some(CliCommand::ImportCookies {
            from_browser,
            file,
            domain,
            raw_input,
        }) => (from_browser, file, domain, raw_input),
        _ => return Err("Expected 'import-cookies' command".to_string()),
    };

    let settings = if let Some(ref config_path) = args.config_file {
        AppSettings::load_from(config_path)
            .ok_or_else(|| format!("Failed to load configuration from {}", config_path.display()))?
    } else {
        fallback_settings.unwrap_or_default()
    };

    let cookie_file = opts
        .cookie_file
        .clone()
        .unwrap_or_else(ChanCookieStore::os_default_cookie_file_path);
    let cookies = ChanCookieStore::load_from_path_with_registry(
        &cookie_file,
        &settings.site_registry,
        &settings.external_archives,
    );

    let mut imported_count = 0usize;
    let mut diagnostics = Vec::new();

    if let Some(browser_dir_opt) = from_browser {
        let report = match browser_dir_opt {
            Some(dir) => cookies.import_browser_dirs_for_domain(&[dir], domain.as_deref(), false),
            None => cookies.import_local_browsers_for_domain(
                domain.as_deref(),
                opts.is_sandboxed,
                false,
            ),
        };
        imported_count += report.imported_count;
        diagnostics.extend(report.diagnostics);
    }

    if let Some(ref file_path) = file {
        if !file_path.exists() {
            return Err(format!(
                "Failed to read cookie file {}: file does not exist",
                file_path.display()
            ));
        }
        if scry_runtime::is_sqlite_cookie_file(file_path) {
            let report =
                cookies.import_sqlite_file_for_domain(file_path, domain.as_deref(), false);
            imported_count += report.imported_count;
            diagnostics.extend(report.diagnostics);
        } else {
            let content = std::fs::read_to_string(file_path).map_err(|e| {
                format!(
                    "Failed to read cookie file {}: {}",
                    file_path.display(),
                    e
                )
            })?;
            let (cnt, _) = cookies.import_for_domain(&content, domain.as_deref());
            imported_count += cnt;
        }
    }

    if let Some(ref raw) = raw_input {
        let (cnt, _) = cookies.import_for_domain(raw, domain.as_deref());
        imported_count += cnt;
    }

    cookies.save()?;

    let snap = cookies.shared().snapshot();
    let mut domains = Vec::new();
    let mut bound_user_agents = Vec::new();
    for (dom, jar) in &snap.origins {
        if !jar.cookies.is_empty() || jar.user_agent.is_some() {
            domains.push(dom.clone());
        }
        if let Some(ref ua) = jar.user_agent {
            bound_user_agents.push((dom.clone(), ua.clone()));
        }
    }

    Ok(CookieImportSummary {
        imported_count,
        cookie_file,
        domains,
        bound_user_agents,
        diagnostics,
    })
}

/// Executes the CLI download command for the specified target.
pub async fn run_cli_download(args: CliArgs) -> Result<DownloadSummary, String> {
    run_cli_download_with_fallback(args, None).await
}

/// Executes the CLI download command using `fallback_settings` when no `--config` file is passed.
pub async fn run_cli_download_with_fallback(
    args: CliArgs,
    fallback_settings: Option<AppSettings>,
) -> Result<DownloadSummary, String> {
    run_cli_download_with_options(
        args,
        fallback_settings,
        &CliExecutionOptions {
            cookie_file: None,
            shell_default_user_agent: None,
            is_sandboxed: true,
        },
    )
    .await
}

/// Executes the CLI download command with explicit cookie store and shell User-Agent context.
pub async fn run_cli_download_with_options(
    args: CliArgs,
    fallback_settings: Option<AppSettings>,
    opts: &CliExecutionOptions,
) -> Result<DownloadSummary, String> {
    let target = match args.command {
        Some(CliCommand::Download { target }) => target,
        Some(CliCommand::Screenshot { .. }) => {
            return Err("Command 'screenshot' cannot be used with run_cli_download".to_string());
        }
        Some(CliCommand::ImportCookies { .. }) => {
            return Err("Command 'import-cookies' cannot be used with run_cli_download".to_string());
        }
        Some(CliCommand::Help) => {
            print_help();
            return Err("Help displayed".to_string());
        }
        Some(CliCommand::Rescan { .. }) => return Err("Command 'rescan' cannot be used with run_cli_download".to_string()),
        None => return Err("No command specified".to_string()),
    };

    // 1. Resolve configuration
    let mut settings = if let Some(ref config_path) = args.config_file {
        AppSettings::load_from(config_path)
            .ok_or_else(|| format!("Failed to load configuration from {}", config_path.display()))?
    } else {
        fallback_settings.unwrap_or_default()
    };

    // 2. Parse target destination across all registered sites & external archives
    let (site_parsed, _post_no) = settings
        .site_registry
        .parse_target_url_with_post(&target, &settings.external_archives)
        .ok_or_else(|| {
            format!(
                "Invalid target '{}'. Specify a URL like 'https://boards.4chan.org/g/thread/110203754' or shorthand like 'g/110203754'.",
                target
            )
        })?;
    let target_site_id = match &site_parsed {
        SiteParsedTarget::Thread(tk) => tk.site.clone(),
        SiteParsedTarget::ArchivePost { site, .. } => site.clone(),
        SiteParsedTarget::Board { target, .. } | SiteParsedTarget::Catalog(target) => {
            target.site.clone()
        }
        SiteParsedTarget::Archive { .. } => settings.site_registry.default_site.clone(),
    };

    // 3. Override directory if specified and ensure directory exists
    if let Some(dir) = args.directory {
        settings.storage_directory = dir;
    }

    let storage_dir = settings.storage_directory.clone();
    std::fs::create_dir_all(&storage_dir)
        .map_err(|e| format!("Failed to create storage directory {}: {}", storage_dir.display(), e))?;

    let repo = build_cli_repository(&settings, opts);
    repo.set_auto_archive(true);
    let maint = repo.maintenance_for_site(&target_site_id);

    let (board_code, thread_no) = match site_parsed {
        SiteParsedTarget::Thread(tk) => (tk.board.as_str().to_string(), tk.thread_no),
        SiteParsedTarget::ArchivePost { board, post_no, .. } => {
            let b = board.as_str().to_string();
            let resolved = maint.resolve_post_thread_no(&b, post_no, true).await?;
            (b, resolved)
        }
        SiteParsedTarget::Catalog(bt) => {
            let b = bt.spec.as_route_code();
            return Err(format!(
                "Target '/{}/catalog' is a catalog. Please specify a specific thread to download (e.g. '/{}/<thread_no>').",
                b, b
            ));
        }
        SiteParsedTarget::Board { target: bt, .. } => {
            let b = bt.spec.as_route_code();
            return Err(format!(
                "Target '/{}/' is a board. Please specify a specific thread to download (e.g. '/{}/<thread_no>').",
                b, b
            ));
        }
        SiteParsedTarget::Archive { .. } => {
            return Err("Target is an archive. Please specify a specific thread to download (e.g. '/<board>/<thread_no>').".to_string());
        }
    };

    let clean_board = board_code.trim_matches('/').to_lowercase();
    tracing::info!(
        board = %clean_board,
        thread_no,
        storage_dir = %storage_dir.display(),
        "starting thread download"
    );

    let (thread, thumbnails_downloaded, originals_downloaded, thread_dir) = maint
        .download_thread_archive(&clean_board, thread_no)
        .await?;

    Ok(DownloadSummary {
        board: clean_board,
        thread_no,
        post_count: thread.posts.len(),
        thumbnails_downloaded,
        originals_downloaded,
        archive_dir: thread_dir,
    })
}

/// Prepares a thread and its required local media files (thumbnails and optional expanded originals)
/// for headless CLI screenshot rendering. Loads from local `ArchiveStore` first or fetches from remote.
pub async fn prepare_cli_screenshot(args: CliArgs) -> Result<PreparedScreenshotInput, String> {
    prepare_cli_screenshot_with_fallback(args, None).await
}

pub async fn prepare_cli_screenshot_with_fallback(
    args: CliArgs,
    fallback_settings: Option<AppSettings>,
) -> Result<PreparedScreenshotInput, String> {
    prepare_cli_screenshot_with_options(
        args,
        fallback_settings,
        &CliExecutionOptions {
            cookie_file: None,
            shell_default_user_agent: None,
            is_sandboxed: true,
        },
    )
    .await
}

pub async fn prepare_cli_screenshot_with_options(
    args: CliArgs,
    fallback_settings: Option<AppSettings>,
    opts: &CliExecutionOptions,
) -> Result<PreparedScreenshotInput, String> {
    let (target, posts, mode, expand_images, width, output, clipboard) = match args.command {
        Some(CliCommand::Screenshot {
            target,
            posts,
            mode,
            expand_images,
            width,
            output,
            clipboard,
        }) => (target, posts, mode, expand_images, width, output, clipboard),
        _ => return Err("Expected 'screenshot' command".to_string()),
    };

    let mut settings = if let Some(ref config_path) = args.config_file {
        AppSettings::load_from(config_path)
            .ok_or_else(|| format!("Failed to load configuration from {}", config_path.display()))?
    } else {
        fallback_settings.unwrap_or_default()
    };

    if let Some(dir) = args.directory {
        settings.storage_directory = dir;
    }

    let (site_parsed, _post_no) = settings
        .site_registry
        .parse_target_url_with_post(&target, &settings.external_archives)
        .ok_or_else(|| {
            format!(
                "Invalid target '{}'. Specify a thread URL or shorthand like '/g/110203754'.",
                target
            )
        })?;
    let target_site_id = match &site_parsed {
        SiteParsedTarget::Thread(tk) => tk.site.clone(),
        SiteParsedTarget::ArchivePost { site, .. } => site.clone(),
        SiteParsedTarget::Board { target, .. } | SiteParsedTarget::Catalog(target) => {
            target.site.clone()
        }
        SiteParsedTarget::Archive { .. } => settings.site_registry.default_site.clone(),
    };

    let persistent_dir = settings.storage_directory.clone();
    let mut repo = build_cli_repository(&settings, opts).for_site(&target_site_id);

    let (board_code, thread_no) = match site_parsed {
        SiteParsedTarget::Thread(tk) => (tk.board.as_str().to_string(), tk.thread_no),
        SiteParsedTarget::ArchivePost { board, post_no, .. } => {
            let b = board.as_str().to_string();
            let resolved = repo
                .maintenance()
                .resolve_post_thread_no(&b, post_no, persistent_dir.exists())
                .await?;
            (b, resolved)
        }
        _ => {
            return Err(format!(
                "Target '{}' is not a thread. Please specify a thread like '/g/110203754'.",
                target
            ));
        }
    };

    let clean_board = ArchiveStore::clean_board(&board_code);
    let already_archived = persistent_dir.exists()
        && repo
            .maintenance()
            .archive()
            .find_thread_dir(&clean_board, thread_no)
            .is_some();
    let persist_to_archive = settings.auto_archive || already_archived;

    let (storage_dir, ephemeral_dir) = if persist_to_archive {
        std::fs::create_dir_all(&persistent_dir).map_err(|e| {
            format!(
                "Failed to create storage directory {}: {}",
                persistent_dir.display(),
                e
            )
        })?;
        (persistent_dir, None)
    } else {
        let eph = std::sync::Arc::new(EphemeralScreenshotDir::create()?);
        let eph_path = eph.path().to_path_buf();
        repo.rebind_storage_directory(&eph_path);
        repo.set_auto_archive(true);
        (eph_path, Some(eph))
    };

    let thread = repo
        .maintenance()
        .prepare_screenshot_thread_and_media(
            &clean_board,
            thread_no,
            &posts,
            mode,
            expand_images,
            width,
            &settings.screenshot_filename_config,
            persist_to_archive,
        )
        .await?;

    Ok(PreparedScreenshotInput {
        repo,
        storage_dir,
        ephemeral_dir,
        settings,
        effective_theme: scry_core::ThemePreset::Dark.colors(),
        board: clean_board,
        thread_no,
        thread,
        posts,
        mode,
        expand_images,
        width,
        output,
        clipboard,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cli_download_command_url() {
        let args = vec![
            "./scry-chan".to_string(),
            "download".to_string(),
            "https://boards.4chan.org/g/thread/110203754".to_string(),
        ];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(
            parsed,
            CliArgs {
                command: Some(CliCommand::Download {
                    target: "https://boards.4chan.org/g/thread/110203754".to_string(),
                }),
                config_file: None,
                directory: None,
                private: false,
            }
        );
    }

    #[test]
    fn test_parse_cli_private_window_flag() {
        let parsed_short = CliArgs::parse(["scry-chan", "-p"]).unwrap();
        assert_eq!(parsed_short.command, None);
        assert!(parsed_short.private);

        let parsed_long = CliArgs::parse(["scry-chan", "--private"]).unwrap();
        assert_eq!(parsed_long.command, None);
        assert!(parsed_long.private);

        let parsed_alias = CliArgs::parse(["scry-chan", "--private-window"]).unwrap();
        assert_eq!(parsed_alias.command, None);
        assert!(parsed_alias.private);
    }

    #[test]
    fn test_parse_cli_download_command_shorthands() {
        let args = vec![
            "scry-chan".to_string(),
            "download".to_string(),
            "/g/110203754".to_string(),
        ];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(
            parsed.command,
            Some(CliCommand::Download {
                target: "/g/110203754".to_string(),
            })
        );

        let args2 = vec![
            "scry-chan".to_string(),
            "download".to_string(),
            "g/thread/110203754".to_string(),
        ];
        let parsed2 = CliArgs::parse(args2).unwrap();
        assert_eq!(
            parsed2.command,
            Some(CliCommand::Download {
                target: "g/thread/110203754".to_string(),
            })
        );
    }

    #[test]
    fn test_parse_cli_config_and_directory_flags() {
        // Flag before command
        let args = vec![
            "scry-chan".to_string(),
            "-c".to_string(),
            "/tmp/my_settings.json".to_string(),
            "-d".to_string(),
            "/tmp/custom_archives".to_string(),
            "download".to_string(),
            "https://boards.4chan.org/g/thread/110203754".to_string(),
        ];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(parsed.config_file, Some(PathBuf::from("/tmp/my_settings.json")));
        assert_eq!(parsed.directory, Some(PathBuf::from("/tmp/custom_archives")));
        assert_eq!(
            parsed.command,
            Some(CliCommand::Download {
                target: "https://boards.4chan.org/g/thread/110203754".to_string(),
            })
        );

        // Long form with equals
        let args2 = vec![
            "scry-chan".to_string(),
            "download".to_string(),
            "--config=/etc/scry-chan.json".to_string(),
            "--directory=/var/data/scry-chan".to_string(),
            "g/110203754".to_string(),
        ];
        let parsed2 = CliArgs::parse(args2).unwrap();
        assert_eq!(parsed2.config_file, Some(PathBuf::from("/etc/scry-chan.json")));
        assert_eq!(parsed2.directory, Some(PathBuf::from("/var/data/scry-chan")));
        assert_eq!(
            parsed2.command,
            Some(CliCommand::Download {
                target: "g/110203754".to_string(),
            })
        );
    }

    #[test]
    fn test_parse_cli_help_flag() {
        let args = vec!["scry-chan".to_string(), "--help".to_string()];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(parsed.command, Some(CliCommand::Help));

        let args2 = vec!["scry-chan".to_string(), "-h".to_string()];
        let parsed2 = CliArgs::parse(args2).unwrap();
        assert_eq!(parsed2.command, Some(CliCommand::Help));
    }

    #[test]
    fn test_parse_cli_no_args_launches_gui() {
        let args = vec!["./scry-chan".to_string()];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(parsed.command, None);
    }

    #[test]
    fn test_parse_cli_missing_args_errors() {
        let args = vec!["scry-chan".to_string(), "download".to_string()];
        assert!(CliArgs::parse(args).is_err());

        let args_c = vec!["scry-chan".to_string(), "-c".to_string()];
        assert!(CliArgs::parse(args_c).is_err());

        let args_d = vec!["scry-chan".to_string(), "-d".to_string()];
        assert!(CliArgs::parse(args_d).is_err());
    }

    #[tokio::test]
    async fn test_run_cli_download_end_to_end() {
        let temp_dir = crate::model::settings::TestSandbox::new("cli_download");

        let args = CliArgs {
            command: Some(CliCommand::Download {
                target: "https://boards.4chan.org/g/thread/100000000".to_string(),
            }),
            config_file: None,
            directory: Some(temp_dir.path().to_path_buf()),
            private: false,
        };

        let summary = run_cli_download(args).await.unwrap();
        assert_eq!(summary.board, "g");
        assert_eq!(summary.thread_no, 100000000);
        assert!(summary.post_count > 0);

        // Verify folder and file structure:
        let ym = ArchiveStore::year_month_from_timestamp(1729324800);
        // 1. Thread JSON: {temp_dir}/4chan/g/{YYYY-MM}/100000000/thread.json
        let thread_json = temp_dir
            .join("4chan")
            .join("g")
            .join(&ym)
            .join("100000000")
            .join("thread.json");
        assert!(thread_json.exists(), "thread.json must exist at expected location");

        // 2. Thumbnails dir: {temp_dir}/4chan/g/{YYYY-MM}/100000000/thumbnails/
        let thumb_dir = temp_dir
            .join("4chan")
            .join("g")
            .join(&ym)
            .join("100000000")
            .join("thumbnails");
        assert!(thumb_dir.exists(), "thumbnails directory must exist at expected location");
    }

    #[tokio::test]
    async fn test_run_cli_download_with_custom_config_file() {
        let temp_dir = crate::model::settings::TestSandbox::new("cli_cfg");

        let custom_archive_dir = temp_dir.join("archive_store");
        let config_file = temp_dir.join("settings.json");

        let settings = AppSettings {
            storage_directory: custom_archive_dir.clone(),
            ..Default::default()
        };
        settings.save_to(&config_file).unwrap();

        let args = CliArgs {
            command: Some(CliCommand::Download {
                target: "/g/100000000".to_string(),
            }),
            config_file: Some(config_file),
            directory: None, // Will use custom_archive_dir from config_file
            private: false,
        };

        let summary = run_cli_download(args).await.unwrap();
        let ym = ArchiveStore::year_month_from_timestamp(1729324800);
        assert_eq!(
            summary.archive_dir,
            custom_archive_dir
                .join("4chan")
                .join("g")
                .join(&ym)
                .join("100000000")
        );
        assert!(
            custom_archive_dir
                .join("4chan")
                .join("g")
                .join(&ym)
                .join("100000000")
                .join("thread.json")
                .exists()
        );
    }

    #[tokio::test]
    async fn test_run_cli_download_rejects_board_target() {
        let args = CliArgs {
            command: Some(CliCommand::Download {
                target: "/g/".to_string(),
            }),
            config_file: None,
            directory: None,
            private: false,
        };

        let err = run_cli_download(args).await.unwrap_err();
        assert!(err.contains("Target '/g/' is a board"));
    }

    #[test]
    fn test_parse_cli_rescan_and_rebuild_commands() {
        let args = vec!["scry-chan".to_string(), "rescan".to_string()];
        let parsed = CliArgs::parse(args).unwrap();
        assert_eq!(parsed.command, Some(CliCommand::Rescan { rebuild: false }));

        let args_rebuild = vec!["scry-chan".to_string(), "rescan".to_string(), "--rebuild".to_string()];
        let parsed_rebuild = CliArgs::parse(args_rebuild).unwrap();
        assert_eq!(parsed_rebuild.command, Some(CliCommand::Rescan { rebuild: true }));

        let args_rebuild_db = vec!["scry-chan".to_string(), "rebuild-db".to_string()];
        let parsed_rebuild_db = CliArgs::parse(args_rebuild_db).unwrap();
        assert_eq!(parsed_rebuild_db.command, Some(CliCommand::Rescan { rebuild: true }));

        let args_dir = vec![
            "scry-chan".to_string(),
            "rescan".to_string(),
            "-d".to_string(),
            "/custom/archive".to_string(),
        ];
        let parsed_dir = CliArgs::parse(args_dir).unwrap();
        assert_eq!(parsed_dir.command, Some(CliCommand::Rescan { rebuild: false }));
        assert_eq!(parsed_dir.directory, Some(PathBuf::from("/custom/archive")));
    }

    #[test]
    fn test_run_cli_rescan_end_to_end() {
        let temp_dir = crate::model::settings::TestSandbox::new("cli_rescan");

        // Populate mock thread archive
        let thread_dir = temp_dir.join("4chan").join("g").join("2024-03").join("5005");
        std::fs::create_dir_all(thread_dir.join("thumbnails")).unwrap();
        let raw_json = r#"{
            "posts": [
                {
                    "no": 5005,
                    "time": 1710000000,
                    "name": "Dev",
                    "sub": "CLI Rescan Test Thread",
                    "com": "Testing local SQLite database rebuild",
                    "tim": 1710000000123,
                    "ext": ".png",
                    "filename": "screenshot",
                    "w": 1920,
                    "h": 1080,
                    "fsize": 512000
                },
                {
                    "no": 5006,
                    "time": 1710000500,
                    "name": "Anonymous",
                    "com": "Looks great!"
                }
            ]
        }"#;
        std::fs::write(thread_dir.join("thread.json"), raw_json).unwrap();
        std::fs::write(thread_dir.join("thumbnails").join("1710000000123s.jpg"), "thumb_bytes").unwrap();

        let args = CliArgs {
            command: Some(CliCommand::Rescan { rebuild: false }),
            config_file: None,
            directory: Some(temp_dir.path().to_path_buf()),
            private: false,
        };

        let report = run_cli_rescan(args).expect("run_cli_rescan should succeed");
        assert_eq!(report.threads_found, 1);
        assert_eq!(report.threads_inserted, 1);
        assert_eq!(report.errors, 0);
        assert!(temp_dir.join("archive.db").exists());

        // Verify record in database
        let db = crate::model::db::ArchiveDatabase::open_or_create(&temp_dir).unwrap();
        let record = db.get_thread("g", 5005).unwrap().expect("Thread 5005 should exist in SQLite database");
        assert_eq!(record.subject, Some("CLI Rescan Test Thread".to_string()));
        assert_eq!(record.comment, Some("Testing local SQLite database rebuild".to_string()));
        assert_eq!(record.author, Some("Dev".to_string()));
        assert_eq!(record.replies_count, 1);
        assert!(record.has_thumbnail);

        // Run rebuild
        let rebuild_args = CliArgs {
            command: Some(CliCommand::Rescan { rebuild: true }),
            config_file: None,
            directory: Some(temp_dir.path().to_path_buf()),
            private: false,
        };
        let report2 = run_cli_rescan(rebuild_args).expect("rebuild should succeed");
        assert_eq!(report2.threads_found, 1);
        assert_eq!(report2.threads_inserted, 1);
    }

    #[test]
    fn test_parse_cli_screenshot_command_and_flags() {
        let args = vec![
            "scry-chan",
            "screenshot",
            "/g/5000",
            "--posts",
            "5000,5002",
            "--mode",
            "images",
            "--expand-images",
            "--width",
            "1200",
            "-o",
            "/tmp/out.png",
            "--clipboard",
        ];
        let parsed = CliArgs::parse(args).expect("screenshot CLI args should parse");
        assert_eq!(
            parsed.command,
            Some(CliCommand::Screenshot {
                target: "/g/5000".to_string(),
                posts: vec![5000, 5002],
                mode: crate::model::session::ThreadViewMode::ImagesOnly,
                expand_images: true,
                width: 1200,
                output: Some(PathBuf::from("/tmp/out.png")),
                clipboard: true,
            })
        );
    }

    #[test]
    fn test_cli_scry_chan_program_name_error_prefix_and_help_strings() {
        // Standalone `scry-chan` argv[0] is stripped cleanly when launching GUI or flags
        let parsed_gui = CliArgs::parse(["scry-chan", "--private"]).expect("scry-chan -p");
        assert_eq!(parsed_gui.command, None);
        assert!(parsed_gui.private);

        // Default parse error hint uses `scry-chan` rather than legacy binary name
        let missing_err = CliArgs::parse(["scry-chan", "download"]).unwrap_err();
        assert!(
            missing_err.contains("scry-chan download"),
            "default CLI error example must reference scry-chan, got: {missing_err}"
        );

        let standalone_help = format_help_for("scry-chan", true);
        assert!(standalone_help.contains("scry-chan - High-performance desktop imageboard client"));
        assert!(standalone_help.contains("scry-chan download <TARGET>"));
        assert!(standalone_help.contains("scry-chan screenshot <TARGET>"));

        let multi_help = format_help_for("scry chan", false);
        assert!(multi_help.contains("scry chan - Imageboard client & archiver plugin CLI"));
        assert!(multi_help.contains("scry chan download <TARGET>"));
        assert!(!multi_help.contains("--new-window"));
    }
}

