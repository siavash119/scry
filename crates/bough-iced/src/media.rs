//! Domain-neutral image decoding, `iced_wgpu`-safe synchronous RGBA handle capping,
//! zero-letterbox `AspectFittedImage` widget, animated GIF playback, private-aware `MediaCache`,
//! and sandbox-safe `ExternalMediaPlayer`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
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
type DirectGpuEntry = (
    iced::widget::image::Handle,
    Option<iced::advanced::image::Allocation>,
);
type PendingGpuAllocList = Vec<(MediaKey, MediaCacheEpoch, iced::widget::image::Handle)>;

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
        let probed_dims = if !self.is_thumbnail_fallback
            && let Some((ref cache, ref key, _, _)) = self.media_source
        {
            cache.resolve_full_dimensions(key.clone())
        } else {
            None
        };
        let tex_size = probed_dims
            .map(|(w, h)| iced::Size::new(w, h))
            .or_else(|| renderer.measure_image(&self.handle));
        let effective_nat = self.natural_size.or(probed_dims);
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
                    let resolved = if cache.is_progressive_async() {
                        cache
                            .peek_or_enqueue_direct_gpu(key.clone())
                            .or_else(|| cache.peek_cached_handle(key))
                    } else {
                        let direct = cache.resolve_direct_gpu_handle(key.clone());
                        handle_pixel_dimensions(&direct).map(|_| direct)
                    };
                    let chosen = resolved.as_ref().unwrap_or(&self.handle);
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
                        let maybe_tiled = if cache.is_progressive_async() {
                            cache.peek_or_enqueue_tiled_cpu(key.clone(), phys_w, phys_h)
                        } else {
                            cache.resolve_tiled_cpu(key.clone(), phys_w, phys_h)
                        };
                        if let Some(tiled) = maybe_tiled {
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
                        if cache.is_progressive_async()
                            && let Some(cached_h) = cache.peek_cached_handle(key)
                        {
                            iced::widget::image::draw(
                                renderer,
                                layout,
                                &cached_h,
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

#[derive(Clone)]
struct NotifySubscriptionData(Arc<tokio::sync::Notify>);

impl std::hash::Hash for NotifySubscriptionData {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

fn build_completion_stream(
    data: &NotifySubscriptionData,
) -> impl iced::futures::Stream<Item = ()> + use<> {
    let notify = Arc::clone(&data.0);
    iced::stream::channel(
        32,
        move |mut output: iced::futures::channel::mpsc::Sender<()>| async move {
            use iced::futures::SinkExt;
            loop {
                notify.notified().await;
                if output.send(()).await.is_err() {
                    break;
                }
            }
        },
    )
}

/// Monotonic generation token pairing `global_epoch` (incremented on `clear_private` and `clear_all`)
/// with per-key `key_epoch` (incremented on `evict_cached_key`, `store_private_bytes`, and `invalidate_handle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MediaCacheEpoch {
    pub global: u64,
    pub key: u64,
}

#[derive(Default)]
struct EpochTracker {
    global_epoch: u64,
    key_epochs: HashMap<MediaKey, u64>,
}

impl EpochTracker {
    fn snapshot(&self, key: &MediaKey) -> MediaCacheEpoch {
        MediaCacheEpoch {
            global: self.global_epoch,
            key: self.key_epochs.get(key).copied().unwrap_or(0),
        }
    }

    fn matches(&self, key: &MediaKey, expected: MediaCacheEpoch) -> bool {
        self.global_epoch == expected.global
            && self.key_epochs.get(key).copied().unwrap_or(0) == expected.key
    }

    fn bump_key(&mut self, key: &MediaKey) {
        let next = self
            .key_epochs
            .get(key)
            .copied()
            .unwrap_or(0)
            .wrapping_add(1);
        if self.key_epochs.len() >= MAX_CACHED_IMAGE_HANDLES * 2
            && !self.key_epochs.contains_key(key)
        {
            self.global_epoch = self.global_epoch.wrapping_add(1);
            self.key_epochs.clear();
        }
        self.key_epochs.insert(key.clone(), next);
    }

    fn bump_global(&mut self) {
        self.global_epoch = self.global_epoch.wrapping_add(1);
    }
}

const RESIZE_SETTLE_DEBOUNCE: Duration = Duration::from_millis(35);

struct PendingTiledJob {
    phys_w: u32,
    phys_h: u32,
    epoch: MediaCacheEpoch,
    ready_at: Instant,
}

enum WorkerJob {
    Tiled(MediaKey, PendingTiledJob),
    DirectGpu(MediaKey, MediaCacheEpoch),
}

#[derive(Default)]
struct WorkerQueue {
    tiled_order: VecDeque<MediaKey>,
    tiled_jobs: HashMap<MediaKey, PendingTiledJob>,
    direct_gpu_order: VecDeque<MediaKey>,
    direct_gpu_jobs: HashMap<MediaKey, MediaCacheEpoch>,
    active_tiled_keys: HashSet<MediaKey>,
    active_jobs: usize,
    shutdown: bool,
}

impl WorkerQueue {
    fn is_idle(&self) -> bool {
        self.tiled_jobs.is_empty() && self.direct_gpu_jobs.is_empty() && self.active_jobs == 0
    }

    fn enqueue_direct_gpu(&mut self, key: MediaKey, epoch: MediaCacheEpoch) {
        if self.direct_gpu_jobs.insert(key.clone(), epoch).is_none() {
            self.direct_gpu_order.push_back(key);
        }
    }

    fn enqueue_tiled(
        &mut self,
        key: MediaKey,
        phys_w: u32,
        phys_h: u32,
        epoch: MediaCacheEpoch,
        has_prior_tiled: bool,
    ) {
        let now = Instant::now();
        if let Some(existing) = self.tiled_jobs.get_mut(&key) {
            if existing.phys_w == phys_w
                && existing.phys_h == phys_h
                && existing.epoch == epoch
            {
                return;
            }
            existing.phys_w = phys_w;
            existing.phys_h = phys_h;
            existing.epoch = epoch;
            existing.ready_at = now + RESIZE_SETTLE_DEBOUNCE;
            return;
        }
        let was_resize = has_prior_tiled || self.active_tiled_keys.contains(&key);
        let ready_at = if was_resize {
            now + RESIZE_SETTLE_DEBOUNCE
        } else {
            now
        };
        self.tiled_jobs.insert(
            key.clone(),
            PendingTiledJob {
                phys_w,
                phys_h,
                epoch,
                ready_at,
            },
        );
        self.tiled_order.push_back(key);
    }

    fn remove_key(&mut self, key: &MediaKey) {
        self.tiled_jobs.remove(key);
        self.tiled_order.retain(|k| k != key);
        self.direct_gpu_jobs.remove(key);
        self.direct_gpu_order.retain(|k| k != key);
    }

    fn purge_private(&mut self, purged_keys: &HashSet<MediaKey>) {
        self.tiled_jobs
            .retain(|k, _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.tiled_order
            .retain(|k| !k.is_ephemeral() && !purged_keys.contains(k));
        self.direct_gpu_jobs
            .retain(|k, _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.direct_gpu_order
            .retain(|k| !k.is_ephemeral() && !purged_keys.contains(k));
    }

    fn clear_all(&mut self) {
        self.tiled_jobs.clear();
        self.tiled_order.clear();
        self.direct_gpu_jobs.clear();
        self.direct_gpu_order.clear();
    }

    fn pop_ready_job(&mut self, now: Instant) -> Option<WorkerJob> {
        while let Some(key) = self.direct_gpu_order.pop_front() {
            if let Some(epoch) = self.direct_gpu_jobs.remove(&key) {
                self.active_jobs = self.active_jobs.saturating_add(1);
                return Some(WorkerJob::DirectGpu(key, epoch));
            }
        }
        let len = self.tiled_order.len();
        for _ in 0..len {
            let key = self.tiled_order.pop_front()?;
            let Some(job) = self.tiled_jobs.remove(&key) else {
                continue;
            };
            if job.ready_at <= now {
                self.active_jobs = self.active_jobs.saturating_add(1);
                self.active_tiled_keys.insert(key.clone());
                return Some(WorkerJob::Tiled(key, job));
            }
            self.tiled_jobs.insert(key.clone(), job);
            self.tiled_order.push_back(key);
        }
        None
    }

    fn next_wait_duration(&self, now: Instant) -> Option<Duration> {
        if !self.direct_gpu_jobs.is_empty() {
            return Some(Duration::ZERO);
        }
        self.tiled_jobs
            .values()
            .map(|j| j.ready_at.saturating_duration_since(now))
            .min()
    }
}

struct MediaCacheShared {
    epochs: RwLock<EpochTracker>,
    private_bytes: SharedPrivateBytes,
    handles: RwLock<HashMap<MediaKey, iced::widget::image::Handle>>,
    full_dimensions: RwLock<HashMap<MediaKey, (u32, u32)>>,
    full_images: RwLock<HashMap<MediaKey, Arc<image::RgbaImage>>>,
    direct_gpu_handles: RwLock<HashMap<MediaKey, DirectGpuEntry>>,
    pending_gpu_allocations: Mutex<PendingGpuAllocList>,
    tiled_renders: RwLock<HashMap<TiledRenderKey, Arc<TiledPhysicalImage>>>,
    queue: Mutex<WorkerQueue>,
    condvar: Condvar,
    idle_condvar: Condvar,
    completion_notify: Arc<tokio::sync::Notify>,
}

impl MediaCacheShared {
    fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            epochs: RwLock::new(EpochTracker::default()),
            private_bytes,
            handles: RwLock::new(HashMap::new()),
            full_dimensions: RwLock::new(HashMap::new()),
            full_images: RwLock::new(HashMap::new()),
            direct_gpu_handles: RwLock::new(HashMap::new()),
            pending_gpu_allocations: Mutex::new(Vec::new()),
            tiled_renders: RwLock::new(HashMap::new()),
            queue: Mutex::new(WorkerQueue::default()),
            condvar: Condvar::new(),
            idle_condvar: Condvar::new(),
            completion_notify: Arc::new(tokio::sync::Notify::new()),
        }
    }

    fn has_private_bytes(&self, key: &MediaKey) -> bool {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return false;
        };
        self.private_bytes
            .read()
            .ok()
            .is_some_and(|guard| guard.contains_key(ephemeral_key))
    }

    fn is_epoch_valid_under_lock(
        &self,
        ep: &EpochTracker,
        key: &MediaKey,
        expected: MediaCacheEpoch,
    ) -> bool {
        ep.matches(key, expected) && (!key.is_ephemeral() || self.has_private_bytes(key))
    }

    fn evict_key_caches_under_epoch_write(&self, key: &MediaKey) {
        if let Ok(mut h_guard) = self.handles.write() {
            h_guard.remove(key);
        }
        if let Ok(mut dim_guard) = self.full_dimensions.write() {
            dim_guard.remove(key);
        }
        if let Ok(mut f_guard) = self.full_images.write() {
            f_guard.remove(key);
        }
        if let Ok(mut d_guard) = self.direct_gpu_handles.write() {
            d_guard.remove(key);
        }
        if let Ok(mut p_guard) = self.pending_gpu_allocations.lock() {
            p_guard.retain(|(k, _, _)| k != key);
        }
        if let Ok(mut t_guard) = self.tiled_renders.write() {
            t_guard.retain(|(k, _, _), _| k != key);
        }
        if let Ok(mut q) = self.queue.lock() {
            q.remove_key(key);
            if q.is_idle() {
                self.idle_condvar.notify_all();
            }
        }
    }

    fn decode_or_get_full_image(
        &self,
        key: &MediaKey,
        expected_epoch: MediaCacheEpoch,
    ) -> Option<Arc<image::RgbaImage>> {
        if let Ok(ep) = self.epochs.read() {
            if !self.is_epoch_valid_under_lock(&ep, key, expected_epoch) {
                return None;
            }
            if let Ok(guard) = self.full_images.read()
                && let Some(existing) = guard.get(key)
            {
                return Some(Arc::clone(existing));
            }
        } else {
            return None;
        }

        let decoded = match key {
            MediaKey::Ephemeral(ephem) => self
                .private_bytes
                .read()
                .ok()
                .and_then(|g| g.get(ephem).cloned())
                .and_then(|bytes| image::load_from_memory(&bytes).ok()),
            MediaKey::Disk(path) => image::open(path).ok(),
        }?;
        let rgba = decoded.into_rgba8();
        if rgba.width() == 0 || rgba.height() == 0 {
            return None;
        }
        let dims = (rgba.width(), rgba.height());
        let needs_capped = self
            .handles
            .read()
            .ok()
            .is_some_and(|g| !g.contains_key(key));
        let capped_opt = needs_capped
            .then(|| rgba_image_handle_capped(dims.0, dims.1, rgba.as_raw().clone()));
        let shared = Arc::new(rgba);

        let Ok(ep) = self.epochs.read() else {
            return None;
        };
        if !self.is_epoch_valid_under_lock(&ep, key, expected_epoch) {
            return None;
        }

        if let Ok(mut dim_guard) = self.full_dimensions.write() {
            if dim_guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                dim_guard.clear();
            }
            dim_guard.insert(key.clone(), dims);
        }
        if let Some(capped) = capped_opt
            && let Ok(mut h_guard) = self.handles.write()
        {
            if h_guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                h_guard.clear();
            }
            h_guard.insert(key.clone(), capped);
        }
        if let Ok(mut f_guard) = self.full_images.write() {
            if f_guard.len() >= MAX_CACHED_FULL_IMAGES {
                f_guard.clear();
            }
            f_guard.insert(key.clone(), Arc::clone(&shared));
        }
        Some(shared)
    }

    fn process_tiled_job(
        &self,
        key: MediaKey,
        phys_w: u32,
        phys_h: u32,
        expected_epoch: MediaCacheEpoch,
    ) {
        let cache_key = (key.clone(), phys_w, phys_h);
        if self
            .tiled_renders
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(&cache_key))
        {
            return;
        }
        let Some(src) = self.decode_or_get_full_image(&key, expected_epoch) else {
            return;
        };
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
        let inserted = if let Ok(ep) = self.epochs.read() {
            if self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
                if let Ok(mut guard) = self.tiled_renders.write() {
                    if guard.len() >= MAX_CACHED_TILED_RENDERS {
                        guard.clear();
                    }
                    guard.insert(cache_key, shared);
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        if inserted {
            self.completion_notify.notify_one();
        }
    }

    fn process_direct_gpu_job(&self, key: MediaKey, expected_epoch: MediaCacheEpoch) {
        if self
            .direct_gpu_handles
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(&key))
        {
            return;
        }
        let Some(src) = self.decode_or_get_full_image(&key, expected_epoch) else {
            return;
        };
        let handle =
            iced::widget::image::Handle::from_rgba(src.width(), src.height(), src.as_raw().clone());
        let queued = if let Ok(ep) = self.epochs.read() {
            if self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
                if let Ok(mut pending) = self.pending_gpu_allocations.lock() {
                    pending.retain(|(k, _, _)| k != &key);
                    pending.push((key, expected_epoch, handle));
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        if queued {
            self.completion_notify.notify_one();
        }
    }
}

struct MediaWorkerOwner {
    shared: Arc<MediaCacheShared>,
    join_handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl MediaWorkerOwner {
    fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            shared: Arc::new(MediaCacheShared::new(private_bytes)),
            join_handle: Mutex::new(None),
        }
    }

    fn ensure_spawned(&self) {
        let Ok(mut jh_guard) = self.join_handle.lock() else {
            return;
        };
        if jh_guard.is_some() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        if let Ok(handle) = std::thread::Builder::new()
            .name("bough-media-worker".to_string())
            .spawn(move || Self::worker_loop(shared))
        {
            *jh_guard = Some(handle);
        }
    }

    fn worker_loop(shared: Arc<MediaCacheShared>) {
        loop {
            let job_item = {
                let Ok(mut q) = shared.queue.lock() else {
                    return;
                };
                loop {
                    if q.shutdown {
                        return;
                    }
                    let now = Instant::now();
                    if let Some(ready) = q.pop_ready_job(now) {
                        break ready;
                    }
                    if let Some(wait_dur) = q.next_wait_duration(now) {
                        match shared.condvar.wait_timeout(q, wait_dur) {
                            Ok((next_q, _)) => q = next_q,
                            Err(_) => return,
                        }
                    } else {
                        shared.idle_condvar.notify_all();
                        match shared.condvar.wait(q) {
                            Ok(next_q) => q = next_q,
                            Err(_) => return,
                        }
                    }
                }
            };

            let tiled_key_to_clear = match job_item {
                WorkerJob::Tiled(key, job) => {
                    shared.process_tiled_job(key.clone(), job.phys_w, job.phys_h, job.epoch);
                    Some(key)
                }
                WorkerJob::DirectGpu(key, epoch) => {
                    shared.process_direct_gpu_job(key, epoch);
                    None
                }
            };

            if let Ok(mut q) = shared.queue.lock() {
                q.active_jobs = q.active_jobs.saturating_sub(1);
                if let Some(ref tk) = tiled_key_to_clear {
                    q.active_tiled_keys.remove(tk);
                }
                if q.is_idle() {
                    shared.idle_condvar.notify_all();
                }
            }
        }
    }
}

impl Drop for MediaWorkerOwner {
    fn drop(&mut self) {
        if let Ok(mut q) = self.shared.queue.lock() {
            q.shutdown = true;
            q.clear_all();
        }
        self.shared.condvar.notify_all();
        self.shared.idle_condvar.notify_all();
        if let Ok(mut jh_guard) = self.join_handle.lock()
            && let Some(jh) = jh_guard.take()
            && jh.thread().id() != std::thread::current().id()
        {
            let _ = jh.join();
        }
    }
}

/// Shared image handle, full-resolution static source + physical tile cache, animated GIF, and
/// ephemeral private-browsing byte cache.
#[derive(Clone)]
pub struct MediaCache {
    owner: Arc<MediaWorkerOwner>,
    progressive_async: Arc<AtomicBool>,
    gifs: HashMap<MediaKey, GifAnimation>,
    private_gif_keys: HashSet<MediaKey>,
    animation_start: Instant,
}

impl std::fmt::Debug for MediaCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = &self.owner.shared;
        let priv_len = s.private_bytes.read().ok().map(|g| g.len()).unwrap_or(0);
        let handle_len = s.handles.read().ok().map(|g| g.len()).unwrap_or(0);
        let full_len = s.full_images.read().ok().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("MediaCache")
            .field("private_bytes_len", &priv_len)
            .field("cached_handles_len", &handle_len)
            .field("full_images_len", &full_len)
            .field("progressive_async", &self.is_progressive_async())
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
        Self::with_shared_private_bytes(Arc::new(RwLock::new(HashMap::new())))
    }

    pub fn with_shared_private_bytes(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            owner: Arc::new(MediaWorkerOwner::new(private_bytes)),
            progressive_async: Arc::new(AtomicBool::new(false)),
            gifs: HashMap::new(),
            private_gif_keys: HashSet::new(),
            animation_start: Instant::now(),
        }
    }

    fn shallow_static_clone(&self) -> Self {
        Self {
            owner: Arc::clone(&self.owner),
            progressive_async: Arc::clone(&self.progressive_async),
            gifs: HashMap::new(),
            private_gif_keys: HashSet::new(),
            animation_start: self.animation_start,
        }
    }

    /// Returns `true` when non-blocking progressive background decoding and tile resampling are enabled.
    pub fn is_progressive_async(&self) -> bool {
        self.progressive_async.load(Ordering::Acquire)
    }

    /// Enables or disables progressive background decoding and tile resampling on this [`MediaCache`].
    pub fn set_progressive_async(&self, enabled: bool) {
        self.progressive_async.store(enabled, Ordering::Release);
    }

    /// Returns a shallow clone sharing all decoded caches with `progressive_async` forced to `false`
    /// for single-pass synchronous offscreen captures.
    pub fn without_progressive_async(&self) -> Self {
        let mut cloned = self.shallow_static_clone();
        cloned.progressive_async = Arc::new(AtomicBool::new(false));
        cloned
    }

    /// Event-driven zero-polling [`iced::Subscription`] that emits `()` whenever a background
    /// media decode or physical tile resample finishes.
    pub fn completion_subscription(&self) -> iced::Subscription<()> {
        iced::Subscription::run_with(
            NotifySubscriptionData(Arc::clone(&self.owner.shared.completion_notify)),
            build_completion_stream,
        )
    }

    /// Blocks up to `timeout` until all queued and active background media decode/resample jobs
    /// have completed, returning `true` if idle before `timeout` elapsed.
    pub fn wait_for_background_idle(&self, timeout: Duration) -> bool {
        let has_worker = self
            .owner
            .join_handle
            .lock()
            .ok()
            .is_some_and(|g| g.is_some());
        if !has_worker {
            return true;
        }
        let s = &self.owner.shared;
        let deadline = Instant::now() + timeout;
        let Ok(mut q) = s.queue.lock() else {
            return false;
        };
        while !q.is_idle() && !q.shutdown {
            let now = Instant::now();
            let Some(remaining) = deadline.checked_duration_since(now) else {
                return false;
            };
            match s.idle_condvar.wait_timeout(q, remaining) {
                Ok((next_q, timeout_res)) => {
                    q = next_q;
                    if timeout_res.timed_out() && !q.is_idle() {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
        true
    }

    /// Returns `true` if a [`TiledPhysicalImage`] at `(physical_w, physical_h)` is cached for `key`.
    pub fn has_cached_tiled_render(
        &self,
        key: &MediaKey,
        physical_w: u32,
        physical_h: u32,
    ) -> bool {
        let k = (key.clone(), physical_w.max(1), physical_h.max(1));
        self.owner
            .shared
            .tiled_renders
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(&k))
    }

    /// Returns the number of cached [`TiledPhysicalImage`] sizes currently stored for `key`.
    pub fn cached_tiled_render_count_for(&self, key: &MediaKey) -> usize {
        self.owner
            .shared
            .tiled_renders
            .read()
            .ok()
            .map(|g| g.keys().filter(|(k, _, _)| k == key).count())
            .unwrap_or(0)
    }

    /// Returns `true` if a ready [`ImageScalingMode::DirectGpu`] handle is cached for `key`.
    pub fn has_cached_direct_gpu_handle(&self, key: &MediaKey) -> bool {
        self.owner
            .shared
            .direct_gpu_handles
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(key))
    }

    /// Drains full-resolution RGBA handles decoded on the background worker awaiting GPU pre-allocation.
    pub fn drain_pending_gpu_allocations(
        &self,
    ) -> Vec<(MediaKey, MediaCacheEpoch, iced::widget::image::Handle)> {
        self.owner
            .shared
            .pending_gpu_allocations
            .lock()
            .ok()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    /// Commits a pre-allocated (or headless fallback) [`ImageScalingMode::DirectGpu`] handle if `epoch`
    /// is still current.
    pub fn commit_direct_gpu_allocation(
        &self,
        key: MediaKey,
        epoch: MediaCacheEpoch,
        handle: iced::widget::image::Handle,
        allocation: Option<iced::advanced::image::Allocation>,
    ) {
        let s = &self.owner.shared;
        if let Ok(ep) = s.epochs.read()
            && s.is_epoch_valid_under_lock(&ep, &key, epoch)
            && let Ok(mut guard) = s.direct_gpu_handles.write()
        {
            if guard.len() >= MAX_CACHED_FULL_IMAGES {
                guard.clear();
            }
            guard.insert(key, (handle, allocation));
        }
    }

    pub fn peek_or_enqueue_direct_gpu(
        &self,
        key: impl Into<MediaKey>,
    ) -> Option<iced::widget::image::Handle> {
        let key = key.into();
        if let Ok(guard) = self.owner.shared.direct_gpu_handles.read()
            && let Some((existing, _)) = guard.get(&key)
        {
            return Some(existing.clone());
        }
        let epoch = self.current_epoch_for(&key)?;
        if self
            .owner
            .shared
            .pending_gpu_allocations
            .lock()
            .ok()
            .is_some_and(|g| g.iter().any(|(k, ep, _)| k == &key && *ep == epoch))
        {
            return None;
        }
        self.owner.ensure_spawned();
        if let Ok(mut q) = self.owner.shared.queue.lock()
            && !q.shutdown
        {
            q.enqueue_direct_gpu(key, epoch);
            self.owner.shared.condvar.notify_one();
        }
        None
    }

    pub fn private_bytes(&self) -> &SharedPrivateBytes {
        &self.owner.shared.private_bytes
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

    fn peek_cached_handle(&self, key: &MediaKey) -> Option<iced::widget::image::Handle> {
        let guard = self.owner.shared.handles.read().ok()?;
        let existing = guard.get(key)?;
        handle_pixel_dimensions(existing).is_some().then(|| existing.clone())
    }

    pub fn peek_or_enqueue_tiled_cpu(
        &self,
        key: impl Into<MediaKey>,
        target_physical_w: u32,
        target_physical_h: u32,
    ) -> Option<Arc<TiledPhysicalImage>> {
        let key = key.into();
        let phys_w = target_physical_w.max(1);
        let phys_h = target_physical_h.max(1);
        let cache_key = (key.clone(), phys_w, phys_h);
        let has_prior_tiled = if let Ok(guard) = self.owner.shared.tiled_renders.read() {
            if let Some(existing) = guard.get(&cache_key) {
                return Some(Arc::clone(existing));
            }
            guard.keys().any(|(k, _, _)| k == &key)
        } else {
            false
        };

        let epoch = self.current_epoch_for(&key)?;
        self.owner.ensure_spawned();
        if let Ok(mut q) = self.owner.shared.queue.lock()
            && !q.shutdown
        {
            q.enqueue_tiled(key, phys_w, phys_h, epoch, has_prior_tiled);
            self.owner.shared.condvar.notify_one();
        }
        None
    }

    /// Stores ephemeral in-memory media bytes for an [`MediaKey::Ephemeral`] key without touching
    /// disk, invalidating any stale cached handle or full-resolution buffers for that key.
    pub fn store_private_bytes(&self, key: &MediaKey, bytes: impl Into<Arc<Vec<u8>>>) {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return;
        };
        let s = &self.owner.shared;
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_key(key);
            if let Ok(mut guard) = s.private_bytes.write() {
                guard.insert(ephemeral_key.to_string(), bytes.into());
            }
            s.evict_key_caches_under_epoch_write(key);
        }
    }

    fn evict_cached_key(&self, key: &MediaKey) {
        let s = &self.owner.shared;
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_key(key);
            s.evict_key_caches_under_epoch_write(key);
        }
    }

    fn cache_probed_dimensions(
        &self,
        key: &MediaKey,
        dims: (u32, u32),
        expected_epoch: MediaCacheEpoch,
    ) {
        if dims.0 == 0 || dims.1 == 0 {
            return;
        }
        let s = &self.owner.shared;
        if let Ok(ep) = s.epochs.read()
            && s.is_epoch_valid_under_lock(&ep, key, expected_epoch)
            && let Ok(mut guard) = s.full_dimensions.write()
        {
            if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                guard.clear();
            }
            guard.insert(key.clone(), dims);
        }
    }

    fn current_epoch_for(&self, key: &MediaKey) -> Option<MediaCacheEpoch> {
        let s = &self.owner.shared;
        let ep = s.epochs.read().ok()?;
        (!key.is_ephemeral() || s.has_private_bytes(key)).then(|| ep.snapshot(key))
    }

    fn probe_header_dimensions(&self, key: &MediaKey) -> Option<(u32, u32)> {
        let s = &self.owner.shared;
        if let Ok(guard) = s.full_dimensions.read()
            && let Some(&dims) = guard.get(key)
        {
            return (dims.0 > 1 || dims.1 > 1).then_some(dims);
        }
        let epoch = self.current_epoch_for(key)?;
        if let Ok(guard) = s.full_images.read()
            && let Some(img) = guard.get(key)
        {
            let dims = (img.width(), img.height());
            self.cache_probed_dimensions(key, dims, epoch);
            return (dims.0 > 1 || dims.1 > 1).then_some(dims);
        }

        let probed = match key {
            MediaKey::Disk(path) => {
                if let Ok(dims) = image::image_dimensions(path) {
                    Some(dims)
                } else if let Ok(file) = File::open(path) {
                    let reader = BufReader::new(file);
                    if let Some(dims) = image::ImageReader::new(reader)
                        .with_guessed_format()
                        .ok()
                        .and_then(|r| r.into_dimensions().ok())
                    {
                        Some(dims)
                    } else {
                        s.decode_or_get_full_image(key, epoch)
                            .map(|img| (img.width(), img.height()))
                    }
                } else {
                    None
                }
            }
            MediaKey::Ephemeral(_) => {
                let bytes = self.get_private_bytes(key)?;
                if let Some(dims) = image::ImageReader::new(Cursor::new(bytes.as_slice()))
                    .with_guessed_format()
                    .ok()
                    .and_then(|r| r.into_dimensions().ok())
                {
                    Some(dims)
                } else {
                    s.decode_or_get_full_image(key, epoch)
                        .map(|img| (img.width(), img.height()))
                }
            }
        }?;

        self.cache_probed_dimensions(key, probed, epoch);
        (probed.0 > 1 || probed.1 > 1).then_some(probed)
    }

    fn resolve_full_image_ref(&self, key: &MediaKey) -> Option<Arc<image::RgbaImage>> {
        let epoch = self.current_epoch_for(key)?;
        self.owner.shared.decode_or_get_full_image(key, epoch)
    }

    /// Resolves the true uncapped `(width, height)` of a static image in [`MediaCache`] via
    /// lightweight header probing (without decoding multi-megapixel RGBA buffers).
    pub fn resolve_full_dimensions(&self, key: impl Into<MediaKey>) -> Option<(u32, u32)> {
        let key = key.into();
        self.probe_header_dimensions(&key)
    }

    /// Returns `true` if `key` refers to an available image with valid `(width, height)` dimensions
    /// in [`MediaCache`] or on disk without decoding full RGBA pixel buffers.
    pub fn is_media_available(&self, key: impl Into<MediaKey>) -> bool {
        let key = key.into();
        if self.peek_cached_handle(&key).is_some() {
            return true;
        }
        self.probe_header_dimensions(&key).is_some()
    }

    /// Resolves an uncapped full-resolution RGBA [`iced::widget::image::Handle`] for
    /// [`ImageScalingMode::DirectGpu`], falling back to a `1x1` transparent placeholder on failure.
    pub fn resolve_direct_gpu_handle(
        &self,
        key: impl Into<MediaKey>,
    ) -> iced::widget::image::Handle {
        let key = key.into();
        if let Ok(guard) = self.owner.shared.direct_gpu_handles.read()
            && let Some((existing, _)) = guard.get(&key)
        {
            return existing.clone();
        }
        let Some(epoch) = self.current_epoch_for(&key) else {
            return fallback_transparent_handle();
        };
        let Some(img) = self.owner.shared.decode_or_get_full_image(&key, epoch) else {
            return fallback_transparent_handle();
        };
        let handle =
            iced::widget::image::Handle::from_rgba(img.width(), img.height(), img.as_raw().clone());
        let s = &self.owner.shared;
        if let Ok(ep) = s.epochs.read()
            && s.is_epoch_valid_under_lock(&ep, &key, epoch)
            && let Ok(mut guard) = s.direct_gpu_handles.write()
        {
            if guard.len() >= MAX_CACHED_FULL_IMAGES {
                guard.clear();
            }
            guard.insert(key, (handle.clone(), None));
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
        if let Ok(guard) = self.owner.shared.tiled_renders.read()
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
        if let Ok(mut guard) = self.owner.shared.tiled_renders.write() {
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
        let s = &self.owner.shared;
        let in_full = s
            .full_images
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(key));
        let in_direct = s
            .direct_gpu_handles
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(key));
        let in_tiled = s
            .tiled_renders
            .read()
            .ok()
            .is_some_and(|g| g.keys().any(|(k, _, _)| k == key));
        in_full || in_direct || in_tiled
    }

    pub fn get_private_bytes(&self, key: &MediaKey) -> Option<Arc<Vec<u8>>> {
        let ephemeral_key = key.as_ephemeral_key()?;
        self.owner
            .shared
            .private_bytes
            .read()
            .ok()?
            .get(ephemeral_key)
            .cloned()
    }

    pub fn has_private_bytes(&self, key: &MediaKey) -> bool {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return false;
        };
        self.owner
            .shared
            .private_bytes
            .read()
            .ok()
            .is_some_and(|guard| guard.contains_key(ephemeral_key))
    }

    /// Resolves a decoded, size-capped RGBA [`iced::widget::image::Handle`] for `key`, checking
    /// the handle cache first, then `private_bytes` for [`MediaKey::Ephemeral`] or disk for [`MediaKey::Disk`].
    pub fn resolve_handle_ref(&self, key: &MediaKey) -> iced::widget::image::Handle {
        if let Ok(guard) = self.owner.shared.handles.read()
            && let Some(existing) = guard.get(key)
        {
            return existing.clone();
        }
        let Some(epoch) = self.current_epoch_for(key) else {
            return fallback_transparent_handle();
        };

        let decoded = match key {
            MediaKey::Ephemeral(_) => self
                .get_private_bytes(key)
                .and_then(|bytes| load_image_handle_from_bytes(&bytes)),
            MediaKey::Disk(path) => try_load_image_handle_from_path(path),
        };

        let Some(handle) = decoded else {
            return fallback_transparent_handle();
        };

        let s = &self.owner.shared;
        if let Ok(ep) = s.epochs.read()
            && s.is_epoch_valid_under_lock(&ep, key, epoch)
            && let Ok(mut guard) = s.handles.write()
        {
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
        let s = &self.owner.shared;
        let mut purged_keys: HashSet<MediaKey> = std::mem::take(&mut self.private_gif_keys);
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_global();
            if let Ok(mut guard) = s.private_bytes.write() {
                for (k, _) in guard.drain() {
                    purged_keys.insert(MediaKey::Ephemeral(k));
                }
            }
            ep.key_epochs
                .retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            if let Ok(mut h_guard) = s.handles.write() {
                h_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut dim_guard) = s.full_dimensions.write() {
                dim_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut f_guard) = s.full_images.write() {
                f_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut d_guard) = s.direct_gpu_handles.write() {
                d_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut p_guard) = s.pending_gpu_allocations.lock() {
                p_guard.retain(|(key, _, _)| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut t_guard) = s.tiled_renders.write() {
                t_guard.retain(|(key, _, _), _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut q) = s.queue.lock() {
                q.purge_private(&purged_keys);
                if q.is_idle() {
                    s.idle_condvar.notify_all();
                }
            }
        }
        self.gifs
            .retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
    }

    pub fn clear_all(&mut self) {
        let s = &self.owner.shared;
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_global();
            ep.key_epochs.clear();
            if let Ok(mut guard) = s.private_bytes.write() {
                guard.clear();
            }
            if let Ok(mut h_guard) = s.handles.write() {
                h_guard.clear();
            }
            if let Ok(mut dim_guard) = s.full_dimensions.write() {
                dim_guard.clear();
            }
            if let Ok(mut f_guard) = s.full_images.write() {
                f_guard.clear();
            }
            if let Ok(mut d_guard) = s.direct_gpu_handles.write() {
                d_guard.clear();
            }
            if let Ok(mut p_guard) = s.pending_gpu_allocations.lock() {
                p_guard.clear();
            }
            if let Ok(mut t_guard) = s.tiled_renders.write() {
                t_guard.clear();
            }
            if let Ok(mut q) = s.queue.lock() {
                q.clear_all();
                if q.is_idle() {
                    s.idle_condvar.notify_all();
                }
            }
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
        if let Some(ref fk) = self.full_key
            && let Some(dims) = cache.resolve_full_dimensions(fk.clone())
        {
            return Some(dims);
        }
        if let Some(ref tk) = self.thumbnail_key
            && let Some(dims) = cache.resolve_full_dimensions(tk.clone())
        {
            return Some(dims);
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
                .is_some_and(|fk| cache.is_media_available(fk.clone()));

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
                } else if matches!(self.kind, CardMediaKind::StaticImage)
                    && cache.is_progressive_async()
                    && let Some(ref fk) = self.full_key
                {
                    if let Some(full_h) = cache.peek_cached_handle(fk) {
                        (full_h, false)
                    } else if cache.is_media_available(fk.clone()) {
                        let preview_h = if let Some(ref tk) = self.thumbnail_key {
                            if let Some(th) = cache.peek_cached_handle(tk) {
                                th
                            } else if tk != fk
                                && cache
                                    .resolve_full_dimensions(tk.clone())
                                    .is_some_and(|(w, h)| {
                                        u64::from(w).saturating_mul(u64::from(h))
                                            <= u64::from(MAX_SYNC_RGBA_PIXELS)
                                    })
                            {
                                cache.resolve_handle(tk.clone())
                            } else {
                                fallback_transparent_handle()
                            }
                        } else {
                            fallback_transparent_handle()
                        };
                        (preview_h, false)
                    } else if let Some(ref tk) = self.thumbnail_key {
                        (cache.resolve_handle(tk.clone()), true)
                    } else {
                        (fallback_transparent_handle(), true)
                    }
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

    #[test]
    fn test_header_only_dimension_probing_does_not_populate_full_images() {
        let mut cache = MediaCache::new();
        let sandbox = bough_core::TestSandbox::new("bough_iced_header_probe_test");
        let disk_png_path = sandbox.join("large_disk.png");
        std::fs::write(&disk_png_path, encode_test_png(1600, 1200, [30, 80, 160, 255]))
            .expect("write disk png");
        let disk_key = MediaKey::from(disk_png_path.as_path());

        let ephem_key = MediaKey::ephemeral("large_ephem.png");
        cache.store_private_bytes(&ephem_key, encode_test_png(1400, 900, [160, 40, 90, 255]));

        let missing_key = MediaKey::from(sandbox.join("missing.png").as_path());
        assert!(!cache.is_media_available(&missing_key));
        assert_eq!(cache.resolve_full_dimensions(&missing_key), None);

        assert!(cache.is_media_available(&disk_key));
        assert_eq!(cache.resolve_full_dimensions(&disk_key), Some((1600, 1200)));
        assert!(
            !cache.has_cached_full_media(&disk_key),
            "Header probing must not decode full RGBA pixels into full_images"
        );

        assert!(cache.is_media_available(&ephem_key));
        assert_eq!(cache.resolve_full_dimensions(&ephem_key), Some((1400, 900)));
        assert!(
            !cache.has_cached_full_media(&ephem_key),
            "Ephemeral header probing must not decode full RGBA pixels into full_images"
        );

        let spec = CardMedia::<()>::for_item(1)
            .full_media(disk_key.clone())
            .expansion_mode(MediaExpansionMode::FullResolution)
            .resolve_spec(&cache);
        assert!(matches!(
            spec,
            crate::universal_card::CardMediaSpec::FullResImage {
                orig_w: 1600,
                orig_h: 1200,
                ..
            }
        ));
        assert!(
            !cache.has_cached_full_media(&disk_key),
            "CardMedia::resolve_spec must not decode full RGBA pixels into full_images"
        );

        cache.clear_private();
        assert!(!cache.is_media_available(&ephem_key));
        assert_eq!(cache.resolve_full_dimensions(&ephem_key), None);
        assert_eq!(cache.resolve_full_dimensions(&disk_key), Some((1600, 1200)));
    }

    #[tokio::test]
    async fn test_progressive_two_phase_tiled_cpu_rendering_and_subscription_wakeup() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout;
        use iced::advanced::renderer::{self, Headless};
        use iced::advanced::widget::tree::Tree;
        use iced::futures::StreamExt;
        use iced::{Rectangle, Size};

        let mut renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("tiny-skia"),
        )
        .await
        .expect("tiny-skia headless renderer");

        let sandbox = bough_core::TestSandbox::new("bough_iced_progressive_tiled_test");
        let thumb_path = sandbox.join("preview_thumb.png");
        let full_path = sandbox.join("striped_3600x2400.png");

        // Preview thumbnail is solid bright red [220, 30, 30]; full image is sharp black/white vertical stripes
        std::fs::write(&thumb_path, encode_test_png(120, 80, [220, 30, 30, 255]))
            .expect("write thumb png");
        let mut striped_img = RgbaImage::new(3600, 2400);
        for (x, _y, px) in striped_img.enumerate_pixels_mut() {
            let v = if (x / 3) % 2 == 0 { 255 } else { 0 };
            *px = Rgba([v, v, v, 255]);
        }
        let mut full_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(striped_img)
            .write_to(&mut Cursor::new(&mut full_bytes), ImageFormat::Png)
            .expect("encode striped png");
        std::fs::write(&full_path, full_bytes).expect("write full striped png");

        let thumb_key = MediaKey::from(thumb_path.as_path());
        let full_key = MediaKey::from(full_path.as_path());

        let cache = MediaCache::new();
        cache.set_progressive_async(true);
        assert!(cache.is_progressive_async());
        assert!(!cache.without_progressive_async().is_progressive_async());

        // Start listening on completion_subscription() stream BEFORE Frame 1 enqueues work
        let mut recipes = iced::advanced::subscription::into_recipes(cache.completion_subscription());
        assert_eq!(
            recipes.len(),
            1,
            "completion_subscription must produce 1 active recipe"
        );
        let mut completion_stream = recipes
            .remove(0)
            .stream(Box::pin(iced::futures::stream::empty()));

        let viewport = Rectangle::with_size(Size::new(1800.0, 1200.0));
        let style = iced::advanced::renderer::Style {
            text_color: iced::Color::WHITE,
        };

        // Frame 1: build + layout + draw must NOT decode full_key synchronously on the UI thread;
        // layout matches exact 1800x1200 expanded dimensions, Frame 1 renders red preview handle,
        // and background worker is enqueued asynchronously.
        let frame1_layout_size = {
            let built = CardMedia::<()>::for_item(1)
                .thumbnail(thumb_key.clone())
                .full_media(full_key.clone())
                .expanded(true)
                .image_scaling_mode(ImageScalingMode::TiledCpu)
                .scale_factor(1.0)
                .layout_bounds(1800.0, 1200.0)
                .build(&cache, &crate::theme::DARK_PALETTE);
            assert!(
                !cache.has_cached_full_media(&full_key),
                "CardMedia::build in progressive mode must not decode full_key synchronously"
            );
            let mut el = built.element;
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(1800.0, 1200.0)),
            );
            assert_eq!(tree.size, Size::new(1800.0, 1200.0));
            <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
            el.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &viewport,
            );
            let f1_rgba = renderer.screenshot(Size::new(1800, 1200), 1.0, iced::Color::BLACK);
            let center_idx = (600 * 1800 + 900) * 4;
            let center_px = &f1_rgba[center_idx..center_idx + 3];
            assert!(
                center_px[0] > 180 && center_px[1] < 80 && center_px[2] < 80,
                "Frame 1 must immediately draw preview thumbnail without blocking on full_key decode, got {center_px:?}"
            );
            tree.size
        };

        // Background worker completes and wakes completion_subscription() with zero polling
        let wakeup = tokio::time::timeout(Duration::from_secs(5), completion_stream.next())
            .await
            .expect("worker completion wakeup timed out");
        assert_eq!(wakeup, Some(()));
        assert!(cache.wait_for_background_idle(Duration::from_secs(5)));
        assert!(cache.has_cached_tiled_render(&full_key, 1800, 1200));

        // Frame 2: layout matches Frame 1 (zero layout jump) and draw renders crisp CatmullRom tiles
        {
            let built = CardMedia::<()>::for_item(1)
                .thumbnail(thumb_key)
                .full_media(full_key)
                .expanded(true)
                .image_scaling_mode(ImageScalingMode::TiledCpu)
                .scale_factor(1.0)
                .layout_bounds(1800.0, 1200.0)
                .build(&cache, &crate::theme::DARK_PALETTE);
            let mut el = built.element;
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(1800.0, 1200.0)),
            );
            assert_eq!(tree.size, frame1_layout_size);
            <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
            el.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &viewport,
            );
            let f2_rgba = renderer.screenshot(Size::new(1800, 1200), 1.0, iced::Color::BLACK);
            let row_y = 600usize;
            let mut min_v = 255u8;
            let mut max_v = 0u8;
            for x in 200..600usize {
                let v = f2_rgba[(row_y * 1800 + x) * 4];
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
            let contrast = max_v.saturating_sub(min_v);
            assert!(
                contrast >= 200,
                "Frame 2 must render crisp CatmullRom physical tiles, got contrast={contrast}"
            );
        }
    }

    #[test]
    fn test_resize_coalescing_computes_only_final_tiled_size() {
        let cache = MediaCache::new();
        cache.set_progressive_async(true);
        let key = MediaKey::ephemeral("coalesce_target.png");
        cache.store_private_bytes(&key, encode_test_png(2400, 1600, [40, 160, 220, 255]));

        // Initial expand starts immediately (0ms delay) and caches (1200, 800)
        assert!(cache.peek_or_enqueue_tiled_cpu(&key, 1200, 800).is_none());
        assert!(cache.wait_for_background_idle(Duration::from_secs(5)));
        assert!(cache.has_cached_tiled_render(&key, 1200, 800));
        assert_eq!(cache.cached_tiled_render_count_for(&key), 1);

        // Queue 10 rapid resize widths for the same MediaKey
        let widths = [600u32, 620, 640, 660, 680, 700, 720, 740, 760, 780];
        for w in widths {
            let h = (w * 2) / 3;
            assert!(cache.peek_or_enqueue_tiled_cpu(&key, w, h).is_none());
        }

        assert!(cache.wait_for_background_idle(Duration::from_secs(5)));
        assert!(
            cache.has_cached_tiled_render(&key, 780, 520),
            "Final coalesced size (780, 520) must be rendered"
        );
        assert_eq!(
            cache.cached_tiled_render_count_for(&key),
            2,
            "All 9 intermediate drag-resize widths must coalesce onto the final (780, 520) size"
        );
    }

    #[test]
    fn test_clear_private_epoch_guard_rejects_in_flight_worker_results() {
        let mut cache = MediaCache::new();
        cache.set_progressive_async(true);
        let secret_key = MediaKey::ephemeral("in_flight_secret_photo.png");
        cache.store_private_bytes(
            &secret_key,
            encode_test_png(2400, 1600, [210, 20, 140, 255]),
        );

        // Kick off background decode + CatmullRom resample on the worker thread
        assert!(cache.peek_or_enqueue_tiled_cpu(&secret_key, 1800, 1200).is_none());

        // Let the worker pop the job and read private_bytes so it is actively decoding/resampling
        std::thread::sleep(Duration::from_millis(15));

        // Purge private browsing state while the worker job is mid-flight!
        cache.clear_private();

        // Wait until the in-flight worker job finishes
        assert!(cache.wait_for_background_idle(Duration::from_secs(5)));

        // Zero private pixels, dimensions, handles, or tiles may be resurrected into any cache!
        assert!(!cache.has_private_bytes(&secret_key));
        assert!(
            !cache.has_cached_full_media(&secret_key),
            "In-flight private worker job must not resurrect full_images or tiled_renders after clear_private()"
        );
        assert_eq!(cache.resolve_full_dimensions(&secret_key), None);
        assert_eq!(
            handle_pixel_dimensions(&cache.resolve_handle(&secret_key)),
            None,
            "In-flight private worker job must not resurrect 512k handles after clear_private()"
        );
    }
}
