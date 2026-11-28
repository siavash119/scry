//! Shell & plugin settings surface (`SettingsWindow` and `bough://settings` `SettingsTab`).

use bough_runtime::{
    PendingSettingsReset, PluginSettingsSummary, SettingsBadgeSpec, SettingsControlSpec,
    SettingsEvent, SettingsStatus, SettingsTone, ShellSettingsMessage, ordered_settings_sections,
};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke, Vec2};

use crate::shell::BrowserShell;
use crate::theme::{AppPalette, contrast_text_on_color};

/// Settings surface width threshold below which the `210px` left rail collapses into a wrapping top bar.
pub const SETTINGS_TOP_NAV_BREAKPOINT: f32 = 680.0;

/// Single responsive detail-pane width threshold below which settings rows stack vertically.
pub const SETTINGS_ROW_STACK_BREAKPOINT: f32 = 500.0;

/// Fixed height reserved at the bottom of `SettingsWindow` / `SettingsTab` for non-shifting status notifications.
pub const SETTINGS_STATUS_FOOTER_HEIGHT: f32 = 28.0;

fn ui_settings_colored_pill(
    ui: &mut egui::Ui,
    label: &str,
    font_size: f32,
    fill: Color32,
    stroke: Stroke,
    fg: Color32,
) -> egui::Response {
    let pad = egui::vec2(9.0, 4.0);
    let max_text_w = (ui.max_rect().width() - pad.x * 2.0).max(40.0);
    let font_id = egui::FontId::proportional(font_size.max(8.0));
    let galley = ui.fonts_mut(|f| f.layout(label.to_string(), font_id, fg, max_text_w));
    let mut desired_size = (galley.size() + pad * 2.0).ceil();
    desired_size.y = desired_size.y.max(ui.spacing().interact_size.y);
    let (pill_rect, resp) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    if ui.is_rect_visible(pill_rect) {
        ui.painter().rect(
            pill_rect,
            CornerRadius::same(4),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let text_pos = egui::pos2(
            pill_rect.min.x + pad.x,
            pill_rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }
    resp
}

/// Renders a subtle themed pill badge that participates natively in `horizontal_wrapped` layouts.
pub fn ui_settings_pill(ui: &mut egui::Ui, label: &str, palette: &AppPalette) {
    let (_, _, small_pt, _) = crate::theme::ui_chrome_font_sizes(ui);
    let _ = ui_settings_colored_pill(
        ui,
        label,
        small_pt,
        palette.bg_input,
        Stroke::new(1.0, palette.border_subtle),
        palette.text_secondary,
    );
}

/// Renders a standard secondary toolbar/settings action button.
pub fn ui_settings_button(ui: &mut egui::Ui, label: &str, palette: &AppPalette) -> egui::Response {
    let (_, ctrl_pt, _, _) = crate::theme::ui_chrome_font_sizes(ui);
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(palette.text_primary))
        .fill(palette.bg_input)
        .stroke(Stroke::new(1.0, palette.border_color))
        .corner_radius(CornerRadius::same(4));
    ui.add(btn)
}

/// Renders a toggleable primary/segmented action button.
pub fn ui_settings_toggle_button(
    ui: &mut egui::Ui,
    label: &str,
    is_active: bool,
    palette: &AppPalette,
) -> egui::Response {
    let (_, ctrl_pt, _, _) = crate::theme::ui_chrome_font_sizes(ui);
    let (fill, fg, border) = if is_active {
        (
            palette.accent,
            contrast_text_on_color(palette, palette.accent),
            palette.accent_hover,
        )
    } else {
        (palette.bg_input, palette.text_primary, palette.border_color)
    };
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(4));
    ui.add(btn)
}

/// Renders a destructive/danger action button styled with `palette.danger`.
pub fn ui_settings_danger_button(
    ui: &mut egui::Ui,
    label: &str,
    palette: &AppPalette,
) -> egui::Response {
    let (_, ctrl_pt, _, _) = crate::theme::ui_chrome_font_sizes(ui);
    let fg = contrast_text_on_color(palette, palette.danger);
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(fg))
        .fill(palette.danger)
        .stroke(Stroke::new(1.0, palette.danger_hover))
        .corner_radius(CornerRadius::same(4));
    ui.add(btn)
}

/// Renders a compact subtle reset chip button.
pub fn ui_settings_reset_chip(
    ui: &mut egui::Ui,
    label: &str,
    palette: &AppPalette,
) -> egui::Response {
    let (_, _, small_pt, _) = crate::theme::ui_chrome_font_sizes(ui);
    let btn = egui::Button::new(RichText::new(label).size(small_pt).color(palette.text_muted))
        .fill(palette.bg_input)
        .stroke(Stroke::new(1.0, palette.border_subtle))
        .corner_radius(CornerRadius::same(4));
    ui.add(btn)
}

/// Renders a disabled non-interactive button.
pub fn ui_settings_disabled_button(ui: &mut egui::Ui, label: &str, palette: &AppPalette) {
    let (_, ctrl_pt, _, _) = crate::theme::ui_chrome_font_sizes(ui);
    let btn = egui::Button::new(RichText::new(label).size(ctrl_pt).color(palette.text_muted))
        .fill(palette.bg_surface)
        .stroke(Stroke::new(1.0, palette.border_subtle))
        .corner_radius(CornerRadius::same(4));
    ui.add_enabled(false, btn);
}

/// Renders a themed settings card (`bg_card`, `1px` `border_color`, `6px` radius, `16px` padding).
pub fn ui_settings_card<R>(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: Option<&str>,
    reset_label: Option<&str>,
    palette: &AppPalette,
    add_body: impl FnOnce(&mut egui::Ui) -> R,
) -> (bool, R) {
    let p = *palette;
    let (_, _, small_pt, title_pt) = crate::theme::ui_chrome_font_sizes(ui);
    let mut reset_clicked = false;
    let inner = Frame::NONE
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(title_pt)
                        .strong()
                        .color(p.text_primary),
                );
                if let Some(rst_lbl) = reset_label {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui_settings_reset_chip(ui, rst_lbl, &p).clicked() {
                            reset_clicked = true;
                        }
                    });
                }
            });
            if let Some(sub) = subtitle
                && !sub.is_empty()
            {
                ui.add_space(2.0);
                ui.label(RichText::new(sub).size(small_pt).color(p.text_muted));
            }
            ui.add_space(10.0);
            add_body(ui)
        })
        .inner;
    (reset_clicked, inner)
}

