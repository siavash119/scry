//! Toolkit-free `ScreenshotPlan` target resolution, `ChanScreenshotJob`, and archive persistence.

use std::path::PathBuf;
use std::sync::Arc;

use scry_core::{CustomColors, PluginTabStore};
use scry_plugin_sdk::ClipboardPayload;

use crate::core::{ChanCore, ChanTopology};
use crate::model::filter::FilterRule;
use crate::model::repository::{ChanRepository, MaintenanceRepo};
use crate::model::session::{ScreenshotPlan, ScreenshotScope, TabSession, ThreadViewMode};
use crate::model::settings::{AppSettings, GalleryLayoutMode, PostCardWidthMode};
use crate::model::tab::{ChanRoute, TabId, TabKind};

/// Offscreen PNG screenshot result with optional persisted archive path.
#[derive(Debug, Clone)]
pub struct RenderedScreenshot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub saved_path: Option<PathBuf>,
}

impl RenderedScreenshot {
    pub fn to_clipboard_payload(&self) -> ClipboardPayload {
        ClipboardPayload::RgbaImage {
            width: self.width,
            height: self.height,
            rgba: Arc::new(self.rgba.clone()),
        }
    }
}

/// Resolves the canonical destination path for saving a [`ScreenshotPlan`] according to `settings`
/// and the active shell screenshot preferences.
pub fn resolve_screenshot_output_path(
    settings: &AppSettings,
    plan: &ScreenshotPlan,
    fallback_op_time: u64,
    storage_mode: scry_core::ScreenshotStorageMode,
    screenshots_directory: &std::path::Path,
) -> PathBuf {
    settings.resolve_screenshot_output_path(
        plan,
        fallback_op_time,
        storage_mode,
        screenshots_directory,
    )
}

/// Resolves the site-qualified destination path for saving a [`ScreenshotPlan`] according to `settings`
/// and the active shell screenshot preferences.
pub fn resolve_screenshot_output_path_for_site(
    settings: &AppSettings,
    site_id: &crate::model::api::SiteId,
    plan: &ScreenshotPlan,
    fallback_op_time: u64,
    storage_mode: scry_core::ScreenshotStorageMode,
    screenshots_directory: &std::path::Path,
) -> PathBuf {
    settings.resolve_screenshot_output_path_for_site(
        site_id,
        plan,
        fallback_op_time,
        storage_mode,
        screenshots_directory,
    )
}

/// Toolkit-free point-in-time snapshot of a tab's state, `ScreenshotPlan`, and layout settings
/// passed from [`ChanCore`] to the active frontend `PluginView::render_screenshot` rasterizer.
#[derive(Debug, Clone)]
pub struct ChanScreenshotJob {
    pub tab_id: TabId,
    pub tab_kind: TabKind,
    pub plan: ScreenshotPlan,
    pub session: TabSession,
    pub compiled_filters: Vec<FilterRule>,
    pub repo: ChanRepository,
    pub is_private: bool,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: PostCardWidthMode,
    pub post_card_max_width: f32,
    pub gallery_layout_mode: GalleryLayoutMode,
    pub show_flag_names: bool,
    pub crop_to_content_width: bool,
    pub effective_theme: CustomColors,
    pub save_dest: Option<PathBuf>,
    pub copy_to_clipboard: bool,
}

impl ChanScreenshotJob {
    /// Captures a toolkit-free [`ChanScreenshotJob`] from `core` and `tabs` for `tab_id`.
    pub fn from_tab_session(
        core: &mut ChanCore,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        scope: ScreenshotScope,
    ) -> Result<Self, String> {
        let tab_kind =
            ChanCore::tab_kind(topo, tab_id).ok_or_else(|| "Active tab not found".to_string())?;
        let tab_title = topo.tab_title(tab_id).unwrap_or_default().to_string();

        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            return Err("Screenshots are only supported in Thread and Container views".to_string());
        }

