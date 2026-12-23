//! Multi-tile `CardMediaGrid` (`1`, `1×2`, `1+2`, `2×2`) for `scry-egui` `UniversalCard`,
//! supporting `▶ VIDEO` / `▶ GIF` badges, sensitive-thumbnail blur until activated, and
//! per-tile `SubKey` inline `Thumbnail ↔ Fit ↔ FullResolution` (`1:1`) expansion.

use std::hash::{Hash, Hasher};

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridLayout, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind,
    CardMediaTileLayout, CardMediaTileSpec, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, MAX_CARD_MEDIA_GRID_TILES, MediaExpansionMode, MediaKey,
    TabId, clamp_stream_item_key, compute_card_media_grid_layout, compute_cover_uv_bounds,
};
use scry_runtime::MediaStore;
use egui::{Align2, Color32, CornerRadius, FontId, Id, Image, Pos2, Rect, Sense, Stroke, Ui, Vec2};

pub use crate::expanded_media::blur_rgba_box;
use crate::expanded_media::{
    ExpandedMediaKind, ExpandedMediaParams, MediaClickOutcome, classify_media_click,
    paint_sensitive_blurred_cell, show_expanded_media,
};
use crate::media::{
    active_private_rendering_tab, media_key_to_uri, record_tab_private_media,
    trilinear_mipmap_texture_options,
};
use crate::theme::AppPalette;

/// Interaction and layout outcome for a single tile in [`CardMediaGridResponse`].
#[derive(Debug, Clone, Copy)]
pub struct CardMediaTileResponse {
    pub tile_index: usize,
    pub rect: Rect,
    pub zoom_button_rect: Option<Rect>,
    pub hscroll_active: bool,
    pub scroll_x: f32,
    pub clicked: bool,
    pub toggle_zoom_clicked: bool,
    pub reveal_sensitive_clicked: bool,
    pub secondary_clicked: bool,
}

impl Default for CardMediaTileResponse {
    fn default() -> Self {
        Self {
            tile_index: 0,
            rect: Rect::NOTHING,
            zoom_button_rect: None,
            hscroll_active: false,
            scroll_x: 0.0,
            clicked: false,
            toggle_zoom_clicked: false,
            reveal_sensitive_clicked: false,
            secondary_clicked: false,
        }
    }
}

/// Immediate-mode layout and per-tile interaction result returned by [`CardMediaGrid::show`].
#[derive(Debug, Clone)]
pub struct CardMediaGridResponse {
    pub rect: Rect,
    pub layout: CardMediaGridLayout,
    pub tiles: Vec<CardMediaTileResponse>,
}

impl Default for CardMediaGridResponse {
    fn default() -> Self {
        Self {
            rect: Rect::NOTHING,
            layout: CardMediaGridLayout::default(),
            tiles: Vec::new(),
        }
    }
}

/// Builder for a single tile (`0..4`) inside [`CardMediaGrid`].
#[derive(Debug, Clone)]
pub struct CardMediaGridTile {
    thumbnail_key: Option<MediaKey>,
    full_key: Option<MediaKey>,
    thumbnail_dims: Option<(u32, u32)>,
    natural_dims: Option<(u32, u32)>,
    kind: CardMediaTileKind,
    badge_override: Option<String>,
    expansion_mode: MediaExpansionMode,
    sensitive_blurred: bool,
    is_sub_focused: bool,
    attachment_idx: Option<usize>,
}

impl Default for CardMediaGridTile {
    fn default() -> Self {
        Self::new()
    }
}

