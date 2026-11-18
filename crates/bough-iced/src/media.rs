//! Domain-neutral image decoding, `iced_wgpu`-safe synchronous RGBA handle capping,
//! zero-letterbox `AspectFittedImage` widget, animated GIF playback, private-aware `MediaCache`,
//! and sandbox-safe `ExternalMediaPlayer`.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

use bough_core::{ImageScalingMode, MediaExpansionMode, MediaKey};
use iced::Length;
use image::AnimationDecoder;
use image::codecs::gif::GifDecoder;

/// Maximum RGBA pixel count (`width * height`) kept strictly below `iced_wgpu`'s `MAX_SYNC_SIZE`
/// (`2 * 1024 * 1024` bytes = `524_288` RGBA pixels) so texture uploads run synchronously on the
/// main thread and never trigger background staging-belt `Surface::configure` resize timeouts.
pub const MAX_SYNC_RGBA_PIXELS: u32 = 512_000;

/// Maximum pixel width (`2048`px) per [`RenderedImageTile`] in [`ImageScalingMode::TiledCpu`] so
/// every tile fits inside a single `iced_wgpu` `2048x2048` texture-atlas layer without GPU slicing.
pub const MAX_ATLAS_TILE_WIDTH: u32 = 2048;

const MAX_CACHED_IMAGE_HANDLES: usize = 2048;
const MAX_CACHED_FULL_IMAGES: usize = 128;
const MAX_CACHED_TILED_RENDERS: usize = 256;

/// Single synchronous sub-`512k` (`<= 2048`px wide) physical-pixel RGBA tile produced by
/// [`ImageScalingMode::TiledCpu`].
#[derive(Clone, Debug)]
pub struct RenderedImageTile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub handle: iced::widget::image::Handle,
}

/// Physical-pixel resampled image partitioned into seamless edge-to-edge [`RenderedImageTile`]s.
#[derive(Clone, Debug)]
pub struct TiledPhysicalImage {
    pub physical_width: u32,
    pub physical_height: u32,
    pub tiles: Vec<RenderedImageTile>,
}

fn slice_rgba_into_sync_tiles(img: &image::RgbaImage) -> TiledPhysicalImage {
    let phys_w = img.width().max(1);
    let phys_h = img.height().max(1);
    if phys_w <= MAX_ATLAS_TILE_WIDTH
        && u64::from(phys_w).saturating_mul(u64::from(phys_h)) <= u64::from(MAX_SYNC_RGBA_PIXELS)
    {
        return TiledPhysicalImage {
            physical_width: phys_w,
            physical_height: phys_h,
            tiles: vec![RenderedImageTile {
                x: 0,
                y: 0,
                width: phys_w,
                height: phys_h,
                handle: iced::widget::image::Handle::from_rgba(
                    phys_w,
                    phys_h,
                    img.as_raw().clone(),
                ),
            }],
        };
    }

    let mut tiles = Vec::new();
    let mut x = 0u32;
    while x < phys_w {
        let col_w = (phys_w - x).clamp(1, MAX_ATLAS_TILE_WIDTH);
        let max_row_h = (MAX_SYNC_RGBA_PIXELS / col_w).max(1);
        let mut y = 0u32;
        while y < phys_h {
            let row_h = (phys_h - y).clamp(1, max_row_h);
            let sub = image::imageops::crop_imm(img, x, y, col_w, row_h).to_image();
            tiles.push(RenderedImageTile {
                x,
                y,
                width: col_w,
                height: row_h,
                handle: iced::widget::image::Handle::from_rgba(col_w, row_h, sub.into_raw()),
            });
            y = y.saturating_add(row_h);
        }
        x = x.saturating_add(col_w);
    }

    TiledPhysicalImage {
        physical_width: phys_w,
        physical_height: phys_h,
        tiles,
    }
}

type ClickCallback<'a, Message> = Box<dyn Fn() -> Message + 'a>;
type PrivateBytesMap = HashMap<String, Arc<Vec<u8>>>;
type TiledRenderKey = (MediaKey, u32, u32);

/// Thread-safe shared map of ephemeral in-memory media bytes for private tabs/windows.
pub type SharedPrivateBytes = Arc<RwLock<PrivateBytesMap>>;

fn fallback_transparent_handle_ref() -> &'static iced::widget::image::Handle {
    static FALLBACK: OnceLock<iced::widget::image::Handle> = OnceLock::new();
    FALLBACK.get_or_init(|| iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 0]))
}

/// Returns a `1x1` transparent RGBA [`iced::widget::image::Handle`] placeholder.
pub fn fallback_transparent_handle() -> iced::widget::image::Handle {
    fallback_transparent_handle_ref().clone()
}

/// Extracts `(width, height)` in O(1) from a decoded RGBA [`iced::widget::image::Handle`],
/// ignoring the `1x1` transparent fallback placeholder.
pub fn handle_pixel_dimensions(handle: &iced::widget::image::Handle) -> Option<(u32, u32)> {
    match handle {
        iced::widget::image::Handle::Rgba { width, height, .. } if *width > 1 || *height > 1 => {
            Some((*width, *height))
        }
        _ => None,
    }
}

/// Converts raw `width * height * 4` RGBA bytes into an [`iced::widget::image::Handle::Rgba`]
/// capped at [`MAX_SYNC_RGBA_PIXELS`] so `iced_wgpu` never dispatches async staging-belt uploads.
pub fn rgba_image_handle_capped(
    width: u32,
    height: u32,
    mut rgba: Vec<u8>,
) -> iced::widget::image::Handle {
    if width == 0 || height == 0 {
        return fallback_transparent_handle();
    }
    let Some(expected_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return fallback_transparent_handle();
    };
    if rgba.len() < expected_len {
        return fallback_transparent_handle();
    }
    if rgba.len() > expected_len {
        rgba.truncate(expected_len);
    }

    let total_pixels = u64::from(width).saturating_mul(u64::from(height));
    if total_pixels <= u64::from(MAX_SYNC_RGBA_PIXELS) {
        return iced::widget::image::Handle::from_rgba(width, height, rgba);
    }

    let Some(img) = image::RgbaImage::from_raw(width, height, rgba) else {
        return fallback_transparent_handle();
    };
    let scale = (f64::from(MAX_SYNC_RGBA_PIXELS) / (total_pixels as f64)).sqrt();
    let mut new_w = ((f64::from(width) * scale).floor() as u32).max(1);
    let mut new_h = ((f64::from(height) * scale).floor() as u32).max(1);
    if u64::from(new_w) * u64::from(new_h) > u64::from(MAX_SYNC_RGBA_PIXELS) {
        if new_w >= new_h {
            new_w = (MAX_SYNC_RGBA_PIXELS / new_h).max(1);
        } else {
            new_h = (MAX_SYNC_RGBA_PIXELS / new_w).max(1);
        }
    }
    let resized =
        image::imageops::resize(&img, new_w, new_h, image::imageops::FilterType::Triangle);
    iced::widget::image::Handle::from_rgba(resized.width(), resized.height(), resized.into_raw())
}

