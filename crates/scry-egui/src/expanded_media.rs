//! Unified internal expanded-media resolution, GIF-ring playback, `1:1` zoom +
//! horizontal autoscroll, `[Fit]`/`[1:1]` overlay pills, click consumption, and
//! non-blocking sensitive-blur preview rendering shared by [`crate::media::CardMedia`]
//! and [`crate::media_grid::CardMediaGrid`].

use scry_core::{MediaKey, TabId, is_expanded_image_oversized};
use scry_runtime::MediaStore;
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Layout, PointerButton, Pos2, Rect, RichText,
    ScrollArea, Stroke, Ui, UiBuilder, Vec2,
};

use crate::media::{
    media_hscroll_offset_slot, media_key_to_uri, render_exact_media_image_with_fallback,
    render_media_placeholder, render_streamed_gif_media, trilinear_mipmap_texture_options,
};
use crate::theme::AppPalette;
use crate::universal_card::{
    active_hscroll_step_for, mark_card_pointer_consumed, mark_middle_reserved_for_autoscroll,
    register_hscroll_media_region,
};

/// Classified click outcome from an interactive media region, with card pointer consumption
/// already applied to `ctx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaClickOutcome {
    None,
    Primary,
    ShiftZoom,
    Secondary,
}

/// Classifies primary, shift-zoom, and secondary clicks on a media widget response while
/// guarding against drag gestures (`EGUI_RICH_CLICK_SLOP_PX`) and marking card pointer
/// consumption so clicks do not leak to the surrounding card.
pub(crate) fn classify_media_click(
    ctx: &egui::Context,
    resp: &egui::Response,
    shift_held: bool,
    can_shift_zoom: bool,
) -> MediaClickOutcome {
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
        if shift_held && can_shift_zoom {
            MediaClickOutcome::ShiftZoom
        } else {
            MediaClickOutcome::Primary
        }
    } else if resp.secondary_clicked() || pointer_secondary_clicked_inside {
        mark_card_pointer_consumed(ctx);
        MediaClickOutcome::Secondary
    } else {
        if resp.hovered()
            && ctx.input(|i| {
                i.pointer.button_pressed(PointerButton::Primary)
                    || i.pointer.button_released(PointerButton::Primary)
                    || i.pointer.button_pressed(PointerButton::Secondary)
                    || i.pointer.button_released(PointerButton::Secondary)
            })
        {
            mark_card_pointer_consumed(ctx);
        }
        MediaClickOutcome::None
    }
}

/// Reserves middle-click events over a `1:1` full-resolution media region for media-scoped
/// horizontal autoscrolling.
pub(crate) fn reserve_middle_click_for_full_res(ui: &Ui, slot_rect: Rect, is_full_res: bool) {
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpandedMediaKind {
    StaticImage,
    AnimatedGif,
}

/// Parameters for [`show_expanded_media`].
pub(crate) struct ExpandedMediaParams<'a> {
    pub id_hash: u64,
    pub hit_id: Id,
    pub hscroll_salt_prefix: &'static str,
    pub zoom_btn_salt_prefix: &'static str,
    pub tab_id: Option<TabId>,
    pub kind: ExpandedMediaKind,
    pub thumbnail_key: Option<&'a MediaKey>,
    pub full_key: Option<&'a MediaKey>,
    pub natural_dims: (u32, u32),
    pub avail_w: f32,
    pub avail_h: f32,
    pub fit_dims: (f32, f32),
    pub placeholder_dims: Option<(f32, f32)>,
    pub is_full_resolution_requested: bool,
    pub needs_horizontal_scroll: bool,
    pub min_hscroll_slot_height: Option<f32>,
    pub show_fallback_loading_badge: bool,
    pub shift_held: bool,
    pub for_screenshot: bool,
}

/// Layout and interaction result returned by [`show_expanded_media`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct ExpandedMediaOutcome {
    pub rect: Rect,
    pub zoom_button_rect: Option<Rect>,
    pub hscroll_active: bool,
    pub scroll_x: f32,
    pub toggle_zoom_clicked: bool,
    pub click: MediaClickOutcome,
}

impl Default for ExpandedMediaOutcome {
    fn default() -> Self {
        Self {
            rect: Rect::NOTHING,
            zoom_button_rect: None,
            hscroll_active: false,
            scroll_x: 0.0,
            toggle_zoom_clicked: false,
            click: MediaClickOutcome::None,
        }
    }
}

