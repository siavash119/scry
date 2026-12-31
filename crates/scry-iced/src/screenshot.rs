//! Headless offscreen `vello-cpu` element-to-PNG screenshot rasterizer and built-in
//! `UnifiedFeed` screenshot renderer for `scry-iced`.

use std::any::Any;
use std::sync::Arc;

use iced::advanced::layout::Limits;
use iced::advanced::renderer::Headless;
use iced::advanced::{Layout, Widget as _};
use iced::widget::{column, container};
use iced::{Element, Length, Rectangle, Size, Widget as _};
use image::ImageEncoder as _;
use scry_core::CardWidthMode;
use scry_runtime::{RenderedScreenshot, SharedPrivateBytes, UnifiedFeedScreenshotJob};

use crate::theme::AppPalette;

/// Renders an arbitrary `Element<'_, M>` offscreen at `width` using `iced`'s CPU `vello-cpu`
/// [`Headless`] renderer and encodes the resulting RGBA buffer as a PNG image.
pub fn render_element_to_png<M>(
    root: Element<'_, M>,
    width: f32,
    palette: &AppPalette,
) -> Result<(u32, u32, Vec<u8>, Vec<u8>), String> {
    render_element_to_png_with_mode(root, width, false, palette)
}

/// Renders an `Element<'_, M>` offscreen, optionally cropping the output width to the natural
/// layout width when `crop_to_content_width` is `true`.
pub fn render_element_to_png_with_mode<M>(
    mut root: Element<'_, M>,
    width: f32,
    crop_to_content_width: bool,
    palette: &AppPalette,
) -> Result<(u32, u32, Vec<u8>, Vec<u8>), String> {
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .ok_or_else(|| "Failed to initialize headless vello-cpu renderer".to_string())?;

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

    let expected_rgba_bytes = (phys_w as usize)
        .saturating_mul(phys_h as usize)
        .saturating_mul(4);
    if rgba.len() != expected_rgba_bytes {
        return Err("Failed to construct RGBA image buffer from screenshot".to_string());
    }
    let mut png_bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png_bytes)
        .write_image(&rgba, phys_w, phys_h, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encoding failed: {e}"))?;

    Ok((phys_w, phys_h, rgba, png_bytes))
}

/// Renders `root` offscreen via [`render_element_to_png_with_mode`] and packages the result as a
/// toolkit-free [`RenderedScreenshot`].
pub fn render_element_to_rendered_screenshot<M>(
    root: Element<'_, M>,
    width: f32,
    crop_to_content_width: bool,
    palette: &AppPalette,
) -> Result<RenderedScreenshot, String> {
    let (w, h, rgba, png_bytes) =
        render_element_to_png_with_mode(root, width, crop_to_content_width, palette)?;
    Ok(RenderedScreenshot {
        width: w,
        height: h,
        rgba: Arc::new(rgba),
        png_bytes,
    })
}

/// Wraps a vertical stack of chrome-free screenshot cards in a standard 12px-padded `bg_base`
/// surface matching stream screenshot output conventions.
pub fn wrap_screenshot_card_column<'a, M: 'a>(
    cards: Vec<Element<'a, M>>,
    width_mode: CardWidthMode,
    max_card_outer_w: f32,
    viewport_width: f32,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let root_w = if width_mode == CardWidthMode::Expand || max_card_outer_w <= 0.0 {
        Length::Fixed(viewport_width)
    } else {
        Length::Fixed((max_card_outer_w + 24.0).min(viewport_width).max(224.0))
    };
    let card_col = column(cards).spacing(12).padding(12).width(root_w);
    container(card_col)
        .width(root_w)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_base.into()),
            ..Default::default()
        })
        .boxed()
}

/// Renders a prepared [`UnifiedFeedScreenshotJob`] offscreen via `vello-cpu` through
/// `StandardScreenshotJob`.
pub fn render_unified_feed_screenshot(
    payload: &(dyn Any + Send + Sync),
    private_bytes: &SharedPrivateBytes,
    _fallback_palette: AppPalette,
) -> Result<RenderedScreenshot, String> {
    let job = payload
        .downcast_ref::<UnifiedFeedScreenshotJob>()
        .ok_or_else(|| "Invalid UnifiedFeedScreenshotJob payload".to_string())?;
    if job.items.is_empty() {
        return Err("No UnifiedFeed items to capture".to_string());
    }
    let std_job = scry_runtime::project_unified_feed_screenshot_job(job);
    crate::standard_view::render_standard_screenshot_job(&std_job, private_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{CustomColors, FeedItem, FeedMediaLayout, VirtualStream};

    #[test]
    fn test_render_unified_feed_screenshot_produces_valid_png() {
        let item = FeedItem {
            id: "x:42".to_string(),
            plugin_id: "x".to_string(),
            plugin_badge: "𝕏".to_string(),
            source_tab_id: 1,
            source_label: "@rustlang".to_string(),
            author: Some("Rust".to_string()),
            handle_or_subtitle: Some("@rustlang".to_string()),
            title: None,
            header_badges: Vec::new(),
            sub_headers: Vec::new(),
            body_summary: "ship shared stream screenshot rasterization across plugins".to_string(),
            timestamp_unix: 1_700_000_000,
            timestamp_display: "2m".to_string(),
            thumbnail_path: None,
            media_layout: FeedMediaLayout::PostBodyGrid,
            media: Vec::new(),
            quoted_card: None,
            footer_badges: Vec::new(),
            is_unread: false,
            is_highlighted: false,
            target_url: "https://x.com/rustlang/status/42".to_string(),
        };

        let job = UnifiedFeedScreenshotJob {
            container_id: 7,
            items: vec![item],
            collapsed_stub_reasons: std::collections::HashMap::new(),
            stream: VirtualStream::new(),
            render_width: 720.0,
            render_height: 600.0,
            font_scale: 1.0,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            card_width_mode: CardWidthMode::Fixed,
            max_card_width: 680.0,
            crop_to_content_width: false,
            effective_theme: CustomColors::default(),
            is_private: false,
        };
        let priv_bytes = SharedPrivateBytes::default();
        let shot = render_unified_feed_screenshot(&job, &priv_bytes, AppPalette::default())
            .expect("unified feed screenshot should render");
        assert!(shot.width >= 240);
        assert!(shot.height > 30);
        assert!(shot.png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn tight_standard_screenshot_crops_to_actual_card_width_not_max_card_width() {
        let card = scry_core::StreamCardSpec::<()> {
            key: "x:post:1".to_string(),
            item_key: 1,
            width_mode: CardWidthMode::Tight,
            max_width_px: 900,
            header_chips: vec![
                scry_core::StreamChipSpec {
                    text: "Alice".to_string(),
                    ..Default::default()
                },
                scry_core::StreamChipSpec {
                    text: "@alice".to_string(),
                    ..Default::default()
                },
            ],
            body_spans: vec![scry_core::RichTextSpan::plain("Short post.")],
            ..Default::default()
        };

        let job = scry_core::StandardScreenshotJob {
            plugin_prefix: "x",
            cards: vec![card],
            max_visual_depth: 4,
            width_mode: CardWidthMode::Tight,
            max_card_width: 900.0,
            render_width: 1200.0,
            font_scale: 1.0,
            crop_to_content_width: true,
            effective_theme: CustomColors::default(),
        };
        let shot = crate::render_standard_screenshot_job(&job, &SharedPrivateBytes::default())
            .expect("tight standard screenshot should render");
        assert!(
            shot.width < 500,
            "Tight screenshot of a short post must crop tightly around the card (got {}px instead of <500px; max_card_width was 900px)",
            shot.width
        );
    }
}
