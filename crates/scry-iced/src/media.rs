//! Iced `MediaCache` GPU/RGBA handle adapter around `scry_runtime::MediaStore`,
//! zero-letterbox `AspectFittedImage` widget, animated GIF handles, `CardMedia`,
//! and re-exported `ExternalMediaPlayer`.

use std::collections::{HashMap, HashSet};
#[cfg(test)]
use std::io::Cursor;
use std::cell::Cell;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

use scry_core::{ImageScalingMode, MediaExpansionMode, MediaKey};
use iced::Length;

pub use scry_core::{
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, MIN_SIDE_BY_SIDE_TEXT_WIDTH,
    compute_fitted_expanded_image_dims, compute_thumbnail_pixel_dims, is_expanded_image_oversized,
    min_side_by_side_text_width, should_push_down_expanded_media,
};
pub use scry_runtime::{
    DecodedRgbaBuffer, ExternalMediaPlayer, GifFrameRgba, MAX_ATLAS_TILE_WIDTH,
    MAX_SYNC_RGBA_PIXELS, MediaCacheEpoch, MediaStore, RgbaTile, SharedPrivateBytes,
    TiledRgbaImage, cap_rgba_buffer, load_capped_rgba_from_bytes, open_native_media_player,
    slice_rgba_into_sync_tiles, try_load_capped_rgba_from_path,
};

const MAX_CACHED_IMAGE_HANDLES: usize = 2048;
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

fn shared_rgba_handle(
    width: u32,
    height: u32,
    rgba: &Arc<[u8]>,
) -> iced::widget::image::Handle {
    iced::widget::image::Handle::from_rgba(
        width,
        height,
        bytes::Bytes::from_owner(Arc::clone(rgba)),
    )
}

fn tiled_rgba_to_physical(tiled: &TiledRgbaImage) -> TiledPhysicalImage {
    TiledPhysicalImage {
        physical_width: tiled.physical_width,
        physical_height: tiled.physical_height,
        tiles: tiled
            .tiles
            .iter()
            .map(|tile| RenderedImageTile {
                x: tile.x,
                y: tile.y,
                width: tile.width,
                height: tile.height,
                handle: shared_rgba_handle(tile.width, tile.height, &tile.rgba),
            })
            .collect(),
    }
}

type ClickCallback<'a, Message> = Box<dyn Fn() -> Message + 'a>;
type TiledRenderKey = (MediaKey, u32, u32);
type DirectGpuEntry = (
    iced::widget::image::Handle,
    Option<iced::advanced::image::Allocation>,
);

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
    rgba: Vec<u8>,
) -> iced::widget::image::Handle {
    match cap_rgba_buffer(width, height, rgba) {
        Some(capped) => shared_rgba_handle(capped.width, capped.height, &capped.rgba),
        None => fallback_transparent_handle(),
    }
}

/// Decodes encoded image bytes (`PNG`, `JPEG`, `GIF`, `WebP`) in memory and caps the resulting
/// RGBA handle via [`rgba_image_handle_capped`].
pub fn load_image_handle_from_bytes(bytes: &[u8]) -> Option<iced::widget::image::Handle> {
    let capped = load_capped_rgba_from_bytes(bytes)?;
    Some(shared_rgba_handle(capped.width, capped.height, &capped.rgba))
}

/// Attempts to decode an image file on disk into a size-capped RGBA [`iced::widget::image::Handle`].
pub fn try_load_image_handle_from_path(path: &Path) -> Option<iced::widget::image::Handle> {
    let capped = try_load_capped_rgba_from_path(path)?;
    Some(shared_rgba_handle(capped.width, capped.height, &capped.rgba))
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
    let sz = scry_core::compute_aspect_fitted_size_2d(intrinsic_w, intrinsic_h, max_w, max_h);
    iced::Size::new(sz.width, sz.height)
}

/// Canonical widget [`iced::widget::Id`] for a stream item's inline media slot so
/// [`crate::virtual_stream::VirtualStreamController`] can stabilize viewport scroll position
/// automatically on media expand and collapse.
pub fn stream_media_id(item_key: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!(
        "vs_media_{}",
        scry_core::clamp_stream_item_key(item_key)
    ))
}

/// Canonical widget [`iced::widget::Id`] for a stream item's inline `[1:1]` / `[Fit]` zoom button.
pub fn stream_media_zoom_id(item_key: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!(
        "vs_media_zoom_{}",
        scry_core::clamp_stream_item_key(item_key)
    ))
}

/// Canonical widget [`iced::widget::Id`] for a stream item's media-scoped horizontal `Scrollable`
/// when rendered in `1:1` full-resolution mode wider than `max_inner_width`.
pub fn stream_media_hscroll_id(item_key: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!(
        "vs_media_hscroll_{}",
        scry_core::clamp_stream_item_key(item_key)
    ))
}

/// Reconciles actual decoded GPU texture dimensions (`tex_size`) with optional known full-image
/// metadata (`natural_size`) and temporary thumbnail-placeholder status (`is_thumbnail_fallback`).
pub fn resolve_effective_intrinsic_size(
    tex_size: Option<iced::Size<u32>>,
    natural_size: Option<(u32, u32)>,
    is_thumbnail_fallback: bool,
) -> (u32, u32) {
    scry_core::resolve_effective_intrinsic_dims(
        tex_size.map(|ts| (ts.width, ts.height)),
        natural_size,
        is_thumbnail_fallback,
    )
}

/// Inline image widget that resolves exact `(width, height)` dynamically during layout from
/// parent `Limits` and the image's aspect ratio, drawing with `ContentFit::Fill` for zero
/// vertical or horizontal letterboxing and supporting crisp [`ImageScalingMode::TiledCpu`] /
/// [`ImageScalingMode::DirectGpu`] static image rendering plus an optional click callback.
pub struct AspectFittedImage<'a, Message> {
    handle: iced::widget::image::Handle,
    media_source: Option<(MediaCache, MediaKey, ImageScalingMode, f32)>,
    one_to_one: bool,
    allow_upscale: bool,
    cover_crop: bool,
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
            allow_upscale: false,
            cover_crop: false,
            natural_size: None,
            is_thumbnail_fallback: false,
            max_width,
            max_height,
            border_radius: iced::border::Radius::default(),
            on_press: None,
        }
    }

    /// Attaches full-resolution static image backing from [`MediaCache`] so [`Self`] renders
    /// expanded static images crisply via [`ImageScalingMode::TiledCpu`] (`Lanczos3` physical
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

    /// Allows fitting or zooming above `1.0×` natural dimensions (used by `MediaLightbox` for
    /// small images in `Fit` mode and `>100%` zoomed viewports).
    pub fn allow_upscale(mut self, enabled: bool) -> Self {
        self.allow_upscale = enabled;
        self
    }

    /// Fills the constrained `(max_width, max_height)` box and center-crops overflowing image
    /// axes (matching `ContentFit::Cover`) while still using `TiledCpu` `Lanczos3` resampling.
    pub fn cover_crop(mut self, enabled: bool) -> Self {
        self.cover_crop = enabled;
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct AspectFittedLayoutSig {
    natural_size: Option<(u32, u32)>,
    handle_dims: Option<(u32, u32)>,
    is_thumbnail_fallback: bool,
    one_to_one: bool,
    allow_upscale: bool,
    cover_crop: bool,
    max_width_bits: u32,
    max_height_bits: Option<u32>,
    media_key: Option<MediaKey>,
}

#[derive(Default)]
struct AspectFittedImageState {
    last_sig: Option<AspectFittedLayoutSig>,
}

impl<Message> AspectFittedImage<'_, Message> {
    fn layout_sig(&self) -> AspectFittedLayoutSig {
        AspectFittedLayoutSig {
            natural_size: self.natural_size,
            handle_dims: self
                .natural_size
                .is_none()
                .then(|| handle_pixel_dimensions(&self.handle))
                .flatten(),
            is_thumbnail_fallback: self.is_thumbnail_fallback,
            one_to_one: self.one_to_one,
            allow_upscale: self.allow_upscale,
            cover_crop: self.cover_crop,
            max_width_bits: self.max_width.to_bits(),
            max_height_bits: self.max_height.map(f32::to_bits),
            media_key: self
                .media_source
                .as_ref()
                .map(|(_, key, _, _)| key.clone()),
        }
    }
}

