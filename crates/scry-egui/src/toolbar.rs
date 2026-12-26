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
            let title_pt = ui_chrome_font_sizes(row_ui).body;
            row_ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .size(title_pt)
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
    let small_pt = ui_chrome_font_sizes(ui).small;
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

/// Canonical toolbar/control button padding (`8px` horizontal, `4px` vertical), matching
/// [`crate::icons::IconButtonStyle::toolbar`] and `scry-iced` `[4, 8]` padding.
pub const TOOLBAR_BUTTON_PAD: Vec2 = Vec2::new(8.0, 4.0);

/// Canonical minimum height for bordered toolbar, sidebar header, and settings control buttons
/// (`24px` at default `12pt` control size, scaling upward with `font_size`).
#[inline]
pub fn toolbar_button_min_height(font_size: f32) -> f32 {
    (font_size + 12.0).max(24.0)
}

/// Renders an `egui::Button` with canonical [`TOOLBAR_BUTTON_PAD`] padding,
/// [`toolbar_button_min_height`] vertical sizing, and `expansion = 0.0` so text-only and
/// icon+label siblings align without hover inflation.
pub(crate) fn add_styled_control_button(
    ui: &mut Ui,
    btn: egui::Button<'_>,
    enabled: bool,
    min_width: f32,
    font_size: f32,
) -> egui::Response {
    let prev_pad = ui.spacing().button_padding;
    let prev_hov_exp = ui.visuals().widgets.hovered.expansion;
    let prev_act_exp = ui.visuals().widgets.active.expansion;
    ui.spacing_mut().button_padding = TOOLBAR_BUTTON_PAD;
    ui.visuals_mut().widgets.hovered.expansion = 0.0;
    ui.visuals_mut().widgets.active.expansion = 0.0;
    let btn = btn.min_size(Vec2::new(min_width.max(0.0), toolbar_button_min_height(font_size)));
    let resp = if enabled {
        ui.add(btn)
    } else {
        ui.add_enabled(false, btn)
    };
    ui.spacing_mut().button_padding = prev_pad;
    ui.visuals_mut().widgets.hovered.expansion = prev_hov_exp;
    ui.visuals_mut().widgets.active.expansion = prev_act_exp;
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
    let ctrl_pt = ui_chrome_font_sizes(ui).control;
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
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(4));
    let resp = add_styled_control_button(ui, btn, true, min_width, ctrl_pt);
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
    let ctrl_pt = ui_chrome_font_sizes(ui).control;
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
            w.hovered.expansion = 0.0;
            w.active.weak_bg_fill = p.accent_hover;
            w.active.bg_fill = p.accent_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
            w.active.fg_stroke.color = hover_fg;
            w.active.expansion = 0.0;
        } else {
            w.inactive.weak_bg_fill = p.bg_card;
            w.inactive.bg_fill = p.bg_card;
            w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
            w.inactive.fg_stroke.color = p.text_secondary;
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
    }
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(4));
    let resp = add_styled_control_button(ui, btn, true, min_width, ctrl_pt);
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
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = p.accent_hover;
        w.active.bg_fill = p.accent_hover;
        w.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
        w.active.fg_stroke.color = hover_fg;
        w.active.expansion = 0.0;
    }
    let btn = egui::Button::new(RichText::new(label).size(font_size))
        .wrap_mode(egui::TextWrapMode::Extend)
        .corner_radius(CornerRadius::same(radius));
    let resp = add_styled_control_button(ui, btn, true, 0.0, font_size);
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
    ui_toolbar_disabled_button_sized(ui, label, 0.0, palette)
}

/// Renders a disabled toolbar button with an optional fixed `min_width` and records its width.
pub fn ui_toolbar_disabled_button_sized(
    ui: &mut Ui,
    label: &str,
    min_width: f32,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let ctrl_pt = ui_chrome_font_sizes(ui).control;
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(p.text_muted))
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(4));
    let resp = add_styled_control_button(ui, btn, false, min_width, ctrl_pt);
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

