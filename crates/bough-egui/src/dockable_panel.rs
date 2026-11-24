//! `DockablePanel` identifiers, state, docked `egui::Window` chrome, and detached `AuxiliaryWindow`
//! viewport hosting for `bough-egui`.

use std::collections::HashSet;

use bough_core::TabId;
use egui::{Align, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, RichText, Stroke, Vec2};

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
            "bough_docked_panel",
            runtime_win_raw,
            &self.plugin_id,
            &self.panel_key,
            self.tab_id,
        ))
    }

    pub fn viewport_id(&self) -> egui::ViewportId {
        egui::ViewportId::from_hash_of((
            "bough_aux_panel",
            &self.plugin_id,
            &self.panel_key,
            self.tab_id,
        ))
    }

    pub fn to_logical(&self) -> bough_runtime::LogicalPanelId {
        bough_runtime::LogicalPanelId {
            plugin_id: self.plugin_id.clone(),
            panel_key: self.panel_key.clone(),
            tab_id: self.tab_id,
        }
    }

    pub fn from_logical(id: &bough_runtime::LogicalPanelId) -> Self {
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
    pub fn from_logical(st: &bough_runtime::LogicalPanelState) -> Self {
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

/// Renders the header control bar inside a docked or detached `DockablePanel`.
pub fn render_panel_chrome_bar(
    ui: &mut egui::Ui,
    panel_id: &DockablePanelId,
    state: &DockablePanelState,
    meta: &EguiPanelMeta,
    palette: &AppPalette,
    out_actions: &mut Vec<DockablePanelUiAction>,
) {
    let p = *palette;
    ui.horizontal(|ui| {
        if let Some(ref badge) = meta.badge_text {
            Frame::NONE
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(RichText::new(badge).size(11.0).color(p.text_secondary));
                });
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !state.is_detached {
                if ui
                    .small_button(RichText::new("✕").color(p.text_secondary))
                    .on_hover_text("Close panel")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::Close);
                }
                if ui
                    .small_button(RichText::new("↗").color(p.text_primary))
                    .on_hover_text("Detach into standalone window")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::ToggleDetach);
                }
                let collapse_lbl = if state.is_collapsed { "▸" } else { "▾" };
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
                let pin_lbl = if is_pinned { "📌 Pinned" } else { "📌" };
                let pin_color = if is_pinned { p.accent } else { p.text_secondary };
                if ui
                    .small_button(RichText::new(pin_lbl).color(pin_color))
                    .on_hover_text("Pin panel to current tab")
                    .clicked()
                {
                    out_actions.push(DockablePanelUiAction::TogglePin);
                }
            }
        });
    });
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
    state.min_width = meta.min_width.max(160.0);
    state.min_height = meta.min_height.max(80.0);
    let init_pos = state.resolved_docked_pos(constrain_rect);
    let win_id = panel_id.egui_window_id(runtime_win_raw);

    let mut is_open = state.is_open;
    let p = *palette;
    let mut style = (*ctx.global_style()).clone();
    style.visuals = palette_to_visuals(&p);

    let frame = Frame::window(&style)
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10));

    let mut win = egui::Window::new(meta.title.clone())
        .id(win_id)
        .open(&mut is_open)
        .constrain_to(constrain_rect)
        .default_pos(init_pos)
        .default_size(Vec2::new(state.effective_width(), state.effective_height()))
        .min_size(Vec2::new(state.min_width, state.min_height))
        .resizable(!state.is_collapsed)
        .collapsible(false)
        .frame(frame);

    if state.position.is_none() {
        win = win.current_pos(init_pos);
    }

    let inner = win.show(ctx, |ui| {
        ui.set_style(style);
        render_panel_chrome_bar(ui, panel_id, state, meta, &p, &mut actions);
        if !state.is_collapsed {
            ui.separator();
            render_body(ui);
        }
    });

    if !is_open {
        actions.push(DockablePanelUiAction::Close);
    }

    if let Some(resp) = inner {
        let rect = resp.response.rect;
        state.position = Some(rect.min);
        if !state.is_collapsed {
            state.width = rect.width().max(state.min_width);
            state.height = rect.height().max(state.min_height);
        }
    }

    actions
}
