//! Tree Style Tab sidebar chrome (`egui::Panel::left`) for `bough-egui`: address bar,
//! `RouteHistory` Back/Forward (`◀`/`▶`), plugin header actions, nested tabs with collapse
//! chevrons and rolled-up `TabBadge`s, drag-and-drop reparenting/reordering, context actions,
//! `PrivateTab` creation, and `ClosedTabEntry` / `ClosedWindowEntry` undo history.

use bough_core::{
    HistoryDirection, HistoryPruneOp, RouteMeta, ShellTabKind, SubtreeDropPos, TabId, TabModifyOp,
    TreeArrange,
};
use bough_runtime::{PluginEvent, RuntimeWindowId};
use egui::{
    Align, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit,
};

use crate::input::focus_and_select_all_text_edit;
use crate::shell::{BrowserShell, TabDragState};
use crate::theme::{AppPalette, contrast_text_on_color, contrast_text_on_highlight};

pub fn sidebar_url_input_id(wid: RuntimeWindowId) -> Id {
    Id::unique(("bough_sidebar_url_input", wid))
}

pub fn sidebar_rename_input_id(wid: RuntimeWindowId) -> Id {
    Id::unique(("bough_sidebar_rename_input", wid))
}

/// Returns the laid-out screen-space [`egui::Rect`] of `tab_id`'s row in `wid`'s sidebar from the
/// most recent UI pass.
pub fn sidebar_tab_row_rect(
    ctx: &egui::Context,
    wid: RuntimeWindowId,
    tab_id: TabId,
) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp::<egui::Rect>(Id::unique(("bough_tab_row_rect", wid, tab_id))))
}