impl<Message> iced::advanced::widget::Meta for AspectFittedImage<'_, Message> {}

impl<Message, Theme, Renderer> iced::advanced::Widget<Message, Theme, Renderer>
    for AspectFittedImage<'_, Message>
where
    Renderer: iced::advanced::image::Renderer<Handle = iced::widget::image::Handle>,
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<AspectFittedImageState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(AspectFittedImageState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        let state = tree.state.downcast_mut::<AspectFittedImageState>();
        let sig = self.layout_sig();
        if state.last_sig.as_ref() != Some(&sig) {
            tree.size = iced::Size::ZERO;
        }
    }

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
            if self.cover_crop {
                iced::Size::new(eff_max_w, eff_max_h.unwrap_or(eff_max_w))
            } else if self.allow_upscale {
                let nat_w = (intrinsic_w.max(1)) as f32;
                let nat_h = (intrinsic_h.max(1)) as f32;
                let scale_w = eff_max_w / nat_w;
                let scale = match eff_max_h {
                    Some(mh) => scale_w.min(mh / nat_h),
                    None => scale_w,
                }
                .max(0.0);
                iced::Size::new((nat_w * scale).round().max(1.0), (nat_h * scale).round().max(1.0))
            } else {
                compute_aspect_fitted_size(intrinsic_w, intrinsic_h, eff_max_w, eff_max_h)
            }
        };
        let state = tree.state.downcast_mut::<AspectFittedImageState>();
        state.last_sig = Some(self.layout_sig());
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
        let content_fit = if self.cover_crop {
            iced::ContentFit::Cover
        } else {
            iced::ContentFit::Fill
        };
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
                        content_fit,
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
                        let draw_bounds = if self.cover_crop
                            && let Some((nw, nh)) = self
                                .natural_size
                                .or_else(|| cache.resolve_full_dimensions(key.clone()))
                                .or_else(|| handle_pixel_dimensions(&self.handle))
                            && nw > 0
                            && nh > 0
                        {
                            let cover_scale = (bw / nw as f32).max(bh / nh as f32);
                            let cw = (nw as f32 * cover_scale).max(bw);
                            let ch = (nh as f32 * cover_scale).max(bh);
                            iced::Rectangle {
                                x: bounds.x - (cw - bw) * 0.5,
                                y: bounds.y - (ch - bh) * 0.5,
                                width: cw,
                                height: ch,
                            }
                        } else {
                            bounds
                        };
                        let dbw = draw_bounds.width.max(1.0);
                        let dbh = draw_bounds.height.max(1.0);
                        let eff_sf = scry_core::clamp_display_scale_factor(raw_sf);
                        let (phys_w, phys_h) = if self.one_to_one {
                            cache.resolve_full_dimensions(key.clone()).unwrap_or((
                                (dbw * eff_sf).round().max(1.0) as u32,
                                (dbh * eff_sf).round().max(1.0) as u32,
                            ))
                        } else {
                            (
                                (dbw * eff_sf).round().max(1.0) as u32,
                                (dbh * eff_sf).round().max(1.0) as u32,
                            )
                        };
                        let maybe_tiled = if cache.is_progressive_async() {
                            cache.peek_or_enqueue_tiled_cpu(key.clone(), phys_w, phys_h)
                        } else {
                            cache.resolve_tiled_cpu(key.clone(), phys_w, phys_h)
                        };
                        if let Some(tiled) = maybe_tiled {
                            let sx = (tiled.physical_width.max(1) as f32) / dbw;
                            let sy = (tiled.physical_height.max(1) as f32) / dbh;
                            let single_tile_radius = if tiled.tiles.len() == 1 && !self.cover_crop {
                                self.border_radius
                            } else {
                                iced::border::Radius::default()
                            };
                            for tile in &tiled.tiles {
                                let tile_bounds = iced::Rectangle {
                                    x: draw_bounds.x + (tile.x as f32) / sx,
                                    y: draw_bounds.y + (tile.y as f32) / sy,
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
                                        filter_method: iced::widget::image::FilterMethod::Linear,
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
                                content_fit,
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
            content_fit,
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

impl From<scry_runtime::GifAnimation> for GifAnimation {
    fn from(raw: scry_runtime::GifAnimation) -> Self {
        let frames = raw
            .frames
            .iter()
            .map(|f| GifFrame {
                handle: shared_rgba_handle(f.width, f.height, &f.rgba),
                delay: f.delay,
            })
            .collect();
        Self {
            frames,
            total_duration: raw.total_duration,
        }
    }
}

impl GifAnimation {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        scry_runtime::GifAnimation::from_bytes(bytes).map(Self::from)
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        scry_runtime::GifAnimation::load_from_file(path).map(Self::from)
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

#[derive(Default)]
struct IcedMediaHandles {
    handles: RwLock<HashMap<MediaKey, (MediaCacheEpoch, iced::widget::image::Handle)>>,
    tiled_renders: RwLock<HashMap<TiledRenderKey, (MediaCacheEpoch, Arc<TiledPhysicalImage>)>>,
    direct_gpu_handles: RwLock<HashMap<MediaKey, (MediaCacheEpoch, DirectGpuEntry)>>,
    gifs: RwLock<HashMap<MediaKey, (MediaCacheEpoch, Arc<GifAnimation>)>>,
    gif_stream_handles: RwLock<HashMap<MediaKey, (MediaCacheEpoch, u64, iced::widget::image::Handle)>>,
    private_gif_keys: RwLock<HashSet<MediaKey>>,
}

impl IcedMediaHandles {
    fn evict_key(&self, key: &MediaKey) {
        if let Ok(mut h) = self.handles.write() {
            h.remove(key);
        }
        if let Ok(mut t) = self.tiled_renders.write() {
            t.retain(|(k, _, _), _| k != key);
        }
        if let Ok(mut d) = self.direct_gpu_handles.write() {
            d.remove(key);
        }
        if let Ok(mut g) = self.gifs.write() {
            g.remove(key);
        }
        if let Ok(mut gs) = self.gif_stream_handles.write() {
            gs.remove(key);
        }
        if let Ok(mut pg) = self.private_gif_keys.write() {
            pg.remove(key);
        }
    }

    fn purge_private(&self, purged_keys: &HashSet<MediaKey>) {
        let mut extra_priv = self
            .private_gif_keys
            .write()
            .ok()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        extra_priv.extend(purged_keys.iter().cloned());
        if let Ok(mut h) = self.handles.write() {
            h.retain(|k, _| !extra_priv.contains(k));
        }
        if let Ok(mut t) = self.tiled_renders.write() {
            t.retain(|(k, _, _), _| !extra_priv.contains(k));
        }
        if let Ok(mut d) = self.direct_gpu_handles.write() {
            d.retain(|k, _| !extra_priv.contains(k));
        }
        if let Ok(mut g) = self.gifs.write() {
            g.retain(|k, _| !extra_priv.contains(k));
        }
        if let Ok(mut gs) = self.gif_stream_handles.write() {
            gs.retain(|k, _| !extra_priv.contains(k));
        }
    }

    fn clear_all(&self) {
        if let Ok(mut h) = self.handles.write() {
            h.clear();
        }
        if let Ok(mut t) = self.tiled_renders.write() {
            t.clear();
        }
        if let Ok(mut d) = self.direct_gpu_handles.write() {
            d.clear();
        }
        if let Ok(mut g) = self.gifs.write() {
            g.clear();
        }
        if let Ok(mut gs) = self.gif_stream_handles.write() {
            gs.clear();
        }
        if let Ok(mut pg) = self.private_gif_keys.write() {
            pg.clear();
        }
    }
}

/// Iced image handle, physical tile handle, `DirectGpu` allocation, and animated GIF cache
/// backed by [`scry_runtime::MediaStore`].
#[derive(Clone)]
pub struct MediaCache {
    store: MediaStore,
    gpu: Arc<IcedMediaHandles>,
}

impl std::fmt::Debug for MediaCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let handle_len = self.gpu.handles.read().ok().map(|g| g.len()).unwrap_or(0);
        let gifs_len = self.gpu.gifs.read().ok().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("MediaCache")
            .field("store", &self.store)
            .field("cached_handles_len", &handle_len)
            .field("progressive_async", &self.is_progressive_async())
            .field("gifs_len", &gifs_len)
            .field("elapsed", &self.elapsed())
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
        Self::from_store(MediaStore::new())
    }

    pub fn with_shared_private_bytes(private_bytes: SharedPrivateBytes) -> Self {
        Self::from_store(MediaStore::with_shared_private_bytes(private_bytes))
    }

    pub fn from_store(store: MediaStore) -> Self {
        Self {
            store,
            gpu: Arc::new(IcedMediaHandles::default()),
        }
    }

    /// Accesses the underlying toolkit-free [`MediaStore`].
    pub fn store(&self) -> &MediaStore {
        &self.store
    }

    /// Mutably accesses the underlying toolkit-free [`MediaStore`].
    pub fn store_mut(&mut self) -> &mut MediaStore {
        &mut self.store
    }

    fn shallow_static_clone(&self) -> Self {
        Self {
            store: self.store.shallow_static_clone(),
            gpu: Arc::clone(&self.gpu),
        }
    }

    /// Returns `true` when non-blocking progressive background decoding and tile resampling are enabled.
    pub fn is_progressive_async(&self) -> bool {
        self.store.is_progressive_async()
    }

    /// Enables or disables progressive background decoding and tile resampling on this [`MediaCache`].
    pub fn set_progressive_async(&self, enabled: bool) {
        self.store.set_progressive_async(enabled);
    }

    /// Returns an isolated synchronous capture handle that reads already-warm `MediaStore` entries
    /// without promoting offscreen screenshot decodes or GPU handles into the live window's caches.
    pub fn without_progressive_async(&self) -> Self {
        Self {
            store: self.store.without_progressive_async(),
            gpu: Arc::new(IcedMediaHandles::default()),
        }
    }

    /// Reconciles `IcedMediaHandles` with any `MediaKey`s evicted by [`MediaStore`] byte-budget,
    /// collapse-demotion, or tab-scope sweeps.
    pub fn sync_evictions(&self) {
        for key in self.store.drain_evicted_keys() {
            self.gpu.evict_key(&key);
        }
    }

    /// Event-driven zero-polling [`iced::Subscription`] that emits `()` whenever a background
    /// media decode or physical tile resample finishes.
    pub fn completion_subscription(&self) -> iced::Subscription<()> {
        iced::Subscription::run_with(
            NotifySubscriptionData(self.store.completion_notify()),
            build_completion_stream,
        )
    }

    /// Blocks up to `timeout` until all queued and active background media decode/resample jobs
    /// have completed, returning `true` if idle before `timeout` elapsed.
    pub fn wait_for_background_idle(&self, timeout: Duration) -> bool {
        self.store.wait_for_background_idle(timeout)
    }

    /// Returns `true` if a [`TiledPhysicalImage`] / [`TiledRgbaImage`] at `(physical_w, physical_h)`
    /// is cached for `key`.
    pub fn has_cached_tiled_render(
        &self,
        key: &MediaKey,
        physical_w: u32,
        physical_h: u32,
    ) -> bool {
        self.store
            .has_cached_tiled_render(key, physical_w, physical_h)
    }

    /// Returns the number of cached [`TiledPhysicalImage`] sizes currently stored for `key`.
    pub fn cached_tiled_render_count_for(&self, key: &MediaKey) -> usize {
        self.store.cached_tiled_render_count_for(key)
    }

    /// Returns `true` if a ready [`ImageScalingMode::DirectGpu`] handle is cached for `key`.
    pub fn has_cached_direct_gpu_handle(&self, key: &MediaKey) -> bool {
        self.gpu
            .direct_gpu_handles
            .read()
            .ok()
            .and_then(|g| g.get(key).map(|(ep, _)| *ep))
            .is_some_and(|ep| self.store.is_epoch_valid(key, ep))
    }

    /// Drains full-resolution RGBA handles decoded on the background worker awaiting GPU pre-allocation.
    pub fn drain_pending_gpu_allocations(
        &self,
    ) -> Vec<(MediaKey, MediaCacheEpoch, iced::widget::image::Handle)> {
        self.store
            .drain_pending_gpu_decodes()
            .into_iter()
            .map(|(key, epoch, img)| {
                let width = img.width();
                let height = img.height();
                let handle = match Arc::try_unwrap(img) {
                    Ok(owned) => iced::widget::image::Handle::from_rgba(width, height, owned.into_raw()),
                    Err(shared) => {
                        let slice: Arc<[u8]> = Arc::from(shared.as_raw().as_slice());
                        shared_rgba_handle(width, height, &slice)
                    }
                };
                (key, epoch, handle)
            })
            .collect()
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
        if self.store.is_epoch_valid(&key, epoch) {
            if let Some((w, h)) = handle_pixel_dimensions(&handle) {
                self.store.record_gpu_texture_bytes(&key, w, h);
            }
            if let Ok(mut guard) = self.gpu.direct_gpu_handles.write() {
                guard.insert(key, (epoch, (handle, allocation)));
            }
        }
    }

    pub fn peek_or_enqueue_direct_gpu(
        &self,
        key: impl Into<MediaKey>,
    ) -> Option<iced::widget::image::Handle> {
        let key = key.into();
        if let Ok(guard) = self.gpu.direct_gpu_handles.read()
            && let Some((ep, (existing, _))) = guard.get(&key)
            && self.store.is_epoch_valid(&key, *ep)
        {
            return Some(existing.clone());
        }
        self.store.enqueue_direct_gpu_decode(key);
        None
    }

    pub fn private_bytes(&self) -> &SharedPrivateBytes {
        self.store.private_bytes()
    }

    pub fn animation_start(&self) -> Instant {
        self.store.animation_start()
    }

    pub fn elapsed(&self) -> Duration {
        self.store.elapsed()
    }

    pub(crate) fn peek_cached_handle(&self, key: &MediaKey) -> Option<iced::widget::image::Handle> {
        if let Ok(guard) = self.gpu.handles.read()
            && let Some((ep, existing)) = guard.get(key)
            && self.store.is_epoch_valid(key, *ep)
        {
            return handle_pixel_dimensions(existing).is_some().then(|| existing.clone());
        }
        let (ep, preview) = self.store.peek_preview_buffer(key)?;
        let handle = shared_rgba_handle(preview.width, preview.height, &preview.rgba);
        if !self.store.is_ephemeral_capture_scope()
            && self.store.is_epoch_valid(key, ep)
            && let Ok(mut guard) = self.gpu.handles.write()
        {
            if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                guard.clear();
            }
            guard.insert(key.clone(), (ep, handle.clone()));
        }
        handle_pixel_dimensions(&handle).is_some().then_some(handle)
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
        if let Ok(guard) = self.gpu.tiled_renders.read()
            && let Some((ep, existing)) = guard.get(&cache_key)
            && self.store.is_epoch_valid(&key, *ep)
        {
            self.store.note_tiled_size_visible(&key, phys_w, phys_h);
            return Some(Arc::clone(existing));
        }

        let (epoch, rgba_tiled) = self
            .store
            .peek_or_enqueue_tiled_rgba_with_epoch(&key, phys_w, phys_h)?;
        let shared = Arc::new(tiled_rgba_to_physical(&rgba_tiled));
        if !self.store.is_ephemeral_capture_scope()
            && self.store.is_epoch_valid(&key, epoch)
            && let Ok(mut guard) = self.gpu.tiled_renders.write()
        {
            guard.retain(|(k, w, h), _| {
                k != &key
                    || (*w == phys_w && *h == phys_h)
                    || self.store.is_tiled_size_active(k, *w, *h)
            });
            if guard.len() >= MAX_CACHED_TILED_RENDERS {
                guard.clear();
            }
            guard.insert(cache_key, (epoch, Arc::clone(&shared)));
        }
        Some(shared)
    }

    /// Stores ephemeral in-memory media bytes for an [`MediaKey::Ephemeral`] key without touching
    /// disk, invalidating any stale cached handle or full-resolution buffers for that key.
    pub fn store_private_bytes(&self, key: &MediaKey, bytes: impl Into<Arc<[u8]>>) {
        self.store.store_private_bytes(key, bytes);
        self.gpu.evict_key(key);
    }

    /// Resolves the true uncapped `(width, height)` of a static image in [`MediaCache`] via
    /// lightweight header probing (without decoding multi-megapixel RGBA buffers).
    pub fn resolve_full_dimensions(&self, key: impl Into<MediaKey>) -> Option<(u32, u32)> {
        self.store.resolve_full_dimensions(key)
    }

    /// Returns `true` if `key` refers to an available image with valid `(width, height)` dimensions
    /// in [`MediaCache`] or on disk without decoding full RGBA pixel buffers.
    pub fn is_media_available(&self, key: impl Into<MediaKey>) -> bool {
        let key = key.into();
        if self.peek_cached_handle(&key).is_some() {
            return true;
        }
        self.store.is_media_available(key)
    }

    /// Resolves an uncapped full-resolution RGBA [`iced::widget::image::Handle`] for
    /// [`ImageScalingMode::DirectGpu`], falling back to a `1x1` transparent placeholder on failure.
    pub fn resolve_direct_gpu_handle(
        &self,
        key: impl Into<MediaKey>,
    ) -> iced::widget::image::Handle {
        let key = key.into();
        if let Ok(guard) = self.gpu.direct_gpu_handles.read()
            && let Some((ep, (existing, _))) = guard.get(&key)
            && self.store.is_epoch_valid(&key, *ep)
        {
            return existing.clone();
        }
        let Some((epoch, img)) = self.store.resolve_full_image_with_epoch(&key) else {
            return fallback_transparent_handle();
        };
        let width = img.width();
        let height = img.height();
        let handle = match Arc::try_unwrap(img) {
            Ok(owned) => iced::widget::image::Handle::from_rgba(width, height, owned.into_raw()),
            Err(shared) => {
                let slice: Arc<[u8]> = Arc::from(shared.as_raw().as_slice());
                shared_rgba_handle(width, height, &slice)
            }
        };
        if !self.store.is_ephemeral_capture_scope()
            && self.store.is_epoch_valid(&key, epoch)
        {
            self.store.record_gpu_texture_bytes(&key, width, height);
            if let Ok(mut guard) = self.gpu.direct_gpu_handles.write() {
                guard.insert(key, (epoch, (handle.clone(), None)));
            }
        }
        handle
    }

    /// Resamples the full-resolution static image for `key` in a single `Lanczos3` pass
    /// directly to `(target_physical_w, target_physical_h)` (clamped to source dimensions;
    /// skipping resampling when `1:1`) and slices the output into seamless synchronous sub-`512k`
    /// (`<= 2048`px wide) tiles.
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
        if let Ok(guard) = self.gpu.tiled_renders.read()
            && let Some((ep, existing)) = guard.get(&cache_key)
            && self.store.is_epoch_valid(&key, *ep)
        {
            self.store.note_tiled_size_visible(&key, phys_w, phys_h);
            return Some(Arc::clone(existing));
        }

        let (epoch, rgba_tiled) = self
            .store
            .resolve_tiled_rgba_with_epoch(&key, phys_w, phys_h)?;
        let shared = Arc::new(tiled_rgba_to_physical(&rgba_tiled));
        if !self.store.is_ephemeral_capture_scope()
            && self.store.is_epoch_valid(&key, epoch)
            && let Ok(mut guard) = self.gpu.tiled_renders.write()
        {
            guard.retain(|(k, w, h), _| {
                k != &key
                    || (*w == phys_w && *h == phys_h)
                    || self.store.is_tiled_size_active(k, *w, *h)
            });
            if guard.len() >= MAX_CACHED_TILED_RENDERS {
                guard.clear();
            }
            guard.insert(cache_key, (epoch, Arc::clone(&shared)));
        }
        Some(shared)
    }

    /// Returns `true` if `key` has any cached full-resolution pixels, [`TiledPhysicalImage`] tiles,
    /// or [`ImageScalingMode::DirectGpu`] handles in memory.
    pub fn has_cached_full_media(&self, key: &MediaKey) -> bool {
        self.store.has_cached_full_media(key) || self.has_cached_direct_gpu_handle(key)
    }

    pub fn get_private_bytes(&self, key: &MediaKey) -> Option<Arc<[u8]>> {
        self.store.get_private_bytes(key)
    }

    pub fn has_private_bytes(&self, key: &MediaKey) -> bool {
        self.store.has_private_bytes(key)
    }

    /// Resolves a decoded, size-capped RGBA [`iced::widget::image::Handle`] for `key`, checking
    /// the handle cache first, then `private_bytes` for [`MediaKey::Ephemeral`] or disk for [`MediaKey::Disk`].
    pub fn resolve_handle_ref(&self, key: &MediaKey) -> iced::widget::image::Handle {
        if let Some(existing) = self.peek_cached_handle(key) {
            return existing;
        }
        let Some((epoch, buf)) = self.store.resolve_preview_buffer_with_epoch(key) else {
            return fallback_transparent_handle();
        };
        let handle = shared_rgba_handle(buf.width, buf.height, &buf.rgba);
        if !self.store.is_ephemeral_capture_scope()
            && self.store.is_epoch_valid(key, epoch)
            && let Ok(mut guard) = self.gpu.handles.write()
        {
            if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                guard.clear();
            }
            guard.insert(key.clone(), (epoch, handle.clone()));
        }
        handle
    }

    pub fn resolve_handle(&self, key: impl Into<MediaKey>) -> iced::widget::image::Handle {
        let key = key.into();
        self.resolve_handle_ref(&key)
    }

    /// Non-blocking preview handle lookup for live `view()` passes: returns any cached handle or
    /// `MediaStore` preview buffer immediately, or enqueues a background decode on
    /// `"scry-media-worker"` (returning a transparent placeholder until `completion_subscription()`
    /// wakes the shell). Falls back to synchronous decoding inside offscreen screenshot captures.
    pub fn resolve_handle_ref_nonblocking(&self, key: &MediaKey) -> iced::widget::image::Handle {
        if self.store.is_ephemeral_capture_scope() {
            return self.resolve_handle_ref(key);
        }
        if let Some(existing) = self.peek_cached_handle(key) {
            return existing;
        }
        self.store.enqueue_preview_decode(key.clone());
        fallback_transparent_handle()
    }

    pub fn resolve_handle_nonblocking(
        &self,
        key: impl Into<MediaKey>,
    ) -> iced::widget::image::Handle {
        let key = key.into();
        self.resolve_handle_ref_nonblocking(&key)
    }

    pub fn invalidate_handle(&self, key: impl Into<MediaKey>) {
        let key = key.into();
        self.store.invalidate_key(key.clone());
        self.gpu.evict_key(&key);
    }

    pub fn get_gif(&self, key: impl Into<MediaKey>) -> Option<Arc<GifAnimation>> {
        let key = key.into();
        let cached = self
            .gpu
            .gifs
            .read()
            .ok()
            .and_then(|g| g.get(&key).cloned());
        if let Some((epoch, anim)) = cached
            && self.store.is_epoch_valid(&key, epoch)
        {
            return Some(anim);
        }
        None
    }

    pub fn insert_gif(
        &self,
        key: impl Into<MediaKey>,
        animation: GifAnimation,
        is_private: bool,
    ) {
        let key = key.into();
        let Some(epoch) = self.store.current_epoch_for(&key) else {
            return;
        };
        if (is_private || key.is_ephemeral())
            && let Ok(mut pg) = self.gpu.private_gif_keys.write()
        {
            pg.insert(key.clone());
        }
        if let Ok(mut g) = self.gpu.gifs.write() {
            g.insert(key, (epoch, Arc::new(animation)));
        }
    }

    /// Decodes and caches a [`GifAnimation`] for `key` if not yet cached, returning an [`Arc`]
    /// to the animation when available.
    pub fn ensure_gif(&self, key: impl Into<MediaKey>) -> Option<Arc<GifAnimation>> {
        let key = key.into();
        if let Some(existing) = self.get_gif(&key) {
            return Some(existing);
        }
        let epoch = self.store.current_epoch_for(&key)?;
        let raw = self.store.ensure_gif(key.clone())?;
        if !self.store.is_epoch_valid(&key, epoch) {
            return None;
        }
        let anim = Arc::new(GifAnimation::from(raw));
        if key.is_ephemeral()
            && let Ok(mut pg) = self.gpu.private_gif_keys.write()
        {
            pg.insert(key.clone());
        }
        if let Ok(mut g) = self.gpu.gifs.write() {
            g.insert(key, (epoch, Arc::clone(&anim)));
        }
        Some(anim)
    }

    pub fn gif_frame_handle(&self, key: impl Into<MediaKey>) -> Option<iced::widget::image::Handle> {
        let key = key.into();
        if let Some(anim) = self.get_gif(&key) {
            return Some(anim.frame_at(self.elapsed()).clone());
        }
        let epoch = self.store.current_epoch_for(&key)?;
        let (seq, frame, _) = self.store.poll_gif_stream_frame(None, &key)?;
        if let Ok(guard) = self.gpu.gif_stream_handles.read()
            && let Some((cached_ep, cached_seq, existing)) = guard.get(&key)
            && *cached_ep == epoch
            && *cached_seq == seq
        {
            return Some(existing.clone());
        }
        let handle = shared_rgba_handle(frame.width, frame.height, &frame.rgba);
        if !self.store.is_ephemeral_capture_scope()
            && self.store.is_epoch_valid(&key, epoch)
            && let Ok(mut guard) = self.gpu.gif_stream_handles.write()
        {
            guard.insert(key, (epoch, seq, handle.clone()));
        }
        Some(handle)
    }

    /// Purges all ephemeral private media bytes, their decoded RGBA handles, full-resolution
    /// source buffers, [`TiledPhysicalImage`] tiles, [`ImageScalingMode::DirectGpu`] handles, and
    /// any private GIF animations while preserving non-private cached media.
    pub fn clear_private(&mut self) {
        let purged_keys = self.store.clear_private();
        self.gpu.purge_private(&purged_keys);
    }

    pub(crate) fn purge_private_keys(&mut self, purged_keys: &HashSet<MediaKey>) {
        self.gpu.purge_private(purged_keys);
    }

    pub fn clear_all(&mut self) {
        self.store.clear_all();
        self.gpu.clear_all();
    }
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

