//! Toolkit-free `ScreenshotPlan` target resolution, `ChanScreenshotJob`, and archive persistence.

use std::path::PathBuf;
use std::sync::Arc;

use bough_core::{CustomColors, PluginTabStore};
use bough_runtime::ClipboardPayload;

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

/// Resolves the canonical destination path for saving a [`ScreenshotPlan`] according to `settings`.
pub fn resolve_screenshot_output_path(
    settings: &AppSettings,
    plan: &ScreenshotPlan,
    fallback_op_time: u64,
) -> PathBuf {
    settings.resolve_screenshot_output_path(plan, fallback_op_time)
}

/// Resolves the site-qualified destination path for saving a [`ScreenshotPlan`] according to `settings`.
pub fn resolve_screenshot_output_path_for_site(
    settings: &AppSettings,
    site_id: &crate::model::api::SiteId,
    plan: &ScreenshotPlan,
    fallback_op_time: u64,
) -> PathBuf {
    settings.resolve_screenshot_output_path_for_site(site_id, plan, fallback_op_time)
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
    pub op_comment_max_height: f32,
    pub post_card_width_mode: PostCardWidthMode,
    pub post_card_max_width: f32,
    pub gallery_layout_mode: GalleryLayoutMode,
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
        repo.bind_private_bytes(bough_runtime::snapshot_shared_private_bytes(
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
                &core.settings.screenshot_filename_config,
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

        let save_dest = if !is_private && core.settings.screenshot_save_to_archive {
            Some(resolve_screenshot_output_path_for_site(
                &core.settings,
                &resolved_site_id,
                &plan,
                fallback_op_time,
            ))
        } else {
            None
        };

        let mut session = state.clone();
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
            op_comment_max_height: core.settings.op_comment_max_height,
            post_card_width_mode,
            post_card_max_width,
            gallery_layout_mode: core.settings.gallery_layout_mode,
            crop_to_content_width,
            effective_theme,
            save_dest,
            copy_to_clipboard: core.settings.screenshot_copy_to_clipboard,
        })
    }

    /// Writes `raw.png_bytes` atomically to `self.save_dest` (when configured) and returns
    /// the completed [`RenderedScreenshot`].
    pub fn persist_rendered(
        &self,
        raw: bough_runtime::RenderedScreenshot,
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
        let render_width = prep.width as f32;
        let font_scale = prep.settings.effective_post_font_scale();
        let op_time = prep.thread.op().map(|op| op.time).unwrap_or(0);

        let site_id = &prep.repo.site().id;
        let (session, tab_kind, plan) = TabSession::from_cli_screenshot_request_for_site(
            site_id,
            &prep.board,
            prep.thread_no,
            prep.thread.clone(),
            &prep.posts,
            prep.mode,
            prep.expand_images,
            render_width,
            &prep.settings.screenshot_filename_config,
        )?;

        let save_dest = Some(prep.output.clone().unwrap_or_else(|| {
            resolve_screenshot_output_path_for_site(&prep.settings, site_id, &plan, op_time)
        }));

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
            op_comment_max_height: 0.0,
            post_card_width_mode: PostCardWidthMode::Expand,
            post_card_max_width: render_width,
            gallery_layout_mode: prep.settings.gallery_layout_mode,
            crop_to_content_width: false,
            effective_theme: prep.effective_theme.clone(),
            save_dest,
            copy_to_clipboard: prep.clipboard,
        })
    }
}

/// Copies encoded PNG bytes to the OS clipboard from headless CLI using standard system utilities
/// (`wl-copy` on Wayland, `xclip` on X11).
pub fn copy_png_to_system_clipboard(png_bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let candidates: &[(&str, &[&str])] = &[
        ("wl-copy", &["--type", "image/png"]),
        ("xclip", &["-selection", "clipboard", "-t", "image/png", "-i"]),
    ];

    for (bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(png_bytes);
            }
            if let Ok(status) = child.wait()
                && status.success()
            {
                return Ok(());
            }
        }
    }
    Err("No compatible clipboard utility (wl-copy or xclip) succeeded".to_string())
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
            cookie_file: None,
            shell_default_user_agent: None,
            is_sandboxed: skip_system_clipboard,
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

    if prep.clipboard && !skip_system_clipboard {
        copy_png_to_system_clipboard(&rendered.png_bytes)?;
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
