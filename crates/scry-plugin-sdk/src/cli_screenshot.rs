//! Toolkit-free CLI `StreamScreenshot` argument parser, toolkit dispatcher, atomic persistence,
//! and sandbox-safe clipboard runner shared across content plugins.

use std::path::PathBuf;

use crate::profile::{PluginContext, copy_png_to_system_clipboard};
use crate::verified_io::write_atomic_0600;

/// Default offscreen CLI screenshot viewport width in logical pixels.
pub const DEFAULT_CLI_SCREENSHOT_WIDTH: u32 = 960;
/// Minimum allowed `--width` / `-w` value in logical pixels.
pub const MIN_CLI_SCREENSHOT_WIDTH: u32 = 240;
/// Maximum allowed `--width` / `-w` value in logical pixels.
pub const MAX_CLI_SCREENSHOT_WIDTH: u32 = 4096;

/// Capability diagnostic returned when CLI screenshot capture is invoked in a binary built
/// without any offscreen UI renderer feature (`iced` or `egui`).
pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str =
    "CLI screenshot requires at least one UI renderer Cargo feature (`iced` or `egui`) enabled";

/// Feature capabilities advertised by a plugin's CLI `screenshot` subcommand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CliScreenshotCapabilities {
    pub supports_expand_images: bool,
    pub supports_mode: bool,
}

impl CliScreenshotCapabilities {
    /// Formats the CLI argument synopsis matching the plugin's enabled capabilities.
    pub fn format_synopsis(self, target_placeholder: &str) -> String {
        let mut parts = vec![
            target_placeholder.to_string(),
            "[--posts <IDS>]".to_string(),
        ];
        if self.supports_mode {
            parts.push("[--mode <MODE>]".to_string());
        }
        parts.push("[--width <PX>]".to_string());
        if self.supports_expand_images {
            parts.push("[--expand-images]".to_string());
        }
        parts.push("[-o <PATH>]".to_string());
        parts.push("[--clipboard]".to_string());
        parts.join(" ")
    }

    /// Formats the full `Usage: ...` line for this plugin's CLI `screenshot` subcommand.
    pub fn format_usage(self, cmd_prefix: &str, target_placeholder: &str) -> String {
        format!(
            "Usage: {cmd_prefix} screenshot {}",
            self.format_synopsis(target_placeholder)
        )
    }
}

/// Parsed CLI arguments for a plugin's `screenshot` subcommand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliScreenshotArgs {
    pub target: String,
    pub posts: Vec<String>,
    pub mode: Option<String>,
    pub width: u32,
    pub width_explicit: bool,
    pub expand_images: bool,
    pub output: Option<PathBuf>,
    pub clipboard: bool,
}

impl Default for CliScreenshotArgs {
    fn default() -> Self {
        Self {
            target: String::new(),
            posts: Vec::new(),
            mode: None,
            width: DEFAULT_CLI_SCREENSHOT_WIDTH,
            width_explicit: false,
            expand_images: false,
            output: None,
            clipboard: false,
        }
    }
}

/// Outcome of [`parse_cli_screenshot_args_or_help`], separating explicit `-h`/`--help` from errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliScreenshotParseOutcome {
    Parsed(CliScreenshotArgs),
    Help(String),
}

/// Selected UI toolkit renderer for a CLI screenshot run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliScreenshotToolkit {
    Iced,
    Egui,
}

/// Rendered PNG payload and metadata handed to [`finalize_cli_screenshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliScreenshotRenderOutput {
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub output_path: Option<PathBuf>,
    pub summary_label: String,
}

/// Clamps a pixel width into [`MIN_CLI_SCREENSHOT_WIDTH`]..=[`MAX_CLI_SCREENSHOT_WIDTH`].
pub const fn clamp_cli_screenshot_width(width: u32) -> u32 {
    if width < MIN_CLI_SCREENSHOT_WIDTH {
        MIN_CLI_SCREENSHOT_WIDTH
    } else if width > MAX_CLI_SCREENSHOT_WIDTH {
        MAX_CLI_SCREENSHOT_WIDTH
    } else {
        width
    }
}

/// Returns the canonical CLI invocation prefix for `ctx` (`<app>` in standalone builds or
/// `<app> <plugin>` in multi-plugin builds).
pub fn cli_invocation_prefix(ctx: &PluginContext) -> String {
    if ctx.is_standalone {
        ctx.app_id.clone()
    } else {
        format!("{} {}", ctx.app_id, ctx.plugin_id)
    }
}