        let is_private = core.is_tab_private(tabs, topo, tab_id);
        let mut repo = core.repo.clone();
        repo.bind_private_bytes(scry_plugin_sdk::snapshot_shared_private_bytes(
            core.repo.private_bytes(),
        ));
        let effective_theme = core.effective_theme_colors();
        let state = tabs.entry_or_default(tab_id, is_private);
        let plan = state
            .resolve_screenshot_request_with_config(
                &tab_kind,
                &tab_title,
                &core.compiled_filters,
                scope,
                &core.screenshot_prefs.filename_config,
            )
            .ok_or_else(|| "No visible posts to screenshot".to_string())?;

        let fallback_op_time = state
            .thread_data()
            .and_then(|t| t.op().map(|p| p.time))
            .or_else(|| state.merged_posts().first().map(|i| i.post.time))
            .unwrap_or(0);

        let render_width = if state.viewport_width() > 240.0 {
            state.viewport_width()
        } else {
            960.0
        };
        let render_height = if state.viewport_height() > 200.0 {
            state.viewport_height()
        } else {
            900.0
        };

        let resolved_site_id = match &tab_kind {
            TabKind::View(r) => core.route_site_id(r),
            TabKind::Container => plan
                .single_thread
                .as_ref()
                .and_then(|(b_code, t_no)| {
                    state
                        .merged_posts()
                        .iter()
                        .find(|i| i.thread_no == *t_no && i.board_code.eq_ignore_ascii_case(b_code))
                        .map(|i| i.site_id.clone())
                        .or_else(|| {
                            ChanCore::collect_child_threads(topo, tab_id)
                                .into_iter()
                                .find(|c| {
                                    c.thread_no == *t_no
                                        && c.board_code.eq_ignore_ascii_case(b_code)
                                })
                                .map(|c| {
                                    if c.site.trim().is_empty() {
                                        core.settings.site_registry.default_site.clone()
                                    } else {
                                        core.settings
                                            .site_registry
                                            .site_for_route_str(&c.site)
                                            .id
                                            .clone()
                                    }
                                })
                        })
                })
                .unwrap_or_else(|| core.tab_site_id(topo, Some(tab_id))),
            _ => core.tab_site_id(topo, Some(tab_id)),
        };

        let save_dest = if !is_private && core.screenshot_prefs.save_to_disk {
            Some(resolve_screenshot_output_path_for_site(
                &core.settings,
                &resolved_site_id,
                &plan,
                fallback_op_time,
                core.screenshot_prefs.storage_mode,
                &core.screenshot_prefs.screenshots_directory,
            ))
        } else {
            None
        };

