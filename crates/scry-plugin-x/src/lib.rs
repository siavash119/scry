//! Personal-session X (`x.com`) browsing, location trends, publishing, and two-tier archiver
//! plugin for scry (`scry-plugin-x`).

pub mod cli;
pub mod client;
pub mod core;
pub mod model;

#[cfg(feature = "iced")]
pub mod iced_view;
#[cfg(feature = "iced")]
pub use self::iced_view::{
    XIcedView, XIcedViewMsg, x_card_body_id, x_card_id, x_nested_media_tile_id, x_quoted_card_id,
};

#[cfg(feature = "egui")]
pub mod egui_view;
#[cfg(feature = "egui")]
pub use self::egui_view::{XEguiView, egui_x_post_body_id, egui_x_quoted_body_id};

pub use self::core::{
    X_COMPOSER_PANEL_KEY, X_PLUGIN_ID, XComposerLane, XComposerState, XCore, XMessage, XPlugin,
    XScreenshotJob, XStreamProjection, XTabSession, format_x_last_refreshed_pill,
    format_x_last_refreshed_pill_at, is_x_cache_stale,
};
pub use self::model::cookie_store::{XCookieStore, x_cookie_domain_specs};
pub use self::model::draft::{
    DraftValidationError, LONG_FORM_POST_CHAR_LIMIT, STANDARD_POST_CHAR_LIMIT,
    TWITTER_URL_WEIGHTED_LEN, WeightedTextMetrics, XDraft, XDraftAttachment, XDraftTarget,
    compute_weighted_post_length, validate_draft_attachments, validate_draft_for_submission,
};
pub use self::model::filter::{
    XFilterAction, XFilterKind, XFilterRule, evaluate_filter_rules, format_x_filter_rules_text,
    parse_x_filter_rules_text,
};
pub use self::model::post::{
    ConversationDisplayMode, ConversationReplyCursor, ConversationThreadData, XAuthor, XEntityUrl,
    XMediaAttachment, XMediaKind, XPoll, XPollOption, XPost, XRichLink, XStreamItem, XSubKey,
    XTextToken, build_x_rich_spans, tokenize_x_text_spans, unwrap_tco_urls,
};
pub use self::model::route::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute,
};
pub use self::model::settings::{
    DEFAULT_X_MEDIA_FILENAME_TEMPLATE, DEFAULT_X_THREAD_FOLDER_TEMPLATE, XArchiveNamingConfig,
    XExternalPlaybackMode, XSettings,
};
pub use self::model::store::{CachedThreadRecord, RetentionPolicy, XStore, XStoreStats};
pub use self::model::timeline::{
    TimelineData, TimelinePage, TrendLocation, TrendsFetchOutcome, UserProfileFetchOutcome,
    XTrendItem, XUserProfile, filter_trend_locations, resolve_trend_location,
};

pub const NO_UI_RENDERER_SCREENSHOT_ERROR: &str = "CLI screenshot requires at least one UI renderer Cargo feature (`iced` or `egui`) enabled on `scry-plugin-x`";

pub fn execute_x_cli_screenshot_only(
    ctx: &scry_runtime::PluginContext,
    endpoints: &crate::client::XEndpoints,
    default_woeid: u32,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(any(feature = "iced", feature = "egui")))]
    {
        let _ = (ctx, endpoints, default_woeid, args);
        tracing::error!(error = NO_UI_RENDERER_SCREENSHOT_ERROR, "x screenshot failed");
        eprintln!("Error: {NO_UI_RENDERER_SCREENSHOT_ERROR}");
        Err(1)
    }

    #[cfg(any(feature = "iced", feature = "egui"))]
    {
        let prepared = match cli::prepare_x_cli_screenshot(ctx, endpoints, default_woeid, args) {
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
                egui_view::render_x_screenshot_job(&prepared.job, &prepared.private_bytes)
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
                iced_view::render_x_screenshot_job(&prepared.job, &prepared.private_bytes)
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
                tracing::error!(error = %err, "x screenshot render failed");
                eprintln!("Error: {err}");
                return Err(1);
            }
        };

        if let Err(err) =
            scry_runtime::write_atomic_0600(&prepared.output_path, &rendered.png_bytes)
        {
            tracing::error!(error = %err, "x screenshot save failed");
            eprintln!("Error: {err}");
            return Err(1);
        }

        if prepared.copy_to_clipboard
            && let Err(err) =
                scry_runtime::copy_png_to_system_clipboard(&rendered.png_bytes, ctx.is_sandboxed)
        {
            tracing::error!(error = %err, "x screenshot clipboard copy failed");
            eprintln!("Error: {err}");
            return Err(1);
        }

        println!(
            "Screenshot saved: {} ({}x{} px, {} posts)",
            prepared.output_path.display(),
            rendered.width,
            rendered.height,
            prepared.post_count
        );
        Ok(())
    }
}

pub fn execute_x_cli_with_context(
    ctx: &scry_runtime::PluginContext,
    endpoints: &crate::client::XEndpoints,
    default_woeid: u32,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    if subcommand == "screenshot" {
        return execute_x_cli_screenshot_only(ctx, endpoints, default_woeid, args);
    }
    cli::execute_x_cli_with_endpoints_and_woeid(ctx, endpoints, default_woeid, subcommand, args)
}