/// Decodes encoded image bytes (`PNG`, `JPEG`, `GIF`, `WebP`) in memory and caps the resulting
/// RGBA handle via [`rgba_image_handle_capped`].
pub fn load_image_handle_from_bytes(bytes: &[u8]) -> Option<iced::widget::image::Handle> {
    let dyn_img = image::load_from_memory(bytes).ok()?;
    let rgba = dyn_img.into_rgba8();
    Some(rgba_image_handle_capped(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

/// Attempts to decode an image file on disk into a size-capped RGBA [`iced::widget::image::Handle`].
pub fn try_load_image_handle_from_path(path: &Path) -> Option<iced::widget::image::Handle> {
    let dyn_img = image::open(path).ok()?;
    let rgba = dyn_img.into_rgba8();
    Some(rgba_image_handle_capped(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

/// Decodes an image file on disk into a size-capped RGBA [`iced::widget::image::Handle`],
/// returning a `1x1` transparent placeholder if the file cannot be read or decoded.
pub fn load_image_handle_from_path(path: &Path) -> iced::widget::image::Handle {
    try_load_image_handle_from_path(path).unwrap_or_else(fallback_transparent_handle)
}

/// Computes the exact fitted `(width, height)` for an image of `(intrinsic_w, intrinsic_h)`
/// constrained within `max_w` and optional `max_h` without upscaling beyond `1.0x`.
pub fn compute_aspect_fitted_size(
    intrinsic_w: u32,
    intrinsic_h: u32,
    max_w: f32,
    max_h: Option<f32>,
) -> iced::Size {
    let (nat_w, nat_h) = if intrinsic_w > 0 && intrinsic_h > 0 {
        (intrinsic_w as f32, intrinsic_h as f32)
    } else {
        (100.0, 100.0)
    };
    let eff_max_w = max_w.max(1.0);
    let scale_w = eff_max_w / nat_w;
    let scale = match max_h {
        Some(mh) => scale_w.min(mh.max(1.0) / nat_h),
        None => scale_w,
    }
    .clamp(0.0, 1.0);

    iced::Size::new(
        (nat_w * scale).round().max(1.0),
        (nat_h * scale).round().max(1.0),
    )
}

/// Computes pixel `(width, height)` for a card thumbnail scaled so its longer side equals `max_box`
/// (preserving aspect ratio with shorter side clamped to `>= 35.0`px), falling back from
/// `(tn_w, tn_h)` to `(orig_w, orig_h)` to `(125, 125)`.
pub fn compute_thumbnail_pixel_dims(
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_box: f32,
) -> (f32, f32) {
    let eff_box = max_box.max(35.0);
    let (w, h) = match (tn_w, tn_h, orig_w, orig_h) {
        (Some(tw), Some(th), _, _) if tw > 0 && th > 0 => (tw as f32, th as f32),
        (_, _, Some(ow), Some(oh)) if ow > 0 && oh > 0 => (ow as f32, oh as f32),
        _ => (125.0, 125.0),
    };
    if w >= h {
        let scale = eff_box / w;
        (eff_box.round(), (h * scale).round().max(35.0))
    } else {
        let scale = eff_box / h;
        ((w * scale).round().max(35.0), eff_box.round())
    }
}

/// Computes fitted `(width, height)` for an inline-expanded card image within `(avail_w, avail_h)`
/// without upscaling beyond `1.0x`.
pub fn compute_fitted_expanded_image_dims(
    orig_w: u32,
    orig_h: u32,
    avail_w: f32,
    avail_h: f32,
) -> (f32, f32) {
    let wf = (orig_w.max(1)) as f32;
    let hf = (orig_h.max(1)) as f32;
    let max_w = avail_w.max(120.0);
    let max_h = avail_h.max(200.0);
    let scale = (max_w / wf).min(max_h / hf).clamp(0.0, 1.0);
    ((wf * scale).round().max(1.0), (hf * scale).round().max(1.0))
}

/// Base minimum horizontal width (`300.0`px at `1.0x` font scale) required to keep card body text
/// side-by-side to the right of an inline-expanded image.
pub const MIN_SIDE_BY_SIDE_TEXT_WIDTH: f32 = 300.0;

/// Embedded horizontal scrollbar height allowance (`12.0`px = `8.0`px rail + `4.0`px spacing)
/// added below `1:1` full-resolution images wider than the card's inner width.
pub const HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE: f32 = 12.0;

/// Effective minimum horizontal width required to keep card body text side-by-side next to an
/// inline-expanded image, scaling upward when `font_scale > 1.0` and never shrinking below `300.0`px.
pub fn min_side_by_side_text_width(font_scale: f32) -> f32 {
    MIN_SIDE_BY_SIDE_TEXT_WIDTH * font_scale.clamp(0.5, 3.0).max(1.0)
}

/// Returns `true` when an image of natural dimensions `(orig_w, orig_h)` exceeds `(avail_w, avail_h)`
/// and therefore downscales in `Fit` mode (eligible for `Fit ↔ 1:1` full-resolution zoom).
pub fn is_expanded_image_oversized(
    orig_w: u32,
    orig_h: u32,
    avail_w: f32,
    avail_h: f32,
) -> bool {
    let (fw, fh) = compute_fitted_expanded_image_dims(orig_w, orig_h, avail_w, avail_h);
    (orig_w as f32) > fw + 0.5 || (orig_h as f32) > fh + 0.5
}

/// Canonical widget [`iced::widget::Id`] for a stream item's inline media slot so
/// [`crate::virtual_stream::VirtualStreamController`] can stabilize viewport scroll position
/// automatically on media expand and collapse.
pub fn stream_media_id(item_key: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!(
        "vs_media_{}",
        bough_core::clamp_stream_item_key(item_key)
    ))
}

/// Canonical widget [`iced::widget::Id`] for a stream item's inline `[1:1]` / `[Fit]` zoom button.
pub fn stream_media_zoom_id(item_key: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!(
        "vs_media_zoom_{}",
        bough_core::clamp_stream_item_key(item_key)
    ))
}

/// Canonical widget [`iced::widget::Id`] for a stream item's media-scoped horizontal `Scrollable`
/// when rendered in `1:1` full-resolution mode wider than `max_inner_width`.
pub fn stream_media_hscroll_id(item_key: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!(
        "vs_media_hscroll_{}",
        bough_core::clamp_stream_item_key(item_key)
    ))
}

/// Returns `true` when an inline-expanded image of width `expanded_w` should stack vertically above
/// the card's text column rather than squeezing side-by-side text below readable minimum width.
pub fn should_push_down_expanded_media(
    avail_content_w: f32,
    expanded_w: f32,
    col_gap: f32,
    font_scale: f32,
    extra_min_text_w: f32,
) -> bool {
    let min_text_w = min_side_by_side_text_width(font_scale).max(extra_min_text_w);
    avail_content_w - expanded_w - col_gap < min_text_w
}

/// Reconciles actual decoded GPU texture dimensions (`tex_size`) with optional known full-image
/// metadata (`natural_size`) and temporary thumbnail-placeholder status (`is_thumbnail_fallback`).
pub fn resolve_effective_intrinsic_size(
    tex_size: Option<iced::Size<u32>>,
    natural_size: Option<(u32, u32)>,
    is_thumbnail_fallback: bool,
) -> (u32, u32) {
    match tex_size {
        Some(ts) if ts.width > 1 || ts.height > 1 => {
            let tex_w = ts.width.max(1);
            let tex_h = ts.height.max(1);
            let tex_ar = (tex_w as f32) / (tex_h as f32);
            if let Some((ow, oh)) = natural_size.filter(|&(w, h)| w > 0 && h > 0) {
                let orig_ar = (ow as f32) / (oh as f32);
                let rel_ar_diff = (orig_ar - tex_ar).abs() / tex_ar.max(0.001);
                if is_thumbnail_fallback && rel_ar_diff > 0.10 {
                    (tex_w, tex_h)
                } else if rel_ar_diff <= 0.05 {
                    (ow, oh)
                } else {
                    let adjusted_h = ((ow as f32) / tex_ar).round().max(1.0) as u32;
                    (ow, adjusted_h)
                }
            } else {
                (tex_w, tex_h)
            }
        }
        _ => natural_size
            .filter(|&(w, h)| w > 0 && h > 0)
            .unwrap_or((100, 100)),
    }
}

/// Inline image widget that resolves exact `(width, height)` dynamically during layout from
/// parent `Limits` and the image's aspect ratio, drawing with `ContentFit::Fill` for zero
/// vertical or horizontal letterboxing and supporting crisp [`ImageScalingMode::TiledCpu`] /
/// [`ImageScalingMode::DirectGpu`] static image rendering plus an optional click callback.
pub struct AspectFittedImage<'a, Message> {
    handle: iced::widget::image::Handle,
    media_source: Option<(MediaCache, MediaKey, ImageScalingMode, f32)>,
    one_to_one: bool,
    natural_size: Option<(u32, u32)>,
    is_thumbnail_fallback: bool,
    max_width: f32,
    max_height: Option<f32>,
    border_radius: iced::border::Radius,
    on_press: Option<ClickCallback<'a, Message>>,
}

/// Constructs an [`AspectFittedImage`] constrained to `max_width` and optional `max_height`.
pub fn aspect_fitted_image<'a, Message>(
    handle: impl Into<iced::widget::image::Handle>,
    max_width: f32,
    max_height: Option<f32>,
) -> AspectFittedImage<'a, Message> {
    AspectFittedImage::new(handle, max_width, max_height)
}

impl<'a, Message> AspectFittedImage<'a, Message> {
    pub fn new(
        handle: impl Into<iced::widget::image::Handle>,
        max_width: f32,
        max_height: Option<f32>,
    ) -> Self {
        Self {
            handle: handle.into(),
            media_source: None,
            one_to_one: false,
            natural_size: None,
            is_thumbnail_fallback: false,
            max_width,
            max_height,
            border_radius: iced::border::Radius::default(),
            on_press: None,
        }
    }

    /// Attaches full-resolution static image backing from [`MediaCache`] so [`Self`] renders
    /// expanded static images crisply via [`ImageScalingMode::TiledCpu`] (`CatmullRom` physical
    /// pixels sliced into sub-`512k` synchronous tiles) or [`ImageScalingMode::DirectGpu`].
    pub fn media_source(
        mut self,
        cache: &MediaCache,
        key: impl Into<MediaKey>,
        scaling_mode: ImageScalingMode,
        scale_factor: f32,
    ) -> Self {
        self.media_source = Some((
            cache.shallow_static_clone(),
            key.into(),
            scaling_mode,
            scale_factor,
        ));
        self
    }

    /// Renders at exact `1:1` natural source pixel dimensions (`orig_w × orig_h`) instead of
    /// fitting down to `(max_width, max_height)`.
    pub fn one_to_one(mut self, enabled: bool) -> Self {
        self.one_to_one = enabled;
        self
    }

    pub fn max_width(mut self, max_width: f32) -> Self {
        self.max_width = max_width;
        self
    }

    pub fn max_height(mut self, max_height: Option<f32>) -> Self {
        self.max_height = max_height;
        self
    }

    pub fn natural_size(mut self, natural_size: Option<(u32, u32)>) -> Self {
        self.natural_size = natural_size;
        self
    }

    pub fn thumbnail_fallback(mut self, is_fallback: bool) -> Self {
        self.is_thumbnail_fallback = is_fallback;
        self
    }

