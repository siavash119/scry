//! `egui` renderer for the docked right-edge `ContextSidebar`, `ThreadMinimap` slim rail,
//! and declarative `ContextInfoPanelSpec` cards.

use std::collections::HashSet;

use egui::{
    Align, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, Ui, Vec2,
};

use scry_core::{
    CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH, ContextInfoAccordion, ContextInfoPanelSpec, ContextInfoTone,
    ContextSidebarAction, ContextSidebarBody, ContextSidebarPanelSpec, IconId,
    MAX_CONTEXT_SIDEBAR_SPLIT_RATIO, MAX_CONTEXT_SIDEBAR_WIDTH, MIN_CONTEXT_SIDEBAR_SPLIT_RATIO,
    MIN_CONTEXT_SIDEBAR_WIDTH, MinimapSpec, RichTextSpan, RichTextStyle, ui_font_scale,
};
use scry_runtime::{ContextSidebarViewModel, RuntimeWindowId};

use crate::icons::{IconButtonStyle, egui_icon, egui_icon_button};
use crate::theme::AppPalette as Palette;

fn with_alpha(c: egui::Color32, alpha: f32) -> egui::Color32 {
    c.gamma_multiply(alpha.clamp(0.0, 1.0))
}

fn ctx_icon_btn(
    ui: &mut Ui,
    icon: IconId,
    size: f32,
    tint: egui::Color32,
    tooltip: &str,
    p: &Palette,
) -> egui::Response {
    let style = IconButtonStyle {
        fill: egui::Color32::TRANSPARENT,
        hover_fill: with_alpha(p.bg_base, 0.7),
        fg: tint,
        hover_fg: p.text_primary,
        stroke: Stroke::NONE,
        hover_stroke: Stroke::NONE,
        corner_radius: 4,
        pad: Vec2::new(4.0, 3.0),
    };
    egui_icon_button(ui, icon, size, &style).on_hover_text(tooltip)
}

/// Renders the docked right-edge `ContextSidebar` into `ui` (via `egui::Panel::right`),
/// returning any emitted [`ContextSidebarAction`]s for `ShellCore::dispatch`.
pub fn show_context_sidebar(
    ui: &mut Ui,
    wid: RuntimeWindowId,
    vm: &ContextSidebarViewModel,
    p: &Palette,
    ui_font_size: u16,
) -> Vec<ContextSidebarAction> {
    let mut actions = Vec::new();
    if !vm.is_visible() {
        return actions;
    }
    let font_scale = ui_font_scale(ui_font_size);

    let total_w = vm.total_width();
    let frame = Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_color))
        .inner_margin(Margin::ZERO);

    egui::Panel::right(Id::unique(("scry_context_sidebar", wid)))
        .exact_size(total_w)
        .resizable(false)
        .frame(frame)
        .show(ui, |panel_ui| {
            panel_ui.spacing_mut().item_spacing = Vec2::ZERO;
            let full_rect = panel_ui.available_rect_before_wrap();

            let mut x_cursor = full_rect.left();
            let rail_w = if vm.show_slim_rail() {
                CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH
            } else {
                0.0
            };

            if vm.show_content_pane() {
                // Left-edge horizontal resize handle (5px)
                let handle_rect = Rect::from_min_max(
                    Pos2::new(x_cursor, full_rect.top()),
                    Pos2::new(x_cursor + 5.0, full_rect.bottom()),
                );
                let handle_resp = panel_ui.interact(
                    handle_rect,
                    Id::unique(("scry_context_sidebar_resizer", wid)),
                    Sense::click_and_drag(),
                );
                if handle_resp.hovered() || handle_resp.dragged() {
                    panel_ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
                if handle_resp.dragged() {
                    let delta = handle_resp.drag_delta().x;
                    if delta.abs() > 0.01 {
                        let next_w = (vm.content_width - delta)
                            .clamp(MIN_CONTEXT_SIDEBAR_WIDTH, MAX_CONTEXT_SIDEBAR_WIDTH);
                        actions.push(ContextSidebarAction::SetContentWidth {
                            width: next_w,
                            persist: false,
                        });
                    }
                }
                if handle_resp.drag_stopped() {
                    actions.push(ContextSidebarAction::SetContentWidth {
                        width: vm.content_width,
                        persist: true,
                    });
                }
                if handle_resp.double_clicked() {
                    actions.push(ContextSidebarAction::ResetContentWidth);
                }
                let handle_col = if handle_resp.dragged() || handle_resp.hovered() {
                    p.accent
                } else {
                    p.border_color
                };
                panel_ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(x_cursor, full_rect.top()),
                        Pos2::new(x_cursor + 1.0, full_rect.bottom()),
                    ),
                    0.0,
                    handle_col,
                );
                x_cursor += 5.0;

                let content_right = (full_rect.right() - rail_w).max(x_cursor + 40.0);
                let content_rect = Rect::from_min_max(
                    Pos2::new(x_cursor, full_rect.top()),
                    Pos2::new(content_right, full_rect.bottom()),
                );
                let mut content_ui = panel_ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(content_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                ui_content_pane(&mut content_ui, wid, vm, p, font_scale, &mut actions);
                x_cursor = content_right;
            }

            if vm.show_slim_rail()
                && let Some(ref slim_panel) = vm.slim_rail_panel
            {
                let rail_rect = Rect::from_min_max(
                    Pos2::new(x_cursor, full_rect.top()),
                    Pos2::new(full_rect.right(), full_rect.bottom()),
                );
                let mut rail_ui = panel_ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rail_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                ui_slim_rail(
                    &mut rail_ui,
                    slim_panel,
                    vm.show_content_pane(),
                    p,
                    font_scale,
                    &mut actions,
                );
            }
        });

    actions
}

