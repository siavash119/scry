//! Preliminary read-only Reddit (`reddit.com` / `redd.it`) plugin for `scry`.
//!
//! Architecture:
//! - [`RedditCore`]: toolkit-independent [`scry_runtime::PluginCore`] owning `RedditRoute` parsing,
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

pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str = "CLI screenshot requires at least one UI renderer Cargo feature (`iced` or `egui`) enabled on `scry-plugin-reddit`";

pub fn execute_reddit_cli_screenshot_only(
    ctx: &scry_runtime::PluginContext,
    base_url: &str,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(any(feature = "iced", feature = "egui")))]
    {
        let _ = (ctx, base_url, args);
        tracing::error!(
            error = NO_UI_RENDERER_SCREENSHOT_ERROR,
            "reddit screenshot failed"
        );
        eprintln!("Error: {NO_UI_RENDERER_SCREENSHOT_ERROR}");
        Err(1)
    }

    #[cfg(any(feature = "iced", feature = "egui"))]
    {
        let prepared = match cli::prepare_reddit_cli_screenshot(ctx, base_url, args) {
            Ok(p) => p,
            Err(msg) => {
                eprintln!("{msg}");
                return Err(1);
            }
        };

        let tk = ctx.toolkit_id.trim();
        let use_egui = tk.eq_ignore_ascii_case("egui")
            || (!tk.eq_ignore_ascii_case("iced") && !cfg!(feature = "iced"));

        let render_res = if use_egui {
            #[cfg(feature = "egui")]
            {
                egui_view::render_reddit_screenshot_job(&prepared.job, &prepared.private_bytes)
            }
            #[cfg(not(feature = "egui"))]
            {
                Err(
                    "Toolkit 'egui' is not compiled into this binary (enable Cargo feature `egui`)"
                        .to_string(),
                )
            }
        } else {
            #[cfg(feature = "iced")]
            {
                iced_view::render_reddit_screenshot_job(&prepared.job, &prepared.private_bytes)
            }
            #[cfg(not(feature = "iced"))]
            {
                Err(
                    "Toolkit 'iced' is not compiled into this binary (enable Cargo feature `iced`)"
                        .to_string(),
                )
            }
        };

        let rendered = match render_res {
            Ok(r) => r,
            Err(err) => {
                tracing::error!(error = %err, "reddit screenshot render failed");
                eprintln!("Error: {err}");
                return Err(1);
            }
        };

        if let Err(err) =
            scry_runtime::write_atomic_0600(&prepared.output_path, &rendered.png_bytes)
        {
            tracing::error!(error = %err, "reddit screenshot save failed");
            eprintln!("Error: {err}");
            return Err(1);
        }

        if prepared.copy_to_clipboard
            && let Err(err) =
                scry_runtime::copy_png_to_system_clipboard(&rendered.png_bytes, ctx.is_sandboxed)
        {
            tracing::error!(error = %err, "reddit screenshot clipboard copy failed");
            eprintln!("Error: {err}");
            return Err(1);
        }

        println!(
            "Screenshot saved: {} ({}x{} px, {} cards)",
            prepared.output_path.display(),
            rendered.width,
            rendered.height,
            prepared.card_count
        );
        Ok(())
    }
}

pub fn execute_reddit_cli_with_context(
    ctx: &scry_runtime::PluginContext,
    base_url: &str,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    if subcommand == "screenshot" {
        return execute_reddit_cli_screenshot_only(ctx, base_url, args);
    }
    cli::execute_reddit_cli_with_base_url(ctx, base_url, subcommand, args)
}
