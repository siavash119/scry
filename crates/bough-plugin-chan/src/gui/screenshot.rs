use std::io::Cursor;
use std::path::PathBuf;

use bough_core::PluginTabStore;
use bough_iced::AppPalette;
use iced::advanced::layout::Limits;
use iced::advanced::renderer::Headless;
use iced::advanced::{Layout, Widget};
use iced::{Element, Rectangle, Size};

use crate::gui::app::state::{ScreenshotPlan, ScreenshotScope, TabSession};
use crate::gui::app::{ChanPlugin, ChanTopology};
use crate::gui::components::container_merged_view::ContainerMergedView;
use crate::gui::components::thread_view::ThreadView;
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::model::api::ChanClient;
use crate::model::archive_store::ArchiveStore;
use crate::model::tab::{ChanRoute, TabId, TabKind};

/// Offscreen PNG screenshot result produced by [`render_element_to_png`] or [`capture_tab_screenshot`].
#[derive(Debug, Clone)]
pub struct RenderedScreenshot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png_bytes: Vec<u8>,
    pub saved_path: Option<PathBuf>,
}

impl RenderedScreenshot {
    pub fn to_clipboard_content(&self) -> Option<iced::clipboard::Content> {
        if let iced::advanced::image::Handle::Rgba {
            pixels,
            width,
            height,
            ..
        } = iced::advanced::image::Handle::from_rgba(self.width, self.height, self.rgba.clone())
        {
            Some(iced::clipboard::Content::Image(iced::clipboard::Image {
                rgba: pixels,
                size: Size::new(width, height),
            }))
        } else {
            None
        }
    }
}

/// Renders an arbitrary `Element<'_, PostStreamMessage>` offscreen at `width` using Iced's
/// CPU `tiny-skia` [`Headless`] renderer and encodes the resulting RGBA buffer as a PNG image.
pub fn render_element_to_png(
    root: Element<'_, PostStreamMessage>,
    width: f32,
    palette: &AppPalette,
) -> Result<(u32, u32, Vec<u8>, Vec<u8>), String> {
    render_element_to_png_with_mode(root, width, false, palette)
}

/// Renders an `Element<'_, PostStreamMessage>` offscreen, optionally cropping the output width
/// to the natural layout width when `crop_to_content_width` is `true`.
pub fn render_element_to_png_with_mode(
    mut root: Element<'_, PostStreamMessage>,
    width: f32,
    crop_to_content_width: bool,
    palette: &AppPalette,
) -> Result<(u32, u32, Vec<u8>, Vec<u8>), String> {
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        ),
    )
    .ok_or_else(|| "Failed to initialize headless tiny-skia renderer".to_string())?;

    let clamped_width = width.clamp(240.0, 4096.0);
    let min_width = if crop_to_content_width {
        0.0
    } else {
        clamped_width
    };
    let mut tree = iced::advanced::widget::Tree::empty();
    tree.diff(&mut root);
    root.layout(
        &mut tree,
        &renderer,
        &Limits::new(
            Size::new(min_width, 0.0),
            Size::new(clamped_width, 100_000.0),
        ),
    );

    let layout_size = tree.size;
    let phys_w = (layout_size.width.ceil() as u32).clamp(1, 8192);
    let phys_h = (layout_size.height.ceil() as u32).clamp(1, 65535);
    let viewport = Rectangle::with_size(Size::new(phys_w as f32, phys_h as f32));

    <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
    root.draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &iced::advanced::renderer::Style {
            text_color: palette.text_primary,
        },
        Layout::new(layout_size),
        iced::advanced::mouse::Cursor::Unavailable,
        &viewport,
    );

    let rgba = <iced::Renderer as Headless>::screenshot(
        &mut renderer,
        Size::new(phys_w, phys_h),
        1.0,
        palette.bg_base,
    );

    let img = image::RgbaImage::from_raw(phys_w, phys_h, rgba.clone())
        .ok_or_else(|| "Failed to construct RGBA image buffer from screenshot".to_string())?;
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .map_err(|e| format!("PNG encoding failed: {}", e))?;

    Ok((phys_w, phys_h, rgba, png_bytes))
}

