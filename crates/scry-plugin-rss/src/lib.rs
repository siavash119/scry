//! Local-first RSS 2.0, Atom 1.0, and JSON Feed 1.1 reader, OPML manager, and two-tier SQLite
//! archiver plugin for `scry`.

pub mod cli;
pub mod client;
pub mod core;
#[cfg(feature = "egui")]
pub mod egui_view;
#[cfg(feature = "iced")]
pub mod iced_view;
pub mod model;
pub mod store;

pub use client::{RssClient, RssClientError, extract_first_img_src, html_to_plain_text, is_loopback_url, parse_feed_bytes};
pub use core::{RSS_PLUGIN_ID, RssCore, RssMessage, RssScreenshotJob, RssState, RssTabSession};
pub use core::agent_bridge::RssAgentOps;
pub use model::{
    DEFAULT_RSS_AUTO_REFRESH_MINUTES, DEFAULT_RSS_MAX_CARD_WIDTH_PX,
    DEFAULT_RSS_REQUEST_MIN_INTERVAL_MS, DEFAULT_RSS_USER_AGENT, FeedSubscription, OpmlOutline,
    RssEntry, RssFeed, RssRoute, RssSettings, compute_entry_key, discover_feed_urls, export_opml,
    parse_opml,
};
pub use store::{RssStore, RssStoreStats};

/// Canonical multi-toolkit plugin type alias matching `ChanPlugin`, `XPlugin`, `RedditPlugin`,
/// and `NotesPlugin`.
pub type RssPlugin = RssCore;

pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str = scry_plugin_sdk::NO_UI_RENDERER_SCREENSHOT_ERROR;

pub fn execute_rss_cli_screenshot_only(
    ctx: &scry_plugin_sdk::PluginContext,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(all(feature = "iced", feature = "egui")))]
    type RenderFn =
        fn(&cli::PreparedRssCliScreenshot) -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String>;

    #[cfg(feature = "iced")]
    let render_iced = Some(|prepared: &cli::PreparedRssCliScreenshot| {
        let rendered =
            iced_view::render_rss_screenshot_job(&prepared.job, &prepared.private_bytes)?;
        Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
            png_bytes: rendered.png_bytes,
            width: rendered.width,
            height: rendered.height,
            output_path: Some(prepared.output_path.clone()),
            summary_label: format!("{} entries", prepared.entry_count),
        })
    });
    #[cfg(not(feature = "iced"))]
    let render_iced: Option<RenderFn> = None;

    #[cfg(feature = "egui")]
    let render_egui = Some(|prepared: &cli::PreparedRssCliScreenshot| {
        let rendered =
            egui_view::render_rss_screenshot_job(&prepared.job, &prepared.private_bytes)?;
        Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
            png_bytes: rendered.png_bytes,
            width: rendered.width,
            height: rendered.height,
            output_path: Some(prepared.output_path.clone()),
            summary_label: format!("{} entries", prepared.entry_count),
        })
    });
    #[cfg(not(feature = "egui"))]
    let render_egui: Option<RenderFn> = None;

    scry_plugin_sdk::run_cli_screenshot_with_renderers(
        ctx,
        args,
        "<URL>",
        cli::RSS_CLI_SCREENSHOT_CAPABILITIES,
        |parsed| cli::prepare_rss_cli_screenshot_from_args(ctx, parsed),
        render_iced,
        render_egui,
    )
}
