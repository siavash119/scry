//! Native centered `OpenTabsSearch` modal overlay (`Ctrl+Alt+f`) for `scry-egui`.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Label, Layout, Margin, Order,
    RichText, ScrollArea, Sense, Stroke, TextEdit, UiBuilder, vec2,
};
use scry_runtime::{OpenTabsSearchAction, OpenTabsSearchState};

use crate::theme::AppPalette;

const MODAL_MAX_WIDTH: f32 = 700.0;
const MODAL_TOP_OFFSET: f32 = 64.0;
const LIST_MAX_HEIGHT: f32 = 400.0;
const ROW_HEIGHT: f32 = 46.0;

pub fn show_open_tabs_search(
    ctx: &egui::Context,
    state: &OpenTabsSearchState,
    palette: &AppPalette,
    request_focus: bool,
) -> Option<OpenTabsSearchAction> {
    let viewport_rect = ctx.content_rect();
    let mut action: Option<OpenTabsSearchAction> = None;

    egui::Area::new(Id::unique("scry_open_tabs_search_backdrop"))
        .order(Order::Foreground)
        .fade_in(false)
        .fixed_pos(viewport_rect.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport_rect.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(128));
            if resp.clicked() {
                action = Some(OpenTabsSearchAction::Close);
            }
        });

    let modal_width = (viewport_rect.width() - 32.0).clamp(260.0, MODAL_MAX_WIDTH);
    let card_frame = Frame::NONE
        .fill(palette.bg_surface)
        .stroke(Stroke::new(1.5, palette.accent))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12));

    egui::Area::new(Id::unique("scry_open_tabs_search_modal"))
        .order(Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_TOP, vec2(0.0, MODAL_TOP_OFFSET))
        .show(ctx, |ui| {
            card_frame.show(ui, |ui| {
                ui.set_width(modal_width);

                ui.horizontal(|ui| {
                    let toggle_w = if state.is_private_window { 0.0 } else { 96.0 };
                    let input_w = (modal_width - toggle_w - 16.0).max(160.0);
                    let mut query_draft = state.query.clone();
                    let edit_resp = ui.add_sized(
                        vec2(input_w, 32.0),
                        TextEdit::singleline(&mut query_draft)
                            .id(Id::unique("scry_open_tabs_search_input"))
                            .font(FontId::proportional(14.0))
                            .hint_text("Search text across open tabs (substring or /regex/i)..."),
                    );
                    if request_focus {
                        edit_resp.request_focus();
                    }
                    if query_draft != state.query {
                        action = Some(OpenTabsSearchAction::SetQuery(query_draft));
                    }
                    if !state.is_private_window
                        && crate::ui_toolbar_toggle_button(
                            ui,
                            "All Windows",
                            state.all_windows,
                            palette,
                        )
                        .clicked()
                    {
                        action = Some(OpenTabsSearchAction::ToggleAllWindows);
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                if state.query.trim().is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("Type to search post and comment bodies across open tabs.")
                                .size(13.0)
                                .color(palette.text_muted),
                        );
                        ui.add_space(16.0);
                    });
                    return;
                }

                if state.hits.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("No matching posts in open tabs.")
                                .size(13.0)
                                .color(palette.text_muted),
                        );
                        ui.add_space(16.0);
                    });
                    return;
                }

                let last_sel_id = Id::unique("scry_open_tabs_search_last_sel");
                let last_sel: Option<(usize, u64)> =
                    ui.ctx().data_mut(|d| d.get_temp(last_sel_id));
                let cur_sel = (state.selected_idx, state.selection_rev);
                let selection_changed = last_sel != Some(cur_sel);
                if selection_changed {
                    ui.ctx().data_mut(|d| d.insert_temp(last_sel_id, cur_sel));
                }

                let scroll_y_mem_id = Id::unique("scry_open_tabs_search_scroll_y");
                let prev_scroll_y: f32 = ui
                    .ctx()
                    .data_mut(|d| d.get_temp::<f32>(scroll_y_mem_id))
                    .unwrap_or(0.0);
                let mut forced_scroll_y: Option<f32> = None;
                if selection_changed && !state.hits.is_empty() {
                    let idx = state.selected_idx.min(state.hits.len() - 1);
                    let row_top = (idx as f32) * ROW_HEIGHT;
                    let row_bottom = row_top + ROW_HEIGHT;
                    if row_top < prev_scroll_y {
                        forced_scroll_y = Some(row_top);
                    } else if row_bottom > prev_scroll_y + LIST_MAX_HEIGHT {
                        forced_scroll_y = Some((row_bottom - LIST_MAX_HEIGHT).max(0.0));
                    }
                }

                crate::scroll_ops::with_solid_vertical_scrollbar(ui, |ui| {
                    let mut sa = ScrollArea::vertical()
                        .id_salt("scry_open_tabs_search_results")
                        .max_height(LIST_MAX_HEIGHT)
                        .auto_shrink([false, true]);
                    if let Some(y) = forced_scroll_y {
                        sa = sa.vertical_scroll_offset(y);
                    }
                    let scroll_out =
                        sa.show_rows(ui, ROW_HEIGHT, state.hits.len(), |ui, row_range| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for idx in row_range {
                                let Some(hit) = state.hits.get(idx) else {
                                    continue;
                                };
                                let is_selected = idx == state.selected_idx;
                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), ROW_HEIGHT),
                                    Sense::click(),
                                );
                                let fill = if is_selected {
                                    palette.bg_card_hover
                                } else if row_resp.hovered() {
                                    palette.bg_card
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let stroke = if is_selected {
                                    Stroke::new(1.0, palette.accent)
                                } else {
                                    Stroke::NONE
                                };
                                ui.painter().rect(
                                    row_rect.shrink2(vec2(0.0, 1.0)),
                                    CornerRadius::same(6),
                                    fill,
                                    stroke,
                                    egui::StrokeKind::Inside,
                                );

                                let inner_rect = row_rect.shrink2(vec2(10.0, 4.0));
                                let mut row_ui = ui.new_child(
                                    UiBuilder::new()
                                        .max_rect(inner_rect)
                                        .layout(Layout::top_down(Align::Min)),
                                );
                                row_ui.set_clip_rect(inner_rect);
                                row_ui.spacing_mut().item_spacing.y = 2.0;

                                let badge_fg = palette.accent;
                                let [br, bg, bb, _] = badge_fg.to_srgba_unmultiplied();
                                let badge_bg = Color32::from_rgba_unmultiplied(br, bg, bb, 36);
                                let header = if hit.author.trim().is_empty() {
                                    hit.tab_title.clone()
                                } else {
                                    format!("{} · {}", hit.tab_title, hit.author)
                                };

                                row_ui.horizontal(|top_ui| {
                                    top_ui.spacing_mut().item_spacing.x = 6.0;
                                    Frame::NONE
                                        .fill(badge_bg)
                                        .stroke(Stroke::new(1.0, badge_fg))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(5, 1))
                                        .show(top_ui, |pill_ui| {
                                            pill_ui.label(
                                                RichText::new(hit.plugin_id.to_ascii_uppercase())
                                                    .size(10.0)
                                                    .strong()
                                                    .color(badge_fg),
                                            );
                                        });
                                    top_ui.add(
                                        Label::new(
                                            RichText::new(header)
                                                .size(11.5)
                                                .color(palette.text_muted),
                                        )
                                        .truncate(),
                                    );
                                });
                                row_ui.add(
                                    Label::new(
                                        RichText::new(&hit.snippet)
                                            .size(12.5)
                                            .color(palette.text_primary),
                                    )
                                    .truncate(),
                                );

                                if row_resp.clicked() {
                                    action = Some(OpenTabsSearchAction::Activate(Some(idx)));
                                }
                            }
                        });
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(scroll_y_mem_id, scroll_out.state.clamped_offset().y);
                    });
                });
            });
        });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;
    use scry_core::OpenTabSearchHit;

    #[test]
    fn test_open_tabs_search_smoke_and_scroll_into_view() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0));
        let hits: Vec<OpenTabSearchHit> = (0..30)
            .map(|i| OpenTabSearchHit {
                window_id: 1,
                tab_id: i + 1,
                plugin_id: "notes".to_string(),
                tab_title: format!("Note #{i}"),
                item_key: i + 100,
                author: "alice".to_string(),
                snippet: format!("Matched body snippet for paragraph {i}"),
                score: 120 - i as i32,
            })
            .collect();

        let mut state = OpenTabsSearchState {
            is_open: true,
            query: "Matched".to_string(),
            selected_idx: 0,
            selection_rev: 1,
            hits,
            ..OpenTabsSearchState::default()
        };

        // Frame 1: render at top (selected_idx = 0).
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let act = show_open_tabs_search(ui.ctx(), &state, &DARK_PALETTE, true);
                assert!(act.is_none());
            },
        );
        out1.textures_delta.clear();
        assert!(!out1.shapes.is_empty());

        // Frame 2: jump selection to row 22 (well below 400px viewport) and bump selection_rev.
        state.selected_idx = 22;
        state.selection_rev = 2;
        let mut scroll_y_after = 0.0_f32;
        for _ in 0..2 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let _ = show_open_tabs_search(ui.ctx(), &state, &DARK_PALETTE, false);
                },
            );
            out.textures_delta.clear();
            let scroll_y_mem_id = Id::unique("scry_open_tabs_search_scroll_y");
            scroll_y_after = ctx
                .data(|d| d.get_temp::<f32>(scroll_y_mem_id))
                .unwrap_or(0.0);
        }
        assert!(
            scroll_y_after > 200.0,
            "OpenTabsSearch must scroll viewport down when selecting off-screen row 22, got scroll_y={scroll_y_after}"
        );
    }
}
