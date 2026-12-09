//! Multi-tile `CardMediaGrid` (`1`, `1×2`, `1+2`, `2×2`) for `scry-iced` `UniversalCard`,
//! supporting `▶ VIDEO` / `▶ GIF` badges, sensitive-thumbnail pixel blur until activated, and
//! per-tile `SubKey` inline `Thumbnail ↔ Fit ↔ FullResolution` (`1:1`) expansion.

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridLayout, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind,
    CardMediaTileLayout, CardMediaTileSpec, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, ImageScalingMode, MAX_CARD_MEDIA_GRID_TILES,
    MediaExpansionMode, MediaKey, clamp_stream_item_key, compute_card_media_grid_layout,
    is_expanded_image_oversized,
};
use scry_runtime::DecodedRgbaBuffer;
use iced::widget::{Id, Stack, button, column, container, image, row, scrollable, text};
use iced::{Alignment, Color, ContentFit, Element, Length, Widget};

use crate::media::{
    AspectFittedImage, MAX_SYNC_RGBA_PIXELS, MediaCache, MediaHorizontalAutoScroller,
    MediaInteractiveArea, fallback_transparent_handle, handle_pixel_dimensions,
};
use crate::theme::AppPalette;

/// Canonical widget [`Id`] for tile `tile_idx` (`0..4`) inside stream item `item_key`.
pub fn stream_media_tile_id(item_key: u64, tile_idx: usize) -> Id {
    Id::from(format!(
        "vs_media_{}_{}",
        clamp_stream_item_key(item_key),
        tile_idx
    ))
}

/// Canonical widget [`Id`] for tile `tile_idx`'s `[1:1]` / `[Fit]` zoom button.
pub fn stream_media_tile_zoom_id(item_key: u64, tile_idx: usize) -> Id {
    Id::from(format!(
        "vs_media_zoom_{}_{}",
        clamp_stream_item_key(item_key),
        tile_idx
    ))
}

/// Canonical widget [`Id`] for tile `tile_idx`'s `1:1` horizontal `Scrollable`.
pub fn stream_media_tile_hscroll_id(item_key: u64, tile_idx: usize) -> Id {
    Id::from(format!(
        "vs_media_hscroll_{}_{}",
        clamp_stream_item_key(item_key),
        tile_idx
    ))
}

