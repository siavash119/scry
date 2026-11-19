//! Headless offscreen `wgpu` `PostScreenshot` rasterizer and CLI `screenshot` runner for
//! `ChanEguiView`.

use std::sync::Arc;

use bough_egui::{
    CustomColorsExt, OffscreenRenderOptions, apply_palette_to_style, install_bough_image_loaders,
    render_egui_offscreen_with_options,
};
use bough_runtime::{MediaStore, SharedPrivateBytes};

use crate::core::screenshot::{
    ChanScreenshotJob, RenderedScreenshot, resolve_screenshot_output_path,
};
use crate::egui_view::thread_view::render_posts_unvirtualized;
use crate::model::api::ChanClient;
use crate::model::archive_store::ArchiveStore;
use crate::model::session::{ScreenshotPlan, TabSession};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::{ChanRoute, TabKind};

fn collect_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(text_shape) => {
            out.push(text_shape.galley.text().to_string());
        }
        egui::epaint::Shape::Vec(shapes) => {
            for s in shapes {
                collect_shape_texts(s, out);
            }
        }
        _ => {}
    }
}

fn select_effective_private_bytes(
    job: &ChanScreenshotJob,
    fallback: Option<&SharedPrivateBytes>,
) -> SharedPrivateBytes {
    let job_bytes = job.client.private_bytes();
    if let Some(fb) = fallback
        && !Arc::ptr_eq(job_bytes, fb)
    {
        let job_empty = job_bytes.read().map_or(true, |g| g.is_empty());
        let fb_nonempty = fb.read().is_ok_and(|g| !g.is_empty());
        if job_empty && fb_nonempty {
            return fb.clone();
        }
    }
    job_bytes.clone()
}

/// Runs an unvirtualized screenshot layout pass in an isolated `egui::Context` (`for_screenshot = true`)
/// and returns all laid-out text strings without requiring a GPU adapter.
pub fn inspect_screenshot_rendered_texts(job: &ChanScreenshotJob) -> Vec<String> {
    let private_bytes = select_effective_private_bytes(job, None);
    let media_store = MediaStore::with_shared_private_bytes(private_bytes.clone());
    let palette = job.effective_theme.to_palette();

    let ctx = egui::Context::default();
    install_bough_image_loaders(&ctx, private_bytes);
    ctx.all_styles_mut(|style| {
        apply_palette_to_style(style, &palette);
    });

    let clamped_w = job.render_width.clamp(240.0, 4096.0);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(clamped_w, 50_000.0));
    let mut full_output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
        |root_ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(root_ui, |ui| {
                    ui.set_max_width(clamped_w);
                    let _ = render_posts_unvirtualized(ui, job, &media_store, &palette);
                });
        },
    );

    let mut texts = Vec::new();
    for clipped in &full_output.shapes {
        collect_shape_texts(&clipped.shape, &mut texts);
    }
    full_output.textures_delta.clear();
    texts
}

/// Renders a [`ChanScreenshotJob`] offscreen via `bough-egui`'s headless `wgpu` rasterizer,
/// optionally falling back to `fallback_private_bytes` for RAM-only `PrivateTab` media.
pub fn render_chan_screenshot_job_with_private_bytes(
    job: &ChanScreenshotJob,
    fallback_private_bytes: Option<&SharedPrivateBytes>,
) -> Result<bough_runtime::RenderedScreenshot, String> {
    if !matches!(
        job.tab_kind,
        TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
    ) {
        return Err("Screenshots are only supported in Thread and Container views".to_string());
    }

    let mut normalized_job = job.clone();
    normalized_job.session.view_mode = normalized_job.plan.view_mode;
    normalized_job.session.viewport_width = normalized_job.render_width;
    normalized_job.session.viewport_height = normalized_job.render_height;
    if let Some(ref archive) = normalized_job.archive {
        archive.invalidate_negative_caches();
    }

    let private_bytes = select_effective_private_bytes(&normalized_job, fallback_private_bytes);
    let media_store = MediaStore::with_shared_private_bytes(private_bytes.clone());
    let palette = normalized_job.effective_theme.to_palette();

    let clamped_width = normalized_job.render_width.clamp(240.0, 4096.0).ceil() as u32;
    let mut opts = OffscreenRenderOptions::new(clamped_width, palette.bg_base);
    opts.palette = Some(palette);
    opts.crop_to_content_width = normalized_job.crop_to_content_width;

    render_egui_offscreen_with_options(&opts, private_bytes, |ui| {
        let _ = render_posts_unvirtualized(ui, &normalized_job, &media_store, &palette);
    })
}

/// Called by `ChanEguiView::render_screenshot` when no external fallback byte map is needed.
pub fn render_chan_screenshot_job(
    job: &ChanScreenshotJob,
) -> Result<bough_runtime::RenderedScreenshot, String> {
    render_chan_screenshot_job_with_private_bytes(job, None)
}

