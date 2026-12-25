//! Native centered `KeybindCheatSheet` modal overlay and offscreen PNG poster renderer for `scry-egui`.

use std::sync::{Arc, RwLock};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, Order, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, vec2,
};
use scry_runtime::{
    KeybindCheatSheetAction, KeybindCheatSheetEntry, KeybindCheatSheetGroup,
    KeybindCheatSheetSectionKind, KeybindCheatSheetState, RenderedScreenshot,
};

use crate::theme::{AppPalette, contrast_text_on_color};

const MODAL_MAX_WIDTH: f32 = 1120.0;
const MODAL_TOP_OFFSET: f32 = 24.0;

fn section_accent_color(kind: KeybindCheatSheetSectionKind, p: &AppPalette) -> Color32 {
    match kind {
        KeybindCheatSheetSectionKind::Shell => p.accent,
        KeybindCheatSheetSectionKind::Stream => p.accent_green,
        KeybindCheatSheetSectionKind::Plugin => p.accent_orange,
    }
}

fn show_keycap_pill(ui: &mut Ui, chord: &str, customized: bool, p: &AppPalette) {
    let border_col = if customized { p.accent } else { p.border_color };
    let text_col = if customized {
        p.accent
    } else {
        p.text_primary
    };
    Frame::NONE
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, border_col))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            let small_pt = crate::ui_chrome_font_sizes(ui).small;
            ui.label(RichText::new(chord).size(small_pt).color(text_col));
        });
}

fn show_entry_row(ui: &mut Ui, entry: &KeybindCheatSheetEntry, p: &AppPalette) {
    let sz = crate::ui_chrome_font_sizes(ui);
    let (ctrl_pt, small_pt) = (sz.control, sz.small);
    let micro_pt = (small_pt - 1.0).max(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if entry.chords.is_empty() {
                ui.label(RichText::new("unbound").size(micro_pt).color(p.text_muted));
            } else {
                for chord in entry.chords.iter().rev() {
                    show_keycap_pill(ui, chord, entry.is_customized, p);
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new(&entry.label)
                        .size(ctrl_pt)
                        .color(p.text_primary),
                );
                if let Some(scope) = entry.scope_badge.as_deref() {
                    Frame::NONE
                        .fill(p.bg_input)
                        .stroke(Stroke::new(1.0, p.border_color))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(scope).size(micro_pt).color(p.text_secondary));
                        });
                }
            });
        });
    });
}

fn show_group_card(ui: &mut Ui, group: &KeybindCheatSheetGroup, col_width: f32, p: &AppPalette) {
    let accent = section_accent_color(group.section_kind, p);
    let header_fg = contrast_text_on_color(p, accent);
    let ctrl_pt = crate::ui_chrome_font_sizes(ui).control;
    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width((col_width - 16.0).max(160.0));
            Frame::NONE
                .fill(accent)
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&group.title)
                            .size(ctrl_pt)
                            .strong()
                            .color(header_fg),
                    );
                });
            ui.add_space(5.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            for entry in &group.entries {
                show_entry_row(ui, entry, p);
            }
        });
}

fn show_multi_column_grid(
    ui: &mut Ui,
    groups: &[KeybindCheatSheetGroup],
    num_cols: usize,
    total_width: f32,
    p: &AppPalette,
) {
    let cols = scry_runtime::balance_keybind_groups_into_columns(groups, num_cols);
    let gap = 10.0;
    let col_w = ((total_width - gap * (num_cols.saturating_sub(1) as f32)) / num_cols as f32)
        .max(200.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for col_groups in cols {
            ui.vertical(|ui| {
                ui.set_width(col_w);
                ui.spacing_mut().item_spacing.y = 10.0;
                for g in col_groups {
                    show_group_card(ui, g, col_w, p);
                }
            });
        }
    });
}