enum DeferredSidebarOp {
    NavigateBack,
    NavigateForward,
    SubmitUrl,
    OpenSettings,
    PluginHeaderAction { plugin_id: String, action_id: String },
    ToggleHistory,
    SelectTab(TabId),
    ToggleCollapse(TabId),
    CloseTab(TabId),
    CloseChildTabs(TabId),
    CloseSubtreeDeadTabs(TabId),
    StartRename(TabId, String),
    CommitRename(TabId, String),
    CancelRename,
    AddChildBlank { parent: Option<TabId>, is_private: bool },
    AddContainer(Option<TabId>),
    NewPrivateWindow,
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

pub fn ui_sidebar_for_window(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    palette: &AppPalette,
) {
    let p = *palette;
    let mut ops: Vec<DeferredSidebarOp> = Vec::new();

    let (can_go_back, can_go_fwd, active_route_opt, is_priv_win, visible_items) = {
        let Some(win) = shell.workspace.window(wid) else {
            return;
        };
        let tree = win.tab_tree();
        let can_back = tree.active_tab_id.is_some_and(|id| tree.can_go_back(id));
        let can_fwd = tree.active_tab_id.is_some_and(|id| tree.can_go_forward(id));
        let act_route = tree
            .active_tab_id
            .and_then(|id| tree.nodes.get(&id))
            .and_then(|n| n.kind.as_view().cloned());
        let flat = tree.flatten_visible();
        (can_back, can_fwd, act_route, tree.is_private_window, flat)
    };

    // 1. Navigation & Address Bar Row (`◀`, `▶`, URL TextEdit, `→`)
    let tab_pt = f32::from(bough_core::normalize_tab_font_size(
        shell.settings.shell_settings().tab_font_size,
    ));
    let tab_icon_pt = (tab_pt - 1.0).max(9.0);
    let tab_small_pt = (tab_pt - 2.0).max(8.0);
    let tab_row_h = (tab_pt + 4.0).max(15.0);
    let url_placeholder = shell.settings.profile().url_placeholder.clone();
    let url_id = sidebar_url_input_id(wid);
    {
        let ch = shell.chrome.entry(wid).or_default();
        let request_url_focus = std::mem::take(&mut ch.pending_focus_url);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add_enabled(
                    can_go_back,
                    egui::Button::new(RichText::new("◀").size(tab_icon_pt)),
                )
                .on_hover_text("Back")
                .clicked()
            {
                ops.push(DeferredSidebarOp::NavigateBack);
            }
            if ui
                .add_enabled(
                    can_go_fwd,
                    egui::Button::new(RichText::new("▶").size(tab_icon_pt)),
                )
                .on_hover_text("Forward")
                .clicked()
            {
                ops.push(DeferredSidebarOp::NavigateForward);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if ui
                    .button(RichText::new("→").size(tab_pt))
                    .on_hover_text("Go")
                    .clicked()
                {
                    ops.push(DeferredSidebarOp::SubmitUrl);
                }
                let avail = ui.available_width().max(40.0);
                let edit_resp = ui.add(
                    TextEdit::singleline(&mut ch.sidebar_url_input)
                        .id(url_id)
                        .font(egui::FontId::proportional(tab_pt))
                        .hint_text(url_placeholder)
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

    // 2. Top Action Row (`⚙` Settings, Plugin Header Actions, `🕓` History)
    let plugin_actions = shell.router.sidebar_header_actions(
        active_route_opt.as_ref(),
        &shell.settings,
        shell.settings.profile().is_standalone,
    );
    let is_history_open = shell
        .chrome
        .get(&wid)
        .is_some_and(|c| c.is_history_open);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui
            .small_button("⚙ Settings")
            .on_hover_text("Open Settings")
            .clicked()
        {
            ops.push(DeferredSidebarOp::OpenSettings);
        }
        for (pid, act) in plugin_actions {
            let label = format!("{} {}", act.icon, act.label);
            let txt = if act.is_active {
                RichText::new(label).color(p.accent).strong()
            } else {
                RichText::new(label).color(p.text_primary)
            };
            if ui.small_button(txt).clicked() {
                ops.push(DeferredSidebarOp::PluginHeaderAction {
                    plugin_id: pid,
                    action_id: act.action_id,
                });
            }
        }
        let hist_txt = if is_history_open {
            RichText::new("🕓 History").color(p.accent).strong()
        } else {
            RichText::new("🕓 History").color(p.text_secondary)
        };
        if ui.small_button(hist_txt).clicked() {
            ops.push(DeferredSidebarOp::ToggleHistory);
        }
    });

    // Optional Closed-Tabs / Closed-Windows History Drawer
    if is_history_open {
        ui.add_space(4.0);
        let hist = shell.workspace.closed_history(Some(wid));
        let closed_tabs: Vec<(usize, String)> = hist
            .tabs
            .iter()
            .enumerate()
            .map(|(idx, entry)| {
                let root_title = entry
                    .subtree
                    .nodes
                    .iter()
                    .find(|n| n.id == entry.subtree.root_id)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| "Closed Tab".to_string());
                (idx, root_title)
            })
            .collect();
        let closed_wins: Vec<(usize, usize)> = hist
            .windows
            .iter()
            .enumerate()
            .map(|(idx, w)| (idx, w.window.nodes.len()))
            .collect();

        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Recently Closed")
                            .size(12.0)
                            .strong()
                            .color(p.text_secondary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if (!closed_tabs.is_empty() || !closed_wins.is_empty())
                            && ui
                                .small_button(RichText::new("Clear All").color(p.danger))
                                .clicked()
                        {
                            ops.push(DeferredSidebarOp::ClearClosedHistory);
                        }
                    });
                });
                if closed_tabs.is_empty() && closed_wins.is_empty() {
                    ui.label(
                        RichText::new("No closed tabs or windows.")
                            .size(11.0)
                            .color(p.text_muted),
                    );
                } else {
                    for (idx, title) in closed_tabs {
                        ui.horizontal(|ui| {
                            if ui.small_button(format!("↩ {title}")).clicked() {
                                ops.push(DeferredSidebarOp::ReopenClosedTab(idx));
                            }
                            if ui.small_button("✕").clicked() {
                                ops.push(DeferredSidebarOp::DeleteClosedTab(idx));
                            }
                        });
                    }
                    for (idx, count) in closed_wins {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(format!("🪟 Restore Window ({count} tabs)"))
                                .clicked()
                            {
                                ops.push(DeferredSidebarOp::ReopenClosedWindow(idx));
                            }
                            if ui.small_button("✕").clicked() {
                                ops.push(DeferredSidebarOp::DeleteClosedWindow(idx));
                            }
                        });
                    }
                }
            });
    }

    ui.add_space(6.0);

    // 3. Tabs Section Header (`TABS` + `+` / `📁` / `🕶️`)
    let active_tab_id = visible_items.iter().find(|it| it.is_active).map(|it| it.id);
    ui.horizontal(|ui| {
        let hdr = if is_priv_win {
            "🕶️ PRIVATE TABS"
        } else {
            "TABS"
        };
        ui.label(
            RichText::new(hdr)
                .size(11.0)
                .strong()
                .color(p.text_muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if ui
                .small_button("🕶️")
                .on_hover_text("New Private Tab")
                .clicked()
            {
                ops.push(DeferredSidebarOp::AddChildBlank {
                    parent: active_tab_id,
                    is_private: true,
                });
            }
            if ui
                .small_button("📁")
                .on_hover_text("New Container Folder")
                .clicked()
            {
                ops.push(DeferredSidebarOp::AddContainer(active_tab_id));
            }
            if ui.small_button("+").on_hover_text("New Tab").clicked() {
                ops.push(DeferredSidebarOp::AddChildBlank {
                    parent: active_tab_id,
                    is_private: false,
                });
            }
        });
    });

    ui.add_space(4.0);

    // 4. Tree Style Tab Hierarchy List + Drag-and-Drop Hit-Testing
    let renaming_tab = shell.chrome.get(&wid).and_then(|c| c.renaming_tab);
    let pending_focus_rename = shell
        .chrome
        .get_mut(&wid)
        .map(|c| std::mem::take(&mut c.pending_focus_rename))
        .unwrap_or(false);
    let mut dragged_id = shell.drag_state.map(|d| d.dragged_tab);
    let pointer_pos = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
    let mut row_rects: Vec<(TabId, egui::Rect)> = Vec::with_capacity(visible_items.len());
    let mut tabs_area_rect = egui::Rect::NOTHING;
    let mut last_row_bottom = 0.0_f32;

    ScrollArea::vertical()
        .id_salt(("bough_sidebar_tabs", wid))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            tabs_area_rect = ui.max_rect();
            ui.spacing_mut().item_spacing.y = 3.0;
            last_row_bottom = ui.min_rect().min.y;

            for item in &visible_items {
                let indent_px = (item.depth as f32) * 14.0;
                let row_bg = if item.is_active {
                    p.bg_card_hover
                } else {
                    p.bg_card
                };
                let row_border = if item.is_active {
                    Stroke::new(1.5, p.accent)
                } else {
                    Stroke::new(1.0, p.border_subtle)
                };

                let icon = match &item.kind {
                    ShellTabKind::Blank => {
                        if item.is_private {
                            "🕶️"
                        } else {
                            "📄"
                        }
                    }
                    ShellTabKind::Container => "📁",
                    ShellTabKind::View(r) => {
                        if item.is_private {
                            "🕶️"
                        } else {
                            r.default_icon()
                        }
                    }
                };

                let row_resp = ui
                    .horizontal(|ui| {
                        if indent_px > 0.0 {
                            ui.add_space(indent_px);
                        }
                        let frame_resp = Frame::NONE
                            .fill(row_bg)
                            .stroke(row_border)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 3))
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 2.0).max(40.0));
                                ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;

                                    // Collapse / expand chevron for parent or container tabs
                                    if item.has_children {
                                        let chev = if item.is_collapsed { "▸" } else { "▾" };
                                        if ui
                                            .small_button(
                                                RichText::new(chev)
                                                    .size(tab_icon_pt)
                                                    .color(p.text_secondary),
                                            )
                                            .clicked()
                                        {
                                            ops.push(DeferredSidebarOp::ToggleCollapse(item.id));
                                        }
                                    } else {
                                        ui.add_space(tab_icon_pt + 1.0);
                                    }

                                    ui.label(RichText::new(icon).size(tab_icon_pt));

                                    // Right-aligned close button & rolled-up TabBadge pills, with the
                                    // remaining middle width allocated to the clickable/draggable title.
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        if ui
                                            .small_button(
                                                RichText::new("✕")
                                                    .size(tab_small_pt)
                                                    .color(p.text_muted),
                                            )
                                            .on_hover_text("Close tab")
                                            .clicked()
                                        {
                                            ops.push(DeferredSidebarOp::CloseTab(item.id));
                                        }
                                        if let Some(ref alert) = item.badge.alert_label {
                                            render_badge_pill(
                                                ui,
                                                alert,
                                                tab_small_pt,
                                                p.danger,
                                                contrast_text_on_color(&p, p.danger),
                                            );
                                        }
                                        if item.total_highlight_count > 0 {
                                            let lbl = match &item.effective_highlight_label {
                                                Some(tag) => {
                                                    format!("{} {tag}", item.total_highlight_count)
                                                }
                                                None => format!("!{}", item.total_highlight_count),
                                            };
                                            render_badge_pill(
                                                ui,
                                                &lbl,
                                                tab_small_pt,
                                                p.match_highlight,
                                                contrast_text_on_highlight(&p),
                                            );
                                        }
                                        if item.total_primary_count > 0 {
                                            render_badge_pill(
                                                ui,
                                                &item.total_primary_count.to_string(),
                                                tab_small_pt,
                                                p.accent,
                                                contrast_text_on_color(&p, p.accent),
                                            );
                                        }

                                        let rem_w = ui.available_width().max(24.0);
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(rem_w, tab_row_h),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                if renaming_tab == Some(item.id) {
                                                    let ren_id = sidebar_rename_input_id(wid);
                                                    if let Some(ch) = shell.chrome.get_mut(&wid) {
                                                        let r = ui.add(
                                                            TextEdit::singleline(
                                                                &mut ch.renaming_title,
                                                            )
                                                            .id(ren_id)
                                                            .font(egui::FontId::proportional(tab_pt))
                                                            .desired_width(rem_w),
                                                        );
                                                        if pending_focus_rename {
                                                            let len =
                                                                ch.renaming_title.chars().count();
                                                            focus_and_select_all_text_edit(
                                                                ui.ctx(),
                                                                ren_id,
                                                                len,
                                                            );
                                                        }
                                                        if r.lost_focus() {
                                                            if ui.input(|i| {
                                                                i.key_pressed(egui::Key::Escape)
                                                            }) {
                                                                ops.push(
                                                                    DeferredSidebarOp::CancelRename,
                                                                );
                                                            } else {
                                                                ops.push(
                                                                    DeferredSidebarOp::CommitRename(
                                                                        item.id,
                                                                        ch.renaming_title.clone(),
                                                                    ),
                                                                );
                                                            }
                                                        }
                                                    }
                                                } else {
                                                    let title_resp = ui.add_sized(
                                                        [rem_w, tab_row_h],
                                                        egui::Label::new(
                                                            RichText::new(&item.title)
                                                                .size(tab_pt)
                                                                .color(if item.is_active {
                                                                    p.text_primary
                                                                } else {
                                                                    p.text_secondary
                                                                }),
                                                        )
                                                        .truncate()
                                                        .sense(Sense::click_and_drag()),
                                                    );
                                                    if title_resp.clicked() {
                                                        ops.push(DeferredSidebarOp::SelectTab(
                                                            item.id,
                                                        ));
                                                    }
                                                    if title_resp.middle_clicked() {
                                                        ops.push(DeferredSidebarOp::CloseTab(
                                                            item.id,
                                                        ));
                                                    }
                                                    if title_resp.drag_started()
                                                        || (dragged_id.is_none()
                                                            && title_resp.dragged())
                                                    {
                                                        dragged_id = Some(item.id);
                                                        shell.drag_state = Some(TabDragState {
                                                            dragged_tab: item.id,
                                                            source_window: wid,
                                                            hover_drop: None,
                                                        });
                                                    }
                                                    title_resp.context_menu(|menu_ui| {
                                                        if menu_ui.button("New Child Tab").clicked()
                                                        {
                                                            ops.push(
                                                                DeferredSidebarOp::AddChildBlank {
                                                                    parent: Some(item.id),
                                                                    is_private: false,
                                                                },
                                                            );
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui
                                                            .button("New Private Child Tab")
                                                            .clicked()
                                                        {
                                                            ops.push(
                                                                DeferredSidebarOp::AddChildBlank {
                                                                    parent: Some(item.id),
                                                                    is_private: true,
                                                                },
                                                            );
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui
                                                            .button("New Private Window")
                                                            .clicked()
                                                        {
                                                            ops.push(
                                                                DeferredSidebarOp::NewPrivateWindow,
                                                            );
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui.button("Rename Tab").clicked() {
                                                            ops.push(
                                                                DeferredSidebarOp::StartRename(
                                                                    item.id,
                                                                    item.title.clone(),
                                                                ),
                                                            );
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui
                                                            .button("Move Subtree to New Window")
                                                            .clicked()
                                                        {
                                                            ops.push(
                                                                DeferredSidebarOp::TearOffSubtree(
                                                                    item.id,
                                                                ),
                                                            );
                                                            menu_ui.close();
                                                        }
                                                        menu_ui.separator();
                                                        if menu_ui.button("Move Up").clicked() {
                                                            ops.push(DeferredSidebarOp::Arrange(
                                                                TreeArrange::MoveUp(item.id),
                                                            ));
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui.button("Move Down").clicked() {
                                                            ops.push(DeferredSidebarOp::Arrange(
                                                                TreeArrange::MoveDown(item.id),
                                                            ));
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui
                                                            .button("Indent (Make Child)")
                                                            .clicked()
                                                        {
                                                            ops.push(DeferredSidebarOp::Arrange(
                                                                TreeArrange::IncreaseIndent(
                                                                    item.id,
                                                                ),
                                                            ));
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui.button("Outdent").clicked() {
                                                            ops.push(DeferredSidebarOp::Arrange(
                                                                TreeArrange::DecreaseIndent(
                                                                    item.id,
                                                                ),
                                                            ));
                                                            menu_ui.close();
                                                        }
                                                        menu_ui.separator();
                                                        if menu_ui
                                                            .add_enabled(
                                                                item.has_children,
                                                                egui::Button::new(
                                                                    RichText::new("Close Child Tabs")
                                                                        .color(if item.has_children {
                                                                            p.danger
                                                                        } else {
                                                                            p.text_muted
                                                                        }),
                                                                ),
                                                            )
                                                            .clicked()
                                                        {
                                                            ops.push(
                                                                DeferredSidebarOp::CloseChildTabs(
                                                                    item.id,
                                                                ),
                                                            );
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui
                                                            .add_enabled(
                                                                item.has_dead_in_subtree,
                                                                egui::Button::new(
                                                                    RichText::new(
                                                                        "Close 404'd Threads",
                                                                    )
                                                                    .color(
                                                                        if item.has_dead_in_subtree {
                                                                            p.danger
                                                                        } else {
                                                                            p.text_muted
                                                                        },
                                                                    ),
                                                                ),
                                                            )
                                                            .clicked()
                                                        {
                                                            ops.push(
                                                                DeferredSidebarOp::CloseSubtreeDeadTabs(
                                                                    item.id,
                                                                ),
                                                            );
                                                            menu_ui.close();
                                                        }
                                                        if menu_ui
                                                            .button(
                                                                RichText::new("Close Tab")
                                                                    .color(p.danger),
                                                            )
                                                            .clicked()
                                                        {
                                                            ops.push(DeferredSidebarOp::CloseTab(
                                                                item.id,
                                                            ));
                                                            menu_ui.close();
                                                        }
                                                    });
                                                }
                                            },
                                        );
                                    });
                                });
                            });
                        frame_resp.response
                    })
                    .inner;

                let rect = row_resp.rect;
                last_row_bottom = rect.max.y;
                row_rects.push((item.id, rect));
                ui.ctx().data_mut(|d| {
                    d.insert_temp(Id::unique(("bough_tab_row_rect", wid, item.id)), rect);
                });
            }
        });

    let mut computed_drop: Option<SubtreeDropPos> = None;
    if let Some(drag_tid) = dragged_id
        && let Some(pos) = pointer_pos
    {
        for &(row_tid, rect) in &row_rects {
            if row_tid == drag_tid {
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
                    Id::unique("bough_tab_drop_indicator"),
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
        if let Some(drop_pos) = computed_drop {
            drag.hover_drop = Some((wid, drop_pos));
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
        shell.settings.reset_sidebar_width();
    }

    // Apply deferred mutations cleanly
    for op in ops {
        apply_sidebar_op(shell, wid, op);
    }
}

fn render_badge_pill(
    ui: &mut egui::Ui,
    text: &str,
    font_size: f32,
    bg: egui::Color32,
    fg: egui::Color32,
) {
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(font_size).strong().color(fg));
        });
}