/// Resolves the canonical destination path for saving a [`ScreenshotPlan`] according to `settings`.
pub fn resolve_screenshot_output_path(
    settings: &crate::model::settings::AppSettings,
    plan: &ScreenshotPlan,
    fallback_op_time: u64,
) -> PathBuf {
    settings.resolve_screenshot_output_path(plan, fallback_op_time)
}

/// Point-in-time snapshot of a tab's state and rendering settings for offscreen screenshot capture.
/// Constructed on the UI thread (or from CLI input) without blocking and executed on a background worker thread.
#[derive(Debug, Clone)]
pub struct ScreenshotRenderJob {
    pub tab_id: TabId,
    pub tab_kind: TabKind,
    pub plan: ScreenshotPlan,
    pub session: crate::model::session::TabSession,
    pub compiled_filters: Vec<crate::model::filter::FilterRule>,
    pub client: ChanClient,
    pub archive: Option<ArchiveStore>,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: crate::model::settings::PostCardWidthMode,
    pub post_card_max_width: f32,
    pub crop_to_content_width: bool,
    pub palette: AppPalette,
    pub save_dest: Option<PathBuf>,
    pub copy_to_clipboard: bool,
}

impl ScreenshotRenderJob {
    /// Captures a lightweight point-in-time [`ScreenshotRenderJob`] snapshot from `plugin` and `tabs`
    /// for `tab_id` without performing any layout, rasterization, PNG compression, or disk I/O on the UI thread.
    pub fn from_tab_session(
        plugin: &mut ChanPlugin,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        scope: ScreenshotScope,
    ) -> Result<Self, String> {
        let tab_kind =
            ChanPlugin::tab_kind(topo, tab_id).ok_or_else(|| "Active tab not found".to_string())?;
        let tab_title = topo.tab_title(tab_id).unwrap_or_default().to_string();

        if !matches!(
            tab_kind,
            TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
        ) {
            return Err("Screenshots are only supported in Thread and Container views".to_string());
        }

        let is_private = plugin.is_tab_private(tabs, topo, tab_id);
        let client = plugin.client.clone();
        let archive = plugin.archive_for_tab(tabs, topo, tab_id).cloned();
        let palette = plugin.effective_palette();
        let state = tabs.entry_or_default(tab_id, is_private);
        let plan = state
            .resolve_screenshot_request_with_config(
                &tab_kind,
                &tab_title,
                &plugin.compiled_filters,
                scope,
                &plugin.settings.screenshot_filename_config,
            )
            .ok_or_else(|| "No visible posts to screenshot".to_string())?;

        let fallback_op_time = state
            .thread_data()
            .and_then(|t| t.op().map(|p| p.time))
            .or_else(|| state.merged_posts().first().map(|i| i.post.time))
            .unwrap_or(0);

        let render_width = if state.viewport_width > 240.0 {
            state.viewport_width
        } else {
            960.0
        };
        let render_height = if state.viewport_height > 200.0 {
            state.viewport_height
        } else {
            900.0
        };

        let save_dest = if !is_private && plugin.settings.screenshot_save_to_archive {
            Some(resolve_screenshot_output_path(
                &plugin.settings,
                &plan,
                fallback_op_time,
            ))
        } else {
            None
        };

        let mut session = state.clone();
        session.set_focused_nested_path(None);
        session.view_mode = plan.view_mode;
        session.viewport_width = render_width;
        session.viewport_height = render_height;

        let post_card_width_mode = plugin.settings.post_card_width_mode;
        let post_card_max_width = plugin.settings.effective_post_card_max_width();
        let crop_to_content_width =
            post_card_width_mode != crate::model::settings::PostCardWidthMode::Expand
                && plan.view_mode != crate::gui::app::state::ThreadViewMode::Gallery;

        Ok(Self {
            tab_id,
            tab_kind,
            plan,
            session,
            compiled_filters: plugin.compiled_filters.clone(),
            client,
            archive,
            render_width,
            render_height,
            font_scale: plugin.settings.post_font_scale,
            op_comment_max_height: plugin.settings.op_comment_max_height,
            post_card_width_mode,
            post_card_max_width,
            crop_to_content_width,
            palette,
            save_dest,
            copy_to_clipboard: plugin.settings.screenshot_copy_to_clipboard,
        })
    }

