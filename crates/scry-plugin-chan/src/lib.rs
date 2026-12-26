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

/// CLI subcommands registered by [`ChanPlugin`] for standalone (`scry-chan <subcommand>`) and
/// multi-plugin (`scry chan <subcommand>`) dispatch.
pub const CHAN_CLI_SUBCOMMANDS: &[&str] = cli::CHAN_CLI_SUBCOMMANDS;

/// Capability diagnostic printed when `screenshot` CLI subcommand is invoked in a zero-GUI build.
pub use scry_plugin_sdk::NO_UI_RENDERER_SCREENSHOT_ERROR;

fn load_fallback_settings_for_context(
    ctx: &scry_plugin_sdk::PluginContext,
    config_file: &Option<std::path::PathBuf>,
) -> Result<Option<model::settings::AppSettings>, String> {
    if config_file.is_some() {
        return Ok(None);
    }
    let mut settings = if ctx.config_file.exists() {
        model::settings::AppSettings::load_from(&ctx.config_file).ok_or_else(|| {
            format!(
                "Failed to load configuration from {}",
                ctx.config_file.display()
            )
        })?
    } else {
        model::settings::AppSettings::default()
    };
    settings.bind_default_storage_dir(ctx.default_data_subdir("storage"));
    Ok(Some(settings))
}

fn build_cli_execution_options(ctx: &scry_plugin_sdk::PluginContext) -> cli::CliExecutionOptions {
    cli::CliExecutionOptions {
        cookie_file: Some(ctx.plugin_data_dir.join("cookies.json")),
        shell_default_user_agent: Some(ctx.default_user_agent.clone()),
        cookie_import_source: ctx.cookie_import_source.clone(),
        is_sandboxed: ctx.is_sandboxed,
        proxy_policy: ctx.proxy_policy.clone(),
        screenshots_directory: Some(ctx.screenshots_directory.clone()),
        screenshot_storage_mode: ctx.screenshot_storage_mode,
        screenshot_filename_config: ctx.screenshot_filename_config.clone(),
        timestamp_display_mode: ctx.timestamp_display_mode,
        post_font_size: Some(ctx.post_font_size),
        width_explicit: false,
    }
}

