//! Toolkit-free CLI screenshot argument parsing and job preparation for `scry-plugin-rss`.

use std::path::PathBuf;

use scry_core::{CardWidthMode, ScreenshotCaptureScope, ScreenshotStorageMode};
use scry_plugin_sdk::{
    CliScreenshotArgs, CliScreenshotCapabilities, PluginContext, SharedPrivateBytes,
    clamp_cli_screenshot_width, cli_invocation_prefix, parse_cli_screenshot_args,
    run_agent_async_blocking,
};

use crate::client::RssClient;
use crate::core::{RssScreenshotJob, RssTabSession, build_screenshot_filename_context};
use crate::model::{RssEntry, RssRoute, RssSettings};
use crate::store::RssStore;

pub const RSS_CLI_SCREENSHOT_CAPABILITIES: CliScreenshotCapabilities = CliScreenshotCapabilities {
    supports_expand_images: false,
    supports_mode: false,
};

pub type RssScreenshotCliArgs = CliScreenshotArgs;

#[derive(Debug)]
pub struct PreparedRssCliScreenshot {
    pub job: RssScreenshotJob,
    pub private_bytes: SharedPrivateBytes,
    pub output_path: PathBuf,
    pub entry_count: usize,
}

pub fn parse_rss_screenshot_cli_args(args: &[String]) -> Result<RssScreenshotCliArgs, String> {
    parse_cli_screenshot_args(args, "scry rss", "<URL>", RSS_CLI_SCREENSHOT_CAPABILITIES)
}

fn parse_cli_route(raw: &str) -> Result<RssRoute, String> {
    if let Some(route) = RssRoute::parse_route(raw) {
        return Ok(route);
    }
    let trimmed = raw.trim();
    if let Ok(parsed) = url::Url::parse(trimmed)
        && matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some()
    {
        return Ok(RssRoute::Feed {
            url: parsed.to_string(),
        });
    }
    Err(format!("Invalid RSS target URL or URI: '{raw}'"))
}

fn open_cli_store(ctx: &PluginContext) -> (RssSettings, RssStore) {
    let settings = std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<RssSettings>(&raw).ok())
        .unwrap_or_default();
    let root = settings
        .storage_directory
        .clone()
        .unwrap_or_else(|| ctx.plugin_data_dir.clone());
    let store = RssStore::new_with_rolling_dir(root, ctx.rolling_cache_dir.clone());
    (settings, store)
}

pub fn prepare_rss_cli_screenshot(
    ctx: &PluginContext,
    args: &[String],
) -> Result<PreparedRssCliScreenshot, String> {
    let cli_prefix = cli_invocation_prefix(ctx);
    let parsed = parse_cli_screenshot_args(
        args,
        &cli_prefix,
        "<URL>",
        RSS_CLI_SCREENSHOT_CAPABILITIES,
    )?;
    prepare_rss_cli_screenshot_from_args(ctx, &parsed)
}