pub(crate) fn scaled_egui_toolbar_width(base: f32, ctrl_pt: f32) -> f32 {
    (base * (ctrl_pt / 12.0).max(1.0)).round()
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
    let label = wave.refresh_button_text();
    let ctrl_pt = ui_chrome_font_sizes(ui).control;
    let resp = if is_active {
        let fg = contrast_text_on_color(palette, palette.accent);
        let style = crate::icons::IconButtonStyle {
            fill: palette.accent,
            hover_fill: palette.accent,
            stroke: Stroke::new(1.0, palette.accent),
            hover_stroke: Stroke::new(1.0, palette.accent),
            fg,
            hover_fg: fg,
            pad: TOOLBAR_BUTTON_PAD,
            corner_radius: 4,
        };
        let min_w = scaled_egui_toolbar_width(scry_core::TOOLBAR_REFRESH_BUTTON_MIN_WIDTH, ctrl_pt);
        crate::icons::egui_toolbar_icon_label_button_sized(
            ui,
            wave.refresh_button_icon(),
            &label,
            min_w,
            ctrl_pt,
            false,
            &style,
        )
    } else {
        let min_w = scaled_egui_toolbar_width(scry_core::TOOLBAR_REFRESH_BUTTON_MIN_WIDTH, ctrl_pt);
        crate::icons::egui_toolbar_icon_label_button_sized(
            ui,
            wave.refresh_button_icon(),
            &label,
            min_w,
            ctrl_pt,
            true,
            &crate::icons::IconButtonStyle::toolbar(palette, false),
        )
    };
    record_toolbar_item_width(ui, resp.rect.width());
    resp
}

fn ui_toolbar_singleline_input(
    ui: &mut Ui,
    input_id: Id,
    current_value: &str,
    hint: &str,
    base_width_px: f32,
    palette: &AppPalette,
) -> (egui::Response, Option<String>) {
    let ctrl_pt = ui_chrome_font_sizes(ui).control;
    let mut val = current_value.to_string();
    let resp = ui.add(
        TextEdit::singleline(&mut val)
            .id(input_id)
            .hint_text(hint)
            .desired_width(scaled_egui_toolbar_width(base_width_px, ctrl_pt))
            .text_color(palette.text_primary),
    );
    record_toolbar_item_width(ui, resp.rect.width());
    let changed = (val != current_value).then_some(val);
    (resp, changed)
}

/// Renders a single-line toolbar filter input (`130px` base width, scaled with UI chrome font size)
/// with Escape-to-clear handling and records its width when inside a toolbar.
pub fn ui_toolbar_filter_input(
    ui: &mut Ui,
    input_id: Id,
    current_filter: &str,
    hint: &str,
    palette: &AppPalette,
) -> Option<String> {
    let (resp, changed) =
        ui_toolbar_singleline_input(ui, input_id, current_filter, hint, 130.0, palette);
    if resp.lost_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Escape))
        && !current_filter.is_empty()
    {
        return Some(String::new());
    }
    changed
}

/// Canonical `egui::Id` used by [`ui_toolbar_spec`] for a tab's `ToolbarItem::FilterInput`.
pub fn toolbar_filter_input_id(tab_id: scry_core::TabId) -> Id {
    Id::unique(("scry_toolbar_filter", tab_id))
}

