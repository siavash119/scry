//! Multi-tile `CardMediaGrid` (`1`, `1×2`, `1+2`, `2×2`) for `scry-egui` `UniversalCard`,
//! supporting `▶ VIDEO` / `▶ GIF` badges, sensitive-thumbnail blur until activated, and
//! per-tile `SubKey` inline `Thumbnail ↔ Fit ↔ FullResolution` (`1:1`) expansion.

use std::hash::{Hash, Hasher};

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridLayout, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind,
    CardMediaTileLayout, CardMediaTileSpec, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, MAX_CARD_MEDIA_GRID_TILES, MediaExpansionMode, MediaKey,
    TabId, clamp_stream_item_key, compute_card_media_grid_layout, compute_cover_uv_bounds,
    is_expanded_image_oversized,
};
use scry_runtime::MediaStore;
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Image, Layout, PointerButton, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
};

use crate::media::{
    active_private_rendering_tab, media_hscroll_offset_slot, media_key_to_uri,
    record_tab_private_media, render_exact_media_image_with_fallback, render_media_placeholder,
    render_streamed_gif_media, trilinear_mipmap_texture_options,
};
use crate::theme::AppPalette;
use crate::universal_card::{
    active_hscroll_step_for, mark_card_pointer_consumed, mark_middle_reserved_for_autoscroll,
    register_hscroll_media_region,
};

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
                    let tile_hash = self.id_hash.wrapping_add((idx as u64 + 1) * 0x9E37_79B9);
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
                let tile_hash = self.id_hash.wrapping_add((idx as u64 + 1) * 0x9E37_79B9);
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
            paint_sensitive_blurred_cell(ui, tile, tile_rect, store, p, for_screenshot);
        } else {
            paint_unexpanded_thumbnail_cell(ui, tile, tile_rect, store, p, for_screenshot);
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
        );
    }

    let hit_id = Id::unique(("scry_egui_grid_exp_hit", tile_hash));
    let mut out = CardMediaTileResponse {
        tile_index,
        ..Default::default()
    };
    let resolved_dims = tile.resolve_natural_dims(store);
    let (ow, oh) = resolved_dims.unwrap_or((320, 240));
    let full_ready = tile
        .full_key
        .as_ref()
        .is_some_and(|fk| store.is_media_available(fk.clone()));
    let thumb_ready_key = tile
        .thumbnail_key
        .as_ref()
        .filter(|tk| store.is_media_available((*tk).clone()));
    let chosen_key = if full_ready {
        tile.full_key.as_ref()
    } else {
        thumb_ready_key
    };
    let is_thumb_fallback = !full_ready;
    let is_static_full_ready = matches!(tile.kind, CardMediaTileKind::Image) && !is_thumb_fallback;
    let is_oversized =
        is_static_full_ready && is_expanded_image_oversized(ow, oh, avail_w, avail_h);
    let is_full_res = slot.is_full_resolution_slot && is_static_full_ready;
    let show_zoom_btn = (is_oversized || is_full_res) && !for_screenshot;
    let can_shift_zoom = is_oversized || is_full_res;
    let tex_opts = trilinear_mipmap_texture_options();

    let (disp_w, disp_h) = if is_full_res {
        ((ow.max(1)) as f32, (oh.max(1)) as f32)
    } else {
        (slot.width, slot.height)
    };

    if let Some(key) = chosen_key {
        let use_streamed_gif = matches!(tile.kind, CardMediaTileKind::Gif) && full_ready;
        if !for_screenshot && full_ready && tile.full_key != tile.thumbnail_key {
            store.mark_expanded_visible(tab_id, key, Some((ow, oh)));
        }
        let uri = media_key_to_uri(key);
        let fallback_uri = if full_ready {
            thumb_ready_key.map(media_key_to_uri)
        } else {
            None
        };
        let mut img_resp_opt: Option<egui::Response> = None;
        let slot_rect = if is_full_res && slot.needs_horizontal_scroll {
            out.hscroll_active = true;
            let offset_slot = media_hscroll_offset_slot(tile_hash);
            let prev_x = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(offset_slot))
                .unwrap_or(0.0);
            let top_y = ui.cursor().min.y;
            let mut hscroll = ScrollArea::horizontal()
                .id_salt(("scry_egui_grid_hscroll", tile_hash))
                .max_width(avail_w)
                .auto_shrink([false, true]);
            if let Some(dx_step) = active_hscroll_step_for(ui.ctx(), tile_hash) {
                let max_x = (disp_w - avail_w).max(0.0);
                let next_x = (prev_x + dx_step).clamp(0.0, max_x);
                hscroll = hscroll.horizontal_scroll_offset(next_x);
                ui.ctx().input_mut(|i| i.smooth_scroll_delta.x = 0.0);
            }
            let sa_out = hscroll.show(ui, |ui| {
                let r = if use_streamed_gif {
                    render_streamed_gif_media(
                        ui,
                        hit_id,
                        store,
                        tab_id,
                        key,
                        fallback_uri.as_deref(),
                        Vec2::new(disp_w, disp_h),
                        CornerRadius::ZERO,
                        tex_opts,
                        p,
                        for_screenshot,
                    )
                } else {
                    render_exact_media_image_with_fallback(
                        ui,
                        hit_id,
                        &uri,
                        fallback_uri.as_deref(),
                        Vec2::new(disp_w, disp_h),
                        CornerRadius::ZERO,
                        tex_opts,
                        p,
                    )
                };
                img_resp_opt = Some(r);
            });
            let used_h = (ui.cursor().min.y - top_y).max(0.0);
            if slot.height > used_h + 0.5 {
                ui.add_space(slot.height - used_h);
            }
            let clamped_x = sa_out.state.clamped_offset().x.max(0.0);
            out.scroll_x = clamped_x;
            ui.ctx()
                .data_mut(|d| d.insert_temp(offset_slot, clamped_x));
            register_hscroll_media_region(ui.ctx(), tile_hash, sa_out.inner_rect);
            sa_out.inner_rect
        } else {
            let r = if use_streamed_gif {
                render_streamed_gif_media(
                    ui,
                    hit_id,
                    store,
                    tab_id,
                    key,
                    fallback_uri.as_deref(),
                    Vec2::new(disp_w, disp_h),
                    CornerRadius::same(4),
                    tex_opts,
                    p,
                    for_screenshot,
                )
            } else {
                render_exact_media_image_with_fallback(
                    ui,
                    hit_id,
                    &uri,
                    fallback_uri.as_deref(),
                    Vec2::new(disp_w, disp_h),
                    CornerRadius::same(4),
                    tex_opts,
                    p,
                )
            };
            let rect = r.rect;
            img_resp_opt = Some(r);
            rect
        };

        out.rect = slot_rect;
        if is_full_res
            && ui.rect_contains_pointer(slot_rect)
            && ui.ctx().input(|i| {
                i.pointer.button_pressed(PointerButton::Middle)
                    || i.pointer.button_down(PointerButton::Middle)
                    || i.pointer.button_clicked(PointerButton::Middle)
            })
        {
            mark_middle_reserved_for_autoscroll(ui.ctx());
        }

        if show_zoom_btn {
            let zoom_label = if is_full_res { "[Fit]" } else { "[1:1]" };
            let btn_size = Vec2::new(40.0, 22.0);
            let btn_min = Pos2::new(
                (slot_rect.max.x - btn_size.x - 6.0).max(slot_rect.min.x),
                slot_rect.min.y + 6.0,
            );
            let btn_rect = Rect::from_min_size(btn_min, btn_size);
            out.zoom_button_rect = Some(btn_rect);

            let mut overlay_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt(("scry_egui_grid_zoom_btn", tile_hash))
                    .max_rect(btn_rect)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            let btn = egui::Button::new(RichText::new(zoom_label).size(11.0).color(p.text_primary))
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(4));
            let z_resp = overlay_ui.add(btn);
            if z_resp.clicked()
                || (ui.rect_contains_pointer(btn_rect)
                    && ui
                        .ctx()
                        .input(|i| i.pointer.button_clicked(PointerButton::Primary)))
            {
                out.toggle_zoom_clicked = true;
                mark_card_pointer_consumed(ui.ctx());
            } else if z_resp.hovered()
                && ui.ctx().input(|i| {
                    i.pointer.button_pressed(PointerButton::Primary)
                        || i.pointer.button_down(PointerButton::Primary)
                })
            {
                mark_card_pointer_consumed(ui.ctx());
            }
        }

        if !out.toggle_zoom_clicked
            && let Some(ref img_resp) = img_resp_opt
        {
            let pointer_on_zoom = out.zoom_button_rect.is_some_and(|zr| {
                ui.ctx()
                    .input(|i| i.pointer.interact_pos().is_some_and(|pt| zr.contains(pt)))
            });
            if !pointer_on_zoom {
                record_tile_click_outcome(
                    ui.ctx(),
                    img_resp,
                    false,
                    shift_held,
                    can_shift_zoom,
                    &mut out,
                );
            }
        }
    } else {
        let ph = render_media_placeholder(ui, hit_id, slot.width, slot.height, "📷 Loading...", p);
        out.rect = ph.rect;
        record_tile_click_outcome(ui.ctx(), &ph, false, shift_held, can_shift_zoom, &mut out);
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

const BLUR_COLS: u32 = 8;
const BLUR_ROWS: u32 = 6;

/// Samples `buf` into an `8×6` RGBA coarse box-blurred grid blended 50/50 against `bg_surface_rgb`.
pub fn blur_rgba_box(
    buf: &scry_runtime::DecodedRgbaBuffer,
    bg_surface_rgb: [u8; 3],
) -> Vec<u8> {
    let sw = buf.width.max(1);
    let sh = buf.height.max(1);
    let src = buf.rgba.as_ref();
    let expected = (sw as usize).saturating_mul(sh as usize).saturating_mul(4);
    if src.len() < expected {
        return Vec::new();
    }
    let [sr, sg, sb] = bg_surface_rgb;
    let mut out = vec![0u8; (BLUR_COLS as usize) * (BLUR_ROWS as usize) * 4];
    for ry in 0..BLUR_ROWS {
        let sy = (((ry * 2 + 1) * sh) / (BLUR_ROWS * 2)).min(sh - 1);
        for cx in 0..BLUR_COLS {
            let sx = (((cx * 2 + 1) * sw) / (BLUR_COLS * 2)).min(sw - 1);
            let idx = ((sy as usize) * (sw as usize) + (sx as usize)) * 4;
            let dst = ((ry * BLUR_COLS + cx) as usize) * 4;
            if idx + 3 < src.len() {
                out[dst] = (src[idx] / 2).saturating_add(sr / 2);
                out[dst + 1] = (src[idx + 1] / 2).saturating_add(sg / 2);
                out[dst + 2] = (src[idx + 2] / 2).saturating_add(sb / 2);
                out[dst + 3] = 255;
            }
        }
    }
    out
}

fn paint_sensitive_blurred_cell(
    ui: &mut Ui,
    tile: &CardMediaGridTile,
    tile_rect: Rect,
    store: &MediaStore,
    p: &AppPalette,
    for_screenshot: bool,
) {
    let painter = ui.painter_at(tile_rect);
    painter.rect_filled(tile_rect, CornerRadius::same(4), p.bg_input);

    let [r, g, b, _] = p.bg_surface.to_srgba_unmultiplied();

    // Paint a coarse 8x6 blurred color grid sampled from the preview buffer when present
    if let Some(ref tk) = tile.thumbnail_key {
        let preview_buf = if for_screenshot || store.is_ephemeral_capture_scope() {
            store.resolve_preview_buffer(tk)
        } else if let Some((_, buf)) = store.peek_preview_buffer(tk) {
            Some(buf)
        } else {
            store.enqueue_preview_decode(tk.clone());
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(32));
            None
        };
        if let Some(buf) = preview_buf {
            let grid_rgba = blur_rgba_box(&buf, [r, g, b]);
            if grid_rgba.len() == (BLUR_COLS as usize) * (BLUR_ROWS as usize) * 4 {
                let cell_w = tile_rect.width() / (BLUR_COLS as f32);
                let cell_h = tile_rect.height() / (BLUR_ROWS as f32);
                for ry in 0..BLUR_ROWS {
                    for cx in 0..BLUR_COLS {
                        let dst = ((ry * BLUR_COLS + cx) as usize) * 4;
                        let c = Color32::from_rgb(
                            grid_rgba[dst],
                            grid_rgba[dst + 1],
                            grid_rgba[dst + 2],
                        );
                        let sub_rect = Rect::from_min_size(
                            Pos2::new(
                                tile_rect.min.x + (cx as f32) * cell_w,
                                tile_rect.min.y + (ry as f32) * cell_h,
                            ),
                            Vec2::new(cell_w + 0.5, cell_h + 0.5),
                        );
                        painter.rect_filled(sub_rect, CornerRadius::ZERO, c);
                    }
                }
            }
        }
    }

    let scrim_bg = Color32::from_rgba_unmultiplied(r, g, b, 218);
    let border_col = if tile.is_sub_focused && !for_screenshot {
        p.accent
    } else {
        p.border_color
    };
    let border_w = if tile.is_sub_focused && !for_screenshot {
        2.0
    } else {
        1.0
    };
    painter.rect(
        tile_rect,
        CornerRadius::same(4),
        scrim_bg,
        Stroke::new(border_w, border_col),
        egui::StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(tile_rect.center().x, tile_rect.center().y - 8.0),
        Align2::CENTER_CENTER,
        "👁 Sensitive Media",
        FontId::proportional(12.0),
        p.text_primary,
    );
    painter.text(
        Pos2::new(tile_rect.center().x, tile_rect.center().y + 10.0),
        Align2::CENTER_CENTER,
        "Click to reveal",
        FontId::proportional(11.0),
        p.text_secondary,
    );
}

