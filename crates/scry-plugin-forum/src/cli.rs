//! Toolkit-free CLI subcommands (`screenshot`) for `ForumPlugin`.

use std::path::PathBuf;
use std::sync::Arc;

use scry_core::{CardWidthMode, PluginCliSubcommand, ScreenshotCaptureScope};
use scry_plugin_sdk::rate_limiter::{EndpointRateLimiter, RequestPriority};
use scry_plugin_sdk::{
    CliScreenshotCapabilities, PluginContext, SharedCookieStore, clamp_cli_screenshot_width,
};

use crate::core::agent_bridge::run_blocking_async;
use crate::core::{ForumScreenshotJob, ForumTabSession, build_screenshot_filename_context};
use crate::engine::ForumClient;
use crate::model::forum::ForumThreadState;
use crate::model::route::ForumRoute;
use crate::model::settings::ForumSettings;

pub const FORUM_CLI_SUBCOMMAND_SPECS: &[PluginCliSubcommand] = &[PluginCliSubcommand {
    name: "screenshot",
    args_synopsis: "<URL> [--width <PX>] [-o <PATH>] [--clipboard]",
    summary: "Render a forum index, subforum, What's New, or thread stream to a chrome-free PNG screenshot",
}];

pub const FORUM_CLI_SCREENSHOT_CAPABILITIES: CliScreenshotCapabilities =
    CliScreenshotCapabilities {
        supports_expand_images: false,
        supports_mode: false,
    };

pub struct PreparedForumCliScreenshot {
    pub job: ForumScreenshotJob,
    pub output_path: PathBuf,
    pub card_count: usize,
}

pub fn execute_forum_cli(ctx: &PluginContext, subcommand: &str, args: &[String]) -> Result<(), i32> {
    match subcommand {
        "screenshot" => crate::execute_forum_cli_screenshot_only(ctx, args),
        other => {
            eprintln!("Unknown forum CLI subcommand: {other}");
            Err(2)
        }
    }
}

pub fn prepare_forum_cli_screenshot(
    ctx: &PluginContext,
    args: &[String],
) -> Result<PreparedForumCliScreenshot, String> {
    let parsed = scry_plugin_sdk::parse_cli_screenshot_args(
        args,
        "scry forum screenshot",
        FORUM_CLI_SUBCOMMAND_SPECS[0].args_synopsis,
        FORUM_CLI_SCREENSHOT_CAPABILITIES,
    )?;
    prepare_forum_cli_screenshot_from_args(ctx, &parsed)
}

