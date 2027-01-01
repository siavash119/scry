use std::path::PathBuf;

use scry_core::PluginTabStore;
use scry_iced::AppPalette;
use iced::Element;

use crate::gui::app::state::{ScreenshotPlan, ScreenshotScope, TabSession};
use crate::gui::app::{ChanPlugin, ChanTopology};
use crate::gui::components::ViewContext;
use crate::gui::components::container_merged_view::ContainerMergedView;
use crate::gui::components::thread_view::ThreadView;
use crate::model::repository::{ChanRepository, MaintenanceRepo};
use crate::model::tab::{ChanRoute, TabId, TabKind};

pub use crate::core::screenshot::{ChanScreenshotJob, RenderedScreenshot, resolve_screenshot_output_path};

impl RenderedScreenshot {
    pub fn to_clipboard_content(&self) -> Option<iced::clipboard::Content> {
        scry_iced::clipboard_payload_to_iced(self.to_clipboard_payload())
    }
}

/// Renders an arbitrary `Element<'_, M>` offscreen at `width` using `scry_iced::screenshot`'s
/// shared headless `vello-cpu` rasterizer.
pub fn render_element_to_png<M>(
    root: Element<'_, M>,
    width: f32,
    palette: &AppPalette,
) -> Result<(u32, u32, Vec<u8>, Vec<u8>), String> {
    scry_iced::screenshot::render_element_to_png(root, width, palette)
}

/// Renders an `Element<'_, M>` offscreen via `scry_iced::screenshot`, optionally cropping the
/// output width to the natural layout width when `crop_to_content_width` is `true`.
pub fn render_element_to_png_with_mode<M>(
    root: Element<'_, M>,
    width: f32,
    crop_to_content_width: bool,
    palette: &AppPalette,
) -> Result<(u32, u32, Vec<u8>, Vec<u8>), String> {
    scry_iced::screenshot::render_element_to_png_with_mode(
        root,
        width,
        crop_to_content_width,
        palette,
    )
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
    pub repo: ChanRepository,
    pub is_private: bool,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub op_comment_max_height: f32,
    pub post_card_width_mode: crate::model::settings::PostCardWidthMode,
    pub post_card_max_width: f32,
    pub gallery_layout_mode: crate::model::settings::GalleryLayoutMode,
    pub show_flag_names: bool,
    pub crop_to_content_width: bool,
    pub palette: AppPalette,
    pub save_dest: Option<PathBuf>,
    pub copy_to_clipboard: bool,
}

impl ScreenshotRenderJob {
    /// Converts a toolkit-free [`ChanScreenshotJob`] into an Iced [`ScreenshotRenderJob`].
    pub fn from_core_job(job: &ChanScreenshotJob) -> Self {
        Self {
            tab_id: job.tab_id,
            tab_kind: job.tab_kind.clone(),
            plan: job.plan.clone(),
            session: job.session.clone(),
            compiled_filters: job.compiled_filters.clone(),
            repo: job.repo.clone(),
            is_private: job.is_private,
            render_width: job.render_width,
            render_height: job.render_height,
            font_scale: job.font_scale,
            timestamp_display_mode: job.timestamp_display_mode,
            op_comment_max_height: job.op_comment_max_height,
            post_card_width_mode: job.post_card_width_mode,
            post_card_max_width: job.post_card_max_width,
            gallery_layout_mode: job.gallery_layout_mode,
            show_flag_names: job.show_flag_names,
            crop_to_content_width: job.crop_to_content_width,
            palette: scry_iced::CustomColorsExt::to_palette(&job.effective_theme),
            save_dest: job.save_dest.clone(),
            copy_to_clipboard: job.copy_to_clipboard,
        }
    }

    /// Captures a lightweight point-in-time [`ScreenshotRenderJob`] snapshot from `plugin` and `tabs`
    /// for `tab_id` without performing any layout, rasterization, PNG compression, or disk I/O on the UI thread.
    pub fn from_tab_session(
        plugin: &mut ChanPlugin,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        scope: ScreenshotScope,
    ) -> Result<Self, String> {
        let core_job = ChanScreenshotJob::from_tab_session(plugin, tabs, topo, tab_id, scope)?;
        Ok(Self::from_core_job(&core_job))
    }

