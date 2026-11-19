//! Headless offscreen `wgpu` `PostScreenshot` rasterizer and CLI `screenshot` runner for
//! `ChanEguiView` (owned by Ticket `05`).

use crate::core::screenshot::ChanScreenshotJob;

/// Called by `ChanEguiView::render_screenshot` in `egui_view/mod.rs`.
/// Ticket `03` stub returns `Err(...)`; Ticket `05` implements full offscreen `wgpu` rendering here.
pub fn render_chan_screenshot_job(
    _job: &ChanScreenshotJob,
) -> Result<bough_runtime::RenderedScreenshot, String> {
    Err("Offscreen egui screenshot rasterizer not yet implemented".to_string())
}

/// Called by `execute_cli_with_context` in `crates/bough-plugin-chan/src/lib.rs`.
pub async fn execute_cli_screenshot_with_context_options(
    _args: crate::cli::CliArgs,
    _effective_theme: Option<bough_core::CustomColors>,
    _fallback_settings: Option<crate::model::settings::AppSettings>,
    _skip_system_clipboard: bool,
) -> Result<crate::cli::ScreenshotSummary, String> {
    Err("Offscreen egui CLI screenshot rasterizer not yet implemented".to_string())
}
