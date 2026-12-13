//! Shared responsive toolbar layout and themed toolbar controls for `scry-egui`.
//!
//! Mirrors `scry-iced`'s `ResponsiveToolbarRow` (`crates/scry-iced/src/toolbar.rs`):
//! lays out left-aligned title/pills followed by right-aligned controls in natural
//! left-to-right wrapping flow, right-aligning the prefix of right-side controls that
//! fit alongside the left group on the first row and wrapping overflow onto subsequent rows.

use std::hash::Hash;

use egui::{Align, CornerRadius, Frame, Id, Layout, Margin, RichText, Stroke, TextEdit, Ui, Vec2};

use crate::theme::{AppPalette, contrast_text_on_color, ui_chrome_font_sizes};
use crate::universal_card::universal_card_colored_pill;

const TOOLBAR_RIGHT_RECORDING_ID: &str = "scry_egui_toolbar_right_recording";

/// Records the rendered width of a control inside the right-hand section of
/// [`ui_responsive_toolbar`] so the responsive layout can right-align the fitting prefix.
pub fn record_toolbar_item_width(ui: &Ui, width: f32) {
    record_toolbar_item_width_ctx(ui.ctx(), width);
}

fn record_toolbar_item_width_ctx(ctx: &egui::Context, width: f32) {
    let rec_id = Id::unique(TOOLBAR_RIGHT_RECORDING_ID);
    ctx.data_mut(|d| {
        if let Some(vec) = d.get_temp_mut_or_default::<Option<Vec<f32>>>(rec_id).as_mut() {
            vec.push(width);
        }
    });
}

/// Responsive wrapping toolbar matching `scry-iced`'s `Toolbar`:
/// renders `render_left` followed by `render_right` in left-to-right wrapping order,
/// right-aligning the prefix of `render_right` controls that fit on the first line.
pub fn ui_responsive_toolbar<T>(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    palette: &AppPalette,
    state: &mut T,
    render_left: impl FnOnce(&mut Ui, &mut T),
    render_right: impl FnOnce(&mut Ui, &mut T),
) -> egui::Rect {
    let p = *palette;
    let widths_id = ui.make_persistent_id(("scry_egui_toolbar_right_widths", id_salt));
    let rec_id = Id::unique(TOOLBAR_RIGHT_RECORDING_ID);
    let frame_resp = Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_color))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let total_w = ui.available_width().max(200.0);
            ui.set_min_width(total_w);
            let top_left = ui.cursor().min;
            let spacing_x = 6.0_f32;
            let spacing_y = 4.0_f32;

            let mut row_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(top_left, Vec2::new(total_w, 26.0)))
                    .layout(Layout::left_to_right(Align::Center).with_main_wrap(true)),
            );
            row_ui.spacing_mut().item_spacing = Vec2::new(spacing_x, spacing_y);

            row_ui.ctx().data_mut(|d| {
                d.insert_temp::<Option<Vec<f32>>>(rec_id, None);
            });
            render_left(&mut row_ui, state);

            let cursor_after_left = row_ui.cursor().min;
            let same_first_line = (cursor_after_left.y - top_left.y).abs() < 12.0;
            let avail_rem = (top_left.x + total_w - cursor_after_left.x).max(0.0);
            let cached_right_widths = row_ui.ctx().data(|d| d.get_temp::<Vec<f32>>(widths_id));

            if same_first_line && let Some(widths) = &cached_right_widths {
                let mut fit_used = 0.0_f32;
                let mut fit_count = 0_usize;
                for &w in widths {
                    let needed = if fit_count == 0 { w } else { spacing_x + w };
                    if fit_used + needed + 1.0 <= avail_rem {
                        fit_used += needed;
                        fit_count += 1;
                    } else {
                        break;
                    }
                }
                if fit_count > 0 {
                    let slack = (avail_rem - fit_used - 1.0).floor().max(0.0);
                    if slack > 0.0 {
                        row_ui.add_space(slack);
                    }
                }
            }

            row_ui.ctx().data_mut(|d| {
                d.insert_temp::<Option<Vec<f32>>>(rec_id, Some(Vec::new()));
            });
            render_right(&mut row_ui, state);

            let recorded = row_ui
                .ctx()
                .data_mut(|d| {
                    d.get_temp_mut_or_default::<Option<Vec<f32>>>(rec_id)
                        .take()
                })
                .unwrap_or_default();

            let widths_changed = match &cached_right_widths {
                None => !recorded.is_empty(),
                Some(prev) => {
                    prev.len() != recorded.len()
                        || prev
                            .iter()
                            .zip(&recorded)
                            .any(|(a, b)| (a - b).abs() > 1.0)
                }
            };
            if widths_changed {
                row_ui.ctx().data_mut(|d| d.insert_temp(widths_id, recorded));
                row_ui
                    .ctx()
                    .request_discard("scry egui toolbar right widths updated");
            }

            let row_rect = row_ui.min_rect();
            let bottom_y = row_rect.max.y.max(top_left.y + 26.0);
            let used_h = (bottom_y - top_left.y).max(26.0);
            ui.advance_cursor_after_rect(egui::Rect::from_min_size(
                top_left,
                Vec2::new(total_w, used_h),
            ));
        });
    frame_resp.response.rect
}