/// Renders a responsive label + control row using [`SETTINGS_ROW_STACK_BREAKPOINT`].
pub fn ui_settings_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    description: Option<&str>,
    detail_width: f32,
    palette: &AppPalette,
    add_control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let p = *palette;
    let (body_pt, _, small_pt, _) = crate::theme::ui_chrome_font_sizes(ui);
    if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).size(body_pt).color(p.text_primary));
            if let Some(desc) = description
                && !desc.is_empty()
            {
                ui.label(RichText::new(desc).size(small_pt).color(p.text_muted));
            }
            ui.add_space(4.0);
            add_control(ui)
        })
        .inner
    } else {
        ui.horizontal(|ui| {
            let max_left = (ui.available_width() - 180.0).max(140.0);
            ui.vertical(|ui| {
                ui.set_max_width(max_left);
                ui.label(RichText::new(label).size(body_pt).color(p.text_primary));
                if let Some(desc) = description
                    && !desc.is_empty()
                {
                    ui.label(RichText::new(desc).size(small_pt).color(p.text_muted));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.horizontal_wrapped(|ui| add_control(ui)).inner
            })
            .inner
        })
        .inner
    }
}

/// Renders a boolean checkbox setting row.
pub fn ui_settings_toggle_row(
    ui: &mut egui::Ui,
    label: &str,
    description: Option<&str>,
    is_checked: bool,
    detail_width: f32,
    palette: &AppPalette,
) -> Option<bool> {
    ui_settings_toggle_row_enabled(
        ui,
        label,
        description,
        is_checked,
        true,
        detail_width,
        palette,
    )
}

/// Renders a boolean checkbox setting row with explicit `enabled` interactivity state.
pub fn ui_settings_toggle_row_enabled(
    ui: &mut egui::Ui,
    label: &str,
    description: Option<&str>,
    is_checked: bool,
    enabled: bool,
    detail_width: f32,
    palette: &AppPalette,
) -> Option<bool> {
    let mut val = is_checked;
    let state_label = if val { "Enabled" } else { "Disabled" };
    let changed = ui_settings_row(ui, label, description, detail_width, palette, |ui| {
        ui.add_enabled(
            enabled,
            egui::Checkbox::new(&mut val, RichText::new(state_label).size(12.0)),
        )
        .changed()
    });
    (enabled && changed).then_some(val)
}

/// Outcome of rendering [`ui_settings_path_row_controls`].
#[derive(Debug, Default)]
pub struct PathRowInteraction {
    pub edited_draft: Option<String>,
    pub save_clicked: bool,
    pub browse_clicked: bool,
    pub open_folder_clicked: bool,
    pub reset_clicked: bool,
}

/// Shared filesystem path editor row (`Browse…`, optional `Save`, `Open Folder`, and `Reset`).
#[allow(clippy::too_many_arguments)]
pub fn ui_settings_path_row_controls(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    description: Option<&str>,
    placeholder: &str,
    draft_value: &str,
    active_value: &str,
    show_active_caption: bool,
    has_save: bool,
    always_enable_save: bool,
    has_browse: bool,
    has_open_folder: bool,
    has_reset: bool,
    palette: &AppPalette,
) -> PathRowInteraction {
    let p = *palette;
    let mut out = PathRowInteraction::default();
    let trimmed_draft = draft_value.trim();
    let is_dirty = trimmed_draft != active_value;
    let can_save = (!trimmed_draft.is_empty() && is_dirty) || always_enable_save;

    let header_label = if is_dirty {
        format!("{label} •")
    } else {
        label.to_string()
    };
    let header_color = if is_dirty { p.accent } else { p.text_primary };

    ui.vertical(|ui| {
        ui.label(RichText::new(header_label).size(13.0).color(header_color));
        if let Some(desc) = description
            && !desc.is_empty()
        {
            ui.label(RichText::new(desc).size(11.0).color(p.text_muted));
        }
        ui.add_space(3.0);

        let mut buf = draft_value.to_string();
        let te_resp = ui.add(
            egui::TextEdit::singleline(&mut buf)
                .id_salt(("bough_path_input", id_salt))
                .hint_text(placeholder)
                .desired_width(f32::INFINITY),
        );
        if te_resp.changed() {
            out.edited_draft = Some(buf);
        }
        if has_save
            && can_save
            && te_resp.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            out.save_clicked = true;
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if has_save {
                if can_save {
                    if ui_settings_toggle_button(ui, "Save", is_dirty, &p).clicked() {
                        out.save_clicked = true;
                    }
                } else {
                    ui_settings_disabled_button(ui, "Save", &p);
                }
            }
            if has_browse && ui_settings_button(ui, "Browse…", &p).clicked() {
                out.browse_clicked = true;
            }
            if has_open_folder && ui_settings_button(ui, "Open Folder", &p).clicked() {
                out.open_folder_clicked = true;
            }
            if has_reset && ui_settings_button(ui, "Reset", &p).clicked() {
                out.reset_clicked = true;
            }
        });

        if is_dirty || show_active_caption {
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("Active: {active_value}"))
                    .size(11.0)
                    .color(p.text_muted),
            );
        }
    });

    out
}