const BLUR_DIM: u32 = 16;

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
    let mut out = vec![0u8; (BLUR_DIM as usize) * (BLUR_DIM as usize) * 4];
    for by in 0..BLUR_DIM {
        let y0 = ((by * sh) / BLUR_DIM).min(sh - 1);
        let y1 = ((((by + 1) * sh) / BLUR_DIM).max(y0 + 1)).min(sh);
        for bx in 0..BLUR_DIM {
            let x0 = ((bx * sw) / BLUR_DIM).min(sw - 1);
            let x1 = ((((bx + 1) * sw) / BLUR_DIM).max(x0 + 1)).min(sw);
            let step_x = ((x1 - x0) / 4).max(1);
            let step_y = ((y1 - y0) / 4).max(1);
            let mut r_acc = 0u32;
            let mut g_acc = 0u32;
            let mut b_acc = 0u32;
            let mut count = 0u32;
            let mut sy = y0;
            while sy < y1 {
                let mut sx = x0;
                while sx < x1 {
                    let idx = ((sy as usize) * (sw as usize) + (sx as usize)) * 4;
                    if idx + 3 < src.len() {
                        r_acc += u32::from(src[idx]);
                        g_acc += u32::from(src[idx + 1]);
                        b_acc += u32::from(src[idx + 2]);
                        count += 1;
                    }
                    sx = sx.saturating_add(step_x);
                }
                sy = sy.saturating_add(step_y);
            }
            let denom = count.max(1);
            let dst = ((by * BLUR_DIM + bx) as usize) * 4;
            out[dst] = (((r_acc / denom) as u8) / 2).saturating_add(sr / 2);
            out[dst + 1] = (((g_acc / denom) as u8) / 2).saturating_add(sg / 2);
            out[dst + 2] = (((b_acc / denom) as u8) / 2).saturating_add(sb / 2);
            out[dst + 3] = 255;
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

/// Builder for a single tile (`0..4`) inside [`CardMediaGrid`].
#[derive(Debug, Clone)]
pub struct CardMediaGridTile<Message> {
    tile_id: Option<Id>,
    zoom_button_id: Option<Id>,
    hscroll_id: Option<Id>,
    thumbnail_key: Option<MediaKey>,
    full_key: Option<MediaKey>,
    thumbnail_dims: Option<(u32, u32)>,
    natural_dims: Option<(u32, u32)>,
    kind: CardMediaTileKind,
    badge_override: Option<String>,
    expansion_mode: MediaExpansionMode,
    sensitive_blurred: bool,
    is_sub_focused: bool,
    on_press: Option<Message>,
    on_toggle_zoom: Option<Message>,
    on_reveal_sensitive: Option<Message>,
    on_secondary_press: Option<Message>,
}

impl<Message> Default for CardMediaGridTile<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> CardMediaGridTile<Message> {
    pub fn new() -> Self {
        Self {
            tile_id: None,
            zoom_button_id: None,
            hscroll_id: None,
            thumbnail_key: None,
            full_key: None,
            thumbnail_dims: None,
            natural_dims: None,
            kind: CardMediaTileKind::Image,
            badge_override: None,
            expansion_mode: MediaExpansionMode::Thumbnail,
            sensitive_blurred: false,
            is_sub_focused: false,
            on_press: None,
            on_toggle_zoom: None,
            on_reveal_sensitive: None,
            on_secondary_press: None,
        }
    }

    pub fn for_item_tile(item_key: u64, tile_idx: usize) -> Self {
        Self::new()
            .id(stream_media_tile_id(item_key, tile_idx))
            .zoom_button_id(stream_media_tile_zoom_id(item_key, tile_idx))
            .hscroll_id(stream_media_tile_hscroll_id(item_key, tile_idx))
    }

    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.tile_id = Some(id.into());
        self
    }

    pub fn zoom_button_id(mut self, id: impl Into<Id>) -> Self {
        self.zoom_button_id = Some(id.into());
        self
    }

    pub fn hscroll_id(mut self, id: impl Into<Id>) -> Self {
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

    pub fn kind(mut self, kind: CardMediaTileKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn badge_label(mut self, label: impl Into<String>) -> Self {
        self.badge_override = Some(label.into());
        self
    }

    pub fn expansion_mode(mut self, mode: MediaExpansionMode) -> Self {
        self.expansion_mode = mode;
        self
    }

    pub fn sensitive_blurred(mut self, blurred: bool) -> Self {
        self.sensitive_blurred = blurred;
        self
    }

    pub fn sub_focused(mut self, focused: bool) -> Self {
        self.is_sub_focused = focused;
        self
    }

    pub fn on_press(mut self, msg: Message) -> Self {
        self.on_press = Some(msg);
        self
    }

    pub fn on_press_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_press = msg;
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

    pub fn on_reveal_sensitive(mut self, msg: Message) -> Self {
        self.on_reveal_sensitive = Some(msg);
        self
    }

    pub fn on_reveal_sensitive_maybe(mut self, msg: Option<Message>) -> Self {
        self.on_reveal_sensitive = msg;
        self
    }

    pub fn on_secondary_press(mut self, msg: Message) -> Self {
        self.on_secondary_press = Some(msg);
        self
    }

    fn resolve_natural_dims(&self, cache: &MediaCache) -> Option<(u32, u32)> {
        if let Some(dims) = self.natural_dims {
            return Some(dims);
        }
        if let Some(ref fk) = self.full_key
            && let Some(dims) = cache.store().resolve_full_dimensions(fk)
        {
            return Some(dims);
        }
        if let Some(ref tk) = self.thumbnail_key
            && let Some(dims) = cache.store().resolve_full_dimensions(tk)
        {
            return Some(dims);
        }
        self.thumbnail_dims
    }

    fn to_tile_spec(&self, cache: &MediaCache) -> CardMediaTileSpec {
        let full_ready = matches!(self.kind, CardMediaTileKind::Image)
            && self
                .full_key
                .as_ref()
                .is_some_and(|fk| cache.store().is_media_available(fk.clone()));
        CardMediaTileSpec {
            kind: self.kind,
            thumb_dims: self.thumbnail_dims,
            natural_dims: self.resolve_natural_dims(cache),
            expansion_mode: self.expansion_mode,
            full_ready,
            sensitive_blurred: self.sensitive_blurred,
        }
    }
}

/// Output of [`CardMediaGrid::build`], ready to attach via [`crate::universal_card::UniversalCard::card_media_grid`].
pub struct BuiltCardMediaGrid<'a, Message> {
    pub element: Element<'a, Message>,
    pub spec: CardMediaSpec,
    pub layout: CardMediaGridLayout,
    pub after_body: bool,
}

/// Multi-tile (`1`, `1×2`, `1+2`, `2×2`) attachment grid builder for `scry-iced`.
#[derive(Debug, Clone)]
pub struct CardMediaGrid<Message> {
    grid_id: Option<Id>,
    tiles: Vec<CardMediaGridTile<Message>>,
    max_inner_width: f32,
    max_grid_height: f32,
    max_expanded_height: f32,
    gap: f32,
    after_body: bool,
    image_scaling_mode: ImageScalingMode,
    scale_factor: f32,
    smooth_wheel_scrolling: bool,
    modifiers: iced::keyboard::Modifiers,
    for_screenshot: bool,
}

impl<Message> Default for CardMediaGrid<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> CardMediaGrid<Message> {
    pub fn new() -> Self {
        Self {
            grid_id: None,
            tiles: Vec::new(),
            max_inner_width: 700.0,
            max_grid_height: DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
            max_expanded_height: 560.0,
            gap: CARD_MEDIA_GRID_GAP,
            after_body: false,
            image_scaling_mode: ImageScalingMode::TiledCpu,
            scale_factor: 1.0,
            smooth_wheel_scrolling: false,
            modifiers: iced::keyboard::Modifiers::empty(),
            for_screenshot: false,
        }
    }

    pub fn for_item(item_key: u64) -> Self {
        Self::new().id(Id::from(format!(
            "vs_media_grid_{}",
            clamp_stream_item_key(item_key)
        )))
    }

    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.grid_id = Some(id.into());
        self
    }

    pub fn push_tile(mut self, tile: CardMediaGridTile<Message>) -> Self {
        if self.tiles.len() < MAX_CARD_MEDIA_GRID_TILES {
            self.tiles.push(tile);
        }
        self
    }

    pub fn tiles(mut self, iter: impl IntoIterator<Item = CardMediaGridTile<Message>>) -> Self {
        for tile in iter {
            if self.tiles.len() >= MAX_CARD_MEDIA_GRID_TILES {
                break;
            }
            self.tiles.push(tile);
        }
        self
    }

    pub fn layout_bounds(mut self, max_inner_width: f32, max_expanded_height: f32) -> Self {
        self.max_inner_width = max_inner_width.max(120.0);
        self.max_expanded_height = max_expanded_height.max(120.0);
        self
    }

    pub fn max_grid_height(mut self, max_grid_height: f32) -> Self {
        self.max_grid_height = max_grid_height.max(90.0);
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap.max(0.0);
        self
    }

    pub fn after_body(mut self, after_body: bool) -> Self {
        self.after_body = after_body;
        self
    }

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
        self
    }

    pub fn view_context(mut self, ctx: &crate::plugin::PluginViewContext<'_>) -> Self {
        self.image_scaling_mode = ctx.image_scaling_mode;
        self.scale_factor = if ctx.scale_factor.is_finite() && ctx.scale_factor > 0.0 {
            ctx.scale_factor.clamp(0.25, 8.0)
        } else {
            1.0
        };
        self.smooth_wheel_scrolling = ctx.smooth_wheel_scrolling;
        self.modifiers = ctx.modifiers;
        self
    }

    pub fn to_grid_spec(&self, cache: &MediaCache) -> CardMediaGridSpec {
        let specs: Vec<CardMediaTileSpec> = self
            .tiles
            .iter()
            .take(MAX_CARD_MEDIA_GRID_TILES)
            .map(|t| t.to_tile_spec(cache))
            .collect();
        CardMediaGridSpec::from_slice(&specs)
            .with_gap(self.gap)
            .with_max_grid_height(self.max_grid_height)
            .with_max_expanded_height(self.max_expanded_height)
            .with_scrollbar_allowance(HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE)
            .with_after_body(self.after_body)
    }

    pub fn resolve_spec(&self, cache: &MediaCache) -> CardMediaSpec {
        if self.tiles.is_empty() {
            CardMediaSpec::None
        } else {
            CardMediaSpec::Grid(self.to_grid_spec(cache))
        }
    }

    pub fn build<'a>(
        self,
        cache: &MediaCache,
        palette: &AppPalette,
    ) -> BuiltCardMediaGrid<'a, Message>
    where
        Message: Clone + 'a,
    {
        let grid_spec = self.to_grid_spec(cache);
        let layout = compute_card_media_grid_layout(&grid_spec, self.max_inner_width);
        let spec = if grid_spec.tile_count == 0 {
            CardMediaSpec::None
        } else {
            CardMediaSpec::Grid(grid_spec)
        };
        let p = *palette;
        let gap = self.gap.max(0.0).round();
        let initial_mods = self.modifiers;
        let scaling_mode = self.image_scaling_mode;
        let scale_factor = self.scale_factor;
        let smooth_scroll = self.smooth_wheel_scrolling;
        let for_screenshot = self.for_screenshot;
        let avail_w = self.max_inner_width.max(120.0);
        let avail_h = self.max_expanded_height.max(120.0);

        let mut built_tiles: Vec<Element<'a, Message>> = Vec::with_capacity(self.tiles.len());
        for (idx, tile) in self
            .tiles
            .into_iter()
            .take(MAX_CARD_MEDIA_GRID_TILES)
            .enumerate()
        {
            let slot = layout.tiles[idx];
            built_tiles.push(build_single_grid_tile(
                tile,
                slot,
                cache,
                &p,
                avail_w,
                avail_h,
                scaling_mode,
                scale_factor,
                smooth_scroll,
                initial_mods,
                for_screenshot,
            ));
        }

        let inner_el: Element<'a, Message> = if built_tiles.is_empty() {
            iced::widget::Space::new().width(Length::Shrink).height(Length::Shrink).boxed()
        } else if layout.any_expanded {
            column(built_tiles).spacing(gap).boxed()
        } else {
            let mut iter = built_tiles.into_iter();
            match layout.tile_count {
                1 => iter
                    .next()
                    .unwrap_or_else(|| iced::widget::Space::new().boxed()),
                2 => {
                    let t0 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    let t1 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    row![t0, t1].spacing(gap).align_y(Alignment::Start).boxed()
                }
                3 => {
                    let t0 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    let t1 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    let t2 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    row![t0, column![t1, t2].spacing(gap)]
                        .spacing(gap)
                        .align_y(Alignment::Start)
                        .boxed()
                }
                _ => {
                    let t0 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    let t1 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    let t2 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    let t3 = iter
                        .next()
                        .unwrap_or_else(|| iced::widget::Space::new().boxed());
                    column![row![t0, t1].spacing(gap), row![t2, t3].spacing(gap)]
                        .spacing(gap)
                        .boxed()
                }
            }
        };

        let element = if let Some(gid) = self.grid_id {
            container(inner_el).id(gid).boxed()
        } else {
            inner_el
        };

        BuiltCardMediaGrid {
            element,
            spec,
            layout,
            after_body: self.after_body,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_single_grid_tile<'a, Message: Clone + 'a>(
    tile: CardMediaGridTile<Message>,
    slot: CardMediaTileLayout,
    cache: &MediaCache,
    p: &AppPalette,
    avail_w: f32,
    avail_h: f32,
    scaling_mode: ImageScalingMode,
    scale_factor: f32,
    smooth_wheel_scrolling: bool,
    initial_modifiers: iced::keyboard::Modifiers,
    for_screenshot: bool,
) -> Element<'a, Message> {
    let pal = *p;
    let wrap_interactive = |content: Element<'a, Message>,
                            reserve_middle: bool,
                            press_msg: Option<Message>,
                            shift_msg: Option<Message>,
                            sec_msg: Option<Message>|
     -> Element<'a, Message> {
        if !reserve_middle && press_msg.is_none() && shift_msg.is_none() && sec_msg.is_none() {
            return content;
        }
        MediaInteractiveArea {
            child: content,
            initial_modifiers,
            reserve_middle_for_autoscroll: reserve_middle,
            on_press: press_msg,
            on_shift_press: shift_msg,
            on_secondary_press: sec_msg,
        }
        .boxed()
    };

    let wrap_id = |el: Element<'a, Message>, tid: Option<Id>| -> Element<'a, Message> {
        if let Some(id) = tid {
            container(el).id(id).boxed()
        } else {
            el
        }
    };

    if tile.sensitive_blurred {
        let base_blur: Element<'a, Message> = if let Some(ref tk) = tile.thumbnail_key
            && let Some(buf) = cache.store().resolve_preview_buffer(tk)
        {
            let bh = downsample_blurred_rgba_16x16(&buf, pal.bg_surface.into_rgba8());
            image(bh)
                .width(Length::Fixed(slot.width))
                .height(Length::Fixed(slot.height))
                .content_fit(ContentFit::Cover)
                .border_radius(4.0)
                .boxed()
        } else {
            container(iced::widget::Space::new())
                .width(Length::Fixed(slot.width))
                .height(Length::Fixed(slot.height))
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
        .width(Length::Fixed(slot.width))
        .height(Length::Fixed(slot.height))
        .center_x(Length::Fixed(slot.width))
        .center_y(Length::Fixed(slot.height))
        .style(move |_theme| iced::widget::container::Style {
            background: Some(
                Color {
                    a: 0.84,
                    ..pal.bg_surface
                }
                .into(),
            ),
            border: iced::Border {
                color: if tile.is_sub_focused && !for_screenshot {
                    pal.accent
                } else {
                    pal.border_color
                },
                width: if tile.is_sub_focused && !for_screenshot {
                    2.0
                } else {
                    1.0
                },
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .boxed();

        let stacked = Stack::with_children(vec![base_blur, scrim])
            .width(Length::Fixed(slot.width))
            .height(Length::Fixed(slot.height))
            .boxed();
        let primary_msg = tile.on_reveal_sensitive.or(tile.on_press);
        let interactive = wrap_interactive(
            stacked,
            false,
            primary_msg,
            None,
            tile.on_secondary_press,
        );
        return wrap_id(interactive, tile.tile_id);
    }

    if slot.is_expanded_slot {
        let resolved_dims = tile.resolve_natural_dims(cache);
        if !for_screenshot
            && let Some(ref fk) = tile.full_key
            && Some(fk) != tile.thumbnail_key.as_ref()
        {
            cache.store().mark_expanded_visible(None, fk, resolved_dims);
        }
        let (ow, oh) = resolved_dims.unwrap_or((320, 240));
        let (handle, is_thumb_fallback) = if matches!(tile.kind, CardMediaTileKind::Gif)
            && let Some(ref fk) = tile.full_key
            && let Some(gif_h) = cache.gif_frame_handle(fk.clone())
        {
            (gif_h, false)
        } else if matches!(tile.kind, CardMediaTileKind::Image)
            && cache.is_progressive_async()
            && let Some(ref fk) = tile.full_key
        {
            if let Some(full_h) = cache.peek_cached_handle(fk) {
                (full_h, false)
            } else if cache.store().is_media_available(fk.clone()) {
                let preview_h = if let Some(ref tk) = tile.thumbnail_key {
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
                        cache.resolve_handle_nonblocking(tk.clone())
                    } else {
                        fallback_transparent_handle()
                    }
                } else {
                    fallback_transparent_handle()
                };
                (preview_h, false)
            } else if let Some(ref tk) = tile.thumbnail_key {
                (cache.resolve_handle_nonblocking(tk.clone()), true)
            } else {
                (fallback_transparent_handle(), true)
            }
        } else if let Some(ref fk) = tile.full_key {
            let full_h = cache.resolve_handle(fk.clone());
            if handle_pixel_dimensions(&full_h).is_some() {
                (full_h, false)
            } else if let Some(ref tk) = tile.thumbnail_key {
                (cache.resolve_handle(tk.clone()), true)
            } else {
                (fallback_transparent_handle(), true)
            }
        } else if let Some(ref tk) = tile.thumbnail_key {
            (cache.resolve_handle(tk.clone()), true)
        } else {
            (fallback_transparent_handle(), true)
        };

        let is_static_full_ready =
            matches!(tile.kind, CardMediaTileKind::Image) && !is_thumb_fallback;
        let is_oversized =
            is_static_full_ready && is_expanded_image_oversized(ow, oh, avail_w, avail_h);
        let is_full_res = slot.is_full_resolution_slot && is_static_full_ready;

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
        if is_static_full_ready && let Some(ref fk) = tile.full_key {
            img_widget =
                img_widget.media_source(cache, fk.clone(), scaling_mode, scale_factor);
        }

        let shift_zoom = (is_oversized || is_full_res)
            .then(|| tile.on_toggle_zoom.clone())
            .flatten();
        let interactive_img = wrap_interactive(
            img_widget.boxed(),
            is_full_res,
            tile.on_press,
            shift_zoom,
            tile.on_secondary_press,
        );

        let base_media: Element<'a, Message> = if is_full_res && slot.needs_horizontal_scroll {
            let mut hscroll = scrollable(interactive_img)
                .smooth_scroll(smooth_wheel_scrolling)
                .direction(iced::widget::scrollable::Direction::Horizontal(
                    iced::widget::scrollable::Scrollbar::new()
                        .width(8.0)
                        .scroller_width(8.0)
                        .spacing(4.0),
                ))
                .width(Length::Fixed(slot.width))
                .height(Length::Shrink);
            if let Some(hid) = tile.hscroll_id {
                hscroll = hscroll.id(hid);
            }
            MediaHorizontalAutoScroller {
                child: hscroll.boxed(),
            }
            .boxed()
        } else {
            interactive_img
        };

        let with_zoom = if !for_screenshot
            && (is_oversized || is_full_res)
            && let Some(zoom_msg) = tile.on_toggle_zoom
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
                    text_color: pal.text_primary,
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
            if let Some(zid) = tile.zoom_button_id {
                tight_btn = tight_btn.id(zid);
            }
            let overlay = container(tight_btn)
                .padding(6)
                .width(Length::Fixed(slot.width))
                .height(Length::Fixed(slot.height))
                .align_x(iced::alignment::Horizontal::Right)
                .align_y(iced::alignment::Vertical::Top)
                .boxed();
            Stack::with_children(vec![base_media, overlay]).boxed()
        } else {
            base_media
        };

        return wrap_id(with_zoom, tile.tile_id);
    }

    // Unexpanded tile (`1`, `1x2`, `1+2`, `2x2` thumbnail cell or unexpanded sibling)
    let base_thumb: Element<'a, Message> = if let Some(ref tk) = tile.thumbnail_key {
        let handle = cache.resolve_handle_nonblocking(tk.clone());
        if handle_pixel_dimensions(&handle).is_some() {
            image(handle)
                .width(Length::Fixed(slot.width))
                .height(Length::Fixed(slot.height))
                .content_fit(ContentFit::Cover)
                .border_radius(4.0)
                .boxed()
        } else {
            build_loading_tile_box(slot.width, slot.height, &pal)
        }
    } else {
        build_loading_tile_box(slot.width, slot.height, &pal)
    };

    let badge_text = tile
        .badge_override
        .clone()
        .or_else(|| tile.kind.default_badge_label().map(str::to_string));
    let show_sub_border = tile.is_sub_focused && !for_screenshot;

    let mut layers = vec![base_thumb];
    if let Some(lbl) = badge_text {
        let pill = container(
            text(lbl)
                .size(10)
                .color(pal.text_primary)
                .wrapping(text::Wrapping::None),
        )
        .padding([2, 6])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(
                Color {
                    a: 0.88,
                    ..pal.bg_surface
                }
                .into(),
            ),
            border: iced::Border {
                color: pal.accent,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });
        layers.push(
            container(pill)
                .padding(6)
                .width(Length::Fixed(slot.width))
                .height(Length::Fixed(slot.height))
                .align_x(iced::alignment::Horizontal::Left)
                .align_y(iced::alignment::Vertical::Bottom)
                .boxed(),
        );
    }
    if show_sub_border {
        layers.push(
            container(iced::widget::Space::new())
                .width(Length::Fixed(slot.width))
                .height(Length::Fixed(slot.height))
                .style(move |_theme| iced::widget::container::Style {
                    border: iced::Border {
                        color: pal.accent,
                        width: 2.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
        );
    }

    let tile_visual = if layers.len() == 1 {
        layers
            .pop()
            .unwrap_or_else(|| iced::widget::Space::new().boxed())
    } else {
        Stack::with_children(layers)
            .width(Length::Fixed(slot.width))
            .height(Length::Fixed(slot.height))
            .boxed()
    };

    let shift_zoom = matches!(tile.kind, CardMediaTileKind::Image)
        .then(|| tile.on_toggle_zoom)
        .flatten();
    let interactive = wrap_interactive(
        tile_visual,
        false,
        tile.on_press,
        shift_zoom,
        tile.on_secondary_press,
    );
    wrap_id(interactive, tile.tile_id)
}

fn build_loading_tile_box<'a, Message: 'a>(
    w: f32,
    h: f32,
    p: &AppPalette,
) -> Element<'a, Message> {
    let pal = *p;
    container(text("📷 Loading...").size(11).color(pal.text_muted))
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .center_x(Length::Fixed(w))
        .center_y(Length::Fixed(h))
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
}
