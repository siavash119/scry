use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::Duration;

use iced::advanced::layout::Limits;
use iced::advanced::renderer::Headless;
use iced::advanced::{Layout, Widget};
use iced::{Element, Rectangle, Size};

use crate::gui::app::state::{ScreenshotPlan, ScreenshotScope, TabSession};
use crate::gui::app::IcedApp;
use crate::gui::components::container_merged_view::ContainerMergedView;
use crate::gui::components::thread_view::ThreadView;
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::gui::theme::AppPalette;
use crate::model::archive_store::ArchiveStore;
use crate::model::tab::{TabId, TabKind};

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
    mut root: Element<'_, PostStreamMessage>,
    width: f32,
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
    let mut tree = iced::advanced::widget::Tree::empty();
    tree.diff(&mut root);
    root.layout(
        &mut tree,
        &renderer,
        &Limits::new(
            Size::new(clamped_width, 0.0),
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
/// Constructed on the UI thread without blocking and executed on a background worker thread.
#[derive(Debug, Clone)]
pub struct ScreenshotRenderJob {
    pub tab_id: TabId,
    pub tab_kind: TabKind,
    pub plan: ScreenshotPlan,
    pub thread_data: Option<crate::model::api::Thread>,
    pub merged_posts: Vec<crate::model::session::MergedPostItem>,
    pub expanded_media: Vec<Vec<u64>>,
    pub expanded_comments: Vec<u64>,
    pub nested_quotes: Vec<(Vec<u64>, u64)>,
    pub you_posts: HashMap<u64, String>,
    pub selected_posts: std::collections::BTreeSet<u64>,
    pub search_filter: String,
    pub compiled_filters: Vec<crate::model::filter::FilterRule>,
    pub storage_dir: PathBuf,
    pub render_width: f32,
    pub render_height: f32,
    pub font_scale: f32,
    pub op_comment_max_height: f32,
    pub palette: AppPalette,
    pub save_dest: Option<PathBuf>,
    pub copy_to_clipboard: bool,
}

impl ScreenshotRenderJob {
    /// Hydrates comment contents, builds the offscreen widget tree, rasterizes via `tiny-skia`,
    /// encodes the PNG, and atomically writes to `save_dest` if configured.
    pub fn execute(self) -> Result<RenderedScreenshot, String> {
        let mut session = TabSession {
            view_mode: self.plan.view_mode,
            thread_data: self.thread_data,
            merged_posts: self.merged_posts,
            expanded_media: self.expanded_media,
            expanded_comments: self.expanded_comments,
            nested_quotes: self.nested_quotes,
            you_posts: self.you_posts,
            selected_posts: self.selected_posts,
            search_filter: self.search_filter,
            viewport_width: self.render_width,
            viewport_height: self.render_height,
            focused_nested_path: None,
            ..Default::default()
        };
        session.ensure_comment_contents_for_posts(&self.plan.post_nos);

        let gif_cache = HashMap::new();
        let ctx = ViewContext {
            tab_state: &session,
            storage_dir: &self.storage_dir,
            gif_cache: &gif_cache,
            elapsed: Duration::ZERO,
            viewport_width: self.render_width,
            viewport_height: self.render_height,
            max_thumbnail_size: 200.0,
            highlight_matches: None,
            font_scale: self.font_scale,
            op_comment_max_height: self.op_comment_max_height,
            palette: &self.palette,
            filters: &self.compiled_filters,
            is_refreshing: false,
        };

        let element = match &self.tab_kind {
            TabKind::Thread {
                board_code,
                thread_no,
                ..
            } => ThreadView::render_screenshot_element(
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

        let (width, height, rgba, png_bytes) =
            render_element_to_png(element, self.render_width, &self.palette)?;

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

/// Captures a lightweight point-in-time [`ScreenshotRenderJob`] snapshot from `app` for `tab_id`
/// without performing any layout, rasterization, PNG compression, or disk I/O on the UI thread.
pub fn prepare_tab_screenshot_job(
    app: &mut IcedApp,
    tab_id: TabId,
    scope: ScreenshotScope,
) -> Result<ScreenshotRenderJob, String> {
    let (tab_kind, tab_title) = app
        .tab_tree
        .get_node(tab_id)
        .map(|n| (n.kind.clone(), n.title.clone()))
        .ok_or_else(|| "Active tab not found".to_string())?;

    if !matches!(tab_kind, TabKind::Thread { .. } | TabKind::Container) {
        return Err("Screenshots are only supported in Thread and Container views".to_string());
    }

    let palette = app.active_palette;
    let state = app.tab_states.entry(tab_id).or_default();
    let plan = state
        .resolve_screenshot_request(&tab_kind, &tab_title, &app.compiled_filters, scope)
        .ok_or_else(|| "No visible posts to screenshot".to_string())?;

    let fallback_op_time = state
        .thread_data
        .as_ref()
        .and_then(|t| t.op().map(|p| p.time))
        .or_else(|| state.merged_posts.first().map(|i| i.post.time))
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

    let save_dest = if app.settings.screenshot_save_to_archive {
        Some(resolve_screenshot_output_path(
            &app.settings,
            &plan,
            fallback_op_time,
        ))
    } else {
        None
    };

    Ok(ScreenshotRenderJob {
        tab_id,
        tab_kind,
        plan,
        thread_data: state.thread_data.clone(),
        merged_posts: state.merged_posts.clone(),
        expanded_media: state.expanded_media.clone(),
        expanded_comments: state.expanded_comments.clone(),
        nested_quotes: state.nested_quotes.clone(),
        you_posts: state.you_posts.clone(),
        selected_posts: state.selected_posts.clone(),
        search_filter: state.search_filter.clone(),
        compiled_filters: app.compiled_filters.clone(),
        storage_dir: app.settings.storage_directory.clone(),
        render_width,
        render_height,
        font_scale: app.settings.post_font_scale,
        op_comment_max_height: app.settings.op_comment_max_height,
        palette,
        save_dest,
        copy_to_clipboard: app.settings.screenshot_copy_to_clipboard,
    })
}

/// Captures a PNG screenshot for `tab_id` according to `scope`, saving to the configured directory
/// and/or returning the rendered image for clipboard copy based on `app.settings`.
pub fn capture_tab_screenshot(
    app: &mut IcedApp,
    tab_id: TabId,
    scope: ScreenshotScope,
) -> Result<RenderedScreenshot, String> {
    let job = prepare_tab_screenshot_job(app, tab_id, scope)?;
    let filename = job.plan.filename.clone();
    let copy_to_clipboard = job.copy_to_clipboard;
    let rendered = job.execute()?;

    if let Some(state) = app.tab_states.get_mut(&tab_id) {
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
    let width = prep.width as f32;
    let palette = prep.settings.resolve_palette();
    let font_scale = prep.settings.post_font_scale;
    let mut session = TabSession {
        view_mode: prep.mode,
        viewport_width: width,
        viewport_height: 900.0,
        ..Default::default()
    };
    let tab_kind = TabKind::Thread {
        board_code: prep.board.clone(),
        thread_no: prep.thread_no,
        title: String::new(),
        site: "4chan".to_string(),
    };

    if prep.expand_images {
        for p in &prep.thread.posts {
            if p.has_file() && !p.is_video() {
                session.expanded_media.push(vec![p.no]);
            }
        }
    }

    session.thread_data = Some(prep.thread.clone());

    let scope = if !prep.posts.is_empty() {
        for &no in &prep.posts {
            session.selected_posts.insert(no);
        }
        ScreenshotScope::SelectedOrFocused
    } else {
        ScreenshotScope::EntireThread
    };

    let plan = session
        .resolve_screenshot_request(&tab_kind, "", &[], scope)
        .ok_or_else(|| "No matching posts found in thread for screenshot".to_string())?;

    session.ensure_comment_contents_for_posts(&plan.post_nos);

    let gif_cache = HashMap::new();
    let ctx = ViewContext {
        tab_state: &session,
        storage_dir: &prep.storage_dir,
        gif_cache: &gif_cache,
        elapsed: Duration::ZERO,
        viewport_width: width,
        viewport_height: 900.0,
        max_thumbnail_size: 200.0,
        highlight_matches: None,
        font_scale,
        op_comment_max_height: 0.0,
        palette: &palette,
        filters: &[],
        is_refreshing: false,
    };

    let element = ThreadView::render_screenshot_element(
        &prep.board,
        prep.thread_no,
        &plan.post_nos,
        ctx,
    );
    let (w, h, rgba, png_bytes) = render_element_to_png(element, width, &palette)?;

    Ok((
        plan,
        RenderedScreenshot {
            width: w,
            height: h,
            rgba,
            png_bytes,
            saved_path: None,
        },
    ))
}

/// Executes the `rschan screenshot` CLI command end-to-end: prepares thread/media in `ArchiveStore`,
/// renders the PNG offscreen via [`render_cli_thread_screenshot`], and writes the output PNG.
pub async fn execute_cli_screenshot(
    args: crate::cli::CliArgs,
) -> Result<crate::cli::ScreenshotSummary, String> {
    let prep = crate::cli::prepare_cli_screenshot(args).await?;
    let op_time = prep.thread.op().map(|op| op.time).unwrap_or(0);
    let (plan, rendered) = render_cli_thread_screenshot(&prep)?;

    let dest = prep.output.unwrap_or_else(|| {
        resolve_screenshot_output_path(&prep.settings, &plan, op_time)
    });
    ArchiveStore::write_atomic(&dest, &rendered.png_bytes)?;

    if prep.clipboard {
        copy_png_to_system_clipboard(&rendered.png_bytes)?;
    }

    Ok(crate::cli::ScreenshotSummary {
        board: prep.board,
        thread_no: prep.thread_no,
        post_count: plan.post_nos.len(),
        width: rendered.width,
        height: rendered.height,
        output_path: dest,
    })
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
        };

        let summary = execute_cli_screenshot(args).await.expect("CLI screenshot should succeed");
        assert_eq!(summary.board, "g");
        assert_eq!(summary.thread_no, 9000);
        assert_eq!(summary.post_count, 1);
        assert_eq!(summary.output_path, custom_out);
        assert!(custom_out.exists());
        let decoded = image::open(&custom_out).unwrap();
        assert_eq!(decoded.width(), 800);
        assert!(decoded.height() > 40);
    }
}
