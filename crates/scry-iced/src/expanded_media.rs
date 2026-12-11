//! Unified internal expanded-media resolution, GIF-ring playback, `1:1` zoom +
//! horizontal autoscroll, `[Fit]`/`[1:1]` overlay pills, and non-blocking sensitive-blur
//! preview rendering shared by [`crate::media::CardMedia`] and
//! [`crate::media_grid::CardMediaGrid`].

use scry_core::{ImageScalingMode, MediaKey, is_expanded_image_oversized};
use scry_runtime::DecodedRgbaBuffer;
use iced::widget::{Id, Stack, button, column, container, image, scrollable, text};
use iced::{Alignment, Color, ContentFit, Element, Length, Widget};

use crate::media::{
    AspectFittedImage, MAX_SYNC_RGBA_PIXELS, MediaCache, MediaHorizontalAutoScroller,
    MediaInteractiveArea, fallback_transparent_handle, handle_pixel_dimensions,
};
use crate::theme::AppPalette;

const BLUR_DIM: u32 = 16;

/// Wraps `content` in [`MediaInteractiveArea`] when any click handler or middle-click
/// autoscroll reservation is active.
pub(crate) fn wrap_interactive<'a, Message: Clone + 'a>(
    content: Element<'a, Message>,
    initial_modifiers: iced::keyboard::Modifiers,
    reserve_middle_for_autoscroll: bool,
    on_press: Option<Message>,
    on_shift_press: Option<Message>,
    on_secondary_press: Option<Message>,
) -> Element<'a, Message> {
    if !reserve_middle_for_autoscroll
        && on_press.is_none()
        && on_shift_press.is_none()
        && on_secondary_press.is_none()
    {
        return content;
    }
    MediaInteractiveArea {
        child: content,
        initial_modifiers,
        reserve_middle_for_autoscroll,
        on_press,
        on_shift_press,
        on_secondary_press,
    }
    .boxed()
}

