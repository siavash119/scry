use bough_core::{ParsedShellCli, parse_shell_cli_args};
use bough_iced::{BrowserShell, ShellProfile, ViewRouter, send_external_open_if_running};
use bough_plugin_chan::{CHAN_CLI_SUBCOMMANDS, CHAN_PLUGIN_ID, ChanPlugin, execute_plugin_cli};

fn build_standalone_router() -> ViewRouter {
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router
}

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| {
                    tracing_subscriber::EnvFilter::new("warn,wgpu_hal=error,rschan=info")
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
        tracing::error!(location = %loc, message = %msg, "rschan caught panic");
    }));

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let profile = ShellProfile::standalone("rschan", "rschan")
        .with_url_placeholder("Open /board/ or URL...");

    match parse_shell_cli_args(
        &raw_args,
        Some((CHAN_PLUGIN_ID, CHAN_CLI_SUBCOMMANDS)),
        &[],
    ) {
        Ok(ParsedShellCli::Help) => {
            rschan::cli::print_help();
            Ok(())
        }
        Ok(ParsedShellCli::PluginSubcommand {
            subcommand, args, ..
        }) => {
            if let Err(code) = execute_plugin_cli(&profile, &subcommand, &args) {
                std::process::exit(code);
            }
            Ok(())
        }
        Ok(ParsedShellCli::GuiLaunch(ext_req)) => {
            if !ext_req.is_empty_default()
                && send_external_open_if_running(&profile.runtime_socket_path, &ext_req)
            {
                return Ok(());
            }

            let initial_req = (!ext_req.is_empty_default()).then_some(ext_req);
            iced::daemon(
                move || {
                    BrowserShell::boot_daemon(
                        profile.clone(),
                        build_standalone_router(),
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
            rschan::cli::print_help();
            std::process::exit(1);
        }
    }
}