thread_local! {
    static ICED_AUTOSCROLL_CANCEL_EPOCH: Cell<u64> = const { Cell::new(0) };
    static ICED_MIDDLE_OVER_FULL_RES_MEDIA: Cell<bool> = const { Cell::new(false) };
    static ICED_LAST_ROOT_FRAME_CLOCK_SANITIZED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn last_root_frame_clock_sanitized() -> bool {
    ICED_LAST_ROOT_FRAME_CLOCK_SANITIZED.with(Cell::get)
}

fn current_iced_autoscroll_cancel_epoch() -> u64 {
    ICED_AUTOSCROLL_CANCEL_EPOCH.with(Cell::get)
}

pub(crate) fn bump_iced_autoscroll_cancel_epoch() {
    ICED_AUTOSCROLL_CANCEL_EPOCH.with(|c| c.set(c.get().wrapping_add(1)));
}

fn is_iced_autoscroll_cancel_event(event: &iced::Event) -> bool {
    matches!(
        event,
        iced::Event::Mouse(
            iced::mouse::Event::ButtonPressed(_) | iced::mouse::Event::WheelScrolled { .. }
        ) | iced::Event::Touch(_)
            | iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { .. })
            | iced::Event::Window(iced::window::Event::Unfocused)
    )
}

pub(crate) fn take_iced_middle_over_full_res_media() -> bool {
    ICED_MIDDLE_OVER_FULL_RES_MEDIA.with(|c| c.replace(false))
}

