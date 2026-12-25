//! `DockablePanel` identifiers, state, docked `egui::Window` chrome, and detached `AuxiliaryWindow`
//! viewport hosting for `scry-egui`.

use egui::{
    Align, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Stroke, Vec2,
};
pub use scry_runtime::{
    LogicalPanelId as DockablePanelId, LogicalPanelState as DockablePanelState,
    LogicalPanelUiAction as DockablePanelUiAction,
};

use crate::plugin::EguiPanelMeta;
use crate::theme::{AppPalette, palette_to_visuals};

/// Stable `egui::Id` for a docked `DockablePanel` window inside `runtime_win_raw`.
pub fn panel_egui_window_id(panel_id: &DockablePanelId, runtime_win_raw: u64) -> Id {
    Id::unique((
        "scry_docked_panel",
        runtime_win_raw,
        &panel_id.plugin_id,
        &panel_id.panel_key,
        panel_id.tab_id,
    ))
}

/// Stable `egui::ViewportId` for a detached `DockablePanel` auxiliary OS window.
pub fn panel_viewport_id(panel_id: &DockablePanelId) -> egui::ViewportId {
    egui::ViewportId::from_hash_of((
        "scry_aux_panel",
        &panel_id.plugin_id,
        &panel_id.panel_key,
        panel_id.tab_id,
    ))
}

const PANEL_HEADER_ROW_HEIGHT: f32 = 22.0;
const PANEL_HEADER_MARGIN_X: i8 = 10;
const PANEL_HEADER_MARGIN_Y: i8 = 5;

#[derive(Clone, Default)]
struct CachedHeaderGeometry {
    bar_rect: Option<Rect>,
    button_rects: Vec<Rect>,
}

/// Renders the full-width top header bar (background frame + drag surface + controls) for a
/// docked or detached `DockablePanel`. The entire non-button top bar is draggable while header
/// buttons remain cleanly clickable without triggering drag or OS window movement.
pub fn render_panel_header_bar(
    ui: &mut egui::Ui,
    panel_id: &DockablePanelId,
    state: &DockablePanelState,
    meta: &EguiPanelMeta,
    palette: &AppPalette,
    corner_radius: CornerRadius,
    out_actions: &mut Vec<DockablePanelUiAction>,
) -> (Rect, Vec2) {
    let p = *palette;
    let drag_id = ui.scope_id().with(("scry_panel_chrome_drag", panel_id));
    let cached: CachedHeaderGeometry = ui
        .ctx()
        .data(|d| d.get_temp(drag_id))
        .unwrap_or_default();

    let fallback_h = PANEL_HEADER_ROW_HEIGHT + f32::from(PANEL_HEADER_MARGIN_Y) * 2.0;
    let full_w = ui.available_width().max(120.0 + f32::from(PANEL_HEADER_MARGIN_X) * 2.0);
    let interact_rect = cached
        .bar_rect
        .filter(|r| (r.min.x - ui.cursor().min.x).abs() < 2.0 && (r.min.y - ui.cursor().min.y).abs() < 2.0)
        .unwrap_or_else(|| Rect::from_min_size(ui.cursor().min, Vec2::new(full_w, fallback_h)));

    let pointer_in_cached_btn = ui.ctx().input(|i| {
        let cur_in_btn = i
            .pointer
            .hover_pos()
            .or_else(|| i.pointer.latest_pos())
            .is_some_and(|pos| cached.button_rects.iter().any(|r| r.contains(pos)));
        let origin_in_btn = i
            .pointer
            .press_origin()
            .is_some_and(|pos| cached.button_rects.iter().any(|r| r.contains(pos)));
        cur_in_btn || origin_in_btn
    });

    // Register the full-bar drag interaction *before* laying out the buttons (so buttons sit on top)
    // and skip it whenever the pointer or press origin is over a header button so egui 0.38's
    // Sense::drag() never hijacks button clicks or fires ViewportCommand::StartDrag on mouse-down.
    let drag_resp = if !pointer_in_cached_btn {
        Some(ui.interact(interact_rect, drag_id, egui::Sense::drag()))
    } else {
        None
    };

    let mut button_rects = Vec::with_capacity(4);
    let hdr_resp = Frame::NONE
        .fill(p.bg_card)
        .corner_radius(corner_radius)
        .inner_margin(Margin::symmetric(PANEL_HEADER_MARGIN_X, PANEL_HEADER_MARGIN_Y))
        .show(ui, |ui| {
            render_panel_chrome_bar(
                ui,
                panel_id,
                state,
                meta,
                &p,
                out_actions,
                &mut button_rects,
            );
        });
    let actual_bar_rect = hdr_resp.response.rect;

    let pointer_in_actual_btn = ui.ctx().input(|i| {
        let cur_in_btn = i
            .pointer
            .hover_pos()
            .or_else(|| i.pointer.latest_pos())
            .is_some_and(|pos| button_rects.iter().any(|r| r.contains(pos)));
        let origin_in_btn = i
            .pointer
            .press_origin()
            .is_some_and(|pos| button_rects.iter().any(|r| r.contains(pos)));
        cur_in_btn || origin_in_btn
    });

    ui.ctx().data_mut(|d| {
        d.insert_temp(
            drag_id,
            CachedHeaderGeometry {
                bar_rect: Some(actual_bar_rect),
                button_rects,
            },
        );
    });

    let mut drag_delta = Vec2::ZERO;
    if let Some(drag_resp) = drag_resp
        && !pointer_in_actual_btn
    {
        if drag_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if state.is_detached {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::StartDrag);
            } else {
                drag_delta = drag_resp.drag_delta();
            }
        } else if drag_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }

    (actual_bar_rect, drag_delta)
}

