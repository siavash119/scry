//! Multi-tile `CardMediaGrid` (`1`, `1×2`, `1+2`, `2×2`) for `scry-iced` `UniversalCard`,
//! supporting `▶ VIDEO` / `▶ GIF` badges, sensitive-thumbnail pixel blur until activated, and
//! per-tile `SubKey` inline `Thumbnail ↔ Fit ↔ FullResolution` (`1:1`) expansion.

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridLayout, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind,
    CardMediaTileLayout, CardMediaTileSpec, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, ImageScalingMode, MAX_CARD_MEDIA_GRID_TILES,
    MediaExpansionMode, MediaKey, clamp_stream_item_key, compute_card_media_grid_layout,
};
use iced::widget::{Id, Stack, column, container, image, row, text};
use iced::{Alignment, Color, ContentFit, Element, Length, Widget};

pub use crate::expanded_media::blur_rgba_box;
use crate::expanded_media::{
    ExpandedMediaKind, ExpandedMediaParams, SensitiveBlurParams, build_expanded_media,
    build_sensitive_blurred_tile, wrap_id, wrap_interactive,
};
use crate::media::{MediaCache, handle_pixel_dimensions};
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
    tab_id: Option<scry_core::TabId>,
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
            tab_id: None,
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

    pub fn tab_id(mut self, tab_id: Option<scry_core::TabId>) -> Self {
        self.tab_id = tab_id;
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

    pub fn image_scaling_mode(mut self, mode: ImageScalingMode) -> Self {
        self.image_scaling_mode = mode;
        self
    }

    pub fn scale_factor(mut self, scale_factor: f32) -> Self {
        self.scale_factor = scry_core::clamp_display_scale_factor(scale_factor);
        self
    }

    pub fn smooth_wheel_scrolling(mut self, smooth: bool) -> Self {
        self.smooth_wheel_scrolling = smooth;
        self
    }

    pub fn modifiers(mut self, modifiers: iced::keyboard::Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    pub fn view_context(mut self, ctx: &crate::plugin::PluginViewContext<'_>) -> Self {
        self.image_scaling_mode = ctx.image_scaling_mode;
        self.scale_factor = scry_core::clamp_display_scale_factor(ctx.scale_factor);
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
                self.tab_id,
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
    tab_id: Option<scry_core::TabId>,
) -> Element<'a, Message> {
    let pal = *p;

    if tile.sensitive_blurred {
        let primary_msg = tile.on_reveal_sensitive.or(tile.on_press);
        return build_sensitive_blurred_tile(
            SensitiveBlurParams {
                thumbnail_key: tile.thumbnail_key,
                width: slot.width,
                height: slot.height,
                is_sub_focused: tile.is_sub_focused,
                for_screenshot,
                initial_modifiers,
                tile_id: tile.tile_id,
                on_press: primary_msg,
                on_secondary_press: tile.on_secondary_press,
            },
            cache,
            &pal,
        );
    }

    if slot.is_expanded_slot {
        let resolved_dims = tile.resolve_natural_dims(cache);
        let expanded_kind = if matches!(tile.kind, CardMediaTileKind::Gif) {
            ExpandedMediaKind::AnimatedGif
        } else {
            ExpandedMediaKind::StaticImage
        };
        let built = build_expanded_media(
            ExpandedMediaParams {
                tab_id,
                kind: expanded_kind,
                thumbnail_key: tile.thumbnail_key,
                full_key: tile.full_key,
                resolved_dims,
                fallback_dims: (320, 240),
                avail_w,
                avail_h,
                is_full_resolution_requested: slot.is_full_resolution_slot,
                needs_horizontal_scroll: slot.needs_horizontal_scroll,
                hscroll_width: Length::Fixed(slot.width),
                overlay_width: Length::Fixed(slot.width),
                overlay_height: Length::Fixed(slot.height),
                zoom_button_id: tile.zoom_button_id,
                hscroll_id: tile.hscroll_id,
                scaling_mode,
                scale_factor,
                smooth_wheel_scrolling,
                initial_modifiers,
                for_screenshot,
                sync_small_thumbnail_preview: false,
                on_press: tile.on_press,
                on_toggle_zoom: tile.on_toggle_zoom,
                on_secondary_press: tile.on_secondary_press,
            },
            cache,
            &pal,
        );
        let el = if tile.is_sub_focused && !for_screenshot {
            let accent = pal.accent;
            container(built.element)
                .style(move |_theme| iced::widget::container::Style {
                    border: iced::Border {
                        color: accent,
                        width: 2.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed()
        } else {
            built.element
        };
        return wrap_id(el, tile.tile_id);
    }

    // Unexpanded tile (`1`, `1x2`, `1+2`, `2x2` thumbnail cell or unexpanded sibling)
    let base_thumb: Element<'a, Message> = if let Some(ref tk) = tile.thumbnail_key {
        let handle = if for_screenshot {
            cache.resolve_handle(tk.clone())
        } else {
            cache.resolve_handle_nonblocking(tk.clone())
        };
        if let Some((hw, hh)) = handle_pixel_dimensions(&handle) {
            let (src_w, src_h) = tile
                .thumbnail_dims
                .or_else(|| cache.resolve_full_dimensions(tk.clone()))
                .or(tile.natural_dims)
                .unwrap_or((hw, hh));
            let is_oversized_static = matches!(tile.kind, CardMediaTileKind::Image)
                && scaling_mode == ImageScalingMode::TiledCpu
                && scry_core::is_oversized_static_thumbnail(
                    src_w,
                    src_h,
                    slot.width,
                    slot.height,
                    scale_factor,
                );
            if is_oversized_static && src_w > 0 && src_h > 0 {
                crate::media::AspectFittedImage::new(handle, slot.width, Some(slot.height))
                    .natural_size(Some((src_w, src_h)))
                    .cover_crop(true)
                    .border_radius(4.0)
                    .media_source(cache, tk.clone(), ImageScalingMode::TiledCpu, scale_factor)
                    .boxed()
            } else {
                image(handle)
                    .width(Length::Fixed(slot.width))
                    .height(Length::Fixed(slot.height))
                    .content_fit(ContentFit::Cover)
                    .border_radius(4.0)
                    .boxed()
            }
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
        initial_modifiers,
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
    container(crate::icons::icon_label(
        scry_core::IconId::Image,
        12.0,
        pal.text_muted,
        "Loading...",
        11.0,
        pal.text_muted,
    ))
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