    pub fn border_radius(mut self, radius: impl Into<iced::border::Radius>) -> Self {
        self.border_radius = radius.into();
        self
    }

    pub fn on_press(mut self, message: Message) -> Self
    where
        Message: Clone + 'a,
    {
        self.on_press = Some(Box::new(move || message.clone()));
        self
    }

    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self
    where
        Message: Clone + 'a,
    {
        self.on_press = message.map(|msg| -> ClickCallback<'a, Message> {
            Box::new(move || msg.clone())
        });
        self
    }

    pub fn on_press_with(mut self, callback: impl Fn() -> Message + 'a) -> Self {
        self.on_press = Some(Box::new(callback));
        self
    }
}

impl<Message> iced::advanced::widget::Meta for AspectFittedImage<'_, Message> {}

impl<Message, Theme, Renderer> iced::advanced::Widget<Message, Theme, Renderer>
    for AspectFittedImage<'_, Message>
where
    Renderer: iced::advanced::image::Renderer<Handle = iced::widget::image::Handle>,
{
    fn size(&self) -> iced::Size<Length> {
        iced::Size {
            width: Length::Fit,
            height: Length::Fit,
        }
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let tex_size = renderer.measure_image(&self.handle);
        let effective_nat = self.natural_size.or_else(|| {
            if !self.is_thumbnail_fallback
                && let Some((ref cache, ref key, _, _)) = self.media_source
            {
                cache.resolve_full_dimensions(key.clone())
            } else {
                None
            }
        });
        let (intrinsic_w, intrinsic_h) = resolve_effective_intrinsic_size(
            tex_size,
            effective_nat,
            self.is_thumbnail_fallback,
        );
        let fitted = if self.one_to_one {
            iced::Size::new(
                (intrinsic_w.max(1)) as f32,
                (intrinsic_h.max(1)) as f32,
            )
        } else {
            let eff_max_w = if limits.infinite.width {
                self.max_width
            } else {
                self.max_width.min(limits.max.width)
            }
            .max(1.0);
            let eff_max_h = match (self.max_height, limits.infinite.height) {
                (Some(mh), true) => Some(mh.max(1.0)),
                (Some(mh), false) => Some(mh.min(limits.max.height).max(1.0)),
                (None, true) => None,
                (None, false) => Some(limits.max.height.max(1.0)),
            };
            compute_aspect_fitted_size(intrinsic_w, intrinsic_h, eff_max_w, eff_max_h)
        };
        tree.size = limits.resolve(
            Length::Fixed(fitted.width),
            Length::Fixed(fitted.height),
            fitted,
        );
    }

    fn update(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        _renderer: &Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        _viewport: &iced::Rectangle,
    ) {
        if shell.is_event_captured() {
            return;
        }
        if matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
                | iced::Event::Touch(iced::touch::Event::FingerPressed { .. })
        ) && let Some(ref on_press) = self.on_press
            && cursor.is_over(layout.bounds())
        {
            shell.publish(on_press());
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        _viewport: &iced::Rectangle,
        _renderer: &Renderer,
    ) -> iced::advanced::mouse::Interaction {
        if self.on_press.is_some() && cursor.is_over(layout.bounds()) {
            iced::advanced::mouse::Interaction::Pointer
        } else {
            iced::advanced::mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        _tree: &iced::advanced::widget::Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        _cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        if !self.is_thumbnail_fallback
            && let Some((ref cache, ref key, scaling_mode, raw_sf)) = self.media_source
        {
            match scaling_mode {
                ImageScalingMode::DirectGpu => {
                    let direct = cache.resolve_direct_gpu_handle(key.clone());
                    let chosen = if handle_pixel_dimensions(&direct).is_some() {
                        &direct
                    } else {
                        &self.handle
                    };
                    iced::widget::image::draw(
                        renderer,
                        layout,
                        chosen,
                        None,
                        self.border_radius,
                        iced::ContentFit::Fill,
                        iced::widget::image::FilterMethod::Linear,
                        iced::Rotation::default(),
                        1.0,
                        1.0,
                    );
                    return;
                }
                ImageScalingMode::TiledCpu => {
                    let bounds = layout.bounds();
                    if let Some(clip_bounds) = bounds.intersection(viewport) {
                        let bw = bounds.width.max(1.0);
                        let bh = bounds.height.max(1.0);
                        let eff_sf = if raw_sf.is_finite() && raw_sf > 0.0 {
                            raw_sf.clamp(0.25, 8.0)
                        } else {
                            1.0
                        };
                        let (phys_w, phys_h) = if self.one_to_one {
                            cache.resolve_full_dimensions(key.clone()).unwrap_or((
                                (bw * eff_sf).round().max(1.0) as u32,
                                (bh * eff_sf).round().max(1.0) as u32,
                            ))
                        } else {
                            (
                                (bw * eff_sf).round().max(1.0) as u32,
                                (bh * eff_sf).round().max(1.0) as u32,
                            )
                        };
                        if let Some(tiled) = cache.resolve_tiled_cpu(key.clone(), phys_w, phys_h) {
                            let sx = (tiled.physical_width.max(1) as f32) / bw;
                            let sy = (tiled.physical_height.max(1) as f32) / bh;
                            let single_tile_radius = if tiled.tiles.len() == 1 {
                                self.border_radius
                            } else {
                                iced::border::Radius::default()
                            };
                            for tile in &tiled.tiles {
                                let tile_bounds = iced::Rectangle {
                                    x: bounds.x + (tile.x as f32) / sx,
                                    y: bounds.y + (tile.y as f32) / sy,
                                    width: (tile.width as f32) / sx,
                                    height: (tile.height as f32) / sy,
                                };
                                if !tile_bounds.intersects(&clip_bounds) {
                                    continue;
                                }
                                renderer.draw_image(
                                    iced::advanced::image::Image {
                                        handle: tile.handle.clone(),
                                        border_radius: single_tile_radius,
                                        filter_method: iced::widget::image::FilterMethod::Nearest,
                                        rotation: iced::Radians(0.0),
                                        opacity: 1.0,
                                    },
                                    tile_bounds,
                                    clip_bounds,
                                );
                            }
                            return;
                        }
                    } else {
                        return;
                    }
                }
            }
        }

        iced::widget::image::draw(
            renderer,
            layout,
            &self.handle,
            None,
            self.border_radius,
            iced::ContentFit::Fill,
            iced::widget::image::FilterMethod::Linear,
            iced::Rotation::default(),
            1.0,
            1.0,
        );
    }
}

/// Single decoded frame of a [`GifAnimation`].
#[derive(Clone, Debug)]
pub struct GifFrame {
    pub handle: iced::widget::image::Handle,
    pub delay: Duration,
}

/// Decoded animated GIF sequence with pre-capped RGBA frame handles.
#[derive(Clone)]
pub struct GifAnimation {
    pub frames: Vec<GifFrame>,
    pub total_duration: Duration,
}

impl std::fmt::Debug for GifAnimation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GifAnimation")
            .field("frame_count", &self.frames.len())
            .field("total_duration", &self.total_duration)
            .finish()
    }
}

impl GifAnimation {
    fn from_raw_frames(raw_frames: Vec<image::Frame>) -> Result<Self, String> {
        let mut frames = Vec::with_capacity(raw_frames.len());
        let mut total_duration = Duration::ZERO;

        for frame in raw_frames {
            let delay_ratio = frame.delay().numer_denom_ms();
            let delay_ms = if delay_ratio.1 == 0 || delay_ratio.0 == 0 {
                100
            } else {
                u64::from(delay_ratio.0) / u64::from(delay_ratio.1)
            };
            let delay = Duration::from_millis(delay_ms.max(20));
            total_duration += delay;

            let buffer = frame.into_buffer();
            let handle = rgba_image_handle_capped(buffer.width(), buffer.height(), buffer.into_raw());
            frames.push(GifFrame { handle, delay });
        }

        if frames.is_empty() {
            return Err("No frames found in GIF".to_string());
        }

        Ok(Self {
            frames,
            total_duration,
        })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let cursor = Cursor::new(bytes);
        let decoder = GifDecoder::new(cursor).map_err(|e| e.to_string())?;
        let raw_frames = decoder
            .into_frames()
            .collect_frames()
            .map_err(|e| e.to_string())?;
        Self::from_raw_frames(raw_frames)
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let reader = BufReader::new(file);
        let decoder = GifDecoder::new(reader).map_err(|e| e.to_string())?;
        let raw_frames = decoder
            .into_frames()
            .collect_frames()
            .map_err(|e| e.to_string())?;
        Self::from_raw_frames(raw_frames)
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn frame_at(&self, elapsed: Duration) -> &iced::widget::image::Handle {
        let Some(first) = self.frames.first() else {
            return fallback_transparent_handle_ref();
        };
        if self.frames.len() == 1 || self.total_duration.is_zero() {
            return &first.handle;
        }

        let rem_ms = (elapsed.as_millis() % self.total_duration.as_millis().max(1)) as u64;
        let mut accum_ms = 0;

        for frame in &self.frames {
            accum_ms += frame.delay.as_millis() as u64;
            if rem_ms < accum_ms {
                return &frame.handle;
            }
        }

        self.frames
            .last()
            .map(|f| &f.handle)
            .unwrap_or_else(|| fallback_transparent_handle_ref())
    }
}

/// Shared image handle, full-resolution static source + physical tile cache, animated GIF, and
/// ephemeral private-browsing byte cache.
#[derive(Clone)]
pub struct MediaCache {
    private_bytes: SharedPrivateBytes,
    handles: Arc<RwLock<HashMap<MediaKey, iced::widget::image::Handle>>>,
    full_images: Arc<RwLock<HashMap<MediaKey, Arc<image::RgbaImage>>>>,
    direct_gpu_handles: Arc<RwLock<HashMap<MediaKey, iced::widget::image::Handle>>>,
    tiled_renders: Arc<RwLock<HashMap<TiledRenderKey, Arc<TiledPhysicalImage>>>>,
    gifs: HashMap<MediaKey, GifAnimation>,
    private_gif_keys: HashSet<MediaKey>,
    animation_start: Instant,
}

impl std::fmt::Debug for MediaCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let priv_len = self
            .private_bytes
            .read()
            .ok()
            .map(|g| g.len())
            .unwrap_or(0);
        let handle_len = self.handles.read().ok().map(|g| g.len()).unwrap_or(0);
        let full_len = self.full_images.read().ok().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("MediaCache")
            .field("private_bytes_len", &priv_len)
            .field("cached_handles_len", &handle_len)
            .field("full_images_len", &full_len)
            .field("gifs_len", &self.gifs.len())
            .field("elapsed", &self.animation_start.elapsed())
            .finish()
    }
}

