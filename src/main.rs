use rschan::gui::app::IcedApp;

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,wgpu_hal=error,rschan=info")),
        )
        .init();

    let raw_args: Vec<String> = std::env::args().collect();
    let mut launch_private = false;
    if raw_args.len() > 1 {
        match rschan::cli::CliArgs::parse(raw_args) {
            Ok(cli_args) => {
                launch_private = cli_args.private;
                if let Some(cmd) = cli_args.command {
                    match cmd {
                        rschan::cli::CliCommand::Help => {
                            rschan::cli::print_help();
                            return Ok(());
                        }
                        rschan::cli::CliCommand::Download { target } => {
                            let rt = tokio::runtime::Builder::new_multi_thread()
                                .enable_all()
                                .build()
                                .expect("Failed to initialize async runtime for CLI");
                            let download_args = rschan::cli::CliArgs {
                                command: Some(rschan::cli::CliCommand::Download { target }),
                                config_file: cli_args.config_file,
                                directory: cli_args.directory,
                                private: false,
                            };
                            match rt.block_on(rschan::cli::run_cli_download(download_args)) {
                                Ok(summary) => {
                                    tracing::info!(
                                        board = %summary.board,
                                        thread_no = summary.thread_no,
                                        posts = summary.post_count,
                                        thumbnails = summary.thumbnails_downloaded,
                                        originals = summary.originals_downloaded,
                                        location = %summary.archive_dir.display(),
                                        "thread archive complete"
                                    );
                                    return Ok(());
                                }
                                Err(e) => {
                                    tracing::error!(error = %e, "download failed");
                                    std::process::exit(1);
                                }
                            }
                        }
                        rschan::cli::CliCommand::Screenshot {
                            target,
                            posts,
                            mode,
                            expand_images,
                            width,
                            output,
                            clipboard,
                        } => {
                            let rt = tokio::runtime::Builder::new_multi_thread()
                                .enable_all()
                                .build()
                                .expect("Failed to initialize async runtime for CLI");
                            let shot_args = rschan::cli::CliArgs {
                                command: Some(rschan::cli::CliCommand::Screenshot {
                                    target,
                                    posts,
                                    mode,
                                    expand_images,
                                    width,
                                    output,
                                    clipboard,
                                }),
                                config_file: cli_args.config_file,
                                directory: cli_args.directory,
                                private: false,
                            };
                            match rt.block_on(rschan::gui::screenshot::execute_cli_screenshot(
                                shot_args,
                            )) {
                                Ok(summary) => {
                                    println!(
                                        "Screenshot saved: {} ({}x{} px, {} posts)",
                                        summary.output_path.display(),
                                        summary.width,
                                        summary.height,
                                        summary.post_count
                                    );
                                    return Ok(());
                                }
                                Err(e) => {
                                    tracing::error!(error = %e, "screenshot failed");
                                    eprintln!("Error: {}", e);
                                    std::process::exit(1);
                                }
                            }
                        }
                        rschan::cli::CliCommand::Rescan { rebuild } => {
                            let rescan_args = rschan::cli::CliArgs {
                                command: Some(rschan::cli::CliCommand::Rescan { rebuild }),
                                config_file: cli_args.config_file,
                                directory: cli_args.directory,
                                private: false,
                            };
                            match rschan::cli::run_cli_rescan(rescan_args) {
                                Ok(report) => {
                                    println!(
                                        "Local archive database scan complete:\n  Storage dir: {}\n  Database:    {}\n  Threads:     {} found ({} inserted, {} updated, {} errors)\n  Duration:    {:.2?}",
                                        report.storage_dir.display(),
                                        report.db_path.display(),
                                        report.threads_found,
                                        report.threads_inserted,
                                        report.threads_updated,
                                        report.errors,
                                        report.duration
                                    );
                                    return Ok(());
                                }
                                Err(e) => {
                                    tracing::error!(error = %e, "rescan failed");
                                    eprintln!("Error: {}", e);
                                    std::process::exit(1);
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "invalid command-line arguments");
                rschan::cli::print_help();
                std::process::exit(1);
            }
        }
    }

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

    if launch_private {
        iced::daemon(
            IcedApp::boot_daemon_private,
            IcedApp::update,
            IcedApp::view_window,
        )
        .title(IcedApp::window_title)
        .theme(IcedApp::theme)
        .subscription(IcedApp::subscription)
        .run()
    } else {
        iced::daemon(
            IcedApp::boot_daemon,
            IcedApp::update,
            IcedApp::view_window,
        )
        .title(IcedApp::window_title)
        .theme(IcedApp::theme)
        .subscription(IcedApp::subscription)
        .run()
    }
}
