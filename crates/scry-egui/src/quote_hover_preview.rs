//! Non-interactive floating `QuoteHoverPreview` popup renderer for `scry-egui`.

use egui::{Align, Area, CornerRadius, Frame, Id, Layout, Margin, Order, Pos2, RichText, Shadow, Stroke, Vec2};
use scry_core::{
    MediaKey, QUOTE_HOVER_PREVIEW_THUMB_BOX, QuoteHoverPreviewCard, QuoteHoverPreviewStatus,
    compute_quote_hover_preview_max_size, compute_quote_hover_preview_pos,
};
use scry_runtime::MediaStore;

use crate::media::media_key_to_uri;
use crate::rich_text::build_rich_text_layout_job;
use crate::theme::AppPalette;

/// Typed per-frame `QuoteHoverPreview` hit payload stored in `egui::Context` temp storage,
/// pairing the hovered `target_key` with the originating card's canonical `origin_keys` (used
/// to highlight `ParentQuoteReference` spans) and pointer position.
#[derive(Debug, Clone, Default)]
pub struct EguiQuoteHoverHit<K> {
    pub target_key: K,
    pub origin_keys: Vec<String>,
    pub pointer_pos: Pos2,
}

/// Returns `true` when pointer or window activity this frame should suppress/dismiss
/// `QuoteHoverPreview` (any pointer button pressed, held, or released; active wheel scroll; or
/// unfocused window).
pub fn should_dismiss_quote_hover_this_frame(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.pointer.any_pressed()
            || i.pointer.any_down()
            || i.pointer.any_released()
            || i.smooth_scroll_delta.length_sq() > 0.0
            || i.events.iter().any(|ev| {
                matches!(
                    ev,
                    egui::Event::MouseWheel { delta, .. } if delta.length_sq() > 0.0
                )
            })
            || !i.focused
    })
}

/// Synchronizes a per-tab `QuoteHoverPreview` target key in `ctx.data` temp storage, returning
/// `true` when the key changed (and scheduling a repaint so visible target cards update their
/// highlight border on the next frame).
pub fn sync_quote_hover_target_key<K: Clone + Default + PartialEq + Send + Sync + 'static>(
    ctx: &egui::Context,
    slot_id: Id,
    next: Option<K>,
) -> bool {
    let prev = ctx.data(|d| d.get_temp::<K>(slot_id));
    if prev != next {
        ctx.data_mut(|d| match &next {
            Some(k) => {
                d.insert_temp(slot_id, k.clone());
            }
            None => {
                d.remove_temp::<K>(slot_id);
            }
        });
        ctx.request_repaint();
        true
    } else {
        false
    }
}

/// Checks dismissal/screenshot/HintMode guards and `slot_id` temp storage, painting a 2px
/// rounded highlight border over `card_rect` when the active hover key matches any entry in
/// `target_keys`.
pub fn maybe_paint_quote_hover_target_border<K: Clone + PartialEq + Send + Sync + 'static>(
    ui: &egui::Ui,
    card_rect: egui::Rect,
    palette: &AppPalette,
    for_screenshot: bool,
    hint_mode_active: bool,
    slot_id: Id,
    target_keys: &[K],
) {
    if for_screenshot
        || hint_mode_active
        || target_keys.is_empty()
        || should_dismiss_quote_hover_this_frame(ui.ctx())
    {
        return;
    }
    let is_target = ui.ctx().data(|d| {
        d.get_temp::<K>(slot_id)
            .is_some_and(|active| target_keys.contains(&active))
    });
    if is_target {
        paint_quote_hover_target_border(ui, card_rect, palette);
    }
}