pub fn prepare_forum_cli_screenshot_from_args(
    ctx: &PluginContext,
    parsed: &scry_plugin_sdk::CliScreenshotArgs,
) -> Result<PreparedForumCliScreenshot, String> {
    let mut settings: ForumSettings = std::fs::read_to_string(&ctx.config_file)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    settings.site_registry.ensure_builtins();

    let route = ForumRoute::parse(&parsed.target, &settings.site_registry)
        .ok_or_else(|| format!("Unrecognized forum URL: {}", parsed.target))?;
    let cookie_specs = crate::core::build_forum_cookie_domains(&settings.site_registry);
    let primary_domain = settings
        .site_registry
        .sites
        .first()
        .and_then(crate::model::site::ForumSite::cookie_domain)
        .unwrap_or_else(|| "localhost".to_string());
    let cookies = SharedCookieStore::load_from_path(
        ctx.plugin_data_dir.join("cookies.json"),
        &primary_domain,
        &cookie_specs,
    );
    cookies.set_default_user_agent(&ctx.default_user_agent);
    let limiter = Arc::new(EndpointRateLimiter::default());
    let client = ForumClient::new(limiter, cookies, ctx.is_sandboxed);
    let _ = client.set_proxy_policy(&ctx.proxy_policy);

    let mut session = ForumTabSession::new(route.clone(), &settings);
    let site_opt = route
        .site_id()
        .and_then(|sid| settings.site_registry.by_id(sid).cloned());

    match route.clone() {
        ForumRoute::SiteIndex { .. } => {
            let site = site_opt.ok_or_else(|| "Unknown forum site".to_string())?;
            let idx = run_blocking_async(async move { client.fetch_site_index(&site, false).await })?
                .map_err(|e| e.to_string())?;
            session.site_index = Some(idx);
        }
        ForumRoute::Subforum {
            subforum_id,
            slug,
            page,
            ..
        } => {
            let site = site_opt.ok_or_else(|| "Unknown forum site".to_string())?;
            let listing = run_blocking_async(async move {
                client
                    .fetch_subforum(&site, subforum_id, &slug, page, false)
                    .await
            })?
            .map_err(|e| e.to_string())?;
            session.listing = Some(listing);
        }
        ForumRoute::WhatsNew { page, .. } => {
            let site = site_opt.ok_or_else(|| "Unknown forum site".to_string())?;
            let listing =
                run_blocking_async(async move { client.fetch_whats_new(&site, page, false).await })?
                    .map_err(|e| e.to_string())?;
            session.listing = Some(listing);
        }
        ForumRoute::Thread {
            thread_id,
            slug,
            page,
            ..
        } => {
            let site = site_opt.ok_or_else(|| "Unknown forum site".to_string())?;
            let tp = run_blocking_async(async move {
                client
                    .fetch_thread_page(
                        &site,
                        thread_id,
                        &slug,
                        page,
                        false,
                        RequestPriority::Interactive,
                    )
                    .await
            })?
            .map_err(|e| e.to_string())?;
            session.thread = Some(ForumThreadState::from_page(tp));
        }
        ForumRoute::Member {
            member_id, slug, ..
        } => {
            let site = site_opt.ok_or_else(|| "Unknown forum site".to_string())?;
            let prof = run_blocking_async(async move {
                client.fetch_member(&site, member_id, &slug, false).await
            })?
            .map_err(|e| e.to_string())?;
            session.member = Some(prof);
        }
        ForumRoute::ProbeUrl { raw_url } => {
            let probed = run_blocking_async(async move {
                client.probe_unregistered_url(&raw_url, false).await
            })?
            .map_err(|e| e.to_string())?;
            let now = crate::engine::now_unix();
            let resolved = url::Url::parse(&probed.final_url)
                .ok()
                .and_then(|u| ForumRoute::parse_for_site(&u, &probed.site))
                .unwrap_or(ForumRoute::SiteIndex {
                    site_id: probed.site.site_id.clone(),
                });
            session.probed_site = Some(probed.site.clone());
            session.route = resolved.clone();
            match resolved {
                ForumRoute::Thread {
                    thread_id,
                    ref slug,
                    page,
                    ..
                } => {
                    let tp = crate::engine::xenforo2::parse_thread_page(
                        &probed.site,
                        &probed.html,
                        thread_id,
                        slug,
                        page,
                        now,
                    );
                    session.thread = Some(ForumThreadState::from_page(tp));
                }
                ForumRoute::Subforum {
                    subforum_id,
                    ref slug,
                    page,
                    ..
                } => {
                    let listing = crate::engine::xenforo2::parse_listing_page(
                        &probed.site,
                        &probed.html,
                        subforum_id,
                        slug,
                        page,
                        now,
                    );
                    session.listing = Some(listing);
                }
                ForumRoute::WhatsNew { page, .. } => {
                    let listing = crate::engine::xenforo2::parse_listing_page(
                        &probed.site,
                        &probed.html,
                        None,
                        "What's New",
                        page,
                        now,
                    );
                    session.listing = Some(listing);
                }
                ForumRoute::Member {
                    member_id,
                    ref slug,
                    ..
                } => {
                    let prof = crate::engine::xenforo2::parse_member_page(
                        &probed.site,
                        &probed.html,
                        member_id,
                        slug,
                        now,
                    );
                    session.member = Some(prof);
                }
                ForumRoute::SiteIndex { .. } | ForumRoute::ProbeUrl { .. } => {
                    let idx =
                        crate::engine::xenforo2::parse_site_index(&probed.site, &probed.html, now);
                    session.site_index = Some(idx);
                }
            }
        }
    }

    let global_layout = ctx.card_layout;
    let cards: Vec<_> = session
        .project_cards(&settings, global_layout, ctx.timestamp_display_mode)
        .into_iter()
        .map(|(_, s)| s)
        .collect();
    if cards.is_empty() {
        return Err("No forum cards available to render".to_string());
    }
    let card_count = cards.len();
    let render_width = clamp_cli_screenshot_width(parsed.width) as f32;
    let output_path = if let Some(ref p) = parsed.output {
        p.clone()
    } else {
        let meta = build_screenshot_filename_context(
            &session.route,
            &session,
            ScreenshotCaptureScope::FullStream,
        );
        let base_dir = if ctx.screenshot_storage_mode
            == scry_core::ScreenshotStorageMode::RelativeToArchive
            && let Some(site) = session.route.site_id()
        {
            ctx.plugin_data_dir.join("screenshots").join(site)
        } else {
            ctx.screenshots_directory.clone()
        };
        let filename = ctx
            .screenshot_filename_config
            .format_filename_utc(&meta, chrono::Utc::now().timestamp());
        base_dir.join(filename)
    };
    let width_mode = settings.effective_card_width_mode(global_layout);

    Ok(PreparedForumCliScreenshot {
        job: ForumScreenshotJob {
            tab_id: 0,
            captured_cards: cards,
            expanded_media_urls: session.expanded_media_urls,
            settings,
            global_card_layout: global_layout,
            render_width,
            font_scale: ctx.effective_post_font_scale(),
            crop_to_content_width: width_mode != CardWidthMode::Expand && !parsed.width_explicit,
            effective_theme: ctx.effective_theme.clone(),
        },
        output_path,
        card_count,
    })
}