    /// Constructs a [`ScreenshotRenderJob`] from a prepared CLI screenshot request.
    pub fn from_cli_request(prep: &crate::cli::PreparedScreenshotInput) -> Result<Self, String> {
        let core_job = ChanScreenshotJob::from_cli_request(prep)?;
        Ok(Self::from_core_job(&core_job))
    }

    /// Hydrates comment contents, builds the offscreen widget tree, rasterizes via `vello-cpu`,
    /// encodes the PNG, and atomically writes to `save_dest` if configured.
    pub fn execute(self) -> Result<RenderedScreenshot, String> {
        let mut session = self.session;
        session.set_view_mode_raw(self.plan.view_mode);
        session.set_viewport_size(self.render_width, self.render_height);
        let mut view_cache = crate::gui::app::state::ChanTabViewCache::new();
        view_cache.ensure_comment_contents_for_posts(&session, &self.plan.post_nos);

        let media =
            scry_iced::MediaCache::with_shared_private_bytes(self.repo.private_bytes().clone())
                .without_progressive_async();
        let ctx = ViewContext {
            tab_id: 0,
            tab_state: &session,
            view_cache: &view_cache,
            repo: &self.repo,
            is_private: self.is_private,
            supports_posting: false,
            media: &media,
            viewport_width: self.render_width,
            viewport_height: self.render_height,
            max_thumbnail_size: 200.0,
            highlight_matches: None,
            ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
            font_scale: self.font_scale,
            op_comment_max_height: self.op_comment_max_height,
            post_card_width_mode: self.post_card_width_mode,
            post_card_max_width: self.post_card_max_width,
            gallery_layout_mode: self.gallery_layout_mode,
            show_flag_names: self.show_flag_names,
            palette: &self.palette,
            filters: &self.compiled_filters,
            is_refreshing: false,
            image_scaling_mode: scry_core::ImageScalingMode::TiledCpu,
            timestamp_display_mode: self.timestamp_display_mode,
            smooth_wheel_scrolling: false,
            scale_factor: 1.0,
            modifiers: iced::keyboard::Modifiers::empty(),
            hint_mode: None,
            hover_channel: None,
            quote_hover_preview: false,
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
            MaintenanceRepo::write_atomic(&dest, &png_bytes)?;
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
            (true, true) => Some(format!("Saved & Copied ({})", filename)),
            (true, false) => Some(format!("Saved {}", filename)),
            (false, true) => Some("Copied to clipboard".to_string()),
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

/// Executes the `scry-chan screenshot` CLI command end-to-end with an optional profile/plugin
/// effective theme override (`scry_core::CustomColors`) and isolated fallback settings.
pub async fn execute_cli_screenshot_with_theme_and_fallback(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_execution_options(
        args,
        effective_theme,
        fallback_settings,
        &crate::cli::CliExecutionOptions::default(),
        false,
    )
    .await
}

/// Executes the `scry-chan screenshot` CLI command end-to-end with explicit [`crate::cli::CliExecutionOptions`]
/// and sandbox control for external clipboard utilities.
pub async fn execute_cli_screenshot_with_execution_options(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
    cli_opts: &crate::cli::CliExecutionOptions,
    skip_system_clipboard: bool,
) -> Result<crate::cli::ScreenshotSummary, String> {
    crate::core::screenshot::execute_cli_screenshot_with_renderer_and_options(
        args,
        effective_theme,
        fallback_settings,
        cli_opts,
        skip_system_clipboard,
        |job| ScreenshotRenderJob::from_core_job(&job).execute(),
    )
    .await
}

/// Executes the `scry-chan screenshot` CLI command end-to-end with explicit sandbox control for
/// external clipboard utilities.
pub async fn execute_cli_screenshot_with_context_options(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
    fallback_settings: Option<crate::model::settings::AppSettings>,
    skip_system_clipboard: bool,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_execution_options(
        args,
        effective_theme,
        fallback_settings,
        &crate::cli::CliExecutionOptions::default(),
        skip_system_clipboard,
    )
    .await
}

/// Executes the `scry-chan screenshot` CLI command end-to-end with an optional profile/plugin
/// effective theme override (`scry_core::CustomColors`).
pub async fn execute_cli_screenshot_with_theme(
    args: crate::cli::CliArgs,
    effective_theme: Option<scry_core::CustomColors>,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme_and_fallback(args, effective_theme, None).await
}

/// Executes the `scry-chan screenshot` CLI command end-to-end: prepares thread/media in `ArchiveStore`,
/// renders the PNG offscreen via [`ScreenshotRenderJob::execute`], and writes the output PNG.
pub async fn execute_cli_screenshot(
    args: crate::cli::CliArgs,
) -> Result<crate::cli::ScreenshotSummary, String> {
    execute_cli_screenshot_with_theme(args, None).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{CliArgs, CliCommand};
    use crate::gui::app::state::ThreadViewMode;
    use crate::model::api::post::Post;
    use crate::model::api::Thread;
    use crate::model::archive_store::ArchiveStore;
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
            ..Default::default()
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
            ..Default::default()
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
        use scry_iced::DARK_PALETTE;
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
            ..Default::default()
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

        let repo = ChanRepository::with_fixtures(ChanSite::default(), sandbox.path());
        repo.maintenance().warm_thread_media("g", 9200, &thread);

        let mut session = crate::model::session::TabSession::with_thread(thread);
        session.record_live_you_post(Some("g"), 9200, "pw");
        let _ = session.toggle_quote_at_path(vec![9200], 9201);
        let tab_kind = TabKind::thread("g", 9200, "OP", "4chan");
        let _ = session.toggle_media_at_path(&tab_kind, vec![9200], &[], false);
        let _ = session.toggle_media_at_path(&tab_kind, vec![9200, 9201], &[], false);
        let mut view_cache = crate::gui::app::state::ChanTabViewCache::new();
        view_cache.ensure_comment_contents(&session);

        let media = scry_iced::MediaCache::with_shared_private_bytes(repo.private_bytes().clone());
        let ctx = ViewContext {
            tab_id: 1,
            tab_state: &session,
            view_cache: &view_cache,
            repo: &repo,
            is_private: false,
            supports_posting: true,
            media: &media,
            viewport_width: 960.0,
            viewport_height: 800.0,
            max_thumbnail_size: 200.0,
            highlight_matches: None,
            ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
            font_scale: 1.0,
            op_comment_max_height: 0.0,
            post_card_width_mode: scry_core::CardWidthMode::Expand,
            post_card_max_width: 0.0,
            gallery_layout_mode: crate::model::settings::GalleryLayoutMode::Tight,
            show_flag_names: false,
            palette: &DARK_PALETTE,
            filters: &[],
            is_refreshing: false,
            image_scaling_mode: scry_core::ImageScalingMode::TiledCpu,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            smooth_wheel_scrolling: false,
            scale_factor: 1.0,
            modifiers: iced::keyboard::Modifiers::empty(),
            hint_mode: None,
            hover_channel: None,
            quote_hover_preview: false,
        };

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("vello-cpu");
        let limits = layout::Limits::new(Size::ZERO, Size::new(960.0, 2400.0));
        let vp = Rectangle::with_size(Size::new(960.0, 2400.0));

        let has_widget_id = |mut el: iced::Element<'_, crate::gui::iced_view::ChanIcedEvent>,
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

    #[tokio::test]
    async fn test_post_screenshot_renders_thumbnail_and_expanded_image_not_loading() {
        let sandbox = TestSandbox::new("post_screenshot_not_loading");
        let store = ArchiveStore::new(&sandbox);
        let op_time = 1700000000;
        let tim = 1700000000555u64;
        let thread = Thread {
            posts: vec![Post {
                no: 9300,
                time: op_time,
                name: "Anonymous".to_string(),
                com: Some("Post with image for screenshot".to_string()),
                tim: Some(tim),
                filename: Some("green".to_string()),
                ext: Some(".png".to_string()),
                fsize: Some(4096),
                w: Some(400),
                h: Some(300),
                tn_w: Some(200),
                tn_h: Some(150),
                ..Default::default()
            }],
            ..Default::default()
        };
        store.save_thread("g", 9300, &thread).unwrap();

        let thread_dir = store.thread_dir("g", op_time, 9300);
        let thumb_img = image::RgbaImage::from_pixel(200, 150, image::Rgba([0, 255, 0, 255]));
        let mut thumb_buf = Vec::new();
        image::DynamicImage::ImageRgba8(thumb_img)
            .write_to(&mut std::io::Cursor::new(&mut thumb_buf), image::ImageFormat::Png)
            .unwrap();
        store
            .write_media_file(
                &thread_dir.join("thumbnails").join(format!("{tim}s.jpg")),
                &thumb_buf,
            )
            .unwrap();

        let full_img = image::RgbaImage::from_pixel(400, 300, image::Rgba([0, 0, 255, 255]));
        let mut full_buf = Vec::new();
        image::DynamicImage::ImageRgba8(full_img)
            .write_to(&mut std::io::Cursor::new(&mut full_buf), image::ImageFormat::Png)
            .unwrap();
        store
            .write_media_file(&thread_dir.join(format!("{tim}.png")), &full_buf)
            .unwrap();

        for expand_images in [false, true] {
            let shot_out = sandbox.join(format!("shot_expand_{expand_images}.png"));
            let args = CliArgs {
                command: Some(CliCommand::Screenshot {
                    target: "/g/9300".to_string(),
                    posts: vec![9300],
                    mode: ThreadViewMode::All,
                    expand_images,
                    width: 800,
                    output: Some(shot_out.clone()),
                    clipboard: false,
                }),
                config_file: None,
                directory: Some(sandbox.path().to_path_buf()),
                private: false,
            };
            let _ = execute_cli_screenshot(args)
                .await
                .expect("CLI screenshot should succeed");
            let rendered = image::open(&shot_out).unwrap().into_rgba8();
            if expand_images {
                let blue_pixels = rendered
                    .pixels()
                    .filter(|px| px.0[2] > 200 && px.0[0] < 50 && px.0[1] < 50)
                    .count();
                assert!(
                    blue_pixels >= 10_000,
                    "Post screenshot (expand_images=true) must render full-res blue image pixels, not a Loading placeholder or thumbnail fallback (found {blue_pixels} blue pixels)"
                );
            } else {
                let green_pixels = rendered
                    .pixels()
                    .filter(|px| px.0[1] > 200 && px.0[0] < 50 && px.0[2] < 50)
                    .count();
                assert!(
                    green_pixels >= 1000,
                    "Post screenshot (expand_images=false) must render actual green thumbnail pixels, not a Loading placeholder (found {green_pixels} green pixels)"
                );
            }
        }
    }

    #[tokio::test]
    async fn umigalaxy_read_only_post_card_hides_delete_button_and_renders_post_screenshot() {
        use crate::gui::components::post_card::post_delete_button_id;
        use crate::model::api::{ChanSite, Post, SiteId, Thread};
        use crate::model::archive_store::ArchiveStore;
        use crate::model::repository::ChanRepository;
        use crate::model::session::ScreenshotPlan;
        use crate::model::tab::ChanTabKindExt;
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::widget::{Operation, Tree};
        use iced::advanced::{Layout, Widget, layout};
        use iced::{Rectangle, Size};
        use scry_iced::DARK_PALETTE;

        let sandbox = TestSandbox::new("umigalaxy_ro_post_screenshot");
        let umi_site = ChanSite::umi_galaxy();
        let store = ArchiveStore::with_site(sandbox.path(), umi_site.id.clone());

        let op_time = 1_798_773_153u64;
        let thread = Thread {
            posts: vec![
                Post {
                    no: 133,
                    resto: 0,
                    time: op_time,
                    now: Some("01/01/27(Fri)03:12:35".to_string()),
                    name: "void".to_string(),
                    sub: Some("Classic Anime".to_string()),
                    trip: Some("[CFND] [AFND]".to_string()),
                    capcode: Some("admin".to_string()),
                    com: Some(
                        "~~struck text~~ [spoiler]hidden spoiler[/spoiler]\n&gt;greentext line"
                            .to_string(),
                    ),
                    site_id: Some(SiteId::umi_galaxy()),
                    ..Default::default()
                },
                Post {
                    no: 134,
                    resto: 133,
                    time: op_time + 60,
                    now: Some("01/01/27(Fri)03:13:35".to_string()),
                    name: "Anonymous".to_string(),
                    com: Some("&gt;&gt;133\nGreat thread on /anime-manga/!".to_string()),
                    site_id: Some(SiteId::umi_galaxy()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        store.save_thread("anime-manga", 133, &thread).unwrap();

        let repo = ChanRepository::with_fixtures(umi_site.clone(), sandbox.path());
        let mut session = crate::model::session::TabSession::with_thread(thread);
        // Even if marked (You), a read-only Umi Galaxy post card must NEVER render the Delete button.
        session.record_live_you_post(Some("anime-manga"), 133, "pw");
        let mut view_cache = crate::gui::app::state::ChanTabViewCache::new();
        view_cache.ensure_comment_contents(&session);

        let media = scry_iced::MediaCache::with_shared_private_bytes(repo.private_bytes().clone());
        let ctx = ViewContext {
            tab_id: 1,
            tab_state: &session,
            view_cache: &view_cache,
            repo: &repo,
            is_private: false,
            supports_posting: false,
            media: &media,
            viewport_width: 960.0,
            viewport_height: 800.0,
            max_thumbnail_size: 200.0,
            highlight_matches: None,
            ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
            font_scale: 1.0,
            op_comment_max_height: 0.0,
            post_card_width_mode: scry_core::CardWidthMode::Expand,
            post_card_max_width: 0.0,
            gallery_layout_mode: crate::model::settings::GalleryLayoutMode::Tight,
            show_flag_names: false,
            palette: &DARK_PALETTE,
            filters: &[],
            is_refreshing: false,
            image_scaling_mode: scry_core::ImageScalingMode::TiledCpu,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            smooth_wheel_scrolling: false,
            scale_factor: 1.0,
            modifiers: iced::keyboard::Modifiers::empty(),
            hint_mode: None,
            hover_channel: None,
            quote_hover_preview: false,
        };

        let renderer = <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("vello-cpu");
        let limits = layout::Limits::new(Size::ZERO, Size::new(960.0, 2400.0));
        let vp = Rectangle::with_size(Size::new(960.0, 2400.0));

        let mut live_el = ThreadView::view("anime-manga", 133, false, 60, 0, false, ctx);
        struct FindId {
            target: iced::widget::Id,
            found: bool,
        }
        impl Operation<bool> for FindId {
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
            fn finish(&self) -> Outcome<bool> {
                Outcome::Some(self.found)
            }
        }
        let mut tree = Tree::empty();
        tree.diff(&mut live_el);
        live_el.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;
        let mut op = FindId {
            target: post_delete_button_id(133),
            found: false,
        };
        live_el.operate(
            &mut tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        assert!(
            !matches!(op.finish(), Outcome::Some(true)),
            "Read-only Umi Galaxy PostCard must omit the Delete button even when marked (You)"
        );
        drop(live_el);

        // Now capture an offscreen PostScreenshot on the hyphenated /anime-manga/ Umi Galaxy thread.
        let plan = ScreenshotPlan {
            post_nos: vec![133, 134],
            single_thread: Some(("anime-manga".to_string(), 133)),
            filename: "umigalaxy_anime_manga_133.png".to_string(),
            view_mode: ThreadViewMode::All,
        };
        let shot = ScreenshotRenderJob {
            tab_id: 1,
            tab_kind: TabKind::thread("anime-manga", 133, "Classic Anime", umi_site.id.as_str()),
            plan,
            session,
            compiled_filters: Vec::new(),
            repo,
            is_private: false,
            render_width: 800.0,
            render_height: 600.0,
            font_scale: 1.0,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            op_comment_max_height: 0.0,
            post_card_width_mode: scry_core::CardWidthMode::Expand,
            post_card_max_width: 0.0,
            gallery_layout_mode: crate::model::settings::GalleryLayoutMode::Tight,
            show_flag_names: false,
            crop_to_content_width: false,
            palette: DARK_PALETTE,
            save_dest: None,
            copy_to_clipboard: false,
        }
        .execute()
        .expect("Umi Galaxy PostScreenshot must render cleanly");

        assert!(shot.width > 0 && shot.height > 0);
        assert!(
            !shot.png_bytes.is_empty(),
            "Umi Galaxy PostScreenshot must produce non-empty PNG bytes"
        );
        let decoded = image::load_from_memory(&shot.png_bytes)
            .expect("Umi Galaxy PostScreenshot PNG must decode cleanly");
        assert_eq!(decoded.width(), shot.width);
        assert_eq!(decoded.height(), shot.height);
    }
}