/// Returns `true` if `args` contains an explicit `--width` / `-w` flag.
pub fn cli_screenshot_args_specify_width(args: &[String]) -> bool {
    args.iter()
        .any(|a| matches!(a.as_str(), "--width" | "-w") || a.starts_with("--width="))
}

fn parse_width_value(raw: &str) -> Result<u32, String> {
    let w = raw
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("Invalid --width '{raw}' (expected pixel integer)"))?;
    if !(MIN_CLI_SCREENSHOT_WIDTH..=MAX_CLI_SCREENSHOT_WIDTH).contains(&w) {
        return Err(format!(
            "--width must be between {MIN_CLI_SCREENSHOT_WIDTH} and {MAX_CLI_SCREENSHOT_WIDTH} (got {w})"
        ));
    }
    Ok(w)
}

fn push_comma_separated_posts(out: &mut Vec<String>, raw: &str) {
    for part in raw.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
}

/// Parses CLI `screenshot` flags into [`CliScreenshotParseOutcome`], honoring capability gates
/// (`supports_expand_images`, `supports_mode`) and width bounds (`240..=4096`, default `960`).
pub fn parse_cli_screenshot_args_or_help(
    args: &[String],
    cmd_prefix: &str,
    target_placeholder: &str,
    caps: CliScreenshotCapabilities,
) -> Result<CliScreenshotParseOutcome, String> {
    let usage = caps.format_usage(cmd_prefix, target_placeholder);
    let mut parsed = CliScreenshotArgs::default();
    let mut i = 0usize;

    while i < args.len() {
        let arg = args[i].as_str();
        if matches!(arg, "-h" | "--help") {
            return Ok(CliScreenshotParseOutcome::Help(usage));
        }

        if let Some(val) = arg.strip_prefix("--posts=") {
            push_comma_separated_posts(&mut parsed.posts, val);
            i += 1;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--width=") {
            parsed.width = parse_width_value(val)?;
            parsed.width_explicit = true;
            i += 1;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--output=") {
            if val.trim().is_empty() {
                return Err("Missing destination file path after -o/--output".to_string());
            }
            parsed.output = Some(PathBuf::from(val));
            i += 1;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--mode=") {
            if !caps.supports_mode {
                return Err(
                    "Flag --mode is not supported by this plugin's screenshot command".to_string(),
                );
            }
            if val.trim().is_empty() {
                return Err("Missing mode value after -m/--mode".to_string());
            }
            parsed.mode = Some(val.trim().to_string());
            i += 1;
            continue;
        }

        match arg {
            "--posts" | "-p" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing post/entry IDs after --posts".to_string());
                };
                push_comma_separated_posts(&mut parsed.posts, next);
                i += 1;
            }
            "--width" | "-w" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing pixel width after --width".to_string());
                };
                parsed.width = parse_width_value(next)?;
                parsed.width_explicit = true;
                i += 1;
            }
            "--output" | "-o" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing destination file path after -o/--output".to_string());
                };
                if next.trim().is_empty() {
                    return Err("Missing destination file path after -o/--output".to_string());
                }
                parsed.output = Some(PathBuf::from(next));
                i += 1;
            }
            "--clipboard" => {
                parsed.clipboard = true;
            }
            "--expand-images" => {
                if !caps.supports_expand_images {
                    return Err(
                        "Flag --expand-images is not supported by this plugin's screenshot command"
                            .to_string(),
                    );
                }
                parsed.expand_images = true;
            }
            "--mode" | "-m" => {
                if !caps.supports_mode {
                    return Err(
                        "Flag --mode is not supported by this plugin's screenshot command"
                            .to_string(),
                    );
                }
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing mode value after -m/--mode".to_string());
                };
                if next.trim().is_empty() {
                    return Err("Missing mode value after -m/--mode".to_string());
                }
                parsed.mode = Some(next.trim().to_string());
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for screenshot: {other}"));
            }
            pos => {
                if parsed.target.is_empty() {
                    parsed.target = pos.to_string();
                } else {
                    return Err(format!("Unexpected extra argument '{pos}'. {usage}"));
                }
            }
        }
        i += 1;
    }

    if parsed.target.trim().is_empty() {
        return Err(format!("Missing {target_placeholder} argument. {usage}"));
    }

    Ok(CliScreenshotParseOutcome::Parsed(parsed))
}