pub fn prepare_rss_cli_screenshot_from_args(
    ctx: &PluginContext,
    parsed: &CliScreenshotArgs,
) -> Result<PreparedRssCliScreenshot, String> {
    let route = parse_cli_route(&parsed.target)?;
    let (settings, store) = open_cli_store(ctx);

    let mut sess = RssTabSession::new(route.clone(), false);
    let full_article = matches!(route, RssRoute::Article { .. });

    match &route {
        RssRoute::Subscriptions => {
            sess.subscriptions = store.list_subscriptions().unwrap_or_default();
            sess.entries = store
                .load_all_subscribed_entries(false, 500)
                .unwrap_or_default();
        }
        RssRoute::Feed { url } => {
            if let Ok(Some((feed, entries))) = store.load_feed_and_entries(url) {
                sess.archive_state.is_archived = feed.is_archived;
                sess.archive_state.is_full_media_archived = feed.is_full_media;
                sess.feed = Some(feed);
                sess.entries = entries;
            } else {
                let client = RssClient::new(settings.request_min_interval_ms, ctx.is_sandboxed);
                let _ = client.set_proxy_policy(&ctx.proxy_policy);
                let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                let target_url = url.clone();
                let (feed, entries) =
                    run_agent_async_blocking(async move { client.fetch_feed(&target_url, &ua).await })
                        .map_err(|e| format!("Failed to run RSS fetch runtime: {e}"))?
                        .map_err(|e| format!("Failed to fetch RSS feed: {e}"))?;
                sess.feed = Some(feed);
                sess.entries = entries;
            }
        }
        RssRoute::Article { feed_url, entry_id } => {
            let loaded = store.load_feed_and_entries(feed_url).ok().flatten();
            let (feed, all_entries) = if let Some(pair) = loaded {
                pair
            } else {
                let client = RssClient::new(settings.request_min_interval_ms, ctx.is_sandboxed);
                let _ = client.set_proxy_policy(&ctx.proxy_policy);
                let ua = settings.effective_user_agent(Some(&ctx.default_user_agent));
                let target_url = feed_url.clone();
                run_agent_async_blocking(async move { client.fetch_feed(&target_url, &ua).await })
                    .map_err(|e| format!("Failed to run RSS fetch runtime: {e}"))?
                    .map_err(|e| format!("Failed to fetch RSS feed: {e}"))?
            };
            sess.archive_state.is_archived = feed.is_archived;
            sess.archive_state.is_full_media_archived = feed.is_full_media;
            sess.feed = Some(feed);
            sess.entries = all_entries
                .into_iter()
                .filter(|e| e.entry_id == *entry_id)
                .collect();
        }
    }

    for entry in &sess.entries {
        if let Some(murl) = entry.media_url.as_deref()
            && store.has_persisted_media(murl)
        {
            let path = store.media_path_for_url(murl);
            sess.downloaded_media
                .insert(murl.to_string(), scry_core::MediaKey::Disk(path));
        }
    }

    let captured_entries: Vec<RssEntry> = if full_article {
        sess.entries.first().cloned().into_iter().collect()
    } else if !parsed.posts.is_empty() {
        sess.entries
            .iter()
            .filter(|e| {
                parsed
                    .posts
                    .iter()
                    .any(|f| f == &e.entry_id || f == &e.key.to_string())
            })
            .cloned()
            .collect()
    } else {
        sess.entries.clone()
    };

    if captured_entries.is_empty() {
        return Err("No matching RSS entries found to screenshot".to_string());
    }

    let render_width = clamp_cli_screenshot_width(parsed.width) as f32;
    let render_height = 720.0;
    sess.stream.viewport_width = render_width;
    sess.stream.viewport_height = render_height;

    let scope = if full_article || !parsed.posts.is_empty() {
        ScreenshotCaptureScope::SelectedOrFocused
    } else {
        ScreenshotCaptureScope::FullStream
    };

    let tab_title = sess
        .feed
        .as_ref()
        .map(|f| f.title.clone())
        .unwrap_or_else(|| route.default_title());

    let fn_ctx = build_screenshot_filename_context(
        &route,
        tab_title,
        full_article,
        scope,
        &captured_entries,
    );

    let output_path = if let Some(explicit) = parsed.output.clone() {
        explicit
    } else {
        let base_dir = if ctx.screenshot_storage_mode == ScreenshotStorageMode::RelativeToArchive
            && sess.archive_state.is_archived
        {
            store.screenshots_dir()
        } else {
            ctx.screenshots_directory.clone()
        };
        let filename = ctx.screenshot_filename_config.format_filename_now(&fn_ctx);
        base_dir.join(filename)
    };

    let entry_count = captured_entries.len();
    let crop_to_content_width =
        !full_article && settings.card_width_mode != CardWidthMode::Expand && !parsed.width_explicit;

    let job = RssScreenshotJob {
        tab_id: 0,
        tab_state: sess,
        captured_entries,
        settings,
        full_article,
        is_private: false,
        render_width,
        render_height,
        font_scale: ctx.effective_post_font_scale(),
        timestamp_display_mode: ctx.timestamp_display_mode,
        crop_to_content_width,
        effective_theme: ctx.effective_theme.clone(),
    };

    Ok(PreparedRssCliScreenshot {
        job,
        private_bytes: SharedPrivateBytes::default(),
        output_path,
        entry_count,
    })
}
