//! Toolkit-free CLI subcommands (`screenshot`) for `HnPlugin`.

use std::path::PathBuf;

use scry_core::{CardWidthMode, PluginCliSubcommand, ScreenshotCaptureScope};
use scry_plugin_sdk::{
    CliScreenshotArgs, CliScreenshotCapabilities, PluginContext, clamp_cli_screenshot_width,
};

use crate::client::{DEFAULT_HN_ALGOLIA_BASE_URL, DEFAULT_HN_FIREBASE_BASE_URL, HnClient};
use crate::core::agent_bridge::run_blocking_async;
use crate::core::{HnCore, HnScreenshotJob, HnTabSession, build_screenshot_filename_context};
use crate::model::route::HnRoute;
use crate::model::settings::HnSettings;
use crate::store::HnStore;

pub const HN_CLI_SUBCOMMAND_SPECS: &[PluginCliSubcommand] = &[PluginCliSubcommand {
    name: "screenshot",
    args_synopsis: "<URL> [--width <PX>] [-o <PATH>] [--clipboard]",
    summary: "Render a Hacker News feed, discussion thread, user profile, or search stream to a chrome-free PNG screenshot",
}];

pub const HN_CLI_SCREENSHOT_CAPABILITIES: CliScreenshotCapabilities = CliScreenshotCapabilities {
    supports_expand_images: false,
    supports_mode: false,
};

pub struct PreparedHnCliScreenshot {
    pub job: HnScreenshotJob,
    pub output_path: PathBuf,
    pub card_count: usize,
}

pub fn execute_hn_cli(ctx: &PluginContext, subcommand: &str, args: &[String]) -> Result<(), i32> {
    execute_hn_cli_with_base_urls(
        ctx,
        DEFAULT_HN_FIREBASE_BASE_URL,
        DEFAULT_HN_ALGOLIA_BASE_URL,
        subcommand,
        args,
    )
}

pub fn execute_hn_cli_with_base_urls(
    ctx: &PluginContext,
    firebase_base_url: &str,
    algolia_base_url: &str,
    subcommand: &str,
    args: &[String],
) -> Result<(), i32> {
    match subcommand {
        "screenshot" => crate::execute_hn_cli_screenshot_only(
            ctx,
            firebase_base_url,
            algolia_base_url,
            args,
        ),
        _ => {
            eprintln!("Unknown Hacker News CLI subcommand: {subcommand}");
            Err(1)
        }
    }
}

fn load_hn_settings(ctx: &PluginContext) -> HnSettings {
    std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<HnSettings>(&raw).ok())
        .unwrap_or_default()
}

pub fn prepare_hn_cli_screenshot_from_args(
    ctx: &PluginContext,
    firebase_base_url: &str,
    algolia_base_url: &str,
    parsed: &CliScreenshotArgs,
) -> Result<PreparedHnCliScreenshot, String> {
    let route = HnRoute::parse(&parsed.target)
        .ok_or_else(|| format!("Unrecognized Hacker News URL: {}", parsed.target))?;
    let settings = load_hn_settings(ctx);
    let data_dir = settings
        .custom_data_dir
        .clone()
        .unwrap_or_else(|| ctx.plugin_data_dir.clone());
    let store = HnStore::new(data_dir);
    let client = HnClient::with_base_urls(
        firebase_base_url,
        algolia_base_url,
        settings.request_interval_ms,
        settings.enforce_rate_limits,
    );
    client.set_sandboxed(ctx.is_sandboxed);
    let _ = client.set_proxy_policy(&ctx.proxy_policy);
    let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));

    let mut sess = HnTabSession::new(route.clone(), &settings);
    match &route {
        HnRoute::Item { id } => {
            let item_id = *id;
            let c = client.clone();
            let u = ua.clone();
            let tree = match run_blocking_async(async move { c.fetch_thread(item_id, &u).await }) {
                Ok(Ok(t)) => t,
                Ok(Err(e)) => store
                    .load_thread(item_id)
                    .map(|r| r.tree)
                    .ok_or_else(|| e.to_string())?,
                Err(e) => return Err(e),
            };
            sess.thread = Some(tree);
        }
        HnRoute::Feed { kind } => {
            let k = *kind;
            let c = client.clone();
            let u = ua.clone();
            let page = match run_blocking_async(async move { c.fetch_feed(k, &u).await }) {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => store
                    .load_listing(&route.cache_key())
                    .map(|r| r.page)
                    .ok_or_else(|| e.to_string())?,
                Err(e) => return Err(e),
            };
            sess.listing = Some(page);
        }
        HnRoute::User { handle } => {
            let h = handle.clone();
            let c = client.clone();
            let u = ua.clone();
            let page = match run_blocking_async(async move { c.fetch_user(&h, &u).await }) {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => return Err(e.to_string()),
                Err(e) => return Err(e),
            };
            sess.listing = Some(page);
        }
        HnRoute::Search { query, sort } => {
            let q = query.clone();
            let s = *sort;
            let c = client.clone();
            let u = ua.clone();
            let page = match run_blocking_async(async move { c.fetch_search(&q, s, 0, &u).await }) {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => return Err(e.to_string()),
                Err(e) => return Err(e),
            };
            sess.listing = Some(page);
        }
    }

    let global_layout = ctx.card_layout;
    let cards = sess.project_cards(&settings, global_layout, ctx.timestamp_display_mode);
    if cards.is_empty() {
        return Err("No Hacker News cards available to render".to_string());
    }
    let captured_cards: Vec<_> = cards.into_iter().map(|(_, s)| s).collect();
    let card_count = captured_cards.len();
    let render_width = clamp_cli_screenshot_width(parsed.width) as f32;
    let layout = settings.effective_card_layout(global_layout);

    let output_path = if let Some(ref p) = parsed.output {
        p.clone()
    } else {
        let meta =
            build_screenshot_filename_context(&route, &sess, ScreenshotCaptureScope::FullStream);
        let base_dir = if ctx.screenshot_storage_mode
            == scry_core::ScreenshotStorageMode::RelativeToArchive
            && let HnRoute::Item { id } = &route
            && store.load_thread(*id).is_some_and(|r| r.archived)
        {
            store.thread_screenshots_dir(*id)
        } else {
            ctx.screenshots_directory.clone()
        };
        let filename = ctx
            .screenshot_filename_config
            .format_filename_utc(&meta, chrono::Utc::now().timestamp());
        base_dir.join(filename)
    };

    let job = HnScreenshotJob {
        tab_id: 0,
        tab_state: sess,
        captured_cards,
        settings,
        global_card_layout: global_layout,
        is_private: false,
        render_width,
        render_height: 720.0,
        font_scale: ctx.effective_post_font_scale(),
        crop_to_content_width: layout.card_width_mode != CardWidthMode::Expand
            && !parsed.width_explicit,
        effective_theme: ctx.effective_theme.clone(),
    };

    let _ = HnCore::new(); // keep type link clear
    Ok(PreparedHnCliScreenshot {
        job,
        output_path,
        card_count,
    })
}