/// Parses CLI `screenshot` flags into [`CliScreenshotArgs`], returning `Err(usage)` when
/// `-h` / `--help` is requested (matching existing plugin `parse_screenshot_cli_args` contracts).
pub fn parse_cli_screenshot_args(
    args: &[String],
    cmd_prefix: &str,
    target_placeholder: &str,
    caps: CliScreenshotCapabilities,
) -> Result<CliScreenshotArgs, String> {
    match parse_cli_screenshot_args_or_help(args, cmd_prefix, target_placeholder, caps)? {
        CliScreenshotParseOutcome::Parsed(parsed) => Ok(parsed),
        CliScreenshotParseOutcome::Help(usage) => Err(usage),
    }
}

/// Selects the active offscreen screenshot toolkit from `toolkit_id` and compiled renderer
/// availability, returning a clear capability diagnostic if no compatible renderer is available.
pub fn resolve_cli_screenshot_toolkit(
    toolkit_id: &str,
    iced_available: bool,
    egui_available: bool,
) -> Result<CliScreenshotToolkit, String> {
    if !iced_available && !egui_available {
        return Err(NO_UI_RENDERER_SCREENSHOT_ERROR.to_string());
    }

    let tk = toolkit_id.trim();
    if tk.eq_ignore_ascii_case("egui") {
        if egui_available {
            Ok(CliScreenshotToolkit::Egui)
        } else {
            Err(
                "Toolkit 'egui' is not compiled into this binary (enable Cargo feature `egui`)"
                    .to_string(),
            )
        }
    } else if tk.eq_ignore_ascii_case("iced") {
        if iced_available {
            Ok(CliScreenshotToolkit::Iced)
        } else {
            Err(
                "Toolkit 'iced' is not compiled into this binary (enable Cargo feature `iced`)"
                    .to_string(),
            )
        }
    } else if iced_available {
        Ok(CliScreenshotToolkit::Iced)
    } else {
        Ok(CliScreenshotToolkit::Egui)
    }
}

/// Persists rendered PNG bytes atomically (`0600`), optionally copies them to the clipboard
/// (honoring `is_sandboxed` so tests never touch the OS clipboard), and formats the stdout summary.
pub fn finalize_cli_screenshot(
    out: CliScreenshotRenderOutput,
    clipboard: bool,
    is_sandboxed: bool,
) -> Result<String, String> {
    if let Some(ref path) = out.output_path {
        write_atomic_0600(path, &out.png_bytes)?;
    }

    if clipboard {
        copy_png_to_system_clipboard(&out.png_bytes, is_sandboxed)?;
    }

    let label = out.summary_label.trim();
    let dims = if label.is_empty() {
        format!("{}x{} px", out.width, out.height)
    } else {
        format!("{}x{} px, {label}", out.width, out.height)
    };

    if let Some(ref path) = out.output_path {
        Ok(format!("Screenshot saved: {} ({dims})", path.display()))
    } else if clipboard {
        Ok(format!("Screenshot copied to clipboard ({dims})"))
    } else {
        Ok(format!("Screenshot rendered ({dims})"))
    }
}

/// Runs the full CLI screenshot pipeline (help check, toolkit dispatch, arg parsing, plugin
/// preparation, renderer invocation, atomic `0600` save, and sandbox-safe clipboard copy),
/// returning the human-readable stdout line on success.
#[allow(clippy::too_many_arguments)]
pub fn run_cli_screenshot_outcome<P, PrepareFn, IcedFn, EguiFn>(
    ctx: &PluginContext,
    args: &[String],
    target_placeholder: &str,
    caps: CliScreenshotCapabilities,
    prepare: PrepareFn,
    render_iced: Option<IcedFn>,
    render_egui: Option<EguiFn>,
) -> Result<String, String>
where
    PrepareFn: FnOnce(&CliScreenshotArgs) -> Result<P, String>,
    IcedFn: FnOnce(&P) -> Result<CliScreenshotRenderOutput, String>,
    EguiFn: FnOnce(&P) -> Result<CliScreenshotRenderOutput, String>,
{
    let cmd_prefix = cli_invocation_prefix(ctx);
    if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
        return Ok(caps.format_usage(&cmd_prefix, target_placeholder));
    }

    let toolkit = resolve_cli_screenshot_toolkit(
        &ctx.toolkit_id,
        render_iced.is_some(),
        render_egui.is_some(),
    )?;

    let mut parsed =
        parse_cli_screenshot_args(args, &cmd_prefix, target_placeholder, caps)?;
    if !cli_screenshot_args_specify_width(args)
        && let Some(ctx_width) = ctx.screenshot_render_width
    {
        parsed.width = clamp_cli_screenshot_width(ctx_width);
    }

    let prepared = prepare(&parsed)?;
    let rendered = match toolkit {
        CliScreenshotToolkit::Iced => match render_iced {
            Some(f) => f(&prepared)?,
            None => {
                return Err(
                    "Toolkit 'iced' is not compiled into this binary (enable Cargo feature `iced`)"
                        .to_string(),
                );
            }
        },
        CliScreenshotToolkit::Egui => match render_egui {
            Some(f) => f(&prepared)?,
            None => {
                return Err(
                    "Toolkit 'egui' is not compiled into this binary (enable Cargo feature `egui`)"
                        .to_string(),
                );
            }
        },
    };

    finalize_cli_screenshot(rendered, parsed.clipboard, ctx.is_sandboxed)
}