fn ui_content_pane(
    ui: &mut Ui,
    wid: RuntimeWindowId,
    vm: &ContextSidebarViewModel,
    p: &Palette,
    font_scale: f32,
    actions: &mut Vec<ContextSidebarAction>,
) {
    // Header bar
    Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border_color))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |h_ui| {
            h_ui.horizontal(|row_ui| {
                row_ui.spacing_mut().item_spacing.x = 4.0;
                let active_id = vm.active_content_panel.as_ref().map(|x| x.id.as_str());
                for panel in &vm.available_content_panels {
                    let is_active = active_id == Some(panel.id.as_str());
                    let label = RichText::new(&panel.title).size(11.5 * font_scale).color(if is_active {
                        p.text_primary
                    } else {
                        p.text_secondary
                    });
                    let btn = egui::Button::new(label)
                        .fill(if is_active {
                            p.bg_surface
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(if is_active {
                            Stroke::new(1.0, p.accent)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(4));
                    if row_ui.add(btn).clicked() {
                        actions.push(ContextSidebarAction::SelectContentPanel(panel.id.clone()));
                    }
                }

                row_ui.with_layout(Layout::right_to_left(Align::Center), |r_ui| {
                    if ctx_icon_btn(
                        r_ui,
                        IconId::Xmark,
                        12.0 * font_scale,
                        p.text_secondary,
                        "Close Context Sidebar",
                        p,
                    )
                    .clicked()
                    {
                        actions.push(ContextSidebarAction::ToggleOpen);
                    }
                    if vm.slim_rail_panel.is_some()
                        && ctx_icon_btn(
                            r_ui,
                            IconId::ChartColumn,
                            12.0 * font_scale,
                            if vm.slim_rail_open {
                                p.accent
                            } else {
                                p.text_secondary
                            },
                            "Toggle Minimap Rail",
                            p,
                        )
                        .clicked()
                    {
                        actions.push(ContextSidebarAction::ToggleSlimRail);
                    }
                    if vm.available_content_panels.len() > 1 {
                        let next_split = vm
                            .available_content_panels
                            .iter()
                            .find(|panel| Some(panel.id.as_str()) != active_id)
                            .map(|panel| panel.id.clone());
                        if let Some(target_id) = next_split
                            && ctx_icon_btn(
                                r_ui,
                                IconId::Sitemap,
                                12.0 * font_scale,
                                if vm.split_content_panel.is_some() {
                                    p.accent
                                } else {
                                    p.text_secondary
                                },
                                "Split Pane Vertically",
                                p,
                            )
                            .clicked()
                        {
                            actions.push(ContextSidebarAction::ToggleSplitPanel(target_id));
                        }
                    }
                });
            });
        });

    let avail = ui.available_rect_before_wrap();
    match (&vm.active_content_panel, &vm.split_content_panel) {
        (Some(top), Some(bottom)) => {
            let split_h = 5.0;
            let body_h = (avail.height() - split_h).max(40.0);
            let top_h = (body_h * vm.split_ratio.clamp(MIN_CONTEXT_SIDEBAR_SPLIT_RATIO, MAX_CONTEXT_SIDEBAR_SPLIT_RATIO)).max(20.0);
            let top_rect = Rect::from_min_max(
                avail.min,
                Pos2::new(avail.max.x, avail.min.y + top_h),
            );
            let handle_rect = Rect::from_min_max(
                Pos2::new(avail.min.x, top_rect.max.y),
                Pos2::new(avail.max.x, top_rect.max.y + split_h),
            );
            let bot_rect = Rect::from_min_max(
                Pos2::new(avail.min.x, handle_rect.max.y),
                avail.max,
            );

            let mut top_ui = ui.new_child(egui::UiBuilder::new().max_rect(top_rect));
            ui_panel_body(&mut top_ui, wid, "top", top, &vm.expanded_accordions, p, font_scale, actions);

            let h_resp = ui.interact(
                handle_rect,
                Id::unique(("scry_context_sidebar_split", wid)),
                Sense::click_and_drag(),
            );
            if h_resp.hovered() || h_resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if h_resp.dragged() && body_h > 1.0 {
                let next_ratio = ((top_h + h_resp.drag_delta().y) / body_h)
                    .clamp(MIN_CONTEXT_SIDEBAR_SPLIT_RATIO, MAX_CONTEXT_SIDEBAR_SPLIT_RATIO);
                actions.push(ContextSidebarAction::SetSplitRatio {
                    ratio: next_ratio,
                    persist: false,
                });
            }
            if h_resp.drag_stopped() {
                actions.push(ContextSidebarAction::SetSplitRatio {
                    ratio: vm.split_ratio,
                    persist: true,
                });
            }
            ui.painter().rect_filled(
                handle_rect,
                0.0,
                if h_resp.dragged() || h_resp.hovered() {
                    p.accent
                } else {
                    p.border_color
                },
            );

            let mut bot_ui = ui.new_child(egui::UiBuilder::new().max_rect(bot_rect));
            ui_panel_body(&mut bot_ui, wid, "bot", bottom, &vm.expanded_accordions, p, font_scale, actions);
        }
        (Some(active), None) => {
            ui_panel_body(ui, wid, "single", active, &vm.expanded_accordions, p, font_scale, actions);
        }
        (None, _) => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn ui_panel_body(
    ui: &mut Ui,
    wid: RuntimeWindowId,
    slot_salt: &str,
    panel: &ContextSidebarPanelSpec,
    expanded_accordions: &HashSet<(String, String)>,
    p: &Palette,
    font_scale: f32,
    actions: &mut Vec<ContextSidebarAction>,
) {
    match &panel.body {
        ContextSidebarBody::InfoCard(spec) => {
            ScrollArea::vertical()
                .id_salt(("scry_ctx_info_scroll", wid, slot_salt, &panel.id))
                .auto_shrink([false, false])
                .show(ui, |s_ui| {
                    Frame::NONE.inner_margin(Margin::same(10)).show(s_ui, |c_ui| {
                        c_ui.spacing_mut().item_spacing.y = 8.0;
                        ui_info_card(
                            c_ui,
                            &panel.id,
                            spec,
                            expanded_accordions,
                            p,
                            font_scale,
                            actions,
                        );
                    });
                });
        }
        ContextSidebarBody::Minimap(spec) => {
            ui_minimap_painter(ui, spec, p, actions);
        }
    }
}

fn ui_rich_spans(
    ui: &mut Ui,
    panel_id: &str,
    spans: &[RichTextSpan<String>],
    size: f32,
    base_color: egui::Color32,
    p: &Palette,
    actions: &mut Vec<ContextSidebarAction>,
) {
    ui.horizontal_wrapped(|w_ui| {
        w_ui.spacing_mut().item_spacing.x = 0.0;
        for sp in spans {
            let color = if sp.link.is_some() {
                p.accent
            } else {
                match sp.style {
                    RichTextStyle::Muted => p.text_muted,
                    RichTextStyle::Accent | RichTextStyle::QuoteLink => p.accent,
                    RichTextStyle::AccentOrange => p.accent_orange,
                    RichTextStyle::Quote => p.accent_green,
                    RichTextStyle::Danger => p.danger,
                    _ => base_color,
                }
            };
            let rt = RichText::new(&sp.text).size(size).color(color);
            if let Some(ref target) = sp.link {
                if w_ui.link(rt).clicked() {
                    actions.push(ContextSidebarAction::OpenLink {
                        panel_id: panel_id.to_string(),
                        target: target.clone(),
                        background: false,
                    });
                }
            } else {
                w_ui.label(rt);
            }
        }
    });
}

fn ui_info_card(
    ui: &mut Ui,
    panel_id: &str,
    spec: &ContextInfoPanelSpec,
    expanded_accordions: &HashSet<(String, String)>,
    p: &Palette,
    font_scale: f32,
    actions: &mut Vec<ContextSidebarAction>,
) {
    ui.horizontal(|row_ui| {
        row_ui.label(
            RichText::new(&spec.title)
                .size(14.0 * font_scale)
                .strong()
                .color(p.text_primary),
        );
        if let Some(ref badge) = spec.badge {
            let tone = match badge.tone {
                ContextInfoTone::Muted => p.text_secondary,
                ContextInfoTone::Accent => p.accent,
                ContextInfoTone::Success => p.accent_green,
                ContextInfoTone::Danger => p.danger,
            };
            Frame::NONE
                .fill(with_alpha(tone, 0.16))
                .stroke(Stroke::new(1.0, with_alpha(tone, 0.5)))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 2))
                .show(row_ui, |b_ui| {
                    b_ui.label(RichText::new(&badge.label).size(10.5 * font_scale).color(tone));
                });
        }
        if let Some(ref action_id) = spec.refresh_action_id {
            row_ui.with_layout(Layout::right_to_left(Align::Center), |r_ui| {
                if ctx_icon_btn(r_ui, IconId::RotateRight, 12.0 * font_scale, p.text_secondary, "Refresh", p).clicked() {
                    actions.push(ContextSidebarAction::RefreshPanel {
                        panel_id: panel_id.to_string(),
                        action_id: action_id.clone(),
                    });
                }
            });
        }
    });

    if let Some(ref subtitle) = spec.subtitle
        && !subtitle.trim().is_empty()
    {
        ui.label(RichText::new(subtitle).size(11.5 * font_scale).color(p.text_secondary));
    }

    if spec.is_loading {
        ui.horizontal(|l_ui| {
            egui_icon(l_ui, IconId::Spinner, 12.0 * font_scale, p.accent);
            l_ui.label(RichText::new("Loading...").size(11.5 * font_scale).color(p.text_secondary));
        });
    }

    if let Some(ref err) = spec.error {
        Frame::NONE
            .fill(with_alpha(p.danger, 0.12))
            .stroke(Stroke::new(1.0, with_alpha(p.danger, 0.45)))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |e_ui| {
                e_ui.label(RichText::new(err).size(11.5 * font_scale).color(p.danger));
            });
    }

    if !spec.stats.is_empty() {
        ui.horizontal_wrapped(|row_ui| {
            row_ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for st in &spec.stats {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.border_color))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(row_ui, |p_ui| {
                        p_ui.vertical(|v_ui| {
                            v_ui.label(
                                RichText::new(&st.value)
                                    .size(12.5 * font_scale)
                                    .strong()
                                    .color(p.text_primary),
                            );
                            v_ui.label(
                                RichText::new(&st.label)
                                    .size(10.0 * font_scale)
                                    .color(p.text_muted),
                            );
                        });
                    });
            }
        });
    }

    for sec in &spec.sections {
        if let Some(ref heading) = sec.heading
            && !heading.trim().is_empty()
        {
            ui.label(
                RichText::new(heading)
                    .size(11.5 * font_scale)
                    .strong()
                    .color(p.text_muted),
            );
        }
        if !sec.spans.is_empty() {
            ui_rich_spans(ui, panel_id, &sec.spans, 12.0 * font_scale, p.text_primary, p, actions);
        }
    }

    for acc in &spec.accordions {
        let is_expanded = expanded_accordions.contains(&(panel_id.to_string(), acc.id.clone()));
        ui_accordion(ui, panel_id, acc, is_expanded, p, font_scale, actions);
    }
}