fn ui_responsive_toolbar_titled_inner(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: &str,
    pills: &[&str],
    refresh_wave: Option<scry_core::RefreshWave>,
    palette: &AppPalette,
    render_controls: impl FnOnce(&mut Ui, &mut dyn FnMut(&egui::Response)),
) -> (egui::Rect, bool) {
    let p = *palette;
    let mut refresh_clicked = false;
    let rect = ui_responsive_toolbar(
        ui,
        id_salt,
        &p,
        &mut refresh_clicked,
        |row_ui, clicked| {
            row_ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .size(15.0)
                        .strong()
                        .color(p.text_primary),
                )
                .wrap(),
            );
            for lbl in pills {
                let _ = ui_toolbar_pill(row_ui, lbl, &p);
            }
            if let Some(wave) = refresh_wave
                && ui_toolbar_refresh_button(row_ui, wave, &p).clicked()
            {
                *clicked = true;
            }
        },
        |row_ui, _| {
            let ctx = row_ui.ctx().clone();
            render_controls(row_ui, &mut |resp: &egui::Response| {
                record_toolbar_item_width_ctx(&ctx, resp.rect.width());
            });
        },
    );
    (rect, refresh_clicked)
}

/// Convenience wrapper over [`ui_responsive_toolbar`] for toolbars with a bold title, optional
/// count/status pills on the left, and a right-aligned control strip.
pub fn ui_responsive_toolbar_titled(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: &str,
    pills: &[&str],
    palette: &AppPalette,
    render_controls: impl FnOnce(&mut Ui, &mut dyn FnMut(&egui::Response)),
) -> egui::Rect {
    ui_responsive_toolbar_titled_inner(ui, id_salt, title, pills, None, palette, render_controls).0
}

/// Convenience wrapper over [`ui_responsive_toolbar`] for toolbars with a bold title, optional
/// count/status pills, and the fixed-width `104px` manual refresh button in the left group,
/// paired with a right-aligned control strip. Returns `true` when the refresh button is clicked.
pub fn ui_responsive_toolbar_titled_with_refresh(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: &str,
    pills: &[&str],
    refresh_wave: scry_core::RefreshWave,
    palette: &AppPalette,
    render_controls: impl FnOnce(&mut Ui, &mut dyn FnMut(&egui::Response)),
) -> bool {
    ui_responsive_toolbar_titled_inner(
        ui,
        id_salt,
        title,
        pills,
        Some(refresh_wave),
        palette,
        render_controls,
    )
    .1
}

/// Renders a themed toolbar status/count pill and records its width when inside a toolbar.
pub fn ui_toolbar_pill(ui: &mut Ui, text: &str, palette: &AppPalette) -> egui::Response {
    let p = *palette;
    let (_, _, small_pt, _) = ui_chrome_font_sizes(ui);
    let resp = universal_card_colored_pill(
        ui,
        text,
        small_pt,
        Vec2::new(8.0, 3.0),
        8,
        p.bg_input,
        Stroke::new(1.0, p.border_subtle),
        p.text_secondary,
    );
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

/// Renders a themed toolbar action button and records its width when inside a toolbar.
pub fn ui_toolbar_button(ui: &mut Ui, label: &str, palette: &AppPalette) -> egui::Response {
    ui_toolbar_button_sized(ui, label, 0.0, palette)
}

/// Renders a themed toolbar action button with an optional fixed `min_width` (for Zero-Shift
/// Control Sizing on label-swapping action buttons such as `"Fit"` ↔ `"1:1"` or `"Sort: Newest"`
/// ↔ `"Sort: Oldest"`) and records its width when inside a toolbar.
pub fn ui_toolbar_button_sized(
    ui: &mut Ui,
    label: &str,
    min_width: f32,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let (_, ctrl_pt, _, _) = ui_chrome_font_sizes(ui);
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = p.bg_card;
        w.inactive.bg_fill = p.bg_card;
        w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
        w.inactive.fg_stroke.color = p.text_primary;
        w.hovered.weak_bg_fill = p.bg_card_hover;
        w.hovered.bg_fill = p.bg_card_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
        w.hovered.fg_stroke.color = p.text_primary;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = p.bg_card_hover;
        w.active.bg_fill = p.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, p.accent);
        w.active.fg_stroke.color = p.text_primary;
        w.active.expansion = 0.0;
    }
    let mut btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(4));
    if min_width > 0.0 {
        btn = btn.min_size(Vec2::new(min_width, 0.0));
    }
    let resp = ui.add(btn);
    ui.visuals_mut().widgets = prev_widgets;
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

