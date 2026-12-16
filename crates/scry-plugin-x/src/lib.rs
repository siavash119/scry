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
    XScreenshotJob, XStreamProjection, XTabSession,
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

pub use scry_plugin_sdk::NO_UI_RENDERER_SCREENSHOT_ERROR;

pub fn execute_x_cli_screenshot_only(
    ctx: &scry_plugin_sdk::PluginContext,
    endpoints: &crate::client::XEndpoints,
    default_woeid: u32,
    args: &[String],
) -> Result<(), i32> {
    #[cfg(not(all(feature = "iced", feature = "egui")))]
    type XCliScreenshotRenderer =
        fn(&cli::PreparedXCliScreenshot) -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String>;

    #[cfg(feature = "iced")]
    let render_iced = Some(
        |prepared: &cli::PreparedXCliScreenshot| -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String> {
            let rendered =
                iced_view::render_x_screenshot_job(&prepared.job, &prepared.private_bytes)?;
            Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
                png_bytes: rendered.png_bytes,
                width: rendered.width,
                height: rendered.height,
                output_path: Some(prepared.output_path.clone()),
                summary_label: format!("{} posts", prepared.post_count),
            })
        },
    );
    #[cfg(not(feature = "iced"))]
    let render_iced: Option<XCliScreenshotRenderer> = None;

    #[cfg(feature = "egui")]
    let render_egui = Some(
        |prepared: &cli::PreparedXCliScreenshot| -> Result<scry_plugin_sdk::CliScreenshotRenderOutput, String> {
            let rendered =
                egui_view::render_x_screenshot_job(&prepared.job, &prepared.private_bytes)?;
            Ok(scry_plugin_sdk::CliScreenshotRenderOutput {
                png_bytes: rendered.png_bytes,
                width: rendered.width,
                height: rendered.height,
                output_path: Some(prepared.output_path.clone()),
                summary_label: format!("{} posts", prepared.post_count),
            })
        },
    );
    #[cfg(not(feature = "egui"))]
    let render_egui: Option<XCliScreenshotRenderer> = None;

    scry_plugin_sdk::run_cli_screenshot_with_renderers(
        ctx,
        args,
        cli::X_CLI_SCREENSHOT_TARGET_PLACEHOLDER,
        cli::X_CLI_SCREENSHOT_CAPABILITIES,
        |parsed| cli::prepare_x_cli_screenshot_from_parsed(ctx, endpoints, default_woeid, parsed),
        render_iced,
        render_egui,
    )
}

pub fn execute_x_cli_with_context(
    ctx: &scry_plugin_sdk::PluginContext,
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