fn ui_accordion(
    ui: &mut Ui,
    panel_id: &str,
    acc: &ContextInfoAccordion,
    is_expanded: bool,
    p: &Palette,
    font_scale: f32,
    actions: &mut Vec<ContextSidebarAction>,
) {
    let chevron = if is_expanded {
        IconId::ChevronDown
    } else {
        IconId::ChevronRight
    };
    let resp = Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(7, 5))
        .show(ui, |h_ui| {
            h_ui.set_min_width((h_ui.available_width()).max(20.0));
            h_ui.horizontal(|r_ui| {
                egui_icon(r_ui, chevron, 10.0 * font_scale, p.text_muted);
                r_ui.label(
                    RichText::new(&acc.title)
                        .size(12.0 * font_scale)
                        .color(p.text_primary),
                );
            });
        })
        .response
        .interact(Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() {
        actions.push(ContextSidebarAction::ToggleAccordion {
            panel_id: panel_id.to_string(),
            accordion_id: acc.id.clone(),
        });
    }
    if is_expanded && !acc.body.is_empty() {
        Frame::NONE
            .fill(p.bg_base)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |b_ui| {
                ui_rich_spans(
                    b_ui,
                    panel_id,
                    &acc.body,
                    11.5 * font_scale,
                    p.text_secondary,
                    p,
                    actions,
                );
            });
    }
}