impl CardMediaGridTile {
    pub fn new() -> Self {
        Self {
            thumbnail_key: None,
            full_key: None,
            thumbnail_dims: None,
            natural_dims: None,
            kind: CardMediaTileKind::Image,
            badge_override: None,
            expansion_mode: MediaExpansionMode::Thumbnail,
            sensitive_blurred: false,
            is_sub_focused: false,
            attachment_idx: None,
        }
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

    pub fn attachment_idx(mut self, attachment_idx: usize) -> Self {
        self.attachment_idx = Some(attachment_idx);
        self
    }

    fn resolve_natural_dims(&self, store: &MediaStore) -> Option<(u32, u32)> {
        if let Some(dims) = self.natural_dims {
            return Some(dims);
        }
        if let Some(ref fk) = self.full_key
            && let Some(dims) = store.resolve_full_dimensions(fk)
        {
            return Some(dims);
        }
        if let Some(ref tk) = self.thumbnail_key
            && let Some(dims) = store.resolve_full_dimensions(tk)
        {
            return Some(dims);
        }
        self.thumbnail_dims
    }

    fn to_tile_spec(&self, store: &MediaStore) -> CardMediaTileSpec {
        let full_ready = matches!(self.kind, CardMediaTileKind::Image)
            && self
                .full_key
                .as_ref()
                .is_some_and(|fk| store.is_media_available(fk.clone()));
        CardMediaTileSpec {
            kind: self.kind,
            thumb_dims: self.thumbnail_dims,
            natural_dims: self.resolve_natural_dims(store),
            expansion_mode: self.expansion_mode,
            full_ready,
            sensitive_blurred: self.sensitive_blurred,
        }
    }
}

/// Multi-tile (`1`, `1×2`, `1+2`, `2×2`) attachment grid builder for `scry-egui`.
#[derive(Debug, Clone)]
pub struct CardMediaGrid {
    id_hash: u64,
    tab_id: Option<TabId>,
    tiles: Vec<CardMediaGridTile>,
    max_inner_width: f32,
    max_grid_height: f32,
    max_expanded_height: f32,
    gap: f32,
    after_body: bool,
    for_screenshot: bool,
    image_scaling_mode: scry_core::ImageScalingMode,
}

impl CardMediaGrid {
    pub fn new(id_salt: impl Hash) -> Self {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        id_salt.hash(&mut h);
        Self {
            id_hash: h.finish(),
            tab_id: None,
            tiles: Vec::new(),
            max_inner_width: 700.0,
            max_grid_height: DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
            max_expanded_height: 560.0,
            gap: CARD_MEDIA_GRID_GAP,
            after_body: false,
            for_screenshot: false,
            image_scaling_mode: scry_core::ImageScalingMode::default(),
        }
    }

    pub fn for_item(item_key: u64) -> Self {
        Self::new(("vs_egui_media_grid", clamp_stream_item_key(item_key)))
    }

    pub fn tab_id(mut self, tab_id: Option<TabId>) -> Self {
        self.tab_id = tab_id;
        self
    }

    pub fn push_tile(mut self, tile: CardMediaGridTile) -> Self {
        if self.tiles.len() < MAX_CARD_MEDIA_GRID_TILES {
            self.tiles.push(tile);
        }
        self
    }