/// Renders either standalone `SettingsWindow` (`from_window == true`) or `bough://settings` (`SettingsTab`).
pub fn ui_settings_surface(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    active_section: &str,
    from_window: bool,
    palette: &AppPalette,
) {
    let p = *palette;
    let is_standalone = shell.core.settings().profile().is_standalone;
    let summaries = shell
        .core
        .router()
        .settings_summaries(shell.core.settings(), is_standalone);

    let resolved_section = resolve_effective_section(active_section, is_standalone, &summaries);
    let active_plugin: Option<(String, String)> = resolved_section
        .split_once(':')
        .and_then(|(pid, _)| summaries.iter().find(|s| s.plugin_id == pid))
        .map(|s| (s.plugin_id.clone(), s.plugin_name.clone()));

    let surface_w = ui.available_width().max(260.0);
    let use_top_nav = surface_w < SETTINGS_TOP_NAV_BREAKPOINT;

    let mut shell_msgs: Vec<ShellSettingsMessage> = Vec::new();
    let mut shell_dialogs: Vec<bough_runtime::FileDialogRequest<ShellSettingsMessage>> = Vec::new();
    let mut plugin_msgs = Vec::new();
    let mut plugin_dialogs = Vec::new();

    // 1. Top Toolbar
    egui::Panel::top(egui::Id::unique(("bough_settings_toolbar", from_window)))
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .inner_margin(Margin::symmetric(12, 8)),
        )
        .show(ui, |tb_ui| {
            tb_ui.horizontal(|ui| {
                ui.label(
                    RichText::new("⚙ Settings")
                        .size(14.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui_settings_pill(
                    ui,
                    &active_section_title(&resolved_section, &summaries),
                    &p,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if from_window && ui_settings_button(ui, "✕ Close", &p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::CloseSettingsWindow);
                    }
                    if ui_settings_button(ui, "Reset All…", &p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::RequestResetAllSettings);
                    }
                    if let Some((ref pid, ref pname)) = active_plugin
                        && ui_settings_button(ui, &format!("Reset {pname}…"), &p).clicked()
                    {
                        shell_msgs.push(ShellSettingsMessage::RequestResetPluginSettings {
                            plugin_id: pid.clone(),
                            plugin_name: pname.clone(),
                        });
                    }
                });
            });
        });

    // 2. Persistent Fixed-Height Bottom Status Footer
    egui::Panel::bottom(egui::Id::unique(("bough_settings_status_footer", from_window)))
        .exact_size(SETTINGS_STATUS_FOOTER_HEIGHT)
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .inner_margin(Margin::symmetric(14, 4)),
        )
        .show(ui, |foot_ui| {
            if let Some(st) = shell.core.settings().status() {
                let (dot, col) = match st {
                    SettingsStatus::Success(_) => ("✓", p.accent_green),
                    SettingsStatus::Error(_) => ("⚠", p.danger),
                };
                foot_ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{dot} {}", st.message()))
                            .size(12.0)
                            .color(col),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui_settings_reset_chip(ui, "✕", &p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::DismissSettingsStatus);
                        }
                    });
                });
            } else {
                foot_ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("Changes are saved automatically.")
                            .size(11.0)
                            .color(p.text_muted),
                    );
                });
            }
        });

    // 3. Optional Inline Two-Step Reset Confirmation Banner (`AllSettings` / `PluginSettings` / `AllKeybindings`)
    match shell.core.settings().pending_reset().cloned() {
        Some(PendingSettingsReset::AllSettings) => {
            egui::Panel::top(egui::Id::unique(("bough_settings_reset_banner", from_window)))
                .frame(
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.danger))
                        .inner_margin(Margin::symmetric(14, 8)),
                )
                .show(ui, |b_ui| {
                    ui_inline_confirm_banner(
                        b_ui,
                        "Reset all Browser Shell and plugin settings to factory defaults? Cookies, open tabs, and local archives are preserved.",
                        "Confirm Reset All",
                        &p,
                        &mut shell_msgs,
                    );
                });
        }
        Some(PendingSettingsReset::PluginSettings { plugin_name, .. }) => {
            egui::Panel::top(egui::Id::unique(("bough_settings_reset_banner", from_window)))
                .frame(
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.danger))
                        .inner_margin(Margin::symmetric(14, 8)),
                )
                .show(ui, |b_ui| {
                    ui_inline_confirm_banner(
                        b_ui,
                        &format!(
                            "Reset {plugin_name} settings, keybindings, and theme override to factory defaults? Cookies, open tabs, and local archives are preserved."
                        ),
                        "Confirm Plugin Reset",
                        &p,
                        &mut shell_msgs,
                    );
                });
        }
        Some(PendingSettingsReset::AllKeybindings) => {
            egui::Panel::top(egui::Id::unique(("bough_settings_reset_banner", from_window)))
                .frame(
                    Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.danger))
                        .inner_margin(Margin::symmetric(14, 8)),
                )
                .show(ui, |b_ui| {
                    ui_inline_confirm_banner(
                        b_ui,
                        "Reset all Browser Shell, Unified Feed, and plugin keyboard shortcuts to factory defaults?",
                        "Confirm Reset All Shortcuts",
                        &p,
                        &mut shell_msgs,
                    );
                });
        }
        None => {}
    }

    // 4. Responsive Navigation (`< 680px` top wrapping bar vs `>= 680px` `210px` left rail)
    if use_top_nav {
        egui::Panel::top(egui::Id::unique(("bough_settings_top_nav", from_window)))
            .frame(
                Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ui, |nav_ui| {
                ui_top_nav_bar(
                    nav_ui,
                    &resolved_section,
                    is_standalone,
                    &summaries,
                    &p,
                    &mut shell_msgs,
                );
            });
    } else {
        egui::Panel::left(egui::Id::unique(("bough_settings_left_nav", from_window)))
            .resizable(false)
            .exact_size(210.0)
            .frame(
                Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .inner_margin(Margin::same(12)),
            )
            .show(ui, |nav_ui| {
                ScrollArea::vertical()
                    .id_salt(("bough_settings_nav_scroll", from_window))
                    .auto_shrink([false, false])
                    .show(nav_ui, |nav_ui| {
                        ui_left_rail_nav(
                            nav_ui,
                            &resolved_section,
                            is_standalone,
                            &summaries,
                            &p,
                            &mut shell_msgs,
                        );
                    });
            });
    }

    // 5. Detail Content Pane
    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(p.bg_base).inner_margin(Margin::ZERO))
        .show(ui, |body_ui| {
            let detail_width = (body_ui.available_width() - 40.0).max(220.0);
            ScrollArea::vertical()
                .id_salt(("bough_settings_body", from_window, &resolved_section))
                .auto_shrink([false, false])
                .show(body_ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin::same(20))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if let Some(spec) = shell.core.router().plugin_settings_section_spec(
                                &resolved_section,
                                shell.core.settings(),
                                is_standalone,
                            ) {
                                render_settings_section_spec(
                                    ui,
                                    &spec,
                                    detail_width,
                                    &p,
                                    &mut plugin_msgs,
                                    &mut plugin_dialogs,
                                );
                            } else {
                                let global_spec = shell
                                    .core
                                    .settings()
                                    .global_section_spec(&resolved_section, shell.core.router());
                                render_settings_section_spec(
                                    ui,
                                    &global_spec,
                                    detail_width,
                                    &p,
                                    &mut shell_msgs,
                                    &mut shell_dialogs,
                                );
                            }
                        });
                });
        });

    for msg in shell_msgs {
        shell.apply_settings_event(SettingsEvent::ui(msg, from_window));
    }
    for dlg in shell_dialogs {
        shell.trigger_shell_settings_file_dialog(dlg, from_window);
    }
    for rmsg in plugin_msgs {
        let _ = shell.dispatch_shell(bough_runtime::ShellAction::PluginMessage(rmsg));
    }
    for dlg in plugin_dialogs {
        shell.trigger_plugin_file_dialog(dlg);
    }
}