/// Renders a themed toolbar toggle button (`active` uses accent fill + contrast text) and records
/// its width when inside a toolbar.
pub fn ui_toolbar_toggle_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    palette: &AppPalette,
) -> egui::Response {
    ui_toolbar_toggle_button_sized(ui, label, active, 0.0, palette)
}

/// Renders a themed toolbar toggle button with an optional fixed `min_width` (for Zero-Shift
/// Control Sizing on label-swapping toggles such as `"≡ Flat"` ↔ `"↳ Threaded"`) and records its
/// width when inside a toolbar.
pub fn ui_toolbar_toggle_button_sized(
    ui: &mut Ui,
    label: &str,
    active: bool,
    min_width: f32,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let (_, ctrl_pt, _, _) = ui_chrome_font_sizes(ui);
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        if active {
            let idle_fg = contrast_text_on_color(&p, p.accent);
            let hover_fg = contrast_text_on_color(&p, p.accent_hover);
            w.inactive.weak_bg_fill = p.accent;
            w.inactive.bg_fill = p.accent;
            w.inactive.bg_stroke = Stroke::new(1.0, p.accent);
            w.inactive.fg_stroke.color = idle_fg;
            w.hovered.weak_bg_fill = p.accent_hover;
            w.hovered.bg_fill = p.accent_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, p.accent_hover);
            w.hovered.fg_stroke.color = hover_fg;
            w.active.weak_bg_fill = p.accent_hover;
            w.active.bg_fill = p.accent_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
            w.active.fg_stroke.color = hover_fg;
        } else {
            w.inactive.weak_bg_fill = p.bg_card;
            w.inactive.bg_fill = p.bg_card;
            w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
            w.inactive.fg_stroke.color = p.text_secondary;
            w.hovered.weak_bg_fill = p.bg_card_hover;
            w.hovered.bg_fill = p.bg_card_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
            w.hovered.fg_stroke.color = p.text_primary;
            w.active.weak_bg_fill = p.bg_card_hover;
            w.active.bg_fill = p.bg_card_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent);
            w.active.fg_stroke.color = p.text_primary;
        }
    }
    let mut btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(4));
    if min_width > 0.0 {
        btn = btn.min_size(Vec2::new(min_width, 0.0));
    }
    let resp = ui.add(btn);
    ui.visuals_mut().widgets = prev_widgets;
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

/// Renders a primary accent action button (`p.accent` idle → `p.accent_hover` on hover/press)
/// with per-state contrast-checked foreground text, saving/restoring `ui.visuals_mut().widgets`
/// directly so `egui::Ui::horizontal_wrapped` line wrapping is preserved.
pub fn ui_primary_button(
    ui: &mut Ui,
    label: &str,
    font_size: f32,
    radius: u8,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        let idle_fg = contrast_text_on_color(&p, p.accent);
        let hover_fg = contrast_text_on_color(&p, p.accent_hover);
        w.inactive.weak_bg_fill = p.accent;
        w.inactive.bg_fill = p.accent;
        w.inactive.bg_stroke = Stroke::new(1.0, p.accent);
        w.inactive.fg_stroke.color = idle_fg;
        w.hovered.weak_bg_fill = p.accent_hover;
        w.hovered.bg_fill = p.accent_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.accent_hover);
        w.hovered.fg_stroke.color = hover_fg;
        w.active.weak_bg_fill = p.accent_hover;
        w.active.bg_fill = p.accent_hover;
        w.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
        w.active.fg_stroke.color = hover_fg;
    }
    let resp = ui.add(
        egui::Button::new(RichText::new(label).size(font_size))
            .wrap_mode(egui::TextWrapMode::Extend)
            .corner_radius(CornerRadius::same(radius)),
    );
    ui.visuals_mut().widgets = prev_widgets;
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

