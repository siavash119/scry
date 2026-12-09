//! Toolkit-free CLI screenshot argument parsing and job preparation for `scry-plugin-rss`.

use std::path::PathBuf;

use scry_core::{
    CardWidthMode, ScreenshotCaptureScope, ScreenshotFilenameContext, ScreenshotStorageMode,
};
use scry_runtime::{PluginContext, SharedPrivateBytes, run_agent_async_blocking};

use crate::client::RssClient;
use crate::core::{RSS_PLUGIN_ID, RssScreenshotJob, RssTabSession};
use crate::model::{RssEntry, RssRoute, RssSettings};
use crate::store::RssStore;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RssScreenshotCliArgs {
    pub target: String,
    pub entry_filters: Vec<String>,
    pub width: Option<u32>,
    pub expand_images: bool,
    pub output: Option<PathBuf>,
    pub clipboard: bool,
}

#[derive(Debug)]
pub struct PreparedRssCliScreenshot {
    pub job: RssScreenshotJob,
    pub private_bytes: SharedPrivateBytes,
    pub output_path: PathBuf,
    pub copy_to_clipboard: bool,
    pub entry_count: usize,
}

pub fn parse_rss_screenshot_cli_args(args: &[String]) -> Result<RssScreenshotCliArgs, String> {
    let synopsis =
        "<URL> [--posts <IDS>] [--width <PX>] [--expand-images] [-o <PATH>] [--clipboard]";
    let usage_msg = || format!("Usage: scry rss screenshot {synopsis}");

    let mut parsed = RssScreenshotCliArgs::default();
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--posts" | "-p" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing entry IDs after --posts".to_string());
                };
                for part in next.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() && !parsed.entry_filters.iter().any(|p| p == trimmed) {
                        parsed.entry_filters.push(trimmed.to_string());
                    }
                }
                i += 1;
            }
            "--width" | "-w" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing pixel width after --width".to_string());
                };
                let w = next
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --width '{next}' (expected pixel integer)"))?;
                if !(240..=4096).contains(&w) {
                    return Err(format!("--width must be between 240 and 4096 (got {w})"));
                }
                parsed.width = Some(w);
                i += 1;
            }
            "--expand-images" => {
                parsed.expand_images = true;
            }
            "--output" | "-o" => {
                let Some(next) = args.get(i + 1) else {
                    return Err("Missing destination file path after -o/--output".to_string());
                };
                parsed.output = Some(PathBuf::from(next));
                i += 1;
            }
            "--clipboard" => {
                parsed.clipboard = true;
            }
            "-h" | "--help" => {
                return Err(usage_msg());
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag for screenshot: {other}"));
            }
            pos => {
                if parsed.target.is_empty() {
                    parsed.target = pos.to_string();
                } else {
                    return Err(format!("Unexpected extra argument '{pos}'. {}", usage_msg()));
                }
            }
        }
        i += 1;
    }

    if parsed.target.trim().is_empty() {
        return Err(format!("Missing <URL> argument. {}", usage_msg()));
    }
    Ok(parsed)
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
    let parsed = parse_rss_screenshot_cli_args(args)?;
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
    } else if !parsed.entry_filters.is_empty() {
        sess.entries
            .iter()
            .filter(|e| {
                parsed
                    .entry_filters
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

    let render_width = parsed
        .width
        .or(ctx.screenshot_render_width)
        .map(|w| (w as f32).clamp(240.0, 4096.0))
        .unwrap_or(960.0);
    let render_height = 720.0;
    sess.stream.viewport_width = render_width;
    sess.stream.viewport_height = render_height;

    let scope = if full_article || !parsed.entry_filters.is_empty() {
        ScreenshotCaptureScope::SelectedOrFocused
    } else {
        ScreenshotCaptureScope::FullStream
    };

    let tab_title = sess
        .feed
        .as_ref()
        .map(|f| f.title.clone())
        .unwrap_or_else(|| route.default_title());

    let (site, collection, stream_slug) = match &route {
        RssRoute::Subscriptions => (
            "rss".to_string(),
            "subscriptions".to_string(),
            "all".to_string(),
        ),
        RssRoute::Feed { url } => {
            let host = url::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(ToOwned::to_owned))
                .map(|h| scry_core::sanitize_filename_slug(&h))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "rss".to_string());
            let slug = scry_core::sanitize_filename_slug(&tab_title);
            (
                host,
                "feed".to_string(),
                if slug.is_empty() {
                    "stream".to_string()
                } else {
                    slug
                },
            )
        }
        RssRoute::Article { feed_url, entry_id } => {
            let host = url::Url::parse(feed_url)
                .ok()
                .and_then(|u| u.host_str().map(ToOwned::to_owned))
                .map(|h| scry_core::sanitize_filename_slug(&h))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "rss".to_string());
            let slug = scry_core::sanitize_filename_slug(entry_id);
            (
                host,
                "article".to_string(),
                if slug.is_empty() {
                    "entry".to_string()
                } else {
                    slug
                },
            )
        }
    };

    let fn_ctx = ScreenshotFilenameContext {
        plugin: RSS_PLUGIN_ID.to_string(),
        site,
        collection,
        stream: stream_slug,
        author: captured_entries
            .iter()
            .find_map(|e| e.author.clone())
            .unwrap_or_default(),
        title: tab_title,
        mode: if full_article {
            "article".to_string()
        } else {
            "stream".to_string()
        },
        scope,
        item_ids: captured_entries.iter().map(|e| e.key).collect(),
        is_container: false,
    };

    let output_path = if let Some(explicit) = parsed.output {
        explicit
    } else {
        let base_dir = if ctx.screenshot_storage_mode == ScreenshotStorageMode::RelativeToArchive
            && sess.archive_state.is_archived
        {
            store.root_dir().join("screenshots")
        } else {
            ctx.screenshots_directory.clone()
        };
        let filename = ctx.screenshot_filename_config.format_filename_now(&fn_ctx);
        base_dir.join(filename)
    };

    let entry_count = captured_entries.len();
    let crop_to_content_width =
        !full_article && settings.card_width_mode != CardWidthMode::Expand;

    let job = RssScreenshotJob {
        tab_id: 0,
        tab_state: sess,
        captured_entries,
        settings,
        full_article,
        is_private: false,
        render_width,
        render_height,
        font_scale: 1.0,
        crop_to_content_width,
        effective_theme: ctx.effective_theme.clone(),
    };

    Ok(PreparedRssCliScreenshot {
        job,
        private_bytes: SharedPrivateBytes::default(),
        output_path,
        copy_to_clipboard: parsed.clipboard,
        entry_count,
    })
}