pub(crate) fn clear_iced_middle_over_full_res_media() {
    ICED_MIDDLE_OVER_FULL_RES_MEDIA.with(|c| c.set(false));
}

/// Wraps a root window element so raw cancel inputs bump [`ICED_AUTOSCROLL_CANCEL_EPOCH`] before
/// outer [`iced::widget::Scrollable`] stops propagation when exiting `Interaction::AutoScrolling`,
/// and `Window::Unfocused` flushes orphaned primary-button drag states across the window.
pub(crate) fn wrap_iced_autoscroll_root<'a, Message: 'a>(
    child: iced::Element<'a, Message>,
) -> iced::Element<'a, Message> {
    use iced::Widget as _;
    IcedAutoScrollRootObserver { child }.boxed()
}

struct IcedAutoScrollRootObserver<'a, Message> {
    child: iced::Element<'a, Message>,
}

impl<'a, Message> iced::advanced::widget::Meta for IcedAutoScrollRootObserver<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for IcedAutoScrollRootObserver<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<crate::scroll_ops::MonotonicFrameClock>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(crate::scroll_ops::MonotonicFrameClock::default())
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
        clear_iced_middle_over_full_res_media();
        if is_iced_autoscroll_cancel_event(event) {
            bump_iced_autoscroll_cancel_epoch();
        }
        if matches!(event, iced::Event::Window(iced::window::Event::Unfocused)) {
            crate::scroll_ops::flush_primary_drag_state(
                &mut self.child,
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
            );
        }
        if let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let clock = tree
                .state
                .downcast_mut::<crate::scroll_ops::MonotonicFrameClock>();
            let (eff_now, sanitized) = clock.sanitize(*now);
            ICED_LAST_ROOT_FRAME_CLOCK_SANITIZED.with(|c| c.set(sanitized));
            if eff_now != *now {
                let eff_event = iced::Event::Window(iced::window::Event::RedrawRequested(eff_now));
                self.child.update(
                    &mut tree.children[0],
                    &eff_event,
                    layout,
                    cursor,
                    renderer,
                    shell,
                    viewport,
                );
                return;
            }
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
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.child
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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