/// Renders the centered `KeybindCheatSheet` modal overlay and translucent backdrop.
pub fn show_keybind_help(
    ctx: &egui::Context,
    state: &KeybindCheatSheetState,
    palette: &AppPalette,
    request_focus: bool,
) -> Option<KeybindCheatSheetAction> {
    let viewport_rect = ctx.content_rect();
    let mut action: Option<KeybindCheatSheetAction> = None;

    egui::Area::new(Id::unique("scry_keybind_help_backdrop"))
        .order(Order::Foreground)
        .fade_in(false)
        .fixed_pos(viewport_rect.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport_rect.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(148));
            if resp.clicked() {
                action = Some(KeybindCheatSheetAction::Close);
            }
        });

    let modal_width = (viewport_rect.width() - 40.0).clamp(320.0, MODAL_MAX_WIDTH);
    let max_body_height = (viewport_rect.height() - 150.0).max(240.0);
    let card_frame = Frame::NONE
        .fill(palette.bg_surface)
        .stroke(Stroke::new(1.5, palette.accent))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14));

    egui::Area::new(Id::unique("scry_keybind_help_modal"))
        .order(Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_TOP, vec2(0.0, MODAL_TOP_OFFSET))
        .show(ctx, |ui| {
            card_frame.show(ui, |ui| {
                ui.set_width(modal_width);

                let context_label = match (&state.active_plugin_label, state.show_all_plugins) {
                    (_, true) => "Scope: All Plugins".to_string(),
                    (Some(lbl), false) => format!("Scope: Shell + Stream + {lbl}"),
                    (None, false) => "Scope: Shell + Stream".to_string(),
                };

                let sz = crate::ui_chrome_font_sizes(ui);
                let (body_pt, ctrl_pt, small_pt, title_pt) = (sz.body, sz.control, sz.small, sz.title);
                let modal_title_pt = (title_pt + 2.0).clamp(11.0, 40.0);
                let input_pt = body_pt;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Keyboard Shortcuts")
                                .size(modal_title_pt)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.label(
                            RichText::new(&context_label)
                                .size(small_pt)
                                .color(palette.text_secondary),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::icons::egui_toolbar_icon_button(
                            ui,
                            scry_core::IconId::Xmark,
                            small_pt,
                            palette,
                            None,
                            "Close",
                        )
                        .clicked()
                        {
                            action = Some(KeybindCheatSheetAction::Close);
                        }
                        if crate::toolbar::ui_toolbar_button(ui, "Edit in Settings", palette)
                            .clicked()
                        {
                            action = Some(KeybindCheatSheetAction::OpenKeybindSettings);
                        }
                        if crate::toolbar::ui_toolbar_button(ui, "Export PNG", palette).clicked() {
                            action = Some(KeybindCheatSheetAction::RequestExportPng);
                        }
                        let scope_lbl = if state.show_all_plugins {
                            "All Plugins"
                        } else {
                            "Current Context"
                        };
                        if crate::toolbar::ui_toolbar_toggle_button_sized(
                            ui,
                            scope_lbl,
                            state.show_all_plugins,
                            crate::toolbar::scaled_egui_toolbar_width(112.0, ctrl_pt),
                            palette,
                        )
                        .clicked()
                        {
                            action = Some(KeybindCheatSheetAction::ToggleShowAll);
                        }
                    });
                });

                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let count_str = format!("{} / {}", state.matched_count, state.total_count);
                    let mut query_draft = state.query.clone();
                    let edit_resp = ui.add_sized(
                        vec2((modal_width - 70.0).max(160.0), (input_pt + 17.0).max(30.0)),
                        TextEdit::singleline(&mut query_draft)
                            .id(Id::unique("scry_keybind_help_input"))
                            .font(FontId::proportional(input_pt))
                            .hint_text("Filter shortcuts by action, category, or key..."),
                    );
                    if request_focus {
                        edit_resp.request_focus();
                    }
                    if query_draft != state.query {
                        action = Some(KeybindCheatSheetAction::SetQuery(query_draft));
                    }
                    ui.label(
                        RichText::new(count_str)
                            .size(small_pt)
                            .color(palette.text_secondary),
                    );
                });

                if let Some(status) = &state.export_status {
                    ui.add_space(6.0);
                    let (msg, col) = match status {
                        Ok(ok_msg) => (ok_msg.as_str(), palette.accent_green),
                        Err(err_msg) => (err_msg.as_str(), palette.danger),
                    };
                    ui.label(RichText::new(msg).size(small_pt).color(col));
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                if state.groups.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        ui.label(
                            RichText::new("No matching keybindings.")
                                .size(input_pt)
                                .color(palette.text_muted),
                        );
                        ui.add_space(20.0);
                    });
                    return;
                }

                let num_cols = if modal_width >= 640.0 { 2 } else { 1 };
                ScrollArea::vertical()
                    .id_salt("scry_keybind_help_groups")
                    .max_height(max_body_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let inner_w = (modal_width - 14.0).max(240.0);
                        show_multi_column_grid(ui, &state.groups, num_cols, inner_w, palette);
                    });
            });
        });

    action
}

/// Renders a chrome-free, multi-column `KeybindCheatSheet` poster offscreen via `scry-egui`'s
/// `wgpu` offscreen rasterizer.
pub fn render_keybind_cheat_sheet_png(
    title: &str,
    subtitle: &str,
    groups: &[KeybindCheatSheetGroup],
    width: u32,
    palette: AppPalette,
) -> Result<RenderedScreenshot, String> {
    let clamped_w = width.clamp(640, 3200);
    let num_cols = if clamped_w >= 1320 {
        3
    } else if clamped_w >= 860 {
        2
    } else {
        1
    };
    let mut opts = crate::screenshot::OffscreenRenderOptions::new(clamped_w, palette.bg_base);
    opts.palette = Some(palette);
    opts.crop_to_content_width = false;
    let empty_private = Arc::new(RwLock::new(std::collections::HashMap::new()));
    let title_owned = title.to_string();
    let subtitle_owned = subtitle.to_string();
    crate::screenshot::render_egui_offscreen_with_options(&opts, empty_private, |ui| {
        Frame::NONE
            .fill(palette.bg_base)
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                let inner_w = (clamped_w as f32 - 36.0).max(320.0);
                ui.set_width(inner_w);
                ui.label(
                    RichText::new(&title_owned)
                        .size(20.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(3.0);
                ui.label(
                    RichText::new(&subtitle_owned)
                        .size(12.0)
                        .color(palette.text_secondary),
                );
                ui.add_space(14.0);
                show_multi_column_grid(ui, groups, num_cols, inner_w, &palette);
            });
    })
}