/// Renders a disabled toolbar button and records its width when inside a toolbar.
pub fn ui_toolbar_disabled_button(
    ui: &mut Ui,
    label: &str,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let (_, ctrl_pt, _, _) = ui_chrome_font_sizes(ui);
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(p.text_muted))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(4));
    let resp = ui.add_enabled(false, btn);
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

/// Renders a fixed-width toolbar `Refresh` button (`TOOLBAR_REFRESH_BUTTON_MIN_WIDTH`) driven by a
/// [`scry_core::RefreshWave`], disabled while active so neighboring controls never shift
/// horizontally and repeat clicks cannot trigger duplicate request storms.
pub fn ui_toolbar_refresh_button(
    ui: &mut Ui,
    wave: scry_core::RefreshWave,
    palette: &AppPalette,
) -> egui::Response {
    let is_active = wave.is_active();
    let label = wave.refresh_button_label();
    let (_, ctrl_pt, _, _) = ui_chrome_font_sizes(ui);
    let resp = if is_active {
        let fg = contrast_text_on_color(palette, palette.accent);
        let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(fg))
            .min_size(Vec2::new(scry_core::TOOLBAR_REFRESH_BUTTON_MIN_WIDTH, 22.0))
            .wrap_mode(egui::TextWrapMode::Extend)
            .fill(palette.accent)
            .stroke(Stroke::new(1.0, palette.accent))
            .corner_radius(CornerRadius::same(4));
        ui.add_enabled(false, btn)
    } else {
        let prev_widgets = ui.visuals().widgets.clone();
        {
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.weak_bg_fill = palette.bg_card;
            w.inactive.bg_fill = palette.bg_card;
            w.inactive.bg_stroke = Stroke::new(1.0, palette.border_color);
            w.inactive.fg_stroke.color = palette.text_primary;
            w.hovered.weak_bg_fill = palette.bg_card_hover;
            w.hovered.bg_fill = palette.bg_card_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
            w.hovered.fg_stroke.color = palette.text_primary;
            w.active.weak_bg_fill = palette.bg_card_hover;
            w.active.bg_fill = palette.bg_card_hover;
            w.active.bg_stroke = Stroke::new(1.0, palette.accent);
            w.active.fg_stroke.color = palette.text_primary;
        }
        let btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
            .min_size(Vec2::new(scry_core::TOOLBAR_REFRESH_BUTTON_MIN_WIDTH, 22.0))
            .wrap_mode(egui::TextWrapMode::Extend)
            .corner_radius(CornerRadius::same(4));
        let r = ui.add(btn);
        ui.visuals_mut().widgets = prev_widgets;
        r
    };
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

/// Renders a single-line toolbar filter input (`130px` wide) with Escape-to-clear handling and
/// records its width when inside a toolbar.
pub fn ui_toolbar_filter_input(
    ui: &mut Ui,
    input_id: Id,
    current_filter: &str,
    hint: &str,
    palette: &AppPalette,
) -> Option<String> {
    let p = *palette;
    let mut val = current_filter.to_string();
    let resp = ui.add(
        TextEdit::singleline(&mut val)
            .id(input_id)
            .hint_text(hint)
            .desired_width(130.0)
            .text_color(p.text_primary),
    );
    record_toolbar_item_width(ui, resp.rect.width());
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) && !val.is_empty() {
        return Some(String::new());
    }
    (val != current_filter).then_some(val)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;

    #[test]
    fn responsive_toolbar_renders_and_records_controls_at_wide_and_narrow_widths() {
        let ctx = egui::Context::default();
        for width in [960.0_f32, 320.0_f32] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 200.0));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let mut clicked = false;
                    let rect = ui_responsive_toolbar(
                        ui,
                        ("test_tb", width as u32),
                        &DARK_PALETTE,
                        &mut clicked,
                        |ui, _| {
                            ui.label("Title");
                            let _ = ui_toolbar_pill(ui, "42 items", &DARK_PALETTE);
                        },
                        |ui, clicked| {
                            if ui_toolbar_toggle_button(ui, "Active", true, &DARK_PALETTE).clicked()
                            {
                                *clicked = true;
                            }
                            let _ = ui_toolbar_button(ui, "Action", &DARK_PALETTE);
                            let _ = ui_toolbar_disabled_button(ui, "Disabled", &DARK_PALETTE);
                            let _ = ui_toolbar_refresh_button(
                                ui,
                                scry_core::RefreshWave::default(),
                                &DARK_PALETTE,
                            );
                        },
                    );
                    assert!(rect.width() >= 200.0 && rect.height() >= 26.0);
                },
            );
            out.textures_delta.clear();
        }
    }
}