/// Paints a 2px rounded highlight border over `card_rect` when the card is the visible target
/// of an active `QuoteHoverPreview` hover. Zero layout shift; clipped automatically to the
/// enclosing `ScrollArea` viewport.
pub fn paint_quote_hover_target_border(
    ui: &egui::Ui,
    card_rect: egui::Rect,
    palette: &AppPalette,
) {
    if !card_rect.intersects(ui.clip_rect()) {
        return;
    }
    let border_color = crate::rich_text::rich_quote_link_color(palette);
    ui.painter().rect_stroke(
        card_rect,
        CornerRadius::same(6),
        Stroke::new(2.0, border_color),
        egui::StrokeKind::Inside,
    );
}

/// Renders a strictly non-interactive floating [`QuoteHoverPreviewCard`] anchored near
/// `pointer_pos`, auto-flipping and clamping within the viewport bounds.
pub fn show_quote_hover_preview(
    ctx: &egui::Context,
    pointer_pos: Pos2,
    card: &QuoteHoverPreviewCard,
    palette: &AppPalette,
    font_scale: f32,
    media: Option<&MediaStore>,
) {
    let vp = ctx.viewport_rect();
    let area_id = Id::unique("scry_quote_hover_preview");
    let last_size: Vec2 = ctx.data(|d| {
        d.get_temp::<Vec2>(area_id.with("last_size"))
            .unwrap_or(Vec2::new(360.0, 140.0))
    });
    let [px, py] = compute_quote_hover_preview_pos(
        [pointer_pos.x - vp.min.x, pointer_pos.y - vp.min.y],
        [last_size.x, last_size.y],
        [vp.width(), vp.height()],
    );
    let fixed_pos = Pos2::new(vp.min.x + px, vp.min.y + py);
    let scale = font_scale.clamp(0.75, 2.0);
    let [max_w, max_h] = compute_quote_hover_preview_max_size([vp.width(), vp.height()]);

    let resp = Area::new(area_id)
        .order(Order::Tooltip)
        .interactable(false)
        .fixed_pos(fixed_pos)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.5, palette.accent))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .shadow(Shadow {
                    offset: [0, 4],
                    blur: 12,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(96),
                })
                .show(ui, |ui| {
                    let inner_max_w = (max_w - 28.0).max(120.0);
                    let inner_max_h = (max_h - 24.0).max(60.0);
                    let content_top = ui.cursor().min.y;
                    ui.set_max_width(inner_max_w);
                    match &card.status {
                        QuoteHoverPreviewStatus::Loading(msg)
                        | QuoteHoverPreviewStatus::Unavailable(msg) => {
                            ui.label(
                                RichText::new(msg)
                                    .size(12.5 * scale)
                                    .color(palette.text_muted),
                            );
                        }
                        QuoteHoverPreviewStatus::Ready => {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if !card.author.is_empty() {
                                    ui.label(
                                        RichText::new(&card.author)
                                            .size(12.5 * scale)
                                            .strong()
                                            .color(palette.accent),
                                    );
                                }
                                if card.is_op {
                                    ui.label(
                                        RichText::new("OP")
                                            .size(10.5 * scale)
                                            .strong()
                                            .color(palette.accent),
                                    );
                                }
                                if card.is_you {
                                    ui.label(
                                        RichText::new("(You)")
                                            .size(10.5 * scale)
                                            .strong()
                                            .color(palette.accent_orange),
                                    );
                                }
                                for chip in &card.header_meta {
                                    if !chip.is_empty() {
                                        ui.label(
                                            RichText::new(chip)
                                                .size(11.5 * scale)
                                                .color(palette.text_muted),
                                        );
                                    }
                                }
                            });

                            if let Some(ref title) = card.title
                                && !title.is_empty()
                            {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(title)
                                        .size(13.0 * scale)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                            }

                            let thumb_uri = resolve_cached_thumb_uri(card, media);
                            let has_body = !card.body_spans.is_empty();
                            let body_remaining_h = content_top + inner_max_h - (ui.cursor().min.y + 6.0);
                            if (thumb_uri.is_some() || has_body) && body_remaining_h >= 12.0 {
                                ui.add_space(6.0);
                                let thumb_box = QUOTE_HOVER_PREVIEW_THUMB_BOX
                                    .min(body_remaining_h)
                                    .min(inner_max_w);
                                ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                                    let mut used_w = 0.0_f32;
                                    if let Some(uri) = thumb_uri {
                                        let img_resp = ui.add(
                                            egui::Image::new(uri)
                                                .texture_options(
                                                    crate::media::trilinear_mipmap_texture_options(),
                                                )
                                                .max_size(Vec2::splat(thumb_box))
                                                .corner_radius(CornerRadius::same(4)),
                                        );
                                        ui.add_space(4.0);
                                        used_w = img_resp.rect.width()
                                            + 4.0
                                            + ui.spacing().item_spacing.x;
                                    }
                                    let body_w = (inner_max_w - used_w).max(0.0);
                                    if has_body && body_w >= 24.0 {
                                        let (job, _) = build_rich_text_layout_job(
                                            &card.body_spans,
                                            body_w,
                                            13.0 * scale,
                                            palette.text_primary,
                                            palette,
                                        );
                                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                                        let alloc_w = galley.size().x.min(body_w).max(1.0);
                                        let alloc_h =
                                            galley.size().y.min(body_remaining_h).max(1.0);
                                        let (body_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(alloc_w, alloc_h),
                                            egui::Sense::empty(),
                                        );
                                        let clip = ui.clip_rect().intersect(egui::Rect::from_min_max(
                                            Pos2::new(body_rect.min.x - 1.0, body_rect.min.y),
                                            Pos2::new(body_rect.max.x + 1.0, body_rect.max.y),
                                        ));
                                        ui.painter().with_clip_rect(clip).galley(
                                            body_rect.min,
                                            galley,
                                            palette.text_primary,
                                        );
                                    }
                                });
                            }
                        }
                    }
                });
        });

    let actual_size = resp.response.rect.size();
    if actual_size.x > 1.0 && actual_size.y > 1.0 {
        let size_changed = (actual_size - last_size).length_sq() > 4.0;
        ctx.data_mut(|d| {
            d.insert_temp(area_id.with("last_size"), actual_size);
        });
        if size_changed {
            ctx.request_repaint();
        }
    }
}