    pub fn tiles(mut self, iter: impl IntoIterator<Item = CardMediaGridTile>) -> Self {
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

    pub fn image_scaling_mode(mut self, mode: scry_core::ImageScalingMode) -> Self {
        self.image_scaling_mode = mode;
        self
    }

    pub fn to_grid_spec(&self, store: &MediaStore) -> CardMediaGridSpec {
        let specs: Vec<CardMediaTileSpec> = self
            .tiles
            .iter()
            .take(MAX_CARD_MEDIA_GRID_TILES)
            .map(|t| t.to_tile_spec(store))
            .collect();
        CardMediaGridSpec::from_slice(&specs)
            .with_gap(self.gap)
            .with_max_grid_height(self.max_grid_height)
            .with_max_expanded_height(self.max_expanded_height)
            .with_scrollbar_allowance(HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE)
            .with_after_body(self.after_body)
    }

    pub fn resolve_spec(&self, store: &MediaStore) -> CardMediaSpec {
        if self.tiles.is_empty() {
            CardMediaSpec::None
        } else {
            CardMediaSpec::Grid(self.to_grid_spec(store))
        }
    }

    pub fn show(
        self,
        ui: &mut Ui,
        store: &MediaStore,
        palette: &AppPalette,
    ) -> CardMediaGridResponse {
        let p = *palette;
        let grid_spec = self.to_grid_spec(store);
        let layout = compute_card_media_grid_layout(&grid_spec, self.max_inner_width);
        let count = (layout.tile_count as usize).min(self.tiles.len());
        if count == 0 {
            return CardMediaGridResponse {
                rect: Rect::NOTHING,
                layout,
                tiles: Vec::new(),
            };
        }

        let effective_tid = self
            .tab_id
            .or_else(|| active_private_rendering_tab(ui.ctx()));
        if let Some(tid) = effective_tid {
            for tile in self.tiles.iter().take(count) {
                if let Some(ref tk) = tile.thumbnail_key {
                    record_tab_private_media(ui.ctx(), tid, tk);
                }
                if let Some(ref fk) = tile.full_key {
                    record_tab_private_media(ui.ctx(), tid, fk);
                }
            }
        }

        let gap = self.gap.max(0.0).round();
        let avail_w = self.max_inner_width.max(120.0);
        let avail_h = self.max_expanded_height.max(120.0);
        let shift_held = ui.input(|i| i.modifiers.shift);
        let mut tile_resps = Vec::with_capacity(count);

        let outer_rect = if layout.any_expanded {
            let v_out = ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (idx, tile) in self.tiles.into_iter().take(count).enumerate() {
                    if idx > 0 {
                        ui.add_space(gap);
                    }
                    let slot = layout.tiles[idx];
                    let logical_idx = tile.attachment_idx.unwrap_or(idx);
                    let tile_hash = self
                        .id_hash
                        .wrapping_add((logical_idx as u64 + 1) * 0x9E37_79B9);
                    let resp = show_expanded_flow_tile(
                        ui,
                        idx,
                        tile_hash,
                        effective_tid,
                        &tile,
                        slot,
                        store,
                        &p,
                        avail_w,
                        avail_h,
                        shift_held,
                        self.for_screenshot,
                        self.image_scaling_mode,
                    );
                    tile_resps.push(resp);
                }
            });
            v_out.response.rect
        } else {
            let (grid_rect, _) = ui.allocate_exact_size(
                Vec2::new(layout.total_width, layout.total_height),
                Sense::hover(),
            );
            for (idx, tile) in self.tiles.into_iter().take(count).enumerate() {
                let slot = layout.tiles[idx];
                let tile_rect = Rect::from_min_size(
                    grid_rect.min + Vec2::new(slot.x, slot.y),
                    Vec2::new(slot.width, slot.height),
                );
                let logical_idx = tile.attachment_idx.unwrap_or(idx);
                let tile_hash = self
                    .id_hash
                    .wrapping_add((logical_idx as u64 + 1) * 0x9E37_79B9);
                let resp = paint_and_interact_grid_cell(
                    ui,
                    idx,
                    tile_hash,
                    &tile,
                    tile_rect,
                    store,
                    &p,
                    shift_held,
                    self.for_screenshot,
                    self.image_scaling_mode,
                );
                tile_resps.push(resp);
            }
            grid_rect
        };