    /// Constructs a [`ScreenshotRenderJob`] from a prepared CLI screenshot request.
    pub fn from_cli_request(prep: &crate::cli::PreparedScreenshotInput) -> Result<Self, String> {
        let render_width = prep.width as f32;
        let palette = bough_iced::CustomColorsExt::to_palette(&prep.effective_theme);
        let font_scale = prep.settings.post_font_scale;
        let op_time = prep.thread.op().map(|op| op.time).unwrap_or(0);

        let (session, tab_kind, plan) =
            crate::model::session::TabSession::from_cli_screenshot_request_with_config(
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
            resolve_screenshot_output_path(&prep.settings, &plan, op_time)
        }));

        Ok(Self {
            tab_id: 0,
            tab_kind,
            plan,
            session,
            compiled_filters: Vec::new(),
            client: ChanClient::with_fixtures(prep.settings.site.clone()),
            archive: Some(ArchiveStore::new(&prep.storage_dir)),
            render_width,
            render_height: 900.0,
            font_scale,
            op_comment_max_height: 0.0,
            post_card_width_mode: crate::model::settings::PostCardWidthMode::Expand,
            post_card_max_width: render_width,
            crop_to_content_width: false,
            palette,
            save_dest,
            copy_to_clipboard: prep.clipboard,
        })
    }

    /// Hydrates comment contents, builds the offscreen widget tree, rasterizes via `tiny-skia`,
    /// encodes the PNG, and atomically writes to `save_dest` if configured.
    pub fn execute(self) -> Result<RenderedScreenshot, String> {
        let mut session = self.session;
        session.view_mode = self.plan.view_mode;
        session.viewport_width = self.render_width;
        session.viewport_height = self.render_height;
        let mut view_cache = crate::gui::app::state::ChanTabViewCache::new();
        view_cache.ensure_comment_contents_for_posts(&session, &self.plan.post_nos);

        let media =
            bough_iced::MediaCache::with_shared_private_bytes(self.client.private_bytes().clone());
        let ctx = ViewContext {
            tab_id: 0,
            tab_state: &session,
            view_cache: &view_cache,
            client: &self.client,
            archive: self.archive.as_ref(),
            media: &media,
            viewport_width: self.render_width,
            viewport_height: self.render_height,
            max_thumbnail_size: 200.0,
            highlight_matches: None,
            font_scale: self.font_scale,
            op_comment_max_height: self.op_comment_max_height,
            post_card_width_mode: self.post_card_width_mode,
            post_card_max_width: self.post_card_max_width,
            palette: &self.palette,
            filters: &self.compiled_filters,
            is_refreshing: false,
            image_scaling_mode: bough_core::ImageScalingMode::TiledCpu,
            scale_factor: 1.0,
            modifiers: iced::keyboard::Modifiers::empty(),
        };

        let element = match &self.tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => ThreadView::render_screenshot_element(
                board_code,
                *thread_no,
                &self.plan.post_nos,
                ctx,
            ),
            TabKind::Container => {
                ContainerMergedView::render_screenshot_element(&self.plan.post_nos, ctx)
            }
            _ => {
                return Err(
                    "Screenshots are only supported in Thread and Container views".to_string(),
                )
            }
        };

        let (width, height, rgba, png_bytes) = render_element_to_png_with_mode(
            element,
            self.render_width,
            self.crop_to_content_width,
            &self.palette,
        )?;

        let mut saved_path = None;
        if let Some(dest) = self.save_dest {
            ArchiveStore::write_atomic(&dest, &png_bytes)?;
            saved_path = Some(dest);
        }

        Ok(RenderedScreenshot {
            width,
            height,
            rgba,
            png_bytes,
            saved_path,
        })
    }
}