#[derive(Clone, Copy)]
struct ActiveMediaHAutoScroll {
    origin: iced::Point,
    current: iced::Point,
    start_epoch: u64,
    press_wall: Instant,
    press_sim: Option<Instant>,
    last_frame: Option<Instant>,
    holding_initial_press: bool,
    dragged_while_held: bool,
}

#[derive(Default)]
struct MediaHScrollAutoState {
    latest_window_cursor: Option<iced::Point>,
    active: Option<ActiveMediaHAutoScroll>,
}

struct ScrollImmediateChildX {
    dx: f32,
    applied: bool,
}

impl iced::advanced::widget::Operation<()> for ScrollImmediateChildX {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<()>)) {
        if !self.applied {
            operate(self);
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        content: iced::Size,
        _translation: iced::Vector,
        state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if !self.applied {
            self.applied = true;
            state.scroll_by(
                iced::advanced::widget::operation::scrollable::AbsoluteOffset {
                    x: self.dx,
                    y: 0.0,
                },
                iced::advanced::widget::operation::Animation::Instant,
                bounds,
                content,
            );
        }
    }
}

pub(crate) struct MediaHorizontalAutoScroller<'a, Message> {
    pub(crate) child: iced::Element<'a, Message>,
}

impl<'a, Message> iced::advanced::widget::Meta for MediaHorizontalAutoScroller<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for MediaHorizontalAutoScroller<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<MediaHScrollAutoState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(MediaHScrollAutoState::default())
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
        const DEADZONE: f32 = 20.0;
        const DRAG_THRESHOLD: f32 = 6.0;
        const SMOOTHNESS: f32 = 1.5;

        let mut step_dx: Option<f32> = None;
        let mut cancelled_this_event = false;
        {
            let st = tree.state.downcast_mut::<MediaHScrollAutoState>();
            if let iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) = event {
                st.latest_window_cursor = Some(*position);
            }
            if let Some(mut act) = st.active {
                let epoch_changed = current_iced_autoscroll_cancel_epoch() != act.start_epoch;
                if epoch_changed || is_iced_autoscroll_cancel_event(event) {
                    st.active = None;
                    cancelled_this_event = true;
                } else {
                    match event {
                        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                            act.current = *position;
                            let d = *position - act.origin;
                            if act.holding_initial_press
                                && ((d.x.hypot(d.y)) > DRAG_THRESHOLD
                                    || act.press_wall.elapsed()
                                        >= std::time::Duration::from_millis(220))
                            {
                                act.dragged_while_held = true;
                            }
                            if d.x.abs() >= DEADZONE {
                                shell.request_redraw();
                            }
                            st.active = Some(act);
                        }
                        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                            iced::mouse::Button::Middle,
                        )) => {
                            if act.holding_initial_press {
                                if act.press_wall.elapsed()
                                    >= std::time::Duration::from_millis(220)
                                    || act
                                        .press_sim
                                        .zip(act.last_frame)
                                        .is_some_and(|(t0, t1)| {
                                            t1.saturating_duration_since(t0)
                                                >= std::time::Duration::from_millis(220)
                                        })
                                {
                                    act.dragged_while_held = true;
                                }
                                act.holding_initial_press = false;
                                if act.dragged_while_held {
                                    st.active = None;
                                    cancelled_this_event = true;
                                } else {
                                    st.active = Some(act);
                                }
                            } else {
                                st.active = Some(act);
                            }
                        }
                        iced::Event::Window(iced::window::Event::RedrawRequested(now)) => {
                            let t0 = *act.press_sim.get_or_insert(*now);
                            if act.holding_initial_press
                                && (now.saturating_duration_since(t0)
                                    >= std::time::Duration::from_millis(220)
                                    || act.press_wall.elapsed()
                                        >= std::time::Duration::from_millis(220))
                            {
                                act.dragged_while_held = true;
                            }
                            let dx = act.current.x - act.origin.x;
                            if dx.abs() >= DEADZONE {
                                if act.last_frame != Some(*now) {
                                    let dt = act
                                        .last_frame
                                        .map_or(0.0, |prev| {
                                            now.saturating_duration_since(prev).as_secs_f32()
                                        })
                                        .clamp(0.0, 0.25);
                                    if dt > 0.0 {
                                        step_dx = Some(dx.signum() * dx.abs().powf(SMOOTHNESS) * dt);
                                    }
                                    act.last_frame = Some(*now);
                                }
                                shell.request_redraw();
                            } else {
                                act.last_frame = None;
                            }
                            st.active = Some(act);
                        }
                        _ => {
                            st.active = Some(act);
                        }
                    }
                }
            }
        }

        if let Some(dx) = step_dx {
            let mut op = ScrollImmediateChildX { dx, applied: false };
            self.child.operate(
                &mut tree.children[0],
                layout,
                viewport,
                renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            shell.invalidate_layout();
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

        if !shell.is_event_captured()
            && !cancelled_this_event
            && matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                    iced::mouse::Button::Middle
                ))
            )
            && cursor.is_over(layout.bounds())
        {
            let st = tree.state.downcast_mut::<MediaHScrollAutoState>();
            if st.active.is_none()
                && let Some(origin) = st.latest_window_cursor.or_else(|| cursor.position())
            {
                st.active = Some(ActiveMediaHAutoScroll {
                    origin,
                    current: origin,
                    start_epoch: current_iced_autoscroll_cancel_epoch(),
                    press_wall: Instant::now(),
                    press_sim: None,
                    last_frame: None,
                    holding_initial_press: true,
                    dragged_while_held: false,
                });
                shell.request_redraw();
            }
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
        self.child
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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

pub(crate) struct MediaInteractiveArea<'a, Message> {
    pub(crate) child: iced::Element<'a, Message>,
    pub(crate) initial_modifiers: iced::keyboard::Modifiers,
    pub(crate) reserve_middle_for_autoscroll: bool,
    pub(crate) on_press: Option<Message>,
    pub(crate) on_shift_press: Option<Message>,
    pub(crate) on_secondary_press: Option<Message>,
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
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Middle))
                if self.reserve_middle_for_autoscroll && cursor.is_over(layout.bounds()) =>
            {
                ICED_MIDDLE_OVER_FULL_RES_MEDIA.with(|c| c.set(true));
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
    corner_badge: Option<String>,
    expansion_mode: MediaExpansionMode,
    max_thumbnail_box: f32,
    max_inner_width: f32,
    max_expanded_height: f32,
    col_gap: f32,
    font_scale: f32,
    extra_min_text_width: f32,
    image_scaling_mode: ImageScalingMode,
    scale_factor: f32,
    smooth_wheel_scrolling: bool,
    for_screenshot: bool,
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
            corner_badge: None,
            expansion_mode: MediaExpansionMode::Thumbnail,
            max_thumbnail_box: 125.0,
            max_inner_width: 700.0,
            max_expanded_height: 560.0,
            col_gap: 12.0,
            font_scale: 1.0,
            extra_min_text_width: 0.0,
            image_scaling_mode: ImageScalingMode::TiledCpu,
            scale_factor: 1.0,
            smooth_wheel_scrolling: false,
            for_screenshot: false,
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

    /// Creates a [`CardMedia`] pre-tagged with per-attachment widget/scroll IDs for multi-media
    /// cards (`attachment_idx == 0` delegates to [`Self::for_item`]).
    pub fn for_item_attachment(item_key: u64, attachment_idx: usize) -> Self {
        if attachment_idx == 0 {
            Self::for_item(item_key)
        } else {
            let safe = scry_core::clamp_stream_item_key(item_key);
            Self::new()
                .id(iced::widget::Id::from(format!(
                    "vs_media_{safe}_{attachment_idx}"
                )))
                .zoom_button_id(iced::widget::Id::from(format!(
                    "vs_media_zoom_{safe}_{attachment_idx}"
                )))
                .hscroll_id(iced::widget::Id::from(format!(
                    "vs_media_hscroll_{safe}_{attachment_idx}"
                )))
        }
    }

    /// Creates a turnkey [`CardMedia`] wired to `stream`'s [`MediaExpansionMode`] (`Thumbnail`,
    /// `Fit`, `FullResolution`), [`crate::virtual_stream::VirtualStreamMessage::ToggleMedia`], and
    /// [`crate::virtual_stream::VirtualStreamMessage::ToggleMediaZoom`].
    pub fn for_stream_item<SubKey: Clone + Eq + std::hash::Hash>(
        stream: &scry_core::VirtualStream<SubKey>,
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

    /// Optional bottom-left corner overlay pill for collapsed image/GIF thumbnails (e.g. `"🔊"`
    /// for Soundpost attachments).
    pub fn corner_badge(mut self, badge: Option<String>) -> Self {
        self.corner_badge = badge.filter(|s| !s.trim().is_empty());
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
        self.max_expanded_height = max_expanded_height.max(120.0);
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

    pub fn smooth_wheel_scrolling(mut self, smooth: bool) -> Self {
        self.smooth_wheel_scrolling = smooth;
        self
    }

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
        self
    }

    /// Applies `image_scaling_mode`, HiDPI `scale_factor`, `smooth_wheel_scrolling`, and keyboard
    /// `modifiers` from [`crate::plugin::PluginViewContext`].
    pub fn view_context(self, ctx: &crate::plugin::PluginViewContext<'_>) -> Self {
        self.image_scaling_mode(ctx.image_scaling_mode)
            .scale_factor(ctx.scale_factor)
            .smooth_wheel_scrolling(ctx.smooth_wheel_scrolling)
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
                extra_height: 0.0,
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
        use iced::widget::{container, image, text};
        use crate::expanded_media::{
            ExpandedMediaKind, ExpandedMediaParams, build_expanded_media, wrap_interactive,
        };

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

        let is_video = matches!(self.kind, CardMediaKind::Video { .. });
        let is_expanded = self.expansion_mode.is_expanded();
        let (ow, oh) = resolved_dims.unwrap_or((125, 125));
        let avail_w = self.max_inner_width.max(120.0);
        let avail_h = self.max_expanded_height.max(120.0);
        let mut is_full_res_active = false;

        let build_placeholder = |w: f32, h: f32, label: &'static str| -> iced::Element<'a, Message> {
            container(text(label).size(11).color(p.text_muted))
                .width(Length::Fixed(w))
                .height(Length::Fixed(h))
                .center_x(Length::Fixed(w))
                .center_y(Length::Fixed(h))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.border_subtle,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed()
        };

        let media_inner: iced::Element<'a, Message> = match &self.kind {
            CardMediaKind::Video { badge_label } => {
                let thumb_el: iced::Element<'a, Message> = if let Some(ref tk) = self.thumbnail_key
                {
                    let handle = if self.for_screenshot {
                        cache.resolve_handle(tk.clone())
                    } else {
                        cache.resolve_handle_nonblocking(tk.clone())
                    };
                    if handle_pixel_dimensions(&handle).is_some() {
                        image(handle)
                            .width(Length::Fixed(thumb_px_w))
                            .height(Length::Fixed(thumb_px_h))
                            .content_fit(iced::ContentFit::Contain)
                            .border_radius(4.0)
                            .boxed()
                    } else {
                        build_placeholder(thumb_px_w, thumb_px_h, "▶ Video")
                    }
                } else {
                    build_placeholder(thumb_px_w, thumb_px_h, "▶ Video")
                };
                let lbl = if badge_label.is_empty() {
                    "▶ VIDEO".to_string()
                } else {
                    badge_label.clone()
                };
                let pill = container(
                    text(lbl)
                        .size(10)
                        .color(p.text_primary)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding([2, 6])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(
                        iced::Color {
                            a: 0.88,
                            ..p.bg_surface
                        }
                        .into(),
                    ),
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });
                let overlay = container(pill)
                    .padding(6)
                    .width(Length::Fixed(thumb_px_w))
                    .height(Length::Fixed(thumb_px_h))
                    .align_x(iced::alignment::Horizontal::Left)
                    .align_y(iced::alignment::Vertical::Bottom)
                    .clip(true)
                    .boxed();
                let stacked = iced::widget::Stack::with_children(vec![thumb_el, overlay])
                    .width(Length::Fixed(thumb_px_w))
                    .height(Length::Fixed(thumb_px_h))
                    .boxed();
                wrap_interactive(
                    stacked,
                    initial_mods,
                    false,
                    self.on_toggle.clone(),
                    None,
                    self.on_secondary_press.clone(),
                )
            }
            CardMediaKind::AnimatedGif | CardMediaKind::StaticImage if is_expanded => {
                let expanded_kind = if matches!(self.kind, CardMediaKind::AnimatedGif) {
                    ExpandedMediaKind::AnimatedGif
                } else {
                    ExpandedMediaKind::StaticImage
                };
                let built = build_expanded_media(
                    ExpandedMediaParams {
                        tab_id: None,
                        kind: expanded_kind,
                        thumbnail_key: self.thumbnail_key,
                        full_key: self.full_key,
                        resolved_dims,
                        fallback_dims: (125, 125),
                        avail_w,
                        avail_h,
                        is_full_resolution_requested: self.expansion_mode.is_full_resolution(),
                        needs_horizontal_scroll: (ow as f32) > avail_w + 0.5,
                        hscroll_width: Length::Fill,
                        overlay_width: Length::Fill,
                        overlay_height: Length::Fill,
                        zoom_button_id: self.zoom_button_id,
                        hscroll_id: self.hscroll_id,
                        scaling_mode: self.image_scaling_mode,
                        scale_factor: self.scale_factor,
                        smooth_wheel_scrolling: self.smooth_wheel_scrolling,
                        initial_modifiers: initial_mods,
                        for_screenshot: self.for_screenshot,
                        sync_small_thumbnail_preview: true,
                        on_press: self.on_toggle,
                        on_toggle_zoom: self.on_toggle_zoom,
                        on_secondary_press: self.on_secondary_press,
                    },
                    cache,
                    &p,
                );
                is_full_res_active = built.is_full_res_active;
                built.element
            }
            CardMediaKind::AnimatedGif | CardMediaKind::StaticImage => {
                let shift_zoom = matches!(self.kind, CardMediaKind::StaticImage)
                    .then(|| self.on_toggle_zoom.clone())
                    .flatten();
                let thumb_el: iced::Element<'a, Message> = if let Some(ref tk) = self.thumbnail_key
                {
                    let handle = if self.for_screenshot {
                        cache.resolve_handle(tk.clone())
                    } else {
                        cache.resolve_handle_nonblocking(tk.clone())
                    };
                    if let Some((hw, hh)) = handle_pixel_dimensions(&handle) {
                        let (src_w, src_h) = cache
                            .resolve_full_dimensions(tk.clone())
                            .unwrap_or((hw, hh));
                        let eff_sf = scry_core::clamp_display_scale_factor(self.scale_factor);
                        let is_oversized_static = matches!(self.kind, CardMediaKind::StaticImage)
                            && self.image_scaling_mode == ImageScalingMode::TiledCpu
                            && scry_core::is_oversized_static_thumbnail(
                                src_w, src_h, thumb_px_w, thumb_px_h, eff_sf,
                            );
                        if is_oversized_static {
                            AspectFittedImage::new(handle, thumb_px_w, Some(thumb_px_h))
                                .natural_size(Some((src_w, src_h)))
                                .media_source(
                                    cache,
                                    tk.clone(),
                                    ImageScalingMode::TiledCpu,
                                    eff_sf,
                                )
                                .boxed()
                        } else {
                            image(handle)
                                .width(Length::Fixed(thumb_px_w))
                                .height(Length::Fixed(thumb_px_h))
                                .content_fit(iced::ContentFit::Contain)
                                .boxed()
                        }
                    } else {
                        build_placeholder(thumb_px_w, thumb_px_h, "📷 Loading...")
                    }
                } else {
                    build_placeholder(thumb_px_w, thumb_px_h, "📷 Loading...")
                };
                let base_el = if let Some(ref badge) = self.corner_badge {
                    let pill = container(
                        text(badge.clone())
                            .size(10)
                            .color(p.text_primary)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding([1, 5])
                    .style(move |_theme| container::Style {
                        background: Some(
                            iced::Color {
                                a: 0.85,
                                ..p.bg_surface
                            }
                            .into(),
                        ),
                        border: iced::Border {
                            color: p.border_subtle,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    });
                    let overlay = container(pill)
                        .padding(4)
                        .width(Length::Fixed(thumb_px_w))
                        .height(Length::Fixed(thumb_px_h))
                        .align_x(iced::alignment::Horizontal::Left)
                        .align_y(iced::alignment::Vertical::Bottom)
                        .clip(true)
                        .boxed();
                    iced::widget::Stack::with_children(vec![thumb_el, overlay])
                        .width(Length::Fixed(thumb_px_w))
                        .height(Length::Fixed(thumb_px_h))
                        .boxed()
                } else {
                    thumb_el
                };
                wrap_interactive(
                    base_el,
                    initial_mods,
                    false,
                    self.on_toggle,
                    shift_zoom,
                    self.on_secondary_press,
                )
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
        let pub_dir = scry_core::TestSandbox::new("scry_iced_media_test");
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
        let sandbox = scry_core::TestSandbox::new("scry_iced_header_probe_test");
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
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia headless renderer");

        let sandbox = scry_core::TestSandbox::new("scry_iced_progressive_tiled_test");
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
        let wakeup = tokio::time::timeout(Duration::from_secs(30), completion_stream.next())
            .await
            .expect("worker completion wakeup timed out");
        assert_eq!(wakeup, Some(()));
        assert!(cache.wait_for_background_idle(Duration::from_secs(30)));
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
        assert!(cache.wait_for_background_idle(Duration::from_secs(30)));
        assert!(cache.has_cached_tiled_render(&key, 1200, 800));
        assert_eq!(cache.cached_tiled_render_count_for(&key), 1);

        // Queue 10 rapid resize widths for the same MediaKey
        let widths = [600u32, 620, 640, 660, 680, 700, 720, 740, 760, 780];
        for w in widths {
            let h = (w * 2) / 3;
            assert!(cache.peek_or_enqueue_tiled_cpu(&key, w, h).is_none());
        }

        assert!(cache.wait_for_background_idle(Duration::from_secs(30)));
        assert!(
            cache.has_cached_tiled_render(&key, 780, 520),
            "Final coalesced size (780, 520) must be rendered"
        );
        assert!(
            !cache.has_cached_tiled_render(&key, 1200, 800),
            "Superseded (1200, 800) tile render must be pruned once (780, 520) completes"
        );
        assert_eq!(
            cache.cached_tiled_render_count_for(&key),
            1,
            "All 9 intermediate drag-resize widths must coalesce onto the single final (780, 520) size"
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
        assert!(cache.wait_for_background_idle(Duration::from_secs(30)));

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

    #[tokio::test]
    async fn test_progressive_async_expanded_survives_invalidation_without_stretched_thumbnail() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout;
        use iced::advanced::renderer::{self, Headless};
        use iced::advanced::widget::tree::Tree;
        use iced::{Rectangle, Size};

        let mut renderer = <iced::Renderer as Headless>::new(
            renderer::Settings::default(),
            Some("vello-cpu"),
        )
        .await
        .expect("tiny-skia headless renderer");

        let sandbox = scry_core::TestSandbox::new("repro_progressive_async_thumb_fallback");
        let thumb_path = sandbox.join("thumb_red.png");
        let full_path = sandbox.join("full_green_800x600.png");
        std::fs::write(&thumb_path, encode_test_png(120, 80, [220, 30, 30, 255]))
            .expect("write thumb");
        std::fs::write(&full_path, encode_test_png(800, 600, [30, 220, 30, 255]))
            .expect("write full");

        let thumb_key = MediaKey::from(thumb_path.as_path());
        let full_key = MediaKey::from(full_path.as_path());

        let viewport = Rectangle::with_size(Size::new(800.0, 600.0));
        let style = iced::advanced::renderer::Style {
            text_color: iced::Color::WHITE,
        };

        let render_center = |renderer: &mut iced::Renderer,
                             cache: &MediaCache,
                             mode: ImageScalingMode|
         -> [u8; 3] {
            let built = CardMedia::<()>::for_item(1)
                .thumbnail(thumb_key.clone())
                .full_media(full_key.clone())
                .thumbnail_dims(Some((120, 80)))
                .natural_dims(Some((800, 600)))
                .expanded(true)
                .image_scaling_mode(mode)
                .scale_factor(1.0)
                .layout_bounds(800.0, 600.0)
                .build(cache, &crate::theme::DARK_PALETTE);
            let mut el = built.element;
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            el.layout(
                &mut tree,
                renderer,
                &layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0)),
            );
            <iced::Renderer as iced::advanced::Renderer>::reset(renderer, viewport);
            el.draw(
                &tree,
                renderer,
                &iced::Theme::Dark,
                &style,
                iced::advanced::Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &viewport,
            );
            let rgba = renderer.screenshot(Size::new(800, 600), 1.0, iced::Color::BLACK);
            let idx = (300 * 800 + 400) * 4;
            [rgba[idx], rgba[idx + 1], rgba[idx + 2]]
        };

        for mode in [ImageScalingMode::TiledCpu, ImageScalingMode::DirectGpu] {
            let cache = MediaCache::new();
            cache.set_progressive_async(true);
            let _ = cache.resolve_handle(thumb_key.clone());

            // Frame 1: triggers progressive load
            let _f1 = render_center(&mut renderer, &cache, mode);
            assert!(cache.wait_for_background_idle(Duration::from_secs(30)));

            // Frame 2: MUST be GREEN (full original)
            let f2 = render_center(&mut renderer, &cache, mode);
            assert!(
                f2[1] > 180 && f2[0] < 80,
                "[{mode:?}] Frame 2 expected GREEN full original, got {f2:?}"
            );

            // Simulate handle cache clear (e.g. MAX_CACHED_IMAGE_HANDLES overflow during thread refresh)
            // OR invalidate_handle(full_key)
            cache.invalidate_handle(full_key.clone());

            // Frame 3: render again after eviction -> wait for any background decode -> Frame 4
            let _f3 = render_center(&mut renderer, &cache, mode);
            assert!(cache.wait_for_background_idle(Duration::from_secs(30)));
            let f4 = render_center(&mut renderer, &cache, mode);
            assert!(
                f4[1] > 180 && f4[0] < 80,
                "[{mode:?}] BUG REPRODUCED: Frame 4 stuck on stretched RED thumbnail ({f4:?}) instead of GREEN full original!"
            );
        }
    }

    #[test]
    fn test_nonblocking_preview_decode_enqueues_worker_and_wakes_completion_subscription() {
        let sandbox = scry_core::TestSandbox::new("nonblocking_preview_decode");
        let img_path = sandbox.path().join("preview_async.png");
        let img = image::RgbaImage::from_pixel(64, 48, image::Rgba([20, 180, 90, 255]));
        img.save(&img_path).expect("save preview png");
        let key = MediaKey::Disk(img_path);

        let cache = MediaCache::new();
        // Frame 1: cold miss returns transparent placeholder without blocking on decode
        let first = cache.resolve_handle_nonblocking(key.clone());
        assert_eq!(
            handle_pixel_dimensions(&first),
            None,
            "cold resolve_handle_nonblocking must return placeholder and defer decode to worker"
        );
        assert!(cache.wait_for_background_idle(Duration::from_secs(10)));

        // Frame 2: background worker populated MediaStore preview_lru -> immediate hit
        let second = cache.resolve_handle_nonblocking(key.clone());
        assert_eq!(
            handle_pixel_dimensions(&second),
            Some((64, 48)),
            "after background worker completes, resolve_handle_nonblocking must return decoded handle"
        );

        // Ephemeral capture scope (offscreen screenshots) must still decode synchronously
        let capture_cache = MediaCache::from_store(cache.store().without_progressive_async());
        let sync_h = capture_cache.resolve_handle_nonblocking(key);
        assert_eq!(
            handle_pixel_dimensions(&sync_h),
            Some((64, 48)),
            "offscreen capture scope must resolve preview handles synchronously"
        );
    }

    #[test]
    fn test_aspect_fitted_image_invalidates_layout_when_fallback_swaps_to_decoded_handle_without_natural_dims()
    {
        use iced::Widget as _;
        use iced::advanced::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;

        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as Headless>::new(
                iced::advanced::renderer::Settings::default(),
                Some("vello-cpu"),
            ),
        )
        .expect("vello-cpu renderer");

        let limits = Limits::new(iced::Size::ZERO, iced::Size::new(600.0, 500.0));
        let mut w1: iced::Element<'_, ()> = AspectFittedImage::new(
            fallback_transparent_handle(),
            600.0,
            Some(500.0),
        )
        .boxed();
        let mut tree = iced::advanced::widget::Tree::new(&w1);
        tree.diff(&mut w1);
        w1.layout(&mut tree, &renderer, &limits);
        let fallback_size = tree.size;
        assert!(fallback_size.width > 0.0 && fallback_size.height > 0.0);

        let decoded_handle =
            iced::widget::image::Handle::from_rgba(320, 240, vec![255u8; 320 * 240 * 4]);
        let mut w2: iced::Element<'_, ()> = AspectFittedImage::new(
            decoded_handle,
            600.0,
            Some(500.0),
        )
        .boxed();
        tree.diff(&mut w2);
        assert_eq!(
            tree.size,
            iced::Size::ZERO,
            "AspectFittedImage::diff must zero cached tree.size when natural_size is None and handle dims change"
        );
        w2.layout(&mut tree, &renderer, &limits);
        assert!(
            (tree.size.width - 320.0).abs() < 1.0 && (tree.size.height - 240.0).abs() < 1.0,
            "expected 320x240 layout after decode, got {:?}",
            tree.size
        );
    }
}
