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

/// Renders the single-row Iced-style header control bar inside a docked or detached `DockablePanel`.
pub fn render_panel_chrome_bar(
    ui: &mut egui::Ui,
    panel_id: &DockablePanelId,
    state: &DockablePanelState,
    meta: &EguiPanelMeta,
    palette: &AppPalette,
    out_actions: &mut Vec<DockablePanelUiAction>,
) -> Vec2 {
    let p = *palette;
    let avail_w = ui.available_width().max(120.0);
    let mut drag_delta = Vec2::ZERO;
    ui.allocate_ui_with_layout(
        Vec2::new(avail_w, 22.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.set_max_width(avail_w);
            ui.spacing_mut().item_spacing.x = 4.0;
            if !state.is_detached {
                if ui
                    .small_button(RichText::new("✕").color(p.text_secondary))
                    .on_hover_text("Close panel")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::Close);
                }
                let detach_lbl = if avail_w >= 280.0 { "↗ Detach" } else { "↗" };
                if ui
                    .small_button(RichText::new(detach_lbl).color(p.text_primary))
                    .on_hover_text("Detach into standalone window")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::ToggleDetach);
                }
                let collapse_lbl = if state.is_collapsed { "▢" } else { "—" };
                if ui
                    .small_button(RichText::new(collapse_lbl).color(p.text_primary))
                    .on_hover_text("Collapse / expand panel body")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::ToggleCollapse);
                }
            } else {
                if ui
                    .small_button(RichText::new("✕").color(p.text_secondary))
                    .on_hover_text("Close panel")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::Close);
                }
                if ui
                    .small_button(RichText::new("↙ Dock").color(p.text_primary))
                    .on_hover_text("Dock back into browser window")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::ToggleDetach);
                }
                let aot_color = if state.always_on_top {
                    p.accent
                } else {
                    p.text_secondary
                };
                if ui
                    .small_button(RichText::new("⬆ Top").color(aot_color))
                    .on_hover_text("Always on top")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::ToggleAlwaysOnTop);
                }
            }

            if !panel_id.is_tab_scoped() {
                let is_pinned = state.pinned_tab_id.is_some();
                let pin_lbl = if is_pinned { "● Pinned" } else { "○ Pin" };
                let pin_color = if is_pinned { p.accent } else { p.text_secondary };
                if ui
                    .add(
                        egui::Button::new(RichText::new(pin_lbl).color(pin_color))
                            .small()
                            .min_size(Vec2::new(70.0, 0.0)),
                    )
                    .on_hover_text("Pin panel to current tab")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::TogglePin);
                }
            }

            let rem_left = ui.available_width().max(20.0);
            let left_resp = ui.allocate_ui_with_layout(
                Vec2::new(rem_left, 22.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_max_width(rem_left);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if !state.is_detached {
                        ui.add(
                            egui::Label::new(RichText::new("⠿").size(12.0).color(p.text_muted))
                                .selectable(false),
                        );
                    }
                    if !meta.title.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&meta.title).size(12.5).color(p.text_primary),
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
                                        RichText::new(badge).size(11.0).color(p.text_secondary),
                                    )
                                    .truncate()
                                    .selectable(false),
                                );
                            });
                    }
                },
            );
            let drag_id = ui.scope_id().with(("scry_panel_chrome_drag", panel_id));
            let drag_resp = ui.interact(left_resp.response.rect, drag_id, egui::Sense::drag());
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
        },
    );
    drag_delta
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
        let hdr_resp = Frame::NONE
            .fill(p.bg_card)
            .corner_radius(if state.is_collapsed {
                CornerRadius::same(5)
            } else {
                CornerRadius {
                    nw: 5,
                    ne: 5,
                    sw: 0,
                    se: 0,
                }
            })
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                header_drag_delta =
                    render_panel_chrome_bar(ui, panel_id, state, meta, &p, &mut actions);
            });
        if !state.is_collapsed {
            let hr = hdr_resp.response.rect;
            ui.painter().line_segment(
                [egui::pos2(hr.min.x, hr.max.y), egui::pos2(hr.max.x, hr.max.y)],
                Stroke::new(1.0, p.border_color),
            );
            let body_max_h = ui.available_height().max(80.0);
            ScrollArea::vertical()
                .id_salt(("scry_egui_docked_panel_scroll", win_id))
                .max_height(body_max_h)
                .auto_shrink([false, false])
                .content_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    render_body(ui);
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