/// Renders a toolkit-free [`scry_core::ToolbarSpec<M>`] through the canonical egui responsive
/// toolbar adapter (`ui_responsive_toolbar`), automatically recording every item's width for
/// single-row slack calculation.
pub fn ui_toolbar_spec<M: Clone>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    spec: &scry_core::ToolbarSpec<M>,
    palette: &AppPalette,
) -> Vec<M> {
    let mut out = Vec::new();
    let p = *palette;

    let render_item = |ui: &mut Ui, item: &scry_core::ToolbarItem<M>, out: &mut Vec<M>| {
        let sz = ui_chrome_font_sizes(ui);
        let (ctrl_pt, small_pt) = (sz.control, sz.small);
        match item {
            scry_core::ToolbarItem::Title { icon, label } => {
                let title_pt = sz.body;
                let resp = ui
                    .horizontal(|row_ui| {
                        if let Some(icon_id) = icon {
                            crate::icons::egui_icon(row_ui, *icon_id, title_pt, p.text_primary);
                        }
                        row_ui.label(
                            RichText::new(label)
                                .size(title_pt)
                                .strong()
                                .color(p.text_primary),
                        );
                    })
                    .response;
                record_toolbar_item_width(ui, resp.rect.width());
            }
            scry_core::ToolbarItem::Pill { icon, label } => {
                if let Some(icon_id) = icon {
                    let resp = Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.border_color))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(7, 3))
                        .show(ui, |pill_ui| {
                            pill_ui.horizontal(|row_ui| {
                                row_ui.spacing_mut().item_spacing.x = 5.0;
                                crate::icons::egui_icon(
                                    row_ui,
                                    *icon_id,
                                    (small_pt * 0.95).max(8.0),
                                    p.text_muted,
                                );
                                row_ui.label(
                                    RichText::new(label).size(small_pt).color(p.text_muted),
                                );
                            });
                        })
                        .response;
                    record_toolbar_item_width(ui, resp.rect.width());
                } else {
                    let _ = ui_toolbar_pill(ui, label, &p);
                }
            }
            scry_core::ToolbarItem::Badge {
                icon,
                label,
                tone,
                on_press,
            } => {
                let bg = match tone {
                    scry_core::ToolbarBadgeTone::Neutral => p.bg_input,
                    scry_core::ToolbarBadgeTone::Accent => p.accent,
                    scry_core::ToolbarBadgeTone::Success => p.accent_green,
                    scry_core::ToolbarBadgeTone::Warning => p.accent_orange,
                    scry_core::ToolbarBadgeTone::Danger => p.danger,
                };
                let fg = if *tone == scry_core::ToolbarBadgeTone::Neutral {
                    p.text_secondary
                } else {
                    contrast_text_on_color(&p, bg)
                };
                if let Some(msg) = on_press {
                    let resp = if let Some(icon_id) = icon {
                        let style = crate::icons::IconButtonStyle {
                            fill: bg,
                            hover_fill: bg,
                            stroke: Stroke::NONE,
                            hover_stroke: Stroke::NONE,
                            fg,
                            hover_fg: fg,
                            pad: TOOLBAR_BUTTON_PAD,
                            corner_radius: 4,
                        };
                        crate::icons::egui_toolbar_icon_label_button_sized(
                            ui, *icon_id, label, 0.0, ctrl_pt, true, &style,
                        )
                    } else {
                        let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(fg))
                            .wrap_mode(egui::TextWrapMode::Extend)
                            .fill(bg)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(4));
                        add_styled_control_button(ui, btn, true, 0.0, ctrl_pt)
                    };
                    record_toolbar_item_width(ui, resp.rect.width());
                    if resp.clicked() {
                        out.push(msg.clone());
                    }
                } else {
                    let resp = Frame::NONE
                        .fill(bg)
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(7, 3))
                        .show(ui, |b_ui| {
                            b_ui.horizontal(|row_ui| {
                                row_ui.spacing_mut().item_spacing.x = 4.0;
                                if let Some(icon_id) = icon {
                                    crate::icons::egui_icon(
                                        row_ui,
                                        *icon_id,
                                        (small_pt * 0.95).max(8.0),
                                        fg,
                                    );
                                }
                                row_ui.label(RichText::new(label).size(small_pt).color(fg));
                            });
                        })
                        .response;
                    record_toolbar_item_width(ui, resp.rect.width());
                }
            }
            scry_core::ToolbarItem::Button {
                icon,
                label,
                active,
                min_width,
                enabled,
                tooltip,
                on_press,
            } => {
                let scaled_min_w = min_width.map(|w| scaled_egui_toolbar_width(w, ctrl_pt));
                let mut resp = if !*enabled || on_press.is_none() {
                    if let Some(icon_id) = icon {
                        let r = crate::icons::egui_toolbar_icon_label_button_sized(
                            ui,
                            *icon_id,
                            label,
                            scaled_min_w.unwrap_or(0.0),
                            ctrl_pt,
                            false,
                            &crate::icons::IconButtonStyle::toolbar_disabled(&p),
                        );
                        record_toolbar_item_width(ui, r.rect.width());
                        r
                    } else if let Some(w) = scaled_min_w {
                        ui_toolbar_disabled_button_sized(ui, label, w, &p)
                    } else {
                        ui_toolbar_disabled_button(ui, label, &p)
                    }
                } else if let Some(icon_id) = icon {
                    if let Some(w) = scaled_min_w {
                        let r = crate::icons::egui_toolbar_icon_label_button_sized(
                            ui,
                            *icon_id,
                            label,
                            w,
                            ctrl_pt,
                            true,
                            &crate::icons::IconButtonStyle::toolbar(&p, *active),
                        );
                        record_toolbar_item_width(ui, r.rect.width());
                        r
                    } else {
                        crate::icons::egui_toolbar_icon_toggle_button(
                            ui, *icon_id, label, *active, &p,
                        )
                    }
                } else if let Some(w) = scaled_min_w {
                    ui_toolbar_toggle_button_sized(ui, label, *active, w, &p)
                } else if *active {
                    ui_toolbar_toggle_button(ui, label, true, &p)
                } else {
                    ui_toolbar_button(ui, label, &p)
                };
                if let Some(tip) = tooltip {
                    resp = resp.on_hover_text(tip);
                }
                if *enabled
                    && resp.clicked()
                    && let Some(msg) = on_press
                {
                    out.push(msg.clone());
                }
            }
            scry_core::ToolbarItem::Refresh { wave, on_press } => {
                if ui_toolbar_refresh_button(ui, *wave, &p).clicked() {
                    out.push(on_press.clone());
                }
            }
            scry_core::ToolbarItem::ArchiveControls {
                state,
                is_private,
                has_missing_media,
                on_toggle_archive,
                on_archive_full,
            } => {
                if let Some(act) = crate::archive_toolbar::ui_archive_toolbar_controls(
                    ui,
                    *state,
                    *is_private,
                    *has_missing_media,
                    &p,
                ) {
                    match act {
                        crate::archive_toolbar::ArchiveToolbarAction::ToggleArchive => {
                            out.push(on_toggle_archive.clone());
                        }
                        crate::archive_toolbar::ArchiveToolbarAction::ArchiveFullMedia => {
                            out.push(on_archive_full.clone());
                        }
                    }
                }
            }
            scry_core::ToolbarItem::FilterInput(f) => {
                let input_id = match (f.custom_id, f.tab_id) {
                    (Some(cid), _) => Id::unique(cid),
                    (None, Some(tid)) => toolbar_filter_input_id(tid),
                    (None, None) => ui.make_persistent_id("scry_toolbar_filter_anon"),
                };
                if f.focus_requested {
                    ui.memory_mut(|m| m.request_focus(input_id));
                }
                if let Some(ref submit_msg) = f.on_submit {
                    let (resp, changed) = ui_toolbar_singleline_input(
                        ui,
                        input_id,
                        &f.value,
                        &f.placeholder,
                        180.0,
                        &p,
                    );
                    if let Some(next) = changed {
                        out.push((f.on_change)(next));
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        out.push(submit_msg.clone());
                    }
                } else if let Some(next) =
                    ui_toolbar_filter_input(ui, input_id, &f.value, &f.placeholder, &p)
                {
                    out.push((f.on_change)(next));
                }
            }
        }
    };

    ui_responsive_toolbar(
        ui,
        id_salt,
        &p,
        &mut out,
        |left_ui, out| {
            if let Some((icon_opt, ref title)) = spec.title {
                let title_pt = ui_chrome_font_sizes(left_ui).body;
                if let Some(icon_id) = icon_opt {
                    crate::icons::egui_icon(left_ui, icon_id, title_pt, p.text_primary);
                }
                left_ui.label(
                    RichText::new(title)
                        .size(title_pt)
                        .strong()
                        .color(p.text_primary),
                );
            }
            for item in &spec.left {
                render_item(left_ui, item, out);
            }
        },
        |right_ui, out| {
            for item in &spec.right {
                render_item(right_ui, item, out);
            }
        },
    );

    out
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

    #[test]
    fn ui_toolbar_spec_renders_all_control_variants_at_wide_and_narrow_widths() {
        #[derive(Debug, Clone)]
        #[allow(dead_code)]
        enum TestMsg {
            Badge,
            Toggle,
            Refresh,
            Archive,
            ArchiveFull,
            Filter(String),
        }

        let spec = scry_core::ToolbarSpec::new()
            .title_with_icon(scry_core::IconId::Folder, "Unified Feed")
            .push_pill("42 items")
            .push_icon_pill(scry_core::IconId::Clock, "just now")
            .push_left(scry_core::ToolbarItem::Badge {
                icon: Some(scry_core::IconId::TriangleExclamation),
                label: "404".to_string(),
                tone: scry_core::ToolbarBadgeTone::Danger,
                on_press: Some(TestMsg::Badge),
            })
            .push_refresh(scry_core::RefreshWave::default(), TestMsg::Refresh)
            .push_right_toggle(
                Some(scry_core::IconId::Image),
                "Media Only",
                true,
                Some(92.0),
                TestMsg::Toggle,
            )
            .push_right(scry_core::ToolbarItem::ArchiveControls {
                state: scry_core::ThreadArchiveState {
                    is_archived: true,
                    ..Default::default()
                },
                is_private: false,
                has_missing_media: true,
                on_toggle_archive: TestMsg::Archive,
                on_archive_full: TestMsg::ArchiveFull,
            })
            .push_right_filter(None, "Filter…", "rust", TestMsg::Filter);

        let ctx = egui::Context::default();
        for width in [1100.0_f32, 340.0_f32] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 200.0));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let msgs = ui_toolbar_spec(ui, ("spec_tb", width as u32), &spec, &DARK_PALETTE);
                    assert!(msgs.is_empty());
                },
            );
            out.textures_delta.clear();
        }
    }

    #[test]
    fn toolbar_button_variants_share_uniform_height_across_ui_font_sizes() {
        let ctx = egui::Context::default();
        for ui_pt in [scry_core::DEFAULT_UI_FONT_SIZE_PT, 18] {
            let mut heights = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(900.0, 200.0),
                    )),
                    predicted_dt: 1.0 / 60.0,
                    ..Default::default()
                },
                |ui| {
                    crate::theme::apply_typography_with_size_to_style(ui.style_mut(), ui_pt);
                    let ctrl_pt = ui_chrome_font_sizes(ui).control;
                    ui.horizontal(|ui| {
                        heights.push(ui_toolbar_button(ui, "Sort", &DARK_PALETTE).rect.height());
                        heights.push(
                            ui_toolbar_toggle_button(ui, "Compact", true, &DARK_PALETTE)
                                .rect
                                .height(),
                        );
                        heights.push(
                            ui_toolbar_disabled_button(ui, "Disabled", &DARK_PALETTE)
                                .rect
                                .height(),
                        );
                        heights.push(
                            ui_primary_button(ui, "Save", ctrl_pt, 4, &DARK_PALETTE)
                                .rect
                                .height(),
                        );
                        heights.push(
                            ui_toolbar_refresh_button(
                                ui,
                                scry_core::RefreshWave::default(),
                                &DARK_PALETTE,
                            )
                            .rect
                            .height(),
                        );
                        heights.push(
                            crate::icons::egui_toolbar_icon_toggle_button(
                                ui,
                                scry_core::IconId::Image,
                                "Media",
                                false,
                                &DARK_PALETTE,
                            )
                            .rect
                            .height(),
                        );
                        heights.push(
                            crate::icons::egui_toolbar_icon_button(
                                ui,
                                scry_core::IconId::ChevronUp,
                                ctrl_pt,
                                &DARK_PALETTE,
                                None,
                                "Prev",
                            )
                            .rect
                            .height(),
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let first = heights[0];
            assert!(
                first >= 24.0,
                "expected toolbar buttons to be >= 24px tall at ui_pt={ui_pt}, got {first}"
            );
            for (idx, h) in heights.iter().enumerate() {
                assert!(
                    (h - first).abs() <= 1.0,
                    "toolbar button #{idx} height {h} diverged from sibling height {first} at ui_pt={ui_pt} (all={heights:?})"
                );
            }
        }
    }
}