fn ui_slim_rail(
    ui: &mut Ui,
    panel: &ContextSidebarPanelSpec,
    has_content_pane: bool,
    p: &Palette,
    font_scale: f32,
    actions: &mut Vec<ContextSidebarAction>,
) {
    // Left separator line when beside content pane
    let rect = ui.max_rect();
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.top()), Pos2::new(rect.left(), rect.bottom())],
        Stroke::new(1.0, p.border_color),
    );

    let count_str = match &panel.body {
        ContextSidebarBody::Minimap(m) => format!("{}", m.total_items),
        _ => String::new(),
    };
    Frame::NONE.inner_margin(Margin::symmetric(4, 4)).show(ui, |top_ui| {
        top_ui.horizontal(|r_ui| {
            r_ui.label(RichText::new(count_str).size(10.0 * font_scale).color(p.text_muted));
            if !has_content_pane {
                r_ui.with_layout(Layout::right_to_left(Align::Center), |rr_ui| {
                    if ctx_icon_btn(rr_ui, IconId::Xmark, 11.0 * font_scale, p.text_muted, "Close Context Sidebar", p).clicked() {
                        actions.push(ContextSidebarAction::ToggleOpen);
                    }
                });
            }
        });
    });

    if let ContextSidebarBody::Minimap(ref spec) = panel.body {
        ui_minimap_painter(ui, spec, p, actions);
    }
}