/// Renders the single-row Iced-style header control bar inside a docked or detached `DockablePanel`.
fn render_panel_chrome_bar(
    ui: &mut egui::Ui,
    panel_id: &DockablePanelId,
    state: &DockablePanelState,
    meta: &EguiPanelMeta,
    palette: &AppPalette,
    out_actions: &mut Vec<DockablePanelUiAction>,
    out_button_rects: &mut Vec<Rect>,
) {
    let p = *palette;
    let avail_w = ui.available_width().max(120.0);
    ui.allocate_ui_with_layout(
        Vec2::new(avail_w, PANEL_HEADER_ROW_HEIGHT),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.set_max_width(avail_w);
            ui.spacing_mut().item_spacing.x = 4.0;
            let sz = crate::theme::ui_chrome_font_sizes(ui);
            let (ctrl_pt, small_pt) = (sz.control, sz.small);
            if !state.is_detached {
                let r = crate::icons::egui_ghost_icon_button(
                    ui,
                    scry_core::IconId::Xmark,
                    12.0,
                    &p,
                    None,
                    "Close panel",
                );
                out_button_rects.push(r.rect);
                if r.clicked() {
                    out_actions.push(DockablePanelUiAction::Close);
                }
                let r = crate::icons::egui_ghost_icon_button(
                    ui,
                    scry_core::IconId::ArrowUpRightFromSquare,
                    11.5,
                    &p,
                    None,
                    "Detach into standalone window",
                );
                out_button_rects.push(r.rect);
                if r.clicked() {
                    out_actions.push(DockablePanelUiAction::ToggleDetach);
                }
                let r = crate::icons::egui_ghost_icon_button(
                    ui,
                    if state.is_collapsed {
                        scry_core::IconId::ChevronUp
                    } else {
                        scry_core::IconId::ChevronDown
                    },
                    11.5,
                    &p,
                    None,
                    if state.is_collapsed {
                        "Expand panel"
                    } else {
                        "Collapse panel"
                    },
                );
                out_button_rects.push(r.rect);
                if r.clicked() {
                    out_actions.push(DockablePanelUiAction::ToggleCollapse);
                }
            } else {
                let r = crate::icons::egui_ghost_icon_button(
                    ui,
                    scry_core::IconId::Xmark,
                    12.0,
                    &p,
                    None,
                    "Close panel",
                );
                out_button_rects.push(r.rect);
                if r.clicked() {
                    out_actions.push(DockablePanelUiAction::Close);
                }
                let r = crate::icons::egui_ghost_icon_button(
                    ui,
                    scry_core::IconId::WindowRestore,
                    11.5,
                    &p,
                    None,
                    "Dock back into browser window",
                );
                out_button_rects.push(r.rect);
                if r.clicked() {
                    out_actions.push(DockablePanelUiAction::ToggleDetach);
                }
                let r = crate::toolbar::ui_toolbar_toggle_button(
                    ui,
                    "Top",
                    state.always_on_top,
                    &p,
                )
                .on_hover_text("Always on top");
                out_button_rects.push(r.rect);
                if r.clicked() {
                    out_actions.push(DockablePanelUiAction::ToggleAlwaysOnTop);
                }
            }

            if !panel_id.is_tab_scoped() {
                let is_pinned = state.pinned_tab_id.is_some();
                let r = crate::icons::egui_ghost_icon_button(
                    ui,
                    scry_core::IconId::Thumbtack,
                    11.5,
                    &p,
                    is_pinned.then_some(p.accent),
                    if is_pinned {
                        "Pinned to tab (click to unpin)"
                    } else {
                        "Pin panel to current tab"
                    },
                );
                out_button_rects.push(r.rect);
                if r.clicked() {
                    out_actions.push(DockablePanelUiAction::TogglePin);
                }
            }

            let rem_left = ui.available_width().max(20.0);
            ui.allocate_ui_with_layout(
                Vec2::new(rem_left, PANEL_HEADER_ROW_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_max_width(rem_left);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if !state.is_detached {
                        ui.add(
                            egui::Label::new(
                                RichText::new("⠿").size(ctrl_pt).color(p.text_muted),
                            )
                            .selectable(false),
                        );
                    }
                    if !meta.title.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&meta.title)
                                    .size(ctrl_pt + 0.5)
                                    .color(p.text_primary),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    }
                    if let Some(ref badge) = meta.badge_text {
                        Frame::NONE
                            .fill(p.bg_input)
                            .stroke(Stroke::new(1.0, p.border_subtle))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(badge)
                                            .size(small_pt)
                                            .color(p.text_secondary),
                                    )
                                    .truncate()
                                    .selectable(false),
                                );
                            });
                    }
                },
            );
        },
    );
}