        let mut session = state.clone();
        let effective_embed_mode = core.link_embed_mode.effective_for_privacy(is_private);
        session.set_effective_link_embed_mode(effective_embed_mode);
        if effective_embed_mode != scry_core::LinkEmbedMode::Off {
            let mut cached_embeds: Vec<(u64, scry_core::LinkEmbedKey, scry_core::LinkEmbedData)> =
                Vec::new();
            let root_post_nos: std::collections::HashSet<u64> =
                plan.post_nos.iter().copied().collect();
            let mut target_post_nos = root_post_nos.clone();
            for (parent_path, quoted_no) in session.nested_quotes() {
                if parent_path
                    .first()
                    .is_some_and(|root| root_post_nos.contains(root))
                {
                    target_post_nos.insert(*quoted_no);
                }
            }
            let mut seen_keys = std::collections::HashSet::new();
            let mut collect_from_post = |post: &crate::model::api::post::Post| {
                if !target_post_nos.contains(&post.stream_key()) && !target_post_nos.contains(&post.no)
                {
                    return;
                }
                if let Some(clean) = post.clean_com() {
                    for (key, _) in scry_core::extract_embed_keys_from_text(&clean) {
                        if !seen_keys.insert(key.cache_key()) {
                            continue;
                        }
                        match session.link_embed_state(&key) {
                            Some(scry_core::LinkEmbedState::Loaded(data)) => {
                                crate::core::link_embed::hydrate_private_embed_thumbnail(
                                    &core.link_embed_service,
                                    repo.private_bytes(),
                                    is_private,
                                    data,
                                );
                            }
                            None => {
                                if let Some(data) =
                                    core.link_embed_service.peek_cached(&key, is_private)
                                {
                                    cached_embeds.push((post.stream_key(), key, data));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            };
            if let Some(thread) = session.thread_data() {
                for post in &thread.posts {
                    collect_from_post(post);
                }
            }
            for item in session.merged_posts() {
                collect_from_post(&item.post);
            }
            for ct in session.cross_threads().values() {
                for post in &ct.posts {
                    collect_from_post(post);
                }
            }
            for (post_no, key, data) in cached_embeds {
                crate::core::link_embed::hydrate_private_embed_thumbnail(
                    &core.link_embed_service,
                    repo.private_bytes(),
                    is_private,
                    &data,
                );
                session.set_link_embed_state(
                    &key,
                    scry_core::LinkEmbedState::loaded(data),
                    post_no,
                );
            }
        }
        session.set_focused_nested_path(None);
        session.set_view_mode_raw(plan.view_mode);
        session.set_viewport_size(render_width, render_height);

        let post_card_width_mode = core.settings.post_card_width_mode;
        let post_card_max_width = core.settings.effective_post_card_max_width();
        let crop_to_content_width = post_card_width_mode != PostCardWidthMode::Expand
            && plan.view_mode != ThreadViewMode::Gallery;

        Ok(Self {
            tab_id,
            tab_kind,
            plan,
            session,
            compiled_filters: core.compiled_filters.clone(),
            repo,
            is_private,
            render_width,
            render_height,
            font_scale: core.settings.effective_post_font_scale(),
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            op_comment_max_height: core.settings.op_comment_max_height,
            post_card_width_mode,
            post_card_max_width,
            gallery_layout_mode: core.settings.gallery_layout_mode,
            show_flag_names: core.settings.show_flag_names,
            crop_to_content_width,
            effective_theme,
            save_dest,
            copy_to_clipboard: core.screenshot_prefs.copy_to_clipboard,
        })
    }

    /// Prepares a [`scry_plugin_sdk::PreparedStreamScreenshot`] snapshot for centralized
    /// `ShellCore` screenshot orchestration (`S`, `Ctrl+Shift+S`, `Alt+Shift+S`, and toolbar buttons).
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_for_shell(
        core: &mut ChanCore,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        scope: scry_core::ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        font_scale: f32,
        timestamp_display_mode: scry_core::TimestampDisplayMode,
        effective_theme: CustomColors,
    ) -> Result<scry_plugin_sdk::PreparedStreamScreenshot, String> {
        let chan_scope = match scope {
            scry_core::ScreenshotCaptureScope::SelectedOrFocused => ScreenshotScope::SelectedOrFocused,
            scry_core::ScreenshotCaptureScope::FullStream => ScreenshotScope::EntireThread,
        };
        let mut job = Self::from_tab_session(core, tabs, topo, tab_id, chan_scope)?;
        if let Some(w) = render_width_override {
            job.render_width = (w as f32).clamp(240.0, 4096.0);
            job.session.set_viewport_size(job.render_width, job.render_height);
            job.crop_to_content_width = false;
        }
        job.font_scale = font_scale.clamp(0.5, 3.0);
        job.timestamp_display_mode = timestamp_display_mode;
        job.effective_theme = effective_theme;
        job.save_dest = None;
        job.copy_to_clipboard = false;

        let resolved_site_id = match &job.tab_kind {
            TabKind::View(r) => core.route_site_id(r),
            TabKind::Container => job
                .plan
                .single_thread
                .as_ref()
                .and_then(|(b_code, t_no)| {
                    job.session
                        .merged_posts()
                        .iter()
                        .find(|i| i.thread_no == *t_no && i.board_code.eq_ignore_ascii_case(b_code))
                        .map(|i| i.site_id.clone())
                })
                .unwrap_or_else(|| core.tab_site_id(topo, Some(tab_id))),
            _ => core.tab_site_id(topo, Some(tab_id)),
        };

        let archive_screenshots_dir = if !job.is_private
            && let Some((ref board_code, thread_no)) = job.plan.single_thread
        {
            let store = crate::model::archive_store::ArchiveStore::with_site_and_naming(
                &core.settings.storage_directory,
                resolved_site_id.clone(),
                core.settings.archive_naming_config.clone(),
            );
            store
                .find_thread_dir(board_code, thread_no)
                .map(|t_dir| t_dir.join("screenshots"))
        } else {
            None
        };

        let tab_title = topo.tab_title(tab_id).unwrap_or_default().to_string();
        let (clean_board, thread_str, is_container) = match &job.plan.single_thread {
            Some((b, t)) => (
                crate::model::archive_store::ArchiveStore::clean_board(b),
                t.to_string(),
                false,
            ),
            None => (
                "container".to_string(),
                scry_core::sanitize_filename_slug(&tab_title),
                true,
            ),
        };
        let author = job
            .session
            .thread_data()
            .and_then(|t| t.op().map(|p| p.clean_name()))
            .unwrap_or_default();

        let metadata = scry_core::ScreenshotFilenameContext {
            plugin: crate::core::CHAN_PLUGIN_ID.to_string(),
            site: resolved_site_id.as_str().to_string(),
            collection: clean_board,
            stream: thread_str,
            author,
            title: tab_title,
            mode: job.plan.view_mode.slug().to_string(),
            scope,
            item_ids: job.plan.post_nos.clone(),
            is_container,
        };
        let unix_now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let unified_filename = core
            .screenshot_prefs
            .filename_config
            .format_filename_utc(&metadata, unix_now);
        job.plan.filename = unified_filename.clone();

        Ok(scry_plugin_sdk::PreparedStreamScreenshot {
            plugin_id: crate::core::CHAN_PLUGIN_ID.to_string(),
            tab_id,
            is_private: job.is_private,
            metadata,
            preformatted_filename: Some(unified_filename),
            archive_screenshots_dir,
            payload: Box::new(job),
        })
    }

    /// Writes `raw.png_bytes` atomically to `self.save_dest` (when configured) and returns
    /// the completed [`RenderedScreenshot`].
    pub fn persist_rendered(
        &self,
        raw: scry_plugin_sdk::RenderedScreenshot,
    ) -> Result<RenderedScreenshot, String> {
        let mut saved_path = None;
        if let Some(ref dest) = self.save_dest {
            MaintenanceRepo::write_atomic(dest, &raw.png_bytes)?;
            saved_path = Some(dest.clone());
        }
        Ok(RenderedScreenshot {
            width: raw.width,
            height: raw.height,
            rgba: (*raw.rgba).clone(),
            png_bytes: raw.png_bytes,
            saved_path,
        })
    }

    /// Constructs a toolkit-free [`ChanScreenshotJob`] from a prepared CLI screenshot request.
    pub fn from_cli_request(prep: &crate::cli::PreparedScreenshotInput) -> Result<Self, String> {
        let render_width = (prep.width as f32).clamp(240.0, 4096.0);
        let font_scale = prep
            .post_font_size
            .map(scry_core::post_font_scale)
            .unwrap_or_else(|| prep.settings.effective_post_font_scale());
        let op_time = prep.thread.op().map(|op| op.time).unwrap_or(0);

        let site_id = &prep.repo.site().id;
        let mut thread_for_shot = prep.thread.clone();
        if prep.settings.extra_flags_enabled
            && crate::model::extra_flags::is_extra_flags_supported_board(
                site_id.as_str(),
                &prep.board,
            )
        {
            let post_nos: Vec<u64> = thread_for_shot
                .posts
                .iter()
                .filter(|p| p.country_name.as_deref().is_some_and(|c| !c.is_empty()))
                .map(|p| p.no)
                .collect();
            if !post_nos.is_empty() {
                let cached = prep.repo.maintenance().get_extra_flags_for_posts(
                    site_id.as_str(),
                    &prep.board,
                    &post_nos,
                );
                for p in &mut thread_for_shot.posts {
                    if let Some(chain) = cached.get(&p.no) {
                        p.extra_flag_regions = chain.clone();
                    }
                }
            }
        }
        let (session, tab_kind, plan) = TabSession::from_cli_screenshot_request_for_site(
            site_id,
            &prep.board,
            prep.thread_no,
            thread_for_shot,
            &prep.posts,
            prep.mode,
            prep.expand_images,
            render_width,
            &prep.screenshot_filename_config,
        )?;

        let save_dest = Some(prep.output.clone().unwrap_or_else(|| {
            resolve_screenshot_output_path_for_site(
                &prep.settings,
                site_id,
                &plan,
                op_time,
                prep.screenshot_storage_mode,
                &prep.screenshots_directory,
            )
        }));

        let explicit_width =
            prep.width_explicit || prep.width != scry_plugin_sdk::DEFAULT_CLI_SCREENSHOT_WIDTH;
        let post_card_width_mode = prep.settings.post_card_width_mode;
        let post_card_max_width = prep.settings.effective_post_card_max_width();
        let crop_to_content_width = post_card_width_mode != PostCardWidthMode::Expand
            && plan.view_mode != ThreadViewMode::Gallery
            && !explicit_width;

        Ok(Self {
            tab_id: 0,
            tab_kind,
            plan,
            session,
            compiled_filters: Vec::new(),
            repo: prep.repo.clone(),
            is_private: false,
            render_width,
            render_height: 900.0,
            font_scale,
            timestamp_display_mode: prep.timestamp_display_mode,
            op_comment_max_height: 0.0,
            post_card_width_mode,
            post_card_max_width,
            gallery_layout_mode: prep.settings.gallery_layout_mode,
            show_flag_names: prep.settings.show_flag_names,
            crop_to_content_width,
            effective_theme: prep.effective_theme.clone(),
            save_dest,
            copy_to_clipboard: prep.clipboard,
        })
    }
}

/// Shared toolkit-free CLI `screenshot` pipeline preparing `ArchiveStore` thread/media inputs,
/// delegating rasterization + atomic persistence to `render_fn`, and copying PNG bytes to the
/// system clipboard when requested.
pub async fn execute_cli_screenshot_with_renderer(
    args: crate::cli::CliArgs,
    effective_theme: Option<CustomColors>,
    fallback_settings: Option<AppSettings>,
    skip_system_clipboard: bool,
    render_fn: impl FnOnce(ChanScreenshotJob) -> Result<RenderedScreenshot, String>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_renderer_and_options(
        args,
        effective_theme,
        fallback_settings,
        &crate::cli::CliExecutionOptions {
            is_sandboxed: skip_system_clipboard,
            ..Default::default()
        },
        skip_system_clipboard,
        render_fn,
    )
    .await
}

pub async fn execute_cli_screenshot_with_renderer_and_options(
    args: crate::cli::CliArgs,
    effective_theme: Option<CustomColors>,
    fallback_settings: Option<AppSettings>,
    cli_opts: &crate::cli::CliExecutionOptions,
    skip_system_clipboard: bool,
    render_fn: impl FnOnce(ChanScreenshotJob) -> Result<RenderedScreenshot, String>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    let mut prep =
        crate::cli::prepare_cli_screenshot_with_options(args, fallback_settings, cli_opts).await?;
    if let Some(theme) = effective_theme {
        prep.effective_theme = theme;
    }
    let job = ChanScreenshotJob::from_cli_request(&prep)?;
    let post_count = job.plan.post_nos.len();
    let rendered = render_fn(job)?;
    let output_path = rendered
        .saved_path
        .ok_or_else(|| "Screenshot destination path missing".to_string())?;

    if prep.clipboard {
        scry_plugin_sdk::copy_png_to_system_clipboard(
            &rendered.png_bytes,
            cli_opts.is_sandboxed || skip_system_clipboard,
        )?;
    }

    Ok(crate::cli::ScreenshotSummary {
        board: prep.board,
        thread_no: prep.thread_no,
        post_count,
        width: rendered.width,
        height: rendered.height,
        output_path,
    })
}