fn record_tile_click_outcome(
    ctx: &egui::Context,
    resp: &egui::Response,
    sensitive_blurred: bool,
    shift_held: bool,
    can_shift_zoom: bool,
    out: &mut CardMediaTileResponse,
) {
    let was_dragged = ctx.input(|i| {
        i.pointer
            .press_origin()
            .zip(i.pointer.interact_pos())
            .is_some_and(|(orig, cur)| orig.distance(cur) > crate::rich_text::EGUI_RICH_CLICK_SLOP_PX)
    });
    let pointer_clicked_inside = resp.hovered()
        && !was_dragged
        && ctx.input(|i| i.pointer.button_clicked(PointerButton::Primary));
    let pointer_secondary_clicked_inside =
        resp.hovered() && ctx.input(|i| i.pointer.button_clicked(PointerButton::Secondary));

    if resp.clicked() || pointer_clicked_inside {
        mark_card_pointer_consumed(ctx);
        if sensitive_blurred {
            out.reveal_sensitive_clicked = true;
        } else if shift_held && can_shift_zoom {
            out.toggle_zoom_clicked = true;
        } else {
            out.clicked = true;
        }
    } else if resp.secondary_clicked() || pointer_secondary_clicked_inside {
        mark_card_pointer_consumed(ctx);
        out.secondary_clicked = true;
    } else if resp.hovered()
        && ctx.input(|i| {
            i.pointer.button_pressed(PointerButton::Primary)
                || i.pointer.button_released(PointerButton::Primary)
                || i.pointer.button_pressed(PointerButton::Secondary)
                || i.pointer.button_released(PointerButton::Secondary)
        })
    {
        mark_card_pointer_consumed(ctx);
    }
}