/// Renders an expanded static image or streamed GIF with optional `1:1` horizontal
/// `ScrollArea`, middle-click autoscroll reservation, `[Fit]`/`[1:1]` zoom overlay pill,
/// and guarded click consumption.
pub(crate) fn show_expanded_media(
    ui: &mut Ui,
    params: ExpandedMediaParams<'_>,
    store: &MediaStore,
    p: &AppPalette,
) -> ExpandedMediaOutcome {
    let mut out = ExpandedMediaOutcome::default();
    let (ow, oh) = params.natural_dims;
    let full_ready = params
        .full_key
        .is_some_and(|fk| store.is_media_available(fk.clone()));
    let thumb_ready_key = params
        .thumbnail_key
        .filter(|tk| store.is_media_available((*tk).clone()));
    let chosen_key = if full_ready {
        params.full_key
    } else {
        thumb_ready_key
    };

    let is_thumb_fallback = !full_ready;
    let is_static_full_ready =
        matches!(params.kind, ExpandedMediaKind::StaticImage) && !is_thumb_fallback;
    let is_oversized = is_static_full_ready
        && is_expanded_image_oversized(ow, oh, params.avail_w, params.avail_h);
    let is_full_res = params.is_full_resolution_requested && is_static_full_ready;
    let show_zoom_btn = (is_oversized || is_full_res) && !params.for_screenshot;
    let can_shift_zoom = is_oversized || is_full_res;
    let tex_opts = trilinear_mipmap_texture_options();

    let (disp_w, disp_h) = if is_full_res {
        ((ow.max(1)) as f32, (oh.max(1)) as f32)
    } else {
        params.fit_dims
    };

    if let Some(key) = chosen_key {
        let use_streamed_gif = matches!(params.kind, ExpandedMediaKind::AnimatedGif) && full_ready;
        if !params.for_screenshot && full_ready && params.full_key != params.thumbnail_key {
            store.mark_expanded_visible(params.tab_id, key, Some((ow, oh)));
        }
        let uri = media_key_to_uri(key);
        let fallback_uri = if full_ready {
            thumb_ready_key.map(media_key_to_uri)
        } else {
            None
        };
        let mut img_resp_opt: Option<egui::Response> = None;
        let slot_rect = if is_full_res && params.needs_horizontal_scroll {
            out.hscroll_active = true;
            let offset_slot = media_hscroll_offset_slot(params.id_hash);
            let prev_x = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(offset_slot))
                .unwrap_or(0.0);
            let top_y = ui.cursor().min.y;
            let mut hscroll = ScrollArea::horizontal()
                .id_salt((params.hscroll_salt_prefix, params.id_hash))
                .max_width(params.avail_w)
                .auto_shrink([false, true]);
            if let Some(dx_step) = active_hscroll_step_for(ui.ctx(), params.id_hash) {
                let max_x = (disp_w - params.avail_w).max(0.0);
                let next_x = (prev_x + dx_step).clamp(0.0, max_x);
                hscroll = hscroll.horizontal_scroll_offset(next_x);
                ui.ctx().input_mut(|i| i.smooth_scroll_delta.x = 0.0);
            }
            let sa_out = hscroll.show(ui, |ui| {
                let r = if use_streamed_gif {
                    render_streamed_gif_media(
                        ui,
                        params.hit_id,
                        store,
                        params.tab_id,
                        key,
                        fallback_uri.as_deref(),
                        Vec2::new(disp_w, disp_h),
                        CornerRadius::ZERO,
                        tex_opts,
                        p,
                        params.for_screenshot,
                    )
                } else {
                    render_exact_media_image_with_fallback(
                        ui,
                        params.hit_id,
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
            if let Some(min_slot_h) = params.min_hscroll_slot_height {
                let used_h = (ui.cursor().min.y - top_y).max(0.0);
                if min_slot_h > used_h + 0.5 {
                    ui.add_space(min_slot_h - used_h);
                }
            }
            let clamped_x = sa_out.state.clamped_offset().x.max(0.0);
            out.scroll_x = clamped_x;
            ui.ctx()
                .data_mut(|d| d.insert_temp(offset_slot, clamped_x));
            register_hscroll_media_region(ui.ctx(), params.id_hash, sa_out.inner_rect);
            sa_out.inner_rect
        } else {
            let r = if use_streamed_gif {
                render_streamed_gif_media(
                    ui,
                    params.hit_id,
                    store,
                    params.tab_id,
                    key,
                    fallback_uri.as_deref(),
                    Vec2::new(disp_w, disp_h),
                    CornerRadius::same(4),
                    tex_opts,
                    p,
                    params.for_screenshot,
                )
            } else {
                render_exact_media_image_with_fallback(
                    ui,
                    params.hit_id,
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
        reserve_middle_click_for_full_res(ui, slot_rect, is_full_res);

        if params.show_fallback_loading_badge && is_thumb_fallback && !params.for_screenshot {
            let badge_rect = Rect::from_min_size(
                Pos2::new(slot_rect.min.x + 6.0, slot_rect.min.y + 6.0),
                Vec2::new(76.0, 20.0),
            );
            ui.painter_at(slot_rect).rect(
                badge_rect,
                CornerRadius::same(4),
                p.bg_surface,
                Stroke::new(1.0, p.border_color),
                egui::StrokeKind::Inside,
            );
            ui.painter_at(slot_rect).text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                "⏳ Loading...",
                FontId::proportional(10.0),
                p.text_secondary,
            );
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
                    .id_salt((params.zoom_btn_salt_prefix, params.id_hash))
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
                out.click = classify_media_click(ui.ctx(), img_resp, params.shift_held, can_shift_zoom);
            }
        }
    } else {
        let (ph_w, ph_h) = params
            .placeholder_dims
            .unwrap_or((disp_w.min(params.avail_w), disp_h.min(params.avail_h)));
        let ph = render_media_placeholder(ui, params.hit_id, ph_w, ph_h, "📷 Loading...", p);
        out.rect = ph.rect;
        out.click = classify_media_click(ui.ctx(), &ph, params.shift_held, can_shift_zoom);
    }

    out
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

/// Paints a sensitive-blurred media cell with non-blocking preview lookup during live frames
/// and synchronous fallback inside offscreen screenshot / ephemeral capture scopes.
pub(crate) fn paint_sensitive_blurred_cell(
    ui: &mut Ui,
    thumbnail_key: Option<&MediaKey>,
    is_sub_focused: bool,
    tile_rect: Rect,
    store: &MediaStore,
    p: &AppPalette,
    for_screenshot: bool,
) {
    let painter = ui.painter_at(tile_rect);
    painter.rect_filled(tile_rect, CornerRadius::same(4), p.bg_input);

    let [r, g, b, _] = p.bg_surface.to_srgba_unmultiplied();

    if let Some(tk) = thumbnail_key {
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
    let border_col = if is_sub_focused && !for_screenshot {
        p.accent
    } else {
        p.border_color
    };
    let border_w = if is_sub_focused && !for_screenshot {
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
