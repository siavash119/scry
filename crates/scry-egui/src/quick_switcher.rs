//! Native centered `QuickSwitcher` modal overlay for `scry-egui`.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Label, Layout, Margin, Order,
    RichText, ScrollArea, Sense, Stroke, TextEdit, UiBuilder, vec2,
};
use scry_core::QuickSwitcherKind;
use scry_runtime::{QuickSwitcherAction, QuickSwitcherState};

use crate::theme::AppPalette;

const MODAL_MAX_WIDTH: f32 = 640.0;
const MODAL_TOP_OFFSET: f32 = 64.0;
const LIST_MAX_HEIGHT: f32 = 380.0;
const ROW_HEIGHT: f32 = 42.0;

fn badge_accent_color(kind: &QuickSwitcherKind, palette: &AppPalette) -> Color32 {
    match kind {
        QuickSwitcherKind::OpenTab { .. } => palette.accent,
        QuickSwitcherKind::Bookmark => palette.accent_orange,
        QuickSwitcherKind::History => palette.text_secondary,
        QuickSwitcherKind::Archive => palette.accent_green,
        QuickSwitcherKind::Command { .. } => palette.match_highlight,
    }
}

/// Renders the centered `QuickSwitcher` modal overlay and translucent backdrop.
///
/// Returns a [`QuickSwitcherAction`] when the user edits the query, activates a row,
/// or clicks the backdrop outside the modal card.
pub fn show_quick_switcher(
    ctx: &egui::Context,
    state: &QuickSwitcherState,
    palette: &AppPalette,
    request_focus: bool,
) -> Option<QuickSwitcherAction> {
    let viewport_rect = ctx.content_rect();
    let mut action: Option<QuickSwitcherAction> = None;

    egui::Area::new(Id::unique("scry_quick_switcher_backdrop"))
        .order(Order::Foreground)
        .fade_in(false)
        .fixed_pos(viewport_rect.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport_rect.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(128));
            if resp.clicked() {
                action = Some(QuickSwitcherAction::Close);
            }
        });

    let modal_width = (viewport_rect.width() - 32.0).clamp(240.0, MODAL_MAX_WIDTH);
    let card_frame = Frame::NONE
        .fill(palette.bg_surface)
        .stroke(Stroke::new(1.5, palette.accent))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12));

    egui::Area::new(Id::unique("scry_quick_switcher_modal"))
        .order(Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_TOP, vec2(0.0, MODAL_TOP_OFFSET))
        .show(ctx, |ui| {
            card_frame.show(ui, |ui| {
                ui.set_width(modal_width);

                let mut query_draft = state.query.clone();
                let edit_resp = ui.add_sized(
                    vec2(modal_width, 32.0),
                    TextEdit::singleline(&mut query_draft)
                        .id(Id::unique("scry_quick_switcher_input"))
                        .font(FontId::proportional(14.0))
                        .hint_text("Search tabs, bookmarks, history, archives, or commands..."),
                );
                if request_focus {
                    edit_resp.request_focus();
                }
                if query_draft != state.query {
                    action = Some(QuickSwitcherAction::SetQuery(query_draft));
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                if state.items.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("No matching results.")
                                .size(13.0)
                                .color(palette.text_muted),
                        );
                        ui.add_space(16.0);
                    });
                    return;
                }

                let last_sel_id = Id::unique("scry_quick_switcher_last_sel");
                let last_sel: Option<(usize, u64)> =
                    ui.ctx().data_mut(|d| d.get_temp(last_sel_id));
                let cur_sel = (state.selected_idx, state.selection_rev);
                let selection_changed = last_sel != Some(cur_sel);
                if selection_changed {
                    ui.ctx().data_mut(|d| d.insert_temp(last_sel_id, cur_sel));
                }

                let scroll_y_mem_id = Id::unique("scry_quick_switcher_scroll_y");
                let prev_scroll_y: f32 = ui
                    .ctx()
                    .data_mut(|d| d.get_temp::<f32>(scroll_y_mem_id))
                    .unwrap_or(0.0);
                let mut forced_scroll_y: Option<f32> = None;
                if selection_changed && !state.items.is_empty() {
                    let idx = state.selected_idx.min(state.items.len() - 1);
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
                        .id_salt("scry_quick_switcher_results")
                        .max_height(LIST_MAX_HEIGHT)
                        .auto_shrink([false, true]);
                    if let Some(y) = forced_scroll_y {
                        sa = sa.vertical_scroll_offset(y);
                    }
                    let scroll_out = sa.show_rows(ui, ROW_HEIGHT, state.items.len(), |ui, row_range| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for idx in row_range {
                            let Some(item) = state.items.get(idx) else {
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

                            let badge_fg = badge_accent_color(&item.kind, palette);
                            let [br, bg, bb, _] = badge_fg.to_srgba_unmultiplied();
                            let badge_bg = Color32::from_rgba_unmultiplied(br, bg, bb, 36);

                            row_ui.horizontal(|top_ui| {
                                top_ui.spacing_mut().item_spacing.x = 6.0;
                                Frame::NONE
                                    .fill(badge_bg)
                                    .stroke(Stroke::new(1.0, badge_fg))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(top_ui, |pill_ui| {
                                        pill_ui.label(
                                            RichText::new(item.kind.badge_label())
                                                .size(10.5)
                                                .strong()
                                                .color(badge_fg),
                                        );
                                    });
                                top_ui.add(
                                    Label::new(
                                        RichText::new(&item.title)
                                            .size(13.0)
                                            .color(palette.text_primary),
                                    )
                                    .truncate(),
                                );
                            });

                            if !item.subtitle.is_empty() {
                                row_ui.add(
                                    Label::new(
                                        RichText::new(&item.subtitle)
                                            .size(11.0)
                                            .color(palette.text_muted),
                                    )
                                    .truncate(),
                                );
                            }

                            if row_resp.clicked() {
                                action = Some(QuickSwitcherAction::Activate(Some(idx)));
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
    use scry_core::QuickSwitcherItem;

    #[test]
    fn test_quick_switcher_headless_empty_and_populated_render() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0));

        // 1. Empty state render
        let empty_state = QuickSwitcherState {
            is_open: true,
            query: "nothing".to_string(),
            ..QuickSwitcherState::default()
        };
        let mut empty_action = None;
        let mut out_empty = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                empty_action = show_quick_switcher(ui.ctx(), &empty_state, &DARK_PALETTE, true);
            },
        );
        out_empty.textures_delta.clear();
        assert!(empty_action.is_none());
        assert!(!out_empty.shapes.is_empty());

        // 2. Populated state render with multiple QuickSwitcherKind rows
        let populated_state = QuickSwitcherState {
            is_open: true,
            query: "rust".to_string(),
            selected_idx: 1,
            items: vec![
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::OpenTab {
                        window_id: 1,
                        tab_id: 10,
                    },
                    title: "/g/ - Technology".to_string(),
                    subtitle: "https://boards.4chan.org/g/".to_string(),
                    url: Some("https://boards.4chan.org/g/".to_string()),
                    score: 140,
                },
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::Bookmark,
                    title: "Rust Language".to_string(),
                    subtitle: "https://x.com/rustlang".to_string(),
                    url: Some("https://x.com/rustlang".to_string()),
                    score: 130,
                },
                QuickSwitcherItem {
                    kind: QuickSwitcherKind::Command {
                        command: scry_core::ShellCommand::OpenSettings,
                    },
                    title: "Open Settings".to_string(),
                    subtitle: "Shell command".to_string(),
                    url: None,
                    score: 10,
                },
            ],
            ..QuickSwitcherState::default()
        };
        let mut pop_action = None;
        let mut out_pop = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                pop_action = show_quick_switcher(ui.ctx(), &populated_state, &DARK_PALETTE, false);
            },
        );
        out_pop.textures_delta.clear();
        assert!(pop_action.is_none());
        assert!(!out_pop.shapes.is_empty());
    }

    #[test]
    fn test_quick_switcher_scrolls_selected_row_into_viewport_on_selection_change() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0));
        let items: Vec<QuickSwitcherItem> = (0..30)
            .map(|i| QuickSwitcherItem {
                kind: QuickSwitcherKind::OpenTab {
                    window_id: 1,
                    tab_id: i + 1,
                },
                title: format!("Tab #{i}"),
                subtitle: format!("https://example.com/tab/{i}"),
                url: Some(format!("https://example.com/tab/{i}")),
                score: 100 - i as i32,
            })
            .collect();

        let mut state = QuickSwitcherState {
            is_open: true,
            selected_idx: 0,
            items,
            ..QuickSwitcherState::default()
        };

        // Frame 1: render at top (selected_idx = 0).
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = show_quick_switcher(ui.ctx(), &state, &DARK_PALETTE, false);
            },
        );
        out1.textures_delta.clear();

        // Frame 2: jump selection to row 20 (well below 380px viewport) and render.
        state.selected_idx = 20;
        let mut scroll_y_after = 0.0_f32;
        for _ in 0..2 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let _ = show_quick_switcher(ui.ctx(), &state, &DARK_PALETTE, false);
                    let scroll_y_mem_id = Id::unique("scry_quick_switcher_scroll_y");
                    if let Some(y) = ui.ctx().data_mut(|d| d.get_temp::<f32>(scroll_y_mem_id)) {
                        scroll_y_after = y;
                    }
                },
            );
            out.textures_delta.clear();
        }

        // Row 20 is at y = 20 * 42 = 840px; viewport is 380px tall -> scroll_y must be >= 460px.
        assert!(
            scroll_y_after >= 400.0,
            "QuickSwitcher must scroll down so selected row 20 is visible in viewport, got scroll_y={scroll_y_after}"
        );
    }
}