/// Constructs a [`ChanScreenshotJob`] from a prepared CLI screenshot request.
pub fn chan_screenshot_job_from_cli_request(
    prep: &crate::cli::PreparedScreenshotInput,
) -> Result<ChanScreenshotJob, String> {
    let render_width = prep.width as f32;
    let font_scale = prep.settings.post_font_scale;
    let op_time = prep.thread.op().map(|op| op.time).unwrap_or(0);

    let (session, tab_kind, plan) = TabSession::from_cli_screenshot_request_with_config(
        &prep.board,
        prep.thread_no,
        prep.thread.clone(),
        &prep.posts,
        prep.mode,
        prep.expand_images,
        render_width,
        &prep.settings.screenshot_filename_config,
    )?;

    let save_dest = Some(prep.output.clone().unwrap_or_else(|| {
        resolve_screenshot_output_path(&prep.settings, &plan, op_time)
    }));

    Ok(ChanScreenshotJob {
        tab_id: 0,
        tab_kind,
        plan,
        session,
        compiled_filters: Vec::new(),
        client: ChanClient::with_fixtures(prep.settings.site.clone()),
        archive: Some(ArchiveStore::new(&prep.storage_dir)),
        render_width,
        render_height: 900.0,
        font_scale,
        op_comment_max_height: 0.0,
        post_card_width_mode: PostCardWidthMode::Expand,
        post_card_max_width: render_width,
        crop_to_content_width: false,
        effective_theme: prep.effective_theme.clone(),
        save_dest,
        copy_to_clipboard: prep.clipboard,
    })
}

/// Renders a standalone [`crate::model::api::Thread`] screenshot offscreen via `bough-egui` (`wgpu`)
/// without writing to disk.
pub fn render_cli_thread_screenshot(
    prep: &crate::cli::PreparedScreenshotInput,
) -> Result<(ScreenshotPlan, RenderedScreenshot), String> {
    let mut job = chan_screenshot_job_from_cli_request(prep)?;
    job.save_dest = None;
    let plan = job.plan.clone();
    let raw = render_chan_screenshot_job(&job)?;
    let rendered = job.persist_rendered(raw)?;
    Ok((plan, rendered))
}

/// Called by `execute_cli_with_context` in `crates/bough-plugin-chan/src/lib.rs` when `egui` is active.
pub async fn execute_cli_screenshot_with_context_options(
    args: crate::cli::CliArgs,
    effective_theme: Option<bough_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
    skip_system_clipboard: bool,
) -> Result<crate::cli::ScreenshotSummary, String> {
    let mut prep = crate::cli::prepare_cli_screenshot_with_fallback(args, fallback_settings).await?;
    if let Some(theme) = effective_theme {
        prep.effective_theme = theme;
    }
    let job = chan_screenshot_job_from_cli_request(&prep)?;
    let post_count = job.plan.post_nos.len();
    let raw = render_chan_screenshot_job(&job)?;
    let rendered = job.persist_rendered(raw)?;
    let output_path = rendered
        .saved_path
        .ok_or_else(|| "Screenshot destination path missing".to_string())?;

    if prep.clipboard && !skip_system_clipboard {
        copy_png_to_system_clipboard(&rendered.png_bytes)?;
    }

    Ok(crate::cli::ScreenshotSummary {
        board: prep.board,
        thread_no: prep.thread_no,
        post_count,
        width: rendered.width,
        height: rendered.height,
        output_path,
    })
}

/// Executes the CLI `screenshot` command via `bough-egui` with an optional theme override and fallback settings.
pub async fn execute_cli_screenshot_with_theme_and_fallback(
    args: crate::cli::CliArgs,
    effective_theme: Option<bough_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_context_options(args, effective_theme, fallback_settings, false)
        .await
}

/// Executes the CLI `screenshot` command via `bough-egui` with an optional theme override.
pub async fn execute_cli_screenshot_with_theme(
    args: crate::cli::CliArgs,
    effective_theme: Option<bough_core::CustomColors>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme_and_fallback(args, effective_theme, None).await
}

/// Executes the CLI `screenshot` command via `bough-egui`.
pub async fn execute_cli_screenshot(
    args: crate::cli::CliArgs,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme(args, None).await
}

fn copy_png_to_system_clipboard(png_bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let candidates: &[(&str, &[&str])] = &[
        ("wl-copy", &["--type", "image/png"]),
        ("xclip", &["-selection", "clipboard", "-t", "image/png", "-i"]),
    ];

    for (bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(png_bytes);
            }
            if let Ok(status) = child.wait()
                && status.success()
            {
                return Ok(());
            }
        }
    }
    Err("No compatible clipboard utility (wl-copy or xclip) succeeded".to_string())
}