fn apply_sidebar_op(shell: &mut BrowserShell, wid: RuntimeWindowId, op: DeferredSidebarOp) {
    if shell.workspace.focused_id() != Some(wid) && shell.workspace.contains_window(wid) {
        let fx = shell.workspace.focus_window(wid);
        shell.commit(fx);
    }
    match op {
        DeferredSidebarOp::NavigateBack => {
            if let Some(tid) = shell.workspace.window(wid).and_then(|w| w.active_tab_id()) {
                let fx = shell.workspace.modify_tab(
                    wid,
                    TabModifyOp::StepHistory {
                        tab_id: tid,
                        direction: HistoryDirection::Back,
                    },
                );
                shell.commit(fx);
            }
        }
        DeferredSidebarOp::NavigateForward => {
            if let Some(tid) = shell.workspace.window(wid).and_then(|w| w.active_tab_id()) {
                let fx = shell.workspace.modify_tab(
                    wid,
                    TabModifyOp::StepHistory {
                        tab_id: tid,
                        direction: HistoryDirection::Forward,
                    },
                );
                shell.commit(fx);
            }
        }
        DeferredSidebarOp::SubmitUrl => shell.submit_window_url(wid),
        DeferredSidebarOp::OpenSettings => shell.open_settings(None),
        DeferredSidebarOp::PluginHeaderAction {
            plugin_id,
            action_id,
        } => {
            let ctx = shell.make_plugin_update_ctx(Some(wid));
            let out = shell.router.dispatch_event(
                &shell.workspace,
                &plugin_id,
                ctx,
                &mut shell.media,
                PluginEvent::HeaderAction(action_id),
            );
            shell.apply_plugin_outcome(Some(&plugin_id), out);
        }
        DeferredSidebarOp::ToggleHistory => {
            let ch = shell.chrome.entry(wid).or_default();
            ch.is_history_open = !ch.is_history_open;
        }
        DeferredSidebarOp::SelectTab(tid) => {
            shell.key_seq_state.clear();
            let fx = shell.workspace.modify_tab(wid, TabModifyOp::Select(tid));
            shell.commit(fx);
        }
        DeferredSidebarOp::ToggleCollapse(tid) => {
            let fx = shell
                .workspace
                .modify_tab(wid, TabModifyOp::ToggleCollapse(tid));
            shell.commit(fx);
        }
        DeferredSidebarOp::CloseTab(tid) => shell.close_tab_by_id(tid),
        DeferredSidebarOp::CloseChildTabs(tid) => shell.close_child_tabs_by_id(tid),
        DeferredSidebarOp::CloseSubtreeDeadTabs(tid) => shell.close_subtree_dead_tabs_by_id(tid),
        DeferredSidebarOp::StartRename(tid, title) => {
            let ch = shell.chrome.entry(wid).or_default();
            ch.renaming_tab = Some(tid);
            ch.renaming_title = title;
            ch.pending_focus_rename = true;
        }
        DeferredSidebarOp::CommitRename(tid, new_title) => {
            let ch = shell.chrome.entry(wid).or_default();
            ch.renaming_tab = None;
            ch.renaming_title.clear();
            let fx = shell
                .workspace
                .modify_tab(wid, TabModifyOp::Rename { tab_id: tid, title: new_title });
            shell.commit(fx);
        }
        DeferredSidebarOp::CancelRename => {
            let ch = shell.chrome.entry(wid).or_default();
            ch.renaming_tab = None;
            ch.renaming_title.clear();
        }
        DeferredSidebarOp::AddChildBlank { parent, is_private } => {
            let fx = shell.workspace.modify_tab(
                wid,
                TabModifyOp::AddBlankTab {
                    parent_id: parent,
                    force_private: is_private,
                    select: true,
                },
            );
            let ch = shell.chrome.entry(wid).or_default();
            ch.sidebar_url_input.clear();
            ch.pending_focus_url = true;
            shell.commit(fx);
        }
        DeferredSidebarOp::AddContainer(parent) => {
            let fx = shell.workspace.modify_tab(
                wid,
                TabModifyOp::AddContainer {
                    parent_id: parent,
                    title: "Container".to_string(),
                    select: true,
                },
            );
            if let Some(cid) = fx.affected_tab {
                let ch = shell.chrome.entry(wid).or_default();
                ch.renaming_tab = Some(cid);
                ch.renaming_title = "Container".to_string();
                ch.pending_focus_rename = true;
            }
            shell.commit(fx);
        }
        DeferredSidebarOp::NewPrivateWindow => {
            shell.execute_shell_command(Some(wid), bough_core::ShellCommand::NewPrivateWindow);
        }
        DeferredSidebarOp::TearOffSubtree(tid) => shell.move_tab_subtree_to_new_window(tid),
        DeferredSidebarOp::Arrange(arrange) => {
            let fx = shell
                .workspace
                .modify_tab(wid, TabModifyOp::Arrange(arrange));
            shell.commit(fx);
        }
        DeferredSidebarOp::ReopenClosedTab(idx) => {
            let fx = shell.workspace.reopen_closed_tab(wid, Some(idx));
            shell.commit(fx);
        }
        DeferredSidebarOp::DeleteClosedTab(idx) => {
            let fx = shell
                .workspace
                .prune_closed_history(Some(wid), HistoryPruneOp::DeleteClosedTab(idx));
            shell.commit(fx);
        }
        DeferredSidebarOp::ReopenClosedWindow(idx) => {
            let fx = shell.workspace.reopen_closed_window(
                Some(wid),
                Some(idx),
                RuntimeWindowId::unique,
            );
            shell.commit(fx);
        }
        DeferredSidebarOp::DeleteClosedWindow(idx) => {
            let fx = shell
                .workspace
                .prune_closed_history(Some(wid), HistoryPruneOp::DeleteClosedWindow(idx));
            shell.commit(fx);
        }
        DeferredSidebarOp::ClearClosedHistory => {
            let fx = shell
                .workspace
                .prune_closed_history(Some(wid), HistoryPruneOp::ClearAll);
            shell.commit(fx);
        }
        DeferredSidebarOp::FinishDrop(target_win, drop_pos) => {
            if let Some(drag) = shell.drag_state.take() {
                let valid = match drop_pos {
                    SubtreeDropPos::RootEnd => true,
                    SubtreeDropPos::Before(t)
                    | SubtreeDropPos::Into(t)
                    | SubtreeDropPos::After(t) => {
                        drag.dragged_tab != t
                            && !shell
                                .workspace
                                .window(target_win)
                                .is_some_and(|w| w.tab_tree().is_descendant(drag.dragged_tab, t))
                    }
                };
                if valid {
                    let fx = shell
                        .workspace
                        .move_subtree(drag.dragged_tab, target_win, drop_pos);
                    shell.commit(fx);
                }
            }
        }
        DeferredSidebarOp::CancelDrag => {
            shell.drag_state = None;
        }
    }
}