/// Captures a lightweight point-in-time [`ScreenshotRenderJob`] snapshot from `plugin` for `tab_id`
/// without performing any layout, rasterization, PNG compression, or disk I/O on the UI thread.
pub fn prepare_tab_screenshot_job(
    plugin: &mut ChanPlugin,
    tabs: &mut PluginTabStore<TabSession>,
    topo: ChanTopology<'_>,
    tab_id: TabId,
    scope: ScreenshotScope,
) -> Result<ScreenshotRenderJob, String> {
    ScreenshotRenderJob::from_tab_session(plugin, tabs, topo, tab_id, scope)
}

/// Captures a PNG screenshot for `tab_id` according to `scope`, saving to the configured directory
/// and/or returning the rendered image for clipboard copy based on `plugin.settings`.
pub fn capture_tab_screenshot(
    plugin: &mut ChanPlugin,
    tabs: &mut PluginTabStore<TabSession>,
    topo: ChanTopology<'_>,
    tab_id: TabId,
    scope: ScreenshotScope,
) -> Result<RenderedScreenshot, String> {
    let job = ScreenshotRenderJob::from_tab_session(plugin, tabs, topo, tab_id, scope)?;
    let filename = job.plan.filename.clone();
    let copy_to_clipboard = job.copy_to_clipboard;
    let rendered = job.execute()?;

    if let Some(state) = tabs.get_mut(tab_id) {
        let status = match (rendered.saved_path.is_some(), copy_to_clipboard) {
            (true, true) => Some(format!("📸 Saved & Copied ({})", filename)),
            (true, false) => Some(format!("📸 Saved {}", filename)),
            (false, true) => Some("📸 Copied to clipboard".to_string()),
            (false, false) => None,
        };
        state.set_screenshot_status(status);
    }

    Ok(rendered)
}

/// Renders a standalone [`Thread`] screenshot offscreen from [`crate::cli::PreparedScreenshotInput`].
pub fn render_cli_thread_screenshot(
    prep: &crate::cli::PreparedScreenshotInput,
) -> Result<(ScreenshotPlan, RenderedScreenshot), String> {
    let mut job = ScreenshotRenderJob::from_cli_request(prep)?;
    job.save_dest = None;
    let plan = job.plan.clone();
    let rendered = job.execute()?;
    Ok((plan, rendered))
}

/// Executes the `rschan screenshot` CLI command end-to-end with an optional profile/plugin
/// effective theme override (`bough_core::CustomColors`) and isolated fallback settings.
pub async fn execute_cli_screenshot_with_theme_and_fallback(
    args: crate::cli::CliArgs,
    effective_theme: Option<bough_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_context_options(args, effective_theme, fallback_settings, false)
        .await
}