/// Optionally wraps `el` in a `container` tagged with `id`.
pub(crate) fn wrap_id<'a, Message: 'a>(el: Element<'a, Message>, id: Option<Id>) -> Element<'a, Message> {
    if let Some(id) = id {
        container(el).id(id).boxed()
    } else {
        el
    }
}

/// Downsamples `buf` into a `16×16` RGBA box-blurred buffer blended 50/50 against `bg_surface_rgba`.
pub fn blur_rgba_box(buf: &DecodedRgbaBuffer, bg_surface_rgba: [u8; 4]) -> Vec<u8> {
    let sw = buf.width.max(1);
    let sh = buf.height.max(1);
    let src = buf.rgba.as_ref();
    let expected = (sw as usize).saturating_mul(sh as usize).saturating_mul(4);
    if src.len() < expected {
        return Vec::new();
    }
    let [sr, sg, sb, _] = bg_surface_rgba;
    let out_len = (BLUR_DIM as usize)
        .saturating_mul(BLUR_DIM as usize)
        .saturating_mul(4);
    let mut out = vec![0u8; out_len];
    for by in 0..BLUR_DIM {
        let y0 = (by.saturating_mul(sh) / BLUR_DIM).min(sh.saturating_sub(1));
        let y1 = ((by.saturating_add(1).saturating_mul(sh) / BLUR_DIM).max(y0.saturating_add(1)))
            .min(sh);
        for bx in 0..BLUR_DIM {
            let x0 = (bx.saturating_mul(sw) / BLUR_DIM).min(sw.saturating_sub(1));
            let x1 =
                ((bx.saturating_add(1).saturating_mul(sw) / BLUR_DIM).max(x0.saturating_add(1)))
                    .min(sw);
            let step_x = (x1.saturating_sub(x0) / 4).max(1);
            let step_y = (y1.saturating_sub(y0) / 4).max(1);
            let mut r_acc = 0u32;
            let mut g_acc = 0u32;
            let mut b_acc = 0u32;
            let mut count = 0u32;
            let mut sy = y0;
            while sy < y1 {
                let mut sx = x0;
                while sx < x1 {
                    let idx = (sy as usize)
                        .saturating_mul(sw as usize)
                        .saturating_add(sx as usize)
                        .saturating_mul(4);
                    if let Some(px) = src.get(idx..idx.saturating_add(4)) {
                        r_acc = r_acc.saturating_add(u32::from(px[0]));
                        g_acc = g_acc.saturating_add(u32::from(px[1]));
                        b_acc = b_acc.saturating_add(u32::from(px[2]));
                        count = count.saturating_add(1);
                    }
                    sx = sx.saturating_add(step_x);
                }
                sy = sy.saturating_add(step_y);
            }
            let denom = count.max(1);
            let dst = (by.saturating_mul(BLUR_DIM).saturating_add(bx) as usize).saturating_mul(4);
            if let Some(dst_px) = out.get_mut(dst..dst.saturating_add(4)) {
                dst_px[0] = (((r_acc / denom) as u8) / 2).saturating_add(sr / 2);
                dst_px[1] = (((g_acc / denom) as u8) / 2).saturating_add(sg / 2);
                dst_px[2] = (((b_acc / denom) as u8) / 2).saturating_add(sb / 2);
                dst_px[3] = 255;
            }
        }
    }
    out
}

fn downsample_blurred_rgba_16x16(
    buf: &DecodedRgbaBuffer,
    bg_surface_rgba: [u8; 4],
) -> iced::widget::image::Handle {
    let out = blur_rgba_box(buf, bg_surface_rgba);
    if out.is_empty() {
        fallback_transparent_handle()
    } else {
        iced::widget::image::Handle::from_rgba(BLUR_DIM, BLUR_DIM, out)
    }
}

/// Parameters for rendering a sensitive-blurred media tile with non-blocking preview decode
/// during live frames and synchronous decode inside ephemeral offscreen capture scopes.
pub(crate) struct SensitiveBlurParams<Message> {
    pub thumbnail_key: Option<MediaKey>,
    pub width: f32,
    pub height: f32,
    pub is_sub_focused: bool,
    pub for_screenshot: bool,
    pub initial_modifiers: iced::keyboard::Modifiers,
    pub tile_id: Option<Id>,
    pub on_press: Option<Message>,
    pub on_secondary_press: Option<Message>,
}

/// Builds a sensitive-blurred media tile. During live frames, peeks the decoded preview buffer
/// without blocking the UI thread and enqueues background preview decoding on a cache miss;
/// inside offscreen screenshot / ephemeral capture scopes, falls back to synchronous decoding.
pub(crate) fn build_sensitive_blurred_tile<'a, Message: Clone + 'a>(
    params: SensitiveBlurParams<Message>,
    cache: &MediaCache,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let pal = *palette;
    let preview_buf = if let Some(ref tk) = params.thumbnail_key {
        let store = cache.store();
        if params.for_screenshot || store.is_ephemeral_capture_scope() {
            store.resolve_preview_buffer(tk)
        } else if let Some((_, buf)) = store.peek_preview_buffer(tk) {
            Some(buf)
        } else {
            store.enqueue_preview_decode(tk.clone());
            None
        }
    } else {
        None
    };

    let base_blur: Element<'a, Message> = if let Some(buf) = preview_buf {
        let bh = downsample_blurred_rgba_16x16(&buf, pal.bg_surface.into_rgba8());
        image(bh)
            .width(Length::Fixed(params.width))
            .height(Length::Fixed(params.height))
            .content_fit(ContentFit::Cover)
            .border_radius(4.0)
            .boxed()
    } else {
        container(iced::widget::Space::new())
            .width(Length::Fixed(params.width))
            .height(Length::Fixed(params.height))
            .style(move |_theme| iced::widget::container::Style {
                background: Some(pal.bg_input.into()),
                border: iced::Border {
                    color: pal.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    };

    let show_sub_border = params.is_sub_focused && !params.for_screenshot;
    let scrim = container(
        column![
            text("👁 Sensitive Media")
                .size(12)
                .color(pal.text_primary)
                .wrapping(text::Wrapping::None),
            text("Click to reveal")
                .size(11)
                .color(pal.text_secondary)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(3)
        .align_x(Alignment::Center),
    )
    .width(Length::Fixed(params.width))
    .height(Length::Fixed(params.height))
    .center_x(Length::Fixed(params.width))
    .center_y(Length::Fixed(params.height))
    .style(move |_theme| iced::widget::container::Style {
        background: Some(
            Color {
                a: 0.84,
                ..pal.bg_surface
            }
            .into(),
        ),
        border: iced::Border {
            color: if show_sub_border {
                pal.accent
            } else {
                pal.border_color
            },
            width: if show_sub_border { 2.0 } else { 1.0 },
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed();

    let stacked = Stack::with_children(vec![base_blur, scrim])
        .width(Length::Fixed(params.width))
        .height(Length::Fixed(params.height))
        .boxed();
    let interactive = wrap_interactive(
        stacked,
        params.initial_modifiers,
        false,
        params.on_press,
        None,
        params.on_secondary_press,
    );
    wrap_id(interactive, params.tile_id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpandedMediaKind {
    StaticImage,
    AnimatedGif,
}

/// Parameters for building an expanded static image or animated GIF slot shared by
/// [`crate::media::CardMedia`] and [`crate::media_grid::CardMediaGrid`].
pub(crate) struct ExpandedMediaParams<Message> {
    pub tab_id: Option<scry_core::TabId>,
    pub kind: ExpandedMediaKind,
    pub thumbnail_key: Option<MediaKey>,
    pub full_key: Option<MediaKey>,
    pub resolved_dims: Option<(u32, u32)>,
    pub fallback_dims: (u32, u32),
    pub avail_w: f32,
    pub avail_h: f32,
    pub is_full_resolution_requested: bool,
    pub needs_horizontal_scroll: bool,
    pub hscroll_width: Length,
    pub overlay_width: Length,
    pub overlay_height: Length,
    pub zoom_button_id: Option<Id>,
    pub hscroll_id: Option<Id>,
    pub scaling_mode: ImageScalingMode,
    pub scale_factor: f32,
    pub smooth_wheel_scrolling: bool,
    pub initial_modifiers: iced::keyboard::Modifiers,
    pub for_screenshot: bool,
    pub sync_small_thumbnail_preview: bool,
    pub on_press: Option<Message>,
    pub on_toggle_zoom: Option<Message>,
    pub on_secondary_press: Option<Message>,
}

/// Output of [`build_expanded_media`].
pub(crate) struct BuiltExpandedMedia<'a, Message> {
    pub element: Element<'a, Message>,
    pub is_full_res_active: bool,
}

/// Resolves the expanded media handle (animated GIF ring, progressive async static image, or
/// synchronous fallback), wraps [`AspectFittedImage`] with [`MediaInteractiveArea`], mounts
/// [`MediaHorizontalAutoScroller`] for overflowing `1:1` images, and overlays the `[Fit]`/`[1:1]`
/// zoom toggle button.
pub(crate) fn build_expanded_media<'a, Message: Clone + 'a>(
    params: ExpandedMediaParams<Message>,
    cache: &MediaCache,
    palette: &AppPalette,
) -> BuiltExpandedMedia<'a, Message> {
    let pal = *palette;
    if !params.for_screenshot
        && let Some(ref fk) = params.full_key
        && Some(fk) != params.thumbnail_key.as_ref()
    {
        cache
            .store()
            .mark_expanded_visible(params.tab_id, fk, params.resolved_dims);
    }

    let (ow, oh) = params.resolved_dims.unwrap_or(params.fallback_dims);
    let is_gif = matches!(params.kind, ExpandedMediaKind::AnimatedGif);
    let is_static = matches!(params.kind, ExpandedMediaKind::StaticImage);

    let resolve_thumb = |tk: &MediaKey| {
        if params.sync_small_thumbnail_preview {
            cache.resolve_handle(tk.clone())
        } else {
            cache.resolve_handle_nonblocking(tk.clone())
        }
    };

    let (handle, is_thumb_fallback) = if is_gif
        && let Some(ref fk) = params.full_key
        && let Some(gif_h) = cache.gif_frame_handle(fk.clone())
    {
        (gif_h, false)
    } else if is_static
        && cache.is_progressive_async()
        && let Some(ref fk) = params.full_key
    {
        if let Some(full_h) = cache.peek_cached_handle(fk) {
            (full_h, false)
        } else if cache.store().is_media_available(fk.clone()) {
            let preview_h = if let Some(ref tk) = params.thumbnail_key {
                if let Some(th) = cache.peek_cached_handle(tk) {
                    th
                } else if tk != fk
                    && cache
                        .store()
                        .resolve_full_dimensions(tk)
                        .is_some_and(|(w, h)| {
                            u64::from(w).saturating_mul(u64::from(h))
                                <= u64::from(MAX_SYNC_RGBA_PIXELS)
                        })
                {
                    resolve_thumb(tk)
                } else {
                    fallback_transparent_handle()
                }
            } else {
                fallback_transparent_handle()
            };
            (preview_h, false)
        } else if let Some(ref tk) = params.thumbnail_key {
            (resolve_thumb(tk), true)
        } else {
            (fallback_transparent_handle(), true)
        }
    } else if let Some(ref fk) = params.full_key {
        let full_h = cache.resolve_handle(fk.clone());
        if handle_pixel_dimensions(&full_h).is_some() {
            (full_h, false)
        } else if let Some(ref tk) = params.thumbnail_key {
            (cache.resolve_handle(tk.clone()), true)
        } else {
            (fallback_transparent_handle(), true)
        }
    } else if let Some(ref tk) = params.thumbnail_key {
        (cache.resolve_handle(tk.clone()), true)
    } else {
        (fallback_transparent_handle(), true)
    };

    let is_static_full_ready = is_static && !is_thumb_fallback;
    let is_oversized = is_static_full_ready
        && is_expanded_image_oversized(ow, oh, params.avail_w, params.avail_h);
    let is_full_res = params.is_full_resolution_requested && is_static_full_ready;

    let mut img_widget = if is_full_res {
        AspectFittedImage::new(handle, (ow.max(1)) as f32, None)
            .one_to_one(true)
            .natural_size(params.resolved_dims)
            .thumbnail_fallback(false)
    } else {
        AspectFittedImage::new(handle, params.avail_w, Some(params.avail_h))
            .natural_size(params.resolved_dims)
            .thumbnail_fallback(is_thumb_fallback)
    };
    if is_static_full_ready && let Some(ref fk) = params.full_key {
        img_widget =
            img_widget.media_source(cache, fk.clone(), params.scaling_mode, params.scale_factor);
    }

    let shift_zoom = (is_oversized || is_full_res)
        .then(|| params.on_toggle_zoom.clone())
        .flatten();
    let interactive_img = wrap_interactive(
        img_widget.boxed(),
        params.initial_modifiers,
        is_full_res,
        params.on_press,
        shift_zoom,
        params.on_secondary_press,
    );

    let base_media: Element<'a, Message> = if is_full_res && params.needs_horizontal_scroll {
        let mut hscroll = scrollable(interactive_img)
            .smooth_scroll(params.smooth_wheel_scrolling)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(8.0)
                    .scroller_width(8.0)
                    .spacing(4.0),
            ))
            .width(params.hscroll_width)
            .height(Length::Shrink);
        if let Some(hid) = params.hscroll_id {
            hscroll = hscroll.id(hid);
        }
        MediaHorizontalAutoScroller {
            child: hscroll.boxed(),
        }
        .boxed()
    } else {
        interactive_img
    };

    let element = if !params.for_screenshot
        && (is_oversized || is_full_res)
        && let Some(zoom_msg) = params.on_toggle_zoom
    {
        let zoom_label = if is_full_res { "[Fit]" } else { "[1:1]" };
        let zoom_btn = button(
            text(zoom_label)
                .size(11)
                .wrapping(text::Wrapping::None),
        )
        .padding([3, 7])
        .style(move |_theme, status| {
            let hovered = matches!(status, iced::widget::button::Status::Hovered);
            iced::widget::button::Style {
                background: Some(if hovered { pal.accent } else { pal.bg_surface }.into()),
                text_color: if hovered {
                    crate::theme::contrast_text_on_color(&pal, pal.accent)
                } else {
                    pal.text_primary
                },
                border: iced::Border {
                    color: if hovered { pal.accent } else { pal.border_color },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(zoom_msg);

        let mut tight_btn = container(zoom_btn);
        if let Some(zid) = params.zoom_button_id {
            tight_btn = tight_btn.id(zid);
        }
        let overlay = container(tight_btn)
            .padding(6)
            .width(params.overlay_width)
            .height(params.overlay_height)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Top)
            .boxed();
        Stack::with_children(vec![base_media, overlay]).boxed()
    } else {
        base_media
    };

    BuiltExpandedMedia {
        element,
        is_full_res_active: is_full_res,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::Duration;

    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use iced::futures::StreamExt;
    use iced::{Rectangle, Size};
    use scry_core::{CardMediaTileKind, MediaKey, TestSandbox};

    use crate::media::MediaCache;
    use crate::media_grid::{CardMediaGrid, CardMediaGridTile};
    use crate::theme::DARK_PALETTE;

    fn encode_solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode png");
        buf
    }

    fn render_grid_corner_rgb(
        renderer: &mut iced::Renderer,
        cache: &MediaCache,
        thumb_key: &MediaKey,
        for_screenshot: bool,
    ) -> [u8; 3] {
        let built = CardMediaGrid::<()>::for_item(42)
            .layout_bounds(320.0, 240.0)
            .for_screenshot(for_screenshot)
            .push_tile(
                CardMediaGridTile::for_item_tile(42, 0)
                    .kind(CardMediaTileKind::Image)
                    .thumbnail(thumb_key.clone())
                    .thumbnail_dims(Some((320, 200)))
                    .sensitive_blurred(true),
            )
            .build(cache, &DARK_PALETTE);
        let mut el = built.element;
        let mut tree = Tree::empty();
        tree.diff(&mut el);
        el.layout(
            &mut tree,
            renderer,
            &layout::Limits::new(Size::ZERO, Size::new(320.0, 240.0)),
        );
        let vp = Rectangle::with_size(Size::new(320.0, 240.0));
        <iced::Renderer as iced::advanced::Renderer>::reset(renderer, vp);
        el.draw(
            &tree,
            renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            },
            iced::advanced::Layout::new(tree.size),
            iced::mouse::Cursor::Unavailable,
            &vp,
        );
        let rgba = renderer.screenshot(Size::new(320, 240), 1.0, iced::Color::BLACK);
        // Sample near top-left inside the tile (away from centered scrim text and 4px rounded corner)
        let idx = (20 * 320 + 20) * 4;
        [rgba[idx], rgba[idx + 1], rgba[idx + 2]]
    }

    #[tokio::test]
    async fn test_sensitive_blur_nonblocking_on_live_frame_and_sync_in_capture_scope() {
        let mut renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia headless renderer");

        let sandbox = TestSandbox::new("scry_iced_sensitive_blur_nonblocking");
        let thumb_path = sandbox.join("sensitive_green.png");
        // Bright green source so blurred preview noticeably raises the green channel under the scrim
        std::fs::write(&thumb_path, encode_solid_png(160, 120, [10, 250, 20, 255]))
            .expect("write green png");
        let thumb_key = MediaKey::from(thumb_path.as_path());

        // 1. Live cold frame: must NOT synchronously decode; instead enqueues onto scry-media-worker
        // and wakes completion_subscription() once background preview decode finishes.
        let cache = MediaCache::new();
        cache.set_progressive_async(true);
        let mut recipes = iced::advanced::subscription::into_recipes(cache.completion_subscription());
        assert_eq!(recipes.len(), 1);
        let mut completion_stream = recipes
            .remove(0)
            .stream(Box::pin(iced::futures::stream::empty()));

        let cold_live_rgb = render_grid_corner_rgb(&mut renderer, &cache, &thumb_key, false);

        let wakeup = tokio::time::timeout(Duration::from_secs(15), completion_stream.next())
            .await
            .expect("scry-media-worker preview decode wakeup timed out");
        assert_eq!(
            wakeup,
            Some(()),
            "cold live sensitive-blur frame must enqueue preview decode onto scry-media-worker"
        );
        assert!(cache.wait_for_background_idle(Duration::from_secs(15)));
        assert!(
            cache.store().peek_preview_buffer(&thumb_key).is_some(),
            "background worker must populate preview_lru for subsequent live frames"
        );

        let warm_live_rgb = render_grid_corner_rgb(&mut renderer, &cache, &thumb_key, false);
        assert!(
            warm_live_rgb[1] > cold_live_rgb[1],
            "warm live frame should render green-tinted blurred preview (warm={warm_live_rgb:?}, cold={cold_live_rgb:?})"
        );

        // 2. Ephemeral offscreen capture scope: must decode synchronously on a cold cache
        // without polluting the live preview LRU.
        let cold_capture_parent = MediaCache::new();
        let capture_cache = cold_capture_parent.without_progressive_async();
        assert!(capture_cache.store().is_ephemeral_capture_scope());
        let capture_rgb = render_grid_corner_rgb(&mut renderer, &capture_cache, &thumb_key, false);
        assert_eq!(
            capture_rgb, warm_live_rgb,
            "ephemeral capture scope must synchronously decode sensitive-blur preview matching warm live frame"
        );
        assert!(
            cold_capture_parent
                .store()
                .peek_preview_buffer(&thumb_key)
                .is_none(),
            "ephemeral capture scope must not pollute parent live preview_lru"
        );

        // 3. Explicit for_screenshot(true) on a cold cache: must also decode synchronously.
        let cold_screenshot_cache = MediaCache::new();
        let screenshot_rgb =
            render_grid_corner_rgb(&mut renderer, &cold_screenshot_cache, &thumb_key, true);
        assert_eq!(
            screenshot_rgb, warm_live_rgb,
            "for_screenshot(true) must synchronously decode sensitive-blur preview on cold cache"
        );
    }
}