/// Renders a [`bough_runtime::SettingsBadgeSpec`] pill styled according to [`bough_runtime::SettingsTone`].
pub fn ui_settings_badge_spec(
    ui: &mut egui::Ui,
    badge: &bough_runtime::SettingsBadgeSpec,
    palette: &AppPalette,
) {
    if badge.tone == SettingsTone::Muted {
        ui_settings_pill(ui, &badge.label, palette);
        return;
    }
    let (_, _, small_pt, _) = crate::theme::ui_chrome_font_sizes(ui);
    let color = match badge.tone {
        SettingsTone::Success => palette.accent_green,
        SettingsTone::Warning => palette.accent_orange,
        SettingsTone::Danger => palette.danger,
        SettingsTone::Info => palette.accent,
        SettingsTone::Muted => palette.text_muted,
    };
    let _ = ui_settings_colored_pill(
        ui,
        &badge.label,
        small_pt,
        palette.bg_input,
        Stroke::new(1.0, color),
        color,
    );
}

/// Renders a [`bough_runtime::SettingsButtonSpec<M>`] and pushes its message onto `out_msgs` when clicked.
pub fn ui_settings_button_spec<M: Clone>(
    ui: &mut egui::Ui,
    btn: &bough_runtime::SettingsButtonSpec<M>,
    palette: &AppPalette,
    out_msgs: &mut Vec<M>,
) {
    use bough_runtime::SettingsButtonKind;
    let Some(ref msg) = btn.on_press else {
        ui_settings_disabled_button(ui, &btn.label, palette);
        return;
    };
    let clicked = match btn.kind {
        SettingsButtonKind::Danger => ui_settings_danger_button(ui, &btn.label, palette).clicked(),
        SettingsButtonKind::Chip => ui_settings_reset_chip(ui, &btn.label, palette).clicked(),
        SettingsButtonKind::Primary => {
            ui_settings_toggle_button(ui, &btn.label, btn.is_active, palette).clicked()
        }
        SettingsButtonKind::Secondary => {
            if btn.is_active {
                ui_settings_toggle_button(ui, &btn.label, true, palette).clicked()
            } else {
                ui_settings_button(ui, &btn.label, palette).clicked()
            }
        }
    };
    if clicked {
        out_msgs.push(msg.clone());
    }
}