impl Default for MediaCache {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaCache {
    pub fn new() -> Self {
        Self {
            private_bytes: Arc::new(RwLock::new(HashMap::new())),
            handles: Arc::new(RwLock::new(HashMap::new())),
            full_images: Arc::new(RwLock::new(HashMap::new())),
            direct_gpu_handles: Arc::new(RwLock::new(HashMap::new())),
            tiled_renders: Arc::new(RwLock::new(HashMap::new())),
            gifs: HashMap::new(),
            private_gif_keys: HashSet::new(),
            animation_start: Instant::now(),
        }
    }

    pub fn with_shared_private_bytes(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            private_bytes,
            handles: Arc::new(RwLock::new(HashMap::new())),
            full_images: Arc::new(RwLock::new(HashMap::new())),
            direct_gpu_handles: Arc::new(RwLock::new(HashMap::new())),
            tiled_renders: Arc::new(RwLock::new(HashMap::new())),
            gifs: HashMap::new(),
            private_gif_keys: HashSet::new(),
            animation_start: Instant::now(),
        }
    }

    fn shallow_static_clone(&self) -> Self {
        Self {
            private_bytes: Arc::clone(&self.private_bytes),
            handles: Arc::clone(&self.handles),
            full_images: Arc::clone(&self.full_images),
            direct_gpu_handles: Arc::clone(&self.direct_gpu_handles),
            tiled_renders: Arc::clone(&self.tiled_renders),
            gifs: HashMap::new(),
            private_gif_keys: HashSet::new(),
            animation_start: self.animation_start,
        }
    }

    pub fn private_bytes(&self) -> &SharedPrivateBytes {
        &self.private_bytes
    }

    pub fn gifs(&self) -> &HashMap<MediaKey, GifAnimation> {
        &self.gifs
    }

    pub fn gifs_mut(&mut self) -> &mut HashMap<MediaKey, GifAnimation> {
        &mut self.gifs
    }

    pub fn animation_start(&self) -> Instant {
        self.animation_start
    }

    pub fn elapsed(&self) -> Duration {
        self.animation_start.elapsed()
    }

    /// Stores ephemeral in-memory media bytes for an [`MediaKey::Ephemeral`] key without touching
    /// disk, invalidating any stale cached handle or full-resolution buffers for that key.
    pub fn store_private_bytes(&self, key: &MediaKey, bytes: impl Into<Arc<Vec<u8>>>) {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return;
        };
        if let Ok(mut guard) = self.private_bytes.write() {
            guard.insert(ephemeral_key.to_string(), bytes.into());
        }
        self.evict_cached_key(key);
    }

    fn evict_cached_key(&self, key: &MediaKey) {
        if let Ok(mut h_guard) = self.handles.write() {
            h_guard.remove(key);
        }
        if let Ok(mut f_guard) = self.full_images.write() {
            f_guard.remove(key);
        }
        if let Ok(mut d_guard) = self.direct_gpu_handles.write() {
            d_guard.remove(key);
        }
        if let Ok(mut t_guard) = self.tiled_renders.write() {
            t_guard.retain(|(k, _, _), _| k != key);
        }
    }

    fn resolve_full_image_ref(&self, key: &MediaKey) -> Option<Arc<image::RgbaImage>> {
        if let Ok(guard) = self.full_images.read()
            && let Some(existing) = guard.get(key)
        {
            return Some(Arc::clone(existing));
        }

        let decoded = match key {
            MediaKey::Ephemeral(_) => self
                .get_private_bytes(key)
                .and_then(|bytes| image::load_from_memory(&bytes).ok()),
            MediaKey::Disk(path) => image::open(path).ok(),
        }?;
        let rgba = decoded.into_rgba8();
        if rgba.width() == 0 || rgba.height() == 0 {
            return None;
        }
        let shared = Arc::new(rgba);
        if let Ok(mut guard) = self.full_images.write() {
            if guard.len() >= MAX_CACHED_FULL_IMAGES {
                guard.clear();
            }
            guard.insert(key.clone(), Arc::clone(&shared));
        }
        Some(shared)
    }

    /// Resolves the true uncapped `(width, height)` of a static image in [`MediaCache`].
    pub fn resolve_full_dimensions(&self, key: impl Into<MediaKey>) -> Option<(u32, u32)> {
        let key = key.into();
        let img = self.resolve_full_image_ref(&key)?;
        (img.width() > 1 || img.height() > 1).then_some((img.width(), img.height()))
    }

    /// Resolves an uncapped full-resolution RGBA [`iced::widget::image::Handle`] for
    /// [`ImageScalingMode::DirectGpu`], falling back to a `1x1` transparent placeholder on failure.
    pub fn resolve_direct_gpu_handle(
        &self,
        key: impl Into<MediaKey>,
    ) -> iced::widget::image::Handle {
        let key = key.into();
        if let Ok(guard) = self.direct_gpu_handles.read()
            && let Some(existing) = guard.get(&key)
        {
            return existing.clone();
        }
        let Some(img) = self.resolve_full_image_ref(&key) else {
            return fallback_transparent_handle();
        };
        let handle =
            iced::widget::image::Handle::from_rgba(img.width(), img.height(), img.as_raw().clone());
        if let Ok(mut guard) = self.direct_gpu_handles.write() {
            if guard.len() >= MAX_CACHED_FULL_IMAGES {
                guard.clear();
            }
            guard.insert(key, handle.clone());
        }
        handle
    }

    /// Resamples the full-resolution static image for `key` in a single `CatmullRom` bicubic pass
    /// directly to `(target_physical_w, target_physical_h)` (skipping resampling when `1:1`) and
    /// slices the output into seamless synchronous sub-`512k` (`<= 2048`px wide) tiles.
    pub fn resolve_tiled_cpu(
        &self,
        key: impl Into<MediaKey>,
        target_physical_w: u32,
        target_physical_h: u32,
    ) -> Option<Arc<TiledPhysicalImage>> {
        let key = key.into();
        let phys_w = target_physical_w.max(1);
        let phys_h = target_physical_h.max(1);
        let cache_key = (key.clone(), phys_w, phys_h);
        if let Ok(guard) = self.tiled_renders.read()
            && let Some(existing) = guard.get(&cache_key)
        {
            return Some(Arc::clone(existing));
        }

        let src = self.resolve_full_image_ref(&key)?;
        let tiled = if src.width() == phys_w && src.height() == phys_h {
            slice_rgba_into_sync_tiles(&src)
        } else {
            let resampled = image::imageops::resize(
                &*src,
                phys_w,
                phys_h,
                image::imageops::FilterType::CatmullRom,
            );
            slice_rgba_into_sync_tiles(&resampled)
        };
        let shared = Arc::new(tiled);
        if let Ok(mut guard) = self.tiled_renders.write() {
            if guard.len() >= MAX_CACHED_TILED_RENDERS {
                guard.clear();
            }
            guard.insert(cache_key, Arc::clone(&shared));
        }
        Some(shared)
    }

    /// Returns `true` if `key` has any cached full-resolution pixels, [`TiledPhysicalImage`] tiles,
    /// or [`ImageScalingMode::DirectGpu`] handles in memory.
    pub fn has_cached_full_media(&self, key: &MediaKey) -> bool {
        let in_full = self
            .full_images
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(key));
        let in_direct = self
            .direct_gpu_handles
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(key));
        let in_tiled = self
            .tiled_renders
            .read()
            .ok()
            .is_some_and(|g| g.keys().any(|(k, _, _)| k == key));
        in_full || in_direct || in_tiled
    }

    pub fn get_private_bytes(&self, key: &MediaKey) -> Option<Arc<Vec<u8>>> {
        let ephemeral_key = key.as_ephemeral_key()?;
        self.private_bytes.read().ok()?.get(ephemeral_key).cloned()
    }

    pub fn has_private_bytes(&self, key: &MediaKey) -> bool {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return false;
        };
        self.private_bytes
            .read()
            .ok()
            .is_some_and(|guard| guard.contains_key(ephemeral_key))
    }

    /// Resolves a decoded, size-capped RGBA [`iced::widget::image::Handle`] for `key`, checking
    /// the handle cache first, then `private_bytes` for [`MediaKey::Ephemeral`] or disk for [`MediaKey::Disk`].
    pub fn resolve_handle_ref(&self, key: &MediaKey) -> iced::widget::image::Handle {
        if let Ok(guard) = self.handles.read()
            && let Some(existing) = guard.get(key)
        {
            return existing.clone();
        }

        let decoded = match key {
            MediaKey::Ephemeral(_) => self
                .get_private_bytes(key)
                .and_then(|bytes| load_image_handle_from_bytes(&bytes)),
            MediaKey::Disk(path) => try_load_image_handle_from_path(path),
        };

        let Some(handle) = decoded else {
            return fallback_transparent_handle();
        };

        if let Ok(mut guard) = self.handles.write() {
            if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                guard.clear();
            }
            guard.insert(key.clone(), handle.clone());
        }
        handle
    }

    pub fn resolve_handle(&self, key: impl Into<MediaKey>) -> iced::widget::image::Handle {
        let key = key.into();
        self.resolve_handle_ref(&key)
    }

    pub fn invalidate_handle(&self, key: impl Into<MediaKey>) {
        let key = key.into();
        self.evict_cached_key(&key);
    }

    pub fn get_gif(&self, key: impl Into<MediaKey>) -> Option<&GifAnimation> {
        let key = key.into();
        self.gifs.get(&key)
    }

    pub fn insert_gif(
        &mut self,
        key: impl Into<MediaKey>,
        animation: GifAnimation,
        is_private: bool,
    ) {
        let key = key.into();
        if is_private || key.is_ephemeral() {
            self.private_gif_keys.insert(key.clone());
        }
        self.gifs.insert(key, animation);
    }

    /// Decodes and caches a [`GifAnimation`] for `key` if not yet cached, returning a reference
    /// to the animation when available.
    pub fn ensure_gif(&mut self, key: impl Into<MediaKey>) -> Option<&GifAnimation> {
        let key = key.into();
        if !self.gifs.contains_key(&key) {
            let loaded = match &key {
                MediaKey::Ephemeral(_) => self
                    .get_private_bytes(&key)
                    .and_then(|bytes| GifAnimation::from_bytes(&bytes).ok())
                    .map(|anim| (anim, true)),
                MediaKey::Disk(path) => GifAnimation::load_from_file(path)
                    .ok()
                    .map(|anim| (anim, false)),
            };
            if let Some((anim, is_priv)) = loaded {
                if is_priv {
                    self.private_gif_keys.insert(key.clone());
                }
                self.gifs.insert(key.clone(), anim);
            }
        }
        self.gifs.get(&key)
    }

    pub fn gif_frame_handle(&self, key: impl Into<MediaKey>) -> Option<iced::widget::image::Handle> {
        let key = key.into();
        self.gifs
            .get(&key)
            .map(|anim| anim.frame_at(self.elapsed()).clone())
    }

    /// Purges all ephemeral private media bytes, their decoded RGBA handles, full-resolution
    /// source buffers, [`TiledPhysicalImage`] tiles, [`ImageScalingMode::DirectGpu`] handles, and
    /// any private GIF animations while preserving non-private cached media.
    pub fn clear_private(&mut self) {
        let mut purged_keys: HashSet<MediaKey> = std::mem::take(&mut self.private_gif_keys);
        if let Ok(mut guard) = self.private_bytes.write() {
            for (k, _) in guard.drain() {
                purged_keys.insert(MediaKey::Ephemeral(k));
            }
        }
        if let Ok(mut h_guard) = self.handles.write() {
            h_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
        }
        if let Ok(mut f_guard) = self.full_images.write() {
            f_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
        }
        if let Ok(mut d_guard) = self.direct_gpu_handles.write() {
            d_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
        }
        if let Ok(mut t_guard) = self.tiled_renders.write() {
            t_guard.retain(|(key, _, _), _| !key.is_ephemeral() && !purged_keys.contains(key));
        }
        self.gifs
            .retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
    }

    pub fn clear_all(&mut self) {
        if let Ok(mut guard) = self.private_bytes.write() {
            guard.clear();
        }
        if let Ok(mut h_guard) = self.handles.write() {
            h_guard.clear();
        }
        if let Ok(mut f_guard) = self.full_images.write() {
            f_guard.clear();
        }
        if let Ok(mut d_guard) = self.direct_gpu_handles.write() {
            d_guard.clear();
        }
        if let Ok(mut t_guard) = self.tiled_renders.write() {
            t_guard.clear();
        }
        self.gifs.clear();
        self.private_gif_keys.clear();
    }
}