/// Hosts a docked `DockablePanel` inside an `egui::Window` constrained to `constrain_rect`.
#[allow(clippy::too_many_arguments)]
pub fn show_docked_panel_window(
    ctx: &egui::Context,
    runtime_win_raw: u64,
    constrain_rect: Rect,
    panel_id: &DockablePanelId,
    state: &mut DockablePanelState,
    meta: &EguiPanelMeta,
    palette: &AppPalette,
    render_body: impl FnOnce(&mut egui::Ui),
) -> Vec<DockablePanelUiAction> {
    let mut actions = Vec::new();
    if !state.is_open {
        return actions;
    }
    state.min_width = meta.min_width.max(160.0);
    state.min_height = meta.min_height.max(80.0);
    let (init_x, init_y) = state.resolved_docked_pos(
        scry_runtime::PanelBounds::new(
            constrain_rect.min.x,
            constrain_rect.min.y,
            constrain_rect.max.x,
            constrain_rect.max.y,
        ),
        42.0,
    );
    let init_pos = Pos2::new(init_x, init_y);
    let win_id = panel_egui_window_id(panel_id, runtime_win_raw);

    let p = *palette;
    let mut style = (*ctx.global_style()).clone();
    style.visuals = palette_to_visuals(&p);

    let frame = Frame::window(&style)
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.5, p.accent))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::ZERO);

    let max_win_h = (constrain_rect.height() - 24.0).max(state.min_height);
    let docked_min_h = meta
        .preferred_docked_height
        .unwrap_or(state.min_height)
        .max(state.min_height)
        .min(max_win_h);
    let current_pos = state
        .docked_pos
        .map_or(init_pos, |(x, y)| Pos2::new(x, y));
    let mut win = egui::Window::new(meta.title.clone())
        .id(win_id)
        .title_bar(false)
        .movable(false)
        .constrain_to(constrain_rect)
        .current_pos(current_pos)
        .vscroll(false)
        .collapsible(false)
        .frame(frame);

    win = if state.is_collapsed {
        win.default_size(Vec2::new(state.effective_width(), 32.0))
            .min_size(Vec2::new(state.min_width, 32.0))
            .max_height(36.0)
            .resizable(false)
    } else {
        win.default_size(Vec2::new(
            state.effective_width(),
            state.effective_height().max(docked_min_h),
        ))
        .min_size(Vec2::new(state.min_width, docked_min_h))
        .max_height(max_win_h)
        .resizable(true)
    };

    let mut header_drag_delta = Vec2::ZERO;
    let inner = win.show(ctx, |ui| {
        ui.set_style(style);
        ui.spacing_mut().item_spacing.y = 0.0;
        let corner_radius = if state.is_collapsed {
            CornerRadius::same(5)
        } else {
            CornerRadius {
                nw: 5,
                ne: 5,
                sw: 0,
                se: 0,
            }
        };
        let (hr, drag_delta) = render_panel_header_bar(
            ui,
            panel_id,
            state,
            meta,
            &p,
            corner_radius,
            &mut actions,
        );
        header_drag_delta = drag_delta;
        if !state.is_collapsed {
            ui.painter().line_segment(
                [egui::pos2(hr.min.x, hr.max.y), egui::pos2(hr.max.x, hr.max.y)],
                Stroke::new(1.0, p.border_color),
            );
            let body_max_h = ui.available_height().max(80.0);
            crate::scroll_ops::with_solid_vertical_scrollbar(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt(("scry_egui_docked_panel_scroll", win_id))
                    .max_height(body_max_h)
                    .auto_shrink([false, false])
                    .content_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        render_body(ui);
                    });
            });
        }
    });

    if let Some(resp) = inner {
        let rect = resp.response.rect;
        let mut next_pos = rect.min + header_drag_delta;
        let max_x = (constrain_rect.max.x - rect.width()).max(constrain_rect.min.x);
        let max_y = (constrain_rect.max.y - rect.height()).max(constrain_rect.min.y);
        next_pos.x = next_pos.x.clamp(constrain_rect.min.x, max_x);
        next_pos.y = next_pos.y.clamp(constrain_rect.min.y, max_y);
        state.docked_pos = Some((next_pos.x, next_pos.y));
        if header_drag_delta != Vec2::ZERO {
            ctx.request_repaint();
        }
        if !state.is_collapsed {
            state.width = rect.width().max(state.min_width);
            state.height = rect.height().max(state.min_height);
        }
    }

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;

    #[test]
    fn detached_header_buttons_click_without_triggering_start_drag_while_top_bar_drags() {
        let ctx = egui::Context::default();
        let panel_id = DockablePanelId::workspace("chan", "quick_reply");
        let mut state = DockablePanelState::new(420.0, 320.0, 280.0, 180.0);
        state.is_open = true;
        state.is_detached = true;
        let meta = EguiPanelMeta::new("Reply to /g/12345").with_badge("4chan");
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 320.0));

        // Frame 1: warm layout so header and button rects are measured & cached.
        let mut bar_rect = Rect::NOTHING;
        let mut warm = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let mut actions = Vec::new();
                let (hr, _) = render_panel_header_bar(
                    ui,
                    &panel_id,
                    &state,
                    &meta,
                    &DARK_PALETTE,
                    CornerRadius::ZERO,
                    &mut actions,
                );
                bar_rect = hr;
            },
        );
        warm.textures_delta.clear();
        assert!(bar_rect.height() >= 28.0 && bar_rect.width() >= 300.0);

        // Locate the rightmost button (`✕` Close) near the right inner margin of the header bar.
        let close_pos = Pos2::new(bar_rect.max.x - 16.0, bar_rect.center().y);

        // Hover then press+release on `✕`: must fire Close and NEVER ViewportCommand::StartDrag.
        let mut saw_start_drag_on_btn = false;
        let mut saw_close = false;
        for events in [
            vec![egui::Event::PointerMoved(close_pos)],
            vec![egui::Event::PointerButton {
                pos: close_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos: close_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut actions = Vec::new();
                    let _ = render_panel_header_bar(
                        ui,
                        &panel_id,
                        &state,
                        &meta,
                        &DARK_PALETTE,
                        CornerRadius::ZERO,
                        &mut actions,
                    );
                    if actions.contains(&DockablePanelUiAction::Close) {
                        saw_close = true;
                    }
                },
            );
            out.textures_delta.clear();
            for vp in out.viewport_output.values() {
                if vp
                    .commands
                    .iter()
                    .any(|c| matches!(c, egui::ViewportCommand::StartDrag))
                {
                    saw_start_drag_on_btn = true;
                }
            }
        }
        assert!(
            !saw_start_drag_on_btn,
            "Clicking detached header Close button must NOT trigger ViewportCommand::StartDrag"
        );
        assert!(saw_close, "Clicking detached header Close button must emit Close");

        // Now drag on the top margin / title area of the top bar: MUST trigger StartDrag.
        let title_pos = Pos2::new(bar_rect.min.x + 24.0, bar_rect.min.y + 3.0);
        let mut saw_start_drag_on_bar = false;
        for events in [
            vec![egui::Event::PointerMoved(title_pos)],
            vec![egui::Event::PointerButton {
                pos: title_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::PointerMoved(title_pos + Vec2::new(12.0, 4.0))],
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut actions = Vec::new();
                    let _ = render_panel_header_bar(
                        ui,
                        &panel_id,
                        &state,
                        &meta,
                        &DARK_PALETTE,
                        CornerRadius::ZERO,
                        &mut actions,
                    );
                },
            );
            out.textures_delta.clear();
            for vp in out.viewport_output.values() {
                if vp
                    .commands
                    .iter()
                    .any(|c| matches!(c, egui::ViewportCommand::StartDrag))
                {
                    saw_start_drag_on_bar = true;
                }
            }
        }
        assert!(
            saw_start_drag_on_bar,
            "Dragging non-button top-bar margin/title must trigger ViewportCommand::StartDrag"
        );
    }
}
