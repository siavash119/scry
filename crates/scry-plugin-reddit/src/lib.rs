//! Preliminary read-only Reddit (`reddit.com` / `redd.it`) plugin for `scry`.
//!
//! Architecture:
//! - [`RedditCore`]: toolkit-independent [`scry_plugin_sdk::PluginCore`] owning `RedditRoute` parsing,
//!   public `.json?raw_json=1` + `SharedCookieStore` fetching via `scry-runtime::http`, two-tier
//!   SQLite `RedditStore` (`RollingCache` + `ThreadArchive`), `RedditCommentTree`, `FeedItem`
//!   projections, and 4 declarative settings sections.
//! - `iced_view::RedditIcedView` (feature `iced`) & `egui_view::RedditEguiView` (feature `egui`):
//!   parity `PluginView<RedditCore>` frontends built on `UniversalCard`, `CardMediaGrid`,
//!   `VirtualStream`, and `AuthRecoveryBanner`.

pub mod cli;
pub mod client;
pub mod core;
pub mod model;
pub mod store;

#[cfg(feature = "iced")]
pub mod iced_view;

#[cfg(feature = "egui")]
pub mod egui_view;

pub use client::{DEFAULT_REDDIT_BASE_URL, RedditClient, RedditClientError, reddit_cookie_domain_specs};
pub use core::{
    REDDIT_PLUGIN_ID, RedditCore, RedditMessage, RedditScreenshotJob, RedditTabSession,
    reddit_card_stream_key,
};
pub use core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditFooterPill, RedditHeaderItem, RedditLinkTarget,
    RedditMediaGrid, RedditMediaTile, RedditQuoteCard, parse_reddit_markdown, project_comment_card,
    project_more_stub_card, project_submission_card,
};
pub use model::{
    RedditComment, RedditCommentNode, RedditCommentSort, RedditCommentTree, RedditCrosspost,
    RedditFilterAction, RedditFilterRule, RedditGalleryItem, RedditInlineMedia, RedditListingPage,
    RedditListingSort, RedditMediaKind, RedditMoreStub, RedditRoute, RedditSearchSort,
    RedditSettings, RedditSubmission, RedditThreadViewMode, RedditTimeRange, RedditUserTab,
    is_gif_url, resolve_giphy_urls,
};
pub use store::{
    CachedListingRecord, CachedThreadRecord, RedditStore, RedditStoreStats, SavedThreadFlags,
};

/// Canonical multi-toolkit plugin type alias matching `XPlugin` and `NotesPlugin`.
pub type RedditPlugin = RedditCore;

pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str = scry_plugin_sdk::NO_UI_RENDERER_SCREENSHOT_ERROR;

pub fn execute_reddit_cli_screenshot_only(
    ctx: &scry_plugin_sdk::PluginContext,
    base_url: &str,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(all(feature = "iced", feature = "egui")))]
    type RenderFn =
        fn(&cli::PreparedRedditCliScreenshot) -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String>;

    #[cfg(feature = "iced")]
    let render_iced = Some(|prepared: &cli::PreparedRedditCliScreenshot| {
        let rendered =
            iced_view::render_reddit_screenshot_job(&prepared.job, &prepared.private_bytes)?;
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
    let render_egui = Some(|prepared: &cli::PreparedRedditCliScreenshot| {
        let rendered =
            egui_view::render_reddit_screenshot_job(&prepared.job, &prepared.private_bytes)?;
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
        cli::REDDIT_CLI_SCREENSHOT_CAPABILITIES,
        |parsed| cli::prepare_reddit_cli_screenshot_from_args(ctx, base_url, parsed),
        render_iced,
        render_egui,
    )
}

pub fn execute_reddit_cli_with_context(
    ctx: &scry_plugin_sdk::PluginContext,
    base_url: &str,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    if subcommand == "screenshot" {
        return execute_reddit_cli_screenshot_only(ctx, base_url, args);
    }
    cli::execute_reddit_cli_with_base_url(ctx, base_url, subcommand, args)
}