/// Executes [`run_cli_screenshot_outcome`], printing the summary (or help) to stdout on success
/// or logging and printing the error to stderr with exit code `1` on failure.
#[allow(clippy::too_many_arguments)]
pub fn run_cli_screenshot_with_renderers<P, PrepareFn, IcedFn, EguiFn>(
    ctx: &PluginContext,
    args: &[String],
    target_placeholder: &str,
    caps: CliScreenshotCapabilities,
    prepare: PrepareFn,
    render_iced: Option<IcedFn>,
    render_egui: Option<EguiFn>,
) -> Result<(), i32>
where
    PrepareFn: FnOnce(&CliScreenshotArgs) -> Result<P, String>,
    IcedFn: FnOnce(&P) -> Result<CliScreenshotRenderOutput, String>,
    EguiFn: FnOnce(&P) -> Result<CliScreenshotRenderOutput, String>,
{
    match run_cli_screenshot_outcome(
        ctx,
        args,
        target_placeholder,
        caps,
        prepare,
        render_iced,
        render_egui,
    ) {
        Ok(line) => {
            println!("{line}");
            Ok(())
        }
        Err(err) => {
            tracing::error!(plugin_id = %ctx.plugin_id, error = %err, "CLI screenshot failed");
            eprintln!("Error: {err}");
            Err(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{ShellProfile, take_sandboxed_clipboard_png};
    use scry_core::TestSandbox;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn test_parse_cli_screenshot_args_flags_defaults_and_dedup() {
        let caps = CliScreenshotCapabilities {
            supports_expand_images: true,
            supports_mode: true,
        };
        let parsed = parse_cli_screenshot_args(
            &vec_s(&[
                "https://example.org/thread/1",
                "-p",
                "10, 20, 10, ",
                "--posts=30,20",
                "-w",
                "1280",
                "-m",
                "all",
                "--expand-images",
                "-o",
                "/tmp/shot.png",
                "--clipboard",
            ]),
            "scry chan",
            "<URL>",
            caps,
        )
        .expect("parse args");

        assert_eq!(parsed.target, "https://example.org/thread/1");
        assert_eq!(parsed.posts, vec!["10", "20", "30"]);
        assert_eq!(parsed.width, 1280);
        assert_eq!(parsed.mode.as_deref(), Some("all"));
        assert!(parsed.expand_images);
        assert_eq!(parsed.output, Some(PathBuf::from("/tmp/shot.png")));
        assert!(parsed.clipboard);

        // Default width is 960 when omitted
        let minimal = parse_cli_screenshot_args(
            &vec_s(&["https://example.org/thread/2"]),
            "scry rss",
            "<URL>",
            CliScreenshotCapabilities::default(),
        )
        .expect("parse minimal");
        assert_eq!(minimal.width, DEFAULT_CLI_SCREENSHOT_WIDTH);
        assert!(minimal.posts.is_empty());
        assert_eq!(minimal.mode, None);
        assert!(!minimal.expand_images);
        assert_eq!(minimal.output, None);
        assert!(!minimal.clipboard);
    }

    #[test]
    fn test_parse_cli_screenshot_args_capability_rejection() {
        let no_caps = CliScreenshotCapabilities {
            supports_expand_images: false,
            supports_mode: false,
        };

        let err_expand = parse_cli_screenshot_args(
            &vec_s(&["https://blog.example/feed.xml", "--expand-images"]),
            "scry rss",
            "<URL>",
            no_caps,
        )
        .expect_err("should reject --expand-images");
        assert!(
            err_expand.contains("--expand-images") && err_expand.contains("not supported"),
            "unexpected error: {err_expand}"
        );

        let err_mode = parse_cli_screenshot_args(
            &vec_s(&["https://blog.example/feed.xml", "--mode", "all"]),
            "scry rss",
            "<URL>",
            no_caps,
        )
        .expect_err("should reject --mode");
        assert!(
            err_mode.contains("--mode") && err_mode.contains("not supported"),
            "unexpected error: {err_mode}"
        );

        let err_mode_eq = parse_cli_screenshot_args(
            &vec_s(&["https://blog.example/feed.xml", "--mode=all"]),
            "scry rss",
            "<URL>",
            no_caps,
        )
        .expect_err("should reject --mode=");
        assert!(err_mode_eq.contains("--mode") && err_mode_eq.contains("not supported"));

        let err_mode_short = parse_cli_screenshot_args(
            &vec_s(&["https://blog.example/feed.xml", "-m", "all"]),
            "scry rss",
            "<URL>",
            no_caps,
        )
        .expect_err("should reject -m");
        assert!(err_mode_short.contains("--mode") && err_mode_short.contains("not supported"));
    }

    #[test]
    fn test_parse_cli_screenshot_args_width_bounds_and_clamping() {
        let caps = CliScreenshotCapabilities::default();

        // Exact boundaries accepted
        let min_ok = parse_cli_screenshot_args(
            &vec_s(&["https://example.org", "--width", "240"]),
            "scry x",
            "<URL>",
            caps,
        )
        .expect("240 accepted");
        assert_eq!(min_ok.width, 240);

        let max_ok = parse_cli_screenshot_args(
            &vec_s(&["https://example.org", "--width=4096"]),
            "scry x",
            "<URL>",
            caps,
        )
        .expect("4096 accepted");
        assert_eq!(max_ok.width, 4096);

        // Out-of-bounds rejected
        let too_small = parse_cli_screenshot_args(
            &vec_s(&["https://example.org", "--width", "239"]),
            "scry x",
            "<URL>",
            caps,
        )
        .expect_err("239 rejected");
        assert!(too_small.contains("240") && too_small.contains("4096"));

        let too_large = parse_cli_screenshot_args(
            &vec_s(&["https://example.org", "-w", "4097"]),
            "scry x",
            "<URL>",
            caps,
        )
        .expect_err("4097 rejected");
        assert!(too_large.contains("240") && too_large.contains("4096"));

        let non_int = parse_cli_screenshot_args(
            &vec_s(&["https://example.org", "--width", "wide"]),
            "scry x",
            "<URL>",
            caps,
        )
        .expect_err("non-integer rejected");
        assert!(non_int.contains("Invalid --width"));

        // Direct clamp helper
        assert_eq!(clamp_cli_screenshot_width(100), MIN_CLI_SCREENSHOT_WIDTH);
        assert_eq!(clamp_cli_screenshot_width(960), 960);
        assert_eq!(clamp_cli_screenshot_width(9999), MAX_CLI_SCREENSHOT_WIDTH);
    }

    #[test]
    fn test_parse_cli_screenshot_args_help_and_errors() {
        let caps = CliScreenshotCapabilities {
            supports_expand_images: true,
            supports_mode: false,
        };
        let help = parse_cli_screenshot_args_or_help(
            &vec_s(&["--help"]),
            "scry reddit",
            "<URL>",
            caps,
        )
        .expect("help outcome");
        match help {
            CliScreenshotParseOutcome::Help(msg) => {
                assert!(msg.starts_with("Usage: scry reddit screenshot <URL>"));
                assert!(msg.contains("--expand-images"));
                assert!(!msg.contains("--mode"));
            }
            CliScreenshotParseOutcome::Parsed(_) => panic!("expected Help"),
        }

        // parse_cli_screenshot_args returns Err(usage) on -h
        let help_err = parse_cli_screenshot_args(&vec_s(&["-h"]), "scry reddit", "<URL>", caps)
            .expect_err("expected usage Err");
        assert!(help_err.starts_with("Usage: scry reddit screenshot <URL>"));

        // Missing target
        let missing = parse_cli_screenshot_args(&[], "scry reddit", "<URL>", caps)
            .expect_err("missing target");
        assert!(missing.contains("Missing <URL>"));

        // Unknown flag
        let unknown = parse_cli_screenshot_args(
            &vec_s(&["https://reddit.com/r/rust", "--bogus"]),
            "scry reddit",
            "<URL>",
            caps,
        )
        .expect_err("unknown flag");
        assert!(unknown.contains("Unknown flag"));
    }

    #[test]
    fn test_resolve_cli_screenshot_toolkit_and_diagnostics() {
        assert_eq!(
            resolve_cli_screenshot_toolkit("iced", true, true),
            Ok(CliScreenshotToolkit::Iced)
        );
        assert_eq!(
            resolve_cli_screenshot_toolkit("egui", true, true),
            Ok(CliScreenshotToolkit::Egui)
        );
        assert_eq!(
            resolve_cli_screenshot_toolkit("", false, true),
            Ok(CliScreenshotToolkit::Egui)
        );
        assert_eq!(
            resolve_cli_screenshot_toolkit("", true, false),
            Ok(CliScreenshotToolkit::Iced)
        );

        let no_renderer =
            resolve_cli_screenshot_toolkit("iced", false, false).expect_err("no renderer");
        assert_eq!(no_renderer, NO_UI_RENDERER_SCREENSHOT_ERROR);

        let missing_egui =
            resolve_cli_screenshot_toolkit("egui", true, false).expect_err("missing egui");
        assert!(missing_egui.contains("Toolkit 'egui' is not compiled"));

        let missing_iced =
            resolve_cli_screenshot_toolkit("iced", false, true).expect_err("missing iced");
        assert!(missing_iced.contains("Toolkit 'iced' is not compiled"));
    }

    #[test]
    fn test_finalize_cli_screenshot_atomic_save_and_sandbox_clipboard_guard() {
        let sandbox = TestSandbox::new("cli_screenshot_finalize");
        let out_path = sandbox.join("nested/dir/capture.png");
        let fake_png = b"\x89PNG\r\n\x1a\nfake-png-payload".to_vec();

        // Drain any stale sandbox clipboard state
        let _ = take_sandboxed_clipboard_png();

        let summary = finalize_cli_screenshot(
            CliScreenshotRenderOutput {
                png_bytes: fake_png.clone(),
                width: 960,
                height: 640,
                output_path: Some(out_path.clone()),
                summary_label: "3 posts".to_string(),
            },
            true,
            true,
        )
        .expect("finalize sandboxed screenshot");

        assert!(out_path.is_file(), "output file must exist");
        let disk_bytes = std::fs::read(&out_path).expect("read persisted png");
        assert_eq!(disk_bytes, fake_png);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&out_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "persisted screenshot must be mode 0600");
        }

        // Sandboxed clipboard guard captured PNG in memory without touching OS clipboard
        assert_eq!(take_sandboxed_clipboard_png(), Some(fake_png));
        assert!(
            summary.contains("Screenshot saved:")
                && summary.contains("960x640 px, 3 posts")
                && summary.contains(&out_path.display().to_string()),
            "unexpected summary: {summary}"
        );
    }

    #[test]
    fn test_run_cli_screenshot_outcome_toolkit_dispatch_and_ctx_width_fallback() {
        let sandbox = TestSandbox::new("cli_screenshot_runner");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path())
            .with_toolkit_id("egui");
        let mut ctx = profile.plugin_context("reddit");
        ctx.screenshot_render_width = Some(1400);

        let out_path = sandbox.join("runner_out.png");
        let args = vec_s(&[
            "https://www.reddit.com/r/rust/comments/abc/test/",
            "-o",
            &out_path.to_string_lossy(),
        ]);

        let summary = run_cli_screenshot_outcome(
            &ctx,
            &args,
            "<URL>",
            CliScreenshotCapabilities {
                supports_expand_images: true,
                supports_mode: false,
            },
            |parsed| {
                // Inherited ctx.screenshot_render_width since --width was not passed
                assert_eq!(parsed.width, 1400);
                Ok((parsed.width, parsed.output.clone()))
            },
            Some(|_: &(u32, Option<PathBuf>)| -> Result<CliScreenshotRenderOutput, String> {
                panic!("iced renderer must not be invoked when toolkit_id is egui")
            }),
            Some(|(w, output): &(u32, Option<PathBuf>)| {
                Ok(CliScreenshotRenderOutput {
                    png_bytes: b"\x89PNG\r\n\x1a\negui-bytes".to_vec(),
                    width: *w,
                    height: 500,
                    output_path: output.clone(),
                    summary_label: "2 cards".to_string(),
                })
            }),
        )
        .expect("run egui screenshot");

        assert!(summary.contains("1400x500 px, 2 cards"));
        assert_eq!(
            std::fs::read(&out_path).expect("read out"),
            b"\x89PNG\r\n\x1a\negui-bytes"
        );
    }
}