/// Executes the `rschan screenshot` CLI command end-to-end with explicit sandbox control for
/// external clipboard utilities.
pub async fn execute_cli_screenshot_with_context_options(
    args: crate::cli::CliArgs,
    effective_theme: Option<bough_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
    skip_system_clipboard: bool,
) -> Result<crate::cli::ScreenshotSummary, String> {
    let mut prep = crate::cli::prepare_cli_screenshot_with_fallback(args, fallback_settings).await?;
    if let Some(theme) = effective_theme {
        prep.effective_theme = theme;
    }
    let job = ScreenshotRenderJob::from_cli_request(&prep)?;
    let post_count = job.plan.post_nos.len();
    let rendered = job.execute()?;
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

/// Executes the `rschan screenshot` CLI command end-to-end with an optional profile/plugin
/// effective theme override (`bough_core::CustomColors`).
pub async fn execute_cli_screenshot_with_theme(
    args: crate::cli::CliArgs,
    effective_theme: Option<bough_core::CustomColors>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme_and_fallback(args, effective_theme, None).await
}

/// Executes the `rschan screenshot` CLI command end-to-end: prepares thread/media in `ArchiveStore`,
/// renders the PNG offscreen via [`ScreenshotRenderJob::execute`], and writes the output PNG.
pub async fn execute_cli_screenshot(
    args: crate::cli::CliArgs,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme(args, None).await
}

/// Copies encoded PNG bytes to the OS clipboard from headless CLI using standard system utilities
/// (`wl-copy` on Wayland, `xclip` on X11).
fn copy_png_to_system_clipboard(png_bytes: &[u8]) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{CliArgs, CliCommand};
    use crate::gui::app::state::ThreadViewMode;
    use crate::model::api::post::Post;
    use crate::model::api::Thread;
    use crate::model::settings::TestSandbox;

    #[tokio::test]
    async fn test_execute_cli_screenshot_end_to_end() {
        let sandbox = TestSandbox::new("cli_screenshot");
        let store = ArchiveStore::new(&sandbox);
        let thread = Thread {
            posts: vec![
                Post {
                    no: 9000,
                    time: 1700000000,
                    name: "Anonymous".to_string(),
                    sub: Some("CLI Screenshot Subject".to_string()),
                    com: Some("OP body for CLI screenshot".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 9001,
                    resto: 9000,
                    time: 1700000010,
                    name: "Anonymous".to_string(),
                    com: Some(">>9000 First reply".to_string()),
                    ..Default::default()
                },
            ],
        };
        store.save_thread("g", 9000, &thread).unwrap();

        let custom_out = sandbox.join("custom_shot.png");
        let args = CliArgs {
            command: Some(CliCommand::Screenshot {
                target: "/g/9000".to_string(),
                posts: vec![9000],
                mode: ThreadViewMode::All,
                expand_images: false,
                width: 800,
                output: Some(custom_out.clone()),
                clipboard: false,
            }),
            config_file: None,
            directory: Some(sandbox.path().to_path_buf()),
            private: false,
        };

        let summary = execute_cli_screenshot(args)
            .await
            .expect("CLI screenshot should succeed");
        assert_eq!(summary.board, "g");
        assert_eq!(summary.thread_no, 9000);
        assert_eq!(summary.post_count, 1);
        assert_eq!(summary.output_path, custom_out);
        assert!(custom_out.exists());
        let decoded = image::open(&custom_out).unwrap();
        assert_eq!(decoded.width(), 800);
        assert!(decoded.height() > 40);
    }

    #[tokio::test]
    async fn test_post_screenshot_tiled_cpu_preserves_sharp_high_frequency_expanded_image() {
        let sandbox = TestSandbox::new("cli_screenshot_sharp_tiled_cpu");
        let store = ArchiveStore::new(&sandbox);
        let op_time = 1700000000;
        let tim = 1700000000123u64;
        let thread = Thread {
            posts: vec![Post {
                no: 9100,
                time: op_time,
                name: "Anonymous".to_string(),
                com: Some("Sharp chart screenshot".to_string()),
                tim: Some(tim),
                filename: Some("chart".to_string()),
                ext: Some(".png".to_string()),
                fsize: Some(64_000),
                w: Some(3600),
                h: Some(1800),
                tn_w: Some(250),
                tn_h: Some(125),
                ..Default::default()
            }],
        };
        store.save_thread("g", 9100, &thread).unwrap();

        let thread_dir = store.thread_dir("g", op_time, 9100);
        let mut src_img = image::RgbaImage::new(3600, 1800);
        for (x, _y, px) in src_img.enumerate_pixels_mut() {
            // 4px period half on 3600x1800 rendered at ~1440x720 (> 1.0 MP, 2x > 512k cap):
            // legacy 512k crushes to ~1011x505 (blurring 4px stripes), while TiledCpu preserves crisp contrast!
            let v = if (x / 4).is_multiple_of(2) { 255u8 } else { 0u8 };
            *px = image::Rgba([v, v, v, 255]);
        }
        let mut png_buf = Vec::new();
        image::DynamicImage::ImageRgba8(src_img)
            .write_to(&mut std::io::Cursor::new(&mut png_buf), image::ImageFormat::Png)
            .unwrap();
        store
            .write_media_file(&thread_dir.join(format!("{tim}.png")), &png_buf)
            .unwrap();

        let shot_out = sandbox.join("sharp_shot.png");
        let args = CliArgs {
            command: Some(CliCommand::Screenshot {
                target: "/g/9100".to_string(),
                posts: vec![9100],
                mode: ThreadViewMode::All,
                expand_images: true,
                width: 1500,
                output: Some(shot_out.clone()),
                clipboard: false,
            }),
            config_file: None,
            directory: Some(sandbox.path().to_path_buf()),
            private: false,
        };

        let _ = execute_cli_screenshot(args).await.expect("CLI screenshot");
        let rendered = image::open(&shot_out).unwrap().into_rgba8();
        let mid_y = rendered.height() / 2;
        let mut min_luma = 255u8;
        let mut max_luma = 0u8;
        for x in 200..600 {
            let v = rendered.get_pixel(x, mid_y).0[0];
            min_luma = min_luma.min(v);
            max_luma = max_luma.max(v);
        }
        assert!(
            max_luma.saturating_sub(min_luma) >= 220,
            "Offscreen PostScreenshot must preserve sharp high-frequency contrast via TiledCpu, got min={min_luma} max={max_luma}"
        );
    }

    #[tokio::test]
    async fn test_screenshot_element_suppresses_nested_zoom_overlay_and_you_delete_chrome() {
        use crate::gui::components::post_card::{post_delete_button_id, post_media_zoom_id};
        use crate::gui::components::ViewContext;
        use crate::model::api::ChanSite;
        use crate::model::tab::ChanTabKindExt;
        use bough_iced::DARK_PALETTE;
        use iced::advanced::layout;
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Operation;
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::widget::tree::Tree;
        use iced::advanced::{Layout, Widget};
        use iced::{Rectangle, Size};

        let sandbox = TestSandbox::new("screenshot_chrome_leak");
        let store = ArchiveStore::new(&sandbox);
        let op_time = 1700000000;
        let tim_root = 1700000000111u64;
        let tim_nested = 1700000000222u64;
        let thread = Thread {
            posts: vec![
                Post {
                    no: 9200,
                    time: op_time,
                    name: "Anonymous".to_string(),
                    com: Some(">>9201 Root (You) post".to_string()),
                    tim: Some(tim_root),
                    filename: Some("root_big".to_string()),
                    ext: Some(".png".to_string()),
                    fsize: Some(64_000),
                    w: Some(2400),
                    h: Some(1600),
                    tn_w: Some(250),
                    tn_h: Some(166),
                    ..Default::default()
                },
                Post {
                    no: 9201,
                    resto: 9200,
                    time: op_time + 10,
                    name: "Anonymous".to_string(),
                    com: Some("Nested reply with oversized image".to_string()),
                    tim: Some(tim_nested),
                    filename: Some("nested_big".to_string()),
                    ext: Some(".png".to_string()),
                    fsize: Some(64_000),
                    w: Some(2400),
                    h: Some(1600),
                    tn_w: Some(250),
                    tn_h: Some(166),
                    ..Default::default()
                },
            ],
        };
        store.save_thread("g", 9200, &thread).unwrap();

        let thread_dir = store.thread_dir("g", op_time, 9200);
        let img = image::RgbaImage::from_pixel(2400, 1600, image::Rgba([80, 140, 200, 255]));
        let mut png_buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png_buf), image::ImageFormat::Png)
            .unwrap();
        store
            .write_media_file(&thread_dir.join(format!("{tim_root}.png")), &png_buf)
            .unwrap();
        store
            .write_media_file(&thread_dir.join(format!("{tim_nested}.png")), &png_buf)
            .unwrap();

        let mut session = crate::model::session::TabSession::with_thread(thread);
        session.you_posts.insert(9200, "pw".to_string());
        session.nested_quotes.push((vec![9200], 9201));
        let tab_kind = TabKind::thread("g", 9200, "OP", "4chan");
        let _ = session.toggle_media_at_path(&tab_kind, vec![9200], &[], false);
        let _ = session.toggle_media_at_path(&tab_kind, vec![9200, 9201], &[], false);
        let mut view_cache = crate::gui::app::state::ChanTabViewCache::new();
        view_cache.ensure_comment_contents(&session);

        let client = ChanClient::with_fixtures(ChanSite::default());
        let media = bough_iced::MediaCache::with_shared_private_bytes(client.private_bytes().clone());
        let ctx = ViewContext {
            tab_id: 1,
            tab_state: &session,
            view_cache: &view_cache,
            client: &client,
            archive: Some(&store),
            media: &media,
            viewport_width: 960.0,
            viewport_height: 800.0,
            max_thumbnail_size: 200.0,
            highlight_matches: None,
            font_scale: 1.0,
            op_comment_max_height: 0.0,
            post_card_width_mode: bough_core::CardWidthMode::Expand,
            post_card_max_width: 0.0,
            palette: &DARK_PALETTE,
            filters: &[],
            is_refreshing: false,
            image_scaling_mode: bough_core::ImageScalingMode::TiledCpu,
            scale_factor: 1.0,
            modifiers: iced::keyboard::Modifiers::empty(),
        };

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("tiny-skia");
        let limits = layout::Limits::new(Size::ZERO, Size::new(960.0, 2400.0));
        let vp = Rectangle::with_size(Size::new(960.0, 2400.0));

        let has_widget_id = |mut el: iced::Element<'_, crate::gui::components::PostStreamMessage>,
                             target: iced::widget::Id|
         -> bool {
            struct ContainsIdOp {
                target: iced::widget::Id,
                found: bool,
            }
            impl Operation<bool> for ContainsIdOp {
                fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<bool>)) {
                    operate(self);
                }
                fn container(
                    &mut self,
                    id: Option<&iced::widget::Id>,
                    _bounds: Rectangle,
                    _viewport: &Rectangle,
                ) {
                    if id == Some(&self.target) {
                        self.found = true;
                    }
                }
                fn scrollable(
                    &mut self,
                    id: Option<&iced::widget::Id>,
                    _bounds: Rectangle,
                    _content_bounds: iced::Size,
                    _translation: iced::Vector,
                    _state: &mut dyn iced::advanced::widget::operation::scrollable::Scrollable,
                ) {
                    if id == Some(&self.target) {
                        self.found = true;
                    }
                }
                fn finish(&self) -> Outcome<bool> {
                    Outcome::Some(self.found)
                }
            }

            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut op = ContainsIdOp {
                target,
                found: false,
            };
            el.operate(
                &mut tree,
                Layout::new(sz),
                &vp,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            matches!(op.finish(), Outcome::Some(true))
        };

        // In live ThreadView (`for_screenshot: false`), both the `(You)` delete button and nested `[1:1]` zoom overlay exist
        let live_el = ThreadView::view("g", 9200, false, 10, 0, false, ctx);
        assert!(has_widget_id(live_el, post_delete_button_id(9200)));
        let live_el2 = ThreadView::view("g", 9200, false, 10, 0, false, ctx);
        assert!(has_widget_id(live_el2, post_media_zoom_id(&[9200, 9201])));

        // In `for_screenshot: true`, NEITHER the `(You)` delete button NOR the nested `[1:1]` zoom overlay may leak!
        let shot_el = ThreadView::render_screenshot_element("g", 9200, &[9200], ctx);
        assert!(
            !has_widget_id(shot_el, post_delete_button_id(9200)),
            "for_screenshot: true must suppress the 🗑 delete button on (You) posts"
        );
        let shot_el2 = ThreadView::render_screenshot_element("g", 9200, &[9200], ctx);
        assert!(
            !has_widget_id(shot_el2, post_media_zoom_id(&[9200, 9201])),
            "for_screenshot: true must suppress ToggleZoomMedia ([1:1]/[Fit]) on nested reply cards"
        );
    }
}