fn ui_minimap_painter(
    ui: &mut Ui,
    spec: &MinimapSpec,
    p: &Palette,
    actions: &mut Vec<ContextSidebarAction>,
) {
    let avail = ui.available_size();
    if avail.x <= 2.0 || avail.y <= 2.0 {
        return;
    }
    let (rect, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    let pad_x = 5.0;
    let track_rect = Rect::from_min_max(
        Pos2::new(rect.left() + pad_x, rect.top() + 2.0),
        Pos2::new((rect.right() - pad_x).max(rect.left() + pad_x + 4.0), (rect.bottom() - 2.0).max(rect.top() + 4.0)),
    );
    painter.rect_filled(track_rect, 2.0, with_alpha(p.bg_base, 0.75));

    let total = spec.items.len();
    let h = track_rect.height().max(1.0);
    let track_w = track_rect.width().max(4.0);

    if total > 0 {
        // Viewport band
        let vp_y0 = track_rect.top() + spec.viewport_start_ratio.clamp(0.0, 1.0) * h;
        let vp_y1 = track_rect.top() + spec.viewport_end_ratio.clamp(0.0, 1.0) * h;
        let vp_h = (vp_y1 - vp_y0).max(8.0).min(h);
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(track_rect.left(), vp_y0), Vec2::new(track_w, vp_h)),
            1.0,
            with_alpha(p.accent, 0.18),
        );
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(track_rect.left(), vp_y0), Vec2::new(2.0, vp_h)),
            0.0,
            p.accent,
        );

        // Unread boundary
        if let Some(unread_idx) = spec.unread_start_index
            && unread_idx < total
        {
            let uy = track_rect.top() + (unread_idx as f32 / total as f32) * h;
            painter.line_segment(
                [Pos2::new(rect.left() + 2.0, uy), Pos2::new(rect.right() - 2.0, uy)],
                Stroke::new(1.5, p.accent_orange),
            );
        }

        // Item ticks
        let slot_h = (h / total as f32).clamp(1.5, 6.0);
        for (idx, item) in spec.items.iter().enumerate() {
            let y = track_rect.top()
                + if total == 1 {
                    h * 0.5
                } else {
                    (idx as f32 / (total - 1) as f32) * (h - slot_h).max(0.0)
                };
            if item.density > 0.05 {
                let dw = (track_w * (0.25 + 0.65 * item.density)).min(track_w);
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(track_rect.right() - dw, y),
                        Vec2::new(dw, slot_h.min(2.5)),
                    ),
                    0.0,
                    with_alpha(p.text_muted, 0.45),
                );
            }
            if item.has_media {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(track_rect.left() + 2.0, y),
                        Vec2::new(4.0, slot_h.max(2.0)),
                    ),
                    0.0,
                    with_alpha(p.accent, 0.85),
                );
            }
            if item.is_highlight {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(track_rect.left() + 7.0, y),
                        Vec2::new((track_w - 9.0).max(4.0), slot_h.max(2.0)),
                    ),
                    0.0,
                    with_alpha(p.accent_orange, 0.85),
                );
            }
            if item.is_search_match {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(track_rect.left(), y),
                        Vec2::new(track_w, slot_h.max(2.5)),
                    ),
                    0.0,
                    p.match_highlight,
                );
            }
        }

        // Focused indicator
        if let Some(fidx) = spec.focused_index
            && fidx < total
        {
            let fy = track_rect.top()
                + if total == 1 {
                    h * 0.5
                } else {
                    (fidx as f32 / (total - 1) as f32) * (h - 3.0).max(0.0)
                };
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left() + 2.0, fy),
                    Vec2::new((rect.width() - 4.0).max(2.0), 3.0),
                ),
                1.0,
                p.accent,
            );
        }

        if let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos()) {
            let ratio = ((pos.y - track_rect.top()) / h).clamp(0.0, 1.0);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                painter.line_segment(
                    [Pos2::new(rect.left() + 2.0, pos.y), Pos2::new(rect.right() - 2.0, pos.y)],
                    Stroke::new(1.0, with_alpha(p.text_primary, 0.6)),
                );
                if let Some((_, hovered_item)) = spec.item_for_ratio(ratio)
                    && !hovered_item.tooltip.is_empty()
                {
                    let _ = resp.clone().on_hover_text_at_pointer(hovered_item.tooltip.as_str());
                }
            }
            if resp.clicked() {
                if let Some((_, item)) = spec.item_for_ratio(ratio) {
                    actions.push(ContextSidebarAction::MinimapSelectItem {
                        item_key: item.item_key,
                    });
                }
            } else if resp.dragged() {
                actions.push(ContextSidebarAction::MinimapScrubRatio(ratio));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{
        ContextInfoBadge, ContextInfoSection, ContextInfoStat, ContextSidebarSlot, MinimapItem,
        RichTextSpan,
    };

    #[test]
    fn egui_context_sidebar_renders_split_info_card_and_minimap_without_panic() {
        let info_a = ContextSidebarPanelSpec {
            id: "sub_info".to_string(),
            title: "Subreddit".to_string(),
            icon: IconId::Globe,
            slot: ContextSidebarSlot::Content,
            body: ContextSidebarBody::InfoCard(ContextInfoPanelSpec {
                title: "r/rust".to_string(),
                subtitle: Some("A place for all things Rust".to_string()),
                badge: Some(ContextInfoBadge {
                    label: "NSFW".to_string(),
                    tone: ContextInfoTone::Danger,
                }),
                stats: vec![ContextInfoStat {
                    label: "Members".to_string(),
                    value: "300k".to_string(),
                }],
                sections: vec![ContextInfoSection {
                    heading: Some("About".to_string()),
                    spans: vec![RichTextSpan::plain("Welcome to r/rust")],
                }],
                accordions: vec![ContextInfoAccordion {
                    id: "rule_1".to_string(),
                    title: "1. Be kind".to_string(),
                    body: vec![RichTextSpan::plain("Follow the code of conduct.")],
                }],
                is_loading: false,
                error: None,
                refresh_action_id: Some("refresh".to_string()),
            }),
        };
        let info_b = ContextSidebarPanelSpec {
            id: "extra".to_string(),
            title: "Extra".to_string(),
            icon: IconId::FileLines,
            slot: ContextSidebarSlot::Content,
            body: ContextSidebarBody::InfoCard(ContextInfoPanelSpec {
                title: "Extra Panel".to_string(),
                ..Default::default()
            }),
        };
        let minimap = ContextSidebarPanelSpec::minimap(MinimapSpec {
            total_items: 3,
            focused_index: Some(1),
            viewport_start_ratio: 0.1,
            viewport_end_ratio: 0.6,
            unread_start_index: Some(2),
            items: vec![
                MinimapItem {
                    item_key: 1,
                    has_media: true,
                    is_search_match: false,
                    is_highlight: true,
                    density: 0.8,
                    tooltip: "#1/3".to_string(),
                },
                MinimapItem {
                    item_key: 2,
                    has_media: false,
                    is_search_match: true,
                    is_highlight: false,
                    density: 0.3,
                    tooltip: "#2/3".to_string(),
                },
                MinimapItem {
                    item_key: 3,
                    has_media: false,
                    is_search_match: false,
                    is_highlight: false,
                    density: 0.0,
                    tooltip: "#3/3".to_string(),
                },
            ],
        });

        let mut expanded = HashSet::new();
        expanded.insert(("sub_info".to_string(), "rule_1".to_string()));
        let vm = ContextSidebarViewModel {
            is_open: true,
            available_content_panels: vec![info_a.clone(), info_b.clone()],
            active_content_panel: Some(info_a),
            split_content_panel: Some(info_b),
            slim_rail_panel: Some(minimap),
            slim_rail_open: true,
            content_width: 280.0,
            split_ratio: 0.5,
            expanded_accordions: expanded,
        };

        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
            ..Default::default()
        };
        let mut emitted = Vec::new();
        let mut out = ctx.run_ui(raw, |ui| {
            emitted = show_context_sidebar(
                ui,
                RuntimeWindowId::unique(),
                &vm,
                &crate::theme::DARK_PALETTE,
                13,
            );
        });
        out.textures_delta.clear();
        assert!(emitted.is_empty());
    }
}
