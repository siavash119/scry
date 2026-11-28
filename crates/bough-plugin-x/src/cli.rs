use std::path::PathBuf;

use bough_core::PluginCliSubcommand;
use bough_runtime::PluginContext;

use crate::client::XEndpoints;
use crate::client::trends::execute_trends_cli_command;
use crate::model::cookie_store::XCookieStore;

pub const X_CLI_SUBCOMMAND_SPECS: &[PluginCliSubcommand] = &[
    PluginCliSubcommand {
        name: "import-cookies",
        args_synopsis: "[--from-browser [DIR]] [--file <FILE>] [--raw <INPUT>] [<INPUT>]",
        summary: "Import personal .x.com browser session cookies into XPlugin's isolated cookies.json",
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

pub fn parse_import_cookies_args(args: &[String]) -> Result<ImportCookiesCliArgs, String> {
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
                return Err("Usage: bough x import-cookies [--from-browser [DIR]] [--file <FILE>] [--raw <INPUT>] [<INPUT>]".to_string());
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
    execute_x_cli_with_endpoints(ctx, &XEndpoints::default(), 1, subcommand, args)
}

pub fn execute_x_cli_with_endpoints(
    ctx: &PluginContext,
    endpoints: &XEndpoints,
    default_woeid: u32,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    match subcommand {
        "import-cookies" => execute_import_cookies(ctx, args),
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

fn execute_import_cookies(ctx: &PluginContext, args: &[String]) -> Result<(), i32> {
    let parsed = match parse_import_cookies_args(args) {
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

    println!(
        "Imported {} .x.com session cookie(s) into {}",
        imported_count,
        cookie_path.display()
    );
    Ok(())
}