fn resolve_cached_thumb_uri(
    card: &QuoteHoverPreviewCard,
    media: Option<&MediaStore>,
) -> Option<String> {
    let store = media?;
    if let Some(ref path) = card.thumbnail_path {
        let key = MediaKey::disk(path.clone());
        if store.is_media_available(&key) {
            return Some(media_key_to_uri(&key));
        }
    }
    if let Some(ref url) = card.thumbnail_url {
        let key = MediaKey::ephemeral(url.clone());
        if store.is_media_available(&key) {
            return Some(media_key_to_uri(&key));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::QUOTE_HOVER_PREVIEW_MAX_HEIGHT;

    #[test]
    fn should_dismiss_quote_hover_on_click_release_scroll_and_unfocus() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));

        // 1. Focused, idle pointer -> not dismissed.
        let mut dismissed = true;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                ..Default::default()
            },
            |ui| {
                dismissed = should_dismiss_quote_hover_this_frame(ui.ctx());
            },
        );
        out.textures_delta.clear();
        assert!(!dismissed);

        // 2. Pointer button pressed -> dismissed.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events: vec![egui::Event::PointerButton {
                    pos: Pos2::new(50.0, 50.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                dismissed = should_dismiss_quote_hover_this_frame(ui.ctx());
            },
        );
        out.textures_delta.clear();
        assert!(dismissed);

        // 3. Pointer button released (the frame `resp.clicked()` fires) -> still dismissed!
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events: vec![egui::Event::PointerButton {
                    pos: Pos2::new(50.0, 50.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                dismissed = should_dismiss_quote_hover_this_frame(ui.ctx());
            },
        );
        out.textures_delta.clear();
        assert!(dismissed);

        // 4. Discrete wheel scroll -> dismissed.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events: vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: Vec2::new(0.0, -1.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                dismissed = should_dismiss_quote_hover_this_frame(ui.ctx());
            },
        );
        out.textures_delta.clear();
        assert!(dismissed);

        // 5. Window unfocused -> dismissed.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                focused: false,
                ..Default::default()
            },
            |ui| {
                dismissed = should_dismiss_quote_hover_this_frame(ui.ctx());
            },
        );
        out.textures_delta.clear();
        assert!(dismissed);
    }

    #[test]
    fn show_quote_hover_preview_clamps_tall_card_to_max_height() {
        let ctx = egui::Context::default();
        let palette = AppPalette::default();
        let long_body = (0..120)
            .map(|i| format!("Line {i}: some quoted comment text"))
            .collect::<Vec<_>>()
            .join("\n");
        let card = QuoteHoverPreviewCard {
            author: "Anonymous".to_string(),
            header_meta: vec!["No.42".to_string()],
            body_spans: vec![scry_core::RichTextSpan::plain(long_body)],
            ..QuoteHoverPreviewCard::default()
        };

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(1200.0, 900.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            show_quote_hover_preview(
                ui.ctx(),
                Pos2::new(100.0, 100.0),
                &card,
                &palette,
                1.0,
                None,
            );
        });
        out.textures_delta.clear();
        let area_id = Id::unique("scry_quote_hover_preview");
        let measured = ctx
            .data(|d| d.get_temp::<Vec2>(area_id.with("last_size")))
            .expect("measured card size");
        assert!(
            measured.y <= QUOTE_HOVER_PREVIEW_MAX_HEIGHT,
            "expected hover card height <= {}, got {}",
            QUOTE_HOVER_PREVIEW_MAX_HEIGHT,
            measured.y
        );
    }

    #[test]
    fn show_quote_hover_preview_shows_full_body_immediately_after_short_card() {
        let ctx = egui::Context::default();
        let palette = AppPalette::default();
        let short_card = QuoteHoverPreviewCard {
            author: "Anonymous".to_string(),
            header_meta: vec!["No.1".to_string()],
            body_spans: vec![scry_core::RichTextSpan::plain("Short")],
            ..QuoteHoverPreviewCard::default()
        };
        let multi_line_body = (0..6)
            .map(|i| format!("Line {i}: full reply body content that must not be cut off"))
            .collect::<Vec<_>>()
            .join("\n");
        let tall_card = QuoteHoverPreviewCard {
            author: "Anonymous".to_string(),
            header_meta: vec!["No.2".to_string()],
            body_spans: vec![scry_core::RichTextSpan::plain(multi_line_body)],
            ..QuoteHoverPreviewCard::default()
        };
        let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0));
        let area_id = Id::unique("scry_quote_hover_preview");

        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                show_quote_hover_preview(
                    ui.ctx(),
                    Pos2::new(100.0, 100.0),
                    &short_card,
                    &palette,
                    1.0,
                    None,
                );
            },
        );
        out1.textures_delta.clear();
        let short_sz = ctx
            .data(|d| d.get_temp::<Vec2>(area_id.with("last_size")))
            .expect("short size");

        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                show_quote_hover_preview(
                    ui.ctx(),
                    Pos2::new(100.0, 100.0),
                    &tall_card,
                    &palette,
                    1.0,
                    None,
                );
            },
        );
        out2.textures_delta.clear();
        let tall_sz = ctx
            .data(|d| d.get_temp::<Vec2>(area_id.with("last_size")))
            .expect("tall size");

        assert!(
            tall_sz.y > short_sz.y + 60.0,
            "expected multi-line card to expand immediately on frame 1 (short={}, tall={})",
            short_sz.y,
            tall_sz.y
        );
        assert!(
            tall_sz.x > short_sz.x + 80.0,
            "expected wider body to expand card width immediately on frame 1 (short={}, tall={})",
            short_sz.x,
            tall_sz.x
        );
    }
}
