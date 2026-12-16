//! Read-only Hacker News (`news.ycombinator.com`) plugin for `scry`.
//!
//! Architecture:
//! - [`HnCore`]: toolkit-independent [`scry_plugin_sdk::PluginCore`] owning [`HnRoute`] parsing,
//!   hybrid Firebase `v0` + Algolia HN API fetching via [`HnClient`], two-tier SQLite [`HnStore`]
//!   (`hn_store.sqlite` `RollingCache` + `ThreadArchive`), [`HnCommentTree`], `FeedItem`
//!   projections, `HintMode`, `StreamSelection`, `AgentBridge`, and 4 declarative settings sections.
//! - `iced_view::HnIcedView` (feature `iced`) & `egui_view::HnEguiView` (feature `egui`):
//!   parity dual-toolkit views supporting virtualized `Stream` + shared `CatalogGrid` with inline
//!   focusable `Load More`, `Flat` / `Threaded` comments, and offscreen PNG `StreamScreenshot`s.

pub mod cli;
pub mod client;
pub mod core;
pub mod model;
pub mod store;

#[cfg(feature = "iced")]
pub mod iced_view;

#[cfg(feature = "egui")]
pub mod egui_view;

pub use client::{
    DEFAULT_HN_ALGOLIA_BASE_URL, DEFAULT_HN_FIREBASE_BASE_URL, HN_PAGE_SIZE, HnClient,
    HnClientError,
};
pub use core::card_spec::{
    HnCardSpec, HnCardTone, HnFooterPill, HnHeaderChip, project_comment_card, project_story_card,
    project_story_catalog_tile, project_user_profile_card,
};
pub use core::{
    HN_PLUGIN_ID, HnCore, HnMessage, HnScreenshotJob, HnTabSession, hn_card_stream_key,
};
pub use model::{
    HnComment, HnCommentNode, HnCommentTree, HnFeedKind, HnFilterAction, HnFilterRule,
    HnFlatCommentRow, HnListingPage, HnRoute, HnSearchSort, HnSettings, HnStory, HnThreadSort,
    HnThreadViewMode, HnUserProfile, extract_domain_from_url, hn_html_to_plain_text, parse_hn_html,
};
pub use model::html::HnLinkTarget;
pub use store::{CachedListingRecord, CachedThreadRecord, HnStore, HnStoreStats};

/// Canonical multi-toolkit plugin type alias matching `RedditPlugin`, `XPlugin`, and `RssPlugin`.
pub type HnPlugin = HnCore;

pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str = scry_plugin_sdk::NO_UI_RENDERER_SCREENSHOT_ERROR;

pub fn execute_hn_cli_screenshot_only(
    ctx: &scry_plugin_sdk::PluginContext,
    firebase_base_url: &str,
    algolia_base_url: &str,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(all(feature = "iced", feature = "egui")))]
    type RenderFn = fn(
        &cli::PreparedHnCliScreenshot,
    ) -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String>;

    #[cfg(feature = "iced")]
    let render_iced = Some(|prepared: &cli::PreparedHnCliScreenshot| {
        let rendered = iced_view::render_hn_screenshot_job(&prepared.job)?;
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
    let render_egui = Some(|prepared: &cli::PreparedHnCliScreenshot| {
        let rendered = egui_view::render_hn_screenshot_job(&prepared.job)?;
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
        cli::HN_CLI_SCREENSHOT_CAPABILITIES,
        |parsed| {
            cli::prepare_hn_cli_screenshot_from_args(
                ctx,
                firebase_base_url,
                algolia_base_url,
                parsed,
            )
        },
        render_iced,
        render_egui,
    )
}