/// Executes a headless [`ChanPlugin`] CLI subcommand using the isolated plugin directories and
/// effective theme from `ctx` when `--config` or `--directory` are not explicitly passed.
pub fn execute_cli_with_context(
    ctx: &scry_plugin_sdk::PluginContext,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    if subcommand == "screenshot" {
        let cli::ExtractedChanGlobalCliFlags {
            config_file,
            directory,
            remaining: screenshot_args,
        } = match cli::extract_chan_global_cli_flags(args) {
            Ok(parsed) => parsed,
            Err(err) => {
                tracing::error!(error = %err, "invalid screenshot command-line arguments");
                eprintln!("Error: {err}");
                return Err(1);
            }
        };
        let fallback_settings = match load_fallback_settings_for_context(ctx, &config_file) {
            Ok(settings) => settings,
            Err(err) => {
                tracing::error!(
                    path = %ctx.config_file.display(),
                    error = %err,
                    "failed to load plugin configuration"
                );
                eprintln!("Error: {err}");
                return Err(1);
            }
        };
        let cli_opts = build_cli_execution_options(ctx);

        type PreparedChanScreenshot = (
            cli::PreparedScreenshotInput,
            core::screenshot::ChanScreenshotJob,
            Option<std::path::PathBuf>,
        );
        #[cfg(not(all(feature = "iced", feature = "egui")))]
        type ChanScreenshotRenderFn =
            fn(&PreparedChanScreenshot) -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String>;

        let prepare = |parsed: &scry_plugin_sdk::CliScreenshotArgs| -> Result<PreparedChanScreenshot, String> {
            let posts = cli::parse_chan_screenshot_posts(&parsed.posts)?;
            let mode = cli::parse_chan_screenshot_mode(parsed.mode.as_deref())?;
            let cli_args = cli::CliArgs {
                command: Some(cli::CliCommand::Screenshot {
                    target: parsed.target.clone(),
                    posts,
                    mode,
                    expand_images: parsed.expand_images,
                    width: parsed.width,
                    output: parsed.output.clone(),
                    clipboard: parsed.clipboard,
                }),
                config_file,
                directory,
                private: false,
            };
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("Failed to initialize async runtime for CLI: {e}"))?;
            let mut prep_opts = cli_opts.clone();
            prep_opts.width_explicit = parsed.width_explicit;
            let mut prep = rt.block_on(cli::prepare_cli_screenshot_with_options(
                cli_args,
                fallback_settings,
                &prep_opts,
            ))?;
            prep.effective_theme = ctx.effective_theme.clone();
            let mut job = core::screenshot::ChanScreenshotJob::from_cli_request(&prep)?;
            let output_path = job.save_dest.take();
            Ok((prep, job, output_path))
        };

        #[cfg(feature = "iced")]
        let render_iced = Some(
            |(_prep, job, output_path): &PreparedChanScreenshot| {
                let post_count = job.plan.post_nos.len();
                let rendered = gui::screenshot::ScreenshotRenderJob::from_core_job(job).execute()?;
                Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
                    png_bytes: rendered.png_bytes,
                    width: rendered.width,
                    height: rendered.height,
                    output_path: output_path.clone(),
                    summary_label: format!("{post_count} posts"),
                })
            },
        );
        #[cfg(not(feature = "iced"))]
        let render_iced: Option<ChanScreenshotRenderFn> = None;

        #[cfg(feature = "egui")]
        let render_egui = Some(
            |(_prep, job, output_path): &PreparedChanScreenshot| {
                let post_count = job.plan.post_nos.len();
                let raw = egui_view::screenshot::render_chan_screenshot_job(job)?;
                Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
                    png_bytes: raw.png_bytes,
                    width: raw.width,
                    height: raw.height,
                    output_path: output_path.clone(),
                    summary_label: format!("{post_count} posts"),
                })
            },
        );
        #[cfg(not(feature = "egui"))]
        let render_egui: Option<ChanScreenshotRenderFn> = None;

        return scry_plugin_sdk::run_cli_screenshot_with_renderers(
            ctx,
            &screenshot_args,
            "<TARGET>",
            cli::CHAN_SCREENSHOT_CAPABILITIES,
            prepare,
            render_iced,
            render_egui,
        );
    }

    let mut full_args = Vec::with_capacity(args.len() + 1);
    full_args.push(subcommand.to_string());
    full_args.extend(args.iter().cloned());

    let cmd_prefix = scry_plugin_sdk::cli_invocation_prefix(ctx);

    let mut cli_args = match cli::CliArgs::parse_with_prefix(full_args, &cmd_prefix) {
        Ok(parsed) => parsed,
        Err(err) => {
            tracing::error!(error = %err, "invalid command-line arguments");
            cli::print_help_for(&cmd_prefix, ctx.is_standalone);
            return Err(1);
        }
    };

    let fallback_settings = match load_fallback_settings_for_context(ctx, &cli_args.config_file) {
        Ok(settings) => settings,
        Err(err) => {
            tracing::error!(
                path = %ctx.config_file.display(),
                error = %err,
                "failed to load plugin configuration"
            );
            eprintln!("Error: {err}");
            return Err(1);
        }
    };

    let cli_opts = build_cli_execution_options(ctx);

    match cli_args.command.clone() {
        Some(cli::CliCommand::Help) | None => {
            cli::print_help_for(&cmd_prefix, ctx.is_standalone);
            Ok(())
        }
        Some(cli::CliCommand::ImportCookies { .. }) => {
            cli_args.private = false;
            match cli::run_cli_import_cookies(cli_args, fallback_settings, &cli_opts) {
                Ok(summary) => {
                    println!(
                        "Imported {} cookie(s) into {} (active domains: {})",
                        summary.imported_count,
                        summary.cookie_file.display(),
                        if summary.domains.is_empty() {
                            "none".to_string()
                        } else {
                            summary.domains.join(", ")
                        }
                    );
                    for (dom, ua) in &summary.bound_user_agents {
                        println!("  Bound User-Agent [{dom}]: {ua}");
                    }
                    for diag in &summary.diagnostics {
                        eprintln!("  Note: {diag}");
                    }
                    Ok(())
                }
                Err(e) => {
                    tracing::error!(error = %e, "import-cookies failed");
                    eprintln!("Error: {}", e);
                    Err(1)
                }
            }
        }
        Some(cli::CliCommand::Download { .. }) => {
            cli_args.private = false;
            let join_res = std::thread::spawn(move || -> Result<cli::DownloadSummary, String> {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("Failed to initialize async runtime for CLI: {e}"))?;
                rt.block_on(cli::run_cli_download_with_options(
                    cli_args,
                    fallback_settings,
                    &cli_opts,
                ))
            })
            .join();
            match join_res {
                Ok(Ok(summary)) => {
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
                Ok(Err(e)) => {
                    tracing::error!(error = %e, "download failed");
                    eprintln!("Error: {}", e);
                    Err(1)
                }
                Err(_) => {
                    tracing::error!("download worker thread terminated unexpectedly");
                    eprintln!("Error: Download worker thread terminated unexpectedly");
                    Err(1)
                }
            }
        }
        Some(cli::CliCommand::Screenshot { .. }) => {
            eprintln!("Error: Unexpected screenshot dispatch");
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
    profile: &scry_plugin_sdk::ShellProfile,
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
            .split("#![cfg(test)]")
            .next()
            .unwrap_or(source)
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

    fn strip_launch_standalone_macro(source: &str) -> String {
        let Some(start) = source.find("macro_rules! launch_standalone") else {
            return source.to_string();
        };
        let mut depth = 0usize;
        let mut saw_open = false;
        let mut end = source.len();
        for (offset, ch) in source[start..].char_indices() {
            if ch == '{' {
                depth += 1;
                saw_open = true;
            } else if ch == '}' && depth > 0 {
                depth -= 1;
                if saw_open && depth == 0 {
                    end = start + offset + ch.len_utf8();
                    break;
                }
            }
        }
        format!("{}{}", &source[..start], &source[end..])
    }

    #[test]
    fn test_domain_and_cli_have_zero_gui_or_iced_dependencies() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ws_root = workspace_root(&manifest_dir);
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/model"), &mut files);
        collect_rs_files(&manifest_dir.join("src/core"), &mut files);
        collect_rs_files(&ws_root.join("crates/scry-core/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/scry-runtime/src"), &mut files);
        files.push(manifest_dir.join("src/cli.rs"));
        files.push(ws_root.join("crates/scry-plugin-notes/src/lib.rs"));

        for file in files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let raw_non_test = strip_cfg_test_module(&content);
            let non_test = if file.ends_with("crates/scry-runtime/src/lib.rs") {
                strip_launch_standalone_macro(&raw_non_test)
            } else {
                raw_non_test
            };
            for banned in [
                "crate::gui",
                "scry_iced",
                "iced::",
                "use iced",
                "wgpu",
                "tiny_skia",
                "tiny-skia",
                "crate::egui_view",
                "scry_egui",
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
        let core_toml = std::fs::read_to_string(ws_root.join("crates/scry-core/Cargo.toml"))
            .expect("read scry-core Cargo.toml");
        for banned in ["iced", "scry-runtime", "scry-iced", "wgpu", "tiny-skia", "rfd", "tokio"] {
            assert!(
                !core_toml.contains(banned),
                "scry-core/Cargo.toml must not reference '{banned}'"
            );
        }

        let runtime_toml =
            std::fs::read_to_string(ws_root.join("crates/scry-runtime/Cargo.toml"))
                .expect("read scry-runtime Cargo.toml");
        for banned in ["iced", "scry-iced", "wgpu", "tiny-skia", "egui", "rfd"] {
            assert!(
                !runtime_toml.contains(banned),
                "scry-runtime/Cargo.toml must not reference '{banned}'"
            );
        }

        let mut iced_feature_tomls = vec![
            "crates/scry-plugin-chan/Cargo.toml",
            "crates/scry-plugin-notes/Cargo.toml",
            "crates/scry-plugin-x/Cargo.toml",
            "Cargo.toml",
        ];
        for opt_rel in ["crates/scry-chan/Cargo.toml", "crates/scry-x/Cargo.toml"] {
            if ws_root.join(opt_rel).exists() {
                iced_feature_tomls.push(opt_rel);
            }
        }
        for rel in iced_feature_tomls {
            let toml_raw = std::fs::read_to_string(ws_root.join(rel))
                .unwrap_or_else(|e| panic!("read {rel}: {e}"));
            let pkg_part = if rel == "Cargo.toml" {
                toml_raw.split("[package]").nth(1).unwrap_or(&toml_raw)
            } else {
                toml_raw.as_str()
            };
            assert!(
                pkg_part.contains("scry-iced = { workspace = true, optional = true }"),
                "{rel} must keep `scry-iced` optional behind Cargo feature `iced`"
            );
            if pkg_part.contains("dep:iced") {
                assert!(
                    pkg_part.contains("iced = { workspace = true, optional = true }"),
                    "{rel} must keep `iced` optional behind Cargo feature `iced`"
                );
            }
        }

        let root_pkg_toml =
            std::fs::read_to_string(ws_root.join("Cargo.toml")).expect("read root Cargo.toml");
        assert!(root_pkg_toml.contains("default = [\"iced\""));

        let iced_toml = std::fs::read_to_string(ws_root.join("crates/scry-iced/Cargo.toml"))
            .expect("read scry-iced Cargo.toml");
        assert!(
            !iced_toml.contains("dirs"),
            "scry-iced/Cargo.toml must not depend directly on `dirs` (directory resolution lives in scry-runtime)"
        );
    }

    #[test]
    fn test_cross_toolkit_zero_contamination_and_zero_http_image_loader_guards() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ws_root = workspace_root(&manifest_dir);

        // 1. Verify Cargo workspace membership of core, runtime, frontends, and plugins
        let root_toml =
            std::fs::read_to_string(ws_root.join("Cargo.toml")).expect("read root Cargo.toml");
        for expected_member in [
            "\".\"",
            "\"crates/scry-core\"",
            "\"crates/scry-runtime\"",
            "\"crates/scry-iced\"",
            "\"crates/scry-egui\"",
            "\"crates/scry-plugin-notes\"",
            "\"crates/scry-plugin-chan\"",
            "\"crates/scry-plugin-x\"",
            "\"crates/scry-chan\"",
            "\"crates/scry-x\"",
        ] {
            assert!(
                root_toml.contains(expected_member),
                "Workspace Cargo.toml missing expected member {expected_member}"
            );
        }

        // 2. Zero `iced` crate dependencies or source imports in `scry-egui` and in non-`iced`
        //    modules of `scry-plugin-chan` and `scry-plugin-notes`
        let egui_toml = std::fs::read_to_string(ws_root.join("crates/scry-egui/Cargo.toml"))
            .expect("read scry-egui Cargo.toml");
        for banned_dep in [
            "iced",
            "scry-iced",
            "tiny-skia",
            "tiny_skia",
            "cosmic-text",
            "cosmic_text",
        ] {
            assert!(
                !egui_toml.contains(banned_dep),
                "scry-egui/Cargo.toml must have zero `{banned_dep}` dependencies"
            );
        }

        let mut non_iced_rs = Vec::new();
        collect_rs_files(&ws_root.join("crates/scry-egui/src"), &mut non_iced_rs);
        collect_rs_files(&manifest_dir.join("src/model"), &mut non_iced_rs);
        collect_rs_files(&manifest_dir.join("src/core"), &mut non_iced_rs);
        collect_rs_files(&manifest_dir.join("src/egui_view"), &mut non_iced_rs);
        non_iced_rs.push(manifest_dir.join("src/cli.rs"));
        non_iced_rs.push(ws_root.join("crates/scry-plugin-notes/src/egui_view.rs"));

        for file in &non_iced_rs {
            let content = std::fs::read_to_string(file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            for banned in [
                "scry_iced",
                "iced::",
                "use iced",
                "crate::gui",
                "crate::iced_view",
                "tiny_skia",
                "tiny-skia",
            ] {
                assert!(
                    !non_test.contains(banned),
                    "{} must have zero Iced imports or references ('{}')",
                    file.display(),
                    banned
                );
            }
        }

        // Also check `scry-plugin-notes/src/lib.rs` (excluding its 2-line `#[cfg(feature = "iced")]` module export)
        let notes_lib_raw =
            std::fs::read_to_string(ws_root.join("crates/scry-plugin-notes/src/lib.rs"))
                .expect("read scry-plugin-notes/src/lib.rs");
        let notes_lib_non_test = strip_cfg_test_module(&notes_lib_raw);
        for banned in ["scry_iced", "iced::", "use iced", "tiny_skia", "tiny-skia"] {
            assert!(
                !notes_lib_non_test.contains(banned),
                "scry-plugin-notes/src/lib.rs must have zero direct Iced imports ('{banned}')"
            );
        }

        // Verify `egui` and `egui-glow` Cargo feature tables never pull `iced` or `scry-iced`
        let mut egui_feature_tomls = vec![
            "crates/scry-plugin-notes/Cargo.toml",
            "crates/scry-plugin-chan/Cargo.toml",
            "crates/scry-plugin-x/Cargo.toml",
            "Cargo.toml",
        ];
        for opt_rel in ["crates/scry-chan/Cargo.toml", "crates/scry-x/Cargo.toml"] {
            if ws_root.join(opt_rel).exists() {
                egui_feature_tomls.push(opt_rel);
            }
        }
        for rel in egui_feature_tomls {
            let toml_raw = std::fs::read_to_string(ws_root.join(rel))
                .unwrap_or_else(|e| panic!("read {rel}: {e}"));
            let features_sec = toml_raw
                .split("[features]")
                .nth(1)
                .and_then(|s| s.split("\n[").next())
                .unwrap_or("");
            for line in features_sec.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("egui ") || trimmed.starts_with("egui-glow ") {
                    assert!(
                        !trimmed.contains("iced"),
                        "{rel} feature `{trimmed}` must never pull `iced` or `scry-iced`"
                    );
                }
            }
        }

        // 3. Zero `egui` crate dependencies or source imports in `scry-core`, `scry-runtime`,
        //    `scry-iced`, and `iced`-only plugin view modules
        for rel in [
            "crates/scry-core/Cargo.toml",
            "crates/scry-runtime/Cargo.toml",
            "crates/scry-iced/Cargo.toml",
        ] {
            let toml_raw = std::fs::read_to_string(ws_root.join(rel))
                .unwrap_or_else(|e| panic!("read {rel}: {e}"));
            for banned_dep in [
                "egui",
                "eframe",
                "scry-egui",
                "egui_extras",
                "egui_virtual_list",
                "egui-wgpu",
            ] {
                assert!(
                    !toml_raw.contains(banned_dep),
                    "{rel} must have zero `{banned_dep}` dependencies"
                );
            }
        }

        let mut zero_egui_rs = Vec::new();
        collect_rs_files(&ws_root.join("crates/scry-core/src"), &mut zero_egui_rs);
        collect_rs_files(&ws_root.join("crates/scry-runtime/src"), &mut zero_egui_rs);
        collect_rs_files(&ws_root.join("crates/scry-iced/src"), &mut zero_egui_rs);
        collect_rs_files(&manifest_dir.join("src/gui"), &mut zero_egui_rs);
        zero_egui_rs.push(ws_root.join("crates/scry-plugin-notes/src/iced_view.rs"));

        for file in &zero_egui_rs {
            let content = std::fs::read_to_string(file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let raw_non_test = strip_cfg_test_module(&content);
            let non_test = if file.ends_with("crates/scry-runtime/src/lib.rs") {
                strip_launch_standalone_macro(&raw_non_test)
            } else {
                raw_non_test
            };
            for banned in [
                "scry_egui",
                "egui::",
                "use egui",
                "eframe::",
                "use eframe",
                "egui_extras",
                "egui_virtual_list",
                "egui_wgpu",
                "crate::egui_view",
            ] {
                assert!(
                    !non_test.contains(banned),
                    "{} must have zero egui imports or references ('{}')",
                    file.display(),
                    banned
                );
            }
        }

        // 4. Zero `http` image-loader feature in `scry-egui` (`egui_extras` must never fetch remote URLs)
        let egui_extras_ws_line = root_toml
            .lines()
            .find(|l| l.trim_start().starts_with("egui_extras"))
            .expect("workspace egui_extras dependency line");
        assert!(
            egui_extras_ws_line.contains("default-features = false"),
            "workspace egui_extras must disable default features: {egui_extras_ws_line}"
        );
        for banned_http in ["\"http\"", "\"all_loaders\"", "ehttp"] {
            assert!(
                !egui_extras_ws_line.contains(banned_http) && !egui_toml.contains(banned_http),
                "egui_extras / scry-egui must never enable `{banned_http}` HTTP loader"
            );
        }

        let cargo_lock =
            std::fs::read_to_string(ws_root.join("Cargo.lock")).expect("read Cargo.lock");
        if let Some(egui_extras_pkg) = cargo_lock
            .split("[[package]]")
            .find(|block| block.contains("name = \"egui_extras\""))
        {
            assert!(
                !egui_extras_pkg.contains("ehttp"),
                "Cargo.lock egui_extras package must have zero `ehttp` HTTP dependency: {egui_extras_pkg}"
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
        collect_rs_files(&manifest_dir.join("src/egui_view"), &mut files);
        collect_rs_files(&ws_root.join("crates/scry-iced/src"), &mut files);
        collect_rs_files(&ws_root.join("crates/scry-egui/src"), &mut files);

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
            "crates/scry-core/src",
            "crates/scry-runtime/src",
            "crates/scry-iced/src",
            "crates/scry-egui/src",
            "crates/scry-plugin-notes/src",
            "crates/scry-plugin-chan/src",
            "crates/scry-plugin-x/src",
            "crates/scry-chan/src",
            "crates/scry-x/src",
        ];
        assert_eq!(crate_src_dirs.len(), 10);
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

    #[test]
    fn test_chan_repository_privacy_and_zero_sync_disk_or_legacy_loaded_guards() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        // 1. `src/model/repository.rs` must stay domain-typed with zero `crate::core` dependency
        let repo_src = strip_cfg_test_module(
            &std::fs::read_to_string(manifest_dir.join("src/model/repository.rs"))
                .expect("read repository.rs"),
        );
        assert!(
            !repo_src.contains("crate::core"),
            "src/model/repository.rs must not depend on crate::core"
        );

        // 2. Legacy synchronous `*Loaded` message variants & UI-thread prep helpers must not exist
        let mut core_and_gui_files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/core"), &mut core_and_gui_files);
        collect_rs_files(&manifest_dir.join("src/gui"), &mut core_and_gui_files);
        collect_rs_files(&manifest_dir.join("src/egui_view"), &mut core_and_gui_files);
        for file in &core_and_gui_files {
            let non_test = strip_cfg_test_module(
                &std::fs::read_to_string(file)
                    .unwrap_or_else(|e| panic!("read {}: {e}", file.display())),
            );
            for retired in [
                "::ThreadLoaded",
                "::BoardLoaded",
                "::CatalogLoaded",
                "::MergedLoaded",
                "::ArchivePostThreadResolved",
                "::ThreadAutoUpdated",
                "\n    ThreadLoaded {",
                "\n    BoardLoaded {",
                "\n    CatalogLoaded {",
                "\n    MergedLoaded {",
                "\n    ArchivePostThreadResolved {",
                "\n    ThreadAutoUpdated {",
                "prepare_legacy_thread_result",
                "apply_thread_fetch_result",
            ] {
                assert!(
                    !non_test.contains(retired),
                    "{} must not contain retired legacy synchronous variant/helper `{retired}`",
                    file.display()
                );
            }
        }

        // 3. Zero synchronous filesystem JSON reads or SQLite `(You)` queries in `src/core/update/` & `src/core/plugin.rs`
        let mut ui_thread_files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/core/update"), &mut ui_thread_files);
        ui_thread_files.push(manifest_dir.join("src/core/plugin.rs"));
        for file in &ui_thread_files {
            let non_test = strip_cfg_test_module(
                &std::fs::read_to_string(file)
                    .unwrap_or_else(|e| panic!("read {}: {e}", file.display())),
            );
            for banned_sync_io in [
                ".load_thread(",
                ".load_cached_file(",
                ".get_user_posts_",
                ".toggle_user_post(",
                ".record_user_post(",
                ".set_user_post(",
                ".remove_user_post(",
                ".delete_thread(",
                ".for_tab(",
            ] {
                assert!(
                    !non_test.contains(banned_sync_io),
                    "{} must not perform synchronous UI-thread I/O or manual client scoping `{banned_sync_io}`",
                    file.display()
                );
            }
        }

        // 4. Views & screenshot jobs resolve media via `ChanRepository::peek_media` rather than paired `(ChanClient, Option<ArchiveStore>)`
        let mut view_and_shot_files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/gui"), &mut view_and_shot_files);
        collect_rs_files(&manifest_dir.join("src/egui_view"), &mut view_and_shot_files);
        view_and_shot_files.push(manifest_dir.join("src/core/screenshot.rs"));
        for file in &view_and_shot_files {
            let non_test = strip_cfg_test_module(
                &std::fs::read_to_string(file)
                    .unwrap_or_else(|e| panic!("read {}: {e}", file.display())),
            );
            for banned in ["ChanClient", "Option<ArchiveStore>", "Option<&'a ArchiveStore>"] {
                assert!(
                    !non_test.contains(banned),
                    "{} must use ChanRepository (`peek_media`) instead of `{banned}`",
                    file.display()
                );
            }
        }
    }

    #[cfg(feature = "egui")]
    #[test]
    fn test_chan_egui_view_mounts_chan_core_and_renders_route_fallbacks() {
        let sandbox = scry_core::TestSandbox::new("chan_egui_mount_test");
        let profile =
            scry_egui::ShellProfile::sandboxed("scry-chan-egui", "scry-chan", true, &sandbox);
        let router = scry_egui::ViewRouter::new().with_plugin(crate::ChanPlugin::new_plugin());
        let mut shell = scry_egui::BrowserShell::new(profile, router);
        let ctx = egui::Context::default();

        shell.run_headless_frame(&ctx, egui::RawInput::default());
        shell.submit_url("/g/");
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert!(shell.active_url_input().contains("/g/"));

        shell.submit_url("/g/catalog");
        shell.run_headless_frame(&ctx, egui::RawInput::default());
        assert!(shell.active_url_input().contains("catalog"));
    }

    #[cfg(feature = "iced")]
    #[test]
    fn test_iced_views_emit_direct_chan_iced_events_without_shadow_ui_message_enums() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut gui_files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/gui"), &mut gui_files);
        for file in gui_files {
            let content = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read {}: {}", file.display(), e));
            let non_test = strip_cfg_test_module(&content);
            for banned in [
                "pub enum QuickReplyMessage",
                "pub enum PostStreamMessage",
                "pub enum BoardMessage",
                "pub enum ArchiveMessage",
                "fn map_quick_reply_ui_message",
                "fn map_post_stream_ui_message",
                "fn map_board_ui_message",
                "fn map_archive_ui_message",
                "fn map_catalog_ui_message",
            ] {
                assert!(
                    !non_test.contains(banned),
                    "{} must not define shadow UI message enum or pass-through mapper `{}`",
                    file.display(),
                    banned
                );
            }
        }
    }
}
