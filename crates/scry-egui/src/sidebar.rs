//! Tree Style Tab sidebar chrome (`egui::Panel::left`) for `scry-egui`: address bar,
//! `RouteHistory` Back/Forward (`◀`/`▶`), plugin header actions, nested tabs with collapse
//! chevrons and rolled-up `TabBadge`s, drag-and-drop reparenting/reordering, context actions,
//! `PrivateTab` creation, and `ClosedTabEntry` / `ClosedWindowEntry` undo history.

use scry_core::{
    HistoryPruneOp, ShellCommand, SidebarTabStyle, SubtreeDropPos, TabId, TabModifyOp, TreeArrange,
};
use scry_runtime::{
    RouterHeaderAction, RuntimeWindowId, ShellAction, SidebarBadgeKind, SidebarHeaderButtonModel,
};
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit,
};

use crate::input::focus_and_select_all_text_edit;
use crate::shell::{BrowserShell, TabDragState};
use crate::theme::{AppPalette, contrast_text_on_color};

pub fn sidebar_url_input_id(wid: RuntimeWindowId) -> Id {
    Id::unique(("scry_sidebar_url_input", wid))
}

pub fn sidebar_rename_input_id(wid: RuntimeWindowId) -> Id {
    Id::unique(("scry_sidebar_rename_input", wid))
}

/// Returns the laid-out screen-space [`egui::Rect`] of `tab_id`'s row in `wid`'s sidebar from the
/// most recent UI pass.
pub fn sidebar_tab_row_rect(
    ctx: &egui::Context,
    wid: RuntimeWindowId,
    tab_id: TabId,
) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp::<egui::Rect>(Id::unique(("scry_tab_row_rect", wid, tab_id))))
}

enum DeferredSidebarOp {
    NavigateBack,
    NavigateForward,
    SubmitUrl,
    OpenSettings,
    PluginHeaderAction { plugin_id: String, action_id: String },
    ToggleHistory,
    ToggleContextSidebar,
    ToggleMinimap,
    SelectTab(TabId),
    ToggleTabSelection(TabId),
    SelectTabRangeTo(TabId),
    ClearTabSelection,
    ToggleCollapse(TabId),
    CloseTab(TabId),
    CloseChildTabs(TabId),
    CloseSubtreeDeadTabs(TabId),
    StartRename(TabId, String),
    ToggleWatchTab(TabId),
    CommitRename(TabId, String),
    CancelRename,
    AddChildBlank { parent: Option<TabId>, is_private: bool },
    ShellCmd(ShellCommand),
    TearOffSubtree(TabId),
    Arrange(TreeArrange),
    ReopenClosedTab(usize),
    DeleteClosedTab(usize),
    ReopenClosedWindow(usize),
    DeleteClosedWindow(usize),
    ClearClosedHistory,
    FinishDrop(RuntimeWindowId, SubtreeDropPos),
    CancelDrag,
}

/// Transient blink highlight state for an already-open tab matched by `OpenBackground` /
/// `FocusOrOpen` (700ms duration, 180ms on/off phase — matching `scry-iced`).
#[derive(Debug, Clone)]
pub struct TabBlinkState {
    pub tab_id: TabId,
    pub start_time: std::time::Instant,
}

impl TabBlinkState {
    pub const DURATION: std::time::Duration = std::time::Duration::from_millis(700);
    pub const PHASE_MS: u128 = 180;

    pub fn is_expired(&self) -> bool {
        self.start_time.elapsed() >= Self::DURATION
    }

    pub fn is_lit_for(&self, tab_id: TabId) -> bool {
        if self.tab_id != tab_id {
            return false;
        }
        let elapsed = self.start_time.elapsed();
        elapsed < Self::DURATION && (elapsed.as_millis() / Self::PHASE_MS).is_multiple_of(2)
    }
}

