//! Headless offscreen `wgpu` `PostScreenshot` rasterizer and CLI `screenshot` runner for
//! `ChanEguiView`.

use std::sync::Arc;

use scry_egui::{
    CustomColorsExt, OffscreenRenderOptions, apply_palette_to_style, install_scry_image_loaders,
    render_egui_offscreen_with_options,
};
use scry_plugin_sdk::{MediaStore, SharedPrivateBytes};

use crate::core::screenshot::{ChanScreenshotJob, RenderedScreenshot};
use crate::egui_view::thread_view::render_posts_unvirtualized;
use crate::model::session::ScreenshotPlan;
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
    let job_bytes = job.repo.private_bytes();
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
    let media_store =
        MediaStore::with_shared_private_bytes(private_bytes.clone()).without_progressive_async();
    let palette = job.effective_theme.to_palette();

    let ctx = egui::Context::default();
    install_scry_image_loaders(&ctx, private_bytes);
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

/// Renders a [`ChanScreenshotJob`] offscreen via `scry-egui`'s headless `wgpu` rasterizer,
/// optionally falling back to `fallback_private_bytes` for RAM-only `PrivateTab` media.
pub fn render_chan_screenshot_job_with_private_bytes(
    job: &ChanScreenshotJob,
    fallback_private_bytes: Option<&SharedPrivateBytes>,
) -> Result<scry_plugin_sdk::RenderedScreenshot, String> {
    if !matches!(
        job.tab_kind,
        TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
    ) {
        return Err("Screenshots are only supported in Thread and Container views".to_string());
    }

    let mut normalized_job = job.clone();
    normalized_job.session.set_view_mode_raw(normalized_job.plan.view_mode);
    normalized_job
        .session
        .set_viewport_size(normalized_job.render_width, normalized_job.render_height);
    if !normalized_job.is_private {
        normalized_job.repo.maintenance().invalidate_negative_caches();
    }

    let private_bytes = select_effective_private_bytes(&normalized_job, fallback_private_bytes);
    let media_store =
        MediaStore::with_shared_private_bytes(private_bytes.clone()).without_progressive_async();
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
) -> Result<scry_plugin_sdk::RenderedScreenshot, String> {
    render_chan_screenshot_job_with_private_bytes(job, None)
}

/// Constructs a [`ChanScreenshotJob`] from a prepared CLI screenshot request.
pub fn chan_screenshot_job_from_cli_request(
    prep: &crate::cli::PreparedScreenshotInput,
) -> Result<ChanScreenshotJob, String> {
    ChanScreenshotJob::from_cli_request(prep)
}

/// Renders a standalone [`crate::model::api::Thread`] screenshot offscreen via `scry-egui` (`wgpu`)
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

/// Called by `execute_cli_with_context` in `crates/scry-plugin-chan/src/lib.rs` when `egui` is active.
pub async fn execute_cli_screenshot_with_execution_options(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
    cli_opts: &crate::cli::CliExecutionOptions,
    skip_system_clipboard: bool,
) -> Result<crate::cli::ScreenshotSummary, String> {
    crate::core::screenshot::execute_cli_screenshot_with_renderer_and_options(
        args,
        effective_theme,
        fallback_settings,
        cli_opts,
        skip_system_clipboard,
        |job| {
            let raw = render_chan_screenshot_job(&job)?;
            job.persist_rendered(raw)
        },
    )
    .await
}

/// Executes the CLI `screenshot` command via `scry-egui` with explicit sandbox control for external clipboard utilities.
pub async fn execute_cli_screenshot_with_context_options(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
    skip_system_clipboard: bool,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_execution_options(
        args,
        effective_theme,
        fallback_settings,
        &crate::cli::CliExecutionOptions::default(),
        skip_system_clipboard,
    )
    .await
}

/// Executes the CLI `screenshot` command via `scry-egui` with an optional theme override and fallback settings.
pub async fn execute_cli_screenshot_with_theme_and_fallback(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_execution_options(
        args,
        effective_theme,
        fallback_settings,
        &crate::cli::CliExecutionOptions::default(),
        false,
    )
    .await
}

/// Executes the CLI `screenshot` command via `scry-egui` with an optional theme override.
pub async fn execute_cli_screenshot_with_theme(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme_and_fallback(args, effective_theme, None).await
}

/// Executes the CLI `screenshot` command via `scry-egui`.
pub async fn execute_cli_screenshot(
    args: crate::cli::CliArgs,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme(args, None).await
}
