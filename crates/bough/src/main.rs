use bough_core::{ParsedShellCli, parse_shell_cli_args, strip_profile_dir_args};
use bough_iced::{BrowserShell, ShellProfile, ViewRouter, send_external_open_if_running};

fn build_router() -> ViewRouter {
    #[allow(unused_mut)]
    let mut router = ViewRouter::new();
    #[cfg(feature = "chan")]
    {
        router.register_plugin(bough_plugin_chan::ChanPlugin::new_plugin());
    }
    #[cfg(feature = "notes")]
    {
        router.register_plugin(bough_plugin_notes::NotesPlugin::new());
    }
    router
}

fn subcommand_plugins() -> Vec<(&'static str, &'static [&'static str])> {
    #[allow(unused_mut)]
    let mut list = Vec::new();
    #[cfg(feature = "chan")]
    {
        list.push((
            bough_plugin_chan::CHAN_PLUGIN_ID,
            bough_plugin_chan::CHAN_CLI_SUBCOMMANDS,
        ));
    }
    list
}

fn print_bough_help() {
    println!(
        r#"Bough - Tree Style Tab Desktop Browser Shell

USAGE:
    bough [OPTIONS] [URL...]
    bough <PLUGIN_ID> <SUBCOMMAND> [ARGS...]

OPTIONS:
    -n, --new-window          Open URLs (or a blank tab) in a new browser window
    --private-tab             Open URLs (or a blank tab) as private tabs in an existing regular window
    -p, --private-window      Open a Private Window (no local session, history, or media saved)
    --background, --bg        Open tabs in the background without stealing window focus
    --profile-dir <DIR>       Use <DIR> for config, data, cache, and single-instance IPC socket
    -h, --help                Print this help message

PLUGIN SUBCOMMANDS:
    bough chan download <TARGET>    Download a thread and all media into the local archive
    bough chan screenshot <TARGET>  Render a headless PNG screenshot of a thread or posts
    bough chan rescan               Scan the local archive directory into archive.db
    bough chan rebuild-db           Perform a clean full rebuild of archive.db
"#
    );
}

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new(
                    "warn,wgpu_hal=error,bough=info,bough_core=info,bough_iced=info,bough_plugin_chan=info,bough_plugin_notes=info",
                )
            }),
        )
        .init();

    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "unknown panic payload"
        };
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        tracing::error!(location = %loc, message = %msg, "bough caught panic");
    }));

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let (profile_dir_opt, stripped_args) = match strip_profile_dir_args(&raw_args) {
        Ok(pair) => pair,
        Err(err) => {
            tracing::error!(error = %err, "invalid command-line arguments");
            eprintln!("Error: {}", err);
            print_bough_help();
            std::process::exit(1);
        }
    };
    let mut profile = ShellProfile::multi_plugin("bough", "Bough");
    if let Some(ref dir) = profile_dir_opt {
        profile = profile.with_profile_dir(dir);
    }
    let subcommands = subcommand_plugins();

    match parse_shell_cli_args(&stripped_args, None, &subcommands) {
        Ok(ParsedShellCli::Help) => {
            print_bough_help();
            Ok(())
        }
        Ok(ParsedShellCli::PluginSubcommand {
            plugin_id,
            subcommand,
            args,
        }) => {
            #[cfg(feature = "chan")]
            if plugin_id == bough_plugin_chan::CHAN_PLUGIN_ID {
                if let Err(code) = bough_plugin_chan::execute_plugin_cli(&profile, &subcommand, &args) {
                    std::process::exit(code);
                }
                return Ok(());
            }
            let _ = (&subcommand, &args);
            eprintln!("Error: unknown plugin '{}'", plugin_id);
            std::process::exit(1);
        }
        Ok(ParsedShellCli::GuiLaunch(mut ext_req)) => {
            ext_req.profile_dir = profile_dir_opt;
            if send_external_open_if_running(&profile.runtime_socket_path, &ext_req) {
                return Ok(());
            }

            let initial_req = (!ext_req.is_empty_default()).then_some(ext_req);
            iced::daemon(
                move || {
                    BrowserShell::boot_daemon(
                        profile.clone(),
                        build_router(),
                        initial_req.clone(),
                    )
                },
                BrowserShell::update,
                BrowserShell::view_window,
            )
            .title(BrowserShell::window_title)
            .theme(BrowserShell::theme)
            .subscription(BrowserShell::subscription)
            .run()
        }
        Err(err) => {
            tracing::error!(error = %err, "invalid command-line arguments");
            eprintln!("Error: {}", err);
            print_bough_help();
            std::process::exit(1);
        }
    }
}