pub fn ui_sidebar_for_window(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    palette: &AppPalette,
) {
    let p = *palette;
    let mut ops: Vec<DeferredSidebarOp> = Vec::new();

    if let Some(ref blink) = shell.tab_blink {
        if blink.is_expired() {
            shell.tab_blink = None;
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(60));
        }
    }
    let active_blink = shell.tab_blink.clone();

    let Some(sb_model) = shell.core.sidebar_view_model(wid) else {
        return;
    };

    // 1. Navigation & Address Bar Row (`◀`, `▶`, URL TextEdit, `→`)
    let tab_pt = f32::from(scry_core::normalize_tab_font_size(sb_model.tab_font_size));
    let tab_icon_pt = (tab_pt - 1.0).max(9.0);
    let tab_small_pt = (tab_pt - 2.0).max(8.0);
    let url_id = sidebar_url_input_id(wid);
    {
        let ch = shell.core.window_chrome_mut(wid);
        let request_url_focus = std::mem::take(&mut ch.pending_focus_url);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let nav_style = |fg: egui::Color32| crate::icons::IconButtonStyle {
                fill: p.bg_input,
                hover_fill: p.bg_card_hover,
                stroke: Stroke::new(1.0, p.border_color),
                hover_stroke: Stroke::new(1.0, p.border_color),
                fg,
                hover_fg: fg,
                pad: egui::vec2(6.0, 4.0),
                corner_radius: 4,
            };
            let back_fg = if sb_model.can_go_back {
                p.text_primary
            } else {
                p.text_muted
            };
            if ui
                .add_enabled_ui(sb_model.can_go_back, |ui| {
                    crate::icons::egui_icon_button(
                        ui,
                        scry_core::IconId::ArrowLeft,
                        tab_icon_pt,
                        &nav_style(back_fg),
                    )
                    .on_hover_text("Back")
                })
                .inner
                .clicked()
            {
                ops.push(DeferredSidebarOp::NavigateBack);
            }
            let fwd_fg = if sb_model.can_go_forward {
                p.text_primary
            } else {
                p.text_muted
            };
            if ui
                .add_enabled_ui(sb_model.can_go_forward, |ui| {
                    crate::icons::egui_icon_button(
                        ui,
                        scry_core::IconId::ArrowRight,
                        tab_icon_pt,
                        &nav_style(fwd_fg),
                    )
                    .on_hover_text("Forward")
                })
                .inner
                .clicked()
            {
                ops.push(DeferredSidebarOp::NavigateForward);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let idle_fg = contrast_text_on_color(&p, p.accent);
                let hover_fg = contrast_text_on_color(&p, p.accent_hover);
                let go_style = crate::icons::IconButtonStyle {
                    fill: p.accent,
                    hover_fill: p.accent_hover,
                    stroke: Stroke::NONE,
                    hover_stroke: Stroke::NONE,
                    fg: idle_fg,
                    hover_fg,
                    pad: egui::vec2(8.0, 4.0),
                    corner_radius: 4,
                };
                let go_clicked = crate::icons::egui_icon_button(
                    ui,
                    scry_core::IconId::ArrowRight,
                    tab_icon_pt,
                    &go_style,
                )
                .on_hover_text("Go")
                .clicked();
                if go_clicked {
                    ops.push(DeferredSidebarOp::SubmitUrl);
                }
                let avail = ui.available_width().max(40.0);
                let edit_resp = ui.add(
                    TextEdit::singleline(&mut ch.sidebar_url_input)
                        .id(url_id)
                        .font(egui::FontId::proportional(tab_pt))
                        .hint_text(&sb_model.url_placeholder)
                        .desired_width(avail),
                );
                if request_url_focus {
                    let len = ch.sidebar_url_input.chars().count();
                    focus_and_select_all_text_edit(ui.ctx(), url_id, len);
                }
                if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    ops.push(DeferredSidebarOp::SubmitUrl);
                }
            });
        });
    }

    ui.add_space(4.0);

    // 2. Top Action Row (Plugin Header Actions, `🕓 History`, `⚙ Settings`)
    let ui_pt = f32::from(scry_core::normalize_ui_font_size(sb_model.ui_font_size));
    let ui_small_pt = (ui_pt - 2.0).max(8.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for slot in &sb_model.header_buttons {
            let draw_hdr_btn = |ui: &mut egui::Ui,
                                icon_id: Option<scry_core::IconId>,
                                label: &str,
                                is_active: bool|
             -> egui::Response {
                if let Some(id) = icon_id {
                    let hdr_style = crate::icons::IconButtonStyle::toggle(&p, is_active);
                    crate::icons::egui_toolbar_icon_label_button_sized(
                        ui,
                        id,
                        label,
                        0.0,
                        ui_small_pt,
                        true,
                        &hdr_style,
                    )
                } else {
                    render_header_action_button(ui, label, ui_small_pt, is_active, &p)
                }
            };
            match slot {
                SidebarHeaderButtonModel::Plugin {
                    plugin_id,
                    action_id,
                    icon,
                    label,
                    is_active,
                } => {
                    let display_lbl = if icon.is_empty() {
                        label.clone()
                    } else {
                        format!("{icon} {label}")
                    };
                    if draw_hdr_btn(ui, None, &display_lbl, *is_active).clicked() {
                        ops.push(DeferredSidebarOp::PluginHeaderAction {
                            plugin_id: plugin_id.clone(),
                            action_id: action_id.clone(),
                        });
                    }
                }
                SidebarHeaderButtonModel::HistoryToggle { is_active } => {
                    if draw_hdr_btn(ui, Some(scry_core::IconId::Clock), "History", *is_active)
                        .clicked()
                    {
                        ops.push(DeferredSidebarOp::ToggleHistory);
                    }
                }
                SidebarHeaderButtonModel::ContextSidebarToggle { is_active } => {
                    if draw_hdr_btn(ui, Some(scry_core::IconId::Globe), "Info", *is_active)
                        .on_hover_text("Toggle Info Sidebar")
                        .clicked()
                    {
                        ops.push(DeferredSidebarOp::ToggleContextSidebar);
                    }
                }
                SidebarHeaderButtonModel::MinimapToggle { is_active } => {
                    if draw_hdr_btn(ui, Some(scry_core::IconId::ChartColumn), "Map", *is_active)
                        .on_hover_text("Toggle Minimap")
                        .clicked()
                    {
                        ops.push(DeferredSidebarOp::ToggleMinimap);
                    }
                }
                SidebarHeaderButtonModel::OpenSettings { is_active } => {
                    if draw_hdr_btn(ui, Some(scry_core::IconId::Gear), "Settings", *is_active)
                        .on_hover_text("Open Settings")
                        .clicked()
                    {
                        ops.push(DeferredSidebarOp::OpenSettings);
                    }
                }
            }
        }
    });

    // Optional Closed-Tabs / Closed-Windows History Drawer
    if let Some(ref hist) = sb_model.closed_history {
        ui.add_space(4.0);
        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let ctrl_pt = crate::ui_chrome_font_sizes(ui).control;
                    if hist.is_private_scope {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            crate::icons::egui_icon(
                                ui,
                                scry_core::IconId::Mask,
                                ctrl_pt,
                                p.text_secondary,
                            );
                            ui.label(
                                RichText::new(hist.header_label)
                                    .size(ctrl_pt)
                                    .strong()
                                    .color(p.text_secondary),
                            );
                        });
                    } else {
                        ui.label(
                            RichText::new(hist.header_label)
                                .size(ctrl_pt)
                                .strong()
                                .color(p.text_secondary),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !hist.is_empty()
                            && ui
                                .small_button(RichText::new("Clear All").color(p.danger))
                                .clicked()
                        {
                            ops.push(DeferredSidebarOp::ClearClosedHistory);
                        }
                    });
                });
                if hist.is_empty() {
                    let small_pt = crate::ui_chrome_font_sizes(ui).small;
                    ui.label(
                        RichText::new("No closed tabs or windows.")
                            .size(small_pt)
                            .color(p.text_muted),
                    );
                } else {
                    let sz = crate::ui_chrome_font_sizes(ui);
                    let (body_pt, small_pt) = (sz.body, sz.small);
                    let hist_btn_h = (body_pt + 7.0).max(20.0);
                    let hist_icon_pt = (small_pt - 1.0).max(8.0);
                    let draw_history_row =
                        |ui: &mut egui::Ui,
                         icon_id: scry_core::IconId,
                         label: &str,
                         avail: f32|
                         -> bool {
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(avail, hist_btn_h),
                                egui::Sense::click(),
                            );
                            if resp.hovered() || resp.is_pointer_button_down_on() {
                                ui.painter()
                                    .rect_filled(rect, egui::CornerRadius::same(3), p.bg_card_hover);
                            }
                            let pad_x = 6.0;
                            let gap = 5.0;
                            let icon_sz = hist_icon_pt;
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(rect.left() + pad_x + icon_sz * 0.5, rect.center().y),
                                egui::vec2(icon_sz, icon_sz),
                            );
                            crate::icons::paint_icon(ui, icon_rect, icon_id, p.text_secondary);
                            let text_x = rect.left() + pad_x + icon_sz + gap;
                            let text_w = (rect.right() - pad_x - text_x).max(8.0);
                            let mut job = egui::text::LayoutJob::single_section(
                                label.to_string(),
                                egui::TextFormat {
                                    font_id: egui::FontId::proportional(body_pt),
                                    color: p.text_primary,
                                    ..Default::default()
                                },
                            );
                            job.wrap = egui::text::TextWrapping {
                                max_width: text_w,
                                max_rows: 1,
                                break_anywhere: true,
                                overflow_character: Some('…'),
                            };
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            let text_pos = egui::pos2(
                                text_x,
                                rect.center().y - galley.size().y * 0.5,
                            );
                            ui.painter().galley(text_pos, galley, p.text_primary);
                            resp.clicked()
                        };
                    for entry in &hist.tabs {
                        let idx = entry.index;
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if crate::icons::egui_ghost_icon_button(
                                ui,
                                scry_core::IconId::Xmark,
                                hist_icon_pt,
                                &p,
                                Some(p.danger),
                                "Remove from History",
                            )
                            .clicked()
                            {
                                ops.push(DeferredSidebarOp::DeleteClosedTab(idx));
                            }
                            let avail = ui.available_width().max(24.0);
                            if draw_history_row(ui, entry.icon_id, &entry.display_label, avail) {
                                ops.push(DeferredSidebarOp::ReopenClosedTab(idx));
                            }
                        });
                    }
                    for win_entry in &hist.windows {
                        let idx = win_entry.index;
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if crate::icons::egui_ghost_icon_button(
                                ui,
                                scry_core::IconId::Xmark,
                                hist_icon_pt,
                                &p,
                                Some(p.danger),
                                "Remove from History",
                            )
                            .clicked()
                            {
                                ops.push(DeferredSidebarOp::DeleteClosedWindow(idx));
                            }
                            let avail = ui.available_width().max(24.0);
                            if draw_history_row(
                                ui,
                                win_entry.icon_id,
                                &win_entry.display_label,
                                avail,
                            ) {
                                ops.push(DeferredSidebarOp::ReopenClosedWindow(idx));
                            }
                        });
                    }
                }
            });
    }

    ui.add_space(6.0);

    // 3. Tabs Section Header (`TABS` + `+` / `📁` / `🕶️` sibling creation buttons)
    let tab_style = sb_model.tab_style;
    ui.horizontal(|ui| {
        let small_pt = crate::ui_chrome_font_sizes(ui).small;
        let micro_pt = (small_pt - 1.0).max(8.0);
        if sb_model.is_private_window {
            crate::icons::egui_icon_label(
                ui,
                scry_core::IconId::Mask,
                micro_pt,
                p.text_muted,
                sb_model.tabs_header_label,
                micro_pt,
                p.text_muted,
            );
        } else {
            ui.label(
                RichText::new(sb_model.tabs_header_label)
                    .size(micro_pt)
                    .color(p.text_muted),
            );
        }
        if sb_model.selected_tab_count > 0 {
            let pill_resp = ui.add(
                egui::Button::new(
                    RichText::new(format!("{} selected   ", sb_model.selected_tab_count))
                        .size(micro_pt)
                        .color(p.accent),
                )
                .fill(p.accent.gamma_multiply(0.16))
                .stroke(Stroke::new(1.0, p.accent))
                .corner_radius(CornerRadius::same(4)),
            );
            let x_rect = egui::Rect::from_center_size(
                egui::pos2(pill_resp.rect.max.x - 8.0, pill_resp.rect.center().y),
                egui::vec2(8.0, 8.0),
            );
            crate::icons::paint_icon(ui, x_rect, scry_core::IconId::Xmark, p.accent);
            if pill_resp.clicked() {
                ops.push(DeferredSidebarOp::ClearTabSelection);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let mini_icon_pt = crate::ui_chrome_font_sizes(ui).control.max(10.0);
            let mini_btn_style = crate::icons::IconButtonStyle {
                fill: p.bg_card,
                hover_fill: p.bg_card_hover,
                stroke: Stroke::new(1.0, p.border_subtle),
                hover_stroke: Stroke::new(1.0, p.border_subtle),
                fg: p.text_secondary,
                hover_fg: p.text_primary,
                pad: egui::vec2(6.0, 5.0),
                corner_radius: 3,
            };
            if crate::icons::egui_icon_button(
                ui,
                scry_core::IconId::Mask,
                mini_icon_pt,
                &mini_btn_style,
            )
            .on_hover_text("New Private Tab")
            .clicked()
            {
                ops.push(DeferredSidebarOp::ShellCmd(ShellCommand::NewPrivateTab));
            }
            if crate::icons::egui_icon_button(
                ui,
                scry_core::IconId::Folder,
                mini_icon_pt,
                &mini_btn_style,
            )
            .on_hover_text("New Container Folder")
            .clicked()
            {
                ops.push(DeferredSidebarOp::ShellCmd(ShellCommand::NewContainer));
            }
            if crate::icons::egui_icon_button(
                ui,
                scry_core::IconId::Plus,
                mini_icon_pt,
                &mini_btn_style,
            )
            .on_hover_text("New Tab")
            .clicked()
            {
                ops.push(DeferredSidebarOp::ShellCmd(ShellCommand::NewTab));
            }
        });
    });

    ui.add_space(4.0);

    // 4. Tree Style Tab Hierarchy List + Drag-and-Drop Hit-Testing
    let renaming_tab = sb_model.renaming_tab;
    let visible_items = &sb_model.rows;
    let pending_focus_rename =
        std::mem::take(&mut shell.core.window_chrome_mut(wid).pending_focus_rename);
    let mut dragged_id = shell.drag_state.map(|d| d.dragged_tab);
    let pointer_pos = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
    let mut row_rects: Vec<(TabId, egui::Rect)> = Vec::with_capacity(visible_items.len());
    let mut tabs_area_rect = egui::Rect::NOTHING;
    let mut last_row_bottom = 0.0_f32;
    let mut opened_ctx_menu_this_frame = false;
    let row_outer_h = (tab_pt + 12.0).max(26.0);
    let stride = row_outer_h + 3.0;

    let active_tid = visible_items.iter().find(|r| r.is_active).map(|r| r.id);
    let forced_reveal_tid = shell.pending_reveal_sidebar_tabs.remove(&wid);
    let prev_active_tid = match active_tid {
        Some(tid) => shell.last_scrolled_sidebar_tabs.insert(wid, tid),
        None => {
            shell.last_scrolled_sidebar_tabs.remove(&wid);
            None
        }
    };
    let reveal_tid = if let Some(ft) = forced_reveal_tid {
        Some(ft)
    } else if active_tid.is_some() && active_tid != prev_active_tid {
        active_tid
    } else {
        None
    };

    let clamped_scroll_y = reveal_tid
        .and_then(|tid| visible_items.iter().position(|it| it.id == tid))
        .and_then(|active_idx| {
            let row_top = (active_idx as f32) * stride;
            let row_bottom = row_top + row_outer_h;
            let vp_h = ui.available_height().max(row_outer_h);
            let cur_y = shell.last_sidebar_scroll_y.get(&wid).copied().unwrap_or(0.0);
            if row_top < cur_y {
                Some(row_top.max(0.0))
            } else if row_bottom > cur_y + vp_h {
                Some((row_bottom - vp_h).max(0.0))
            } else {
                None
            }
        });

    let mut scroll_area = ScrollArea::vertical()
        .id_salt(("scry_sidebar_tabs", wid))
        .auto_shrink([false, false]);
    if let Some(target_y) = clamped_scroll_y {
        scroll_area = scroll_area.vertical_scroll_offset(target_y);
    }

    let scroll_out = crate::scroll_ops::with_solid_vertical_scrollbar(ui, |ui| {
        scroll_area.show_viewport(ui, |ui, rel_viewport| {
            ui.style_mut().interaction.selectable_labels = false;
            tabs_area_rect = ui.max_rect();
            ui.spacing_mut().item_spacing.y = 3.0;
            let list_top = ui.cursor().min;
            let avail_w = ui.available_width().max(48.0);
            last_row_bottom = list_top.y;

            let total_tabs = visible_items.len();
            let virtualize_rows =
                total_tabs > 64 && renaming_tab.is_none() && dragged_id.is_none();
            let total_list_h = if total_tabs == 0 {
                0.0
            } else {
                (total_tabs as f32) * stride - 3.0
            };
            let (start_idx, end_idx) = if virtualize_rows {
                let s = ((rel_viewport.min.y - 120.0).max(0.0) / stride).floor() as usize;
                let e = (((rel_viewport.max.y + 120.0).max(0.0) / stride).ceil() as usize + 1)
                    .min(total_tabs);
                let s_clamped = s.min(e);
                (s_clamped, e)
            } else {
                (0, total_tabs)
            };

            let mut slice_ui = if virtualize_rows && start_idx > 0 {
                let slice_top = egui::pos2(list_top.x, list_top.y + (start_idx as f32) * stride);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(egui::Rect::from_min_size(
                            slice_top,
                            egui::vec2(avail_w, total_list_h),
                        ))
                        .layout(*ui.layout()),
                );
                child.spacing_mut().item_spacing.y = 3.0;
                Some(child)
            } else {
                None
            };
            let target_ui: &mut egui::Ui = slice_ui.as_mut().unwrap_or(ui);

            for item in &visible_items[start_idx..end_idx] {
                let indent_px = item.indent_px;

                let rect = if renaming_tab == Some(item.id) {
                    let row_avail_w = target_ui.available_width().max(48.0);
                    target_ui.allocate_ui_with_layout(
                        egui::vec2(row_avail_w, row_outer_h),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_max_width(row_avail_w);
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let cancel_clicked = crate::icons::egui_ghost_icon_button(
                                ui,
                                scry_core::IconId::Xmark,
                                10.0,
                                &p,
                                Some(p.danger),
                                "Cancel",
                            )
                            .clicked();
                            let save_clicked = crate::icons::egui_ghost_icon_button(
                                ui,
                                scry_core::IconId::Check,
                                10.0,
                                &p,
                                Some(p.accent_green),
                                "Save",
                            )
                            .clicked();
                            let rem_after_btns = ui.available_width().max(24.0);
                            let effective_indent = indent_px.min((rem_after_btns - 32.0).max(0.0));
                            let edit_w = (rem_after_btns - effective_indent).max(24.0);
                            let ren_id = sidebar_rename_input_id(wid);
                            let (r, title_snapshot) = {
                                let ch = shell.core.window_chrome_mut(wid);
                                let r = ui.add(
                                    TextEdit::singleline(&mut ch.renaming_title)
                                        .id(ren_id)
                                        .font(egui::FontId::proportional(tab_pt))
                                        .clip_text(true)
                                        .desired_width(edit_w),
                                );
                                if pending_focus_rename {
                                    let len = ch.renaming_title.chars().count();
                                    focus_and_select_all_text_edit(ui.ctx(), ren_id, len);
                                }
                                (r, ch.renaming_title.clone())
                            };
                            if effective_indent > 0.0 {
                                ui.add_space(effective_indent);
                            }
                            if save_clicked {
                                ops.push(DeferredSidebarOp::CommitRename(item.id, title_snapshot));
                            } else if cancel_clicked {
                                ops.push(DeferredSidebarOp::CancelRename);
                            } else if r.lost_focus() {
                                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    ops.push(DeferredSidebarOp::CancelRename);
                                } else {
                                    ops.push(DeferredSidebarOp::CommitRename(
                                        item.id,
                                        title_snapshot,
                                    ));
                                }
                            }
                            r.rect
                        },
                    )
                    .response
                    .rect
                } else {
                    let display_label = item.display_label.clone();

                    target_ui
                        .horizontal(|ui| {
                        if indent_px > 0.0 {
                            ui.add_space(indent_px);
                        }
                        let row_w = ui.available_width().max(48.0);
                        let (row_rect, row_resp) = ui.allocate_exact_size(
                            egui::vec2(row_w, row_outer_h),
                            Sense::click_and_drag(),
                        );
                        let is_hovered = row_resp.hovered();
                        if is_hovered && dragged_id.is_none() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }

                        let is_blinking = active_blink
                            .as_ref()
                            .is_some_and(|b| b.is_lit_for(item.id));
                        let (bg_fill, border_stroke, title_color) = if is_blinking {
                            (
                                Some(p.match_highlight.gamma_multiply(0.22)),
                                Stroke::new(1.0, p.match_highlight),
                                if item.is_active {
                                    p.text_primary
                                } else {
                                    p.match_highlight
                                },
                            )
                        } else if item.is_selected {
                            (
                                Some(p.accent.gamma_multiply(0.18)),
                                if item.is_active {
                                    Stroke::new(1.5, p.accent)
                                } else {
                                    Stroke::new(1.0, p.accent)
                                },
                                if item.is_active {
                                    p.text_primary
                                } else {
                                    p.text_secondary
                                },
                            )
                        } else {
                            match tab_style {
                                SidebarTabStyle::Minimal => {
                                    let fill = if item.is_active {
                                        Some(p.bg_card_hover)
                                    } else if is_hovered {
                                        Some(p.bg_card)
                                    } else {
                                        None
                                    };
                                    let stroke = if item.is_active {
                                        Stroke::new(1.5, p.accent)
                                    } else {
                                        Stroke::NONE
                                    };
                                    let fg = if item.is_active {
                                        p.text_primary
                                    } else {
                                        p.text_secondary
                                    };
                                    (fill, stroke, fg)
                                }
                                SidebarTabStyle::Filled => {
                                    let fill = if item.is_active || is_hovered {
                                        Some(p.bg_card_hover)
                                    } else {
                                        Some(p.bg_card)
                                    };
                                    let stroke = if item.is_active {
                                        Stroke::new(1.5, p.accent)
                                    } else if is_hovered {
                                        Stroke::new(1.0, p.border_color)
                                    } else {
                                        Stroke::new(1.0, p.border_subtle)
                                    };
                                    let fg = if item.is_active {
                                        p.text_primary
                                    } else {
                                        p.text_secondary
                                    };
                                    (fill, stroke, fg)
                                }
                            }
                        };

                        let painter = ui.painter_at(row_rect);
                        if let Some(fill) = bg_fill {
                            painter.rect_filled(row_rect, CornerRadius::same(4), fill);
                        }
                        if border_stroke.width > 0.0 {
                            painter.rect_stroke(
                                row_rect,
                                CornerRadius::same(4),
                                border_stroke,
                                StrokeKind::Inside,
                            );
                        }

                        // Right-aligned `'✕'` close button inside the tab pill
                        let close_side = (row_outer_h - 6.0).clamp(15.0, 20.0);
                        let close_rect = egui::Rect::from_center_size(
                            egui::pos2(
                                row_rect.max.x - 4.0 - close_side * 0.5,
                                row_rect.center().y,
                            ),
                            egui::vec2(close_side, close_side),
                        );
                        let over_close = is_hovered
                            && dragged_id.is_none()
                            && pointer_pos.is_some_and(|pos| close_rect.contains(pos));
                        if dragged_id.is_none() {
                            let close_fg = if over_close {
                                painter.rect_filled(close_rect, CornerRadius::same(3), p.danger);
                                contrast_text_on_color(&p, p.danger)
                            } else if item.is_active || is_hovered {
                                p.text_secondary
                            } else {
                                p.text_muted
                            };
                            let x_rect = egui::Rect::from_center_size(
                                close_rect.center(),
                                egui::vec2(tab_small_pt * 0.85, tab_small_pt * 0.85),
                            );
                            crate::icons::paint_icon(
                                ui,
                                x_rect,
                                scry_core::IconId::Xmark,
                                close_fg,
                            );
                        }

                        // Paint right-aligned rolled-up TabBadge pills to the left of the `'✕'` close button
                        let mut badges_left_x = close_rect.min.x - 3.0;
                        if let Some(ref badge) = item.badge {
                            let (badge_bg, badge_fg, badge_stroke) =
                                sidebar_badge_style(&p, badge.kind);
                            badges_left_x = paint_badge_pill_right(
                                &painter,
                                egui::pos2(badges_left_x, row_rect.center().y),
                                &badge.label,
                                tab_small_pt,
                                badge_bg,
                                badge_fg,
                                badge_stroke,
                            ) - 4.0;
                        }

                        // Left-aligned SVG status icons (container folder / private) + single-line tab title
                        let mut text_left_x = row_rect.min.x + 6.0;
                        let icon_side = (tab_pt - 1.0).clamp(10.0, 14.0);
                        if item.is_container {
                            let folder_icon = if item.is_collapsed {
                                scry_core::IconId::Folder
                            } else {
                                scry_core::IconId::FolderOpen
                            };
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(text_left_x + icon_side * 0.5, row_rect.center().y),
                                egui::vec2(icon_side, icon_side),
                            );
                            crate::icons::paint_icon(ui, icon_rect, folder_icon, title_color);
                            text_left_x += icon_side + 4.0;
                        }
                        if item.is_private {
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(text_left_x + icon_side * 0.5, row_rect.center().y),
                                egui::vec2(icon_side, icon_side),
                            );
                            crate::icons::paint_icon(
                                ui,
                                icon_rect,
                                scry_core::IconId::Mask,
                                p.accent,
                            );
                            text_left_x += icon_side + 4.0;
                        }
                        if item.watched {
                            let bell_side = (tab_pt - 2.0).clamp(9.0, 12.0);
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(text_left_x + bell_side * 0.5, row_rect.center().y),
                                egui::vec2(bell_side, bell_side),
                            );
                            crate::icons::paint_icon(
                                ui,
                                icon_rect,
                                scry_core::IconId::Bell,
                                p.accent,
                            );
                            text_left_x += bell_side + 4.0;
                        }
                        let text_max_w = (badges_left_x - text_left_x - 2.0).max(16.0);
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            display_label,
                            egui::FontId::proportional(tab_pt),
                            title_color,
                        );
                        job.wrap.max_width = text_max_w;
                        job.wrap.max_rows = 1;
                        job.wrap.break_anywhere = true;
                        job.wrap.overflow_character = Some('…');
                        let galley = painter.layout_job(job);
                        let is_elided = galley.elided;
                        let text_y = row_rect.center().y - galley.size().y * 0.5;
                        painter.galley(egui::pos2(text_left_x, text_y), galley, title_color);

                        let chevron_hit_w = if item.is_container { 32.0 } else { 20.0 };
                        if row_resp.clicked() {
                            let clicked_close =
                                pointer_pos.is_some_and(|pos| close_rect.contains(pos));
                            if clicked_close {
                                ops.push(DeferredSidebarOp::CloseTab(item.id));
                            } else {
                                let clicked_chevron = item.has_children
                                    && pointer_pos.is_some_and(|pos| {
                                        pos.x <= row_rect.min.x + chevron_hit_w
                                            && row_rect.width() > chevron_hit_w + 24.0
                                    });
                                if clicked_chevron {
                                    ops.push(DeferredSidebarOp::ToggleCollapse(item.id));
                                } else {
                                    let mods = ui.input(|i| i.modifiers);
                                    if mods.ctrl || mods.command {
                                        ops.push(DeferredSidebarOp::ToggleTabSelection(item.id));
                                    } else if mods.shift {
                                        ops.push(DeferredSidebarOp::SelectTabRangeTo(item.id));
                                    } else {
                                        ops.push(DeferredSidebarOp::SelectTab(item.id));
                                    }
                                }
                            }
                        }
                        if row_resp.middle_clicked() {
                            ops.push(DeferredSidebarOp::CloseTab(item.id));
                        }
                        if !over_close
                            && (row_resp.drag_started()
                                || (dragged_id.is_none() && row_resp.dragged()))
                        {
                            dragged_id = Some(item.id);
                            shell.drag_state = Some(TabDragState {
                                dragged_tab: item.id,
                                source_window: wid,
                                hover_drop: None,
                            });
                        }
                        if row_resp.secondary_clicked()
                            || (row_resp.hovered()
                                && ui.input(|i| {
                                    i.pointer.button_pressed(egui::PointerButton::Secondary)
                                }))
                        {
                            if !item.is_selected && sb_model.selected_tab_count > 0 {
                                ops.push(DeferredSidebarOp::ClearTabSelection);
                            }
                            let menu_pos =
                                pointer_pos.unwrap_or_else(|| row_rect.left_bottom());
                            shell.context_menus.insert(wid, (item.id, Some(menu_pos)));
                            opened_ctx_menu_this_frame = true;
                        }

                        if over_close {
                            row_resp.on_hover_text("Close tab");
                        } else if is_elided && dragged_id.is_none() {
                            let mut tip = egui::Tooltip::for_enabled(&row_resp)
                                .gap(6.0)
                                .width(320.0);
                            tip.popup = tip
                                .popup
                                .align(egui::RectAlign::RIGHT_START)
                                .align_alternatives(&[
                                    egui::RectAlign::RIGHT_START,
                                    egui::RectAlign::RIGHT_END,
                                    egui::RectAlign::BOTTOM_START,
                                    egui::RectAlign::TOP_START,
                                ]);
                            tip.show(|ui| {
                                ui.set_max_width(320.0);
                                ui.add(egui::Label::new(&item.title).wrap());
                            });
                        }

                        row_rect
                    })
                    .inner
                };

                last_row_bottom = rect.max.y;
                row_rects.push((item.id, rect));
                target_ui.ctx().data_mut(|d| {
                    d.insert_temp(Id::unique(("scry_tab_row_rect", wid, item.id)), rect);
                });
            }

            if virtualize_rows {
                last_row_bottom = list_top.y + total_list_h;
                ui.advance_cursor_after_rect(egui::Rect::from_min_size(
                    list_top,
                    egui::vec2(avail_w, total_list_h),
                ));
            }
        })
    });
    shell
        .last_sidebar_scroll_y
        .insert(wid, scroll_out.state.clamped_offset().y);

    if let Some(&(ctx_tid, ctx_pos_opt)) = shell.context_menus.get(&wid) {
        if let (Some(ctx_item), Some(ctx_menu)) = (
            visible_items.iter().find(|it| it.id == ctx_tid),
            shell.core.tab_context_menu_model(wid, ctx_tid),
        ) {
            let fallback_pos = row_rects
                .iter()
                .find(|(id, _)| *id == ctx_tid)
                .map_or(egui::Pos2::ZERO, |(_, r)| r.left_bottom());
            let menu_pos = ctx_pos_opt.unwrap_or(fallback_pos);

            let mut close_menu = false;
            let area_resp = egui::Area::new(Id::unique(("scry_tab_context_menu", wid)))
                .order(Order::Foreground)
                .fade_in(false)
                .fixed_pos(menu_pos)
                .constrain_to(ui.ctx().content_rect())
                .default_width(196.0)
                .show(ui.ctx(), |area_ui| {
                    area_ui.set_style(ui.style().clone());
                    area_ui.style_mut().animation_time = 0.0;
                    egui::containers::menu::menu_style(area_ui.style_mut());
                    Frame::popup(area_ui.style()).show(area_ui, |menu_ui| {
                        menu_ui.set_min_width(180.0);
                        menu_ui.with_layout(Layout::top_down_justified(Align::Min), |menu_ui| {
                            if ctx_menu.selected_count >= 2 {
                                let n = ctx_menu.selected_count;
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_move_to_new_window,
                                        egui::Button::new(format!("Move {n} Tabs to New Window")),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::TearOffSubtree(ctx_item.id));
                                    close_menu = true;
                                }
                                menu_ui.separator();
                                if menu_ui
                                    .add_enabled(ctx_menu.can_move_up, egui::Button::new("Move Up"))
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(TreeArrange::MoveUp(
                                        ctx_item.id,
                                    )));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_move_down,
                                        egui::Button::new("Move Down"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(TreeArrange::MoveDown(
                                        ctx_item.id,
                                    )));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_increase_indent,
                                        egui::Button::new(format!("Indent {n} Tabs")),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(
                                        TreeArrange::IncreaseIndent(ctx_item.id),
                                    ));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_decrease_indent,
                                        egui::Button::new(format!("Promote {n} Tabs")),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(
                                        TreeArrange::DecreaseIndent(ctx_item.id),
                                    ));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_promote_children,
                                        egui::Button::new("Promote All Children"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(
                                        TreeArrange::PromoteChildren(ctx_item.id),
                                    ));
                                    close_menu = true;
                                }
                                menu_ui.separator();
                                if menu_ui.add(egui::Button::new("Clear Selection")).clicked() {
                                    ops.push(DeferredSidebarOp::ClearTabSelection);
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_close_tab,
                                        egui::Button::new(
                                            RichText::new(format!("Close {n} Selected Tabs"))
                                                .color(p.danger),
                                        ),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::CloseTab(ctx_item.id));
                                    close_menu = true;
                                }
                            } else {
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_new_child_tab,
                                        egui::Button::new("New Child Tab"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::AddChildBlank {
                                        parent: Some(ctx_item.id),
                                        is_private: false,
                                    });
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_new_private_child_tab,
                                        egui::Button::new("New Private Child Tab"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::AddChildBlank {
                                        parent: Some(ctx_item.id),
                                        is_private: true,
                                    });
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_new_private_window,
                                        egui::Button::new("New Private Window"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::ShellCmd(
                                        ShellCommand::NewPrivateWindow,
                                    ));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_rename,
                                        egui::Button::new("Rename Tab"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::StartRename(
                                        ctx_item.id,
                                        ctx_item.title.clone(),
                                    ));
                                    close_menu = true;
                                }
                                let watch_label = if ctx_menu.is_watched {
                                    "Unwatch Tab"
                                } else {
                                    "Watch Tab"
                                };
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_toggle_watch,
                                        egui::Button::new(watch_label),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::ToggleWatchTab(ctx_item.id));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_move_to_new_window,
                                        egui::Button::new("Move Subtree to New Window"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::TearOffSubtree(ctx_item.id));
                                    close_menu = true;
                                }
                                menu_ui.separator();
                                if menu_ui
                                    .add_enabled(ctx_menu.can_move_up, egui::Button::new("Move Up"))
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(TreeArrange::MoveUp(
                                        ctx_item.id,
                                    )));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_move_down,
                                        egui::Button::new("Move Down"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(TreeArrange::MoveDown(
                                        ctx_item.id,
                                    )));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_increase_indent,
                                        egui::Button::new("Indent (Make Child)"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(
                                        TreeArrange::IncreaseIndent(ctx_item.id),
                                    ));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_decrease_indent,
                                        egui::Button::new("Outdent"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(
                                        TreeArrange::DecreaseIndent(ctx_item.id),
                                    ));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_promote_children,
                                        egui::Button::new("Promote All Children"),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::Arrange(
                                        TreeArrange::PromoteChildren(ctx_item.id),
                                    ));
                                    close_menu = true;
                                }
                                menu_ui.separator();
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_close_child_tabs,
                                        egui::Button::new(RichText::new("Close Child Tabs").color(
                                            if ctx_menu.can_close_child_tabs {
                                                p.danger
                                            } else {
                                                p.text_muted
                                            },
                                        )),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::CloseChildTabs(ctx_item.id));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_close_dead_tabs,
                                        egui::Button::new(
                                            RichText::new("Close 404'd Threads").color(
                                                if ctx_menu.can_close_dead_tabs {
                                                    p.danger
                                                } else {
                                                    p.text_muted
                                                },
                                            ),
                                        ),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::CloseSubtreeDeadTabs(ctx_item.id));
                                    close_menu = true;
                                }
                                if menu_ui
                                    .add_enabled(
                                        ctx_menu.can_close_tab,
                                        egui::Button::new(
                                            RichText::new("Close Tab").color(p.danger),
                                        ),
                                    )
                                    .clicked()
                                {
                                    ops.push(DeferredSidebarOp::CloseTab(ctx_item.id));
                                    close_menu = true;
                                }
                            }
                        });
                    });
                });
            if !opened_ctx_menu_this_frame {
                let outside_press = ui.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer
                            .interact_pos()
                            .is_none_or(|pos| !area_resp.response.rect.contains(pos))
                });
                if outside_press {
                    close_menu = true;
                }
            }
            if close_menu {
                shell.context_menus.remove(&wid);
            }
        } else {
            shell.context_menus.remove(&wid);
        }
    }

    let mut computed_drop: Option<SubtreeDropPos> = None;
    let mut drag_badge_count: Option<usize> = None;
    if let Some(drag_tid) = dragged_id
        && let Some(pos) = pointer_pos
    {
        let drag_src_win = shell
            .drag_state
            .as_ref()
            .map(|d| d.source_window)
            .unwrap_or(wid);
        let dragged_targets: Vec<TabId> = shell
            .core
            .workspace()
            .window(drag_src_win)
            .map(|w| w.tab_tree().effective_row_target_tabs(drag_tid))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| vec![drag_tid]);
        drag_badge_count = shell
            .core
            .workspace()
            .window(drag_src_win)
            .filter(|w| {
                w.tab_tree().selected_tab_count() >= 2 && w.tab_tree().is_tab_selected(drag_tid)
            })
            .map(|w| w.tab_tree().selected_tab_count());
        for &(row_tid, rect) in &row_rects {
            let is_blocked = drag_src_win == wid
                && if dragged_targets.len() > 1 {
                    shell
                        .core
                        .workspace()
                        .window(wid)
                        .is_some_and(|w| {
                            w.tab_tree()
                                .is_target_within_subtrees(&dragged_targets, row_tid)
                        })
                } else {
                    dragged_targets.first().copied().unwrap_or(drag_tid) == row_tid
                };
            if is_blocked {
                continue;
            }
            if rect.expand2(egui::vec2(12.0, 2.0)).contains(pos) {
                let rel_y = (pos.y - rect.min.y) / rect.height().max(1.0);
                let drop_pos = if rel_y < 0.28 {
                    SubtreeDropPos::Before(row_tid)
                } else if rel_y > 0.72 {
                    SubtreeDropPos::After(row_tid)
                } else {
                    SubtreeDropPos::Into(row_tid)
                };
                computed_drop = Some(drop_pos);

                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    Order::Foreground,
                    Id::unique("scry_tab_drop_indicator"),
                ));
                match drop_pos {
                    SubtreeDropPos::Before(_) => {
                        painter.line_segment(
                            [rect.left_top(), rect.right_top()],
                            Stroke::new(2.0, p.accent),
                        );
                    }
                    SubtreeDropPos::After(_) => {
                        painter.line_segment(
                            [rect.left_bottom(), rect.right_bottom()],
                            Stroke::new(2.0, p.accent),
                        );
                    }
                    SubtreeDropPos::Into(_) => {
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(4),
                            Stroke::new(2.0, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    SubtreeDropPos::RootEnd => {}
                }
                break;
            }
        }
        if computed_drop.is_none() && tabs_area_rect.contains(pos) && pos.y >= last_row_bottom {
            computed_drop = Some(SubtreeDropPos::RootEnd);
        }
    }

    if let Some(ref mut drag) = shell.drag_state {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some(sel_count) = drag_badge_count
            && let Some(pos) = pointer_pos
        {
            let badge_painter = ui.ctx().layer_painter(egui::LayerId::new(
                Order::Tooltip,
                Id::unique("scry_tab_drag_badge"),
            ));
            let label = format!("{} tabs", sel_count);
            let galley = badge_painter.layout_no_wrap(
                label,
                egui::FontId::proportional(10.0),
                p.accent,
            );
            let badge_pos = pos + egui::vec2(14.0, -10.0);
            let badge_rect = egui::Rect::from_min_size(
                badge_pos,
                galley.size() + egui::vec2(10.0, 6.0),
            );
            badge_painter.rect(
                badge_rect,
                CornerRadius::same(4),
                p.bg_input,
                Stroke::new(1.0, p.accent),
                StrokeKind::Inside,
            );
            badge_painter.galley(badge_rect.min + egui::vec2(5.0, 3.0), galley, p.accent);
        }
        if let Some(drop_pos) = computed_drop {
            drag.hover_drop = Some((wid, drop_pos));
        } else if drag.hover_drop.is_some_and(|(hwid, _)| hwid == wid) {
            drag.hover_drop = None;
        }
        if ui.input(|i| i.pointer.any_released()) {
            if let Some((target_win, drop_pos)) = drag.hover_drop {
                ops.push(DeferredSidebarOp::FinishDrop(target_win, drop_pos));
            } else {
                ops.push(DeferredSidebarOp::CancelDrag);
            }
        }
    }

    // Double-click near right edge of sidebar resets width to default 250.0
    let sb_rect = ui.min_rect();
    if let Some(pos) = pointer_pos
        && (pos.x - sb_rect.max.x).abs() <= 6.0
        && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary))
    {
        let _ = shell.dispatch_shell(scry_runtime::ShellAction::ResetSidebarWidth {
            window_id: wid,
        });
    }

    // Apply deferred mutations cleanly
    for op in ops {
        apply_sidebar_op(shell, wid, op);
    }
}