/// Renders a complete declarative [`bough_runtime::SettingsSectionSpec<M>`] covering all 12
/// [`SettingsControlSpec<M>`] variants (`Toggle`, `Stepper`, `TextInput`, `InputRow`,
/// `SegmentedChoices`, `PathRow`, `TextArea`, `StatusBadges`, `InfoCallout`, `ButtonRow`,
/// `ColorHexRow`, and `KeybindCaptureRow`).
pub fn render_settings_section_spec<M: Clone>(
    ui: &mut egui::Ui,
    spec: &bough_runtime::SettingsSectionSpec<M>,
    detail_width: f32,
    p: &AppPalette,
    out_msgs: &mut Vec<M>,
    out_dialogs: &mut Vec<bough_runtime::FileDialogRequest<M>>,
) {
    for (card_idx, card) in spec.cards.iter().enumerate() {
        let (rst_clicked, ()) = ui_settings_card(
            ui,
            &card.title,
            card.subtitle.as_deref(),
            card.reset_action.as_ref().map(|(l, _)| l.as_str()),
            p,
            |ui| {
                for (c_idx, ctrl) in card.controls.iter().enumerate() {
                    if c_idx > 0 {
                        ui.add_space(12.0);
                    }
                    let ctrl_id_salt = (card_idx, c_idx, card.title.as_str());
                    match ctrl {
                        SettingsControlSpec::Toggle {
                            id: _,
                            label,
                            description,
                            value,
                            enabled,
                            on_toggle,
                        } => {
                            if let Some(next_val) = ui_settings_toggle_row_enabled(
                                ui,
                                label,
                                description.as_deref(),
                                *value,
                                *enabled,
                                detail_width,
                                p,
                            ) {
                                out_msgs.push(on_toggle(next_val));
                            }
                        }
                        SettingsControlSpec::Stepper {
                            label,
                            description,
                            value_display,
                            inline_input,
                            decrement_label,
                            on_decrement,
                            increment_label,
                            on_increment,
                            extra_chips,
                            reset,
                        } => {
                            let render_stepper =
                                |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                    ui_settings_pill(ui, value_display, p);
                                    if let Some(inp) = inline_input {
                                        let mut draft = inp.value.clone();
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(&mut draft)
                                                .id_salt(("bough_stepper_inline", ctrl_id_salt))
                                                .hint_text(&inp.placeholder)
                                                .desired_width(inp.width_px.max(40.0)),
                                        );
                                        if resp.changed() {
                                            out_msgs.push((inp.on_input)(draft));
                                        }
                                        if let Some(ref sub_msg) = inp.on_submit
                                            && resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        {
                                            out_msgs.push(sub_msg.clone());
                                        }
                                    }
                                    if let Some(dec_msg) = on_decrement {
                                        if ui_settings_button(ui, decrement_label, p).clicked() {
                                            out_msgs.push(dec_msg.clone());
                                        }
                                    } else {
                                        ui_settings_disabled_button(ui, decrement_label, p);
                                    }
                                    if let Some(inc_msg) = on_increment {
                                        if ui_settings_button(ui, increment_label, p).clicked() {
                                            out_msgs.push(inc_msg.clone());
                                        }
                                    } else {
                                        ui_settings_disabled_button(ui, increment_label, p);
                                    }
                                    for chip in extra_chips {
                                        ui_settings_button_spec(ui, chip, p, out_msgs);
                                    }
                                    if let Some(rst) = reset {
                                        ui_settings_button_spec(ui, rst, p, out_msgs);
                                    }
                                };

                            if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(label).size(13.0).color(p.text_primary),
                                    );
                                    if let Some(desc) = description.as_deref()
                                        && !desc.is_empty()
                                    {
                                        ui.label(
                                            RichText::new(desc).size(11.0).color(p.text_muted),
                                        );
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| render_stepper(ui, out_msgs));
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    let max_left = (ui.available_width() - 260.0).max(120.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(max_left);
                                        ui.label(
                                            RichText::new(label).size(13.0).color(p.text_primary),
                                        );
                                        if let Some(desc) = description.as_deref()
                                            && !desc.is_empty()
                                        {
                                            ui.label(
                                                RichText::new(desc)
                                                    .size(11.0)
                                                    .color(p.text_muted),
                                            );
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.horizontal_wrapped(|ui| render_stepper(ui, out_msgs));
                                    });
                                });
                            }
                        }
                        SettingsControlSpec::TextInput {
                            label,
                            description,
                            value,
                            placeholder,
                            is_password,
                            input_width,
                            on_input,
                            on_submit,
                            trailing_button,
                            reset,
                        } => {
                            let stack = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                            let render_input = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                let mut draft = value.clone();
                                let w = if stack {
                                    (ui.available_width() - 120.0).max(140.0)
                                } else {
                                    input_width.unwrap_or(240.0)
                                };
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut draft)
                                        .id_salt(("bough_spec_text_input", ctrl_id_salt, label))
                                        .hint_text(placeholder)
                                        .password(*is_password)
                                        .desired_width(w),
                                );
                                if resp.changed() {
                                    out_msgs.push(on_input(draft));
                                }
                                if let Some(sub_msg) = on_submit
                                    && resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    out_msgs.push(sub_msg.clone());
                                }
                                if let Some(tb) = trailing_button {
                                    ui_settings_button_spec(ui, tb, p, out_msgs);
                                }
                                if let Some(rst) = reset {
                                    ui_settings_button_spec(ui, rst, p, out_msgs);
                                }
                            };

                            if stack {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(label).size(13.0).color(p.text_primary),
                                    );
                                    if let Some(desc) = description.as_deref()
                                        && !desc.is_empty()
                                    {
                                        ui.label(
                                            RichText::new(desc).size(11.0).color(p.text_muted),
                                        );
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| render_input(ui, out_msgs));
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    let max_left = (ui.available_width()
                                        - input_width.unwrap_or(240.0)
                                        - 32.0)
                                        .max(120.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(max_left);
                                        ui.label(
                                            RichText::new(label).size(13.0).color(p.text_primary),
                                        );
                                        if let Some(desc) = description.as_deref()
                                            && !desc.is_empty()
                                        {
                                            ui.label(
                                                RichText::new(desc)
                                                    .size(11.0)
                                                    .color(p.text_muted),
                                            );
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.horizontal(|ui| render_input(ui, out_msgs));
                                    });
                                });
                            }
                        }
                        SettingsControlSpec::InputRow {
                            fields,
                            trailing_buttons,
                        } => {
                            let stack = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                            if stack {
                                ui.vertical(|ui| {
                                    for (f_idx, fld) in fields.iter().enumerate() {
                                        if f_idx > 0 {
                                            ui.add_space(6.0);
                                        }
                                        if let Some(ref lbl) = fld.label {
                                            ui.label(
                                                RichText::new(lbl)
                                                    .size(11.0)
                                                    .color(p.text_secondary),
                                            );
                                        }
                                        let mut draft = fld.value.clone();
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(&mut draft)
                                                .id_salt(("bough_input_row", ctrl_id_salt, f_idx))
                                                .hint_text(&fld.placeholder)
                                                .password(fld.is_password)
                                                .desired_width(f32::INFINITY),
                                        );
                                        if resp.changed() {
                                            out_msgs.push((fld.on_input)(draft));
                                        }
                                        if let Some(ref sub_msg) = fld.on_submit
                                            && resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        {
                                            out_msgs.push(sub_msg.clone());
                                        }
                                    }
                                    if !trailing_buttons.is_empty() {
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for btn in trailing_buttons {
                                                ui_settings_button_spec(ui, btn, p, out_msgs);
                                            }
                                        });
                                    }
                                });
                            } else {
                                let has_any_label = fields.iter().any(|f| f.label.is_some());
                                let total_portions: f32 = fields
                                    .iter()
                                    .filter(|f| f.fixed_width.is_none())
                                    .map(|f| f32::from(f.portion.max(1)))
                                    .sum::<f32>()
                                    .max(1.0);
                                let fixed_sum: f32 =
                                    fields.iter().filter_map(|f| f.fixed_width).sum::<f32>()
                                        + (trailing_buttons.len() as f32 * 130.0);
                                let flex_pool = (ui.available_width()
                                    - fixed_sum
                                    - ((fields.len() + trailing_buttons.len()) as f32 * 8.0))
                                    .max(120.0);

                                ui.horizontal(|ui| {
                                    for (f_idx, fld) in fields.iter().enumerate() {
                                        let fw = fld.fixed_width.unwrap_or_else(|| {
                                            flex_pool
                                                * (f32::from(fld.portion.max(1)) / total_portions)
                                        });
                                        ui.vertical(|ui| {
                                            ui.set_width(fw.max(60.0));
                                            if let Some(ref lbl) = fld.label {
                                                ui.label(
                                                    RichText::new(lbl)
                                                        .size(11.0)
                                                        .color(p.text_secondary),
                                                );
                                            } else if has_any_label {
                                                ui.add_space(16.0);
                                            }
                                            let mut draft = fld.value.clone();
                                            let resp = ui.add(
                                                egui::TextEdit::singleline(&mut draft)
                                                    .id_salt((
                                                        "bough_input_row",
                                                        ctrl_id_salt,
                                                        f_idx,
                                                    ))
                                                    .hint_text(&fld.placeholder)
                                                    .password(fld.is_password)
                                                    .desired_width(f32::INFINITY),
                                            );
                                            if resp.changed() {
                                                out_msgs.push((fld.on_input)(draft));
                                            }
                                            if let Some(ref sub_msg) = fld.on_submit
                                                && resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                            {
                                                out_msgs.push(sub_msg.clone());
                                            }
                                        });
                                    }
                                    if !trailing_buttons.is_empty() {
                                        ui.vertical(|ui| {
                                            if has_any_label {
                                                ui.add_space(16.0);
                                            }
                                            ui.horizontal(|ui| {
                                                for btn in trailing_buttons {
                                                    ui_settings_button_spec(ui, btn, p, out_msgs);
                                                }
                                            });
                                        });
                                    }
                                });
                            }
                        }
                        SettingsControlSpec::SegmentedChoices {
                            label,
                            description,
                            options,
                            trailing_badges,
                            reset,
                        } => {
                            let render_choices = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                for opt in options {
                                    let disp = opt.display_label();
                                    if ui_settings_toggle_button(ui, &disp, opt.is_active, p)
                                        .clicked()
                                    {
                                        out_msgs.push(opt.on_select.clone());
                                    }
                                }
                                if let Some(rst) = reset {
                                    ui_settings_button_spec(ui, rst, p, out_msgs);
                                }
                                for b in trailing_badges {
                                    ui_settings_badge_spec(ui, b, p);
                                }
                            };

                            if let Some(lbl) = label {
                                ui_settings_row(
                                    ui,
                                    lbl,
                                    description.as_deref(),
                                    detail_width,
                                    p,
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        render_choices(ui, out_msgs);
                                    },
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    render_choices(ui, out_msgs);
                                });
                            }
                        }
                        SettingsControlSpec::PathRow(data) => {
                            let has_browse =
                                data.browse_dialog.is_some() || data.on_browse.is_some();
                            let ix = ui_settings_path_row_controls(
                                ui,
                                ("bough_spec_path_row", ctrl_id_salt, data.label.as_str()),
                                &data.label,
                                data.description.as_deref(),
                                &data.placeholder,
                                &data.draft_value,
                                &data.active_value,
                                data.show_active_caption,
                                data.on_save.is_some(),
                                data.always_enable_save,
                                has_browse,
                                data.on_open_folder.is_some(),
                                data.on_reset.is_some(),
                                p,
                            );
                            if let Some(d) = ix.edited_draft {
                                out_msgs.push((data.on_input)(d));
                            }
                            if ix.save_clicked
                                && let Some(ref sv) = data.on_save
                            {
                                out_msgs.push(sv.clone());
                            }
                            if ix.browse_clicked {
                                if let Some(ref dlg) = data.browse_dialog {
                                    out_dialogs.push(dlg.clone());
                                } else if let Some(ref br) = data.on_browse {
                                    out_msgs.push(br.clone());
                                }
                            }
                            if ix.open_folder_clicked
                                && let Some(ref op) = data.on_open_folder
                            {
                                out_msgs.push(op.clone());
                            }
                            if ix.reset_clicked
                                && let Some(ref rst) = data.on_reset
                            {
                                out_msgs.push(rst.clone());
                            }
                        }
                        SettingsControlSpec::TextArea {
                            id,
                            label,
                            description,
                            summary_badge,
                            value,
                            placeholder,
                            min_height,
                            on_change,
                            header_reset,
                            footer_caption,
                        } => {
                            ui.vertical(|ui| {
                                if label.is_some()
                                    || summary_badge.is_some()
                                    || header_reset.is_some()
                                {
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(lbl) = label {
                                            ui.label(
                                                RichText::new(lbl)
                                                    .size(13.0)
                                                    .color(p.text_primary),
                                            );
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if let Some(rst) = header_reset {
                                                ui_settings_button_spec(ui, rst, p, out_msgs);
                                            }
                                            if let Some(badge_txt) = summary_badge {
                                                ui_settings_pill(ui, badge_txt, p);
                                            }
                                        });
                                    });
                                }
                                if let Some(desc) = description.as_deref()
                                    && !desc.is_empty()
                                {
                                    ui.label(RichText::new(desc).size(11.0).color(p.text_muted));
                                }
                                ui.add_space(4.0);

                                let eff_h = min_height.max(80.0);
                                let rows = ((eff_h / 18.0).ceil() as usize).max(4);
                                let mut draft = value.clone();
                                ScrollArea::vertical()
                                    .id_salt(("bough_spec_textarea_scroll", id))
                                    .max_height((eff_h + 180.0).max(200.0))
                                    .show(ui, |ui| {
                                        let resp = ui.add(
                                            egui::TextEdit::multiline(&mut draft)
                                                .id_salt(("bough_spec_textarea", id))
                                                .hint_text(placeholder)
                                                .desired_rows(rows)
                                                .desired_width(f32::INFINITY),
                                        );
                                        if resp.changed() {
                                            out_msgs.push(on_change(draft));
                                        }
                                    });

                                if let Some(foot) = footer_caption.as_deref()
                                    && !foot.is_empty()
                                {
                                    ui.add_space(3.0);
                                    ui.label(RichText::new(foot).size(11.0).color(p.text_muted));
                                }
                            });
                        }
                        SettingsControlSpec::StatusBadges { badges } => {
                            ui.horizontal_wrapped(|ui| {
                                for b in badges {
                                    ui_settings_badge_spec(ui, b, p);
                                }
                            });
                        }
                        SettingsControlSpec::InfoCallout {
                            id,
                            text,
                            tone,
                            trailing_button,
                        } => {
                            let render_callout = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                let txt_color = match tone {
                                    SettingsTone::Danger => p.danger,
                                    SettingsTone::Warning => p.accent_orange,
                                    SettingsTone::Success => p.accent_green,
                                    SettingsTone::Info => p.text_secondary,
                                    SettingsTone::Muted => p.text_muted,
                                };
                                if matches!(tone, SettingsTone::Warning | SettingsTone::Danger) {
                                    Frame::NONE
                                        .fill(p.bg_input)
                                        .stroke(Stroke::new(1.0, txt_color))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            if let Some(btn) = trailing_button {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new(text)
                                                            .size(11.0)
                                                            .color(txt_color),
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui_settings_button_spec(
                                                                ui, btn, p, out_msgs,
                                                            );
                                                        },
                                                    );
                                                });
                                            } else {
                                                ui.label(
                                                    RichText::new(text).size(11.0).color(txt_color),
                                                );
                                            }
                                        });
                                } else if let Some(btn) = trailing_button {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new(text).size(11.0).color(txt_color));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui_settings_button_spec(ui, btn, p, out_msgs);
                                        });
                                    });
                                } else {
                                    ui.label(RichText::new(text).size(11.0).color(txt_color));
                                }
                            };
                            if let Some(callout_id) = id {
                                ui.push_id(callout_id, |ui| render_callout(ui, out_msgs));
                            } else {
                                render_callout(ui, out_msgs);
                            }
                        }
                        SettingsControlSpec::ButtonRow {
                            label,
                            description,
                            buttons,
                        } => {
                            if let Some(lbl) = label {
                                ui_settings_row(
                                    ui,
                                    lbl,
                                    description.as_deref(),
                                    detail_width,
                                    p,
                                    |ui| {
                                        for b in buttons {
                                            ui_settings_button_spec(ui, b, p, out_msgs);
                                        }
                                    },
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    for b in buttons {
                                        ui_settings_button_spec(ui, b, p, out_msgs);
                                    }
                                });
                            }
                        }
                        SettingsControlSpec::ColorHexRow {
                            label,
                            description,
                            value,
                            preview_rgba,
                            fallback_rgba,
                            on_change,
                            reset,
                        } => {
                            let is_invalid = preview_rgba.is_none();
                            let rgba_to_c32 = |[r, g, b, a]: [u8; 4]| {
                                Color32::from_rgba_unmultiplied(r, g, b, a)
                            };
                            let swatch_color = preview_rgba
                                .map(rgba_to_c32)
                                .or_else(|| fallback_rgba.map(rgba_to_c32))
                                .unwrap_or(p.bg_card);
                            let swatch_border = if is_invalid { p.danger } else { p.border_color };

                            let render_hex = |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                let (swatch_rect, _) = ui
                                    .allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                                if ui.is_rect_visible(swatch_rect) {
                                    ui.painter().rect(
                                        swatch_rect,
                                        CornerRadius::same(3),
                                        swatch_color,
                                        Stroke::new(1.0, swatch_border),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let mut draft = value.clone();
                                ui.scope(|ui| {
                                    if is_invalid {
                                        ui.style_mut().visuals.widgets.inactive.bg_stroke =
                                            Stroke::new(1.5, p.danger);
                                        ui.style_mut().visuals.widgets.active.bg_stroke =
                                            Stroke::new(1.5, p.danger);
                                        ui.style_mut().visuals.widgets.hovered.bg_stroke =
                                            Stroke::new(1.5, p.danger);
                                    }
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut draft)
                                            .id_salt(("bough_spec_color_hex", ctrl_id_salt, label))
                                            .hint_text("#rrggbb")
                                            .desired_width(110.0),
                                    );
                                    if resp.changed() {
                                        out_msgs.push(on_change(draft));
                                    }
                                });
                                if is_invalid {
                                    let inv =
                                        SettingsBadgeSpec::new("Invalid hex", SettingsTone::Danger);
                                    ui_settings_badge_spec(ui, &inv, p);
                                }
                                if let Some(rst) = reset {
                                    ui_settings_button_spec(ui, rst, p, out_msgs);
                                }
                            };

                            ui_settings_row(
                                ui,
                                label,
                                description.as_deref(),
                                detail_width,
                                p,
                                |ui| {
                                    render_hex(ui, out_msgs);
                                },
                            );
                        }
                        SettingsControlSpec::KeybindCaptureRow {
                            label,
                            description,
                            sequences,
                            is_modified,
                            is_recording,
                            recording_prompt,
                            collision_badge,
                            csv_value,
                            is_invalid,
                            on_csv_change,
                            on_start_record,
                            on_commit_record,
                            on_cancel_record,
                            on_reset,
                        } => {
                            let stack_rows = detail_width < SETTINGS_ROW_STACK_BREAKPOINT;
                            let label_text = if *is_modified {
                                format!("{label} •")
                            } else {
                                label.clone()
                            };
                            let label_color = if *is_modified { p.accent } else { p.text_primary };

                            let render_controls =
                                |ui: &mut egui::Ui, out_msgs: &mut Vec<M>| {
                                    if *is_recording {
                                        let rec_badge = SettingsBadgeSpec::new(
                                            recording_prompt.clone(),
                                            SettingsTone::Info,
                                        );
                                        ui_settings_badge_spec(ui, &rec_badge, p);
                                        if let Some(commit_msg) = on_commit_record
                                            && ui_settings_toggle_button(ui, "✓ Save", true, p)
                                                .clicked()
                                        {
                                            out_msgs.push(commit_msg.clone());
                                        }
                                        if ui_settings_reset_chip(ui, "Cancel", p).clicked() {
                                            out_msgs.push(on_cancel_record.clone());
                                        }
                                    } else {
                                        if sequences.is_empty() {
                                            ui_settings_pill(ui, "Unbound", p);
                                        } else {
                                            for seq in sequences {
                                                ui_settings_pill(ui, seq, p);
                                            }
                                        }
                                        if let Some(on_csv) = on_csv_change {
                                            let mut buf = csv_value.clone();
                                            let input_w = if stack_rows {
                                                (ui.available_width() - 130.0).max(110.0)
                                            } else {
                                                140.0
                                            };
                                            ui.scope(|ui| {
                                                if *is_invalid {
                                                    ui.style_mut()
                                                        .visuals
                                                        .widgets
                                                        .inactive
                                                        .bg_stroke = Stroke::new(1.5, p.danger);
                                                    ui.style_mut()
                                                        .visuals
                                                        .widgets
                                                        .active
                                                        .bg_stroke = Stroke::new(1.5, p.danger);
                                                    ui.style_mut()
                                                        .visuals
                                                        .widgets
                                                        .hovered
                                                        .bg_stroke = Stroke::new(1.5, p.danger);
                                                }
                                                if ui
                                                    .add(
                                                        egui::TextEdit::singleline(&mut buf)
                                                            .id_salt((
                                                                "bough_spec_keybind_csv",
                                                                ctrl_id_salt,
                                                                label,
                                                            ))
                                                            .hint_text("Unbound")
                                                            .desired_width(input_w),
                                                    )
                                                    .changed()
                                                {
                                                    out_msgs.push(on_csv(buf));
                                                }
                                            });
                                        }
                                        if ui_settings_reset_chip(ui, "Record", p).clicked() {
                                            out_msgs.push(on_start_record.clone());
                                        }
                                        if let Some(rst_msg) = on_reset
                                            && ui_settings_reset_chip(ui, "Reset", p).clicked()
                                        {
                                            out_msgs.push(rst_msg.clone());
                                        }
                                    }
                                };

                            if stack_rows {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(label_text).size(13.0).color(label_color),
                                    );
                                    if let Some(desc) = description.as_deref()
                                        && !desc.is_empty()
                                    {
                                        ui.label(
                                            RichText::new(desc).size(11.0).color(p.text_muted),
                                        );
                                    }
                                    if let Some(badge) = collision_badge {
                                        ui_settings_badge_spec(ui, badge, p);
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        render_controls(ui, out_msgs);
                                    });
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    let max_left = (ui.available_width() - 290.0).max(120.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(max_left);
                                        ui.label(
                                            RichText::new(label_text)
                                                .size(13.0)
                                                .color(label_color),
                                        );
                                        if let Some(desc) = description.as_deref()
                                            && !desc.is_empty()
                                        {
                                            ui.label(
                                                RichText::new(desc)
                                                    .size(11.0)
                                                    .color(p.text_muted),
                                            );
                                        }
                                        if let Some(badge) = collision_badge {
                                            ui_settings_badge_spec(ui, badge, p);
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            render_controls(ui, out_msgs);
                                        });
                                    });
                                });
                            }
                        }
                    }
                }
            },
        );
        if rst_clicked
            && let Some((_, ref rst_msg)) = card.reset_action
        {
            out_msgs.push(rst_msg.clone());
        }
        ui.add_space(12.0);
    }
}

