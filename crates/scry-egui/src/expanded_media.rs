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
    let out_len = (BLUR_COLS as usize)
        .saturating_mul(BLUR_ROWS as usize)
        .saturating_mul(4);
    let mut out = vec![0u8; out_len];
    for ry in 0..BLUR_ROWS {
        let sy = (ry
            .saturating_mul(2)
            .saturating_add(1)
            .saturating_mul(sh)
            / BLUR_ROWS.saturating_mul(2))
        .min(sh.saturating_sub(1));
        for cx in 0..BLUR_COLS {
            let sx = (cx
                .saturating_mul(2)
                .saturating_add(1)
                .saturating_mul(sw)
                / BLUR_COLS.saturating_mul(2))
            .min(sw.saturating_sub(1));
            let idx = (sy as usize)
                .saturating_mul(sw as usize)
                .saturating_add(sx as usize)
                .saturating_mul(4);
            let dst =
                (ry.saturating_mul(BLUR_COLS).saturating_add(cx) as usize).saturating_mul(4);
            if let (Some(px), Some(dst_px)) = (
                src.get(idx..idx.saturating_add(4)),
                out.get_mut(dst..dst.saturating_add(4)),
            ) {
                dst_px[0] = (px[0] / 2).saturating_add(sr / 2);
                dst_px[1] = (px[1] / 2).saturating_add(sg / 2);
                dst_px[2] = (px[2] / 2).saturating_add(sb / 2);
                dst_px[3] = 255;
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
            let expected_grid = (BLUR_COLS as usize)
                .saturating_mul(BLUR_ROWS as usize)
                .saturating_mul(4);
            if grid_rgba.len() == expected_grid {
                let cell_w = tile_rect.width() / (BLUR_COLS as f32);
                let cell_h = tile_rect.height() / (BLUR_ROWS as f32);
                for ry in 0..BLUR_ROWS {
                    for cx in 0..BLUR_COLS {
                        let dst = (ry.saturating_mul(BLUR_COLS).saturating_add(cx) as usize)
                            .saturating_mul(4);
                        if let Some(px) = grid_rgba.get(dst..dst.saturating_add(3)) {
                            let c = Color32::from_rgb(px[0], px[1], px[2]);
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

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::Duration;

    use super::*;
    use scry_core::TestSandbox;

    fn encode_solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode png");
        buf
    }

    fn count_green_blur_rects(shapes: &[egui::epaint::ClippedShape], bg_g: u8) -> usize {
        fn visit(shape: &egui::epaint::Shape, bg_g: u8, count: &mut usize) {
            match shape {
                egui::epaint::Shape::Rect(r) => {
                    if r.fill.a() == 255 && r.fill.g() > bg_g.saturating_add(40) {
                        *count += 1;
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        visit(s, bg_g, count);
                    }
                }
                _ => {}
            }
        }
        let mut count = 0;
        for clipped in shapes {
            visit(&clipped.shape, bg_g, &mut count);
        }
        count
    }

    fn collect_text_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn visit(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        visit(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in shapes {
            visit(&clipped.shape, &mut out);
        }
        out
    }

    fn render_sensitive_cell(
        store: &MediaStore,
        thumb_key: &MediaKey,
        for_screenshot: bool,
    ) -> egui::FullOutput {
        let ctx = egui::Context::default();
        let palette = crate::DARK_PALETTE;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 240.0))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(240.0, 180.0));
                    paint_sensitive_blurred_cell(
                        ui,
                        Some(thumb_key),
                        false,
                        rect,
                        store,
                        &palette,
                        for_screenshot,
                    );
                });
            },
        );
        out.textures_delta.clear();
        out
    }

    #[test]
    fn test_paint_sensitive_blurred_cell_nonblocking_live_and_sync_in_capture_scope() {
        let sandbox = TestSandbox::new("scry_egui_sensitive_blur_nonblocking");
        let thumb_path = sandbox.join("sensitive_green.png");
        std::fs::write(&thumb_path, encode_solid_png(160, 120, [10, 250, 20, 255]))
            .expect("write green png");
        let thumb_key = MediaKey::from(thumb_path.as_path());
        let bg_g = crate::DARK_PALETTE.bg_surface.to_srgba_unmultiplied()[1];
        let expected_cells = (BLUR_COLS * BLUR_ROWS) as usize;

        // 1. Live cold frame: must NOT synchronously decode; instead enqueues onto MediaStore
        // worker and paints 0 green blur cells on the cold frame.
        let store = MediaStore::new();
        let cold_out = render_sensitive_cell(&store, &thumb_key, false);
        assert_eq!(
            count_green_blur_rects(&cold_out.shapes, bg_g),
            0,
            "cold live frame must not block to synchronously decode sensitive-blur preview"
        );
        assert!(
            store.wait_for_background_idle(Duration::from_secs(15)),
            "MediaStore background preview worker should complete within timeout"
        );
        assert!(
            store.peek_preview_buffer(&thumb_key).is_some(),
            "cold live frame must enqueue preview decode onto MediaStore worker"
        );

        let warm_out = render_sensitive_cell(&store, &thumb_key, false);
        assert_eq!(
            count_green_blur_rects(&warm_out.shapes, bg_g),
            expected_cells,
            "warm live frame should paint all {expected_cells} blurred preview cells"
        );

        // 2. Ephemeral offscreen capture scope: must decode synchronously on a cold store
        // without polluting the parent live preview LRU.
        let cold_parent = MediaStore::new();
        let capture_store = cold_parent.without_progressive_async();
        assert!(capture_store.is_ephemeral_capture_scope());
        let capture_out = render_sensitive_cell(&capture_store, &thumb_key, false);
        assert_eq!(
            count_green_blur_rects(&capture_out.shapes, bg_g),
            expected_cells,
            "ephemeral capture scope must synchronously decode sensitive-blur preview"
        );
        assert!(
            cold_parent.peek_preview_buffer(&thumb_key).is_none(),
            "ephemeral capture scope must not pollute parent live preview LRU"
        );

        // 3. Explicit for_screenshot = true on a cold store: must also decode synchronously.
        let cold_screenshot_store = MediaStore::new();
        let screenshot_out = render_sensitive_cell(&cold_screenshot_store, &thumb_key, true);
        assert_eq!(
            count_green_blur_rects(&screenshot_out.shapes, bg_g),
            expected_cells,
            "for_screenshot=true must synchronously decode sensitive-blur preview on cold store"
        );
    }

    #[test]
    fn test_show_expanded_media_renders_zoom_toggle_pill_in_fit_and_one_to_one_modes() {
        let sandbox = TestSandbox::new("scry_egui_expanded_media_zoom_pill");
        let full_path = sandbox.join("oversized.png");
        std::fs::write(&full_path, encode_solid_png(1600, 1200, [40, 120, 200, 255]))
            .expect("write oversized png");
        let full_key = MediaKey::from(full_path.as_path());
        let store = MediaStore::new();
        let palette = crate::DARK_PALETTE;

        let run_mode = |is_full_res: bool, needs_hscroll: bool, for_screenshot: bool| {
            let ctx = egui::Context::default();
            let mut outcome = ExpandedMediaOutcome::default();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        outcome = show_expanded_media(
                            ui,
                            ExpandedMediaParams {
                                id_hash: 77,
                                hit_id: ui.make_persistent_id(("test_expanded_media", is_full_res)),
                                hscroll_salt_prefix: "test_hscroll",
                                zoom_btn_salt_prefix: "test_zoom",
                                tab_id: None,
                                kind: ExpandedMediaKind::StaticImage,
                                thumbnail_key: None,
                                full_key: Some(&full_key),
                                natural_dims: (1600, 1200),
                                avail_w: 400.0,
                                avail_h: 300.0,
                                fit_dims: (400.0, 300.0),
                                placeholder_dims: None,
                                is_full_resolution_requested: is_full_res,
                                needs_horizontal_scroll: needs_hscroll,
                                min_hscroll_slot_height: None,
                                show_fallback_loading_badge: false,
                                shift_held: false,
                                for_screenshot,
                            },
                            &store,
                            &palette,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            (outcome, collect_text_shapes(&out.shapes))
        };

        // Fit mode: shows [1:1] toggle pill and does not activate horizontal scroll.
        let (fit_outcome, fit_texts) = run_mode(false, false, false);
        assert!(
            fit_outcome.zoom_button_rect.is_some(),
            "Fit mode on oversized static image must render [1:1] pill"
        );
        assert!(!fit_outcome.hscroll_active);
        assert!(
            fit_texts.iter().any(|t| t == "[1:1]"),
            "Fit mode should paint `[1:1]` label, got: {fit_texts:?}"
        );
        assert!(
            !fit_texts.iter().any(|t| t == "[Fit]"),
            "Fit mode should not paint `[Fit]` label, got: {fit_texts:?}"
        );

        // OneToOne mode: shows [Fit] toggle pill and activates horizontal scroll.
        let (one_to_one_outcome, one_to_one_texts) = run_mode(true, true, false);
        assert!(
            one_to_one_outcome.zoom_button_rect.is_some(),
            "OneToOne mode must render [Fit] pill"
        );
        assert!(one_to_one_outcome.hscroll_active);
        assert!(
            one_to_one_texts.iter().any(|t| t == "[Fit]"),
            "OneToOne mode should paint `[Fit]` label, got: {one_to_one_texts:?}"
        );
        assert!(
            !one_to_one_texts.iter().any(|t| t == "[1:1]"),
            "OneToOne mode should not paint `[1:1]` label, got: {one_to_one_texts:?}"
        );

        // Screenshot mode: suppresses zoom toggle pill cleanly.
        let (ss_outcome, ss_texts) = run_mode(false, false, true);
        assert!(ss_outcome.zoom_button_rect.is_none());
        assert!(!ss_texts.iter().any(|t| t == "[1:1]" || t == "[Fit]"));
    }
}