/// Launcher for opening video, audio, or external media targets in the user's native OS player,
/// honoring sandboxed test isolation (`is_sandboxed == true`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalMediaPlayer {
    custom_command: Option<String>,
}

impl ExternalMediaPlayer {
    pub fn new() -> Self {
        Self {
            custom_command: None,
        }
    }

    pub fn with_command(command: impl Into<String>) -> Self {
        let trimmed = command.into().trim().to_string();
        Self {
            custom_command: (!trimmed.is_empty()).then_some(trimmed),
        }
    }

    pub fn play(&self, path_or_url: &str, is_sandboxed: bool) -> Result<(), String> {
        let target = path_or_url.trim();
        if target.is_empty() {
            return Err("Media path or URL must not be empty".to_string());
        }
        if is_sandboxed {
            return Ok(());
        }
        if let Some(ref custom) = self.custom_command {
            let mut parts = custom.split_whitespace();
            if let Some(program) = parts.next() {
                let extra_args: Vec<&str> = parts.collect();
                return Command::new(program)
                    .args(&extra_args)
                    .arg(target)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to launch media player '{program}': {e}"));
            }
        }
        open_native_media_player(target, false)
    }
}

/// Opens `path_or_url` in the platform's default external media player, returning `Ok(())`
/// without spawning any external process when `is_sandboxed` is `true`.
pub fn open_native_media_player(path_or_url: &str, is_sandboxed: bool) -> Result<(), String> {
    let target = path_or_url.trim();
    if target.is_empty() {
        return Err("Media path or URL must not be empty".to_string());
    }
    if is_sandboxed {
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", target])
            .spawn()
            .map_err(|e| format!("Failed to open media in native player: {e}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open media in native player: {e}"))?;
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if Command::new("xdg-open").arg(target).spawn().is_err()
            && Command::new("gio").args(["open", target]).spawn().is_err()
        {
            Command::new("mpv")
                .arg(target)
                .spawn()
                .map_err(|e| format!("Failed to open media in native player: {e}"))?;
        }
    }

    Ok(())
}

/// Kind of attachment rendered inside [`CardMedia`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CardMediaKind {
    #[default]
    StaticImage,
    AnimatedGif,
    Video {
        badge_label: String,
    },
}

/// Output of [`CardMedia::build`], pairing the interactive media widget with its `should_push_down`
/// flag, [`crate::universal_card::CardMediaSpec`], and resolved natural dimensions.
pub struct BuiltCardMedia<'a, Message> {
    pub element: iced::Element<'a, Message>,
    pub should_push_down: bool,
    pub spec: crate::universal_card::CardMediaSpec,
    pub resolved_dims: Option<(u32, u32)>,
}

#[derive(Default)]
struct MediaInteractiveState {
    modifiers: Option<iced::keyboard::Modifiers>,
}

struct MediaInteractiveArea<'a, Message> {
    child: iced::Element<'a, Message>,
    initial_modifiers: iced::keyboard::Modifiers,
    on_press: Option<Message>,
    on_shift_press: Option<Message>,
    on_secondary_press: Option<Message>,
}

impl<'a, Message> iced::advanced::widget::Meta for MediaInteractiveArea<'a, Message> {}