fn resolve_effective_section(
    active_section: &str,
    is_standalone: bool,
    summaries: &[PluginSettingsSummary],
) -> String {
    let trimmed = active_section.trim();
    if trimmed.is_empty() {
        return "appearance".to_string();
    }
    let ordered = ordered_settings_sections(is_standalone, summaries);
    if ordered.iter().any(|s| s == trimmed) {
        return trimmed.to_string();
    }
    if let Some(plug) = summaries.iter().find(|p| p.plugin_id == trimmed && p.enabled)
        && let Some((first_sub, _)) = plug.sections.first()
    {
        return format!("{}:{}", plug.plugin_id, first_sub);
    }
    "appearance".to_string()
}

fn active_section_title(active_section: &str, plugins: &[PluginSettingsSummary]) -> String {
    match active_section {
        "appearance" => "Appearance".to_string(),
        "keybindings" => "Keybindings".to_string(),
        "privacy" => "Session & Privacy".to_string(),
        "plugins" => "Plugins".to_string(),
        "backup" => "Backup & Reset".to_string(),
        other => {
            for plug in plugins {
                for (idx, (sid, slabel)) in plug.sections.iter().enumerate() {
                    let full = format!("{}:{}", plug.plugin_id, sid);
                    if other == full || (idx == 0 && other == plug.plugin_id) {
                        return format!("{} — {}", plug.plugin_name, slabel);
                    }
                }
            }
            "Appearance".to_string()
        }
    }
}

