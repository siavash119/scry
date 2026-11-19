pub mod cli;
pub mod core;
#[cfg(feature = "egui")]
pub mod egui_view;
#[cfg(feature = "iced")]
pub mod gui;
pub mod model;

pub use cli::CHAN_CLI_SUBCOMMAND_SPECS;
pub use core::{
    CHAN_PLUGIN_ID, ChanCore, ChanOutcome, ChanTopology, Message, QUICK_REPLY_PANEL_KEY,
    TabSession,
};

#[cfg(feature = "egui")]
pub use egui_view::ChanEguiView;
#[cfg(feature = "iced")]
pub use gui::iced_view::{ChanIcedView, ChanViewMessage};

/// Backwards-compatible alias for [`ChanCore`].
pub type ChanPlugin = ChanCore;

/// CLI subcommands registered by [`ChanPlugin`] for standalone (`rschan <subcommand>`) and
/// multi-plugin (`bough chan <subcommand>`) dispatch.
pub const CHAN_CLI_SUBCOMMANDS: &[&str] = &["download", "screenshot", "rescan", "rebuild-db"];

/// Capability diagnostic printed when `screenshot` CLI subcommand is invoked in a zero-GUI build.
pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str =
    "Screenshot capture requires an offscreen UI renderer feature (enable Cargo feature `iced`)";