        CardMediaGridResponse {
            rect: outer_rect,
            layout,
            tiles: tile_resps,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_and_interact_grid_cell(
    ui: &mut Ui,
    tile_index: usize,
    tile_hash: u64,
    tile: &CardMediaGridTile,
    tile_rect: Rect,
    store: &MediaStore,
    p: &AppPalette,
    shift_held: bool,
    for_screenshot: bool,
    image_scaling_mode: scry_core::ImageScalingMode,
) -> CardMediaTileResponse {
    let hit_id = Id::unique(("scry_egui_grid_tile_hit", tile_hash));
    let resp = ui.interact(tile_rect, hit_id, Sense::click());
    let mut out = CardMediaTileResponse {
        tile_index,
        rect: tile_rect,
        ..Default::default()
    };

    if ui.is_rect_visible(tile_rect) {
        if tile.sensitive_blurred {
            paint_sensitive_blurred_cell(
                ui,
                tile.thumbnail_key.as_ref(),
                tile.is_sub_focused,
                tile_rect,
                store,
                p,
                for_screenshot,
            );
        } else {
            paint_unexpanded_thumbnail_cell(
                ui,
                tile,
                tile_rect,
                store,
                p,
                for_screenshot,
                image_scaling_mode,
            );
        }
    }

    if tile_rect.width() > 0.0 && ui.rect_contains_pointer(tile_rect) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let can_shift_zoom = !tile.sensitive_blurred && matches!(tile.kind, CardMediaTileKind::Image);
    record_tile_click_outcome(
        ui.ctx(),
        &resp,
        tile.sensitive_blurred,
        shift_held,
        can_shift_zoom,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn show_expanded_flow_tile(
    ui: &mut Ui,
    tile_index: usize,
    tile_hash: u64,
    tab_id: Option<TabId>,
    tile: &CardMediaGridTile,
    slot: CardMediaTileLayout,
    store: &MediaStore,
    p: &AppPalette,
    avail_w: f32,
    avail_h: f32,
    shift_held: bool,
    for_screenshot: bool,
    image_scaling_mode: scry_core::ImageScalingMode,
) -> CardMediaTileResponse {
    if !slot.is_expanded_slot {
        let (tile_rect, _) =
            ui.allocate_exact_size(Vec2::new(slot.width, slot.height), Sense::hover());
        return paint_and_interact_grid_cell(
            ui,
            tile_index,
            tile_hash,
            tile,
            tile_rect,
            store,
            p,
            shift_held,
            for_screenshot,
            image_scaling_mode,
        );
    }

    let hit_id = Id::unique(("scry_egui_grid_exp_hit", tile_hash));
    let mut out = CardMediaTileResponse {
        tile_index,
        ..Default::default()
    };
    let (ow, oh) = tile.resolve_natural_dims(store).unwrap_or((320, 240));
    let expanded_kind = if matches!(tile.kind, CardMediaTileKind::Gif) {
        ExpandedMediaKind::AnimatedGif
    } else {
        ExpandedMediaKind::StaticImage
    };
    let exp = show_expanded_media(
        ui,
        ExpandedMediaParams {
            id_hash: tile_hash,
            hit_id,
            hscroll_salt_prefix: "scry_egui_grid_hscroll",
            zoom_btn_salt_prefix: "scry_egui_grid_zoom_btn",
            tab_id,
            kind: expanded_kind,
            thumbnail_key: tile.thumbnail_key.as_ref(),
            full_key: tile.full_key.as_ref(),
            natural_dims: (ow, oh),
            avail_w,
            avail_h,
            fit_dims: (slot.width, slot.height),
            placeholder_dims: Some((slot.width, slot.height)),
            is_full_resolution_requested: slot.is_full_resolution_slot,
            needs_horizontal_scroll: slot.needs_horizontal_scroll,
            min_hscroll_slot_height: Some(slot.height),
            show_fallback_loading_badge: false,
            shift_held,
            for_screenshot,
            image_scaling_mode,
        },
        store,
        p,
    );
    out.rect = exp.rect;
    out.zoom_button_rect = exp.zoom_button_rect;
    out.hscroll_active = exp.hscroll_active;
    out.scroll_x = exp.scroll_x;
    out.toggle_zoom_clicked = exp.toggle_zoom_clicked;
    apply_tile_click_outcome(exp.click, false, &mut out);

    if tile.is_sub_focused && !for_screenshot && out.rect.width() > 0.0 {
        ui.painter().rect_stroke(
            out.rect,
            CornerRadius::same(4),
            Stroke::new(2.0, p.accent),
            egui::StrokeKind::Inside,
        );
    }

    if out.rect.width() > 0.0 && ui.rect_contains_pointer(out.rect) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    out
}

fn paint_unexpanded_thumbnail_cell(
    ui: &mut Ui,
    tile: &CardMediaGridTile,
    tile_rect: Rect,
    store: &MediaStore,
    p: &AppPalette,
    for_screenshot: bool,
    image_scaling_mode: scry_core::ImageScalingMode,
) {
    let painter = ui.painter_at(tile_rect);
    painter.rect_filled(tile_rect, CornerRadius::same(4), p.bg_input);

    if let Some(ref tk) = tile.thumbnail_key
        && store.is_media_available(tk.clone())
    {
        let (sw, sh) = tile
            .thumbnail_dims
            .or_else(|| store.resolve_full_dimensions(tk))
            .or(tile.natural_dims)
            .unwrap_or((320, 200));
        let ppp = scry_core::clamp_display_scale_factor(ui.ctx().pixels_per_point());
        let is_oversized_static = matches!(tile.kind, CardMediaTileKind::Image)
            && image_scaling_mode == scry_core::ImageScalingMode::TiledCpu
            && scry_core::is_oversized_static_thumbnail(
                sw,
                sh,
                tile_rect.width(),
                tile_rect.height(),
                ppp,
            );
        let painted_tiled = if is_oversized_static && sw > 0 && sh > 0 {
            let cover_scale =
                (tile_rect.width() / sw as f32).max(tile_rect.height() / sh as f32);
            let cover_size = Vec2::new(
                (sw as f32 * cover_scale).max(tile_rect.width()),
                (sh as f32 * cover_scale).max(tile_rect.height()),
            );
            let cover_rect = Rect::from_center_size(tile_rect.center(), cover_size);
            crate::media::paint_tiled_cpu_image_in_rect(
                ui,
                store,
                tk,
                cover_rect,
                tile_rect,
                CornerRadius::same(4),
                for_screenshot,
            )
        } else {
            false
        };
        if !painted_tiled {
            let (u0, v0, u1, v1) =
                compute_cover_uv_bounds(sw, sh, tile_rect.width(), tile_rect.height());
            let uv_rect = Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1));
            Image::from_uri(media_key_to_uri(tk))
                .uv(uv_rect)
                .texture_options(trilinear_mipmap_texture_options())
                .fit_to_exact_size(tile_rect.size())
                .maintain_aspect_ratio(false)
                .corner_radius(CornerRadius::same(4))
                .show_loading_spinner(false)
                .paint_at(ui, tile_rect);
        }
    } else {
        painter.rect_stroke(
            tile_rect,
            CornerRadius::same(4),
            Stroke::new(1.0, p.border_subtle),
            egui::StrokeKind::Inside,
        );
        painter.text(
            tile_rect.center(),
            Align2::CENTER_CENTER,
            "📷 Loading...",
            FontId::proportional(11.0),
            p.text_muted,
        );
    }

    let badge_text = tile
        .badge_override
        .as_deref()
        .or_else(|| tile.kind.default_badge_label());
    if let Some(lbl) = badge_text {
        let galley = ui.fonts_mut(|f| {
            f.layout_no_wrap(
                lbl.to_string(),
                FontId::proportional(10.0),
                p.text_primary,
            )
        });
        let pad = Vec2::new(6.0, 2.5);
        let pill_sz = (galley.size() + pad * 2.0).ceil();
        let pill_min = Pos2::new(
            tile_rect.min.x + 6.0,
            (tile_rect.max.y - pill_sz.y - 6.0).max(tile_rect.min.y + 2.0),
        );
        let pill_rect = Rect::from_min_size(pill_min, pill_sz);
        let [r, g, b, _] = p.bg_surface.to_srgba_unmultiplied();
        let pill_bg = Color32::from_rgba_unmultiplied(r, g, b, 224);
        painter.rect(
            pill_rect,
            CornerRadius::same(4),
            pill_bg,
            Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
        painter.galley(pill_rect.min + pad, galley, p.text_primary);
    }

    if tile.is_sub_focused && !for_screenshot {
        painter.rect_stroke(
            tile_rect,
            CornerRadius::same(4),
            Stroke::new(2.0, p.accent),
            egui::StrokeKind::Inside,
        );
    }
}

fn apply_tile_click_outcome(
    outcome: MediaClickOutcome,
    sensitive_blurred: bool,
    out: &mut CardMediaTileResponse,
) {
    match outcome {
        MediaClickOutcome::None => {}
        MediaClickOutcome::Primary => {
            if sensitive_blurred {
                out.reveal_sensitive_clicked = true;
            } else {
                out.clicked = true;
            }
        }
        MediaClickOutcome::ShiftZoom => out.toggle_zoom_clicked = true,
        MediaClickOutcome::Secondary => out.secondary_clicked = true,
    }
}

fn record_tile_click_outcome(
    ctx: &egui::Context,
    resp: &egui::Response,
    sensitive_blurred: bool,
    shift_held: bool,
    can_shift_zoom: bool,
    out: &mut CardMediaTileResponse,
) {
    let outcome = classify_media_click(ctx, resp, shift_held, can_shift_zoom);
    apply_tile_click_outcome(outcome, sensitive_blurred, out);
}