fn ui_inline_confirm_banner(
    ui: &mut egui::Ui,
    prompt: &str,
    confirm_label: &str,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(prompt).size(12.0).color(p.text_primary));
        if ui_settings_danger_button(ui, confirm_label, p).clicked() {
            shell_msgs.push(ShellSettingsMessage::ConfirmPendingReset);
        }
        if ui_settings_button(ui, "Cancel", p).clicked() {
            shell_msgs.push(ShellSettingsMessage::CancelPendingReset);
        }
    });
}

fn ui_section_nav_btn(
    ui: &mut egui::Ui,
    label: &str,
    is_active: bool,
    p: &AppPalette,
) -> egui::Response {
    let (body_pt, _, _, _) = crate::theme::ui_chrome_font_sizes(ui);
    let (fill, fg, stroke_c) = if is_active {
        (p.accent, contrast_text_on_color(p, p.accent), p.accent)
    } else {
        (Color32::TRANSPARENT, p.text_primary, Color32::TRANSPARENT)
    };
    let btn = egui::Button::new(RichText::new(label).size(body_pt).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke_c))
        .corner_radius(CornerRadius::same(5))
        .min_size(Vec2::new(ui.available_width(), (body_pt + 15.0).max(26.0)));
    ui.add(btn)
}

fn ui_left_rail_nav(
    ui: &mut egui::Ui,
    active_section: &str,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    ui.label(RichText::new("Browser Shell").size(11.0).color(p.text_muted));
    ui.add_space(4.0);

    let shell_items: &[(&str, &str, bool)] = &[
        ("appearance", "Appearance", true),
        ("keybindings", "Keybindings", true),
        ("privacy", "Session & Privacy", true),
        ("plugins", "Plugins", !is_standalone),
        ("backup", "Backup & Reset", true),
    ];
    for &(sec_id, label, show) in shell_items {
        if !show {
            continue;
        }
        if ui_section_nav_btn(ui, label, active_section == sec_id, p).clicked() {
            shell_msgs.push(ShellSettingsMessage::SelectSection(sec_id.to_string()));
        }
    }

    for plug in plugins {
        if !plug.enabled || plug.sections.is_empty() {
            continue;
        }
        ui.add_space(10.0);
        ui.label(RichText::new(&plug.plugin_name).size(11.0).color(p.text_muted));
        ui.add_space(2.0);
        for (idx, (sec_id, sec_label)) in plug.sections.iter().enumerate() {
            let full_key = format!("{}:{}", plug.plugin_id, sec_id);
            let is_sel =
                active_section == full_key || (idx == 0 && active_section == plug.plugin_id);
            if ui_section_nav_btn(ui, sec_label, is_sel, p).clicked() {
                shell_msgs.push(ShellSettingsMessage::SelectSection(full_key));
            }
        }
    }
}

