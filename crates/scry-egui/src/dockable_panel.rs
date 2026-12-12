//! `DockablePanel` identifiers, state, docked `egui::Window` chrome, and detached `AuxiliaryWindow`
//! viewport hosting for `scry-egui`.

use std::collections::HashSet;

use scry_core::TabId;
use egui::{
    Align, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Stroke, Vec2,
};

use crate::plugin::EguiPanelMeta;
use crate::theme::{AppPalette, palette_to_visuals};

/// Stable compound identifier (`plugin_id` + `panel_key` + optional `tab_id`) for a
/// `BrowserShell` dockable panel.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct DockablePanelId {
    pub plugin_id: String,
    pub panel_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<TabId>,
}

impl DockablePanelId {
    pub fn new(plugin_id: impl Into<String>, panel_key: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: None,
        }
    }

    pub fn for_tab(
        plugin_id: impl Into<String>,
        panel_key: impl Into<String>,
        tab_id: TabId,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            panel_key: panel_key.into(),
            tab_id: Some(tab_id),
        }
    }

    pub fn is_tab_scoped(&self) -> bool {
        self.tab_id.is_some()
    }

    pub fn prefs_key(&self) -> String {
        format!("{}:{}", self.plugin_id, self.panel_key)
    }

    pub fn egui_window_id(&self, runtime_win_raw: u64) -> Id {
        Id::unique((
            "scry_docked_panel",
            runtime_win_raw,
            &self.plugin_id,
            &self.panel_key,
            self.tab_id,
        ))
    }

    pub fn viewport_id(&self) -> egui::ViewportId {
        egui::ViewportId::from_hash_of((
            "scry_aux_panel",
            &self.plugin_id,
            &self.panel_key,
            self.tab_id,
        ))
    }

    pub fn to_logical(&self) -> scry_runtime::LogicalPanelId {
        scry_runtime::LogicalPanelId {
            plugin_id: self.plugin_id.clone(),
            panel_key: self.panel_key.clone(),
            tab_id: self.tab_id,
        }
    }

    pub fn from_logical(id: &scry_runtime::LogicalPanelId) -> Self {
        Self {
            plugin_id: id.plugin_id.clone(),
            panel_key: id.panel_key.clone(),
            tab_id: id.tab_id,
        }
    }
}

/// User chrome action emitted by docked or detached `DockablePanel` header controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockablePanelUiAction {
    TogglePin,
    ToggleCollapse,
    ToggleAlwaysOnTop,
    ToggleDetach,
    Close,
}

/// Docking, pinning, collapse, and geometry state for a [`DockablePanelId`].
#[derive(Debug, Clone, PartialEq)]
pub struct DockablePanelState {
    pub is_open: bool,
    pub is_detached: bool,
    pub always_on_top: bool,
    pub is_collapsed: bool,
    pub opened_in_private: bool,
    pub pinned_tab_id: Option<TabId>,
    pub position: Option<Pos2>,
    pub detached_position: Option<Pos2>,
    pub width: f32,
    pub height: f32,
    pub min_width: f32,
    pub min_height: f32,
}

impl Default for DockablePanelState {
    fn default() -> Self {
        Self::new(420.0, 380.0, 300.0, 180.0)
    }
}

impl DockablePanelState {
    pub fn from_logical(st: &scry_runtime::LogicalPanelState) -> Self {
        Self {
            is_open: st.is_open,
            is_detached: st.is_detached,
            always_on_top: st.always_on_top,
            is_collapsed: st.is_collapsed,
            opened_in_private: st.opened_in_private,
            pinned_tab_id: st.pinned_tab_id,
            position: st.docked_pos.map(|(x, y)| Pos2::new(x, y)),
            detached_position: st.detached_pos.map(|(x, y)| Pos2::new(x, y)),
            width: st.width,
            height: st.height,
            min_width: st.min_width,
            min_height: st.min_height,
        }
    }

    pub fn new(width: f32, height: f32, min_width: f32, min_height: f32) -> Self {
        let min_w = min_width.max(160.0);
        let min_h = min_height.max(80.0);
        Self {
            is_open: false,
            is_detached: false,
            always_on_top: false,
            is_collapsed: false,
            opened_in_private: false,
            pinned_tab_id: None,
            position: None,
            detached_position: None,
            width: width.max(min_w),
            height: height.max(min_h),
            min_width: min_w,
            min_height: min_h,
        }
    }

    pub fn effective_width(&self) -> f32 {
        self.width.max(self.min_width).max(160.0)
    }

    pub fn effective_height(&self) -> f32 {
        self.height.max(self.min_height).max(80.0)
    }

    pub fn resolved_docked_pos(&self, constrain_rect: Rect) -> Pos2 {
        let w = self.effective_width();
        let h = self.effective_height();
        let default_pos = Pos2::new(
            constrain_rect.max.x - w - 20.0,
            constrain_rect.max.y - h - 20.0,
        );
        let raw = self.position.unwrap_or(default_pos);
        let min_x = constrain_rect.min.x + 8.0;
        let min_y = constrain_rect.min.y + 8.0;
        let max_x = (constrain_rect.max.x - w - 8.0).max(min_x);
        let max_y = (constrain_rect.max.y - 42.0 - 8.0).max(min_y);
        Pos2::new(raw.x.clamp(min_x, max_x), raw.y.clamp(min_y, max_y))
    }

    pub fn toggle_pin(&mut self, active_tab: Option<TabId>) {
        if self.pinned_tab_id.is_some() {
            self.pinned_tab_id = None;
        } else {
            self.pinned_tab_id = active_tab;
        }
    }

    pub fn clear_if_pinned_to_missing(&mut self, live_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && !live_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }

    pub fn clear_if_pinned_to_private(&mut self, private_tabs: &HashSet<TabId>) -> bool {
        if let Some(pinned) = self.pinned_tab_id
            && private_tabs.contains(&pinned)
        {
            self.pinned_tab_id = None;
            return true;
        }
        false
    }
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
    let init_pos = state.resolved_docked_pos(constrain_rect);
    let win_id = panel_id.egui_window_id(runtime_win_raw);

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
    let current_pos = state.position.unwrap_or(init_pos);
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
        state.position = Some(next_pos);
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
