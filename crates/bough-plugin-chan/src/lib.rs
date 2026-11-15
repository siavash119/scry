pub mod cli;
pub mod gui;
pub mod model;

pub use gui::app::{CHAN_PLUGIN_ID, ChanPlugin};

/// CLI subcommands registered by [`ChanPlugin`] for standalone (`rschan <subcommand>`) and
/// multi-plugin (`bough chan <subcommand>`) dispatch.
pub const CHAN_CLI_SUBCOMMANDS: &[&str] = &["download", "screenshot", "rescan", "rebuild-db"];

/// Executes a headless [`ChanPlugin`] CLI subcommand using the isolated plugin directories from `profile`
/// when `--config` or `--directory` are not explicitly passed.
pub fn execute_plugin_cli(
    profile: &bough_iced::ShellProfile,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    let mut full_args = Vec::with_capacity(args.len() + 1);
    full_args.push(subcommand.to_string());
    full_args.extend(args.iter().cloned());

    let mut cli_args = match cli::CliArgs::parse(full_args) {
        Ok(parsed) => parsed,
        Err(err) => {
            tracing::error!(error = %err, "invalid command-line arguments");
            cli::print_help();
            return Err(1);
        }
    };

    let ctx = profile.plugin_context(CHAN_PLUGIN_ID);
    if cli_args.config_file.is_none() && ctx.config_file.exists() {
        cli_args.config_file = Some(ctx.config_file);
    } else if cli_args.config_file.is_none()
        && cli_args.directory.is_none()
        && std::env::var("RSCHAN_CONFIG_FILE").is_err()
        && std::env::var("RSCHAN_STORAGE_DIR").is_err()
    {
        cli_args.directory = Some(ctx.plugin_data_dir.join("storage"));
    }

    match cli_args.command.clone() {
        Some(cli::CliCommand::Help) | None => {
            cli::print_help();
            Ok(())
        }
        Some(cli::CliCommand::Download { .. }) => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|e| {
                    tracing::error!(error = %e, "failed to initialize async runtime for CLI");
                    eprintln!("Error: {}", e);
                    1
                })?;
            cli_args.private = false;
            match rt.block_on(cli::run_cli_download(cli_args)) {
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
                    Ok(())
                }
                Err(e) => {
                    tracing::error!(error = %e, "download failed");
                    Err(1)
                }
            }
        }
        Some(cli::CliCommand::Screenshot { .. }) => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|e| {
                    tracing::error!(error = %e, "failed to initialize async runtime for CLI");
                    eprintln!("Error: {}", e);
                    1
                })?;
            cli_args.private = false;
            match rt.block_on(gui::screenshot::execute_cli_screenshot(cli_args)) {
                Ok(summary) => {
                    println!(
                        "Screenshot saved: {} ({}x{} px, {} posts)",
                        summary.output_path.display(),
                        summary.width,
                        summary.height,
                        summary.post_count
                    );
                    Ok(())
                }
                Err(e) => {
                    tracing::error!(error = %e, "screenshot failed");
                    eprintln!("Error: {}", e);
                    Err(1)
                }
            }
        }
        Some(cli::CliCommand::Rescan { .. }) => {
            cli_args.private = false;
            match cli::run_cli_rescan(cli_args) {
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
                    Ok(())
                }
                Err(e) => {
                    tracing::error!(error = %e, "rescan failed");
                    eprintln!("Error: {}", e);
                    Err(1)
                }
            }
        }
    }
}

#[cfg(test)]
mod architecture_tests {
    use std::path::{Path, PathBuf};

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_rs_files(&path, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    out.push(path);
                }
            }
        }
    }

    fn strip_cfg_test_module(source: &str) -> String {
        let before_test = source.split("#[cfg(test)]").next().unwrap_or(source);
        before_test
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn workspace_root(manifest_dir: &Path) -> PathBuf {
        manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .unwrap_or(manifest_dir)
            .to_path_buf()
    }

    #[test]
    fn test_domain_and_cli_have_zero_gui_or_iced_dependencies() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ws_root = workspace_root(&manifest_dir);
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/model"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-core/src"), &mut files);
        files.push(manifest_dir.join("src/cli.rs"));

        for file in files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            assert!(
                !non_test.contains("crate::gui"),
                "{} must not depend on crate::gui",
                file.display()
            );
            assert!(
                !non_test.contains("iced::") && !non_test.contains("use iced"),
                "{} must not depend on iced",
                file.display()
            );
        }
    }

    #[test]
    fn test_no_hardcoded_4cdn_urls_outside_endpoint() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let endpoint_file = manifest_dir.join("src/model/api/endpoint.rs");
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src"), &mut files);

        for file in files {
            if file == endpoint_file {
                continue;
            }
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            assert!(
                !non_test.contains("https://i.4cdn.org")
                    && !non_test.contains("https://a.4cdn.org")
                    && !non_test.contains("https://s.4cdn.org"),
                "{} contains hardcoded 4cdn.org URL outside ChanSite endpoint builder",
                file.display()
            );
        }
    }

    #[test]
    fn test_gui_components_do_not_embed_hardcoded_keybind_reminders_in_labels() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ws_root = workspace_root(&manifest_dir);
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/gui/components"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-iced/src"), &mut files);

        for file in files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            for banned in ["(Ctrl+", "(Alt+", "(Shift+", "[Ctrl+", "[Alt+"] {
                assert!(
                    !non_test.contains(banned),
                    "{} embeds hardcoded keybind reminder '{}' in UI text",
                    file.display(),
                    banned
                );
            }
        }
    }

    #[test]
    fn test_zero_unwrap_or_expect_across_workspace_production_code() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ws_root = workspace_root(&manifest_dir);
        let mut files = Vec::new();
        collect_rs_files(&ws_root.join("src"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-core/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-iced/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-plugin-notes/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-plugin-chan/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough/src"), &mut files);

        for file in files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            assert!(
                !non_test.contains(".unwrap("),
                "Production .unwrap() found in {}",
                file.display()
            );
            assert!(
                !non_test.contains(".expect("),
                "Production .expect() found in {}",
                file.display()
            );
        }
    }
}