fn ui_top_nav_bar(
    ui: &mut egui::Ui,
    active_section: &str,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    ui.horizontal_wrapped(|ui| {
        let shell_items: &[(&str, &str, bool)] = &[
            ("appearance", "Appearance", true),
            ("keybindings", "Keybindings", true),
            ("privacy", "Privacy", true),
            ("plugins", "Plugins", !is_standalone),
            ("backup", "Backup & Reset", true),
        ];
        for &(id, label, show) in shell_items {
            if !show {
                continue;
            }
            if ui_settings_toggle_button(ui, label, active_section == id, p).clicked() {
                shell_msgs.push(ShellSettingsMessage::SelectSection(id.to_string()));
            }
        }

        for plug in plugins {
            if !plug.enabled || plug.sections.is_empty() {
                continue;
            }
            for (idx, (sec_id, sec_label)) in plug.sections.iter().enumerate() {
                let full_key = format!("{}:{}", plug.plugin_id, sec_id);
                let is_sel =
                    active_section == full_key || (idx == 0 && active_section == plug.plugin_id);
                let chip_label = if is_standalone {
                    sec_label.clone()
                } else {
                    format!("{}: {}", plug.plugin_name, sec_label)
                };
                if ui_settings_toggle_button(ui, &chip_label, is_sel, p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::SelectSection(full_key));
                }
            }
        }
    });
}