/// Executes a headless [`ChanPlugin`] CLI subcommand using the isolated plugin directories and
/// effective theme from `ctx` when `--config` or `--directory` are not explicitly passed.
pub fn execute_cli_with_context(
    ctx: &bough_runtime::PluginContext,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    let mut full_args = Vec::with_capacity(args.len() + 1);
    full_args.push(subcommand.to_string());
    full_args.extend(args.iter().cloned());

    let cmd_prefix = if ctx.is_standalone {
        ctx.app_id.clone()
    } else {
        format!("{} {}", ctx.app_id, ctx.plugin_id)
    };

    let mut cli_args = match cli::CliArgs::parse_with_prefix(full_args, &cmd_prefix) {
        Ok(parsed) => parsed,
        Err(err) => {
            tracing::error!(error = %err, "invalid command-line arguments");
            cli::print_help_for(&cmd_prefix, ctx.is_standalone);
            return Err(1);
        }
    };

    let mut fallback_settings = None;
    if cli_args.config_file.is_none() {
        let mut settings = if ctx.config_file.exists() {
            match model::settings::AppSettings::load_from(&ctx.config_file) {
                Some(loaded) => loaded,
                None => {
                    tracing::error!(
                        path = %ctx.config_file.display(),
                        "failed to load plugin configuration"
                    );
                    eprintln!(
                        "Error: Failed to load configuration from {}",
                        ctx.config_file.display()
                    );
                    return Err(1);
                }
            }
        } else {
            model::settings::AppSettings::default()
        };
        settings.bind_default_dirs(
            ctx.default_data_subdir("storage"),
            ctx.default_data_subdir("screenshots"),
        );
        fallback_settings = Some(settings);
    }

    match cli_args.command.clone() {
        Some(cli::CliCommand::Help) | None => {
            cli::print_help_for(&cmd_prefix, ctx.is_standalone);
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
            match rt.block_on(cli::run_cli_download_with_fallback(
                cli_args,
                fallback_settings,
            )) {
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
        #[cfg(feature = "iced")]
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
            let theme = Some(ctx.effective_theme.clone());
            match rt.block_on(
                gui::screenshot::execute_cli_screenshot_with_context_options(
                    cli_args,
                    theme,
                    fallback_settings,
                    ctx.is_sandboxed,
                ),
            ) {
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
        #[cfg(not(feature = "iced"))]
        Some(cli::CliCommand::Screenshot { .. }) => {
            let _ = fallback_settings;
            tracing::error!(
                error = NO_UI_RENDERER_SCREENSHOT_ERROR,
                "screenshot failed"
            );
            eprintln!("Error: {}", NO_UI_RENDERER_SCREENSHOT_ERROR);
            Err(1)
        }
        Some(cli::CliCommand::Rescan { .. }) => {
            cli_args.private = false;
            match cli::run_cli_rescan_with_fallback(cli_args, fallback_settings) {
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

/// Executes a headless [`ChanPlugin`] CLI subcommand using the isolated plugin directories and
/// resolved `shell.json` theme/overrides from `profile` when `--config` or `--directory` are not
/// explicitly passed.
pub fn execute_plugin_cli(
    profile: &bough_runtime::ShellProfile,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    let ctx = profile.load_resolved_plugin_context(CHAN_PLUGIN_ID);
    execute_cli_with_context(&ctx, subcommand, args)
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
        let before_test = source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(source)
            .split("#[cfg(all(test")
            .next()
            .unwrap_or(source);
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
        collect_rs_files(&manifest_dir.join("src/core"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-core/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-runtime/src"), &mut files);
        files.push(manifest_dir.join("src/cli.rs"));
        files.push(ws_root.join("crates/bough-plugin-notes/src/lib.rs"));

        for file in files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            for banned in [
                "crate::gui",
                "bough_iced",
                "iced::",
                "use iced",
                "wgpu",
                "tiny_skia",
                "tiny-skia",
                "crate::egui_view",
                "bough_egui",
                "egui::",
                "use egui",
                "rfd::",
                "use rfd",
            ] {
                assert!(
                    !non_test.contains(banned),
                    "{} must not reference GUI crate or module '{}'",
                    file.display(),
                    banned
                );
            }
        }

        // Verify Cargo manifest feature-gate and zero-GUI boundaries across workspace crates
        let core_toml = std::fs::read_to_string(ws_root.join("crates/bough-core/Cargo.toml"))
            .expect("read bough-core Cargo.toml");
        for banned in ["iced", "bough-runtime", "bough-iced", "wgpu", "tiny-skia", "rfd", "tokio"] {
            assert!(
                !core_toml.contains(banned),
                "bough-core/Cargo.toml must not reference '{banned}'"
            );
        }

        let runtime_toml =
            std::fs::read_to_string(ws_root.join("crates/bough-runtime/Cargo.toml"))
                .expect("read bough-runtime Cargo.toml");
        for banned in ["iced", "bough-iced", "wgpu", "tiny-skia", "egui", "rfd"] {
            assert!(
                !runtime_toml.contains(banned),
                "bough-runtime/Cargo.toml must not reference '{banned}'"
            );
        }

        for rel in [
            "crates/bough-plugin-chan/Cargo.toml",
            "crates/bough-plugin-notes/Cargo.toml",
            "crates/bough/Cargo.toml",
            "Cargo.toml",
        ] {
            let toml_raw = std::fs::read_to_string(ws_root.join(rel))
                .unwrap_or_else(|e| panic!("read {rel}: {e}"));
            let pkg_part = if rel == "Cargo.toml" {
                toml_raw.split("[package]").nth(1).unwrap_or(&toml_raw)
            } else {
                toml_raw.as_str()
            };
            assert!(
                pkg_part.contains("bough-iced = { workspace = true, optional = true }"),
                "{rel} must keep `bough-iced` optional behind Cargo feature `iced`"
            );
            assert!(
                pkg_part.contains("iced = { workspace = true, optional = true }"),
                "{rel} must keep `iced` optional behind Cargo feature `iced`"
            );
        }

        let bough_toml = std::fs::read_to_string(ws_root.join("crates/bough/Cargo.toml"))
            .expect("read bough Cargo.toml");
        assert!(bough_toml.contains("default = [\"iced\", \"chan\", \"notes\"]"));

        let rschan_toml =
            std::fs::read_to_string(ws_root.join("Cargo.toml")).expect("read root Cargo.toml");
        assert!(rschan_toml.contains("default = [\"iced\"]"));

        let iced_toml = std::fs::read_to_string(ws_root.join("crates/bough-iced/Cargo.toml"))
            .expect("read bough-iced Cargo.toml");
        assert!(
            !iced_toml.contains("dirs"),
            "bough-iced/Cargo.toml must not depend directly on `dirs` (directory resolution lives in bough-runtime)"
        );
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
        collect_rs_files(&manifest_dir.join("src/egui_view"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-iced/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/bough-egui/src"), &mut files);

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
        let crate_src_dirs = [
            "src",
            "crates/bough-core/src",
            "crates/bough-runtime/src",
            "crates/bough-iced/src",
            "crates/bough-egui/src",
            "crates/bough-plugin-notes/src",
            "crates/bough-plugin-chan/src",
            "crates/bough/src",
        ];
        assert_eq!(crate_src_dirs.len(), 8);
        let mut files = Vec::new();
        for rel in crate_src_dirs {
            let dir = ws_root.join(rel);
            assert!(dir.is_dir(), "Workspace crate src dir missing: {}", dir.display());
            let before = files.len();
            collect_rs_files(&dir, &mut files);
            assert!(
                files.len() > before,
                "Expected at least 1 .rs source file in {}",
                dir.display()
            );
        }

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

    #[cfg(feature = "egui")]
    #[test]
    fn test_chan_egui_view_mounts_chan_core_and_renders_route_fallbacks() {
        let sandbox = bough_core::TestSandbox::new("chan_egui_mount_test");
        let profile =
            bough_egui::ShellProfile::sandboxed("rschan-egui", "rschan", true, &sandbox);
        let router = bough_egui::ViewRouter::new().with_plugin(crate::ChanPlugin::new_plugin());
        let mut shell = bough_egui::BrowserShell::new(profile, router);
        let ctx = egui::Context::default();

        shell.run_headless_frame(&ctx, egui::RawInput::default());
        shell.submit_url("/g/");
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert!(shell.active_url_input().contains("/g/"));

        shell.submit_url("/g/catalog");
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert!(shell.active_url_input().contains("catalog"));
    }
}
