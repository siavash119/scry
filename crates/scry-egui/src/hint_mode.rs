//! `scry-egui` visual widgets for **`HintMode`** — floating bottom status pill and high-contrast
//! corner `HintLabel` badge pills for catalog tiles and action chips.

use egui::{Align2, Area, CornerRadius, FontId, Frame, Id, Margin, Order, Rect, RichText, Stroke, Vec2};
use scry_core::{HintBadgeView, HintModeState};

use crate::theme::{AppPalette, contrast_text_on_color};

/// Paints a crisp top-left corner `HintLabel` badge pill inside `card_rect` for `scry-egui`.
pub fn paint_hint_corner_badge(
    ui: &egui::Ui,
    card_rect: Rect,
    badge: HintBadgeView<'_>,
    palette: &AppPalette,
) {
    let bg = if badge.is_dimmed {
        palette.bg_surface
    } else {
        palette.accent_orange
    };
    let fg = if badge.is_dimmed {
        palette.text_muted
    } else {
        contrast_text_on_color(palette, bg)
    };
    let border_col = if badge.is_dimmed {
        palette.border_subtle
    } else {
        palette.accent_orange
    };
    let small_pt = crate::ui_chrome_font_sizes(ui).small;
    let micro_pt = (small_pt - 0.5).max(8.0);
    let galley = ui.painter().layout_no_wrap(
        badge.label.to_string(),
        FontId::proportional(micro_pt),
        fg,
    );
    let badge_sz = galley.size() + Vec2::new(10.0, 4.0);
    let badge_rect = Rect::from_min_size(card_rect.min + Vec2::new(4.0, 4.0), badge_sz);
    ui.painter().rect(
        badge_rect,
        CornerRadius::same(3),
        bg,
        Stroke::new(1.0, border_col),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(badge_rect.min + Vec2::new(5.0, 2.0), galley, fg);
}

/// Renders an inline `HintLabel` badge pill next to a button/link in `scry-egui`.
pub fn ui_inline_hint_badge(ui: &mut egui::Ui, badge: HintBadgeView<'_>, palette: &AppPalette) {
    let bg = if badge.is_dimmed {
        palette.bg_surface
    } else {
        palette.accent_orange
    };
    let fg = if badge.is_dimmed {
        palette.text_muted
    } else {
        contrast_text_on_color(palette, bg)
    };
    let small_pt = crate::ui_chrome_font_sizes(ui).small;
    let micro_pt = (small_pt - 0.5).max(8.0);
    let mut rt = RichText::new(badge.label).size(micro_pt).color(fg);
    if !badge.is_dimmed {
        rt = rt.strong();
    }
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(
            1.0,
            if badge.is_dimmed {
                palette.border_subtle
            } else {
                palette.accent_orange
            },
        ))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| {
            ui.label(rt);
        });
}

/// Renders the floating bottom-left `HintMode` status pill overlay for `scry-egui`.
pub fn show_hint_mode_status_pill(
    ctx: &egui::Context,
    hint_mode: &HintModeState,
    palette: &AppPalette,
) {
    if !hint_mode.active {
        return;
    }
    let remaining = hint_mode.remaining_count();
    let prefix_label = if hint_mode.typed.is_empty() {
        "HINT".to_string()
    } else {
        format!("HINT: {}", hint_mode.typed)
    };
    let count_label = if remaining == 1 {
        "1 target".to_string()
    } else {
        format!("{remaining} targets")
    };
    Area::new(Id::unique("scry_egui_hint_mode_status_pill"))
        .order(Order::Foreground)
        .anchor(Align2::LEFT_BOTTOM, Vec2::new(14.0, -14.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(palette.bg_surface)
                .stroke(Stroke::new(1.5, palette.accent_orange))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    let sz = crate::ui_chrome_font_sizes(ui);
                    let (ctrl_pt, small_pt) = (sz.control, sz.small);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(prefix_label)
                                .size(ctrl_pt)
                                .strong()
                                .color(palette.accent_orange),
                        );
                        ui.label(
                            RichText::new(format!("· {count_label}"))
                                .size(small_pt)
                                .color(palette.text_secondary),
                        );
                    });
                });
        });
}