impl<'a, Message: Clone> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for MediaInteractiveArea<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<MediaInteractiveState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(MediaInteractiveState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn size(&self) -> iced::Size<Length> {
        self.child.size()
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        self.child.layout(&mut tree.children[0], renderer, limits);
        tree.size = tree.children[0].size;
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.child
            .operate(&mut tree.children[0], layout, viewport, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        if let iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)) = event {
            tree.state.downcast_mut::<MediaInteractiveState>().modifiers = Some(*mods);
        }
        self.child.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        match event {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
            | iced::Event::Touch(iced::touch::Event::FingerPressed { .. })
                if cursor.is_over(layout.bounds()) =>
            {
                let mods = tree
                    .state
                    .downcast_ref::<MediaInteractiveState>()
                    .modifiers
                    .unwrap_or(self.initial_modifiers);
                let msg = if mods.shift() {
                    self.on_shift_press.clone().or_else(|| self.on_press.clone())
                } else {
                    self.on_press.clone()
                };
                if let Some(m) = msg {
                    shell.publish(m);
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Right))
                if cursor.is_over(layout.bounds()) =>
            {
                if let Some(ref sec) = self.on_secondary_press {
                    shell.publish(sec.clone());
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        let has_cb = self.on_press.is_some()
            || self.on_shift_press.is_some()
            || self.on_secondary_press.is_some();
        if has_cb && cursor.is_over(layout.bounds()) {
            iced::advanced::mouse::Interaction::Pointer
        } else {
            self.child
                .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
        }
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        self.child.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.child.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
}

/// Batteries-included interactive media builder for [`crate::universal_card::UniversalCard`],
/// supporting pixel-exact thumbnails, click-to-expand inline [`AspectFittedImage`] (`Fit` and
/// `1:1` full-resolution zoom with media-scoped horizontal scrolling) and [`GifAnimation`]
/// playback, video badges, optional secondary-click external actions, wide-image vertical
/// push-down, and deterministic media widget IDs for viewport scroll stabilization.
#[derive(Debug, Clone)]
pub struct CardMedia<Message> {
    media_id: Option<iced::widget::Id>,
    zoom_button_id: Option<iced::widget::Id>,
    hscroll_id: Option<iced::widget::Id>,
    thumbnail_key: Option<MediaKey>,
    full_key: Option<MediaKey>,
    thumbnail_dims: Option<(u32, u32)>,
    natural_dims: Option<(u32, u32)>,
    kind: CardMediaKind,
    expansion_mode: MediaExpansionMode,
    max_thumbnail_box: f32,
    max_inner_width: f32,
    max_expanded_height: f32,
    col_gap: f32,
    font_scale: f32,
    extra_min_text_width: f32,
    image_scaling_mode: ImageScalingMode,
    scale_factor: f32,
    modifiers: iced::keyboard::Modifiers,
    on_toggle: Option<Message>,
    on_toggle_zoom: Option<Message>,
    on_secondary_press: Option<Message>,
}

impl<Message> Default for CardMedia<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> CardMedia<Message> {
    pub fn new() -> Self {
        Self {
            media_id: None,
            zoom_button_id: None,
            hscroll_id: None,
            thumbnail_key: None,
            full_key: None,
            thumbnail_dims: None,
            natural_dims: None,
            kind: CardMediaKind::StaticImage,
            expansion_mode: MediaExpansionMode::Thumbnail,
            max_thumbnail_box: 125.0,
            max_inner_width: 700.0,
            max_expanded_height: 560.0,
            col_gap: 12.0,
            font_scale: 1.0,
            extra_min_text_width: 0.0,
            image_scaling_mode: ImageScalingMode::TiledCpu,
            scale_factor: 1.0,
            modifiers: iced::keyboard::Modifiers::empty(),
            on_toggle: None,
            on_toggle_zoom: None,
            on_secondary_press: None,
        }
    }

    /// Creates a [`CardMedia`] pre-tagged with [`stream_media_id`], [`stream_media_zoom_id`], and
    /// [`stream_media_hscroll_id`] for automatic [`crate::virtual_stream::VirtualStreamController`]
    /// post-expand/collapse/zoom scroll stabilization.
    pub fn for_item(item_key: u64) -> Self {
        Self::new()
            .id(stream_media_id(item_key))
            .zoom_button_id(stream_media_zoom_id(item_key))
            .hscroll_id(stream_media_hscroll_id(item_key))
    }

    /// Creates a turnkey [`CardMedia`] wired to `stream`'s [`MediaExpansionMode`] (`Thumbnail`,
    /// `Fit`, `FullResolution`), [`crate::virtual_stream::VirtualStreamMessage::ToggleMedia`], and
    /// [`crate::virtual_stream::VirtualStreamMessage::ToggleMediaZoom`].
    pub fn for_stream_item<SubKey: Clone + Eq + std::hash::Hash>(
        stream: &bough_core::VirtualStream<SubKey>,
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        map_msg: impl Fn(crate::virtual_stream::VirtualStreamMessage<SubKey>) -> Message,
    ) -> Self {
        let mode = stream.media_expansion_mode(item_key, sub_key.as_ref());
        let toggle_msg = map_msg(crate::virtual_stream::VirtualStreamMessage::ToggleMedia {
            index,
            item_key,
            sub_key: sub_key.clone(),
        });
        let zoom_msg = map_msg(
            crate::virtual_stream::VirtualStreamMessage::ToggleMediaZoom {
                index,
                item_key,
                sub_key,
            },
        );
        Self::for_item(item_key)
            .expansion_mode(mode)
            .on_toggle(toggle_msg)
            .on_toggle_zoom(zoom_msg)
    }

    pub fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.media_id = Some(id.into());
        self
    }

    pub fn zoom_button_id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.zoom_button_id = Some(id.into());
        self
    }

    pub fn hscroll_id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.hscroll_id = Some(id.into());
        self
    }

    pub fn thumbnail(mut self, key: impl Into<MediaKey>) -> Self {
        self.thumbnail_key = Some(key.into());
        self
    }

    pub fn thumbnail_maybe(mut self, key: Option<MediaKey>) -> Self {
        self.thumbnail_key = key;
        self
    }

    pub fn full_media(mut self, key: impl Into<MediaKey>) -> Self {
        self.full_key = Some(key.into());
        self
    }

    pub fn full_media_maybe(mut self, key: Option<MediaKey>) -> Self {
        self.full_key = key;
        self
    }

    pub fn thumbnail_dims(mut self, dims: Option<(u32, u32)>) -> Self {
        self.thumbnail_dims = dims.filter(|&(w, h)| w > 0 && h > 0);
        self
    }

    pub fn natural_dims(mut self, dims: Option<(u32, u32)>) -> Self {
        self.natural_dims = dims.filter(|&(w, h)| w > 0 && h > 0);
        self
    }

    pub fn kind(mut self, kind: CardMediaKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn expanded(mut self, is_expanded: bool) -> Self {
        self.expansion_mode = if is_expanded {
            MediaExpansionMode::Fit
        } else {
            MediaExpansionMode::Thumbnail
        };
        self
    }

    pub fn expansion_mode(mut self, mode: MediaExpansionMode) -> Self {
        self.expansion_mode = mode;
        self
    }

    pub fn max_thumbnail_box(mut self, max_box: f32) -> Self {
        self.max_thumbnail_box = max_box.max(35.0);
        self
    }

    pub fn layout_bounds(mut self, max_inner_width: f32, max_expanded_height: f32) -> Self {
        self.max_inner_width = max_inner_width.max(120.0);
        self.max_expanded_height = max_expanded_height.max(200.0);
        self
    }

    pub fn col_gap(mut self, col_gap: f32) -> Self {
        self.col_gap = col_gap.max(0.0);
        self
    }

    pub fn font_scale(mut self, font_scale: f32) -> Self {
        self.font_scale = font_scale.clamp(0.5, 3.0);
        self
    }

    pub fn extra_min_text_width(mut self, extra_min_text_width: f32) -> Self {
        self.extra_min_text_width = extra_min_text_width.max(0.0);
        self
    }

    pub fn image_scaling_mode(mut self, mode: ImageScalingMode) -> Self {
        self.image_scaling_mode = mode;
        self
    }

    pub fn scale_factor(mut self, scale_factor: f32) -> Self {
        self.scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor.clamp(0.25, 8.0)
        } else {
            1.0
        };
        self
    }

    pub fn scaling(self, mode: ImageScalingMode, scale_factor: f32) -> Self {
        self.image_scaling_mode(mode).scale_factor(scale_factor)
    }

    pub fn modifiers(mut self, modifiers: iced::keyboard::Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    /// Applies `image_scaling_mode`, HiDPI `scale_factor`, and keyboard `modifiers` from
    /// [`crate::plugin::PluginViewContext`].
    pub fn view_context(self, ctx: &crate::plugin::PluginViewContext<'_>) -> Self {
        self.image_scaling_mode(ctx.image_scaling_mode)
            .scale_factor(ctx.scale_factor)
            .modifiers(ctx.modifiers)
    }

    pub fn on_toggle(mut self, msg: Message) -> Self {
        self.on_toggle = Some(msg);
        self
    }

    pub fn on_toggle_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_toggle = msg;
        self
    }

    pub fn on_toggle_zoom(mut self, msg: Message) -> Self {
        self.on_toggle_zoom = Some(msg);
        self
    }

    pub fn on_toggle_zoom_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_toggle_zoom = msg;
        self
    }

    pub fn on_secondary_press(mut self, msg: Message) -> Self {
        self.on_secondary_press = Some(msg);
        self
    }

    pub fn on_secondary_press_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_secondary_press = msg;
        self
    }

    fn resolve_natural_dims(&self, cache: &MediaCache) -> Option<(u32, u32)> {
        if let Some(dims) = self.natural_dims {
            return Some(dims);
        }
        if matches!(self.kind, CardMediaKind::AnimatedGif)
            && let Some(ref fk) = self.full_key
            && let Some(handle) = cache.gif_frame_handle(fk.clone())
            && let Some(dims) = handle_pixel_dimensions(&handle)
        {
            return Some(dims);
        }
        if let Some(ref fk) = self.full_key {
            if matches!(self.kind, CardMediaKind::StaticImage)
                && let Some(dims) = cache.resolve_full_dimensions(fk.clone())
            {
                return Some(dims);
            }
            let handle = cache.resolve_handle(fk.clone());
            if let Some(dims) = handle_pixel_dimensions(&handle) {
                return Some(dims);
            }
        }
        if let Some(ref tk) = self.thumbnail_key {
            let handle = cache.resolve_handle(tk.clone());
            if let Some(dims) = handle_pixel_dimensions(&handle) {
                return Some(dims);
            }
        }
        self.thumbnail_dims
    }

    /// Computes the declarative [`crate::universal_card::CardMediaSpec`] matching [`Self::build`]
    /// to the pixel so [`crate::universal_card::UniversalCardSpec`] and layout never drift.
    pub fn resolve_spec(&self, cache: &MediaCache) -> crate::universal_card::CardMediaSpec {
        use crate::universal_card::CardMediaSpec;
        let (tn_w, tn_h) = match self.thumbnail_dims {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        let resolved_nat = self.resolve_natural_dims(cache);
        let (orig_w, orig_h) = match resolved_nat {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };

        let is_static_full_ready = matches!(self.kind, CardMediaKind::StaticImage)
            && self
                .full_key
                .as_ref()
                .is_some_and(|fk| handle_pixel_dimensions(&cache.resolve_handle(fk.clone())).is_some());

        if matches!(self.kind, CardMediaKind::Video { .. }) {
            CardMediaSpec::Thumbnail {
                tn_w,
                tn_h,
                orig_w,
                orig_h,
                max_box: self.max_thumbnail_box,
                extra_height: 24.0,
            }
        } else if is_static_full_ready && self.expansion_mode.is_full_resolution() {
            let (ow, oh) = resolved_nat.unwrap_or((125, 125));
            CardMediaSpec::FullResImage {
                orig_w: ow,
                orig_h: oh,
                scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
            }
        } else if self.expansion_mode.is_expanded() {
            let (ow, oh) = resolved_nat.unwrap_or((125, 125));
            CardMediaSpec::ExpandedImage {
                orig_w: ow,
                orig_h: oh,
                max_expanded_height: self.max_expanded_height,
            }
        } else {
            CardMediaSpec::Thumbnail {
                tn_w,
                tn_h,
                orig_w,
                orig_h,
                max_box: self.max_thumbnail_box,
                extra_height: 0.0,
            }
        }
    }

    /// Builds the interactive media element and returns [`BuiltCardMedia`] ready to attach via
    /// [`crate::universal_card::UniversalCard::card_media`].
    pub fn build<'a>(
        self,
        cache: &MediaCache,
        palette: &crate::theme::AppPalette,
    ) -> BuiltCardMedia<'a, Message>
    where
        Message: Clone + 'a,
    {
        use iced::Widget as _;
        use iced::widget::{button, column, container, image, scrollable, text};

        let p = *palette;
        let spec = self.resolve_spec(cache);
        let resolved_dims = self.resolve_natural_dims(cache);
        let (tn_w, tn_h) = match self.thumbnail_dims {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        let (orig_w, orig_h) = match resolved_dims {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        let (thumb_px_w, thumb_px_h) =
            compute_thumbnail_pixel_dims(tn_w, tn_h, orig_w, orig_h, self.max_thumbnail_box);

        let initial_mods = self.modifiers;
        let wrap_interactive = |content: iced::Element<'a, Message>,
                                toggle_msg: Option<Message>,
                                shift_msg: Option<Message>,
                                sec_msg: Option<Message>|
         -> iced::Element<'a, Message> {
            if toggle_msg.is_none() && shift_msg.is_none() && sec_msg.is_none() {
                return content;
            }
            MediaInteractiveArea {
                child: content,
                initial_modifiers: initial_mods,
                on_press: toggle_msg,
                on_shift_press: shift_msg,
                on_secondary_press: sec_msg,
            }
            .boxed()
        };

        let is_video = matches!(self.kind, CardMediaKind::Video { .. });
        let is_expanded = self.expansion_mode.is_expanded();
        let (ow, oh) = resolved_dims.unwrap_or((125, 125));
        let avail_w = self.max_inner_width.max(120.0);
        let avail_h = self.max_expanded_height.max(200.0);
        let mut is_full_res_active = false;

        let media_inner: iced::Element<'a, Message> = match &self.kind {
            CardMediaKind::Video { badge_label } => {
                let thumb_el: iced::Element<'a, Message> = if let Some(ref tk) = self.thumbnail_key {
                    let handle = cache.resolve_handle(tk.clone());
                    image(handle)
                        .width(Length::Fixed(thumb_px_w))
                        .height(Length::Fixed(thumb_px_h))
                        .content_fit(iced::ContentFit::Contain)
                        .boxed()
                } else {
                    container(text("▶ Video").size(12).color(p.text_muted))
                        .width(Length::Fixed(thumb_px_w))
                        .height(Length::Fixed(thumb_px_h))
                        .center_x(Length::Fixed(thumb_px_w))
                        .center_y(Length::Fixed(thumb_px_h))
                        .boxed()
                };
                let interactive = wrap_interactive(
                    thumb_el,
                    self.on_toggle.clone(),
                    None,
                    self.on_secondary_press.clone(),
                );
                let lbl = if badge_label.is_empty() {
                    "▶ VIDEO".to_string()
                } else {
                    badge_label.clone()
                };
                let tag = container(text(lbl).size(11).color(p.text_primary))
                    .padding([2, 6])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                column![interactive, tag].spacing(4).boxed()
            }
            CardMediaKind::AnimatedGif | CardMediaKind::StaticImage if is_expanded => {
                let (handle, is_thumb_fallback) = if matches!(self.kind, CardMediaKind::AnimatedGif)
                    && let Some(ref fk) = self.full_key
                    && let Some(gif_h) = cache.gif_frame_handle(fk.clone())
                {
                    (gif_h, false)
                } else if let Some(ref fk) = self.full_key {
                    let full_h = cache.resolve_handle(fk.clone());
                    if handle_pixel_dimensions(&full_h).is_some() {
                        (full_h, false)
                    } else if let Some(ref tk) = self.thumbnail_key {
                        (cache.resolve_handle(tk.clone()), true)
                    } else {
                        (fallback_transparent_handle(), true)
                    }
                } else if let Some(ref tk) = self.thumbnail_key {
                    (cache.resolve_handle(tk.clone()), true)
                } else {
                    (fallback_transparent_handle(), true)
                };

                let is_static_full_ready =
                    matches!(self.kind, CardMediaKind::StaticImage) && !is_thumb_fallback;
                let is_oversized =
                    is_static_full_ready && is_expanded_image_oversized(ow, oh, avail_w, avail_h);
                let is_full_res = is_static_full_ready && self.expansion_mode.is_full_resolution();
                is_full_res_active = is_full_res;

                let mut img_widget = if is_full_res {
                    AspectFittedImage::new(handle, (ow.max(1)) as f32, None)
                        .one_to_one(true)
                        .natural_size(resolved_dims)
                        .thumbnail_fallback(false)
                } else {
                    AspectFittedImage::new(handle, avail_w, Some(avail_h))
                        .natural_size(resolved_dims)
                        .thumbnail_fallback(is_thumb_fallback)
                };
                if is_static_full_ready && let Some(ref fk) = self.full_key {
                    img_widget = img_widget.media_source(
                        cache,
                        fk.clone(),
                        self.image_scaling_mode,
                        self.scale_factor,
                    );
                }

                let shift_zoom = (is_oversized || is_full_res)
                    .then(|| self.on_toggle_zoom.clone())
                    .flatten();
                let interactive_img = wrap_interactive(
                    img_widget.boxed(),
                    self.on_toggle,
                    shift_zoom,
                    self.on_secondary_press,
                );

                let base_media: iced::Element<'a, Message> =
                    if is_full_res && (ow as f32) > avail_w + 0.5 {
                        let mut hscroll = scrollable(interactive_img)
                            .direction(iced::widget::scrollable::Direction::Horizontal(
                                iced::widget::scrollable::Scrollbar::new()
                                    .width(8.0)
                                    .scroller_width(8.0)
                                    .spacing(4.0),
                            ))
                            .width(Length::Fill)
                            .height(Length::Shrink);
                        if let Some(hid) = self.hscroll_id {
                            hscroll = hscroll.id(hid);
                        }
                        hscroll.boxed()
                    } else {
                        interactive_img
                    };

                if (is_oversized || is_full_res)
                    && let Some(zoom_msg) = self.on_toggle_zoom
                {
                    let zoom_label = if is_full_res { "[Fit]" } else { "[1:1]" };
                    let zoom_btn = button(
                        text(zoom_label)
                            .size(11)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding([3, 7])
                    .style(move |_theme, status| {
                        let hovered = matches!(status, iced::widget::button::Status::Hovered);
                        iced::widget::button::Style {
                            background: Some(
                                if hovered { p.accent } else { p.bg_surface }.into(),
                            ),
                            text_color: p.text_primary,
                            border: iced::Border {
                                color: if hovered { p.accent } else { p.border_color },
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .on_press(zoom_msg);

                    let mut tight_btn = container(zoom_btn);
                    if let Some(zid) = self.zoom_button_id {
                        tight_btn = tight_btn.id(zid);
                    }
                    let overlay = container(tight_btn)
                        .padding(6)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .align_x(iced::alignment::Horizontal::Right)
                        .align_y(iced::alignment::Vertical::Top)
                        .boxed();
                    iced::widget::Stack::with_children(vec![base_media, overlay]).boxed()
                } else {
                    base_media
                }
            }
            CardMediaKind::AnimatedGif | CardMediaKind::StaticImage => {
                let shift_zoom = matches!(self.kind, CardMediaKind::StaticImage)
                    .then(|| self.on_toggle_zoom.clone())
                    .flatten();
                if let Some(ref tk) = self.thumbnail_key {
                    let handle = cache.resolve_handle(tk.clone());
                    if handle_pixel_dimensions(&handle).is_some() {
                        let thumb_img = image(handle)
                            .width(Length::Fixed(thumb_px_w))
                            .height(Length::Fixed(thumb_px_h))
                            .content_fit(iced::ContentFit::Contain)
                            .boxed();
                        wrap_interactive(
                            thumb_img,
                            self.on_toggle,
                            shift_zoom,
                            self.on_secondary_press,
                        )
                    } else {
                        let loading = container(text("📷 Loading...").size(11).color(p.text_muted))
                            .width(Length::Fixed(thumb_px_w))
                            .height(Length::Fixed(thumb_px_h))
                            .center_x(Length::Fixed(thumb_px_w))
                            .center_y(Length::Fixed(thumb_px_h))
                            .boxed();
                        wrap_interactive(
                            loading,
                            self.on_toggle,
                            shift_zoom,
                            self.on_secondary_press,
                        )
                    }
                } else {
                    let loading = container(text("📷 Loading...").size(11).color(p.text_muted))
                        .width(Length::Fixed(thumb_px_w))
                        .height(Length::Fixed(thumb_px_h))
                        .center_x(Length::Fixed(thumb_px_w))
                        .center_y(Length::Fixed(thumb_px_h))
                        .boxed();
                    wrap_interactive(
                        loading,
                        self.on_toggle,
                        shift_zoom,
                        self.on_secondary_press,
                    )
                }
            }
        };

        let should_push_down = if is_full_res_active {
            if (ow as f32) > avail_w + 0.5 {
                true
            } else {
                should_push_down_expanded_media(
                    self.max_inner_width,
                    ow as f32,
                    self.col_gap,
                    self.font_scale,
                    self.extra_min_text_width,
                )
            }
        } else if is_expanded && !is_video {
            let (ew, _) = compute_fitted_expanded_image_dims(
                ow,
                oh,
                self.max_inner_width,
                self.max_expanded_height,
            );
            should_push_down_expanded_media(
                self.max_inner_width,
                ew,
                self.col_gap,
                self.font_scale,
                self.extra_min_text_width,
            )
        } else {
            false
        };

        let element = if let Some(id) = self.media_id {
            container(media_inner).id(id).boxed()
        } else {
            media_inner
        };

        BuiltCardMedia {
            element,
            should_push_down,
            spec,
            resolved_dims,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, ImageFormat, Rgba, RgbaImage};

    fn encode_test_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(width, height, Rgba(color));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .expect("encode test png");
        buf
    }

    fn encode_test_gif() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut buf);
            encoder.set_repeat(Repeat::Infinite).expect("set repeat");
            let f1 = Frame::from_parts(
                RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(80, 1),
            );
            let f2 = Frame::from_parts(
                RgbaImage::from_pixel(4, 4, Rgba([0, 255, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(120, 1),
            );
            encoder.encode_frames([f1, f2]).expect("encode gif frames");
        }
        buf
    }

    #[test]
    fn test_rgba_image_handle_capped_downsampling_and_edge_cases() {
        // Small buffer stays untouched
        let small = RgbaImage::from_pixel(64, 48, Rgba([10, 20, 30, 255]));
        let small_handle = rgba_image_handle_capped(64, 48, small.into_raw());
        assert_eq!(handle_pixel_dimensions(&small_handle), Some((64, 48)));

        // Full-HD 1920x1080 (2,073,600 px) is downsampled strictly below MAX_SYNC_RGBA_PIXELS
        let hd = RgbaImage::from_pixel(1920, 1080, Rgba([40, 50, 60, 255]));
        let hd_handle = rgba_image_handle_capped(1920, 1080, hd.into_raw());
        match hd_handle {
            iced::advanced::image::Handle::Rgba {
                width,
                height,
                pixels,
                ..
            } => {
                assert!(width * height <= MAX_SYNC_RGBA_PIXELS);
                assert!(pixels.len() < 2 * 1024 * 1024);
            }
            other => panic!("Expected Handle::Rgba, got {other:?}"),
        }

        // Degenerate zero-size or truncated RGBA inputs fall back cleanly without panicking
        let zero_handle = rgba_image_handle_capped(0, 100, Vec::new());
        assert_eq!(handle_pixel_dimensions(&zero_handle), None);
        let short_handle = rgba_image_handle_capped(10, 10, vec![0; 12]);
        assert_eq!(handle_pixel_dimensions(&short_handle), None);
    }

    #[test]
    fn test_compute_aspect_fitted_size_constraints() {
        // Landscape 1920x1080 constrained by width only (max_h: None)
        assert_eq!(
            compute_aspect_fitted_size(1920, 1080, 584.0, None),
            iced::Size::new(584.0, 329.0)
        );

        // Tall portrait 1080x1920 constrained by height (max_h: Some(600.0))
        assert_eq!(
            compute_aspect_fitted_size(1080, 1920, 900.0, Some(600.0)),
            iced::Size::new(338.0, 600.0)
        );

        // Small image (240x180) inside larger container is never upscaled past 1.0x
        assert_eq!(
            compute_aspect_fitted_size(240, 180, 800.0, Some(600.0)),
            iced::Size::new(240.0, 180.0)
        );

        // Effective intrinsic reconciliation preserves spoiler fallback dimensions
        assert_eq!(
            resolve_effective_intrinsic_size(Some(iced::Size::new(100, 100)), Some((600, 1800)), true),
            (100, 100)
        );
        assert_eq!(
            resolve_effective_intrinsic_size(Some(iced::Size::new(954, 536)), Some((1920, 1080)), false),
            (1920, 1080)
        );
    }

    #[test]
    fn test_gif_animation_decode_and_frame_timing() {
        let gif_bytes = encode_test_gif();
        let anim = GifAnimation::from_bytes(&gif_bytes).expect("decode gif");
        assert_eq!(anim.frame_count(), 2);
        assert!(anim.is_animated());
        assert_eq!(anim.total_duration, Duration::from_millis(200));

        let f0 = anim.frame_at(Duration::from_millis(0)).clone();
        let f0_mid = anim.frame_at(Duration::from_millis(79)).clone();
        let f1 = anim.frame_at(Duration::from_millis(80)).clone();
        let f1_late = anim.frame_at(Duration::from_millis(199)).clone();
        let f_looped = anim.frame_at(Duration::from_millis(205)).clone();

        assert_eq!(f0, f0_mid);
        assert_ne!(f0, f1);
        assert_eq!(f1, f1_late);
        assert_eq!(f0, f_looped);
    }

    #[test]
    fn test_media_cache_clear_private_and_sandboxed_external_player() {
        let mut cache = MediaCache::new();
        let priv_png_key = MediaKey::ephemeral("secret_img.png");
        let priv_gif_key = MediaKey::ephemeral("secret_anim.gif");
        let pub_dir = bough_core::TestSandbox::new("bough_iced_media_test");
        let pub_sub = pub_dir.join("__private__");
        std::fs::create_dir_all(&pub_sub).expect("create __private__ disk folder");
        let pub_png_path = pub_sub.join("public_img.png");
        std::fs::write(&pub_png_path, encode_test_png(32, 24, [12, 34, 56, 255]))
            .expect("write public png");

        cache.store_private_bytes(&priv_png_key, encode_test_png(48, 36, [200, 10, 10, 255]));
        cache.store_private_bytes(&priv_gif_key, encode_test_gif());

        let priv_handle = cache.resolve_handle(&priv_png_key);
        let pub_handle = cache.resolve_handle(pub_png_path.as_path());
        assert_eq!(handle_pixel_dimensions(&priv_handle), Some((48, 36)));
        assert_eq!(handle_pixel_dimensions(&pub_handle), Some((32, 24)));
        assert!(cache.ensure_gif(&priv_gif_key).is_some());
        assert!(cache.has_private_bytes(&priv_png_key));

        cache.clear_private();

        assert!(!cache.has_private_bytes(&priv_png_key));
        assert!(!cache.has_private_bytes(&priv_gif_key));
        assert!(cache.get_gif(&priv_gif_key).is_none());
        // Private handle was purged and is ephemeral -> returns 1x1 fallback
        assert_eq!(
            handle_pixel_dimensions(&cache.resolve_handle(&priv_png_key)),
            None
        );
        // Real disk path containing "__private__" remains intact
        assert_eq!(
            handle_pixel_dimensions(&cache.resolve_handle(pub_png_path.as_path())),
            Some((32, 24))
        );

        // Sandboxed ExternalMediaPlayer never spawns external OS processes
        let player = ExternalMediaPlayer::new();
        assert!(player.play("https://example.com/video.webm", true).is_ok());
        assert!(player.play("   ", true).is_err());
    }
}
