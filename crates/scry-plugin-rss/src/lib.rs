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

pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str = "CLI screenshot requires at least one UI renderer Cargo feature (`iced` or `egui`) enabled on `scry-plugin-rss`";

pub fn execute_rss_cli_screenshot_only(
    ctx: &scry_runtime::PluginContext,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(any(feature = "iced", feature = "egui")))]
    {
        let _ = (ctx, args);
        tracing::error!(
            error = NO_UI_RENDERER_SCREENSHOT_ERROR,
            "rss screenshot failed"
        );
        eprintln!("Error: {NO_UI_RENDERER_SCREENSHOT_ERROR}");
        Err(1)
    }

    #[cfg(any(feature = "iced", feature = "egui"))]
    {
        let prepared = match cli::prepare_rss_cli_screenshot(ctx, args) {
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
                egui_view::render_rss_screenshot_job(&prepared.job, &prepared.private_bytes)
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
                iced_view::render_rss_screenshot_job(&prepared.job, &prepared.private_bytes)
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
                tracing::error!(error = %err, "rss screenshot render failed");
                eprintln!("Error: {err}");
                return Err(1);
            }
        };

        if let Err(err) =
            scry_runtime::write_atomic_0600(&prepared.output_path, &rendered.png_bytes)
        {
            tracing::error!(error = %err, "rss screenshot save failed");
            eprintln!("Error: {err}");
            return Err(1);
        }

        if prepared.copy_to_clipboard
            && let Err(err) =
                scry_runtime::copy_png_to_system_clipboard(&rendered.png_bytes, ctx.is_sandboxed)
        {
            tracing::error!(error = %err, "rss screenshot clipboard copy failed");
            eprintln!("Error: {err}");
            return Err(1);
        }

        println!(
            "Screenshot saved: {} ({}x{} px, {} entries)",
            prepared.output_path.display(),
            rendered.width,
            rendered.height,
            prepared.entry_count
        );
        Ok(())
    }
}