fn render_header_action_button(
    ui: &mut egui::Ui,
    label: &str,
    font_size: f32,
    is_active: bool,
    p: &AppPalette,
) -> egui::Response {
    let prev_widgets = ui.visuals().widgets.clone();
    {
        let w = &mut ui.visuals_mut().widgets;
        if is_active {
            let idle_fg = contrast_text_on_color(p, p.accent);
            let hover_fg = contrast_text_on_color(p, p.accent_hover);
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
    let btn = egui::Button::new(RichText::new(label).size(font_size))
        .corner_radius(CornerRadius::same(4))
        .wrap_mode(egui::TextWrapMode::Extend);
    let resp = crate::toolbar::add_styled_control_button(ui, btn, true, 0.0, font_size);
    ui.visuals_mut().widgets = prev_widgets;
    resp
}

pub(crate) fn sidebar_badge_style(
    p: &AppPalette,
    kind: SidebarBadgeKind,
) -> (egui::Color32, egui::Color32, Stroke) {
    match kind {
        SidebarBadgeKind::Alert => (p.danger, contrast_text_on_color(p, p.danger), Stroke::NONE),
        SidebarBadgeKind::Highlight => (
            p.accent_orange,
            contrast_text_on_color(p, p.accent_orange),
            Stroke::NONE,
        ),
        SidebarBadgeKind::Unread => (p.bg_input, p.text_secondary, Stroke::new(1.0, p.border_subtle)),
    }
}

fn paint_badge_pill_right(
    painter: &egui::Painter,
    right_center: egui::Pos2,
    text: &str,
    font_size: f32,
    bg: egui::Color32,
    fg: egui::Color32,
    stroke: egui::Stroke,
) -> f32 {
    let galley = painter.layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(font_size),
        fg,
    );
    let pad_x = 5.0;
    let pad_y = 2.0;
    let pill_w = galley.size().x + pad_x * 2.0;
    let pill_h = galley.size().y + pad_y * 2.0;
    let left_x = right_center.x - pill_w;
    let pill_rect = egui::Rect::from_min_size(
        egui::pos2(left_x, right_center.y - pill_h * 0.5),
        egui::vec2(pill_w, pill_h),
    );
    painter.rect(
        pill_rect,
        CornerRadius::same(10),
        bg,
        stroke,
        egui::StrokeKind::Inside,
    );
    painter.galley(
        egui::pos2(left_x + pad_x, right_center.y - galley.size().y * 0.5),
        galley,
        fg,
    );
    left_x
}

fn apply_sidebar_op(shell: &mut BrowserShell, wid: RuntimeWindowId, op: DeferredSidebarOp) {
    if shell.core.workspace().focused_id() != Some(wid)
        && shell.core.workspace().contains_window(wid)
    {
        let _ = shell.dispatch_shell(ShellAction::FocusWindow(wid));
    }
    match op {
        DeferredSidebarOp::NavigateBack => {
            shell.navigate_back_in_window(Some(wid));
        }
        DeferredSidebarOp::NavigateForward => {
            shell.navigate_forward_in_window(Some(wid));
        }
        DeferredSidebarOp::SubmitUrl => shell.submit_window_url(wid),
        DeferredSidebarOp::OpenSettings => shell.open_settings(None),
        DeferredSidebarOp::PluginHeaderAction {
            plugin_id,
            action_id,
        } => {
            let _ = shell.dispatch_shell(ShellAction::HeaderAction {
                window_id: Some(wid),
                action: RouterHeaderAction::PluginAction {
                    plugin_id,
                    action_id,
                },
            });
        }
        DeferredSidebarOp::ToggleHistory => {
            let _ = shell.dispatch_shell(ShellAction::ToggleHistoryPopover(wid));
        }
        DeferredSidebarOp::ToggleContextSidebar => {
            let _ = shell.dispatch_shell(ShellAction::ContextSidebar {
                window_id: Some(wid),
                action: scry_core::ContextSidebarAction::ToggleOpen,
            });
        }
        DeferredSidebarOp::ToggleMinimap => {
            let _ = shell.dispatch_shell(ShellAction::ContextSidebar {
                window_id: Some(wid),
                action: scry_core::ContextSidebarAction::ToggleSlimRail,
            });
        }
        DeferredSidebarOp::SelectTab(tid) => {
            let _ = shell.dispatch_shell(ShellAction::SelectTab {
                window_id: Some(wid),
                tab_id: tid,
            });
        }
        DeferredSidebarOp::ToggleTabSelection(tid) => {
            let _ = shell.dispatch_shell(ShellAction::ModifyTab {
                window_id: wid,
                op: TabModifyOp::ToggleTabSelection(tid),
            });
        }
        DeferredSidebarOp::SelectTabRangeTo(tid) => {
            let _ = shell.dispatch_shell(ShellAction::ModifyTab {
                window_id: wid,
                op: TabModifyOp::SelectTabRangeTo(tid),
            });
        }
        DeferredSidebarOp::ClearTabSelection => {
            let _ = shell.dispatch_shell(ShellAction::ModifyTab {
                window_id: wid,
                op: TabModifyOp::ClearTabSelection,
            });
        }
        DeferredSidebarOp::ToggleCollapse(tid) => {
            let _ = shell.dispatch_shell(ShellAction::ModifyTab {
                window_id: wid,
                op: TabModifyOp::ToggleCollapse(tid),
            });
        }
        DeferredSidebarOp::CloseTab(tid) => {
            let targets = shell
                .core
                .workspace()
                .window(wid)
                .map(|w| w.tab_tree().effective_row_target_tabs(tid))
                .unwrap_or_default();
            if targets.len() > 1 {
                let _ = shell.dispatch_shell(ShellAction::CloseTabs(targets));
            } else {
                let target = targets.first().copied().unwrap_or(tid);
                shell.close_tab_by_id(target);
            }
        }
        DeferredSidebarOp::CloseChildTabs(tid) => shell.close_child_tabs_by_id(tid),
        DeferredSidebarOp::CloseSubtreeDeadTabs(tid) => shell.close_subtree_dead_tabs_by_id(tid),
        DeferredSidebarOp::StartRename(tid, _title) => {
            let _ = shell.dispatch_shell(ShellAction::StartTabRename {
                window_id: wid,
                tab_id: tid,
            });
        }
        DeferredSidebarOp::ToggleWatchTab(tid) => {
            let _ = shell.dispatch_shell(ShellAction::ToggleWatchTab(tid));
        }
        DeferredSidebarOp::CommitRename(tid, new_title) => {
            let ch = shell.core.window_chrome_mut(wid);
            ch.renaming_tab = None;
            ch.renaming_title.clear();
            let trimmed = new_title.trim();
            if !trimmed.is_empty() {
                let _ = shell.dispatch_shell(ShellAction::ModifyTab {
                    window_id: wid,
                    op: TabModifyOp::Rename {
                        tab_id: tid,
                        title: trimmed.to_string(),
                    },
                });
            }
        }
        DeferredSidebarOp::CancelRename => {
            let _ = shell.dispatch_shell(ShellAction::CancelTabRename { window_id: wid });
        }
        DeferredSidebarOp::AddChildBlank { parent, is_private } => {
            let _ = shell.dispatch_shell(ShellAction::ModifyTab {
                window_id: wid,
                op: TabModifyOp::AddBlankTab {
                    parent_id: parent,
                    force_private: is_private,
                    select: true,
                },
            });
            let ch = shell.core.window_chrome_mut(wid);
            ch.sidebar_url_input.clear();
            ch.pending_focus_url = true;
        }
        DeferredSidebarOp::ShellCmd(cmd) => {
            shell.execute_shell_command(Some(wid), cmd);
        }
        DeferredSidebarOp::TearOffSubtree(tid) => {
            let targets = shell
                .core
                .workspace()
                .window(wid)
                .map(|w| w.tab_tree().effective_row_target_tabs(tid))
                .unwrap_or_default();
            if targets.len() > 1 {
                let _ = shell.dispatch_shell(ShellAction::MoveTabsToNewWindow(targets));
            } else {
                let target = targets.first().copied().unwrap_or(tid);
                shell.move_tab_subtree_to_new_window(target);
            }
        }
        DeferredSidebarOp::Arrange(arrange) => {
            let _ = shell.dispatch_shell(ShellAction::ModifyTab {
                window_id: wid,
                op: TabModifyOp::Arrange(arrange),
            });
        }
        DeferredSidebarOp::ReopenClosedTab(idx) => {
            let _ = shell.dispatch_shell(ShellAction::ReopenClosedEntry {
                window_id: Some(wid),
                index: idx,
            });
        }
        DeferredSidebarOp::DeleteClosedTab(idx) => {
            let _ = shell.dispatch_shell(ShellAction::PruneClosedHistory {
                window_id: Some(wid),
                op: HistoryPruneOp::DeleteClosedTab(idx),
            });
        }
        DeferredSidebarOp::ReopenClosedWindow(idx) => {
            if shell.capabilities().multi_window {
                let fx = shell.core.workspace_mut().reopen_closed_window(
                    Some(wid),
                    Some(idx),
                    RuntimeWindowId::unique,
                );
                shell.commit(fx);
            }
        }
        DeferredSidebarOp::DeleteClosedWindow(idx) => {
            let _ = shell.dispatch_shell(ShellAction::PruneClosedHistory {
                window_id: Some(wid),
                op: HistoryPruneOp::DeleteClosedWindow(idx),
            });
        }
        DeferredSidebarOp::ClearClosedHistory => {
            let _ = shell.dispatch_shell(ShellAction::PruneClosedHistory {
                window_id: Some(wid),
                op: HistoryPruneOp::ClearAll,
            });
        }
        DeferredSidebarOp::FinishDrop(target_win, drop_pos) => {
            if let Some(drag) = shell.drag_state.take() {
                let targets = shell
                    .core
                    .workspace()
                    .window(drag.source_window)
                    .map(|w| w.tab_tree().effective_row_target_tabs(drag.dragged_tab))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| vec![drag.dragged_tab]);
                let valid = match drop_pos {
                    SubtreeDropPos::RootEnd => true,
                    SubtreeDropPos::Before(t)
                    | SubtreeDropPos::Into(t)
                    | SubtreeDropPos::After(t) => {
                        drag.source_window != target_win
                            || if targets.len() > 1 {
                                !shell.core.workspace().window(target_win).is_some_and(|w| {
                                    w.tab_tree().is_target_within_subtrees(&targets, t)
                                })
                            } else {
                                targets.first().copied().unwrap_or(drag.dragged_tab) != t
                            }
                    }
                };
                if valid {
                    if targets.len() > 1 {
                        let _ = shell.dispatch_shell(ShellAction::MoveSubtrees {
                            tab_ids: targets,
                            target_window: target_win,
                            pos: drop_pos,
                        });
                    } else {
                        let target = targets.first().copied().unwrap_or(drag.dragged_tab);
                        let _ = shell.dispatch_shell(ShellAction::MoveSubtree {
                            tab_id: target,
                            target_window: target_win,
                            pos: drop_pos,
                        });
                    }
                }
            }
        }
        DeferredSidebarOp::CancelDrag => {
            shell.drag_state = None;
        }
    }
}
