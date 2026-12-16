//! Multi-engine desktop forum plugin (`ForumPlugin`) for `scry`.
//!
//! Starts with [`engine::xenforo2::XenForo2Engine`] supporting VI-Control, XDA Forums, IGN Boards,
//! and any user-registered or `forum:<url>`-auto-detected XenForo 2.x forum.

pub mod cli;
pub mod core;
pub mod engine;
pub mod model;
pub mod store;

#[cfg(feature = "iced")]
pub mod iced_view;

#[cfg(feature = "egui")]
pub mod egui_view;

pub use core::{FORUM_PLUGIN_ID, ForumCore, ForumMessage, ForumScreenshotJob};
pub type ForumPlugin = ForumCore;
pub use model::route::ForumRoute;
pub use model::settings::ForumSettings;
pub use model::site::{ForumEngineKind, ForumSite, ForumSiteRegistry};
pub use store::ForumStore;

#[cfg(feature = "iced")]
pub use iced_view::ForumIcedView;

#[cfg(feature = "egui")]
pub use egui_view::ForumEguiView;

/// Toolkit-routed CLI `scry forum screenshot <URL>` executor.
pub(crate) fn execute_forum_cli_screenshot_only(
    ctx: &scry_plugin_sdk::PluginContext,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(all(feature = "iced", feature = "egui")))]
    type RenderFn = fn(
        &cli::PreparedForumCliScreenshot,
    ) -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String>;

    #[cfg(feature = "iced")]
    let render_iced = Some(|prepared: &cli::PreparedForumCliScreenshot| {
        let rendered = iced_view::render_forum_screenshot_job(&prepared.job)?;
        Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
            png_bytes: rendered.png_bytes,
            width: rendered.width,
            height: rendered.height,
            output_path: Some(prepared.output_path.clone()),
            summary_label: format!("{} cards", prepared.card_count),
        })
    });
    #[cfg(not(feature = "iced"))]
    let render_iced: Option<RenderFn> = None;

    #[cfg(feature = "egui")]
    let render_egui = Some(|prepared: &cli::PreparedForumCliScreenshot| {
        let rendered = egui_view::render_forum_screenshot_job(&prepared.job)?;
        Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
            png_bytes: rendered.png_bytes,
            width: rendered.width,
            height: rendered.height,
            output_path: Some(prepared.output_path.clone()),
            summary_label: format!("{} cards", prepared.card_count),
        })
    });
    #[cfg(not(feature = "egui"))]
    let render_egui: Option<RenderFn> = None;

    scry_plugin_sdk::run_cli_screenshot_with_renderers(
        ctx,
        args,
        "<URL>",
        cli::FORUM_CLI_SCREENSHOT_CAPABILITIES,
        |parsed| cli::prepare_forum_cli_screenshot_from_args(ctx, parsed),
        render_iced,
        render_egui,
    )
}
